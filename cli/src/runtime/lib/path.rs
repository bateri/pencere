//! `path`: names of files, made and taken apart as text.

use std::ffi::OsStr;
use std::os::unix::ffi::OsStrExt as _;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use mlua::{Lua, Table, Variadic};

use super::fail;
use crate::runtime::world::World;

pub(super) fn natives(lua: &Lua, world: &Rc<World>) -> mlua::Result<Table> {
    // A path is the bytes it is, whether or not they are text.
    let bytes = |path: &Path| path.as_os_str().as_bytes().to_vec();
    let table = lua.create_table()?;
    table.set("separator", "/")?;
    // path.join("a", "b", "/c") -> "/c": a part that starts with a separator starts again.
    table.set(
        "join",
        lua.create_function(move |lua, parts: Variadic<mlua::String>| {
            let mut joined = PathBuf::new();
            for part in parts.iter() {
                joined.push(OsStr::from_bytes(&part.as_bytes()));
            }
            lua.create_string(bytes(&joined))
        })?,
    )?;
    table.set(
        "dirname",
        lua.create_function(move |lua, path: mlua::String| {
            let given = path.as_bytes();
            lua.create_string(match Path::new(OsStr::from_bytes(&given)).parent() {
                Some(parent) if parent.as_os_str().is_empty() => b".".to_vec(),
                Some(parent) => bytes(parent),
                None => given.to_vec(),
            })
        })?,
    )?;
    table.set(
        "basename",
        lua.create_function(move |lua, path: mlua::String| {
            lua.create_string(
                Path::new(OsStr::from_bytes(&path.as_bytes()))
                    .file_name()
                    .map_or_else(Vec::new, |name| name.as_bytes().to_vec()),
            )
        })?,
    )?;
    // path.extension("a/b.tar.gz") -> "gz"; "" when it has none.
    table.set(
        "extension",
        lua.create_function(move |lua, path: mlua::String| {
            lua.create_string(
                Path::new(OsStr::from_bytes(&path.as_bytes()))
                    .extension()
                    .map_or_else(Vec::new, |ext| ext.as_bytes().to_vec()),
            )
        })?,
    )?;
    let at = Rc::clone(world);
    table.set(
        "absolute",
        lua.create_function(move |lua, path: mlua::String| {
            let given = at.path(&*path.as_bytes());
            let absolute =
                std::path::absolute(&given).map_err(|why| fail("path.absolute", &given, &why))?;
            lua.create_string(bytes(&absolute))
        })?,
    )?;
    Ok(table)
}
