//! A folder the person let a drag go on (specification §8.12): the place the host makes of it, and
//! the places it makes under it for each file, folder and link the program says the tree has.
//!
//! The place of a folder is a handle, as the place of a file is ([`Session::grant_dropped_folder`]).
//! The program asks for each entry under it with a `make`, by a path of parts the session holds to
//! the rule of [`pencere_wire::tree`]; a file's answer is a handle of its own, an ordinary place to
//! write ([`files`](super::files)) that belongs to the folder, whose writes and fetches are the
//! ones of §8.10 and §8.11. The program ends the folder with a `finish`. The session rules on all of
//! it and does none of the I/O: it asks the terminal to make an entry ([`Action::MakeEntry`]), to
//! give the folder its name ([`Action::FinishFolder`]) and to throw it away
//! ([`Action::AbortFolder`]), and is told what came of each ([`Session::entry_made`],
//! [`Session::folder_finished`]).
//!
//! A folder is built where the person cannot see it and is given its name in one step, and only
//! when the program has said it is whole: whatever stops it (the person gives it up, the view ends,
//! the disk is full) leaves nothing. A file of it that the program could not send is given up on its
//! own (`finish` with `cancel`) and is missing from the folder; the rest lands.

use std::collections::HashSet;
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};

use pencere_wire::tree::{self, Kind};

use super::files::{FileError, Handle, Saving, Use, hex, is_open};
use super::{Action, Dropped, Session, ViewId};
use crate::bundle::Store;
use crate::frame::{Message, is_handle};
use crate::message::{self, Finish, Make};
use crate::token::Entropy;

/// The most places for files of one folder that may be open at once (specification §8.12): a place
/// is open from the `made` that gives its handle to the last `write` or the end of the `fetch`.
/// One more is answered `busy`.
pub const MAX_OPEN_PLACES: usize = 8;

/// The most `make`s of a view that the terminal may have unanswered at once (specification §8.12):
/// the session holds each until the terminal says what came of it, so the program cannot ask
/// faster than the terminal answers without end. One more is answered `busy`.
pub const MAX_PENDING_MAKES: usize = 64;

/// What the terminal is asked to make of one entry of a folder ([`Action::MakeEntry`]).
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum Entry {
    /// A file, whose bytes arrive by `handle`: the writes and fetches of it belong to the path.
    File {
        /// The handle of the place, 32 lowercase hex digits, the session's own.
        handle: String,
    },
    /// A folder.
    Folder,
    /// A link that points at `target`, which the terminal never reads or follows.
    Link {
        /// What the program says the link points at ([`pencere_wire::tree::is_target`]).
        target: String,
    },
}

/// Why the terminal did not make an entry (the codes of `made` that are the terminal's to give,
/// specification §8.12).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum EntryError {
    /// Something that is not a folder is at a part of the path that has to be one, or at the path
    /// of a folder.
    Exists,
    /// A part of the path is a link: nothing is made beneath a link, and none is followed.
    Link,
    /// The terminal cannot make an entry of this kind (a link, on a disk that has none).
    Unsupported,
    /// The folder has no room.
    Space,
    /// Any other failure.
    Io,
}

impl EntryError {
    fn code(self) -> &'static str {
        match self {
            Self::Exists => "exists",
            Self::Link => "link",
            Self::Unsupported => "kind",
            Self::Space => "space",
            Self::Io => "io",
        }
    }
}

/// Where a folder stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum FolderState {
    /// Entries are asked for.
    Open,
    /// The program said the folder is whole (`finish` `id`); the terminal gives it its name once
    /// the writes that are out have been written (`asked`: it has been asked to).
    Finishing { finish: u32, asked: bool },
    /// The folder has its name, and the program has been told.
    Ended,
    /// Something stopped the folder, and the program is told so by its code (`space`, `io`): what
    /// was built is thrown away.
    Failed(&'static str),
    /// The person or the program gave the folder up: what was built is thrown away.
    GivenUp,
    /// The folder was given up after the terminal was asked to give it its name (`finish` is the
    /// program's, not answered yet): the terminal is told to throw the folder away, but may have
    /// named it before it heard, so the program is told what the terminal says came of the name.
    GivingUp { finish: u32 },
}

/// A folder the program writes a tree into.
pub(super) struct Folder {
    pub(super) state: FolderState,
    /// The paths that landed as links, whose parts joined with `/`, each held as eight bytes of
    /// its hash, not as the path (which may be a kilobyte): nothing is made beneath one. A hash
    /// that agrees by chance refuses a path as beneath a link, which only the program that
    /// found it suffers; what the terminal finds on the disk stands whatever is held here.
    links: HashSet<u64>,
    /// The places of its files the session holds (those not forgotten, [`Session::settle`]).
    pub(super) places: HashSet<String>,
    /// How many of them are open: written to or fetched into still ([`MAX_OPEN_PLACES`]).
    pub(super) open: usize,
    /// How many writes of those places the terminal has not answered.
    pub(super) writing: usize,
    /// What the program said it could not send, when it finished the folder (§8.12).
    left: Vec<message::Left>,
}

impl Folder {
    fn new() -> Self {
        Self {
            state: FolderState::Open,
            links: HashSet::new(),
            places: HashSet::new(),
            open: 0,
            writing: 0,
            left: Vec::new(),
        }
    }

    /// How many link names are held.
    pub(super) fn links_held(&self) -> usize {
        self.links.len()
    }

    /// What is held of a folder that is over: its state alone, which answers what the program
    /// still says of it.
    fn release(&mut self) {
        self.links = HashSet::new();
    }
}

/// Whether a folder was being given up when the terminal answered (see [`FolderState::GivingUp`]).
fn f_given_up(state: FolderState) -> bool {
    matches!(state, FolderState::GivingUp { .. })
}

/// How a path of a link is held.
fn link_key(path: &str) -> u64 {
    let mut hasher = DefaultHasher::new();
    path.hash(&mut hasher);
    hasher.finish()
}

/// A `make` the terminal has not answered.
pub(super) struct Making {
    /// The id of the program's `make`.
    id: u32,
    folder: String,
    /// The parts of the path, as they were said.
    parts: Vec<String>,
    kind: Kind,
    /// The handle made for a file, which is gone again if the terminal does not make the entry.
    child: Option<String>,
}

impl<S: Store, E: Entropy> Session<S, E> {
    /// Sets whether the host makes a place of a folder for the program to write a tree into
    /// (`folder-write`, §8.12), which it does not unless told: one that does lists
    /// `folder-write` in the `features` of its `welcome`s from now on, and a `make` or a `finish`
    /// that comes without it is ignored.
    pub fn offer_folder_write(&mut self, offer: bool) {
        self.folder_write = offer;
    }

    /// An application the person let a drag out of the view go on asks for the **folder** of the name
    /// `name` that the view said the element carries (specification §8.12): the session makes a
    /// place of it, a handle by which the program makes the folder's entries, and hands it back
    /// with the name the terminal gives the folder. `view` is [`Session::view_id`] as it was when
    /// the drag began, as for [`Session::grant_dropped`].
    ///
    /// The name is held to the rule of a file's ([`pencere_wire::carry::file_name`]): one part, no
    /// dot or space at its start. That is only the folder's own name, which nobody saw; what is
    /// inside it keeps the names the program says, a leading dot included (`.git`).
    ///
    /// `None` too when the host does not offer folders ([`Session::offer_folder_write`]), when no
    /// view that has files runs, or when nothing is left of the name.
    pub fn grant_dropped_folder(&mut self, view: ViewId, name: &str) -> Option<Dropped> {
        if !self.folder_write || self.view_id() != Some(view) {
            return None;
        }
        let name = pencere_wire::carry::file_name(name)?;
        self.files()?;
        let handle = hex(&self.entropy.token_bytes());
        let files = self.files_mut()?;
        files.handles.insert(
            handle.clone(),
            Handle {
                usage: Use::Folder,
                saving: Saving::Open {
                    next: 0,
                    written: false,
                },
                parent: None,
                out: 0,
            },
        );
        files.folders.insert(handle.clone(), Folder::new());
        Some(Dropped { handle, name })
    }

    // ---- make -------------------------------------------------------------------

    pub(super) fn on_make(&mut self, message: &Message) {
        if !self.folder_write {
            self.ignored();
            return;
        }
        let Some(make) = crate::json::from_object::<Make>(&message.payload) else {
            self.ignored();
            return;
        };
        let id = message.id;
        let entry = match self.check_make(&make) {
            Ok(entry) => entry,
            Err(code) => return self.made(id, Err(code)),
        };
        let (parts, kind, target) = entry;
        let (child, entry) = match kind {
            Kind::File => {
                let handle = hex(&self.entropy.token_bytes());
                if let Some(files) = self.files_mut() {
                    files.handles.insert(
                        handle.clone(),
                        Handle {
                            usage: Use::Save,
                            saving: Saving::Open {
                                next: 0,
                                written: false,
                            },
                            parent: Some(make.handle.clone()),
                            out: 0,
                        },
                    );
                    if let Some(folder) = files.folders.get_mut(&make.handle) {
                        folder.places.insert(handle.clone());
                        folder.open = folder.open.saturating_add(1);
                    }
                }
                (Some(handle.clone()), Entry::File { handle })
            }
            Kind::Folder => (None, Entry::Folder),
            Kind::Link => (None, Entry::Link { target }),
        };
        if let Some(files) = self.files_mut() {
            files.makes.push(Making {
                id,
                folder: make.handle.clone(),
                parts: parts.clone(),
                kind,
                child,
            });
        }
        self.actions.push(Action::MakeEntry {
            make: id,
            folder: make.handle,
            parts,
            entry,
        });
    }

    /// What of a `make` the session itself refuses, by the code: the parts of its path, its kind and
    /// the target of a link (empty for the others).
    fn check_make(&self, make: &Make) -> Result<(Vec<String>, Kind, String), &'static str> {
        let Some(files) = self.files() else {
            return Err("handle");
        };
        let folder = files
            .folders
            .get(&make.handle)
            .filter(|folder| folder.state == FolderState::Open && is_handle(&make.handle))
            .ok_or("handle")?;
        let kind = Kind::of(&make.kind).ok_or("kind")?;
        let parts = tree::parts(&make.path).ok_or("path")?;
        let target = match (kind, make.target.as_deref()) {
            (Kind::Link, Some(target)) if tree::is_target(target) => target.to_owned(),
            (Kind::Link, _) => return Err("path"),
            _ => String::new(),
        };
        // Nothing is made beneath a link the folder holds by that name; that a link of another
        // spelling (a disk that does not tell `Link` from `link`) is followed is the terminal's to
        // stop, which never follows one.
        let mut prefix = String::new();
        for part in parts.iter().take(parts.len().saturating_sub(1)) {
            if !prefix.is_empty() {
                prefix.push('/');
            }
            prefix.push_str(part);
            if folder.links.contains(&link_key(&prefix)) {
                return Err("link");
            }
        }
        if files.makes.len() >= MAX_PENDING_MAKES
            || (kind == Kind::File && folder.open >= MAX_OPEN_PLACES)
        {
            return Err("busy");
        }
        Ok((parts.into_iter().map(str::to_owned).collect(), kind, target))
    }

    /// What came of the [`Action::MakeEntry`] whose `make` this is. A result for a make that is not
    /// out (its view has ended) is ignored; one for a folder that is no longer open is answered
    /// `handle`, and what was made of it is thrown away with the folder.
    ///
    /// `Ok(Some(name))` says the entry landed under another last part of its path than the program
    /// said, as the terminal gives a file or a link whose name is taken the next free one
    /// (`name 2`); `Ok(None)`, that it landed under the name asked. A link is held by the path it
    /// landed at, and nothing is made beneath it.
    pub fn entry_made(&mut self, make: u32, result: Result<Option<String>, EntryError>) {
        let Some(files) = self.files_mut() else {
            self.ignored();
            return;
        };
        let Some(index) = files.makes.iter().position(|m| m.id == make) else {
            self.ignored();
            return;
        };
        let making = files.makes.remove(index);
        let open = files
            .folders
            .get(&making.folder)
            .is_some_and(|folder| folder.state == FolderState::Open);
        if (!open || result.is_err())
            && let Some(child) = &making.child
        {
            files.drop_place(&making.folder, child);
        }
        if !open {
            return self.made(make, Err("handle"));
        }
        match result {
            Ok(landed) => {
                if making.kind == Kind::Link
                    && let Some(folder) = self
                        .files_mut()
                        .and_then(|files| files.folders.get_mut(&making.folder))
                {
                    let mut parts = making.parts;
                    if let (Some(last), Some(landed)) = (parts.last_mut(), landed) {
                        *last = landed;
                    }
                    folder.links.insert(link_key(&parts.join("/")));
                }
                self.made(make, Ok(making.child.as_deref()));
            }
            Err(error) => {
                if error == EntryError::Space {
                    self.stop_folder(&making.folder, "space");
                }
                self.made(make, Err(error.code()));
            }
        }
    }

    fn made(&mut self, re: u32, result: Result<Option<&str>, &str>) {
        let payload = match result {
            Ok(Some(handle)) => message::made_file(handle),
            Ok(None) => message::made(),
            Err(code) => message::made_failed(code),
        };
        self.send("made", Some(re), &payload);
    }

    // ---- finish -----------------------------------------------------------------

    pub(super) fn on_finish(&mut self, message: &Message) {
        if !self.folder_write {
            self.ignored();
            return;
        }
        let Some(finish) = crate::json::from_object::<Finish>(&message.payload) else {
            self.ignored();
            return;
        };
        let id = message.id;
        let usage = self
            .files()
            .and_then(|files| files.handles.get(&finish.handle))
            .filter(|_| is_handle(&finish.handle))
            .map(|h| (h.usage, h.parent.is_some()));
        match usage {
            Some((Use::Folder, _)) => self.finish_folder(id, &finish),
            Some((Use::Save, true)) if finish.cancel => self.cancel_place(id, &finish.handle),
            _ => self.finished(id, Some("handle")),
        }
    }

    fn finish_folder(&mut self, id: u32, finish: &Finish) {
        let state = self
            .files()
            .and_then(|files| files.folders.get(&finish.handle))
            .map(|folder| folder.state);
        match (state, finish.cancel) {
            (Some(FolderState::Open), true) => {
                self.give_up_folder(&finish.handle);
                self.finished(id, Some("cancelled"));
            }
            (Some(FolderState::Open), false) => {
                let waiting = self
                    .files()
                    .is_some_and(|files| files.makes.iter().any(|m| m.folder == finish.handle));
                if waiting {
                    return self.finished(id, Some("busy"));
                }
                // What the program did not finish is not part of the folder.
                self.give_up_children(&finish.handle);
                if let Some(folder) = self
                    .files_mut()
                    .and_then(|files| files.folders.get_mut(&finish.handle))
                {
                    folder.state = FolderState::Finishing {
                        finish: id,
                        asked: false,
                    };
                    // What the terminal says of what was left out is by the rule of §8.12: a path it
                    // accepts and a reason of one word.
                    folder.left = finish
                        .left
                        .iter()
                        .filter(|left| super::reading::left_is_sound(left))
                        .cloned()
                        .collect();
                }
                self.pump_folder(&finish.handle);
            }
            (Some(FolderState::Failed(code)), _) => self.finished(id, Some(code)),
            (Some(FolderState::GivenUp), _) => self.finished(id, Some("cancelled")),
            _ => self.finished(id, Some("handle")),
        }
    }

    /// The program gives up the place it made for one file of a folder: what was written is thrown
    /// away and the file is missing from the folder.
    fn cancel_place(&mut self, id: u32, handle: &str) {
        let state = self
            .files()
            .and_then(|files| files.handles.get(handle))
            .map(|h| h.saving);
        match state {
            Some(Saving::Open { .. } | Saving::Fetching) => {
                self.give_up_child(handle);
                self.finished(id, Some("cancelled"));
            }
            _ => self.finished(id, Some("handle")),
        }
    }

    /// Asks the terminal to give a folder that is `Finishing` its name once the writes of its files
    /// that are out have been written.
    pub(super) fn pump_folder(&mut self, folder: &str) {
        let Some(files) = self.files() else {
            return;
        };
        let Some(FolderState::Finishing {
            finish,
            asked: false,
        }) = files.folders.get(folder).map(|f| f.state)
        else {
            return;
        };
        if files.folders.get(folder).is_some_and(|f| f.writing > 0) {
            return;
        }
        if let Some(f) = self
            .files_mut()
            .and_then(|files| files.folders.get_mut(folder))
        {
            f.state = FolderState::Finishing {
                finish,
                asked: true,
            };
        }
        let left = self
            .files()
            .and_then(|files| files.folders.get(folder))
            .map(|f| f.left.clone())
            .unwrap_or_default();
        self.actions.push(Action::FinishFolder {
            finish,
            folder: folder.to_owned(),
            left,
        });
    }

    /// What came of the [`Action::FinishFolder`] whose `finish` this is: the folder has its name, or
    /// it did not get it and why (what was built is gone then, as the terminal throws it away). The
    /// program is told. A result for a folder that is not being finished is ignored.
    pub fn folder_finished(&mut self, finish: u32, result: Result<(), FileError>) {
        let Some(folder) = self.files().and_then(|files| {
            files
                .folders
                .iter()
                .find(|(_, f)| {
                    matches!(
                        f.state,
                        FolderState::Finishing { finish: id, .. } | FolderState::GivingUp { finish: id }
                            if id == finish
                    )
                })
                .map(|(handle, f)| (handle.clone(), f_given_up(f.state)))
        }) else {
            self.ignored();
            return;
        };
        let (folder, given_up) = folder;
        let state = match result {
            Ok(()) => FolderState::Ended,
            Err(FileError::Space) => FolderState::Failed("space"),
            // The folder was given up and the terminal did not name it: that is what the program
            // is told, as the person's giving up is not a failure of the disk.
            Err(_) if given_up => FolderState::GivenUp,
            Err(_) => FolderState::Failed("io"),
        };
        if let Some(f) = self
            .files_mut()
            .and_then(|files| files.folders.get_mut(&folder))
        {
            f.state = state;
            f.release();
        }
        match state {
            FolderState::Failed(code) => self.finished(finish, Some(code)),
            FolderState::GivenUp => self.finished(finish, Some("cancelled")),
            _ => self.finished(finish, None),
        }
    }

    fn finished(&mut self, re: u32, code: Option<&str>) {
        self.send("finished", Some(re), &message::finished(code));
    }

    // ---- ending a folder ----------------------------------------------------------

    /// The person (or the terminal, giving up on the folder) gave the folder up: every place under
    /// it is given up, and what was built is thrown away. A folder that has its name, has failed or
    /// was given up is left as it is. A `finish` that was out and has not been passed to the terminal
    /// is answered `cancelled`; one the terminal was asked to act on is answered by what the
    /// terminal says of it ([`Session::folder_finished`]), for it may have named the folder before
    /// it heard.
    pub(super) fn give_up_folder(&mut self, folder: &str) {
        let state = self
            .files()
            .and_then(|files| files.folders.get(folder))
            .map(|f| f.state);
        match state {
            Some(FolderState::Open) => self.end_folder(folder, FolderState::GivenUp),
            Some(FolderState::Finishing {
                finish,
                asked: false,
            }) => {
                self.end_folder(folder, FolderState::GivenUp);
                self.finished(finish, Some("cancelled"));
            }
            Some(FolderState::Finishing {
                finish,
                asked: true,
            }) => self.end_folder(folder, FolderState::GivingUp { finish }),
            _ => {}
        }
    }

    /// Something stopped the folder, as the disk filling does: the program is told by `code`
    /// (`space`) at its next `make` (`handle`) or its `finish` (the code), and what was built is
    /// thrown away.
    pub(super) fn stop_folder(&mut self, folder: &str, code: &'static str) {
        let state = self
            .files()
            .and_then(|files| files.folders.get(folder))
            .map(|f| f.state);
        let Some(state @ (FolderState::Open | FolderState::Finishing { .. })) = state else {
            return;
        };
        self.end_folder(folder, FolderState::Failed(code));
        if let FolderState::Finishing { finish, .. } = state {
            self.finished(finish, Some(code));
        }
    }

    fn end_folder(&mut self, folder: &str, state: FolderState) {
        if let Some(f) = self
            .files_mut()
            .and_then(|files| files.folders.get_mut(folder))
        {
            f.state = state;
            f.release();
        }
        self.give_up_children(folder);
        self.actions.push(Action::AbortFolder {
            folder: folder.to_owned(),
        });
    }

    /// Gives up every place of a folder that is not over: what was written to it is thrown away,
    /// and what the program sends for it is answered `handle`.
    fn give_up_children(&mut self, folder: &str) {
        let children: Vec<String> = self
            .files()
            .and_then(|files| files.folders.get(folder))
            .map(|f| f.places.iter().cloned().collect())
            .unwrap_or_default();
        for child in children {
            self.give_up_child(&child);
        }
    }

    /// Gives up one place of a folder that is not over: a `write` of it is answered `handle` from
    /// here, a `fetch` that is out is taken back (the program is told `cancelled`), and what was
    /// written is thrown away. The place is forgotten once nothing of it is out.
    fn give_up_child(&mut self, handle: &str) {
        let Some(h) = self.files().and_then(|files| files.handles.get(handle)) else {
            return;
        };
        let written = match h.saving {
            Saving::Open { written, .. } => written,
            Saving::Fetching => false,
            Saving::Ended | Saving::Failed | Saving::GivenUp => return,
        };
        if let Some(files) = self.files_mut() {
            files.transition(handle, Saving::GivenUp);
        }
        self.cancel_transfer_of(handle);
        if written {
            self.actions.push(Action::AbortWrite {
                handle: handle.to_owned(),
            });
        }
        self.settle(handle);
    }
}

impl super::files::Files {
    /// Takes the place of a file that was never made (the terminal did not make it, or the folder
    /// ended first) out of what is held.
    pub(super) fn drop_place(&mut self, folder: &str, handle: &str) {
        let open = self
            .handles
            .remove(handle)
            .is_some_and(|h| is_open(h.saving));
        if let Some(f) = self.folders.get_mut(folder) {
            f.places.remove(handle);
            if open {
                f.open = f.open.saturating_sub(1);
            }
        }
    }

    /// The folders that were left unfinished, whose built tree the terminal is to throw away.
    pub(super) fn unfinished_folders(&self) -> Vec<String> {
        let mut out: Vec<String> = self
            .folders
            .iter()
            .filter(|(_, f)| matches!(f.state, FolderState::Open | FolderState::Finishing { .. }))
            .map(|(handle, _)| handle.clone())
            .collect();
        out.sort();
        out
    }
}
