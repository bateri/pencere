//! The host's side of one pane's conversation with one program (specification
//! §5 to §10), as a state machine with no I/O.
//!
//! A [`Session`] belongs to one pane. The terminal feeds it what it learns:
//! the bytes or the APC strings the program wrote ([`Session::feed`],
//! [`Session::apc_put`] and its siblings), what the view says
//! ([`Session::view_message`] for a page, [`Session::module_message`] for a view
//! the terminal draws itself), what the person answers, what the terminal
//! observes of the pane ([`Session::observe`]), and when a wait it chose has run
//! out ([`Session::timed_out`]). The session answers with [`Action`]s, in the
//! order they must happen: bytes for the program's input, a view to start, a
//! message for the view, a question for the person. Whatever a frame made the
//! session queue is done before the terminal answers anything that follows that
//! frame in the stream: the `welcome` goes into the pane's input before the reply
//! to the `CSI c` behind the `hello` (specification §5.2).
//!
//! The session does no rate limiting, because it has no clock: a terminal that
//! wants to bound how often a pane may ask (§14) drops frames before it hands
//! them over.
//!
//! Everything the session decides is in the specification: who may open a view
//! (a single-use token, §6), which `open` is refused and with what code (§6.4),
//! which files of a bundle are missing and whether what arrived is what was
//! asked for (§8), the six messages the host carries between the program and its
//! view and the bridge of a page (§9), and what ends a view and in what order
//! (§10). What it cannot decide, the terminal supplies: a source of unpredictable
//! bytes ([`Entropy`]), a place for verified files ([`Store`]), what it can see of
//! the pane ([`Observed`]), the clock behind every timeout, the web view, the
//! sandbox of the views it draws itself and the window.

mod carrying;
mod files;
mod folders;
mod native;
mod page;
mod probing;
mod reading;
mod staging;
mod taking;

use std::mem;
use std::sync::Arc;

pub use files::{
    ATTACHED_SCHEME, AttachedFiles, Dropped, FileError, FileGrant, FilesHeld, MAX_FILE_PIECE,
    MAX_OPEN_READS, MAX_OPEN_TRANSFERS, ViewId, attached_digest, has_files,
};
pub use folders::{Entry, EntryError, MAX_OPEN_PLACES, MAX_PENDING_MAKES};
pub use probing::MOST_TTL;
pub use reading::{FolderPage, MAX_OPEN_FILES, MAX_PENDING_OPENS, ReadError};
pub use staging::{FetchError, StageDir, StageError};

use crate::bundle::{BundleLimits, Digest, Manifest, Received, Receiving, Store};
use crate::frame::{
    BodyDecoder, DecodeError, Direction, Event, FileParams, Ids, Message, Outgoing, Split,
    StreamDecoder, encode,
};
use crate::icon::{self, Icon};
use crate::message::{
    self, Bye, Dismiss, FEATURE_DISMISS, FEATURE_FOLDER_READ, FEATURE_FOLDER_WRITE, FEATURE_HERE,
    FEATURE_LEND, FEATURE_PROBE, FEATURE_STAGE, Features, Hello, HostInfo, OpenBody, Reason,
    SUPPORTED_VERSIONS, TokenProbe, ViewOffer,
};
use crate::sandbox::{self, Access, AccessError, Consent, Grant};
use crate::take::{Kind, Take};
use crate::text;
use crate::theme::Theme;
use crate::token::{Entropy, Token};

/// The most bytes of JSON a message between the program and its view may have: what fits one
/// message toward the program, since the host passes it on in both directions.
pub const MAX_VIEW_MESSAGE: usize = 1024 * 1024;

/// The most bytes of a view's words that may wait for the program to read them (specification
/// §4.8): past this a view is saying more than its program takes, and it is closed. See
/// [`Session::backlog`].
pub const MAX_BACKLOG: usize = 16 * 1024 * 1024;

/// The most characters of a name the program supplied (its own, the view's) that the session
/// passes on to the terminal.
pub const MAX_LABEL_CHARS: usize = 100;

/// The most characters of the words a view the terminal draws itself failed with that go in
/// the `closed` (specification §9.8): room for an error and the line it is on.
pub const MAX_FAILURE_CHARS: usize = 500;

/// The most questions about links that a view may have open at once (specification §9.7, §9.8);
/// the links it asks for beyond it (a page's `link` messages, a kit view's replies) are dropped.
pub const MAX_OPEN_LINKS: usize = 8;

/// The version of the bridge of a page (specification §5.5, §9.4) that this crate speaks: the
/// version a host offers `web` at.
pub const WEB_BRIDGE_VERSION: &str = "0.1";

/// The size of the view's container, in CSS pixels: the content area of the pane
/// (specification §7.2).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Size {
    /// Width.
    pub width: u32,
    /// Height.
    pub height: u32,
}

/// What the host tells a page about itself (specification §9.5, §11.1): the person's
/// machine, not the program's.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ViewContext {
    /// The terminal's look.
    pub theme: Theme,
    /// The pane's content area.
    pub size: Size,
    /// The person's language and region (BCP 47), when known.
    pub locale: Option<String>,
    /// The person's time zone (IANA), when known.
    pub time_zone: Option<String>,
    /// Whether the person asked the system for less motion.
    pub reduce_motion: bool,
}

/// A kind of view the host opens and the versions of its interface the host speaks, in the host's
/// order (specification §5.2, §5.5).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Offer {
    /// The kind.
    pub kind: ViewKind,
    /// The versions of the kind's interface (`major.minor`) the host speaks.
    pub versions: Vec<String>,
}

impl Offer {
    /// An offer of `kind` at `versions`.
    pub fn new(kind: ViewKind, versions: &[&str]) -> Self {
        Self {
            kind,
            versions: versions.iter().map(|v| (*v).to_owned()).collect(),
        }
    }
}

/// What a host that offers `host` will open of the `listed` views of a `hello` (specification
/// §5.2), and what it leaves out for want of a version: the one rule of what a `welcome` offers,
/// and of what an app that names the views it needs (`crate::apps`) can be opened by.
///
/// The first list: for each entry of `listed`, in order, the same kind with its versions cut down
/// to those the host also offers, in the program's order. A kind the host will not open, a
/// name that is not in the table of kinds, and a kind with no version in common are left
/// out, and a kind listed twice counts once, at its first place: the host eliminates and
/// never reorders or adds.
///
/// The second list, the `opens` of a `welcome`: the kinds that were left out only for want of a
/// version in common, each with the versions the host does open, in its own order, so that a
/// program that finds nothing to open can say which versions would have served.
pub(crate) fn match_views(
    host: &[Offer],
    listed: &[ViewOffer],
) -> (Vec<ViewOffer>, Vec<ViewOffer>) {
    let mut offered: Vec<ViewOffer> = Vec::new();
    let mut opens: Vec<ViewOffer> = Vec::new();
    // Only the kinds of the table are ever kept, so this stays as short as the table
    // however long the program's list is.
    let mut seen: Vec<ViewKind> = Vec::new();
    for entry in listed {
        let Some(kind) = ViewKind::from_name(&entry.kind) else {
            continue;
        };
        if seen.contains(&kind) {
            continue;
        }
        seen.push(kind);
        let Some(offer) = host.iter().find(|offer| offer.kind == kind) else {
            continue;
        };
        let mut versions: Vec<String> = Vec::new();
        for version in &entry.versions {
            if offer.versions.contains(version) && !versions.contains(version) {
                versions.push(version.clone());
            }
        }
        let (into, held) = if versions.is_empty() {
            (&mut opens, offer.versions.clone())
        } else {
            (&mut offered, versions)
        };
        into.push(ViewOffer {
            kind: kind.name().to_owned(),
            versions: held,
        });
    }
    (offered, opens)
}

/// What a session is configured with.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Config {
    /// The host's name and version: in the `welcome`.
    pub host: HostInfo,
    /// The limits a manifest is held to; they cannot exceed the protocol's.
    pub limits: BundleLimits,
    /// What a page is told.
    pub view: ViewContext,
    /// Whether the host opens the links a view asks for: a page's `link` messages (specification
    /// §9.7) and the addresses a kit view asks for ([`Session::module_open`], §9.8).
    pub open_links: bool,
    /// The kinds of view the host will open, each with the versions of its interface it speaks
    /// (specification §5.2): what its `welcome` offers of what the program's `hello` listed.
    /// Only [`ViewKind::Web`] at [`WEB_BRIDGE_VERSION`] by default; a terminal that draws a view
    /// itself adds [`ViewKind::Lua`] with the version of the kit it
    /// has. Their order is the order of the `welcome` of a restart (§10.7), which answers no
    /// `hello`. A kind is opened only if it is listed here.
    pub views: Vec<Offer>,
    /// The most bytes the entry of a view the terminal draws itself (a script)
    /// may have; an `open` over it is refused with `limit`. Cannot exceed what the bundle
    /// limits allow a file.
    pub native_entry_limit: u64,
}

impl Config {
    /// A configuration for a host that opens links, with the protocol's bundle limits, that
    /// opens web pages only.
    pub fn new(host: HostInfo, theme: Theme, size: Size) -> Self {
        Self {
            host,
            limits: BundleLimits::PROTOCOL,
            view: ViewContext {
                theme,
                size,
                locale: None,
                time_zone: None,
                reduce_motion: false,
            },
            open_links: true,
            views: vec![Offer::new(ViewKind::Web, &[WEB_BRIDGE_VERSION])],
            native_entry_limit: crate::bundle::MAX_FILE_SIZE,
        }
    }
}

/// What the terminal can see of the pane, for the checks of specification §6.2
/// and §6.5. A field the terminal cannot observe stays `None` (or `false`) and
/// the check is skipped.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Observed {
    /// Shell integration reports that a prompt is being edited (OSC 133 between
    /// the end of the prompt and the start of the command): every frame is
    /// ignored.
    pub prompt_editing: bool,
    /// Whether the pane is on the alternate screen. `Some(false)` makes an
    /// `open` refused with `screen`.
    pub alternate_screen: Option<bool>,
    /// On a pane whose tty the host owns: whether the foreground process group
    /// is the shell's own. `Some(true)` makes a `hello` go unanswered.
    pub shell_in_foreground: Option<bool>,
    /// On the same panes: whether the tty is canonical or echoes, the state a
    /// program must have left (§4.9). `Some(true)` makes a `hello` go unanswered.
    pub tty_canonical_or_echo: Option<bool>,
}

/// Where a session stands (specification §10.1).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum State {
    /// Nothing outstanding.
    Idle,
    /// A token is outstanding.
    Offered,
    /// An `open` was accepted; files are pending, or the person is being asked.
    Opening,
    /// The view runs.
    Open,
    /// The program has ended: nothing is written until a `hello` says there is
    /// a program again.
    Ended,
}

/// What a view is made of, and so who draws it (specification §5.5).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum ViewKind {
    /// A web page: HTML, scripts and styles in a web view of the terminal's, that reaches the
    /// host only through the bridge of specification §9.4.
    Web,
    /// A script in the Lua language, which the terminal runs in a sandbox of its own (its
    /// interpreter is a WebAssembly component) and draws itself (specification §9.8).
    Lua,
}

impl ViewKind {
    /// The name the wire gives the kind (`hello.views`, `welcome.views`, `open.view`;
    /// specification §5.5).
    pub fn name(self) -> &'static str {
        match self {
            Self::Web => "web",
            Self::Lua => "lua",
        }
    }

    /// Whether the terminal draws a view of this kind itself, with no document and no web view:
    /// the kit views of specification §9.8.
    pub fn is_native(self) -> bool {
        matches!(self, Self::Lua)
    }

    /// The kind a wire name stands for. A name that is not in the table of kinds is nobody's:
    /// a program may list a kind this host has never heard of.
    pub fn from_name(name: &str) -> Option<Self> {
        [Self::Web, Self::Lua]
            .into_iter()
            .find(|kind| kind.name() == name)
    }

    /// The media type the entry of a bundle has when the view is of this kind (specification
    /// §6.3: an entry that disagrees with `view` is a malformed `open`).
    fn entry_type(self) -> &'static str {
        match self {
            Self::Web => "text/html",
            Self::Lua => crate::bundle::LUA_MEDIA_TYPE,
        }
    }
}

/// A view to start.
#[derive(Debug, Clone, PartialEq)]
pub struct ViewStart {
    /// What the view is made of.
    pub kind: ViewKind,
    /// The version of the kind's interface the view is written against: one of those the
    /// `welcome` listed for the kind, as the `open` named it.
    pub version: String,
    /// What the person allowed of what a page asked for. Nothing for a view the terminal draws
    /// itself.
    pub grant: Grant,
    /// The content security policy to enforce, built from `grant` only. Empty for a view the
    /// terminal draws itself ([`ViewKind::is_native`]), which has no document to apply it to.
    pub policy: String,
    /// The value of the `allow` attribute of the page's frame. Empty for a view the terminal
    /// draws itself.
    pub allow: String,
    /// What the program calls itself (`program` of its `open`).
    ///
    /// The program wrote it, and a terminal draws it in its own chrome, where a program must not
    /// be able to type or to forge a neighbour. The session has therefore cut it to
    /// [`MAX_LABEL_CHARS`] characters and left out control characters, the bidirectional
    /// overrides and the invisible format characters (the zero-width joiner and non-joiner and
    /// the left-to-right and right-to-left marks, which text needs, excepted); what is here is
    /// safe to draw as it stands. `None` when it says nothing or nothing is left.
    pub program: Option<String>,
    /// What the program calls the view (`title` of its `open`), cut and cleaned as
    /// [`program`](Self::program) is.
    pub title: Option<String>,
    /// The icons the program gives for itself (`icons` of its `open`), those the
    /// [`icon`] module takes, in the program's order. Empty when it gives none.
    /// [`icon::pick`] chooses one for the terminal's background and the size it
    /// draws at.
    ///
    /// Like the names, they are for the terminal's own chrome, beside
    /// [`title`](Self::title). [`Consent`] has none of them: a question the terminal asks in its
    /// own name must not carry a picture the program chose, which could pass for the terminal's
    /// own or for another application's.
    pub icons: Vec<Icon>,
    /// What the program says it takes while it runs (`takes` of its `open`, §10.9), each kind
    /// once, in the order it named them: what [`Session::hand_over`] may hand it. Empty when it says
    /// nothing. The terminal may keep it beside the pane's program, to know which pane to hand
    /// an address or a file to.
    pub takes: Vec<Kind>,
    /// For a page: the JSON text of the first `context` message (specification §9.5), `{"context":
    /// {…}}`, which the terminal delivers to the page once the page has loaded. The crate cannot
    /// know when that is, so what changes the context between the start and then comes to the
    /// terminal as [`Action::ToView`] and, if it is dropped for the page not being there yet, the
    /// current text is [`Session::page_context`]. `None` for a view the terminal draws itself,
    /// which the kit tells.
    pub context: Option<String>,
}

/// What the session asks the terminal to do. Actions come in the order they must
/// be done.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub enum Action {
    /// Write these bytes into the input side of the pane's tty: one message, one
    /// or more complete frames. The terminal writes them without blocking, keeps
    /// what the tty does not take and writes it later, and puts nothing inside a
    /// frame (specification §4.8).
    ///
    /// These are the host's own words (an answer, a `need`, a `closed`), which are few and small.
    /// What a view says is [`Action::WriteView`], and a terminal that holds writes back bounds
    /// those with [`Session::backlog`].
    Write(Vec<u8>),
    /// Write these bytes as [`Action::Write`] does: they are a message of the view, passed on to
    /// the program as a `msg` (specification §9.3). They are a kind of their own because a view
    /// can say a great deal and the program may not read it, so the terminal bounds what it holds
    /// of them (§4.8): before it holds one, it calls [`Session::backlog`] with the bytes of
    /// these actions that wait for the tty, this one included.
    WriteView(Vec<u8>),
    /// Ask the person which of the origins and permissions the page asked for it may use,
    /// then answer with [`Session::consent`] and the question's [`id`](Consent::id). The page
    /// does not start before that. The question says which program asks
    /// ([`Consent::program`]).
    ///
    /// The question is asked until it is answered or until [`Action::WithdrawConsent`]
    /// takes it back.
    Consent(Consent),
    /// The question with this [`Consent::id`] is not to be asked any more: the open it
    /// was about ended before the person answered (the program closed or ended the
    /// view, the person closed it, the wait ran out). The terminal takes the question
    /// off the screen. An answer to it that is already on its way is ignored by
    /// [`Session::consent`], so the person's click can never settle the question of
    /// another view.
    WithdrawConsent(u32),
    /// Start the view: run it, for a page create the web view and enforce `policy`, and pass what
    /// a page sends to [`Session::view_message`] and what a view the terminal draws itself says
    /// to [`Session::module_message`].
    StartView(Box<ViewStart>),
    /// Deliver this JSON object to the view: a message of the program, which the host has not
    /// read, or a `context` for a page.
    ToView(String),
    /// A view asks to open this `http` or `https` link in the person's browser: a page with its
    /// `link` message (specification §9.7), a kit view of itself and not for what the person did (§9.8,
    /// [`Session::module_open`]). The terminal asks the person if it wants and answers with
    /// [`Session::link_decision`]; the view is never answered.
    OpenLink {
        /// Identifies the request in the answer.
        link: u32,
        /// The URL.
        url: String,
        /// In the person's own browser, and not in what they chose for addresses in the terminal.
        outside: bool,
    },
    /// Open this for the person, who asked for it by what they did in a kit view (§9.8,
    /// [`Session::module_open`]): an address, a file or a folder of the program's machine, in what the
    /// person chose for it in the terminal, or an address in their own browser (`outside`). There is
    /// no question and no answer.
    Open {
        /// What to open.
        target: Take,
        /// In the person's own browser; only ever an address.
        outside: bool,
    },
    /// Tear the view down and stop serving its bundle. Nothing is waited for and the view is not
    /// told (specification §10.2): the questions about links that are still open are void, and so
    /// are the panels and the handles of the person's files.
    DestroyView,
    /// Read `length` bytes, from `offset`, of the file the person gave whose handle this is, and
    /// answer with [`Session::file_read`] and `read` (specification §8.9). The terminal checks that
    /// the file is still what it was when the person gave it (its size and the time it changed)
    /// and answers [`FileError::Gone`] if not.
    ReadFile {
        /// Identifies the request in the answer: the id of the program's `read`.
        read: u32,
        /// The handle, 32 lowercase hex digits.
        handle: String,
        /// Where the bytes start.
        offset: u64,
        /// How many, at most ([`MAX_FILE_PIECE`]).
        length: u64,
        /// The file is one the person carried from another view of the terminal
        /// ([`Session::grant_carried`]): its bytes are those of the file that view carried, which
        /// the terminal reads where it keeps them, and which may still be coming (a read of bytes
        /// that are not there yet waits for them, and is answered with what there is when the file
        /// ends: §8.9).
        carried: bool,
    },
    /// Write these bytes at `offset` of the place to save whose handle this is, and answer with
    /// [`Session::file_written`] and `write` (specification §8.10). The writes of a handle come in
    /// order and without gaps. The terminal writes them to a file of its own beside the place the
    /// person chose, named so that a person recognises it (`.<name>.pencere-part`; with the handle in it
    /// for a place made for a file dragged out of the view, `.<name>.<handle>.pencere-part`, so that
    /// two files of one name have a part each, and the name cut so that the whole is a name a disk
    /// takes), and gives it the person's name only when the write with `end` has been written, and
    /// never in place of a file that is there: the terminal gives it another name or fails the write.
    ///
    /// For a place made for **a file of a folder** ([`Action::MakeEntry`]) the terminal does
    /// otherwise, and must: the part is **never inside the tree the program builds** (the program
    /// names every path of the tree, links among them, and a part in it is a path it can make a link
    /// of; its name is guessed from the handle) but where no path of the program reaches, in a
    /// folder of the terminal's own beside the folder's hidden root; it is created with `O_CREAT |
    /// O_EXCL | O_NOFOLLOW` and written by the descriptor, never by a path again; and the file is
    /// given the next free name in its folder (`name 2`) when it lands, by a hard link or an
    /// exclusive rename that fails where anything is, not by the name that was free when the entry
    /// was made.
    WriteFile {
        /// Identifies the request in the answer: the id of the program's `write`.
        write: u32,
        /// The handle, 32 lowercase hex digits.
        handle: String,
        /// Where the bytes go.
        offset: u64,
        /// The bytes, at most [`MAX_FILE_PIECE`].
        bytes: Vec<u8>,
        /// Whether these are the last: the file is complete once they are written.
        end: bool,
    },
    /// Throw away what has been written for the place to save whose handle this is: a write failed,
    /// the view ended before the program's last write, or the person gave the place up
    /// ([`Session::abandon_save`]) (specification §8.10). A terminal that has given a place up never
    /// gives its part the person's name; one that has named the file already has kept its promise and
    /// does not give the place up, so that what the program is told (`cancelled`) is so.
    AbortWrite {
        /// The handle.
        handle: String,
    },
    /// Make a pipe named `pipe` in the host's folder (§8.11, [`Session::offer_stage`]), call
    /// [`Session::pipe_ready`] with `stage` once it exists, then open it for writing (which waits
    /// for the program to open it for reading) and write into it the file of the handle the person
    /// gave, from `offset` to its end. The terminal checks that the file is still what it was when
    /// the person gave it (its size and the time it changed), as for [`Action::ReadFile`], and
    /// answers with [`Session::staged`]: how many bytes into the file the end was, or why it did
    /// not get there. Whatever the answer, the terminal closes the pipe and deletes it.
    StageFile {
        /// Identifies the transfer in the answers: the id of the program's `stage`.
        stage: u32,
        /// The handle, 32 lowercase hex digits.
        handle: String,
        /// Where in the file the bytes start.
        offset: u64,
        /// The name of the pipe: 32 lowercase hex digits, the host's own.
        pipe: String,
        /// As [`Action::ReadFile::carried`]: the file is one carried from another view, and the pipe
        /// is given its bytes as they come.
        carried: bool,
    },
    /// Make a pipe named `pipe` in the host's folder (§8.11, [`Session::offer_stage`]), call
    /// [`Session::pipe_ready`] with `fetch` once it exists, then open it for reading (which waits
    /// for the program to open it for writing) and write what comes, from `offset`, to the part
    /// beside the place of the handle the person chose, as [`Action::WriteFile`] does, until `size`
    /// bytes of the file are there; the part then takes the person's name, never in place of a file
    /// that is there. It answers with
    /// [`Session::fetched`]: how long the file is, or why it did not come. Whatever the answer, the
    /// terminal closes the pipe and deletes it. A part that holds `offset` bytes is the one the
    /// bytes are added to; for `offset` 0 the terminal makes it anew.
    FetchFile {
        /// Identifies the transfer in the answers: the id of the program's `fetch`.
        fetch: u32,
        /// The handle, 32 lowercase hex digits.
        handle: String,
        /// Where in the file the bytes sent start.
        offset: u64,
        /// The length of the whole file.
        size: u64,
        /// The name of the pipe: 32 lowercase hex digits, the host's own.
        pipe: String,
    },
    /// Make an entry of the folder whose place has this handle (specification §8.12,
    /// [`Session::grant_dropped_folder`]), and answer with [`Session::entry_made`] and `make`. The
    /// terminal builds the folder where the person cannot see it, beside the place the person let
    /// the drag go on, and gives it its name only when [`Action::FinishFolder`] says so. `parts`
    /// is the path of the entry inside the folder, each part a name the session has held to
    /// [`pencere_wire::tree::parts`]. The terminal makes the folders on the way that are not there
    /// yet, and **never follows a link**: not one in the path, whatever the disk calls its parts
    /// ([`EntryError::Link`]; the session refuses by the names it has seen, the terminal by what it
    /// finds), and not the target of one it makes. A folder there already is the folder an entry
    /// that is a folder asks for; where something that is not a folder is at a part that has to be
    /// one, or at the path of a folder, the answer is [`EntryError::Exists`]. An [`Entry::File`] is
    /// made no part until its first bytes: the [`Action::WriteFile`]s and [`Action::FetchFile`]s of
    /// its handle are the file's, whose last gives it its name in the folder; and a file or a link
    /// whose name is taken is given the next free one (`name 2`), never put in place of what is
    /// there; the file when it lands, a link when it is made, and the answer is
    /// [`Session::entry_made`] with the name a link landed under where it is not the one asked, for
    /// the session holds links by it. An [`Entry::Link`] is made with the target as it is, which is
    /// never read; a terminal that cannot answers [`EntryError::Unsupported`].
    ///
    /// The terminal makes every entry **relative to the folder it holds open**, one part at a time
    /// (`mkdirat`, `openat` with `O_NOFOLLOW`, `symlinkat`), never by a joined absolute path: a path
    /// of 1024 bytes ([`pencere_wire::tree::MAX_PATH`]) joined to where the folder is can pass the
    /// system's `PATH_MAX` (1024 on macOS), and a joined path is followed through whatever its parts
    /// have become. The part of a file is kept out of the tree (see [`Action::WriteFile`]).
    MakeEntry {
        /// Identifies the request in the answer: the id of the program's `make`.
        make: u32,
        /// The handle of the folder's place.
        folder: String,
        /// The path of the entry inside the folder.
        parts: Vec<String>,
        /// What it is.
        entry: Entry,
    },
    /// Give the folder whose place has this handle its name, in one step and never in place of what
    /// is there: the name the terminal gave it when it made the place, or the next free one
    /// (`name 2`) where that is taken **when it is given**, by a rename that fails where anything is
    /// (`renamex_np` with `RENAME_EXCL` on macOS, `renameat2` with `RENAME_NOREPLACE` on Linux; not
    /// a look and then a rename, which replaces an empty folder made between the two), trying the
    /// next name when it fails. The writes of its files have been written (specification §8.12).
    /// Answer with [`Session::folder_finished`] and `finish`.
    FinishFolder {
        /// Identifies the request in the answer: the id of the program's `finish`.
        finish: u32,
        /// The handle of the folder's place.
        folder: String,
        /// What of the folder the program could not send (§8.12): for a host that tells whoever
        /// takes the folder, as it is listed (§8.14); one that does not has no use for it.
        left: Vec<message::Left>,
    },
    /// List the folder the person gave, which has this handle ([`Session::grant_folder`]), a page at a
    /// time, in the order the host finds the entries, depth first: a folder before what is in it.
    /// The folder is walked relative to the folder the host holds open, one part at a time, and a
    /// link is listed as a link and never followed. Each page comes to at most `budget` bytes of
    /// payload ([`pencere_wire::message::MAX_LISTED_BYTES`]) and the last has `end`. A host whose
    /// folder is still being written may wait for the next entry. Answer with
    /// [`Session::folder_listed`] and `list`.
    ListFolder {
        /// Identifies the request in the answer: the id of the program's `list`.
        list: u32,
        /// The handle of the folder.
        folder: String,
        /// The most bytes the page may come to.
        budget: usize,
    },
    /// Open the file of the folder the person gave (a handle from [`Session::grant_folder`]) at
    /// this path, relative to the folder the host holds open: one part at a time, without
    /// following a link (`openat` with `O_NOFOLLOW`; a link, or a link among the parts, is
    /// [`ReadError::Link`], a folder is [`ReadError::Kind`]), and make `file` the handle the program
    /// reads it by, with `ReadFile` actions that name it. Answer with [`Session::folder_opened`]
    /// and `open`.
    OpenInFolder {
        /// Identifies the request in the answer: the id of the program's `open`.
        open: u32,
        /// The handle of the folder.
        folder: String,
        /// The path of the file inside the folder.
        parts: Vec<String>,
        /// The handle the session made for the file.
        file: String,
    },
    /// Let go of these handles: the program forgot them, or the view ended. A host drops what it
    /// holds for them (the open files, the folder it holds open, what it kept of a file that was
    /// still being written). No answer is wanted, and a `ReadFile` that is out for one may still be
    /// answered, which the session ignores.
    LetGo {
        /// The handles of folders and files.
        handles: Vec<String>,
    },
    /// Throw away what has been built for the folder whose place has this handle, the folder and
    /// everything in it, and make nothing more of it: the person or the program gave it up, a disk
    /// with no room stopped it, or the view ended before the folder was finished (§8.12, §10.2).
    /// The [`Action::AbortWrite`] of the places under it come first. A terminal that has given the
    /// folder its name has kept its promise and throws nothing away. It may come after an
    /// [`Action::FinishFolder`] the terminal has not answered: the answer decides what the program
    /// is told ([`Session::folder_finished`]), so a terminal that had named the folder before it
    /// heard says so (`Ok`), and one that threw it away says it did not (`Err`).
    AbortFolder {
        /// The handle of the folder's place.
        folder: String,
    },
    /// Stop the transfer whose [`Action::StageFile`] or [`Action::FetchFile`] had this id: close its
    /// pipe and delete it, and give up the bytes in flight. The program took it back, or its view
    /// ended (specification §8.11, §10.2). A part that a fetch had written is thrown away by the
    /// [`Action::AbortWrite`] that follows. No answer to the transfer is wanted after this.
    Unstage {
        /// The id the transfer began with.
        transfer: u32,
    },
    /// The program opened the listener a [`Session::probe`] asked for (§4.10): connect, by the route
    /// being tried, to `port` of the loopback of the program's machine, and read 32 bytes. If they
    /// are the digits of `token` the route reaches the loopback of the program's machine; if the
    /// connection is refused, or ends short, or gives other bytes, it has not shown that it does and
    /// the host has no route. The session does no more with the probe: it is answered.
    ProbeConnect {
        /// The id [`Session::probe`] gave.
        probe: u32,
        /// The port of the listener, from 1 to 65535.
        port: u16,
        /// The 32 lowercase hex digits the connection gives back.
        token: String,
    },
    /// The program has no listener to give (§4.10): the route has not shown where it ends, and the
    /// host has no route.
    ProbeFailed {
        /// The id [`Session::probe`] gave.
        probe: u32,
        /// Why: `busy` (a listener is up already; ask again later), `io` or `invalid`, or a word a
        /// later version says.
        code: String,
    },
    /// The program said where, on its machine, the file or folder of a handle [`Session::grant_lend`]
    /// made is (`lend`, §8.13), and the session has answered it with a `lent`. Nothing is asked of
    /// the terminal: it keeps the words for the view the person carried the file to, which is
    /// handed the path, the `mark` and the token of the program's `here` only when the terminal
    /// found the two views on one machine (§4.11).
    Lent {
        /// The handle [`Session::grant_lend`] made.
        handle: String,
        /// The path, absolute, of the program's machine.
        path: String,
        /// The program's words about what is at the path, which only the program reads again.
        mark: String,
    },
    /// The view is to forget the files of these names (`sha256:` and a digest), which the program
    /// let go of: a view the terminal draws itself drops what it decoded of them (§8.8).
    ForgetFiles(Vec<String>),
    /// Show the Open panel for the view that runs, and call [`Session::panel_closed`] with `panel`
    /// when the person has answered. Each file chosen is granted a handle
    /// ([`Session::grant_file`]) and handed to the view as a file it was given (§8.9).
    Pick {
        /// Identifies the panel.
        panel: u32,
        /// Whether the person may choose more than one file.
        multiple: bool,
    },
    /// Show the Save panel for the view that runs, with the name it proposes, and call
    /// [`Session::panel_closed`] with `panel` when the person has answered. The place chosen is
    /// granted a handle ([`Session::grant_save`]) and handed to the view (§8.10).
    Save {
        /// Identifies the panel.
        panel: u32,
        /// The name the view proposes.
        name: String,
        /// The media type the view gives the file, if it does.
        media_type: Option<String>,
    },
    /// The view ended, or its open did, and why: nothing is asked of the terminal, which may
    /// write it where an end is looked for (its log). Every end of a view comes with one, after
    /// the actions of that end, so that a view that went is told apart from one that never came,
    /// and an end the program is not told (the program ended, a restart) leaves a trace too. A
    /// program offered its view again after a restart that does not open it in time ends one as
    /// well ([`Ended::NotOpenedAgain`]).
    Ended(Ending),
}

/// How a view ended ([`Action::Ended`]): why, and whether it had started. Read as a sentence
/// (`Display`): `the view ended: the person closed it`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ending {
    /// Why it ended.
    pub why: Ended,
    /// Whether the view had started: not when its open ended (refused, its files late, a failure,
    /// the person's no) or it was never opened again.
    pub ran: bool,
}

/// Why a view ended ([`Ending`]).
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum Ended {
    /// The program ended: it said `bye`, or the terminal saw it go (§10.3).
    ProgramEnded,
    /// The person closed the view (§10.5).
    Person,
    /// The page asked to close (§10.6).
    Page,
    /// The program closed the view and goes on (§10.8).
    Dismissed,
    /// The terminal starts the view again (§10.7): the program is offered it.
    Restarted,
    /// The view failed, or its open did, with this code (`view`, `timeout`, or the code an open
    /// was refused with: `screen`, `manifest`…) and the words of the failure, where it has them
    /// (§10.6). This is what the program is told.
    Failed {
        /// The code of the `closed`.
        code: &'static str,
        /// What the view failed with, as the program is told it.
        words: Option<String>,
    },
    /// The program was offered its view again after a restart and did not open it in the time the
    /// terminal waited (§10.7).
    NotOpenedAgain,
}

impl std::fmt::Display for Ending {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(if self.ran {
            "the view ended: "
        } else {
            "the view did not start: "
        })?;
        match &self.why {
            Ended::ProgramEnded => f.write_str("the program ended"),
            Ended::Person => f.write_str("the person closed it"),
            Ended::Page => f.write_str("the page closed it"),
            Ended::Dismissed => f.write_str("the program closed it"),
            Ended::Restarted => f.write_str("the terminal starts it again"),
            Ended::Failed { code, words: None } => write!(f, "it failed ({code})"),
            Ended::Failed {
                code,
                words: Some(words),
            } => write!(f, "it failed ({code}): {words}"),
            Ended::NotOpenedAgain => {
                f.write_str("the program did not open it again after the terminal started it again")
            }
        }
    }
}

/// Counts of what the session saw and dropped, for diagnostics.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Diagnostics {
    /// Frames that were not well-formed.
    pub malformed: u64,
    /// Frames over the frame limit.
    pub too_long: u64,
    /// Chunks that did not continue their message.
    pub chunk_order: u64,
    /// Messages dropped for another that began.
    pub abandoned: u64,
    /// Messages over the message limit.
    pub message_too_long: u64,
    /// Messages ignored: unknown kind, wrong direction, invalid payload, wrong
    /// moment; and answers to a question that is no longer the one asked.
    pub ignored: u64,
    /// Messages of a page that the host handled itself (`context`, `close`, `link`,
    /// specification §9.4).
    pub read: u64,
    /// Messages the session could not write: a frame cannot carry the text, or it is over the
    /// limit toward the program. A message of a view within its own limit (§9.3) is never one.
    pub unwritable: u64,
}

impl Diagnostics {
    fn record(&mut self, error: DecodeError) {
        let counter = match error {
            DecodeError::Malformed => &mut self.malformed,
            DecodeError::TooLong => &mut self.too_long,
            DecodeError::ChunkOrder => &mut self.chunk_order,
            DecodeError::Abandoned => &mut self.abandoned,
            DecodeError::MessageTooLong => &mut self.message_too_long,
            // A drop the wire learns to name later is still a frame that did not follow it.
            _ => &mut self.malformed,
        };
        *counter = counter.saturating_add(1);
    }
}

// ---- internal state --------------------------------------------------------

enum Stage {
    /// Waiting for the files named in `need`.
    Files(Receiving),
    /// Nothing is missing; the view has not started.
    Ready,
    /// The person is being asked the question with this id.
    Consent { id: u32 },
}

struct Opening {
    /// The id of the `open`, for the `re` of what answers it.
    open: u32,
    kind: ViewKind,
    version: String,
    bundle: Manifest,
    stage: Stage,
    /// What the program calls itself and its view, and its icons, as the terminal may draw them.
    program: Option<String>,
    title: Option<String>,
    icons: Vec<Icon>,
    takes: Vec<Kind>,
    /// What a page asks to reach; `None` for the other kinds, and for a page that asks nothing.
    access: Option<Access>,
}

struct Live {
    kind: ViewKind,
    bundle: Manifest,
    /// What the person allowed.
    grant: Grant,
    /// The `context` last told to a page, as JSON text.
    context: Option<String>,
    /// The questions about links that are open (specification §9.7).
    links: Vec<u32>,
    /// What is attached, the person's files, the panel (specification §8.8 to §8.10).
    files: files::Files,
    /// The `probe` that is out, until it is answered or the view ends (§4.10).
    probe: Option<probing::Out>,
    /// What the program said it takes while it runs (§10.9).
    takes: Vec<Kind>,
}

/// What ended a view.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Cause {
    /// The program ended: it is not told.
    Program,
    /// The person closed the view.
    User,
    /// The page asked to close.
    View,
    /// The open or the view failed, with this code.
    Failed(&'static str),
    /// The host is starting the view again.
    Restart,
    /// The program asked for the view to close and goes on running; carries the
    /// id of its `dismiss`, which the `closed` that tells it answers.
    Dismissed(u32),
}

enum Phase {
    Idle,
    Opening(Box<Opening>),
    Live(Box<Live>),
}

/// One pane's conversation with one program. See the [module](self) documentation.
pub struct Session<S: Store, E: Entropy> {
    config: Config,
    context: ViewContext,
    store: S,
    entropy: E,
    ids: Ids,
    /// The id of the last question about a link ([`Action::OpenLink`]).
    links: u32,
    /// The id of the last panel ([`Action::Pick`], [`Action::Save`]).
    panels: u32,
    /// The id of the last question put to the person ([`Consent::id`]).
    questions: u32,
    token: Option<Token>,
    /// The kinds of view, with their versions, that the `welcome` which issued the outstanding
    /// token offered: what an `open` with the token may ask for (specification §6.4).
    offered: Vec<ViewOffer>,
    /// The token the view that is opening or open was opened with. The
    /// `open` spends it, and it stays the view's identity until the view has
    /// closed: the program's `bye` is believed only with it (§10.3).
    view_token: Option<Token>,
    /// The outstanding token came with an unsolicited `welcome` (§10.7).
    restart_offer: bool,
    /// The words a view the terminal draws itself failed with, for the `closed` of the close
    /// that is running (specification §9.8).
    failure: Option<String>,
    ended: bool,
    observed: Observed,
    allow_opens: bool,
    /// Whether the host closes a view at the program's request (`dismiss`, §10.8).
    dismiss: bool,
    /// The host's folder on the program's machine, if it has one to offer (§8.11).
    stage: Option<StageDir>,
    /// Whether the host proves its own route with a `probe` (§4.10).
    probe: bool,
    /// Whether the host makes a place of a folder for the program to write a tree into (§8.12).
    folder_write: bool,
    /// Whether the host makes a handle of a folder the person gave, which the program lists and opens
    /// (§8.14, [`Session::offer_folder_read`]).
    folder_read: bool,
    /// Whether the host tells programs apart by machine with a `here` (§4.11).
    here_offered: bool,
    /// Whether the host asks a program for the path of what was carried from its view (§8.13).
    lend_offered: bool,
    /// The token the latest `welcome` gave the program for its `here` (§4.11), and what the program
    /// has said of it since.
    here: Option<carrying::Here>,
    phase: Phase,
    /// What the view that runs has attached, which a thread other than the session's can read
    /// (`attached_files`). Every view's files are put in it and emptied from it.
    attached: AttachedFiles,
    stream: StreamDecoder,
    body: BodyDecoder,
    actions: Vec<Action>,
    diagnostics: Diagnostics,
}

/// The names of the features a welcome lists, as many as the host offers.
struct FeatureNames {
    names: [&'static str; 7],
    len: usize,
}

impl FeatureNames {
    fn listed(&self) -> &[&'static str] {
        self.names.get(..self.len).unwrap_or_default()
    }
}

impl<S: Store, E: Entropy> Session<S, E> {
    /// A session for a pane whose program has not said anything yet.
    pub fn new(config: Config, store: S, entropy: E) -> Self {
        let context = config.view.clone();
        Self {
            config,
            context,
            store,
            entropy,
            ids: Ids::new(),
            links: 0,
            panels: 0,
            questions: 0,
            token: None,
            offered: Vec::new(),
            view_token: None,
            restart_offer: false,
            failure: None,
            ended: false,
            observed: Observed::default(),
            allow_opens: true,
            dismiss: true,
            stage: None,
            probe: false,
            folder_write: false,
            folder_read: false,
            here_offered: false,
            lend_offered: false,
            here: None,
            phase: Phase::Idle,
            attached: AttachedFiles::default(),
            stream: StreamDecoder::new(Direction::ToHost),
            body: BodyDecoder::new(Direction::ToHost),
            actions: Vec::new(),
            diagnostics: Diagnostics::default(),
        }
    }

    // ---- input: the program's output -------------------------------------

    /// Feeds raw bytes of the program's output. They may be cut anywhere.
    pub fn feed(&mut self, bytes: &[u8]) {
        let mut events = Vec::new();
        self.stream.feed(bytes, &mut events);
        self.events(events);
    }

    /// An APC string begins in the program's output (the terminal's parser found
    /// `ESC _`).
    pub fn apc_start(&mut self) {
        self.body.start();
    }

    /// A piece of the body of the APC string that began.
    pub fn apc_put(&mut self, data: &[u8]) {
        let mut events = Vec::new();
        self.body.put(data, &mut events);
        self.events(events);
    }

    /// The APC string ended; `cancelled` is whether the parser abandoned it.
    pub fn apc_end(&mut self, cancelled: bool) {
        let mut events = Vec::new();
        self.body.end(cancelled, &mut events);
        self.events(events);
    }

    fn events(&mut self, events: Vec<Event>) {
        for event in events {
            match event {
                Event::Message(message) => self.message(message),
                Event::Error(error) => self.diagnostics.record(error),
            }
        }
    }

    /// Handles a message a decoder delivered.
    pub fn message(&mut self, message: Message) {
        // While a prompt is edited the host ignores the protocol (§6.2).
        if self.observed.prompt_editing {
            self.ignored();
            return;
        }
        match message.kind.as_str() {
            "hello" => self.on_hello(&message),
            "open" => self.on_open(&message),
            "file" => self.on_file(&message),
            "attach" => self.on_attach(&message),
            "detach" => self.on_detach(&message),
            "read" => self.on_read(&message),
            "write" => self.on_write(&message),
            "stage" => self.on_stage(&message),
            "fetch" => self.on_fetch(&message),
            "unstage" => self.on_unstage(&message),
            "make" => self.on_make(&message),
            "finish" => self.on_finish(&message),
            "list" => self.on_list(&message),
            "open-file" => self.on_open_file(&message),
            "forget" => self.on_forget(&message),
            "probed" => self.on_probed(&message),
            "here" => self.on_here(&message),
            "lend" => self.on_lend(&message),
            "msg" => self.on_msg(&message),
            "bye" => self.on_bye(&message),
            "dismiss" => self.on_dismiss(&message),
            // A kind this version does not know, or one that only the host
            // sends: ignored (§4.5).
            _ => self.ignored(),
        }
    }

    // ---- input: the terminal ---------------------------------------------

    /// Tells the session what the terminal can see of the pane.
    pub fn observe(&mut self, observed: Observed) {
        self.observed = observed;
    }

    /// Sets whether the host's own policy lets a program open a view; when it
    /// does not, an `open` is refused with `policy`.
    pub fn allow_opens(&mut self, allow: bool) {
        self.allow_opens = allow;
    }

    /// Sets whether the host closes a view at the program's request (`dismiss`, §10.8), which every
    /// session does unless told: a host that does not leaves it out of the `features` of its
    /// `welcome`s from now on, and a `dismiss` that comes all the same is ignored, the view staying
    /// as it is.
    pub fn offer_dismiss(&mut self, offer: bool) {
        self.dismiss = offer;
    }

    /// The program ended: the terminal saw the foreground process group change or the stream end,
    /// or checked a shell integration mark that says the command finished against an observation of
    /// its own (a mark in the stream is no observation by itself: §10.3 and §14 say whoever can write
    /// the stream can write it, so a host with no observation of its own, as for a program on another
    /// machine, closes no view for a mark; that program ends with its `bye`, the transport or the
    /// person). The view is closed and nothing is written until a `hello` says a program is there
    /// again.
    pub fn program_ended(&mut self) {
        self.ended = true;
        self.token = None;
        self.view_token = None;
        self.restart_offer = false;
        self.close(Cause::Program, None);
    }

    /// The person closes the view (§10.5). The view is gone at once, and the program is told
    /// `closed` with reason `user`.
    pub fn close_view(&mut self) {
        self.close(Cause::User, None);
    }

    /// Starts the view again after something that restores a screen without
    /// restoring messages (a reconnection, a hand-over to another host process;
    /// §10.7): the host writes an unsolicited `welcome` with a new token and
    /// `restart`, and the program that has a view open opens it again.
    pub fn restart(&mut self) {
        match self.phase {
            Phase::Idle => self.offer_restart(),
            Phase::Opening(_) | Phase::Live(_) => self.close(Cause::Restart, None),
        }
    }

    /// A wait the terminal chose has run out. What it ends depends on what is
    /// being waited for: the files of an open or the person (the open ends with
    /// `error`, `timeout`), the program's `open` after a restart (the token is
    /// forgotten).
    pub fn timed_out(&mut self) {
        match &self.phase {
            Phase::Opening(_) => self.fail("timeout"),
            Phase::Idle if self.restart_offer => {
                self.token = None;
                self.restart_offer = false;
                self.actions.push(Action::Ended(Ending {
                    why: Ended::NotOpenedAgain,
                    ran: false,
                }));
            }
            Phase::Idle | Phase::Live(_) => {}
        }
    }

    /// The pane was resized (§7.2): a page is told if it runs.
    pub fn set_size(&mut self, size: Size) {
        self.context.size = size;
        self.context_changed();
    }

    /// The terminal's look changed: a page is told if it runs.
    pub fn set_theme(&mut self, theme: Theme) {
        self.context.theme = theme;
        self.context_changed();
    }

    /// The person's language and region (BCP 47) and time zone (IANA) changed, or became known:
    /// a page is told if it runs.
    pub fn set_locale(&mut self, locale: Option<String>, time_zone: Option<String>) {
        self.context.locale = locale;
        self.context.time_zone = time_zone;
        self.context_changed();
    }

    /// The person's setting for less motion changed: a page is told if it runs.
    pub fn set_reduce_motion(&mut self, reduce_motion: bool) {
        self.context.reduce_motion = reduce_motion;
        self.context_changed();
    }

    // ---- input: the person ------------------------------------------------

    /// The person's answer to the question [`Action::Consent`] asked, whose
    /// [`id`](Consent::id) is `id`. It is cut down to what the page asked for,
    /// whatever it says.
    ///
    /// An answer to a question that is no longer the one being asked, because the
    /// open it was about has ended ([`Action::WithdrawConsent`]) or the person has
    /// answered it already, changes nothing: the program can open another view at
    /// once, and an answer must not settle the question of a view the person has not
    /// been shown.
    pub fn consent(&mut self, id: u32, grant: Grant) {
        let asked = matches!(
            &self.phase,
            Phase::Opening(open) if matches!(&open.stage, Stage::Consent { id: asked } if *asked == id)
        );
        if !asked {
            self.ignored();
            return;
        }
        let Some(open) = self.take_opening() else {
            return;
        };
        let grant = match &open.access {
            Some(access) => grant.within(access),
            None => Grant::none(),
        };
        self.start(*open, grant);
    }

    // ---- output ----------------------------------------------------------

    /// Takes the actions the session has queued, in order.
    pub fn take_actions(&mut self) -> Vec<Action> {
        mem::take(&mut self.actions)
    }

    // ---- introspection ---------------------------------------------------

    /// Where the session stands.
    pub fn state(&self) -> State {
        match &self.phase {
            Phase::Opening(_) => State::Opening,
            Phase::Live(_) => State::Open,
            Phase::Idle if self.ended => State::Ended,
            Phase::Idle if self.token.is_some() => State::Offered,
            Phase::Idle => State::Idle,
        }
    }

    /// The manifest of the view that is opening or open.
    pub fn bundle(&self) -> Option<&Manifest> {
        match &self.phase {
            Phase::Opening(open) => Some(&open.bundle),
            Phase::Live(live) => Some(&live.bundle),
            Phase::Idle => None,
        }
    }

    /// The bytes and media type of the file at `path` of the bundle of the view
    /// that is open, which is all the host serves: nothing outside the manifest
    /// answers (§8.6).
    ///
    /// A view that has files beside its bundle is also served the files its program attached to
    /// it, by their names (`sha256:` and the digest, §8.8), as `application/octet-stream`: a view
    /// tells a picture by its bytes (§9.8). A manifest path has no `:`, so the two never meet.
    pub fn serve(&self, path: &str) -> Option<(String, Arc<[u8]>)> {
        let Phase::Live(live) = &self.phase else {
            return None;
        };
        if attached_digest(path).is_some() {
            return self
                .attached(path)
                .map(|bytes| ("application/octet-stream".to_owned(), bytes));
        }
        let file = live.bundle.file(path)?;
        Some((file.media_type.clone(), self.store.get(&file.digest)?))
    }

    /// The store.
    pub fn store(&self) -> &S {
        &self.store
    }

    /// The store, for the host to trim.
    pub fn store_mut(&mut self) -> &mut S {
        &mut self.store
    }

    /// What the session has seen and dropped.
    pub fn diagnostics(&self) -> &Diagnostics {
        &self.diagnostics
    }

    // ---- the program's messages ------------------------------------------

    fn ignored(&mut self) {
        self.diagnostics.ignored = self.diagnostics.ignored.saturating_add(1);
    }

    /// Takes the phase out and leaves `Idle` behind, so a caller must put a phase
    /// back on every path. A handler that expects one phase uses `take_opening`,
    /// which leaves any other phase where it is: a message at the wrong moment
    /// must not end a view that is running.
    fn take(&mut self) -> Phase {
        mem::replace(&mut self.phase, Phase::Idle)
    }

    /// Takes the phase out if an open is under way, and leaves it alone if not.
    fn take_opening(&mut self) -> Option<Box<Opening>> {
        match self.take() {
            Phase::Opening(open) => Some(open),
            other => {
                self.phase = other;
                None
            }
        }
    }

    /// Whether the hardening checks of §6.2 let the host answer a program.
    fn answers(&self) -> bool {
        let seen = &self.observed;
        !seen.prompt_editing
            && seen.shell_in_foreground != Some(true)
            && seen.tty_canonical_or_echo != Some(true)
    }

    fn issue_token(&mut self, restart: bool, offered: Vec<ViewOffer>) -> Token {
        let token = Token::from_bytes(&self.entropy.token_bytes());
        self.token = Some(token.clone());
        self.offered = offered;
        self.restart_offer = restart;
        // The token of `here` is of this `welcome` alone, and what the program said of the last
        // one is of a program that has not heard this.
        self.here = self
            .here_offered
            .then(|| carrying::Here::new(&mut self.entropy));
        token
    }

    /// What the `welcome` says the host supports: closing a view at the program's request, unless
    /// the host was told not to ([`Session::offer_dismiss`]), a folder on the program's machine
    /// if it was told where ([`Session::offer_stage`]), the proof of its own route if it was
    /// told to ([`Session::offer_probe`]) and a place for the folders the person drags out of a view
    /// if it was told to ([`Session::offer_folder_write`]), in that order.
    fn feature_names(&self) -> FeatureNames {
        let mut names = FeatureNames {
            names: [""; 7],
            len: 0,
        };
        for (listed, name) in [
            (self.dismiss, FEATURE_DISMISS),
            (self.stage.is_some(), FEATURE_STAGE),
            (self.probe, FEATURE_PROBE),
            (self.folder_write, FEATURE_FOLDER_WRITE),
            (self.folder_read, FEATURE_FOLDER_READ),
            (self.here_offered, FEATURE_HERE),
            (self.lend_offered, FEATURE_LEND),
        ] {
            if listed && let Some(slot) = names.names.get_mut(names.len) {
                *slot = name;
                names.len += 1;
            }
        }
        names
    }

    fn features<'a>(&'a self, names: &'a FeatureNames) -> Features<'a> {
        Features {
            names: names.listed(),
            stage: self.stage.as_ref(),
            here: self.here.as_ref().map(carrying::Here::token),
        }
    }

    /// The `views` and the `opens` of the `welcome` that answers a `hello` (specification §5.2):
    /// [`match_views`] with the views this host's configuration offers.
    fn offer_for(&self, listed: &[ViewOffer]) -> (Vec<ViewOffer>, Vec<ViewOffer>) {
        match_views(&self.config.views, listed)
    }

    fn on_hello(&mut self, message: &Message) {
        if !self.answers() {
            self.ignored();
            return;
        }
        let Some(hello) = crate::json::from_object::<Hello>(&message.payload) else {
            self.ignored();
            return;
        };
        // A program that lists no kind of view cannot be offered one: it is not a hello.
        if hello.views.is_empty() {
            self.ignored();
            return;
        }
        // A hello means a program is reading the tty.
        self.ended = false;
        let version = SUPPORTED_VERSIONS
            .iter()
            .rev()
            .copied()
            .find(|v| hello.versions.contains(v));
        let payload = match version {
            Some(version) => {
                let (offered, opens) = self.offer_for(&hello.views);
                let token = self.issue_token(false, offered.clone());
                let names = self.feature_names();
                message::welcome_offer(
                    version,
                    token.as_str(),
                    &self.config.host,
                    &self.features(&names),
                    &offered,
                    &opens,
                    false,
                )
            }
            None => message::welcome_unsupported(&self.config.host),
        };
        self.send("welcome", Some(message.id), &payload);
    }

    fn offer_restart(&mut self) {
        if !self.answers() {
            return;
        }
        self.ended = false;
        // No `hello` asked: every kind the host opens with every version of it, in the host's
        // order. The program that restarts a view chooses among them as it did from the first
        // `welcome`. It is what a `hello` that listed all of them would be answered with, so it
        // is `offer_for`'s answer to that list and the one rule of what a `welcome` offers.
        let listed: Vec<ViewOffer> = self
            .config
            .views
            .iter()
            .map(|offer| ViewOffer {
                kind: offer.kind.name().to_owned(),
                versions: offer.versions.clone(),
            })
            .collect();
        let (offered, _) = self.offer_for(&listed);
        let token = self.issue_token(true, offered.clone());
        let version = SUPPORTED_VERSIONS.last().copied().unwrap_or(1);
        let names = self.feature_names();
        let payload = message::welcome_offer(
            version,
            token.as_str(),
            &self.config.host,
            &self.features(&names),
            &offered,
            &[],
            true,
        );
        self.send("welcome", None, &payload);
    }

    fn refuse(&mut self, open: u32, code: &str) {
        self.send(
            "closed",
            Some(open),
            &message::closed(Reason::Refused, Some(code), None),
        );
    }

    /// Refuses an `open` that carried the outstanding token while no view was opening or open:
    /// the program is told `closed`, as for any refusal, and so is the terminal, as the end of a
    /// view that did not start ([`Ended::Failed`] with the refusal's code). The token is spent,
    /// so this is the last the terminal hears of that open, and of a restart it offered: without
    /// the word it would go on believing the program has, or may yet open, its view.
    ///
    /// Not for an `open` with a wrong token, which anyone who can write the stream can send, nor
    /// for one that finds a view under way, which goes on.
    fn turn_down(&mut self, open: u32, code: &'static str) {
        self.refuse(open, code);
        self.actions.push(Action::Ended(Ending {
            why: Ended::Failed { code, words: None },
            ran: false,
        }));
    }

    fn on_open(&mut self, message: &Message) {
        if self.ended {
            self.ignored();
            return;
        }
        // The token first, before anything else in the payload (§6.4).
        let presented = match message::probe_token(&message.payload) {
            TokenProbe::NotJson => {
                self.ignored();
                return;
            }
            TokenProbe::NoToken => None,
            TokenProbe::Token(token) => Some(token),
        };
        let matched = match (&self.token, &presented) {
            (Some(outstanding), Some(presented)) => outstanding.matches(presented),
            _ => false,
        };
        if !matched {
            // A wrong token leaves the outstanding one alone, so a hostile
            // stream cannot use up the token of the program that is running.
            // The refusal goes into the same input as the answer to a hello, and
            // a stream anyone can write to can send an `open` as easily as a
            // `hello`: where a hello would go unanswered, so does this.
            if self.answers() {
                self.refuse(message.id, "token");
            } else {
                self.ignored();
            }
            return;
        }
        // Spent by the first open that carries it, whatever comes of it.
        let spent = self.token.take();
        let offered = mem::take(&mut self.offered);
        self.restart_offer = false;
        if !matches!(self.phase, Phase::Idle) {
            self.refuse(message.id, "busy");
            return;
        }
        if self.observed.alternate_screen == Some(false) {
            self.turn_down(message.id, "screen");
            return;
        }
        let Some(body) = crate::json::from_object::<OpenBody>(&message.payload) else {
            self.turn_down(message.id, "manifest");
            return;
        };
        let takes = body.takes();
        // The kind of view and its version are the program's to say and nothing the host infers
        // from the files (§6.3); a payload that does not say, or has no bundle, is malformed.
        let (Some(view), Some(version), Some(raw)) =
            (body.view.as_deref(), body.version.as_deref(), body.bundle)
        else {
            self.turn_down(message.id, "manifest");
            return;
        };
        // What is malformed comes first, all of it, and then what is too big (§6.4 puts
        // `manifest` before `limit`): an `open` that is both is refused as malformed.
        let Ok(bundle) = Manifest::shape(raw) else {
            self.turn_down(message.id, "manifest");
            return;
        };
        // A name that is not in the table of kinds is not one the `welcome` offered: it is
        // refused below, after the checks that do not need to know what it stands for.
        let kind = ViewKind::from_name(view);
        let entry = bundle.entry_file();
        if let Some(kind) = kind {
            // The bundle has to be of the kind the program says: the entry of a page is an HTML
            // document, and that of a view the terminal draws itself is its script.
            if entry.is_none_or(|entry| entry.media_type != kind.entry_type()) {
                self.turn_down(message.id, "manifest");
                return;
            }
        }
        // What a page asks to reach is read for a page only. An `access` that lists more than a
        // person could read is a limit, which is told after the shape of all of it is known.
        let mut access_over = false;
        let access = match (kind, body.access) {
            (Some(ViewKind::Web), Some(raw)) => match Access::from_json(raw.get()) {
                Ok(access) => Some(access),
                Err(AccessError::Limit) => {
                    access_over = true;
                    None
                }
                Err(AccessError::Malformed) => {
                    self.turn_down(message.id, "manifest");
                    return;
                }
            },
            _ => None,
        };
        if access_over
            || bundle.within(self.config.limits).is_err()
            || (kind.is_some_and(ViewKind::is_native)
                && entry.is_some_and(|entry| entry.size > self.config.native_entry_limit))
        {
            self.turn_down(message.id, "limit");
            return;
        }
        let kind = match kind {
            Some(kind)
                if offered
                    .iter()
                    .any(|o| o.kind == view && o.versions.iter().any(|v| v == version)) =>
            {
                kind
            }
            _ => {
                self.turn_down(message.id, "unsupported");
                return;
            }
        };
        if !self.allow_opens {
            self.turn_down(message.id, "policy");
            return;
        }
        let missing = bundle.missing(|digest| self.store.contains(digest));
        let list: Vec<String> = missing.iter().map(ToString::to_string).collect();
        self.send("need", Some(message.id), &message::need(&list));
        let stage = if missing.is_empty() {
            Stage::Ready
        } else {
            Stage::Files(Receiving::new(&bundle, &missing))
        };
        let waiting = matches!(stage, Stage::Files(_));
        // The view is the one this token opened. A refused open, a busy one
        // above all, has left the token of the view that runs where it was.
        self.view_token = spent;
        self.phase = Phase::Opening(Box::new(Opening {
            open: message.id,
            kind,
            version: version.to_owned(),
            bundle,
            stage,
            program: body.program.as_deref().and_then(text::label),
            title: body.title.as_deref().and_then(text::label),
            icons: icon::read(body.icons.as_deref()),
            takes,
            access,
        }));
        if !waiting {
            self.begin();
        }
    }

    fn on_file(&mut self, message: &Message) {
        let Some(digest) = message.digest().and_then(Digest::parse) else {
            self.ignored();
            return;
        };
        // While the view runs, a file is one an `attach` waits for, or nobody's (§8.8).
        if matches!(self.phase, Phase::Live(_)) {
            if !self.attached_file(&digest, &message.payload) {
                self.ignored();
            }
            return;
        }
        let Some(mut open) = self.take_opening() else {
            self.ignored();
            return;
        };
        let Stage::Files(receiving) = &mut open.stage else {
            self.phase = Phase::Opening(open);
            self.ignored();
            return;
        };
        let received = receiving.accept(&digest, &message.payload);
        let complete = receiving.is_complete();
        self.phase = Phase::Opening(open);
        match received {
            Received::Ignored => self.ignored(),
            Received::Failed(_) => self.fail("bundle"),
            Received::Verified(file) => {
                self.store.insert(file);
                if complete {
                    self.files_complete();
                }
            }
        }
    }

    fn files_complete(&mut self) {
        let held = match &self.phase {
            Phase::Opening(open) => open.bundle.is_held(|digest| self.store.contains(digest)),
            _ => return,
        };
        // A store may drop an entry at any time (§8.5), including one just kept.
        if held {
            self.begin();
        } else {
            self.fail("bundle");
        }
    }

    /// The files are here (or none were missing): a view the terminal draws itself starts at
    /// once, and so does a page that asked for nothing to reach. A page that did is not started
    /// before the person has been asked (specification §8.3, §12.2).
    fn begin(&mut self) {
        let Some(mut open) = self.take_opening() else {
            return;
        };
        let Some(mut question) = open.access.as_ref().and_then(Access::consent) else {
            self.start(*open, Grant::none());
            return;
        };
        self.questions = self.questions.checked_add(1).unwrap_or(1);
        question.id = self.questions;
        question.program.clone_from(&open.program);
        question.title.clone_from(&open.title);
        open.stage = Stage::Consent { id: question.id };
        self.phase = Phase::Opening(open);
        self.actions.push(Action::Consent(question));
    }

    /// Starts the view of an open whose files are held and whose person has been asked, if there
    /// was a question, with `grant` as the answer.
    fn start(&mut self, open: Opening, grant: Grant) {
        let Opening {
            kind,
            version,
            bundle,
            program,
            title,
            icons,
            takes,
            access,
            ..
        } = open;
        let web = kind == ViewKind::Web;
        let context = web.then(|| page::context_text(&self.context, &grant));
        let files = files::Files::new(kind, self.attached.clone());
        let start = ViewStart {
            kind,
            version,
            grant: grant.clone(),
            policy: if web {
                sandbox::content_security_policy(access.as_ref(), &grant)
            } else {
                String::new()
            },
            allow: if web {
                grant.allow_attribute()
            } else {
                String::new()
            },
            program,
            title,
            icons,
            takes: takes.clone(),
            context: context.clone(),
        };
        self.phase = Phase::Live(Box::new(Live {
            kind,
            bundle,
            grant,
            context,
            links: Vec::new(),
            files,
            probe: None,
            takes,
        }));
        self.actions.push(Action::StartView(Box::new(start)));
    }

    /// A `msg` of the program: while a view is open it is for the view, and goes to it as it
    /// is, unread (specification §9.3). Whoever can write the stream can send this, so it is held
    /// to being an object (a view reads nothing else) and to the size one message may have; for a
    /// page, to not being named like one of the host's own messages (§9.4). Before the view runs,
    /// and after it has closed, it is dropped.
    fn on_msg(&mut self, message: &Message) {
        let web = match &self.phase {
            Phase::Live(live) => live.kind == ViewKind::Web,
            Phase::Idle | Phase::Opening(_) => {
                self.ignored();
                return;
            }
        };
        let payload = &message.payload;
        // The same reader tells a message of the host's own from one of the six in a page's
        // direction, and in a view's own that it is an object at all.
        // The size is the one of the text before the wire escaped it (§9.3): a program writes
        // ASCII, and is not held to less than a page that has no need to.
        let passes = crate::json::unescaped_len(payload) <= MAX_VIEW_MESSAGE
            && if web {
                page::to_page(payload)
            } else {
                page::is_object(payload)
            };
        if passes {
            self.actions.push(Action::ToView(payload.clone()));
        } else {
            self.ignored();
        }
    }

    /// The program ended, if it says so with the token that opened the view. The
    /// stream may be written by anyone and `bye` has no answer to read, so a
    /// `bye` that carries no token, another token, or arrives when no view is
    /// opening or open, changes nothing (§10.3, §14).
    fn on_bye(&mut self, message: &Message) {
        let Some(bye) = crate::json::from_object::<Bye>(&message.payload) else {
            self.ignored();
            return;
        };
        let believed = match (&self.view_token, &bye.token) {
            (Some(opened), Some(presented)) => opened.matches(presented),
            _ => false,
        };
        if believed {
            self.program_ended();
            self.answer_bye(message.id);
        } else {
            self.ignored();
        }
    }

    /// The `closed` that answers a `bye` (§10.3): the one frame written for a program that has
    /// said it ended, because it is still reading. It is the last thing the host writes, so
    /// everything the host wrote before it comes ahead of it in the tty's queue, and the
    /// program that reads up to it has read the lot. Without it, a frame written before the
    /// host learned of the `bye` is read as typed input by whatever reads the tty next.
    fn answer_bye(&mut self, bye: u32) {
        let id = self.ids.next_id();
        let message = Outgoing {
            kind: "closed",
            id,
            re: Some(bye),
            digest: None,
            file: crate::frame::FileParams::NONE,
            payload: &message::closed(Reason::Program, None, None),
        };
        let mut bytes = Vec::new();
        if encode(Direction::ToProgram, &message, Split::Fill, &mut bytes).is_ok() {
            self.actions.push(Action::Write(bytes));
        } else {
            self.diagnostics.unwritable = self.diagnostics.unwritable.saturating_add(1);
        }
    }

    /// The program closes its view and keeps running, if it says so with the token
    /// that opened the view (§10.8). The token is the same proof a `bye` gives and
    /// is read the same way.
    fn on_dismiss(&mut self, message: &Message) {
        // A host that does not offer it does not do it (§5.2: a program uses only what is listed).
        if !self.dismiss {
            self.ignored();
            return;
        }
        let Some(dismiss) = crate::json::from_object::<Dismiss>(&message.payload) else {
            self.ignored();
            return;
        };
        let believed = match (&self.view_token, &dismiss.token) {
            (Some(opened), Some(presented)) => opened.matches(presented),
            _ => false,
        };
        if believed && matches!(self.phase, Phase::Opening(_) | Phase::Live(_)) {
            self.close(Cause::Dismissed(message.id), Some(message.id));
        } else {
            self.ignored();
        }
    }

    // ---- writing ---------------------------------------------------------

    /// Writes a message to the program, unless it has ended (§4.8).
    fn send(&mut self, kind: &str, re: Option<u32>, payload: &str) -> bool {
        self.queue(kind, re, payload, false)
    }

    /// Writes a message to the program, unless it has ended; `from_view` marks it as what a view
    /// says ([`Action::WriteView`]).
    fn queue(&mut self, kind: &str, re: Option<u32>, payload: &str, from_view: bool) -> bool {
        self.queue_with(kind, re, FileParams::NONE, payload, from_view)
    }

    /// [`queue`](Self::queue), with the parameters of a message about the person's files.
    fn queue_with(
        &mut self,
        kind: &str,
        re: Option<u32>,
        file: FileParams<'_>,
        payload: &str,
        from_view: bool,
    ) -> bool {
        self.queue_id(kind, re, file, payload, from_view).is_some()
    }

    /// [`queue_with`](Self::queue_with), with the id the message was given when it was written.
    fn queue_id(
        &mut self,
        kind: &str,
        re: Option<u32>,
        file: FileParams<'_>,
        payload: &str,
        from_view: bool,
    ) -> Option<u32> {
        if self.ended {
            return None;
        }
        let id = self.ids.next_id();
        let message = Outgoing {
            kind,
            id,
            re,
            digest: None,
            file,
            payload,
        };
        let mut bytes = Vec::new();
        if encode(Direction::ToProgram, &message, Split::Fill, &mut bytes).is_ok() {
            self.actions.push(if from_view {
                Action::WriteView(bytes)
            } else {
                Action::Write(bytes)
            });
            Some(id)
        } else {
            self.diagnostics.unwritable = self.diagnostics.unwritable.saturating_add(1);
            None
        }
    }

    /// Writes a message of the view to the program as a `msg`: JSON text that has been read, so
    /// that the whitespace between its tokens, which a frame has no byte for, can be dropped. It
    /// is escaped (§4.5) after the size was counted, and the escapes make it up to six times
    /// longer at most, which the program's limit for a message allows for.
    fn send_json(&mut self, text: &str) -> bool {
        self.queue("msg", None, &crate::json::to_frame(text), true)
    }

    /// A view said a message over the size one may have (§9.3). Nothing could answer it, so a
    /// view that waits for the answer would wait for ever: the view has gone over a limit it is
    /// held to, which ends it as any failure of a view does (§9.8), and the program is told.
    fn view_said_too_much(&mut self) {
        self.ignored();
        self.view_failed("a message of the view was over 1 MiB");
    }

    // ---- closing ---------------------------------------------------------

    /// The terminal asks whether it may hold `waiting` bytes of what a view says (specification
    /// §4.8). `waiting` is the bytes of the [`Action::WriteView`] actions that wait for the tty,
    /// **the one it is about to hold included**: it calls this before it holds the action, so
    /// that the memory a view costs is never past the bound by more than one message.
    ///
    /// `true`: within [`MAX_BACKLOG`], hold it. `false`: a view whose program does not read has
    /// said more than a host keeps. The session closes the view as it does for any failure (an
    /// [`Action::DestroyView`] and a `closed` with `reason` `error` and `code` `view`), and the
    /// terminal does not hold the action and drops the [`Action::WriteView`] bytes it holds that it
    /// has not begun to write, as it does for a signal character, before it writes that `closed`.
    /// A view that is not running is not closed, and the answer is `true`.
    pub fn backlog(&mut self, waiting: usize) -> bool {
        if waiting > MAX_BACKLOG && matches!(self.phase, Phase::Live(_)) {
            self.view_failed("the view says more than its program reads");
            return false;
        }
        true
    }

    /// Ends the open that is opening, with `error` and `code`.
    fn fail(&mut self, code: &'static str) {
        let re = match &self.phase {
            Phase::Opening(open) => Some(open.open),
            _ => None,
        };
        self.close(Cause::Failed(code), re);
    }

    /// A view ended on its own failure: the interpreter trapped, went over a limit the terminal
    /// holds it to, handed out something it cannot use, a script made an error, or a page's web
    /// view ended. The view is closed as for any other end, and the program is told `closed`
    /// with `reason` `error`, `code` `view` and, in `message`, `why` (specification §9.8): the
    /// words the view failed with, which a script's error has the line in. They are the view's
    /// own, so they are cut and cleaned of what a terminal would act on before they are passed
    /// on.
    pub fn view_failed(&mut self, why: &str) {
        // Only a view that is there has words to carry: a failure told late (the view is gone)
        // must not leave them for the next, unrelated close.
        if matches!(self.phase, Phase::Opening(_) | Phase::Live(_)) {
            self.failure = text::words(why, MAX_FAILURE_CHARS);
        }
        self.close(Cause::Failed("view"), None);
    }

    /// Whatever ends a view (§10.2), at once and for every kind: the view is torn down, then the
    /// program is told unless it is the one that ended, then the token is forgotten.
    fn close(&mut self, cause: Cause, re: Option<u32>) {
        match self.take() {
            Phase::Idle => {
                if cause == Cause::Program {
                    self.token = None;
                }
                if cause == Cause::Restart {
                    self.offer_restart();
                }
            }
            Phase::Opening(open) => {
                // The person may be looking at the question of this open: it goes
                // away with it, and an answer on its way is for nobody.
                if let Stage::Consent { id } = &open.stage {
                    self.actions.push(Action::WithdrawConsent(*id));
                }
                // No view has run: nothing to tear down.
                let re = re.or(Some(open.open));
                self.finish(cause, re, false);
            }
            Phase::Live(live) => {
                // The pipes of the folder close with the view (§8.11).
                for transfer in live.files.open_transfers() {
                    self.actions.push(Action::Unstage { transfer });
                }
                // What was written for a place to save that the program did not finish is the
                // person's to lose, not to find half-written (§8.10).
                for handle in live.files.unfinished_saves() {
                    self.actions.push(Action::AbortWrite { handle });
                }
                // So is a folder built and never finished (§8.12).
                for folder in live.files.unfinished_folders() {
                    self.actions.push(Action::AbortFolder { folder });
                }
                // The folders the program read, and what it opened of them, go with the view (§8.14).
                let held = live.files.reading.held();
                if !held.is_empty() {
                    self.actions.push(Action::LetGo { handles: held });
                }
                self.finish(cause, re, true);
            }
        }
    }

    /// Steps 1 to 3 of §10.2.
    ///
    /// Step 3 forgets the view's token and nothing else. A token the host issued
    /// since (the answer to a `hello` that came while the view was opening or open)
    /// belongs to a program that is reading the tty, and so does the end
    /// of the program: `program_ended` has already forgotten what it ended, and a
    /// `hello` after it has already said there is a program again.
    fn finish(&mut self, cause: Cause, re: Option<u32>, destroy: bool) {
        // The words of a view's failure are for the close of that failure and no other.
        let words = self.failure.take();
        self.phase = Phase::Idle;
        if destroy {
            self.actions.push(Action::DestroyView);
        }
        let why = match cause {
            Cause::Program => Ended::ProgramEnded,
            Cause::Restart => Ended::Restarted,
            Cause::Dismissed(_) => Ended::Dismissed,
            Cause::User => Ended::Person,
            Cause::View => Ended::Page,
            Cause::Failed(code) => Ended::Failed {
                code,
                words: words.clone(),
            },
        };
        match cause {
            Cause::Program | Cause::Restart => {}
            Cause::Dismissed(dismiss) => {
                self.send(
                    "closed",
                    Some(dismiss),
                    &message::closed(Reason::Program, None, None),
                );
            }
            Cause::User => {
                self.send("closed", re, &message::closed(Reason::User, None, None));
            }
            Cause::View => {
                self.send("closed", re, &message::closed(Reason::View, None, None));
            }
            Cause::Failed(code) => {
                self.send(
                    "closed",
                    re,
                    &message::closed(Reason::Error, Some(code), words.as_deref()),
                );
            }
        }
        self.actions
            .push(Action::Ended(Ending { why, ran: destroy }));
        self.view_token = None;
        if cause == Cause::Restart {
            self.offer_restart();
        }
    }
}
