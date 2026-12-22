//! A file or a folder the page asks to open in the system's own application for it, with the call
//! `pencere.open` (specification §9.2): the program does it, on the machine it runs on. The terminal
//! would be the wrong one to ask, because a program of another machine could then have it start an
//! application on the person's.

use std::path::Path;
use std::process::{Command, Stdio};

use serde_json::Value;

/// The method of the call.
pub(crate) const METHOD: &str = "pencere.open";

/// What sshd writes into the environment of a session.
const SESSION: [&str; 3] = ["SSH_CONNECTION", "SSH_CLIENT", "SSH_TTY"];

/// Why it was not opened: the code and the words of the call's error.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Refused {
    pub code: &'static str,
    pub message: &'static str,
}

/// The path the params name: `file` or `folder`, one of them, absolute.
fn path_of(params: &Value) -> Result<&str, Refused> {
    let said = |name| params.get(name).filter(|value| !value.is_null());
    let path = match (said("file"), said("folder")) {
        (Some(path), None) | (None, Some(path)) => path.as_str(),
        _ => None,
    };
    path.filter(|path| Path::new(path).is_absolute())
        .ok_or(Refused {
            code: "invalid",
            message: "It takes the absolute path of a file or a folder.",
        })
}

/// Starts the system's application for what `params` name, unless the person is on another machine
/// than this one (`remote`): an application started here would be on a screen they are not at.
fn start(params: &Value, remote: bool, opener: &str) -> Result<(), Refused> {
    let path = path_of(params)?;
    if remote {
        return Err(Refused {
            code: "unsupported",
            message: "The program runs on another machine.",
        });
    }
    if !Path::new(path).exists() {
        return Err(Refused {
            code: "gone",
            message: "It is not there.",
        });
    }
    // The path is absolute, so it is never read as one of the opener's options.
    let mut child = Command::new(opener)
        .arg(path)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| Refused {
            code: "unsupported",
            message: "This machine has no program that opens files.",
        })?;
    // Waited for on a thread of its own, so that it does not stay a zombie: some openers live as long
    // as the application they started.
    let _ = std::thread::Builder::new()
        .name("pencere-open".into())
        .spawn(move || child.wait());
    Ok(())
}

/// Does what a call of [`METHOD`] asks.
pub(crate) fn open(params: &Value) -> Result<(), Refused> {
    let remote = SESSION
        .iter()
        .any(|name| std::env::var_os(name).is_some_and(|value| !value.is_empty()));
    let opener = if cfg!(target_os = "macos") {
        "/usr/bin/open"
    } else {
        "xdg-open"
    };
    start(params, remote, opener)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn code(params: &Value, remote: bool, opener: &str) -> Option<&'static str> {
        start(params, remote, opener).err().map(|why| why.code)
    }

    #[test]
    fn one_absolute_path_that_is_there_is_opened_on_the_machine_the_person_is_at() {
        let here = env!("CARGO_MANIFEST_DIR");
        for named in ["file", "folder"] {
            assert_eq!(code(&json!({ named: here }), false, "true"), None);
            assert_eq!(
                code(&json!({ named: here }), true, "true"),
                Some("unsupported")
            );
            assert_eq!(
                code(&json!({ named: "/no/such/place" }), false, "true"),
                Some("gone")
            );
        }
        for bad in [
            json!({}),
            json!(null),
            json!({ "file": "notes.txt" }),
            json!({ "file": "-a" }),
            json!({ "file": 1 }),
            json!({ "file": here, "folder": here }),
            json!({ "url": "https://example.com/" }),
        ] {
            assert_eq!(code(&bad, false, "true"), Some("invalid"), "{bad}");
        }
        assert_eq!(
            code(&json!({ "file": here }), false, "no-such-opener-here"),
            Some("unsupported")
        );
    }
}
