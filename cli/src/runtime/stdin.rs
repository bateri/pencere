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

fn pending() -> MutexGuard<'static, Vec<u8>> {
    PENDING.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Whether input was read and not yet given.
pub fn buffered() -> bool {
    !pending().is_empty()
}

/// One read of the descriptor, waiting for it: how many bytes came, 0 at the end of the input.
fn read_descriptor(chunk: &mut [u8]) -> std::io::Result<usize> {
    loop {
        // SAFETY: reads into a buffer of ours from a descriptor that is the process's own.
        let got = unsafe { libc::read(libc::STDIN_FILENO, chunk.as_mut_ptr().cast(), chunk.len()) };
        if let Ok(got) = usize::try_from(got) {
            return Ok(got);
        }
        let error = std::io::Error::last_os_error();
        if error.kind() != std::io::ErrorKind::Interrupted {
            return Err(error);
        }
    }
}

/// `io.read_line`'s line from standard input, without its end; `None` at the end of the input.
/// It waits for the line.
pub fn read_line() -> std::io::Result<Option<Vec<u8>>> {
    loop {
        {
            let mut held = pending();
            if let Some(end) = held.iter().position(|byte| *byte == b'\n') {
                let mut line: Vec<u8> = held.drain(..=end).collect();
                while matches!(line.last(), Some(b'\n' | b'\r')) {
                    line.pop();
                }
                return Ok(Some(line));
            }
        }
        let mut chunk = vec![0u8; PIECE];
        let got = read_descriptor(&mut chunk)?;
        let mut held = pending();
        if got == 0 {
            // The input ended in a line with no end: it is a line too.
            if held.is_empty() {
                return Ok(None);
            }
            let mut line = std::mem::take(&mut *held);
            while matches!(line.last(), Some(b'\n' | b'\r')) {
                line.pop();
            }
            return Ok(Some(line));
        }
        held.extend_from_slice(chunk.get(..got).unwrap_or_default());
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
    // An app with an environment of its own has no standard input: it is empty, and ends at once.
    if !core.world.is_process() {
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
    core.stdin.borrow().as_ref().map(|_| libc::STDIN_FILENO)
}

/// Reads what is waiting on standard input (the loop found it readable), and gives it to the app:
/// a piece to `on_data`, or the end to `on_end`.
pub fn read(core: &Core) {
    let (on_data, on_end) = match core.stdin.borrow().as_ref() {
        Some(reading) => (reading.on_data.clone(), reading.on_end.clone()),
        None => return,
    };
    // What `io.read_line` read past its line comes first.
    let held: Vec<u8> = {
        let mut held = pending();
        let take = held.len().min(PIECE);
        held.drain(..take).collect()
    };
    let mut chunk = vec![0u8; PIECE];
    let (piece, ended) = if !held.is_empty() {
        (Some(held), false)
    } else {
        loop {
            // SAFETY: reads into a buffer of ours from a descriptor that is the process's own; the loop
            // found the descriptor readable, so this does not wait.
            let got =
                unsafe { libc::read(libc::STDIN_FILENO, chunk.as_mut_ptr().cast(), chunk.len()) };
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
