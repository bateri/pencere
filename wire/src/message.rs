//! The payloads of the messages (specification Appendix A), as the host reads
//! and writes them.
//!
//! Members are written in the order the specification gives, the one place it
//! differs from the fixtures being `welcome`: with `supported` the fixtures (and
//! §5.2) write `supported` before `host`, so the two shapes of the answer are two
//! types here.

use serde::de::{Deserializer, IgnoredAny, MapAccess, SeqAccess, Visitor};
use serde::{Deserialize, Serialize};
use serde_json::value::RawValue;

use crate::json::{self, Object};

/// The protocol versions this crate implements: this version, and the one
/// before it when there is one (specification §5.4).
pub const SUPPORTED_VERSIONS: &[u32] = &[1];

/// The name and version of a host.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct HostInfo {
    /// The host's name.
    pub name: String,
    /// The host's version.
    pub version: String,
}

/// A feature a host may list in its `welcome`: it closes a view when the program
/// sends `dismiss` (specification §10.8).
pub const FEATURE_DISMISS: &str = "dismiss";

/// A feature a host may list in its `welcome`: it keeps a folder on the program's machine through
/// which the bytes of a file can travel, and says where in `stage` (specification §8.11).
pub const FEATURE_STAGE: &str = "stage";

/// A feature a host may list in its `welcome`: it makes a place of a folder the person let a drag go
/// on, for the program to write a tree of files, folders and links into, with `make` and `finish`
/// (specification §8.12).
pub const FEATURE_FOLDER_WRITE: &str = "folder-write";

/// A feature a host may list in its `welcome`: it makes a handle of a folder the person gave the view
/// and lets the program list it and open its files, with `list` and `open-file` (specification §8.14).
pub const FEATURE_FOLDER_READ: &str = "folder-read";

/// A feature a host may list in its `welcome`: it proves its own route to the program's machine with
/// a `probe`, and the program answers with a `probed` (specification §4.10).
pub const FEATURE_PROBE: &str = "probe";

/// A feature a host may list in its `welcome`: it tells two programs that run on one machine apart
/// from two that do not, by the token of the `here` member of its `welcome` and the `here` a
/// program answers with (specification §4.11).
pub const FEATURE_HERE: &str = "here";

/// A feature a host may list in its `welcome`: it asks a program for the path of a file the person
/// carried from one view to another, with a `lend`, and the program answers with a `lent`
/// (specification §8.13).
pub const FEATURE_LEND: &str = "lend";

/// The folder a host keeps on the program's machine, as the `welcome` offers it
/// (`stage`, specification §5.2 and §8.11).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct StageDir {
    dir: String,
    token: String,
}

impl StageDir {
    /// The folder at `dir`, whose `marker` file holds `token`. `None` when `dir` is not an
    /// absolute path (it starts with `/`, has no NUL and is under 4096 bytes) or `token` is not
    /// 32 lowercase hex digits: a program checks both, so a host does not offer what it would
    /// refuse.
    #[must_use]
    pub fn new(dir: &str, token: &str) -> Option<Self> {
        let ok = dir.starts_with('/') && dir.len() < 4096 && !dir.contains('\0');
        (ok && crate::frame::is_handle(token)).then(|| Self {
            dir: dir.to_owned(),
            token: token.to_owned(),
        })
    }

    /// The folder's path.
    #[must_use]
    pub fn dir(&self) -> &str {
        &self.dir
    }

    /// What the folder's `marker` file holds.
    #[must_use]
    pub fn token(&self) -> &str {
        &self.token
    }
}

/// What a `welcome` says the host supports beyond the kinds of view (`features`, and the `stage` that
/// goes with the feature of that name; specification §5.2).
#[derive(Debug, Clone, Copy, Default)]
pub struct Features<'a> {
    /// The names of the optional parts the host supports.
    pub names: &'a [&'static str],
    /// Where the host's folder is, when [`FEATURE_STAGE`] is among the names.
    pub stage: Option<&'a StageDir>,
    /// The token the program makes a pipe of, when [`FEATURE_HERE`] is among the names: 32 lowercase
    /// hex digits of the host's randomness, new for each `welcome`.
    pub here: Option<&'a str>,
}

/// A kind of view and the versions of its interface, in the order of whoever wrote the list: an
/// entry of `views` in a `hello` and in a `welcome` (specification §5.1, §5.2, Appendix A).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ViewOffer {
    /// The name of the kind (specification §5.5).
    pub kind: String,
    /// The versions of the kind's interface (`major.minor`).
    pub versions: Vec<String>,
}

impl<'de> Deserialize<'de> for ViewOffer {
    /// An object with a string `kind` and a `versions` that is a list of strings; anything else,
    /// a list standing for the object included, is not an entry.
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        struct Fields {
            kind: String,
            versions: Vec<String>,
        }
        let Object(Fields { kind, versions }) = Object::<Fields>::deserialize(deserializer)?;
        Ok(ViewOffer { kind, versions })
    }
}

/// The program's `hello`.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Hello {
    /// The protocol versions the program speaks.
    pub versions: Vec<u32>,
    /// The kinds of view the program can show, each with the versions of its interface the
    /// program speaks, in the order it prefers them (specification §5.1). Names the host does
    /// not know are kept: the host leaves them out of its answer.
    pub views: Vec<ViewOffer>,
}

#[derive(Serialize)]
struct Offer<'a> {
    version: u32,
    token: &'a str,
    host: &'a HostInfo,
    #[serde(skip_serializing_if = "<[_]>::is_empty")]
    features: &'a [&'static str],
    #[serde(skip_serializing_if = "Option::is_none")]
    stage: Option<&'a StageDir>,
    #[serde(skip_serializing_if = "Option::is_none")]
    here: Option<HereOffer<'a>>,
    views: &'a [ViewOffer],
    #[serde(skip_serializing_if = "<[_]>::is_empty")]
    opens: &'a [ViewOffer],
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    restart: bool,
}

#[derive(Serialize)]
struct HereOffer<'a> {
    token: &'a str,
}

#[derive(Serialize)]
struct Unsupported<'a> {
    supported: &'a [u32],
    host: &'a HostInfo,
}

/// The host's `welcome` carrying a version and a token. `views` are the kinds of view it will
/// open, each with the versions of it that the program and the host both speak, in the order it
/// was given (specification §5.2); it can be empty. `opens` are the kinds the program listed that
/// the host opens at no version the program speaks, each with the versions the host does open
/// (left out of the message when there are none).
pub fn welcome_offer(
    version: u32,
    token: &str,
    host: &HostInfo,
    features: &Features<'_>,
    views: &[ViewOffer],
    opens: &[ViewOffer],
    restart: bool,
) -> String {
    wire(&Offer {
        version,
        token,
        host,
        features: features.names,
        stage: features.stage,
        here: features
            .here
            .filter(|token| crate::frame::is_handle(token))
            .map(|token| HereOffer { token }),
        views,
        opens,
        restart,
    })
}

/// The host's `welcome` for a program that shares no version with it.
pub fn welcome_unsupported(host: &HostInfo) -> String {
    wire(&Unsupported {
        supported: SUPPORTED_VERSIONS,
        host,
    })
}

/// The host's `need`: the digests it does not hold.
pub fn need(missing: &[String]) -> String {
    need_refusing(missing, &[])
}

/// A digest of an `attach` that the host will not attach, and why (`Need.refused`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Refusal {
    /// The digest, 64 lowercase hex digits.
    pub sha256: String,
    /// Why: `limit`, `view`, `size` or `digest` (specification §8.8).
    pub code: &'static str,
}

/// The host's `need` with the digests it refuses: the answer to an `attach` (specification
/// §8.8). An empty `refused` is left out, which makes it the `need` of an `open`.
pub fn need_refusing(missing: &[String], refused: &[Refusal]) -> String {
    #[derive(Serialize)]
    struct Need<'a> {
        missing: &'a [String],
        #[serde(skip_serializing_if = "<[Refusal]>::is_empty")]
        refused: &'a [Refusal],
    }
    wire(&Need { missing, refused })
}

/// What the host says of a `stage` or a `fetch`: the `staged` or `fetched` payloads of specification
/// §8.11. Each of the four answers has one member, and `at` goes with a `route` of a `fetch`.
#[derive(Serialize)]
struct Transfer<'a> {
    #[serde(skip_serializing_if = "Option::is_none")]
    pipe: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    sent: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    saved: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    code: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    at: Option<u64>,
}

const NO_TRANSFER: Transfer<'static> = Transfer {
    pipe: None,
    sent: None,
    saved: None,
    code: None,
    at: None,
};

/// The first answer to a `stage` or a `fetch`: the pipe the program opens (specification §8.11).
pub fn transfer_pipe(pipe: &str) -> String {
    wire(&Transfer {
        pipe: Some(pipe),
        ..NO_TRANSFER
    })
}

/// The last answer to a `stage`: the file went through the pipe, and ended at `sent`.
pub fn transfer_sent(sent: u64) -> String {
    wire(&Transfer {
        sent: Some(sent),
        ..NO_TRANSFER
    })
}

/// The last answer to a `fetch`: the file is saved, and `saved` bytes long.
pub fn transfer_saved(saved: u64) -> String {
    wire(&Transfer {
        saved: Some(saved),
        ..NO_TRANSFER
    })
}

/// The last answer to a `stage` or a `fetch` that failed, by `code`; `at` is the length the host
/// holds of a file, in the `route` of a `fetch`.
pub fn transfer_failed(code: &str, at: Option<u64>) -> String {
    wire(&Transfer {
        code: Some(code),
        at,
        ..NO_TRANSFER
    })
}

/// The host's `wrote`: the end of what a program wrote to a file the person chose to save, or
/// the first thing that went wrong with it, by `code` (specification §8.10).
pub fn wrote(code: Option<&str>) -> String {
    #[derive(Serialize)]
    struct Wrote<'a> {
        #[serde(skip_serializing_if = "Option::is_none")]
        code: Option<&'a str>,
    }
    wire(&Wrote { code })
}

/// The host's `made`, for a file: the entry is there, and the program writes its bytes by `handle`
/// (specification §8.12).
pub fn made_file(handle: &str) -> String {
    #[derive(Serialize)]
    struct Made<'a> {
        handle: &'a str,
    }
    wire(&Made { handle })
}

/// The host's `made`, for a folder or a link: the entry is there, and there is no more to it.
pub fn made() -> String {
    wire(&Empty {})
}

/// The host's `made` that has a `code`: nothing was made (specification §8.12).
pub fn made_failed(code: &str) -> String {
    #[derive(Serialize)]
    struct Made<'a> {
        code: &'a str,
    }
    wire(&Made { code })
}

/// What a host says of one entry of a folder it lists (specification §8.14).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Listed {
    /// Where in the folder the entry is: parts joined with `/` ([`crate::tree::parts`]).
    pub path: String,
    /// What it is: `file`, `folder` or `link` ([`crate::tree::Kind`]).
    pub kind: String,
    /// The bytes of a file, when the host knows them: the host does not know them of a file that is
    /// still being written.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size: Option<u64>,
    /// What a link points at, as the link says it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target: Option<String>,
}

/// An entry of a folder that did not come (specification §8.12, §8.14): where it is, and why in a
/// word.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Left {
    /// Where in the folder it is: parts joined with `/`; empty for a folder's own entries that could
    /// not be listed.
    pub path: String,
    /// Why: `unreadable`, `special`, `name`, or the code a host refused it with.
    pub reason: String,
}

/// The most entries a `finish` or a `listed` says were left out.
pub const MAX_LEFT: usize = 1000;

/// The most bytes of the payload of one `listed` (the host holds each `listed` to it): a program that
/// reads a folder asks again for the rest.
pub const MAX_LISTED_BYTES: usize = 512 * 1024;

/// The host's `listed`: a page of the entries of a folder, in the order the host found them, and
/// whether the listing is at its end; `left` is what the folder had that did not come, which a host
/// says with the last page only (specification §8.14).
pub fn listed(entries: &[Listed], end: bool, left: &[Left]) -> String {
    #[derive(Serialize)]
    struct Page<'a> {
        entries: &'a [Listed],
        #[serde(skip_serializing_if = "std::ops::Not::not")]
        end: bool,
        #[serde(skip_serializing_if = "<[Left]>::is_empty")]
        left: &'a [Left],
    }
    wire(&Page { entries, end, left })
}

/// The host's `listed` that has a `code`: nothing was listed (specification §8.14).
pub fn listed_failed(code: &str) -> String {
    #[derive(Serialize)]
    struct Page<'a> {
        code: &'a str,
    }
    wire(&Page { code })
}

/// The host's `opened`: the file is open, and the program reads it by `handle`; `size` where the host
/// knows it (specification §8.14).
pub fn opened(handle: &str, size: Option<u64>) -> String {
    #[derive(Serialize)]
    struct Opened<'a> {
        handle: &'a str,
        #[serde(skip_serializing_if = "Option::is_none")]
        size: Option<u64>,
    }
    wire(&Opened { handle, size })
}

/// The host's `opened` that has a `code`: nothing was opened (specification §8.14).
pub fn opened_failed(code: &str) -> String {
    #[derive(Serialize)]
    struct Opened<'a> {
        code: &'a str,
    }
    wire(&Opened { code })
}

/// The host's `finished`: the end of what the program said of a folder it made, or why it did not
/// end that way, by `code` (specification §8.12).
pub fn finished(code: Option<&str>) -> String {
    #[derive(Serialize)]
    struct Finished<'a> {
        #[serde(skip_serializing_if = "Option::is_none")]
        code: Option<&'a str>,
    }
    wire(&Finished { code })
}

#[derive(Serialize)]
struct Empty {}

/// Why the host ended or refused a view (`Closed.reason`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Reason {
    /// The host refused the `open`.
    Refused,
    /// The open or the view failed.
    Error,
    /// The person closed the view.
    User,
    /// The view asked to close.
    View,
    /// The program asked for the view to close and keeps running (`dismiss`).
    Program,
}

/// The host's `closed`. `message` is the words of a view that failed on its own (specification
/// §9.8); the session has cleaned them.
pub fn closed(reason: Reason, code: Option<&str>, message: Option<&str>) -> String {
    #[derive(Serialize)]
    struct Closed<'a> {
        reason: Reason,
        #[serde(skip_serializing_if = "Option::is_none")]
        code: Option<&'a str>,
        #[serde(skip_serializing_if = "Option::is_none")]
        message: Option<&'a str>,
    }
    wire(&Closed {
        reason,
        code,
        message,
    })
}

/// The host's `probe`: the token the listener on the loopback of the program's machine gives to its one
/// connection, and the seconds it stays up (specification §4.10).
pub fn probe(token: &str, ttl: u8) -> String {
    #[derive(Serialize)]
    struct Probe<'a> {
        token: &'a str,
        ttl: u8,
    }
    wire(&Probe { token, ttl })
}

fn wire<T: Serialize>(value: &T) -> String {
    // The types above hold strings and numbers only, which cannot fail to
    // serialise; an empty payload is not a message anyone could mistake for one.
    json::to_wire(value).unwrap_or_default()
}

/// The program's `bye`.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Bye {
    /// The token the view was opened with (specification §10.3). Absent, or not a
    /// string, it cannot match anything: the `bye` is ignored.
    #[serde(default, deserialize_with = "string_or_none")]
    pub token: Option<String>,
    /// `exit`, `signal` or `error`, when it says.
    pub reason: Option<String>,
}

/// The program's `dismiss`.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Dismiss {
    /// The token the view was opened with (specification §10.8). Absent, or not a
    /// string, it cannot match anything: the `dismiss` is ignored.
    #[serde(default, deserialize_with = "string_or_none")]
    pub token: Option<String>,
}

// ---- the person's files ----------------------------------------------------

/// One file of an `attach`: its digest and its size, as the program says them.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct AttachFile {
    /// Its digest, as the text the program gives.
    pub sha256: String,
    /// Its length in bytes.
    pub size: u64,
}

/// The program's `attach`: files it adds to the view that runs (specification §8.8).
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Attach {
    /// The files, in the program's order.
    pub files: Vec<Object<AttachFile>>,
}

/// The program's `detach`: digests of files it attached, which it lets go of.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Detach {
    /// The digests.
    pub files: Vec<String>,
}

/// The program's `stage`: the file of a handle, from `offset`, through the host's folder
/// (specification §8.11).
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Stage {
    /// The handle of a file the person gave.
    pub handle: String,
    /// Where in the file the bytes start.
    pub offset: u64,
}

/// The program's `fetch`: the file the program sends through the host's folder, to be saved in the
/// place of a handle (specification §8.11).
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Fetch {
    /// The handle of a place the person chose to save in.
    pub handle: String,
    /// The length of the whole file.
    pub size: u64,
    /// Where in the file the bytes sent start.
    pub offset: u64,
}

/// The program's `make`: one entry of a folder the host made a place of (specification §8.12).
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Make {
    /// The handle of the folder's place.
    pub handle: String,
    /// Where in the folder the entry is: parts joined with `/` ([`crate::tree::parts`]).
    pub path: String,
    /// What it is: `file`, `folder` or `link` ([`crate::tree::Kind`]).
    pub kind: String,
    /// What a link points at. Absent, or not a string, it is no target.
    #[serde(default, deserialize_with = "string_or_none")]
    pub target: Option<String>,
}

/// The program's `finish`: it ends a folder it made, or takes back a place it made for a file in
/// it (specification §8.12).
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Finish {
    /// The handle of the folder's place, or of one of the files in it.
    pub handle: String,
    /// The program gives it up: nothing of it is kept.
    #[serde(default)]
    pub cancel: bool,
    /// What of the folder the program could not send, for a host that tells whoever takes the folder
    /// (§8.12): a member that is not a list of `{ path, reason }` is none, and an entry that is not
    /// one is dropped.
    #[serde(default, deserialize_with = "left_or_none")]
    pub left: Vec<Left>,
}

/// The program's `list`: the next page of the entries of a folder the person gave (specification
/// §8.14).
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct List {
    /// The handle of the folder, as the view passed it on.
    pub handle: String,
}

/// The program's `open`: a file of a folder the person gave (specification §8.14).
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Open {
    /// The handle of the folder.
    pub handle: String,
    /// Where in the folder the file is: parts joined with `/`.
    pub path: String,
}

/// The program's `forget`: it lets go of a handle of a file or a folder the person gave, and of the
/// files it opened in the folder (specification §8.14). Nobody answers it.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Forget {
    /// The handle to let go of.
    pub handle: String,
}

/// The program's `unstage`: it takes back a `stage` or a `fetch` (specification §8.11).
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Unstage {
    /// The id of the `stage` or `fetch` message.
    pub id: u32,
}

/// The program's `read`: bytes of a file the person gave (specification §8.9).
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Read {
    /// The handle the person's gesture made, as the program passes it on.
    pub handle: String,
    /// Where the bytes start.
    pub offset: u64,
    /// How many bytes, at most.
    pub length: u64,
}

/// The program's `probed`: the answer to a `probe`, the port of the listener it opened or why it has
/// none (specification §4.10). A member of the wrong kind makes the payload no answer.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Probed {
    /// The port of the listener on `127.0.0.1`.
    pub port: Option<u16>,
    /// Why there is no listener: `busy`, `io` or `invalid`, or a word a later version says.
    pub code: Option<String>,
}

impl Probed {
    /// The answer this says, if it says one: the port of a listener (1 to 65535) or the code that
    /// tells there is none (up to 16 lowercase letters), and not both or neither.
    pub fn answer(self) -> Option<Result<u16, String>> {
        match (self.port, self.code) {
            (Some(port), None) if port != 0 => Some(Ok(port)),
            (None, Some(code))
                if (1..=16).contains(&code.len())
                    && code.bytes().all(|b| b.is_ascii_lowercase()) =>
            {
                Some(Err(code))
            }
            _ => None,
        }
    }
}

/// The most tokens a `here` may say it saw: the programs of one account on one machine are few, and
/// a list longer than this is not one a program wrote (specification §4.11).
pub const MAX_SEEN: usize = 64;

/// The program's `here`: which of the tokens other programs gave it it found a pipe of, in the
/// folder of its machine that every program of the account shares, and whether the folder the host
/// offered in `stage` held up (specification §4.11).
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Here {
    /// The tokens, in no order: each 32 lowercase hex digits.
    #[serde(default)]
    pub seen: Vec<String>,
    /// Whether the proof of §8.11 held for the `stage` of the `welcome`.
    #[serde(default)]
    pub stage: bool,
}

impl Here {
    /// This `here` when it is one: at most [`MAX_SEEN`] tokens of 32 lowercase hex digits.
    #[must_use]
    pub fn valid(self) -> Option<Self> {
        (self.seen.len() <= MAX_SEEN
            && self.seen.iter().all(|token| crate::frame::is_handle(token)))
        .then_some(self)
    }
}

/// The longest path a `lend` may say: what a `welcome`'s `stage` allows (specification §8.13).
pub const MAX_LENT_PATH: usize = 4095;

/// The longest `mark` a `lend` may say, in bytes.
pub const MAX_MARK: usize = 128;

/// The program's `lend`: where, on its machine, the file or folder of a handle is, and a `mark` of
/// it that only the program reads again (specification §8.13).
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Lend {
    /// The handle the host asked the path of.
    pub handle: String,
    /// An absolute path of the program's machine.
    pub path: String,
    /// Words the program chose, which say what was at the path: opaque to the host.
    pub mark: String,
}

impl Lend {
    /// Whether the words are the ones a `lend` may have: a handle, an absolute path of at most
    /// [`MAX_LENT_PATH`] bytes with no control character, and a `mark` of 1 to [`MAX_MARK`] printable
    /// ASCII characters.
    #[must_use]
    pub fn valid(&self) -> bool {
        crate::frame::is_handle(&self.handle)
            && self.path.starts_with('/')
            && self.path.len() <= MAX_LENT_PATH
            && !self.path.chars().any(char::is_control)
            && (1..=MAX_MARK).contains(&self.mark.len())
            && self.mark.bytes().all(|b| (0x20..0x7f).contains(&b))
    }
}

/// The host's `lent`: the end of a `lend`, or why it was refused, by `code` (specification §8.13).
pub fn lent(code: Option<&str>) -> String {
    #[derive(Serialize)]
    struct Lent<'a> {
        #[serde(skip_serializing_if = "Option::is_none")]
        code: Option<&'a str>,
    }
    wire(&Lent { code })
}

/// A list of the entries a folder left out: the entries that are not `{ path, reason }` are
/// dropped, those past [`MAX_LEFT`] too, and what is not a list is none.
fn left_or_none<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Vec<Left>, D::Error> {
    let value = serde_json::Value::deserialize(deserializer)?;
    let serde_json::Value::Array(items) = value else {
        return Ok(Vec::new());
    };
    Ok(items
        .into_iter()
        .filter_map(|item| serde_json::from_value::<Left>(item).ok())
        .take(MAX_LEFT)
        .collect())
}

/// A member that is a string, or absent, or anything else, which reads as absent.
fn string_or_none<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Option<String>, D::Error> {
    Ok(MaybeString::deserialize(deserializer)?.0)
}

// ---- open ------------------------------------------------------------------

/// What reading the payload of an `open` for its token found.
#[derive(Debug, PartialEq, Eq)]
pub enum TokenProbe {
    /// The payload is not JSON: the message is ignored.
    NotJson,
    /// The payload is JSON that has no string `token`.
    NoToken,
    /// The `token` the payload carries.
    Token(String),
}

/// A value that is a string or anything else; the anything else is skipped
/// without being built.
struct MaybeString(Option<String>);

impl<'de> Deserialize<'de> for MaybeString {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct V;
        impl<'de> Visitor<'de> for V {
            type Value = MaybeString;
            fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str("any JSON value")
            }
            fn visit_str<E>(self, v: &str) -> Result<MaybeString, E> {
                Ok(MaybeString(Some(v.to_owned())))
            }
            fn visit_bool<E>(self, _: bool) -> Result<MaybeString, E> {
                Ok(MaybeString(None))
            }
            fn visit_i64<E>(self, _: i64) -> Result<MaybeString, E> {
                Ok(MaybeString(None))
            }
            fn visit_u64<E>(self, _: u64) -> Result<MaybeString, E> {
                Ok(MaybeString(None))
            }
            fn visit_f64<E>(self, _: f64) -> Result<MaybeString, E> {
                Ok(MaybeString(None))
            }
            fn visit_unit<E>(self) -> Result<MaybeString, E> {
                Ok(MaybeString(None))
            }
            fn visit_none<E>(self) -> Result<MaybeString, E> {
                Ok(MaybeString(None))
            }
            fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<MaybeString, A::Error> {
                while seq.next_element::<IgnoredAny>()?.is_some() {}
                Ok(MaybeString(None))
            }
            fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<MaybeString, A::Error> {
                while map.next_entry::<IgnoredAny, IgnoredAny>()?.is_some() {}
                Ok(MaybeString(None))
            }
        }
        deserializer.deserialize_any(V)
    }
}

/// An object read for its `token` and nothing else.
struct TokenOnly(Option<String>);

impl<'de> Deserialize<'de> for TokenOnly {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct V;
        impl<'de> Visitor<'de> for V {
            type Value = TokenOnly;
            fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str("a JSON object")
            }
            fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<TokenOnly, A::Error> {
                let mut token = None;
                while let Some(key) = map.next_key::<String>()? {
                    if key == "token" {
                        token = map.next_value::<MaybeString>()?.0;
                    } else {
                        map.next_value::<IgnoredAny>()?;
                    }
                }
                Ok(TokenOnly(token))
            }
        }
        deserializer.deserialize_map(V)
    }
}

/// Reads the token out of an `open` payload before anything else in it is read
/// (specification §6.4): a payload whose other members are huge or wrong costs
/// nothing here, and one that is not JSON is told apart from one with no token.
pub fn probe_token(payload: &str) -> TokenProbe {
    match serde_json::from_str::<TokenOnly>(payload) {
        Ok(TokenOnly(Some(token))) => TokenProbe::Token(token),
        Ok(TokenOnly(None)) => TokenProbe::NoToken,
        Err(_) if serde_json::from_str::<IgnoredAny>(payload).is_ok() => TokenProbe::NoToken,
        Err(_) => TokenProbe::NotJson,
    }
}

/// The rest of an `open`, read once its token has been accepted.
#[derive(Debug, Deserialize)]
pub struct OpenBody {
    /// The kind of view the program opens, by name (specification §6.3). Absent, or not a
    /// string, it is a malformed payload.
    #[serde(default, deserialize_with = "string_or_none")]
    pub view: Option<String>,
    /// The version of that kind's interface the view is written against. Absent, or not a
    /// string, it is a malformed payload.
    #[serde(default, deserialize_with = "string_or_none")]
    pub version: Option<String>,
    /// What the program calls itself and its view (specification §7.3).
    #[serde(default, deserialize_with = "string_or_none")]
    pub program: Option<String>,
    /// The title the program gives its view.
    #[serde(default, deserialize_with = "string_or_none")]
    pub title: Option<String>,
    /// The icons of the program, as the program wrote them: a host reads them (the host crate's
    /// `icon` module does) and whatever is wrong with them is no reason to refuse the view.
    #[serde(default)]
    pub icons: Option<Box<RawValue>>,
    /// What the program says it takes while it runs, as the program wrote it (specification
    /// §10.9): [`OpenBody::takes`] reads it.
    #[serde(default)]
    pub takes: Option<Box<RawValue>>,
    /// What a page asks to reach, as the program wrote it: read only for a `web` view
    /// (specification §6.3).
    #[serde(default)]
    pub access: Option<Box<RawValue>>,
    /// The manifest of the view's files, before it is checked.
    #[serde(default)]
    pub bundle: Option<RawBundle>,
}

/// The longest `takes` that is read: a list of the three names is some thirty bytes, and one
/// that is much longer is the program's mistake.
const MOST_TAKES_TEXT: usize = 256;

impl OpenBody {
    /// The kinds of thing the program says it takes while it runs (§10.9), each once, in the
    /// order it named them. What is not a list, a name this version does not know and a list too
    /// long to be one are left out, so that the program is only a program that takes less.
    #[must_use]
    pub fn takes(&self) -> Vec<crate::take::Kind> {
        let Some(raw) = self.takes.as_deref().map(RawValue::get) else {
            return Vec::new();
        };
        if raw.len() > MOST_TAKES_TEXT {
            return Vec::new();
        }
        serde_json::from_str(raw)
            .map(|value| crate::take::Kind::of_list(&value))
            .unwrap_or_default()
    }
}

/// A bundle manifest as it arrives, before it is checked.
#[derive(Debug, Deserialize)]
pub struct RawBundle {
    /// The path of the document.
    pub entry: String,
    /// The files, as the manifest lists them.
    pub files: Vec<RawFile>,
}

/// One file of a manifest as it arrives.
#[derive(Debug, Deserialize)]
pub struct RawFile {
    /// Where the view finds it.
    pub path: String,
    /// Its digest, as the text the manifest gives.
    pub sha256: String,
    /// Its length, as the manifest says.
    pub size: u64,
    /// Its media type.
    #[serde(rename = "type")]
    pub media_type: String,
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;

    fn host() -> HostInfo {
        HostInfo {
            name: "pencere-test".into(),
            version: "0.0.0".into(),
        }
    }

    fn names<'a>(names: &'a [&'static str]) -> Features<'a> {
        Features {
            names,
            stage: None,
            here: None,
        }
    }

    fn offer(kind: &str, versions: &[&str]) -> ViewOffer {
        ViewOffer {
            kind: kind.into(),
            versions: versions.iter().map(|v| (*v).to_owned()).collect(),
        }
    }

    #[test]
    fn the_answers_are_written_as_the_fixtures_are() {
        assert_eq!(
            welcome_offer(
                1,
                "q7Vh2sB0xJm9kLw4TzN1cA",
                &host(),
                &names(&["dismiss"]),
                &[offer("web", &["0.1"])],
                &[],
                false
            ),
            r#"{"version":1,"token":"q7Vh2sB0xJm9kLw4TzN1cA","host":{"name":"pencere-test","version":"0.0.0"},"features":["dismiss"],"views":[{"kind":"web","versions":["0.1"]}]}"#
        );
        assert_eq!(
            welcome_offer(
                1,
                "Zk3mP8rD5uYb1Xe6HqS0vg",
                &host(),
                &names(&["dismiss"]),
                &[offer("wasm", &["0.5", "0.4"]), offer("web", &["0.1"])],
                &[],
                true
            ),
            r#"{"version":1,"token":"Zk3mP8rD5uYb1Xe6HqS0vg","host":{"name":"pencere-test","version":"0.0.0"},"features":["dismiss"],"views":[{"kind":"wasm","versions":["0.5","0.4"]},{"kind":"web","versions":["0.1"]}],"restart":true}"#
        );
        assert_eq!(
            welcome_offer(1, "t", &host(), &Features::default(), &[], &[], false),
            r#"{"version":1,"token":"t","host":{"name":"pencere-test","version":"0.0.0"},"views":[]}"#
        );
        // The kinds the host opens at no version the program speaks, after `views`.
        assert_eq!(
            welcome_offer(
                1,
                "t",
                &host(),
                &Features::default(),
                &[offer("web", &["0.1"])],
                &[offer("wasm", &["0.5", "0.4"])],
                false
            ),
            r#"{"version":1,"token":"t","host":{"name":"pencere-test","version":"0.0.0"},"views":[{"kind":"web","versions":["0.1"]}],"opens":[{"kind":"wasm","versions":["0.5","0.4"]}]}"#
        );
        assert_eq!(
            welcome_unsupported(&host()),
            r#"{"supported":[1],"host":{"name":"pencere-test","version":"0.0.0"}}"#
        );
        assert_eq!(need(&[]), r#"{"missing":[]}"#);
        assert_eq!(
            closed(Reason::Refused, Some("token"), None),
            r#"{"reason":"refused","code":"token"}"#
        );
        assert_eq!(closed(Reason::User, None, None), r#"{"reason":"user"}"#);
        assert_eq!(
            closed(Reason::Error, Some("view"), Some("script:2: boom")),
            r#"{"reason":"error","code":"view","message":"script:2: boom"}"#
        );
        assert_eq!(
            closed(Reason::Program, None, None),
            r#"{"reason":"program"}"#
        );
    }

    #[test]
    fn a_welcome_names_the_folder_after_the_features() {
        let dir = StageDir::new("/home/u/.pencere/a1", "0123456789abcdef0123456789abcdef").unwrap();
        assert_eq!(
            welcome_offer(
                1,
                "t",
                &host(),
                &Features {
                    names: &["dismiss", "stage"],
                    stage: Some(&dir),
                    here: None,
                },
                &[],
                &[],
                false
            ),
            r#"{"version":1,"token":"t","host":{"name":"pencere-test","version":"0.0.0"},"features":["dismiss","stage"],"stage":{"dir":"/home/u/.pencere/a1","token":"0123456789abcdef0123456789abcdef"},"views":[]}"#
        );
    }

    #[test]
    fn a_folder_is_offered_only_as_an_absolute_path_with_a_token_of_32_hex_digits() {
        let token = "0123456789abcdef0123456789abcdef";
        assert!(StageDir::new("/a", token).is_some());
        assert!(StageDir::new("a/b", token).is_none());
        assert!(StageDir::new("", token).is_none());
        assert!(StageDir::new("/a\0b", token).is_none());
        assert!(StageDir::new(&format!("/{}", "a".repeat(4096)), token).is_none());
        assert!(StageDir::new("/a", "0123456789ABCDEF0123456789ABCDEF").is_none());
        assert!(StageDir::new("/a", "0123").is_none());
    }

    #[test]
    fn the_answers_to_a_stage_and_a_fetch_have_one_member_and_a_route_has_two() {
        assert_eq!(
            transfer_pipe("0123456789abcdef0123456789abcdef"),
            r#"{"pipe":"0123456789abcdef0123456789abcdef"}"#
        );
        assert_eq!(transfer_sent(11), r#"{"sent":11}"#);
        assert_eq!(transfer_saved(11), r#"{"saved":11}"#);
        assert_eq!(transfer_failed("busy", None), r#"{"code":"busy"}"#);
        assert_eq!(
            transfer_failed("route", Some(4)),
            r#"{"code":"route","at":4}"#
        );
    }

    #[test]
    fn a_probe_is_written_as_the_fixture_has_it() {
        assert_eq!(
            probe("3f9c2a7be1d84056a9c4e7b1d2f80a65", 10),
            r#"{"token":"3f9c2a7be1d84056a9c4e7b1d2f80a65","ttl":10}"#
        );
    }

    #[test]
    fn a_probed_is_a_port_from_1_to_65535_or_a_code_and_nothing_else_is_an_answer() {
        let read = |text: &str| json::from_object::<Probed>(text).and_then(Probed::answer);
        assert_eq!(read(r#"{"port":43211}"#), Some(Ok(43211)));
        assert_eq!(read(r#"{"port":65535,"x":1}"#), Some(Ok(65535)));
        assert_eq!(read(r#"{"code":"busy"}"#), Some(Err("busy".to_owned())));
        for text in [
            r#"{"port":0}"#,
            r#"{"port":65536}"#,
            r#"{"port":-1}"#,
            r#"{"port":"43211"}"#,
            r#"{"port":1.5}"#,
            r#"{"code":7}"#,
            r#"{"code":""}"#,
            r#"{"code":"Busy"}"#,
            r#"{"code":"abcdefghijklmnopq"}"#,
            r#"{"port":43211,"code":"io"}"#,
            "{}",
            "[43211]",
            "43211",
        ] {
            assert_eq!(read(text), None, "{text}");
        }
    }

    #[test]
    fn a_host_name_with_a_line_feed_or_a_letter_from_elsewhere_stays_one_line_of_ascii() {
        let host = HostInfo {
            name: "line\nfeed \u{e9} \u{7f}".into(),
            version: "1".into(),
        };
        let text = welcome_unsupported(&host);
        assert!(json::is_frame_text(&text), "{text}");
        let back: Value = serde_json::from_str(&text).unwrap();
        assert_eq!(back["host"]["name"], "line\nfeed \u{e9} \u{7f}");
    }

    #[test]
    fn a_hello_lists_kinds_with_their_versions_and_nothing_else_is_a_list_of_them() {
        let hello = |text: &str| json::from_object::<Hello>(text);
        let read = hello(
            r#"{"versions":[1],"views":[{"kind":"wasm","versions":["0.5","0.4"],"x":1},{"kind":"web","versions":[]}]}"#,
        )
        .unwrap();
        assert_eq!(read.versions, vec![1]);
        assert_eq!(
            read.views,
            vec![offer("wasm", &["0.5", "0.4"]), offer("web", &[])]
        );
        for bad in [
            r#"{"versions":[1]}"#,
            r#"{"views":[{"kind":"web","versions":["0.1"]}]}"#,
            r#"{"versions":[1],"views":["web"]}"#,
            r#"{"versions":[1],"views":{"kind":"web","versions":["0.1"]}}"#,
            r#"{"versions":[1],"views":[{"kind":"web"}]}"#,
            r#"{"versions":[1],"views":[{"versions":["1.0"]}]}"#,
            r#"{"versions":[1],"views":[{"kind":7,"versions":["1.0"]}]}"#,
            r#"{"versions":[1],"views":[{"kind":"web","versions":"0.1"}]}"#,
            r#"{"versions":[1],"views":[{"kind":"web","versions":[1.0]}]}"#,
            r#"{"versions":[1],"views":[["web",["0.1"]]]}"#,
        ] {
            assert_eq!(hello(bad), None, "{bad}");
        }
    }

    #[test]
    fn the_token_is_read_before_the_rest_and_without_building_it() {
        assert_eq!(
            probe_token(r#"{"token":"abc","bundle":{"entry":"a"}}"#),
            TokenProbe::Token("abc".into())
        );
        assert_eq!(probe_token(r#"{"view":{"kind":"t"}}"#), TokenProbe::NoToken);
        assert_eq!(probe_token(r#"{"token":7}"#), TokenProbe::NoToken);
        assert_eq!(
            probe_token(r#"{"token":["a"],"x":{"y":[1,2,{}]}}"#),
            TokenProbe::NoToken
        );
        assert_eq!(probe_token(r#"{"token":null}"#), TokenProbe::NoToken);
        assert_eq!(probe_token("[\"abc\"]"), TokenProbe::NoToken);
        assert_eq!(probe_token("7"), TokenProbe::NoToken);
        assert_eq!(probe_token("{"), TokenProbe::NotJson);
        assert_eq!(probe_token(""), TokenProbe::NotJson);
        assert_eq!(probe_token(r#"{"token":"a"} x"#), TokenProbe::NotJson);
    }

    #[test]
    fn a_welcome_gives_the_token_of_here_after_the_folder_and_only_a_well_formed_one() {
        let token = "0123456789abcdef0123456789abcdef";
        let said = welcome_offer(
            1,
            "t",
            &host(),
            &Features {
                names: &["dismiss", "here"],
                stage: None,
                here: Some(token),
            },
            &[],
            &[],
            false,
        );
        assert_eq!(
            said,
            r#"{"version":1,"token":"t","host":{"name":"pencere-test","version":"0.0.0"},"features":["dismiss","here"],"here":{"token":"0123456789abcdef0123456789abcdef"},"views":[]}"#
        );
        let bad = welcome_offer(
            1,
            "t",
            &host(),
            &Features {
                names: &["here"],
                stage: None,
                here: Some("0123"),
            },
            &[],
            &[],
            false,
        );
        assert!(!bad.contains("\"here\":{"));
    }

    #[test]
    fn a_here_is_tokens_that_are_32_hex_digits_and_not_many() {
        let token = "0123456789abcdef0123456789abcdef";
        let read = |text: &str| {
            serde_json::from_str::<Here>(text)
                .ok()
                .and_then(Here::valid)
        };
        assert_eq!(
            read(&format!(r#"{{"seen":["{token}"],"stage":true}}"#)),
            Some(Here {
                seen: vec![token.to_owned()],
                stage: true
            })
        );
        assert_eq!(
            read("{}"),
            Some(Here {
                seen: Vec::new(),
                stage: false
            })
        );
        assert!(read(r#"{"seen":["0123"]}"#).is_none());
        assert!(read(r#"{"seen":["0123456789ABCDEF0123456789ABCDEF"]}"#).is_none());
        assert!(read(r#"{"seen":"x"}"#).is_none());
        let many = vec![format!("\"{token}\""); MAX_SEEN + 1].join(",");
        assert!(read(&format!(r#"{{"seen":[{many}]}}"#)).is_none());
    }

    #[test]
    fn a_lend_is_a_handle_an_absolute_path_and_a_mark_of_printable_words() {
        let handle = "664de63fcac3e6e61bd577ba1ea4b4be";
        let lend = |path: &str, mark: &str| Lend {
            handle: handle.to_owned(),
            path: path.to_owned(),
            mark: mark.to_owned(),
        };
        assert!(lend("/home/a/b.txt", "16777230:123:f").valid());
        assert!(!lend("b.txt", "m").valid());
        assert!(!lend("/a\nb", "m").valid());
        assert!(!lend("/a", "").valid());
        assert!(!lend("/a", &"m".repeat(MAX_MARK + 1)).valid());
        assert!(!lend("/a", "m\u{7f}").valid());
        assert!(!lend(&format!("/{}", "a".repeat(MAX_LENT_PATH)), "m").valid());
        let mut bad = lend("/a", "m");
        bad.handle = "0123".to_owned();
        assert!(!bad.valid());
        assert_eq!(lent(None), "{}");
        assert_eq!(lent(Some("handle")), r#"{"code":"handle"}"#);
    }
}
