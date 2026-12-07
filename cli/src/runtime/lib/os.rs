//! `os`: the machine the app runs on, and the person who runs it.

use std::rc::Rc;

use mlua::{Lua, Table};

use crate::runtime::world::World;

pub(super) fn natives(lua: &Lua, world: &Rc<World>) -> mlua::Result<Table> {
    let table = lua.create_table()?;
    table.set("platform", std::env::consts::OS)?;
    table.set("arch", std::env::consts::ARCH)?;
    // The person's home directory, or nil where there is none to be found.
    let at = Rc::clone(world);
    table.set(
        "home",
        lua.create_function(move |_, ()| Ok(at.var("HOME").filter(|home| !home.is_empty())))?,
    )?;
    let at = Rc::clone(world);
    table.set(
        "tmpdir",
        lua.create_function(move |_, ()| {
            // The directory for temporary files is the platform's, as `TMPDIR` says where it is.
            Ok(match at.var("TMPDIR").filter(|dir| !dir.is_empty()) {
                Some(dir) if !at.is_process() => dir,
                _ => std::env::temp_dir().display().to_string(),
            })
        })?,
    )?;
    // The machine's name, as it calls itself ("" where it cannot be found).
    let at = Rc::clone(world);
    table.set(
        "hostname",
        lua.create_function(move |_, ()| Ok(at.hostname()))?,
    )?;
    // The name of the person who runs the app, from the system's records of users ("" where the
    // user has no entry).
    let at = Rc::clone(world);
    table.set(
        "username",
        lua.create_function(move |_, ()| Ok(at.username()))?,
    )?;
    Ok(table)
}
