//! `fs`: the files and directories of the machine, and the watch on them.
//!
//! Every function that reads or changes the disk waits: it runs on a thread of its own (`work`), so a
//! disk that does not answer holds the one task that asked and not the app, and the task can be timed
//! out and cancelled. A system call that never returns cannot be ended, only left: the wait is given
//! up at once and the thread is abandoned.

use std::collections::HashMap;
use std::ffi::{CStr, CString, OsString};
use std::fs;
use std::io::{self, Read as _, Seek as _, SeekFrom, Write as _};
use std::os::unix::ffi::{OsStrExt as _, OsStringExt as _};
use std::os::unix::fs::{
    DirBuilderExt as _, MetadataExt as _, OpenOptionsExt as _, PermissionsExt as _,
};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::UNIX_EPOCH;

use mlua::{Function, Lua, MultiValue, Table, UserData, UserDataMethods, Value};

use crate::runtime::core::Core;
use crate::runtime::failure::{Failure, code_of, machine_failure};
use crate::runtime::work::{self, Cancel, Reply};

/// The longest a piece is that is written or read before the job looks at whether it is wanted.
pub(super) const PIECE: usize = 1 << 20;

/// The part of a name a file written in pieces has until it is complete.
const PART: &str = ".pencere-part";

type Job = Result<Reply, Failure>;

/// What a function that is not given a thing to say gives back.
fn nothing() -> Job {
    Ok(Box::new(|_| Ok(MultiValue::new())))
}

fn one(make: impl FnOnce(&Lua) -> mlua::Result<Value> + Send + 'static) -> Job {
    Ok(Box::new(move |lua| Ok(MultiValue::from_iter([make(lua)?]))))
}

fn bytes_reply(bytes: Vec<u8>) -> Job {
    one(move |lua| Ok(Value::String(lua.create_string(&bytes)?)))
}

fn fail(what: &str, path: &Path, why: &io::Error) -> Failure {
    machine_failure(what, path, why)
}

/// Raises where the job was given up on: by the task (`cancelled`) or by a `progress` (`stopped`).
pub(super) fn wanted(cancel: &Cancel, what: &str) -> Result<(), Failure> {
    match cancel.why() {
        Some(code) => Err(Failure::new(code, format!("{what}: {code}"))),
        None => Ok(()),
    }
}

pub(super) fn path_of(core: &Core, value: &mlua::String) -> PathBuf {
    core.world.path(&*value.as_bytes())
}

pub(super) fn flag(options: &Option<Table>, key: &str, default: bool) -> mlua::Result<bool> {
    match options {
        Some(options) => Ok(options.get::<Option<bool>>(key)?.unwrap_or(default)),
        None => Ok(default),
    }
}

fn number<T: mlua::FromLua>(options: &Option<Table>, key: &str) -> mlua::Result<Option<T>> {
    match options {
        Some(options) => options.get::<Option<T>>(key),
        None => Ok(None),
    }
}

/// A file mode: the permission bits, which a caller gives as a number.
fn mode_of(options: &Option<Table>) -> mlua::Result<Option<u32>> {
    let Some(mode) = number::<f64>(options, "mode")? else {
        return Ok(None);
    };
    mode_from(mode)
}

fn mode_from(mode: f64) -> mlua::Result<Option<u32>> {
    if mode.fract() != 0.0 || !(0.0..=4095.0).contains(&mode) {
        return Err(crate::runtime::fault(
            "a mode is the number of the permission bits, from 0 to 0o7777 (tonumber(\"644\", 8))",
        ));
    }
    Ok(Some(mode as u32))
}

pub(super) fn checked(what: &str, options: &Option<Table>) -> mlua::Result<()> {
    match options {
        Some(options) => crate::runtime::options::check(what, options),
        None => Ok(()),
    }
}

// ---- what a stat says ----------------------------------------------------------------------------

pub(super) fn kind_of(kind: fs::FileType) -> &'static str {
    if kind.is_symlink() {
        "link"
    } else if kind.is_dir() {
        "dir"
    } else if kind.is_file() {
        "file"
    } else {
        "other"
    }
}

fn seconds(secs: i64, nanos: i64) -> f64 {
    secs as f64 + nanos as f64 / 1e9
}

/// The names the system has for users and groups, asked once for each.
#[derive(Default)]
pub(super) struct Names {
    users: HashMap<u32, Option<Vec<u8>>>,
    groups: HashMap<u32, Option<Vec<u8>>>,
}

impl Names {
    fn user(&mut self, uid: u32) -> Option<Vec<u8>> {
        self.users
            .entry(uid)
            .or_insert_with(|| user_name(uid))
            .clone()
    }

    fn group(&mut self, gid: u32) -> Option<Vec<u8>> {
        self.groups
            .entry(gid)
            .or_insert_with(|| group_name(gid))
            .clone()
    }
}

fn user_name(uid: u32) -> Option<Vec<u8>> {
    let mut buffer = vec![0u8; 1024];
    loop {
        // SAFETY: a zeroed `passwd` is a valid thing to hand `getpwuid_r` to fill.
        let mut entry: libc::passwd = unsafe { std::mem::zeroed() };
        let mut found: *mut libc::passwd = std::ptr::null_mut();
        // SAFETY: the buffer and the entry are ours and live for the call.
        let code = unsafe {
            libc::getpwuid_r(
                uid,
                &raw mut entry,
                buffer.as_mut_ptr().cast(),
                buffer.len(),
                &raw mut found,
            )
        };
        if code == libc::ERANGE && buffer.len() < (1 << 20) {
            buffer.resize(buffer.len() * 2, 0);
            continue;
        }
        if code != 0 || found.is_null() {
            return None;
        }
        // SAFETY: on success `pw_name` points at a text in the buffer.
        return Some(unsafe { CStr::from_ptr(entry.pw_name) }.to_bytes().to_vec());
    }
}

fn group_name(gid: u32) -> Option<Vec<u8>> {
    let mut buffer = vec![0u8; 1024];
    loop {
        // SAFETY: a zeroed `group` is a valid thing to hand `getgrgid_r` to fill.
        let mut entry: libc::group = unsafe { std::mem::zeroed() };
        let mut found: *mut libc::group = std::ptr::null_mut();
        // SAFETY: the buffer and the entry are ours and live for the call.
        let code = unsafe {
            libc::getgrgid_r(
                gid,
                &raw mut entry,
                buffer.as_mut_ptr().cast(),
                buffer.len(),
                &raw mut found,
            )
        };
        if code == libc::ERANGE && buffer.len() < (1 << 20) {
            buffer.resize(buffer.len() * 2, 0);
            continue;
        }
        if code != 0 || found.is_null() {
            return None;
        }
        // SAFETY: on success `gr_name` points at a text in the buffer.
        return Some(unsafe { CStr::from_ptr(entry.gr_name) }.to_bytes().to_vec());
    }
}

/// What the system says of a file, made where the file is read and given to the app as a table.
pub(super) struct Stat {
    kind: &'static str,
    size: u64,
    allocated: u64,
    modified: f64,
    created: Option<f64>,
    accessed: f64,
    mode: u32,
    uid: u32,
    gid: u32,
    owner: Option<Vec<u8>>,
    group: Option<Vec<u8>>,
    links: u64,
    inode: u64,
    device: u64,
    pub(super) hidden: bool,
}

impl Stat {
    pub(super) fn of(meta: &fs::Metadata, names: &mut Names) -> Self {
        let created = meta.created().ok().and_then(|time| {
            time.duration_since(UNIX_EPOCH)
                .ok()
                .map(|since| since.as_secs_f64())
        });
        Self {
            kind: kind_of(meta.file_type()),
            size: meta.size(),
            allocated: meta.blocks() * 512,
            modified: seconds(meta.mtime(), meta.mtime_nsec()),
            created,
            accessed: seconds(meta.atime(), meta.atime_nsec()),
            mode: meta.mode() & 0o7777,
            uid: meta.uid(),
            gid: meta.gid(),
            owner: names.user(meta.uid()),
            group: names.group(meta.gid()),
            links: meta.nlink(),
            inode: meta.ino(),
            device: meta.dev(),
            hidden: is_hidden(meta),
        }
    }

    pub(super) fn fill(&self, lua: &Lua, table: &Table) -> mlua::Result<()> {
        table.set("kind", self.kind)?;
        table.set("size", self.size)?;
        table.set("allocated", self.allocated)?;
        table.set("modified", self.modified)?;
        table.set("created", self.created)?;
        table.set("accessed", self.accessed)?;
        table.set("mode", self.mode)?;
        table.set("uid", self.uid)?;
        table.set("gid", self.gid)?;
        if let Some(owner) = &self.owner {
            table.set("owner", lua.create_string(owner)?)?;
        }
        if let Some(group) = &self.group {
            table.set("group", lua.create_string(group)?)?;
        }
        table.set("links", self.links)?;
        table.set("inode", self.inode)?;
        table.set("device", self.device)?;
        table.set("hidden", self.hidden)?;
        Ok(())
    }

    fn table(&self, lua: &Lua) -> mlua::Result<Table> {
        let table = lua.create_table()?;
        self.fill(lua, &table)?;
        Ok(table)
    }
}

/// The system's own flag for a file that is not to be shown (not a name that starts with a dot).
#[cfg(target_os = "macos")]
fn is_hidden(meta: &fs::Metadata) -> bool {
    use std::os::macos::fs::MetadataExt as _;
    meta.st_flags() & 0x8000 != 0
}

#[cfg(not(target_os = "macos"))]
fn is_hidden(_: &fs::Metadata) -> bool {
    false
}

// ---- the work, on the threads --------------------------------------------------------------------

/// Where a link ends up: the path itself where it is not one, and a loop of them is an error.
fn resolve(path: &Path) -> io::Result<PathBuf> {
    let mut path = path.to_path_buf();
    for _ in 0..40 {
        match fs::symlink_metadata(&path) {
            Ok(meta) if meta.file_type().is_symlink() => {
                let target = fs::read_link(&path)?;
                path = if target.is_absolute() {
                    target
                } else {
                    path.parent()
                        .map_or_else(|| target.clone(), |parent| parent.join(&target))
                };
            }
            _ => return Ok(path),
        }
    }
    Err(io::Error::from_raw_os_error(libc::ELOOP))
}

/// A name beside `target` that a file is written under until it is complete.
pub(super) fn part_beside(target: &Path) -> PathBuf {
    static NUMBER: AtomicU64 = AtomicU64::new(0);
    let mut name = OsString::from(".");
    name.push(target.file_name().unwrap_or_default());
    name.push(format!(
        ".{}-{}{PART}",
        std::process::id(),
        NUMBER.fetch_add(1, Ordering::SeqCst)
    ));
    target.with_file_name(name)
}

/// A file that is written under a name of its own, deleted if it is not kept.
pub(super) struct Part {
    pub(super) path: PathBuf,
    pub(super) kept: bool,
}

impl Drop for Part {
    fn drop(&mut self) {
        if !self.kept {
            let _ = fs::remove_file(&self.path);
        }
    }
}

struct Write {
    path: PathBuf,
    data: Vec<u8>,
    atomic: bool,
    follow: bool,
    mode: Option<u32>,
    sync: bool,
}

fn write_file(write: Write, cancel: &Cancel) -> Job {
    let Write {
        path,
        data,
        atomic,
        follow,
        mode,
        sync,
    } = write;
    let what = "fs.write";
    let target = if follow {
        resolve(&path).map_err(|why| fail(what, &path, &why))?
    } else {
        path.clone()
    };
    if !atomic {
        // In place: the file keeps its inode, its owner and its other names. One write that has
        // begun is finished.
        let mut open = fs::OpenOptions::new();
        open.write(true).create(true).truncate(true);
        if let Some(mode) = mode {
            open.mode(mode);
        }
        if !follow {
            open.custom_flags(libc::O_NOFOLLOW);
        }
        let mut file = open
            .open(&target)
            .map_err(|why| fail(what, &target, &why))?;
        file.write_all(&data)
            .map_err(|why| fail(what, &target, &why))?;
        if sync {
            file.sync_all().map_err(|why| fail(what, &target, &why))?;
        }
        return nothing();
    }
    // Atomic: a part beside the place, made with the mode it will have, renamed at the end. What is
    // replaced keeps its mode unless `mode` says.
    let mode = mode.or_else(|| fs::metadata(&target).ok().map(|meta| meta.mode() & 0o7777));
    let part = part_beside(&target);
    let mut open = fs::OpenOptions::new();
    open.write(true)
        .create_new(true)
        .mode(mode.unwrap_or(0o666));
    let mut file = open.open(&part).map_err(|why| fail(what, &target, &why))?;
    let part = Part {
        path: part,
        kept: false,
    };
    if let Some(mode) = mode {
        file.set_permissions(fs::Permissions::from_mode(mode))
            .map_err(|why| fail(what, &target, &why))?;
    }
    for piece in data.chunks(PIECE) {
        wanted(cancel, what)?;
        file.write_all(piece)
            .map_err(|why| fail(what, &target, &why))?;
    }
    if sync {
        file.sync_all().map_err(|why| fail(what, &target, &why))?;
    }
    // Wanted until the name is given: after it, the file is the new one.
    wanted(cancel, what)?;
    fs::rename(&part.path, &target).map_err(|why| fail(what, &target, &why))?;
    let mut part = part;
    part.kept = true;
    nothing()
}

struct Listing {
    stat: bool,
    follow: bool,
    hidden: bool,
}

/// One entry of a directory, as the thread read it.
struct Entry {
    name: Vec<u8>,
    kind: &'static str,
    stat: Option<Stat>,
    target: Option<Vec<u8>>,
    kind_at: Option<&'static str>,
}

fn list_dir(path: &Path, how: &Listing, cancel: &Cancel) -> Job {
    let what = "fs.list";
    let mut names = Names::default();
    let mut entries = Vec::new();
    for entry in fs::read_dir(path).map_err(|why| fail(what, path, &why))? {
        wanted(cancel, what)?;
        let entry = entry.map_err(|why| fail(what, path, &why))?;
        let name = entry.file_name().as_bytes().to_vec();
        let at = entry.path();
        let file_type = entry.file_type().ok();
        let link = file_type.is_some_and(|kind| kind.is_symlink());
        let (target, kind_at) = if link {
            (
                fs::read_link(&at)
                    .ok()
                    .map(|target| target.as_os_str().as_bytes().to_vec()),
                fs::metadata(&at).ok().map(|meta| kind_of(meta.file_type())),
            )
        } else {
            (None, None)
        };
        let stat = if how.stat {
            let meta = if link && how.follow {
                fs::metadata(&at).or_else(|_| entry.metadata())
            } else {
                entry.metadata()
            };
            meta.ok().map(|meta| Stat::of(&meta, &mut names))
        } else {
            None
        };
        if !how.hidden && (name.first() == Some(&b'.') || stat.as_ref().is_some_and(|s| s.hidden)) {
            continue;
        }
        let kind = match (&stat, file_type) {
            (Some(stat), _) => stat.kind,
            (None, Some(kind)) if link && how.follow => kind_at.unwrap_or_else(|| kind_of(kind)),
            (None, Some(kind)) => kind_of(kind),
            (None, None) => "other",
        };
        entries.push(Entry {
            name,
            kind,
            stat,
            target,
            kind_at,
        });
    }
    entries.sort_by(|a, b| a.name.cmp(&b.name));
    one(move |lua| {
        let list = lua.create_table()?;
        for (index, entry) in entries.into_iter().enumerate() {
            let item = lua.create_table()?;
            if let Some(stat) = &entry.stat {
                stat.fill(lua, &item)?;
            }
            item.set("name", lua.create_string(&entry.name)?)?;
            item.set("kind", entry.kind)?;
            if let Some(target) = &entry.target {
                item.set("target", lua.create_string(target)?)?;
            }
            item.set("kind_at", entry.kind_at)?;
            list.raw_set(index + 1, item)?;
        }
        Ok(Value::Table(list))
    })
}

/// What was removed so far: told as `{ files =, path = }`.
fn remove_tree(path: &Path, cancel: &Cancel, removed: &mut u64) -> Result<(), Failure> {
    let what = "fs.remove";
    for entry in fs::read_dir(path).map_err(|why| fail(what, path, &why))? {
        wanted(cancel, what)?;
        let entry = entry.map_err(|why| fail(what, path, &why))?;
        let at = entry.path();
        let is_dir = entry.file_type().is_ok_and(|kind| kind.is_dir());
        if is_dir {
            remove_tree(&at, cancel, removed)?;
        } else {
            fs::remove_file(&at).map_err(|why| fail(what, &at, &why))?;
            *removed += 1;
            tell_removed(cancel, *removed, &at);
        }
    }
    fs::remove_dir(path).map_err(|why| fail(what, path, &why))?;
    *removed += 1;
    tell_removed(cancel, *removed, path);
    Ok(())
}

fn tell_removed(cancel: &Cancel, files: u64, path: &Path) {
    let path = path.as_os_str().as_bytes().to_vec();
    cancel.report(Box::new(move |lua| {
        let table = lua.create_table()?;
        table.set("files", files)?;
        table.set("done", files)?;
        table.set("path", lua.create_string(&path)?)?;
        Ok(Value::Table(table))
    }));
}

/// Gives `from` the name `to` and fails with `exists` if the name is taken: the look and the act are one
/// step, where the system has a call for it.
pub(super) fn rename_without_replacing(from: &Path, to: &Path) -> io::Result<()> {
    let (Ok(c_from), Ok(c_to)) = (
        CString::new(from.as_os_str().as_bytes()),
        CString::new(to.as_os_str().as_bytes()),
    ) else {
        return Err(io::Error::from(io::ErrorKind::InvalidInput));
    };
    #[cfg(target_os = "linux")]
    // SAFETY: two paths of ours, NUL-terminated, for the call.
    let done = unsafe {
        libc::syscall(
            libc::SYS_renameat2,
            libc::AT_FDCWD,
            c_from.as_ptr(),
            libc::AT_FDCWD,
            c_to.as_ptr(),
            1 as libc::c_uint,
        )
    };
    #[cfg(target_os = "macos")]
    // SAFETY: two paths of ours, NUL-terminated, for the call.
    let done = unsafe { libc::renamex_np(c_from.as_ptr(), c_to.as_ptr(), libc::RENAME_EXCL) };
    if done == 0 {
        return Ok(());
    }
    let why = io::Error::last_os_error();
    // A file system that has no such call: look, then act.
    if matches!(
        why.raw_os_error(),
        Some(libc::EINVAL | libc::ENOSYS | libc::ENOTSUP)
    ) {
        if fs::symlink_metadata(to).is_ok() {
            return Err(io::Error::from(io::ErrorKind::AlreadyExists));
        }
        return fs::rename(from, to);
    }
    Err(why)
}

/// A link or a file made under a name of its own and given `path`'s, so that what is there is replaced
/// in one step.
pub(super) fn make_replacing(
    path: &Path,
    make: impl Fn(&Path) -> io::Result<()>,
    replace: bool,
) -> io::Result<()> {
    if !replace {
        return make(path);
    }
    let part = part_beside(path);
    make(&part)?;
    let part = Part {
        path: part,
        kept: false,
    };
    fs::rename(&part.path, path)?;
    let mut part = part;
    part.kept = true;
    Ok(())
}

fn temp_root(core: &Core) -> PathBuf {
    core.world
        .var("TMPDIR")
        .map_or_else(std::env::temp_dir, |dir| core.world.path(&dir))
}

fn temp_template(core: &Core, prefix: Option<mlua::String>) -> mlua::Result<CString> {
    let prefix = prefix.map_or_else(|| b"pencere-".to_vec(), |text| text.as_bytes().to_vec());
    if prefix.contains(&b'/') || prefix.contains(&0) {
        return Err(crate::runtime::fault(
            "the prefix of a temporary name is a name, with no slash in it",
        ));
    }
    let mut template = temp_root(core).as_os_str().as_bytes().to_vec();
    template.push(b'/');
    template.extend(prefix);
    template.extend(b"XXXXXX");
    CString::new(template).map_err(|_| crate::runtime::fault("a name has no NUL in it"))
}

fn timespec(seconds: Option<f64>) -> libc::timespec {
    match seconds {
        Some(seconds) => libc::timespec {
            tv_sec: seconds.floor() as libc::time_t,
            tv_nsec: ((seconds - seconds.floor()) * 1e9) as _,
        },
        None => libc::timespec {
            tv_sec: 0,
            tv_nsec: libc::UTIME_NOW,
        },
    }
}

// ---- the functions -------------------------------------------------------------------------------

/// Registers `name` as a function of the table that is given a function to call when it is over, then
/// what the caller gave; it gives the number of the job.
macro_rules! waiting {
    ($lua:expr, $table:expr, $core:expr, $name:literal, |$core_var:ident, $done:ident, $($arg:ident: $ty:ty),*| $body:expr) => {{
        let $core_var = Rc::clone($core);
        $table.set(
            $name,
            $lua.create_function(move |_, ($done, $($arg),*): (Function, $($ty),*)| {
                let $done = $done;
                $body
            })?,
        )?;
    }};
}

pub(super) fn natives(lua: &Lua, core: &Rc<Core>) -> mlua::Result<Table> {
    let table = lua.create_table()?;

    waiting!(
        lua,
        table,
        core,
        "read",
        |core, done, path: mlua::String, options: Option<Table>| {
            checked("fs.read", &options)?;
            let path = path_of(&core, &path);
            let offset = number::<u64>(&options, "offset")?.unwrap_or(0);
            let length = number::<u64>(&options, "length")?;
            Ok(work::start(&core, done, None, move |cancel| {
                let what = "fs.read";
                let mut file = fs::File::open(&path).map_err(|why| fail(what, &path, &why))?;
                if offset > 0 {
                    file.seek(SeekFrom::Start(offset))
                        .map_err(|why| fail(what, &path, &why))?;
                }
                let mut bytes = Vec::new();
                let mut chunk = vec![0u8; PIECE];
                let mut left = length.unwrap_or(u64::MAX);
                while left > 0 {
                    wanted(cancel, what)?;
                    let most = usize::try_from(left).map_or(PIECE, |left| left.min(PIECE));
                    let got = match file.read(chunk.get_mut(..most).unwrap_or_default()) {
                        Ok(0) => break,
                        Ok(got) => got,
                        Err(why) if why.kind() == io::ErrorKind::Interrupted => continue,
                        Err(why) => return Err(fail(what, &path, &why)),
                    };
                    bytes.extend_from_slice(chunk.get(..got).unwrap_or_default());
                    left -= got as u64;
                }
                bytes_reply(bytes)
            }))
        }
    );

    waiting!(
        lua,
        table,
        core,
        "write",
        |core, done, path: mlua::String, data: mlua::String, options: Option<Table>| {
            checked("fs.write", &options)?;
            let write = Write {
                path: path_of(&core, &path),
                data: data.as_bytes().to_vec(),
                atomic: flag(&options, "atomic", true)?,
                follow: flag(&options, "follow", true)?,
                mode: mode_of(&options)?,
                sync: flag(&options, "sync", false)?,
            };
            Ok(work::start(&core, done, None, move |cancel| {
                write_file(write, cancel)
            }))
        }
    );

    waiting!(
        lua,
        table,
        core,
        "append",
        |core, done, path: mlua::String, data: mlua::String| {
            let path = path_of(&core, &path);
            let data = data.as_bytes().to_vec();
            Ok(work::start(&core, done, None, move |_| {
                fs::OpenOptions::new()
                    .create(true)
                    .append(true)
                    .open(&path)
                    .and_then(|mut file| file.write_all(&data))
                    .map_err(|why| fail("fs.append", &path, &why))?;
                nothing()
            }))
        }
    );

    // fs.create(path[, { mode }]): a new empty file, and an error if anything is at the path already (a
    // file, a directory, a link, even one that points at nothing). `O_EXCL` does not follow a link.
    waiting!(
        lua,
        table,
        core,
        "create",
        |core, done, path: mlua::String, options: Option<Table>| {
            checked("fs.create", &options)?;
            let path = path_of(&core, &path);
            let mode = mode_of(&options)?;
            Ok(work::start(&core, done, None, move |_| {
                let mut open = fs::OpenOptions::new();
                open.write(true)
                    .create_new(true)
                    .mode(mode.unwrap_or(0o666));
                let file = open
                    .open(&path)
                    .map_err(|why| fail("fs.create", &path, &why))?;
                if let Some(mode) = mode {
                    file.set_permissions(fs::Permissions::from_mode(mode))
                        .map_err(|why| fail("fs.create", &path, &why))?;
                }
                nothing()
            }))
        }
    );

    waiting!(
        lua,
        table,
        core,
        "rename",
        |core, done, from: mlua::String, to: mlua::String, options: Option<Table>| {
            checked("fs.rename", &options)?;
            let (from, to) = (path_of(&core, &from), path_of(&core, &to));
            let replace = flag(&options, "replace", false)?;
            Ok(work::start(&core, done, None, move |_| {
                let done = if replace {
                    fs::rename(&from, &to)
                } else {
                    rename_without_replacing(&from, &to)
                };
                done.map_err(|why| {
                    let at = if why.kind() == io::ErrorKind::AlreadyExists {
                        &to
                    } else {
                        &from
                    };
                    Failure::new(
                        code_of(&why),
                        format!(
                            "fs.rename: {} -> {}: {}",
                            from.display(),
                            to.display(),
                            crate::runtime::why(&why)
                        ),
                    )
                    .path(at)
                    .errno(why.raw_os_error())
                })?;
                nothing()
            }))
        }
    );

    // fs.writable(path): whether this process may write to the file, as the system answers it (the
    // file's mode is not all that decides it).
    waiting!(
        lua,
        table,
        core,
        "writable",
        |core, done, path: mlua::String| {
            let path = path_of(&core, &path);
            Ok(work::start(&core, done, None, move |_| {
                let allowed = CString::new(path.as_os_str().as_bytes())
                    // SAFETY: asks the system about a path of ours.
                    .is_ok_and(|path| unsafe { libc::access(path.as_ptr(), libc::W_OK) } == 0);
                one(move |_| Ok(Value::Boolean(allowed)))
            }))
        }
    );

    waiting!(
        lua,
        table,
        core,
        "access",
        |core, done, path: mlua::String, how: Option<String>| {
            let path = path_of(&core, &path);
            let how = how.unwrap_or_default();
            let mut bits = libc::F_OK;
            for letter in how.chars() {
                bits |= match letter {
                    'r' => libc::R_OK,
                    'w' => libc::W_OK,
                    'x' => libc::X_OK,
                    _ => {
                        return Err(crate::runtime::fault(
                            "the second argument of access is a text of the letters r, w and x",
                        ));
                    }
                };
            }
            Ok(work::start(&core, done, None, move |_| {
                let allowed = CString::new(path.as_os_str().as_bytes())
                    // SAFETY: asks the system about a path of ours.
                    .is_ok_and(|path| unsafe { libc::access(path.as_ptr(), bits) } == 0);
                one(move |_| Ok(Value::Boolean(allowed)))
            }))
        }
    );

    waiting!(
        lua,
        table,
        core,
        "list",
        |core, done, path: mlua::String, options: Option<Table>| {
            checked("fs.list", &options)?;
            let path = path_of(&core, &path);
            let how = Listing {
                stat: flag(&options, "stat", true)?,
                follow: flag(&options, "follow", false)?,
                hidden: flag(&options, "hidden", true)?,
            };
            Ok(work::start(&core, done, None, move |cancel| {
                list_dir(&path, &how, cancel)
            }))
        }
    );

    for (name, follow) in [("stat", true), ("lstat", false)] {
        let at = Rc::clone(core);
        table.set(
            name,
            lua.create_function(move |_, (done, path): (Function, mlua::String)| {
                let path = path_of(&at, &path);
                Ok(work::start(&at, done, None, move |_| {
                    let what = if follow { "fs.stat" } else { "fs.lstat" };
                    let meta = if follow {
                        fs::metadata(&path)
                    } else {
                        fs::symlink_metadata(&path)
                    };
                    match meta {
                        Ok(meta) => {
                            let stat = Stat::of(&meta, &mut Names::default());
                            one(move |lua| Ok(Value::Table(stat.table(lua)?)))
                        }
                        Err(why) if why.kind() == io::ErrorKind::NotFound => {
                            one(|_| Ok(Value::Nil))
                        }
                        Err(why) => Err(fail(what, &path, &why)),
                    }
                }))
            })?,
        )?;
    }

    waiting!(
        lua,
        table,
        core,
        "exists",
        |core, done, path: mlua::String| {
            let path = path_of(&core, &path);
            Ok(work::start(&core, done, None, move |_| {
                let there = path.exists();
                one(move |_| Ok(Value::Boolean(there)))
            }))
        }
    );

    waiting!(
        lua,
        table,
        core,
        "same",
        |core, done, a: mlua::String, b: mlua::String| {
            let (a, b) = (path_of(&core, &a), path_of(&core, &b));
            Ok(work::start(&core, done, None, move |_| {
                let same = match (fs::metadata(&a), fs::metadata(&b)) {
                    (Ok(a), Ok(b)) => a.dev() == b.dev() && a.ino() == b.ino(),
                    _ => false,
                };
                one(move |_| Ok(Value::Boolean(same)))
            }))
        }
    );

    waiting!(
        lua,
        table,
        core,
        "mkdir",
        |core, done, path: mlua::String, options: Option<Table>| {
            checked("fs.mkdir", &options)?;
            let path = path_of(&core, &path);
            let mode = mode_of(&options)?;
            let parents = flag(&options, "parents", true)?;
            let exclusive = flag(&options, "exclusive", false)?;
            Ok(work::start(&core, done, None, move |_| {
                let what = "fs.mkdir";
                let existed = path.is_dir();
                let mut builder = fs::DirBuilder::new();
                if let Some(mode) = mode {
                    builder.mode(mode);
                }
                let made = if exclusive {
                    // The look and the act are one: the last name is made with no parents of its own.
                    let parent = path
                        .parent()
                        .filter(|parent| !parent.as_os_str().is_empty());
                    match (parents, parent) {
                        (true, Some(parent)) => builder
                            .recursive(true)
                            .create(parent)
                            .and_then(|()| builder.recursive(false).create(&path)),
                        _ => builder.recursive(false).create(&path),
                    }
                } else {
                    builder.recursive(parents).create(&path)
                };
                made.map_err(|why| fail(what, &path, &why))?;
                // What the umask took away from `mode` is given back to the directory this made.
                if let (Some(mode), false) = (mode, existed) {
                    fs::set_permissions(&path, fs::Permissions::from_mode(mode))
                        .map_err(|why| fail(what, &path, &why))?;
                }
                nothing()
            }))
        }
    );

    // fs.remove(path[, { recursive, progress }]): a file or a link (never what it points at), or a
    // directory, with what is in it only if told. What was removed before a cancel stays removed.
    waiting!(
        lua,
        table,
        core,
        "remove",
        |core, done, path: mlua::String, options: Option<Table>| {
            checked("fs.remove", &options)?;
            let path = path_of(&core, &path);
            let recursive = flag(&options, "recursive", false)?;
            let progress = number::<Function>(&options, "progress")?;
            Ok(work::start(&core, done, progress, move |cancel| {
                let what = "fs.remove";
                let meta = fs::symlink_metadata(&path).map_err(|why| fail(what, &path, &why))?;
                if meta.file_type().is_dir() {
                    if recursive {
                        remove_tree(&path, cancel, &mut 0)?;
                    } else {
                        fs::remove_dir(&path).map_err(|why| fail(what, &path, &why))?;
                    }
                } else {
                    fs::remove_file(&path).map_err(|why| fail(what, &path, &why))?;
                }
                nothing()
            }))
        }
    );

    waiting!(
        lua,
        table,
        core,
        "readlink",
        |core, done, path: mlua::String| {
            let path = path_of(&core, &path);
            Ok(work::start(&core, done, None, move |_| {
                let target =
                    fs::read_link(&path).map_err(|why| fail("fs.readlink", &path, &why))?;
                bytes_reply(target.as_os_str().as_bytes().to_vec())
            }))
        }
    );

    waiting!(
        lua,
        table,
        core,
        "symlink",
        |core, done, target: mlua::String, path: mlua::String, options: Option<Table>| {
            checked("fs.symlink", &options)?;
            let target = PathBuf::from(OsString::from_vec(target.as_bytes().to_vec()));
            let path = path_of(&core, &path);
            let replace = flag(&options, "replace", false)?;
            Ok(work::start(&core, done, None, move |_| {
                make_replacing(&path, |at| std::os::unix::fs::symlink(&target, at), replace)
                    .map_err(|why| fail("fs.symlink", &path, &why))?;
                nothing()
            }))
        }
    );

    waiting!(
        lua,
        table,
        core,
        "link",
        |core, done, from: mlua::String, to: mlua::String, options: Option<Table>| {
            checked("fs.link", &options)?;
            let (from, to) = (path_of(&core, &from), path_of(&core, &to));
            let replace = flag(&options, "replace", false)?;
            Ok(work::start(&core, done, None, move |_| {
                make_replacing(&to, |at| fs::hard_link(&from, at), replace)
                    .map_err(|why| fail("fs.link", &to, &why))?;
                nothing()
            }))
        }
    );

    waiting!(
        lua,
        table,
        core,
        "realpath",
        |core, done, path: mlua::String| {
            let path = path_of(&core, &path);
            Ok(work::start(&core, done, None, move |_| {
                let real =
                    fs::canonicalize(&path).map_err(|why| fail("fs.realpath", &path, &why))?;
                bytes_reply(real.as_os_str().as_bytes().to_vec())
            }))
        }
    );

    waiting!(
        lua,
        table,
        core,
        "chmod",
        |core, done, path: mlua::String, mode: f64| {
            let path = path_of(&core, &path);
            let mode = mode_from(mode)?.unwrap_or(0);
            Ok(work::start(&core, done, None, move |_| {
                fs::set_permissions(&path, fs::Permissions::from_mode(mode))
                    .map_err(|why| fail("fs.chmod", &path, &why))?;
                nothing()
            }))
        }
    );

    // fs.touch(path[, { modified, accessed }]): the file is made if it is not there, and its times are
    // the ones given, or now.
    waiting!(
        lua,
        table,
        core,
        "touch",
        |core, done, path: mlua::String, options: Option<Table>| {
            checked("fs.touch", &options)?;
            let path = path_of(&core, &path);
            let modified = number::<f64>(&options, "modified")?;
            let accessed = number::<f64>(&options, "accessed")?;
            Ok(work::start(&core, done, None, move |_| {
                let what = "fs.touch";
                fs::OpenOptions::new()
                    .create(true)
                    .append(true)
                    .open(&path)
                    .map_err(|why| fail(what, &path, &why))?;
                let times = [timespec(accessed), timespec(modified)];
                let c_path = CString::new(path.as_os_str().as_bytes())
                    .map_err(|_| Failure::new("invalid", "fs.touch: a path has no NUL in it"))?;
                // SAFETY: a path and two times of ours, for the call.
                let done =
                    unsafe { libc::utimensat(libc::AT_FDCWD, c_path.as_ptr(), times.as_ptr(), 0) };
                if done != 0 {
                    return Err(fail(what, &path, &io::Error::last_os_error()));
                }
                nothing()
            }))
        }
    );

    waiting!(lua, table, core, "temp_dir", |core,
                                            done,
                                            prefix: Option<
        mlua::String,
    >| {
        let mut template = temp_template(&core, prefix)?.into_bytes_with_nul();
        Ok(work::start(&core, done, None, move |_| {
            // SAFETY: a NUL-terminated template of ours, which the call fills in place.
            let made = unsafe { libc::mkdtemp(template.as_mut_ptr().cast()) };
            let path = PathBuf::from(OsString::from_vec(
                template.iter().copied().take_while(|b| *b != 0).collect(),
            ));
            if made.is_null() {
                return Err(fail("fs.temp_dir", &path, &io::Error::last_os_error()));
            }
            bytes_reply(path.as_os_str().as_bytes().to_vec())
        }))
    });

    waiting!(lua, table, core, "temp_file", |core,
                                             done,
                                             prefix: Option<
        mlua::String,
    >| {
        let mut template = temp_template(&core, prefix)?.into_bytes_with_nul();
        Ok(work::start(&core, done, None, move |_| {
            // SAFETY: a NUL-terminated template of ours, which the call fills in place.
            let descriptor = unsafe { libc::mkstemp(template.as_mut_ptr().cast()) };
            let path = PathBuf::from(OsString::from_vec(
                template.iter().copied().take_while(|b| *b != 0).collect(),
            ));
            if descriptor < 0 {
                return Err(fail("fs.temp_file", &path, &io::Error::last_os_error()));
            }
            // SAFETY: the descriptor was made just now and is ours.
            unsafe { libc::close(descriptor) };
            bytes_reply(path.as_os_str().as_bytes().to_vec())
        }))
    });

    waiting!(
        lua,
        table,
        core,
        "space",
        |core, done, path: mlua::String| {
            let path = path_of(&core, &path);
            Ok(work::start(&core, done, None, move |_| {
                let what = "fs.space";
                let c_path = CString::new(path.as_os_str().as_bytes())
                    .map_err(|_| Failure::new("invalid", "fs.space: a path has no NUL in it"))?;
                // SAFETY: a zeroed `statvfs` is a valid thing for the call to fill.
                let mut info: libc::statvfs = unsafe { std::mem::zeroed() };
                // SAFETY: a path and a structure of ours, for the call.
                if unsafe { libc::statvfs(c_path.as_ptr(), &raw mut info) } != 0 {
                    return Err(fail(what, &path, &io::Error::last_os_error()));
                }
                let unit = info.f_frsize as u64;
                let (total, free, available) = (
                    info.f_blocks as u64 * unit,
                    info.f_bfree as u64 * unit,
                    info.f_bavail as u64 * unit,
                );
                one(move |lua| {
                    let table = lua.create_table()?;
                    table.set("total", total)?;
                    table.set("free", free)?;
                    table.set("available", available)?;
                    Ok(Value::Table(table))
                })
            }))
        }
    );

    // What answers at once: it only works on what it is given, or on the app's own state.
    let at = Rc::clone(core);
    table.set(
        "cwd",
        lua.create_function(move |lua, ()| {
            let dir = at
                .world
                .cwd()
                .map_err(|why| super::fail("fs.cwd", ".", &why))?;
            lua.create_string(dir.as_os_str().as_bytes())
        })?,
    )?;
    table.set(
        "is_part",
        lua.create_function(|_, name: mlua::String| {
            let bytes = name.as_bytes();
            Ok(bytes.starts_with(b".") && bytes.ends_with(PART.as_bytes()))
        })?,
    )?;
    super::tree::natives(lua, core, &table)?;
    super::handles::natives(lua, core, &table)?;
    super::trash::natives(lua, core, &table)?;
    Ok(table)
}

/// `fs.watch`, a function of the table the prelude is given (the handle it returns is the watch's).
pub(super) fn watch(lua: &Lua, core: &Rc<Core>, native: &Table) -> mlua::Result<()> {
    let hold = Rc::clone(core);
    native.set(
        "watch",
        lua.create_function(
            move |_, (path, func, options): (mlua::String, Function, Option<Table>)| {
                if let Some(options) = &options {
                    crate::runtime::options::check("fs.watch", options)?;
                }
                let recursive = match &options {
                    Some(options) => options.get::<Option<bool>>("recursive")?.unwrap_or(true),
                    None => true,
                };
                let id = hold.id();
                let events = hold.events.clone();
                let watcher = crate::runtime::watch::start(
                    &hold.world.path(&*path.as_bytes()),
                    recursive,
                    move |changes| {
                        events.send(crate::runtime::events::Event::Watched { id, changes });
                    },
                )
                .map_err(|why| super::fail("fs.watch", hold.world.path(&*path.as_bytes()), &why))?;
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
        // watch:active(): whether it is still watching.
        methods.add_method("active", |_, this, ()| {
            Ok(this
                .core
                .upgrade()
                .is_some_and(|core| core.watches.borrow().contains_key(&this.id)))
        });
    }
}
