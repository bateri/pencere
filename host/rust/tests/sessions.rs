//! Every `session` entry of the fixtures' manifest: a conversation with a host
//! configured as the entry says, checked byte by byte, whether the program's
//! bytes arrive whole, cut anywhere, one at a time, or as APC bodies.

// A test fails by panicking, and indexes what it has just built.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

mod common;

use pencere_host::bundle::Store;
use pencere_host::sandbox::{Consent, Grant};
use pencere_host::session::{
    Action, EntryError, FetchError, FileError, FileGrant, FolderPage, Observed, ReadError, Session,
    Size, StageError, State,
};
use pencere_host::take::Take;
use pencere_host::token::Entropy;
use serde_json::Value;

/// What happens to the host before it answers: bytes the program writes, or something that
/// happens on the terminal's side (`event` steps of the manifest).
enum Stimulus {
    In(Vec<u8>),
    Event(Value),
}

/// A stimulus and what the host does for it: the bytes it writes, and, when the entry says, the
/// other actions it takes (`acted`) and the texts it passes to the view (`to-view`).
struct Step {
    stimulus: Stimulus,
    expected: Vec<u8>,
    acted: Option<Vec<String>>,
    to_view: Option<Vec<Vec<u8>>>,
}

fn steps(session: &Value) -> Vec<Step> {
    let list = session["steps"].as_array().unwrap();
    let mut out = Vec::new();
    let mut iter = list.iter();
    while let Some(step) = iter.next() {
        let stimulus = match step["in"].as_str() {
            Some(file) => Stimulus::In(common::file(file)),
            None => {
                assert!(step["event"].is_string(), "a step is an in or an event");
                Stimulus::Event(step.clone())
            }
        };
        let answer = iter.next().expect("an out step");
        let expected = match answer["out"].as_str() {
            Some(file) => common::file(file),
            None => Vec::new(),
        };
        let acted = answer["acted"].as_array().map(|names| {
            names
                .iter()
                .map(|name| name.as_str().unwrap().to_owned())
                .collect()
        });
        let to_view = answer["to-view"].as_array().map(|files| {
            files
                .iter()
                .map(|file| common::file(file.as_str().unwrap()))
                .collect()
        });
        out.push(Step {
            stimulus,
            expected,
            acted,
            to_view,
        });
    }
    out
}

/// How the bytes of a step reach the session.
#[derive(Clone, Copy, Debug)]
enum Feed {
    Whole,
    CutAt(usize),
    OneByOne,
    Bodies,
}

/// The name an action has in a step's `acted`.
fn name_of(action: &Action) -> Option<&'static str> {
    match action {
        // A terminal's log, not its screen: the fixtures do not name it.
        Action::Write(_) | Action::WriteView(_) | Action::Ended(_) => None,
        Action::Consent(_) => Some("consent"),
        Action::WithdrawConsent(_) => Some("withdraw-consent"),
        Action::StartView(_) => Some("start-view"),
        Action::ToView(_) => Some("to-view"),
        Action::OpenLink { .. } => Some("open-link"),
        Action::Open { .. } => Some("open"),
        Action::DestroyView => Some("destroy-view"),
        Action::ReadFile { .. } => Some("read-file"),
        Action::WriteFile { .. } => Some("write-file"),
        Action::AbortWrite { .. } => Some("abort-write"),
        Action::MakeEntry { .. } => Some("make-entry"),
        Action::FinishFolder { .. } => Some("finish-folder"),
        Action::AbortFolder { .. } => Some("abort-folder"),
        Action::StageFile { .. } => Some("stage-file"),
        Action::FetchFile { .. } => Some("fetch-file"),
        Action::Unstage { .. } => Some("unstage"),
        Action::ProbeConnect { .. } => Some("probe-connect"),
        Action::ProbeFailed { .. } => Some("probe-failed"),
        Action::ForgetFiles(_) => Some("forget-files"),
        Action::Pick { .. } => Some("pick"),
        Action::Save { .. } => Some("save"),
        Action::Lent { .. } => Some("lent"),
        Action::ListFolder { .. } => Some("list-folder"),
        Action::OpenInFolder { .. } => Some("open-in-folder"),
        Action::LetGo { .. } => Some("let-go"),
        other => panic!("an action the fixtures do not name: {other:?}"),
    }
}

/// A page's message of exactly `size` bytes: `{"pad":"aaa…"}`.
fn padded(size: usize) -> String {
    format!(
        "{{\"pad\":\"{}\"}}",
        "a".repeat(size - r#"{"pad":""}"#.len())
    )
}

/// Something that happens on the terminal's side, as the entry's `event` names it.
fn happen<S: Store, E: Entropy>(
    host: &mut Session<S, E>,
    event: &Value,
    question: &Option<Consent>,
) {
    match event["event"].as_str().unwrap() {
        "observe" => host.observe(Observed {
            alternate_screen: event["alternate-screen"].as_bool(),
            ..Observed::default()
        }),
        "allow-opens" => host.allow_opens(event["allow"].as_bool().unwrap()),
        "consent" => {
            let asked = question.as_ref().expect("a question to answer");
            let grant = match event["grant"].as_str().unwrap() {
                "all" => asked.grant_all(),
                "none" => Grant::none(),
                other => panic!("a grant of {other}"),
            };
            host.consent(asked.id, grant);
        }
        "backlog" => {
            // The terminal asks whether it may hold that many bytes of what a view says.
            let _ = host.backlog(event["waiting"].as_u64().unwrap() as usize);
        }
        "timeout" => host.timed_out(),
        "close-view" => host.close_view(),
        "restart" => host.restart(),
        "program-ended" => host.program_ended(),
        "set-size" => host.set_size(Size {
            width: event["width"].as_u64().unwrap() as u32,
            height: event["height"].as_u64().unwrap() as u32,
        }),
        "page" => {
            let text = match event["file"].as_str() {
                Some(file) => String::from_utf8(common::file(file)).unwrap(),
                None => padded(event["pad"].as_u64().unwrap() as usize),
            };
            host.view_message(&text);
        }
        // The person gave the view a file, or chose a place to save in: the handle is the next
        // value of the host's randomness, as a token is.
        "grant-file" => {
            let _ = host.grant_file(&FileGrant {
                size: event["size"].as_u64().unwrap(),
            });
        }
        "grant-save" => {
            let _ = host.grant_save();
        }
        // A file of the view was carried to another, and the host asks the program for its path
        // (§8.13): the handle is the next value of the host's randomness.
        "grant-lend" => {
            let view = host.view_id().expect("a view that has files");
            let _ = host.grant_lend(view);
        }
        // The person let a folder go on an application that took it, and the application asked
        // for it (§8.12): the handle is the next value of the host's randomness.
        "grant-dropped-folder" => {
            let view = host.view_id().expect("a view that has files");
            let _ = host.grant_dropped_folder(view, event["name"].as_str().unwrap());
        }
        // The person gave the view a folder, which the program may list and open the files of
        // (§8.14): the handle is the next value of the host's randomness.
        "grant-folder" => {
            let _ = host.grant_folder();
        }
        // What the terminal listed of it, by the id of the program's `list`: a page, or why none.
        "folder-listed" => {
            let list = event["list"].as_u64().unwrap() as u32;
            let result = match event["error"].as_str() {
                Some(code) => Err(read_error(code)),
                None => Ok(FolderPage {
                    entries: serde_json::from_value(event["entries"].clone()).unwrap(),
                    end: event["end"].as_bool().unwrap_or(false),
                    left: serde_json::from_value(event["left"].clone()).unwrap_or_default(),
                }),
            };
            host.folder_listed(list, result);
        }
        // What came of the program's `open-file`, by its id: the file is open, or why not.
        "folder-opened" => {
            let open = event["open"].as_u64().unwrap() as u32;
            let result = match event["error"].as_str() {
                Some(code) => Err(read_error(code)),
                None => Ok(event["size"].as_u64()),
            };
            host.folder_opened(open, result);
        }
        // The person gave a place up (the application's own progress, closed).
        "abandon" => host.abandon_save(event["handle"].as_str().unwrap()),
        // What the terminal did for a `make` and a `finish` of a folder, by the id of the
        // program's message.
        "entry-made" => {
            let make = event["make"].as_u64().unwrap() as u32;
            let result = match event["error"].as_str() {
                Some(code) => Err(entry_error(code)),
                None => Ok(event["landed"].as_str().map(str::to_owned)),
            };
            host.entry_made(make, result);
        }
        "folder-finished" => {
            let finish = event["finish"].as_u64().unwrap() as u32;
            let result = match event["error"].as_str() {
                Some(code) => Err(file_error(code)),
                None => Ok(()),
            };
            host.folder_finished(finish, result);
        }
        // The host asks the program for a listener on its machine's loopback (§4.10).
        "probe" => {
            let _ = host.probe(event["ttl"].as_u64().unwrap() as u8);
        }
        // The terminal hands the program what the person gave for it (§10.9): an address, a file
        // (its `path`, and a `line` and a `column`), or a folder.
        "take" => {
            let place = |name: &str| event[name].as_u64().map(|n| u32::try_from(n).unwrap());
            let take = if let Some(url) = event["url"].as_str() {
                Take::Url(url.to_owned())
            } else if let Some(path) = event["path"].as_str() {
                Take::File {
                    path: path.to_owned(),
                    line: place("line"),
                    column: place("column"),
                }
            } else {
                Take::Folder(event["folder"].as_str().unwrap().to_owned())
            };
            let _ = host.hand_over(&take);
        }
        // What the terminal did for a transfer through the host's folder, by the id of the
        // program's `stage` or `fetch`: the pipe exists, and how the file went.
        "pipe-ready" => host.pipe_ready(event["transfer"].as_u64().unwrap() as u32),
        "staged" => {
            let transfer = event["transfer"].as_u64().unwrap() as u32;
            let result = match event["error"].as_str() {
                Some(code) => Err(stage_error(code)),
                None => Ok(event["sent"].as_u64().unwrap()),
            };
            host.staged(transfer, result);
        }
        "fetched" => {
            let transfer = event["transfer"].as_u64().unwrap() as u32;
            let result = match event["error"].as_str() {
                Some(code) => Err(fetch_error(code, event["at"].as_u64())),
                None => Ok(event["saved"].as_u64().unwrap()),
            };
            host.fetched(transfer, result);
        }
        // What came of a read or a write the host asked the terminal for, by the id of the
        // program's message.
        "file-read" => {
            let read = event["read"].as_u64().unwrap() as u32;
            let result = match event["error"].as_str() {
                Some(code) => Err(file_error(code)),
                None => Ok(event["bytes"].as_str().unwrap().as_bytes().to_vec()),
            };
            host.file_read(read, result);
        }
        "file-written" => {
            let write = event["write"].as_u64().unwrap() as u32;
            let result = match event["error"].as_str() {
                Some(code) => Err(file_error(code)),
                None => Ok(()),
            };
            host.file_written(write, result);
        }
        // What a view the terminal draws itself asks of the host in its reply.
        "module-pick" => host.module_pick(event["multiple"].as_bool().unwrap()),
        "module-save" => host.module_save(event["name"].as_str().unwrap(), event["type"].as_str()),
        "panel-closed" => host.panel_closed(event["panel"].as_u64().unwrap() as u32),
        other => panic!("an event called {other}"),
    }
}

fn stage_error(code: &str) -> StageError {
    match code {
        "gone" => StageError::Gone,
        "size" => StageError::Size,
        "route" => StageError::Route,
        "io" => StageError::Io,
        other => panic!("a stage error called {other}"),
    }
}

fn fetch_error(code: &str, at: Option<u64>) -> FetchError {
    match code {
        "size" => FetchError::Size,
        "space" => FetchError::Space,
        "route" => FetchError::Route { at: at.unwrap() },
        "io" => FetchError::Io,
        other => panic!("a fetch error called {other}"),
    }
}

fn entry_error(code: &str) -> EntryError {
    match code {
        "exists" => EntryError::Exists,
        "link" => EntryError::Link,
        "kind" => EntryError::Unsupported,
        "space" => EntryError::Space,
        "io" => EntryError::Io,
        other => panic!("an entry error called {other}"),
    }
}

fn read_error(code: &str) -> ReadError {
    match code {
        "gone" => ReadError::Gone,
        "link" => ReadError::Link,
        "kind" => ReadError::Kind,
        "io" => ReadError::Io,
        other => panic!("a read error called {other}"),
    }
}

fn file_error(code: &str) -> FileError {
    match code {
        "gone" => FileError::Gone,
        "range" => FileError::Range,
        "space" => FileError::Space,
        "io" => FileError::Io,
        other => panic!("a file error called {other}"),
    }
}

fn run(session: &Value, how: impl Fn(usize) -> Feed) {
    let manifest_session = session;
    let mut host = common::session_of(
        &manifest_session["config"],
        &manifest_session["config"]["tokens"],
    );
    let mut question: Option<Consent> = None;
    for (index, step) in steps(manifest_session).iter().enumerate() {
        match &step.stimulus {
            Stimulus::Event(event) => {
                happen(&mut host, event, &question);
            }
            Stimulus::In(input) => match how(index) {
                Feed::Whole => host.feed(input),
                Feed::CutAt(at) => {
                    let at = at.min(input.len());
                    host.feed(&input[..at]);
                    host.feed(&input[at..]);
                }
                Feed::OneByOne => {
                    for byte in input.chunks(1) {
                        host.feed(byte);
                    }
                }
                Feed::Bodies => {
                    for body in common::bodies(input) {
                        host.apc_start();
                        for piece in body.chunks(7) {
                            host.apc_put(piece);
                        }
                        host.apc_end(false);
                    }
                }
            },
        }
        let actions = host.take_actions();
        for action in &actions {
            if let Action::Consent(asked) = action {
                question = Some(asked.clone());
            }
        }
        let label = format!(
            "{} step {index} ({:?})",
            manifest_session["name"],
            how(index)
        );
        assert_eq!(
            String::from_utf8_lossy(&common::written(&actions)),
            String::from_utf8_lossy(&step.expected),
            "{label}"
        );
        if let Some(names) = &step.acted {
            let acted: Vec<&str> = actions.iter().filter_map(name_of).collect();
            assert_eq!(acted, *names, "{label}: the other actions");
        }
        if let Some(files) = &step.to_view {
            let told: Vec<Vec<u8>> = actions
                .iter()
                .filter_map(|action| match action {
                    Action::ToView(text) => Some(text.as_bytes().to_vec()),
                    _ => None,
                })
                .collect();
            assert_eq!(told, *files, "{label}: what the view is told");
        }
    }
}

#[test]
fn every_session_gives_the_bytes_the_fixtures_name() {
    let manifest = common::manifest();
    let sessions = manifest["session"].as_array().unwrap();
    assert_eq!(sessions.len(), 56);
    for session in sessions {
        run(session, |_| Feed::Whole);
        run(session, |_| Feed::OneByOne);
        run(session, |_| Feed::Bodies);
    }
}

#[test]
fn a_session_does_not_depend_on_where_the_program_bytes_are_cut() {
    let manifest = common::manifest();
    for session in manifest["session"].as_array().unwrap() {
        let steps = steps(session);
        for (index, step) in steps.iter().enumerate() {
            let Stimulus::In(input) = &step.stimulus else {
                continue;
            };
            // Every place in a short step; a long one (a manifest of a thousand files) is cut at
            // its ends and at a spread of places in between, since every place would be a run of
            // the session for each byte.
            let places: Vec<usize> = if input.len() <= 4096 {
                (0..=input.len()).collect()
            } else {
                (0..=input.len())
                    .filter(|at| *at < 16 || input.len() - *at < 16 || at % 4099 == 0)
                    .collect()
            };
            for at in places {
                run(session, |i| {
                    if i == index {
                        Feed::CutAt(at)
                    } else {
                        Feed::Whole
                    }
                });
            }
        }
    }
}

#[test]
fn the_handshake_leaves_a_token_outstanding_and_the_version_mismatch_does_not() {
    let manifest = common::manifest();
    let sessions = manifest["session"].as_array().unwrap();
    for (name, state) in [
        ("handshake", State::Offered),
        ("version-mismatch", State::Idle),
    ] {
        let session = sessions.iter().find(|s| s["name"] == name).unwrap();
        let mut host = common::session_of(&session["config"], &manifest["tokens"]["issued"]);
        let Stimulus::In(input) = &steps(session)[0].stimulus else {
            panic!("{name}: a session begins with the program's bytes");
        };
        host.feed(input);
        assert_eq!(host.state(), state, "{name}");
    }
}

/// The first action of a session that `wanted` takes, with the bytes fed and the events happened
/// up to it.
fn first_action(session: &Value, wanted: impl Fn(&Action) -> bool) -> Action {
    let mut host = common::session_of(&session["config"], &session["config"]["tokens"]);
    for step in steps(session) {
        match &step.stimulus {
            Stimulus::Event(event) => happen(&mut host, event, &None),
            Stimulus::In(input) => host.feed(input),
        }
        if let Some(action) = host.take_actions().into_iter().find(&wanted) {
            return action;
        }
    }
    panic!("a session that never takes the action");
}

fn hex_of(token: &Value) -> String {
    common::token_bytes(token.as_str().unwrap())
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

#[test]
fn a_stage_and_a_fetch_ask_the_terminal_for_a_pipe_the_host_named() {
    let manifest = common::manifest();
    let sessions = manifest["session"].as_array().unwrap();
    let named = |name: &str| sessions.iter().find(|s| s["name"] == name).unwrap();

    // The tokens a session issues are drawn in order: the welcome's, the handle, then the pipe.
    let stage = named("stage-files");
    let tokens = &stage["config"]["tokens"];
    assert_eq!(
        first_action(stage, |a| matches!(a, Action::StageFile { .. })),
        Action::StageFile {
            stage: 3,
            handle: hex_of(&tokens[1]),
            offset: 0,
            pipe: hex_of(&tokens[2]),
            carried: false,
        }
    );
    let fetch = named("fetch-files");
    let tokens = &fetch["config"]["tokens"];
    assert_eq!(
        first_action(fetch, |a| matches!(a, Action::FetchFile { .. })),
        Action::FetchFile {
            fetch: 3,
            handle: hex_of(&tokens[1]),
            offset: 0,
            size: 11,
            pipe: hex_of(&tokens[2]),
        }
    );
}
