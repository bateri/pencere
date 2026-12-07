//! The programs an app started, for when a signal ends the app and nothing in the app handles it.
//!
//! A program runs in a group of its own, so that a pipeline is ended whole; the terminal's ⌃C and its
//! hangup go to the app's group only. While a view is up, the program library's handlers turn them
//! into the end of the app, which ends the programs. At other times (an app that is a command and
//! shows nothing, or has not shown its view yet) the default action ends the app and would leave
//! the programs running with nobody to read them. This handler asks their groups to end first, and then
//! ends the app as the signal would have.

use std::ptr;
use std::sync::Once;
use std::sync::atomic::{AtomicI32, AtomicPtr, Ordering};

/// The signals a terminal sends to end a program, which the app would otherwise be ended by.
const ENDING: [libc::c_int; 4] = [libc::SIGINT, libc::SIGTERM, libc::SIGHUP, libc::SIGQUIT];

/// A group the handler knows: the number of the leader, or 0 where the place is free. The places are
/// made when there is none free and are never given back, so that a handler, which can only read
/// atomics, walks a list that only grows; as many programs at once as the app starts are known.
struct Place {
    pid: AtomicI32,
    next: AtomicPtr<Place>,
}

/// The first place of the list.
static GROUPS: AtomicPtr<Place> = AtomicPtr::new(ptr::null_mut());

static INSTALLED: Once = Once::new();

/// The places of the list, in the order they were made.
fn places() -> impl Iterator<Item = &'static Place> {
    let mut at = GROUPS.load(Ordering::SeqCst);
    std::iter::from_fn(move || {
        // SAFETY: a place is made once, leaked and never freed or moved.
        let place = unsafe { at.as_ref() }?;
        at = place.next.load(Ordering::SeqCst);
        Some(place)
    })
}

/// A program was started in a group of its own.
pub fn add(pid: u32) {
    install();
    let Ok(pid) = i32::try_from(pid) else {
        return;
    };
    for place in places() {
        if place
            .pid
            .compare_exchange(0, pid, Ordering::SeqCst, Ordering::SeqCst)
            .is_ok()
        {
            return;
        }
    }
    let made = Box::into_raw(Box::new(Place {
        pid: AtomicI32::new(pid),
        next: AtomicPtr::new(ptr::null_mut()),
    }));
    loop {
        let first = GROUPS.load(Ordering::SeqCst);
        // SAFETY: `made` was just made and is ours until it is in the list.
        unsafe { (*made).next.store(first, Ordering::SeqCst) };
        if GROUPS
            .compare_exchange(first, made, Ordering::SeqCst, Ordering::SeqCst)
            .is_ok()
        {
            return;
        }
    }
}

/// A program was seen to end, or was ended.
pub fn remove(pid: u32) {
    let Ok(pid) = i32::try_from(pid) else {
        return;
    };
    for place in places() {
        let _ = place
            .pid
            .compare_exchange(pid, 0, Ordering::SeqCst, Ordering::SeqCst);
    }
}

/// Ends the app as the signal would have, after the programs it started were asked to end (what a second
/// signal does where the first was given to the app to handle).
pub extern "C" fn die(signal: libc::c_int) {
    on_ending(signal);
}

extern "C" fn on_ending(signal: libc::c_int) {
    for place in places() {
        let pid = place.pid.load(Ordering::SeqCst);
        if pid > 0 {
            // The programs are asked to end as the app's end asks them (`SIGTERM`), whichever signal
            // ended the app: a program started in the background of a shell ignores `SIGINT`.
            // SAFETY: a signal to a group of processes that this one started.
            unsafe {
                libc::kill(-pid, libc::SIGTERM);
            }
        }
    }
    // SAFETY: the signal's own action, taken again, and the signal sent again: it is blocked until
    // this handler returns, and then it ends the app as it would have.
    unsafe {
        libc::signal(signal, libc::SIG_DFL);
        libc::raise(signal);
    }
}

/// Installs the handler, once, for the signals that are not ignored (an app started with one
/// ignored, as `nohup` does, keeps it ignored).
fn install() {
    INSTALLED.call_once(|| {
        for signal in ENDING {
            // SAFETY: reads the action in place, and replaces the default with a handler that
            // only reads atomics and sends signals.
            unsafe {
                let mut old: libc::sigaction = std::mem::zeroed();
                if libc::sigaction(signal, std::ptr::null(), &raw mut old) != 0
                    || old.sa_sigaction != libc::SIG_DFL
                {
                    continue;
                }
                let mut action: libc::sigaction = std::mem::zeroed();
                action.sa_sigaction = on_ending as *const () as libc::sighandler_t;
                libc::sigemptyset(&raw mut action.sa_mask);
                libc::sigaction(signal, &raw const action, std::ptr::null_mut());
            }
        }
    });
}
