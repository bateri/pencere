//! What goes wrong on the machine, as a failure that has a kind.
//!
//! A function of the library that fails raises a table, `{ code =, message =, path =?, errno =?,
//! at =?, kind =? }`, whose `tostring` is the message. Rust cannot throw a table through the interpreter, so
//! the failure leaves the function as a text that carries its parts, and the wrapper every function
//! of the module is given (`guarded`, in the prelude) makes the table of it. The codes are a closed
//! list, `CODES`.

use std::io;
use std::os::unix::ffi::OsStrExt as _;
use std::path::Path;

/// The marks that start the text of a failure: no message of the library starts with them.
const MARK: &str = "\u{1}failure\u{1}";
/// Between the parts of a failure's text.
const PART: char = '\u{1}';

/// The codes a failure of the library has, and no others (the reference lists what raises each).
pub const CODES: &[&str] = &[
    // files
    "not-found",
    "exists",
    "denied",
    "not-a-directory",
    "is-a-directory",
    "not-empty",
    "cross-device",
    "inside",
    "space",
    "busy",
    "io",
    // work
    "timeout",
    "cancelled",
    "stopped",
    "too-large",
    "invalid",
    "unsupported",
    "broken-pipe",
    // the view
    "ended",
    "bad-params",
    "internal",
    // a slice's own
    "database",
    // the network
    "no-host",
    "refused",
    "tls",
    "closed",
];

/// A failure of the library: what is raised, before it is a table.
pub struct Failure {
    code: std::borrow::Cow<'static, str>,
    message: String,
    path: Option<Vec<u8>>,
    errno: Option<i32>,
    at: Option<usize>,
    kind: Option<String>,
}

impl Failure {
    pub fn new(code: &'static str, message: impl Into<String>) -> Self {
        debug_assert!(CODES.contains(&code), "{code} is not a code of the library");
        Self {
            code: std::borrow::Cow::Borrowed(code),
            message: message.into(),
            path: None,
            errno: None,
            at: None,
            kind: None,
        }
    }

    /// A failure whose code is not the library's: one an app made (`pencere.failure("quota", ...)`) that a
    /// worker's function raised, carried to the app that called it.
    pub fn carried(code: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            code: std::borrow::Cow::Owned(code.into()),
            message: message.into(),
            path: None,
            errno: None,
            at: None,
            kind: None,
        }
    }

    /// The path the failure is about, as the bytes it is.
    #[must_use]
    pub fn path(mut self, path: impl AsRef<Path>) -> Self {
        self.path = Some(path.as_ref().as_os_str().as_bytes().to_vec());
        self
    }

    /// The number the system gave.
    #[must_use]
    pub fn errno(mut self, errno: Option<i32>) -> Self {
        self.errno = errno;
        self
    }

    /// Where in a text it went wrong: the byte offset, from 1.
    #[must_use]
    pub fn at(mut self, at: usize) -> Self {
        self.at = Some(at);
        self
    }

    /// What kind of the code's failure it is, in a word of the one that raises it (a database says
    /// `constraint` or `readonly`).
    #[must_use]
    pub fn kind(mut self, kind: impl Into<String>) -> Self {
        self.kind = Some(kind.into());
        self
    }

    /// The error to raise: the text `guarded` makes a table of.
    pub fn raise(self) -> mlua::Error {
        mlua::Error::runtime(self.marked())
    }

    /// The failure as the text `guarded` makes a table of.
    pub fn marked(&self) -> String {
        let hex: String = self
            .path
            .iter()
            .flatten()
            .map(|byte| format!("{byte:02x}"))
            .collect();
        let number = |value: Option<String>| value.unwrap_or_default();
        format!(
            "{MARK}{code}{PART}{errno}{PART}{at}{PART}{path}{PART}{has}{PART}{kind}{PART}{message}",
            code = self.code,
            errno = number(self.errno.map(|errno| errno.to_string())),
            at = number(self.at.map(|at| at.to_string())),
            path = hex,
            has = u8::from(self.path.is_some()),
            kind = self.kind.as_deref().unwrap_or_default(),
            // A message is text: what is not is made so.
            message = self.message,
        )
    }
}

/// The code the system's failure has.
pub fn code_of(error: &io::Error) -> &'static str {
    use io::ErrorKind as Kind;
    match error.kind() {
        Kind::NotFound => "not-found",
        Kind::AlreadyExists => "exists",
        Kind::PermissionDenied => "denied",
        Kind::NotADirectory => "not-a-directory",
        Kind::IsADirectory => "is-a-directory",
        Kind::DirectoryNotEmpty => "not-empty",
        Kind::CrossesDevices => "cross-device",
        Kind::StorageFull | Kind::QuotaExceeded => "space",
        Kind::ResourceBusy | Kind::ExecutableFileBusy => "busy",
        Kind::BrokenPipe => "broken-pipe",
        Kind::TimedOut => "timeout",
        Kind::InvalidInput | Kind::InvalidData => "invalid",
        _ => "io",
    }
}

/// A failure of the machine in the words the library has always used: `what: path: why`.
pub fn machine(what: &str, path: impl AsRef<Path>, why: &io::Error) -> mlua::Error {
    machine_failure(what, path, why).raise()
}

/// The same, before it is raised: for a job that tells the loop how it ended.
pub fn machine_failure(what: &str, path: impl AsRef<Path>, why: &io::Error) -> Failure {
    Failure::new(
        code_of(why),
        format!("{what}: {}: {}", path.as_ref().display(), super::why(why)),
    )
    .path(path)
    .errno(why.raw_os_error())
}

#[cfg(test)]
mod tests {
    use super::*;
    use io::ErrorKind as Kind;

    #[test]
    fn what_the_system_says_is_one_of_the_codes_of_the_library() {
        let of = |error: io::Error| code_of(&error);
        // Each code a failure of the machine has, from what raises it.
        assert_eq!(of(Kind::NotFound.into()), "not-found");
        assert_eq!(of(Kind::AlreadyExists.into()), "exists");
        assert_eq!(of(Kind::PermissionDenied.into()), "denied");
        assert_eq!(of(Kind::NotADirectory.into()), "not-a-directory");
        assert_eq!(of(Kind::IsADirectory.into()), "is-a-directory");
        assert_eq!(of(Kind::DirectoryNotEmpty.into()), "not-empty");
        assert_eq!(
            of(io::Error::from_raw_os_error(libc::EXDEV)),
            "cross-device"
        );
        assert_eq!(of(io::Error::from_raw_os_error(libc::ENOSPC)), "space");
        assert_eq!(of(io::Error::from_raw_os_error(libc::EBUSY)), "busy");
        assert_eq!(of(Kind::BrokenPipe.into()), "broken-pipe");
        assert_eq!(of(Kind::TimedOut.into()), "timeout");
        assert_eq!(of(Kind::InvalidData.into()), "invalid");
        assert_eq!(of(Kind::Other.into()), "io");
        for kind in [Kind::UnexpectedEof, Kind::Interrupted, Kind::OutOfMemory] {
            assert!(CODES.contains(&of(kind.into())));
        }
    }
}
