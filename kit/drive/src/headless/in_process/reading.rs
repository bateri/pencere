//! The folders the person gave, in the program a page under the headless host speaks to
//! (specification §8.14): the test host plays the terminal that lists a real directory, a page at a
//! time, and opens its files by handle.
//!
//! The rules of a real host's are the ones kept here, by the same words: the path of the program is
//! refused, never cleaned ([`pencere_wire::tree`]); a link is listed as a link and never followed,
//! and a path that goes through one finds nothing; what cannot be read is left out, and said with the
//! last page.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::{Read as _, Seek as _, SeekFrom};
use std::path::{Path, PathBuf};

use pencere::{EntryKind, Listing, OpeningFile, Reading};
use pencere_wire::tree;

use super::InProcess;

/// How many entries a page of a listing has.
const PAGE: usize = 200;

/// One entry of a folder the person gave.
struct Item {
    path: String,
    kind: EntryKind,
    size: Option<u64>,
    target: Option<String>,
}

/// What a walk of a folder found: its entries, and what it left out with the word that says why.
type Walked = (Vec<Item>, Vec<(String, &'static str)>);

/// A folder the person gave: where it is, and how far the program has listed it.
pub(super) struct GivenFolder {
    dir: PathBuf,
    /// Every entry and what was left out, made on the first `list`.
    walked: Option<Walked>,
    /// How many entries the program has been given.
    at: usize,
    /// The handles of its files that are open.
    open: HashSet<String>,
}

impl GivenFolder {
    pub(super) fn new(dir: PathBuf) -> Self {
        Self {
            dir,
            walked: None,
            at: 0,
            open: HashSet::new(),
        }
    }
}

/// Walks `dir`: a folder before what is in it, names in order.
fn walk(root: &Path, dir: &Path, items: &mut Vec<Item>, left: &mut Vec<(String, &'static str)>) {
    let Ok(read) = fs::read_dir(dir) else {
        return;
    };
    let mut names: Vec<_> = read.flatten().collect();
    names.sort_by_key(fs::DirEntry::file_name);
    for entry in names {
        let path = entry.path();
        let Ok(relative) = path.strip_prefix(root) else {
            continue;
        };
        let Some(text) = relative.to_str() else {
            left.push((relative.to_string_lossy().into_owned(), "name"));
            continue;
        };
        let text = text.to_owned();
        if !tree::is_part(&entry.file_name().to_string_lossy()) {
            left.push((text, "name"));
            continue;
        }
        let Ok(meta) = fs::symlink_metadata(&path) else {
            left.push((text, "unreadable"));
            continue;
        };
        let kind = meta.file_type();
        if kind.is_symlink() {
            match fs::read_link(&path) {
                Ok(target) => match target.to_str() {
                    Some(target) if tree::is_target(target) => items.push(Item {
                        path: text,
                        kind: EntryKind::Link,
                        size: None,
                        target: Some(target.to_owned()),
                    }),
                    _ => left.push((text, "name")),
                },
                Err(_) => left.push((text, "unreadable")),
            }
        } else if kind.is_dir() {
            if fs::read_dir(&path).is_err() {
                left.push((text, "unreadable"));
                continue;
            }
            items.push(Item {
                path: text,
                kind: EntryKind::Folder,
                size: None,
                target: None,
            });
            walk(root, &path, items, left);
        } else if kind.is_file() {
            if fs::File::open(&path).is_err() {
                left.push((text, "unreadable"));
                continue;
            }
            items.push(Item {
                path: text,
                kind: EntryKind::File,
                size: Some(meta.len()),
                target: None,
            });
        } else {
            left.push((text, "special"));
        }
    }
}

/// The file at `path` inside `root`, found without following a link: the code of a refusal where it
/// cannot be opened.
fn find(root: &Path, path: &str) -> Result<PathBuf, &'static str> {
    let parts = tree::parts(path).ok_or("path")?;
    let mut at = root.to_owned();
    for (index, part) in parts.iter().enumerate() {
        at.push(part);
        let meta = fs::symlink_metadata(&at).map_err(|_| "gone")?;
        if meta.file_type().is_symlink() {
            return Err("link");
        }
        if index + 1 < parts.len() {
            if !meta.is_dir() {
                return Err("gone");
            }
        } else if !meta.is_file() {
            return Err("kind");
        }
    }
    Ok(at)
}

/// The files the program has open, by handle, with where they are.
#[derive(Default)]
pub(super) struct Opened {
    files: HashMap<String, (PathBuf, String)>,
    made: u64,
}

impl InProcess {
    /// The person gave a folder: the program lists it and opens its files by `handle`.
    pub(super) fn give_folder(&mut self, handle: &str, dir: PathBuf) {
        self.given.insert(handle.to_owned(), GivenFolder::new(dir));
    }

    /// The program asks for the next entries of a folder.
    pub(super) fn list(&mut self, listing: Listing) {
        let Some(folder) = self.given.get_mut(listing.folder()) else {
            return listing.refused("handle");
        };
        let (items, left) = folder.walked.get_or_insert_with(|| {
            let (mut items, mut left) = (Vec::new(), Vec::new());
            walk(&folder.dir, &folder.dir, &mut items, &mut left);
            (items, left)
        });
        let page = items
            .get(folder.at..(folder.at + PAGE).min(items.len()))
            .unwrap_or_default();
        folder.at += page.len();
        let end = folder.at >= items.len();
        let told: Vec<(&str, EntryKind, Option<u64>, Option<&str>)> = page
            .iter()
            .map(|item| {
                (
                    item.path.as_str(),
                    item.kind,
                    item.size,
                    item.target.as_deref(),
                )
            })
            .collect();
        let left: Vec<(&str, &str)> = if end {
            left.iter()
                .map(|(path, why)| (path.as_str(), *why))
                .collect()
        } else {
            Vec::new()
        };
        listing.page(&told, end, &left);
    }

    /// The program opens a file of a folder.
    pub(super) fn open_file(&mut self, opening: OpeningFile) {
        let Some(folder) = self.given.get_mut(opening.folder()) else {
            return opening.refused("handle");
        };
        let at = match find(&folder.dir, opening.path()) {
            Ok(at) => at,
            Err(code) => return opening.refused(code),
        };
        let Ok(meta) = fs::metadata(&at) else {
            return opening.refused("gone");
        };
        self.opened.made += 1;
        let handle = format!("{:032x}", 0x00f0_0000_0000_0000_u64 + self.opened.made);
        folder.open.insert(handle.clone());
        self.opened
            .files
            .insert(handle.clone(), (at, opening.folder().to_owned()));
        opening.opened(&handle, Some(meta.len()));
    }

    /// The program reads a file it opened.
    pub(super) fn read_opened(&mut self, reading: Reading) {
        let Some((at, _)) = self.opened.files.get(reading.handle()) else {
            return reading.refused("handle");
        };
        let Ok(mut file) = fs::File::open(at) else {
            return reading.refused("io");
        };
        let mut bytes = Vec::new();
        if file.seek(SeekFrom::Start(reading.offset())).is_err()
            || file.take(reading.length()).read_to_end(&mut bytes).is_err()
        {
            return reading.refused("io");
        }
        reading.bytes(bytes);
    }

    /// The program let go of a handle: of a folder, and of the files it opened; or of a file.
    pub(super) fn forgot(&mut self, handle: &str) {
        if let Some(folder) = self.given.remove(handle) {
            for open in folder.open {
                self.opened.files.remove(&open);
            }
        } else if let Some((_, folder)) = self.opened.files.remove(handle)
            && let Some(folder) = self.given.get_mut(&folder)
        {
            folder.open.remove(handle);
        }
    }

    /// The view is over: what the person gave is nothing.
    pub(super) fn end_reading(&mut self) {
        self.given.clear();
        self.opened.files.clear();
    }
}
