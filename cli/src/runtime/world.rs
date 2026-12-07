//! What an app finds around it: the variables and the directory it runs in, and whether there is a
//! terminal. An app that is the program has the process's own; an app that is one of several in a
//! process (a test's, and the program it tests) has an environment of its own, so that none of them
//! changes what the others find: the process's variables and directory are never written.

use std::collections::BTreeMap;
use std::ffi::OsStr;
use std::fmt;
use std::os::unix::ffi::{OsStrExt as _, OsStringExt};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use std::time::{Instant, SystemTime, UNIX_EPOCH};

/// A clock an app reads in place of the machine's: seconds since 1970, as `time.now` gives them. A
/// test sets one to put the time its app finds where the test wants it.
#[derive(Clone)]
pub struct Clock(Arc<dyn Fn() -> f64 + Send + Sync>);

impl Clock {
    pub fn new(now: impl Fn() -> f64 + Send + Sync + 'static) -> Self {
        Self(Arc::new(now))
    }
}

impl fmt::Debug for Clock {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        out.write_str("Clock")
    }
}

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
}

impl World {
    pub fn new(env: Option<Env>) -> Self {
        let started_on_clock = env
            .as_ref()
            .and_then(|env| env.clock.as_ref())
            .map_or(0.0, |clock| (clock.0)());
        Self {
            env,
            started: Instant::now(),
            started_on_clock,
        }
    }

    fn clock(&self) -> Option<&Clock> {
        self.env.as_ref().and_then(|env| env.clock.as_ref())
    }

    /// The time, in seconds since 1970.
    pub fn now(&self) -> f64 {
        match self.clock() {
            Some(clock) => (clock.0)(),
            None => SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map_or(0.0, |since| since.as_secs_f64()),
        }
    }

    /// Seconds since the app began, on a clock that never goes back.
    pub fn monotonic(&self) -> f64 {
        match self.clock() {
            Some(clock) => ((clock.0)() - self.started_on_clock).max(0.0),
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
