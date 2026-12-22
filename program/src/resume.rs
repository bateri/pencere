//! How the program is brought back after a restart: the Program Resume Protocol (`OSC 7577`,
//! <https://www.superlogical.com/rex/docs/build/program-resume>).
//!
//! A terminal that can start a program again gives its first process a secret, `OSC7577_TOKEN`.
//! The program signs a report of the command that brings it back with it and writes the report to
//! the terminal, which keeps the last one and starts it after a restart. The first `serve` of a
//! process takes the token out of the environment, so that nothing the program starts can report
//! in its place, and the loop of a `serve` tells the terminal while a view is up ([`Told`]). The
//! command is the one that started the program unless it names another
//! ([`crate::ViewControl::resume_with`]). A program that has no token says nothing.

use std::ffi::OsString;
use std::io::IsTerminal as _;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::{SystemTime, UNIX_EPOCH};

use pencere_wire::base64;
use pencere_wire::bundle::Digest;

/// The variable a terminal gives its token in.
const TOKEN_VARIABLE: &str = "OSC7577_TOKEN";
/// The most bytes of a report, framing included, and the most arguments: what every terminal has
/// to take. A longer one could be refused unheard, and the command before it would stand.
const MAX_BYTES: usize = 2048;
const MAX_ARGUMENTS: usize = 64;
/// The pairs of the report that takes the command back.
const CLEAR: &str = "clear=1";

/// What the program wants the terminal told.
#[derive(Clone, Debug, Default)]
pub(crate) enum Wish {
    /// The command that started it.
    #[default]
    Own,
    /// A command of its own, and the directory the program was in when it named it: one that
    /// goes elsewhere later does not take the command with it.
    Command {
        argv: Vec<OsString>,
        cwd: Option<PathBuf>,
    },
    /// That it is not to be brought back.
    Never,
}

/// What the reports of this process are made with. It has no debug form: the token is a secret.
pub(crate) struct Origin {
    token: String,
    /// The command that started the program, and the directory it was started in.
    argv: Vec<OsString>,
    cwd: Option<PathBuf>,
}

/// The origin of this process's reports, made the first time it is asked for, the token taken out
/// of the environment with it. `None` where there is no token, and where the program's input or
/// output is no terminal: it is part of a pipeline, which its command alone does not bring back.
pub(crate) fn origin() -> Option<&'static Origin> {
    static ORIGIN: OnceLock<Option<Origin>> = OnceLock::new();
    ORIGIN.get_or_init(take).as_ref()
}

#[allow(unsafe_code)]
fn take() -> Option<Origin> {
    let token = std::env::var_os(TOKEN_VARIABLE)?;
    // SAFETY: this runs at the start of the first `serve`, or where the repository's runner asks
    // for it before the thread it serves on, before the library has a thread of its own. A
    // thread of the program that reads the environment through `std` takes the same lock as this
    // write; one that reads it past `std` at this very moment is what it does not cover, and
    // `serve` says so.
    unsafe { std::env::remove_var(TOKEN_VARIABLE) };
    if !(std::io::stdin().is_terminal() && std::io::stdout().is_terminal()) {
        return None;
    }
    Some(Origin {
        token: token.into_string().ok().filter(|token| !token.is_empty())?,
        argv: std::env::args_os().collect(),
        cwd: std::env::current_dir().ok(),
    })
}

impl Origin {
    /// The pairs that say what `wish` asks: [`CLEAR`] for a command that cannot be reported, so
    /// that an earlier one is not brought back in its place.
    fn pairs(&self, wish: &Wish) -> String {
        let said = match wish {
            Wish::Own => command(&self.argv, self.cwd.as_deref()),
            Wish::Command { argv, cwd } => command(argv, cwd.as_deref()),
            Wish::Never => None,
        };
        said.unwrap_or_else(|| CLEAR.to_owned())
    }

    /// The bytes of a report of `pairs`, made now.
    fn sign(&self, pairs: &str) -> Vec<u8> {
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |since| since.as_secs());
        report(&self.token, std::process::id(), now, pairs)
    }
}

/// What the terminal has been told, so that a report is written when there is something new.
#[derive(Default)]
pub(crate) struct Told {
    pairs: Option<String>,
}

impl Told {
    /// The report to write for `wish`: where it says something new, or, with `again`, in any
    /// case (a view is shown anew, or the terminal was given to the shell meanwhile).
    pub(crate) fn tell(&mut self, origin: &Origin, wish: &Wish, again: bool) -> Option<Vec<u8>> {
        let pairs = origin.pairs(wish);
        if !again && self.pairs.as_ref() == Some(&pairs) {
            return None;
        }
        let bytes = origin.sign(&pairs);
        self.pairs = Some(pairs);
        Some(bytes)
    }

    /// The report for what was asked and not told while no view was up to tell it over, the
    /// program leaving: only where the terminal has been told something.
    pub(crate) fn catch_up(&mut self, origin: &Origin, wish: &Wish) -> Option<Vec<u8>> {
        self.pairs.as_ref()?;
        self.tell(origin, wish, false)
    }

    /// The person ended the program: the report that takes back the command told, if one was.
    pub(crate) fn end(&mut self, origin: &Origin) -> Option<Vec<u8>> {
        self.pairs.as_deref().filter(|pairs| *pairs != CLEAR)?;
        self.pairs = Some(CLEAR.to_owned());
        Some(origin.sign(CLEAR))
    }
}

/// The report of `pairs` by the process `pid` at `time`, or the one that takes the command back
/// where it would be longer than a terminal has to take.
fn report(token: &str, pid: u32, time: u64, pairs: &str) -> Vec<u8> {
    let signed = |pairs: &str| {
        let body = format!("pid={pid}:time={time}:{pairs}");
        let mac = Digest::of(format!("{body}:{token}").as_bytes());
        format!("\x1b]7577;{body}:mac={mac}\x1b\\").into_bytes()
    };
    let bytes = signed(pairs);
    if bytes.len() > MAX_BYTES {
        signed(CLEAR)
    } else {
        bytes
    }
}

/// The `argv` and `cwd` pairs of the command `argv`, run in `cwd`. `None` for one the protocol
/// cannot say, or that a terminal does not have to take.
fn command(argv: &[OsString], cwd: Option<&Path>) -> Option<String> {
    if argv.len() > MAX_ARGUMENTS {
        return None;
    }
    let cwd = cwd
        .and_then(Path::to_str)
        .filter(|cwd| cwd.starts_with('/'));
    let mut words = argv.iter().map(|word| word.to_str());
    let program = words.next()??;
    if program.is_empty() || program.starts_with('-') {
        return None;
    }
    // A path from the directory the program is in is none from where it will be started.
    let program = if program.contains('/') && !program.starts_with('/') {
        let mut rest = program;
        while let Some(after) = rest.strip_prefix("./") {
            rest = after.trim_start_matches('/');
        }
        format!("{}/{rest}", cwd?.trim_end_matches('/'))
    } else {
        program.to_owned()
    };
    let mut encoded = vec![value(&program)?];
    for word in words {
        encoded.push(value(word?)?);
    }
    let mut pairs = format!("argv={}", encoded.join(","));
    // A directory that cannot be said is left out: the terminal reads the process's own.
    if let Some(cwd) = cwd.and_then(value) {
        pairs.push_str(":cwd=");
        pairs.push_str(&cwd);
    }
    Some(pairs)
}

/// `text` as a value of a report, where it can be one: no control character, and no replacement
/// character, which stands for bytes that were no text.
fn value(text: &str) -> Option<String> {
    let said = !text.chars().any(|c| c.is_control() || c == '\u{fffd}');
    said.then(|| base64::encode(text.as_bytes()))
}

#[cfg(test)]
mod tests {
    use serde_json::Value;

    use super::*;

    /// The cases both program libraries write alike; the first four are the protocol's own.
    const FIXTURE: &str = include_str!("../../spec/draft/fixtures/resume/reports.json");

    #[test]
    fn the_shared_cases_are_written_byte_for_byte() {
        let fixture: Value = serde_json::from_str(FIXTURE).unwrap();
        let token = fixture["token"].as_str().unwrap();
        let time = fixture["time"].as_u64().unwrap();
        let cases = fixture["cases"].as_array().unwrap();
        assert!(cases.len() > 4);
        for case in cases {
            let pid = u32::try_from(case["pid"].as_u64().unwrap()).unwrap();
            let pairs = match case["argv"].as_array() {
                Some(argv) => {
                    let argv: Vec<OsString> =
                        argv.iter().map(|a| a.as_str().unwrap().into()).collect();
                    command(&argv, case["cwd"].as_str().map(Path::new))
                        .unwrap_or_else(|| CLEAR.to_owned())
                }
                None => CLEAR.to_owned(),
            };
            let written = String::from_utf8(report(token, pid, time, &pairs)).unwrap();
            assert_eq!(
                written,
                case["report"].as_str().unwrap(),
                "{}",
                case["name"]
            );
        }
    }

    #[test]
    fn a_report_is_written_when_it_says_something_new_and_taken_back_once() {
        let origin = Origin {
            token: "dummy-token-replace-me".to_owned(),
            argv: vec!["tool".into()],
            cwd: Some("/home/user".into()),
        };
        let mut told = Told::default();
        // Nothing was told: nothing is there to take back, or to say on the way out.
        assert_eq!(told.end(&origin), None);
        assert_eq!(told.catch_up(&origin, &Wish::Never), None);
        let first = told.tell(&origin, &Wish::Own, false).unwrap();
        assert!(
            String::from_utf8(first)
                .unwrap()
                .contains(":argv=dG9vbA==:")
        );
        assert_eq!(told.tell(&origin, &Wish::Own, false), None);
        assert!(told.tell(&origin, &Wish::Own, true).is_some());
        let other = Wish::Command {
            argv: vec!["tool".into(), "dir".into()],
            cwd: Some("/tmp".into()),
        };
        assert!(told.tell(&origin, &other, false).is_some());
        assert_eq!(told.catch_up(&origin, &other), None);
        assert!(told.catch_up(&origin, &Wish::Own).is_some());
        let cleared = String::from_utf8(told.end(&origin).unwrap()).unwrap();
        assert!(cleared.contains(":clear=1:mac="), "{cleared:?}");
        assert_eq!(told.end(&origin), None);
        // A program that is not to be brought back says so, and has nothing to take back after.
        let never = String::from_utf8(told.tell(&origin, &Wish::Never, true).unwrap()).unwrap();
        assert!(never.contains(":clear=1:mac="), "{never:?}");
        assert_eq!(told.end(&origin), None);
    }
}
