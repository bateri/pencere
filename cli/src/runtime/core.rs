//! The loop: one thread, which runs all the Lua of an app, and waits for what the app waits for —
//! the timers, the pipes of the processes it started, and whatever the other threads hand it
//! (the calls of the view, the end of `serve`).
//!
//! Nothing here blocks except the `poll` at the top of a turn, and nothing holds a borrow of the
//! loop's state while Lua runs: a callback is free to start a timer or a process.

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, VecDeque};
use std::ffi::OsString;
use std::fs::OpenOptions;
use std::io::Write as _;
use std::os::fd::{AsRawFd, OwnedFd};
use std::path::PathBuf;
use std::process::Child as Process;
use std::rc::{Rc, Weak};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use mlua::{Function, Lua, MultiValue, Value};
use pencere::ViewControl;

use super::Handed;
use super::events::{Event, Events, Inbox};
use super::world::World;
use crate::files::Files;

/// Where the app's words go: `print` and the errors of the runner. With `--log` a file, because
/// the terminal is under the view while it is up; otherwise the app's output.
pub struct Log {
    file: RefCell<Option<std::fs::File>>,
    /// A worker's: what it says goes to the loop of the app, which says it where its own words go.
    forward: Option<Events>,
    /// Where the words go, where there is no file, instead of the standard error: a test's.
    sink: Option<super::world::Sink>,
}

impl Log {
    pub fn new(path: Option<PathBuf>) -> std::io::Result<Self> {
        let file = match path {
            Some(path) => Some(OpenOptions::new().create(true).append(true).open(path)?),
            None => None,
        };
        Ok(Self {
            file: RefCell::new(file),
            forward: None,
            sink: None,
        })
    }

    /// The log of a worker: every word goes to the loop of the app.
    pub fn forwarding(to: Events) -> Self {
        Self {
            file: RefCell::new(None),
            forward: Some(to),
            sink: None,
        }
    }

    /// The same, with the words that have no file going to `sink` and not to the standard error.
    #[must_use]
    pub fn into_sink(mut self, sink: Option<super::world::Sink>) -> Self {
        self.sink = sink;
        self
    }

    fn say(&self, text: &str) {
        if let Some(to) = &self.forward {
            to.send(Event::Said(text.to_owned()));
            return;
        }
        match self.file.borrow_mut().as_mut() {
            Some(file) => {
                let _ = writeln!(file, "{text}");
            }
            None => match &self.sink {
                Some(sink) => {
                    let mut held = sink
                        .lock()
                        .unwrap_or_else(std::sync::PoisonError::into_inner);
                    held.extend_from_slice(text.as_bytes());
                    held.push(b'\n');
                }
                // Written, not `eprintln!`ed: a terminal that is closed is not a reason to panic.
                None => {
                    let _ = writeln!(std::io::stderr().lock(), "{text}");
                }
            },
        }
    }

    /// What `print` says: to the log, or to the standard error where there is none (the standard output is the
    /// program's own, what `io.write` says, and a filter's data).
    pub fn print(&self, text: &str) {
        self.say(text);
    }

    /// What the runner says is wrong.
    pub fn error(&self, text: &str) {
        self.say(text);
    }
}

/// A view the app offers: what `serve` was asked, which `pencere dev` needs to make the view again
/// from the files.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ViewSpec {
    /// A page of the kit's page API, drawn by the terminal, with the pictures in `assets`.
    Lua { page: String, assets: String },
    /// A web page: the files of a directory, whose entry is `index.html`.
    Web {
        dir: String,
        access: Option<pencere::Access>,
    },
}

/// The views of the `serve` that is running, in the order the app prefers them.
#[derive(Debug, Clone)]
pub struct ServePlan {
    pub views: Vec<ViewSpec>,
}

/// How an app ends.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Exit {
    /// The app finished; its status.
    Done(i32),
    /// The app raised an error that nothing caught.
    Failed(String),
    /// The files changed and `pencere dev` starts the app again.
    Restart,
}

struct Timer {
    id: u64,
    due: Instant,
    /// How long it waits when it is started or reset without a time of its own.
    delay: Duration,
    every: Option<Duration>,
    func: Function,
}

pub struct Stream {
    pub fd: OwnedFd,
    pub buffer: Vec<u8>,
    pub handler: Option<Function>,
    pub open: bool,
    /// Given as it is read, in pieces, and not as lines: output that is not text.
    pub raw: bool,
    /// What was read and its handler has not been given yet: it is given one at a time, in order, and
    /// the stream is not read while there is any.
    pub queue: VecDeque<Vec<u8>>,
    /// The handler is running for a line.
    pub busy: bool,
    /// `deliver` is giving lines: one that is answered at once is followed by the next in its loop.
    pub driving: bool,
}

impl Stream {
    /// The stream is over, or is no longer read: what is left in the buffer (the last line, which
    /// has no end) goes to the handler, and nothing more is read.
    /// Whether what was read has not been through the handler yet.
    pub fn pending(&self) -> bool {
        self.busy || !self.queue.is_empty()
    }

    fn finish(&mut self, out: &mut Vec<Vec<u8>>) {
        self.open = false;
        let rest = std::mem::take(&mut self.buffer);
        if !rest.is_empty() && self.handler.is_some() {
            out.push(rest);
        }
    }
}

pub struct Child {
    pub id: u64,
    pub process: Process,
    pub stdout: Stream,
    pub stderr: Stream,
    pub on_exit: Option<Function>,
    /// How many bytes the two streams together may say before the program is ended (`max_output`).
    pub limit: Option<usize>,
    /// How many bytes the streams have said so far, line ends included.
    pub produced: usize,
    /// The program said more than `limit` and was ended for it.
    pub overflowed: bool,
    /// When the program was ended by force. Its streams are given a moment to say what they have and
    /// then no longer waited for: a program it started that went into a group of its own keeps a
    /// pipe open, and the app must not wait for that.
    pub killed_at: Option<Instant>,
    /// What the program says over `limit` is dropped and the program goes on (`overflow = "cut"`).
    pub cut: bool,
    /// When the program was seen to have ended while something it started still held a pipe: what is in
    /// the pipes is given a moment and the app is told then, not when that something ends.
    pub exited_at: Option<Instant>,
}

impl Child {
    /// Sends a signal to the program and to everything it started: it runs in a group of its own,
    /// so that a shell with a pipeline in it, or a program with children, is ended whole and not
    /// only at its head.
    pub fn signal(&self, signal: libc::c_int) {
        signal_group(self.process.id(), signal);
    }
}

/// A signal to the group of processes whose leader is `pid`, which is a program this one started
/// and has not yet seen end (a group's number is not taken again while one of its members lives).
pub(super) fn signal_group(pid: u32, signal: libc::c_int) {
    let Ok(pid) = libc::pid_t::try_from(pid) else {
        return;
    };
    // SAFETY: a signal to a group of processes that this one started.
    unsafe {
        libc::kill(-pid, signal);
    }
}

/// A program that ended: what to tell the app, its exit code, the signal that ended it, and whether it
/// was ended for saying too much.
type Finished = (Option<Function>, Option<i32>, Option<i32>, bool);

/// How long the streams of a program that was ended by force are waited for.
const KILLED_GRACE: Duration = Duration::from_millis(250);

/// How much of one pipe is read in one turn. The loop then goes back to waiting and to the app, so
/// that a program that says more than the app can follow does not fill the memory with it.
const TURN_BYTES: usize = 256 * 1024;

/// How much of a test's clock the loop of an app lets an answer take on, by jumping from timer to timer: ten
/// minutes of the program's time. Past it the clock goes on with the machine's.
const MOST_TAKEN_ON: f64 = 600.0;

/// What the loop does with the clock of a test.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Step {
    /// Nothing moves it.
    Stand,
    /// Nothing but timers could end the wait: it is taken on to the first of them.
    Jump,
    /// Something is waited for that has a clock of its own that reads this one (a worker's call), or the
    /// jumps there were are used up: it moves as the machine's does.
    Flow,
}

/// The `serve` that is running: what its view's calls and topics are in Lua.
pub struct ServeRun {
    pub calls: HashMap<String, Function>,
    pub topics: HashMap<String, Function>,
    pub done: Function,
    /// What the app said to be told when the terminal names itself (`on_host`).
    pub on_host: Option<Function>,
    /// The thread the library's `serve` runs on.
    pub thread: Option<JoinHandle<()>>,
}

pub struct Core {
    pub events: Events,
    inbox: Inbox,
    pub files: Files,
    pub args: Vec<OsString>,
    pub name: String,
    pub log: Log,
    pub control: ViewControl,
    pub plan: Arc<Mutex<Option<ServePlan>>>,
    /// `pencere dev` has asked for the app to start again: nothing of it runs from now on.
    pub restart: Arc<AtomicBool>,
    /// What the app finds around it: its variables, its directory, whether it has a terminal.
    pub world: Rc<World>,
    /// Where the app's view goes instead of the terminal, when it is handed over.
    pub hand: Option<Sender<Handed>>,
    me: Weak<Core>,
    timers: RefCell<Vec<Timer>>,
    next_id: Cell<u64>,
    pub children: RefCell<Vec<Child>>,
    /// The reading of standard input, while there is one.
    pub stdin: RefCell<Option<super::stdin::Stdin>>,
    /// A task waits for a line or some bytes of the input (`io.read_line`, `io.read`).
    pub stdin_want: RefCell<Option<super::stdin::Want>>,
    pub serve: RefCell<Option<ServeRun>>,
    pub sub_ends: RefCell<HashMap<u64, Vec<Function>>>,
    /// The directories being watched, by number: what to call, and the watch itself.
    pub watches: RefCell<HashMap<u64, (Function, super::watch::Watcher)>>,
    /// The functions the app asked to be called when a signal comes (`process.on_signal`).
    pub signals: RefCell<Vec<super::signals::Hook>>,
    /// The files being moved with the view, by number.
    pub transfers: RefCell<super::transfer::Transfers>,
    /// The jobs that run off the loop, by number.
    pub jobs: RefCell<super::work::Jobs>,
    /// By how much the clock of a test was taken on, by jumps, since a call of the view was last owed
    /// nothing (it is counted anew at the next call: `Core::turn` and `serve::on_call`).
    pub taken_on: Cell<f64>,
    /// Since when the clock of a test has been flowing with the machine's, while a worker's call is waited for.
    flowing: Cell<Option<Instant>>,
    /// The calls of the view that handlers have taken and not answered.
    pub owing: RefCell<Vec<super::serve::Owed>>,
    /// The workers the app made, for its end to stop those that are still held.
    pub workers: RefCell<Vec<std::rc::Weak<super::worker::Pool>>>,
    /// What a handler asked to be called when the view gives its call up, by the number of the hook.
    pub call_cancels: RefCell<HashMap<u64, Function>>,
    /// The `task` function of the prelude.
    task: RefCell<Option<Function>>,
    exit: RefCell<Option<Exit>>,
    /// What a shell would call the app if it ended now: that of the last view, 128 and a signal
    /// number if a signal ended it.
    pub status: Cell<i32>,
    /// Whether the app said how it ends (`exit(code)`): what the view's end would say is not then its status.
    pub status_said: Cell<bool>,
    /// What the app failed with, kept until the app is over (what is pending is ended first).
    pub failure: RefCell<Option<String>>,
    lua: Lua,
}

impl Core {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        lua: Lua,
        events: Events,
        inbox: Inbox,
        files: Files,
        args: Vec<OsString>,
        name: String,
        log: Log,
        control: ViewControl,
        plan: Arc<Mutex<Option<ServePlan>>>,
        restart: Arc<AtomicBool>,
        me: Weak<Core>,
        world: Rc<World>,
        hand: Option<Sender<Handed>>,
    ) -> Self {
        Self {
            events,
            inbox,
            files,
            args,
            name,
            log,
            control,
            plan,
            restart,
            world,
            hand,
            me,
            timers: RefCell::new(Vec::new()),
            next_id: Cell::new(1),
            children: RefCell::new(Vec::new()),
            stdin: RefCell::new(None),
            stdin_want: RefCell::new(None),
            serve: RefCell::new(None),
            sub_ends: RefCell::new(HashMap::new()),
            watches: RefCell::new(HashMap::new()),
            signals: RefCell::new(Vec::new()),
            transfers: RefCell::new(HashMap::new()),
            jobs: RefCell::new(HashMap::new()),
            taken_on: Cell::new(0.0),
            flowing: Cell::new(None),
            owing: RefCell::new(Vec::new()),
            workers: RefCell::new(Vec::new()),
            call_cancels: RefCell::new(HashMap::new()),
            task: RefCell::new(None),
            exit: RefCell::new(None),
            status: Cell::new(0),
            status_said: Cell::new(false),
            failure: RefCell::new(None),
            lua,
        }
    }

    pub fn lua(&self) -> &Lua {
        &self.lua
    }

    /// A weak hold on this loop, for a handle that must not keep it alive.
    pub fn weak(&self) -> Weak<Core> {
        Weak::clone(&self.me)
    }

    /// This loop, shared: what Lua holds on to when it holds a handle.
    pub fn rc(&self) -> Rc<Core> {
        // The loop lives in an `Rc` from its making to its end.
        self.me
            .upgrade()
            .unwrap_or_else(|| unreachable!("the loop is in an Rc"))
    }

    pub fn id(&self) -> u64 {
        let id = self.next_id.get();
        self.next_id.set(id + 1);
        id
    }

    /// Lets go of what other threads have handed this loop and it has not taken: what holds an answer owed
    /// tells whoever waits for it as it goes.
    pub fn discard_events(&self) {
        drop(self.inbox.take());
    }

    pub fn set_task(&self, task: Function) {
        *self.task.borrow_mut() = Some(task);
    }

    /// The app is over, unless it already ended some other way first.
    pub fn end(&self, exit: Exit) {
        let mut slot = self.exit.borrow_mut();
        if slot.is_none() {
            *slot = Some(exit);
        }
    }

    pub fn exit(&self) -> Option<Exit> {
        self.exit.borrow().clone()
    }

    /// How the app ends once it is over: with what it failed with, or with its status.
    pub fn outcome(&self) -> Exit {
        match self.failure.borrow().clone() {
            Some(text) => Exit::Failed(text),
            None => Exit::Done(self.status.get()),
        }
    }

    // ---- running Lua -----------------------------------------------------------------

    /// Runs `func` as a task (a coroutine the runtime resumes when what it waits for has come),
    /// with `done` and `fail` for how it ends, if it has any.
    pub fn run_task(&self, func: Function, handlers: Value, args: Vec<Value>) {
        let Some(task) = self.task.borrow().clone() else {
            return;
        };
        let mut all = vec![Value::Function(func), handlers];
        all.extend(args);
        if let Err(why) = task.call::<()>(MultiValue::from_iter(all)) {
            self.log.error(&format!("pencere: {why}"));
        }
    }

    /// Runs a callback of the app, whose end nobody waits for.
    pub fn callback(&self, func: Function, args: Vec<Value>) {
        self.run_task(func, Value::Nil, args);
    }

    // ---- timers ----------------------------------------------------------------------

    /// Starts a timer; `None` where the moment is further off than the clock can say.
    pub fn add_timer(
        &self,
        after: Duration,
        every: Option<Duration>,
        func: Function,
    ) -> Option<u64> {
        let due = self.world.instant_now().checked_add(after)?;
        let id = self.id();
        self.timers.borrow_mut().push(Timer {
            id,
            due,
            delay: after,
            every,
            func,
        });
        Some(id)
    }

    /// Makes a timer that is waiting wait again from now, for `delay` (what it had, by default; a timer that
    /// runs again takes it for the time between its runs). Whether it was waiting; `None` where the moment
    /// is further off than the clock can say.
    pub fn reset_timer(&self, id: u64, delay: Option<Duration>) -> Option<bool> {
        let mut timers = self.timers.borrow_mut();
        let Some(timer) = timers.iter_mut().find(|timer| timer.id == id) else {
            return Some(false);
        };
        let delay = delay.unwrap_or(timer.delay);
        timer.due = self.world.instant_now().checked_add(delay)?;
        timer.delay = delay;
        if timer.every.is_some() {
            timer.every = Some(delay);
        }
        Some(true)
    }

    pub fn cancel_timer(&self, id: u64) -> bool {
        let mut timers = self.timers.borrow_mut();
        let before = timers.len();
        timers.retain(|timer| timer.id != id);
        timers.len() != before
    }

    pub fn has_timer(&self, id: u64) -> bool {
        self.timers.borrow().iter().any(|timer| timer.id == id)
    }

    fn fire_timers(&self) {
        let now = self.world.instant_now();
        let mut due = Vec::new();
        {
            let mut timers = self.timers.borrow_mut();
            timers.sort_by_key(|timer| timer.due);
            let mut index = 0;
            while let Some(timer) = timers.get_mut(index) {
                if timer.due > now {
                    break;
                }
                due.push(timer.func.clone());
                match timer.every {
                    // A timer that fell behind does not fire for each tick it missed.
                    // One whose next moment is out of the clock's range is over.
                    Some(every) => {
                        let next = timer.due.checked_add(every).map(|next| {
                            if next <= now {
                                now.checked_add(every)
                            } else {
                                Some(next)
                            }
                        });
                        if let Some(Some(next)) = next {
                            timer.due = next;
                            index += 1;
                        } else {
                            timers.remove(index);
                        }
                    }
                    None => {
                        timers.remove(index);
                    }
                }
            }
        }
        for func in due {
            self.callback(func, Vec::new());
            if self.exit().is_some() {
                return;
            }
        }
    }

    fn next_timer(&self) -> Option<Instant> {
        self.timers.borrow().iter().map(|timer| timer.due).min()
    }

    // ---- the turn --------------------------------------------------------------------

    /// What the loop does with the clock of a test, at this turn: see [`Step`].
    fn clock_step(&self) -> Step {
        let page = self.world.page_waits();
        let quiet = self.children.borrow().is_empty()
            && self.transfers.borrow().is_empty()
            // A page's test: a watch or the registration of a reader of the standard input are not waited
            // for, they say nothing the answer needs (a read that waits is); a program run to its end has
            // nothing else to wait for.
            && match page {
                Some(waits) => waits && self.stdin_want.borrow().is_none() && self.owes_the_view(),
                None => {
                    self.stdin.borrow().is_none()
                        && self.stdin_want.borrow().is_none()
                        && self.watches.borrow().is_empty()
                        && self.serve.borrow().is_none()
                }
            };
        if !quiet {
            return Step::Stand;
        }
        let jobs = self.jobs.borrow();
        if jobs.is_empty() {
            Step::Jump
        } else if super::work::workers_only(&jobs) {
            // A worker waits on a clock of its own that reads this one: it moves with the machine's.
            Step::Flow
        } else {
            Step::Stand
        }
    }

    /// Whether a call of the view has not been answered, and the view has not given it up. (What is
    /// answered, given up or dropped is forgotten here.)
    fn owes_the_view(&self) -> bool {
        let mut owed = self.owing.borrow_mut();
        owed.retain(|call| !call.answered.get() && !call.call.is_cancelled());
        !owed.is_empty()
    }

    /// Whether anything is left that could wake the loop.
    pub fn is_waiting(&self) -> bool {
        !self.timers.borrow().is_empty()
            || !self.children.borrow().is_empty()
            || self.stdin.borrow().is_some()
            || self.stdin_want.borrow().is_some()
            || !self.watches.borrow().is_empty()
            || !self.transfers.borrow().is_empty()
            || !self.jobs.borrow().is_empty()
            || self.serve.borrow().is_some()
    }

    /// One turn: wait for something to happen (at most `wait`), and run what it is.
    pub fn turn(&self, wait: Duration) {
        let mut fds = vec![libc::pollfd {
            fd: self.inbox.fd(),
            events: libc::POLLIN,
            revents: 0,
        }];
        let mut watched: Vec<(u64, bool)> = Vec::new();
        let mut reaping = false;
        let mut watching_children = false;
        for child in self.children.borrow().iter() {
            for (stream, is_err) in [(&child.stdout, false), (&child.stderr, true)] {
                // A stream whose handler has not caught up is not read: what it says waits in the pipe,
                // and the program that says more than the app takes in waits to say it.
                if stream.open && !stream.pending() {
                    fds.push(libc::pollfd {
                        fd: stream.fd.as_raw_fd(),
                        events: libc::POLLIN,
                        revents: 0,
                    });
                    watched.push((child.id, is_err));
                }
            }
            // A program is looked for ending when its pipes are closed, and also when they are not: one that
            // started another that keeps them open has ended all the same.
            if (!child.stdout.open && !child.stderr.open)
                || child.killed_at.is_some()
                || child.exited_at.is_some()
            {
                reaping = true;
            }
            watching_children = true;
        }
        // The signals the app asked for are told by a descriptor.
        let signalled = if self.signals.borrow().is_empty() {
            None
        } else {
            super::signals::watched()
        };
        let signal_at = signalled.map(|fd| {
            fds.push(libc::pollfd {
                fd,
                events: libc::POLLIN,
                revents: 0,
            });
            fds.len() - 1
        });
        // Standard input is the last descriptor, after the processes' pipes.
        let reading = super::stdin::watched(self);
        if let Some(fd) = reading {
            fds.push(libc::pollfd {
                fd,
                events: libc::POLLIN,
                revents: 0,
            });
        }
        let mut timeout = wait;
        if reading.is_some() && super::stdin::ready(self) {
            // What was read past a line is given to the reading, or answers a wait, without waiting.
            timeout = Duration::ZERO;
        }
        if let Some(due) = self.next_timer() {
            timeout = timeout.min(due.saturating_duration_since(self.world.instant_now()));
        }
        // A test's clock moves without waking the loop: it is looked at often. And where the test's
        // program has nothing to wait for but its timers, the clock is taken on to the first of them.
        if self.world.has_clock() {
            timeout = timeout.min(Duration::from_millis(10));
            if !self.owes_the_view() {
                // Nothing is owed now: what the answers took on is counted anew at the next call. (Not
                // by whether the page looks now: it looks again every few milliseconds of one wait.)
                self.taken_on.set(0.0);
            }
            let step = if self.world.can_jump() {
                self.clock_step()
            } else {
                Step::Stand
            };
            let step = match (step, self.next_timer()) {
                (Step::Jump, Some(due)) => {
                    let by = due
                        .saturating_duration_since(self.world.instant_now())
                        .as_secs_f64();
                    let room = MOST_TAKEN_ON - self.taken_on.get();
                    // What an answer may take the clock on by is bounded: a wait that nothing ends (a
                    // watch that is never told) does not run the program's time away, it takes what is
                    // left of the room and goes on as the machine's does from there.
                    if self.world.page_waits().is_none() || by <= room {
                        self.taken_on.set(self.taken_on.get() + by);
                        self.world.jump_to(due);
                        timeout = Duration::ZERO;
                        Step::Stand
                    } else {
                        self.taken_on.set(MOST_TAKEN_ON);
                        if room > 0.0 {
                            let left = Duration::from_secs_f64(room);
                            self.world.jump_to(self.world.instant_now() + left);
                        }
                        Step::Flow
                    }
                }
                (Step::Jump, None) => Step::Stand,
                (other, _) => other,
            };
            if step == Step::Flow {
                let now = Instant::now();
                if let Some(before) = self.flowing.replace(Some(now)) {
                    let by = now
                        .saturating_duration_since(before)
                        .min(Duration::from_millis(100));
                    self.world.jump_to(self.world.instant_now() + by);
                }
            } else {
                self.flowing.set(None);
            }
        }
        if reaping {
            // A process that closed its pipes is waited for by looking; there is nothing to poll.
            timeout = timeout.min(Duration::from_millis(15));
        } else if watching_children {
            timeout = timeout.min(Duration::from_millis(50));
        }
        let millis = i32::try_from(timeout.as_millis() + 1).unwrap_or(i32::MAX);
        // SAFETY: polls descriptors that are ours and alive for the call.
        let ready = unsafe { libc::poll(fds.as_mut_ptr(), fds.len() as libc::nfds_t, millis) };
        if self.restart.load(Ordering::SeqCst) {
            self.end(Exit::Restart);
            return;
        }
        if ready < 0 {
            // A signal woke us (the library's handlers are installed without restart): look again.
            return;
        }
        for event in self.inbox.take() {
            self.handle(event);
            if self.exit().is_some() {
                return;
            }
        }
        if signal_at.is_some_and(|at| fds.get(at).is_some_and(|pollfd| pollfd.revents != 0)) {
            super::signals::told(self);
        }
        for (pollfd, (id, is_err)) in fds.iter().skip(1).zip(&watched) {
            if pollfd.revents != 0 {
                self.read_child(*id, *is_err);
            }
        }
        // A hang-up (the writer is gone) is read as well: the read says the input has ended.
        if reading.is_some()
            && (super::stdin::ready(self) || fds.last().is_some_and(|pollfd| pollfd.revents != 0))
        {
            super::stdin::read(self);
        }
        self.reap();
        if self.exit().is_none() {
            self.fire_timers();
        }
    }

    fn handle(&self, event: Event) {
        super::serve::handle(self, event);
    }

    // ---- processes -------------------------------------------------------------------

    fn read_child(&self, id: u64, is_err: bool) {
        // The handler and the lines to give it, for each stream that has some.
        {
            let mut children = self.children.borrow_mut();
            let Some(child) = children.iter_mut().find(|child| child.id == id) else {
                return;
            };
            let signal_pid = child.process.id();
            let Child {
                stdout,
                stderr,
                limit,
                produced,
                overflowed,
                killed_at,
                cut,
                ..
            } = child;
            let (stream, other) = if is_err {
                (stderr, stdout)
            } else {
                (stdout, stderr)
            };
            let mut lines: Vec<Vec<u8>> = Vec::new();
            let mut ended_for_size = false;
            let mut taken = 0usize;
            let mut chunk = [0u8; 16384];
            while taken < TURN_BYTES {
                // SAFETY: reads into a buffer of ours from a descriptor of ours.
                let got = unsafe {
                    libc::read(
                        stream.fd.as_raw_fd(),
                        chunk.as_mut_ptr().cast(),
                        chunk.len(),
                    )
                };
                if got > 0 {
                    let got = got as usize;
                    taken += got;
                    let mut piece = chunk.get(..got).unwrap_or_default();
                    // Counted as it is read, before anything is made of it (a line, an entry in a
                    // table): what is more than the program may say is not kept.
                    if let Some(limit) = *limit {
                        let room = limit.saturating_sub(*produced);
                        if piece.len() > room {
                            piece = piece.get(..room).unwrap_or_default();
                            if *cut {
                                // The program goes on and is not heard past the limit.
                                *overflowed = true;
                            } else {
                                ended_for_size = true;
                            }
                        }
                    }
                    *produced += piece.len();
                    stream.buffer.extend_from_slice(piece);
                    split_lines(stream, &mut lines);
                    if ended_for_size {
                        break;
                    }
                    continue;
                }
                if got == 0 {
                    stream.finish(&mut lines);
                } else {
                    let error = std::io::Error::last_os_error();
                    if error.kind() == std::io::ErrorKind::Interrupted {
                        continue;
                    }
                    if error.kind() != std::io::ErrorKind::WouldBlock {
                        stream.open = false;
                    }
                }
                break;
            }
            let mut others: Vec<Vec<u8>> = Vec::new();
            if ended_for_size {
                // More than it may say: the program is ended whole, and what it was in the middle of
                // saying is the end of what the app hears.
                *overflowed = true;
                stream.finish(&mut lines);
                other.finish(&mut others);
                signal_group(signal_pid, libc::SIGKILL);
                killed_at.get_or_insert_with(Instant::now);
            }
            if stream.handler.is_some() {
                stream.queue.extend(lines);
            }
            if other.handler.is_some() {
                other.queue.extend(others);
            }
        }
        self.deliver(id, is_err);
        self.deliver(id, !is_err);
    }

    /// Gives the handler of a stream the next line it has not been given, if it is not busy with
    /// one: a line is a task, and the next is given when it has ended. (A handler that answers at
    /// once is followed by the next in this loop, not by a call within a call.)
    fn deliver(&self, id: u64, is_err: bool) {
        loop {
            let (handler, line) = {
                let mut children = self.children.borrow_mut();
                let Some(child) = children.iter_mut().find(|child| child.id == id) else {
                    return;
                };
                let stream = if is_err {
                    &mut child.stderr
                } else {
                    &mut child.stdout
                };
                if stream.busy || stream.driving {
                    return;
                }
                let (Some(handler), Some(line)) =
                    (stream.handler.clone(), stream.queue.pop_front())
                else {
                    return;
                };
                stream.busy = true;
                stream.driving = true;
                (handler, line)
            };
            self.run_line(id, is_err, handler, &line);
            let mut children = self.children.borrow_mut();
            let Some(child) = children.iter_mut().find(|child| child.id == id) else {
                return;
            };
            let stream = if is_err {
                &mut child.stderr
            } else {
                &mut child.stdout
            };
            stream.driving = false;
            // A handler that waits is followed by the next when it has ended.
            if stream.busy || self.exit().is_some() {
                return;
            }
        }
    }

    fn run_line(&self, id: u64, is_err: bool, handler: Function, line: &[u8]) {
        let Ok(text) = self.lua.create_string(line) else {
            self.set_idle(id, is_err);
            return;
        };
        let weak = self.weak();
        let next = move |_: &Lua, _: mlua::MultiValue| {
            if let Some(core) = weak.upgrade() {
                core.line_given(id, is_err);
            }
            Ok(())
        };
        let handlers = (|| -> mlua::Result<mlua::Table> {
            let handlers = self.lua.create_table()?;
            handlers.set("done", self.lua.create_function(next.clone())?)?;
            handlers.set("fail", self.lua.create_function(next)?)?;
            // A failure of the handler is told in the log by the runner, not answered to anybody.
            handlers.set("reports", false)?;
            Ok(handlers)
        })();
        match handlers {
            Ok(handlers) => {
                self.run_task(handler, Value::Table(handlers), vec![Value::String(text)]);
            }
            Err(_) => self.set_idle(id, is_err),
        }
    }

    fn set_idle(&self, id: u64, is_err: bool) {
        let mut children = self.children.borrow_mut();
        if let Some(child) = children.iter_mut().find(|child| child.id == id) {
            let stream = if is_err {
                &mut child.stderr
            } else {
                &mut child.stdout
            };
            stream.busy = false;
        }
    }

    /// The handler of a stream is through with a line: the next is given.
    fn line_given(&self, id: u64, is_err: bool) {
        self.set_idle(id, is_err);
        if self.exit().is_none() {
            self.deliver(id, is_err);
        }
    }

    /// Finds the processes that have ended and whose output has been read to its end.
    fn reap(&self) {
        let mut finished: Vec<Finished> = Vec::new();
        {
            let mut children = self.children.borrow_mut();
            children.retain_mut(|child| {
                // A program that ended while something it started holds a pipe is told of after a moment, as
                // one that was ended by force: it is its own end the app waits for.
                let status = child.process.try_wait();
                if matches!(status, Ok(Some(_))) {
                    child.exited_at.get_or_insert_with(Instant::now);
                }
                let waiting_for_streams = child.stdout.open
                    || child.stderr.open
                    || child.stdout.pending()
                    || child.stderr.pending();
                let given_up = child
                    .killed_at
                    .is_some_and(|at| at.elapsed() >= KILLED_GRACE)
                    || child
                        .exited_at
                        .is_some_and(|at| at.elapsed() >= KILLED_GRACE);
                if waiting_for_streams && !given_up {
                    return true;
                }
                match status {
                    Ok(Some(status)) => {
                        use std::os::unix::process::ExitStatusExt as _;
                        super::ending::remove(child.process.id());
                        finished.push((
                            child.on_exit.take(),
                            status.code(),
                            status.signal(),
                            child.overflowed,
                        ));
                        false
                    }
                    Ok(None) => true,
                    Err(_) => {
                        super::ending::remove(child.process.id());
                        finished.push((child.on_exit.take(), None, None, child.overflowed));
                        false
                    }
                }
            });
        }
        for (on_exit, code, signal, overflowed) in finished {
            if let Some(on_exit) = on_exit {
                let number = |n: Option<i32>| n.map_or(Value::Nil, |n| Value::Number(f64::from(n)));
                self.callback(
                    on_exit,
                    vec![number(code), number(signal), Value::Boolean(overflowed)],
                );
                if self.exit().is_some() {
                    return;
                }
            }
        }
    }

    /// The app is over: the processes it started are asked to end, and ended if they do not.
    pub fn stop_children(&self) {
        let children = std::mem::take(&mut *self.children.borrow_mut());
        if children.is_empty() {
            return;
        }
        let mut waiting: Vec<Process> = Vec::new();
        for mut child in children {
            child.signal(libc::SIGTERM);
            if child.process.try_wait().ok().flatten().is_none() {
                waiting.push(child.process);
            } else {
                super::ending::remove(child.process.id());
            }
        }
        let until = Instant::now() + Duration::from_millis(400);
        while !waiting.is_empty() && Instant::now() < until {
            waiting.retain_mut(|process| {
                let running = process.try_wait().ok().flatten().is_none();
                if !running {
                    super::ending::remove(process.id());
                }
                running
            });
            std::thread::sleep(Duration::from_millis(10));
        }
        for mut process in waiting {
            signal_group(process.id(), libc::SIGKILL);
            let _ = process.wait();
            super::ending::remove(process.id());
        }
    }

    /// Lets go of everything Lua holds, so that the Lua state can be dropped: the functions the
    /// module is made of hold this loop, and this loop holds the Lua state they are in; `pencere
    /// dev` runs an app many times in one process, and each run must be gone when the next begins.
    pub fn clear(&self) {
        // The workers are stopped, and the programs they started are given a moment to end.
        let workers = std::mem::take(&mut *self.workers.borrow_mut());
        for pool in workers.iter().filter_map(std::rc::Weak::upgrade) {
            pool.end_with_app(&self.events, Duration::from_millis(1500));
        }
        let globals = self.lua.globals();
        for name in ["print", "warn", "require"] {
            let _ = globals.raw_set(name, Value::Nil);
        }
        self.timers.borrow_mut().clear();
        // Stopped (the threads of the watches are waited for) before the functions they call go.
        let watches: Vec<_> = self.watches.borrow_mut().drain().collect();
        drop(watches);
        *self.serve.borrow_mut() = None;
        *self.stdin.borrow_mut() = None;
        super::stdin::unwant(self);
        self.transfers.borrow_mut().clear();
        self.jobs.borrow_mut().clear();
        self.call_cancels.borrow_mut().clear();
        self.sub_ends.borrow_mut().clear();
        *self.task.borrow_mut() = None;
        for child in self.children.borrow_mut().iter_mut() {
            child.stdout.handler = None;
            child.stderr.handler = None;
            child.on_exit = None;
        }
        // Collected twice: what the first collection finalizes is freed by the second.
        let _ = self.lua.gc_collect();
        let _ = self.lua.gc_collect();
    }
}

/// The lines in a stream's buffer, taken out of it.
fn split_lines(stream: &mut Stream, out: &mut Vec<Vec<u8>>) {
    if stream.handler.is_none() {
        // Nobody is told, and nothing is kept.
        stream.buffer.clear();
        return;
    }
    if stream.raw {
        let piece = std::mem::take(&mut stream.buffer);
        if !piece.is_empty() {
            out.push(piece);
        }
        return;
    }
    // A line that never ends is not kept for ever.
    const LONGEST: usize = 1 << 20;
    // Looked through once, and what was taken out is dropped from the buffer once: dropping it a line
    // at a time moves the rest of the buffer every time.
    let mut from = 0usize;
    while let Some(rest) = stream.buffer.get(from..) {
        let (end, next) = match rest.iter().position(|byte| *byte == b'\n') {
            Some(at) => (from + at, from + at + 1),
            None if rest.len() >= LONGEST => (stream.buffer.len(), stream.buffer.len()),
            None => break,
        };
        let mut line = stream.buffer.get(from..end).unwrap_or_default().to_vec();
        if line.last() == Some(&b'\r') {
            line.pop();
        }
        out.push(line);
        from = next;
    }
    stream.buffer.drain(..from);
}

/// A loop that runs no script, for the tests that look at what it does with what it holds.
#[cfg(test)]
pub(super) fn bare() -> Rc<Core> {
    use crate::runtime::events::channel_pair;
    let (events, inbox) = channel_pair().expect("a loop's channel");
    Rc::new_cyclic(|me| {
        Core::new(
            Lua::new(),
            events,
            inbox,
            Files::packed(std::collections::BTreeMap::new()),
            Vec::new(),
            "test".into(),
            Log::new(None).expect("a log"),
            ViewControl::new(),
            Arc::new(Mutex::new(None)),
            Arc::new(AtomicBool::new(false)),
            me.clone(),
            Rc::new(World::new(None)),
            None,
        )
    })
}
