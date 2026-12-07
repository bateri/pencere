//! `io`: the app's text interface, for a terminal that shows no view.

use std::io;
use std::rc::Rc;

use mlua::{Lua, Table, Value};

use super::fail;
use crate::runtime::world::World;

/// The app's text interface: for a terminal that shows no view, and a program that asks the person
/// something. It is the terminal's, whatever `--log` does with `print`.
pub(super) fn natives(lua: &Lua, world: &Rc<World>) -> mlua::Result<Table> {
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
    // io.read_line([prompt]) -> the line without its end, or nil at the end of the input.
    let at = Rc::clone(world);
    table.set(
        "read_line",
        lua.create_function(move |lua, prompt: Option<mlua::String>| {
            use std::io::Write as _;
            if !at.is_process() {
                return Ok(Value::Nil);
            }
            if let Some(prompt) = prompt {
                let mut out = io::stdout().lock();
                let _ = out.write_all(&prompt.as_bytes());
                let _ = out.flush();
            }
            let mut line = Vec::new();
            let got = io::BufRead::read_until(&mut io::stdin().lock(), b'\n', &mut line)
                .map_err(|why| fail("io.read_line", "stdin", &why))?;
            if got == 0 {
                return Ok(Value::Nil);
            }
            while matches!(line.last(), Some(b'\n' | b'\r')) {
                line.pop();
            }
            Ok(Value::String(lua.create_string(line)?))
        })?,
    )?;
    Ok(table)
}
