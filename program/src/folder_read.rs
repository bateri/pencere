//! A folder the person gave, received by the program (specification §8.14): the host lists it a page
//! at a time and opens its files one by one, and the program builds the tree beside the place it is
//! to have, in a hidden folder, and gives it its name last, in one step.
//!
//! Where the terminal says the folder is on this machine (the path the view was handed with it) and
//! the program can prove it ([`crate::ViewControl::receive_folder`]), the tree is copied from there
//! and nothing of it crosses the terminal; any other way, it crosses by `list` and `open-file`.
//!
//! The tree is built as the terminal's folder is: relative to the folder being built, one part at a
//! time, a link made as a link and never followed (nothing is made beneath one), what cannot be read
//! or made left out and said ([`FolderReceived::left_out`]) while the rest of the folder lands.

use std::collections::HashSet;
use std::ffi::OsString;
use std::fs;
use std::io::{self, Read, Write};
use std::os::unix::fs::{OpenOptionsExt, symlink};
use std::path::{Path, PathBuf};

use pencere_wire::message::{Left, Listed};
use pencere_wire::tree::{self, Kind};

use crate::control::{Request, ViewControl};
use crate::files::{FileError, MAX_PIECE, parts, read_piece};
use crate::folder::{LeftOut, LeftOutReason};
use crate::handlers::Work;
use crate::payload::Page;
use crate::staged::Proof;

/// What an entry of a folder the person gave is ([`FolderEntry::kind`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum ListedKind {
    /// A file: opened by its path ([`ViewControl::open_in_folder`]).
    File,
    /// A folder, empty or not.
    Folder,
    /// A link, to the [`FolderEntry::target`] as the link says it.
    Link,
}

/// An entry of a folder the person gave, as the terminal lists it ([`ViewControl::list_folder`]).
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct FolderEntry {
    /// Where in the folder it is: parts joined with `/`.
    pub path: String,
    /// What it is.
    pub kind: ListedKind,
    /// The bytes of a file, where the terminal knows them: a file that is still being written has
    /// none yet.
    pub size: Option<u64>,
    /// What a link points at.
    pub target: Option<String>,
}

/// A page of the entries of a folder ([`ViewControl::list_folder`]).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
#[non_exhaustive]
pub struct FolderPage {
    /// The entries, in the order the terminal found them: a folder before what is in it.
    pub entries: Vec<FolderEntry>,
    /// The listing is at its end.
    pub end: bool,
    /// What the folder has that did not come, said by the terminal with the last page.
    pub left_out: Vec<LeftOut>,
}

/// A file opened in a folder the person gave ([`ViewControl::open_in_folder`]).
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct OpenedFile {
    /// The handle the file is read by ([`ViewControl::read`], [`ViewControl::receive`]) and let go of
    /// by ([`ViewControl::forget`]).
    pub handle: String,
    /// Its length where the terminal knows it.
    pub size: Option<u64>,
}

/// How far a folder has come ([`ViewControl::receive_folder`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[non_exhaustive]
pub struct FolderProgress {
    /// How many files are in.
    pub files: u64,
    /// How many bytes of files are in, those of the file that is coming included.
    pub bytes: u64,
    /// How many files the terminal has listed so far.
    pub listed_files: u64,
    /// The bytes of the files listed so far, those whose size the terminal said.
    pub listed_bytes: u64,
    /// The listing is at its end: the two above are the folder's.
    pub listed_all: bool,
}

/// What a folder came to ([`ViewControl::receive_folder`]).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct FolderReceived {
    /// How many bytes of files came.
    pub bytes: u64,
    /// How many files came.
    pub files: u64,
    /// How many folders were made, empty ones among them (the folder itself is not counted).
    pub folders: u64,
    /// How many links were made.
    pub links: u64,
    /// What the folder has that did not come, in the order it was met, those the terminal said it left
    /// out included.
    pub left_out: Vec<LeftOut>,
}

/// The most pages that bring no entry and do not end the listing, one after the other: a terminal that
/// answers so for ever is not walked for ever.
const EMPTY_PAGES: usize = 1000;

/// The length of the name a part is given beside a file: its dot, `.pencere-part`.
const PART_NAME_EXTRA: usize = 1 + ".pencere-part".len();

/// The most bytes of a name of the system (`NAME_MAX`), which the part of a file has to fit as well.
const NAME_MAX: usize = 255;

fn reason_of(code: &str) -> LeftOutReason {
    match code {
        "unreadable" => LeftOutReason::Unreadable,
        "special" => LeftOutReason::Special,
        "name" => LeftOutReason::Name,
        other => LeftOutReason::Refused(other.to_owned()),
    }
}

fn entry_of(listed: Listed) -> Option<FolderEntry> {
    let kind = match Kind::of(&listed.kind)? {
        Kind::File => ListedKind::File,
        Kind::Folder => ListedKind::Folder,
        Kind::Link => ListedKind::Link,
    };
    Some(FolderEntry {
        path: listed.path,
        kind,
        size: listed.size,
        target: listed.target,
    })
}

impl From<Page> for FolderPage {
    fn from(page: Page) -> Self {
        Self {
            entries: page.entries.into_iter().filter_map(entry_of).collect(),
            end: page.end,
            left_out: page
                .left
                .into_iter()
                .map(|left| LeftOut {
                    path: left.path,
                    reason: reason_of(&left.reason),
                })
                .collect(),
        }
    }
}

impl ViewControl {
    /// The next page of the entries of the folder the person gave, by its handle (specification
    /// §8.14): in the order the terminal finds them, a folder before what is in it, a link as a
    /// link. Each call brings the page after the last; the page that has `end` is the last, and what
    /// is asked after it is the end again. A terminal whose folder is still being written (another
    /// program's files) answers when it has more, so this may wait.
    ///
    /// # Errors
    ///
    /// [`FileError::Unsupported`] with no view that has files, and with a terminal that does not
    /// list `folder-read`; [`FileError::Refused`] with the terminal's code (`handle`, `busy`, `gone`,
    /// `io`), and as for `attach`.
    pub fn list_folder(&self, handle: &str) -> Result<FolderPage, FileError> {
        let folder = handle.to_owned();
        self.ask(|reply| Request::List { folder, reply })
            .recv()
            .unwrap_or(Err(FileError::Ended))
            .map(FolderPage::from)
    }

    /// Opens the file at `path` of the folder the person gave, by its handle (specification §8.14):
    /// the answer is the handle the file is read by, as a file the person gave is, until the program
    /// lets it go with [`ViewControl::forget`]. Not more than a few at once: let each go when it is
    /// read.
    ///
    /// # Errors
    ///
    /// [`FileError::Refused`] with the terminal's code (`handle`, `path`, `link`, `kind`, `gone`,
    /// `busy`, `io`), and as for `list_folder`.
    pub fn open_in_folder(&self, handle: &str, path: &str) -> Result<OpenedFile, FileError> {
        let folder = handle.to_owned();
        let path = path.to_owned();
        self.ask(|reply| Request::OpenFile {
            folder,
            path,
            reply,
        })
        .recv()
        .unwrap_or(Err(FileError::Ended))
        .map(|(handle, size)| OpenedFile { handle, size })
    }

    /// Lets go of a handle of a file or a folder the person gave, and of the files opened in the
    /// folder (specification §8.14): the terminal drops what it holds for them, and a `read`, a
    /// `list` or an `open-file` of them is refused `handle` from then on. Nothing is answered, and
    /// a terminal that does not list `folder-read` is told nothing.
    pub fn forget(&self, handle: &str) {
        if let Ok(mut walked) = self.walked.lock() {
            walked.retain(|walked| walked != handle);
        }
        if let Some(outbox) = self.outbox() {
            outbox.send(Work::Control(Request::Forget {
                handle: handle.to_owned(),
            }));
        }
    }

    /// Receives the folder the person gave, by its `handle`, into `to`, which it is given the name
    /// of once it is whole, in one step: the tree is built in a hidden folder beside `to`, and one
    /// that is not whole (given up, the view ended, the disk is full) leaves nothing. Nothing is
    /// written where `to` is taken: that is [`io::ErrorKind::AlreadyExists`] and the folder is not
    /// read.
    ///
    /// `given` is the path the view was handed with the folder, where there is one. When the program
    /// can prove it reads the same files as the person (the folder the terminal offers, §8.11, is
    /// the program's), the tree is copied from there and nothing of it crosses the terminal; any
    /// other way, or where that copy cannot start, it is read from the terminal ([`list_folder`],
    /// [`open_in_folder`]), two reads out at a time. What cannot be read or made is left out and
    /// said ([`FolderReceived::left_out`]) and the rest lands; a link is made as a link, by its
    /// target, which is never read or followed.
    ///
    /// `progress` is told how far the folder has come, between the pieces of a file and before each
    /// entry, and returns `false` to give the folder up ([`FileError::Ended`], nothing kept).
    ///
    /// # Errors
    ///
    /// [`FileError::Io`] where `to` is taken or its folder cannot be written in,
    /// [`FileError::Ended`] when given up or the view ended, [`FileError::Refused`] with the
    /// terminal's code when the folder is no longer one (`handle`, `gone`), and as for `list_folder`.
    /// A folder is walked from the terminal once (its listing goes on from where it was): one whose
    /// walk was given up or failed is refused `handle` the second time, and the person gives it
    /// again; a name of the folder that is taken in the tree (two that one file system takes for
    /// one) or too long for the system to hold beside its part is left out, not replaced.
    pub fn receive_folder(
        &self,
        handle: &str,
        to: &Path,
        given: Option<&Path>,
        mut progress: impl FnMut(&FolderProgress) -> bool,
    ) -> Result<FolderReceived, FileError> {
        if fs::symlink_metadata(to).is_ok() {
            return Err(io::Error::from(io::ErrorKind::AlreadyExists).into());
        }
        let place = FolderPart::create(to)?;
        let mut receive = Receive {
            control: self,
            progress: &mut progress,
            got: FolderReceived::default(),
            seen: FolderProgress::default(),
            links: HashSet::new(),
            stopped: false,
            empty: 0,
        };
        // The path the view was handed is the program's only where the program can show it reads the
        // person's files; what the copy could not read is then read from the terminal.
        let copied = match given {
            Some(from) if !matches!(self.stage_proof(), Proof::Unproven) => {
                receive.copy_tree(from, &place.path)
            }
            _ => false,
        };
        if !copied {
            // The terminal's listing goes on from where it was and is not begun again: a folder is
            // walked once, and one whose walk was given up or failed is given again by the person.
            let first = self.walked.lock().is_ok_and(|mut walked| {
                let first = !walked.iter().any(|walked| walked == handle);
                if first {
                    walked.push(handle.to_owned());
                }
                first
            });
            if !first {
                return Err(FileError::Refused("handle".to_owned()));
            }
            receive.got = FolderReceived::default();
            receive.seen = FolderProgress::default();
            // What the failed start left is not the folder's.
            place.clear()?;
            receive.walk(handle, &place.path)?;
        }
        if !receive.asks(0) {
            return Err(FileError::Ended);
        }
        let got = receive.got;
        place.keep(to)?;
        Ok(got)
    }
}

/// The hidden folder a tree is built in, beside the place it is to have: thrown away unless kept.
struct FolderPart {
    path: PathBuf,
    kept: bool,
}

impl FolderPart {
    fn create(to: &Path) -> io::Result<Self> {
        let name = to
            .file_name()
            .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "a place with no name"))?;
        let mut part = OsString::from(".");
        part.push(name);
        part.push(".pencere-part");
        let path = to.with_file_name(part);
        // A part a process that was killed left is ours to replace; a link put there is removed, not
        // followed.
        match fs::symlink_metadata(&path) {
            Ok(meta) if meta.is_dir() => fs::remove_dir_all(&path)?,
            Ok(_) => fs::remove_file(&path)?,
            Err(_) => {}
        }
        fs::create_dir(&path)?;
        parts().push(path.clone());
        Ok(Self { path, kept: false })
    }

    /// Empties the folder: what a start that did not come to its end left is not the tree's.
    fn clear(&self) -> io::Result<()> {
        for entry in fs::read_dir(&self.path)? {
            let path = entry?.path();
            if fs::symlink_metadata(&path)?.is_dir() {
                fs::remove_dir_all(&path)?;
            } else {
                fs::remove_file(&path)?;
            }
        }
        Ok(())
    }

    /// Gives the folder the name of its place, if the name is still free.
    fn keep(mut self, to: &Path) -> io::Result<()> {
        crate::pipes::rename_without_replacing(&self.path, to)?;
        self.kept = true;
        Ok(())
    }
}

impl Drop for FolderPart {
    fn drop(&mut self) {
        if !self.kept {
            let _ = fs::remove_dir_all(&self.path);
        }
        parts().retain(|part| *part != self.path);
    }
}

/// A folder being received: where it has got to.
struct Receive<'a> {
    control: &'a ViewControl,
    progress: &'a mut dyn FnMut(&FolderProgress) -> bool,
    got: FolderReceived,
    seen: FolderProgress,
    /// The paths that landed as links: nothing is made beneath one.
    links: HashSet<String>,
    /// `progress` said to give the folder up.
    stopped: bool,
    /// How many pages in a row brought no entry.
    empty: usize,
}

/// What stops the walk when the terminal says it: the folder is not one the program may read any more.
fn stops(code: &str) -> bool {
    matches!(code, "handle" | "busy")
}

impl Receive<'_> {
    /// Asks `progress` whether the walk goes on, `inside` bytes of the file that is coming being in.
    fn asks(&mut self, inside: u64) -> bool {
        if !self.stopped {
            let told = FolderProgress {
                files: self.got.files,
                bytes: self.got.bytes + inside,
                ..self.seen
            };
            if !(self.progress)(&told) {
                self.stopped = true;
            }
        }
        !self.stopped
    }

    fn leave(&mut self, path: impl Into<String>, reason: LeftOutReason) {
        self.got.left_out.push(LeftOut {
            path: path.into(),
            reason,
        });
    }

    // ---- from the terminal -----------------------------------------------------------

    fn walk(&mut self, handle: &str, into: &Path) -> Result<(), FileError> {
        loop {
            let page = self.control.list_folder(handle)?;
            for entry in &page.entries {
                if entry.kind == ListedKind::File {
                    self.seen.listed_files += 1;
                    self.seen.listed_bytes += entry.size.unwrap_or(0);
                }
            }
            self.seen.listed_all = page.end;
            if page.entries.is_empty() && !page.end {
                self.empty += 1;
                if self.empty > EMPTY_PAGES {
                    return Err(FileError::Refused("io".to_owned()));
                }
            } else {
                self.empty = 0;
            }
            for entry in page.entries {
                if !self.asks(0) {
                    return Err(FileError::Ended);
                }
                self.entry(handle, into, entry)?;
            }
            if page.end {
                self.got.left_out.extend(page.left_out);
                return Ok(());
            }
        }
    }

    fn entry(&mut self, handle: &str, into: &Path, entry: FolderEntry) -> Result<(), FileError> {
        let Some(split) = tree::parts(&entry.path) else {
            self.leave(entry.path, LeftOutReason::Name);
            return Ok(());
        };
        if self.beneath_link(&split) {
            self.leave(entry.path, LeftOutReason::Refused("link".to_owned()));
            return Ok(());
        }
        let Some((last, above)) = split.split_last() else {
            return Ok(());
        };
        let Some(dir) = ensure_folders(into, above) else {
            self.leave(entry.path, LeftOutReason::Refused("exists".to_owned()));
            return Ok(());
        };
        let place = dir.join(last);
        match entry.kind {
            ListedKind::Folder => match fs::create_dir(&place) {
                Ok(()) => self.got.folders += 1,
                // The folder was made on the way to an entry, or listed twice: it is one all the same.
                Err(why)
                    if why.kind() == io::ErrorKind::AlreadyExists
                        && fs::symlink_metadata(&place).is_ok_and(|meta| meta.is_dir()) => {}
                Err(_) => self.leave(entry.path, LeftOutReason::Refused("exists".to_owned())),
            },
            ListedKind::Link => {
                let made = entry
                    .target
                    .as_deref()
                    .filter(|target| tree::is_target(target))
                    .map(|target| symlink(target, &place));
                match made {
                    Some(Ok(())) => {
                        self.got.links += 1;
                        self.links.insert(entry.path);
                    }
                    Some(Err(_)) => {
                        self.leave(entry.path, LeftOutReason::Refused("exists".to_owned()))
                    }
                    None => self.leave(entry.path, LeftOutReason::Name),
                }
            }
            ListedKind::File => self.file(handle, &entry.path, &place)?,
        }
        Ok(())
    }

    /// Whether a link that landed is one of the parts above the last of `split`.
    fn beneath_link(&self, split: &[&str]) -> bool {
        if self.links.is_empty() {
            return false;
        }
        let mut prefix = String::new();
        for part in split.iter().take(split.len().saturating_sub(1)) {
            if !prefix.is_empty() {
                prefix.push('/');
            }
            prefix.push_str(part);
            if self.links.contains(&prefix) {
                return true;
            }
        }
        false
    }

    fn file(&mut self, handle: &str, path: &str, place: &Path) -> Result<(), FileError> {
        // The tree is the program's alone while it is made, and a name that is taken in it (two names
        // one file system takes for one: `Makefile` and `makefile` on a Mac) is not replaced: the
        // second is left out, and so is a name whose part would not fit beside it.
        let name_len = place.file_name().map_or(0, |name| name.len());
        if name_len + PART_NAME_EXTRA > NAME_MAX {
            self.leave(path, LeftOutReason::Name);
            return Ok(());
        }
        let part = place.with_file_name(format!(
            ".{}.pencere-part",
            place.file_name().unwrap_or_default().to_string_lossy()
        ));
        if fs::symlink_metadata(place).is_ok() || fs::symlink_metadata(&part).is_ok() {
            self.leave(path, LeftOutReason::Refused("exists".to_owned()));
            return Ok(());
        }
        let opened = match self.control.open_in_folder(handle, path) {
            Ok(opened) => opened,
            Err(FileError::Refused(code)) if stops(&code) => return Err(FileError::Refused(code)),
            Err(FileError::Refused(code)) => {
                self.leave(path, reason_of(&code));
                return Ok(());
            }
            Err(why) => return Err(why),
        };
        let base = self.got.bytes;
        let mut stopped = false;
        let result = {
            let (control, got, seen, progress) =
                (self.control, self.got.files, self.seen, &mut *self.progress);
            control.receive(&opened.handle, place, |inside| {
                let told = FolderProgress {
                    files: got,
                    bytes: base + inside,
                    ..seen
                };
                if !progress(&told) {
                    stopped = true;
                }
                !stopped
            })
        };
        self.control.forget(&opened.handle);
        self.stopped |= stopped;
        match result {
            Ok(bytes) => {
                self.got.bytes += bytes;
                self.got.files += 1;
                Ok(())
            }
            Err(FileError::Refused(code)) if stops(&code) => Err(FileError::Refused(code)),
            // The file went away or changed while it was read: it is left out, and the rest lands.
            Err(FileError::Refused(code)) => {
                self.leave(path, reason_of(&code));
                Ok(())
            }
            Err(why) => Err(why),
        }
    }

    // ---- from the path the view was handed -------------------------------------------

    /// Copies the tree at `from` into `into` as it is on this machine. `false` where `from` cannot be
    /// read as a folder at all (the terminal's listing is used instead); once it can, what cannot
    /// be copied is left out and the rest lands, and `true` is told whatever was left out.
    fn copy_tree(&mut self, from: &Path, into: &Path) -> bool {
        if !from.is_absolute() || !fs::symlink_metadata(from).is_ok_and(|meta| meta.is_dir()) {
            return false;
        }
        if fs::read_dir(from).is_err() {
            return false;
        }
        let mut pending: Vec<(PathBuf, PathBuf, String)> =
            vec![(from.to_owned(), into.to_owned(), String::new())];
        while let Some((dir, out, rel)) = pending.pop() {
            let mut names: Vec<OsString> = Vec::new();
            match fs::read_dir(&dir) {
                Ok(listing) => {
                    for entry in listing {
                        match entry {
                            Ok(entry) => names.push(entry.file_name()),
                            Err(_) => self.leave(rel.clone(), LeftOutReason::Unreadable),
                        }
                    }
                }
                Err(_) => {
                    self.leave(rel, LeftOutReason::Unreadable);
                    continue;
                }
            }
            names.sort();
            let mut folders = Vec::new();
            for name in names {
                if !self.asks(0) {
                    return true;
                }
                self.copy_entry(&dir, &out, &rel, &name, &mut folders);
            }
            pending.extend(folders.into_iter().rev());
        }
        true
    }

    fn copy_entry(
        &mut self,
        dir: &Path,
        out: &Path,
        rel: &str,
        name: &OsString,
        folders: &mut Vec<(PathBuf, PathBuf, String)>,
    ) {
        let Some(text) = name.to_str() else {
            let lossy = name.to_string_lossy();
            self.leave(joined(rel, &lossy), LeftOutReason::Name);
            return;
        };
        let entry = joined(rel, text);
        if tree::parts(&entry).is_none() {
            self.leave(entry, LeftOutReason::Name);
            return;
        }
        let from = dir.join(name);
        let to = out.join(name);
        let Ok(meta) = fs::symlink_metadata(&from) else {
            self.leave(entry, LeftOutReason::Unreadable);
            return;
        };
        let kind = meta.file_type();
        if kind.is_symlink() {
            let made = fs::read_link(&from)
                .ok()
                .and_then(|target| target.to_str().map(str::to_owned))
                .filter(|target| tree::is_target(target));
            match made {
                Some(target) if symlink(&target, &to).is_ok() => self.got.links += 1,
                Some(_) => self.leave(entry, LeftOutReason::Unreadable),
                None => self.leave(entry, LeftOutReason::Name),
            }
        } else if kind.is_dir() {
            if fs::create_dir(&to).is_ok() {
                self.got.folders += 1;
                folders.push((from, to, entry));
            } else {
                self.leave(entry, LeftOutReason::Unreadable);
            }
        } else if kind.is_file() {
            self.copy_file(&from, &to, entry);
        } else {
            self.leave(entry, LeftOutReason::Special);
        }
    }

    fn copy_file(&mut self, from: &Path, to: &Path, entry: String) {
        let opened = fs::OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
            .open(from);
        let Ok(mut source) = opened else {
            self.leave(entry, LeftOutReason::Unreadable);
            return;
        };
        // A pipe put where the file was is not waited on.
        if !source.metadata().is_ok_and(|meta| meta.is_file()) {
            self.leave(entry, LeftOutReason::Special);
            return;
        }
        let Ok(mut sink) = fs::OpenOptions::new().write(true).create_new(true).open(to) else {
            self.leave(entry, LeftOutReason::Refused("exists".to_owned()));
            return;
        };
        let mut piece = vec![0; MAX_PIECE];
        let mut copied: u64 = 0;
        loop {
            let Ok(filled) = read_piece(&mut source, &mut piece) else {
                let _ = fs::remove_file(to);
                self.leave(entry, LeftOutReason::Unreadable);
                return;
            };
            if filled == 0 {
                break;
            }
            let Some(bytes) = piece.get(..filled) else {
                break;
            };
            if sink.write_all(bytes).is_err() {
                let _ = fs::remove_file(to);
                self.leave(entry, LeftOutReason::Refused("space".to_owned()));
                return;
            }
            copied += filled as u64;
            if !self.asks(copied) {
                return;
            }
            if filled < piece.len() {
                break;
            }
        }
        let _ = source.read(&mut []);
        self.got.bytes += copied;
        self.got.files += 1;
        self.seen.listed_files += 1;
        self.seen.listed_bytes += copied;
    }
}

/// The folders on the way to an entry, made as far as they are not there, none of them a link or a
/// file (the tree is built here and nothing in it is followed): the folder the entry goes in, or
/// `None` where a part is something else.
fn ensure_folders(root: &Path, above: &[&str]) -> Option<PathBuf> {
    let mut at = root.to_owned();
    for part in above {
        at.push(part);
        match fs::symlink_metadata(&at) {
            Ok(meta) if meta.is_dir() => {}
            Ok(_) => return None,
            Err(_) => fs::create_dir(&at).ok()?,
        }
    }
    Some(at)
}

/// `name` in the folder at `rel`.
fn joined(rel: &str, name: &str) -> String {
    if rel.is_empty() {
        name.to_owned()
    } else {
        format!("{rel}/{name}")
    }
}

/// What a `left` of a `finish` says of an entry the program left out.
pub(crate) fn left_of(left_out: &[LeftOut]) -> Vec<Left> {
    left_out
        .iter()
        .map(|left| Left {
            path: left.path.clone(),
            reason: left.reason.code().to_owned(),
        })
        .collect()
}
