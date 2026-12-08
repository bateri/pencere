//! The app's standard input, read as it arrives.
//!
//! A filter in a pipeline gets its data on stdin, and its view (`serve{ filter = true }`) is on the
//! controlling terminal. The data comes at the pace of whatever writes it, so it is read by the loop
//! like the pipes of the processes the app started: the loop waits for it with everything else, gives
//! a piece to the app, and goes back to the app's other work. A read that waited in Lua would hold
//! the view.

use std::rc::{Rc, Weak};
use std::sync::{Mutex, MutexGuard, PoisonError};

use mlua::{Function, Lua, UserData, UserDataMethods, Value};

use super::core::Core;

/// How much of stdin one turn of the loop reads: what a pipe holds at most, so that a writer that
/// is faster than the app does not fill the memory with what the app has not yet looked at.
const PIECE: usize = 64 * 1024;

/// What was read from standard input and not yet given to anyone: `io.read_line` reads in pieces
/// and leaves what comes after its line here, for the next `io.read_line` or for the reading of
/// `io.read_stdin`, so that the two take from one input and nothing is lost between them.
static PENDING: Mutex<Vec<u8>> = Mutex::new(Vec::new());

/// What was read and not yet given: the process's input's, or an app with an environment of its own's.
fn pending(core: &Core) -> MutexGuard<'_, Vec<u8>> {
    if core.world.is_process() {
        PENDING.lock().unwrap_or_else(PoisonError::into_inner)
    } else {
        core.world.held()
    }
}

/// Whether input was read and not yet given.
pub fn buffered(core: &Core) -> bool {
    !pending(core).is_empty()
}

/// What a task that waits for input wants: a line (`io.read_line`) or what has come, up to `count` bytes
/// (`io.read`).
pub struct Want {
    line: bool,
    count: usize,
    done: Function,
    /// What the terminal was before the answer was kept from the screen (`secret`), to be put back.
    echo: Option<libc::termios>,
}

/// Starts a wait for input: `done` is called with the line, or the bytes, or nothing at the end of the input.
/// One wait at a time, and not while `io.read_stdin` has the input.
pub fn want(
    core: &Rc<Core>,
    line: bool,
    count: usize,
    prompt: Option<&[u8]>,
    secret: bool,
    done: Function,
) -> mlua::Result<()> {
    if core.stdin.borrow().is_some() {
        return Err(super::fault(
            "io.read: standard input is being read by `io.read_stdin` (it ends or is stopped first)",
        ));
    }
    if core.stdin_want.borrow().is_some() {
        return Err(super::fault(
            "io.read: standard input is waited for by another task (one at a time)",
        ));
    }
    // An app with an environment of its own has the input the test gave it, or none: it is empty.
    if core.world.input_fd().is_none() {
        core.add_timer(std::time::Duration::ZERO, None, done);
        return Ok(());
    }
    if let Some(prompt) = prompt {
        // The prompt is for the person at the terminal: on the standard error it is not in what a filter writes.
        let _ = core.world.write_stderr(prompt);
    }
    let echo = if secret { hide_echo() } else { None };
    *core.stdin_want.borrow_mut() = Some(Want {
        line,
        count,
        done,
        echo,
    });
    Ok(())
}

/// The terminal does not show what is typed; what it was before, where there is a terminal.
fn hide_echo() -> Option<libc::termios> {
    // SAFETY: reads and sets the attributes of descriptor 0, a structure of ours.
    unsafe {
        if libc::isatty(libc::STDIN_FILENO) != 1 {
            return None;
        }
        let mut before: libc::termios = std::mem::zeroed();
        if libc::tcgetattr(libc::STDIN_FILENO, &raw mut before) != 0 {
            return None;
        }
        let mut quiet = before;
        quiet.c_lflag &= !libc::ECHO;
        (libc::tcsetattr(libc::STDIN_FILENO, libc::TCSANOW, &raw const quiet) == 0)
            .then_some(before)
    }
}

fn show_echo(before: &libc::termios) {
    // SAFETY: sets the attributes of descriptor 0 to ones it had.
    unsafe {
        libc::tcsetattr(libc::STDIN_FILENO, libc::TCSANOW, before);
    }
}

/// Gives up the wait (the task was cancelled, or the app is ending): the terminal shows what is typed again.
pub fn unwant(core: &Core) {
    if let Some(want) = core.stdin_want.borrow_mut().take()
        && let Some(echo) = &want.echo
    {
        show_echo(echo);
    }
}

/// Whether a wait can be answered with what was read already.
fn answerable(core: &Core, ended: bool) -> bool {
    let held = pending(core);
    match core.stdin_want.borrow().as_ref() {
        Some(want) if want.line => ended || held.contains(&b'\n'),
        Some(_) => ended || !held.is_empty(),
        None => false,
    }
}

/// Answers the wait with what is read (the input has `ended` where the last read said so).
fn answer(core: &Core, ended: bool) {
    let Some(want) = core.stdin_want.borrow_mut().take() else {
        return;
    };
    if let Some(echo) = &want.echo {
        show_echo(echo);
        // The person's own end of line was not shown (on the standard error, where the prompt was).
        let _ = core.world.write_stderr(b"\n");
    }
    let taken: Option<Vec<u8>> = {
        let mut held = pending(core);
        if want.line {
            if let Some(end) = held.iter().position(|byte| *byte == b'\n') {
                let mut line: Vec<u8> = held.drain(..=end).collect();
                while matches!(line.last(), Some(b'\n' | b'\r')) {
                    line.pop();
                }
                Some(line)
            } else if ended && !held.is_empty() {
                // The input ended in a line with no end: it is a line too.
                Some(std::mem::take(&mut *held))
            } else {
                None
            }
        } else if held.is_empty() {
            None
        } else {
            let take = held.len().min(want.count);
            Some(held.drain(..take).collect())
        }
    };
    let value = taken
        .and_then(|bytes| piece_value(core.lua(), &bytes))
        .unwrap_or(Value::Nil);
    core.callback(want.done, vec![value]);
}

/// Whether the loop should go on without waiting: what was read is enough for a wait, or is the reading's.
pub fn ready(core: &Core) -> bool {
    (core.stdin.borrow().is_some() && buffered(core)) || answerable(core, false)
}

/// One turn of a wait for input (the loop found the descriptor readable, or there is enough already).
fn serve_want(core: &Core) {
    if answerable(core, false) {
        answer(core, false);
        return;
    }
    let Some(fd) = core.world.input_fd() else {
        return;
    };
    let mut chunk = vec![0u8; PIECE];
    // SAFETY: reads into a buffer of ours from a descriptor that is the app's own; the loop found it
    // readable, so this does not wait.
    let got = loop {
        let got = unsafe { libc::read(fd, chunk.as_mut_ptr().cast(), chunk.len()) };
        if got >= 0 {
            break got;
        }
        match std::io::Error::last_os_error().kind() {
            std::io::ErrorKind::Interrupted => {}
            std::io::ErrorKind::WouldBlock => return,
            // An input that cannot be read is an input that has ended.
            _ => break 0,
        }
    };
    if got > 0 {
        let at = usize::try_from(got).unwrap_or(0);
        pending(core).extend_from_slice(chunk.get(..at).unwrap_or_default());
    }
    if answerable(core, got == 0) {
        answer(core, got == 0);
    }
}

/// The reading of stdin that is going on: who is given what.
pub struct Stdin {
    pub on_data: Function,
    pub on_end: Option<Function>,
}

/// `io.read_stdin(on_data[, on_end])`: starts the reading. One reading at a time.
pub fn start(core: &Rc<Core>, on_data: Function, on_end: Option<Function>) -> mlua::Result<Handle> {
    if core.stdin.borrow().is_some() {
        return Err(super::fault(
            "io.read_stdin: standard input is already being read (it ends or is stopped first)",
        ));
    }
    // What a task waits for on it is answered only while nothing else is reading it.
    if core.stdin_want.borrow().is_some() {
        return Err(super::fault(
            "io.read_stdin: standard input is waited for by `io.read` or `io.read_line` (it is answered or cancelled first)",
        ));
    }
    // An app with an environment of its own has the input the test gave it, or none: it ends at once.
    if core.world.input_fd().is_none() {
        if let Some(on_end) = on_end {
            core.add_timer(std::time::Duration::ZERO, None, on_end);
        }
        return Ok(Handle { core: core.weak() });
    }
    *core.stdin.borrow_mut() = Some(Stdin { on_data, on_end });
    Ok(Handle { core: core.weak() })
}

/// The reading, for the app to stop.
pub struct Handle {
    core: Weak<Core>,
}

impl UserData for Handle {
    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        // reading:stop(): no more is read and `on_end` is not called. Standard input is closed, as
        // far as what writes it can tell (it is told the pipe has no reader), and descriptor 0
        // stays taken, so that nothing the app opens is later mistaken for it. Whether it was still
        // being read.
        methods.add_method("stop", |_, this, ()| {
            let Some(core) = this.core.upgrade() else {
                return Ok(false);
            };
            let was = core.stdin.borrow_mut().take().is_some();
            if was {
                close();
            }
            Ok(was)
        });
        methods.add_method("active", |_, this, ()| {
            Ok(this
                .core
                .upgrade()
                .is_some_and(|core| core.stdin.borrow().is_some()))
        });
    }
}

/// Descriptor 0 is made the empty device, which lets go of the pipe it was.
fn close() {
    // SAFETY: opens a path we name and makes the descriptor it gives descriptor 0; nothing else
    // holds the new one.
    unsafe {
        let null = libc::open(c"/dev/null".as_ptr(), libc::O_RDONLY | libc::O_CLOEXEC);
        if null >= 0 {
            libc::dup2(null, libc::STDIN_FILENO);
            if null != libc::STDIN_FILENO {
                libc::close(null);
            }
        }
    }
}

/// Whether the descriptor `poll` is to watch for standard input.
pub fn watched(core: &Core) -> Option<libc::c_int> {
    (core.stdin.borrow().is_some() || core.stdin_want.borrow().is_some())
        .then(|| core.world.input_fd())
        .flatten()
}

/// Reads what is waiting on standard input (the loop found it readable), and gives it to the app:
/// a piece to `on_data`, or the end to `on_end`.
pub fn read(core: &Core) {
    // The borrow ends before the app is called: it may start a reading itself.
    let reading = core
        .stdin
        .borrow()
        .as_ref()
        .map(|reading| (reading.on_data.clone(), reading.on_end.clone()));
    let Some((on_data, on_end)) = reading else {
        serve_want(core);
        return;
    };
    // What `io.read_line` read past its line comes first.
    let held: Vec<u8> = {
        let mut held = pending(core);
        let take = held.len().min(PIECE);
        held.drain(..take).collect()
    };
    let mut chunk = vec![0u8; PIECE];
    let (piece, ended) = if !held.is_empty() {
        (Some(held), false)
    } else if let Some(fd) = core.world.input_fd() {
        loop {
            // SAFETY: reads into a buffer of ours from a descriptor that is the app's own; the loop
            // found the descriptor readable, so this does not wait.
            let got = unsafe { libc::read(fd, chunk.as_mut_ptr().cast(), chunk.len()) };
            if got > 0 {
                chunk.truncate(got as usize);
                break (Some(chunk), false);
            }
            if got == 0 {
                break (None, true);
            }
            let error = std::io::Error::last_os_error();
            match error.kind() {
                std::io::ErrorKind::Interrupted => continue,
                std::io::ErrorKind::WouldBlock => break (None, false),
                // An input that cannot be read is an input that has ended.
                _ => break (None, true),
            }
        }
    } else {
        (None, true)
    };
    if let Some(piece) = piece {
        let Some(lua) = piece_value(core.lua(), &piece) else {
            return;
        };
        core.callback(on_data, vec![lua]);
        if core.exit().is_some() {
            return;
        }
    }
    if ended {
        // Taken out before `on_end` runs, so that it can start a reading of its own.
        let was = core.stdin.borrow_mut().take().is_some();
        if was && let Some(on_end) = on_end {
            core.callback(on_end, Vec::new());
        }
    }
}

fn piece_value(lua: &Lua, piece: &[u8]) -> Option<Value> {
    lua.create_string(piece).ok().map(Value::String)
}
