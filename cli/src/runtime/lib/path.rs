//! `path`: names of files, made and taken apart as text.

use std::path::{Path, PathBuf};
use std::rc::Rc;

use mlua::{Lua, Table, Variadic};

use super::fail;
use crate::runtime::world::World;

pub(super) fn natives(lua: &Lua, world: &Rc<World>) -> mlua::Result<Table> {
    let table = lua.create_table()?;
    table.set("separator", "/")?;
    // path.join("a", "b", "/c") -> "/c": a part that starts with a separator starts again.
    table.set(
        "join",
        lua.create_function(|_, parts: Variadic<String>| {
            let mut joined = PathBuf::new();
            for part in parts.iter() {
                joined.push(part);
            }
            Ok(joined.display().to_string())
        })?,
    )?;
    table.set(
        "dirname",
        lua.create_function(|_, path: String| {
            Ok(match Path::new(&path).parent() {
                Some(parent) if parent.as_os_str().is_empty() => ".".to_owned(),
                Some(parent) => parent.display().to_string(),
                None => path,
            })
        })?,
    )?;
    table.set(
        "basename",
        lua.create_function(|_, path: String| {
            Ok(Path::new(&path)
                .file_name()
                .map_or_else(String::new, |name| name.to_string_lossy().into_owned()))
        })?,
    )?;
    // path.extension("a/b.tar.gz") -> "gz"; "" when it has none.
    table.set(
        "extension",
        lua.create_function(|_, path: String| {
            Ok(Path::new(&path)
                .extension()
                .map_or_else(String::new, |ext| ext.to_string_lossy().into_owned()))
        })?,
    )?;
    let at = Rc::clone(world);
    table.set(
        "absolute",
        lua.create_function(move |_, path: String| {
            std::path::absolute(at.path(&path))
                .map(|path| path.display().to_string())
                .map_err(|why| fail("path.absolute", &path, &why))
        })?,
    )?;
    Ok(table)
}
