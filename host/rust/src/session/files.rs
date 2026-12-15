//! Files beside a view's bundle (specification §8.8 to §8.10): what a program attaches to the view
//! that runs, so that the view can draw it by its digest; what the person gives the view (a drop,
//! a paste, the Open panel), which the program reads by its handle; and the place the person
//! chooses in the Save panel, which the program writes to.
//!
//! The session rules on all of it and does none of the I/O, as it does no other: it keeps the
//! handles, counts what is attached and what is asked, and writes `need`, `data` and `wrote`. The
//! terminal reads and writes the person's files when the session asks it to
//! ([`Action::ReadFile`], [`Action::WriteFile`], [`Action::AbortWrite`]), shows the panels
//! ([`Action::Pick`], [`Action::Save`]) and hands back what came of it
//! ([`Session::file_read`], [`Session::file_written`], [`Session::panel_closed`]). A file may also
//! cross through the terminal's folder on the program's machine instead of in `data` and `write`
//! messages (§8.11); that is `staging.rs`, and it uses the handles kept here.
//!
//! A view's files are its own and die with it: a handle, an attached digest and a panel are
//! nothing once the view has ended, whatever ended it (§10.2). Only a view the terminal draws
//! itself (`lua`) has them (§5.5); every other view, a page among them, is answered as if it had
//! none.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use super::folders::{Folder, Making};
use super::staging::Transfer;
use super::{Action, Phase, Session, ViewKind};
use crate::base64;
use crate::bundle::{Digest, MAX_FILE_SIZE, MAX_FILES, MAX_TOTAL_SIZE, Received, Receiving, Store};
use crate::frame::{FileParams, Message, is_handle};
use crate::message::{self, Attach, Detach, Read, Refusal};
use crate::text;
use crate::token::Entropy;

/// The most bytes one `read` may ask for and one `write` may carry (specification §8.9): a larger
/// message would hold up what the view and the program say to each other behind it, since the
/// chunks of a message go out with nothing between them (§4.4).
pub const MAX_FILE_PIECE: u64 = 1024 * 1024;

/// The most `read`s of a program that may be out at once (specification §8.9); one more is
/// answered `busy`.
pub const MAX_OPEN_READS: usize = 2;

/// The most `stage`s and `fetch`es of a program that may be out at once (specification §8.11);
/// one more is answered `busy`.
pub const MAX_OPEN_TRANSFERS: usize = 2;

/// The most characters of the name a view proposes for a file it saves (§8.10).
const MAX_SAVE_NAME_CHARS: usize = 255;

/// The name an attached file has for the view that draws it: `sha256:` and its digest.
pub const ATTACHED_SCHEME: &str = "sha256:";

/// The files a program has attached to the view that runs, which any thread of the terminal can
/// read by the name the view draws them by. The session writes it and does no I/O; a terminal that
/// draws on another thread than the one that feeds the session (a picture is read where it is
/// decoded) keeps a clone of it from [`Session::attached_files`], and finds there what
/// [`Session::attached`] would give, with no call into the session.
///
/// It holds what the view that runs has attached, and nothing else: a file that is detached, and
/// every file when the view ends, is gone from it (§8.8, §10.2).
#[derive(Clone, Default)]
pub struct AttachedFiles(Arc<Mutex<Table>>);

/// The files of an [`AttachedFiles`], with their bytes added up for the limits of §8.8.
#[derive(Default)]
struct Table {
    files: HashMap<Digest, Arc<[u8]>>,
    bytes: u64,
}

impl AttachedFiles {
    /// The bytes behind a `sha256:` name, if the view that runs has attached them.
    #[must_use]
    pub fn get(&self, name: &str) -> Option<Arc<[u8]>> {
        let digest = attached_digest(name)?;
        self.table().files.get(&digest).cloned()
    }

    /// The count and the bytes held.
    fn load(&self) -> (usize, u64) {
        let table = self.table();
        (table.files.len(), table.bytes)
    }

    fn contains(&self, digest: &Digest) -> bool {
        self.table().files.contains_key(digest)
    }

    /// Holds a file, unless it is held already.
    fn insert(&self, digest: Digest, file: Arc<[u8]>) {
        let mut table = self.table();
        if !table.files.contains_key(&digest) {
            let len = u64::try_from(file.len()).unwrap_or(u64::MAX);
            table.bytes = table.bytes.saturating_add(len);
            table.files.insert(digest, file);
        }
    }

    /// Lets a file go; whether it was held.
    fn remove(&self, digest: &Digest) -> bool {
        let mut table = self.table();
        let Some(file) = table.files.remove(digest) else {
            return false;
        };
        let len = u64::try_from(file.len()).unwrap_or(u64::MAX);
        table.bytes = table.bytes.saturating_sub(len);
        true
    }

    fn clear(&self) {
        let mut table = self.table();
        table.files.clear();
        table.bytes = 0;
    }

    /// The table, whether or not a thread that held it panicked: it is only ever changed whole
    /// entries at a time, so it is never found half-changed.
    fn table(&self) -> MutexGuard<'_, Table> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// What went wrong with a file the terminal read or wrote, by the code the program is told.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum FileError {
    /// The file is not what it was when the person gave it (its size or the time it changed), or
    /// it cannot be read any more.
    Gone,
    /// The bytes asked for are not in the file.
    Range,
    /// The place the person chose to save in has no room.
    Space,
    /// Any other failure of reading or writing.
    Io,
}

impl FileError {
    /// The code the program is told (`e` of a `data`, `code` of a `wrote`).
    pub fn code(self) -> &'static str {
        match self {
            Self::Gone => "gone",
            Self::Range => "range",
            Self::Space => "space",
            Self::Io => "io",
        }
    }
}

/// A file the person gave a view (a drop, a paste, a pick in the Open panel), as the terminal
/// grants it a handle (specification §8.9).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileGrant {
    /// Its length in bytes, when the person gave it.
    pub size: u64,
}

/// The place made for one file an application asked for of a drag out of the view
/// ([`Session::grant_dropped`]): its handle, and the name the terminal is to give the file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Dropped {
    /// The handle, which the terminal hands the view and by which the program writes the file.
    pub handle: String,
    /// What the terminal calls the file: the name the view said, cut to one part of a path
    /// ([`pencere_wire::carry::file_name`]).
    pub name: String,
}

/// One run of a view that has files, as the session knows it: what a host takes when a drag out of
/// the view begins ([`Session::view_id`]) and gives back when something asks for what the drag
/// carried ([`Session::grant_dropped`]), so that a promise made by a view that has ended is not
/// kept for another that runs in its place, the same program's or any other's. No two runs of a
/// view, in any session of the process, have the same one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ViewId(u64);

/// The runs of views so far, in the process: a session counts none of its own, so that the view of
/// another program in the same pane (another session) is not mistaken for one of this.
static VIEWS: AtomicU64 = AtomicU64::new(1);

impl ViewId {
    fn next() -> Self {
        Self(VIEWS.fetch_add(1, Ordering::Relaxed))
    }
}

/// What a handle is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Use {
    /// A file the person gave, which the program reads; `carried` when it is one the person carried
    /// from another view of the terminal, whose bytes the terminal gets from there
    /// ([`Session::grant_carried`]).
    Read { size: u64, carried: bool },
    /// A place the person chose to save in, which the program writes to.
    Save,
    /// A folder the person let a drag go on, which the program makes the entries of (§8.12).
    Folder,
    /// A file or folder of this view that the person carried to another, whose path the program is
    /// asked for once, with a `lend` (§8.13, [`Session::grant_lend`]).
    Lend,
    /// A folder the person gave, which the program lists and opens the files of (§8.14).
    Given,
}

/// Where a place to save stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Saving {
    /// Nothing has been written, or the writes so far went well; the next goes at `next`.
    Open { next: u64, written: bool },
    /// A `fetch` is out: the file is on its way through the pipe (§8.11), and a `write` for the
    /// handle is told it is no place to save in.
    Fetching,
    /// The last write came with `end`; its result is awaited or has come.
    Ended,
    /// A write failed and the program has been told; the rest are ignored.
    Failed,
    /// The person gave the place up ([`Session::abandon_save`]): what was written is thrown away,
    /// what the program sends for it is told `handle`, and nothing makes it a place to save in
    /// again, a fetch that ends or is taken back included.
    GivenUp,
}

pub(super) struct Handle {
    pub(super) usage: Use,
    pub(super) saving: Saving,
    /// The folder a place to save in is a file of (§8.12), by its handle; none for the others.
    pub(super) parent: Option<String>,
    /// How many writes and transfers of this place the terminal has not answered: a place of a
    /// folder's file that is over is held until none is out ([`Session::settle`]).
    pub(super) out: u32,
}

/// Whether a place can still be written to: it is open, or a fetch of its file is out.
pub(super) fn is_open(saving: Saving) -> bool {
    matches!(saving, Saving::Open { .. } | Saving::Fetching)
}

/// An `attach` whose files are on their way.
struct Pending {
    /// The id of the `attach`, for the `re` of its second `need`.
    attach: u32,
    receiving: Receiving,
    /// The digests asked for, with the bytes reserved for each.
    asked: Vec<(Digest, u64)>,
    refused: Vec<Refusal>,
}

/// A view's files. Empty, and refusing everything, for a view that has none.
pub(super) struct Files {
    /// Which run of a view this is.
    view: ViewId,
    /// Whether the view was opened at a version that has them.
    pub(super) capable: bool,
    /// What is attached: the session's own table, which this view empties when it ends.
    attached: AttachedFiles,
    pending: Vec<Pending>,
    pub(super) handles: HashMap<String, Handle>,
    /// The `stage`s and `fetch`es out (§8.11), at most [`MAX_OPEN_TRANSFERS`].
    pub(super) transfers: Vec<Transfer>,
    /// The folders the program writes trees into, by handle (§8.12).
    pub(super) folders: HashMap<String, Folder>,
    /// The `make`s the terminal has not answered.
    pub(super) makes: Vec<Making>,
    /// The folders the person gave, and the lists and opens of them that are out (§8.14).
    pub(super) reading: super::reading::Readings,
    /// The `read`s out, by id, with the length each asked for and the handle it is of.
    pub(super) reads: Vec<(u32, u64, String)>,
    /// The `write`s whose result the terminal has not given, by id, with their handle and
    /// whether each is the last of its file.
    pub(super) writes: Vec<(u32, String, bool)>,
    /// The panel that is open, by its id.
    panel: Option<u32>,
}

impl Files {
    /// Moves a place to `saving`, keeping the count of the open places of the folder it is a file
    /// of.
    pub(super) fn transition(&mut self, handle: &str, saving: Saving) {
        let Some(h) = self.handles.get_mut(handle) else {
            return;
        };
        let (was, now) = (is_open(h.saving), is_open(saving));
        h.saving = saving;
        if was == now {
            return;
        }
        if let Some(folder) = h
            .parent
            .as_deref()
            .and_then(|parent| self.folders.get_mut(parent))
        {
            folder.open = if now {
                folder.open.saturating_add(1)
            } else {
                folder.open.saturating_sub(1)
            };
        }
    }

    /// A write or a fetch of a place goes out (`up`) or is answered or taken back.
    pub(super) fn bump(&mut self, handle: &str, up: bool) {
        if let Some(h) = self.handles.get_mut(handle) {
            h.out = if up {
                h.out.saturating_add(1)
            } else {
                h.out.saturating_sub(1)
            };
        }
    }

    /// The files of a view of `kind`.
    pub(super) fn new(kind: ViewKind, attached: AttachedFiles) -> Self {
        // A table the view before this one left is not this view's.
        attached.clear();
        Self {
            view: ViewId::next(),
            capable: has_files(kind),
            attached,
            pending: Vec::new(),
            handles: HashMap::new(),
            transfers: Vec::new(),
            folders: HashMap::new(),
            makes: Vec::new(),
            reading: super::reading::Readings::default(),
            reads: Vec::new(),
            writes: Vec::new(),
            panel: None,
        }
    }

    /// The bytes and count attached or on their way, which the limits of §8.8 hold.
    fn load(&self) -> (usize, u64) {
        let reserved: u64 = self
            .pending
            .iter()
            .flat_map(|p| p.asked.iter())
            .map(|(_, size)| *size)
            .sum();
        let (held, bytes) = self.attached.load();
        let count = held + self.pending.iter().map(|p| p.asked.len()).sum::<usize>();
        (count, bytes.saturating_add(reserved))
    }

    /// The ids of the transfers that are out, which the terminal is to stop.
    pub(super) fn open_transfers(&self) -> Vec<u32> {
        self.transfers.iter().map(|t| t.id).collect()
    }

    /// The places to save that were left unfinished, which the terminal is to throw away.
    pub(super) fn unfinished_saves(&self) -> Vec<String> {
        let mut out: Vec<String> = self
            .handles
            .iter()
            .filter(|(_, h)| h.usage == Use::Save)
            .filter(|(name, h)| match h.saving {
                Saving::Open { written, .. } => written,
                Saving::Fetching => true,
                // Given up while a fetch was out: the terminal has not answered it yet, and what
                // it wrote is still to be thrown away.
                Saving::GivenUp => self.transfers.iter().any(|t| t.handle == **name),
                Saving::Ended | Saving::Failed => false,
            })
            .map(|(name, _)| name.clone())
            .collect();
        out.sort();
        out
    }
}

/// How much the session holds of a view's files, counted: what a terminal that watches its memory
/// reads ([`Session::held`]). Every count is bounded by what is open or out, never by how many
/// files a folder had, except the names of links the folders hold.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct FilesHeld {
    /// The handles: the files the person gave, the places to save in and the folders, and the
    /// places of a folder's files that are open or have a write or a fetch out.
    pub handles: usize,
    /// The folders, those over included (what is held of one is its state).
    pub folders: usize,
    /// The `make`s the terminal has not answered ([`MAX_PENDING_MAKES`](super::MAX_PENDING_MAKES)).
    pub makes: usize,
    /// The `write`s the terminal has not answered.
    pub writes: usize,
    /// The `stage`s and `fetch`es out.
    pub transfers: usize,
    /// The links the open folders hold by name.
    pub links: usize,
}

/// Whether a view of `kind` has files beside its bundle: a view the terminal draws itself does, at
/// the one version it opens, and a page does not (specification §5.5).
pub fn has_files(kind: ViewKind) -> bool {
    match kind {
        ViewKind::Lua => true,
        ViewKind::Web => false,
    }
}

/// The digest an attached file's name stands for, if it is one: `sha256:` and 64 lowercase hex
/// digits.
pub fn attached_digest(name: &str) -> Option<Digest> {
    name.strip_prefix(ATTACHED_SCHEME).and_then(Digest::parse)
}

impl Drop for Files {
    /// A view's files die with it, by whatever path it goes (§10.2): the table is not to outlive
    /// it, since a thread that holds the table does not hear of the end.
    fn drop(&mut self) {
        self.attached.clear();
    }
}

impl<S: Store, E: Entropy> Session<S, E> {
    /// How much the session holds of the view's files, for a terminal to watch (nothing for a view
    /// that has none).
    pub fn held(&self) -> FilesHeld {
        self.files()
            .map_or_else(FilesHeld::default, |files| FilesHeld {
                handles: files.handles.len(),
                folders: files.folders.len(),
                makes: files.makes.len(),
                writes: files.writes.len(),
                transfers: files.transfers.len(),
                links: files.folders.values().map(Folder::links_held).sum(),
            })
    }

    pub(super) fn files(&self) -> Option<&Files> {
        match &self.phase {
            Phase::Live(live) if live.files.capable => Some(&live.files),
            _ => None,
        }
    }

    pub(super) fn files_mut(&mut self) -> Option<&mut Files> {
        match &mut self.phase {
            Phase::Live(live) if live.files.capable => Some(&mut live.files),
            _ => None,
        }
    }

    // ---- attaching (§8.8) -------------------------------------------------

    pub(super) fn on_attach(&mut self, message: &Message) {
        let Some(attach) = crate::json::from_object::<Attach>(&message.payload) else {
            self.ignored();
            return;
        };
        // Rows whose digest is not one are nobody's: there is nothing to refuse them by.
        let mut rows: Vec<(Digest, u64)> = Vec::new();
        for file in attach.files {
            match Digest::parse(&file.0.sha256) {
                Some(digest) if !rows.iter().any(|(d, _)| *d == digest) => {
                    rows.push((digest, file.0.size));
                }
                _ => self.diagnostics.ignored = self.diagnostics.ignored.saturating_add(1),
            }
        }
        let Some(files) = self.files() else {
            let refused: Vec<Refusal> = rows
                .iter()
                .map(|(digest, _)| Refusal {
                    sha256: digest.to_string(),
                    code: "view",
                })
                .collect();
            self.send(
                "need",
                Some(message.id),
                &message::need_refusing(&[], &refused),
            );
            return;
        };
        let (mut count, mut bytes) = files.load();
        let mut missing: Vec<(Digest, u64)> = Vec::new();
        let mut held: Vec<(Digest, Arc<[u8]>)> = Vec::new();
        let mut refused: Vec<Refusal> = Vec::new();
        for (digest, size) in rows {
            if files.attached.contains(&digest) {
                continue;
            }
            // What the store holds is taken now, and counted at its own length, not at what the
            // program said; a store may drop an entry at any time (§8.5), and one it no longer
            // has is asked for like any other.
            let kept = self.store.get(&digest);
            let size = kept
                .as_ref()
                .map_or(size, |file| u64::try_from(file.len()).unwrap_or(u64::MAX));
            if size > MAX_FILE_SIZE
                || count >= MAX_FILES
                || bytes.saturating_add(size) > MAX_TOTAL_SIZE
            {
                refused.push(Refusal {
                    sha256: digest.to_string(),
                    code: "limit",
                });
                continue;
            }
            count += 1;
            bytes = bytes.saturating_add(size);
            match kept {
                Some(file) => held.push((digest, file)),
                None => missing.push((digest, size)),
            }
        }
        for (digest, file) in held {
            self.pin(digest, file);
        }
        let names: Vec<String> = missing.iter().map(|(d, _)| d.to_string()).collect();
        if !missing.is_empty()
            && let Some(files) = self.files_mut()
        {
            files.pending.push(Pending {
                attach: message.id,
                receiving: Receiving::from_sizes(&missing),
                asked: missing,
                refused: Vec::new(),
            });
        }
        self.send(
            "need",
            Some(message.id),
            &message::need_refusing(&names, &refused),
        );
    }

    fn pin(&mut self, digest: Digest, file: Arc<[u8]>) {
        if let Some(files) = self.files_mut() {
            files.attached.insert(digest, file);
        }
    }

    /// A `file` while the view runs: one of the files of an `attach` (§8.8). Returns whether it
    /// was one; a file nothing waits for is ignored by the caller.
    pub(super) fn attached_file(&mut self, digest: &Digest, payload: &str) -> bool {
        let Some(files) = self.files_mut() else {
            return false;
        };
        let Some(index) = files
            .pending
            .iter()
            .position(|p| p.receiving.awaits(digest))
        else {
            return false;
        };
        let Some(pending) = files.pending.get_mut(index) else {
            return false;
        };
        match pending.receiving.accept(digest, payload) {
            Received::Ignored => return false,
            Received::Failed(why) => {
                pending.receiving.give_up(digest);
                pending.asked.retain(|(d, _)| d != digest);
                pending.refused.push(Refusal {
                    sha256: digest.to_string(),
                    code: why.code(),
                });
            }
            Received::Verified(file) => {
                pending.asked.retain(|(d, _)| d != digest);
                let bytes: Arc<[u8]> = Arc::from(file.bytes());
                self.store.insert(file);
                self.pin(*digest, bytes);
                // Another attach may wait for the same file: it has come for both.
                if let Some(files) = self.files_mut() {
                    for other in &mut files.pending {
                        if other.receiving.awaits(digest) {
                            other.receiving.give_up(digest);
                            other.asked.retain(|(d, _)| d != digest);
                        }
                    }
                }
            }
        }
        self.attaches_complete();
        true
    }

    /// Answers each `attach` whose files have all come, with its second `need`.
    fn attaches_complete(&mut self) {
        let Some(files) = self.files_mut() else {
            return;
        };
        let (done, waiting): (Vec<Pending>, Vec<Pending>) = std::mem::take(&mut files.pending)
            .into_iter()
            .partition(|p| p.receiving.is_complete());
        files.pending = waiting;
        for pending in done {
            self.send(
                "need",
                Some(pending.attach),
                &message::need_refusing(&[], &pending.refused),
            );
        }
    }

    pub(super) fn on_detach(&mut self, message: &Message) {
        let Some(detach) = crate::json::from_object::<Detach>(&message.payload) else {
            self.ignored();
            return;
        };
        let Some(files) = self.files_mut() else {
            self.ignored();
            return;
        };
        let mut forgotten = Vec::new();
        for text in detach.files {
            let Some(digest) = Digest::parse(&text) else {
                continue;
            };
            if files.attached.remove(&digest) {
                forgotten.push(format!("{ATTACHED_SCHEME}{digest}"));
            }
        }
        if !forgotten.is_empty() {
            self.actions.push(Action::ForgetFiles(forgotten));
        }
    }

    /// The bytes of the file a program attached to the view that runs, by the name the view draws
    /// it by (`sha256:` and its digest). Nothing else answers: a digest the program did not attach
    /// to this view is no file of the view's, whatever the store holds (§8.8).
    pub fn attached(&self, name: &str) -> Option<Arc<[u8]>> {
        self.files()?.attached.get(name)
    }

    /// The table of what is attached, for a thread that reads it without the session (see
    /// [`AttachedFiles`]). It is the same table for the whole life of the session, and holds the
    /// files of the view that runs.
    #[must_use]
    pub fn attached_files(&self) -> AttachedFiles {
        self.attached.clone()
    }

    // ---- what the person gives (§8.9) -------------------------------------

    /// The person gave the view that runs a file (a drop, a paste, a pick in the Open panel): the
    /// session makes it a handle, which the terminal hands the view with the file's name, size and
    /// type, and by which the program reads it. `None` when no view that has files runs.
    ///
    /// The handle is 128 bits of the terminal's randomness, written as 32 lowercase hex digits,
    /// and is nothing once the view has ended.
    pub fn grant_file(&mut self, grant: &FileGrant) -> Option<String> {
        self.files()?;
        let handle = hex(&self.entropy.token_bytes());
        let files = self.files_mut()?;
        files.handles.insert(
            handle.clone(),
            Handle {
                usage: Use::Read {
                    size: grant.size,
                    carried: false,
                },
                saving: Saving::Open {
                    next: 0,
                    written: false,
                },
                parent: None,
                out: 0,
            },
        );
        Some(handle)
    }

    /// The person chose a place to save in, in the Save panel the view asked for: the session
    /// makes it a handle, which the terminal hands the view with the name the person chose, and to
    /// which the program writes. `None` when no view that has files runs.
    pub fn grant_save(&mut self) -> Option<String> {
        self.files()?;
        let handle = hex(&self.entropy.token_bytes());
        let files = self.files_mut()?;
        files.handles.insert(
            handle.clone(),
            Handle {
                usage: Use::Save,
                saving: Saving::Open {
                    next: 0,
                    written: false,
                },
                parent: None,
                out: 0,
            },
        );
        Some(handle)
    }

    /// The view that runs, as a host names it when a drag out of the view begins, so that it can
    /// say whose drag it is when something asks for a file of it ([`Session::grant_dropped`]).
    /// `None` when no view that has files runs.
    pub fn view_id(&self) -> Option<ViewId> {
        self.files().map(|files| files.view)
    }

    /// An application the person let a drag out of the view go on (Finder, Mail) asks for the file
    /// of the name `name` that the view said the element carries (specification §8.10, §12.3): the
    /// session makes a place of it, a handle by which the program writes the file, as for the Save
    /// panel's. `view` is the view that carried it, [`Session::view_id`] as it was when the drag
    /// began: a promise made by a view that has ended is not kept for the one that runs now, whose
    /// program would write the earlier one's file, so there is no place for it (`None`).
    ///
    /// Nobody saw the name before the drop and the view chose it, so the session keeps one part of
    /// it ([`pencere_wire::carry::file_name`]: what follows the last `/` or `\`, with no control
    /// character, no space at either end and no dot or space at its start, at most 255 bytes, never
    /// empty), and the terminal gives the file that, never the words as they came. `None` too
    /// when no view that has files runs, or when nothing is left of the name to give a file.
    ///
    /// No panel is up for it: a place is made for each file asked for, any number at a time, and
    /// the open Save panel (one is open at a time) is not in their way.
    pub fn grant_dropped(&mut self, view: ViewId, name: &str) -> Option<Dropped> {
        if self.view_id() != Some(view) {
            return None;
        }
        let name = pencere_wire::carry::file_name(name)?;
        let handle = self.grant_save()?;
        Some(Dropped { handle, name })
    }

    /// The person gave up one of the files asked for of a drag out of the view, or the terminal
    /// gave up waiting for it: what was written to the place of `handle` is thrown away
    /// ([`Action::AbortWrite`], where anything was written), and what the program sends for it after
    /// this is refused (`handle`, §8.10), so that it stops; no later word of the session makes it a
    /// place to write to again. A fetch that is under way is the terminal's to stop (it answers it
    /// with [`Session::fetched`], and the program is told it was cancelled); a file that was
    /// written to its end, a place that failed and a handle that is not a place to save in are left
    /// as they are.
    ///
    /// The place of a **folder** ([`Session::grant_dropped_folder`]) is given up the same way: every
    /// place under it is given up, the tree built so far is thrown away ([`Action::AbortFolder`]),
    /// and what the program sends for the folder after this is refused (`handle`); a `finish` that
    /// was out is answered `cancelled`.
    pub fn abandon_save(&mut self, handle: &str) {
        if self
            .files()
            .and_then(|files| files.handles.get(handle))
            .is_some_and(|h| h.usage == Use::Folder)
        {
            self.give_up_folder(handle);
            return;
        }
        let Some(h) = self
            .files()
            .and_then(|files| files.handles.get(handle))
            .filter(|h| h.usage == Use::Save)
        else {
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
        if written {
            self.actions.push(Action::AbortWrite {
                handle: handle.to_owned(),
            });
        }
        self.settle(handle);
    }

    pub(super) fn is_given_up(&self, handle: &str) -> bool {
        self.files()
            .and_then(|files| files.handles.get(handle))
            .is_some_and(|h| h.saving == Saving::GivenUp)
    }

    /// Whether `handle` is one of a file the person gave the view that runs, which the terminal
    /// may draw for the view by its name (`file:` and the handle).
    pub fn holds_file(&self, handle: &str) -> bool {
        self.files()
            .and_then(|files| files.handles.get(handle))
            .is_some_and(|h| matches!(h.usage, Use::Read { .. }))
    }

    pub(super) fn on_read(&mut self, message: &Message) {
        let Some(read) = crate::json::from_object::<Read>(&message.payload) else {
            self.ignored();
            return;
        };
        let refusal = match self.files() {
            None => Some("handle"),
            Some(files) => match files.handles.get(&read.handle) {
                Some(Handle {
                    usage: Use::Read { size, .. },
                    ..
                }) if is_handle(&read.handle) => {
                    if read.length == 0 || read.length > MAX_FILE_PIECE || read.offset > *size {
                        Some("range")
                    } else if files.reads.len() >= MAX_OPEN_READS {
                        Some("busy")
                    } else {
                        None
                    }
                }
                _ => Some("handle"),
            },
        };
        if let Some(code) = refusal {
            self.data(message.id, Err(code));
            return;
        }
        let carried = self.carried(&read.handle);
        if let Some(files) = self.files_mut() {
            files
                .reads
                .push((message.id, read.length, read.handle.clone()));
        }
        self.actions.push(Action::ReadFile {
            read: message.id,
            handle: read.handle,
            offset: read.offset,
            length: read.length,
            carried,
        });
    }

    /// What came of the [`Action::ReadFile`] whose `read` this is: the bytes, at most as many as
    /// it asked for (fewer when the file ends first), or what went wrong. A result for a read that
    /// is not out (its view has ended) is ignored.
    pub fn file_read(&mut self, read: u32, result: Result<Vec<u8>, FileError>) {
        let Some(files) = self.files_mut() else {
            self.ignored();
            return;
        };
        let Some(index) = files.reads.iter().position(|(id, ..)| *id == read) else {
            self.ignored();
            return;
        };
        let (_, asked, _) = files.reads.remove(index);
        match result {
            Ok(mut bytes) => {
                bytes.truncate(usize::try_from(asked).unwrap_or(usize::MAX));
                self.data(read, Ok(&bytes));
            }
            Err(error) => self.data(read, Err(error.code())),
        }
    }

    /// Writes the `data` that answers the `read` `re`: the bytes in base64, or an empty payload
    /// and the code. It is what the view brings the program and is held, and dropped at a signal
    /// character, as the view's words are (§4.8).
    pub(super) fn data(&mut self, re: u32, result: Result<&[u8], &str>) {
        match result {
            Ok(bytes) => {
                let payload = base64::encode(bytes);
                self.queue_with("data", Some(re), FileParams::NONE, &payload, true);
            }
            Err(code) => {
                let params = FileParams {
                    error: Some(code),
                    ..FileParams::NONE
                };
                self.queue_with("data", Some(re), params, "", true);
            }
        }
    }

    // ---- saving (§8.10) ----------------------------------------------------

    pub(super) fn on_write(&mut self, message: &Message) {
        let id = message.id;
        let Some(handle) = message.handle().map(str::to_owned) else {
            self.ignored();
            return;
        };
        let state = self
            .files()
            .and_then(|files| files.handles.get(&handle))
            .filter(|h| h.usage == Use::Save)
            .map(|h| h.saving);
        let next = match state {
            None => return self.wrote(id, Some("handle")),
            // The program has been told; it stops, and what it sent meanwhile is nothing.
            Some(Saving::Failed) => return self.ignored(),
            // The file has had its last write: there is nothing more to write to it.
            Some(Saving::Ended | Saving::Fetching | Saving::GivenUp) => {
                return self.wrote(id, Some("handle"));
            }
            Some(Saving::Open { next, .. }) => next,
        };
        let bytes = if message.payload.len() > max_base64(MAX_FILE_PIECE) {
            Err("size")
        } else if message.offset() != Some(next) {
            Err("order")
        } else {
            base64::decode(message.payload.as_bytes()).ok_or("order")
        };
        let bytes = match bytes {
            Ok(bytes) => bytes,
            Err(code) => {
                self.save_failed(&handle);
                return self.wrote(id, Some(code));
            }
        };
        let end = message.end();
        let len = u64::try_from(bytes.len()).unwrap_or(u64::MAX);
        if let Some(files) = self.files_mut() {
            let saving = if end {
                Saving::Ended
            } else {
                Saving::Open {
                    next: next.saturating_add(len),
                    written: true,
                }
            };
            files.transition(&handle, saving);
            files.bump(&handle, true);
            let parent = files.handles.get(&handle).and_then(|h| h.parent.clone());
            if let Some(folder) = parent.as_ref().and_then(|p| files.folders.get_mut(p)) {
                folder.writing = folder.writing.saturating_add(1);
            }
            files.writes.push((id, handle.clone(), end));
        }
        self.actions.push(Action::WriteFile {
            write: id,
            handle,
            offset: next,
            bytes,
            end,
        });
    }

    /// What came of the [`Action::WriteFile`] whose `write` this is. The program is told of the
    /// end of its file and of the first thing that went wrong, and of nothing else.
    pub fn file_written(&mut self, write: u32, result: Result<(), FileError>) {
        let Some(files) = self.files_mut() else {
            self.ignored();
            return;
        };
        let Some(index) = files.writes.iter().position(|(id, ..)| *id == write) else {
            self.ignored();
            return;
        };
        let (_, handle, end) = files.writes.remove(index);
        // A place that failed has told the program, and one that was given up has thrown away what
        // was written: a write that was out meanwhile adds nothing to either.
        let failed = files
            .handles
            .get(&handle)
            .is_some_and(|h| matches!(h.saving, Saving::Failed | Saving::GivenUp));
        let parent = files.handles.get(&handle).and_then(|h| h.parent.clone());
        files.bump(&handle, false);
        if let Some(folder) = parent.as_ref().and_then(|p| files.folders.get_mut(p)) {
            folder.writing = folder.writing.saturating_sub(1);
        }
        match result {
            Err(_) if failed => {}
            Err(error) => {
                self.save_failed(&handle);
                self.wrote(write, Some(error.code()));
                // A disk with no room stops the folder, not only its file (§8.12).
                if error == FileError::Space
                    && let Some(folder) = &parent
                {
                    self.stop_folder(folder, "space");
                }
            }
            Ok(()) if end && !failed => self.wrote(write, None),
            Ok(()) => {}
        }
        self.settle(&handle);
        // A folder the program has finished waits for the writes that are out.
        if let Some(folder) = &parent {
            self.pump_folder(folder);
        }
    }

    /// A place made for a file of a folder that is over (written to its end, failed or given up)
    /// and has nothing out is nothing the session holds any more: what is sent for it is answered
    /// `handle`, as for any handle it does not know, and a folder of many files, or of many that
    /// were given up, does not keep a handle for each.
    pub(super) fn settle(&mut self, handle: &str) {
        let Some(files) = self.files_mut() else {
            return;
        };
        let Some(h) = files.handles.get(handle) else {
            return;
        };
        let Some(parent) = h.parent.clone() else {
            return;
        };
        if h.out > 0 || is_open(h.saving) {
            return;
        }
        files.handles.remove(handle);
        if let Some(folder) = files.folders.get_mut(&parent) {
            folder.places.remove(handle);
        }
    }

    pub(super) fn save_failed(&mut self, handle: &str) {
        self.set_saving(handle, Saving::Failed);
        self.actions.push(Action::AbortWrite {
            handle: handle.to_owned(),
        });
        self.settle(handle);
    }

    fn wrote(&mut self, re: u32, code: Option<&str>) {
        self.send("wrote", Some(re), &message::wrote(code));
    }

    // ---- the panels (§8.9, §8.10) -----------------------------------------

    /// A view the terminal draws itself asks for the Open panel, in what it answered something the
    /// person did (the kit holds the panels to that, `kit/spec/replies.md`). One panel is open at a time:
    /// asked for while one is, while no view that has files runs, it is dropped and counted as
    /// ignored. The terminal shows it ([`Action::Pick`]) and calls
    /// [`panel_closed`](Self::panel_closed) when the person has answered.
    pub fn module_pick(&mut self, multiple: bool) {
        if let Some(panel) = self.open_panel() {
            self.actions.push(Action::Pick { panel, multiple });
        }
    }

    /// A view the terminal draws itself asks for the Save panel, with the name it proposes (cut to
    /// 255 characters and cleaned of what a terminal would act on, as a title is) and its media
    /// type. Held to the rule of [`module_pick`](Self::module_pick).
    pub fn module_save(&mut self, name: &str, media_type: Option<&str>) {
        let name = text::words(name, MAX_SAVE_NAME_CHARS).unwrap_or_default();
        let media_type = media_type.map(str::to_owned);
        if let Some(panel) = self.open_panel() {
            self.actions.push(Action::Save {
                panel,
                name,
                media_type,
            });
        }
    }

    fn open_panel(&mut self) -> Option<u32> {
        let free = self.files().is_some_and(|files| files.panel.is_none());
        if !free {
            self.ignored();
            return None;
        }
        self.panels = self.panels.wrapping_add(1).max(1);
        let panel = self.panels;
        if let Some(files) = self.files_mut() {
            files.panel = Some(panel);
        }
        Some(panel)
    }

    /// The panel [`Action::Pick`] or [`Action::Save`] showed is gone: the person answered or
    /// turned it away. Another may be asked for.
    pub fn panel_closed(&mut self, panel: u32) {
        if let Some(files) = self.files_mut()
            && files.panel == Some(panel)
        {
            files.panel = None;
        }
    }
}

/// The longest base64 text of `bytes` bytes.
fn max_base64(bytes: u64) -> usize {
    usize::try_from(bytes.div_ceil(3).saturating_mul(4)).unwrap_or(usize::MAX)
}

pub(super) fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}
