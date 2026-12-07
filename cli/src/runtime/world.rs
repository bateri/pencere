//! What an app finds around it: the variables and the directory it runs in, and whether there is a
//! terminal. An app that is the program has the process's own; an app that is one of several in a
//! process (a test's, and the program it tests) has an environment of its own, so that none of them
//! changes what the others find: the process's variables and directory are never written.

use std::collections::BTreeMap;
use std::ffi::OsStr;
use std::fmt;
use std::os::fd::{AsRawFd as _, OwnedFd, RawFd};
use std::os::unix::ffi::{OsStrExt as _, OsStringExt};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// A clock an app reads in place of the machine's: seconds since 1970, as `time.now` gives them. A
/// test sets one to put the time its app finds where the test wants it.
#[derive(Clone)]
pub struct Clock {
    now: Arc<dyn Fn() -> f64 + Send + Sync>,
    /// Where the app's own loop may take the clock on: with nothing to wait for but its timers, it
    /// takes the clock to the first of them (the time of a program run to its end by a test).
    jump: Option<Arc<dyn Fn(f64) + Send + Sync>>,
    /// For the clock of a page's test: whether the page is waiting for an answer of the app. The loop
    /// takes the clock on only then, and only while the app owes the view an answer (see
    /// [`Clock::answering`]).
    waiting: Option<Arc<dyn Fn() -> bool + Send + Sync>>,
}

impl Clock {
    /// A clock that is read, and moved by whoever made it.
    pub fn new(now: impl Fn() -> f64 + Send + Sync + 'static) -> Self {
        Self {
            now: Arc::new(now),
            jump: None,
            waiting: None,
        }
    }

    /// A clock the app's loop may also move: `jump(to)` sets it to `to` seconds since 1970.
    pub fn jumping(
        now: impl Fn() -> f64 + Send + Sync + 'static,
        jump: impl Fn(f64) + Send + Sync + 'static,
    ) -> Self {
        Self {
            now: Arc::new(now),
            jump: Some(Arc::new(jump)),
            waiting: None,
        }
    }

    /// The clock of an app that shows a page a test looks at: the loop takes it on to its first timer
    /// when `waiting()` says the page waits for an answer, the app owes the view one (a call a handler
    /// has not answered, that the view has not given up), and nothing else could bring the answer: no
    /// program it started, no transfer, no work on a thread. A handler that sleeps is answered in a
    /// test's time, and a timer the answer does not wait for does not fall due on the way.
    pub fn answering(
        now: impl Fn() -> f64 + Send + Sync + 'static,
        jump: impl Fn(f64) + Send + Sync + 'static,
        waiting: impl Fn() -> bool + Send + Sync + 'static,
    ) -> Self {
        Self {
            now: Arc::new(now),
            jump: Some(Arc::new(jump)),
            waiting: Some(Arc::new(waiting)),
        }
    }

    fn read(&self) -> f64 {
        (self.now)()
    }
}

impl fmt::Debug for Clock {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        out.write_str("Clock")
    }
}

/// What a program a test stands in for said, and how it ended.
#[derive(Debug, Clone, Default)]
pub struct Stood {
    pub stdout: Vec<u8>,
    pub stderr: Vec<u8>,
    pub code: i32,
}

/// What answers for a program: given its argv and what was written to it, what it said.
pub type Answer = Arc<dyn Fn(&[String], &[u8]) -> Stood + Send + Sync>;

/// The programs a test answers itself: the names it answers for, and what answers (given the program
/// and its arguments, and what was written to it). A program not named is started as it is.
#[derive(Clone)]
pub struct Programs {
    pub names: Vec<String>,
    pub run: Answer,
}

impl fmt::Debug for Programs {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        out.debug_struct("Programs")
            .field("names", &self.names)
            .finish()
    }
}

/// Where what an app writes goes, in place of the process's own output.
pub type Sink = Arc<Mutex<Vec<u8>>>;

/// The environment an app runs in when it is not the process's.
///
/// With one, the app has no terminal either: its standard input is empty, `io.is_terminal` says no,
/// and the programs it runs get the variables and the directory below, not the process's.
#[derive(Debug, Clone, Default)]
pub struct Env {
    /// Every variable the app finds, and the programs it runs.
    pub vars: BTreeMap<String, String>,
    /// The directory its relative paths are in, and the programs it runs start in.
    pub cwd: PathBuf,
    /// The clock it reads; the machine's where there is none.
    pub clock: Option<Clock>,
    /// What `os.hostname` says; the machine's own name where there is none.
    pub hostname: Option<String>,
    /// What `os.username` says; the process's user where there is none.
    pub username: Option<String>,
    /// Where what `io.write` says goes; the process's standard output where there is none.
    pub stdout: Option<Sink>,
    /// Where what `io.ewrite` and `print` say go (without a log file); the process's standard
    /// error where there is none.
    pub stderr: Option<Sink>,
    /// What the app reads as its standard input, to the end; empty where there is none.
    pub stdin: Option<Vec<u8>>,
    /// Programs the app starts that a test answers itself.
    pub programs: Option<Programs>,
}

impl Env {
    /// The process's own environment and directory, as they are now: what a layer is laid over.
    pub fn of_process() -> std::io::Result<Self> {
        Ok(Self {
            vars: text_vars(std::env::vars_os()).into_iter().collect(),
            cwd: std::env::current_dir()?,
            clock: None,
            hostname: None,
            username: None,
            stdout: None,
            stderr: None,
            stdin: None,
            programs: None,
        })
    }
}

/// The environment of an app, as the runtime reads it.
#[derive(Debug)]
pub struct World {
    env: Option<Env>,
    /// When the app began, on the machine's clock and on the one a test gave it: what
    /// `time.monotonic` counts from.
    started: Instant,
    started_on_clock: f64,
    /// The read end of a pipe holding the standard input a test gave the app.
    input: Option<OwnedFd>,
    /// What was read from `input` and not yet given to anyone.
    pub(super) held: Mutex<Vec<u8>>,
}

impl World {
    pub fn new(env: Option<Env>) -> Self {
        let started_on_clock = env
            .as_ref()
            .and_then(|env| env.clock.as_ref())
            .map_or(0.0, Clock::read);
        let input = env
            .as_ref()
            .and_then(|env| env.stdin.clone())
            .and_then(input_pipe);
        Self {
            env,
            started: Instant::now(),
            started_on_clock,
            input,
            held: Mutex::new(Vec::new()),
        }
    }

    /// The environment the app was given, for a worker to be given the same: with a clock that reads what the
    /// app's does but does not move it (it is the app's loop that takes a test's clock on to the next timer, and
    /// a worker that waits must not).
    pub fn env_for_worker(&self) -> Option<Env> {
        let mut env = self.env.clone()?;
        if let Some(clock) = env.clock.take() {
            env.clock = Some(Clock::new(move || clock.read()));
        }
        Some(env)
    }

    fn clock(&self) -> Option<&Clock> {
        self.env.as_ref().and_then(|env| env.clock.as_ref())
    }

    /// The moment on the clock the app's timers are kept by: the machine's, or the test's (the
    /// moments of the test's clock counted from where the app began).
    pub fn instant_now(&self) -> Instant {
        match self.clock() {
            None => Instant::now(),
            Some(_) => self
                .started
                .checked_add(Duration::from_secs_f64(self.monotonic()))
                .unwrap_or(self.started),
        }
    }

    /// Whether the clock is a test's: the loop looks at it often, as nothing wakes it when it moves.
    pub fn has_clock(&self) -> bool {
        self.clock().is_some()
    }

    /// Whether the loop may take the clock on to the next timer when it has nothing else to wait for.
    pub fn can_jump(&self) -> bool {
        self.clock().is_some_and(|clock| clock.jump.is_some())
    }

    /// For the clock of a page's test: whether the page waits for an answer of the app now. None for
    /// any other clock.
    pub fn page_waits(&self) -> Option<bool> {
        self.clock()
            .and_then(|clock| clock.waiting.as_ref().map(|waiting| waiting()))
    }

    /// Takes the clock to `to`, a moment of the timers' (see [`World::instant_now`]).
    pub fn jump_to(&self, to: Instant) {
        if let Some(clock) = self.clock()
            && let Some(jump) = &clock.jump
        {
            let seconds = to.saturating_duration_since(self.started).as_secs_f64();
            jump(self.started_on_clock + seconds);
        }
    }

    /// What the app writes to its standard output, to where it goes.
    pub fn write_stdout(&self, bytes: &[u8]) -> std::io::Result<()> {
        use std::io::Write as _;
        match self.env.as_ref().and_then(|env| env.stdout.as_ref()) {
            Some(sink) => {
                sink.lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .extend_from_slice(bytes);
                Ok(())
            }
            None => {
                let mut out = std::io::stdout().lock();
                out.write_all(bytes).and_then(|()| out.flush())
            }
        }
    }

    /// What the app writes to its standard error, to where it goes.
    pub fn write_stderr(&self, bytes: &[u8]) -> std::io::Result<()> {
        use std::io::Write as _;
        match self.env.as_ref().and_then(|env| env.stderr.as_ref()) {
            Some(sink) => {
                sink.lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .extend_from_slice(bytes);
                Ok(())
            }
            None => {
                let mut out = std::io::stderr().lock();
                out.write_all(bytes).and_then(|()| out.flush())
            }
        }
    }

    /// The descriptor the app's standard input is read from: the process's own, or the pipe a test
    /// filled; none where an app with an environment of its own was given no input.
    pub fn input_fd(&self) -> Option<RawFd> {
        if self.is_process() {
            Some(libc::STDIN_FILENO)
        } else {
            self.input.as_ref().map(|fd| fd.as_raw_fd())
        }
    }

    /// What was read from the input and not yet given (the process's, or this app's own).
    pub(super) fn held(&self) -> MutexGuard<'_, Vec<u8>> {
        self.held.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The time, in seconds since 1970.
    pub fn now(&self) -> f64 {
        match self.clock() {
            Some(clock) => clock.read(),
            None => SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map_or(0.0, |since| since.as_secs_f64()),
        }
    }

    /// Seconds since the app began, on a clock that never goes back.
    pub fn monotonic(&self) -> f64 {
        match self.clock() {
            Some(clock) => (clock.read() - self.started_on_clock).max(0.0),
            None => self.started.elapsed().as_secs_f64(),
        }
    }

    /// The machine's name, as it calls itself; none where it cannot be found.
    pub fn hostname(&self) -> Option<String> {
        match self.env.as_ref().and_then(|env| env.hostname.clone()) {
            Some(name) => Some(name),
            None => Some(process_hostname()).filter(|name| !name.is_empty()),
        }
    }

    /// The name of the person who runs the app; none where the user has no entry.
    pub fn username(&self) -> Option<String> {
        match self.env.as_ref().and_then(|env| env.username.clone()) {
            Some(name) => Some(name),
            None => Some(process_username()).filter(|name| !name.is_empty()),
        }
    }

    /// Whether the app is the process: it has the process's terminal, its input and its signals.
    pub fn is_process(&self) -> bool {
        self.env.is_none()
    }

    /// `path` as the app means it: a relative one is in the app's directory.
    pub fn path(&self, path: impl AsRef<[u8]>) -> PathBuf {
        let path = Path::new(OsStr::from_bytes(path.as_ref()));
        match &self.env {
            Some(env) if !path.is_absolute() => env.cwd.join(path),
            _ => path.to_path_buf(),
        }
    }

    /// A variable, as the bytes it is (the process's own may not be text).
    pub fn var(&self, name: impl AsRef<[u8]>) -> Option<Vec<u8>> {
        match &self.env {
            Some(env) => {
                let name = std::str::from_utf8(name.as_ref()).ok()?;
                env.vars.get(name).map(|value| value.clone().into_bytes())
            }
            None => std::env::var_os(OsStr::from_bytes(name.as_ref())).map(OsStringExt::into_vec),
        }
    }

    /// Every variable, names and values as the bytes they are.
    pub fn vars(&self) -> Vec<(Vec<u8>, Vec<u8>)> {
        match &self.env {
            Some(env) => env
                .vars
                .iter()
                .map(|(name, value)| (name.clone().into_bytes(), value.clone().into_bytes()))
                .collect(),
            None => std::env::vars_os()
                .map(|(name, value)| (name.into_vec(), value.into_vec()))
                .collect(),
        }
    }

    pub fn cwd(&self) -> std::io::Result<PathBuf> {
        match &self.env {
            Some(env) => Ok(env.cwd.clone()),
            None => std::env::current_dir(),
        }
    }

    /// A command that stands for the program `argv` starts, where a test answers for it: a shell
    /// that says what the test's answer said (from files it reads and removes) and ends as it said.
    /// `None` where the test names no such program, and it is started as it is.
    pub fn stand_in(&self, argv: &[String], input: &[u8]) -> Option<Command> {
        let programs = self.env.as_ref()?.programs.as_ref()?;
        let program = argv.first()?;
        let base = program.rsplit('/').next().unwrap_or(program);
        if !programs
            .names
            .iter()
            .any(|name| name == program || name == base)
        {
            return None;
        }
        let said = (programs.run)(argv, input);
        let write = |bytes: &[u8]| -> Option<PathBuf> {
            static NUMBER: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
            let path = std::env::temp_dir().join(format!(
                "pencere-stood-{}-{}",
                std::process::id(),
                NUMBER.fetch_add(1, std::sync::atomic::Ordering::SeqCst)
            ));
            std::fs::write(&path, bytes).ok()?;
            Some(path)
        };
        let (out, err) = (write(&said.stdout)?, write(&said.stderr)?);
        let mut command = self.command("/bin/sh");
        command
            .arg("-c")
            .arg(r#"/bin/cat "$1"; /bin/cat "$2" >&2; /bin/rm -f "$1" "$2"; exit "$3""#)
            .arg("sh")
            .arg(out)
            .arg(err)
            .arg(said.code.to_string());
        Some(command)
    }

    /// A command of this environment: the app's variables and directory, not the process's.
    pub fn command(&self, program: &str) -> Command {
        let Some(env) = &self.env else {
            return Command::new(program);
        };
        // A relative path to a program is found from the directory it starts in, as for a process.
        let mut command = Command::new(program);
        command.env_clear().envs(&env.vars).current_dir(&env.cwd);
        command
    }
}

/// The machine's name as the system gives it ("" where it cannot be found).
fn process_hostname() -> String {
    let mut name = [0u8; 256];
    // SAFETY: fills a buffer of ours, with room for the end of the text.
    let got = unsafe { libc::gethostname(name.as_mut_ptr().cast(), name.len() - 1) };
    if got != 0 {
        return String::new();
    }
    let end = name
        .iter()
        .position(|byte| *byte == 0)
        .unwrap_or(name.len());
    String::from_utf8_lossy(name.get(..end).unwrap_or_default()).into_owned()
}

/// The name of the process's user, from the system's records of users ("" where there is none).
fn process_username() -> String {
    // The record is filled into a buffer of ours, which has to be big enough for it: a
    // user with many names in the record, or a long home, outgrows a small one (ERANGE).
    let mut size = 1024usize;
    loop {
        let mut buffer = vec![0u8; size];
        // SAFETY: the record is filled into buffers of ours, which outlive its use below.
        let (status, name) = unsafe {
            let mut record: libc::passwd = std::mem::zeroed();
            let mut found: *mut libc::passwd = std::ptr::null_mut();
            let status = libc::getpwuid_r(
                libc::geteuid(),
                &raw mut record,
                buffer.as_mut_ptr().cast(),
                buffer.len(),
                &raw mut found,
            );
            let name = if status != 0 || found.is_null() || record.pw_name.is_null() {
                String::new()
            } else {
                std::ffi::CStr::from_ptr(record.pw_name)
                    .to_string_lossy()
                    .into_owned()
            };
            (status, name)
        };
        if status == libc::ERANGE && size < 1 << 20 {
            size *= 4;
            continue;
        }
        break name;
    }
}

/// The variables that are text: one that is not is not one an app can read (and the process's
/// own environment may hold such a variable, which is no reason to fail).
pub(super) fn text_vars(
    all: impl Iterator<Item = (std::ffi::OsString, std::ffi::OsString)>,
) -> Vec<(String, String)> {
    all.filter_map(|(name, value)| Some((name.into_string().ok()?, value.into_string().ok()?)))
        .collect()
}

/// A pipe whose end to read has `data` in it and then ends: the standard input a test gave an app.
/// The data is written on a thread of its own, as it may be more than a pipe holds.
fn input_pipe(data: Vec<u8>) -> Option<OwnedFd> {
    let (reader, mut writer) = std::io::pipe().ok()?;
    std::thread::spawn(move || {
        use std::io::Write as _;
        let _ = writer.write_all(&data);
    });
    Some(reader.into())
}
