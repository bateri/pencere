//! The program's side of the conversation, against a terminal played by the test on the other
//! end of a pty: the handshake, the open and the files, the calls and the subscriptions of the
//! view, the way out, and the state the tty is left in.
//!
//! `serve` runs on a thread of the test, on the slave end of the pty; the test is the terminal,
//! on the master end. Signals are real (`raise`): the handlers `serve` installs are the
//! process's for as long as it runs, which is why the tests run one at a time.

// A test fails by panicking, and the helpers here are the test's.
#![allow(clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use pencere::{
    Bundle, CloseResult, EndedBy, Error, File, Kind, NoViewReason, Options, Outcome, ReopenResult,
    Terminal, View, ViewControl, ViewError,
};
use pencere_wire::frame::{Direction, Event, StreamDecoder};
use serde_json::{Value, json};

mod common;

use common::*;

// ---- the way in ---------------------------------------------------------------------

#[test]
fn a_program_goes_from_the_hello_to_the_interrupt_and_leaves_the_tty_as_it_found_it() {
    let _one = one_at_a_time();
    let mut pane = Pane::new();
    let topic_ended = Arc::new(AtomicBool::new(false));
    let ended = Arc::clone(&topic_ended);
    let handle = serve_on(pane.terminal(), move |options| {
        options
            .call("list", |_params, _call| {
                Ok(json!({ "containers": ["web"] }))
            })
            .call("stop", |params, _call| match params["id"].as_str() {
                Some(id) => Ok(json!({ "stopped": id })),
                None => Err(ViewError::with_message("bad-params", "which one?")),
            })
            .call("nothing", |_params, _call| Ok(()))
            .topic("ticks", move |_params, subscription| {
                let ended = Arc::clone(&ended);
                subscription.on_end(move || ended.store(true, Ordering::SeqCst));
                let feed = subscription.clone();
                std::thread::spawn(move || {
                    let mut n = 0;
                    while !feed.is_cancelled() {
                        n += 1;
                        feed.push(json!({ "n": n }));
                        feed.sleep(Duration::from_millis(20));
                    }
                });
                Ok(())
            })
    });

    // The hello and the fence, in this order, and the hello is the fixture's.
    let (hello, open) = pane.open_a_view(&web_views());
    assert_eq!(hello, 1);
    assert!(pane.text().contains("\x1b[c"), "the fence");
    let alternate = pane
        .text()
        .find("\x1b[?1049h")
        .expect("the alternate screen");
    assert!(alternate < pane.text().find("pencere;open").expect("an open"));
    let open_body: Value = serde_json::from_str(&open.payload).expect("JSON");
    assert_eq!(open_body["token"], TOKEN);
    assert_eq!(open_body["view"], "web");
    assert_eq!(open_body["version"], "0.1");
    assert_eq!(open_body["program"], "test");
    assert_eq!(open_body["bundle"]["entry"], "index.html");

    // The terminal lacks one file of the two: only that one is sent.
    let app = digest_of(b"let a = 1;");
    pane.send("need", Some(open.id), &json!({ "missing": [app] }));
    let file = pane.expect("file");
    assert_eq!(file.digest(), Some(app.as_str()));
    assert_eq!(
        pencere_wire::base64::decode(file.payload.as_bytes()).as_deref(),
        Some(&b"let a = 1;"[..])
    );

    // Calls: a result, an error with words, a result that is nothing, a name nobody serves.
    pane.send(
        "msg",
        None,
        &json!({ "call": { "id": 1, "method": "list" } }),
    );
    let reply: Value = serde_json::from_str(&pane.expect("msg").payload).expect("JSON");
    assert_eq!(
        reply,
        json!({ "response": { "id": 1, "result": { "containers": ["web"] } } })
    );
    pane.send(
        "msg",
        None,
        &json!({ "call": { "id": 2, "method": "stop", "params": { "id": "web" } } }),
    );
    let reply: Value = serde_json::from_str(&pane.expect("msg").payload).expect("JSON");
    assert_eq!(
        reply,
        json!({ "response": { "id": 2, "result": { "stopped": "web" } } })
    );
    pane.send(
        "msg",
        None,
        &json!({ "call": { "id": 3, "method": "stop" } }),
    );
    let reply: Value = serde_json::from_str(&pane.expect("msg").payload).expect("JSON");
    assert_eq!(
        reply,
        json!({ "response": { "id": 3, "error": { "code": "bad-params", "message": "which one?" } } })
    );
    pane.send(
        "msg",
        None,
        &json!({ "call": { "id": 4, "method": "nothing" } }),
    );
    let reply: Value = serde_json::from_str(&pane.expect("msg").payload).expect("JSON");
    assert_eq!(reply, json!({ "response": { "id": 4, "result": {} } }));
    pane.send(
        "msg",
        None,
        &json!({ "call": { "id": 5, "method": "nobody" } }),
    );
    let reply: Value = serde_json::from_str(&pane.expect("msg").payload).expect("JSON");
    assert_eq!(reply["response"]["error"]["code"], "not-found");

    // A subscription pushes until the view cancels it; one nobody serves is answered at once.
    pane.send(
        "msg",
        None,
        &json!({ "subscribe": { "id": 6, "topic": "ticks" } }),
    );
    for _ in 0..2 {
        let push: Value = serde_json::from_str(&pane.expect("msg").payload).expect("JSON");
        assert_eq!(push["push"]["id"], 6, "{push}");
    }
    pane.send("msg", None, &json!({ "cancel": { "id": 6 } }));
    let until = Instant::now() + WITHIN;
    while !topic_ended.load(Ordering::SeqCst) {
        assert!(
            Instant::now() < until,
            "the cleanup of the topic did not run"
        );
        std::thread::sleep(Duration::from_millis(5));
    }
    pane.send(
        "msg",
        None,
        &json!({ "subscribe": { "id": 7, "topic": "nobody" } }),
    );
    // The pushes that were on their way when the view cancelled are not delivered after it.
    let mut last = None;
    while let Some(frame) = pane.next_within(Duration::from_millis(300)) {
        last = Some(serde_json::from_str::<Value>(&frame.payload).expect("JSON"));
        if last.as_ref().is_some_and(|m| m["response"]["id"] == 7) {
            break;
        }
    }
    let last = last.expect("the answer to the subscription nobody serves");
    assert_eq!(last["response"]["error"]["code"], "not-found", "{last}");

    // ⌃C: a `bye` with the token and the reason, then the answer to it is waited for.
    interrupt();
    let bye = pane.expect("bye");
    let body: Value = serde_json::from_str(&bye.payload).expect("JSON");
    assert_eq!(body, json!({ "token": TOKEN, "reason": "signal" }));
    pane.send("closed", Some(bye.id), &json!({ "reason": "program" }));
    let outcome = finished(handle);
    let Outcome::Closed(closed) = outcome else {
        panic!("closed: {outcome:?}");
    };
    assert_eq!(closed.by, EndedBy::Signal(libc::SIGINT));
    assert_eq!(closed.view.kind, Kind::Web);
    assert_eq!(closed.view.version, "0.1");
    assert_eq!(
        Outcome::Closed(closed).shell_status(),
        130,
        "a shell calls it as it calls ⌃C"
    );

    // The screen is the shell's again, in the modes the shell had, with nothing left to read.
    while pane.read_some(Duration::from_millis(100)) {}
    assert!(pane.text().ends_with("\x1b[?1049l"), "{:?}", pane.text());
    modes_are_back(&pane);
    assert_eq!(queued_input(&pane), 0);
}

#[test]
fn a_bye_that_is_not_answered_ends_the_wait_and_throws_away_what_is_unread() {
    let _one = one_at_a_time();
    let mut pane = Pane::new();
    let handle = serve_on(pane.terminal(), |options| {
        options.bye_timeout(Duration::from_millis(150))
    });
    let (_, open) = pane.open_a_view(&web_views());
    taken(&mut pane, open.id);
    interrupt();
    let _bye = pane.expect("bye");
    // The terminal never answers; what it wrote before it knew is in the queue of the tty.
    pane.write_raw(b"left over");
    let started = Instant::now();
    let outcome = finished(handle);
    assert!(started.elapsed() < Duration::from_secs(2));
    assert!(matches!(
        outcome,
        Outcome::Closed(pencere::Closed {
            by: EndedBy::Signal(_),
            ..
        })
    ));
    assert_eq!(
        queued_input(&pane),
        0,
        "what was not read is not left for the shell"
    );
    modes_are_back(&pane);
}

#[test]
fn a_terminal_that_is_not_reading_cannot_keep_the_program_from_leaving() {
    let _one = one_at_a_time();
    let mut pane = Pane::new();
    let handle = serve_on(pane.terminal(), |options| {
        options
            .bye_timeout(Duration::from_millis(200))
            .topic("flood", |_params, subscription| {
                let feed = subscription.clone();
                std::thread::spawn(move || {
                    let line = "x".repeat(500);
                    while feed.push(json!({ "line": line })) {}
                });
                Ok(())
            })
    });
    let (_, open) = pane.open_a_view(&web_views());
    pane.send("need", Some(open.id), &json!({ "missing": [] }));
    pane.send(
        "msg",
        None,
        &json!({ "subscribe": { "id": 1, "topic": "flood" } }),
    );
    // The terminal reads nothing for a while: the tty fills and the pushes wait.
    std::thread::sleep(Duration::from_millis(500));
    let started = Instant::now();
    interrupt();
    let outcome = finished(handle);
    assert!(
        started.elapsed() < Duration::from_secs(3),
        "left after {:?}",
        started.elapsed()
    );
    assert!(matches!(outcome, Outcome::Closed(_)), "{outcome:?}");
    modes_are_back(&pane);
    // Everything the program managed to say is a whole frame: the stream is not cut inside one.
    let mut events = Vec::new();
    let mut decoder = StreamDecoder::new(Direction::ToHost);
    while pane.read_some(Duration::from_millis(100)) {}
    decoder.feed(&pane.seen, &mut events);
    assert!(
        events.iter().all(|e| matches!(e, Event::Message(_))),
        "a frame was cut"
    );
}

// ---- no view ----------------------------------------------------------------------------

fn no_view_of(outcome: Outcome) -> pencere::NoView {
    match outcome {
        Outcome::NoView(no_view) => no_view,
        other => panic!("no view: {other:?}"),
    }
}

#[test]
fn the_reply_to_the_fence_before_any_welcome_is_no_host_and_a_late_welcome_is_ignored() {
    let _one = one_at_a_time();
    let mut pane = Pane::new();
    let why = Arc::new(Mutex::new(None));
    let kept = Arc::clone(&why);
    let handle = serve_on(pane.terminal(), move |options| {
        options.fallback(move |no_view| {
            *kept.lock().expect("lock") = Some(no_view.reason);
        })
    });
    let hello = pane.expect("hello");
    pane.write_raw(REPLY);
    // A welcome that comes after the reply is not believed (§5.3).
    pane.welcome(hello.id, TOKEN, &web_views());
    let no_view = no_view_of(finished(handle));
    assert_eq!(no_view.reason, NoViewReason::NoHost);
    assert_eq!(*why.lock().expect("lock"), Some(NoViewReason::NoHost));
    assert!(!pane.text().contains("pencere;open"), "{:?}", pane.text());
    // It never took the screen: there was nothing to put on it.
    assert!(!pane.text().contains("\x1b[?1049h"));
    modes_are_back(&pane);
}

#[test]
fn a_late_reply_to_the_fence_is_read_and_does_not_reach_the_shell() {
    let _one = one_at_a_time();
    let mut pane = Pane::new();
    let handle = serve_on(pane.terminal(), |options| {
        options
            .answer_timeout(Duration::from_millis(100))
            .late_reply_grace(Duration::from_secs(2))
    });
    let _hello = pane.expect("hello");
    // Later than the program waited, earlier than it stops reading.
    std::thread::sleep(Duration::from_millis(300));
    pane.write_raw(REPLY);
    let started = Instant::now();
    let no_view = no_view_of(finished(handle));
    assert_eq!(no_view.reason, NoViewReason::NoHost);
    assert!(
        started.elapsed() < Duration::from_secs(1),
        "the program waited the whole grace: {:?}",
        started.elapsed()
    );
    assert_eq!(queued_input(&pane), 0, "the late reply was read");
    modes_are_back(&pane);
}

#[test]
fn a_terminal_that_answers_nothing_is_no_host_after_the_time_to_answer() {
    let _one = one_at_a_time();
    let mut pane = Pane::new();
    let handle = serve_on(pane.terminal(), |options| {
        options
            .answer_timeout(Duration::from_millis(100))
            .late_reply_grace(Duration::from_millis(100))
    });
    let _hello = pane.expect("hello");
    let no_view = no_view_of(finished(handle));
    assert_eq!(no_view.reason, NoViewReason::NoHost);
    modes_are_back(&pane);
}

#[test]
fn a_host_with_nothing_to_open_is_a_fallback_at_once_and_its_reply_is_still_read() {
    let _one = one_at_a_time();
    let mut pane = Pane::new();
    let handle = serve_on(pane.terminal(), |options| options);
    let hello = pane.expect("hello");
    pane.welcome(hello.id, TOKEN, &json!([]));
    // The terminal's own answer to the fence follows the welcome.
    pane.write_raw(REPLY);
    let started = Instant::now();
    let no_view = no_view_of(finished(handle));
    assert_eq!(no_view.reason, NoViewReason::NoCommonView);
    assert!(started.elapsed() < Duration::from_secs(1));
    assert!(!pane.text().contains("pencere;open"));
    assert_eq!(queued_input(&pane), 0);
    modes_are_back(&pane);
}

#[test]
fn a_host_that_opens_the_kind_in_other_versions_says_which_in_words() {
    let _one = one_at_a_time();
    let mut pane = Pane::new();
    let handle = serve_on(pane.terminal(), |options| options);
    let hello = pane.expect("hello");
    pane.send(
        "welcome",
        Some(hello.id),
        &json!({
            "version": 1,
            "token": TOKEN,
            "host": { "name": "t", "version": "0" },
            "features": ["dismiss"],
            "views": [],
            "opens": [{ "kind": "web", "versions": ["0.2", "0.3"] }],
        }),
    );
    pane.write_raw(REPLY);
    let no_view = no_view_of(finished(handle));
    assert_eq!(no_view.reason, NoViewReason::NoCommonView);
    assert_eq!(
        no_view.message.as_deref(),
        Some(
            "this program is written for web 0.1; this terminal opens web 0.2 or 0.3; \
             update the older of the two"
        )
    );
    assert!(!pane.text().contains("pencere;open"));
}

#[test]
fn a_host_that_shares_no_version_is_no_common_version() {
    let _one = one_at_a_time();
    let mut pane = Pane::new();
    let handle = serve_on(pane.terminal(), |options| options);
    let hello = pane.expect("hello");
    pane.send(
        "welcome",
        Some(hello.id),
        &json!({ "supported": [2], "host": { "name": "t", "version": "0" } }),
    );
    pane.write_raw(REPLY);
    let no_view = no_view_of(finished(handle));
    assert_eq!(no_view.reason, NoViewReason::NoCommonVersion);
}

#[test]
fn a_refused_open_is_no_view_with_the_code() {
    let _one = one_at_a_time();
    let mut pane = Pane::new();
    let handle = serve_on(pane.terminal(), |options| options);
    let (_, open) = pane.open_a_view(&web_views());
    pane.send(
        "closed",
        Some(open.id),
        &json!({ "reason": "refused", "code": "screen" }),
    );
    let no_view = no_view_of(finished(handle));
    assert_eq!(no_view.reason, NoViewReason::Refused);
    assert_eq!(no_view.code.as_deref(), Some("screen"));
    // The terminal ended it: there is no `bye` to say, and the screen is given back.
    while pane.read_some(Duration::from_millis(100)) {}
    assert!(!pane.text().contains("pencere;bye"));
    assert!(pane.text().ends_with("\x1b[?1049l"));
    modes_are_back(&pane);
}

#[test]
fn an_error_before_the_view_ran_is_no_view_and_one_after_it_is_a_view_that_failed() {
    let _one = one_at_a_time();
    let mut pane = Pane::new();
    let handle = serve_on(pane.terminal(), |options| options);
    let (_, open) = pane.open_a_view(&web_views());
    pane.send(
        "closed",
        Some(open.id),
        &json!({ "reason": "error", "code": "bundle", "message": "a file did not verify" }),
    );
    let no_view = no_view_of(finished(handle));
    assert_eq!(no_view.reason, NoViewReason::Failed);
    assert_eq!(no_view.message.as_deref(), Some("a file did not verify"));

    // A view the terminal draws itself that failed ran. The program asks for it again, and a
    // terminal that does not answer leaves it with the failure.
    let mut pane = Pane::new();
    let handle = serve_on(pane.terminal(), |options| {
        options.reopen_timeout(Duration::from_millis(300))
    });
    let (_, open) = pane.open_a_view(&web_views());
    pane.send(
        "closed",
        Some(open.id),
        &json!({ "reason": "error", "code": "view", "message": "script:12: boom" }),
    );
    pane.expect("hello");
    let Outcome::Closed(closed) = finished(handle) else {
        panic!("closed");
    };
    assert_eq!(closed.by, EndedBy::Error);
    assert_eq!(closed.message.as_deref(), Some("script:12: boom"));
}

/// The terminal has taken the view of `open` (`need` with nothing missing), and the program has read
/// that: it answers what the view asks next. A signal is looked at before what the terminal wrote is
/// read, so one that comes right after the `need` may find a program that still waits for the view,
/// and `serve` then says that none was shown.
fn taken(pane: &mut Pane, open: u32) {
    pane.send("need", Some(open), &json!({ "missing": [] }));
    let id = u32::MAX;
    pane.send(
        "msg",
        None,
        &json!({ "subscribe": { "id": id, "topic": "nobody" } }),
    );
    let answer: Value = serde_json::from_str(&pane.expect("msg").payload).expect("JSON");
    assert_eq!(answer["response"]["id"], id, "{answer}");
}

/// The terminal's `closed` for a view that failed after it ran (§9.8).
fn view_failed(pane: &mut Pane, open: u32, words: &str) {
    pane.send(
        "closed",
        Some(open),
        &json!({ "reason": "error", "code": "view", "message": words }),
    );
}

/// The program's `hello` for a view it asks for again: the tty is still the program's, in the
/// modes it asked in, and no `bye` went before it.
fn asked_again(pane: &mut Pane) -> u32 {
    let hello = pane.expect("hello");
    assert!(
        !pane.text().contains("\x1b[?1049l"),
        "the alternate screen was left: {:?}",
        pane.text()
    );
    let modes = termios_of(pane.slave);
    assert_eq!(modes.c_lflag & libc::ICANON, 0, "canonical");
    assert_eq!(modes.c_lflag & libc::ECHO, 0, "echo");
    hello.id
}

#[test]
fn a_view_that_fails_after_it_ran_is_asked_for_again_and_the_tty_is_not_given_back_between() {
    let _one = one_at_a_time();
    let mut pane = Pane::new();
    let handle = serve_on(pane.terminal(), |options| options);
    let open = shown(&mut pane);
    view_failed(&mut pane, open.id, "script:12: boom");

    // The view comes back from the start, with the token the terminal gives now.
    let hello = asked_again(&mut pane);
    assert!(!handle.is_finished(), "serve returned");
    pane.welcome(hello, TOKEN_2, &web_views());
    let second = pane.expect("open");
    let body: Value = serde_json::from_str(&second.payload).expect("JSON");
    assert_eq!(body["token"], TOKEN_2);
    assert_ne!(second.id, open.id);
    taken(&mut pane, second.id);

    // The view that is back is the view: a `bye` carries its token, and the end is the person's.
    interrupt();
    let bye = pane.expect("bye");
    let body: Value = serde_json::from_str(&bye.payload).expect("JSON");
    assert_eq!(body["token"], TOKEN_2);
    pane.send("closed", Some(bye.id), &json!({ "reason": "program" }));
    let Outcome::Closed(closed) = finished(handle) else {
        panic!("closed");
    };
    assert_eq!(closed.by, EndedBy::Signal(2));
}

/// The page's call `method` with `params`, and the answer to it.
fn page_calls(pane: &mut Pane, id: u64, method: &str, params: &Value) -> Value {
    pane.send(
        "msg",
        None,
        &json!({ "call": { "id": id, "method": method, "params": params } }),
    );
    serde_json::from_str(&pane.expect("msg").payload).expect("JSON")
}

#[test]
fn what_a_page_left_is_given_back_after_a_failure_and_says_so_for_that_view_only() {
    let _one = one_at_a_time();
    let mut pane = Pane::new();
    let handle = serve_on(pane.terminal(), |options| {
        options.retry_window(Duration::from_millis(100))
    });
    let open = shown(&mut pane);
    let answer = page_calls(&mut pane, 1, "pencere.kept", &json!(null));
    assert_eq!(answer["response"]["result"], json!({ "value": null }));
    page_calls(&mut pane, 2, "pencere.keep", &json!({ "value": "draft" }));

    // The page fails and the program shows it again: it is told, and what it left is there.
    view_failed(&mut pane, open.id, "script:12: boom");
    let hello = asked_again(&mut pane);
    pane.welcome(hello, TOKEN_2, &web_views());
    let second = pane.expect("open");
    pane.send("need", Some(second.id), &json!({ "missing": [] }));
    let answer = page_calls(&mut pane, 1, "pencere.kept", &json!(null));
    assert_eq!(
        answer["response"]["result"],
        json!({ "value": "draft", "failed": true })
    );
    page_calls(
        &mut pane,
        2,
        "pencere.keep",
        &json!({ "value": "written after" }),
    );

    // The terminal starts the view again: that is not a failure, and it is not said to be one.
    pane.send(
        "welcome",
        None,
        &json!({
            "version": 1,
            "token": TOKEN,
            "features": ["dismiss"],
            "views": web_views(),
            "restart": true,
        }),
    );
    let third = pane.expect("open");
    pane.send("need", Some(third.id), &json!({ "missing": [] }));
    let answer = page_calls(&mut pane, 1, "pencere.kept", &json!(null));
    assert_eq!(
        answer["response"]["result"],
        json!({ "value": "written after" })
    );

    // A failure again, after the window: the view shown again is told so once more.
    std::thread::sleep(Duration::from_millis(150));
    view_failed(&mut pane, third.id, "again");
    let hello = asked_again(&mut pane);
    pane.welcome(hello, TOKEN_2, &web_views());
    let fourth = pane.expect("open");
    pane.send("need", Some(fourth.id), &json!({ "missing": [] }));
    let answer = page_calls(&mut pane, 1, "pencere.kept", &json!(null));
    assert_eq!(
        answer["response"]["result"],
        json!({ "value": "written after", "failed": true })
    );

    interrupt();
    let bye = pane.expect("bye");
    pane.send("closed", Some(bye.id), &json!({ "reason": "program" }));
    let Outcome::Closed(closed) = finished(handle) else {
        panic!("closed");
    };
    assert_eq!(closed.by, EndedBy::Signal(2));
}

#[test]
fn a_view_shown_again_after_a_failure_is_told_so_in_the_bytes_of_the_fixtures() {
    let Some(kept) = fixture_payload("to-program/msg-call-kept.frame") else {
        return;
    };
    let keep = fixture_payload("to-program/msg-call-keep.frame").expect("a fixture");
    let _one = one_at_a_time();
    let mut pane = Pane::new();
    let handle = serve_on(pane.terminal(), |options| options);
    let open = shown(&mut pane);
    let ask = |pane: &mut Pane, payload: &str| -> String {
        let call: Value = serde_json::from_str(payload).expect("JSON");
        pane.send("msg", None, &call);
        pane.expect("msg").payload
    };
    ask(&mut pane, &kept);
    assert_eq!(
        ask(&mut pane, &keep),
        fixture_payload("to-host/msg-keep-done.frame").expect("a fixture")
    );
    view_failed(&mut pane, open.id, "script:12: boom");
    let hello = asked_again(&mut pane);
    pane.welcome(hello, TOKEN_2, &web_views());
    let second = pane.expect("open");
    pane.send("need", Some(second.id), &json!({ "missing": [] }));
    assert_eq!(
        ask(&mut pane, &kept),
        fixture_payload("to-host/msg-kept-failed.frame").expect("a fixture")
    );
    interrupt();
    let bye = pane.expect("bye");
    pane.send("closed", Some(bye.id), &json!({ "reason": "program" }));
    finished(handle);
}

#[test]
fn a_second_failure_inside_the_window_ends_serve_with_that_failure() {
    let _one = one_at_a_time();
    let mut pane = Pane::new();
    let handle = serve_on(pane.terminal(), |options| options);
    let open = shown(&mut pane);
    view_failed(&mut pane, open.id, "first");
    let hello = asked_again(&mut pane);
    pane.welcome(hello, TOKEN_2, &web_views());
    let second = pane.expect("open");
    pane.send("need", Some(second.id), &json!({ "missing": [] }));
    view_failed(&mut pane, second.id, "second");

    let Outcome::Closed(closed) = finished(handle) else {
        panic!("closed");
    };
    assert_eq!(closed.by, EndedBy::Error);
    assert_eq!(closed.code.as_deref(), Some("view"));
    assert_eq!(closed.message.as_deref(), Some("second"));
    modes_are_back(&pane);
}

#[test]
fn a_view_that_fails_again_after_the_window_is_asked_for_once_more() {
    let _one = one_at_a_time();
    let mut pane = Pane::new();
    let handle = serve_on(pane.terminal(), |options| {
        options.retry_window(Duration::from_millis(100))
    });
    let mut open = shown(&mut pane);
    // Each failure comes later than the window after the one before it: each is asked for again.
    for words in ["first", "second", "third"] {
        view_failed(&mut pane, open.id, words);
        let hello = asked_again(&mut pane);
        pane.welcome(hello, TOKEN_2, &web_views());
        open = pane.expect("open");
        pane.send("need", Some(open.id), &json!({ "missing": [] }));
        std::thread::sleep(Duration::from_millis(150));
    }
    interrupt();
    let bye = pane.expect("bye");
    pane.send("closed", Some(bye.id), &json!({ "reason": "program" }));
    let Outcome::Closed(closed) = finished(handle) else {
        panic!("closed");
    };
    assert_eq!(closed.by, EndedBy::Signal(2));
}

#[test]
fn a_view_the_terminal_does_not_bring_back_leaves_serve_with_the_failure_it_fell_with() {
    let _one = one_at_a_time();
    // The terminal does not answer the new `hello`.
    let mut pane = Pane::new();
    let handle = serve_on(pane.terminal(), |options| {
        options.reopen_timeout(Duration::from_millis(300))
    });
    let open = shown(&mut pane);
    view_failed(&mut pane, open.id, "script:12: boom");
    asked_again(&mut pane);
    let Outcome::Closed(closed) = finished(handle) else {
        panic!("closed");
    };
    assert_eq!(closed.by, EndedBy::Error);
    assert_eq!(closed.code.as_deref(), Some("view"));
    assert_eq!(closed.message.as_deref(), Some("script:12: boom"));
    modes_are_back(&pane);

    // The terminal refuses the new `open`.
    let mut pane = Pane::new();
    let handle = serve_on(pane.terminal(), |options| options);
    let open = shown(&mut pane);
    view_failed(&mut pane, open.id, "script:12: boom");
    let hello = asked_again(&mut pane);
    pane.welcome(hello, TOKEN_2, &web_views());
    let second = pane.expect("open");
    pane.send("closed", Some(second.id), &json!({ "reason": "refused" }));
    let Outcome::Closed(closed) = finished(handle) else {
        panic!("closed");
    };
    assert_eq!(closed.by, EndedBy::Error);
    assert_eq!(closed.message.as_deref(), Some("script:12: boom"));

    // The terminal opens none of the program's kinds now.
    let mut pane = Pane::new();
    let handle = serve_on(pane.terminal(), |options| options);
    let open = shown(&mut pane);
    view_failed(&mut pane, open.id, "script:12: boom");
    let hello = asked_again(&mut pane);
    pane.welcome(hello, TOKEN_2, &json!([]));
    let Outcome::Closed(closed) = finished(handle) else {
        panic!("closed");
    };
    assert_eq!(closed.by, EndedBy::Error);
    assert_eq!(closed.message.as_deref(), Some("script:12: boom"));
}

#[test]
fn a_terminal_that_comes_up_again_while_a_view_that_fell_is_asked_for_gives_it_the_view() {
    let _one = one_at_a_time();
    let mut pane = Pane::new();
    let handle = serve_on(pane.terminal(), |options| options);
    let open = shown(&mut pane);
    view_failed(&mut pane, open.id, "script:12: boom");
    asked_again(&mut pane);
    // The `hello` is not answered; the terminal asks for the view itself (§10.7).
    pane.send(
        "welcome",
        None,
        &json!({
            "version": 1,
            "token": TOKEN_2,
            "host": { "name": "test", "version": "0" },
            "features": ["dismiss"],
            "views": web_views(),
            "restart": true,
        }),
    );
    let second = pane.expect("open");
    let body: Value = serde_json::from_str(&second.payload).expect("JSON");
    assert_eq!(body["token"], TOKEN_2);
    taken(&mut pane, second.id);
    interrupt();
    let bye = pane.expect("bye");
    pane.send("closed", Some(bye.id), &json!({ "reason": "program" }));
    let Outcome::Closed(closed) = finished(handle) else {
        panic!("closed");
    };
    assert_eq!(closed.by, EndedBy::Signal(2));
}

#[test]
fn a_view_that_is_back_ends_with_its_own_end_not_with_the_failure_it_fell_with() {
    let _one = one_at_a_time();
    let mut pane = Pane::new();
    let control = ViewControl::new();
    let given = control.clone();
    let handle = serve_on(pane.terminal(), move |options| {
        options
            .control(given)
            .reopen_timeout(Duration::from_millis(200))
            .bye_timeout(Duration::from_millis(150))
    });
    let open = shown(&mut pane);
    view_failed(&mut pane, open.id, "script:12: boom");
    let hello = asked_again(&mut pane);
    pane.welcome(hello, TOKEN_2, &web_views());
    let second = pane.expect("open");
    pane.send("need", Some(second.id), &json!({ "missing": [] }));
    // The program then replaces the view, and the terminal does not answer: that is a timeout of
    // the reopening, not the first failure again.
    let reopener = asking(move || control.reopen(None));
    pane.expect("dismiss");
    pane.expect("bye");
    match joined(reopener).expect("a reopening") {
        ReopenResult::NoView(no_view) => assert_eq!(no_view.reason, NoViewReason::Timeout),
        other => panic!("no view: {other:?}"),
    }
    let Outcome::NoView(no_view) = finished(handle) else {
        panic!("no view");
    };
    assert_eq!(no_view.reason, NoViewReason::Timeout);
}

#[test]
fn a_view_that_fails_while_the_program_closes_it_is_not_asked_for_again() {
    let _one = one_at_a_time();
    let mut pane = Pane::new();
    let control = ViewControl::new();
    let handle = serve_on(pane.terminal(), {
        let control = control.clone();
        move |options| options.control(control)
    });
    let open = shown(&mut pane);
    let closing = asking(move || control.close());
    pane.expect("dismiss");
    // The view fails as the program closes it: the program's wait is over, no new view.
    view_failed(&mut pane, open.id, "late");
    assert_eq!(joined(closing), CloseResult::Unavailable);
    let Outcome::Closed(closed) = finished(handle) else {
        panic!("closed");
    };
    assert_eq!(closed.by, EndedBy::Error);
    assert!(pane.next_within(Duration::from_millis(200)).is_none());
}

#[test]
fn the_person_closing_the_view_is_a_view_that_closed() {
    let _one = one_at_a_time();
    let mut pane = Pane::new();
    let handle = serve_on(pane.terminal(), |options| options);
    let (_, open) = pane.open_a_view(&web_views());
    pane.send("need", Some(open.id), &json!({ "missing": [] }));
    pane.send("closed", None, &json!({ "reason": "user" }));
    let Outcome::Closed(closed) = finished(handle) else {
        panic!("closed");
    };
    assert_eq!(closed.by, EndedBy::User);
    assert_eq!(Outcome::Closed(closed).shell_status(), 0);
    modes_are_back(&pane);
}

// ---- other kinds, other versions --------------------------------------------------------

#[test]
fn the_program_opens_the_first_of_its_kinds_the_terminal_lists_at_a_version_both_speak() {
    let _one = one_at_a_time();
    let mut pane = Pane::new();
    let handle = std::thread::spawn({
        let terminal = pane.terminal();
        move || {
            let script = Bundle::single("view.lua", &b"return {}\n"[..]).expect("a bundle");
            pencere::serve(
                Options::new()
                    .view(View::new(Kind::Lua, &["0.5", "0.4"], script))
                    .view(View::web(page()))
                    .terminal(terminal),
            )
        }
    });
    let hello = pane.expect("hello");
    let body: Value = serde_json::from_str(&hello.payload).expect("JSON");
    assert_eq!(
        body["views"],
        json!([
            { "kind": "lua", "versions": ["0.5", "0.4"] },
            { "kind": "web", "versions": ["0.1"] },
        ])
    );
    // The terminal draws pages and has an older interface of scripts: the program's first kind
    // has a version in common (0.4), and it is the one opened.
    pane.welcome(
        hello.id,
        TOKEN,
        &json!([
            { "kind": "web", "versions": ["0.1"] },
            { "kind": "lua", "versions": ["0.4"] },
        ]),
    );
    let open = pane.expect("open");
    let body: Value = serde_json::from_str(&open.payload).expect("JSON");
    assert_eq!(
        (body["view"].as_str(), body["version"].as_str()),
        (Some("lua"), Some("0.4"))
    );
    assert_eq!(body["bundle"]["files"][0]["type"], "text/x-lua");
    pane.send("closed", None, &json!({ "reason": "user" }));
    let Outcome::Closed(closed) = finished(handle) else {
        panic!("closed");
    };
    assert_eq!(closed.view.kind, Kind::Lua);
    assert_eq!(closed.view.version, "0.4");
}

#[test]
fn a_view_of_lua_at_0_1_has_files_beside_its_bundle_and_a_page_has_none() {
    let _one = one_at_a_time();
    // A page: the helper answers at once and nothing is sent to the terminal.
    let mut pane = Pane::new();
    let control = ViewControl::new();
    let given = control.clone();
    let handle = serve_on(pane.terminal(), move |options| options.control(given));
    shown(&mut pane);
    assert!(matches!(
        control.attach(&b"a picture"[..]),
        Err(pencere::FileError::Unsupported)
    ));
    pane.send("closed", None, &json!({ "reason": "user" }));
    finished(handle);
    drop(pane);

    // A script at 0.1: the attach goes to the terminal, which takes the file.
    let mut pane = Pane::new();
    let control = ViewControl::new();
    let given = control.clone();
    let handle = std::thread::spawn({
        let terminal = pane.terminal();
        move || {
            let script = Bundle::single("view.lua", &b"return {}\n"[..]).expect("a bundle");
            pencere::serve(
                Options::new()
                    .view(View::new(Kind::Lua, &["0.1"], script))
                    .control(given)
                    .terminal(terminal),
            )
        }
    });
    let hello = pane.expect("hello");
    pane.welcome(
        hello.id,
        TOKEN,
        &json!([{ "kind": "lua", "versions": ["0.1"] }]),
    );
    let open = pane.expect("open");
    let body: Value = serde_json::from_str(&open.payload).expect("JSON");
    assert_eq!(body["version"], "0.1");
    pane.send("need", Some(open.id), &json!({ "missing": [] }));
    let attaching = {
        let control = control.clone();
        asking(move || control.attach(&b"a picture"[..]))
    };
    let attach = pane.expect("attach");
    pane.send("need", Some(attach.id), &json!({ "missing": [] }));
    let name = joined(attaching).expect("a view of lua 0.1 takes an attached file");
    assert!(name.starts_with("sha256:"), "{name}");
    pane.send("closed", None, &json!({ "reason": "user" }));
    finished(handle);
}

#[test]
fn a_terminal_that_asks_again_after_a_break_is_given_the_view_again() {
    let _one = one_at_a_time();
    let mut pane = Pane::new();
    let calls = Arc::new(AtomicU32::new(0));
    let seen = Arc::clone(&calls);
    let handle = serve_on(pane.terminal(), move |options| {
        options.call("count", move |_params, _call| {
            Ok(json!({ "n": seen.fetch_add(1, Ordering::SeqCst) + 1 }))
        })
    });
    let (_, first) = pane.open_a_view(&web_views());
    pane.send("need", Some(first.id), &json!({ "missing": [] }));

    // The terminal came up again: an unsolicited welcome (no `re`) with a new token, and the
    // program opens with it. The calls the old view had out are over with it.
    pane.send(
        "welcome",
        None,
        &json!({
            "version": 1,
            "token": TOKEN_2,
            "host": { "name": "test", "version": "0" },
            "features": ["dismiss"],
            "views": web_views(),
            "restart": true,
        }),
    );
    let second = pane.expect("open");
    let body: Value = serde_json::from_str(&second.payload).expect("JSON");
    assert_eq!(body["token"], TOKEN_2);
    pane.send("need", Some(second.id), &json!({ "missing": [] }));
    pane.send(
        "msg",
        None,
        &json!({ "call": { "id": 1, "method": "count" } }),
    );
    let reply: Value = serde_json::from_str(&pane.expect("msg").payload).expect("JSON");
    assert_eq!(reply["response"]["result"]["n"], 1);

    // A `bye` carries the token of the view that runs.
    interrupt();
    let bye = pane.expect("bye");
    let body: Value = serde_json::from_str(&bye.payload).expect("JSON");
    assert_eq!(body["token"], TOKEN_2);
    pane.send("closed", Some(bye.id), &json!({ "reason": "program" }));
    finished(handle);
}

// ---- when the program itself fails ------------------------------------------------------

#[test]
fn a_panic_of_the_program_gives_the_terminal_back() {
    let _one = one_at_a_time();
    let mut pane = Pane::new();
    let handle = std::thread::spawn({
        let terminal = pane.terminal();
        move || {
            // The files of the view cannot be made: the panic happens on the thread of the
            // loop, with the terminal taken.
            let view =
                View::per_version(Kind::Web, &["0.1"], |_version| panic!("the files are gone"));
            pencere::serve(Options::new().view(view).terminal(terminal))
        }
    });
    let hello = pane.expect("hello");
    pane.welcome(hello.id, TOKEN, &web_views());
    let until = Instant::now() + WITHIN;
    while !handle.is_finished() {
        assert!(Instant::now() < until, "serve did not unwind");
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(handle.join().is_err(), "the panic went on");
    modes_are_back(&pane);
}

#[test]
fn two_serves_do_not_share_one_terminal() {
    let _one = one_at_a_time();
    let mut pane = Pane::new();
    let handle = serve_on(pane.terminal(), |options| options);
    let _hello = pane.expect("hello");
    let other = Pane::new();
    let refused = pencere::serve(
        Options::new()
            .view(View::web(page()))
            .terminal(other.terminal()),
    );
    assert!(matches!(refused, Err(Error::Busy)), "{refused:?}");
    pane.write_raw(REPLY);
    finished(handle);
}

#[test]
fn what_a_program_offers_is_checked_before_the_terminal_is_touched() {
    let _one = one_at_a_time();
    let pane = Pane::new();
    for (options, why) in [
        (Options::new(), "at least one"),
        (
            Options::new()
                .view(View::web(page()))
                .view(View::web(page())),
            "twice",
        ),
        (
            Options::new().view(View::new(Kind::Lua, &["1"], page())),
            "not a version",
        ),
        (
            Options::new().view(View::new(Kind::Lua, &[], page())),
            "versions",
        ),
    ] {
        let error = pencere::serve(options.terminal(pane.terminal())).expect_err(why);
        assert!(error.to_string().contains(why), "{error} ({why})");
    }
    // A page is not a script.
    let error = pencere::serve(
        Options::new()
            .view(View::new(Kind::Lua, &["0.1"], page()))
            .terminal(pane.terminal()),
    )
    .expect_err("a page is not a script");
    assert!(matches!(error, Error::Bundle(_)), "{error}");
    modes_are_back(&pane);
}

#[test]
fn where_there_is_no_tty_there_is_no_view() {
    let _one = one_at_a_time();
    let mut ends = [0 as libc::c_int; 2];
    // SAFETY: a pipe for the test.
    assert_eq!(unsafe { libc::pipe(ends.as_mut_ptr()) }, 0);
    let ran = Arc::new(AtomicBool::new(false));
    let kept = Arc::clone(&ran);
    let outcome = pencere::serve(
        Options::new()
            .view(View::web(page()))
            .terminal(Terminal::from_descriptors(ends[0], ends[1]))
            .fallback(move |no_view| {
                assert_eq!(no_view.reason, NoViewReason::NoTty);
                kept.store(true, Ordering::SeqCst);
            }),
    )
    .expect("served");
    assert!(matches!(outcome, Outcome::NoView(_)));
    assert!(ran.load(Ordering::SeqCst), "the fallback ran");
    // SAFETY: closes the pipe of the test.
    unsafe {
        libc::close(ends[0]);
        libc::close(ends[1]);
    }
}

// ---- closing the view at the program's request (§10.8) ----------------------------------------

#[test]
fn the_view_the_program_closes_is_closed_by_the_program_and_the_terminal_is_given_back() {
    let _one = one_at_a_time();
    let mut pane = Pane::new();
    let control = ViewControl::new();
    let given = control.clone();
    let handle = serve_on(pane.terminal(), move |options| options.control(given));
    shown(&mut pane);
    let closer = {
        let control = control.clone();
        asking(move || control.close())
    };
    // The `dismiss` has the token the view was opened with (§10.8).
    let dismiss = pane.expect("dismiss");
    let body: Value = serde_json::from_str(&dismiss.payload).expect("JSON");
    assert_eq!(body, json!({ "token": TOKEN }));
    pane.send("closed", Some(dismiss.id), &json!({ "reason": "program" }));
    assert_eq!(joined(closer), CloseResult::Closed);
    // The program that closed its view is told once the terminal is its own again: it may print,
    // or run a shell, as soon as it is.
    modes_are_back(&pane);
    let Outcome::Closed(closed) = finished(handle) else {
        panic!("a view that closed");
    };
    assert_eq!(closed.by, EndedBy::Program);
    // The terminal forgot the view: there is no `bye` for it.
    while pane.read_some(Duration::from_millis(100)) {}
    assert!(!pane.text().contains("pencere;bye"), "{:?}", pane.text());
    assert!(pane.text().ends_with("\x1b[?1049l"), "{:?}", pane.text());
    modes_are_back(&pane);
    // Once `serve` has ended there is nothing to close.
    assert_eq!(control.close(), CloseResult::Unavailable);
}

#[test]
fn a_reopened_view_is_asked_for_with_a_new_hello_and_a_new_token_and_without_the_fence() {
    let _one = one_at_a_time();
    let mut pane = Pane::new();
    let control = ViewControl::new();
    let given = control.clone();
    let calls = Arc::new(AtomicU32::new(0));
    let counted = Arc::clone(&calls);
    let handle = serve_on(pane.terminal(), move |options| {
        options.control(given).call("count", move |_params, _call| {
            Ok(json!({ "n": counted.fetch_add(1, Ordering::SeqCst) + 1 }))
        })
    });
    shown(&mut pane);
    let reopener = {
        let control = control.clone();
        asking(move || control.reopen(None))
    };
    let dismiss = pane.expect("dismiss");
    pane.send("closed", Some(dismiss.id), &json!({ "reason": "program" }));
    // The pane is idle with the alternate screen as the program left it; the program asks again.
    let hello = pane.expect("hello");
    assert_eq!(
        pane.text().matches("\x1b[c").count(),
        1,
        "the fence is for the first hello only"
    );
    pane.welcome(hello.id, TOKEN_2, &web_views());
    let open = pane.expect("open");
    let body: Value = serde_json::from_str(&open.payload).expect("JSON");
    assert_eq!(body["token"], TOKEN_2);
    assert_eq!(
        pane.text().matches("\x1b[?1049h").count(),
        1,
        "the alternate screen stays on between the two views"
    );
    pane.send("need", Some(open.id), &json!({ "missing": [] }));
    assert_eq!(
        joined(reopener).expect("a reopening"),
        ReopenResult::Reopened
    );
    // The new view is served as the first was.
    pane.send(
        "msg",
        None,
        &json!({ "call": { "id": 1, "method": "count" } }),
    );
    let reply: Value = serde_json::from_str(&pane.expect("msg").payload).expect("JSON");
    assert_eq!(
        reply,
        json!({ "response": { "id": 1, "result": { "n": 1 } } })
    );
    // ⌃C ends the second view, with the second token.
    interrupt();
    let bye = pane.expect("bye");
    let body: Value = serde_json::from_str(&bye.payload).expect("JSON");
    assert_eq!(body, json!({ "token": TOKEN_2, "reason": "signal" }));
    pane.send("closed", Some(bye.id), &json!({ "reason": "program" }));
    let Outcome::Closed(closed) = finished(handle) else {
        panic!("a view that closed");
    };
    assert_eq!(closed.by, EndedBy::Signal(libc::SIGINT));
    modes_are_back(&pane);
}

#[test]
fn a_reopening_may_bring_other_files_and_other_kinds() {
    let _one = one_at_a_time();
    let mut pane = Pane::new();
    let control = ViewControl::new();
    let given = control.clone();
    let handle = serve_on(pane.terminal(), move |options| options.control(given));
    shown(&mut pane);
    let newer = Bundle::new(
        "index.html",
        [File::new("index.html", &b"<p>newer</p>"[..])],
    )
    .expect("a bundle");
    let reopener = {
        let control = control.clone();
        asking(move || control.reopen(Some(vec![View::web(newer)])))
    };
    let dismiss = pane.expect("dismiss");
    pane.send("closed", Some(dismiss.id), &json!({ "reason": "program" }));
    let hello = pane.expect("hello");
    pane.welcome(hello.id, TOKEN_2, &web_views());
    let open = pane.expect("open");
    let body: Value = serde_json::from_str(&open.payload).expect("JSON");
    // The manifest is the newer files', and only them.
    assert_eq!(body["bundle"]["files"].as_array().map(Vec::len), Some(1));
    assert_eq!(
        body["bundle"]["files"][0]["sha256"],
        digest_of(b"<p>newer</p>")
    );
    pane.send("need", Some(open.id), &json!({ "missing": [] }));
    assert_eq!(
        joined(reopener).expect("a reopening"),
        ReopenResult::Reopened
    );
    interrupt();
    let bye = pane.expect("bye");
    pane.send("closed", Some(bye.id), &json!({ "reason": "program" }));
    finished(handle);
}

#[test]
fn an_app_read_from_the_disk_is_shown_again_when_a_file_of_its_view_changes() {
    let _one = one_at_a_time();
    let root = std::env::temp_dir().join(format!("pencere-app-reload-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(root.join("view")).expect("a directory");
    std::fs::write(root.join("view/index.html"), "<p>first</p>").expect("a file");
    let mut pane = Pane::new();
    let terminal = pane.terminal();
    let app = pencere::App::dir(&root);
    let handle = std::thread::spawn(move || {
        pencere::serve(Options::new().app(app).program("test").terminal(terminal))
    });
    shown(&mut pane);
    // A save of the page: the view is closed and the new files are opened, the program running on.
    std::fs::write(root.join("view/index.html"), "<p>second</p>").expect("a file");
    let dismiss = pane.expect("dismiss");
    pane.send("closed", Some(dismiss.id), &json!({ "reason": "program" }));
    let hello = pane.expect("hello");
    pane.welcome(hello.id, TOKEN_2, &web_views());
    let open = pane.expect("open");
    let body: Value = serde_json::from_str(&open.payload).expect("JSON");
    assert_eq!(
        body["bundle"]["files"][0]["sha256"],
        digest_of(b"<p>second</p>")
    );
    pane.send("need", Some(open.id), &json!({ "missing": [] }));
    interrupt();
    let bye = pane.expect("bye");
    pane.send("closed", Some(bye.id), &json!({ "reason": "program" }));
    finished(handle);
    std::fs::remove_dir_all(root).expect("removed");
}

#[test]
fn a_terminal_without_dismiss_keeps_the_view_and_is_told_nothing() {
    let _one = one_at_a_time();
    let mut pane = Pane::new();
    let control = ViewControl::new();
    let given = control.clone();
    let handle = serve_on(pane.terminal(), move |options| options.control(given));
    let hello = pane.expect("hello");
    pane.send(
        "welcome",
        Some(hello.id),
        &json!({
            "version": 1,
            "token": TOKEN,
            "host": { "name": "test", "version": "0" },
            "features": [],
            "views": web_views(),
        }),
    );
    let open = pane.expect("open");
    pane.send("need", Some(open.id), &json!({ "missing": [] }));
    assert_eq!(control.close(), CloseResult::Unsupported);
    assert_eq!(
        control.reopen(None).expect("a reopening"),
        ReopenResult::Unsupported
    );
    assert!(
        pane.next_within(Duration::from_millis(200)).is_none(),
        "nothing is written to a terminal that would ignore it: {:?}",
        pane.text()
    );
    interrupt();
    let bye = pane.expect("bye");
    pane.send("closed", Some(bye.id), &json!({ "reason": "program" }));
    finished(handle);
}

#[test]
fn there_is_no_view_to_close_before_the_terminal_has_one_and_while_one_is_being_closed() {
    let _one = one_at_a_time();
    let mut pane = Pane::new();
    let control = ViewControl::new();
    // Not tied to a `serve` yet.
    assert_eq!(control.close(), CloseResult::Unavailable);
    let given = control.clone();
    let handle = serve_on(pane.terminal(), move |options| options.control(given));
    // Before the terminal has answered the `hello`.
    let hello = pane.expect("hello");
    assert_eq!(control.close(), CloseResult::Unavailable);
    pane.welcome(hello.id, TOKEN, &web_views());
    let open = pane.expect("open");
    pane.send("need", Some(open.id), &json!({ "missing": [] }));
    let closer = {
        let control = control.clone();
        asking(move || control.close())
    };
    let dismiss = pane.expect("dismiss");
    // A second ask while the first is under way.
    assert_eq!(control.close(), CloseResult::Unavailable);
    pane.send("closed", Some(dismiss.id), &json!({ "reason": "program" }));
    assert_eq!(joined(closer), CloseResult::Closed);
    finished(handle);
}

#[test]
fn a_terminal_that_does_not_answer_the_dismiss_is_given_up_on_with_a_bye() {
    let _one = one_at_a_time();
    let mut pane = Pane::new();
    let control = ViewControl::new();
    let given = control.clone();
    let handle = serve_on(pane.terminal(), move |options| {
        options
            .control(given)
            .reopen_timeout(Duration::from_millis(200))
            .bye_timeout(Duration::from_millis(150))
    });
    shown(&mut pane);
    let reopener = {
        let control = control.clone();
        asking(move || control.reopen(None))
    };
    let _dismiss = pane.expect("dismiss");
    // The terminal says nothing: the view it may still show gets a `bye`.
    let bye = pane.expect("bye");
    let body: Value = serde_json::from_str(&bye.payload).expect("JSON");
    assert_eq!(body, json!({ "token": TOKEN, "reason": "error" }));
    match joined(reopener).expect("a reopening") {
        ReopenResult::NoView(no_view) => assert_eq!(no_view.reason, NoViewReason::Timeout),
        other => panic!("no view: {other:?}"),
    }
    assert!(matches!(finished(handle), Outcome::NoView(_)));
    modes_are_back(&pane);
}

#[test]
fn a_reopening_that_the_terminal_does_not_answer_ends_serve_as_a_first_open_that_is_not() {
    let _one = one_at_a_time();
    let mut pane = Pane::new();
    let control = ViewControl::new();
    let given = control.clone();
    let seen = Arc::new(Mutex::new(None));
    let kept = Arc::clone(&seen);
    let handle = serve_on(pane.terminal(), move |options| {
        options
            .control(given)
            .reopen_timeout(Duration::from_millis(200))
            .fallback(move |no_view| {
                *kept.lock().expect("lock") = Some(no_view.reason);
            })
    });
    shown(&mut pane);
    let reopener = {
        let control = control.clone();
        asking(move || control.reopen(None))
    };
    let dismiss = pane.expect("dismiss");
    pane.send("closed", Some(dismiss.id), &json!({ "reason": "program" }));
    let _hello = pane.expect("hello");
    // Nobody answers the new hello.
    match joined(reopener).expect("a reopening") {
        ReopenResult::NoView(no_view) => assert_eq!(no_view.reason, NoViewReason::Timeout),
        other => panic!("no view: {other:?}"),
    }
    assert_eq!(no_view_of(finished(handle)).reason, NoViewReason::Timeout);
    assert_eq!(*seen.lock().expect("lock"), Some(NoViewReason::Timeout));
    modes_are_back(&pane);
}

#[test]
fn the_need_of_the_old_open_that_crosses_a_dismiss_does_not_stop_the_closing() {
    let _one = one_at_a_time();
    let mut pane = Pane::new();
    let control = ViewControl::new();
    let given = control.clone();
    let handle = serve_on(pane.terminal(), move |options| options.control(given));
    // The view is opened and the program closes it before the terminal has asked for its files.
    let (_, open) = pane.open_a_view(&web_views());
    let closer = {
        let control = control.clone();
        asking(move || control.close())
    };
    let dismiss = pane.expect("dismiss");
    // The `need` of the old open was on its way: it is not about a view the program still has.
    pane.send("need", Some(open.id), &json!({ "missing": [] }));
    pane.send("closed", Some(dismiss.id), &json!({ "reason": "program" }));
    assert_eq!(joined(closer), CloseResult::Closed);
    let Outcome::Closed(closed) = finished(handle) else {
        panic!("a view that closed");
    };
    assert_eq!(closed.by, EndedBy::Program);
    modes_are_back(&pane);
}

#[test]
fn a_terminal_that_asks_for_the_view_again_while_it_is_being_closed_ends_the_closing() {
    let _one = one_at_a_time();
    let mut pane = Pane::new();
    let control = ViewControl::new();
    let given = control.clone();
    let handle = serve_on(pane.terminal(), move |options| options.control(given));
    shown(&mut pane);
    let closer = {
        let control = control.clone();
        asking(move || control.close())
    };
    let _dismiss = pane.expect("dismiss");
    // The terminal came up again (§10.7) and asks for the view: that is the view now, and the
    // closing of the old one has nothing left to close.
    pane.send(
        "welcome",
        None,
        &json!({
            "version": 1,
            "token": TOKEN_2,
            "host": { "name": "test", "version": "0" },
            "features": ["dismiss"],
            "views": web_views(),
            "restart": true,
        }),
    );
    assert_eq!(joined(closer), CloseResult::Unavailable);
    let open = pane.expect("open");
    let body: Value = serde_json::from_str(&open.payload).expect("JSON");
    assert_eq!(body["token"], TOKEN_2);
    pane.send("need", Some(open.id), &json!({ "missing": [] }));
    interrupt();
    let bye = pane.expect("bye");
    pane.send("closed", Some(bye.id), &json!({ "reason": "program" }));
    finished(handle);
}

#[test]
fn a_terminal_that_asks_again_while_the_program_asks_for_another_view_is_given_the_new_view() {
    let _one = one_at_a_time();
    let mut pane = Pane::new();
    let control = ViewControl::new();
    let given = control.clone();
    let handle = serve_on(pane.terminal(), move |options| options.control(given));
    shown(&mut pane);
    let reopener = {
        let control = control.clone();
        asking(move || control.reopen(None))
    };
    let dismiss = pane.expect("dismiss");
    pane.send("closed", Some(dismiss.id), &json!({ "reason": "program" }));
    let _hello = pane.expect("hello");
    // The terminal never answers the `hello`: it comes up again and asks for the view itself.
    pane.send(
        "welcome",
        None,
        &json!({
            "version": 1,
            "token": TOKEN_2,
            "host": { "name": "test", "version": "0" },
            "features": ["dismiss"],
            "views": web_views(),
            "restart": true,
        }),
    );
    let open = pane.expect("open");
    pane.send("need", Some(open.id), &json!({ "missing": [] }));
    interrupt();
    let bye = pane.expect("bye");
    pane.send("closed", Some(bye.id), &json!({ "reason": "program" }));
    finished(handle);
    // The reopening was overtaken: it is told there was nothing to do.
    assert_eq!(
        joined(reopener).expect("a reopening"),
        ReopenResult::Unavailable
    );
}

#[test]
fn a_terminal_that_takes_the_new_open_and_says_nothing_more_is_given_up_on() {
    let _one = one_at_a_time();
    let mut pane = Pane::new();
    let control = ViewControl::new();
    let given = control.clone();
    let handle = serve_on(pane.terminal(), move |options| {
        options
            .control(given)
            .reopen_timeout(Duration::from_millis(200))
            .bye_timeout(Duration::from_millis(150))
    });
    shown(&mut pane);
    let reopener = {
        let control = control.clone();
        asking(move || control.reopen(None))
    };
    let dismiss = pane.expect("dismiss");
    pane.send("closed", Some(dismiss.id), &json!({ "reason": "program" }));
    let hello = pane.expect("hello");
    pane.welcome(hello.id, TOKEN_2, &web_views());
    let _open = pane.expect("open");
    // Neither a `need` nor a `closed`: the program leaves, with a `bye` for the view it asked for.
    let bye = pane.expect("bye");
    let body: Value = serde_json::from_str(&bye.payload).expect("JSON");
    assert_eq!(body, json!({ "token": TOKEN_2, "reason": "error" }));
    match joined(reopener).expect("a reopening") {
        ReopenResult::NoView(no_view) => assert_eq!(no_view.reason, NoViewReason::Timeout),
        other => panic!("no view: {other:?}"),
    }
    assert!(matches!(finished(handle), Outcome::NoView(_)));
    modes_are_back(&pane);
}
