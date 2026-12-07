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
    // path.stem("a/b.tar.gz") -> "b.tar"; a name that starts with a dot has no extension (".bashrc" is its own stem).
    table.set(
        "stem",
        lua.create_function(move |lua, path: mlua::String| {
            lua.create_string(
                Path::new(OsStr::from_bytes(&path.as_bytes()))
                    .file_stem()
                    .map_or_else(Vec::new, |name| name.as_bytes().to_vec()),
            )
        })?,
    )?;
    // path.normalize(path): `.` and `..` and doubled separators taken out by looking at the text alone (no
    // link is followed); `..` above the top of an absolute path is the top, above a relative one it stays.
    table.set(
        "normalize",
        lua.create_function(move |lua, path: mlua::String| {
            lua.create_string(normalized(&path.as_bytes()))
        })?,
    )?;
    table.set(
        "is_absolute",
        lua.create_function(move |_, path: mlua::String| {
            Ok(path.as_bytes().first() == Some(&b'/'))
        })?,
    )?;
    // path.relative(path, from) -> how to get to `path` from the directory `from` (both made absolute from the
    // app's directory first, and taken as text: "." for the same place).
    let at = Rc::clone(world);
    table.set(
        "relative",
        lua.create_function(move |lua, (path, from): (mlua::String, mlua::String)| {
            let absolute = |given: &mlua::String| -> mlua::Result<Vec<u8>> {
                let given = at.path(&*given.as_bytes());
                let made = std::path::absolute(&given)
                    .map_err(|why| fail("path.relative", &given, &why))?;
                Ok(normalized(made.as_os_str().as_bytes()))
            };
            let (path, from) = (absolute(&path)?, absolute(&from)?);
            let parts = |text: &[u8]| -> Vec<Vec<u8>> {
                text.split(|byte| *byte == b'/')
                    .filter(|part| !part.is_empty())
                    .map(<[u8]>::to_vec)
                    .collect()
            };
            let (path, from) = (parts(&path), parts(&from));
            let shared = path.iter().zip(&from).take_while(|(a, b)| a == b).count();
            let mut out: Vec<Vec<u8>> = vec![b"..".to_vec(); from.len() - shared];
            out.extend(path.get(shared..).unwrap_or_default().iter().cloned());
            lua.create_string(if out.is_empty() {
                b".".to_vec()
            } else {
                out.join(&b'/')
            })
        })?,
    )?;
    // path.expand("~/x") -> the person's home folder for the `~`; nil where there is none to be found. A path that does not start
    // with `~` or `~/` is as it was.
    let at = Rc::clone(world);
    table.set(
        "expand",
        lua.create_function(move |lua, path: mlua::String| {
            let given = path.as_bytes();
            let rest = match given.strip_prefix(b"~") {
                Some(rest) if rest.is_empty() || rest.first() == Some(&b'/') => rest,
                _ => return Ok(Some(lua.create_string(&*given)?)),
            };
            let Some(home) = at.var("HOME").filter(|home| !home.is_empty()) else {
                return Ok(None);
            };
            let mut out = home;
            out.extend_from_slice(rest);
            Ok(Some(lua.create_string(out)?))
        })?,
    )?;
    // path.match(glob, path) -> whether the whole of `path` is what the glob says: `*` is what is in one name,
    // `**` may cross a `/`, `?` is one byte.
    table.set(
        "match",
        lua.create_function(move |_, (pattern, path): (mlua::String, mlua::String)| {
            Ok(super::tree::glob(&pattern.as_bytes(), &path.as_bytes()))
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

/// A path without the `.`, the `..` and the doubled separators it says by text alone.
fn normalized(path: &[u8]) -> Vec<u8> {
    let absolute = path.first() == Some(&b'/');
    let mut kept: Vec<&[u8]> = Vec::new();
    for part in path.split(|byte| *byte == b'/') {
        match part {
            b"" | b"." => {}
            b".." => {
                if kept.last().is_some_and(|last| *last != b"..") {
                    kept.pop();
                } else if !absolute {
                    kept.push(part);
                }
            }
            other => kept.push(other),
        }
    }
    let mut out = Vec::new();
    if absolute {
        out.push(b'/');
    }
    out.extend(kept.join(&b'/'));
    if out.is_empty() {
        out.push(b'.');
    }
    out
}
