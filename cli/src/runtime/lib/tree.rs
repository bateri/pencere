//! `fs.copy`, `fs.move` and `fs.walk`: what is done to a tree of files, on a thread of its own.
//!
//! A copy is written under a part beside the place and given its name at the end, so a copy that is
//! stopped leaves no half of a file; a folder that cannot be read, or a file that cannot be, is passed
//! over and told in `skipped`.

use std::collections::HashSet;
use std::fs;
use std::io::{self, Read as _, Write as _};
use std::os::unix::ffi::OsStrExt as _;
use std::os::unix::fs::{
    DirBuilderExt as _, MetadataExt as _, OpenOptionsExt as _, PermissionsExt as _,
};
use std::path::{Path, PathBuf};
use std::rc::Rc;

use mlua::{Function, Lua, MultiValue, Table, Value};

use super::fs::{
    Names, PIECE, Part, Stat, checked, flag, kind_of, make_replacing, part_beside, path_of,
    rename_without_replacing, wanted,
};
use crate::runtime::core::Core;
use crate::runtime::failure::{Failure, code_of, machine_failure};
use crate::runtime::work::{self, Cancel, Reply};

type Job = Result<Reply, Failure>;

/// What was passed over, and why: the path and the code of what the system said.
type Skipped = Vec<(PathBuf, &'static str)>;

fn skipped_table(lua: &Lua, skipped: &Skipped) -> mlua::Result<Table> {
    let list = lua.create_table()?;
    for (index, (path, code)) in skipped.iter().enumerate() {
        let item = lua.create_table()?;
        item.set("path", lua.create_string(path.as_os_str().as_bytes())?)?;
        item.set("code", *code)?;
        list.raw_set(index + 1, item)?;
    }
    Ok(list)
}

/// What a tree holds, found before it is copied: how many files and how many bytes.
#[derive(Default)]
struct Tally {
    files: u64,
    dirs: u64,
    bytes: u64,
    skipped: Skipped,
}

fn tally(path: &Path, cancel: &Cancel, into: &mut Tally) -> Result<(), Failure> {
    wanted(cancel, "fs.copy")?;
    let meta = match fs::symlink_metadata(path) {
        Ok(meta) => meta,
        Err(why) => {
            into.skipped.push((path.to_path_buf(), code_of(&why)));
            return Ok(());
        }
    };
    if meta.file_type().is_dir() {
        into.dirs += 1;
        match fs::read_dir(path) {
            Ok(entries) => {
                for entry in entries.flatten() {
                    tally(&entry.path(), cancel, into)?;
                }
            }
            Err(why) => into.skipped.push((path.to_path_buf(), code_of(&why))),
        }
    } else {
        into.files += 1;
        // A link copies no bytes of its own.
        if meta.file_type().is_file() {
            into.bytes += meta.len();
        }
    }
    Ok(())
}

/// Whether `to` is `from` or something inside it (what a copy of a folder into itself would be).
fn is_inside(from: &Path, to: &Path) -> bool {
    let Ok(from) = fs::canonicalize(from) else {
        return false;
    };
    let real_to = fs::canonicalize(to).or_else(|_| {
        // `to` is not there yet: its parent is.
        let parent = to.parent().filter(|parent| !parent.as_os_str().is_empty());
        let parent = fs::canonicalize(parent.unwrap_or_else(|| Path::new(".")))?;
        Ok::<_, io::Error>(parent.join(to.file_name().unwrap_or_default()))
    });
    real_to.is_ok_and(|to| to.starts_with(&from))
}

fn set_times(path: &Path, meta: &fs::Metadata) {
    let spec = |secs: i64, nanos: i64| libc::timespec {
        tv_sec: secs as libc::time_t,
        tv_nsec: nanos as _,
    };
    let times = [
        spec(meta.atime(), meta.atime_nsec()),
        spec(meta.mtime(), meta.mtime_nsec()),
    ];
    if let Ok(path) = std::ffi::CString::new(path.as_os_str().as_bytes()) {
        // SAFETY: a path and two times of ours, for the call; a link is not followed.
        unsafe {
            libc::utimensat(
                libc::AT_FDCWD,
                path.as_ptr(),
                times.as_ptr(),
                libc::AT_SYMLINK_NOFOLLOW,
            );
        }
    }
}

struct Copying<'a> {
    cancel: &'a Cancel,
    what: &'static str,
    replace: bool,
    total: u64,
    bytes: u64,
    files: u64,
    skipped: Skipped,
    /// What this made, in the order it made it: a move that is stopped takes it away again.
    made: Vec<PathBuf>,
}

impl Copying<'_> {
    fn tell(&self, path: &Path) {
        let (done, total, files) = (self.bytes, self.total, self.files);
        let path = path.as_os_str().as_bytes().to_vec();
        self.cancel.report(Box::new(move |lua| {
            let table = lua.create_table()?;
            table.set("done", done)?;
            table.set("total", total)?;
            table.set("files", files)?;
            table.set("path", lua.create_string(&path)?)?;
            Ok(Value::Table(table))
        }));
    }

    fn entry(&mut self, from: &Path, to: &Path) -> Result<(), Failure> {
        wanted(self.cancel, self.what)?;
        let meta = match fs::symlink_metadata(from) {
            Ok(meta) => meta,
            Err(why) => {
                self.skipped.push((from.to_path_buf(), code_of(&why)));
                return Ok(());
            }
        };
        let kind = meta.file_type();
        if kind.is_symlink() {
            self.link(from, to)
        } else if kind.is_dir() {
            self.dir(from, to, &meta)
        } else if kind.is_file() {
            self.file(from, to, &meta)
        } else {
            // A pipe, a socket, a device: there is nothing of it to copy.
            self.skipped.push((from.to_path_buf(), "unsupported"));
            Ok(())
        }
    }

    fn link(&mut self, from: &Path, to: &Path) -> Result<(), Failure> {
        let target = match fs::read_link(from) {
            Ok(target) => target,
            Err(why) => {
                self.skipped.push((from.to_path_buf(), code_of(&why)));
                return Ok(());
            }
        };
        make_replacing(
            to,
            |at| std::os::unix::fs::symlink(&target, at),
            self.replace,
        )
        .map_err(|why| machine_failure(self.what, to, &why))?;
        self.made.push(to.to_path_buf());
        self.files += 1;
        Ok(())
    }

    fn dir(&mut self, from: &Path, to: &Path, meta: &fs::Metadata) -> Result<(), Failure> {
        let entries = match fs::read_dir(from) {
            Ok(entries) => entries,
            Err(why) => {
                self.skipped.push((from.to_path_buf(), code_of(&why)));
                return Ok(());
            }
        };
        // The owner can write into it while it is filled; the mode it has is given at the end.
        match fs::DirBuilder::new().mode(meta.mode() | 0o700).create(to) {
            Ok(()) => self.made.push(to.to_path_buf()),
            // A folder that is there is filled, when what is there may be replaced.
            Err(why)
                if why.kind() == io::ErrorKind::AlreadyExists
                    && self.replace
                    && fs::metadata(to).is_ok_and(|there| there.is_dir()) => {}
            Err(why) => return Err(machine_failure(self.what, to, &why)),
        }
        let mut names: Vec<_> = entries.flatten().map(|entry| entry.file_name()).collect();
        names.sort();
        for name in names {
            self.entry(&from.join(&name), &to.join(&name))?;
        }
        fs::set_permissions(to, fs::Permissions::from_mode(meta.mode() & 0o7777))
            .map_err(|why| machine_failure(self.what, to, &why))?;
        set_times(to, meta);
        Ok(())
    }

    fn file(&mut self, from: &Path, to: &Path, meta: &fs::Metadata) -> Result<(), Failure> {
        let mut source = match fs::File::open(from) {
            Ok(file) => file,
            Err(why) => {
                self.skipped.push((from.to_path_buf(), code_of(&why)));
                return Ok(());
            }
        };
        let part = part_beside(to);
        let mut target = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(meta.mode() & 0o7777)
            .open(&part)
            .map_err(|why| machine_failure(self.what, to, &why))?;
        let part = Part {
            path: part,
            kept: false,
        };
        let mut chunk = vec![0u8; PIECE];
        loop {
            wanted(self.cancel, self.what)?;
            let got = match source.read(&mut chunk) {
                Ok(0) => break,
                Ok(got) => got,
                Err(why) if why.kind() == io::ErrorKind::Interrupted => continue,
                Err(why) => {
                    // The file cannot be read on: it is passed over, and what was written of it goes.
                    self.skipped.push((from.to_path_buf(), code_of(&why)));
                    return Ok(());
                }
            };
            target
                .write_all(chunk.get(..got).unwrap_or_default())
                .map_err(|why| machine_failure(self.what, to, &why))?;
            self.bytes += got as u64;
            self.tell(from);
        }
        target
            .set_permissions(fs::Permissions::from_mode(meta.mode() & 0o7777))
            .map_err(|why| machine_failure(self.what, to, &why))?;
        drop(target);
        set_times(&part.path, meta);
        wanted(self.cancel, self.what)?;
        let named = if self.replace {
            fs::rename(&part.path, to)
        } else {
            rename_without_replacing(&part.path, to)
        };
        named.map_err(|why| machine_failure(self.what, to, &why))?;
        let mut part = part;
        part.kept = true;
        self.made.push(to.to_path_buf());
        self.files += 1;
        self.tell(to);
        Ok(())
    }

    /// Takes away what this made, the last first: a move that is stopped leaves the source whole and
    /// nothing of the copy.
    fn undo(&mut self) {
        for path in self.made.drain(..).rev() {
            let _ = match fs::symlink_metadata(&path) {
                Ok(meta) if meta.file_type().is_dir() => fs::remove_dir(&path),
                _ => fs::remove_file(&path),
            };
        }
    }
}

fn counted(files: u64, bytes: u64, skipped: Skipped) -> Job {
    Ok(Box::new(move |lua| {
        let table = lua.create_table()?;
        table.set("files", files)?;
        table.set("bytes", bytes)?;
        table.set("skipped", skipped_table(lua, &skipped)?)?;
        Ok(MultiValue::from_iter([Value::Table(table)]))
    }))
}

fn inside(what: &str, from: &Path, to: &Path) -> Failure {
    Failure::new(
        "inside",
        format!(
            "{what}: {} -> {}: a folder cannot be put inside itself",
            from.display(),
            to.display()
        ),
    )
    .path(to)
}

fn copy_tree(from: &Path, to: &Path, replace: bool, cancel: &Cancel, what: &'static str) -> Job {
    let meta = fs::symlink_metadata(from).map_err(|why| machine_failure(what, from, &why))?;
    if meta.file_type().is_dir() && is_inside(from, to) {
        return Err(inside(what, from, to));
    }
    if !replace && fs::symlink_metadata(to).is_ok() {
        return Err(Failure::new(
            "exists",
            format!("{what}: {}: already exists", to.display()),
        )
        .path(to));
    }
    let mut found = Tally::default();
    tally(from, cancel, &mut found)?;
    let mut copying = Copying {
        cancel,
        what,
        replace,
        total: found.bytes,
        bytes: 0,
        files: 0,
        skipped: Vec::new(),
        made: Vec::new(),
    };
    copying.entry(from, to)?;
    counted(copying.files, copying.bytes, copying.skipped)
}

/// Takes away the source of a move that was copied whole (no one cancels this: it is quick, and a move
/// that is stopped now would leave two half sources).
fn remove_source(path: &Path) -> Result<(), Failure> {
    let what = "fs.move";
    let meta = fs::symlink_metadata(path).map_err(|why| machine_failure(what, path, &why))?;
    if meta.file_type().is_dir() {
        for entry in fs::read_dir(path).map_err(|why| machine_failure(what, path, &why))? {
            let entry = entry.map_err(|why| machine_failure(what, path, &why))?;
            remove_source(&entry.path())?;
        }
        fs::remove_dir(path).map_err(|why| machine_failure(what, path, &why))
    } else {
        fs::remove_file(path).map_err(|why| machine_failure(what, path, &why))
    }
}

fn move_tree(from: &Path, to: &Path, replace: bool, cancel: &Cancel) -> Job {
    let what = "fs.move";
    let meta = fs::symlink_metadata(from).map_err(|why| machine_failure(what, from, &why))?;
    if meta.file_type().is_dir() && is_inside(from, to) {
        return Err(inside(what, from, to));
    }
    let named = if replace {
        fs::rename(from, to)
    } else {
        rename_without_replacing(from, to)
    };
    match named {
        // The same file system: a rename, which copies nothing.
        Ok(()) => return counted(0, 0, Vec::new()),
        Err(why) if why.raw_os_error() == Some(libc::EXDEV) => {}
        Err(why) => return Err(machine_failure(what, from, &why)),
    }
    // Another file system: copied, and then removed. Stopped halfway, the source is whole and the
    // copy is taken away.
    let mut found = Tally::default();
    tally(from, cancel, &mut found)?;
    let mut copying = Copying {
        cancel,
        what,
        replace,
        total: found.bytes,
        bytes: 0,
        files: 0,
        skipped: Vec::new(),
        made: Vec::new(),
    };
    if let Err(failure) = copying.entry(from, to) {
        copying.undo();
        return Err(failure);
    }
    if copying.skipped.is_empty() {
        // The source goes only when all of it came over.
        remove_source(from)?;
    }
    counted(copying.files, copying.bytes, copying.skipped)
}

// ---- walk ----------------------------------------------------------------------------------------

/// Whether a glob (`*` for what is in one name, `**` for what may cross a slash, `?` for one byte) matches.
pub(super) fn glob(pattern: &[u8], text: &[u8]) -> bool {
    match pattern.split_first() {
        None => text.is_empty(),
        Some((b'*', rest)) => {
            let (deep, rest) = match rest.split_first() {
                Some((b'*', after)) => (true, after),
                _ => (false, rest),
            };
            (0..=text.len()).any(|taken| {
                text.get(..taken)
                    .is_some_and(|skipped| deep || !skipped.contains(&b'/'))
                    && glob(rest, text.get(taken..).unwrap_or_default())
            })
        }
        Some((b'?', rest)) => text
            .split_first()
            .is_some_and(|(first, tail)| *first != b'/' && glob(rest, tail)),
        Some((letter, rest)) => text
            .split_first()
            .is_some_and(|(first, tail)| first == letter && glob(rest, tail)),
    }
}

struct Walking<'a> {
    cancel: &'a Cancel,
    stat: bool,
    hidden: bool,
    follow: bool,
    depth: Option<u64>,
    ignore: Vec<Vec<u8>>,
    root: PathBuf,
    watching: bool,
    names: Names,
    ancestors: HashSet<(u64, u64)>,
    batch: Vec<Visited>,
    kept: Vec<Visited>,
    files: u64,
    dirs: u64,
    bytes: u64,
    skipped: Skipped,
    over: bool,
}

/// An entry the walk came to.
struct Visited {
    path: PathBuf,
    name: Vec<u8>,
    kind: &'static str,
    stat: Option<Stat>,
}

/// How many entries are given to `on_entries` at once.
const BATCH: usize = 256;

impl Walking<'_> {
    fn ignored(&self, path: &Path, name: &[u8]) -> bool {
        let relative = path
            .strip_prefix(&self.root)
            .unwrap_or(path)
            .as_os_str()
            .as_bytes();
        self.ignore.iter().any(|pattern| {
            if pattern.contains(&b'/') {
                glob(pattern, relative)
            } else {
                glob(pattern, name)
            }
        })
    }

    fn flush(&mut self, pieces: bool) {
        if self.batch.is_empty() {
            return;
        }
        let batch = std::mem::take(&mut self.batch);
        if !pieces {
            self.kept.extend(batch);
            return;
        }
        let made: work::Progress =
            Box::new(move |lua| Ok(Value::Table(entries_table(lua, &batch)?)));
        if !self.cancel.deliver(made) {
            self.over = true;
        }
    }

    fn visit(&mut self, dir: &Path, level: u64) -> Result<(), Failure> {
        let entries = match fs::read_dir(dir) {
            Ok(entries) => entries,
            Err(why) => {
                self.skipped.push((dir.to_path_buf(), code_of(&why)));
                return Ok(());
            }
        };
        let mut found: Vec<fs::DirEntry> = entries.flatten().collect();
        found.sort_by_key(fs::DirEntry::file_name);
        for entry in found {
            if self.over {
                return Ok(());
            }
            wanted(self.cancel, "fs.walk")?;
            let name = entry.file_name().as_bytes().to_vec();
            let path = entry.path();
            let hidden_name = name.first() == Some(&b'.');
            if (!self.hidden && hidden_name) || self.ignored(&path, &name) {
                continue;
            }
            let Ok(lmeta) = entry.metadata() else {
                self.skipped.push((path, "io"));
                continue;
            };
            // What a link points at is what it is when it is followed.
            let meta = if self.follow && lmeta.file_type().is_symlink() {
                fs::metadata(&path).unwrap_or_else(|_| lmeta.clone())
            } else {
                lmeta
            };
            let stat = Stat::of(&meta, &mut self.names);
            if !self.hidden && stat.hidden {
                continue;
            }
            let is_dir = meta.file_type().is_dir();
            if is_dir {
                self.dirs += 1;
            } else {
                self.files += 1;
                self.bytes += meta.len();
            }
            self.batch.push(Visited {
                path: path.clone(),
                name,
                kind: kind_of(meta.file_type()),
                stat: self.stat.then_some(stat),
            });
            if self.batch.len() >= BATCH {
                self.flush(self.watching);
            }
            if is_dir && self.depth.is_none_or(|most| level < most) {
                let key = (meta.dev(), meta.ino());
                // A link back to a folder the walk is in is not entered again.
                if self.ancestors.insert(key) {
                    self.visit(&path, level + 1)?;
                    self.ancestors.remove(&key);
                }
            }
        }
        Ok(())
    }
}

fn entries_table(lua: &Lua, batch: &[Visited]) -> mlua::Result<Table> {
    let list = lua.create_table()?;
    for (index, entry) in batch.iter().enumerate() {
        let item = lua.create_table()?;
        if let Some(stat) = &entry.stat {
            stat.fill(lua, &item)?;
        }
        item.set(
            "path",
            lua.create_string(entry.path.as_os_str().as_bytes())?,
        )?;
        item.set("name", lua.create_string(&entry.name)?)?;
        item.set("kind", entry.kind)?;
        list.raw_set(index + 1, item)?;
    }
    Ok(list)
}

struct WalkOptions {
    depth: Option<u64>,
    hidden: bool,
    follow: bool,
    ignore: Vec<Vec<u8>>,
    stat: bool,
}

fn walk_tree(root: &Path, how: WalkOptions, watching: bool, cancel: &Cancel) -> Job {
    let what = "fs.walk";
    let meta = fs::metadata(root).map_err(|why| machine_failure(what, root, &why))?;
    if !meta.is_dir() {
        return Err(Failure::new(
            "not-a-directory",
            format!("{what}: {}: not a directory", root.display()),
        )
        .path(root));
    }
    fs::read_dir(root).map_err(|why| machine_failure(what, root, &why))?;
    let mut walking = Walking {
        cancel,
        stat: how.stat,
        hidden: how.hidden,
        follow: how.follow,
        depth: how.depth,
        ignore: how.ignore,
        root: root.to_path_buf(),
        watching,
        names: Names::default(),
        ancestors: HashSet::from([(meta.dev(), meta.ino())]),
        batch: Vec::new(),
        kept: Vec::new(),
        files: 0,
        dirs: 0,
        bytes: 0,
        skipped: Vec::new(),
        over: false,
    };
    walking.visit(root, 1)?;
    if !walking.over {
        walking.flush(watching);
    }
    let Walking {
        kept,
        files,
        dirs,
        bytes,
        skipped,
        ..
    } = walking;
    Ok(Box::new(move |lua| {
        let table = lua.create_table()?;
        if !watching {
            table.set("entries", entries_table(lua, &kept)?)?;
        }
        table.set("files", files)?;
        table.set("dirs", dirs)?;
        table.set("bytes", bytes)?;
        table.set("skipped", skipped_table(lua, &skipped)?)?;
        Ok(MultiValue::from_iter([Value::Table(table)]))
    }))
}

// ---- the functions -------------------------------------------------------------------------------

pub(super) fn natives(lua: &Lua, core: &Rc<Core>, table: &Table) -> mlua::Result<()> {
    for (name, moving) in [("copy", false), ("move", true)] {
        let at = Rc::clone(core);
        table.set(
            name,
            lua.create_function(
                move |_,
                      (done, from, to, options): (
                    Function,
                    mlua::String,
                    mlua::String,
                    Option<Table>,
                )| {
                    let what = if moving { "fs.move" } else { "fs.copy" };
                    checked(what, &options)?;
                    let (from, to) = (path_of(&at, &from), path_of(&at, &to));
                    let replace = flag(&options, "replace", false)?;
                    let progress = match &options {
                        Some(options) => options.get::<Option<Function>>("progress")?,
                        None => None,
                    };
                    let hooks = work::Hooks {
                        progress,
                        pieces: None,
                    };
                    Ok(work::start_with(&at, done, hooks, move |cancel| {
                        if moving {
                            move_tree(&from, &to, replace, cancel)
                        } else {
                            copy_tree(&from, &to, replace, cancel, "fs.copy")
                        }
                    }))
                },
            )?,
        )?;
    }
    let at = Rc::clone(core);
    table.set(
        "walk",
        lua.create_function(
            move |_, (done, path, options): (Function, mlua::String, Option<Table>)| {
                checked("fs.walk", &options)?;
                let path = path_of(&at, &path);
                let depth = match &options {
                    Some(options) => options.get::<Option<u64>>("depth")?,
                    None => None,
                };
                let ignore = match &options {
                    Some(options) => match options.get::<Option<Table>>("ignore")? {
                        Some(list) => list
                            .sequence_values::<mlua::String>()
                            .map(|glob| glob.map(|glob| glob.as_bytes().to_vec()))
                            .collect::<mlua::Result<Vec<_>>>()?,
                        None => Vec::new(),
                    },
                    None => Vec::new(),
                };
                let how = WalkOptions {
                    depth,
                    hidden: flag(&options, "hidden", true)?,
                    follow: flag(&options, "follow", false)?,
                    ignore,
                    stat: flag(&options, "stat", true)?,
                };
                let pieces = match &options {
                    Some(options) => options.get::<Option<Function>>("on_entries")?,
                    None => None,
                };
                let watching = pieces.is_some();
                let hooks = work::Hooks {
                    progress: None,
                    pieces,
                };
                Ok(work::start_with(&at, done, hooks, move |cancel| {
                    walk_tree(&path, how, watching, cancel)
                }))
            },
        )?,
    )?;
    Ok(())
}
