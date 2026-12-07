//! The app's own program, run in this process for a test: the Lua runtime of the command, given an
//! environment of its own (the test's and nothing of the process's) and a view handed over instead of a
//! terminal, on a thread of its own; or run to its end with no view, as a subcommand.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{RecvTimeoutError, channel};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use pencere_cli::{
    Clock, Config, Env, Exit, Handed, Programs, Project, Remote, Runner, Serve, Served,
};
use pencere_drive::headless::InProcess;

/// How long the program is given to end when its page is let go of.
const GRACE: Duration = Duration::from_secs(5);

/// What the program is run with: the layers over the process's own.
pub struct Setting {
    pub root: PathBuf,
    pub args: Vec<String>,
    pub env: BTreeMap<String, String>,
    pub cwd: Option<PathBuf>,
    /// Where its `print` and errors go.
    pub log: PathBuf,
    /// The terminal it is told it runs in: `(name, version)`.
    pub host: (String, String),
    /// The clock it reads: the test's, which the test moves.
    pub clock: Clock,
    /// The programs it starts that the test answers itself.
    pub programs: Option<Programs>,
}

/// The program running, and what ends it.
pub struct App {
    remote: Remote,
    thread: Option<JoinHandle<Exit>>,
    /// The `serve` of the program, which ends when this is let go of.
    served: Option<Served>,
}

impl App {
    /// Starts the program of the app in `setting` and waits, at most `within`, for it to show its
    /// view: the conversation with it, and the program. `idle` is called between looks, on this
    /// thread: the test answers the programs the app starts as it starts there.
    pub fn start(
        setting: Setting,
        within: Duration,
        mut idle: impl FnMut(),
    ) -> Result<(Self, InProcess), String> {
        let (hand, handed) = channel::<Handed>();
        let (ready, remote) = channel::<Result<Remote, String>>();
        let log = setting.log.clone();
        let host = setting.host.clone();
        let thread = std::thread::Builder::new()
            .name("pencere-test-program".into())
            .spawn(move || run(setting, hand, &ready))
            .map_err(|error| format!("the app's program cannot be started: {error}"))?;
        let remote = match remote.recv_timeout(within) {
            Ok(Ok(remote)) => remote,
            Ok(Err(why)) => return Err(why),
            Err(_) => return Err("the app's program did not start".to_owned()),
        };
        let mut app = Self {
            remote,
            thread: Some(thread),
            served: None,
        };
        let began = Instant::now();
        loop {
            idle();
            match handed.recv_timeout(Duration::from_millis(5)) {
                Ok(taken) => {
                    app.served = Some(taken.served);
                    // As the first `welcome` of a terminal does: before the view is used.
                    let mut program = InProcess::new(taken.options);
                    program.welcome(&host.0, &host.1);
                    return Ok((app, program));
                }
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => {}
            }
            let over = app.thread.as_ref().is_none_or(JoinHandle::is_finished);
            if over {
                let exit = app.thread.take().map(JoinHandle::join);
                let how = match exit {
                    Some(Ok(Exit::Failed(why))) => format!("it failed: {why}"),
                    Some(Ok(Exit::Done(status))) => format!("it ended with the status {status}"),
                    Some(Ok(Exit::Restart)) => "it was asked to start again".to_owned(),
                    _ => "its thread panicked".to_owned(),
                };
                return Err(format!(
                    "the app's program ended before it showed its view: {how}{}",
                    tail(&log)
                ));
            }
            if began.elapsed() > within {
                app.stop();
                return Err(format!(
                    "the app's program did not show its view within {within:?}{}",
                    tail(&log)
                ));
            }
        }
    }

    /// The program's view is over, as the program closing it makes it: its `serve` returns.
    pub fn end_view(&mut self) {
        drop(self.served.take());
    }

    /// Ends the program: its view is over, and it is asked to end if it goes on.
    pub fn stop(mut self) {
        drop(self.served.take());
        self.remote.restart();
        let Some(thread) = self.thread.take() else {
            return;
        };
        let until = Instant::now() + GRACE;
        while !thread.is_finished() && Instant::now() < until {
            std::thread::sleep(Duration::from_millis(5));
        }
        if thread.is_finished() {
            let _ = thread.join();
        }
    }
}

/// The last of what the program printed, for the words of a failure.
fn tail(log: &Path) -> String {
    let Ok(text) = std::fs::read_to_string(log) else {
        return String::new();
    };
    let lines: Vec<&str> = text.lines().collect();
    let from = lines.len().saturating_sub(12);
    let shown = lines.get(from..).unwrap_or_default().join("\n");
    if shown.is_empty() {
        String::new()
    } else {
        format!("\nwhat it printed:\n{shown}")
    }
}

/// The time of the program under test: where it began on the machine's clock, and how far the test
/// has moved it since (never back).
#[derive(Clone)]
pub struct Time {
    base: f64,
    moved: Arc<AtomicU64>,
    /// Whether the page waits for an answer of the program now: its loop may take the clock on then.
    waiting: Arc<AtomicBool>,
}

impl Time {
    /// A time that began at `base` seconds since 1970.
    pub fn at(base: f64) -> Self {
        Self {
            base,
            moved: Arc::default(),
            waiting: Arc::default(),
        }
    }

    /// The machine's time, now.
    pub fn now_of_machine() -> f64 {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0.0, |since| since.as_secs_f64())
    }

    fn now(&self) -> f64 {
        self.base + f64::from_bits(self.moved.load(Ordering::SeqCst))
    }

    /// Takes the program's clock to `seconds` after it began, if that is later than it stands.
    pub fn set(&self, seconds: f64) {
        if !seconds.is_finite() {
            return;
        }
        let mut seen = self.moved.load(Ordering::SeqCst);
        while f64::from_bits(seen) < seconds {
            match self.moved.compare_exchange(
                seen,
                seconds.to_bits(),
                Ordering::SeqCst,
                Ordering::SeqCst,
            ) {
                Ok(_) => return,
                Err(now) => seen = now,
            }
        }
    }

    /// Says whether the page waits for an answer of the program: while it does, the program's loop may take
    /// its clock on to the next timer, if what the answer waits for is nothing but timers
    /// (`Clock::answering`).
    pub fn page_waits(&self, waits: bool) {
        self.waiting.store(waits, Ordering::SeqCst);
    }

    /// The clock of the program of a page: the test moves it (`page:advance`), and the program's loop takes
    /// it on to what an answer it owes the page waits for, while the page waits for that answer.
    pub fn answering(&self) -> Clock {
        let (read, set, waiting) = (self.clone(), self.clone(), self.clone());
        Clock::answering(
            move || read.now(),
            move |to| set.set(to - set.base),
            move || waiting.waiting.load(Ordering::SeqCst),
        )
    }

    /// A clock the program's loop takes on to what it waits for: a program run to its end.
    pub fn jumping(&self) -> Clock {
        let (read, set) = (self.clone(), self.clone());
        Clock::jumping(move || read.now(), move |to| set.set(to - set.base))
    }
}

/// The environment of a test's program: the test's variables and directory and nothing of the
/// process's, the test's clock, and the programs the test answers for.
fn environment(setting: &Setting, root: &Path) -> Env {
    Env {
        vars: setting.env.clone(),
        cwd: setting.cwd.clone().unwrap_or_else(|| root.to_path_buf()),
        clock: Some(setting.clock.clone()),
        programs: setting.programs.clone(),
        ..Env::default()
    }
}

fn run(
    setting: Setting,
    hand: std::sync::mpsc::Sender<Handed>,
    ready: &std::sync::mpsc::Sender<Result<Remote, String>>,
) -> Exit {
    let made = (|| {
        let project = Project::find(&setting.root, None)?;
        let name = project.name()?;
        let env = environment(&setting, &setting.root);
        let config = Config {
            files: project.files(),
            name,
            args: setting.args.into_iter().map(Into::into).collect(),
            log: Some(setting.log),
            env: Some(env),
            modules: Vec::new(),
            serve: Serve::Hand(hand),
        };
        Runner::new(config).map_err(|error| error.to_string())
    })();
    match made {
        Ok(runner) => {
            let _ = ready.send(Ok(runner.remote()));
            runner.run()
        }
        Err(why) => {
            let _ = ready.send(Err(format!("the app's program cannot be run: {why}")));
            Exit::Failed(why)
        }
    }
}

/// What a program left when it was run to its end.
pub struct Ended {
    pub code: i32,
    pub stdout: Vec<u8>,
    pub stderr: Vec<u8>,
}

/// A program run to its end with no view: what it is given, and what it is run with.
pub struct Subcommand {
    pub setting: Setting,
    /// What it reads as its standard input.
    pub stdin: Vec<u8>,
}

/// Runs the program to its end, as a subcommand of the app is run from a shell: no terminal hosts a
/// view (a `serve` runs its `fallback`), what it writes is kept, and its status is what it ends
/// with. `idle` is called between looks, on this thread: the test answers the programs there. A
/// program that does not end within `within` is ended, and that is an error.
pub fn run_to_end(
    sub: Subcommand,
    within: Duration,
    mut idle: impl FnMut(),
) -> Result<Ended, String> {
    let stdout: pencere_cli::Sink = Arc::default();
    let stderr: pencere_cli::Sink = Arc::default();
    let (ready, remote) = channel::<Result<Remote, String>>();
    let (out, err) = (stdout.clone(), stderr.clone());
    let thread = std::thread::Builder::new()
        .name("pencere-test-subcommand".into())
        .spawn(move || {
            let setting = sub.setting;
            let made = (|| {
                let project = Project::find(&setting.root, None)?;
                let name = project.name()?;
                let mut env = environment(&setting, &setting.root);
                env.stdout = Some(out);
                env.stderr = Some(err);
                env.stdin = Some(sub.stdin);
                let config = Config {
                    files: project.files(),
                    name,
                    args: setting.args.into_iter().map(Into::into).collect(),
                    log: None,
                    env: Some(env),
                    modules: Vec::new(),
                    serve: Serve::Terminal,
                };
                Runner::new(config).map_err(|error| error.to_string())
            })();
            match made {
                Ok(runner) => {
                    let _ = ready.send(Ok(runner.remote()));
                    runner.run()
                }
                Err(why) => {
                    let _ = ready.send(Err(format!("the app's program cannot be run: {why}")));
                    Exit::Failed(why)
                }
            }
        })
        .map_err(|error| format!("the app's program cannot be started: {error}"))?;
    let remote = match remote.recv_timeout(Duration::from_secs(30)) {
        Ok(Ok(remote)) => remote,
        Ok(Err(why)) => return Err(why),
        Err(_) => return Err("the app's program did not start".to_owned()),
    };
    let began = Instant::now();
    while !thread.is_finished() {
        if began.elapsed() > within {
            remote.restart();
            let until = Instant::now() + GRACE;
            while !thread.is_finished() && Instant::now() < until {
                std::thread::sleep(Duration::from_millis(5));
            }
            return Err(format!(
                "the program did not end within {within:?}; what it said:\n{}",
                String::from_utf8_lossy(
                    &stderr.lock().map(|held| held.clone()).unwrap_or_default()
                )
            ));
        }
        idle();
        std::thread::sleep(Duration::from_millis(2));
    }
    let code = match thread.join() {
        Ok(Exit::Done(status)) => status & 0xff,
        Ok(Exit::Failed(_)) => 1,
        Ok(Exit::Restart) => 0,
        Err(_) => return Err("the program's thread panicked".to_owned()),
    };
    let take = |sink: &pencere_cli::Sink| sink.lock().map(|held| held.clone()).unwrap_or_default();
    Ok(Ended {
        code,
        stdout: take(&stdout),
        stderr: take(&stderr),
    })
}
