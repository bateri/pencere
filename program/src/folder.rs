//! A folder of this machine sent to the place the person let a drag of a folder go on (specification
//! §8.12): the tree is walked here, entry by entry, and the terminal builds it.
//!
//! The walk is the program's, and the terminal is not trusted with what it does not need to be: a
//! link is made as a link, by the target it has, which is never read; a file is opened without
//! following a link, and only if it is a file when it is opened; what cannot be read or cannot be
//! named is left out, and said ([`FolderSent::left_out`]) rather than made into another file's
//! bytes. A walk never stops at what it cannot send: the rest of the folder lands.

use std::ffi::OsString;
use std::fs;
use std::io;
use std::os::unix::fs::{FileTypeExt, OpenOptionsExt};
use std::path::{Path, PathBuf};

use pencere_wire::tree;

use crate::control::ViewControl;
use crate::files::FileError;

/// What an entry of a folder is, for [`ViewControl::make`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum Entry<'a> {
    /// A file: the terminal answers with the handle of the place of its bytes.
    File,
    /// A folder, empty or not.
    Folder,
    /// A link that points at `target`, which the terminal never reads or follows.
    Link {
        /// What the link points at: 1 to 4096 bytes with no NUL.
        target: &'a str,
    },
}

/// What a folder came to, once the terminal has given it its name ([`ViewControl::send_folder`]).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct FolderSent {
    /// How many bytes of files went.
    pub bytes: u64,
    /// How many files went.
    pub files: u64,
    /// How many folders were made, empty ones among them (the folder itself is not counted).
    pub folders: u64,
    /// How many links were made.
    pub links: u64,
    /// What the folder has that did not go, in the order the walk met it: the person is told, and
    /// the rest of the folder is there.
    pub left_out: Vec<LeftOut>,
}

/// An entry of a folder that did not go ([`FolderSent::left_out`]).
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct LeftOut {
    /// Where in the folder it is: parts joined with `/` (a name that is not UTF-8 as its words
    /// read), the empty path for the folder's own entries that could not be listed.
    pub path: String,
    /// Why it did not go.
    pub reason: LeftOutReason,
}

/// Why an entry of a folder did not go.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum LeftOutReason {
    /// It could not be read: not allowed to, it went away, it changed while it was read.
    Unreadable,
    /// It is not a file, a folder or a link (a socket, a pipe, a device).
    Special,
    /// The terminal does not take its name or its link's target (§8.12): not UTF-8, a control
    /// character, longer than a path may be.
    Name,
    /// The terminal refused it, by the code of its `made` or of its `wrote` (§8.12).
    Refused(String),
}

impl LeftOutReason {
    /// The word a program says it by: `unreadable`, `special`, `name`, or the terminal's code.
    #[must_use]
    pub fn code(&self) -> &str {
        match self {
            Self::Unreadable => "unreadable",
            Self::Special => "special",
            Self::Name => "name",
            Self::Refused(code) => code,
        }
    }
}

impl ViewControl {
    /// Makes an entry of the folder whose place the terminal made, by its `folder` handle, at `path`
    /// inside it (specification §8.12): parts joined with `/`, none empty, `.` or `..`, each a name
    /// of at most 255 bytes without `\`, at most 1024 bytes in all. The terminal holds the path to
    /// the same rule and refuses one that breaks it. Where the entry is a [`Entry::File`] the
    /// answer is the handle of the place of its bytes, which are written by it as to any place to
    /// write ([`ViewControl::write`], [`ViewControl::send`]) and end with the write that has `end`;
    /// none for a folder and a link.
    ///
    /// # Errors
    ///
    /// [`FileError::Unsupported`] with no view that has files, and with a terminal that does not
    /// list `folder-write`; [`FileError::Refused`] with the terminal's code (`handle`, `path`,
    /// `kind`, `link`, `exists`, `busy`, `space`, `io`), and as for `attach`.
    pub fn make(
        &self,
        folder: &str,
        path: &str,
        entry: Entry<'_>,
    ) -> Result<Option<String>, FileError> {
        let (kind, target) = match entry {
            Entry::File => ("file", None),
            Entry::Folder => ("folder", None),
            Entry::Link { target } => ("link", Some(target.to_owned())),
        };
        let folder = folder.to_owned();
        let path = path.to_owned();
        self.ask(|reply| crate::control::Request::Make {
            folder,
            path,
            kind,
            target,
            reply,
        })
        .recv()
        .unwrap_or(Err(FileError::Ended))
    }

    /// Ends the folder whose place the terminal made, by its handle (specification §8.12), once
    /// every entry is made and every file sent: the terminal gives the folder its name, in one
    /// step. With `cancel` it gives up what the handle is the place of instead: the folder (what
    /// was built is thrown away) or one of its files (it is missing from the folder, and a place
    /// is free for another); that is no failure.
    ///
    /// # Errors
    ///
    /// [`FileError::Refused`] with the terminal's code (`handle`, `busy`, `space`, `io`, and
    /// `cancelled` where the person gave the folder up), and as for `make`.
    pub fn finish(&self, handle: &str, cancel: bool) -> Result<(), FileError> {
        self.finish_telling(handle, cancel, &[])
    }

    /// [`ViewControl::finish`], telling the terminal what of the folder the program could not send
    /// (specification §8.12): a terminal that tells whoever takes the folder says it with the last
    /// of the folder's entries; one that does not has no use for it.
    fn finish_telling(
        &self,
        handle: &str,
        cancel: bool,
        left_out: &[LeftOut],
    ) -> Result<(), FileError> {
        let handle = handle.to_owned();
        let left = crate::folder_read::left_of(left_out)
            .into_iter()
            .take(pencere_wire::message::MAX_LEFT)
            .collect();
        let answer = self
            .ask(|reply| crate::control::Request::Finish {
                handle,
                cancel,
                left,
                reply,
            })
            .recv()
            .unwrap_or(Err(FileError::Ended));
        match answer {
            Err(FileError::Refused(code)) if cancel && code == "cancelled" => Ok(()),
            answer => answer,
        }
    }

    /// Sends the folder at `from` to the place of a folder the terminal made, by its `handle`
    /// (specification §8.12): the tree is walked in order, a folder made before what is in it and
    /// every file sent by the handle the terminal makes for it, and the folder is ended last. A link
    /// is made as a link, by the target it has, which is never read; `from` itself must be a
    /// folder, not a link to one. What cannot be read or sent is left out and said
    /// ([`FolderSent::left_out`]); the rest of the folder lands.
    ///
    /// `progress` is told how many bytes of files are out so far, and returns `false` to give the
    /// folder up: nothing of it is kept, and the answer is [`FileError::Ended`]. It is asked between
    /// the pieces of a file only where the file goes by messages, and always before each entry
    /// (a folder, a link and a file alike) and before the folder is ended, so that a folder of
    /// nothing but folders and links can be given up too.
    ///
    /// Whatever stops the folder (the terminal refuses its place: the person gave it up, the view
    /// ended, the disk has no room) ends the walk with the terminal's word, and the place is given
    /// up.
    ///
    /// # Errors
    ///
    /// [`FileError::Io`] when `from` is not a folder or cannot be listed, [`FileError::Ended`] when
    /// given up, [`FileError::Refused`] with `handle`, `space`, `cancelled` and the other codes of
    /// `finish` when the folder is stopped, and as for `make`.
    pub fn send_folder(
        &self,
        handle: &str,
        from: &Path,
        mut progress: impl FnMut(u64) -> bool,
    ) -> Result<FolderSent, FileError> {
        let kind = fs::symlink_metadata(from)?.file_type();
        if !kind.is_dir() {
            return Err(FileError::Io(io::Error::new(
                io::ErrorKind::InvalidInput,
                "a folder is sent from a folder (a link to one is not one)",
            )));
        }
        let mut walk = Walk {
            control: self,
            handle,
            progress: &mut progress,
            sent: FolderSent::default(),
            stopped: false,
        };
        let went = walk.run(from).and_then(|()| {
            if walk.asks() {
                Ok(())
            } else {
                Err(FileError::Ended)
            }
        });
        let sent = walk.sent;
        match went {
            Ok(()) => {
                self.finish_telling(handle, false, &sent.left_out)?;
                Ok(sent)
            }
            Err(why) => {
                // What was built is thrown away, and the terminal may have done it already.
                let _ = self.finish(handle, true);
                Err(why)
            }
        }
    }
}

/// A walk of a folder: where it has got to, and what it told.
struct Walk<'a> {
    control: &'a ViewControl,
    handle: &'a str,
    progress: &'a mut dyn FnMut(u64) -> bool,
    sent: FolderSent,
    /// `progress` said to give the folder up.
    stopped: bool,
}

/// What stops a walk when the terminal says it: the folder is no more, or has no room.
fn stops(code: &str) -> bool {
    matches!(code, "handle" | "space" | "cancelled")
}

impl Walk<'_> {
    /// Asks `progress` whether the walk goes on, with the bytes out so far; `false` once it said
    /// it does not (it is not asked again).
    fn asks(&mut self) -> bool {
        if !self.stopped && !(self.progress)(self.sent.bytes) {
            self.stopped = true;
        }
        !self.stopped
    }

    fn leave(&mut self, path: impl Into<String>, reason: LeftOutReason) {
        self.sent.left_out.push(LeftOut {
            path: path.into(),
            reason,
        });
    }

    fn run(&mut self, root: &Path) -> Result<(), FileError> {
        // Folders still to list, the one to list next last: each is listed in the order of its
        // names, and the folders it has are listed after its files, in the same order.
        let mut pending: Vec<(PathBuf, String)> = vec![(root.to_owned(), String::new())];
        while let Some((dir, rel)) = pending.pop() {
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
                // The folder itself cannot be listed: there is nothing to send.
                Err(why) if rel.is_empty() => return Err(why.into()),
                Err(_) => {
                    self.leave(rel, LeftOutReason::Unreadable);
                    continue;
                }
            }
            names.sort();
            let mut folders = Vec::new();
            for name in names {
                self.entry(&dir, &rel, &name, &mut folders)?;
                if self.stopped {
                    return Err(FileError::Ended);
                }
            }
            pending.extend(folders.into_iter().rev());
        }
        Ok(())
    }

    /// One entry of `dir`: made, or left out, or (a folder) to be listed next.
    fn entry(
        &mut self,
        dir: &Path,
        rel: &str,
        name: &OsString,
        folders: &mut Vec<(PathBuf, String)>,
    ) -> Result<(), FileError> {
        if !self.asks() {
            return Err(FileError::Ended);
        }
        let path = dir.join(name);
        let Some(text) = name.to_str() else {
            let lossy = name.to_string_lossy();
            self.leave(joined(rel, &lossy), LeftOutReason::Name);
            return Ok(());
        };
        let entry = joined(rel, text);
        if tree::parts(&entry).is_none() {
            self.leave(entry, LeftOutReason::Name);
            return Ok(());
        }
        // Not following: what is a link is told as one, and is never opened as what it points at.
        let Ok(meta) = fs::symlink_metadata(&path) else {
            self.leave(entry, LeftOutReason::Unreadable);
            return Ok(());
        };
        let kind = meta.file_type();
        if kind.is_symlink() {
            self.link(&path, entry)
        } else if kind.is_dir() {
            if self.made(&entry, Entry::Folder)?.is_some() {
                self.sent.folders += 1;
                folders.push((path, entry));
            }
            Ok(())
        } else if kind.is_file() {
            self.file(&path, entry)
        } else {
            self.leave(entry, LeftOutReason::Special);
            Ok(())
        }
    }

    /// Makes an entry: its answer, or none where the terminal refused it and the walk goes on.
    fn made(&mut self, entry: &str, what: Entry<'_>) -> Result<Option<Option<String>>, FileError> {
        match self.control.make(self.handle, entry, what) {
            Ok(made) => Ok(Some(made)),
            Err(FileError::Refused(code)) if !stops(&code) => {
                self.leave(entry, LeftOutReason::Refused(code));
                Ok(None)
            }
            Err(why) => Err(why),
        }
    }

    fn link(&mut self, path: &Path, entry: String) -> Result<(), FileError> {
        let Ok(target) = fs::read_link(path) else {
            self.leave(entry, LeftOutReason::Unreadable);
            return Ok(());
        };
        let Some(target) = target.to_str().filter(|target| tree::is_target(target)) else {
            self.leave(entry, LeftOutReason::Name);
            return Ok(());
        };
        if self.made(&entry, Entry::Link { target })?.is_some() {
            self.sent.links += 1;
        }
        Ok(())
    }

    fn file(&mut self, path: &Path, entry: String) -> Result<(), FileError> {
        // No place is asked for a file that cannot be opened.
        let file = match open_file(path) {
            Ok(Some(file)) => file,
            Ok(None) => {
                self.leave(entry, LeftOutReason::Special);
                return Ok(());
            }
            Err(_) => {
                self.leave(entry, LeftOutReason::Unreadable);
                return Ok(());
            }
        };
        let Some(made) = self.made(&entry, Entry::File)? else {
            return Ok(());
        };
        let Some(place) = made else {
            // A terminal that makes no place for a file it made is no terminal to send bytes to.
            self.leave(entry, LeftOutReason::Refused("io".to_owned()));
            return Ok(());
        };
        let base = self.sent.bytes;
        let mut stopped = false;
        let progress = &mut *self.progress;
        let result = self.control.send_open(&place, file, &mut |offset| {
            if !progress(base + offset) {
                stopped = true;
            }
        });
        self.stopped |= stopped;
        match result {
            Ok(bytes) => {
                self.sent.bytes += bytes;
                self.sent.files += 1;
                Ok(())
            }
            Err(FileError::Refused(code)) if stops(&code) => Err(FileError::Refused(code)),
            Err(FileError::Refused(code)) => {
                let _ = self.control.finish(&place, true);
                self.leave(entry, LeftOutReason::Refused(code));
                Ok(())
            }
            // What was read of the file is a part of it: the place is given up.
            Err(FileError::Io(_)) => {
                let _ = self.control.finish(&place, true);
                self.leave(entry, LeftOutReason::Unreadable);
                Ok(())
            }
            Err(why) => Err(why),
        }
    }
}

/// `name` in the folder at `rel`.
fn joined(rel: &str, name: &str) -> String {
    if rel.is_empty() {
        name.to_owned()
    } else {
        format!("{rel}/{name}")
    }
}

/// Opens the file at `path` that is a file: not through a link (one put where the file was, since it
/// was listed, is not followed) and not waiting for a pipe or a device that stands there instead.
/// `None` where it is something else.
fn open_file(path: &Path) -> io::Result<Option<fs::File>> {
    let file = fs::OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(path)?;
    let kind = file.metadata()?.file_type();
    if kind.is_file() && !kind.is_fifo() {
        Ok(Some(file))
    } else {
        Ok(None)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[allow(unsafe_code)]
    fn a_file_is_opened_where_it_is_one_and_not_through_a_link_or_for_a_pipe() {
        let dir = std::env::temp_dir().join(format!("pencere-open-file-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).expect("a directory");
        fs::write(dir.join("file"), b"x").expect("a file");
        std::os::unix::fs::symlink(dir.join("file"), dir.join("link")).expect("a link");
        let pipe =
            std::ffi::CString::new(dir.join("pipe").to_str().expect("a path")).expect("a path");
        // SAFETY: mkfifo is given a path that is a C string.
        assert_eq!(unsafe { libc::mkfifo(pipe.as_ptr(), 0o600) }, 0);
        assert!(matches!(open_file(&dir.join("file")), Ok(Some(_))));
        // A link put where the file was is not followed: it is not opened at all.
        assert!(open_file(&dir.join("link")).is_err());
        // A pipe is not waited for.
        assert!(matches!(open_file(&dir.join("pipe")), Ok(None)));
        assert!(matches!(open_file(&dir), Ok(None)));
        let _ = fs::remove_dir_all(&dir);
    }
}
