//! What a program says of itself to its terminal (specification §7.3): the title of what its view
//! shows and its status, written between the frames of the view and taken back on the way out.

// A test fails by panicking, and the helpers here are the test's.
#![allow(clippy::expect_used, clippy::panic, clippy::unwrap_used)]

use std::time::{Duration, Instant};

use pencere::{Options, Status, StatusState, ViewControl};
use serde_json::{Value, json};

mod common;

use common::{Pane, TOKEN, TOKEN_2, finished, one_at_a_time, serve_on, shown, wait_for, web_views};

const SAVE: &str = "\x1b[22;2t";
const GIVEN_BACK: &str = "\x1b[23;2t";
const LEFT: &str = "\x1b[?1049l";

fn title(text: &str) -> String {
    format!("\x1b]2;{text}\x1b\\")
}

fn report(payload: &str) -> String {
    format!("\x1b]7501;{payload}\x1b\\")
}

/// Reads until the program has written `wanted`.
fn until_written(pane: &mut Pane, wanted: &str) {
    wait_for(&format!("{wanted:?} is not written"), || {
        pane.read_some(Duration::from_millis(20));
        pane.text().contains(wanted)
    });
}

fn working() -> Status {
    Status::new(StatusState::Working)
}

/// Sends `signal` (⌃C's `SIGINT`, or `SIGTERM`), answers the `bye` and waits for `serve` to end.
fn leave(
    pane: &mut Pane,
    signal: libc::c_int,
    serving: std::thread::JoinHandle<Result<pencere::Outcome, pencere::Error>>,
) {
    // SAFETY: the handlers of `serve` are installed.
    unsafe { libc::raise(signal) };
    let bye = pane.expect("bye");
    pane.send("closed", Some(bye.id), &json!({ "reason": "program" }));
    finished(serving);
    while pane.read_some(Duration::from_millis(50)) {}
}

#[test]
fn what_was_said_before_the_view_is_written_after_the_open_and_once() {
    let _one = one_at_a_time();
    let mut pane = Pane::new();
    let control = ViewControl::new();
    control.title(Some("photos"));
    control.status(Some(working().percent(42).text("Copying")));
    let given = control.clone();
    let serving = serve_on(pane.terminal(), move |options| options.control(given));
    shown(&mut pane);
    let status = report("state=working:progress=42:app=test:title=Q29weWluZw==");
    until_written(&mut pane, &status);
    let text = pane.text();
    let open = text.find("_pencere;open;").expect("an open");
    let saved = text.find(SAVE).expect("the title is saved");
    let named = text.find(&title("test \u{b7} photos")).expect("the title");
    assert!(open < saved && saved < named, "{text:?}");

    // What does not change is not written again.
    control.title(Some("photos"));
    control.status(Some(working().percent(42).text("Copying")));
    control.status(Some(Status::new(StatusState::Done).id("copy")));
    until_written(&mut pane, &report("state=done:id=copy:app=test"));
    assert_eq!(pane.text().matches(&status).count(), 1);
    assert_eq!(pane.text().matches("\x1b]2;").count(), 1);
    assert_eq!(pane.text().matches(SAVE).count(), 1);

    // ⌃C: what was under way is taken back, the result stays, the title is given back, and only
    // then is the screen left.
    leave(&mut pane, libc::SIGINT, serving);
    let text = pane.text();
    // The root has a result below it: it is put to rest, so that a clear does not take that.
    let rest = text.rfind(&report("state=idle")).expect("taken back");
    let back = text.rfind(GIVEN_BACK).expect("given back");
    assert!(
        rest < back && back < text.rfind(LEFT).expect("left"),
        "{text:?}"
    );
    assert!(!text.contains("state=clear"), "{text:?}");
}

#[test]
fn a_word_goes_between_two_frames_and_never_into_one() {
    let _one = one_at_a_time();
    let mut pane = Pane::new();
    let control = ViewControl::new();
    let given = control.clone();
    let said = control.clone();
    let serving = serve_on(pane.terminal(), move |options| {
        options.control(given).call("big", move |_: Value, _| {
            let said = said.clone();
            std::thread::spawn(move || {
                for percent in 0..=200u8 {
                    said.status(Some(working().percent(percent).id("copy")));
                    std::thread::sleep(Duration::from_millis(1));
                }
            });
            Ok(json!("x".repeat(600_000)))
        })
    });
    shown(&mut pane);
    pane.send(
        "msg",
        None,
        &json!({ "call": { "id": 1, "method": "big" } }),
    );
    let mut answer = String::new();
    let until = Instant::now() + common::WITHIN * 2;
    let last = report("state=working:id=copy:progress=100:app=test");
    while !(answer.ends_with("\"}}") && pane.text().contains(&last)) {
        assert!(Instant::now() < until, "got {} bytes", answer.len());
        if let Some(frame) = pane.next_within(Duration::from_millis(50)) {
            assert_eq!(frame.kind, "msg");
            answer.push_str(&frame.payload);
        }
    }
    // The answer is whole: a word inside one of its frames would have broken that frame.
    let answer: Value = serde_json::from_str(&answer).expect("one JSON");
    assert_eq!(
        answer["response"]["result"].as_str().map(str::len),
        Some(600_000)
    );
    leave(&mut pane, libc::SIGTERM, serving);
    assert!(
        pane.text().contains(&report("state=clear:id=copy")),
        "{:?}",
        &pane.text()[pane.text().len() - 200..]
    );
}

fn call(id: u64, method: &str, params: Value) -> Value {
    json!({ "call": { "id": id, "method": method, "params": params } })
}

#[test]
fn what_the_page_says_goes_out_from_the_program_and_what_it_left_under_way_goes_with_it() {
    let _one = one_at_a_time();
    let mut pane = Pane::new();
    let control = ViewControl::new();
    let given = control.clone();
    let serving = serve_on(pane.terminal(), move |options| options.control(given));
    shown(&mut pane);
    control.status(Some(working().percent(40)));
    let copying = report("state=working:progress=40:app=test");
    until_written(&mut pane, &copying);

    pane.send(
        "msg",
        None,
        &call(1, "pencere.title", json!({ "title": "a.txt" })),
    );
    assert_eq!(
        pane.expect("msg").payload,
        r#"{"response":{"id":1,"result":{}}}"#
    );
    until_written(&mut pane, &title("test \u{b7} a.txt"));
    pane.send(
        "msg",
        None,
        &call(
            2,
            "pencere.status",
            json!({ "state": "blocked", "text": "Q\u{1b}]0;x" }),
        ),
    );
    pane.expect("msg");
    // The escape in the page's words is left out, and the question is the last word.
    until_written(&mut pane, &report("state=blocked:app=test:title=UV0wO3g="));

    // The terminal starts the view anew: the page that asked is gone, so is its question, and the
    // program's copy stands again.
    pane.send(
        "welcome",
        None,
        &json!({
            "version": 1,
            "restart": true,
            "token": TOKEN_2,
            "features": ["dismiss"],
            "views": web_views(),
        }),
    );
    let open = pane.expect("open");
    pane.send("need", Some(open.id), &json!({ "missing": [] }));
    wait_for("the program's status again", || {
        pane.read_some(Duration::from_millis(20));
        let text = pane.text();
        let after = text.rfind("_pencere;open;").unwrap_or_default();
        text[after..].contains(&copying) && text[after..].contains(&title("test \u{b7} a.txt"))
    });
    // The title is saved once.
    assert_eq!(pane.text().matches(SAVE).count(), 1);
    leave(&mut pane, libc::SIGINT, serving);
    assert!(pane.text().contains(&report("state=clear")));
}

/// A panic on the loop's own thread: the hook gives the terminal back, words and all.
#[test]
fn a_panic_takes_back_what_was_said() {
    let _one = one_at_a_time();
    let mut pane = Pane::new();
    let control = ViewControl::new();
    control.title(Some("photos"));
    control.status(Some(working()));
    let given = control.clone();
    let serving = serve_on(pane.terminal(), move |options: Options| {
        options.control(given).on_host(|host| {
            assert_eq!(host.name, "test", "another host");
        })
    });
    shown(&mut pane);
    until_written(&mut pane, &report("state=working:app=test"));
    pane.send(
        "welcome",
        None,
        &json!({
            "version": 1,
            "restart": true,
            "token": TOKEN,
            "host": { "name": "other", "version": "1" },
            "views": web_views(),
        }),
    );
    wait_for("the panic", || {
        pane.read_some(Duration::from_millis(20));
        serving.is_finished()
    });
    assert!(serving.join().is_err(), "serve ran on");
    while pane.read_some(Duration::from_millis(50)) {}
    let text = pane.text();
    let cleared = text.find(&report("state=clear")).expect("cleared");
    let back = text.find(GIVEN_BACK).expect("given back");
    assert!(
        cleared < back && back < text.find(LEFT).expect("left"),
        "{text:?}"
    );
    assert_eq!(text.matches(GIVEN_BACK).count(), 1);
}

#[test]
fn a_result_said_the_moment_before_a_signal_stays_and_is_not_said_again() {
    let _one = one_at_a_time();
    let mut pane = Pane::new();
    let control = ViewControl::new();
    let given = control.clone();
    let serving = serve_on(pane.terminal(), move |options| options.control(given));
    shown(&mut pane);
    control.status(Some(working()));
    until_written(&mut pane, &report("state=working:app=test"));
    pane.send(
        "msg",
        None,
        &call(
            1,
            "pencere.status",
            json!({ "state": "working", "id": "scan" }),
        ),
    );
    pane.expect("msg");
    pane.send(
        "msg",
        None,
        &call(2, "pencere.status", json!({ "state": "blocked" })),
    );
    pane.expect("msg");
    let asked = report("state=blocked:app=test");
    until_written(&mut pane, &asked);
    // The page's question stands over the program's result until the page is gone.
    control.status(Some(Status::new(StatusState::Done)));
    pane.send(
        "msg",
        None,
        &call(3, "pencere.status", json!({ "state": "blocked" })),
    );
    pane.expect("msg");
    leave(&mut pane, libc::SIGTERM, serving);
    let done = report("state=done:app=test");
    let text = pane.text();
    let last = text.rfind(&done).expect("the result is written");
    assert!(!text[last..].contains("state=clear"), "{text:?}");
    assert!(!text[last..].contains(&asked), "{text:?}");

    // Another `serve` of the same control has no news of it.
    let mut pane = Pane::new();
    let given = control.clone();
    let serving = serve_on(pane.terminal(), move |options| options.control(given));
    shown(&mut pane);
    leave(&mut pane, libc::SIGTERM, serving);
    assert!(!pane.text().contains("state=done"), "{:?}", pane.text());
}
