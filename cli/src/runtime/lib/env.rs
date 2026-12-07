//! `env`: the environment the app runs in.

use std::rc::Rc;

use mlua::{Lua, Table};

use crate::runtime::world::World;

pub(super) fn natives(lua: &Lua, world: &Rc<World>) -> mlua::Result<Table> {
    let table = lua.create_table()?;
    let at = Rc::clone(world);
    table.set(
        "get",
        lua.create_function(move |lua, name: mlua::String| {
            at.var(&*name.as_bytes())
                .map(|value| lua.create_string(value))
                .transpose()
        })?,
    )?;
    let at = Rc::clone(world);
    table.set(
        "all",
        lua.create_function(move |lua, ()| {
            let all = lua.create_table()?;
            for (name, value) in at.vars() {
                all.set(lua.create_string(name)?, lua.create_string(value)?)?;
            }
            Ok(all)
        })?,
    )?;
    Ok(table)
}
