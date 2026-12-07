//! `process.on_signal`: a function of the app is called when the app is sent a signal.
//!
//! The handler of the system does nothing but note the signal and write a byte to a pipe; the loop,
//! which waits on the pipe, calls the functions. The first signal is the app's to handle (it may take
//! the time it needs); a second one of the same kind ends the app at once, as the signal would have, and
//! the programs the app started are asked to end first.

use std::os::fd::RawFd;
use std::sync::Mutex;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU32, Ordering};

use mlua::Function;

use super::core::Core;

/// A function the app asked to be called on a signal.
pub struct Hook {
    pub id: u64,
    pub signal: libc::c_int,
    pub func: Function,
}

/// The signals that came and have not been told to the app, one bit for each signal number.
static PENDING: AtomicU32 = AtomicU32::new(0);

/// The signals that came at least once since they were asked for.
static SEEN: AtomicU32 = AtomicU32::new(0);

/// The ends of the pipe the handler writes to (read, write).
static WAKE: OnceLock<(RawFd, RawFd)> = OnceLock::new();

/// The action each signal had before the app asked for it, to be put back.
/// With how many hooks ask for it.
static OLD: Mutex<Vec<(libc::c_int, libc::sigaction, usize)>> = Mutex::new(Vec::new());

/// The signals the app may ask for, by name.
pub fn number_of(name: &str) -> Option<libc::c_int> {
    match name {
        "term" => Some(libc::SIGTERM),
        "hup" => Some(libc::SIGHUP),
        "int" => Some(libc::SIGINT),
        "quit" => Some(libc::SIGQUIT),
        "usr1" => Some(libc::SIGUSR1),
        "usr2" => Some(libc::SIGUSR2),
        _ => None,
    }
}

fn name_of(signal: libc::c_int) -> &'static str {
    match signal {
        libc::SIGTERM => "term",
        libc::SIGHUP => "hup",
        libc::SIGINT => "int",
        libc::SIGQUIT => "quit",
        libc::SIGUSR1 => "usr1",
        libc::SIGUSR2 => "usr2",
        _ => "other",
    }
}

fn bit(signal: libc::c_int) -> u32 {
    u32::try_from(signal)
        .ok()
        .and_then(|number| 1u32.checked_shl(number))
        .unwrap_or(0)
}

fn wake() -> &'static (RawFd, RawFd) {
    WAKE.get_or_init(|| {
        let mut ends = [0 as libc::c_int; 2];
        // SAFETY: fills two descriptors.
        unsafe {
            libc::pipe(ends.as_mut_ptr());
            for fd in ends {
                libc::fcntl(fd, libc::F_SETFD, libc::FD_CLOEXEC);
                let flags = libc::fcntl(fd, libc::F_GETFL);
                libc::fcntl(fd, libc::F_SETFL, flags | libc::O_NONBLOCK);
            }
        }
        (ends[0], ends[1])
    })
}

extern "C" fn on_signal(signal: libc::c_int) {
    let mark = bit(signal);
    PENDING.fetch_or(mark, Ordering::SeqCst);
    if SEEN.fetch_or(mark, Ordering::SeqCst) & mark != 0 {
        // The second of its kind: the app was given the first and has not ended.
        super::ending::die(signal);
        return;
    }
    if let Some((_, write)) = WAKE.get() {
        // SAFETY: a byte to a descriptor that is open for as long as the app is.
        unsafe {
            libc::write(*write, [1u8].as_ptr().cast(), 1);
        }
    }
}

/// The descriptor the loop waits on.
pub fn watched() -> Option<RawFd> {
    WAKE.get().map(|(read, _)| *read)
}

/// Takes the action for `signal`; what it was is kept for `restore`.
pub fn install(signal: libc::c_int) {
    wake();
    let mut old_actions = OLD
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if let Some(entry) = old_actions
        .iter_mut()
        .find(|(number, _, _)| *number == signal)
    {
        entry.2 += 1;
        return;
    }
    // SAFETY: reads the action in place and replaces it with one that notes the signal and writes a byte.
    unsafe {
        let mut old: libc::sigaction = std::mem::zeroed();
        let mut action: libc::sigaction = std::mem::zeroed();
        action.sa_sigaction = on_signal as *const () as libc::sighandler_t;
        libc::sigemptyset(&raw mut action.sa_mask);
        if libc::sigaction(signal, &raw const action, &raw mut old) == 0 {
            old_actions.push((signal, old, 1));
        }
    }
}

/// Puts back what `signal` did before the app asked for it.
pub fn restore(signal: libc::c_int) {
    let mut old_actions = OLD
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if let Some(at) = old_actions
        .iter()
        .position(|(number, _, _)| *number == signal)
    {
        if let Some(entry) = old_actions.get_mut(at)
            && entry.2 > 1
        {
            entry.2 -= 1;
            return;
        }
        let (_, old, _) = old_actions.swap_remove(at);
        // SAFETY: the action the signal had.
        unsafe {
            libc::sigaction(signal, &raw const old, std::ptr::null_mut());
        }
        SEEN.fetch_and(!bit(signal), Ordering::SeqCst);
        PENDING.fetch_and(!bit(signal), Ordering::SeqCst);
    }
}

/// The signals that came are told to the functions of the app, in the loop.
pub fn told(core: &Core) {
    if let Some((read, _)) = WAKE.get() {
        let mut chunk = [0u8; 64];
        // SAFETY: reads into a buffer of ours from a descriptor that is non-blocking.
        while unsafe { libc::read(*read, chunk.as_mut_ptr().cast(), chunk.len()) } > 0 {}
    }
    // Only the signals this app asked for are taken: another app in the process is told of its own.
    let mine = core
        .signals
        .borrow()
        .iter()
        .fold(0, |mask, hook| mask | bit(hook.signal));
    let came = PENDING.fetch_and(!mine, Ordering::SeqCst) & mine;
    let calls: Vec<(Function, &'static str)> = core
        .signals
        .borrow()
        .iter()
        .filter(|hook| came & bit(hook.signal) != 0)
        .map(|hook| (hook.func.clone(), name_of(hook.signal)))
        .collect();
    for (func, name) in calls {
        if let Ok(text) = core.lua().create_string(name) {
            core.callback(func, vec![mlua::Value::String(text)]);
        }
    }
}

/// A signal that reached the app while a view was served (the library that serves ended the view by it) is
/// told to the functions of the app as well.
pub fn dispatch(core: &Core, signal: libc::c_int) {
    let calls: Vec<(Function, &'static str)> = core
        .signals
        .borrow()
        .iter()
        .filter(|hook| hook.signal == signal)
        .map(|hook| (hook.func.clone(), name_of(signal)))
        .collect();
    for (func, name) in calls {
        if let Ok(text) = core.lua().create_string(name) {
            core.callback(func, vec![mlua::Value::String(text)]);
        }
    }
}
