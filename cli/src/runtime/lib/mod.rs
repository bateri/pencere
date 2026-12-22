//! What the app's `require("pencere")` is made of in Rust: files, paths, the environment, JSON,
//! the clock, and the doors to the loop (timers, processes, the view).
//!
//! The standard library is small on purpose: what an app needs to show what is on the machine it
//! runs on. Its network is a client (`http`, `ws`) and a check that a door is open (`net`): no server, no
//! plain sockets. An app runs with the rights of the person who started it, as any program
//! does; nothing here is a sandbox, and the README says so.

mod data;
mod env;
mod fs;
mod handles;
mod hash;
mod image;
mod io;
mod json;
mod net;
mod os;
mod path;
mod pdf;
mod process;
mod sqlite;
mod sys;
mod time;
mod trash;
mod tree;
mod ws;

use std::os::unix::ffi::OsStrExt as _;
use std::path::Path;
use std::rc::Rc;

use mlua::{Function, Lua, Table, Value};

use super::core::Core;

fn fail(what: &str, path: impl AsRef<Path>, why: &std::io::Error) -> mlua::Error {
    super::failure::machine(what, path, why)
}

/// The table the prelude is given: the functions it builds the module from.
pub fn natives(lua: &Lua, core: &Rc<Core>) -> mlua::Result<Table> {
    let native = lua.create_table()?;
    native.set("fs", fs::natives(lua, core)?)?;
    native.set("process", process::natives(lua, core)?)?;
    native.set("path", path::natives(lua, &core.world)?)?;
    native.set("env", env::natives(lua, &core.world)?)?;
    native.set("json", json::natives(lua)?)?;
    native.set("hash", hash::natives(lua, core)?)?;
    native.set("image", image::natives(lua, core)?)?;
    native.set("pdf", pdf::natives(lua, core)?)?;
    native.set("sqlite", sqlite::natives(lua, core)?)?;
    native.set("sys", sys::natives(lua, core)?)?;
    native.set("net", net::natives(lua, core)?)?;
    native.set("ws", ws::natives(lua, core)?)?;
    native.set("worker", super::worker::natives(lua, core)?)?;
    native.set("os", os::natives(lua, &core.world)?)?;
    native.set("io", io::natives(lua, core)?)?;
    crate::runtime::transfer::natives(lua, core, &native)?;
    crate::runtime::work::natives(lua, core, &native)?;
    data::natives(lua, core, &native)?;
    native.set("text", crate::runtime::text::natives(lua)?)?;
    native.set("regex", crate::runtime::pattern::natives(lua)?)?;
    let args = lua.create_table()?;
    for arg in &core.args {
        args.push(lua.create_string(arg.as_bytes())?)?;
    }
    native.set("args", args)?;
    native.set("name", core.name.as_str())?;

    // ---- the app's own files and the ones it requires --------------------------------
    let hold = Rc::clone(core);
    native.set(
        "app_read",
        lua.create_function(move |lua, path: String| match hold.files.read(&path) {
            Ok(bytes) => Ok(Value::String(lua.create_string(bytes)?)),
            Err(_) => Ok(Value::Nil),
        })?,
    )?;
    let hold = Rc::clone(core);
    native.set(
        "app_has",
        lua.create_function(move |_, path: String| Ok(hold.files.has(&path)))?,
    )?;
    let hold = Rc::clone(core);
    native.set(
        "app_list",
        lua.create_function(move |_, directory: String| {
            hold.files
                .under(&directory)
                .map_err(|why| fail("app.list", &directory, &why))
        })?,
    )?;
    // app.version: the release the app was made for, nil where it was not made for one.
    let hold = Rc::clone(core);
    native.set(
        "app_version",
        lua.create_function(move |_, ()| Ok(hold.files.version().map(str::to_owned)))?,
    )?;
    // app.command(): the words that start this app again from a shell.
    let hold = Rc::clone(core);
    native.set(
        "app_command",
        lua.create_function(move |lua, ()| {
            let exe = std::env::current_exe()
                .map_err(|why| fail("app.command", "the executable", &why))?;
            let argv = lua.create_table()?;
            argv.push(lua.create_string(exe.as_os_str().as_bytes())?)?;
            // An app that is run from its directory is run by the command that runs it there.
            if let Some(project) = hold.files.project() {
                argv.push("dev")?;
                argv.push(lua.create_string(project.as_os_str().as_bytes())?)?;
            }
            Ok(argv)
        })?,
    )?;
    // app.dir(kind): where the app keeps what it keeps for the person, below the folder the XDG
    // variable names or the usual one under their home folder (on a Mac too); nil where there is no home.
    let hold = Rc::clone(core);
    native.set(
        "app_dir",
        lua.create_function(move |lua, kind: String| {
            let (variable, below) = match kind.as_str() {
                "config" => ("XDG_CONFIG_HOME", ".config"),
                "data" => ("XDG_DATA_HOME", ".local/share"),
                "cache" => ("XDG_CACHE_HOME", ".cache"),
                "state" => ("XDG_STATE_HOME", ".local/state"),
                other => {
                    return Err(super::fault(format!(
                        "app.dir: the kinds are \"config\", \"data\", \"cache\" and \"state\", not {other:?}"
                    )));
                }
            };
            let mut dir = match hold.world.var(variable).filter(|dir| dir.first() == Some(&b'/')) {
                Some(dir) => dir,
                None => {
                    let Some(mut home) = hold.world.var("HOME").filter(|home| !home.is_empty())
                    else {
                        return Ok(None);
                    };
                    home.push(b'/');
                    home.extend_from_slice(below.as_bytes());
                    home
                }
            };
            dir.push(b'/');
            dir.extend_from_slice(hold.name.as_bytes());
            Ok(Some(lua.create_string(dir)?))
        })?,
    )?;
    native.set(
        "check_options",
        lua.create_function(|_, (what, options): (String, Table)| {
            crate::runtime::options::check(&what, &options)
        })?,
    )?;
    native.set(
        "load",
        lua.create_function(|lua, (source, name): (mlua::String, String)| {
            lua.load(source.as_bytes().to_vec())
                .set_name(format!("@{name}"))
                .into_function()
        })?,
    )?;

    // ---- words ----------------------------------------------------------------------
    let hold = Rc::clone(core);
    native.set(
        "print",
        lua.create_function(move |_, text: String| {
            hold.log.print(&text);
            Ok(())
        })?,
    )?;
    let hold = Rc::clone(core);
    native.set(
        "report",
        lua.create_function(move |_, text: String| {
            hold.log.error(&text);
            Ok(())
        })?,
    )?;
    // To the terminal, always: for what the person must read once the view is gone.
    native.set(
        "eprint",
        lua.create_function(|_, text: String| {
            // Written, not `eprintln!`ed: a terminal that is closed is not a reason to panic.
            let _ = std::io::Write::write_all(
                &mut std::io::stderr().lock(),
                format!("{text}\n").as_bytes(),
            );
            Ok(())
        })?,
    )?;

    // ---- the end of the app ----------------------------------------------------------
    let hold = Rc::clone(core);
    native.set(
        "finish",
        lua.create_function(move |_, ()| {
            hold.end(hold.outcome());
            Ok(())
        })?,
    )?;
    // The status the app ends with (`exit(code)`); it ends when what is pending has ended.
    let hold = Rc::clone(core);
    native.set(
        "set_status",
        lua.create_function(move |_, code: i32| {
            hold.status.set(code);
            hold.status_said.set(true);
            Ok(())
        })?,
    )?;
    // What the app failed with; the first is kept, and the app ends with it after `finish`.
    let hold = Rc::clone(core);
    native.set(
        "fail",
        lua.create_function(move |_, text: String| {
            hold.failure.borrow_mut().get_or_insert(text);
            Ok(())
        })?,
    )?;
    let hold = Rc::clone(core);
    native.set(
        "set_task",
        lua.create_function(move |_, task: Function| {
            hold.set_task(task);
            Ok(())
        })?,
    )?;

    time::natives(lua, core, &native)?;
    fs::watch(lua, core, &native)?;

    // ---- the terminal, given to a program --------------------------------------------
    let hold = Rc::clone(core);
    native.set(
        "handoff",
        lua.create_function(move |_, (spec, done): (Table, Function)| {
            crate::runtime::handoff::handoff(&hold, spec, done)
        })?,
    )?;

    // ---- processes, standard input and the view -------------------------------------
    let hold = Rc::clone(core);
    native.set(
        "read_stdin",
        lua.create_function(move |_, (on_data, on_end): (Function, Option<Function>)| {
            crate::runtime::stdin::start(&hold, on_data, on_end)
        })?,
    )?;
    let hold = Rc::clone(core);
    native.set(
        "spawn",
        lua.create_function(move |_, options: Table| {
            crate::runtime::process::spawn(&hold, options)
        })?,
    )?;
    let hold = Rc::clone(core);
    native.set(
        "serving",
        lua.create_function(move |_, ()| Ok(hold.serve.borrow().is_some()))?,
    )?;
    let hold = Rc::clone(core);
    native.set(
        "close_view",
        lua.create_function(move |_, ()| {
            if hold.serve.borrow().is_none() {
                return Ok(false);
            }
            // As the app's end closes it (`wait_for_view`): the terminal's own `dismiss`, or, from a
            // terminal that does not list it, what ⌃C does, a `bye`.
            if hold.control.close() == pencere::CloseResult::Unsupported && hold.hand.is_none() {
                // SAFETY: a signal to this process, which the library's handler for it turns into a
                // `bye`.
                unsafe {
                    libc::kill(libc::getpid(), libc::SIGINT);
                }
            }
            Ok(true)
        })?,
    )?;
    let hold = Rc::clone(core);
    native.set(
        "title",
        lua.create_function(move |_, title: Value| {
            match title {
                Value::Nil => hold.control.title(None),
                Value::String(title) => hold.control.title(Some(&title.to_string_lossy())),
                other => {
                    return Err(super::fault(format!(
                        "title: takes text or nil, not a {}",
                        other.type_name()
                    )));
                }
            }
            Ok(())
        })?,
    )?;
    let hold = Rc::clone(core);
    native.set(
        "status",
        lua.create_function(move |_, status: Value| {
            let status = match status {
                Value::Nil => None,
                Value::Table(status) => Some(crate::runtime::serve::status_of(&status)?),
                other => {
                    return Err(super::fault(format!(
                        "status: takes a table or nil, not a {}",
                        other.type_name()
                    )));
                }
            };
            hold.control.status(status);
            Ok(())
        })?,
    )?;
    let hold = Rc::clone(core);
    native.set(
        "host",
        lua.create_function(move |lua, ()| match hold.control.host() {
            Some(host) => Ok(Value::Table(crate::runtime::serve::host_table(lua, &host)?)),
            None => Ok(Value::Nil),
        })?,
    )?;
    let hold = Rc::clone(core);
    native.set(
        "serve",
        lua.create_function(move |_, (options, done): (Table, Function)| {
            crate::runtime::serve::start(&hold, options, done)
        })?,
    )?;
    Ok(native)
}
