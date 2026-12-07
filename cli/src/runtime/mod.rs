//! The Lua runtime of an app: Luau, the `pencere` module, and the loop that runs them.

mod convert;
mod core;
mod ending;
mod events;
mod failure;
mod handoff;
mod lib;
mod options;
mod pattern;
mod process;
mod serve;
mod signals;
mod stdin;
mod text;
mod transfer;
mod watch;
mod work;
mod worker;
mod world;

use std::ffi::OsString;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use mlua::{Function, Lua};
use pencere::{CloseResult, ReopenResult, ViewControl};

pub use self::convert::{from_json, to_json};
pub use self::core::Exit;
use self::core::{Core, Log, ServePlan, ViewSpec};
use self::events::{Event, Events, channel_pair};
use self::world::World;
pub use self::world::{Clock, Env, Programs, Sink, Stood};
use crate::files::Files;

/// How long a loop waits for anything when nothing is due: it wakes for events and for the end of
/// a timer, so this is only the longest it sleeps without a reason.
const LONGEST_WAIT: Duration = Duration::from_secs(3600);

/// How long the view's thread is waited for when the app is over: the terminal is given back by
/// it, and the next thing the process does with the terminal must find it given back.
const VIEW_GRACE: Duration = Duration::from_secs(5);

/// An error to raise in Lua with these words. (The prelude takes the library's wrapping off them.)
fn fault(words: impl Into<String>) -> mlua::Error {
    mlua::Error::runtime(words.into())
}

/// What went wrong with a file or a process, without the number the system gives it.
fn why(error: &std::io::Error) -> String {
    let text = error.to_string();
    match text.rsplit_once(" (os error ") {
        Some((words, _)) => words.to_owned(),
        None => text,
    }
}

/// What an app is run with.
pub struct Config {
    /// The app's files.
    pub files: Files,
    /// What the app calls itself: the name of the program the terminal shows.
    pub name: String,
    /// What the app is given as `args`.
    pub args: Vec<OsString>,
    /// Where `print` and the errors go, instead of the terminal.
    pub log: Option<PathBuf>,
    /// The environment the app runs in, when it is not the process's: its variables, its directory,
    /// and no terminal. `None` is an app that is the process.
    pub env: Option<Env>,
    /// Modules the app finds by name before any file of its own, made by the one who runs it.
    pub modules: Vec<Module>,
    /// Where the app's view goes.
    pub serve: Serve,
}

impl Config {
    /// An app that is the process: the terminal is its own and it has no modules but its own.
    pub fn process<A: Into<OsString>>(
        files: Files,
        name: String,
        args: Vec<A>,
        log: Option<PathBuf>,
    ) -> Self {
        Self {
            files,
            name,
            args: args.into_iter().map(Into::into).collect(),
            log,
            env: None,
            modules: Vec::new(),
            serve: Serve::Terminal,
        }
    }
}

/// A module the app can `require` by a name no file of its own can take: made when the app starts,
/// in the Lua state it runs in.
pub struct Module {
    pub name: String,
    pub load: Loader,
}

/// How a module is made in the Lua state of the app that requires it.
pub type Loader = Box<dyn FnOnce(&Lua) -> mlua::Result<mlua::Value>>;

/// Where the view of an app goes.
pub enum Serve {
    /// To the terminal, by the program library's `serve`.
    Terminal,
    /// To whoever holds the other end: the options `serve` was given are handed over, and no
    /// terminal is asked. The app's `serve` ends when the holder says so ([`Served`]). An app so
    /// served never signals the process, whatever it asks of its view.
    Hand(std::sync::mpsc::Sender<Handed>),
}

/// What `serve` of an app served by hand gave: the handlers, and the way to end the `serve`.
pub struct Handed {
    /// What the program library serves a view with.
    pub options: pencere::Options,
    /// The end of the `serve`.
    pub served: Served,
}

/// The way to end the `serve` of an app served by hand. Dropped without being used, it ends it as
/// the program closing its view does.
pub struct Served {
    events: Events,
    ended: bool,
}

impl Served {
    pub(crate) fn new(events: Events) -> Self {
        Self {
            events,
            ended: false,
        }
    }

    /// The `serve` returns `outcome` to the app.
    pub fn end(mut self, outcome: pencere::Outcome) {
        self.ended = true;
        self.events.send(Event::Served(Ok(outcome)));
    }
}

impl Drop for Served {
    fn drop(&mut self) {
        if !self.ended {
            self.events.send(Event::Served(Ok(pencere::Outcome::Closed(
                pencere::Closed {
                    by: pencere::EndedBy::Program,
                    view: pencere::Shown {
                        kind: pencere::Kind::Lua,
                        version: serve::VERSIONS[0].to_owned(),
                    },
                    code: None,
                    message: None,
                },
            ))));
        }
    }
}

/// The way for another thread to the app that runs: `pencere dev`'s watcher.
#[derive(Clone)]
pub struct Remote {
    events: Events,
    control: ViewControl,
    plan: Arc<Mutex<Option<ServePlan>>>,
    restart: Arc<AtomicBool>,
    /// The app is served by hand: nothing it does reaches the process.
    by_hand: bool,
}

/// What reloading the view came to.
#[derive(Debug, PartialEq, Eq)]
pub enum Reloaded {
    /// The view was closed and the terminal has taken the new one.
    Yes,
    /// There is no view to reload (the app has not shown one yet, or its view is over).
    NoView,
    /// The terminal cannot close a view at the program's request.
    Unsupported,
    /// The files do not make a view, or the terminal did not take it.
    Failed(String),
}

impl Remote {
    /// Asks the app to end and start again. Its view is closed first, so that the terminal is
    /// given back: by the terminal's own `dismiss` if it does that, otherwise as ⌃C does.
    pub fn restart(&self) {
        self.restart.store(true, Ordering::SeqCst);
        if self.by_hand {
            self.events.send(Event::Restart);
            return;
        }
        if self.control.close() == CloseResult::Unsupported {
            // SAFETY: a signal to this process, which the library's handler for it turns into a
            // `bye`.
            unsafe {
                libc::kill(libc::getpid(), libc::SIGINT);
            }
        }
        self.events.send(Event::Restart);
    }

    /// The scripts that are pages of the view the app shows: a change to one is a change of the
    /// view, and not of the program. Before the app has shown one, those it has.
    pub fn pages(&self, files: &Files) -> Vec<String> {
        let plan = self.plan.lock().ok().and_then(|plan| plan.clone());
        let views = match plan {
            Some(plan) => plan.views,
            None => serve::offered(files, None),
        };
        views
            .into_iter()
            .filter_map(|spec| match spec {
                ViewSpec::Lua { page, .. } => Some(page),
                ViewSpec::Web { .. } => None,
            })
            .collect()
    }

    /// Shows the view again, made from the files as they are now.
    pub fn reload_view(&self, files: &Files) -> Reloaded {
        let plan = self.plan.lock().ok().and_then(|plan| plan.clone());
        let Some(plan) = plan else {
            return Reloaded::NoView;
        };
        let views = match serve::views_of(files, &plan.views) {
            Ok(views) => views,
            Err(why) => return Reloaded::Failed(why),
        };
        match self.control.reopen(Some(views)) {
            Ok(ReopenResult::Reopened) => Reloaded::Yes,
            Ok(ReopenResult::Unsupported) => Reloaded::Unsupported,
            Ok(ReopenResult::Unavailable) => Reloaded::NoView,
            Ok(ReopenResult::NoView(no_view)) => Reloaded::Failed(format!(
                "the terminal did not take the view ({:?})",
                no_view.reason
            )),
            Ok(_) => Reloaded::Failed("the view could not be reopened".into()),
            Err(why) => Reloaded::Failed(why.to_string()),
        }
    }
}

/// An app made ready to run, and the way to it from other threads.
pub struct Runner {
    config: Config,
    events: Events,
    inbox: events::Inbox,
    remote: Remote,
}

impl Runner {
    pub fn new(config: Config) -> std::io::Result<Self> {
        let (events, inbox) = channel_pair()?;
        let remote = Remote {
            events: events.clone(),
            control: ViewControl::new(),
            plan: Arc::new(Mutex::new(None)),
            restart: Arc::new(AtomicBool::new(false)),
            by_hand: matches!(config.serve, Serve::Hand(_)),
        };
        Ok(Self {
            config,
            events,
            inbox,
            remote,
        })
    }

    pub fn remote(&self) -> Remote {
        self.remote.clone()
    }

    /// Runs the app until it ends.
    pub fn run(self) -> Exit {
        let Config {
            files,
            name,
            args,
            log,
            env,
            modules,
            serve,
        } = self.config;
        let sink = env.as_ref().and_then(|env| env.stderr.clone());
        let log = match Log::new(log).map(|log| log.into_sink(sink)) {
            Ok(log) => log,
            Err(why) => return Exit::Failed(format!("the log cannot be opened: {why}")),
        };
        let remote = self.remote;
        let core = Rc::new_cyclic(|me| {
            Core::new(
                Lua::new(),
                self.events,
                self.inbox,
                files,
                args,
                name,
                log,
                remote.control.clone(),
                Arc::clone(&remote.plan),
                Arc::clone(&remote.restart),
                me.clone(),
                Rc::new(World::new(env)),
                match serve {
                    Serve::Terminal => None,
                    Serve::Hand(hand) => Some(hand),
                },
            )
        });
        let exit = start_and_wait(&core, modules);
        // The view's thread gives the terminal back before anything else uses it.
        wait_for_view(&core);
        core.stop_children();
        core.clear();
        debug_assert_eq!(Rc::strong_count(&core), 1, "the loop outlives its run");
        exit
    }
}

fn start_and_wait(core: &Rc<Core>, modules: Vec<Module>) -> Exit {
    if let Err(why) = start(core, modules) {
        return Exit::Failed(why.to_string());
    }
    while core.exit().is_none() {
        // Nothing is left that could wake the loop: the app waits for what will never come.
        if !core.is_waiting() {
            core.end(core.outcome());
            break;
        }
        core.turn(LONGEST_WAIT);
    }
    core.exit().unwrap_or(Exit::Done(0))
}

/// Whether the files of an app are ones that can run: every script compiles, and the views the
/// app has are ones the library would offer.
pub fn check(files: &std::collections::BTreeMap<String, Vec<u8>>) -> Result<(), String> {
    let lua = Lua::new();
    for (path, bytes) in files {
        if crate::files::is_page_script(path) {
            lua.load(bytes.as_slice())
                .set_name(format!("@{path}"))
                .into_function()
                .map_err(|why| why.to_string())?;
        }
    }
    let packed = Files::packed(files.clone());
    for spec in serve::offered(&packed, None) {
        let what = match &spec {
            ViewSpec::Lua { page, .. } => page.clone(),
            ViewSpec::Web { dir, .. } => format!("{dir}/"),
        };
        serve::view_of(&packed, &spec).map_err(|why| format!("{what}: {why}"))?;
    }
    Ok(())
}

/// The parts of the library that are written in Lua.
const EMBEDDED: &[(&str, &str)] = &[
    ("task", include_str!("lua/task.lua")),
    ("schema", include_str!("lua/schema.lua")),
    ("calls", include_str!("lua/calls.lua")),
    ("worker", include_str!("lua/worker.lua")),
];

/// Loads the prelude and the app's script, and runs the script until it first waits.
fn start(core: &Rc<Core>, modules: Vec<Module>) -> mlua::Result<()> {
    let lua = core.lua();
    let native = lib::natives(lua, core)?;
    let begin = prepare(core, native, modules)?;
    let entry = core.files.entry().unwrap_or("app.lua");
    let script = core
        .files
        .read(entry)
        .map_err(|why| mlua::Error::runtime(format!("{entry} cannot be read: {why}")))?;
    let main = lua
        .load(script)
        .set_name(format!("@{entry}"))
        .into_function()?;
    begin.call::<()>(main)
}

/// Loads the prelude over `native`: gives the function that runs the main of the app, or of a worker.
fn prepare(core: &Rc<Core>, native: mlua::Table, modules: Vec<Module>) -> mlua::Result<Function> {
    let lua = core.lua();
    let reserved = lua.create_table()?;
    for module in modules {
        reserved.set(module.name, (module.load)(lua)?)?;
    }
    native.set("modules", reserved)?;
    // The parts of the library that are written in Lua, by name: the prelude loads them as modules.
    let embedded = lua.create_table()?;
    for (name, source) in EMBEDDED {
        embedded.set(*name, *source)?;
    }
    native.set("embedded", embedded)?;
    lua.load(include_str!("prelude.lua"))
        .set_name("=prelude")
        .call(native)
}

/// The app is over: if a view is up, its thread is waited for (a `Closed`/`NoView` it has already
/// posted is the end of that).
fn wait_for_view(core: &Rc<Core>) {
    let Some(mut run) = core.serve.borrow_mut().take() else {
        return;
    };
    let Some(thread) = run.thread.take() else {
        return;
    };
    // A view that is still up is told to go: the app has nothing left to serve it with. A terminal
    // that cannot close a view at the program's request is told as ⌃C tells it, with a `bye`.
    if core.control.close() == CloseResult::Unsupported {
        // SAFETY: a signal to this process, which the library's handler for it turns into a
        // `bye`.
        unsafe {
            libc::kill(libc::getpid(), libc::SIGINT);
        }
    }
    let until = Instant::now() + VIEW_GRACE;
    while !thread.is_finished() && Instant::now() < until {
        std::thread::sleep(Duration::from_millis(10));
    }
    if thread.is_finished() {
        let _ = thread.join();
    }
}

#[cfg(test)]
mod tests;
