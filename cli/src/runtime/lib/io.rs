//! `io`: the app's text interface, for a terminal that shows no view.

use std::io;
use std::rc::Rc;

use mlua::{Function, Lua, Table};

use super::fail;
use crate::runtime::core::Core;

/// The app's text interface: for a terminal that shows no view, and a program that asks the person
/// something. It is the terminal's, whatever `--log` does with `print`.
pub(super) fn natives(lua: &Lua, core: &Rc<Core>) -> mlua::Result<Table> {
    let world = &core.world;
    let table = lua.create_table()?;
    // io.write(text): to the terminal, as it is (no newline after it).
    table.set(
        "write",
        lua.create_function(|_, text: mlua::String| {
            use std::io::Write as _;
            let mut out = io::stdout().lock();
            out.write_all(&text.as_bytes())
                .and_then(|()| out.flush())
                .map_err(|why| fail("io.write", "stdout", &why))
        })?,
    )?;
    // io.ewrite(text): to the terminal's error output, as it is: what a program says of its own
    // failure, apart from what it prints for a person or a pipe to read.
    table.set(
        "ewrite",
        lua.create_function(|_, text: mlua::String| {
            use std::io::Write as _;
            let mut out = io::stderr().lock();
            out.write_all(&text.as_bytes())
                .and_then(|()| out.flush())
                .map_err(|why| fail("io.ewrite", "stderr", &why))
        })?,
    )?;
    // io.is_terminal(stream) -> whether "stdin", "stdout" or "stderr" is a terminal.
    let at = Rc::clone(world);
    table.set(
        "is_terminal",
        lua.create_function(move |_, stream: String| {
            let fd = match stream.as_str() {
                "stdin" => libc::STDIN_FILENO,
                "stdout" => libc::STDOUT_FILENO,
                "stderr" => libc::STDERR_FILENO,
                other => {
                    return Err(crate::runtime::fault(format!(
                        "io.is_terminal: a stream is \"stdin\", \"stdout\" or \"stderr\", not {other:?}"
                    )));
                }
            };
            // An app with an environment of its own has no terminal: it is not the process.
            // SAFETY: asks whether a descriptor of the process is a terminal.
            Ok(at.is_process() && unsafe { libc::isatty(fd) } == 1)
        })?,
    )?;
    // io.want(done, kind, count, prompt, secret): a wait for a line (`kind` "line") or for what has come, up to `count`
    // bytes (`kind` "bytes"); `done` is given it, or nothing at the end of the input.
    let hold = Rc::clone(core);
    table.set(
        "want",
        lua.create_function(
            move |_,
                  (done, kind, count, prompt, secret): (
                Function,
                String,
                Option<f64>,
                Option<mlua::String>,
                Option<bool>,
            )| {
                let count = match count {
                    None => 64 * 1024,
                    Some(count) if count.fract() == 0.0 && (1.0..=1.0e9).contains(&count) => {
                        count as usize
                    }
                    Some(_) => {
                        return Err(crate::runtime::fault(
                            "io.read: the number of bytes is a whole number, 1 or more",
                        ));
                    }
                };
                crate::runtime::stdin::want(
                    &hold,
                    kind == "line",
                    count,
                    prompt
                        .as_ref()
                        .map(|prompt| prompt.as_bytes().to_vec())
                        .as_deref(),
                    secret.unwrap_or(false),
                    done,
                )
            },
        )?,
    )?;
    let hold = Rc::clone(core);
    table.set(
        "unwant",
        lua.create_function(move |_, ()| {
            crate::runtime::stdin::unwant(&hold);
            Ok(())
        })?,
    )?;
    // io.size() -> rows, columns of the terminal, nil where there is none.
    let at = Rc::clone(world);
    table.set(
        "size",
        lua.create_function(move |_, ()| {
            if !at.is_process() {
                return Ok((None, None));
            }
            for fd in [libc::STDOUT_FILENO, libc::STDERR_FILENO, libc::STDIN_FILENO] {
                // SAFETY: asks a terminal how big it is; fills a structure of ours.
                let (ok, size) = unsafe {
                    let mut size: libc::winsize = std::mem::zeroed();
                    (libc::ioctl(fd, libc::TIOCGWINSZ, &raw mut size) == 0, size)
                };
                if ok && size.ws_row > 0 && size.ws_col > 0 {
                    return Ok((Some(size.ws_row), Some(size.ws_col)));
                }
            }
            Ok((None, None))
        })?,
    )?;
    Ok(table)
}
