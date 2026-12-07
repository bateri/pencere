//! `fs`: the files and directories of the machine, and the watch on them.

use std::fs;
use std::io;
use std::rc::Rc;
use std::time::{SystemTime, UNIX_EPOCH};

use mlua::{Function, Lua, Table, UserData, UserDataMethods, Value};

use super::fail;
use crate::runtime::core::Core;
use crate::runtime::world::World;

fn kind_of(meta: &fs::Metadata) -> &'static str {
    if meta.is_dir() {
        "dir"
    } else if meta.is_file() {
        "file"
    } else {
        "other"
    }
}

fn seconds_since_epoch(time: io::Result<SystemTime>) -> f64 {
    time.ok()
        .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
        .map_or(0.0, |since| since.as_secs_f64())
}

pub(super) fn natives(lua: &Lua, world: &Rc<World>) -> mlua::Result<Table> {
    let table = lua.create_table()?;
    let at = Rc::clone(world);
    table.set(
        "read",
        lua.create_function(move |lua, path: String| {
            let path = at.path(&path);
            let bytes = fs::read(&path).map_err(|why| fail("fs.read", &path, &why))?;
            lua.create_string(bytes)
        })?,
    )?;
    let at = Rc::clone(world);
    table.set(
        "write",
        lua.create_function(move |_, (path, data): (String, mlua::String)| {
            let path = at.path(&path);
            fs::write(&path, data.as_bytes()).map_err(|why| fail("fs.write", &path, &why))
        })?,
    )?;
    let at = Rc::clone(world);
    table.set(
        "append",
        lua.create_function(move |_, (path, data): (String, mlua::String)| {
            use std::io::Write as _;
            let path = at.path(&path);
            fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(&path)
                .and_then(|mut file| file.write_all(&data.as_bytes()))
                .map_err(|why| fail("fs.append", &path, &why))
        })?,
    )?;
    // fs.create(path): a new empty file, and an error if anything is at the path already (a file, a
    // directory, a link, even one that points at nothing). The path is made with `O_EXCL`, which
    // does not follow a link: an existing file is not truncated and a link's target is not made.
    let at = Rc::clone(world);
    table.set(
        "create",
        lua.create_function(move |_, path: String| {
            let path = at.path(&path);
            fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&path)
                .map(drop)
                .map_err(|why| fail("fs.create", &path, &why))
        })?,
    )?;
    // fs.rename(from, to): moves a file or a directory; a file at `to` is replaced.
    let at = Rc::clone(world);
    table.set(
        "rename",
        lua.create_function(move |_, (from, to): (String, String)| {
            let (from, to) = (at.path(&from), at.path(&to));
            fs::rename(&from, &to).map_err(|why| fail("fs.rename", &from, &why))
        })?,
    )?;
    // fs.writable(path): whether this process may write to the file, as the system answers it
    // (the file's mode is not all that decides it).
    let at = Rc::clone(world);
    table.set(
        "writable",
        lua.create_function(move |_, path: String| {
            use std::os::unix::ffi::OsStringExt as _;
            let Ok(path) = std::ffi::CString::new(at.path(&path).into_os_string().into_vec())
            else {
                return Ok(false);
            };
            // SAFETY: asks the system about a path of ours.
            Ok(unsafe { libc::access(path.as_ptr(), libc::W_OK) } == 0)
        })?,
    )?;
    let at = Rc::clone(world);
    table.set(
        "list",
        lua.create_function(move |lua, path: String| {
            let path = at.path(&path);
            let mut entries = Vec::new();
            for entry in fs::read_dir(&path).map_err(|why| fail("fs.list", &path, &why))? {
                let entry = entry.map_err(|why| fail("fs.list", &path, &why))?;
                let Ok(name) = entry.file_name().into_string() else {
                    continue;
                };
                let link = entry.file_type().is_ok_and(|kind| kind.is_symlink());
                let meta = fs::metadata(entry.path()).or_else(|_| entry.metadata());
                entries.push((name, link, meta.ok()));
            }
            entries.sort_by(|a, b| a.0.cmp(&b.0));
            let list = lua.create_table()?;
            for (index, (name, link, meta)) in entries.into_iter().enumerate() {
                let item = lua.create_table()?;
                item.set("name", name)?;
                // What a link points at, when it points at something (a link to nothing is
                // `other`); `link` says it is one.
                item.set("kind", meta.as_ref().map_or("other", kind_of))?;
                item.set("size", meta.as_ref().map_or(0, fs::Metadata::len))?;
                item.set("link", link)?;
                list.raw_set(index + 1, item)?;
            }
            Ok(list)
        })?,
    )?;
    let at = Rc::clone(world);
    table.set(
        "stat",
        lua.create_function(move |lua, path: String| {
            let path = at.path(&path);
            match fs::metadata(&path) {
                Ok(meta) => {
                    let stat = lua.create_table()?;
                    stat.set("kind", kind_of(&meta))?;
                    stat.set("size", meta.len())?;
                    stat.set("modified", seconds_since_epoch(meta.modified()))?;
                    Ok(Value::Table(stat))
                }
                Err(why) if why.kind() == io::ErrorKind::NotFound => Ok(Value::Nil),
                Err(why) => Err(fail("fs.stat", &path, &why)),
            }
        })?,
    )?;
    let at = Rc::clone(world);
    table.set(
        "exists",
        lua.create_function(move |_, path: String| Ok(at.path(&path).exists()))?,
    )?;
    // fs.mkdir(path): the directory and the ones above it that are not there.
    let at = Rc::clone(world);
    table.set(
        "mkdir",
        lua.create_function(move |_, path: String| {
            let path = at.path(&path);
            fs::create_dir_all(&path).map_err(|why| fail("fs.mkdir", &path, &why))
        })?,
    )?;
    // fs.remove(path[, recursive]): a file, or a directory (with what is in it only if told).
    let at = Rc::clone(world);
    table.set(
        "remove",
        lua.create_function(move |_, (path, recursive): (String, Option<bool>)| {
            let path = at.path(&path);
            let meta = fs::symlink_metadata(&path).map_err(|why| fail("fs.remove", &path, &why))?;
            let done = if meta.is_dir() {
                if recursive.unwrap_or(false) {
                    fs::remove_dir_all(&path)
                } else {
                    fs::remove_dir(&path)
                }
            } else {
                fs::remove_file(&path)
            };
            done.map_err(|why| fail("fs.remove", &path, &why))
        })?,
    )?;
    let at = Rc::clone(world);
    table.set(
        "cwd",
        lua.create_function(move |_, ()| {
            at.cwd()
                .map(|dir| dir.display().to_string())
                .map_err(|why| fail("fs.cwd", ".", &why))
        })?,
    )?;
    Ok(table)
}

/// `fs.watch`, a function of the table the prelude is given (the handle it returns is the watch's).
pub(super) fn watch(lua: &Lua, core: &Rc<Core>, native: &Table) -> mlua::Result<()> {
    let hold = Rc::clone(core);
    native.set(
        "watch",
        lua.create_function(
            move |_, (path, func, options): (String, Function, Option<Table>)| {
                let recursive = match &options {
                    Some(options) => options.get::<Option<bool>>("recursive")?.unwrap_or(true),
                    None => true,
                };
                let id = hold.id();
                let events = hold.events.clone();
                let watcher = crate::runtime::watch::start(
                    &hold.world.path(&path),
                    recursive,
                    move |changes| {
                        events.send(crate::runtime::events::Event::Watched { id, changes });
                    },
                )
                .map_err(|why| fail("fs.watch", &path, &why))?;
                hold.watches.borrow_mut().insert(id, (func, watcher));
                Ok(WatchHandle {
                    id,
                    core: hold.weak(),
                })
            },
        )?,
    )?;
    Ok(())
}

/// A directory the app watches.
struct WatchHandle {
    id: u64,
    core: std::rc::Weak<Core>,
}

impl UserData for WatchHandle {
    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        // watch:stop(): whether it was still watching.
        methods.add_method("stop", |_, this, ()| {
            let removed = this
                .core
                .upgrade()
                .and_then(|core| core.watches.borrow_mut().remove(&this.id));
            let was = removed.is_some();
            // Dropped (and its thread waited for) with no borrow of the loop's state held.
            drop(removed);
            Ok(was)
        });
    }
}
