//! A folder the person gave the view, read by the program (specification §8.14): the host makes a
//! handle of it, and the program lists it a page at a time and opens its files, one by one, by the
//! handles the host makes of them, which it reads as it reads a file the person gave (§8.9).
//!
//! The session holds the rules and the ledger; the host that embeds it holds the folder, walks it
//! (relative to the folder it holds open, one part at a time, never following a link) and answers
//! [`Action::ListFolder`] with [`Session::folder_listed`], [`Action::OpenInFolder`] with
//! [`Session::folder_opened`]. A host may answer later: a folder that is still being written by
//! another program (the files of another view) is listed as fast as it grows.

use std::collections::{HashMap, HashSet};

use pencere_wire::message::{Left, Listed, MAX_LEFT, MAX_LISTED_BYTES};
use pencere_wire::tree::{self, Kind};

use super::files::{Handle, Saving, Use, hex};
use super::{Action, Session};
use crate::bundle::Store;
use crate::frame::{Message, is_handle};
use crate::message::{self, Forget, List, Open};
use crate::token::Entropy;

/// How many files of one folder are open at once (§8.14): the program reads one and lets it go, so a
/// seventeenth `open-file` before that is `busy`.
pub const MAX_OPEN_FILES: usize = 16;

/// How many `open`s of the view may be out, unanswered, at once.
pub const MAX_PENDING_OPENS: usize = 64;

/// What a host says of a `list` or an `open-file` it could not answer: the code the program is told.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReadError {
    /// The folder or the file is not what it was: it is gone, or it changed under the walk.
    Gone,
    /// The entry is a link, or the path goes through one: nothing is opened through a link.
    Link,
    /// The entry is not a file: it is a folder, or another kind of thing.
    Kind,
    /// Any other failure.
    Io,
}

impl ReadError {
    /// The code the program is told (`code` of a `listed` or an `opened-file`).
    #[must_use]
    pub fn code(self) -> &'static str {
        match self {
            Self::Gone => "gone",
            Self::Link => "link",
            Self::Kind => "kind",
            Self::Io => "io",
        }
    }
}

/// A page of the entries of a folder, as the host gives it ([`Session::folder_listed`]).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct FolderPage {
    /// The entries, in the order the host found them. The payload they make is held to
    /// [`MAX_LISTED_BYTES`], which the host is told in [`Action::ListFolder`].
    pub entries: Vec<Listed>,
    /// The listing is at its end: nothing more will come.
    pub end: bool,
    /// What the folder has that did not come, said with the last page (at most [`MAX_LEFT`]).
    pub left: Vec<Left>,
}

/// What the session holds of a folder the person gave.
#[derive(Default)]
pub(super) struct Reading {
    /// The `list` that has not been answered.
    list: Option<u32>,
    /// The files opened of it, by handle.
    opened: HashSet<String>,
    /// Whether the last page said the end: another `list` is answered with the end again.
    ended: bool,
    /// What pages before the last had that the rule refused (a kind it does not know, a link's
    /// target it does not take): said with the last page, as the folder's own `left` is.
    dropped: Vec<Left>,
}

impl Reading {
    /// What a page says of what the folder left out: nothing before the last page, and with it what
    /// the host said, what the pages before it left out by the rule, and what this one did (at most
    /// [`MAX_LEFT`] in all).
    fn left_with(&mut self, said: Vec<Left>, dropped: Vec<Left>, end: bool) -> Vec<Left> {
        self.dropped.extend(dropped);
        self.dropped.truncate(MAX_LEFT);
        if !end {
            return Vec::new();
        }
        let mut left = said;
        left.extend(std::mem::take(&mut self.dropped));
        left.truncate(MAX_LEFT);
        left
    }
}

/// An entry the folder left out that the terminal may say: the path of the rule of §8.12 (or none,
/// for the folder's own entries that could not be listed), and a reason of one word.
pub(super) fn left_is_sound(left: &Left) -> bool {
    (left.path.is_empty() || tree::parts(&left.path).is_some())
        && !left.reason.is_empty()
        && left.reason.len() <= 32
        && left
            .reason
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'_')
}

/// A `list` the host has not answered.
pub(super) struct Listing {
    id: u32,
    folder: String,
}

/// An `open-file` the host has not answered.
pub(super) struct Opening {
    id: u32,
    folder: String,
    file: String,
}

/// What a view that reads folders holds, kept in [`super::files::Files`].
#[derive(Default)]
pub(super) struct Readings {
    pub(super) folders: HashMap<String, Reading>,
    pub(super) lists: Vec<Listing>,
    pub(super) opens: Vec<Opening>,
}

impl Readings {
    /// The handles the session holds for reading, the folders' and the files opened in them.
    pub(super) fn held(&self) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        for (folder, reading) in &self.folders {
            out.push(folder.clone());
            out.extend(reading.opened.iter().cloned());
        }
        // A file the embedder was asked to open and has not answered for is the embedder's already.
        out.extend(self.opens.iter().map(|open| open.file.clone()));
        out
    }
}

impl<S: Store, E: Entropy> Session<S, E> {
    /// Sets whether the host makes a handle of a folder the person gave, for the program to list and
    /// open (`folder-read`, §8.14), which it does not unless told: one that does lists `folder-read`
    /// in the `features` of its `welcome`s from now on, and a `list`, an `open-file` or a `forget` that
    /// comes without it is ignored.
    pub fn offer_folder_read(&mut self, offer: bool) {
        self.folder_read = offer;
    }

    /// The person gave the view that runs a folder (a drop, a paste): the session makes it a handle,
    /// which the terminal hands the view with the folder's name and by which the program lists it
    /// and opens its files (§8.14). `None` when the host does not offer it
    /// ([`Session::offer_folder_read`]) or no view that has files runs.
    pub fn grant_folder(&mut self) -> Option<String> {
        if !self.folder_read {
            return None;
        }
        self.files()?;
        let handle = hex(&self.entropy.token_bytes());
        let files = self.files_mut()?;
        files.handles.insert(
            handle.clone(),
            Handle {
                usage: Use::Given,
                saving: Saving::Open {
                    next: 0,
                    written: false,
                },
                parent: None,
                out: 0,
            },
        );
        files
            .reading
            .folders
            .insert(handle.clone(), Reading::default());
        Some(handle)
    }

    // ---- list ---------------------------------------------------------------------

    pub(super) fn on_list(&mut self, message: &Message) {
        if !self.folder_read {
            self.ignored();
            return;
        }
        let Some(list) = crate::json::from_object::<List>(&message.payload) else {
            self.ignored();
            return;
        };
        let id = message.id;
        let refusal = match self.files() {
            None => Some("handle"),
            Some(files) => match files.reading.folders.get(&list.handle) {
                Some(reading) if is_handle(&list.handle) => {
                    if reading.list.is_some() {
                        Some("busy")
                    } else {
                        None
                    }
                }
                _ => Some("handle"),
            },
        };
        if let Some(code) = refusal {
            return self.listed(id, Err(code));
        }
        let ended = self
            .files()
            .and_then(|files| files.reading.folders.get(&list.handle))
            .is_some_and(|reading| reading.ended);
        if ended {
            return self.listed(id, Ok((&[], true, &[])));
        }
        if let Some(files) = self.files_mut() {
            if let Some(reading) = files.reading.folders.get_mut(&list.handle) {
                reading.list = Some(id);
            }
            files.reading.lists.push(Listing {
                id,
                folder: list.handle.clone(),
            });
        }
        self.actions.push(Action::ListFolder {
            list: id,
            folder: list.handle,
            budget: MAX_LISTED_BYTES,
        });
    }

    /// What came of the [`Action::ListFolder`] whose `list` this is: the next page, or why there is
    /// none. A page that breaks the rules (an entry whose path the rule of §8.12 refuses, a link
    /// without a target, more bytes than the budget) is an `io` of the host, not a page: the entries
    /// that are not entries are dropped, and a page that is still too long is refused. A result for
    /// a list that is not out (the folder was forgotten, the view ended) is ignored. What the rule
    /// refuses of a page is left out and said with the last page (`left`), and a page that is not
    /// the last and has none left is an `io`.
    pub fn folder_listed(&mut self, list: u32, result: Result<FolderPage, ReadError>) {
        let Some(files) = self.files_mut() else {
            self.ignored();
            return;
        };
        let Some(index) = files.reading.lists.iter().position(|l| l.id == list) else {
            self.ignored();
            return;
        };
        let pending = files.reading.lists.remove(index);
        let mut finished = false;
        let answer = match result.map_err(ReadError::code) {
            Err(code) => Err(code),
            Ok(page) => {
                let mut entries: Vec<Listed> = Vec::with_capacity(page.entries.len());
                let mut dropped: Vec<Left> = Vec::new();
                for entry in page.entries {
                    match sound(entry) {
                        Ok(entry) => entries.push(entry),
                        Err(Some(left)) => dropped.push(left),
                        Err(None) => {}
                    }
                }
                // A page that is not the last has an entry: the host that has none to give says `io`.
                if entries.is_empty() && !page.end {
                    Err("io")
                } else {
                    let said: Vec<Left> = page.left.into_iter().filter(left_is_sound).collect();
                    let left = self
                        .files_mut()
                        .and_then(|files| files.reading.folders.get_mut(&pending.folder))
                        .map(|reading| reading.left_with(said, dropped, page.end))
                        .unwrap_or_default();
                    let payload = message::listed(&entries, page.end, &left);
                    if payload.len() > MAX_LISTED_BYTES {
                        Err("io")
                    } else {
                        finished = page.end;
                        Ok(payload)
                    }
                }
            }
        };
        if let Some(reading) = self
            .files_mut()
            .and_then(|files| files.reading.folders.get_mut(&pending.folder))
        {
            reading.list = None;
            reading.ended |= finished;
        }
        match answer {
            Ok(payload) => self.send("listed", Some(list), &payload),
            Err(code) => self.send("listed", Some(list), &message::listed_failed(code)),
        };
    }

    fn listed(&mut self, re: u32, result: Result<(&[Listed], bool, &[Left]), &str>) {
        let payload = match result {
            Ok((entries, end, left)) => message::listed(entries, end, left),
            Err(code) => message::listed_failed(code),
        };
        self.send("listed", Some(re), &payload);
    }

    // ---- open ---------------------------------------------------------------------

    pub(super) fn on_open_file(&mut self, message: &Message) {
        if !self.folder_read {
            self.ignored();
            return;
        }
        let Some(open) = crate::json::from_object::<Open>(&message.payload) else {
            self.ignored();
            return;
        };
        let id = message.id;
        let parts = match self.check_open(&open) {
            Ok(parts) => parts,
            Err(code) => return self.opened(id, Err(code)),
        };
        let file = hex(&self.entropy.token_bytes());
        if let Some(files) = self.files_mut() {
            files.reading.opens.push(Opening {
                id,
                folder: open.handle.clone(),
                file: file.clone(),
            });
        }
        self.actions.push(Action::OpenInFolder {
            open: id,
            folder: open.handle,
            parts,
            file,
        });
    }

    fn check_open(&self, open: &Open) -> Result<Vec<String>, &'static str> {
        let files = self.files().ok_or("handle")?;
        let reading = files
            .reading
            .folders
            .get(&open.handle)
            .filter(|_| is_handle(&open.handle))
            .ok_or("handle")?;
        let parts = tree::parts(&open.path).ok_or("path")?;
        let pending = files
            .reading
            .opens
            .iter()
            .filter(|o| o.folder == open.handle)
            .count();
        if files.reading.opens.len() >= MAX_PENDING_OPENS
            || reading.opened.len() + pending >= MAX_OPEN_FILES
        {
            return Err("busy");
        }
        Ok(parts.into_iter().map(str::to_owned).collect())
    }

    /// What came of the [`Action::OpenInFolder`] whose `open-file` this is: the file is open, with its
    /// length where the host knows it (not of a file that is still being written: a `read` of it
    /// past its end then answers with no bytes), or why it is not. A result for an open that is not
    /// out is ignored.
    pub fn folder_opened(&mut self, open: u32, result: Result<Option<u64>, ReadError>) {
        let Some(files) = self.files_mut() else {
            self.ignored();
            return;
        };
        let Some(index) = files.reading.opens.iter().position(|o| o.id == open) else {
            self.ignored();
            return;
        };
        let pending = files.reading.opens.remove(index);
        match result {
            Ok(size) => {
                files.handles.insert(
                    pending.file.clone(),
                    Handle {
                        usage: Use::Read {
                            size: size.unwrap_or(u64::MAX),
                            carried: false,
                        },
                        saving: Saving::Open {
                            next: 0,
                            written: false,
                        },
                        parent: Some(pending.folder.clone()),
                        out: 0,
                    },
                );
                if let Some(reading) = files.reading.folders.get_mut(&pending.folder) {
                    reading.opened.insert(pending.file.clone());
                }
                self.opened(open, Ok((&pending.file, size)));
            }
            Err(error) => self.opened(open, Err(error.code())),
        }
    }

    fn opened(&mut self, re: u32, result: Result<(&str, Option<u64>), &str>) {
        let payload = match result {
            Ok((handle, size)) => message::opened(handle, size),
            Err(code) => message::opened_failed(code),
        };
        self.send("opened-file", Some(re), &payload);
    }

    // ---- forget -------------------------------------------------------------------

    pub(super) fn on_forget(&mut self, message: &Message) {
        if !self.folder_read {
            self.ignored();
            return;
        }
        let Some(forget) = crate::json::from_object::<Forget>(&message.payload) else {
            self.ignored();
            return;
        };
        if !is_handle(&forget.handle) {
            self.ignored();
            return;
        }
        self.let_go(&forget.handle);
    }

    /// The program lets go of `handle`: a folder it listed (and the files it opened of it), a file it
    /// opened, or a file the person gave. A `list` or an `open-file` of it that is out is answered
    /// `handle`; the host is told to let go of what it holds ([`Action::LetGo`]).
    fn let_go(&mut self, handle: &str) {
        let Some(files) = self.files_mut() else {
            self.ignored();
            return;
        };
        let held = files
            .handles
            .get(handle)
            .map(|h| (h.usage, h.parent.clone()));
        let mut gone: Vec<String> = Vec::new();
        match held {
            Some((Use::Given, _)) => {
                if let Some(reading) = files.reading.folders.remove(handle) {
                    gone.extend(reading.opened);
                }
                gone.push(handle.to_owned());
            }
            Some((Use::Read { .. }, parent)) => {
                if let Some(reading) = parent
                    .as_deref()
                    .and_then(|folder| files.reading.folders.get_mut(folder))
                {
                    reading.opened.remove(handle);
                }
                gone.push(handle.to_owned());
            }
            _ => {
                self.ignored();
                return;
            }
        }
        for each in &gone {
            files.handles.remove(each);
        }
        // What is out for a folder or a file that is let go of is answered: nobody waits for ever.
        let mut lists: Vec<u32> = Vec::new();
        files.reading.lists.retain(|l| {
            let wanted = gone.contains(&l.folder);
            if wanted {
                lists.push(l.id);
            }
            !wanted
        });
        let mut opens: Vec<u32> = Vec::new();
        let mut unopened: Vec<String> = Vec::new();
        files.reading.opens.retain(|o| {
            let wanted = gone.contains(&o.folder);
            if wanted {
                opens.push(o.id);
                unopened.push(o.file.clone());
            }
            !wanted
        });
        // The file the embedder was asked to open and may have opened is let go of too: the answer
        // that would have named it is ignored from now on.
        gone.extend(unopened);
        let mut reads: Vec<u32> = Vec::new();
        files.reads.retain(|(id, _, handle)| {
            let wanted = gone.contains(handle);
            if wanted {
                reads.push(*id);
            }
            !wanted
        });
        for id in lists {
            self.listed(id, Err("handle"));
        }
        for id in opens {
            self.opened(id, Err("handle"));
        }
        for id in reads {
            self.data(id, Err("handle"));
        }
        // A `stage` that is out for a file let go of is taken back, as the program would take it back
        // itself, and told `cancelled`.
        for each in &gone {
            while self
                .files()
                .is_some_and(|files| files.transfers.iter().any(|t| t.handle == *each))
            {
                self.cancel_transfer_of(each);
            }
        }
        self.actions.push(Action::LetGo { handles: gone });
    }
}

/// An entry of a page that the rule of §8.12 accepts as one: its path, a kind it knows, a size only
/// for a file and a target only (and always) for a link. One it does not accept is left out, said
/// with its path when the path is one the rule takes (`special` for a kind it does not know, `name`
/// for a link's target it does not take); an entry whose own path breaks the rule cannot be said.
fn sound(entry: Listed) -> Result<Listed, Option<Left>> {
    if tree::parts(&entry.path).is_none() {
        return Err(None);
    }
    let left = |reason: &str| {
        Err(Some(Left {
            path: entry.path.clone(),
            reason: reason.to_owned(),
        }))
    };
    let Some(kind) = Kind::of(&entry.kind) else {
        return left("special");
    };
    let size = (kind == Kind::File).then_some(entry.size).flatten();
    let target = match (kind, entry.target.as_deref()) {
        (Kind::Link, Some(target)) if tree::is_target(target) => entry.target.clone(),
        (Kind::Link, _) => return left("name"),
        _ => None,
    };
    Ok(Listed {
        path: entry.path,
        kind: entry.kind,
        size,
        target,
    })
}
