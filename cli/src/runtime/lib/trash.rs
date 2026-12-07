//! `fs.trash` and `fs.untrash`: a file is moved to the trash of the volume it is on, and moved back.
//!
//! On Linux that is the freedesktop trash: `files/` and `info/` of `$XDG_DATA_HOME/Trash` where the file is
//! on the volume of the home directory, else of `.Trash-<uid>` at the top of its own volume. On a Mac it
//! is `~/.Trash`, else `.Trashes/<uid>` at the top of its own volume. The trash is not asked what is in it
//! and nothing is shown in the window of the system; the file is only moved where the person finds it.

use std::ffi::OsString;
use std::fs;
use std::io;
use std::os::unix::ffi::{OsStrExt as _, OsStringExt as _};
use std::os::unix::fs::{DirBuilderExt as _, MetadataExt as _};
use std::path::{Path, PathBuf};
use std::rc::Rc;

use mlua::{Function, Lua, MultiValue, Table, Value};

use super::fs::{path_of, rename_without_replacing};
use crate::runtime::core::Core;
use crate::runtime::failure::{Failure, machine_failure};
use crate::runtime::work::{self, Reply};

type Job = Result<Reply, Failure>;

/// Where the trash of the person is kept, from the environment the app has.
#[derive(Clone)]
struct Home {
    home: Option<PathBuf>,
    #[cfg_attr(not(target_os = "linux"), allow(dead_code))]
    data: Option<PathBuf>,
}

/// The absolute path of what is to be trashed: the folder it is in is resolved, and it is not.
fn absolute(path: &Path) -> io::Result<PathBuf> {
    let name = path
        .file_name()
        .ok_or_else(|| io::Error::from(io::ErrorKind::InvalidInput))?;
    let parent = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty());
    Ok(fs::canonicalize(parent.unwrap_or_else(|| Path::new(".")))?.join(name))
}

/// The top of the volume a path is on: the highest folder that is on the same device.
fn volume_top(path: &Path, device: u64) -> PathBuf {
    let mut top = path.parent().unwrap_or(path).to_path_buf();
    while let Some(above) = top.parent() {
        match fs::metadata(above) {
            Ok(meta) if meta.dev() == device => top = above.to_path_buf(),
            _ => break,
        }
    }
    top
}

fn make_private_dirs(path: &Path) -> io::Result<()> {
    fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(path)
}

/// `name` for the `n`th try: `name`, `name 2`, `name 3`; before the extension, as a file manager does.
fn numbered(name: &std::ffi::OsStr, n: u32) -> OsString {
    if n <= 1 {
        return name.to_os_string();
    }
    let bytes = name.as_bytes();
    let dot = bytes
        .iter()
        .rposition(|byte| *byte == b'.')
        .filter(|at| *at > 0);
    let mut made = Vec::new();
    match dot {
        Some(at) => {
            made.extend_from_slice(bytes.get(..at).unwrap_or_default());
            made.extend_from_slice(format!(" {n}").as_bytes());
            made.extend_from_slice(bytes.get(at..).unwrap_or_default());
        }
        None => {
            made.extend_from_slice(bytes);
            made.extend_from_slice(format!(" {n}").as_bytes());
        }
    }
    OsString::from_vec(made)
}

#[cfg(target_os = "linux")]
fn percent(path: &Path) -> String {
    let mut text = String::new();
    for byte in path.as_os_str().as_bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' | b'/' => {
                text.push(char::from(*byte));
            }
            other => text.push_str(&format!("%{other:02X}")),
        }
    }
    text
}

/// The local time as the trash writes it: `2026-12-07T13:05:00`.
#[cfg(target_os = "linux")]
fn deletion_date() -> String {
    // SAFETY: `time` and `localtime_r` fill what is ours.
    unsafe {
        let now = libc::time(std::ptr::null_mut());
        let mut parts: libc::tm = std::mem::zeroed();
        libc::localtime_r(&now, &mut parts);
        format!(
            "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}",
            parts.tm_year + 1900,
            parts.tm_mon + 1,
            parts.tm_mday,
            parts.tm_hour,
            parts.tm_min,
            parts.tm_sec
        )
    }
}

fn entry(path: PathBuf, from: PathBuf) -> Job {
    Ok(Box::new(move |lua| {
        let table = lua.create_table()?;
        table.set("path", lua.create_string(path.as_os_str().as_bytes())?)?;
        table.set("from", lua.create_string(from.as_os_str().as_bytes())?)?;
        Ok(MultiValue::from_iter([Value::Table(table)]))
    }))
}

#[cfg(target_os = "linux")]
fn trash_item(from: &Path, where_is: &Home) -> Result<(PathBuf, PathBuf), Failure> {
    use std::io::Write as _;
    let what = "fs.trash";
    let fail = |why: io::Error| machine_failure(what, from, &why);
    let from = absolute(from).map_err(fail)?;
    let meta = fs::symlink_metadata(&from).map_err(fail)?;
    // SAFETY: asks for the number of the user, nothing else.
    let uid = unsafe { libc::getuid() };
    let home = where_is.home.clone().ok_or_else(|| {
        Failure::new(
            "unsupported",
            format!("{what}: the app has no home directory"),
        )
    })?;
    let data = where_is
        .data
        .clone()
        .filter(|data| data.is_absolute())
        .unwrap_or_else(|| home.join(".local/share"));
    let own = data.join("Trash");
    make_private_dirs(&own.join("files")).map_err(fail)?;
    make_private_dirs(&own.join("info")).map_err(fail)?;
    let (trash, base) = if fs::metadata(&own).is_ok_and(|trash| trash.dev() == meta.dev()) {
        (own, None)
    } else {
        // Another volume: a trash of its own at the top of it, where a rename does not leave the volume.
        let top = volume_top(&from, meta.dev());
        let trash = top.join(format!(".Trash-{uid}"));
        make_private_dirs(&trash.join("files")).map_err(fail)?;
        make_private_dirs(&trash.join("info")).map_err(fail)?;
        (trash, Some(top))
    };
    let name = from.file_name().unwrap_or_default().to_os_string();
    for n in 1..10_000 {
        let candidate = numbered(&name, n);
        let info = trash.join("info").join({
            let mut named = candidate.clone();
            named.push(".trashinfo");
            named
        });
        let target = trash.join("files").join(&candidate);
        if fs::symlink_metadata(&target).is_ok() {
            continue;
        }
        // The name is taken by making its info file, which only one can.
        let mut note = match fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&info)
        {
            Ok(note) => note,
            Err(why) if why.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(why) => return Err(fail(why)),
        };
        let written = match &base {
            Some(top) => from.strip_prefix(top).unwrap_or(&from).to_path_buf(),
            None => from.clone(),
        };
        let text = format!(
            "[Trash Info]\nPath={}\nDeletionDate={}\n",
            percent(&written),
            deletion_date()
        );
        if let Err(why) = note.write_all(text.as_bytes()) {
            let _ = fs::remove_file(&info);
            return Err(fail(why));
        }
        return match rename_without_replacing(&from, &target) {
            Ok(()) => Ok((target, from)),
            Err(why) if why.kind() == io::ErrorKind::AlreadyExists => {
                let _ = fs::remove_file(&info);
                continue;
            }
            Err(why) => {
                let _ = fs::remove_file(&info);
                Err(fail(why))
            }
        };
    }
    Err(Failure::new(
        "exists",
        format!("{what}: no free name in the trash"),
    ))
}

#[cfg(target_os = "macos")]
fn trash_item(from: &Path, where_is: &Home) -> Result<(PathBuf, PathBuf), Failure> {
    let what = "fs.trash";
    let fail = |why: io::Error| machine_failure(what, from, &why);
    let from = absolute(from).map_err(fail)?;
    let meta = fs::symlink_metadata(&from).map_err(fail)?;
    // SAFETY: asks for the number of the user, nothing else.
    let uid = unsafe { libc::getuid() };
    let home = where_is.home.clone().ok_or_else(|| {
        Failure::new(
            "unsupported",
            format!("{what}: the app has no home directory"),
        )
    })?;
    let own = home.join(".Trash");
    let trash = if fs::metadata(&home).is_ok_and(|home| home.dev() == meta.dev()) {
        make_private_dirs(&own).map_err(fail)?;
        own
    } else {
        // Another volume: the one the system keeps at the top of it.
        let top = volume_top(&from, meta.dev());
        let trashes = top.join(".Trashes");
        if !trashes.exists() {
            fs::DirBuilder::new()
                .mode(0o1333)
                .create(&trashes)
                .map_err(fail)?;
        }
        let trash = trashes.join(uid.to_string());
        make_private_dirs(&trash).map_err(fail)?;
        trash
    };
    let name = from.file_name().unwrap_or_default().to_os_string();
    for n in 1..10_000 {
        let target = trash.join(numbered(&name, n));
        match rename_without_replacing(&from, &target) {
            Ok(()) => return Ok((target, from)),
            Err(why) if why.kind() == io::ErrorKind::AlreadyExists => {}
            Err(why) => return Err(fail(why)),
        }
    }
    Err(Failure::new(
        "exists",
        format!("{what}: no free name in the trash"),
    ))
}

#[cfg(not(any(target_os = "linux", target_os = "macos")))]
fn trash_item(_: &Path, _: &Home) -> Result<(PathBuf, PathBuf), Failure> {
    Err(Failure::new(
        "unsupported",
        "fs.trash: this system has no trash the library knows",
    ))
}

fn untrash_item(path: &Path, from: &Path) -> Job {
    let what = "fs.untrash";
    // The folder it goes back to may be gone: it is not made again.
    rename_without_replacing(path, from).map_err(|why| {
        let words = machine_failure(what, from, &why);
        if why.kind() == io::ErrorKind::NotFound && fs::symlink_metadata(path).is_ok() {
            // The trash has it; it is the place it goes back to that is not there.
            return Failure::new(
                "not-found",
                format!("{what}: {}: the folder it was in is gone", from.display()),
            )
            .path(from);
        }
        words
    })?;
    // The note the freedesktop trash keeps of it goes with it.
    if let (Some(files), Some(name)) = (path.parent(), path.file_name())
        && files.file_name().is_some_and(|dir| dir == "files")
        && let Some(trash) = files.parent()
    {
        let mut note = name.to_os_string();
        note.push(".trashinfo");
        let _ = fs::remove_file(trash.join("info").join(note));
    }
    Ok(Box::new(|_| Ok(MultiValue::new())))
}

pub(super) fn natives(lua: &Lua, core: &Rc<Core>, table: &Table) -> mlua::Result<()> {
    let at = Rc::clone(core);
    table.set(
        "trash",
        lua.create_function(move |_, (done, path): (Function, mlua::String)| {
            let path = path_of(&at, &path);
            let where_is = Home {
                home: at.world.var("HOME").map(|home| at.world.path(&home)),
                data: at
                    .world
                    .var("XDG_DATA_HOME")
                    .filter(|data| !data.is_empty())
                    .map(|data| at.world.path(&data)),
            };
            Ok(work::start(&at, done, None, move |_| {
                let (path, from) = trash_item(&path, &where_is)?;
                entry(path, from)
            }))
        })?,
    )?;
    let at = Rc::clone(core);
    table.set(
        "untrash",
        lua.create_function(move |_, (done, item): (Function, Table)| {
            let place = |key: &str| -> mlua::Result<PathBuf> {
                match item.get::<Option<mlua::String>>(key)? {
                    Some(text) => Ok(path_of(&at, &text)),
                    None => Err(crate::runtime::fault(format!(
                        "fs.untrash: the entry has no `{key}`"
                    ))),
                }
            };
            let (path, from) = (place("path")?, place("from")?);
            Ok(work::start(&at, done, None, move |_| {
                untrash_item(&path, &from)
            }))
        })?,
    )?;
    Ok(())
}
