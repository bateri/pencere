//! A view that is a Lua script (specification §9.8) against a host
//! session: what starts it, what is routed to and from it, and that nothing it says is written
//! to the program once its view is over.

// A test fails by panicking, and indexes what it has just built.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

mod common;

use common::{Rig, TOKENS, kit_config};
use pencere_host::bundle::{Digest, Store as _};
use pencere_host::frame::Message;
use pencere_host::message;
use pencere_host::session::{
    Action, AttachedFiles, Config, FileError, FileGrant, FolderPage, MAX_VIEW_MESSAGE, ReadError,
    State, ViewKind, ViewStart,
};
use pencere_host::take::Take;
use serde_json::{Value, json};

/// What ends a view, played against the rig.
type End = fn(&mut Rig);

const TOKEN: &str = TOKENS[0];
const OTHER: &str = TOKENS[1];

/// What a script is, for the tests.
const SCRIPT: &[u8] = b"return { render = function() end }";

/// The version of the kit's interface the tests speak.
const KIT: &str = "0.5";

/// The versions the tests' hosts speak of a kind, and a program lists of it.
fn versions(kind: ViewKind) -> &'static [&'static str] {
    match kind {
        ViewKind::Web => &["0.1"],
        _ => &[KIT],
    }
}

/// A host that opens `kinds`, each at the version the tests speak of it.
fn config(kinds: &[ViewKind]) -> Config {
    let views: Vec<(ViewKind, &[&str])> = kinds.iter().map(|k| (*k, versions(*k))).collect();
    kit_config(&views)
}

fn rig(kinds: &[ViewKind]) -> Rig {
    Rig::with(config(kinds))
}

/// A `hello` that lists `names` of kinds, each at the version the tests speak of it (a name
/// the table has not got at `1.0`); the `welcome` it is answered with.
fn hello_with(rig: &mut Rig, names: &[&str]) -> Value {
    let views: Vec<Value> = names
        .iter()
        .map(|name| {
            let versions = ViewKind::from_name(name).map_or(&["1.0"][..], versions);
            json!({"kind": name, "versions": versions})
        })
        .collect();
    rig.hello_with(&Value::Array(views))
}

/// The `hello` of a program that can show either kind and prefers a script.
fn hello(rig: &mut Rig) -> Value {
    hello_with(rig, &["lua", "web"])
}

/// What a host that opens these kinds answers a program that listed them in this order:
/// `views` of its `welcome`.
fn offers(kinds: &[ViewKind]) -> Value {
    Value::Array(
        kinds
            .iter()
            .map(|kind| json!({"kind": kind.name(), "versions": versions(*kind)}))
            .collect(),
    )
}

/// An `open` of a script of `size` bytes named in the manifest, with `extra` members.
fn open(rig: &mut Rig, size: u64, extra: &Value) {
    let digest = Digest::of(SCRIPT).to_string();
    let mut body = json!({
        "token": TOKEN,
        "view": "lua",
        "version": KIT,
        "bundle": { "entry": "view.lua", "files": [
            { "path": "view.lua", "sha256": digest, "size": size, "type": "text/x-lua" }
        ] },
    });
    for (key, value) in extra.as_object().unwrap() {
        body[key] = value.clone();
    }
    rig.json("open", &body);
}

/// The script's file, as the program sends it.
fn file(rig: &mut Rig) {
    let digest = Digest::of(SCRIPT).to_string();
    let payload = pencere_host::base64::encode(SCRIPT);
    rig.send("file", None, Some(&digest), &payload);
}

/// A view that is up: `hello`, `open`, its file.
fn up(rig: &mut Rig, extra: &Value) -> ViewStart {
    hello(rig);
    open(rig, SCRIPT.len() as u64, extra);
    let (need, acted) = rig.take();
    assert_eq!(need.len(), 1, "{need:?}");
    assert_eq!(need[0].kind, "need");
    assert!(acted.is_empty(), "{acted:?}");
    file(rig);
    let (_, acted) = rig.take();
    let [Action::StartView(start)] = acted.as_slice() else {
        panic!("expected one view to start, got {acted:?}");
    };
    assert_eq!(rig.host.state(), State::Open);
    (**start).clone()
}

fn module_says(rig: &mut Rig, text: &str) -> bool {
    let written = rig.host.module_message(text);
    rig.collect();
    written
}

fn assert_wrote_nothing(rig: &mut Rig, text: &str) {
    let before = rig.host.diagnostics().ignored;
    assert!(!module_says(rig, text));
    assert!(rig.take().0.is_empty(), "the program was written to");
    assert!(rig.host.diagnostics().ignored > before);
}

/// The code of the one `closed` the host wrote.
fn refusal(rig: &mut Rig) -> String {
    let (wrote, _) = rig.take();
    assert_eq!(wrote.len(), 1, "{wrote:?}");
    assert_eq!(wrote[0].kind, "closed");
    let body: Value = serde_json::from_str(&wrote[0].payload).unwrap();
    assert_eq!(body["reason"], "refused");
    body["code"].as_str().unwrap().to_owned()
}

/// A bundle of one file of `media_type`, named `entry`.
fn one_file_bundle(entry: &str, media_type: &str) -> Value {
    let digest = Digest::of(SCRIPT).to_string();
    json!({ "entry": entry, "files": [
        { "path": entry, "sha256": digest, "size": SCRIPT.len(), "type": media_type }
    ] })
}

#[test]
fn a_view_that_is_a_script_starts_as_a_view_of_the_kit_and_says_what_it_is() {
    let mut rig = rig(&[ViewKind::Lua, ViewKind::Web]);
    let start = up(
        &mut rig,
        &json!({ "program": "demopen", "title": "Containers" }),
    );
    assert_eq!(start.kind, ViewKind::Lua);
    assert_eq!(start.version, KIT);
    assert_eq!(start.program.as_deref(), Some("demopen"));
    assert_eq!(start.title.as_deref(), Some("Containers"));
    assert!(start.policy.is_empty() && start.allow.is_empty());
    assert!(start.grant.is_empty());
    // The kit tells the script about the terminal, not the host.
    assert_eq!(start.context, None);
    // Nothing but the `need` was written.
    assert!(rig.take().0.is_empty());
    // The script is served from the store, like any bundle.
    let (media, bytes) = rig.host.serve("view.lua").unwrap();
    assert_eq!(media, "text/x-lua");
    assert_eq!(&*bytes, SCRIPT);
}

#[test]
fn what_the_program_calls_itself_is_cut_and_cleaned_like_any_label() {
    let mut rig = rig(&[ViewKind::Lua, ViewKind::Web]);
    let start = up(
        &mut rig,
        &json!({ "program": "de\u{202e}mo\npen", "title": 7 }),
    );
    assert_eq!(start.program.as_deref(), Some("demopen"));
    assert_eq!(start.title, None);
}

#[test]
fn an_access_in_the_open_of_a_script_is_not_read() {
    for access in [
        json!(3),
        json!({"connect": ["https://a.example"]}),
        json!({"connect": 5}),
    ] {
        let mut rig = rig(&[ViewKind::Lua, ViewKind::Web]);
        let start = up(&mut rig, &json!({ "access": access }));
        assert_eq!(start.kind, ViewKind::Lua);
        // No question to the person, no policy, nothing allowed.
        assert!(start.policy.is_empty() && start.grant.is_empty());
    }
}

#[test]
fn a_restart_offers_what_a_hello_that_listed_everything_is_offered() {
    // One rule makes both: the same kinds, in the host's order, at the same versions.
    let kinds = [ViewKind::Lua, ViewKind::Web];
    let mut asked = rig(&kinds);
    let welcome = hello_with(&mut asked, &["lua", "web"]);
    let mut restarted = rig(&kinds);
    restarted.host.restart();
    let (wrote, _) = restarted.take();
    assert_eq!(wrote.len(), 1);
    let offered: Value = serde_json::from_str(&wrote[0].payload).unwrap();
    assert_eq!(offered["restart"], true);
    assert_eq!(offered["views"], welcome["views"]);
    assert_eq!(offered["views"].as_array().unwrap().len(), 2);
}

#[test]
fn a_msg_of_the_program_reaches_the_view_as_it_is_and_is_not_read() {
    let mut rig = rig(&[ViewKind::Lua, ViewKind::Web]);
    up(&mut rig, &json!({}));
    let text =
        pencere_host::json::to_wire(&json!({ "push": { "id": 2, "value": [1.5, "caf\u{e9}"] } }))
            .unwrap();
    rig.send("msg", None, None, &text);
    assert_eq!(rig.take().1, vec![Action::ToView(text)]);
    // Named like the host's own messages for a page, it is still the script's.
    for own in [
        r#"{"context":{}}"#,
        r#"{"close":{}}"#,
        r#"{"link":{"url":"https://a.example"}}"#,
    ] {
        rig.send("msg", None, None, own);
        assert_eq!(rig.take().1, vec![Action::ToView(own.to_owned())]);
    }
    assert!(rig.take().0.is_empty());
}

#[test]
fn a_msg_that_is_not_an_object_or_comes_before_the_view_runs_goes_nowhere() {
    let mut rig = rig(&[ViewKind::Lua, ViewKind::Web]);
    hello(&mut rig);
    open(&mut rig, SCRIPT.len() as u64, &json!({}));
    rig.take();
    // The file is still awaited: the script is not up.
    rig.json("msg", &json!({ "push": { "id": 1 } }));
    assert!(rig.take().1.is_empty());
    file(&mut rig);
    rig.take();
    rig.send("msg", None, None, "[1,2]");
    rig.send("msg", None, None, "\"text\"");
    assert!(rig.take().1.is_empty());
    assert_eq!(rig.host.diagnostics().ignored, 3);
    // It has to be an object, not only begin like one: the host reads it as it does a page's.
    for broken in [r#"{"push":"#, r#"{"push":{"id":1}} {}"#, "{,}", "{1:2}"] {
        rig.send("msg", None, None, broken);
        assert!(rig.take().1.is_empty(), "{broken}");
    }
    assert_eq!(rig.host.diagnostics().ignored, 7);
}

#[test]
fn a_message_of_the_script_is_written_to_the_program_while_its_view_is_open() {
    let mut rig = rig(&[ViewKind::Lua, ViewKind::Web]);
    up(&mut rig, &json!({}));
    let text = r#"{"call":{"id":1,"method":"list"}}"#;
    assert!(module_says(&mut rig, text));
    let (wrote, _) = rig.take();
    assert_eq!(wrote.len(), 1);
    assert_eq!(wrote[0].kind, "msg");
    assert_eq!(wrote[0].payload, text);
    // Not an object, or only begins like one: not written.
    assert_wrote_nothing(&mut rig, "[1]");
    assert_wrote_nothing(&mut rig, r#"{"call":"#);
    assert_wrote_nothing(&mut rig, r#"{"call":{}} {"call":{}}"#);
    // Whitespace between the tokens is accepted and is not written: a frame has no byte for it.
    assert!(module_says(
        &mut rig,
        "{\n\t\"call\" : {\r\n \"id\": 1,\n\"method\":\"list\"}\n}\n"
    ));
    let (wrote, _) = rig.take();
    assert_eq!(wrote.len(), 1);
    assert_eq!(wrote[0].payload, r#"{"call" : { "id": 1,"method":"list"}}"#);
    // Named like the host's own messages for a page, it is still the script's.
    assert!(module_says(&mut rig, r#"{"close":{}}"#));
    assert_eq!(rig.take().0.len(), 1);
    assert_eq!(rig.host.state(), State::Open);
}

#[test]
fn a_message_of_the_script_over_the_limit_ends_the_view_and_the_program_is_told() {
    let mut rig = rig(&[ViewKind::Lua, ViewKind::Web]);
    up(&mut rig, &json!({}));
    // At the limit, to the byte, it is written; one byte more is a failure of the view.
    let pad = "a".repeat(MAX_VIEW_MESSAGE - r#"{"pad":""}"#.len());
    assert!(module_says(&mut rig, &format!(r#"{{"pad":"{pad}"}}"#)));
    assert_eq!(rig.take().0.len(), 1);
    assert!(!module_says(&mut rig, &format!(r#"{{"pad":"{pad}a"}}"#)));
    let (wrote, acted) = rig.take();
    assert_eq!(acted, vec![Action::DestroyView]);
    assert_eq!(wrote.len(), 1);
    assert_eq!(wrote[0].kind, "closed");
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(&wrote[0].payload).unwrap(),
        json!({"reason": "error", "code": "view", "message": "a message of the view was over 1 MiB"})
    );
    assert_eq!(rig.host.state(), State::Idle);
}

#[test]
fn nothing_the_script_says_is_written_once_its_view_is_over_however_it_ended() {
    let text = r#"{"call":{"id":1,"method":"list"}}"#;
    // Before any view.
    let mut before = rig(&[ViewKind::Lua, ViewKind::Web]);
    hello(&mut before);
    assert_wrote_nothing(&mut before, text);

    let endings: [(&str, End); 5] = [
        ("the program's bye", |rig| {
            rig.json("bye", &json!({ "token": TOKEN, "reason": "exit" }));
        }),
        ("the program's dismiss", |rig| {
            rig.json("dismiss", &json!({ "token": TOKEN }));
        }),
        ("the person closing the view", |rig| {
            rig.host.close_view();
            rig.collect();
        }),
        ("the program ending", |rig| {
            rig.host.program_ended();
            rig.collect();
        }),
        ("the view failing", |rig| {
            rig.host.view_failed("the page trapped");
            rig.collect();
        }),
    ];
    for (name, end) in endings {
        let mut rig = rig(&[ViewKind::Lua, ViewKind::Web]);
        up(&mut rig, &json!({}));
        assert!(module_says(&mut rig, text), "{name}: open");
        rig.take();
        end(&mut rig);
        // The view is gone at once, whatever ended it: nothing is waited for.
        let (_, acted) = rig.take();
        assert!(
            acted.contains(&Action::DestroyView),
            "{name}: the view is destroyed, got {acted:?}"
        );
        assert_wrote_nothing(&mut rig, text);
        // And not after the program has said hello again either: a view that is gone is gone.
        if name != "the program ending" {
            hello(&mut rig);
            assert_wrote_nothing(&mut rig, text);
        }
    }
}

#[test]
fn the_end_of_a_view_tells_the_program_why() {
    let mut rig = rig(&[ViewKind::Lua, ViewKind::Web]);
    up(&mut rig, &json!({}));
    rig.host
        .view_failed("script:12: attempt to index nil with 'x'");
    let (wrote, _) = rig.take();
    assert_eq!(wrote.len(), 1);
    assert_eq!(wrote[0].kind, "closed");
    let body: Value = serde_json::from_str(&wrote[0].payload).unwrap();
    assert_eq!(
        body,
        json!({ "reason": "error", "code": "view", "message": "script:12: attempt to index nil with 'x'" })
    );

    let mut rig = self::rig(&[ViewKind::Lua, ViewKind::Web]);
    up(&mut rig, &json!({}));
    rig.host.close_view();
    let body: Value = serde_json::from_str(&rig.take().0[0].payload).unwrap();
    assert_eq!(body, json!({ "reason": "user" }));
}

#[test]
fn a_welcome_says_the_versions_a_kind_opens_at_when_the_program_speaks_none_of_them() {
    let mut rig = rig(&[ViewKind::Lua, ViewKind::Web]);
    // The program speaks lua 9.9 and web 0.1: the host opens lua, at 0.5 only.
    let welcome = rig.hello_with(&json!([
        {"kind": "lua", "versions": ["9.9"]},
        {"kind": "web", "versions": ["0.1"]},
    ]));
    assert_eq!(
        welcome["views"],
        json!([{"kind": "web", "versions": ["0.1"]}])
    );
    // Only a kind the host opens is named, with the versions it opens, in its own order; `web` is
    // shared.
    assert_eq!(
        welcome["opens"],
        json!([{"kind": "lua", "versions": ["0.5"]}])
    );
    // A program that shares a version of every kind it lists is told nothing of the sort.
    let welcome = hello(&mut rig);
    assert!(welcome.get("opens").is_none(), "{welcome}");
}

#[test]
fn a_hello_nested_128_levels_deep_is_not_one_and_a_hello_at_127_is() {
    // The depth is counted over the whole text, the outermost object being the first level, and a
    // member nobody reads counts as well (specification §4.5).
    let hello = |levels: usize| {
        format!(
            r#"{{"versions":[1],"views":[{{"kind":"web","versions":["0.1"]}}],"x":{}{}}}"#,
            "[".repeat(levels - 1),
            "]".repeat(levels - 1)
        )
    };
    let mut rig = rig(&[ViewKind::Web]);
    rig.send("hello", None, None, &hello(128));
    assert!(rig.take().0.is_empty());
    rig.send("hello", None, None, &hello(127));
    assert_eq!(rig.take().0.len(), 1);
}

#[test]
fn what_a_view_says_is_its_own_kind_of_write_and_the_bound_is_asked_before_it_is_held() {
    use pencere_host::session::MAX_BACKLOG;
    let mut rig = rig(&[ViewKind::Lua, ViewKind::Web]);
    up(&mut rig, &json!({}));
    rig.take();
    // The host's own words and the view's are told apart.
    assert!(rig.host.module_message(r#"{"push":{"id":1,"value":1}}"#));
    let actions = rig.host.take_actions();
    assert!(
        matches!(actions.as_slice(), [Action::WriteView(_)]),
        "{actions:?}"
    );
    rig.host.close_view();
    assert!(
        rig.host
            .take_actions()
            .iter()
            .any(|a| matches!(a, Action::Write(_)))
    );
    // A view that runs again: what waits, up to the bound, is held.
    let mut rig = self::rig(&[ViewKind::Lua, ViewKind::Web]);
    up(&mut rig, &json!({}));
    rig.take();
    assert!(rig.host.backlog(MAX_BACKLOG));
    let (wrote, acted) = rig.take();
    assert!(wrote.is_empty() && !acted.contains(&Action::DestroyView));
    // Past it the view is closed as a view that failed is, and the terminal holds no more.
    assert!(!rig.host.backlog(MAX_BACKLOG + 1));
    let (wrote, acted) = rig.take();
    assert!(acted.contains(&Action::DestroyView), "{acted:?}");
    assert_eq!(wrote.len(), 1);
    assert_eq!(wrote[0].kind, "closed");
    let body: Value = serde_json::from_str(&wrote[0].payload).unwrap();
    assert_eq!(body["reason"], "error");
    assert_eq!(body["code"], "view");
    // A view that is gone has nothing to close.
    assert!(rig.host.backlog(MAX_BACKLOG + 1));
    let (wrote, acted) = rig.take();
    assert!(wrote.is_empty() && acted.is_empty());
}

#[test]
fn the_bytes_of_a_file_the_person_gave_go_to_the_program_as_the_views_words_do() {
    // A view whose interface has files beside its bundle (specification §5.5).
    let mut rig = Rig::with(kit_config(&[(ViewKind::Lua, &["0.1"])]));
    rig.hello_with(&json!([{"kind": "lua", "versions": ["0.1"]}]));
    open(&mut rig, SCRIPT.len() as u64, &json!({"version": "0.1"}));
    rig.take();
    file(&mut rig);
    rig.take();
    let handle = rig
        .host
        .grant_file(&FileGrant { size: 3 })
        .expect("a handle");
    rig.json("read", &json!({"handle": handle, "offset": 0, "length": 3}));
    let (wrote, acted) = rig.take();
    assert!(wrote.is_empty(), "{wrote:?}");
    let [Action::ReadFile { read, .. }] = acted.as_slice() else {
        panic!("expected one read, got {acted:?}");
    };
    // The `data` is the view's words (§4.8): a terminal holds it to their bound, and the signal
    // character drops it with them.
    rig.host.file_read(*read, Ok(b"abc".to_vec()));
    let actions = rig.host.take_actions();
    assert!(
        matches!(actions.as_slice(), [Action::WriteView(_)]),
        "{actions:?}"
    );
}

/// A view of `lua` that is up, its script's file sent.
fn up_with_files() -> Rig {
    let mut rig = Rig::with(kit_config(&[(ViewKind::Lua, &["0.1"])]));
    rig.hello_with(&json!([{"kind": "lua", "versions": ["0.1"]}]));
    open(&mut rig, SCRIPT.len() as u64, &json!({"version": "0.1"}));
    rig.take();
    file(&mut rig);
    rig.take();
    rig
}

#[test]
fn a_view_of_lua_at_0_1_has_files_and_a_page_has_none() {
    assert!(pencere_host::session::has_files(ViewKind::Lua));
    assert!(!pencere_host::session::has_files(ViewKind::Web));
    // A view that is up at `lua` `0.1` answers a handle's read, which a view with no files would
    // not (`the_bytes_of_a_file_the_person_gave_go_to_the_program_as_the_views_words_do` goes on
    // from there).
    let mut rig = up_with_files();
    let handle = rig
        .host
        .grant_file(&FileGrant { size: 3 })
        .expect("a view of lua 0.1 takes a file the person gave");
    rig.json("read", &json!({"handle": handle, "offset": 0, "length": 3}));
    let (_, acted) = rig.take();
    assert!(
        matches!(acted.as_slice(), [Action::ReadFile { .. }]),
        "{acted:?}"
    );
}

#[test]
fn a_file_the_terminal_holds_is_counted_at_its_own_length_not_at_what_the_program_says() {
    let mut rig = up_with_files();
    // Held already, and longer than a file beside the bundle may be: a program that says it is
    // one byte does not get it attached.
    let big = vec![7u8; 8 * 1024 * 1024 + 1];
    let digest = Digest::of(&big);
    rig.host
        .store_mut()
        .insert(pencere_host::bundle::Verified::from_bytes(big));
    rig.json(
        "attach",
        &json!({"files": [{"sha256": digest.to_string(), "size": 1}]}),
    );
    let (wrote, _) = rig.take();
    assert_eq!(wrote.len(), 1, "{wrote:?}");
    let need: Value = serde_json::from_str(&wrote[0].payload).unwrap();
    assert_eq!(
        need,
        json!({"missing": [], "refused": [{"sha256": digest.to_string(), "code": "limit"}]})
    );
}

/// A file attached to the view that is up: the program's `attach`, and the `file` the host asks
/// for. Gives the name the view draws it by.
fn attach(rig: &mut Rig, bytes: &[u8]) -> String {
    let digest = Digest::of(bytes).to_string();
    rig.json(
        "attach",
        &json!({"files": [{"sha256": digest, "size": bytes.len()}]}),
    );
    rig.take();
    rig.send(
        "file",
        None,
        Some(&digest),
        &pencere_host::base64::encode(bytes),
    );
    rig.take();
    format!("sha256:{digest}")
}

/// What another thread finds in the table under `name`.
fn read_elsewhere(table: &AttachedFiles, name: &str) -> Option<Vec<u8>> {
    let table = table.clone();
    let name = name.to_owned();
    std::thread::spawn(move || table.get(&name).map(|file| file.to_vec()))
        .join()
        .expect("the reader ran")
}

#[test]
fn a_file_attached_to_the_view_is_read_from_the_table_by_another_thread() {
    let mut rig = up_with_files();
    // The table is the session's, and handed out once: what is attached after is in it.
    let table = rig.host.attached_files();
    let picture = attach(&mut rig, b"a picture");
    assert_eq!(
        read_elsewhere(&table, &picture),
        Some(b"a picture".to_vec())
    );
    assert_eq!(
        rig.host.attached(&picture).as_deref(),
        Some(&b"a picture"[..])
    );
    // Only a `sha256:` name for what was attached answers.
    let other = format!("sha256:{}", Digest::of(b"another"));
    assert_eq!(read_elsewhere(&table, &other), None);
    assert_eq!(read_elsewhere(&table, "image.png"), None);
    assert_eq!(read_elsewhere(&table, &picture[7..]), None);
}

#[test]
fn a_file_the_program_lets_go_is_gone_from_the_table_and_the_others_stay() {
    let mut rig = up_with_files();
    let table = rig.host.attached_files();
    let first = attach(&mut rig, b"first");
    let second = attach(&mut rig, b"second");
    rig.json("detach", &json!({"files": [&first[7..]]}));
    let (_, acted) = rig.take();
    assert!(
        matches!(acted.as_slice(), [Action::ForgetFiles(names)] if names == std::slice::from_ref(&first)),
        "{acted:?}"
    );
    assert_eq!(read_elsewhere(&table, &first), None);
    assert_eq!(read_elsewhere(&table, &second), Some(b"second".to_vec()));
    // What was let go counts no more toward the limits: it can be attached again.
    attach(&mut rig, b"first");
    assert_eq!(read_elsewhere(&table, &first), Some(b"first".to_vec()));
}

#[test]
fn nothing_attached_is_in_the_table_once_the_view_is_over_however_it_ended() {
    type End = fn(&mut Rig);
    let endings: [(&str, End); 5] = [
        ("the program's bye", |rig| {
            rig.json("bye", &json!({ "token": TOKEN, "reason": "exit" }));
        }),
        ("the program's dismiss", |rig| {
            rig.json("dismiss", &json!({ "token": TOKEN }));
        }),
        ("the person closing the view", |rig| {
            rig.host.close_view();
            rig.collect();
        }),
        ("the program ending", |rig| {
            rig.host.program_ended();
            rig.collect();
        }),
        ("the view failing", |rig| {
            rig.host.view_failed("the page trapped");
            rig.collect();
        }),
    ];
    for (name, end) in endings {
        let mut rig = up_with_files();
        let table = rig.host.attached_files();
        let picture = attach(&mut rig, b"a picture");
        assert!(read_elsewhere(&table, &picture).is_some(), "{name}: held");
        end(&mut rig);
        assert_eq!(read_elsewhere(&table, &picture), None, "{name}: gone");
        assert_eq!(rig.host.attached(&picture), None, "{name}: gone");
    }
}

#[test]
fn a_view_without_files_has_an_empty_table_even_if_the_program_attaches() {
    let mut rig = Rig::new();
    let table = rig.host.attached_files();
    rig.up_web(None);
    let name = attach(&mut rig, b"a picture");
    assert_eq!(read_elsewhere(&table, &name), None);
    assert_eq!(rig.host.attached(&name), None);
}

#[test]
fn a_write_to_a_place_whose_file_is_saved_is_told_so() {
    let mut rig = up_with_files();
    let handle = rig.host.grant_save().expect("a handle");
    let write = |rig: &mut Rig| {
        rig.send_keyed(
            "write",
            pencere_host::frame::FileParams {
                handle: Some(&handle),
                offset: Some(0),
                end: true,
                error: None,
            },
            &pencere_host::base64::encode(b"hi"),
        )
    };
    let first = write(&mut rig);
    let (_, acted) = rig.take();
    assert!(
        matches!(acted.as_slice(), [Action::WriteFile { .. }]),
        "{acted:?}"
    );
    rig.host.file_written(first, Ok(()));
    let (wrote, _) = rig.take();
    assert_eq!(wrote.len(), 1);
    assert_eq!(wrote[0].payload, "{}");
    // Its last write has been written: another is answered at once, and nothing is written.
    let again = write(&mut rig);
    let (wrote, acted) = rig.take();
    assert!(acted.is_empty(), "{acted:?}");
    assert_eq!(wrote.len(), 1);
    assert_eq!(wrote[0].re(), Some(again));
    assert_eq!(wrote[0].payload, r#"{"code":"handle"}"#);
}

#[test]
fn a_place_for_a_file_dragged_out_of_the_view_has_one_part_of_the_name_the_page_said() {
    let mut rig = up_with_files();
    let dropped = dropped_in(&mut rig, "a/../b.txt").expect("a place");
    assert_eq!(dropped.name, "b.txt");
    // Any number at a time, and each is a place to save in of its own.
    let second = dropped_in(&mut rig, "c.txt").expect("a second place");
    assert_ne!(dropped.handle, second.handle);
    // The Save panel's place is made as it was, while these are out; and a Save panel that is open
    // is not in the way of a place for a file dragged out of the view.
    assert!(rig.host.grant_save().is_some());
    rig.host.module_save("notes.txt", None);
    let (_, acted) = rig.take();
    assert!(
        matches!(acted.as_slice(), [Action::Save { .. }]),
        "the panel is open: {acted:?}"
    );
    let beside = dropped_in(&mut rig, "d.txt").expect("a place beside an open panel");
    assert_eq!(beside.name, "d.txt");
    for (name, kept) in [
        ("/etc/passwd", Some("passwd")),
        ("..\\..\\x", Some("x")),
        ("..", None),
        (".", None),
        ("a/", None),
        ("", None),
        ("\u{202e}", None),
    ] {
        let made = dropped_in(&mut rig, name);
        assert_eq!(made.map(|made| made.name).as_deref(), kept, "{name:?}");
    }
    let long = dropped_in(&mut rig, &"a".repeat(300)).expect("a place");
    assert_eq!(long.name.len(), 255);
    // What the program writes by its handle is written as for any place to save in.
    let id = rig.send_keyed(
        "write",
        pencere_host::frame::FileParams {
            handle: Some(&dropped.handle),
            offset: Some(0),
            end: true,
            error: None,
        },
        &pencere_host::base64::encode(b"hi"),
    );
    let (_, acted) = rig.take();
    assert!(
        matches!(acted.as_slice(), [Action::WriteFile { write, .. }] if *write == id),
        "{acted:?}"
    );
}

#[test]
fn no_place_is_made_for_a_file_dragged_out_of_a_view_that_has_no_files() {
    let mut rig = Rig::new();
    rig.up_web(None);
    assert_eq!(rig.host.view_id(), None);
    assert_eq!(dropped_in(&mut rig, "a.txt"), None);
}

#[test]
fn a_place_is_made_only_for_the_view_that_carried_the_file() {
    let mut rig = up_with_files();
    let carried = rig.host.view_id().expect("a view that has files");
    assert!(rig.host.grant_dropped(carried, "a.txt").is_some());
    // The view ends, and the program, or another, shows a view in the pane again: what the first
    // view carried is not the second's to write.
    rig.host.restart();
    let (wrote, _) = rig.take();
    let welcome: Value = serde_json::from_str(&wrote[0].payload).unwrap();
    assert_eq!(rig.host.view_id(), None);
    assert_eq!(rig.host.grant_dropped(carried, "b.txt"), None);
    open(
        &mut rig,
        SCRIPT.len() as u64,
        &json!({"version": "0.1", "token": welcome["token"]}),
    );
    rig.take();
    let second = rig.host.view_id().expect("the second view has files");
    assert_ne!(second, carried);
    assert_eq!(rig.host.grant_dropped(carried, "b.txt"), None);
    let place = rig.host.grant_dropped(second, "b.txt").expect("a place");
    // The first view's places went with it: the program of the second cannot reach them.
    let write = write_piece(&mut rig, &place.handle, 0, true);
    let (_, acted) = rig.take();
    assert!(
        matches!(acted.as_slice(), [Action::WriteFile { write: w, .. }] if *w == write),
        "{acted:?}"
    );
    // Another session, another program in the pane: its view is none of this one's either.
    let mut other = up_with_files();
    let there = other.host.view_id().expect("a view that has files");
    assert_ne!(there, carried);
    assert_ne!(there, second);
    assert_eq!(other.host.grant_dropped(carried, "c.txt"), None);
    assert_eq!(other.host.grant_dropped(second, "c.txt"), None);
    assert!(other.host.grant_dropped(there, "c.txt").is_some());
}

#[test]
fn a_place_that_is_given_up_throws_away_what_was_written_and_refuses_the_rest() {
    let mut rig = up_with_files();
    let dropped = dropped_in(&mut rig, "a.txt").expect("a place");
    let write = |rig: &mut Rig, offset: u64, end: bool| {
        rig.send_keyed(
            "write",
            pencere_host::frame::FileParams {
                handle: Some(&dropped.handle),
                offset: Some(offset),
                end,
                error: None,
            },
            &pencere_host::base64::encode(b"hi"),
        )
    };
    let first = write(&mut rig, 0, false);
    let (_, acted) = rig.take();
    assert!(
        matches!(acted.as_slice(), [Action::WriteFile { .. }]),
        "{acted:?}"
    );
    rig.host.file_written(first, Ok(()));
    let _ = rig.take();
    rig.host.abandon_save(&dropped.handle);
    let (_, acted) = rig.take();
    assert!(
        matches!(acted.as_slice(), [Action::AbortWrite { handle }] if *handle == dropped.handle),
        "{acted:?}"
    );
    // What the program goes on to send is refused, so that it stops, and nothing is written.
    let next = write(&mut rig, 2, true);
    let (wrote, acted) = rig.take();
    assert!(acted.is_empty(), "{acted:?}");
    assert_eq!(wrote.len(), 1);
    assert_eq!(wrote[0].re(), Some(next));
    assert_eq!(wrote[0].payload, r#"{"code":"handle"}"#);
    // A place nothing was written to has nothing to throw away; one that was written to its end,
    // and a handle that is no place to save in, are left as they are.
    let unwritten = dropped_in(&mut rig, "b.txt").expect("a place");
    rig.host.abandon_save(&unwritten.handle);
    rig.host.abandon_save("nothing");
    let (_, acted) = rig.take();
    assert!(acted.is_empty(), "{acted:?}");
}

/// A place for a file asked for of a drag out of the view that runs, which began when it ran.
fn dropped_in(rig: &mut Rig, name: &str) -> Option<pencere_host::session::Dropped> {
    let view = rig.host.view_id()?;
    rig.host.grant_dropped(view, name)
}

/// A view that has files, with a folder beside the program for the files to go through (§8.11).
fn up_with_files_and_a_stage() -> Rig {
    let mut rig = up_with_files();
    rig.host.offer_stage(Some(
        pencere_host::session::StageDir::new(
            "/home/p/.pencere/stage/1",
            "3f9c2a7be1d84056a9c4e7b1d2f80a65",
        )
        .expect("a folder"),
    ));
    rig.take();
    rig
}

fn write_piece(rig: &mut Rig, handle: &str, offset: u64, end: bool) -> u32 {
    rig.send_keyed(
        "write",
        pencere_host::frame::FileParams {
            handle: Some(handle),
            offset: Some(offset),
            end,
            error: None,
        },
        &pencere_host::base64::encode(b"hi"),
    )
}

/// What a write is answered with, if it is: the code.
fn refused_with(rig: &mut Rig, write: u32) -> String {
    let (wrote, acted) = rig.take();
    assert!(acted.is_empty(), "{acted:?}");
    assert_eq!(wrote.len(), 1, "{wrote:?}");
    assert_eq!(wrote[0].re(), Some(write));
    wrote[0].payload.clone()
}

#[test]
fn a_place_given_up_while_its_file_is_on_the_way_is_not_open_again_by_what_ends_the_fetch() {
    for how in [
        "the program takes the fetch back",
        "the way is lost",
        "the file is whole",
    ] {
        let mut rig = up_with_files_and_a_stage();
        let dropped = dropped_in(&mut rig, "a.txt").expect("a place");
        let fetch = rig.json(
            "fetch",
            &json!({"handle": dropped.handle, "size": 5, "offset": 0}),
        );
        let (_, acted) = rig.take();
        assert!(
            matches!(acted.as_slice(), [Action::FetchFile { fetch: f, .. }] if *f == fetch),
            "{how}: {acted:?}"
        );
        // The person gives it up while the file is on its way through the pipe.
        rig.host.abandon_save(&dropped.handle);
        let (_, acted) = rig.take();
        assert!(acted.is_empty(), "{how}: {acted:?}");
        match how {
            "the program takes the fetch back" => {
                rig.json("unstage", &json!({"id": fetch}));
            }
            "the way is lost" => rig.host.fetched(
                fetch,
                Err(pencere_host::session::FetchError::Route { at: 3 }),
            ),
            _ => rig.host.fetched(fetch, Ok(5)),
        }
        let (told, acted) = rig.take();
        // What was written of the file is thrown away, once, and the program is told its fetch is
        // over and that it was not completed.
        assert_eq!(
            acted
                .iter()
                .filter(|a| matches!(a, Action::AbortWrite { .. }))
                .count(),
            1,
            "{how}: {acted:?}"
        );
        assert_eq!(told.len(), 1, "{how}: {told:?}");
        assert_eq!(told[0].kind, "fetched", "{how}");
        assert!(
            told[0].payload.contains("cancelled"),
            "{how}: {}",
            told[0].payload
        );
        // The place is not open again: what the program sends is refused, and nothing is written.
        let next = write_piece(&mut rig, &dropped.handle, 0, true);
        assert_eq!(
            refused_with(&mut rig, next),
            r#"{"code":"handle"}"#,
            "{how}"
        );
        let again = rig.json(
            "fetch",
            &json!({"handle": dropped.handle, "size": 5, "offset": 0}),
        );
        let (told, acted) = rig.take();
        assert!(acted.is_empty(), "{how}: {acted:?}");
        assert_eq!(told[0].re(), Some(again), "{how}");
        assert!(told[0].payload.contains("handle"), "{how}");
    }
}

#[test]
fn a_view_that_ends_while_a_given_up_fetch_is_out_throws_away_what_the_fetch_wrote() {
    let mut rig = up_with_files_and_a_stage();
    let dropped = dropped_in(&mut rig, "a.txt").expect("a place");
    rig.json(
        "fetch",
        &json!({"handle": dropped.handle, "size": 5, "offset": 0}),
    );
    rig.take();
    rig.host.abandon_save(&dropped.handle);
    rig.take();
    // The pane closes before the terminal has answered the fetch it was to stop: the pipe is shut
    // and the part is not left behind.
    rig.host.close_view();
    let (_, acted) = rig.take();
    assert!(
        acted
            .iter()
            .any(|a| matches!(a, Action::AbortWrite { handle } if *handle == dropped.handle)),
        "{acted:?}"
    );
}

#[test]
fn a_write_under_way_when_the_place_is_given_up_tells_the_program_nothing_when_it_fails() {
    let mut rig = up_with_files();
    let dropped = dropped_in(&mut rig, "a.txt").expect("a place");
    let first = write_piece(&mut rig, &dropped.handle, 0, false);
    let (_, acted) = rig.take();
    assert!(
        matches!(acted.as_slice(), [Action::WriteFile { .. }]),
        "{acted:?}"
    );
    rig.host.abandon_save(&dropped.handle);
    let (_, acted) = rig.take();
    assert!(
        matches!(acted.as_slice(), [Action::AbortWrite { .. }]),
        "{acted:?}"
    );
    // The write that was out comes back failed, after the give-up: the file is thrown away
    // already, and the program, which is refused its next piece, is not told of it twice.
    rig.host
        .file_written(first, Err(pencere_host::session::FileError::Io));
    let (told, acted) = rig.take();
    assert!(told.is_empty() && acted.is_empty(), "{told:?} {acted:?}");
    let next = write_piece(&mut rig, &dropped.handle, 2, false);
    assert_eq!(refused_with(&mut rig, next), r#"{"code":"handle"}"#);
}

#[test]
fn a_host_that_does_not_show_scripts_leaves_them_out_and_refuses_one() {
    let mut rig = rig(&[ViewKind::Web]);
    assert_eq!(hello(&mut rig)["views"], offers(&[ViewKind::Web]));
    open(&mut rig, SCRIPT.len() as u64, &json!({}));
    assert_eq!(refusal(&mut rig), "unsupported");
    assert_eq!(rig.host.state(), State::Idle);
}

#[test]
fn a_script_over_the_hosts_limit_is_refused_before_it_is_asked_for() {
    let mut config = config(&[ViewKind::Lua, ViewKind::Web]);
    config.native_entry_limit = 4;
    let mut rig = Rig::with(config);
    hello(&mut rig);
    open(&mut rig, SCRIPT.len() as u64, &json!({}));
    let (wrote, acted) = rig.take();
    assert_eq!(wrote.len(), 1);
    let body: Value = serde_json::from_str(&wrote[0].payload).unwrap();
    assert_eq!(body["code"], "limit");
    assert!(acted.is_empty());
}

#[test]
fn a_pages_message_channel_is_not_a_scripts_to_use() {
    let mut rig = rig(&[ViewKind::Lua, ViewKind::Web]);
    up(&mut rig, &json!({}));
    for text in [
        r#"{"call":{"id":1,"method":"list"}}"#,
        r#"{"context":{}}"#,
        r#"{"close":{}}"#,
    ] {
        rig.host.view_message(text);
        let (wrote, acted) = rig.take();
        assert!(wrote.is_empty() && acted.is_empty(), "{text}");
    }
    assert_eq!(rig.host.state(), State::Open);
    assert_eq!(rig.host.page_context(), None);
}

#[test]
fn a_restart_ends_the_view_and_offers_a_new_token_without_a_word_to_the_script() {
    let mut rig = rig(&[ViewKind::Lua, ViewKind::Web]);
    up(&mut rig, &json!({}));
    rig.host.restart();
    let (wrote, acted) = rig.take();
    assert!(acted.contains(&Action::DestroyView), "{acted:?}");
    assert_eq!(wrote.len(), 1);
    assert_eq!(wrote[0].kind, "welcome");
    let body: Value = serde_json::from_str(&wrote[0].payload).unwrap();
    assert_eq!(body["restart"], true);
    assert_eq!(body["token"], OTHER);
}

#[test]
fn a_web_open_needs_its_bundle_like_any_other() {
    let mut rig = rig(&[ViewKind::Lua, ViewKind::Web]);
    hello(&mut rig);
    rig.json(
        "open",
        &json!({ "token": TOKEN, "view": "web", "version": "0.1" }),
    );
    assert_eq!(refusal(&mut rig), "manifest");
}

#[test]
fn the_welcome_lists_the_kinds_the_host_opens_among_the_ones_the_program_listed_in_its_order() {
    let mut both = rig(&[ViewKind::Lua, ViewKind::Web]);
    assert_eq!(
        hello_with(&mut both, &["web", "lua"])["views"],
        offers(&[ViewKind::Web, ViewKind::Lua])
    );
    let mut both = rig(&[ViewKind::Lua, ViewKind::Web]);
    assert_eq!(
        hello_with(&mut both, &["lua", "web"])["views"],
        offers(&[ViewKind::Lua, ViewKind::Web])
    );
    // The host only eliminates: a kind it does not open, one it has never heard of and one
    // listed twice leave the rest as the program had them.
    let mut web = rig(&[ViewKind::Web]);
    let welcome = hello_with(&mut web, &["lua", "gopher", "lua", "web", "lua", "web"]);
    assert_eq!(welcome["views"], offers(&[ViewKind::Web]));
    assert_eq!(welcome["features"], json!(["dismiss"]));
}

#[test]
fn a_program_that_still_lists_the_removed_wasm_kind_has_it_left_out_like_any_unknown_name() {
    // `wasm` is not in the table of kinds any more: the host neither opens it nor names it in
    // `opens`, and the program's other kinds are answered as they are.
    let mut rig = rig(&[ViewKind::Lua, ViewKind::Web]);
    let welcome = rig.hello_with(&json!([
        {"kind": "wasm", "versions": ["3.0"]},
        {"kind": "lua", "versions": [KIT]},
        {"kind": "web", "versions": ["0.1"]},
    ]));
    assert_eq!(welcome["views"], offers(&[ViewKind::Lua, ViewKind::Web]));
    assert!(welcome.get("opens").is_none(), "{welcome}");
    assert_eq!(ViewKind::from_name("wasm"), None);
    // An `open` of it is refused as a kind the host does not open.
    open(
        &mut rig,
        SCRIPT.len() as u64,
        &json!({ "view": "wasm", "version": "3.0" }),
    );
    assert_eq!(refusal(&mut rig), "unsupported");
}

#[test]
fn a_program_that_lists_lua_2_0_finds_no_version_in_common_with_a_host_that_opens_2_1() {
    let mut rig = Rig::with(kit_config(&[
        (ViewKind::Lua, &["0.1"]),
        (ViewKind::Web, &["0.1"]),
    ]));
    let welcome = rig.hello_with(&json!([
        {"kind": "lua", "versions": ["0.2"]},
        {"kind": "web", "versions": ["0.1"]},
    ]));
    assert_eq!(
        welcome["views"],
        json!([{"kind": "web", "versions": ["0.1"]}])
    );
    assert_eq!(
        welcome["opens"],
        json!([{"kind": "lua", "versions": ["0.1"]}])
    );
}

#[test]
fn a_host_that_opens_nothing_the_program_listed_still_answers_with_an_empty_list() {
    let mut web = rig(&[ViewKind::Web]);
    let welcome = hello_with(&mut web, &["lua"]);
    assert_eq!(welcome["views"], json!([]));
    assert_eq!(welcome["token"], TOKEN);
    // Nothing can be opened with the token it carries.
    web.json(
        "open",
        &json!({ "token": TOKEN, "view": "lua", "version": KIT, "bundle": one_file_bundle("view.lua", "text/x-lua") }),
    );
    assert_eq!(refusal(&mut web), "unsupported");
}

#[test]
fn a_hello_that_lists_no_kind_of_view_is_not_answered() {
    for hello in [
        json!({ "versions": [1] }),
        json!({ "versions": [1], "views": [] }),
        json!({ "versions": [1], "views": "lua" }),
        json!({ "versions": [1], "views": [1] }),
        // The kinds alone, without their versions, are not a list of kinds with versions.
        json!({ "versions": [1], "views": ["lua"] }),
        json!({ "versions": [1], "views": [{"kind": "lua"}] }),
        json!({ "versions": [1], "views": [{"kind": "lua", "versions": "0.5"}] }),
        json!({ "versions": [1], "views": [{"kind": "lua", "versions": [0.5]}] }),
        json!({ "versions": [1], "views": [{"versions": ["0.5"]}] }),
        json!({ "versions": [1], "views": [{"kind": "lua", "versions": ["0.5"]}, "web"] }),
    ] {
        let mut rig = rig(&[ViewKind::Lua, ViewKind::Web]);
        rig.json("hello", &hello);
        assert!(rig.take().0.is_empty(), "{hello}");
        assert_eq!(rig.host.state(), State::Idle);
    }
}

#[test]
fn an_open_has_to_name_a_kind_and_a_version_the_welcome_offered() {
    // Missing, not a string: the payload is malformed.
    for (view, version) in [
        (None, Some(json!(KIT))),
        (Some(json!(7)), Some(json!(KIT))),
        (Some(json!(null)), Some(json!(KIT))),
        (Some(json!("lua")), None),
        (Some(json!("lua")), Some(json!(5))),
        (Some(json!("lua")), Some(json!(0.5))),
        (Some(json!("lua")), Some(json!(null))),
    ] {
        let mut rig = rig(&[ViewKind::Lua, ViewKind::Web]);
        hello(&mut rig);
        let mut body =
            json!({ "token": TOKEN, "bundle": one_file_bundle("view.lua", "text/x-lua") });
        if let Some(view) = view {
            body["view"] = view;
        }
        if let Some(version) = version {
            body["version"] = version;
        }
        rig.json("open", &body);
        assert_eq!(refusal(&mut rig), "manifest", "{body}");
    }
    // A name outside the table, a kind the welcome did not offer and a version of a kind it did
    // not list: unsupported.
    let script = one_file_bundle("view.lua", "text/x-lua");
    let page = common::web_bundle();
    for (listed, open) in [
        (
            &["lua", "web"][..],
            json!({ "view": "gopher", "version": "1.0", "bundle": script }),
        ),
        (
            &["lua"],
            json!({ "view": "web", "version": "0.1", "bundle": page }),
        ),
        (
            &["web"],
            json!({ "view": "lua", "version": KIT, "bundle": script }),
        ),
        (
            &["lua", "web"],
            json!({ "view": "lua", "version": "0.6", "bundle": script }),
        ),
        (
            &["lua", "web"],
            json!({ "view": "lua", "version": "0.5.1", "bundle": script }),
        ),
        (
            &["lua", "web"],
            json!({ "view": "lua", "version": "", "bundle": script }),
        ),
    ] {
        let mut rig = rig(&[ViewKind::Lua, ViewKind::Web]);
        hello_with(&mut rig, listed);
        let mut body = open.clone();
        body["token"] = json!(TOKEN);
        rig.json("open", &body);
        assert_eq!(refusal(&mut rig), "unsupported", "{listed:?} {open}");
        assert!(rig.take().1.is_empty());
    }
}

#[test]
fn a_bundle_whose_entry_is_not_what_the_view_says_is_refused_and_the_host_infers_nothing() {
    let html_for_a_script = one_file_bundle("index.html", "text/html");
    let script_for_a_page = one_file_bundle("view.lua", "text/x-lua");
    for (view, version, bundle) in [
        ("lua", KIT, Some(html_for_a_script.clone())),
        ("lua", KIT, None),
        ("web", "0.1", Some(script_for_a_page.clone())),
        ("web", "0.1", None),
    ] {
        let mut rig = rig(&[ViewKind::Lua, ViewKind::Web]);
        hello(&mut rig);
        let mut body = json!({ "token": TOKEN, "view": view, "version": version });
        if let Some(bundle) = bundle {
            body["bundle"] = bundle;
        }
        rig.json("open", &body);
        assert_eq!(refusal(&mut rig), "manifest", "{body}");
        assert_eq!(rig.host.state(), State::Idle);
    }
    // The token is spent whatever comes of the open, as before.
    let mut rig = rig(&[ViewKind::Lua, ViewKind::Web]);
    hello(&mut rig);
    rig.json(
        "open",
        &json!({ "token": TOKEN, "view": "lua", "version": KIT }),
    );
    assert_eq!(refusal(&mut rig), "manifest");
    rig.json(
        "open",
        &json!({ "token": TOKEN, "view": "lua", "version": KIT }),
    );
    assert_eq!(refusal(&mut rig), "token");
}

#[test]
fn a_restart_offers_every_kind_the_host_opens_in_its_own_order_with_every_version() {
    let mut config =
        common::kit_config(&[(ViewKind::Lua, &["0.5", "0.4"]), (ViewKind::Web, &["0.1"])]);
    // A kind listed twice counts once, at its first place.
    config
        .views
        .push(pencere_host::session::Offer::new(ViewKind::Web, &["9.9"]));
    let mut rig = Rig::with(config);
    let token = rig.hello_with(&json!([{"kind": "lua", "versions": ["0.5"]}]));
    assert_eq!(
        token["views"],
        json!([{"kind": "lua", "versions": ["0.5"]}])
    );
    rig.host.restart();
    let (wrote, _) = rig.take();
    let welcome: Value = serde_json::from_str(&wrote[0].payload).unwrap();
    assert_eq!(
        welcome["views"],
        json!([
            {"kind": "lua", "versions": ["0.5", "0.4"]},
            {"kind": "web", "versions": ["0.1"]},
        ])
    );
    // A program opens what it likes of them with the new token, at any of the versions.
    let mut body = json!({ "token": OTHER, "view": "lua", "version": "0.4",
        "bundle": one_file_bundle("view.lua", "text/x-lua") });
    rig.json("open", &body);
    assert!(rig.take().0.iter().all(|m| m.kind != "closed"));
    // And what the restart did not offer is refused.
    rig.host.restart();
    rig.take();
    body["token"] = json!(TOKENS[2]);
    body["version"] = json!("0.3");
    rig.json("open", &body);
    assert_eq!(refusal(&mut rig), "unsupported");
}

#[test]
fn the_words_a_view_failed_with_are_cut_and_cleaned_before_the_program_is_told_them() {
    let mut rig = rig(&[ViewKind::Lua]);
    up(&mut rig, &json!({}));
    let long = "x".repeat(2000);
    rig.host
        .view_failed(&format!("\u{1b}[31mscript:1:\u{202e} {long}\n"));
    let (wrote, _) = rig.take();
    let body: Value = serde_json::from_str(&wrote[0].payload).unwrap();
    let message = body["message"].as_str().unwrap();
    // No escape, no override, no newline; at most the most the protocol allows; blanks trimmed.
    assert!(message.starts_with("[31mscript:1: xxx"), "{message}");
    assert_eq!(
        message.chars().count(),
        pencere_host::session::MAX_FAILURE_CHARS
    );
    // A view with nothing to say says nothing.
    let mut rig = self::rig(&[ViewKind::Lua]);
    up(&mut rig, &json!({}));
    rig.host.view_failed(" \n ");
    let body: Value = serde_json::from_str(&rig.take().0[0].payload).unwrap();
    assert_eq!(body, json!({ "reason": "error", "code": "view" }));
}

#[test]
fn the_words_of_a_failure_told_when_no_view_is_up_are_not_left_for_another_close() {
    let mut rig = rig(&[ViewKind::Lua, ViewKind::Web]);
    hello(&mut rig);
    // No view yet: nothing to fail, nothing to remember.
    rig.host.view_failed("script:1: late");
    rig.take();
    // A bundle that fails verification is a close of its own, with its own code and no words.
    open(&mut rig, SCRIPT.len() as u64, &json!({}));
    rig.take();
    let digest = Digest::of(SCRIPT).to_string();
    rig.send(
        "file",
        None,
        Some(&digest),
        &pencere_host::base64::encode(b"not the bytes"),
    );
    let (wrote, _) = rig.take();
    let body: Value = serde_json::from_str(&wrote.last().unwrap().payload).unwrap();
    assert_eq!(body, json!({ "reason": "error", "code": "bundle" }));
}

/// The view asks to open `url` of itself, not for what the person did: what the host wrote and did, and the
/// diagnostics' counts of what was read and what was ignored, before and after.
fn module_link(rig: &mut Rig, url: &str) -> (Vec<Message>, Vec<Action>, (u64, u64)) {
    let before = *rig.host.diagnostics();
    rig.host.module_open(Take::Url(url.into()), false, false);
    let (wrote, acted) = rig.take();
    let after = *rig.host.diagnostics();
    (
        wrote,
        acted,
        (after.read - before.read, after.ignored - before.ignored),
    )
}

#[test]
fn every_link_of_the_bridge_fixtures_is_to_a_view_of_the_kit_what_it_is_to_a_page() {
    // The rule of a page's `link` (§9.7) is the rule of the link of a kit view's reply (§9.8):
    // each entry's address, given as a reply's link, comes to the entry's outcome.
    let manifest = common::manifest();
    let entries: Vec<&Value> = manifest["bridge"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|entry| entry["file"].as_str().unwrap().starts_with("bridge/link"))
        .collect();
    assert_eq!(entries.len(), 6);
    for entry in entries {
        let file = entry["file"].as_str().unwrap();
        let message: Value = serde_json::from_slice(&common::file(file)).unwrap();
        let url = message["link"]["url"].as_str().unwrap();
        {
            let mut rig = self::rig(&[ViewKind::Lua]);
            up(&mut rig, &json!({}));
            rig.take();
            let (wrote, acted, counts) = module_link(&mut rig, url);
            assert!(wrote.is_empty(), "{file}: the program was written to");
            match entry["outcome"].as_str().unwrap() {
                "link" => {
                    let [Action::OpenLink { url: asked, .. }] = acted.as_slice() else {
                        panic!("{file}: {acted:?}");
                    };
                    assert_eq!(asked, entry["url"].as_str().unwrap(), "{file}");
                    assert_eq!(counts, (1, 0), "{file}");
                }
                "dropped" => {
                    assert!(acted.is_empty(), "{file}: {acted:?}");
                    assert_eq!(counts, (0, 1), "{file}");
                }
                other => panic!("{file}: an outcome {other}"),
            }
            assert_eq!(rig.host.state(), State::Open);
        }
    }
}

#[test]
fn a_kit_view_asks_about_a_link_as_a_page_does_and_is_never_answered() {
    let mut rig = rig(&[ViewKind::Lua, ViewKind::Web]);
    up(&mut rig, &json!({}));
    rig.take();
    let (_, acted, _) = module_link(&mut rig, "https://example.com/docs");
    let [Action::OpenLink { link, .. }] = acted.as_slice() else {
        panic!("{acted:?}");
    };
    let link = *link;
    // Whatever the person says, the view hears nothing and the program neither.
    rig.host.link_decision(link, true);
    rig.host.link_decision(link, false);
    let (wrote, acted) = rig.take();
    assert!(wrote.is_empty() && acted.is_empty());
    // No more questions are open at once than for a page, and an answer makes room.
    let mut asked = Vec::new();
    for n in 0..pencere_host::session::MAX_OPEN_LINKS {
        let (_, acted, _) = module_link(&mut rig, &format!("https://example.com/{n}"));
        let [Action::OpenLink { link, .. }] = acted.as_slice() else {
            panic!("{n}: {acted:?}");
        };
        asked.push(*link);
    }
    let (_, acted, counts) = module_link(&mut rig, "https://example.com/one-too-many");
    assert!(acted.is_empty());
    assert_eq!(counts, (0, 1));
    rig.host.link_decision(asked[3], false);
    let (_, acted, _) = module_link(&mut rig, "https://example.com/room");
    assert_eq!(acted.len(), 1, "{acted:?}");
}

#[test]
fn a_link_with_no_kit_view_open_or_from_a_host_that_opens_none_is_dropped() {
    // A host that opens no links opens none for a kit view either.
    let mut config = config(&[ViewKind::Lua]);
    config.open_links = false;
    let mut rig = Rig::with(config);
    up(&mut rig, &json!({}));
    rig.take();
    let (wrote, acted, counts) = module_link(&mut rig, "https://example.com");
    assert!(wrote.is_empty() && acted.is_empty());
    assert_eq!(counts, (0, 1));
    // Before any view, after it, and while the view is a page (whose links come by its bridge).
    let mut rig = self::rig(&[ViewKind::Lua, ViewKind::Web]);
    hello(&mut rig);
    rig.take();
    let (wrote, acted, counts) = module_link(&mut rig, "https://example.com");
    assert!(wrote.is_empty() && acted.is_empty());
    assert_eq!(counts, (0, 1));
    let mut web = Rig::new();
    web.up_web(None);
    web.take();
    let (wrote, acted, counts) = module_link(&mut web, "https://example.com");
    assert!(wrote.is_empty() && acted.is_empty());
    assert_eq!(counts, (0, 1));
    let mut ended = self::rig(&[ViewKind::Lua, ViewKind::Web]);
    up(&mut ended, &json!({}));
    ended.host.close_view();
    ended.take();
    let (wrote, acted, counts) = module_link(&mut ended, "https://example.com");
    assert!(wrote.is_empty() && acted.is_empty());
    assert_eq!(counts, (0, 1));
}

/// What the person asked for in a kit view is opened with no question; what the host may not open is
/// dropped, and a file is opened for nobody but them.
#[test]
fn what_the_person_asked_a_kit_view_to_open_is_opened_with_no_question() {
    let url = || Take::Url("https://example.com/docs".into());
    let file = |path: &str| Take::File {
        path: path.into(),
        line: Some(12),
        column: Some(3),
    };
    let folder = || Take::Folder("/home/me".into());
    let mut rig = rig(&[ViewKind::Lua]);
    up(&mut rig, &json!({}));
    rig.take();
    for (target, outside) in [
        (url(), false),
        (url(), true),
        (file("/home/me/a b.txt"), false),
        (folder(), false),
    ] {
        rig.host.module_open(target.clone(), outside, true);
        let (wrote, acted) = rig.take();
        assert!(wrote.is_empty(), "the program was written to");
        let [
            Action::Open {
                target: opened,
                outside: out,
            },
        ] = acted.as_slice()
        else {
            panic!("{acted:?}");
        };
        assert_eq!((opened, *out), (&target, outside));
    }
    for (target, outside, by_person) in [
        (file("/home/me/a.txt"), false, false),
        (folder(), false, false),
        (file("/home/me/a.txt"), true, true),
        (file("a.txt"), false, true),
        (Take::Url("file:///etc/passwd".into()), false, true),
        (Take::Url("ssh://host".into()), true, true),
    ] {
        rig.host.module_open(target.clone(), outside, by_person);
        let (wrote, acted) = rig.take();
        assert!(
            wrote.is_empty() && acted.is_empty(),
            "{target:?}: {acted:?}"
        );
    }
    // What the view asks of itself is a question, which says where the address would be opened.
    rig.host.module_open(url(), true, false);
    let (_, acted) = rig.take();
    let [Action::OpenLink { outside: true, .. }] = acted.as_slice() else {
        panic!("{acted:?}");
    };
}

// ---- a folder the person let a drag go on (§8.12) ---------------------------------------------

/// A view that has files, on a host that makes places of folders.
fn up_with_folders() -> Rig {
    let mut rig = up_with_files();
    rig.host.offer_folder_write(true);
    rig
}

/// A place of a folder named `name`.
fn folder_in(rig: &mut Rig, name: &str) -> pencere_host::session::Dropped {
    let view = rig.host.view_id().expect("a view that has files");
    rig.host
        .grant_dropped_folder(view, name)
        .expect("a place for a folder")
}

/// The program says `make`; what the host answers at once, if it does.
fn make(rig: &mut Rig, folder: &str, path: &str, kind: &str, target: Option<&str>) -> u32 {
    let mut body = json!({"handle": folder, "path": path, "kind": kind});
    if let Some(target) = target {
        body["target"] = json!(target);
    }
    rig.json("make", &body)
}

/// What a `make` is answered with, when the session answers it itself: the payload.
fn made_with(rig: &mut Rig, id: u32) -> Value {
    let (told, acted) = rig.take();
    assert!(acted.is_empty(), "{acted:?}");
    assert_eq!(told.len(), 1, "{told:?}");
    assert_eq!(told[0].kind, "made");
    assert_eq!(told[0].re(), Some(id));
    serde_json::from_str(&told[0].payload).unwrap()
}

/// A `make` the terminal is asked about, which it makes: the `made` that comes back.
fn made_ok(rig: &mut Rig, folder: &str, path: &str, kind: &str, target: Option<&str>) -> Value {
    let id = make(rig, folder, path, kind, target);
    let (told, acted) = rig.take();
    assert!(told.is_empty(), "{told:?}");
    assert!(
        matches!(acted.as_slice(), [Action::MakeEntry { make, .. }] if *make == id),
        "{acted:?}"
    );
    rig.host.entry_made(id, Ok(None));
    made_with(rig, id)
}

/// The handle of the place of a file made in `folder` at `path`.
fn file_in(rig: &mut Rig, folder: &str, path: &str) -> String {
    let made = made_ok(rig, folder, path, "file", None);
    made["handle"].as_str().expect("a handle").to_owned()
}

/// The program sends `finish`.
fn finish(rig: &mut Rig, handle: &str, cancel: bool) -> u32 {
    let mut body = json!({"handle": handle});
    if cancel {
        body["cancel"] = json!(true);
    }
    rig.json("finish", &body)
}

fn finished_with(rig: &mut Rig, id: u32) -> Value {
    let (told, acted) = rig.take();
    assert!(acted.is_empty(), "{acted:?}");
    assert_eq!(told.len(), 1, "{told:?}");
    assert_eq!(told[0].kind, "finished");
    assert_eq!(told[0].re(), Some(id));
    serde_json::from_str(&told[0].payload).unwrap()
}

#[test]
fn a_host_that_makes_places_of_folders_says_so_and_one_that_does_not_makes_none() {
    let mut rig = up_with_files();
    let view = rig.host.view_id().expect("a view that has files");
    assert_eq!(rig.host.grant_dropped_folder(view, "photos"), None);
    // Nor is a `make` or a `finish` answered, as the feature is not listed.
    let id = make(&mut rig, &"0".repeat(32), "a", "folder", None);
    let _ = finish(&mut rig, &"0".repeat(32), false);
    let (told, acted) = rig.take();
    assert!(
        told.is_empty() && acted.is_empty(),
        "{id} {told:?} {acted:?}"
    );

    let mut rig = Rig::with(kit_config(&[(ViewKind::Lua, &["0.1"])]));
    rig.host.offer_folder_write(true);
    let welcome = rig.hello_with(&json!([{"kind": "lua", "versions": ["0.1"]}]));
    assert_eq!(welcome["features"], json!(["dismiss", "folder-write"]));
}

#[test]
fn the_place_of_a_folder_has_a_name_by_the_rule_of_a_files_and_only_for_the_view_that_carried_it() {
    let mut rig = up_with_folders();
    let carried = rig.host.view_id().expect("a view that has files");
    assert_eq!(folder_in(&mut rig, "a/../photos").name, "photos");
    assert_eq!(folder_in(&mut rig, ".hidden").name, "hidden");
    let view = rig.host.view_id().unwrap();
    for name in ["", "..", ".", "a/", "\u{202e}"] {
        assert_eq!(rig.host.grant_dropped_folder(view, name), None, "{name:?}");
    }
    rig.host.restart();
    rig.take();
    assert_eq!(rig.host.grant_dropped_folder(carried, "photos"), None);
    let mut web = Rig::new();
    web.host.offer_folder_write(true);
    web.up_web(None);
    assert_eq!(web.host.view_id(), None);
}

#[test]
fn a_tree_is_made_entry_by_entry_and_the_folder_has_its_name_when_the_program_finishes_it() {
    let mut rig = up_with_folders();
    let folder = folder_in(&mut rig, "photos");
    // A folder, a file with a leading dot inside it, a link, and the handle of a file the program
    // writes to as to any place.
    assert_eq!(
        made_ok(&mut rig, &folder.handle, "2024", "folder", None),
        json!({})
    );
    let id = make(&mut rig, &folder.handle, "2024/.git/config", "file", None);
    let (_, acted) = rig.take();
    let [
        Action::MakeEntry {
            make: asked,
            folder: made_in,
            parts,
            entry: pencere_host::session::Entry::File { handle },
        },
    ] = acted.as_slice()
    else {
        panic!("{acted:?}");
    };
    assert_eq!((*asked, made_in.as_str()), (id, folder.handle.as_str()));
    assert_eq!(parts, &["2024", ".git", "config"]);
    let file = handle.clone();
    rig.host.entry_made(id, Ok(None));
    assert_eq!(made_with(&mut rig, id), json!({"handle": file}));
    assert_eq!(
        made_ok(
            &mut rig,
            &folder.handle,
            "2024/link",
            "link",
            Some("../../x")
        ),
        json!({})
    );
    let write = write_piece(&mut rig, &file, 0, true);
    let (_, acted) = rig.take();
    assert!(
        matches!(acted.as_slice(), [Action::WriteFile { write: w, handle, .. }] if *w == write && *handle == file),
        "{acted:?}"
    );
    rig.host.file_written(write, Ok(()));
    let (told, _) = rig.take();
    assert_eq!(told[0].kind, "wrote");
    // The folder has its name only when the program says it is whole.
    let done = finish(&mut rig, &folder.handle, false);
    let (told, acted) = rig.take();
    assert!(told.is_empty(), "{told:?}");
    assert_eq!(
        acted,
        [Action::FinishFolder {
            finish: done,
            folder: folder.handle.clone(),
            left: vec![],
        }]
    );
    rig.host.folder_finished(done, Ok(()));
    assert_eq!(finished_with(&mut rig, done), json!({}));
    // Nothing is made in it any more, and it is not finished twice.
    let again = make(&mut rig, &folder.handle, "x", "folder", None);
    assert_eq!(made_with(&mut rig, again), json!({"code": "handle"}));
    let twice = finish(&mut rig, &folder.handle, false);
    assert_eq!(finished_with(&mut rig, twice), json!({"code": "handle"}));
}

#[test]
fn a_path_that_is_not_one_is_refused_and_never_cleaned() {
    let mut rig = up_with_folders();
    let folder = folder_in(&mut rig, "photos");
    let long = format!("{}/x", "a/".repeat(600));
    let part = "b".repeat(256);
    for path in [
        "",
        "/etc/passwd",
        "../x",
        "a/../b",
        "a/./b",
        "a//b",
        "a/",
        "a\\b",
        "a\u{0}b",
        "a\nb",
        "a\u{202e}b",
        long.as_str(),
        part.as_str(),
    ] {
        let id = make(&mut rig, &folder.handle, path, "file", None);
        assert_eq!(made_with(&mut rig, id), json!({"code": "path"}), "{path:?}");
    }
    // A name that begins with a dot is a name like any other inside the folder, and a path of
    // exactly 1024 bytes is one.
    let id = make(&mut rig, &folder.handle, ".gitignore", "file", None);
    let (_, acted) = rig.take();
    assert!(
        matches!(acted.as_slice(), [Action::MakeEntry { .. }]),
        "{acted:?}"
    );
    rig.host.entry_made(id, Ok(None));
    rig.take();
    let at_the_limit = format!("{}/{}", "a".repeat(255), "b".repeat(255))
        + "/"
        + &"c".repeat(255)
        + "/"
        + &"d".repeat(255);
    assert_eq!(at_the_limit.len(), 1023);
    let id = make(&mut rig, &folder.handle, &at_the_limit, "folder", None);
    let (_, acted) = rig.take();
    assert!(
        matches!(acted.as_slice(), [Action::MakeEntry { .. }]),
        "{acted:?}"
    );
    rig.host.entry_made(id, Ok(None));
    rig.take();
    // A kind it does not know, a link without a target, a target that is not one.
    for (kind, target) in [
        ("pipe", None),
        ("link", None),
        ("link", Some("")),
        ("link", Some("a\u{0}b")),
    ] {
        let id = make(&mut rig, &folder.handle, "x", kind, target);
        let told = made_with(&mut rig, id);
        assert_eq!(told["code"], if kind == "pipe" { "kind" } else { "path" });
    }
    // A handle that is no place of a folder.
    let id = make(&mut rig, &"0".repeat(32), "x", "file", None);
    assert_eq!(made_with(&mut rig, id), json!({"code": "handle"}));
    let id = make(&mut rig, "not a handle", "x", "file", None);
    assert_eq!(made_with(&mut rig, id), json!({"code": "handle"}));
    let id = make(&mut rig, &folder.handle[..8], "x", "file", None);
    assert_eq!(made_with(&mut rig, id), json!({"code": "handle"}));
}

#[test]
fn nothing_is_made_beneath_a_link_the_program_made() {
    let mut rig = up_with_folders();
    let folder = folder_in(&mut rig, "photos");
    made_ok(&mut rig, &folder.handle, "a/link", "link", Some("/"));
    for (path, kind) in [
        ("a/link/x", "file"),
        ("a/link/x/y", "folder"),
        ("a/link/x", "link"),
    ] {
        let id = make(
            &mut rig,
            &folder.handle,
            path,
            kind,
            (kind == "link").then_some("t"),
        );
        assert_eq!(made_with(&mut rig, id), json!({"code": "link"}), "{path}");
    }
    // The link itself is the last part, which is no part beneath it; beside it is not beneath it.
    made_ok(&mut rig, &folder.handle, "a/other", "file", None);
    made_ok(&mut rig, &folder.handle, "a/link2", "folder", None);
}

#[test]
fn an_entry_the_terminal_does_not_make_is_told_as_its_code_and_leaves_no_place() {
    let mut rig = up_with_folders();
    let folder = folder_in(&mut rig, "photos");
    for (error, code) in [
        (pencere_host::session::EntryError::Exists, "exists"),
        (pencere_host::session::EntryError::Link, "link"),
        (pencere_host::session::EntryError::Unsupported, "kind"),
        (pencere_host::session::EntryError::Io, "io"),
    ] {
        let id = make(&mut rig, &folder.handle, "a", "file", None);
        let (_, acted) = rig.take();
        let [
            Action::MakeEntry {
                entry: pencere_host::session::Entry::File { handle },
                ..
            },
        ] = acted.as_slice()
        else {
            panic!("{acted:?}");
        };
        let handle = handle.clone();
        rig.host.entry_made(id, Err(error));
        assert_eq!(made_with(&mut rig, id), json!({"code": code}));
        // The place was never handed out: a write to it is refused.
        let write = write_piece(&mut rig, &handle, 0, true);
        assert_eq!(refused_with(&mut rig, write), r#"{"code":"handle"}"#);
    }
    // A result for a make that is not out goes nowhere.
    rig.host.entry_made(999, Ok(None));
    let (told, acted) = rig.take();
    assert!(told.is_empty() && acted.is_empty(), "{told:?} {acted:?}");
}

#[test]
fn no_more_than_eight_places_of_one_folder_are_open_and_one_that_ends_makes_room() {
    let mut rig = up_with_folders();
    let folder = folder_in(&mut rig, "photos");
    let other = folder_in(&mut rig, "videos");
    let files: Vec<String> = (0..8)
        .map(|i| file_in(&mut rig, &folder.handle, &format!("f{i}")))
        .collect();
    let id = make(&mut rig, &folder.handle, "ninth", "file", None);
    assert_eq!(made_with(&mut rig, id), json!({"code": "busy"}));
    // A folder, a link and the places of another folder are not counted.
    made_ok(&mut rig, &folder.handle, "dir", "folder", None);
    made_ok(&mut rig, &folder.handle, "ln", "link", Some("f0"));
    file_in(&mut rig, &other.handle, "g0");
    // The last write of a place ends it.
    let write = write_piece(&mut rig, &files[0], 0, true);
    rig.take();
    rig.host.file_written(write, Ok(()));
    rig.take();
    file_in(&mut rig, &folder.handle, "ninth");
    // A place the program gives up makes room too.
    let id = make(&mut rig, &folder.handle, "tenth", "file", None);
    assert_eq!(made_with(&mut rig, id), json!({"code": "busy"}));
    let cancel = finish(&mut rig, &files[1], true);
    assert_eq!(
        finished_with(&mut rig, cancel),
        json!({"code": "cancelled"})
    );
    file_in(&mut rig, &folder.handle, "tenth");
}

#[test]
fn a_folder_the_person_gives_up_leaves_nothing_and_what_the_program_sends_is_refused() {
    let mut rig = up_with_folders();
    let folder = folder_in(&mut rig, "photos");
    let file = file_in(&mut rig, &folder.handle, "a");
    let ended = file_in(&mut rig, &folder.handle, "b");
    let write = write_piece(&mut rig, &file, 0, false);
    rig.take();
    rig.host.file_written(write, Ok(()));
    rig.take();
    let last = write_piece(&mut rig, &ended, 0, true);
    rig.take();
    rig.host.file_written(last, Ok(()));
    rig.take();
    rig.host.abandon_save(&folder.handle);
    let (told, acted) = rig.take();
    assert!(told.is_empty(), "{told:?}");
    // What was written to the place that was not over is thrown away, and the folder with it.
    assert_eq!(
        acted,
        [
            Action::AbortWrite {
                handle: file.clone()
            },
            Action::AbortFolder {
                folder: folder.handle.clone()
            },
        ]
    );
    let write = write_piece(&mut rig, &file, 2, true);
    assert_eq!(refused_with(&mut rig, write), r#"{"code":"handle"}"#);
    let id = make(&mut rig, &folder.handle, "c", "folder", None);
    assert_eq!(made_with(&mut rig, id), json!({"code": "handle"}));
    let done = finish(&mut rig, &folder.handle, false);
    assert_eq!(finished_with(&mut rig, done), json!({"code": "cancelled"}));
    // The folder is given up once.
    rig.host.abandon_save(&folder.handle);
    let (told, acted) = rig.take();
    assert!(told.is_empty() && acted.is_empty(), "{told:?} {acted:?}");
}

#[test]
fn a_folder_given_up_while_it_waits_for_its_writes_tells_the_program_cancelled_at_once() {
    let mut rig = up_with_folders();
    let folder = folder_in(&mut rig, "photos");
    let file = file_in(&mut rig, &folder.handle, "a");
    let write = write_piece(&mut rig, &file, 0, true);
    rig.take();
    // The program says the folder is whole while a write is out: the terminal is not asked yet.
    let done = finish(&mut rig, &folder.handle, false);
    let (told, acted) = rig.take();
    assert!(told.is_empty() && acted.is_empty(), "{told:?} {acted:?}");
    rig.host.abandon_save(&folder.handle);
    let (told, acted) = rig.take();
    assert_eq!(
        acted,
        [Action::AbortFolder {
            folder: folder.handle.clone()
        }]
    );
    assert_eq!(told.len(), 1, "{told:?}");
    assert_eq!(told[0].re(), Some(done));
    assert_eq!(told[0].payload, r#"{"code":"cancelled"}"#);
    // Nothing was asked of the terminal that a result could change.
    rig.host.file_written(write, Ok(()));
    let (told, acted) = rig.take();
    assert!(
        told.iter().all(|message| message.kind == "wrote") && acted.is_empty(),
        "{told:?} {acted:?}"
    );
}

/// The terminal may have named the folder before it heard it was given up: once it was asked to,
/// the program is told what came of it, not that it was cancelled.
#[test]
fn a_folder_given_up_after_the_terminal_was_asked_to_name_it_is_answered_by_what_the_terminal_says()
{
    for (result, told) in [
        (Ok(()), "{}"),
        (Err(FileError::Io), r#"{"code":"cancelled"}"#),
        (Err(FileError::Space), r#"{"code":"space"}"#),
    ] {
        let mut rig = up_with_folders();
        let folder = folder_in(&mut rig, "photos");
        let done = finish(&mut rig, &folder.handle, false);
        let (_, acted) = rig.take();
        assert!(
            matches!(acted.as_slice(), [Action::FinishFolder { .. }]),
            "{acted:?}"
        );
        rig.host.abandon_save(&folder.handle);
        let (said, acted) = rig.take();
        assert_eq!(
            acted,
            [Action::AbortFolder {
                folder: folder.handle.clone()
            }]
        );
        assert!(
            said.is_empty(),
            "nothing is said before the terminal says: {said:?}"
        );
        rig.host.folder_finished(done, result);
        let (said, acted) = rig.take();
        assert!(acted.is_empty(), "{acted:?}");
        assert_eq!(said.len(), 1, "{said:?}");
        assert_eq!((said[0].re(), said[0].payload.as_str()), (Some(done), told));
        // Said once.
        rig.host.folder_finished(done, Ok(()));
        let (said, acted) = rig.take();
        assert!(said.is_empty() && acted.is_empty(), "{said:?} {acted:?}");
    }
}

/// What the session holds of a folder's places is what is open or has something out, however many
/// files the program made, gave up or failed: a place that is over is forgotten once nothing of it
/// is out, and what the program sends for it is answered `handle`.
#[test]
fn a_folder_of_many_files_given_up_or_failed_leaves_nothing_held_for_each() {
    let mut rig = up_with_folders();
    let folder = folder_in(&mut rig, "photos");
    let before = rig.host.held();
    for i in 0..300 {
        // Given up by the program before anything was written.
        let a = file_in(&mut rig, &folder.handle, &format!("a{i}"));
        let cancel = finish(&mut rig, &a, true);
        assert_eq!(
            finished_with(&mut rig, cancel),
            json!({"code": "cancelled"})
        );
        // Given up with a write out: held until the terminal has answered it, and not after.
        let b = file_in(&mut rig, &folder.handle, &format!("b{i}"));
        let write = write_piece(&mut rig, &b, 0, false);
        rig.take();
        let cancel = finish(&mut rig, &b, true);
        let (told, acted) = rig.take();
        assert_eq!(
            acted,
            [Action::AbortWrite { handle: b.clone() }],
            "what was written is thrown away"
        );
        assert_eq!(
            (told.len(), told[0].re(), told[0].payload.as_str()),
            (1, Some(cancel), r#"{"code":"cancelled"}"#)
        );
        rig.host.file_written(write, Ok(()));
        rig.take();
        // Failed by the terminal: the program is told once.
        let c = file_in(&mut rig, &folder.handle, &format!("c{i}"));
        let write = write_piece(&mut rig, &c, 0, false);
        rig.take();
        rig.host.file_written(write, Err(FileError::Io));
        rig.take();
        // Ended.
        let d = file_in(&mut rig, &folder.handle, &format!("d{i}"));
        let write = write_piece(&mut rig, &d, 0, true);
        rig.take();
        rig.host.file_written(write, Ok(()));
        rig.take();
        // What the program sends for any of them is refused.
        for handle in [&a, &b, &c, &d] {
            let write = write_piece(&mut rig, handle, 2, true);
            assert_eq!(
                refused_with(&mut rig, write),
                r#"{"code":"handle"}"#,
                "{handle}"
            );
        }
    }
    assert_eq!(
        rig.host.held(),
        before,
        "the places are forgotten as they are over"
    );
}

#[test]
fn makes_the_terminal_has_not_answered_are_held_to_a_number_and_the_one_over_it_is_busy() {
    let mut rig = up_with_folders();
    let folder = folder_in(&mut rig, "photos");
    let most = pencere_host::session::MAX_PENDING_MAKES;
    let ids: Vec<u32> = (0..most)
        .map(|i| make(&mut rig, &folder.handle, &format!("d{i}"), "folder", None))
        .collect();
    let (told, acted) = rig.take();
    assert!(told.is_empty() && acted.len() == most, "{told:?}");
    assert_eq!(rig.host.held().makes, most);
    let over = make(&mut rig, &folder.handle, "over", "folder", None);
    assert_eq!(made_with(&mut rig, over), json!({"code": "busy"}));
    assert_eq!(rig.host.held().makes, most);
    // One that is answered makes room.
    rig.host.entry_made(ids[0], Ok(None));
    rig.take();
    made_ok(&mut rig, &folder.handle, "room", "folder", None);
}

/// A link that landed under another name than the program's (`l 2`) is the link nothing may be made
/// beneath: the session holds the name it landed under, so it refuses by names too.
#[test]
fn a_link_is_held_under_the_name_it_landed_under() {
    let mut rig = up_with_folders();
    let folder = folder_in(&mut rig, "photos");
    let id = make(&mut rig, &folder.handle, "l", "link", Some("t"));
    let (_, acted) = rig.take();
    assert!(
        matches!(acted.as_slice(), [Action::MakeEntry { .. }]),
        "{acted:?}"
    );
    rig.host.entry_made(id, Ok(Some("l 2".to_owned())));
    assert_eq!(made_with(&mut rig, id), json!({}));
    for path in ["l 2/x", "l 2/a/b"] {
        let id = make(&mut rig, &folder.handle, path, "file", None);
        assert_eq!(made_with(&mut rig, id), json!({"code": "link"}), "{path}");
    }
    // A link made in a folder on the way lands by the last part.
    made_ok(&mut rig, &folder.handle, "d", "folder", None);
    let id = make(&mut rig, &folder.handle, "d/m", "link", Some("t"));
    rig.take();
    rig.host.entry_made(id, Ok(Some("m 2".to_owned())));
    made_with(&mut rig, id);
    let id = make(&mut rig, &folder.handle, "d/m 2/x", "file", None);
    assert_eq!(made_with(&mut rig, id), json!({"code": "link"}));
    // What the program said is a name nobody holds as a link: the terminal's own check stands.
    let id = make(&mut rig, &folder.handle, "l/x", "file", None);
    let (told, acted) = rig.take();
    assert!(told.is_empty() && acted.len() == 1, "{told:?} {acted:?}");
    rig.host.entry_made(id, Ok(None));
}

#[test]
fn a_file_of_a_folder_the_program_gives_up_is_missing_and_the_rest_of_the_folder_lands() {
    let mut rig = up_with_folders();
    let folder = folder_in(&mut rig, "photos");
    let bad = file_in(&mut rig, &folder.handle, "bad");
    let good = file_in(&mut rig, &folder.handle, "good");
    let write = write_piece(&mut rig, &bad, 0, false);
    rig.take();
    rig.host.file_written(write, Ok(()));
    rig.take();
    let cancel = finish(&mut rig, &bad, true);
    let (told, acted) = rig.take();
    assert_eq!(
        acted,
        [Action::AbortWrite {
            handle: bad.clone()
        }]
    );
    assert_eq!(told[0].payload, r#"{"code":"cancelled"}"#);
    // The place is over: a second cancel and a write are `handle`.
    let again = finish(&mut rig, &bad, true);
    assert_eq!(finished_with(&mut rig, again), json!({"code": "handle"}));
    let write = write_piece(&mut rig, &bad, 2, true);
    assert_eq!(refused_with(&mut rig, write), r#"{"code":"handle"}"#);
    let _ = cancel;
    // A file's place is not finished without `cancel`: that is the folder's.
    let not = finish(&mut rig, &good, false);
    assert_eq!(finished_with(&mut rig, not), json!({"code": "handle"}));
    let write = write_piece(&mut rig, &good, 0, true);
    rig.take();
    rig.host.file_written(write, Ok(()));
    rig.take();
    let done = finish(&mut rig, &folder.handle, false);
    let (_, acted) = rig.take();
    assert_eq!(
        acted,
        [Action::FinishFolder {
            finish: done,
            folder: folder.handle.clone(),
            left: vec![],
        }]
    );
    rig.host.folder_finished(done, Ok(()));
    assert_eq!(finished_with(&mut rig, done), json!({}));
}

#[test]
fn a_finish_waits_for_the_writes_that_are_out_and_gives_up_the_files_that_were_not_ended() {
    let mut rig = up_with_folders();
    let folder = folder_in(&mut rig, "photos");
    let whole = file_in(&mut rig, &folder.handle, "whole");
    let torn = file_in(&mut rig, &folder.handle, "torn");
    let write = write_piece(&mut rig, &whole, 0, true);
    rig.take();
    let part = write_piece(&mut rig, &torn, 0, false);
    rig.take();
    rig.host.file_written(part, Ok(()));
    rig.take();
    let done = finish(&mut rig, &folder.handle, false);
    // The torn file is given up; the folder waits for the write of the whole one that is out.
    let (told, acted) = rig.take();
    assert!(told.is_empty(), "{told:?}");
    assert_eq!(acted, [Action::AbortWrite { handle: torn }]);
    rig.host.file_written(write, Ok(()));
    let (told, acted) = rig.take();
    assert_eq!(told.len(), 1);
    assert_eq!(told[0].kind, "wrote");
    assert_eq!(
        acted,
        [Action::FinishFolder {
            finish: done,
            folder: folder.handle.clone(),
            left: vec![],
        }]
    );
    rig.host.folder_finished(done, Ok(()));
    assert_eq!(finished_with(&mut rig, done), json!({}));
}

#[test]
fn a_finish_is_busy_while_a_make_is_out() {
    let mut rig = up_with_folders();
    let folder = folder_in(&mut rig, "photos");
    let id = make(&mut rig, &folder.handle, "a", "folder", None);
    rig.take();
    let done = finish(&mut rig, &folder.handle, false);
    assert_eq!(finished_with(&mut rig, done), json!({"code": "busy"}));
    rig.host.entry_made(id, Ok(None));
    made_with(&mut rig, id);
    let done = finish(&mut rig, &folder.handle, false);
    let (_, acted) = rig.take();
    assert!(
        matches!(acted.as_slice(), [Action::FinishFolder { .. }]),
        "{acted:?}"
    );
    rig.host.folder_finished(done, Ok(()));
    assert_eq!(finished_with(&mut rig, done), json!({}));
}

#[test]
fn a_folder_that_has_no_room_is_stopped_whole_and_the_program_is_told_what_stopped_it() {
    use pencere_host::session::{EntryError, FileError};
    // At a make.
    let mut rig = up_with_folders();
    let folder = folder_in(&mut rig, "photos");
    let file = file_in(&mut rig, &folder.handle, "a");
    let write = write_piece(&mut rig, &file, 0, false);
    rig.take();
    rig.host.file_written(write, Ok(()));
    rig.take();
    let id = make(&mut rig, &folder.handle, "b", "folder", None);
    rig.take();
    rig.host.entry_made(id, Err(EntryError::Space));
    let (told, acted) = rig.take();
    assert_eq!(told[0].payload, r#"{"code":"space"}"#);
    assert_eq!(
        acted,
        [
            Action::AbortWrite {
                handle: file.clone()
            },
            Action::AbortFolder {
                folder: folder.handle.clone()
            }
        ]
    );
    let next = make(&mut rig, &folder.handle, "c", "folder", None);
    assert_eq!(made_with(&mut rig, next), json!({"code": "handle"}));
    let done = finish(&mut rig, &folder.handle, false);
    assert_eq!(finished_with(&mut rig, done), json!({"code": "space"}));

    // At the write of a file.
    let mut rig = up_with_folders();
    let folder = folder_in(&mut rig, "photos");
    let file = file_in(&mut rig, &folder.handle, "a");
    let write = write_piece(&mut rig, &file, 0, false);
    rig.take();
    rig.host.file_written(write, Err(FileError::Space));
    let (told, acted) = rig.take();
    assert_eq!(told[0].payload, r#"{"code":"space"}"#);
    assert!(
        acted.contains(&Action::AbortFolder {
            folder: folder.handle.clone()
        }),
        "{acted:?}"
    );
    let done = finish(&mut rig, &folder.handle, false);
    assert_eq!(finished_with(&mut rig, done), json!({"code": "space"}));

    // At the finish itself, and again at a second one.
    let mut rig = up_with_folders();
    let folder = folder_in(&mut rig, "photos");
    let done = finish(&mut rig, &folder.handle, false);
    rig.take();
    rig.host.folder_finished(done, Err(FileError::Io));
    assert_eq!(finished_with(&mut rig, done), json!({"code": "io"}));
    let again = finish(&mut rig, &folder.handle, false);
    assert_eq!(finished_with(&mut rig, again), json!({"code": "io"}));
}

#[test]
fn a_view_that_ends_throws_away_the_folder_whether_its_files_were_ended_or_not() {
    for how in ["written", "unwritten", "finishing", "none"] {
        let mut rig = up_with_folders();
        let folder = folder_in(&mut rig, "photos");
        let other = folder_in(&mut rig, "videos");
        let mut finished = None;
        match how {
            "written" | "unwritten" => {
                let file = file_in(&mut rig, &folder.handle, "a");
                if how == "written" {
                    let write = write_piece(&mut rig, &file, 0, false);
                    rig.take();
                    rig.host.file_written(write, Ok(()));
                    rig.take();
                }
            }
            "finishing" => finished = Some(finish(&mut rig, &folder.handle, false)),
            _ => {}
        }
        rig.take();
        // A folder that has its name is not thrown away.
        let done = finish(&mut rig, &other.handle, false);
        rig.take();
        rig.host.folder_finished(done, Ok(()));
        rig.take();
        rig.host.close_view();
        let (_, acted) = rig.take();
        let folders: Vec<&String> = acted
            .iter()
            .filter_map(|a| match a {
                Action::AbortFolder { folder } => Some(folder),
                _ => None,
            })
            .collect();
        assert_eq!(folders, [&folder.handle], "{how}: {acted:?}");
        assert_eq!(
            acted
                .iter()
                .filter(|a| matches!(a, Action::AbortWrite { .. }))
                .count(),
            usize::from(how == "written"),
            "{how}: {acted:?}"
        );
        // A result the terminal gives after the end goes nowhere.
        if let Some(finish) = finished {
            rig.host.folder_finished(finish, Ok(()));
        }
        let (told, acted) = rig.take();
        assert!(
            told.is_empty() && acted.is_empty(),
            "{how}: {told:?} {acted:?}"
        );
    }
}

#[test]
fn the_places_of_a_folder_belong_to_the_view_that_carried_it() {
    let mut rig = up_with_folders();
    let folder = folder_in(&mut rig, "photos");
    let file = file_in(&mut rig, &folder.handle, "a");
    rig.host.restart();
    let (wrote, _) = rig.take();
    let welcome: Value = serde_json::from_str(&wrote[0].payload).unwrap();
    open(
        &mut rig,
        SCRIPT.len() as u64,
        &json!({"version": "0.1", "token": welcome["token"]}),
    );
    rig.take();
    // The first view's folder and its files are not the second's to write to.
    let id = make(&mut rig, &folder.handle, "b", "folder", None);
    assert_eq!(made_with(&mut rig, id), json!({"code": "handle"}));
    let write = write_piece(&mut rig, &file, 0, true);
    assert_eq!(refused_with(&mut rig, write), r#"{"code":"handle"}"#);
    let done = finish(&mut rig, &folder.handle, false);
    assert_eq!(finished_with(&mut rig, done), json!({"code": "handle"}));
}

#[test]
fn a_file_of_a_folder_goes_through_the_hosts_folder_like_any_place() {
    let mut rig = up_with_folders();
    rig.host.offer_stage(Some(
        pencere_host::session::StageDir::new(
            "/home/p/.pencere/stage/1",
            "3f9c2a7be1d84056a9c4e7b1d2f80a65",
        )
        .expect("a folder"),
    ));
    rig.take();
    let folder = folder_in(&mut rig, "photos");
    let file = file_in(&mut rig, &folder.handle, "a");
    let fetch = rig.json("fetch", &json!({"handle": file, "size": 5, "offset": 0}));
    let (_, acted) = rig.take();
    assert!(
        matches!(acted.as_slice(), [Action::FetchFile { fetch: f, .. }] if *f == fetch),
        "{acted:?}"
    );
    // What is fetched is the file's, and the place is over at the end of its fetch.
    rig.host.fetched(fetch, Ok(5));
    let (told, _) = rig.take();
    assert_eq!(told[0].kind, "fetched");
    let done = finish(&mut rig, &folder.handle, false);
    let (told, acted) = rig.take();
    assert!(told.is_empty(), "{told:?}");
    assert_eq!(
        acted,
        [Action::FinishFolder {
            finish: done,
            folder: folder.handle.clone(),
            left: vec![],
        }]
    );
    rig.host.folder_finished(done, Ok(()));
    assert_eq!(finished_with(&mut rig, done), json!({}));

    // A fetch still out at the finish is a file that was not ended: it is given up, and the
    // program is told its fetch did not complete.
    let folder = folder_in(&mut rig, "videos");
    let file = file_in(&mut rig, &folder.handle, "a");
    let fetch = rig.json("fetch", &json!({"handle": file, "size": 5, "offset": 0}));
    rig.take();
    let done = finish(&mut rig, &folder.handle, false);
    let (told, acted) = rig.take();
    assert_eq!(told.len(), 1, "{told:?}");
    assert_eq!(
        (told[0].kind.as_str(), told[0].re()),
        ("fetched", Some(fetch))
    );
    assert!(told[0].payload.contains("cancelled"), "{told:?}");
    assert!(
        acted.contains(&Action::FinishFolder {
            finish: done,
            folder: folder.handle.clone(),
            left: vec![],
        }),
        "{acted:?}"
    );
    // What the terminal says of the fetch afterwards changes nothing.
    rig.host.fetched(fetch, Ok(5));
    let (told, _) = rig.take();
    assert!(told.is_empty(), "{told:?}");
}

// ---- two views of one terminal (specifications §4.11 and §8.13) -------------------------------

const OTHERS_TOKEN: &str = "0123456789abcdef0123456789abcdef";

#[test]
fn a_welcome_gives_a_token_for_here_and_the_program_says_which_it_found() {
    let mut rig = rig(&[ViewKind::Lua]);
    // A host that does not offer it names nothing, and what a program says of it is ignored.
    let welcome = hello_with(&mut rig, &["lua"]);
    assert!(welcome["here"].is_null(), "{welcome}");
    assert_eq!(rig.host.here_token(), None);
    rig.json("here", &json!({"seen": [], "stage": true}));
    assert!(rig.host.here_said().is_none());

    rig.host.offer_here(true);
    let welcome = hello_with(&mut rig, &["lua"]);
    assert!(
        welcome["features"]
            .as_array()
            .unwrap()
            .contains(&json!("here")),
        "{welcome}"
    );
    let token = welcome["here"]["token"].as_str().unwrap().to_owned();
    assert!(
        token.len() == 32 && token.bytes().all(|b| b.is_ascii_hexdigit()),
        "{token}"
    );
    assert_ne!(Some(token.as_str()), welcome["token"].as_str());
    assert_eq!(rig.host.here_token(), Some(token.as_str()));
    assert!(rig.host.here_said().is_none(), "nothing said yet");

    // What the program says is kept, and nothing is written for it; a `here` that is not one is
    // ignored and the one before it stands.
    rig.json("here", &json!({"seen": [OTHERS_TOKEN], "stage": true}));
    let (wrote, _) = rig.take();
    assert!(wrote.is_empty(), "{wrote:?}");
    let said = rig.host.here_said().unwrap().clone();
    assert_eq!(said.seen, vec![OTHERS_TOKEN.to_owned()]);
    assert!(said.stage);
    rig.json("here", &json!({"seen": ["0123"]}));
    rig.json("here", &json!({"seen": [OTHERS_TOKEN], "stage": "yes"}));
    assert_eq!(rig.host.here_said(), Some(&said));

    // A token is of one `welcome`: the next has another and nothing of what was said.
    let again = hello_with(&mut rig, &["lua"]);
    let next = again["here"]["token"].as_str().unwrap();
    assert_ne!(next, token);
    assert_eq!(rig.host.here_token(), Some(next));
    assert!(rig.host.here_said().is_none());

    // And a host that stops offering it has none.
    rig.host.offer_here(false);
    assert_eq!(rig.host.here_token(), None);
}

#[test]
fn a_lend_gives_the_path_of_a_handle_the_host_asked_for_once_and_of_no_other() {
    let mut rig = rig(&[ViewKind::Lua]);
    let lend = |handle: &str, path: &str| json!({"handle": handle, "path": path, "mark": "1:2:f"});
    let told = |rig: &mut Rig| -> (String, Option<String>, Vec<Action>) {
        let (wrote, acted) = rig.take();
        let [lent] = wrote.as_slice() else {
            panic!("expected a lent, got {wrote:?}");
        };
        assert_eq!(lent.kind, "lent");
        let body: Value = serde_json::from_str(&lent.payload).unwrap();
        (
            lent.re().map_or_else(String::new, |re| re.to_string()),
            body["code"].as_str().map(str::to_owned),
            acted,
        )
    };
    // Not offered: nobody asks, and a `lend` is ignored.
    up(&mut rig, &json!({}));
    let view = rig.host.view_id().expect("a view that has files");
    assert_eq!(rig.host.grant_lend(view), None);
    rig.json("lend", &lend(OTHERS_TOKEN, "/tmp/a"));
    assert!(rig.take().0.is_empty());

    rig.host.offer_lend(true);
    let handle = rig.host.grant_lend(view).expect("a handle to lend");
    // What the words say is checked first, and the handle waits for a right one.
    let asked = rig.json("lend", &lend(&handle, "a/relative"));
    let (re, code, acted) = told(&mut rig);
    assert_eq!((re, code), (asked.to_string(), Some("invalid".into())));
    assert!(acted.is_empty());
    let asked = rig.json("lend", &lend(OTHERS_TOKEN, "/tmp/a"));
    let (re, code, _) = told(&mut rig);
    assert_eq!((re, code), (asked.to_string(), Some("handle".into())));
    // A handle of a file the person gave is not one to lend.
    let given = rig
        .host
        .grant_file(&FileGrant { size: 1 })
        .expect("a handle");
    rig.json("lend", &lend(&given, "/tmp/a"));
    let (_, code, acted) = told(&mut rig);
    assert_eq!(code.as_deref(), Some("handle"));
    assert!(acted.is_empty());

    let asked = rig.json("lend", &lend(&handle, "/home/a/b.txt"));
    let (re, code, acted) = told(&mut rig);
    assert_eq!((re, code), (asked.to_string(), None));
    assert_eq!(
        acted,
        vec![Action::Lent {
            handle: handle.clone(),
            path: "/home/a/b.txt".into(),
            mark: "1:2:f".into(),
        }]
    );
    // Once: the handle is used up.
    rig.json("lend", &lend(&handle, "/home/a/c.txt"));
    let (_, code, acted) = told(&mut rig);
    assert_eq!(code.as_deref(), Some("handle"));
    assert!(acted.is_empty());

    // A handle the host stopped waiting for is nothing.
    let waited = rig.host.grant_lend(view).expect("a handle to lend");
    rig.host.forget_lend(&waited);
    rig.json("lend", &lend(&waited, "/home/a/b.txt"));
    assert_eq!(told(&mut rig).1.as_deref(), Some("handle"));
    // A view that is not the one that was dragged from gets none.
    let mut other = self::rig(&[ViewKind::Lua]);
    other.host.offer_lend(true);
    up(&mut other, &json!({}));
    assert_eq!(other.host.grant_lend(view), None);
}

#[test]
fn a_file_carried_from_another_view_is_read_and_staged_as_a_carried_one() {
    let mut rig = rig(&[ViewKind::Lua]);
    up(&mut rig, &json!({}));
    let carried = rig
        .host
        .grant_carried(&FileGrant { size: 3 })
        .expect("a handle");
    let given = rig
        .host
        .grant_file(&FileGrant { size: 3 })
        .expect("a handle");
    for (handle, expected) in [(&carried, true), (&given, false)] {
        rig.json("read", &json!({"handle": handle, "offset": 0, "length": 3}));
        let (_, acted) = rig.take();
        let [Action::ReadFile { carried, .. }] = acted.as_slice() else {
            panic!("expected one read, got {acted:?}");
        };
        assert_eq!(*carried, expected);
    }
}

// ---- a folder the person gave, read by the program (§8.14) ------------------------------------

/// A view that has files, on a host that makes handles of the folders the person gives.
fn up_reading() -> Rig {
    let mut rig = up_with_files();
    rig.host.offer_folder_read(true);
    rig
}

fn folder_given(rig: &mut Rig) -> String {
    rig.host.grant_folder().expect("a handle for a folder")
}

fn entry(path: &str, kind: &str, size: Option<u64>, target: Option<&str>) -> message::Listed {
    message::Listed {
        path: path.to_owned(),
        kind: kind.to_owned(),
        size,
        target: target.map(str::to_owned),
    }
}

/// The one message the host wrote, of `kind`, as `re` answered, its payload read as JSON.
fn answered(rig: &mut Rig, kind: &str, re: u32) -> Value {
    let (told, acted) = rig.take();
    assert!(acted.is_empty(), "{acted:?}");
    assert_eq!(told.len(), 1, "{told:?}");
    assert_eq!(told[0].kind, kind);
    assert_eq!(told[0].re(), Some(re));
    serde_json::from_str(&told[0].payload).unwrap()
}

#[test]
fn a_host_that_reads_folders_says_so_in_a_welcome_that_holds_every_feature() {
    let mut rig = Rig::with(kit_config(&[(ViewKind::Lua, &["0.1"])]));
    rig.host.offer_folder_read(true);
    let welcome = rig.hello_with(&json!([{"kind": "lua", "versions": ["0.1"]}]));
    assert_eq!(welcome["features"], json!(["dismiss", "folder-read"]));

    // Seven features are listed: none is dropped for want of room.
    let mut rig = Rig::with(kit_config(&[(ViewKind::Lua, &["0.1"])]));
    rig.host.offer_stage(Some(
        pencere_host::session::StageDir::new(
            "/home/p/.pencere/stage/1",
            "3f9c2a7be1d84056a9c4e7b1d2f80a65",
        )
        .expect("a folder"),
    ));
    rig.host.offer_probe(true);
    rig.host.offer_folder_write(true);
    rig.host.offer_folder_read(true);
    rig.host.offer_here(true);
    rig.host.offer_lend(true);
    let welcome = rig.hello_with(&json!([{"kind": "lua", "versions": ["0.1"]}]));
    assert_eq!(
        welcome["features"],
        json!([
            "dismiss",
            "stage",
            "probe",
            "folder-write",
            "folder-read",
            "here",
            "lend"
        ])
    );
}

#[test]
fn a_host_that_does_not_read_folders_makes_no_handle_and_answers_none() {
    let mut rig = up_with_files();
    assert_eq!(rig.host.grant_folder(), None);
    let before = rig.host.diagnostics().ignored;
    rig.json("list", &json!({"handle": "0".repeat(32)}));
    rig.json("open-file", &json!({"handle": "0".repeat(32), "path": "a"}));
    rig.json("forget", &json!({"handle": "0".repeat(32)}));
    let (told, acted) = rig.take();
    assert!(told.is_empty() && acted.is_empty(), "{told:?} {acted:?}");
    assert_eq!(rig.host.diagnostics().ignored, before + 3);
}

#[test]
fn a_folder_is_listed_a_page_at_a_time_and_the_end_is_said_again_when_asked_again() {
    let mut rig = up_reading();
    let folder = folder_given(&mut rig);
    let first = rig.json("list", &json!({"handle": folder}));
    let (told, acted) = rig.take();
    assert!(told.is_empty(), "{told:?}");
    let [
        Action::ListFolder {
            list,
            folder: asked,
            budget,
        },
    ] = acted.as_slice()
    else {
        panic!("{acted:?}");
    };
    assert_eq!((*list, asked, *budget), (first, &folder, 512 * 1024));
    // A second list while one is out is told it waits.
    let second = rig.json("list", &json!({"handle": folder}));
    assert_eq!(
        answered(&mut rig, "listed", second),
        json!({"code": "busy"})
    );
    rig.host.folder_listed(
        first,
        Ok(FolderPage {
            entries: vec![
                entry("src", "folder", None, None),
                entry("src/.git", "folder", None, None),
                entry("src/main.rs", "file", Some(12), None),
                entry("latest", "link", None, Some("../elsewhere/1")),
            ],
            end: false,
            left: vec![],
        }),
    );
    assert_eq!(
        answered(&mut rig, "listed", first),
        json!({"entries": [
            {"path": "src", "kind": "folder"},
            {"path": "src/.git", "kind": "folder"},
            {"path": "src/main.rs", "kind": "file", "size": 12},
            {"path": "latest", "kind": "link", "target": "../elsewhere/1"},
        ]})
    );
    // The last page says the end and what the folder had that did not come.
    let next = rig.json("list", &json!({"handle": folder}));
    let (_, acted) = rig.take();
    assert!(matches!(acted.as_slice(), [Action::ListFolder { list, .. }] if *list == next));
    rig.host.folder_listed(
        next,
        Ok(FolderPage {
            entries: vec![entry("zz", "file", None, None)],
            end: true,
            left: vec![
                message::Left {
                    path: "secret".into(),
                    reason: "unreadable".into(),
                },
                message::Left {
                    path: "../out".into(),
                    reason: "name".into(),
                },
            ],
        }),
    );
    assert_eq!(
        answered(&mut rig, "listed", next),
        json!({
            "entries": [{"path": "zz", "kind": "file"}],
            "end": true,
            "left": [{"path": "secret", "reason": "unreadable"}],
        })
    );
    // Asked again after the end, it is the end again, and the host is not asked.
    let again = rig.json("list", &json!({"handle": folder}));
    assert_eq!(
        answered(&mut rig, "listed", again),
        json!({"entries": [], "end": true})
    );
}

#[test]
fn what_a_host_lists_that_is_no_entry_is_dropped_and_a_page_too_long_is_refused() {
    let mut rig = up_reading();
    let folder = folder_given(&mut rig);
    let id = rig.json("list", &json!({"handle": folder}));
    rig.take();
    rig.host.folder_listed(
        id,
        Ok(FolderPage {
            entries: vec![
                entry("../up", "file", Some(1), None),
                entry("a//b", "file", Some(1), None),
                entry("/abs", "file", Some(1), None),
                entry("link", "link", None, None),
                entry("odd", "socket", None, None),
                entry("ok", "folder", Some(9), Some("x")),
            ],
            end: false,
            left: vec![],
        }),
    );
    // Only the folder is one, and neither the size nor the target it came with is its own.
    assert_eq!(
        answered(&mut rig, "listed", id),
        json!({"entries": [{"path": "ok", "kind": "folder"}]})
    );
    let id = rig.json("list", &json!({"handle": folder}));
    rig.take();
    let long = "a".repeat(255);
    let entries = (0..2300)
        .map(|n| entry(&format!("{long}/{n}"), "file", Some(1), None))
        .collect();
    rig.host.folder_listed(
        id,
        Ok(FolderPage {
            entries,
            end: false,
            left: vec![],
        }),
    );
    assert_eq!(answered(&mut rig, "listed", id), json!({"code": "io"}));
    // And what the host says went wrong is said as the code.
    let id = rig.json("list", &json!({"handle": folder}));
    rig.take();
    rig.host.folder_listed(id, Err(ReadError::Gone));
    assert_eq!(answered(&mut rig, "listed", id), json!({"code": "gone"}));
}

#[test]
fn what_a_page_leaves_out_by_the_rule_is_said_with_the_last_and_a_page_with_no_entry_is_refused() {
    let mut rig = up_reading();
    let folder = folder_given(&mut rig);
    let id = rig.json("list", &json!({"handle": folder}));
    rig.take();
    rig.host.folder_listed(
        id,
        Ok(FolderPage {
            entries: vec![
                entry("../up", "file", Some(1), None),
                entry("link", "link", None, None),
                entry("odd", "socket", None, None),
                entry("ok", "file", Some(2), None),
            ],
            end: false,
            left: vec![],
        }),
    );
    // Nothing is said of what was left out before the last page.
    assert_eq!(
        answered(&mut rig, "listed", id),
        json!({"entries": [{"path": "ok", "kind": "file", "size": 2}]})
    );
    // A page that has no entry of the rule's and is not the last is not a page.
    let id = rig.json("list", &json!({"handle": folder}));
    rig.take();
    rig.host.folder_listed(
        id,
        Ok(FolderPage {
            entries: vec![entry("../up", "file", Some(1), None)],
            end: false,
            left: vec![],
        }),
    );
    assert_eq!(answered(&mut rig, "listed", id), json!({"code": "io"}));
    // The last page says it all: what the host said and what the pages left out, each by its path.
    let id = rig.json("list", &json!({"handle": folder}));
    rig.take();
    rig.host.folder_listed(
        id,
        Ok(FolderPage {
            entries: vec![entry("last", "file", Some(3), None)],
            end: true,
            left: vec![message::Left {
                path: "secret".into(),
                reason: "unreadable".into(),
            }],
        }),
    );
    assert_eq!(
        answered(&mut rig, "listed", id),
        json!({
            "entries": [{"path": "last", "kind": "file", "size": 3}],
            "end": true,
            "left": [
                {"path": "secret", "reason": "unreadable"},
                {"path": "link", "reason": "name"},
                {"path": "odd", "reason": "special"},
            ],
        })
    );
}

#[test]
fn only_a_folder_the_person_gave_is_listed() {
    let mut rig = up_reading();
    let file = rig
        .host
        .grant_file(&FileGrant { size: 3 })
        .expect("a handle");
    for handle in [file, "0".repeat(32), "nope".to_owned()] {
        let id = rig.json("list", &json!({"handle": handle}));
        assert_eq!(answered(&mut rig, "listed", id), json!({"code": "handle"}));
    }
}

#[test]
fn a_file_of_a_folder_is_opened_by_a_path_the_rule_holds_and_read_by_its_handle() {
    let mut rig = up_reading();
    let folder = folder_given(&mut rig);
    for path in [
        "../a",
        "/abs",
        "a//b",
        "a/",
        "a\\b",
        "a/./b",
        "",
        &"a/".repeat(600),
    ] {
        let id = rig.json("open-file", &json!({"handle": folder, "path": path}));
        assert_eq!(
            answered(&mut rig, "opened-file", id),
            json!({"code": "path"}),
            "{path:?}"
        );
    }
    let id = rig.json("open-file", &json!({"handle": "0".repeat(32), "path": "a"}));
    assert_eq!(
        answered(&mut rig, "opened-file", id),
        json!({"code": "handle"})
    );
    // A leading dot is a name like another.
    let id = rig.json("open-file", &json!({"handle": folder, "path": "src/.env"}));
    let (told, acted) = rig.take();
    assert!(told.is_empty(), "{told:?}");
    let [
        Action::OpenInFolder {
            open,
            folder: asked,
            parts,
            file,
        },
    ] = acted.as_slice()
    else {
        panic!("{acted:?}");
    };
    assert_eq!(
        (*open, asked, parts.as_slice()),
        (id, &folder, &["src".to_owned(), ".env".to_owned()][..])
    );
    let file = file.clone();
    rig.host.folder_opened(id, Ok(Some(5)));
    assert_eq!(
        answered(&mut rig, "opened-file", id),
        json!({"handle": file, "size": 5})
    );
    // It is read by the handle like a file the person gave, and not past its end.
    rig.json("read", &json!({"handle": file, "offset": 2, "length": 3}));
    let (_, acted) = rig.take();
    assert!(
        matches!(acted.as_slice(), [Action::ReadFile { handle, carried: false, .. }] if *handle == file)
    );
    let past = rig.json("read", &json!({"handle": file, "offset": 6, "length": 1}));
    let (told, _) = rig.take();
    assert_eq!((told[0].kind.as_str(), told[0].re()), ("data", Some(past)));
    assert_eq!(told[0].error_code(), Some("range"));
    // A file whose length is not known is read as far as the host has bytes.
    let id = rig.json("open-file", &json!({"handle": folder, "path": "growing"}));
    rig.take();
    rig.host.folder_opened(id, Ok(None));
    let opened = answered(&mut rig, "opened-file", id);
    assert!(opened.get("size").is_none(), "{opened}");
    let growing = opened["handle"].as_str().unwrap().to_owned();
    rig.json(
        "read",
        &json!({"handle": growing, "offset": 5000, "length": 1}),
    );
    let (_, acted) = rig.take();
    assert!(
        matches!(acted.as_slice(), [Action::ReadFile { .. }]),
        "{acted:?}"
    );
    // The host's refusals are the codes it says, and nothing is left of the file.
    let id = rig.json("open-file", &json!({"handle": folder, "path": "link"}));
    rig.take();
    rig.host.folder_opened(id, Err(ReadError::Link));
    assert_eq!(
        answered(&mut rig, "opened-file", id),
        json!({"code": "link"})
    );
}

#[test]
fn no_more_than_sixteen_files_of_a_folder_are_open_and_one_that_is_let_go_makes_room() {
    let mut rig = up_reading();
    let folder = folder_given(&mut rig);
    let mut files = Vec::new();
    for n in 0..16 {
        let id = rig.json(
            "open-file",
            &json!({"handle": folder, "path": format!("f{n}")}),
        );
        rig.take();
        rig.host.folder_opened(id, Ok(Some(1)));
        files.push(
            answered(&mut rig, "opened-file", id)["handle"]
                .as_str()
                .unwrap()
                .to_owned(),
        );
    }
    let id = rig.json("open-file", &json!({"handle": folder, "path": "one-more"}));
    assert_eq!(
        answered(&mut rig, "opened-file", id),
        json!({"code": "busy"})
    );
    rig.json("forget", &json!({"handle": files[3]}));
    let (told, acted) = rig.take();
    assert!(told.is_empty());
    assert!(
        matches!(acted.as_slice(), [Action::LetGo { handles }] if *handles == [files[3].clone()])
    );
    let id = rig.json("open-file", &json!({"handle": folder, "path": "one-more"}));
    let (_, acted) = rig.take();
    assert!(
        matches!(acted.as_slice(), [Action::OpenInFolder { .. }]),
        "{acted:?}"
    );
    // What is let go of is read no more.
    let read = rig.json(
        "read",
        &json!({"handle": files[3], "offset": 0, "length": 1}),
    );
    let (told, acted) = rig.take();
    assert!(acted.is_empty());
    assert_eq!((told[0].kind.as_str(), told[0].re()), ("data", Some(read)));
    assert_eq!(told[0].error_code(), Some("handle"));
    let _ = id;
}

#[test]
fn a_folder_that_is_let_go_of_takes_its_files_with_it_and_answers_what_waits() {
    let mut rig = up_reading();
    let folder = folder_given(&mut rig);
    let id = rig.json("open-file", &json!({"handle": folder, "path": "a"}));
    rig.take();
    rig.host.folder_opened(id, Ok(Some(1)));
    let file = answered(&mut rig, "opened-file", id)["handle"]
        .as_str()
        .unwrap()
        .to_owned();
    let waiting = rig.json("list", &json!({"handle": folder}));
    let opening = rig.json("open-file", &json!({"handle": folder, "path": "b"}));
    let (_, acted) = rig.take();
    let unopened = acted
        .iter()
        .find_map(|action| match action {
            Action::OpenInFolder { file, .. } => Some(file.clone()),
            _ => None,
        })
        .expect("an open the host was asked for");
    rig.json("forget", &json!({"handle": folder}));
    let (told, acted) = rig.take();
    let kinds: Vec<_> = told.iter().map(|m| (m.kind.as_str(), m.re())).collect();
    assert!(kinds.contains(&("listed", Some(waiting))), "{kinds:?}");
    assert!(kinds.contains(&("opened-file", Some(opening))), "{kinds:?}");
    let [Action::LetGo { handles }] = acted.as_slice() else {
        panic!("{acted:?}");
    };
    let mut handles = handles.clone();
    handles.sort();
    // The file the host was asked to open and has not answered for is let go of with the rest: the
    // answer that would have named it is nothing.
    let mut expected = vec![folder.clone(), file.clone(), unopened];
    expected.sort();
    assert_eq!(handles, expected);
    // The host answering late is nothing, and the handles are nothing.
    rig.host.folder_opened(opening, Ok(Some(1)));
    rig.host.folder_listed(waiting, Ok(FolderPage::default()));
    assert!(rig.take().0.is_empty());
    let id = rig.json("list", &json!({"handle": folder}));
    assert_eq!(answered(&mut rig, "listed", id), json!({"code": "handle"}));
    // A handle that is not held is ignored; the person's file is let go of like another.
    let given = rig
        .host
        .grant_file(&FileGrant { size: 3 })
        .expect("a handle");
    let before = rig.host.diagnostics().ignored;
    rig.json("forget", &json!({"handle": "0".repeat(32)}));
    assert_eq!(rig.host.diagnostics().ignored, before + 1);
    rig.json("forget", &json!({"handle": given}));
    let (_, acted) = rig.take();
    assert!(matches!(acted.as_slice(), [Action::LetGo { handles }] if *handles == [given.clone()]));
}

#[test]
fn a_read_and_a_stage_that_are_out_for_a_file_let_go_of_are_answered_at_once() {
    let mut rig = up_with_files_and_a_stage();
    rig.host.offer_folder_read(true);
    let folder = folder_given(&mut rig);
    let id = rig.json("open-file", &json!({"handle": folder, "path": "a"}));
    rig.take();
    rig.host.folder_opened(id, Ok(Some(9)));
    let file = answered(&mut rig, "opened-file", id)["handle"]
        .as_str()
        .unwrap()
        .to_owned();
    let read = rig.json("read", &json!({"handle": file, "offset": 0, "length": 4}));
    let staging = rig.json("stage", &json!({"handle": file, "offset": 0}));
    let (_, acted) = rig.take();
    let transfer = acted.iter().find_map(|a| match a {
        Action::StageFile { stage, .. } => Some(*stage),
        _ => None,
    });
    assert_eq!(transfer, Some(staging), "{acted:?}");
    // The program lets go of the folder: what waits on its file does not wait for ever.
    rig.json("forget", &json!({"handle": folder}));
    let (told, acted) = rig.take();
    let data = told
        .iter()
        .find(|m| m.kind == "data" && m.re() == Some(read))
        .unwrap_or_else(|| panic!("{told:?}"));
    assert_eq!(data.error_code(), Some("handle"));
    let staged = told
        .iter()
        .find(|m| m.kind == "staged" && m.re() == Some(staging))
        .unwrap_or_else(|| panic!("{told:?}"));
    assert!(staged.payload.contains("cancelled"), "{}", staged.payload);
    assert!(
        acted
            .iter()
            .any(|a| matches!(a, Action::Unstage { transfer } if *transfer == staging)),
        "{acted:?}"
    );
    assert!(
        acted
            .iter()
            .any(|a| matches!(a, Action::LetGo { handles } if handles.contains(&file))),
        "{acted:?}"
    );
    // The terminal answering the read late is nothing.
    rig.host.file_read(read, Ok(vec![1, 2, 3, 4]));
    assert!(rig.take().0.is_empty());
}

#[test]
fn what_the_view_held_for_reading_is_let_go_when_the_view_ends() {
    let mut rig = up_reading();
    let folder = folder_given(&mut rig);
    rig.host.close_view();
    let (_, acted) = rig.take();
    assert!(
        acted
            .iter()
            .any(|a| matches!(a, Action::LetGo { handles } if *handles == [folder.clone()])),
        "{acted:?}"
    );
}

#[test]
fn what_the_program_could_not_send_is_told_to_the_host_with_the_finish() {
    let mut rig = up_with_folders();
    let folder = folder_in(&mut rig, "photos");
    let id = rig.json(
        "finish",
        &json!({"handle": folder.handle, "left": [
            {"path": "secret/key", "reason": "unreadable"},
            {"path": "../x", "reason": "name"},
            "not an entry",
            {"path": "sock", "reason": "special"},
            {"path": "ok", "reason": "two words"},
            {"path": "ok2", "reason": "\u{1b}[31m"},
        ]}),
    );
    let (_, acted) = rig.take();
    let [Action::FinishFolder { finish, left, .. }] = acted.as_slice() else {
        panic!("{acted:?}");
    };
    assert_eq!(*finish, id);
    // What is not an entry is dropped, and so is one whose path the rule of Section 8.12 refuses or
    // whose reason is not one word: the host says nothing the terminal would have to draw as it is.
    let paths: Vec<_> = left.iter().map(|l| l.path.as_str()).collect();
    assert_eq!(paths, ["secret/key", "sock"]);
}
