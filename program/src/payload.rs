//! The payloads a program writes (`hello`, `open`, `bye`) and reads (`welcome`, `need`, `closed`),
//! as Appendix A of the specification gives them.
//!
//! What the terminal writes is read as untrusted: a member of the wrong kind is no member, and
//! what cannot be used is `None`, never a panic. Members are written in the order of the
//! specification, which is the order the fields are declared in, because the fixtures are bytes.

use serde::Serialize;
use serde_json::Value;

use crate::bundle::Bundle;
use crate::host::{self, Host};
use crate::view::{Access, Icon, Kind, is_version};
use pencere_wire::take::Kind as TakeKind;

/// The versions of the wire this library speaks (specification §5.4).
pub(crate) const VERSIONS: &[u32] = &[1];

/// The feature a terminal lists when it closes a view at the program's request (§10.8).
pub(crate) const FEATURE_DISMISS: &str = "dismiss";

/// A feature a terminal lists: it keeps a folder on the program's machine that a file's bytes can
/// cross through (§8.11).
pub(crate) const FEATURE_STAGE: &str = "stage";

/// A feature a terminal lists: it makes a place of a folder the person let a drag go on, for the
/// program to write a tree into (§8.12).
pub(crate) const FEATURE_FOLDER_WRITE: &str = "folder-write";

/// The feature a terminal lists when it makes handles of the folders the person gives (§8.14).
pub(crate) const FEATURE_FOLDER_READ: &str = "folder-read";

/// A feature a terminal lists: it tells programs of one machine apart by a token in the `welcome`
/// and the `here` the program answers with (§4.11).
pub(crate) const FEATURE_HERE: &str = "here";

/// A feature a terminal lists: it asks a program for the path of what the person carried from its
/// view to another, with a `lend` the program answers (§8.13).
pub(crate) const FEATURE_LEND: &str = "lend";

/// Why a program ends (`bye.reason`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ByeReason {
    /// The program is leaving after a panic or a failure of its own.
    Error,
    /// A signal asked the program to end.
    Signal,
}

impl ByeReason {
    fn name(self) -> &'static str {
        match self {
            Self::Error => "error",
            Self::Signal => "signal",
        }
    }
}

// ---- what the program writes ---------------------------------------------------------

#[derive(Serialize)]
struct OfferedKind<'a> {
    kind: &'a str,
    versions: &'a [String],
}

#[derive(Serialize)]
struct Hello<'a> {
    versions: &'a [u32],
    views: Vec<OfferedKind<'a>>,
}

/// The `hello`: the versions of the wire the program speaks and the kinds of view it can show,
/// each with the versions of its interface, in the program's order (§5.1).
pub(crate) fn hello(offers: &[(Kind, &[String])]) -> String {
    let hello = Hello {
        versions: VERSIONS,
        views: offers
            .iter()
            .map(|(kind, versions)| OfferedKind {
                kind: kind.name(),
                versions,
            })
            .collect(),
    };
    wire(&hello)
}

#[derive(Serialize)]
struct ManifestFile<'a> {
    path: &'a str,
    sha256: String,
    size: usize,
    #[serde(rename = "type")]
    media_type: &'a str,
}

#[derive(Serialize)]
struct ManifestBody<'a> {
    entry: &'a str,
    files: Vec<ManifestFile<'a>>,
}

#[derive(Serialize)]
struct Open<'a> {
    token: &'a str,
    view: &'a str,
    version: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    program: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    title: Option<&'a str>,
    #[serde(skip_serializing_if = "<[_]>::is_empty")]
    icons: &'a [Icon],
    #[serde(skip_serializing_if = "<[_]>::is_empty")]
    takes: Vec<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    access: Option<&'a Access>,
    bundle: ManifestBody<'a>,
}

/// What an `open` says besides its bundle (§6.3).
pub(crate) struct OpenFields<'a> {
    pub(crate) token: &'a str,
    pub(crate) kind: Kind,
    pub(crate) version: &'a str,
    pub(crate) program: Option<&'a str>,
    pub(crate) title: Option<&'a str>,
    pub(crate) icons: &'a [Icon],
    pub(crate) takes: &'a [TakeKind],
    pub(crate) access: Option<&'a Access>,
}

/// The `open` of a view with its bundle's manifest (§6.3).
pub(crate) fn open(fields: &OpenFields<'_>, bundle: &Bundle) -> String {
    let body = Open {
        token: fields.token,
        view: fields.kind.name(),
        version: fields.version,
        program: fields.program,
        title: fields.title,
        icons: fields.icons,
        takes: fields.takes.iter().map(|kind| kind.name()).collect(),
        access: fields.access,
        bundle: ManifestBody {
            entry: bundle.entry(),
            files: bundle
                .files()
                .iter()
                .map(|file| ManifestFile {
                    path: &file.path,
                    sha256: file.digest.to_string(),
                    size: file.size,
                    media_type: &file.media_type,
                })
                .collect(),
        },
    };
    wire(&body)
}

/// The `bye`: the token the view was opened with, and why the program ends (§10.3).
pub(crate) fn bye(token: &str, reason: ByeReason) -> String {
    #[derive(Serialize)]
    struct Bye<'a> {
        token: &'a str,
        reason: &'a str,
    }
    wire(&Bye {
        token,
        reason: reason.name(),
    })
}

/// The payload of an `attach` (§8.8): each file by its digest and its length.
pub(crate) fn attach(files: &[(String, u64)]) -> String {
    #[derive(Serialize)]
    struct File<'a> {
        sha256: &'a str,
        size: u64,
    }
    #[derive(Serialize)]
    struct Attach<'a> {
        files: Vec<File<'a>>,
    }
    wire(&Attach {
        files: files
            .iter()
            .map(|(sha256, size)| File {
                sha256,
                size: *size,
            })
            .collect(),
    })
}

/// The payload of a `detach` (§8.8).
pub(crate) fn detach(digests: &[String]) -> String {
    #[derive(Serialize)]
    struct Detach<'a> {
        files: &'a [String],
    }
    wire(&Detach { files: digests })
}

/// The payload of a `stage` (§8.11): the file of a handle, from an offset.
pub(crate) fn stage(handle: &str, offset: u64) -> String {
    #[derive(Serialize)]
    struct Stage<'a> {
        handle: &'a str,
        offset: u64,
    }
    wire(&Stage { handle, offset })
}

/// The payload of a `fetch` (§8.11): the file of `size` bytes for the place of a handle, whose
/// bytes sent start at `offset`.
pub(crate) fn fetch(handle: &str, size: u64, offset: u64) -> String {
    #[derive(Serialize)]
    struct Fetch<'a> {
        handle: &'a str,
        size: u64,
        offset: u64,
    }
    wire(&Fetch {
        handle,
        size,
        offset,
    })
}

/// The payload of an `unstage` (§8.11): the id of the `stage` or `fetch` taken back.
pub(crate) fn unstage(id: u32) -> String {
    #[derive(Serialize)]
    struct Unstage {
        id: u32,
    }
    wire(&Unstage { id })
}

/// The payload of a `make` (§8.12): an entry of a folder's place, by its path inside the folder.
/// `target` is a link's.
pub(crate) fn make(handle: &str, path: &str, kind: &str, target: Option<&str>) -> String {
    #[derive(Serialize)]
    struct Make<'a> {
        handle: &'a str,
        path: &'a str,
        kind: &'a str,
        #[serde(skip_serializing_if = "Option::is_none")]
        target: Option<&'a str>,
    }
    wire(&Make {
        handle,
        path,
        kind,
        target,
    })
}

/// The payload of a `here` (§4.11): the tokens of the programs whose pipe this program found in the
/// folder its machine shares, and whether the folder the terminal offered held up.
pub(crate) fn here(seen: &[String], stage: bool) -> String {
    #[derive(Serialize)]
    struct Here<'a> {
        seen: &'a [String],
        stage: bool,
    }
    wire(&Here { seen, stage })
}

/// The payload of a `lend` (§8.13): where a handle's file or folder is, on this machine, and the
/// mark that says what is there.
pub(crate) fn lend(handle: &str, path: &str, mark: &str) -> String {
    #[derive(Serialize)]
    struct Lend<'a> {
        handle: &'a str,
        path: &'a str,
        mark: &'a str,
    }
    wire(&Lend { handle, path, mark })
}

/// The payload of a `finish` (§8.12): the folder is whole, or (`cancel`) a place is given up; `left`
/// is what of the folder the program could not send.
pub(crate) fn finish(handle: &str, cancel: bool, left: &[pencere_wire::message::Left]) -> String {
    #[derive(Serialize)]
    struct Finish<'a> {
        handle: &'a str,
        #[serde(skip_serializing_if = "std::ops::Not::not")]
        cancel: bool,
        #[serde(skip_serializing_if = "<[_]>::is_empty")]
        left: &'a [pencere_wire::message::Left],
    }
    wire(&Finish {
        handle,
        cancel,
        left,
    })
}

/// The payload of a `list` (§8.14): the next page of the entries of a folder the person gave.
pub(crate) fn list(handle: &str) -> String {
    #[derive(Serialize)]
    struct List<'a> {
        handle: &'a str,
    }
    wire(&List { handle })
}

/// The payload of an `open-file` (§8.14): a file of a folder the person gave, by its path inside it.
pub(crate) fn open_file(handle: &str, path: &str) -> String {
    #[derive(Serialize)]
    struct Open<'a> {
        handle: &'a str,
        path: &'a str,
    }
    wire(&Open { handle, path })
}

/// The payload of a `forget` (§8.14): a handle the program lets go of.
pub(crate) fn forget(handle: &str) -> String {
    #[derive(Serialize)]
    struct Forget<'a> {
        handle: &'a str,
    }
    wire(&Forget { handle })
}

/// The payload of a `read` (§8.9).
pub(crate) fn read(handle: &str, offset: u64, length: u64) -> String {
    #[derive(Serialize)]
    struct Read<'a> {
        handle: &'a str,
        offset: u64,
        length: u64,
    }
    wire(&Read {
        handle,
        offset,
        length,
    })
}

/// What a `probe` of the terminal asks (§4.10): the token a listener on the loopback gives to its one
/// connection, and the seconds it stays up.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Asked {
    pub(crate) token: String,
    pub(crate) ttl: u64,
}

/// Reads a `probe`: a `token` of 32 lowercase hex digits and a `ttl` that is a whole number from 1
/// to 30. `None` for anything else, which is answered `invalid`.
pub(crate) fn probe(payload: &str) -> Option<Asked> {
    let body: Value = parsed(payload)?;
    let body = body.as_object()?;
    let token = body.get("token")?.as_str()?;
    if !is_pipe_name(token) {
        return None;
    }
    let ttl = body
        .get("ttl")?
        .as_u64()
        .filter(|ttl| (1..=30).contains(ttl))?;
    Some(Asked {
        token: token.to_owned(),
        ttl,
    })
}

/// Why the program has no listener to give (`probed.code`, §4.10).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum NotListening {
    /// A listener of the program's is up already.
    Busy,
    /// No listener could be opened on `127.0.0.1`.
    Io,
    /// The `probe` is not one the program answers with a listener.
    Invalid,
}

impl NotListening {
    fn code(self) -> &'static str {
        match self {
            Self::Busy => "busy",
            Self::Io => "io",
            Self::Invalid => "invalid",
        }
    }
}

/// The payload of a `probed` (§4.10): the port of the listener, or why there is none.
pub(crate) fn probed(answer: Result<u16, NotListening>) -> String {
    #[derive(Serialize)]
    struct Probed {
        #[serde(skip_serializing_if = "Option::is_none")]
        port: Option<u16>,
        #[serde(skip_serializing_if = "Option::is_none")]
        code: Option<&'static str>,
    }
    wire(&match answer {
        Ok(port) => Probed {
            port: Some(port),
            code: None,
        },
        Err(why) => Probed {
            port: None,
            code: Some(why.code()),
        },
    })
}

/// The `dismiss`: the token the view was opened with, as the `bye` has it (§10.8).
pub(crate) fn dismiss(token: &str) -> String {
    #[derive(Serialize)]
    struct Dismiss<'a> {
        token: &'a str,
    }
    wire(&Dismiss { token })
}

/// A value of the types above as the wire writes JSON. They hold strings and numbers only, which
/// cannot fail to serialise; an empty payload is not a message anyone could mistake for one.
fn wire<T: Serialize>(value: &T) -> String {
    pencere_wire::json::to_wire(value).unwrap_or_default()
}

// ---- what the terminal writes ----------------------------------------------------------

/// A kind of view and the versions of its interface, as a `welcome` lists them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Listed {
    pub(crate) kind: String,
    pub(crate) versions: Vec<String>,
}

/// What a terminal answers to `hello` with a version in common (§5.2), or offers again unasked
/// (§10.7).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Offer {
    pub(crate) token: String,
    /// The terminal that answered, when its `welcome` names it in the shape of §5.2.
    pub(crate) host: Option<Host>,
    pub(crate) features: Vec<String>,
    /// The folder the terminal keeps on the program's machine, when it lists `stage` and says
    /// where (§5.2, §8.11). Whether it is the terminal's is for the program to prove.
    pub(crate) stage: Option<StageOffer>,
    /// The token of `here` the terminal gave this `welcome`, when it lists `here` and says it well
    /// (§4.11): 32 lowercase hex digits.
    pub(crate) here: Option<String>,
    /// What the terminal will open. For an answer to a `hello` the program's list cut down to what
    /// both speak, in the program's order; for an unsolicited `welcome`, every kind the terminal
    /// opens, in its own order. Empty when nothing is shared.
    pub(crate) views: Vec<Listed>,
    /// The kinds of the program's list that the terminal opens, and at no version the program
    /// speaks, each with the versions it does open (§5.2).
    pub(crate) opens: Vec<Listed>,
    pub(crate) restart: bool,
}

/// The folder a terminal offers (`welcome.stage`, §8.11).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct StageOffer {
    /// An absolute path.
    pub(crate) dir: String,
    /// What the folder's `marker` file holds: 32 lowercase hex digits.
    pub(crate) token: String,
}

/// What a terminal answers to `hello`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Welcome {
    Offer(Offer),
    /// A terminal that shares no version of the wire with the program, and who it says it is.
    Unsupported(Option<Host>),
}

/// A token: 16 bytes in base64url without padding (§6.1).
fn is_token(text: &str) -> bool {
    text.len() == 22
        && text
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

/// Reads a payload of the terminal as JSON, unless it nests as deep as no receiver of the protocol
/// takes (specification §4.5).
fn parsed(payload: &str) -> Option<Value> {
    if pencere_wire::json::too_deep(payload) {
        return None;
    }
    serde_json::from_str(payload).ok()
}

fn strings(value: Option<&Value>) -> Vec<String> {
    value
        .and_then(Value::as_array)
        .map(|list| {
            list.iter()
                .filter_map(|item| item.as_str().map(str::to_owned))
                .collect()
        })
        .unwrap_or_default()
}

/// The entries of a `views` list that are of the shape of §5.2: a string `kind` and a list of
/// versions, at least one of them a version of §5.5. A kind listed twice counts once, at its first
/// place (§5.1). Anything else in the list is left out.
fn listed(value: Option<&Value>) -> Vec<Listed> {
    let mut views: Vec<Listed> = Vec::new();
    for item in value.and_then(Value::as_array).into_iter().flatten() {
        let Some(kind) = item.get("kind").and_then(Value::as_str) else {
            continue;
        };
        if views.iter().any(|view| view.kind == kind) {
            continue;
        }
        let versions: Vec<String> = strings(item.get("versions"))
            .into_iter()
            .filter(|v| is_version(v))
            .collect();
        if !versions.is_empty() {
            views.push(Listed {
                kind: kind.to_owned(),
                versions,
            });
        }
    }
    views
}

/// Reads a `welcome`. A version the program did not offer is not one the terminal can have
/// chosen, so such a terminal is one that shares no version.
pub(crate) fn welcome(payload: &str) -> Option<Welcome> {
    let body: Value = parsed(payload)?;
    let body = body.as_object()?;
    if let Some(version) = body.get("version") {
        let version = version.as_u64().filter(|v| *v >= 1)?;
        let token = body.get("token")?.as_str().filter(|t| is_token(t))?;
        if !VERSIONS.iter().any(|v| u64::from(*v) == version) {
            return Some(Welcome::Unsupported(host::read(body.get("host"))));
        }
        let features = strings(body.get("features"));
        let stage = features
            .iter()
            .any(|feature| feature == FEATURE_STAGE)
            .then(|| stage_offer(body.get("stage")))
            .flatten();
        let here = features
            .iter()
            .any(|feature| feature == FEATURE_HERE)
            .then(|| {
                body.get("here")?
                    .as_object()?
                    .get("token")?
                    .as_str()
                    .filter(|t| is_pipe_name(t))
                    .map(str::to_owned)
            })
            .flatten();
        return Some(Welcome::Offer(Offer {
            token: token.to_owned(),
            host: host::read(body.get("host")),
            features,
            stage,
            here,
            views: listed(body.get("views")),
            opens: listed(body.get("opens")),
            restart: body.get("restart") == Some(&Value::Bool(true)),
        }));
    }
    body.get("supported")
        .is_some_and(Value::is_array)
        .then(|| Welcome::Unsupported(host::read(body.get("host"))))
}

/// The `stage` of a `welcome`: an absolute `dir` and a `token` of 32 lowercase hex digits; anything
/// else is no offer.
fn stage_offer(value: Option<&Value>) -> Option<StageOffer> {
    let body = value?.as_object()?;
    let dir = body
        .get("dir")?
        .as_str()
        .filter(|dir| dir.starts_with('/'))?;
    let token = body.get("token")?.as_str().filter(|t| is_pipe_name(t))?;
    Some(StageOffer {
        dir: dir.to_owned(),
        token: token.to_owned(),
    })
}

/// 32 lowercase hex digits: the token of a folder's marker and the name of a pipe in it (§8.11), and
/// the token a `probe` gives (§4.10).
pub(crate) fn is_pipe_name(text: &str) -> bool {
    text.len() == 32
        && text
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

/// What a terminal says of a `stage` or a `fetch` (§8.11).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Transfer {
    /// The pipe to open.
    Pipe(String),
    /// The file is through: `sent` is where a staged file ended, `saved` how long a fetched one
    /// is.
    Done(u64),
    /// It did not go, by this code; `at` is what the terminal holds of a fetched file when the way
    /// to the program's machine is gone.
    Failed { code: String, at: Option<u64> },
}

/// Reads a `staged` (`done` is `sent`) or a `fetched` (`done` is `saved`).
pub(crate) fn transfer(payload: &str, done: &str) -> Option<Transfer> {
    let body: Value = parsed(payload)?;
    let body = body.as_object()?;
    if let Some(pipe) = body.get("pipe") {
        return pipe
            .as_str()
            .filter(|name| is_pipe_name(name))
            .map(|name| Transfer::Pipe(name.to_owned()));
    }
    if let Some(end) = body.get(done) {
        return end.as_u64().map(Transfer::Done);
    }
    let code = body.get("code")?.as_str()?;
    Some(Transfer::Failed {
        code: code.to_owned(),
        at: body.get("at").and_then(Value::as_u64),
    })
}

/// What the program opens, given its own list and what a `welcome` lists (§5.3): the first kind
/// of the program's list that the terminal lists and, for it, the first of the program's
/// versions of it that the terminal lists. The program's order decides: the answer to a `hello`
/// already keeps it (§5.2), and an unsolicited `welcome` lists the terminal's own order (§10.7).
/// The kind is the index in the program's list. `None` when nothing is shared.
pub(crate) fn choose(mine: &[(Kind, &[String])], theirs: &[Listed]) -> Option<(usize, String)> {
    for (at, (kind, versions)) in mine.iter().enumerate() {
        let Some(host) = theirs.iter().find(|offer| offer.kind == kind.name()) else {
            continue;
        };
        if let Some(version) = versions.iter().find(|v| host.versions.contains(v)) {
            return Some((at, version.clone()));
        }
    }
    None
}

/// The sentence for a program whose terminal opens kinds of its list, but not in the versions it
/// speaks (§5.2): the versions of those kinds that it is written for, those the terminal opens,
/// and what the person does about it: updates the older of the two. `None` when the terminal named
/// no such kind.
pub(crate) fn no_version_sentence(mine: &[(Kind, &[String])], opens: &[Listed]) -> Option<String> {
    let (mut wanted, mut held) = (Vec::new(), Vec::new());
    for (kind, versions) in mine {
        let Some(host) = opens.iter().find(|offer| offer.kind == kind.name()) else {
            continue;
        };
        wanted.push(format!("{} {}", kind.name(), versions.join(" or ")));
        held.push(format!("{} {}", kind.name(), host.versions.join(" or ")));
    }
    if wanted.is_empty() {
        return None;
    }
    Some(format!(
        "this program is written for {}; this terminal opens {}; update the older of the two",
        wanted.join(", "),
        held.join(", ")
    ))
}

/// Reads a `need`: the digests the terminal lacks, in its order.
pub(crate) fn need(payload: &str) -> Option<Vec<String>> {
    let body: Value = parsed(payload)?;
    let missing = body.as_object()?.get("missing")?.as_array()?;
    Some(
        missing
            .iter()
            .filter_map(Value::as_str)
            .filter(|digest| {
                digest.len() == 64
                    && digest
                        .bytes()
                        .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
            })
            .map(str::to_owned)
            .collect(),
    )
}

/// A digest of an `attach` that the terminal does not attach, and why (`need.refused`, §8.8):
/// `limit`, `view`, `size` or `digest`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Refusal {
    pub(crate) sha256: String,
    pub(crate) code: String,
}

/// Reads what a `need` refuses: nothing for the `need` of an `open`, and for one that answers an
/// `attach` whose files were all taken.
pub(crate) fn refused(payload: &str) -> Option<Vec<Refusal>> {
    let body: Value = parsed(payload)?;
    let body = body.as_object()?;
    body.get("missing")?.as_array()?;
    let Some(refused) = body.get("refused") else {
        return Some(Vec::new());
    };
    Some(
        refused
            .as_array()?
            .iter()
            .filter_map(|entry| {
                let entry = entry.as_object()?;
                let sha256 = entry.get("sha256")?.as_str()?;
                let code = entry.get("code")?.as_str()?;
                let digest = sha256.len() == 64
                    && sha256
                        .bytes()
                        .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b));
                digest.then(|| Refusal {
                    sha256: sha256.to_owned(),
                    code: code.to_owned(),
                })
            })
            .collect(),
    )
}

/// Reads a `wrote`: the end of a file the program wrote, or the first thing that went wrong with
/// it, by its code (§8.10).
pub(crate) fn wrote(payload: &str) -> Option<Option<String>> {
    let body: Value = parsed(payload)?;
    let body = body.as_object()?;
    Some(body.get("code").and_then(Value::as_str).map(str::to_owned))
}

/// What a terminal says of a `make` (§8.12): the handle of the place of a file's bytes, or nothing
/// for a folder and a link, or the code it was refused with.
pub(crate) fn made(payload: &str) -> Option<Result<Option<String>, String>> {
    let body: Value = parsed(payload)?;
    let body = body.as_object()?;
    if let Some(code) = body.get("code") {
        return code.as_str().map(|code| Err(code.to_owned()));
    }
    match body.get("handle") {
        None => Some(Ok(None)),
        Some(handle) => handle
            .as_str()
            .filter(|handle| pencere_wire::frame::is_handle(handle))
            .map(|handle| Ok(Some(handle.to_owned()))),
    }
}

/// A page of the entries of a folder, as a terminal says it (§8.14).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(crate) struct Page {
    pub(crate) entries: Vec<pencere_wire::message::Listed>,
    pub(crate) end: bool,
    pub(crate) left: Vec<pencere_wire::message::Left>,
}

/// What a terminal says of a `list` (§8.14): the page, or the code it was refused with. An entry
/// that is not one, a size that is not a number or a target that is not a string is dropped, as a
/// terminal drops what is not an entry.
pub(crate) fn folder_page(payload: &str) -> Option<Result<Page, String>> {
    let body: Value = parsed(payload)?;
    let body = body.as_object()?;
    if let Some(code) = body.get("code") {
        return code.as_str().map(|code| Err(code.to_owned()));
    }
    let entries = body
        .get("entries")
        .and_then(Value::as_array)?
        .iter()
        .filter_map(|entry| {
            serde_json::from_value::<pencere_wire::message::Listed>(entry.clone()).ok()
        })
        .collect();
    let left = body
        .get("left")
        .and_then(Value::as_array)
        .map(|left| {
            left.iter()
                .filter_map(|each| {
                    serde_json::from_value::<pencere_wire::message::Left>(each.clone()).ok()
                })
                .collect()
        })
        .unwrap_or_default();
    Some(Ok(Page {
        entries,
        end: body.get("end").and_then(Value::as_bool) == Some(true),
        left,
    }))
}

/// What a terminal says of an `open-file` (§8.14): the handle of the file and its length where the
/// terminal knows it, or the code it was refused with.
pub(crate) fn opened_file(payload: &str) -> Option<Result<(String, Option<u64>), String>> {
    let body: Value = parsed(payload)?;
    let body = body.as_object()?;
    if let Some(code) = body.get("code") {
        return code.as_str().map(|code| Err(code.to_owned()));
    }
    let handle = body
        .get("handle")
        .and_then(Value::as_str)
        .filter(|handle| pencere_wire::frame::is_handle(handle))?;
    Some(Ok((
        handle.to_owned(),
        body.get("size").and_then(Value::as_u64),
    )))
}

/// What a terminal says of a `lend` (§8.13): none for a path it has, or the code it was refused with.
pub(crate) fn lent(payload: &str) -> Option<Option<String>> {
    let body: Value = parsed(payload)?;
    let body = body.as_object()?;
    Some(body.get("code").and_then(Value::as_str).map(str::to_owned))
}

/// What a terminal says of a `finish` (§8.12): none for a folder that has its name, or the code.
pub(crate) fn finished(payload: &str) -> Option<Option<String>> {
    let body: Value = parsed(payload)?;
    let body = body.as_object()?;
    Some(body.get("code").and_then(Value::as_str).map(str::to_owned))
}

/// Why a terminal ended or refused a view (`closed.reason`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ClosedReason {
    Refused,
    Error,
    User,
    View,
    Program,
}

/// What a terminal says when a view ended or was refused (§6.4, §10).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Closed {
    pub(crate) reason: ClosedReason,
    pub(crate) code: Option<String>,
    pub(crate) message: Option<String>,
}

/// Reads a `closed`. A reason this version does not know still ends the view, and is read as
/// `error`: a terminal that has learned a new reason has no other way to say that the view is
/// gone.
pub(crate) fn closed(payload: &str) -> Option<Closed> {
    let body: Value = parsed(payload)?;
    let body = body.as_object()?;
    let reason = match body.get("reason")?.as_str()? {
        "refused" => ClosedReason::Refused,
        "user" => ClosedReason::User,
        "view" => ClosedReason::View,
        "program" => ClosedReason::Program,
        _ => ClosedReason::Error,
    };
    let text = |key: &str| body.get(key).and_then(Value::as_str).map(str::to_owned);
    Some(Closed {
        reason,
        code: text("code"),
        message: text("message"),
    })
}

#[cfg(test)]
#[allow(clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;
    use crate::bundle::File;
    use crate::view::{IconTheme, Permission};
    use pencere_wire::frame::{Direction, Event, StreamDecoder};
    use pencere_wire::take::Take;

    /// The directory of the draft's fixtures, when this is the repository (a published crate does
    /// not carry them).
    fn fixtures() -> Option<std::path::PathBuf> {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
        if !root.join("Cargo.toml").is_file() {
            return None;
        }
        let dir = root.join("spec/draft/fixtures");
        assert!(dir.is_dir(), "the fixtures moved: {}", dir.display());
        Some(dir)
    }

    /// The messages of a fixture of what a program writes: `(kind, id, payload)`.
    fn read(name: &str) -> Vec<(String, u32, String)> {
        let dir = fixtures().expect("the repository");
        let bytes = std::fs::read(dir.join(name)).expect("a fixture");
        let mut events = Vec::new();
        StreamDecoder::new(Direction::ToHost).feed(&bytes, &mut events);
        events
            .into_iter()
            .filter_map(|event| match event {
                Event::Message(m) => Some((m.kind, m.id, m.payload)),
                Event::Error(_) => None,
            })
            .collect()
    }

    fn payload_of(name: &str) -> String {
        read(name).into_iter().next().expect("a message").2
    }

    fn versions(list: &[&str]) -> Vec<String> {
        list.iter().map(|v| (*v).to_owned()).collect()
    }

    #[test]
    fn a_probe_is_read_and_answered_as_the_fixtures_have_it() {
        let Some(dir) = fixtures() else {
            return;
        };
        let bytes = std::fs::read(dir.join("to-program/probe.frame")).expect("a fixture");
        let mut events = Vec::new();
        StreamDecoder::new(Direction::ToProgram).feed(&bytes, &mut events);
        let Some(Event::Message(message)) = events.into_iter().next() else {
            panic!("a message");
        };
        assert_eq!(message.kind, "probe");
        assert_eq!(
            probe(&message.payload),
            Some(Asked {
                token: "3f9c2a7be1d84056a9c4e7b1d2f80a65".to_owned(),
                ttl: 10
            })
        );
        assert_eq!(probed(Ok(43211)), payload_of("to-host/probed.frame"));
        assert_eq!(
            probed(Err(NotListening::Busy)),
            payload_of("to-host/probed-error.frame")
        );
    }

    #[test]
    fn a_probe_is_a_token_of_32_hex_digits_and_a_ttl_from_1_to_30_and_nothing_else_is_asked() {
        let token = "3f9c2a7be1d84056a9c4e7b1d2f80a65";
        let asked = |ttl: &str| probe(&format!(r#"{{"token":"{token}","ttl":{ttl}}}"#));
        assert_eq!(asked("1").map(|a| a.ttl), Some(1));
        assert_eq!(asked("30").map(|a| a.ttl), Some(30));
        for ttl in ["0", "31", "-1", "1.5", r#""10""#, "null"] {
            assert_eq!(asked(ttl), None, "{ttl}");
        }
        for text in [
            r#"{"ttl":10}"#,
            r#"{"token":"3f9c2a7be1d84056a9c4e7b1d2f80a6","ttl":10}"#,
            r#"{"token":"3F9C2A7BE1D84056A9C4E7B1D2F80A65","ttl":10}"#,
            r#"{"token":7,"ttl":10}"#,
            r#"{"token":"3f9c2a7be1d84056a9c4e7b1d2f80a65"}"#,
            "[]",
            "not json",
        ] {
            assert_eq!(probe(text), None, "{text}");
        }
        assert_eq!(probed(Err(NotListening::Io)), r#"{"code":"io"}"#);
        assert_eq!(probed(Err(NotListening::Invalid)), r#"{"code":"invalid"}"#);
    }

    #[test]
    fn the_hello_is_written_as_the_fixtures_are() {
        if fixtures().is_none() {
            return;
        }
        let web = versions(&["0.1"]);
        assert_eq!(
            hello(&[(Kind::Web, &web)]),
            payload_of("to-host/hello.frame")
        );
        let lua = versions(&["0.5", "0.4"]);
        assert_eq!(
            hello(&[(Kind::Lua, &lua), (Kind::Web, &web)]),
            payload_of("to-host/hello-views.frame")
        );
    }

    #[test]
    fn the_bye_is_written_as_the_fixture_is() {
        if fixtures().is_none() {
            return;
        }
        assert_eq!(
            bye("q7Vh2sB0xJm9kLw4TzN1cA", ByeReason::Signal),
            payload_of("to-host/bye.frame")
        );
    }

    #[test]
    fn the_dismiss_is_written_as_the_fixture_is() {
        if fixtures().is_none() {
            return;
        }
        assert_eq!(
            dismiss("q7Vh2sB0xJm9kLw4TzN1cA"),
            payload_of("to-host/dismiss.frame")
        );
    }

    #[test]
    fn the_stage_the_fetch_and_the_unstage_are_written_as_the_fixtures_are() {
        if fixtures().is_none() {
            return;
        }
        let handle = "664de63fcac3e6e61bd577ba1ea4b4be";
        assert_eq!(stage(handle, 0), payload_of("to-host/stage.frame"));
        assert_eq!(fetch(handle, 11, 0), payload_of("to-host/fetch.frame"));
        assert_eq!(unstage(4), payload_of("to-host/unstage.frame"));
    }

    #[test]
    fn the_listing_and_the_opening_of_a_folder_are_written_as_the_fixtures_are_and_their_answers_read()
     {
        if fixtures().is_none() {
            return;
        }
        let folder = "664de63fcac3e6e61bd577ba1ea4b4be";
        assert_eq!(list(folder), payload_of("to-host/list.frame"));
        assert_eq!(
            open_file(folder, "src/main.rs"),
            payload_of("to-host/open-file.frame")
        );
        assert_eq!(forget(folder), payload_of("to-host/forget.frame"));
        let left = [pencere_wire::message::Left {
            path: "secret".to_owned(),
            reason: "unreadable".to_owned(),
        }];
        assert_eq!(
            finish(folder, false, &left),
            payload_of("to-host/finish-left.frame")
        );
        let Some(Ok(page)) = folder_page(&payload_of("to-program/listed.frame")) else {
            panic!("a page");
        };
        let paths: Vec<_> = page
            .entries
            .iter()
            .map(|entry| (entry.path.as_str(), entry.kind.as_str(), entry.size))
            .collect();
        assert_eq!(
            paths,
            [
                ("src", "folder", None),
                ("src/main.rs", "file", Some(12)),
                ("src/current", "link", None),
            ]
        );
        assert_eq!(page.entries[2].target.as_deref(), Some("main.rs"));
        assert!(!page.end && page.left.is_empty());
        let Some(Ok(page)) = folder_page(&payload_of("to-program/listed-end.frame")) else {
            panic!("the last page");
        };
        assert!(page.end);
        assert_eq!(page.left, left);
        assert_eq!(
            folder_page(&payload_of("to-program/listed-error.frame")),
            Some(Err("gone".to_owned()))
        );
        assert_eq!(
            opened_file(&payload_of("to-program/opened-file.frame")),
            Some(Ok((
                "1e7e71436c138fc55bd1870bac4e1a32".to_owned(),
                Some(12)
            )))
        );
        assert_eq!(
            opened_file(&payload_of("to-program/opened-file-error.frame")),
            Some(Err("link".to_owned()))
        );
        // What is not a handle is not one, and what is not a page is none.
        assert_eq!(opened_file(r#"{"handle":"nope"}"#), None);
        assert_eq!(folder_page(r#"{"entries":5}"#), None);
    }

    #[test]
    fn the_make_and_the_finish_are_written_as_the_fixtures_are_and_their_answers_read() {
        if fixtures().is_none() {
            return;
        }
        let folder = "664de63fcac3e6e61bd577ba1ea4b4be";
        assert_eq!(
            make(folder, "src/main.rs", "file", None),
            payload_of("to-host/make-file.frame")
        );
        assert_eq!(
            make(folder, "src/assets", "folder", None),
            payload_of("to-host/make-folder.frame")
        );
        assert_eq!(
            make(folder, "src/current", "link", Some("main.rs")),
            payload_of("to-host/make-link.frame")
        );
        assert_eq!(
            finish(folder, false, &[]),
            payload_of("to-host/finish.frame")
        );
        assert_eq!(
            finish("1e7e71436c138fc55bd1870bac4e1a32", true, &[]),
            payload_of("to-host/finish-cancel.frame")
        );
        assert_eq!(
            made(&payload_of("to-program/made-file.frame")),
            Some(Ok(Some("1e7e71436c138fc55bd1870bac4e1a32".to_owned())))
        );
        assert_eq!(made(&payload_of("to-program/made.frame")), Some(Ok(None)));
        assert_eq!(
            made(&payload_of("to-program/made-error.frame")),
            Some(Err("path".to_owned()))
        );
        // What is not a handle is not one, and a code that is not words is nothing.
        assert_eq!(made(r#"{"handle":"nope"}"#), None);
        assert_eq!(made(r#"{"code":3}"#), None);
        assert_eq!(
            finished(&payload_of("to-program/finished.frame")),
            Some(None)
        );
        assert_eq!(
            finished(&payload_of("to-program/finished-error.frame")),
            Some(Some("space".to_owned()))
        );
    }

    /// The three files of the bundle in the examples of the specification, byte for byte.
    fn page() -> Bundle {
        Bundle::new(
            "index.html",
            [
                File::new(
                    "index.html",
                    &b"<!doctype html>\n<meta charset=\"utf-8\">\n<link rel=\"stylesheet\" href=\"style.css\">\n<div id=\"app\"></div>\n<script src=\"app.js\"></script>\n"[..],
                ),
                File::new(
                    "app.js",
                    &b"document.getElementById(\"app\").textContent = \"hello from pencere\";\n"[..],
                ),
                File::new(
                    "style.css",
                    &b"body { margin: 0; font: 14px var(--font-sans, sans-serif); }\n"[..],
                ),
            ],
        )
        .expect("a bundle")
    }

    /// A script that is no more than a return: the bundle of the fixtures' kit views.
    fn script() -> Bundle {
        Bundle::single("view.lua", &b"return {}\n"[..]).expect("a bundle")
    }

    const TOKEN: &str = "q7Vh2sB0xJm9kLw4TzN1cA";

    #[test]
    fn the_open_of_a_page_is_written_as_the_fixture_is() {
        if fixtures().is_none() {
            return;
        }
        let access = Access {
            connect: vec!["https://api.example.com".into()],
            permissions: vec![Permission::ClipboardWrite],
            ..Access::default()
        };
        let fields = OpenFields {
            token: TOKEN,
            kind: Kind::Web,
            version: "0.1",
            program: Some("containers"),
            title: Some("Containers"),
            icons: &[],
            takes: &[],
            access: Some(&access),
        };
        assert_eq!(open(&fields, &page()), payload_of("to-host/open-web.frame"));
    }

    #[test]
    fn the_open_of_a_view_the_terminal_draws_is_written_as_the_fixtures_are() {
        if fixtures().is_none() {
            return;
        }
        let fields = |kind, icons| OpenFields {
            token: TOKEN,
            kind,
            version: "0.5",
            program: Some("demopen"),
            title: Some("Containers"),
            icons,
            takes: &[],
            access: None,
        };
        assert_eq!(
            open(&fields(Kind::Lua, &[]), &script()),
            payload_of("to-host/open-lua.frame")
        );

        let icon = Icon {
            src: "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR4nGP4z8DwHwAFAAH/q842iQAAAABJRU5ErkJggg==".into(),
            // Written here in another order than the wire's.
            theme: Some(IconTheme::Dark),
            sizes: vec!["1x1".into()],
            mime_type: Some("image/png".into()),
        };
        assert_eq!(
            open(&fields(Kind::Lua, &[icon]), &script()),
            payload_of("to-host/open-icons.frame")
        );

        let takes = OpenFields {
            token: TOKEN,
            kind: Kind::Lua,
            version: "0.5",
            program: Some("browserpen"),
            title: Some("Browser"),
            icons: &[],
            takes: &[TakeKind::Url],
            access: None,
        };
        assert_eq!(
            open(&takes, &script()),
            payload_of("to-host/open-takes.frame")
        );
    }

    #[test]
    fn the_token_of_here_is_read_only_when_the_terminal_lists_here_and_says_it_well() {
        let with = |features: &str, here: &str| {
            format!(
                r#"{{"version":1,"token":"q7Vh2sB0xJm9kLw4TzN1cA","host":{{"name":"t","version":"0"}},"features":[{features}],{here}"views":[]}}"#
            )
        };
        let read = |text: &str| match welcome(text) {
            Some(Welcome::Offer(offer)) => offer.here,
            other => panic!("an offer, not {other:?}"),
        };
        let good = r#""here":{"token":"0b5d7c1e9a3f4682d0e1c7a95b3f8d24"},"#;
        assert_eq!(
            read(&with(r#""dismiss","here""#, good)).as_deref(),
            Some("0b5d7c1e9a3f4682d0e1c7a95b3f8d24")
        );
        // Not listed, listed and not said, or said badly: none.
        assert_eq!(read(&with(r#""dismiss""#, good)), None);
        assert_eq!(read(&with(r#""here""#, "")), None);
        for bad in [
            r#""here":{"token":"0B5D7C1E9A3F4682D0E1C7A95B3F8D24"},"#,
            r#""here":{"token":"0b5d"},"#,
            r#""here":{},"#,
            r#""here":"0b5d7c1e9a3f4682d0e1c7a95b3f8d24","#,
        ] {
            assert_eq!(read(&with(r#""here""#, bad)), None, "{bad}");
        }
        assert_eq!(
            here(&["0b5d7c1e9a3f4682d0e1c7a95b3f8d24".to_owned()], true),
            r#"{"seen":["0b5d7c1e9a3f4682d0e1c7a95b3f8d24"],"stage":true}"#
        );
        assert_eq!(
            lend("0b5d7c1e9a3f4682d0e1c7a95b3f8d24", "/a/b", "1:2:f"),
            r#"{"handle":"0b5d7c1e9a3f4682d0e1c7a95b3f8d24","path":"/a/b","mark":"1:2:f"}"#
        );
        assert_eq!(lent("{}"), Some(None));
        assert_eq!(lent(r#"{"code":"handle"}"#), Some(Some("handle".into())));
        assert_eq!(lent("[]"), None);
    }

    #[test]
    fn the_versions_of_both_sides_are_said_in_words_for_the_kinds_the_terminal_named() {
        let mine = vec!["0.2".to_owned(), "0.3".to_owned()];
        let web = vec!["0.1".to_owned()];
        let program: Vec<(Kind, &[String])> = vec![(Kind::Lua, &mine), (Kind::Web, &web)];
        let opens = [
            Listed {
                kind: "lua".into(),
                versions: vec!["0.1".into(), "0.9".into()],
            },
            Listed {
                kind: "gopher".into(),
                versions: vec!["1.0".into()],
            },
        ];
        // Only a kind that the program lists and the terminal named: `gopher` is not the program's.
        assert_eq!(
            no_version_sentence(&program, &opens).as_deref(),
            Some(
                "this program is written for lua 0.2 or 0.3; this terminal opens lua 0.1 or 0.9; \
                 update the older of the two"
            )
        );
        assert_eq!(no_version_sentence(&program, &[]), None);
    }

    #[test]
    fn the_folder_a_welcome_offers_is_read_only_when_it_lists_stage_and_says_where() {
        let dir =
            r#""stage":{"dir":"/home/a/.pencere/x","token":"0b5d7c1e9a3f4682d0e1c7a95b3f8d24"}"#;
        let with = |features: &str, stage: &str| {
            format!(
                r#"{{"version":1,"token":"q7Vh2sB0xJm9kLw4TzN1cA","features":[{features}],{stage}"views":[]}}"#
            )
        };
        let offered = |text: &str| match welcome(text) {
            Some(Welcome::Offer(offer)) => offer.stage,
            other => panic!("an offer, not {other:?}"),
        };
        assert_eq!(
            offered(&with(r#""dismiss","stage""#, &format!("{dir},"))),
            Some(StageOffer {
                dir: "/home/a/.pencere/x".to_owned(),
                token: "0b5d7c1e9a3f4682d0e1c7a95b3f8d24".to_owned(),
            })
        );
        // Not listed: the folder is not offered, whatever else is said.
        assert_eq!(offered(&with(r#""dismiss""#, &format!("{dir},"))), None);
        // Listed and not said, or said badly: no offer.
        assert_eq!(offered(&with(r#""stage""#, "")), None);
        for bad in [
            r#""stage":{"dir":"relative","token":"0b5d7c1e9a3f4682d0e1c7a95b3f8d24"},"#,
            r#""stage":{"dir":"/a","token":"0B5D7C1E9A3F4682D0E1C7A95B3F8D24"},"#,
            r#""stage":{"dir":"/a","token":"0b5d"},"#,
            r#""stage":{"token":"0b5d7c1e9a3f4682d0e1c7a95b3f8d24"},"#,
            r#""stage":"/a","#,
        ] {
            assert_eq!(offered(&with(r#""stage""#, bad)), None, "{bad}");
        }
    }

    #[test]
    fn what_a_terminal_says_of_a_transfer_is_its_pipe_its_end_or_its_code() {
        let name = "0b5d7c1e9a3f4682d0e1c7a95b3f8d24";
        assert_eq!(
            transfer(&format!(r#"{{"pipe":"{name}"}}"#), "sent"),
            Some(Transfer::Pipe(name.to_owned()))
        );
        assert_eq!(transfer(r#"{"sent":11}"#, "sent"), Some(Transfer::Done(11)));
        // `sent` answers a `stage`, `saved` a `fetch`: the other is no end.
        assert_eq!(transfer(r#"{"sent":11}"#, "saved"), None);
        assert_eq!(
            transfer(r#"{"code":"route","at":4}"#, "saved"),
            Some(Transfer::Failed {
                code: "route".to_owned(),
                at: Some(4),
            })
        );
        assert_eq!(
            transfer(r#"{"code":"gone"}"#, "sent"),
            Some(Transfer::Failed {
                code: "gone".to_owned(),
                at: None,
            })
        );
        // A pipe is 32 lowercase hex digits and nothing a path could be made of.
        for bad in ["../x", "", "0B5D7C1E9A3F4682D0E1C7A95B3F8D24", "0b5d"] {
            assert_eq!(transfer(&format!(r#"{{"pipe":"{bad}"}}"#), "sent"), None);
        }
        assert_eq!(transfer("[]", "sent"), None);
        assert_eq!(transfer("{}", "sent"), None);
    }

    #[test]
    fn the_host_of_a_welcome_is_read_and_a_bad_one_leaves_the_rest_standing() {
        let host_of = |payload: &str| match welcome(payload) {
            Some(Welcome::Offer(offer)) => {
                assert_eq!(offer.token, "q7Vh2sB0xJm9kLw4TzN1cA", "the rest stands");
                offer.host
            }
            other => panic!("an offer, not {other:?}"),
        };
        assert_eq!(
            host_of(
                r#"{"version":1,"token":"q7Vh2sB0xJm9kLw4TzN1cA","host":{"name":"bateri","version":"1.2.3"},"views":[]}"#
            ),
            Some(Host {
                name: "bateri".to_owned(),
                version: "1.2.3".to_owned(),
            })
        );
        for payload in [
            r#"{"version":1,"token":"q7Vh2sB0xJm9kLw4TzN1cA","views":[]}"#,
            r#"{"version":1,"token":"q7Vh2sB0xJm9kLw4TzN1cA","host":"bateri","views":[]}"#,
            r#"{"version":1,"token":"q7Vh2sB0xJm9kLw4TzN1cA","host":{"name":"bateri"},"views":[]}"#,
            r#"{"version":1,"token":"q7Vh2sB0xJm9kLw4TzN1cA","host":{"name":3,"version":"1"},"views":[]}"#,
        ] {
            assert_eq!(host_of(payload), None, "{payload}");
        }
    }

    #[test]
    fn a_welcome_is_read_as_the_fixtures_have_it() {
        let offer = welcome(
            r#"{"version":1,"token":"q7Vh2sB0xJm9kLw4TzN1cA","host":{"name":"t","version":"0"},"features":["dismiss"],"views":[{"kind":"lua","versions":["0.5","0.4"]},{"kind":"web","versions":["0.1"]}]}"#,
        );
        let Some(Welcome::Offer(offer)) = offer else {
            panic!("an offer");
        };
        assert_eq!(offer.token, "q7Vh2sB0xJm9kLw4TzN1cA");
        assert!(offer.features.iter().any(|f| f == FEATURE_DISMISS));
        assert_eq!(offer.views.len(), 2);
        assert!(!offer.restart);

        // A kind listed twice counts once; an entry that is not of the shape is left out.
        let Some(Welcome::Offer(offer)) = welcome(
            r#"{"version":1,"token":"Zk3mP8rD5uYb1Xe6HqS0vg","features":[],"views":[{"kind":"web","versions":["0.1"]},{"kind":"web","versions":["0.2"]},{"kind":"lua","versions":["x"]},"web",{"versions":["1.0"]}],"restart":true}"#,
        ) else {
            panic!("an offer");
        };
        assert_eq!(offer.views.len(), 1);
        assert!(offer.restart);

        let t0 = Host {
            name: "t".to_owned(),
            version: "0".to_owned(),
        };
        assert_eq!(
            welcome(r#"{"supported":[2],"host":{"name":"t","version":"0"}}"#),
            Some(Welcome::Unsupported(Some(t0.clone())))
        );
        assert_eq!(
            welcome(r#"{"version":2,"token":"q7Vh2sB0xJm9kLw4TzN1cA"}"#),
            Some(Welcome::Unsupported(None))
        );
        assert_eq!(
            welcome(
                r#"{"version":2,"token":"q7Vh2sB0xJm9kLw4TzN1cA","host":{"name":"t","version":"0"}}"#
            ),
            Some(Welcome::Unsupported(Some(t0)))
        );
        // A token that is not 22 characters of base64url, a payload that is not an object.
        assert_eq!(welcome(r#"{"version":1,"token":"short"}"#), None);
        assert_eq!(welcome("[1]"), None);
        assert_eq!(welcome("not json"), None);
    }

    #[test]
    fn the_program_chooses_in_its_own_order() {
        let (lua, web) = (versions(&["0.1", "0.9"]), versions(&["0.1"]));
        let mine: Vec<(Kind, &[String])> = vec![(Kind::Lua, &lua), (Kind::Web, &web)];
        let host = |list: &[(&str, &[&str])]| -> Vec<Listed> {
            list.iter()
                .map(|(kind, v)| Listed {
                    kind: (*kind).into(),
                    versions: versions(v),
                })
                .collect()
        };
        // The terminal's own order does not matter, the program's does.
        assert_eq!(
            choose(&mine, &host(&[("web", &["0.1"]), ("lua", &["0.1"])])),
            Some((0, "0.1".into()))
        );
        // The first version of the program's that the terminal speaks.
        assert_eq!(
            choose(&mine, &host(&[("lua", &["0.9"])])),
            Some((0, "0.9".into()))
        );
        // A kind at no version in common is not a kind in common.
        assert_eq!(choose(&mine, &host(&[("lua", &["0.2"])])), None);
        assert_eq!(choose(&mine, &[]), None);
    }

    /// The messages of a fixture of what a host writes: `(kind, id, re, payload)`.
    fn read_from_host(name: &str) -> Vec<(String, u32, Option<u32>, String)> {
        let dir = fixtures().expect("the repository");
        let bytes = std::fs::read(dir.join(name)).expect("a fixture");
        let mut events = Vec::new();
        StreamDecoder::new(Direction::ToProgram).feed(&bytes, &mut events);
        events
            .into_iter()
            .filter_map(|event| match event {
                Event::Message(m) => Some((m.kind.clone(), m.id, m.re(), m.payload.clone())),
                Event::Error(_) => None,
            })
            .collect()
    }

    #[test]
    fn every_message_the_sessions_have_a_host_write_is_read_by_this_library() {
        let Some(dir) = fixtures() else {
            return;
        };
        let manifest: serde_json::Value =
            serde_json::from_slice(&std::fs::read(dir.join("manifest.json")).expect("a manifest"))
                .expect("JSON");
        let mut read = 0;
        for session in manifest["session"].as_array().expect("sessions") {
            for step in session["steps"].as_array().expect("steps") {
                let Some(file) = step["out"].as_str() else {
                    continue;
                };
                for (kind, _, _, payload) in read_from_host(file) {
                    let label = format!("{} {file} {kind}", session["name"]);
                    read += 1;
                    match kind.as_str() {
                        "welcome" => assert!(welcome(&payload).is_some(), "{label}"),
                        "need" => {
                            assert!(need(&payload).is_some(), "{label}");
                            assert!(refused(&payload).is_some(), "{label}");
                        }
                        "wrote" => assert!(wrote(&payload).is_some(), "{label}"),
                        // The answers about a folder the host builds (§8.12).
                        "made" => assert!(made(&payload).is_some(), "{label}"),
                        "finished" => assert!(finished(&payload).is_some(), "{label}"),
                        // The answers to a `stage` and a `fetch` (§8.11).
                        "staged" => assert!(transfer(&payload, "sent").is_some(), "{label}"),
                        "fetched" => assert!(transfer(&payload, "saved").is_some(), "{label}"),
                        // The bytes of a file the person gave, in base64 (§8.9).
                        "data" => assert!(
                            pencere_wire::base64::decode(payload.as_bytes()).is_some(),
                            "{label}"
                        ),
                        "closed" => assert!(closed(&payload).is_some(), "{label}"),
                        // What the host asks for to prove its own route (§4.10).
                        "probe" => assert!(probe(&payload).is_some(), "{label}"),
                        // What the host hands a program that runs for it (§10.9).
                        "take" => assert!(Take::parse(&payload).is_some(), "{label}"),
                        // A page of the entries of a folder the person gave, and the opening of a
                        // file of it (§8.14).
                        "listed" => assert!(folder_page(&payload).is_some(), "{label}"),
                        "opened-file" => assert!(opened_file(&payload).is_some(), "{label}"),
                        // The words of a page, as the host passes them on.
                        "msg" => {
                            assert!(crate::handlers::read_message(&payload).is_some(), "{label}")
                        }
                        other => panic!("{label}: a host writes no {other} to a program"),
                    }
                }
            }
        }
        assert!(read > 80, "{read}");
    }

    #[test]
    fn what_the_host_hands_a_program_is_read_as_the_fixtures_have_it() {
        if fixtures().is_none() {
            return;
        }
        assert_eq!(
            Take::parse(&payload_of("to-program/take-url.frame")),
            Some(Take::Url("http://localhost:3000/".into()))
        );
        assert_eq!(
            Take::parse(&payload_of("to-program/take-file.frame")),
            Some(Take::File {
                path: "/home/alice/notes.txt".into(),
                line: Some(12),
                column: Some(3),
            })
        );
        assert_eq!(
            Take::parse(&payload_of("to-program/take-folder.frame")),
            Some(Take::Folder("/home/alice/src".into()))
        );
    }

    #[test]
    fn what_a_view_says_is_read_as_the_message_fixtures_have_it() {
        let Some(dir) = fixtures() else {
            return;
        };
        let manifest: serde_json::Value =
            serde_json::from_slice(&std::fs::read(dir.join("manifest.json")).expect("a manifest"))
                .expect("JSON");
        let entries = manifest["message"].as_array().expect("messages");
        assert!(entries.len() >= 9);
        for entry in entries {
            let file = entry["file"].as_str().expect("a file");
            let text = std::fs::read_to_string(dir.join(file)).expect("a fixture");
            let read = crate::handlers::read_message(&text).map(|message| {
                let kind = match message {
                    pencere_wire::messages::Message::Call(_) => "call",
                    pencere_wire::messages::Message::Subscribe(_) => "subscribe",
                    pencere_wire::messages::Message::Cancel(_) => "cancel",
                    _ => "another",
                };
                (kind, message.id())
            });
            let expected = entry["reads"].as_object().map(|reads| {
                (
                    reads["kind"].as_str().expect("a kind"),
                    reads["id"].as_u64().expect("an id"),
                )
            });
            assert_eq!(read, expected, "{file}");
        }
    }

    #[test]
    fn what_a_restart_and_a_refusal_say_is_read_as_the_sessions_have_it() {
        if fixtures().is_none() {
            return;
        }
        // A restart is an offer with no hello it answers, a new token and `restart`.
        let restart = read_from_host("session/restart/06-out.frame");
        let (_, _, re, payload) = &restart[0];
        assert_eq!(*re, None);
        let Some(Welcome::Offer(offer)) = welcome(payload) else {
            panic!("an offer");
        };
        assert!(offer.restart);
        assert_eq!(offer.token, "Zk3mP8rD5uYb1Xe6HqS0vg");
        // A kind the host opens at no version the program speaks is named in `opens`.
        let (_, _, _, payload) = &read_from_host("to-program/welcome-opens.frame")[0];
        let Some(Welcome::Offer(offer)) = welcome(payload) else {
            panic!("an offer");
        };
        assert_eq!(offer.views.len(), 1);
        assert_eq!(offer.opens.len(), 1);
        assert_eq!(offer.opens[0].kind, "lua");
        // A `closed` that answers something has `re`; one that ends a running view has none.
        let (_, _, re, payload) = &read_from_host("session/view-ends/06-out.frame")[0];
        assert_eq!(*re, None);
        assert_eq!(closed(payload).map(|c| c.reason), Some(ClosedReason::User));
        let (_, _, re, payload) = &read_from_host("session/screen-refused/06-out.frame")[0];
        assert_eq!(*re, Some(2));
        assert_eq!(
            closed(payload).and_then(|c| c.code).as_deref(),
            Some("screen")
        );
    }

    #[test]
    fn a_need_and_a_closed_are_read_as_the_fixtures_have_them() {
        let digest = "a".repeat(64);
        assert_eq!(
            need(&format!(
                r#"{{"missing":["{digest}","short",7,"{}"]}}"#,
                "G".repeat(64)
            )),
            Some(vec![digest])
        );
        assert_eq!(need(r#"{"missing":[]}"#), Some(vec![]));
        assert_eq!(need(r#"{"other":[]}"#), None);

        let closed_user = closed(r#"{"reason":"user"}"#).expect("closed");
        assert_eq!(closed_user.reason, ClosedReason::User);
        let failed = closed(r#"{"reason":"error","code":"view","message":"script:12: boom"}"#)
            .expect("closed");
        assert_eq!(failed.reason, ClosedReason::Error);
        assert_eq!(failed.code.as_deref(), Some("view"));
        assert_eq!(failed.message.as_deref(), Some("script:12: boom"));
        // A reason this version does not know still ends the view.
        assert_eq!(
            closed(r#"{"reason":"later"}"#).map(|c| c.reason),
            Some(ClosedReason::Error)
        );
        assert_eq!(closed(r#"{"code":"x"}"#), None);
    }
}
