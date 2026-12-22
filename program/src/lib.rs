//! `pencere`: show a view in the pane of the terminal your program runs in.
//!
//! A program that runs in a terminal that hosts pencere can ask it for a view — a web page or
//! a Lua script the terminal draws itself — that takes the pane the way
//! `vim` takes it, and gives it back when it is done. This crate is the program's side of the
//! protocol: it asks the terminal what it can show, opens the view, sends the files the terminal
//! lacks, answers the calls of the view and feeds its subscriptions, and, on the way out, leaves
//! the terminal as it found it. No async runtime: the view's handlers run on threads of their
//! own and the crate's event loop is the thread that called [`serve`].
//!
//! ```no_run
//! use pencere::{Bundle, Options, Outcome, View, ViewError};
//! use serde_json::json;
//!
//! # fn main() -> Result<(), pencere::Error> {
//! let page = Bundle::from_dir("view", "index.html")?;
//! let outcome = pencere::serve(
//!     Options::new()
//!         .view(View::web(page))
//!         .program("containers")
//!         .title("Containers")
//!         .call("list", |_params, _call| Ok(json!({ "containers": [] })))
//!         .call("stop", |params, _call| match params["id"].as_str() {
//!             Some(id) => Ok(json!({ "stopped": id })),
//!             None => Err(ViewError::with_message("bad-params", "which container?")),
//!         })
//!         // Runs when no view is shown, after the terminal is given back.
//!         .fallback(|_why| println!("no containers to show")),
//! )?;
//! if let Outcome::Closed(closed) = outcome {
//!     println!("the view closed ({:?})", closed.by);
//! }
//! # Ok(())
//! # }
//! ```
//!
//! What the crate does so that a program does not have to (specification §4.9 to §10.4):
//!
//! * the **handshake**: a `hello` and the fence `CSI c`, an answer within two seconds or no
//!   host, and a late answer to the fence read and thrown away so that it does not reach the
//!   shell as typed text;
//! * the **modes** of the tty: non-canonical, echo off, signals on, the input read without ever
//!   waiting; given back on every path out, a panic included;
//! * the **signals**: ⌃C, `SIGTERM`, `SIGHUP` and ⌃\ end the view with a `bye`, wait up to half a
//!   second for the terminal's `closed`, throw away what is left unread and give the terminal
//!   back; ⌃Z gives the terminal back, stops the program, and takes it again when it continues;
//!   once the terminal has hung up, `SIGHUP` stays ignored after `serve` returns, so that the
//!   kernel's signal for the same hangup does not end the program before what it does next;
//! * the **alternate screen**, entered before the `open` and left on the way out;
//! * the **writes**: one thread writes, a few bytes at a time while the tty has room, so a
//!   terminal that is not reading cannot keep the program from reading or from leaving.
//!
//! The program must not print while the view is up: the terminal is the view's. What a page of the
//! kit prints (its `print` and `warn`) comes to the program as a line for [`Options::log`], where the
//! program puts it in a log of its own.
//!
//! A program that goes on after its view, or reloads the view as its files change, closes it and
//! shows another with a [`ViewControl`] (§10.8); one that runs a shell or an editor in its pane
//! lends it the terminal with [`ViewControl::hand_off`], and its view comes back when that ends.
//!
//! A `lua` view has files beside its bundle: the program
//! attaches files for it to draw ([`ViewControl::attach`]), receives a file the person gave the
//! view ([`ViewControl::receive`]) and writes to the place the person chose in the Save panel
//! ([`ViewControl::send`]).
//!
//! The same handlers are served with no terminal by a [`Conversation`]: for the program's tests,
//! and for a host that runs the view in the same process.
//!
//! Where the terminal hosts no view, a program may carry a host of its own that draws the view in the
//! terminal itself, as pictures where the terminal shows them ([`Options::screen`]): the program's options and the terminal, as a
//! [`Tty`], are handed to it, and `serve` returns how the view closed as any view's. The
//! environment variable [`SCREEN_VARIABLE`] forces it (`1`, even where a terminal hosts views) or
//! keeps it from running (`0`). In tmux and screen ([`in_multiplexer`]) the terminal is not asked
//! first either: neither passes the question to a host, and both keep what they are sent in such a
//! string for the title of the window. Where the environment only may say so (`TMUX` or `STY`, which a
//! terminal started from a shell in them has too) the terminal is asked what it is, and the host is
//! asked only if it is neither.

#![deny(unsafe_code)]
#![warn(missing_docs)]

/// The README's example is compiled with the crate's other documentation.
#[cfg(doctest)]
#[doc = include_str!("../README.md")]
struct ReadmeExamples;

mod app;
mod bundle;
mod control;
mod conversation;
mod exchange;
mod files;
mod folder;
mod folder_read;
#[allow(unsafe_code)]
mod foreground;
mod handlers;
mod here;
mod host;
mod link;
mod log;
mod opening;
mod payload;
#[allow(unsafe_code)]
mod pipes;
mod probe;
mod resume;
#[allow(unsafe_code)]
mod screen;
mod session;
mod staged;
mod status;
#[allow(unsafe_code)]
mod terminal;
mod view;

use std::collections::HashMap;
use std::fmt;
use std::io;
use std::sync::Arc;
use std::time::Duration;

use serde::Serialize;
use serde_json::Value;

pub use app::{App, DEV_VARIABLE, build};
pub use bundle::{Bundle, BundleError, File};
pub use control::{CloseResult, HandOff, HandOffResult, ReopenResult, ViewControl};
pub use conversation::{
    Attached, Conversation, EntryKind, Finishing, Lent, Listing, Making, OpeningFile, Reading,
    Said, Writing,
};
pub use files::{
    FileError, MAX_ATTACHED_FILE, MAX_ATTACHED_FILES, MAX_ATTACHED_TOTAL, MAX_PIECE, is_lent,
    safe_name,
};
pub use folder::{Entry, FolderSent, LeftOut, LeftOutReason};
pub use folder_read::{
    FolderEntry, FolderPage, FolderProgress, FolderReceived, ListedKind, OpenedFile,
};
pub use handlers::{Answer, Call, Subscription, ViewError};
pub use host::Host;
pub use log::{LogLevel, RESERVED_PREFIX};
pub use pencere_wire::take::{Kind as TakeKind, Take};

/// The topic a view subscribes to, to be told of what the terminal hands its program to take
/// (specification §10.9): a name of the protocol's own, served by the library for a program that
/// [takes](Options::takes) anything.
pub const TAKE_TOPIC: &str = "pencere.take";
pub use screen::{Ready, Size, Tty, Waker, in_multiplexer};
pub use status::{Status, StatusState};
pub use terminal::Terminal;
pub use view::{Access, Icon, IconTheme, Kind, Permission, View, WEB_VERSION};

use handlers::{CallFn, CallHandler, Method, TopicHandler};
use log::LogFn;
use view::Source;

/// What the program is told of the terminal it runs in (see [`Options::on_host`]).
type HostFn = dyn Fn(&Host) + Send + Sync;

/// What the program does when no view is shown.
type Fallback = Box<dyn FnOnce(&NoView) + Send>;

/// What shows the view on the program's own terminal, with the program's options: how it closed,
/// or why it could not be shown.
type Screen = Box<dyn for<'t> FnOnce(Options, Tty<'t>) -> io::Result<Closed> + Send>;

/// The environment variable that decides whether a program draws its view itself ([`Options::screen`]):
/// `1` draws it with no terminal asked first, `0` never does, and anything else (or none) draws it
/// where no terminal hosts the view.
pub const SCREEN_VARIABLE: &str = "PENCERE_TUI";

/// What `serve` is asked.
pub struct Options {
    views: Vec<View>,
    app: Option<App>,
    program: Option<String>,
    title: Option<String>,
    icons: Vec<Icon>,
    takes: Vec<TakeKind>,
    calls: HashMap<String, Method>,
    topics: HashMap<String, TopicHandler>,
    log: Option<Arc<LogFn>>,
    on_host: Option<Arc<HostFn>>,
    /// The handshake alone, no view: the one `ask_host` makes.
    host_only: bool,
    fallback: Option<Fallback>,
    screen: Option<Screen>,
    terminal: Option<Terminal>,
    control: Option<ViewControl>,
    answer_timeout: Duration,
    late_reply_grace: Duration,
    bye_timeout: Duration,
    reopen_timeout: Duration,
    retry_window: Duration,
}

impl fmt::Debug for Options {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut calls: Vec<&String> = self.calls.keys().collect();
        calls.sort();
        let mut topics: Vec<&String> = self.topics.keys().collect();
        topics.sort();
        f.debug_struct("Options")
            .field("views", &self.views)
            .field("program", &self.program)
            .field("title", &self.title)
            .field("calls", &calls)
            .field("topics", &topics)
            .finish_non_exhaustive()
    }
}

impl Default for Options {
    fn default() -> Self {
        Self::new()
    }
}

impl Options {
    /// Options with no view yet: [`Options::view`] adds the kinds the program can show.
    #[must_use]
    pub fn new() -> Self {
        Self {
            views: Vec::new(),
            app: None,
            program: None,
            title: None,
            icons: Vec::new(),
            takes: Vec::new(),
            calls: HashMap::new(),
            topics: HashMap::new(),
            log: None,
            on_host: None,
            host_only: false,
            fallback: None,
            screen: None,
            terminal: None,
            control: None,
            answer_timeout: Duration::from_secs(2),
            late_reply_grace: Duration::from_secs(1),
            bye_timeout: Duration::from_millis(500),
            reopen_timeout: Duration::from_secs(10),
            retry_window: Duration::from_secs(60),
        }
    }

    /// A kind of view the program can show. The `hello` lists them in the order they are added,
    /// and the first kind the terminal will open, at the first of its versions the terminal
    /// speaks, is the view (specification §5.3). At least one is needed.
    #[must_use]
    pub fn view(mut self, view: View) -> Self {
        self.views.push(view);
        self
    }

    /// The views of the app's files ([`App::views`]): its page of the kit, then its web page, after
    /// the views [`Options::view`] adds. Under `pencere dev`, where the app is the project's files
    /// on the disk, the view is shown again whenever one of them changes, without ending the
    /// program (with the [`ViewControl`] of [`Options::control`], or one of its own).
    #[must_use]
    pub fn app(mut self, app: App) -> Self {
        self.app = Some(app);
        self
    }

    /// What the program calls itself: the terminal names its pane with it (§7.3).
    #[must_use]
    pub fn program(mut self, name: impl Into<String>) -> Self {
        self.program = Some(name.into());
        self
    }

    /// What the program calls the view.
    #[must_use]
    pub fn title(mut self, title: impl Into<String>) -> Self {
        self.title = Some(title.into());
        self
    }

    /// An icon for the program (§7.3).
    #[must_use]
    pub fn icon(mut self, icon: Icon) -> Self {
        self.icons.push(icon);
        self
    }

    /// What the program takes while it runs, besides what it is started with (§10.9): the kinds of
    /// thing a terminal may hand it, an address, a file, a folder. The `open` says so, and the
    /// program serves the topic `pencere.take` to its view: each [`Take`] the terminal hands it is
    /// pushed to the view's subscriptions of it, at once. Without this a program takes nothing, and
    /// the topic is `not-found`.
    #[must_use]
    pub fn takes(mut self, kinds: &[TakeKind]) -> Self {
        for kind in kinds {
            if !self.takes.contains(kind) {
                self.takes.push(*kind);
            }
        }
        self
    }

    /// Answers the calls of the view to `method`. The handler is given the params of the call
    /// (`null` when it has none) and returns the result, or a [`ViewError`] the view gets as the
    /// error of the call; a result that serialises to `null` is `{}`, since a result is never
    /// `null`. A method that has no handler is answered `not-found`. A name that begins with
    /// `pencere.` is the protocol's, not the program's (specification §9.2): `serve` refuses a
    /// program that gives one, and a [`Conversation`] never asks the handler.
    ///
    /// The handler runs on a thread of its own, so it may take its time; it should look at
    /// [`Call::is_cancelled`] now and then, and may report its progress with [`Call::progress`].
    /// The calls of the view run at the same time, so which of two that come together is answered
    /// first is not defined; [`Options::call_in`] puts the calls that must not overtake one another
    /// in a lane.
    #[must_use]
    pub fn call<T, F>(mut self, method: impl Into<String>, handler: F) -> Self
    where
        T: Serialize,
        F: Fn(Value, &Call) -> Result<T, ViewError> + Send + Sync + 'static,
    {
        self.calls.insert(
            method.into(),
            Method {
                handler: CallHandler::Thread(Self::handler(handler)),
                lane: None,
            },
        );
        self
    }

    /// Answers the calls of the view to `method` later, as a program with a loop of its own does
    /// (an interpreter, an event loop): the handler is given each call on the thread that reads
    /// the view, in the order the view sent them, with the [`Answer`] to it, hands them to the
    /// loop and returns; the loop answers each when it can, from any thread, in any order. So the
    /// loop sees the calls (and the subscriptions of [`Options::topic_deferred`]) in the order
    /// the view made them, and none waits for another's answer.
    ///
    /// The handler must return at once and wait for nothing (the view is not read meanwhile, and
    /// a `HandOff::wait` there would wait for itself); a call it answers before it returns is
    /// answered as it returns. A handler that panics fails its call with `internal`; an `Answer`
    /// dropped unanswered does too. The calls it is given count among those that may be out at
    /// once, as [`Options::call`]'s do, and one the view cancels is not answered
    /// ([`Call::is_cancelled`] says so).
    #[must_use]
    pub fn call_deferred<F>(mut self, method: impl Into<String>, handler: F) -> Self
    where
        F: Fn(Value, Call, Answer) + Send + Sync + 'static,
    {
        self.calls.insert(
            method.into(),
            Method {
                handler: CallHandler::Deferred(Arc::new(handler)),
                lane: None,
            },
        );
        self
    }

    /// Answers the calls of the view to `method` as [`Options::call`] does, in the lane `lane`: the
    /// calls of one lane run one at a time, in the order the view sent them, each once the one
    /// before it has been answered, on a thread of the lane's. Calls of other lanes, and those of
    /// [`Options::call`], go on meanwhile. The lane is the program's word for what has to stay in
    /// order: the edits of a document whose versions count up, the changes a language server is
    /// told of.
    ///
    /// A call the view cancels before its turn does not run, and is not answered (§9.2: the view
    /// ignores an answer after its `cancel`). A handler that panics is an `internal` error of its
    /// call, and the lane goes on with the next.
    #[must_use]
    pub fn call_in<T, F>(
        mut self,
        lane: impl Into<String>,
        method: impl Into<String>,
        handler: F,
    ) -> Self
    where
        T: Serialize,
        F: Fn(Value, &Call) -> Result<T, ViewError> + Send + Sync + 'static,
    {
        self.calls.insert(
            method.into(),
            Method {
                handler: CallHandler::Thread(Self::handler(handler)),
                lane: Some(lane.into().into()),
            },
        );
        self
    }

    /// A handler of the program's, as `serve` holds it: what it returns made JSON.
    fn handler<T, F>(handler: F) -> Arc<CallFn>
    where
        T: Serialize,
        F: Fn(Value, &Call) -> Result<T, ViewError> + Send + Sync + 'static,
    {
        Arc::new(move |params: Value, call: &Call| {
            let result = handler(params, call)?;
            serde_json::to_value(result).map_err(|why| {
                ViewError::with_message("internal", format!("the result is not JSON: {why}"))
            })
        })
    }

    /// Feeds the subscriptions of the view to `topic`. The handler is given the params of the
    /// subscription and the [`Subscription`] to push to, and returns once it has started feeding
    /// it: usually it starts a thread that calls [`Subscription::push`] until
    /// [`Subscription::is_cancelled`], and, if there is something to stop, registers it with
    /// [`Subscription::on_end`]. Returning an error ends the subscription with an error
    /// response. A topic that has no handler is answered `not-found`.
    #[must_use]
    pub fn topic<F>(mut self, topic: impl Into<String>, handler: F) -> Self
    where
        F: Fn(Value, &Subscription) -> Result<(), ViewError> + Send + Sync + 'static,
    {
        self.topics
            .insert(topic.into(), TopicHandler::Thread(Arc::new(handler)));
        self
    }

    /// Feeds the subscriptions of the view to `topic` from a loop of the program's own, as
    /// [`Options::call_deferred`] answers calls: the handler is given each subscription on the
    /// thread that reads the view, in the order the view made it among the calls, with the
    /// [`Answer`] that says whether it started; it hands them to the loop and returns, and the
    /// loop pushes to the [`Subscription`] and answers from any thread. An error ends the
    /// subscription with an error response.
    #[must_use]
    pub fn topic_deferred<F>(mut self, topic: impl Into<String>, handler: F) -> Self
    where
        F: Fn(Value, Subscription, Answer<()>) + Send + Sync + 'static,
    {
        self.topics
            .insert(topic.into(), TopicHandler::Deferred(Arc::new(handler)));
        self
    }

    /// Takes the lines a view says to the program's log: what a page's `print` and `warn` are
    /// (specification §9.2, the reserved call `pencere.log`). The library answers the call itself,
    /// so the program needs no handler of its own for it, and gives each line to `sink` with its
    /// [`LogLevel`] and its text. The text is the view's and read as untrusted: each control
    /// character in it but a tab and a line break is written as `\xNN` (`\x1b` for `ESC`), so that a
    /// view cannot act on a terminal that shows the log.
    ///
    /// `sink` runs on the thread that reads the view (in [`Conversation`], on the one that sends),
    /// once for each line, in the order the view said them; it should return at once. A program is
    /// not to print while its view is up (the terminal is the view's): the sink writes to a file,
    /// a log of the program's own, or the program's tracing. With no sink the lines are left out
    /// and the view is answered all the same.
    #[must_use]
    pub fn log(mut self, sink: impl Fn(LogLevel, &str) + Send + Sync + 'static) -> Self {
        self.log = Some(Arc::new(sink));
        self
    }

    /// Tells the program which terminal it runs in: `notify` is given the [`Host`] of the
    /// terminal's `welcome` (specification §5.2), once for the first `welcome`, and again for
    /// each restart `welcome` (§10.7) that names another one, as when the terminal was updated
    /// or another computer took the pane up. A `welcome` that names no host, or names the one
    /// already told, does not call it, and the terminal that answers that it shares no version
    /// with the program is told too (before the fallback runs).
    ///
    /// The host is for words (a report, a hint) and for work only that terminal does; what a
    /// terminal can do is found in its `features` and the kit's `pencere.has`, never in its name.
    /// A program that runs the terminal's own command for such work (`bateri split …`) looks
    /// that the command is there too, since the name says which terminal answered and not what is
    /// installed where the program runs. A [`ViewControl`] given to [`Options::control`] has the
    /// same host at any time ([`ViewControl::host`]).
    ///
    /// `notify` runs on the thread that runs [`serve`], before the view is opened, and should
    /// return at once: a [`ViewControl`] call that waits for the terminal (`reopen`, `close`,
    /// `hand_off`) from inside it waits for the very thread that runs it. A panic in it ends
    /// that thread as a panic of the program's own does; it is not caught as a handler's is.
    #[must_use]
    pub fn on_host(mut self, notify: impl Fn(&Host) + Send + Sync + 'static) -> Self {
        self.on_host = Some(Arc::new(notify));
        self
    }

    /// version or no kind, or it refused or ended the open before the view ran. It runs after
    /// the terminal has been given back, and is told why. It does not run when a signal ended the
    /// wait.
    #[must_use]
    pub fn fallback(mut self, fallback: impl FnOnce(&NoView) + Send + 'static) -> Self {
        self.fallback = Some(Box::new(fallback));
        self
    }

    /// What shows the program's view in the terminal itself, where no terminal hosts
    /// it (the reasons for which [`serve`] runs the fallback, but that there is no terminal at all
    /// or a signal ended the wait): given these options, without the fallback and the screen, and the
    /// terminal as a [`Tty`] taken for it, it shows the view, and returns how it closed. Where it
    /// returns an error the terminal is given back and the fallback runs; an error of the kind
    /// [`io::ErrorKind::Unsupported`] is the screen saying the terminal cannot show it, and nothing
    /// is said of it, any other is told on the standard error first.
    #[must_use]
    pub fn screen(
        mut self,
        show: impl for<'t> FnOnce(Options, Tty<'t>) -> io::Result<Closed> + Send + 'static,
    ) -> Self {
        self.screen = Some(Box::new(show));
        self
    }

    /// The kinds of view the program offers, the app's among them once [`serve`] has read it: what
    /// a host that shows the view itself chooses from.
    #[must_use]
    pub fn views(&self) -> &[View] {
        &self.views
    }

    /// The terminal to show the view on, when it is not the program's standard input and output:
    /// a filter in a pipeline, whose standard streams carry its data, asks for
    /// [`Terminal::controlling`] (specification §13). A program must decide this explicitly (with
    /// a flag of its own) and not guess it from its standard streams.
    #[must_use]
    pub fn terminal(mut self, terminal: Terminal) -> Self {
        self.terminal = Some(terminal);
        self
    }

    /// How long to wait for the terminal's answer to the `hello` (§5.3). Two seconds by default.
    #[must_use]
    pub fn answer_timeout(mut self, timeout: Duration) -> Self {
        self.answer_timeout = timeout;
        self
    }

    /// After an answer that did not come in time: how long to go on reading, so that a reply to
    /// `CSI c` that is only late does not reach the shell as typed text (§5.3). One second by
    /// default.
    #[must_use]
    pub fn late_reply_grace(mut self, grace: Duration) -> Self {
        self.late_reply_grace = grace;
        self
    }

    /// After a `bye`: how long to go on reading, and throwing away what is read, for the `closed`
    /// that answers it, before the unread rest of the input is thrown away too and the terminal
    /// is given back (§10.3). Half a second by default.
    #[must_use]
    pub fn bye_timeout(mut self, timeout: Duration) -> Self {
        self.bye_timeout = timeout;
        self
    }

    /// The hand the program closes the view with, shows another in its place, or lends the
    /// terminal to a command with, while `serve` runs (§10.8).
    #[must_use]
    pub fn control(mut self, control: ViewControl) -> Self {
        self.control = Some(control);
        self
    }

    /// How long a reopening, a closing or a hand-off ([`ViewControl`]) waits on the terminal for
    /// each of its answers: the `closed` of the `dismiss`, the `welcome` of the new `hello`, and the
    /// `need` or `closed` of the new `open`. Ten seconds by default; a terminal that does not answer in time
    /// is given up on ([`NoViewReason::Timeout`]), with a `bye` for the view it may still show.
    #[must_use]
    pub fn reopen_timeout(mut self, timeout: Duration) -> Self {
        self.reopen_timeout = timeout;
        self
    }

    /// How long a view that fell is left alone before it is shown again: a view that fails (the
    /// terminal's `closed` with `code` `view`) is shown again from the start, the page asking the
    /// program for its place, but not more than once in this time (a minute by default), so that a
    /// view that fails every time it is opened ends the program with its failure instead of being
    /// opened for ever. The time is the time of day's, which goes on while the computer sleeps: two
    /// failures with an hour of sleep between them are not a moment apart. The failure of a second
    /// view inside the time, and of a view the terminal does not bring back in
    /// [`Options::reopen_timeout`], is what `serve` returns ([`EndedBy::Error`]).
    #[must_use]
    pub fn retry_window(mut self, window: Duration) -> Self {
        self.retry_window = window;
        self
    }

    /// Checks what the program offers.
    fn check(&self) -> Result<(), Error> {
        Self::check_views(&self.views)?;
        // The names that begin with `pencere.` are the protocol's (specification §9.2): a handler
        // under one would never be asked, so it is refused where the program can see why.
        let mut names: Vec<&String> = self.calls.keys().chain(self.topics.keys()).collect();
        names.sort();
        match names
            .iter()
            .find(|name| name.starts_with(log::RESERVED_PREFIX))
        {
            Some(name) => Err(Error::Options(format!(
                "{name:?} cannot be a method or a topic of a program: the names that begin with \
                 \"{}\" are the protocol's",
                log::RESERVED_PREFIX
            ))),
            None => Ok(()),
        }
    }

    /// Checks the kinds of view a program offers, as listed in a `hello`.
    pub(crate) fn check_views(views: &[View]) -> Result<(), Error> {
        if views.is_empty() {
            return Err(Error::Options(
                "a program offers at least one kind of view".into(),
            ));
        }
        for (at, view) in views.iter().enumerate() {
            let name = format!("view {at} ({})", view.kind);
            if views.iter().take(at).any(|other| other.kind == view.kind) {
                return Err(Error::Options(format!("{name}: the kind is listed twice")));
            }
            if view.versions.is_empty() {
                return Err(Error::Options(format!(
                    "{name}: a view names the versions of its interface"
                )));
            }
            for (n, version) in view.versions.iter().enumerate() {
                if !view::is_version(version) {
                    return Err(Error::Options(format!(
                        "{name}: {version:?} is not a version (major.minor)"
                    )));
                }
                if view.versions.iter().take(n).any(|other| other == version) {
                    return Err(Error::Options(format!(
                        "{name}: the version {version} is listed twice"
                    )));
                }
            }
            if view.access.is_some() && view.kind != Kind::Web {
                return Err(Error::Options(format!(
                    "{name}: only a web view has an access to ask for"
                )));
            }
            if let Source::Fixed(bundle) = &view.source {
                session::check_entry(view.kind, bundle).map_err(Error::Bundle)?;
            }
        }
        Ok(())
    }
}

/// What can go wrong with `serve` itself, as opposed to there being no view to show.
#[derive(Debug)]
#[non_exhaustive]
pub enum Error {
    /// What the program offers is not something a program may offer.
    Options(String),
    /// The files of a view are not a bundle that suits its kind.
    Bundle(BundleError),
    /// Another `serve` has the terminal, or a command it was lent to with no `serve` running
    /// ([`ViewControl::hand_off`]): a process has one terminal to show a view on.
    Busy,
    /// The terminal failed in a way that is nobody's to give up on.
    Io(io::Error),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Options(why) => f.write_str(why),
            Self::Bundle(why) => write!(f, "the files of a view: {why}"),
            Self::Busy => f.write_str("another view of this process has the terminal"),
            Self::Io(why) => write!(f, "the terminal: {why}"),
        }
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Bundle(why) => Some(why),
            Self::Io(why) => Some(why),
            _ => None,
        }
    }
}

impl From<BundleError> for Error {
    fn from(why: BundleError) -> Self {
        Self::Bundle(why)
    }
}

impl From<io::Error> for Error {
    fn from(why: io::Error) -> Self {
        Self::Io(why)
    }
}

/// Asks the terminal this program runs in which terminal it is, and shows nothing: the `hello` and
/// the fence every program sends first, the terminal's `welcome` read, and the terminal given back
/// as it was found; no `open` is ever sent. It is the question `pencere host` asks. The answer is
/// the terminal's [`Host`], or `None` where there is no pencere host in the terminal, or it names
/// none.
///
/// It asks the controlling terminal, as a filter of a pipeline does (§13), so that it finds the
/// terminal of the person when the standard output is a pipe (`$(…)`), and finds none where the
/// program has no controlling terminal (an `ssh` command with no pty).
///
/// # Errors
///
/// When the terminal cannot be taken ([`Error::Busy`]), or a signal ended the wait
/// ([`Error::Io`] of the kind [`io::ErrorKind::Interrupted`]).
pub fn ask_host() -> Result<Option<Host>, Error> {
    let Ok(terminal) = Terminal::controlling() else {
        return Ok(None);
    };
    let found = Arc::new(std::sync::Mutex::new(None));
    let kept = Arc::clone(&found);
    // A `hello` lists at least one kind, or a terminal does not answer it (§5.1): this one is never
    // opened.
    let page = Bundle::new(
        "index.html",
        [File::new("index.html", &b"<!doctype html>"[..])],
    )?;
    let mut options = Options::new()
        .view(View::web(page))
        .terminal(terminal)
        .on_host(move |host| {
            if let Ok(mut slot) = kept.lock() {
                *slot = Some(host.clone());
            }
        });
    options.host_only = true;
    if let Outcome::NoView(NoView {
        reason: NoViewReason::Interrupted(_),
        ..
    }) = serve(options)?
    {
        return Err(Error::Io(io::Error::from(io::ErrorKind::Interrupted)));
    }
    Ok(found.lock().map_or(None, |mut slot| slot.take()))
}

/// How `serve` ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    /// A view ran and has closed. The terminal is given back.
    Closed(Closed),
    /// No view was shown. The terminal is as it was found, and the fallback ran.
    NoView(NoView),
}

impl Outcome {
    /// The status a shell would report for the program: 128 and the number of the signal if one
    /// ended the view, 0 otherwise.
    #[must_use]
    pub fn shell_status(&self) -> u8 {
        let signal = match self {
            Self::Closed(Closed {
                by: EndedBy::Signal(signal),
                ..
            })
            | Self::NoView(NoView {
                reason: NoViewReason::Interrupted(signal),
                ..
            }) => *signal,
            _ => return 0,
        };
        u8::try_from(128 + signal).unwrap_or(1)
    }
}

/// A view that ran and has closed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Closed {
    /// What ended it.
    pub by: EndedBy,
    /// The view that ran.
    pub view: Shown,
    /// With [`EndedBy::Error`]: the `code` of the terminal's `closed`.
    pub code: Option<String>,
    /// With [`EndedBy::Error`]: the words the terminal gave, which for a view it draws itself
    /// are its error and the line (§9.8).
    pub message: Option<String>,
}

/// What ended a view that ran.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum EndedBy {
    /// The person closed it (§10.5).
    User,
    /// The view asked to be closed (§10.6).
    View,
    /// The terminal says the program closed it (§10.8).
    Program,
    /// The view failed, or the terminal ended it with an error. A view that failed with `code`
    /// `view` is shown again first (see [`serve`]), so this is its failure when it fell twice
    /// within [`Options::retry_window`] or the terminal did not bring it back; any other error is
    /// this at once.
    Error,
    /// A signal (its number) ended the program's use of the view: ⌃C is `SIGINT`, 2. The program
    /// said `bye` and the terminal is given back; what the program does next is its own.
    Signal(i32),
    /// The terminal went away.
    Terminal,
}

/// The kind of view that was shown, and the version of its interface.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Shown {
    /// The kind.
    pub kind: Kind,
    /// The version of its interface.
    pub version: String,
}

/// No view was shown, and why.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NoView {
    /// Why.
    pub reason: NoViewReason,
    /// The `code` of the `closed` of a refusal or a failure (§6.4).
    pub code: Option<String>,
    /// The words of the `closed`, for people (§9.8). For [`NoViewReason::NoCommonView`], when the
    /// terminal opens a kind of the program's in other versions, the sentence that names both
    /// sides (§5.2); [`serve`] prints it before the fallback runs.
    pub message: Option<String>,
}

/// Why no view was shown.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum NoViewReason {
    /// The input or the output is not a terminal, a filter has none, or its modes cannot be set:
    /// there is no pane to ask in (§13).
    NoTty,
    /// Nothing answered the `hello` in time, or the terminal answered `CSI c` first (§5.3).
    NoHost,
    /// A terminal answered and shares no protocol version with this library.
    NoCommonVersion,
    /// A terminal answered and will open none of the kinds the program offered, at a version
    /// both speak (§5.2).
    NoCommonView,
    /// The terminal refused the `open`. The `code` says why when it does.
    Refused,
    /// The terminal ended the open before the view ran (a bundle that did not verify, files that
    /// did not come in time).
    Failed,
    /// A reopening, a closing or a hand-off ([`ViewControl`]) waited for the terminal's answer to its
    /// `dismiss`, its new `hello` or its new `open` longer than [`Options::reopen_timeout`].
    Timeout,
    /// A signal (its number) ended the wait, or came while the terminal was lent to a command
    /// ([`ViewControl::hand_off`]), so that no view was shown again.
    Interrupted(i32),
}

/// Takes `OSC7577_TOKEN` out of the environment now, as the first [`serve`] would. It is for the
/// runner of this repository, which serves on a thread of its own and would otherwise hand the
/// token to what is started meanwhile.
#[doc(hidden)]
pub fn take_resume_token() {
    resume::origin();
}

/// Shows the view of the program: see the crate's description. Returns when the view has closed
/// or when there is no view to show (after the fallback ran), with the terminal as it was
/// found.
///
/// A signal that ends the program while the view is up (⌃C reaches the program as `SIGINT`,
/// §10.4) ends the view, and `serve` returns [`EndedBy::Signal`]: the program decides what comes
/// next, and [`Outcome::shell_status`] is what a shell would call it.
///
/// A view that fails (the terminal's `closed` with `reason` `error` and `code` `view`: a page that
/// trapped, went over a limit or made an error) is not the end of the program: `serve` shows it
/// again from the start, silently, with the terminal still the program's, and the page asks the
/// program for where it was. It does so once in [`Options::retry_window`] (a minute); a second
/// failure inside that time, or a terminal that does not answer or refuses the new view, ends
/// `serve` with the failure as [`EndedBy::Error`].
///
/// Where the terminal can bring a program back after a restart, it is told how while a view is
/// up ([`ViewControl::resume_with`]). The token it gave for that (`OSC7577_TOKEN`) is taken out
/// of the environment by the first `serve` of the process, so that what the program starts from
/// then on does not have it. That is a change of the environment, made before `serve` starts a
/// thread: a thread of the program that reads the environment other than through `std::env` must
/// not be doing so as the first `serve` begins.
///
/// # Errors
///
/// When what the program offers is not what a program may offer ([`Error::Options`],
/// [`Error::Bundle`]), when another `serve` has the terminal ([`Error::Busy`]), or when the
/// terminal fails in a way that is not the end of the view ([`Error::Io`]).
pub fn serve(mut options: Options) -> Result<Outcome, Error> {
    // Before anything here starts a thread: the token leaves the environment with this.
    let resume = if options.host_only {
        None
    } else {
        resume::origin()
    };
    let app = options.app.take();
    if let Some(app) = &app {
        options.views.extend(app.views()?);
    }
    options.check()?;
    // An app read from the disk is watched while the view is up, and shown again when it changes.
    let watching = match &app {
        Some(app) if app.source_dir().is_some() => {
            let control = options.control.get_or_insert_with(ViewControl::new).clone();
            Some(app::watch(app.clone(), control))
        }
        _ => None,
    };
    let terminal = options.terminal.take().unwrap_or_else(Terminal::standard);
    let fallback = options.fallback.take();
    let screen = options.screen.take();
    let wish = std::env::var(SCREEN_VARIABLE).ok();
    let screen = screen.filter(|_| wish.as_deref() != Some("0"));
    let doubtful = screen.is_some()
        && wish.as_deref() != Some("1")
        && screen::environment(|name| std::env::var(name).ok()) == screen::Environment::Leaked;
    let outcome = if screen.is_some() && (wish.as_deref() == Some("1") || in_multiplexer()) {
        // No terminal is asked: the person wants the program's own screen, or the terminal is one
        // that has no host to answer (and would show the question as the title of its window).
        Ok(Outcome::NoView(NoView {
            reason: if terminal.is_tty() {
                NoViewReason::NoHost
            } else {
                NoViewReason::NoTty
            },
            code: None,
            message: None,
        }))
    } else {
        session::run(&options, &terminal, doubtful, resume)
    };
    drop(watching);
    let outcome = outcome?;
    if let Outcome::NoView(no_view) = &outcome
        && !matches!(no_view.reason, NoViewReason::Interrupted(_))
    {
        if no_view.reason != NoViewReason::NoTty
            && let Some(show) = screen
        {
            match Tty::take(&terminal) {
                Ok(tty) => match show(options, tty) {
                    Ok(closed) => return Ok(Outcome::Closed(closed)),
                    // A terminal that cannot show the screen is no fault to tell of: the person
                    // gets what the fallback gives, as if the program carried no screen.
                    Err(why) if why.kind() == io::ErrorKind::Unsupported => {}
                    Err(why) => eprintln!("pencere: the view could not be drawn here: {why}"),
                },
                Err(Error::Busy) => return Err(Error::Busy),
                Err(_) => {}
            }
        }
        // A terminal that opens the program's kinds, in other versions: the person is told what
        // would serve (the terminal is the program's own again, so this is the program's to say).
        if no_view.reason == NoViewReason::NoCommonView
            && let Some(words) = &no_view.message
        {
            eprintln!("pencere: {words}");
        }
        if let Some(fallback) = fallback {
            fallback(no_view);
        }
    }
    Ok(outcome)
}
