//! A page module on a thread of its own, and the mailbox between it and the application.
//!
//! **Nothing of the module runs on the thread that draws.** The thread that owns the module
//! compiles it, starts it and calls it; the application only posts what it wants done (a frame
//! for this size, this event, this layout) and later takes what came out (the page, the replies)
//! — neither ever waits for the module. A module that does not come back is cut off where it is
//! ([`crate::ModuleLimits`]), its thread ends and the application is told why; the application never
//! hung with it.
//!
//! The posting is cheap and loses nothing that matters: a frame asked for while an older one is
//! still wanted replaces it (only the newest is made), a run of pointer moves is one move, a run of
//! wheel turns over one point is one turn by all of them, no other event is ever dropped. The
//! application is woken once per batch of what is waiting ([`Module::spawn`]'s `wake`), not once
//! per item.

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use pencere_view::edit::TextSnapshot;
use pencere_view::{
    Element, Event, GesturePhase, Id, Input, Key, Laid, Panel, Phase, Reply, ScrollTo, Scrolled,
    Size, copy_key,
};
use pencere_wire::json::unescaped_len;

use crate::luau::Script;
use crate::sandbox::{Fault, ModuleLimits, Program};
use crate::world::World;

/// A page the module handed out: the tree, and whether the page is still moving.
#[derive(Clone, Debug, PartialEq)]
pub struct Frame {
    pub root: Element,
    /// The page is still moving: the application asks for the next frame itself until this
    /// says no.
    pub animating: bool,
    /// When the page wants to be asked for again if nothing happens before then, seconds on the
    /// clock `render` was given; always a finite time.
    pub wake_at: Option<f64>,
    /// The page asks to be woken this many seconds from now, as a reply asks
    /// ([`Reply::wake`]): what a page that set a timer while it was drawn has no reply to ask
    /// in. The module keeps it with the rest of what the page asked ([`Update::wake`]); a frame
    /// taken from the module has none.
    pub wake: Option<f64>,
}

/// What the application asked of the page's script in a call that was timed
/// ([`Module::time_calls`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CallKind {
    /// A page for a size and a time.
    Render,
    /// Bringing what depends on the layout back within it.
    Settle,
    /// What the person did, and a wake.
    Event,
    /// What the program said.
    Message,
    /// The program has read enough that the module may say what it kept.
    Room,
}

/// A call into the page's script, and how long the script took to come back from it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Call {
    pub kind: CallKind,
    pub took: Duration,
}

/// What a module can be asked, whatever it is made of. The sandbox is one; the tests have a
/// plain one.
pub trait Runner: Send + 'static {
    /// The page for a viewport of `size` points at `now` seconds.
    fn render(&mut self, size: Size, now: f64, reduce_motion: bool) -> Result<Frame, Fault>;
    /// Brings what depends on the layout back within it; whether the page changed.
    fn settle(&mut self) -> Result<bool, Fault>;
    /// The person did something.
    fn handle(&mut self, event: Event) -> Result<Reply, Fault>;
    /// The layout the module may ask of from now on.
    fn lay_out(&mut self, laid: Arc<Laid>);
    /// The text of each of the page's editors the module may read from now on, in place of what
    /// it had: an editor not named has none.
    fn texts(&mut self, _texts: Vec<(Id, Arc<dyn TextSnapshot>)>) {}
    /// The program that opened the page said something (a JSON object, as written).
    fn message(&mut self, _text: String) -> Result<Reply, Fault> {
        Ok(Reply::none())
    }
    /// The program has read enough that what the module was told *full* to can be sent: called
    /// once for each time the module was told so.
    fn room(&mut self) -> Result<Reply, Fault> {
        Ok(Reply::none())
    }

    /// What the module has said to its program since the last taking.
    fn take_sent(&mut self) -> Vec<String> {
        Vec::new()
    }

    /// What cuts a call that is running short, from another thread, once the module is let go of:
    /// a page that does not come back is stopped at its time, and that time is long (seconds), so
    /// that a page that is let go of is not left to run to the end of it. `None` for a runner
    /// that has no call to cut.
    fn interrupter(&self) -> Option<Box<dyn Fn() + Send + Sync>> {
        None
    }

    /// The boxes the module has asked to be scrolled since the last taking.
    fn take_asks(&mut self) -> Vec<ScrollTo> {
        Vec::new()
    }
}

enum Command {
    Render {
        size: Size,
        now: f64,
        reduce_motion: bool,
    },
    Settle,
    Laid(Arc<Laid>),
    Texts(Vec<(Id, Arc<dyn TextSnapshot>)>),
    /// What the person did, and for an event a key did (a command the page bound it to), whether
    /// the key is the system's copy or cut ([`copy_key`]).
    Event(Event, Option<bool>),
    /// What the editors said of themselves after one act (their text changed, their carets moved):
    /// each is handled and answered in its turn, the page is made once, after the last.
    Party(Vec<Event>),
    Message(String),
    /// The program has read enough that the module may say what it kept.
    Room,
    /// The application is at a frame of this time, at or after the time the page asked to be
    /// woken at.
    Wake(f64),
    /// The application waits for what it posted before this to be done ([`Module::flush`]).
    Mark(u64),
    Stop,
}

/// What the module said to an event, and whether the event was the pointer's (a move, a
/// press, the wheel): the pointer's shape after a key is nobody's to set. The `wake` a reply asked
/// is not in it: the module keeps that ([`Update::wake`]).
#[derive(Clone, Debug, PartialEq)]
pub struct Answer {
    pub reply: Reply,
    pub pointer: bool,
    /// Whether the event it answers was the person's word for writing their pasteboard: a press or
    /// its release, a pick in a menu, a command, and of the keys only the system's copy and cut
    /// ([`pencere_view::copy_key`]: the page chose what any other key does, and "Cmd-C" is what the
    /// person means by a copy). A reply to what the program said, to a wake and to a change of the
    /// room is not, and neither is one to the pointer moving or to the editor's account of what it
    /// did. It says what is the person's among what the reply asks of the host (the pasteboard,
    /// [`Reply::copy`]): the page and its program are untrusted, the person's act is not theirs to
    /// claim.
    pub person: bool,
    /// Whether the event it answers was something the person did ([`Panel::follows`]: a press or its
    /// release, any key, a pick in a menu, a command), which is wider than their word for the
    /// pasteboard: what the reply asks to open ([`Reply::open`]) is opened then, and asked about or
    /// passed over in any other.
    pub acted: bool,
}

/// What came out of the module and has not been taken.
#[derive(Default)]
struct Mailbox {
    waiting: Mutex<Waiting>,
    /// Told when a page or the module's end is put out ([`Module::wait_for_frame`]).
    arrived: Condvar,
    /// The application has been woken and has not taken what is waiting yet.
    woken: AtomicBool,
    /// How many pages the module has made ([`Module::renders`]).
    renders: AtomicU64,
    /// Whether the calls into the script are timed ([`Module::time_calls`]), and how many times that
    /// was said: a call that began under another saying is not told of.
    timing: AtomicBool,
    timing_said: AtomicU64,
    /// How many times the module read the clock to time a call: what a test counts.
    #[cfg(test)]
    clock_reads: AtomicU64,
    /// Cuts the call the module is in, once the application lets the module go
    /// ([`Runner::interrupter`]).
    interrupt: Mutex<Option<Box<dyn Fn() + Send + Sync>>>,
}

#[derive(Default)]
struct Waiting {
    frame: Option<Frame>,
    /// The size the waiting page was made for.
    frame_size: Option<Size>,
    replies: Vec<Answer>,
    sent: Vec<String>,
    asks: Vec<ScrollTo>,
    /// The calls into the script that were timed, in order, until they are taken.
    calls: Vec<Call>,
    closed: Option<Fault>,
    /// The earliest time the page asked to be woken at and has not been, on render's clock.
    wake: Option<f64>,
    /// The last mark of the application's ([`Module::flush`]) the module has come to, with all it
    /// was told before it done and put out.
    reached: u64,
    /// How many of the commands the application posted the module has done, and put out what came
    /// of them ([`Module::idle`]).
    handled: u64,
}

/// How many timed calls the module keeps for the application to take, at most.
const CALLS_KEPT: usize = 4096;

/// What the application takes from the mailbox.
#[derive(Debug, Default, PartialEq)]
pub struct Update {
    /// The newest page since the last taking, if there is one.
    pub frame: Option<Frame>,
    /// What the module said to the events it was told, in order.
    pub replies: Vec<Answer>,
    /// What the module said to its program, in order: JSON objects, as written, not read.
    pub sent: Vec<String>,
    /// The boxes the module asked to be scrolled, in order: the application does them before it
    /// next lays the page out ([`pencere_view::Scrolls::ask`]).
    pub asks: Vec<ScrollTo>,
    /// The calls into the page's script since the last taking, in order, and how long each took:
    /// none while the calls are not timed ([`Module::time_calls`]).
    pub calls: Vec<Call>,
    /// Why the module is gone, once it is. Told again on every taking after.
    pub closed: Option<Fault>,
    /// The time the page asked to be woken at, seconds on the clock `render` is given: of all the
    /// times its replies and its frames asked since it was last woken, the earliest (one part of a
    /// page does not put off what another asked). Told on every taking while it stands, none once
    /// the page is woken or gone. The application arms one wakeup for it and, at the first frame
    /// at or after it, wakes the page ([`Module::wake`]).
    pub wake: Option<f64>,
}

/// A page module, on its thread.
pub struct Module {
    commands: Sender<Command>,
    mailbox: Arc<Mailbox>,
    /// The last mark posted ([`Module::flush`]).
    marks: AtomicU64,
    /// How many commands the application has posted ([`Module::idle`]).
    posted: AtomicU64,
}

impl Module {
    /// Starts a module made by `make` on a thread of its own, and returns at once. `make` runs
    /// on that thread (compiling a component is slow); if it fails, the module is closed with
    /// the failure. `wake` is called, from the module's thread, when something is waiting to be
    /// taken ([`Module::poll`]): it hops to wherever the application listens and returns.
    pub fn spawn<R: Runner>(
        make: impl FnOnce() -> Result<R, Fault> + Send + 'static,
        program: Arc<dyn Program>,
        wake: impl Fn() + Send + Sync + 'static,
    ) -> Self {
        let (commands, inbox) = channel();
        let mailbox = Arc::new(Mailbox::default());
        let posting = Arc::clone(&mailbox);
        let spawned = std::thread::Builder::new()
            .name("view-module".into())
            .spawn(move || {
                let post = Post {
                    mailbox: &posting,
                    wake: &wake,
                };
                let outcome =
                    catch_unwind(AssertUnwindSafe(|| serve(make, &*program, &inbox, &post)));
                let ended = match outcome {
                    Ok(Ok(())) => return,
                    Ok(Err(fault)) => fault,
                    Err(_) => Fault::Trap("the host side of the module failed".into()),
                };
                post.close(ended);
            });
        if spawned.is_err() {
            mailbox.close_without_wake(Fault::Load("could not start a thread".into()));
        }
        Self {
            commands,
            mailbox,
            marks: AtomicU64::new(0),
            posted: AtomicU64::new(0),
        }
    }

    /// Posts `command` to the module, counted ([`Module::idle`]).
    fn post(&self, command: Command) {
        self.posted.fetch_add(1, Ordering::SeqCst);
        let _ = self.commands.send(command);
    }

    /// Starts the interpreter on `script` under
    /// `limits`, for `program`: the same sandbox, the same terms.
    pub fn from_script(
        script: Script,
        limits: ModuleLimits,
        program: Arc<dyn Program>,
        wake: impl Fn() + Send + Sync + 'static,
    ) -> Self {
        let held = Arc::clone(&program);
        Self::spawn(
            move || World::load_script(script, limits, held),
            program,
            wake,
        )
    }

    /// Asks for the page for a viewport of `size` points at `now` seconds. Returns at once;
    /// the page comes with the next taking.
    pub fn render(&self, size: Size, now: f64, reduce_motion: bool) {
        self.post(Command::Render {
            size,
            now,
            reduce_motion,
        });
    }

    /// Tells the module what the person did. Returns at once.
    ///
    /// An address dropped on the page ([`Event::LinkDropped`]) is told only if it is a link a page
    /// may open, `http` or `https` as the `link` of a reply is ([`pencere_wire::link::is_openable`]):
    /// any other is left, as the host is to leave it (the page is not told).
    pub fn event(&self, event: Event) {
        if let Event::LinkDropped { url, .. } = &event
            && !pencere_wire::link::is_openable(url)
        {
            return;
        }
        self.post(Command::Event(event, None));
    }

    /// Tells the module what the editors said of themselves after one act, as one command: the
    /// events are handled in order and each is answered, but the page is made once, after the last
    /// (it is the page for all of them), where each told on its own could be made for the first
    /// before the module took the second. They have nothing of the page last made to read:
    /// an event that does is told with [`Module::event`]. Returns at once.
    pub fn party(&self, events: Vec<Event>) {
        debug_assert!(
            events
                .iter()
                .all(|event| !matches!(event, Event::Input(_) | Event::LinkDropped { .. })),
            "what the person did, and an address dropped (which `event` sifts), is told alone: {events:?}"
        );
        if !events.is_empty() {
            self.post(Command::Party(events));
        }
    }

    /// Tells the module an event that a key did: the command the page bound `key` (held with
    /// `mods`) to. The page is told the command and nothing of the key, as for [`Module::event`], but
    /// the key says whose word the pasteboard has in the answer: a command the person asked for
    /// from the host's list is the person's, one a key did only when the key is the system's copy or
    /// cut ([`copy_key`]); the page chose what any other key does. Returns at once.
    pub fn event_by_key(&self, event: Event, key: pencere_view::Key, mods: pencere_view::Mods) {
        self.post(Command::Event(event, Some(copy_key(key, mods))));
    }

    /// Tells the module what its program said (a JSON object, as written). Returns at once, and
    /// never waits: the caller is the application's thread. What the program says is held to
    /// what the module takes by the application, which stops reading the program's output
    /// while the module has not taken the last of it ([`Program::taken`]) — this queue is as
    /// long as that leaves it.
    pub fn message(&self, text: String) {
        self.post(Command::Message(text));
    }

    /// Tells the module the program has read enough for it to say what it was told *full* to
    /// ([`Program::may_say`]). Returns at once.
    pub fn room(&self) {
        self.post(Command::Room);
    }

    /// Wakes the page: the application is at a frame of the time `now` (on the clock it gives
    /// `render`), at or after the time the page asked to be woken at ([`Update::wake`]). The page
    /// is told [`Event::Wake`] and its reply comes as any other does. Returns at once.
    ///
    /// The application calls it from the frame, before it asks for the frame's page, so that a
    /// page that asks to be woken again at once (`wake` 0, a reading that goes on) is woken once a
    /// frame and no more, as a page that is `animating` is drawn. A wake before the time asked,
    /// when nothing is asked, or at a time no later than the last wake's (a second in the same
    /// frame) is passed over; of wakes that wait while the module is busy, the newest is the one.
    pub fn wake(&self, now: f64) {
        self.post(Command::Wake(now));
    }

    /// Hands the module the text of each of the page's editors as it is now
    /// (`pencere_editor::Editors::snapshots`), for it to read at once when it asks. Posted before
    /// the events that tell of the versions it is of, it is what the module reads when it is told
    /// of them. Returns at once.
    pub fn texts(&self, texts: Vec<(Id, Arc<dyn TextSnapshot>)>) {
        self.post(Command::Texts(texts));
    }

    /// Tells the module the page was laid out as `laid`: it may ask of it from now on, and is
    /// asked to bring what depends on it back within it.
    pub fn lay_out(&self, laid: Arc<Laid>) {
        self.post(Command::Laid(laid));
        self.post(Command::Settle);
    }

    /// Waits until a page made for `size` that the application has not taken is put out, the
    /// module is gone, or `within` has passed; whether such a page is waiting then. For the one
    /// moment a host had better wait a little than draw a page made for another size: the pane
    /// was resized, and a page laid out for the size it was would be drawn for a frame before the
    /// one for its new size comes. A page made for the size it was (one the module made again for
    /// a hover just before) does not end the wait. The wait is held to `within`, so a page that is
    /// slow costs that and no more.
    pub fn wait_for_frame(&self, size: Size, within: Duration) -> bool {
        let waiting = self
            .mailbox
            .waiting
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let made_for =
            |waiting: &Waiting| waiting.frame.is_some() && waiting.frame_size == Some(size);
        let (waiting, _) = self
            .mailbox
            .arrived
            .wait_timeout_while(waiting, within, |waiting| {
                !made_for(waiting) && waiting.closed.is_none()
            })
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        made_for(&waiting)
    }

    /// Times, from now on, each call into the page's script (a page made, an event, a message): the
    /// application takes them with what else the module put out ([`Update::calls`]). Off, which it is
    /// to begin with, the clock is not read and nothing is kept.
    pub fn time_calls(&self, on: bool) {
        // Under the lock a call is put down under, so that one that is running when this is said is
        // either put down before it (and gone with the rest) or not at all.
        let mut waiting = self
            .mailbox
            .waiting
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        self.mailbox.timing_said.fetch_add(1, Ordering::Relaxed);
        self.mailbox.timing.store(on, Ordering::Relaxed);
        waiting.calls.clear();
    }

    /// How many times the clock was read to time a call: none while the calls are not timed.
    #[cfg(test)]
    pub(crate) fn clock_reads(&self) -> u64 {
        self.mailbox.clock_reads.load(Ordering::Relaxed)
    }

    /// How many pages the module has made since it started: each time it asked its page for one,
    /// whether the application took it or a newer one took its place.
    pub fn renders(&self) -> u64 {
        self.mailbox.renders.load(Ordering::Relaxed)
    }

    /// Waits until the module has done everything posted to it before this call, and put out what
    /// came of it (the page an event or the program's words made it make again included), the
    /// module is gone, or `within` has passed; whether it came to that within the time.
    ///
    /// **Not for an application's frame**, which never waits for a module: for a host that drives
    /// a page by hand and wants to know it has said all it will say to what it was told — a test, a
    /// picture of the page — with no guess at how long that takes. What the module was told after
    /// this call, and what it does by itself after (nothing: a module only answers), is not waited
    /// for. What it put out is taken as ever ([`Module::poll`]).
    pub fn flush(&self, within: Duration) -> bool {
        let mark = self.marks.fetch_add(1, Ordering::SeqCst).saturating_add(1);
        self.post(Command::Mark(mark));
        let waiting = self
            .mailbox
            .waiting
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let (waiting, _) = self
            .mailbox
            .arrived
            .wait_timeout_while(waiting, within, |waiting| {
                waiting.reached < mark && waiting.closed.is_none()
            })
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        waiting.reached >= mark || waiting.closed.is_some()
    }

    /// Whether the module has nothing left to do of what it was told: every command posted to it
    /// is done and what came of it is out, waiting to be taken ([`Module::poll`]), or the module is
    /// gone. Never waits: [`Module::flush`] is for a host that waits, this is for one that looks.
    /// Ask before taking, and what was out when it said yes is in what is taken.
    pub fn idle(&self) -> bool {
        let waiting = self
            .mailbox
            .waiting
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        waiting.closed.is_some() || self.posted.load(Ordering::SeqCst) <= waiting.handled
    }

    /// Takes what the module has put out since the last taking. Never waits.
    pub fn poll(&self) -> Update {
        // Before the taking, so that what is posted while it happens wakes the application again.
        self.mailbox.woken.store(false, Ordering::SeqCst);
        let mut waiting = self
            .mailbox
            .waiting
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        Update {
            frame: waiting.frame.take(),
            replies: std::mem::take(&mut waiting.replies),
            sent: std::mem::take(&mut waiting.sent),
            asks: std::mem::take(&mut waiting.asks),
            calls: std::mem::take(&mut waiting.calls),
            closed: waiting.closed.clone(),
            wake: waiting.wake,
        }
    }
}

impl Drop for Module {
    fn drop(&mut self) {
        let _ = self.commands.send(Command::Stop);
        // The stop is read between calls: a call that is running is cut short, not waited for to
        // the end of its time.
        if let Some(interrupt) = self
            .mailbox
            .interrupt
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .as_ref()
        {
            interrupt();
        }
    }
}

impl Mailbox {
    fn close_without_wake(&self, fault: Fault) {
        let mut waiting = self
            .waiting
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        waiting.closed.get_or_insert(fault);
        // A page that is gone is woken for nothing.
        waiting.wake = None;
    }
}

/// The module's side of the mailbox: puts out, wakes.
struct Post<'a> {
    mailbox: &'a Mailbox,
    wake: &'a dyn Fn(),
}

impl Post<'_> {
    /// The page, made by `runner`: counted.
    fn render<R: Runner>(
        &self,
        runner: &mut R,
        size: Size,
        now: f64,
        reduce_motion: bool,
    ) -> Result<Frame, Fault> {
        self.mailbox.renders.fetch_add(1, Ordering::Relaxed);
        self.timed(CallKind::Render, || runner.render(size, now, reduce_motion))
    }

    /// `call`, a call into the page's script, timed where the application asked for it
    /// ([`Module::time_calls`]): the clock is read only then.
    fn timed<T>(&self, kind: CallKind, call: impl FnOnce() -> T) -> T {
        if !self.mailbox.timing.load(Ordering::Relaxed) {
            return call();
        }
        #[cfg(test)]
        self.mailbox.clock_reads.fetch_add(1, Ordering::Relaxed);
        let said = self.mailbox.timing_said.load(Ordering::Relaxed);
        let began = Instant::now();
        let result = call();
        let took = began.elapsed();
        let mut waiting = self
            .mailbox
            .waiting
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        // Not one that began before the application said otherwise: it is not what it asked for.
        if self.mailbox.timing_said.load(Ordering::Relaxed) == said {
            // A page that is never taken from does not make the module keep every call it ever
            // made: the oldest go.
            if waiting.calls.len() >= CALLS_KEPT {
                waiting.calls.remove(0);
            }
            waiting.calls.push(Call { kind, took });
        }
        result
    }

    fn put(&self, frame: Option<(Frame, Size)>, answer: Option<Answer>) {
        self.put_all(frame, answer.into_iter().collect());
    }

    /// The page and the answers that came with it, as one: the application is woken for all of
    /// them, and takes them together.
    fn put_all(&self, frame: Option<(Frame, Size)>, answers: Vec<Answer>) {
        {
            let mut waiting = self
                .mailbox
                .waiting
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            if let Some((frame, size)) = frame {
                waiting.frame = Some(frame);
                waiting.frame_size = Some(size);
                self.mailbox.arrived.notify_all();
            }
            waiting.replies.extend(answers);
        }
        self.wake();
    }

    /// What the module said to its program: kept in order, and the application woken.
    /// What the module said to its program, and the boxes it asked to be scrolled.
    fn say(&self, sent: Vec<String>, asks: Vec<ScrollTo>) {
        if sent.is_empty() && asks.is_empty() {
            return;
        }
        {
            let mut waiting = self
                .mailbox
                .waiting
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            waiting.sent.extend(sent);
            waiting.asks.extend(asks);
        }
        self.wake();
    }

    fn close(&self, fault: Fault) {
        self.mailbox.close_without_wake(fault);
        self.mailbox.arrived.notify_all();
        self.wake();
    }

    /// The page asked to be woken at `due` (render's clock): the earliest of what it asked
    /// stands, and the application is told when that changes, though nothing else came of what
    /// asked it.
    fn ask_wake(&self, due: f64) {
        let earlier = {
            let mut waiting = self
                .mailbox
                .waiting
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            let earlier = waiting.wake.is_none_or(|asked| due < asked);
            if earlier {
                waiting.wake = Some(due);
            }
            earlier
        };
        if earlier {
            self.wake();
        }
    }

    /// Whether the page is to be woken at `now`: it asked for a time no later. That wake is
    /// gone then; what the page asks after it is asked anew.
    fn take_wake(&self, now: f64) -> bool {
        let mut waiting = self
            .mailbox
            .waiting
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let due = waiting.wake.is_some_and(|asked| asked <= now);
        if due {
            waiting.wake = None;
        }
        due
    }

    /// The module has done `count` more of the commands it was posted, and put out what came of
    /// them ([`Module::idle`]).
    fn handled(&self, count: u64) {
        let mut waiting = self
            .mailbox
            .waiting
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        waiting.handled = waiting.handled.saturating_add(count);
    }

    /// The module has come to the application's `mark`, with all it was told before it done: the
    /// application that waits for it is told ([`Module::flush`]). Nothing is woken: what came of
    /// it woke the application as it came.
    fn reached(&self, mark: u64) {
        let mut waiting = self
            .mailbox
            .waiting
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        waiting.reached = waiting.reached.max(mark);
        self.mailbox.arrived.notify_all();
    }

    /// Once per taking: a wake that is already on its way covers what is posted after it.
    fn wake(&self) {
        if !self.mailbox.woken.swap(true, Ordering::SeqCst) {
            (self.wake)();
        }
    }
}

/// What the page was last made for, and when. A page the module makes again by itself is made
/// for the same viewport. What the person did is answered at the time the page was last made for,
/// the one the person saw; what the program said, at the time that has passed since — a program
/// speaks on its own clock, long after any frame, and a page that tells the time by `now` (how
/// long ago a reading came) is not handed the time of a frame long gone. The page that was made
/// for what the program said is made for a time, and what follows it is made for that time or a
/// later one.
#[derive(Clone, Copy)]
struct Asked {
    size: Size,
    now: f64,
    reduce_motion: bool,
    at: Instant,
}

impl Asked {
    /// The time on the application's clock now: its own reading if it has a clock to read
    /// ([`Program::now`]), otherwise the time it gave for the frame and what the system's clock
    /// says has passed since. Never earlier than the frame.
    fn since(&self, program: &dyn Program) -> f64 {
        program
            .now()
            .filter(|now| now.is_finite())
            .unwrap_or_else(|| self.now + self.at.elapsed().as_secs_f64())
            .max(self.now)
    }
}

/// The time on the application's clock now, as far as the module can tell (the time of the
/// last frame and what passed since, or the application's own reading): what the seconds a page
/// asks to be woken in are counted from. None before any frame where the application has no clock.
fn clock(last: Option<Asked>, program: &dyn Program) -> Option<f64> {
    last.map(|asked| asked.since(program))
        .or_else(|| program.now().filter(|now| now.is_finite()))
}

/// What the module keeps of the page's wakes besides the time asked ([`Post::ask_wake`]).
#[derive(Default)]
struct Wakes {
    /// The time of the last wake the page was told: a wake at that time or before it (a second
    /// in the same frame) is passed over.
    told: Option<f64>,
    /// The fewest seconds asked while there was no time to count them from (no frame yet, no
    /// clock of the application's): counted from the first frame's time.
    unplaced: Option<f64>,
}

impl Wakes {
    /// The page asked to be woken `seconds` after `now`, the time it asked at.
    fn ask(&mut self, seconds: Option<f64>, now: Option<f64>, post: &Post<'_>) {
        let Some(seconds) = seconds else {
            return;
        };
        match now {
            // A time so far off that it is past what a clock can say is never.
            Some(now) if (now + seconds).is_finite() => post.ask_wake(now + seconds),
            Some(_) => {}
            None => {
                self.unplaced = Some(self.unplaced.map_or(seconds, |kept| kept.min(seconds)));
            }
        }
    }

    /// A reply, with the wake it asks taken out of it and kept.
    fn reply(&mut self, mut reply: Reply, now: Option<f64>, post: &Post<'_>) -> Reply {
        self.ask(reply.wake.take(), now, post);
        reply
    }

    /// A page, with the wake it asks taken out of it and kept.
    fn frame(&mut self, mut frame: Frame, now: Option<f64>, post: &Post<'_>) -> Frame {
        self.ask(frame.wake.take(), now, post);
        frame
    }

    /// The first frame's time has come: what was asked before there was one is counted from it.
    fn place(&mut self, now: f64, post: &Post<'_>) {
        let seconds = self.unplaced.take();
        self.ask(seconds, Some(now), post);
    }
}

/// The module's life: made, then asked until it is stopped or gone.
fn serve<R: Runner>(
    make: impl FnOnce() -> Result<R, Fault>,
    program: &dyn Program,
    inbox: &Receiver<Command>,
    post: &Post<'_>,
) -> Result<(), Fault> {
    let mut runner = make()?;
    *post
        .mailbox
        .interrupt
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner) = runner.interrupter();
    let result = run(&mut runner, program, inbox, post);
    if result.is_err() {
        // What the page said to its program before the call that failed ended is said now, as the
        // module's contract has it (the application "will carry it to the program"): the line a
        // page printed just before its error is the one a person looks for. The module is closed
        // after it.
        post.say(runner.take_sent(), Vec::new());
    }
    result
}

/// The commands the module is given, until it is stopped or one of them fails.
fn run<R: Runner>(
    runner: &mut R,
    program: &dyn Program,
    inbox: &Receiver<Command>,
    post: &Post<'_>,
) -> Result<(), Fault> {
    // What the page was last made for: what an event that changed it makes it again for.
    let mut last: Option<Asked> = None;
    // How many times in a row a settle has asked for the page again without anyone else asking
    // for anything: a module that always wants another page does not make an endless chain of them.
    let mut settled = 0_u8;
    // What the page asked of its wakes.
    let mut wakes = Wakes::default();
    // The module is up: the application hears of it with the first page.
    loop {
        let Ok(first) = inbox.recv() else {
            return Ok(());
        };
        let mut batch = vec![first];
        while let Ok(more) = inbox.try_recv() {
            batch.push(more);
        }
        // As many as were posted: a party that is unfolded below is one command.
        let received = u64::try_from(batch.len()).unwrap_or(u64::MAX);
        let (batch, partial) = unfold(batch);
        // The program said something that changed the page: one page for all it said in this
        // batch, made after the last of it (a program that pushes fast does not make the
        // module build a page for every push).
        let mut owed = false;
        // A settle changed the page, and nothing after it in the batch has made it again yet.
        let mut resettled = false;
        // What the wheel turns that were run into the next one came to, points across and down.
        let mut wheel = (0.0_f32, 0.0_f32);
        // And what the pinches and rotations that were: the factor they made, the degrees they turned.
        let mut pinch = (1.0_f32, 0.0_f32);
        // And the boxes scrolled, of a run of them that was.
        let mut scrolled: Vec<Scrolled> = Vec::new();
        // The last mark of the application's in the batch: come to once the batch is done.
        let mut marked = None;
        // An event of what the editors said in one act asked for the page, and the last of them
        // has not been handled yet.
        let mut party_wants = false;
        // What the events of such an act answered, until the last of them is.
        let mut answers: Vec<Answer> = Vec::new();
        for (at, command) in batch.iter().enumerate() {
            let later = batch.get(at + 1..).unwrap_or_default();
            match command {
                Command::Stop => return Ok(()),
                // Laid out as its events before the commands are gone through.
                Command::Party(_) => {}
                Command::Mark(mark) => marked = Some(*mark),
                Command::Laid(laid) => runner.lay_out(Arc::clone(laid)),
                Command::Texts(texts) => runner.texts(texts.clone()),
                // Only the newest of the pages asked for is made.
                Command::Render { .. } if later.iter().any(is_render) => {}
                Command::Render {
                    size,
                    now,
                    reduce_motion,
                } => {
                    // What the page is made for again, by an event or by what its program said,
                    // is a time that only rises: a page that tells how long ago something was
                    // (by `now`) is not handed an earlier time than one it has already seen,
                    // whichever of the application's frame and its own reading of the clock was
                    // behind the other. The frame itself is made for the time it was asked for.
                    let kept = last.map_or(*now, |before| before.now);
                    let asked = Asked {
                        size: *size,
                        now: if now.is_finite() { now.max(kept) } else { kept },
                        reduce_motion: *reduce_motion,
                        at: Instant::now(),
                    };
                    last = Some(asked);
                    wakes.place(asked.now, post);
                    settled = 0;
                    resettled = false;
                    let frame = post.render(runner, *size, *now, *reduce_motion)?;
                    let frame = wakes.frame(frame, clock(last, program), post);
                    post.say(runner.take_sent(), runner.take_asks());
                    post.put(Some((frame, *size)), None);
                }
                Command::Settle if later.iter().any(|c| matches!(c, Command::Settle)) => {}
                Command::Settle => {
                    // The page it changed is made after the rest of the batch, not here: what the
                    // program said or a key that came as the page was laid out makes it again too,
                    // and that page is this one.
                    if post.timed(CallKind::Settle, || runner.settle())?
                        && settled < SETTLES
                        && last.is_some()
                    {
                        settled += 1;
                        resettled = true;
                    }
                    post.say(runner.take_sent(), runner.take_asks());
                }
                // A run of pointer moves is the last of them.
                Command::Event(Event::Input(Input::Move { .. }), _)
                    if matches!(
                        later.first(),
                        Some(Command::Event(Event::Input(Input::Move { .. }), _))
                    ) => {}
                // A run of wheel turns of one gesture over one point is one turn by all of them: a
                // page slower to make than the wheel turns does not fall behind it, a page for each
                // turn. The pinches and the rotations that the fingers move are one the same way
                // (a factor of all of them, a turn by all of them), their beginning and their end
                // never.
                Command::Event(Event::Input(input), _)
                    if matches!(
                        later.first(),
                        Some(Command::Event(Event::Input(next), _)) if runs_into(input, next)
                    ) =>
                {
                    match *input {
                        Input::Scroll { dx, dy, .. } => wheel = (wheel.0 + dx, wheel.1 + dy),
                        Input::Magnify { by, .. } => pinch.0 *= 1.0 + by,
                        Input::Rotate { degrees, .. } => pinch.1 += degrees,
                        _ => {}
                    }
                }
                // A run of the boxes the application scrolled is where they stand after the last.
                Command::Event(Event::Scrolled(boxes), _)
                    if matches!(later.first(), Some(Command::Event(Event::Scrolled(_), _))) =>
                {
                    scrolled.extend(boxes.iter().copied());
                }
                Command::Event(event, by_key) => {
                    settled = 0;
                    let event = match event {
                        Event::Scrolled(boxes) => {
                            let mut all = std::mem::take(&mut scrolled);
                            all.extend(boxes.iter().copied());
                            Event::Scrolled(newest_of_each(all))
                        }
                        Event::Input(Input::Scroll {
                            at,
                            dx,
                            dy,
                            phase,
                            precise,
                            mods,
                        }) => {
                            let (before_x, before_y) = std::mem::take(&mut wheel);
                            Event::Input(Input::Scroll {
                                at: *at,
                                dx: before_x + dx,
                                dy: before_y + dy,
                                phase: *phase,
                                precise: *precise,
                                mods: *mods,
                            })
                        }
                        Event::Input(Input::Magnify {
                            at,
                            by,
                            phase,
                            mods,
                        }) => {
                            let (factor, _) = std::mem::replace(&mut pinch, (1.0, 0.0));
                            Event::Input(Input::Magnify {
                                at: *at,
                                by: factor * (1.0 + by) - 1.0,
                                phase: *phase,
                                mods: *mods,
                            })
                        }
                        Event::Input(Input::Rotate {
                            at,
                            degrees,
                            phase,
                            mods,
                        }) => {
                            let (_, before) = std::mem::replace(&mut pinch, (1.0, 0.0));
                            Event::Input(Input::Rotate {
                                at: *at,
                                degrees: before + degrees,
                                phase: *phase,
                                mods: *mods,
                            })
                        }
                        event => event.clone(),
                    };
                    let mut reply = post.timed(CallKind::Event, || runner.handle(event.clone()))?;
                    // A panel and a menu only for what the person did (Panel::follows): a page
                    // that asked for one in its answer to the pointer moving is passed over. The
                    // host is told whether it was the person's word for the pasteboard
                    // (`Answer::person`), for what only the person may ask of it.
                    if !Panel::follows(&event) {
                        reply.panel = None;
                        reply.menu = None;
                    }
                    // A Paste line in a menu is on only where the person pressed the right button
                    // ([`Menu::for_event`]): it reads the pasteboard when it is picked, and a key
                    // or a click that was not for a menu has not asked for that.
                    if let Some(menu) = &mut reply.menu {
                        menu.for_event(&event);
                    }
                    let person = by_person(&event, *by_key);
                    let acted = Panel::follows(&event);
                    let reply = wakes.reply(reply, clock(last, program), post);
                    post.say(runner.take_sent(), runner.take_asks());
                    // Of what the editors said of themselves in one act, the page is made once, for
                    // the last: what the first changed it is for the last to show.
                    let unfinished = partial.get(at).copied().unwrap_or(false);
                    // Taken whatever this one says: what a party asked for is for the page it is the
                    // last of, not for what follows it.
                    let party_asked = std::mem::take(&mut party_wants);
                    let wants = reply.redraw || party_asked;
                    let frame = match (wants, last) {
                        // The same key again is what it handles next (one held down, or pressed
                        // over and over, faster than the page is made): the page is made once, after
                        // the last of the run, as it is for what the program says.
                        (true, Some(_)) if repeated_key(&event, later) => {
                            owed = true;
                            None
                        }
                        (true, Some(_)) if unfinished => {
                            party_wants = true;
                            None
                        }
                        (true, Some(asked)) => {
                            // This page is what the events before it changed too, and a settle.
                            owed = false;
                            resettled = false;
                            let frame =
                                post.render(runner, asked.size, asked.now, asked.reduce_motion)?;
                            let frame = wakes.frame(frame, clock(last, program), post);
                            post.say(runner.take_sent(), runner.take_asks());
                            Some((frame, asked.size))
                        }
                        _ => None,
                    };
                    // The pointer over an editor is the pointer's too: the shape a page asks for
                    // there is taken, or the one it asked for beside the editor (a divider's) stays.
                    let pointer = matches!(
                        event,
                        Event::Input(
                            Input::Move { .. }
                                | Input::Leave
                                | Input::Press { .. }
                                | Input::Release { .. }
                                | Input::Extra { .. }
                                | Input::Scroll { .. }
                                | Input::Magnify { .. }
                                | Input::SmartMagnify { .. }
                                | Input::Rotate { .. }
                                | Input::Swipe { .. }
                                | Input::Pressure { .. }
                        ) | Event::Pointer { .. }
                    );
                    answers.push(Answer {
                        reply,
                        pointer,
                        person,
                        acted,
                    });
                    // The answers of a party go out with its page: a reply may ask for what only
                    // that page has (a field, an editor), and the application reads them with it.
                    if !unfinished {
                        post.put_all(frame, std::mem::take(&mut answers));
                    }
                }
                Command::Message(text) => {
                    settled = 0;
                    let reply = post.timed(CallKind::Message, || runner.message(text.clone()))?;
                    let reply = wakes.reply(reply, clock(last, program), post);
                    // Taken: the program may say more. After the page was told, and not for a
                    // page that failed on it (the view is over, and the application lets go
                    // of what it counted).
                    program.taken(unescaped_len(text));
                    post.say(runner.take_sent(), runner.take_asks());
                    owed |= answered(reply, post);
                }
                Command::Room => {
                    settled = 0;
                    let reply = post.timed(CallKind::Room, || runner.room())?;
                    let reply = wakes.reply(reply, clock(last, program), post);
                    post.say(runner.take_sent(), runner.take_asks());
                    owed |= answered(reply, post);
                }
                // Of the wakes that waited, the newest: the frame the application is at.
                Command::Wake(_) if later.iter().any(|c| matches!(c, Command::Wake(_))) => {}
                Command::Wake(now) => {
                    let now = *now;
                    // Not a time; a second wake in the frame of the last; nothing asked, or not
                    // yet: passed over, and what was asked stays asked.
                    if !now.is_finite()
                        || wakes.told.is_some_and(|told| now <= told)
                        || !post.take_wake(now)
                    {
                        continue;
                    }
                    wakes.told = Some(now);
                    settled = 0;
                    // The page is at the time of the wake: drawn again for what it did, it is
                    // drawn for that time, not for the last frame's.
                    if let Some(asked) = last
                        && now > asked.now
                    {
                        last = Some(Asked {
                            now,
                            at: Instant::now(),
                            ..asked
                        });
                    }
                    let reply =
                        post.timed(CallKind::Event, || runner.handle(Event::Wake { now }))?;
                    // What it asks next is counted from the time it was told, as it counts.
                    let reply = wakes.reply(reply, Some(now), post);
                    post.say(runner.take_sent(), runner.take_asks());
                    owed |= answered(reply, post);
                }
            }
        }
        if owed && let Some(asked) = last {
            let now = asked.since(program);
            let frame = post.render(runner, asked.size, now, asked.reduce_motion)?;
            // The page was made for `now`: what it is made again for next (a hover, a key) is no
            // earlier, and the time that passes from here is counted from here.
            last = Some(Asked {
                now,
                at: Instant::now(),
                ..asked
            });
            let frame = wakes.frame(frame, Some(now), post);
            post.say(runner.take_sent(), runner.take_asks());
            post.put(Some((frame, asked.size)), None);
        } else if resettled && let Some(asked) = last {
            // Nothing else made the page: it is made for the settle, at the time it was made for
            // last (the same frame, laid out again).
            let frame = post.render(runner, asked.size, asked.now, asked.reduce_motion)?;
            let frame = wakes.frame(frame, clock(last, program), post);
            post.say(runner.take_sent(), runner.take_asks());
            post.put(Some((frame, asked.size)), None);
        }
        // After the page the batch owed: what came of everything before the mark is out. The count
        // goes first: whoever a mark wakes asks whether the module is idle, and the answer is to
        // be yes.
        post.handled(received);
        if let Some(mark) = marked {
            post.reached(mark);
        }
    }
}

/// The commands of a batch with each [`Command::Party`] laid out as the events it holds, and for
/// each command whether it is one of a party that is not the last of it: what the page is not made
/// for yet.
fn unfold(batch: Vec<Command>) -> (Vec<Command>, Vec<bool>) {
    if !batch.iter().any(|c| matches!(c, Command::Party(_))) {
        let unfinished = vec![false; batch.len()];
        return (batch, unfinished);
    }
    let mut commands = Vec::with_capacity(batch.len());
    let mut unfinished = Vec::with_capacity(batch.len());
    for command in batch {
        match command {
            Command::Party(events) => {
                let count = events.len();
                for (index, event) in events.into_iter().enumerate() {
                    commands.push(Command::Event(event, None));
                    unfinished.push(index + 1 < count);
                }
            }
            other => {
                commands.push(other);
                unfinished.push(false);
            }
        }
    }
    (commands, unfinished)
}

/// Whether `event` is a key that moves through what the page shows (an arrow, a page key, home or
/// end, with no chord) and the next event `later` holds to handle is that key again: one held
/// down, or pressed over and over faster than the page is made. Each is handled in its turn; the
/// page is made for the last of them, as it is for a run of pointer moves or wheel turns. What comes
/// between them that is no event (a mark, the page laid out, the texts measured) is no reason to
/// make the page for the first. A key that does anything else (a tab, an enter, a letter) is made
/// the page for each time: what it asks of the page it may ask of what the one before made.
fn repeated_key(event: &Event, later: &[Command]) -> bool {
    let Event::Input(Input::Key { key, mods, .. }) = event else {
        return false;
    };
    if mods.control || mods.alt || mods.command {
        return false;
    }
    if !matches!(
        key,
        Key::Up
            | Key::Down
            | Key::Left
            | Key::Right
            | Key::PageUp
            | Key::PageDown
            | Key::Home
            | Key::End
    ) {
        return false;
    }
    let next = later.iter().find(|command| {
        !matches!(
            command,
            Command::Mark(_) | Command::Laid(_) | Command::Texts(_)
        )
    });
    matches!(
        next,
        Some(Command::Event(Event::Input(Input::Key { key: again, mods: held, .. }), _))
            if again == key && held == mods
    )
}

/// Each box once, where it stands last.
fn newest_of_each(boxes: Vec<Scrolled>) -> Vec<Scrolled> {
    let mut out: Vec<Scrolled> = Vec::with_capacity(boxes.len());
    for scrolled in boxes {
        if let Some(seen) = out.iter_mut().find(|seen| seen.id == scrolled.id) {
            *seen = scrolled;
        } else {
            out.push(scrolled);
        }
    }
    out
}

/// Whether `event` is the person's word for writing their pasteboard (`Answer::person`): the rule a
/// panel and a menu are shown by ([`Panel::follows`]), but for a key, which is so only when it is
/// the system's copy or cut ([`copy_key`]). A command is told from two sources: the host's list
/// (its menu, its palette), which is the person's, and a key the page bound to it (`by_key`: whether
/// that key is a copy or a cut), which is so only for those two.
fn by_person(event: &Event, by_key: Option<bool>) -> bool {
    match (event, by_key) {
        (Event::Input(Input::Key { key, mods, .. }), _) => copy_key(*key, *mods),
        (Event::Command(_), Some(copy)) => copy,
        (other, _) => Panel::follows(other),
    }
}

/// What the page said back to something the program did, or to a wake: whether it wants to be
/// drawn again (the page that follows the batch), and the rest of the reply (a menu, the keyboard,
/// the pasteboard, something to open, the size of its text, a vibration of the trackpad, sounds, the end), which is told now.
fn answered(mut reply: Reply, post: &Post<'_>) -> bool {
    let redraw = reply.redraw;
    // Nothing the person did: a panel or a menu asked for here is passed over. A menu is the
    // person's: a Paste line under a pointer they are not using, opened by a word of the program,
    // is a pasteboard read they did not ask for.
    reply.panel = None;
    reply.menu = None;
    // Whatever the reply asks of the host, it is posted: a page that hears its program puts what it
    // heard in a field or an editor (a file it read, a completion, the mark of a mistake), opens the
    // address it was sent, sends its browser to a server that came up, and a reply that only redraws
    // is the frame that follows.
    let asks = reply.close
        || reply.clear_selection
        || reply.keyboard.is_some()
        || reply.copy.is_some()
        || reply.open.is_some()
        || reply.text_size.is_some()
        || reply.haptic.is_some()
        || !reply.sound.is_empty()
        || !reply.diagnostics.is_empty()
        || !reply.fill.is_empty()
        || !reply.editor.is_empty()
        || !reply.browser.is_empty();
    if asks {
        post.put(
            None,
            Some(Answer {
                reply,
                pointer: false,
                person: false,
                acted: false,
            }),
        );
    }
    redraw
}

/// The most pages in a row a settle may ask for: the first settles what depends on the layout,
/// the second what the first changed — the way a page is laid out up to three times for a frame.
const SETTLES: u8 = 3;

/// Whether the input `input` is one of a run that `next` carries on, so that the page is told of
/// them as one: turns of the wheel of one gesture, over one point, with the same modifiers; the
/// moves of the fingers of a pinch, or of a rotation, with the same modifiers. A gesture's
/// beginning and its end are told as they were.
fn runs_into(input: &Input, next: &Input) -> bool {
    match (input, next) {
        (
            Input::Scroll {
                at,
                phase,
                precise,
                mods,
                ..
            },
            Input::Scroll {
                at: next_at,
                phase: next_phase,
                precise: next_precise,
                mods: next_mods,
                ..
            },
        ) => {
            at == next_at
                && phase == next_phase
                && precise == next_precise
                && mods == next_mods
                && !matches!(phase, Phase::Begin | Phase::Lift | Phase::Stop)
        }
        (
            Input::Magnify {
                phase: GesturePhase::Move,
                mods,
                ..
            },
            Input::Magnify {
                phase: GesturePhase::Move,
                mods: next_mods,
                ..
            },
        )
        | (
            Input::Rotate {
                phase: GesturePhase::Move,
                mods,
                ..
            },
            Input::Rotate {
                phase: GesturePhase::Move,
                mods: next_mods,
                ..
            },
        ) => mods == next_mods,
        _ => false,
    }
}

fn is_render(command: &Command) -> bool {
    matches!(command, Command::Render { .. })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sandbox::Unbounded;
    use pencere_view::{Button, Mods, Point, div, text};
    use std::sync::mpsc;
    use std::time::Duration;

    /// A module that is a few lines of Rust: it logs what it was asked and answers as it was told.
    struct Plain {
        log: Arc<Mutex<Vec<String>>>,
        /// Holds the first render until the test has queued what it wants queued.
        gate: Option<Receiver<()>>,
        fail_on: Option<&'static str>,
        settles: bool,
        said: bool,
        /// What it asks of its wakes: again this many seconds after it is woken, and once in the
        /// first page it makes.
        rewake: Option<f64>,
        frame_wake: Option<f64>,
    }

    /// The seconds a text or a message `wake N` asks to be woken in.
    fn asked_wake(text: &str) -> Option<f64> {
        text.strip_prefix("wake ")?.parse().ok()
    }

    impl Plain {
        fn note(&self, what: String) -> Result<(), Fault> {
            self.log.lock().unwrap().push(what.clone());
            if self.fail_on.is_some_and(|name| what.starts_with(name)) {
                return Err(Fault::Trap(format!("planned: {what}")));
            }
            Ok(())
        }
    }

    impl Runner for Plain {
        fn render(&mut self, size: Size, now: f64, _reduce: bool) -> Result<Frame, Fault> {
            if let Some(gate) = self.gate.take() {
                // Said before waiting, for a test that has to know the module is held.
                self.log.lock().unwrap().push("held".into());
                let _ = gate.recv();
            }
            self.note(format!("render {} {now}", size.w))?;
            Ok(Frame {
                root: div().child(text(format!("{now}"))),
                animating: false,
                wake_at: None,
                wake: self.frame_wake.take(),
            })
        }

        fn settle(&mut self) -> Result<bool, Fault> {
            self.note("settle".into())?;
            Ok(self.settles)
        }

        fn handle(&mut self, event: Event) -> Result<Reply, Fault> {
            self.note(format!("handle {event:?}"))?;
            Ok(match event {
                Event::Text { text, .. } if asked_wake(&text).is_some() => Reply {
                    wake: asked_wake(&text),
                    ..Reply::none()
                },
                Event::Text { .. } => Reply::redraw(),
                // A key changes what the page shows.
                Event::Input(Input::Key {
                    key: Key::Up | Key::Down | Key::Enter | Key::Character('x'),
                    ..
                }) => Reply::redraw(),
                // Woken, it draws again (to show the time it was woken at) and asks as it does.
                Event::Wake { .. } => Reply {
                    wake: self.rewake,
                    ..Reply::redraw()
                },
                _ => Reply::none(),
            })
        }

        fn lay_out(&mut self, _laid: Arc<Laid>) {
            let _ = self.note("laid".into());
        }

        fn message(&mut self, text: String) -> Result<Reply, Fault> {
            self.note(format!("message {text}"))?;
            Ok(if text.contains("redraw") {
                Reply::redraw()
            } else {
                Reply {
                    wake: asked_wake(&text),
                    ..Reply::none()
                }
            })
        }

        fn take_sent(&mut self) -> Vec<String> {
            let log = self.log.lock().unwrap();
            // A module that answers a message `ping` with a message of its own, once.
            if log.last().is_some_and(|last| last == "message ping") && !self.said {
                drop(log);
                self.said = true;
                return vec![r#"{"cancel":{"id":1}}"#.to_owned()];
            }
            Vec::new()
        }
    }

    struct Rig {
        module: Module,
        log: Arc<Mutex<Vec<String>>>,
        woken: Receiver<()>,
    }

    fn rig(gate: Option<Receiver<()>>, fail_on: Option<&'static str>, settles: bool) -> Rig {
        rig_for(Arc::new(Unbounded), gate, fail_on, settles)
    }

    fn rig_for(
        program: Arc<dyn Program>,
        gate: Option<Receiver<()>>,
        fail_on: Option<&'static str>,
        settles: bool,
    ) -> Rig {
        rig_waking(program, gate, None, None, (fail_on, settles))
    }

    /// A rig whose page asks to be woken `rewake` seconds after each wake, and `frame_wake` seconds
    /// after its first page.
    fn rig_waking(
        program: Arc<dyn Program>,
        gate: Option<Receiver<()>>,
        rewake: Option<f64>,
        frame_wake: Option<f64>,
        (fail_on, settles): (Option<&'static str>, bool),
    ) -> Rig {
        let log = Arc::new(Mutex::new(Vec::new()));
        let (told, woken) = mpsc::channel();
        let told = Mutex::new(told);
        let plain = Plain {
            log: Arc::clone(&log),
            gate,
            fail_on,
            settles,
            said: false,
            rewake,
            frame_wake,
        };
        let module = Module::spawn(
            move || Ok(plain),
            program,
            move || {
                let _ = told.lock().unwrap().send(());
            },
        );
        Rig { module, log, woken }
    }

    impl Rig {
        fn woken(&self) {
            self.woken
                .recv_timeout(Duration::from_secs(5))
                .expect("the application was woken");
        }

        fn log(&self) -> Vec<String> {
            self.log.lock().unwrap().clone()
        }
    }

    /// A program whose application keeps a clock that stands where the test puts it.
    struct Clocked(Mutex<Option<f64>>);

    impl Program for Clocked {
        fn may_say(&self, _bytes: usize) -> bool {
            true
        }

        fn taken(&self, _bytes: usize) {}

        fn now(&self) -> Option<f64> {
            *self.0.lock().unwrap()
        }
    }

    /// The time of the render `n` (counting from 1) in the log, once there is one.
    fn render_time(rig: &Rig, n: usize) -> f64 {
        let began = std::time::Instant::now();
        loop {
            let log = rig.log();
            let renders: Vec<&String> = log.iter().filter(|l| l.starts_with("render")).collect();
            if let Some(line) = renders.get(n - 1) {
                return line.rsplit(' ').next().unwrap().parse().unwrap();
            }
            assert!(
                began.elapsed() < Duration::from_secs(5),
                "no render {n}: {log:?}"
            );
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    #[test]
    fn a_page_made_again_for_what_its_program_said_is_made_for_the_time_on_the_application_s_clock()
    {
        // An application with a clock it can read says what it reads, whatever the system's
        // clock has done since the frame: the page's time is the application's.
        let clock = Arc::new(Clocked(Mutex::new(Some(40.0))));
        let rig = rig_for(clock.clone(), None, None, false);
        rig.module.render(Size::new(10.0, 10.0), 1.0, false);
        assert_eq!(render_time(&rig, 1), 1.0);
        rig.module.message("redraw".into());
        assert_eq!(render_time(&rig, 2), 40.0);

        // A clock that is behind the page's time, or is not a number, is not taken for one: the
        // page is never made for a time before one it was made for already, and a clock that says
        // nothing sensible is as good as none.
        *clock.0.lock().unwrap() = Some(0.5);
        rig.module.message("redraw".into());
        assert_eq!(render_time(&rig, 3), 40.0);
        *clock.0.lock().unwrap() = Some(f64::NAN);
        rig.module.message("redraw".into());
        let by_the_system = render_time(&rig, 4);
        assert!((40.0..70.0).contains(&by_the_system), "{by_the_system}");
    }

    #[test]
    fn the_page_is_not_made_for_an_earlier_time_by_what_the_person_does_after_it_was_made_for_the_program_s()
     {
        let clock = Arc::new(Clocked(Mutex::new(Some(40.0))));
        let rig = rig_for(clock, None, None, false);
        rig.module.render(Size::new(10.0, 10.0), 1.0, false);
        assert_eq!(render_time(&rig, 1), 1.0);
        rig.module.message("redraw".into());
        assert_eq!(render_time(&rig, 2), 40.0);
        // A hover that changes the page is answered at the time the page now stands at, not at
        // the time of the frame the person saw before the program spoke.
        rig.module.event(Event::Text {
            field: pencere_view::Id::named("field"),
            text: "a".into(),
        });
        assert_eq!(render_time(&rig, 3), 40.0);
        // A frame the application asks for is made for the time it says, and what follows it is
        // no earlier than the page has been.
        rig.module.render(Size::new(10.0, 10.0), 2.0, false);
        assert_eq!(render_time(&rig, 4), 2.0);
        rig.module.event(Event::Text {
            field: pencere_view::Id::named("field"),
            text: "b".into(),
        });
        assert_eq!(render_time(&rig, 5), 40.0);
    }

    #[test]
    fn what_the_program_said_is_given_back_as_the_protocol_counts_it() {
        struct Taken(Mutex<Vec<usize>>);
        impl Program for Taken {
            fn may_say(&self, _bytes: usize) -> bool {
                true
            }
            fn taken(&self, bytes: usize) {
                self.0.lock().unwrap().push(bytes);
            }
        }
        let program = Arc::new(Taken(Mutex::new(Vec::new())));
        let rig = rig_for(program.clone(), None, None, false);
        // Fourteen bytes of text, ten once the escape is undone.
        rig.module.message(r#"{"a":"\u00e9"}"#.into());
        let began = std::time::Instant::now();
        while program.0.lock().unwrap().is_empty() {
            assert!(began.elapsed() < Duration::from_secs(5), "never taken");
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(*program.0.lock().unwrap(), [10]);
    }

    #[test]
    fn without_a_clock_of_the_application_s_the_page_is_made_for_the_frame_s_time_and_what_passed()
    {
        let rig = rig(None, None, false);
        rig.module.render(Size::new(10.0, 10.0), 100.0, false);
        // The time passes from the frame the module made, not from the one it was asked for.
        assert_eq!(render_time(&rig, 1), 100.0);
        std::thread::sleep(Duration::from_millis(60));
        rig.module.message("redraw".into());
        let again = render_time(&rig, 2);
        assert!(
            (100.06..130.0).contains(&again),
            "the frame's time and the time that passed: {again}"
        );
    }

    fn move_to(x: f32) -> Event {
        Event::Input(Input::Move {
            at: Point::new(x, 1.0),
            mods: Mods::default(),
        })
    }

    #[test]
    fn a_host_can_wait_a_little_for_the_page_of_the_size_it_asked_for_and_no_longer() {
        let small = Size::new(10.0, 10.0);
        let large = Size::new(20.0, 10.0);
        let (hold, gate) = mpsc::channel();
        let rig = rig(Some(gate), None, false);
        rig.module.render(small, 0.0, false);
        // Held: the page does not come, and the wait ends when it said.
        let began = std::time::Instant::now();
        assert!(!rig.module.wait_for_frame(small, Duration::from_millis(20)));
        assert!(began.elapsed() >= Duration::from_millis(20));
        // Let go: the wait ends with the page, and a page taken is not waiting any more.
        hold.send(()).unwrap();
        assert!(rig.module.wait_for_frame(small, Duration::from_secs(5)));
        assert!(rig.module.poll().frame.is_some());
        assert!(!rig.module.wait_for_frame(small, Duration::from_millis(5)));
        // A page made again for the size it was is not the one a resized pane waits for.
        rig.module.message("redraw".into());
        let began = std::time::Instant::now();
        while rig.log().iter().filter(|l| l.starts_with("render")).count() < 2 {
            assert!(began.elapsed() < Duration::from_secs(5), "never made again");
            std::thread::sleep(Duration::from_millis(2));
        }
        assert!(!rig.module.wait_for_frame(large, Duration::from_millis(20)));
        rig.module.render(large, 1.0, false);
        assert!(rig.module.wait_for_frame(large, Duration::from_secs(5)));
    }

    #[test]
    fn a_host_that_flushes_finds_everything_it_posted_done_and_put_out_and_no_more() {
        let (hold, gate) = mpsc::channel();
        let rig = rig(Some(gate), None, false);
        rig.module.render(Size::new(10.0, 10.0), 0.0, false);
        // Held in its first render: a flush waits as long as it is told to, and no longer.
        let began = std::time::Instant::now();
        assert!(!rig.module.flush(Duration::from_millis(20)));
        assert!(began.elapsed() >= Duration::from_millis(20));
        hold.send(()).unwrap();
        // An event, and what the program said: the reply and the page the program's words owed are
        // out when the flush comes back, with nothing guessed about how long that takes.
        rig.module.event(typed("a"));
        rig.module.message("redraw".into());
        assert!(rig.module.flush(Duration::from_secs(5)));
        let update = rig.module.poll();
        assert_eq!(update.replies.len(), 1, "{update:?}");
        assert!(update.frame.is_some());
        assert_eq!(
            rig.log()
                .iter()
                .filter(|line| line.starts_with("render"))
                .count(),
            3,
            "the first page, the event's and the one the program's words owed: {:?}",
            rig.log()
        );
        // Nothing posted: a flush comes back at once with nothing new.
        assert!(rig.module.flush(Duration::from_secs(5)));
        assert_eq!(rig.module.poll().frame, None);
    }

    #[test]
    fn a_module_is_idle_when_all_it_was_told_is_done_and_out_and_a_look_never_waits() {
        let (hold, gate) = mpsc::channel();
        let rig = rig(Some(gate), None, false);
        assert!(rig.module.idle(), "nothing posted, nothing owed");
        rig.module.render(Size::new(10.0, 10.0), 0.0, false);
        // Held in its first render: what was posted is not done.
        assert!(!rig.module.idle());
        rig.module.event(typed("a"));
        hold.send(()).unwrap();
        // The look after a flush finds all of it done, and what came of it waits to be taken.
        assert!(rig.module.flush(Duration::from_secs(5)));
        assert!(rig.module.idle());
        assert!(rig.module.poll().frame.is_some());
        assert!(rig.module.idle(), "taking is not telling");
        rig.module.message("redraw".into());
        assert!(rig.module.flush(Duration::from_secs(5)));
        assert!(rig.module.idle());
    }

    #[test]
    fn a_module_that_is_gone_is_idle() {
        let rig = rig(None, Some("render"), false);
        rig.module.render(Size::new(10.0, 10.0), 0.0, false);
        assert!(rig.module.flush(Duration::from_secs(5)));
        rig.module.event(typed("a"));
        assert!(rig.module.idle());
    }

    #[test]
    fn a_flush_of_a_module_that_is_gone_comes_back_at_once() {
        let rig = rig(None, Some("render"), false);
        rig.module.render(Size::new(10.0, 10.0), 0.0, false);
        assert!(rig.module.flush(Duration::from_secs(5)));
        assert!(rig.module.poll().closed.is_some());
        let began = std::time::Instant::now();
        assert!(rig.module.flush(Duration::from_secs(5)));
        assert!(began.elapsed() < Duration::from_secs(1));
    }

    #[test]
    fn what_the_program_says_is_heard_in_order_one_page_follows_a_run_of_it_and_what_the_module_says_back_is_kept()
     {
        let (hold, gate) = mpsc::channel();
        let rig = rig(Some(gate), None, false);
        rig.module.render(Size::new(10.0, 10.0), 0.0, false);
        // Queued while the first render is held: all of it is one batch. (Held: the module has
        // taken the render, and with it whatever was waiting then, and is not looking at the
        // mailbox until it is let go. Messages sent before that could be in the first batch, with
        // the render, and a page would follow it too.)
        let began = std::time::Instant::now();
        while !rig.log().contains(&"held".to_string()) {
            assert!(began.elapsed() < Duration::from_secs(5), "never held");
            std::thread::sleep(Duration::from_millis(2));
        }
        rig.module.message("ping".into());
        rig.module.message("redraw 1".into());
        rig.module.message("quiet".into());
        rig.module.message("redraw 2".into());
        hold.send(()).unwrap();
        rig.woken();
        let mut update = rig.module.poll();
        // The page the module made last is the one that comes: wait for the second render, the
        // one after the run of messages.
        let began = std::time::Instant::now();
        let renders = |rig: &Rig| rig.log().iter().filter(|l| l.starts_with("render")).count();
        while (update.sent.is_empty() || renders(&rig) < 2)
            && began.elapsed() < Duration::from_secs(5)
        {
            std::thread::sleep(Duration::from_millis(10));
            let more = rig.module.poll();
            update.sent.extend(more.sent);
            update.frame = more.frame.or(update.frame);
        }
        assert!(update.frame.is_some());
        assert_eq!(update.sent, [r#"{"cancel":{"id":1}}"#.to_owned()]);
        let log = rig.log();
        let heard: Vec<&String> = log.iter().filter(|l| l.starts_with("message")).collect();
        assert_eq!(
            heard,
            [
                "message ping",
                "message redraw 1",
                "message quiet",
                "message redraw 2"
            ]
        );
        // One page for the whole run: the first render, and one more after the last message.
        assert_eq!(renders(&rig), 2, "{log:?}");
        assert_eq!(rig.module.poll().closed, None);
    }

    #[test]
    fn a_module_that_fails_on_a_message_is_closed_like_one_that_fails_on_anything() {
        let rig = rig(None, Some("message"), false);
        rig.module.render(Size::new(10.0, 10.0), 0.0, false);
        rig.woken();
        assert!(rig.module.poll().frame.is_some());
        rig.module.message("hello".into());
        rig.woken();
        let update = rig.module.poll();
        assert!(matches!(update.closed, Some(Fault::Trap(_))), "{update:?}");
    }

    #[test]
    fn a_page_asked_for_comes_with_one_wake_and_never_makes_the_asker_wait() {
        let rig = rig(None, None, false);
        rig.module.render(Size::new(100.0, 50.0), 1.5, false);
        rig.woken();
        let update = rig.module.poll();
        assert_eq!(update.closed, None);
        let frame = update.frame.expect("a page");
        assert_eq!(frame.root, div().child(text("1.5")));
        assert!(update.replies.is_empty());
        // Nothing more is waiting.
        assert_eq!(rig.module.poll(), Update::default());
    }

    #[test]
    fn of_the_pages_asked_for_while_the_module_is_busy_only_the_newest_is_made() {
        let (open, gate) = mpsc::channel();
        let rig = rig(Some(gate), None, false);
        let size = Size::new(10.0, 10.0);
        // The module may be inside the first (held) or not have looked yet: either way the
        // three after it are behind it when it is let go.
        for now in [1.0, 2.0, 3.0, 4.0] {
            rig.module.render(size, now, false);
        }
        open.send(()).unwrap();
        let began = std::time::Instant::now();
        while !rig.log().contains(&"render 10 4".to_string())
            && began.elapsed() < Duration::from_secs(5)
        {
            std::thread::sleep(Duration::from_millis(5));
        }
        let log = rig.log();
        assert!(log.contains(&"render 10 4".to_string()), "{log:?}");
        assert!(!log.contains(&"render 10 2".to_string()), "{log:?}");
        assert!(!log.contains(&"render 10 3".to_string()), "{log:?}");
    }

    #[test]
    fn an_event_that_changed_the_page_comes_with_the_page_and_its_reply_together() {
        let rig = rig(None, None, false);
        rig.module.render(Size::new(10.0, 10.0), 1.0, false);
        rig.woken();
        let _ = rig.module.poll();
        rig.module.event(Event::Text {
            field: pencere_view::Id::named("field"),
            text: "api".into(),
        });
        rig.woken();
        let update = rig.module.poll();
        assert_eq!(
            update.replies,
            vec![Answer {
                reply: Reply::redraw(),
                pointer: false,
                person: false,
                acted: false,
            }]
        );
        assert!(update.frame.is_some());
    }

    #[test]
    fn what_a_page_asks_of_its_editors_and_fields_on_hearing_its_program_is_posted() {
        let mailbox = Mailbox::default();
        let post = Post {
            mailbox: &mailbox,
            wake: &|| {},
        };
        let mut editor = Reply::redraw();
        editor.editor.push((
            pencere_view::Id::named("sql"),
            pencere_view::edit::EditorAsk::Load {
                text: "select 1".into(),
                more: false,
            },
        ));
        assert!(answered(editor, &post));
        let mut fill = Reply::none();
        fill.fill.push((
            pencere_view::Id::named("filter"),
            pencere_view::Fill::text("api"),
        ));
        answered(fill, &post);
        // A reply that only redraws is the frame that follows, not an answer to post.
        assert!(answered(Reply::redraw(), &post));
        let waiting = mailbox.waiting.lock().unwrap();
        assert_eq!(waiting.replies.len(), 2, "{:?}", waiting.replies);
        assert_eq!(waiting.replies[0].reply.editor.len(), 1);
        assert_eq!(waiting.replies[1].reply.fill.len(), 1);
    }

    #[test]
    fn what_a_page_asks_of_its_browsers_on_hearing_its_program_or_a_wake_is_posted() {
        let mailbox = Mailbox::default();
        let post = Post {
            mailbox: &mailbox,
            wake: &|| {},
        };
        // Only a browser's ask, as a page answers a probe that found its server up: posted, with
        // no frame for it.
        let mut reply = Reply::none();
        reply.browser.push((
            pencere_view::Id::named("web"),
            pencere_view::BrowserAsk::Go("http://localhost:4100/".into()),
        ));
        assert!(!answered(reply, &post));
        let waiting = mailbox.waiting.lock().unwrap();
        assert_eq!(waiting.replies.len(), 1, "{:?}", waiting.replies);
        assert_eq!(
            waiting.replies[0].reply.browser,
            [(
                pencere_view::Id::named("web"),
                pencere_view::BrowserAsk::Go("http://localhost:4100/".into())
            )]
        );
    }

    #[test]
    fn a_panel_asked_for_on_hearing_the_program_or_a_wake_is_passed_over() {
        let mailbox = Mailbox::default();
        let post = Post {
            mailbox: &mailbox,
            wake: &|| {},
        };
        let mut reply = Reply::none();
        reply.copy = Some("kept".into());
        reply.panel = Some(pencere_view::Panel::Pick { multiple: false });
        answered(reply, &post);
        let waiting = mailbox.waiting.lock().unwrap();
        assert_eq!(waiting.replies.len(), 1, "{:?}", waiting.replies);
        assert_eq!(waiting.replies[0].reply.copy.as_deref(), Some("kept"));
        assert_eq!(waiting.replies[0].reply.panel, None);
    }

    #[test]
    fn a_menu_asked_for_on_hearing_the_program_or_a_wake_is_passed_over() {
        let menu = || pencere_view::Menu {
            at: Point::new(1.0, 1.0),
            entries: vec![pencere_view::MenuEntry::Separator],
            serial: 0,
        };
        let mailbox = Mailbox::default();
        let post = Post {
            mailbox: &mailbox,
            wake: &|| {},
        };
        // Only a menu: nothing to post.
        let mut reply = Reply::none();
        reply.menu = Some(menu());
        answered(reply, &post);
        assert!(mailbox.waiting.lock().unwrap().replies.is_empty());
        // With what else it asks: the rest, and no menu.
        let mut reply = Reply::none();
        reply.copy = Some("kept".into());
        reply.menu = Some(menu());
        answered(reply, &post);
        let waiting = mailbox.waiting.lock().unwrap();
        assert_eq!(waiting.replies.len(), 1, "{:?}", waiting.replies);
        assert_eq!(waiting.replies[0].reply.copy.as_deref(), Some("kept"));
        assert_eq!(waiting.replies[0].reply.menu, None);
    }

    #[test]
    fn the_pasteboard_is_the_persons_for_a_press_a_pick_a_command_and_the_keys_of_a_copy() {
        let at = Point::new(1.0, 1.0);
        let key = |key: pencere_view::Key, command: bool| {
            Event::Input(Input::Key {
                key,
                base: None,
                mods: pencere_view::Mods {
                    command,
                    ..pencere_view::Mods::default()
                },
            })
        };
        for person in [
            Event::Input(Input::Press {
                at,
                button: pencere_view::Button::Left,
                mods: pencere_view::Mods::default(),
                count: 1,
            }),
            Event::Input(Input::Release {
                at,
                button: pencere_view::Button::Left,
                mods: Mods::default(),
            }),
            Event::MenuPick {
                serial: 0,
                index: 0,
            },
            Event::Command(Id::named("copy")),
            key(pencere_view::Key::Character('c'), true),
            key(pencere_view::Key::Character('x'), true),
        ] {
            assert!(by_person(&person, None), "{person:?}");
        }
        // A command a key did is the person's only for the keys of a copy and a cut.
        assert!(by_person(&Event::Command(Id::named("copy")), Some(true)));
        assert!(!by_person(&Event::Command(Id::named("copy")), Some(false)));
        for not in [
            key(pencere_view::Key::Character('c'), false),
            key(pencere_view::Key::Character('y'), true),
            key(pencere_view::Key::Enter, false),
            Event::Input(Input::Move {
                at,
                mods: Mods::default(),
            }),
            // What a trackpad's fingers do and a mouse's side buttons are no word for the pasteboard.
            Event::Input(Input::Extra {
                at,
                button: 4,
                down: false,
                mods: Mods::default(),
            }),
            Event::Input(Input::Magnify {
                at,
                by: 0.5,
                phase: GesturePhase::End,
                mods: Mods::default(),
            }),
            Event::Input(Input::SmartMagnify { at }),
            Event::Input(Input::Swipe { dx: 1, dy: 0 }),
            Event::Wake { now: 1.0 },
            Event::Focus(None),
        ] {
            assert!(!by_person(&not, None), "{not:?}");
        }
    }

    #[test]
    fn the_answer_to_the_pointer_over_an_editor_is_the_pointers() {
        let rig = rig(None, None, false);
        rig.module.render(Size::new(10.0, 10.0), 1.0, false);
        rig.woken();
        let _ = rig.module.poll();
        rig.module.event(Event::Pointer {
            input: Input::Move {
                at: Point::new(2.0, 2.0),
                mods: Mods::default(),
            },
            place: pencere_view::Place {
                editor: pencere_view::Id::named("sql"),
                at: 0,
                inside: false,
                version: 0,
            },
        });
        rig.woken();
        let update = rig.module.poll();
        assert_eq!(update.replies.len(), 1, "{update:?}");
        assert!(update.replies[0].pointer);
    }

    #[test]
    fn a_run_of_pointer_moves_is_the_last_of_them_and_other_events_are_all_kept() {
        let (open, gate) = mpsc::channel();
        let rig = rig(Some(gate), None, false);
        rig.module.render(Size::new(10.0, 10.0), 1.0, false);
        for x in [1.0, 2.0, 3.0] {
            rig.module.event(move_to(x));
        }
        rig.module.event(Event::Input(Input::Press {
            at: Point::new(3.0, 1.0),
            button: Button::Left,
            mods: Mods::default(),
            count: 1,
        }));
        rig.module.event(move_to(4.0));
        open.send(()).unwrap();
        let began = std::time::Instant::now();
        while rig.log().iter().filter(|l| l.starts_with("handle")).count() < 3
            && began.elapsed() < Duration::from_secs(5)
        {
            std::thread::sleep(Duration::from_millis(5));
        }
        let handled: Vec<String> = rig
            .log()
            .into_iter()
            .filter(|l| l.starts_with("handle"))
            .collect();
        assert_eq!(handled.len(), 3, "{handled:?}");
        assert!(handled[0].contains("x: 3.0"), "{handled:?}");
        assert!(handled[1].contains("Press"), "{handled:?}");
        assert!(handled[2].contains("x: 4.0"), "{handled:?}");
    }

    fn arrow(key: Key) -> Event {
        Event::Input(Input::Key {
            key,
            base: None,
            mods: Mods::default(),
        })
    }

    /// How many pages the module made after the keys `keys` were told it while it was held in its
    /// first, and how many of the keys it handled.
    fn pages_for(keys: &[Key]) -> (usize, usize) {
        let (open, gate) = mpsc::channel();
        let rig = rig(Some(gate), None, false);
        rig.module.render(Size::new(10.0, 10.0), 1.0, false);
        for key in keys {
            rig.module.event(arrow(*key));
        }
        open.send(()).unwrap();
        assert!(rig.module.flush(Duration::from_secs(5)));
        let log = rig.log();
        let count = |what: &str| log.iter().filter(|line| line.starts_with(what)).count();
        // The first page is the held one's.
        (count("render") - 1, count("handle"))
    }

    #[test]
    fn a_key_told_again_before_the_page_is_made_is_one_page_after_the_last() {
        assert_eq!(pages_for(&[Key::Down; 5]), (1, 5));
    }

    #[test]
    fn keys_that_differ_are_a_page_each_and_so_is_a_key_that_comes_alone() {
        assert_eq!(
            pages_for(&[Key::Down, Key::Up, Key::Down]),
            (3, 3),
            "each key is told a page that the one before made"
        );
        assert_eq!(pages_for(&[Key::Down]), (1, 1));
        // A run, then another key: the run's page is made for the key that ends it.
        assert_eq!(pages_for(&[Key::Down, Key::Down, Key::Up]), (2, 3));
    }

    #[test]
    fn only_keys_that_move_are_one_page_for_a_run() {
        // What an enter or a letter asks of the page it may ask of what the one before made.
        assert_eq!(pages_for(&[Key::Enter; 3]), (3, 3));
        assert_eq!(pages_for(&[Key::Character('x'); 3]), (3, 3));
    }

    #[test]
    fn a_chord_of_a_key_that_moves_is_a_page_each() {
        let (open, gate) = mpsc::channel();
        let rig = rig(Some(gate), None, false);
        rig.module.render(Size::new(10.0, 10.0), 1.0, false);
        let chord = Mods {
            control: true,
            ..Mods::default()
        };
        for _ in 0..3 {
            rig.module.event(Event::Input(Input::Key {
                key: Key::Down,
                base: None,
                mods: chord,
            }));
        }
        open.send(()).unwrap();
        assert!(rig.module.flush(Duration::from_secs(5)));
        let renders = rig
            .log()
            .iter()
            .filter(|line| line.starts_with("render"))
            .count();
        // The first page is the held one's.
        assert_eq!(renders - 1, 3);
    }

    /// The log of a module that was held in its first page while `told` told it what it was
    /// told: what it did, from its second page on.
    fn after_the_first_page(told: impl FnOnce(&Module)) -> (Vec<String>, usize) {
        let (open, gate) = mpsc::channel();
        let rig = rig(Some(gate), None, false);
        rig.module.render(Size::new(10.0, 10.0), 1.0, false);
        told(&rig.module);
        open.send(()).unwrap();
        assert!(rig.module.flush(Duration::from_secs(5)));
        let answers = rig.module.poll().replies.len();
        let log = rig.log();
        let first = log.iter().position(|line| line.starts_with("render"));
        let log = log
            .into_iter()
            .skip(first.map_or(0, |at| at + 1))
            .filter(|line| line.starts_with("render") || line.starts_with("handle"))
            .map(|line| line.chars().take(20).collect())
            .collect();
        (log, answers)
    }

    #[test]
    fn what_the_editors_said_in_one_act_is_one_page_after_the_last_and_each_is_answered() {
        let (log, answers) = after_the_first_page(|module| {
            module.party(vec![typed("a"), typed("b"), typed("c")]);
        });
        assert_eq!(
            log,
            [
                "handle Text { field:",
                "handle Text { field:",
                "handle Text { field:",
                "render 10 1"
            ]
        );
        assert_eq!(answers, 3, "an answer for each");
        // Each told on its own is a page each: the page after one is of what it changed.
        let (log, answers) = after_the_first_page(|module| {
            for words in ["a", "b", "c"] {
                module.event(typed(words));
            }
        });
        assert_eq!(log.iter().filter(|l| l.starts_with("render")).count(), 3);
        assert_eq!(answers, 3);
    }

    #[test]
    fn a_page_the_first_of_a_party_asked_for_is_made_though_the_last_does_not_ask() {
        let (log, _) = after_the_first_page(|module| {
            module.party(vec![typed("a"), Event::Focus(None)]);
        });
        assert_eq!(log.len(), 3, "{log:?}");
        assert!(log[2].starts_with("render"), "after the last: {log:?}");
        // None of them asks: none is made.
        let (log, answers) = after_the_first_page(|module| {
            module.party(vec![Event::Focus(None), Event::Focus(None)]);
        });
        assert!(log.iter().all(|line| line.starts_with("handle")), "{log:?}");
        assert_eq!(answers, 2);
        // What asks next is not owed what a party asked: a page for the party, one for the key.
        let (log, _) = after_the_first_page(|module| {
            module.party(vec![typed("a"), Event::Focus(None)]);
            module.event(typed("b"));
        });
        assert_eq!(log.iter().filter(|l| l.starts_with("render")).count(), 2);
        // What a party asked for is the page for it, once: what comes after it in the batch, and does
        // not ask, is not made a page for.
        let (log, _) = after_the_first_page(|module| {
            module.party(vec![typed("a"), typed("b")]);
            module.event(Event::Focus(None));
        });
        assert_eq!(
            log.iter().filter(|l| l.starts_with("render")).count(),
            1,
            "{log:?}"
        );
    }

    fn wheel(x: f32, dy: f32) -> Event {
        Event::Input(Input::Scroll {
            at: Point::new(x, 1.0),
            dx: 0.0,
            dy,
            phase: Phase::Wheel,
            precise: false,
            mods: Mods::default(),
        })
    }

    #[test]
    fn a_run_of_boxes_scrolled_is_each_box_where_it_stands_last() {
        let (open, gate) = mpsc::channel();
        let rig = rig(Some(gate), None, false);
        rig.module.render(Size::new(10.0, 10.0), 1.0, false);
        let (list, side) = (Id::new(7), Id::new(9));
        let at = |y: f32| Point::new(0.0, y);
        rig.module
            .event(Event::Scrolled(vec![Scrolled::at(list, at(10.0))]));
        rig.module.event(Event::Scrolled(vec![
            Scrolled::at(side, at(5.0)),
            Scrolled::at(list, at(20.0)),
        ]));
        rig.module
            .event(Event::Scrolled(vec![Scrolled::at(list, at(30.0))]));
        open.send(()).unwrap();
        let began = std::time::Instant::now();
        while rig.log().iter().all(|l| !l.starts_with("handle"))
            && began.elapsed() < Duration::from_secs(5)
        {
            std::thread::sleep(Duration::from_millis(5));
        }
        std::thread::sleep(Duration::from_millis(50));
        let handled: Vec<String> = rig
            .log()
            .into_iter()
            .filter(|l| l.starts_with("handle"))
            .collect();
        let expected = format!(
            "handle {:?}",
            Event::Scrolled(vec![
                Scrolled::at(list, at(30.0)),
                Scrolled::at(side, at(5.0))
            ])
        );
        assert_eq!(handled, [expected]);
    }

    #[test]
    fn a_run_of_wheel_turns_over_one_point_is_one_turn_by_all_of_them() {
        let (open, gate) = mpsc::channel();
        let rig = rig(Some(gate), None, false);
        rig.module.render(Size::new(10.0, 10.0), 1.0, false);
        for dy in [10.0, 20.0, 30.0] {
            rig.module.event(wheel(1.0, dy));
        }
        // Over another point the wheel may be over another box: a turn of its own.
        rig.module.event(wheel(5.0, 4.0));
        open.send(()).unwrap();
        let began = std::time::Instant::now();
        while rig.log().iter().filter(|l| l.starts_with("handle")).count() < 2
            && began.elapsed() < Duration::from_secs(5)
        {
            std::thread::sleep(Duration::from_millis(5));
        }
        let handled: Vec<String> = rig
            .log()
            .into_iter()
            .filter(|l| l.starts_with("handle"))
            .collect();
        assert_eq!(handled.len(), 2, "{handled:?}");
        assert!(
            handled[0].contains("x: 1.0") && handled[0].contains("dy: 60.0"),
            "{handled:?}"
        );
        assert!(
            handled[1].contains("x: 5.0") && handled[1].contains("dy: 4.0"),
            "{handled:?}"
        );
    }

    /// The log's `handle` lines, once `count` of them are there (or the patience ran out).
    fn handled(rig: &Rig, count: usize) -> Vec<String> {
        let began = std::time::Instant::now();
        while rig.log().iter().filter(|l| l.starts_with("handle")).count() < count
            && began.elapsed() < Duration::from_secs(5)
        {
            std::thread::sleep(Duration::from_millis(5));
        }
        std::thread::sleep(Duration::from_millis(50));
        rig.log()
            .into_iter()
            .filter(|l| l.starts_with("handle"))
            .collect()
    }

    fn pinch(by: f32, phase: GesturePhase, mods: Mods) -> Event {
        Event::Input(Input::Magnify {
            at: Point::new(2.0, 3.0),
            by,
            phase,
            mods,
        })
    }

    #[test]
    fn a_run_of_pinches_is_one_pinch_by_the_product_of_them_and_its_ends_are_told_as_they_were() {
        let (open, gate) = mpsc::channel();
        let rig = rig(Some(gate), None, false);
        rig.module.render(Size::new(10.0, 10.0), 1.0, false);
        let none = Mods::default();
        let held = Mods {
            command: true,
            ..none
        };
        rig.module.event(pinch(0.0, GesturePhase::Begin, none));
        for by in [0.5, 1.0, -0.5] {
            rig.module.event(pinch(by, GesturePhase::Move, none));
        }
        // Other modifiers held: a pinch of its own, and the one after it too.
        rig.module.event(pinch(0.25, GesturePhase::Move, held));
        rig.module.event(pinch(0.0, GesturePhase::End, held));
        open.send(()).unwrap();
        let handled = handled(&rig, 4);
        assert_eq!(handled.len(), 4, "{handled:?}");
        assert!(handled[0].contains("Begin"), "{handled:?}");
        // 1.5 * 2.0 * 0.5 = 1.5: `by` 0.5.
        assert!(
            handled[1].contains("by: 0.5") && handled[1].contains("Move"),
            "{handled:?}"
        );
        assert!(
            handled[2].contains("by: 0.25") && handled[2].contains("command: true"),
            "{handled:?}"
        );
        assert!(handled[3].contains("End"), "{handled:?}");
    }

    #[test]
    fn a_run_of_rotations_is_one_turn_by_the_sum_and_a_wheel_gesture_is_run_only_within_a_phase() {
        let (open, gate) = mpsc::channel();
        let rig = rig(Some(gate), None, false);
        rig.module.render(Size::new(10.0, 10.0), 1.0, false);
        let turn = |degrees: f32| {
            Event::Input(Input::Rotate {
                at: Point::new(1.0, 1.0),
                degrees,
                phase: GesturePhase::Move,
                mods: Mods::default(),
            })
        };
        for degrees in [10.0, 20.0, -5.0] {
            rig.module.event(turn(degrees));
        }
        let trackpad = |phase: Phase, dy: f32| {
            Event::Input(Input::Scroll {
                at: Point::new(1.0, 1.0),
                dx: 0.0,
                dy,
                phase,
                precise: true,
                mods: Mods::default(),
            })
        };
        // The fingers' beginning is a turn of its own, the moves after it are one, the coasting
        // after them another.
        rig.module.event(trackpad(Phase::Begin, 1.0));
        for dy in [2.0, 3.0] {
            rig.module.event(trackpad(Phase::Move, dy));
        }
        rig.module.event(trackpad(Phase::Coast, 4.0));
        open.send(()).unwrap();
        let handled = handled(&rig, 4);
        assert_eq!(handled.len(), 4, "{handled:?}");
        assert!(handled[0].contains("degrees: 25.0"), "{handled:?}");
        assert!(
            handled[1].contains("dy: 1.0") && handled[1].contains("Begin"),
            "{handled:?}"
        );
        assert!(
            handled[2].contains("dy: 5.0") && handled[2].contains("Move"),
            "{handled:?}"
        );
        assert!(
            handled[3].contains("dy: 4.0")
                && handled[3].contains("Coast")
                && handled[3].contains("precise: true"),
            "{handled:?}"
        );
    }

    #[test]
    fn a_layout_is_followed_by_a_settle_and_a_settle_that_changed_the_page_makes_it_again() {
        let rig = rig(None, None, true);
        rig.module.render(Size::new(10.0, 10.0), 1.0, false);
        rig.woken();
        let _ = rig.module.poll();
        let laid = Arc::new(pencere_view::layout(
            div(),
            Size::new(10.0, 10.0),
            1.0,
            &mut Nothing,
        ));
        rig.module.lay_out(laid);
        rig.woken();
        let update = rig.module.poll();
        assert!(update.frame.is_some(), "{:?}", rig.log());
        let log = rig.log();
        let at = |what: &str| log.iter().position(|l| l == what).unwrap();
        assert!(at("laid") < at("settle"));
        assert_eq!(log.iter().filter(|l| l.starts_with("render")).count(), 2);
    }

    /// How many pages the module made after it was told a layout its settle wants the page again
    /// for, and then `after`, all while it was held in its first page.
    fn pages_for_a_settle_and(after: impl FnOnce(&Module)) -> usize {
        let (open, gate) = mpsc::channel();
        let rig = rig(Some(gate), None, true);
        rig.module.render(Size::new(10.0, 10.0), 1.0, false);
        // Held in its first page, the module takes what follows as one batch.
        let began = std::time::Instant::now();
        while !rig.log().contains(&"held".to_owned()) {
            assert!(began.elapsed() < Duration::from_secs(5), "never held");
            std::thread::sleep(Duration::from_millis(2));
        }
        let laid = Arc::new(pencere_view::layout(
            div(),
            Size::new(10.0, 10.0),
            1.0,
            &mut Nothing,
        ));
        rig.module.lay_out(laid);
        after(&rig.module);
        open.send(()).unwrap();
        assert!(rig.module.flush(Duration::from_secs(5)));
        let log = rig.log();
        assert!(log.contains(&"settle".to_owned()), "{log:?}");
        // The first page is the held one's.
        log.iter().filter(|line| line.starts_with("render")).count() - 1
    }

    #[test]
    fn a_settle_that_changed_the_page_and_what_changes_it_after_are_one_page() {
        // The page a settle asks for is the one the program's words, a wake or a key make after it:
        // a page that hears its program as it is laid out is not made twice over.
        assert_eq!(
            pages_for_a_settle_and(|module| module.message("redraw".into())),
            1
        );
        assert_eq!(
            pages_for_a_settle_and(|module| module.event(arrow(Key::Enter))),
            1
        );
        assert_eq!(
            pages_for_a_settle_and(|module| module.render(Size::new(20.0, 10.0), 2.0, false)),
            1
        );
        // Alone, or with what changes nothing, it is made for the settle.
        assert_eq!(pages_for_a_settle_and(|_| {}), 1);
        assert_eq!(
            pages_for_a_settle_and(|module| module.message("quiet".into())),
            1
        );
    }

    #[test]
    fn a_settle_that_always_wants_another_page_is_heard_a_few_times_and_then_not() {
        let rig = rig(None, None, true);
        rig.module.render(Size::new(10.0, 10.0), 1.0, false);
        rig.woken();
        let _ = rig.module.poll();
        let laid = Arc::new(pencere_view::layout(
            div(),
            Size::new(10.0, 10.0),
            1.0,
            &mut Nothing,
        ));
        for done in 1..=6 {
            rig.module.lay_out(Arc::clone(&laid));
            // One at a time: the module has settled before it is told the next layout.
            let began = std::time::Instant::now();
            while rig.log().iter().filter(|l| *l == "settle").count() < done
                && began.elapsed() < Duration::from_secs(5)
            {
                std::thread::sleep(Duration::from_millis(2));
            }
        }
        let renders = rig.log().iter().filter(|l| l.starts_with("render")).count();
        // The one asked for, and three from the settles.
        assert_eq!(renders, 1 + usize::from(SETTLES), "{:?}", rig.log());
    }

    struct Nothing;

    impl pencere_view::Measure for Nothing {
        fn measure(&mut self, _font: &pencere_view::Font, _text: &str) -> pencere_view::Metrics {
            pencere_view::Metrics::default()
        }
    }

    #[test]
    fn a_module_that_fails_closes_with_the_reason_and_goes_on_being_safe_to_talk_to() {
        let rig = rig(None, Some("handle"), false);
        rig.module.event(Event::Text {
            field: pencere_view::Id::named("field"),
            text: "x".into(),
        });
        rig.woken();
        let update = rig.module.poll();
        assert!(matches!(update.closed, Some(Fault::Trap(_))), "{update:?}");
        // Told again, and nothing the application does afterwards can fail.
        rig.module.render(Size::new(1.0, 1.0), 1.0, false);
        rig.module.event(move_to(1.0));
        assert!(matches!(rig.module.poll().closed, Some(Fault::Trap(_))));
    }

    #[test]
    fn a_module_let_go_of_in_a_call_has_the_call_cut_short() {
        use std::sync::atomic::AtomicBool;
        // A page in a call that does not come back until it is cut.
        struct Stuck {
            started: Arc<AtomicBool>,
            cut: Arc<AtomicBool>,
        }
        impl Runner for Stuck {
            fn render(&mut self, _: Size, _: f64, _: bool) -> Result<Frame, Fault> {
                self.started.store(true, Ordering::SeqCst);
                let until = Instant::now() + Duration::from_secs(30);
                while !self.cut.load(Ordering::SeqCst) && Instant::now() < until {
                    std::thread::sleep(Duration::from_millis(1));
                }
                Err(Fault::Trap("cut".into()))
            }
            fn settle(&mut self) -> Result<bool, Fault> {
                unreachable!()
            }
            fn handle(&mut self, _: Event) -> Result<Reply, Fault> {
                unreachable!()
            }
            fn lay_out(&mut self, _: Arc<Laid>) {}
            fn interrupter(&self) -> Option<Box<dyn Fn() + Send + Sync>> {
                let cut = Arc::clone(&self.cut);
                Some(Box::new(move || cut.store(true, Ordering::SeqCst)))
            }
        }
        let started = Arc::new(AtomicBool::new(false));
        let cut = Arc::new(AtomicBool::new(false));
        let (seen_started, seen_cut) = (Arc::clone(&started), Arc::clone(&cut));
        let module = Module::spawn(
            move || Ok(Stuck { started, cut }),
            Arc::new(Unbounded),
            || {},
        );
        module.render(Size::new(1.0, 1.0), 0.0, false);
        let until = Instant::now() + Duration::from_secs(5);
        while !seen_started.load(Ordering::SeqCst) {
            assert!(Instant::now() < until, "the call does not begin");
            std::thread::sleep(Duration::from_millis(1));
        }
        drop(module);
        assert!(seen_cut.load(Ordering::SeqCst), "the call was not cut");
    }

    #[test]
    fn a_module_that_cannot_be_made_is_closed_with_why() {
        struct Never;
        impl Runner for Never {
            fn render(&mut self, _: Size, _: f64, _: bool) -> Result<Frame, Fault> {
                unreachable!()
            }
            fn settle(&mut self) -> Result<bool, Fault> {
                unreachable!()
            }
            fn handle(&mut self, _: Event) -> Result<Reply, Fault> {
                unreachable!()
            }
            fn lay_out(&mut self, _: Arc<Laid>) {}
        }
        let (told, woken) = mpsc::channel();
        let told = Mutex::new(told);
        let module = Module::spawn(
            || Err::<Never, _>(Fault::Load("no interpreter".into())),
            Arc::new(Unbounded),
            move || {
                let _ = told.lock().unwrap().send(());
            },
        );
        woken.recv_timeout(Duration::from_secs(5)).unwrap();
        assert_eq!(
            module.poll().closed,
            Some(Fault::Load("no interpreter".into()))
        );
    }

    #[test]
    fn a_panic_in_the_host_side_of_a_module_is_a_closed_module_and_not_a_dead_application() {
        struct Panics;
        impl Runner for Panics {
            fn render(&mut self, _: Size, _: f64, _: bool) -> Result<Frame, Fault> {
                panic!("planned")
            }
            fn settle(&mut self) -> Result<bool, Fault> {
                Ok(false)
            }
            fn handle(&mut self, _: Event) -> Result<Reply, Fault> {
                Ok(Reply::none())
            }
            fn lay_out(&mut self, _: Arc<Laid>) {}
        }
        let (told, woken) = mpsc::channel();
        let told = Mutex::new(told);
        let module = Module::spawn(
            || Ok(Panics),
            Arc::new(Unbounded),
            move || {
                let _ = told.lock().unwrap().send(());
            },
        );
        module.render(Size::new(1.0, 1.0), 0.0, false);
        woken.recv_timeout(Duration::from_secs(5)).unwrap();
        assert!(matches!(module.poll().closed, Some(Fault::Trap(_))));
    }

    /// A field's text, as the person typed it: `wake N` asks to be woken in N seconds.
    fn typed(words: &str) -> Event {
        Event::Text {
            field: pencere_view::Id::named("field"),
            text: words.into(),
        }
    }

    /// Takes what the module put out until `done` says so of a taking.
    fn take_until(rig: &Rig, done: impl Fn(&Update) -> bool) -> Update {
        let began = std::time::Instant::now();
        loop {
            let _ = rig.woken.recv_timeout(Duration::from_millis(20));
            let update = rig.module.poll();
            if done(&update) {
                return update;
            }
            assert!(
                began.elapsed() < Duration::from_secs(5),
                "not yet: {update:?} {:?}",
                rig.log()
            );
        }
    }

    /// Waits until the module has done all that was posted to it before: it is told a message
    /// `mark n` and logs it.
    fn caught_up(rig: &Rig, n: u32) {
        let mark = format!("mark {n}");
        rig.module.message(mark.clone());
        let began = std::time::Instant::now();
        while !rig.log().contains(&format!("message {mark}")) {
            assert!(began.elapsed() < Duration::from_secs(5), "{:?}", rig.log());
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    /// The times the page was woken at, in order.
    fn woken_at(rig: &Rig) -> Vec<f64> {
        rig.log()
            .iter()
            .filter_map(|line| line.strip_prefix("handle Wake { now: "))
            .map(|rest| rest.trim_end_matches(" }").parse().unwrap())
            .collect()
    }

    const SMALL: Size = Size::new(10.0, 10.0);

    #[test]
    fn of_the_wakes_a_page_asks_the_earliest_stands_and_the_application_hears_of_each() {
        let clock = Arc::new(Clocked(Mutex::new(Some(10.0))));
        let rig = rig_for(clock.clone(), None, None, false);
        rig.module.render(SMALL, 10.0, false);
        let first = take_until(&rig, |u| u.frame.is_some());
        assert_eq!(
            first.wake, None,
            "a page that asks nothing is woken for nothing"
        );
        // Seconds from the time it asks at, placed on the application's clock.
        rig.module.event(typed("wake 5"));
        let update = take_until(&rig, |u| !u.replies.is_empty());
        assert_eq!(update.wake, Some(15.0));
        // The module keeps it: the reply the application takes does not ask it again.
        assert_eq!(update.replies[0].reply.wake, None);
        *clock.0.lock().unwrap() = Some(11.0);
        rig.module.event(typed("wake 2"));
        take_until(&rig, |u| u.wake == Some(13.0));
        // The module keeps the time asked before it puts out the reply that asked it: what was taken
        // may be before that reply, which would then be taken as the next event's. All of the event
        // is done and taken here.
        caught_up(&rig, 1);
        let _ = rig.module.poll();
        // A later time does not put off an earlier one: one part of a page does not delay what
        // another asked.
        rig.module.event(typed("wake 9"));
        let update = take_until(&rig, |u| !u.replies.is_empty());
        assert_eq!(update.wake, Some(13.0));
        // A reply to the program that asks nothing but a wake still tells the application.
        rig.module.message("wake 1".into());
        let update = take_until(&rig, |u| u.wake == Some(12.0));
        assert!(update.replies.is_empty());
        assert!(woken_at(&rig).is_empty());
    }

    #[test]
    fn a_page_is_woken_once_its_time_has_come_and_not_before_and_that_wake_is_gone_after() {
        let clock = Arc::new(Clocked(Mutex::new(Some(10.0))));
        let rig = rig_for(clock, None, None, false);
        rig.module.render(SMALL, 10.0, false);
        take_until(&rig, |u| u.frame.is_some());
        rig.module.event(typed("wake 2"));
        take_until(&rig, |u| u.wake == Some(12.0));
        // Before the time asked: passed over, and the time stays asked.
        rig.module.wake(11.5);
        caught_up(&rig, 1);
        assert!(woken_at(&rig).is_empty());
        assert_eq!(rig.module.poll().wake, Some(12.0));
        // At a frame after it: the page is told the frame's time, and drawn again for that time
        // (not for the last frame's, nor the clock's, which stands behind).
        rig.module.wake(12.25);
        assert_eq!(render_time(&rig, 2), 12.25);
        assert_eq!(woken_at(&rig), [12.25]);
        let update = take_until(&rig, |u| u.frame.is_some());
        assert_eq!(update.wake, None, "a wake that came is gone");
        // Nothing asked: nothing is told.
        rig.module.wake(20.0);
        caught_up(&rig, 2);
        assert_eq!(woken_at(&rig), [12.25]);
    }

    #[test]
    fn a_page_that_asks_again_at_once_is_woken_once_a_frame_and_wakes_that_waited_are_one() {
        let clock = Arc::new(Clocked(Mutex::new(Some(10.0))));
        let rig = rig_waking(clock.clone(), None, Some(0.0), None, (None, false));
        rig.module.render(SMALL, 10.0, false);
        take_until(&rig, |u| u.frame.is_some());
        rig.module.event(typed("wake 0"));
        take_until(&rig, |u| u.wake == Some(10.0));
        // Woken, it asks again at once: due at the time it was woken at, and told at the next
        // frame, not a second time in this one.
        rig.module.wake(10.0);
        rig.module.wake(10.0);
        caught_up(&rig, 1);
        assert_eq!(woken_at(&rig), [10.0]);
        assert_eq!(rig.module.poll().wake, Some(10.0));
        rig.module.wake(10.016);
        caught_up(&rig, 2);
        assert_eq!(woken_at(&rig), [10.0, 10.016]);

        // Wakes that waited while the module was busy are the newest of them. This page asks to be
        // woken at once by its first page, which is held while the wakes are posted.
        let (open, gate) = mpsc::channel();
        let rig = rig_waking(clock, Some(gate), Some(0.0), Some(0.0), (None, false));
        rig.module.render(SMALL, 10.0, false);
        let began = std::time::Instant::now();
        while !rig.log().contains(&"held".to_owned()) {
            assert!(began.elapsed() < Duration::from_secs(5));
            std::thread::sleep(Duration::from_millis(2));
        }
        rig.module.wake(10.1);
        rig.module.wake(10.2);
        rig.module.wake(10.3);
        open.send(()).unwrap();
        caught_up(&rig, 1);
        assert_eq!(woken_at(&rig), [10.3]);
    }

    #[test]
    fn a_wake_a_page_asks_as_it_is_drawn_is_kept_as_a_replys_and_none_outlives_the_page() {
        // Asked by a frame: kept by the module, not handed out with the frame.
        let clock = Arc::new(Clocked(Mutex::new(Some(10.0))));
        let rig = rig_waking(clock, None, None, Some(3.0), (Some("message boom"), false));
        rig.module.render(SMALL, 10.0, false);
        let update = take_until(&rig, |u| u.frame.is_some());
        assert_eq!(update.wake, Some(13.0));
        assert_eq!(update.frame.expect("a page").wake, None);
        // A page that is gone is woken for nothing.
        rig.module.message("boom".into());
        let update = take_until(&rig, |u| u.closed.is_some());
        assert_eq!(update.wake, None);

        // Asked before there is a time to count from (no page yet, no clock of the
        // application's): counted from the first page's.
        let rig = rig_for(Arc::new(Unbounded), None, None, false);
        rig.module.message("wake 4".into());
        caught_up(&rig, 1);
        assert_eq!(rig.module.poll().wake, None);
        rig.module.render(SMALL, 20.0, false);
        take_until(&rig, |u| u.wake == Some(24.0));
    }

    #[test]
    fn the_calls_into_the_script_are_timed_only_where_asked_and_the_clock_is_read_for_nothing_else()
    {
        let rig = rig(None, None, false);
        // Not asked: a page, an event, a message and a settle, and no clock read for any.
        rig.module.render(SMALL, 1.0, false);
        rig.module.event(Event::Text {
            field: pencere_view::Id::named("field"),
            text: "x".into(),
        });
        rig.module.message("one".into());
        caught_up(&rig, 1);
        assert_eq!(rig.module.poll().calls, Vec::new());
        assert_eq!(rig.module.clock_reads(), 0);

        rig.module.time_calls(true);
        rig.module.render(SMALL, 2.0, false);
        rig.module.event(Event::Text {
            field: pencere_view::Id::named("field"),
            text: "y".into(),
        });
        rig.module.message("two".into());
        caught_up(&rig, 2);
        let kinds: Vec<CallKind> = rig
            .module
            .poll()
            .calls
            .iter()
            .map(|call| call.kind)
            .collect();
        // The page is asked for again after an event and a message that changed it: what is timed is
        // every call, whoever asked.
        assert_eq!(kinds.first(), Some(&CallKind::Render), "{kinds:?}");
        assert!(kinds.contains(&CallKind::Event), "{kinds:?}");
        assert!(kinds.contains(&CallKind::Message), "{kinds:?}");
        let reads = rig.module.clock_reads();
        assert!(reads >= 3, "{reads}");
        assert_eq!(rig.module.poll().calls, Vec::new(), "taken once");

        // Turned off, nothing is kept and the clock is let be.
        rig.module.time_calls(false);
        rig.module.render(SMALL, 3.0, false);
        caught_up(&rig, 3);
        assert_eq!(rig.module.poll().calls, Vec::new());
        assert_eq!(rig.module.clock_reads(), reads);
    }

    #[test]
    fn a_call_that_began_before_the_timing_was_said_again_is_not_told() {
        let (open, gate) = mpsc::channel();
        let rig = rig(Some(gate), None, false);
        rig.module.time_calls(true);
        rig.module.render(SMALL, 1.0, false);
        // The page is held in the script: the application says it again meanwhile, as it does when it
        // stops looking and looks anew, and what was held is of the looking before.
        let began = std::time::Instant::now();
        while !rig.log().contains(&"held".to_owned()) {
            assert!(began.elapsed() < Duration::from_secs(5), "{:?}", rig.log());
            std::thread::sleep(Duration::from_millis(2));
        }
        rig.module.time_calls(false);
        rig.module.time_calls(true);
        open.send(()).unwrap();
        assert!(rig.module.flush(Duration::from_secs(5)));
        let kinds: Vec<CallKind> = rig
            .module
            .poll()
            .calls
            .iter()
            .map(|call| call.kind)
            .collect();
        assert!(!kinds.contains(&CallKind::Render), "{kinds:?}");
        rig.module.render(SMALL, 2.0, false);
        assert!(rig.module.flush(Duration::from_secs(5)));
        let kinds: Vec<CallKind> = rig
            .module
            .poll()
            .calls
            .iter()
            .map(|call| call.kind)
            .collect();
        assert!(kinds.contains(&CallKind::Render), "{kinds:?}");
    }

    #[test]
    fn the_calls_kept_for_an_application_that_does_not_take_them_are_the_newest() {
        let rig = rig(None, None, false);
        rig.module.time_calls(true);
        for _ in 0..CALLS_KEPT + 50 {
            rig.module.message("x".into());
        }
        rig.module.render(SMALL, 1.0, false);
        assert!(rig.module.flush(Duration::from_secs(60)));
        let calls = rig.module.poll().calls;
        assert_eq!(calls.len(), CALLS_KEPT);
        assert_eq!(calls.last().map(|call| call.kind), Some(CallKind::Render));
    }

    #[test]
    fn dropping_the_module_ends_its_thread() {
        struct Marker(mpsc::Sender<()>);
        impl Drop for Marker {
            fn drop(&mut self) {
                let _ = self.0.send(());
            }
        }
        impl Runner for Marker {
            fn render(&mut self, _: Size, _: f64, _: bool) -> Result<Frame, Fault> {
                Ok(Frame {
                    root: div(),
                    animating: false,
                    wake_at: None,
                    wake: None,
                })
            }
            fn settle(&mut self) -> Result<bool, Fault> {
                Ok(false)
            }
            fn handle(&mut self, _: Event) -> Result<Reply, Fault> {
                Ok(Reply::none())
            }
            fn lay_out(&mut self, _: Arc<Laid>) {}
        }
        let (gone, gone_rx) = mpsc::channel();
        let module = Module::spawn(|| Ok(Marker(gone)), Arc::new(Unbounded), || {});
        drop(module);
        gone_rx
            .recv_timeout(Duration::from_secs(5))
            .expect("the module was dropped with its thread");
    }
}
