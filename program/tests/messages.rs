//! The six messages between the view and the program's handlers (specification §9), each scenario
//! run twice: through a terminal, `serve` on a pty with the test the terminal, and in the same
//! process, a `Conversation` with the test the view. The two are served by the same code, and these
//! say they behave alike. Then what only a conversation has: the requests of the program's control
//! as what it says, and the pace of its reader.

// A test fails by panicking, and the helpers here are the test's.
#![allow(clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use std::os::unix::process::ExitStatusExt;
use std::process::{Command, ExitStatus};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use pencere::{
    CloseResult, Conversation, Error, FileError, HandOffResult, Kind, LogLevel, Options,
    ReopenResult, Said, Take, TakeKind, View, ViewControl, ViewError,
};
use pencere_wire::messages::MAX_BYTES;
use serde_json::{Value, json};

mod common;

use common::*;

fn call(id: u64, method: &str, params: &Value) -> Value {
    json!({ "call": { "id": id, "method": method, "params": params } })
}

// ---- calls ------------------------------------------------------------------------------

fn a_call_is_answered_with_its_result_its_error_nothing_or_not_found<S: Side>() {
    let mut view = S::start(|options| {
        options
            .call("stop", |params, _call| match params["id"].as_str() {
                Some(id) => Ok(json!({ "stopped": id })),
                None => Err(ViewError::with_message("bad-params", "which one?")),
            })
            .call("nothing", |_params, _call| Ok(()))
    });
    view.send(&call(1, "stop", &json!({ "id": "web" })));
    assert_eq!(
        view.said(),
        json!({ "response": { "id": 1, "result": { "stopped": "web" } } })
    );
    view.send(&call(2, "stop", &json!(null)));
    assert_eq!(
        view.said(),
        json!({ "response": { "id": 2, "error": { "code": "bad-params", "message": "which one?" } } })
    );
    view.send(&call(3, "nothing", &json!(null)));
    assert_eq!(
        view.said(),
        json!({ "response": { "id": 3, "result": {} } })
    );
    view.send(&call(4, "nobody", &json!(null)));
    assert_eq!(view.said()["response"]["error"]["code"], "not-found");
    // What is not a message of the view is left, and the next one is answered.
    view.send(&json!({ "response": { "id": 5, "result": {} } }));
    view.send(&json!({ "call": { "id": 0, "method": "nothing" } }));
    view.send(&call(6, "nothing", &json!(null)));
    assert_eq!(
        view.said(),
        json!({ "response": { "id": 6, "result": {} } })
    );
    view.end();
}

fn a_call_that_takes_a_while_reports_its_progress_and_stops_when_it_is_cancelled<S: Side>() {
    let stopped = Arc::new(AtomicBool::new(false));
    let flag = Arc::clone(&stopped);
    let mut view = S::start(move |options| {
        options.call("slow", move |_params, call| {
            for step in 1..=100 {
                if call.sleep(Duration::from_millis(20)) {
                    flag.store(true, Ordering::SeqCst);
                    return Ok(json!(null));
                }
                call.progress(f64::from(step), Some(100.0), Some("step"));
            }
            Ok(json!({ "done": true }))
        })
    });
    view.send(&call(1, "slow", &json!(null)));
    let progress = view.said();
    assert_eq!(progress["progress"]["id"], 1);
    assert_eq!(progress["progress"]["total"], 100.0);
    assert_eq!(progress["progress"]["note"], "step");
    view.send(&json!({ "cancel": { "id": 1 } }));
    wait_for("the handler to be told", || stopped.load(Ordering::SeqCst));
    // What the handler returned after the cancel is not an answer; progress that was on its way
    // may still come.
    std::thread::sleep(Duration::from_millis(100));
    while !view.says_nothing_for(Duration::from_millis(100)) {
        let message = view.said();
        assert!(message.get("response").is_none(), "{message}");
    }
    view.end();
}

fn a_handler_that_panics_is_an_internal_error_of_its_call_and_nothing_more<S: Side>() {
    let mut view = S::start(|options| {
        options
            .call("boom", |_params, _call| -> Result<Value, ViewError> {
                panic!("the container is gone")
            })
            .call("fine", |_params, _call| Ok(json!({ "ok": true })))
    });
    view.send(&call(1, "boom", &json!(null)));
    let reply = view.said();
    assert_eq!(reply["response"]["error"]["code"], "internal");
    assert_eq!(
        reply["response"]["error"]["message"],
        "the container is gone"
    );
    view.send(&call(2, "fine", &json!(null)));
    assert_eq!(
        view.said(),
        json!({ "response": { "id": 2, "result": { "ok": true } } })
    );
    assert!(!view.screen().contains("panicked"), "{:?}", view.screen());
    view.end();
}

fn a_result_over_the_limit_of_a_message_is_an_error_not_a_hang<S: Side>() {
    let mut view = S::start(|options| {
        options.call("big", |_params, _call| {
            Ok(json!({ "text": "x".repeat(2 << 20) }))
        })
    });
    view.send(&call(1, "big", &json!(null)));
    assert_eq!(view.said()["response"]["error"]["code"], "message-too-long");
    view.end();
}

fn the_limit_of_a_message_is_counted_before_the_wire_escapes_it_in_both_directions<S: Side>() {
    let mut view = S::start(|options| options.call("echo", |params, _call| Ok(params)));
    // 200 000 characters of two bytes are 400 000 as the view says them and 1 200 000 as the wire
    // carries them: under the limit of a message, and over it as the wire has it. The call is
    // read, and the answer, which is as long, is said.
    let text = "\u{e9}".repeat(200_000);
    view.send(&call(1, "echo", &json!({ "text": text })));
    assert_eq!(view.said()["response"]["result"]["text"], text.as_str());
    // One that is over the limit as the view said it is not read at all.
    view.send(&call(2, "echo", &json!({ "text": "x".repeat(1_100_000) })));
    view.send(&call(3, "echo", &json!(null)));
    assert_eq!(view.said()["response"]["id"], 3);
    view.end();
}

fn the_answer_to_a_call_of_a_view_that_is_gone_is_not_the_next_views_answer_of_the_same_id<
    S: Side,
>() {
    // A handler that does not look at `is_cancelled`, held until the test lets it answer.
    let released: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));
    let gate = Arc::clone(&released);
    let mut view = S::start(move |options| {
        options.call("hold", move |params, _call| {
            let who = params["who"].as_str().unwrap_or("").to_owned();
            while !gate.lock().expect("the gate").contains(&who) {
                std::thread::sleep(Duration::from_millis(5));
            }
            Ok(json!({ "from": who }))
        })
    });
    view.send(&call(1, "hold", &json!({ "who": "old" })));
    view.reopened();
    // The new view numbers its calls from 1 again, and the old view's call is still being
    // answered.
    view.send(&call(1, "hold", &json!({ "who": "new" })));
    released.lock().expect("the gate").push("old".into());
    std::thread::sleep(Duration::from_millis(100));
    released.lock().expect("the gate").push("new".into());
    assert_eq!(
        view.said(),
        json!({ "response": { "id": 1, "result": { "from": "new" } } })
    );
    view.end();
}

// ---- subscriptions ----------------------------------------------------------------------

fn a_subscription_pushes_until_it_is_cancelled_and_its_cleanup_runs<S: Side>() {
    let topic_ended = Arc::new(AtomicBool::new(false));
    let ended = Arc::clone(&topic_ended);
    let mut view = S::start(move |options| {
        options.topic("ticks", move |_params, subscription| {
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
    view.send(&json!({ "subscribe": { "id": 1, "topic": "ticks" } }));
    for n in 1..=2 {
        assert_eq!(
            view.said(),
            json!({ "push": { "id": 1, "value": { "n": n } } })
        );
    }
    view.send(&json!({ "cancel": { "id": 1 } }));
    wait_for("the cleanup of the topic", || {
        topic_ended.load(Ordering::SeqCst)
    });
    // One nobody serves is answered at once; the pushes that were on their way when the view
    // cancelled are not said after it.
    view.send(&json!({ "subscribe": { "id": 2, "topic": "nobody" } }));
    loop {
        let message = view.said();
        if message["response"]["id"] == 2 {
            assert_eq!(message["response"]["error"]["code"], "not-found");
            break;
        }
        assert_eq!(message["push"]["id"], 1, "{message}");
    }
    assert!(view.says_nothing_for(Duration::from_millis(100)));
    view.end();
}

fn a_topic_whose_handler_fails_ends_the_subscription_with_its_error<S: Side>() {
    let mut view = S::start(|options| {
        options.topic("broken", |_params, _subscription| {
            Err(ViewError::with_message("unavailable", "no daemon"))
        })
    });
    view.send(&json!({ "subscribe": { "id": 1, "topic": "broken" } }));
    assert_eq!(
        view.said(),
        json!({ "response": { "id": 1, "error": { "code": "unavailable", "message": "no daemon" } } })
    );
    view.end();
}

// ---- what the terminal hands the program to take ----------------------------------------

fn what_the_terminal_hands_the_program_is_pushed_to_the_view_that_listens_and_kept_for_the_first<
    S: Side,
>() {
    let listed = json!({ "subscribe": { "id": 1, "topic": "pencere.take" } });
    let mut view = S::start(|options| options.takes(&[TakeKind::Url, TakeKind::File]));
    let page = Take::Url("http://localhost:3000/".into());
    let notes = Take::File {
        path: "/home/alice/notes.txt".into(),
        line: Some(12),
        column: Some(3),
    };
    // Before the view has listened it is kept, and the first subscription is told of it at once.
    view.take(&page);
    view.send(&listed);
    assert_eq!(
        view.said(),
        json!({ "push": { "id": 1, "value": { "url": "http://localhost:3000/" } } })
    );
    // From then on each one is pushed, with what the terminal wrote of it, to every subscription.
    view.send(&json!({ "subscribe": { "id": 2, "topic": "pencere.take" } }));
    view.take(&notes);
    let mut told = [view.said(), view.said()];
    told.sort_by_key(|message| message["push"]["id"].as_u64());
    let value = json!({ "file": "/home/alice/notes.txt", "line": 12, "column": 3 });
    assert_eq!(
        told,
        [
            json!({ "push": { "id": 1, "value": value } }),
            json!({ "push": { "id": 2, "value": value } })
        ]
    );
    // A kind the program did not say it takes is not told, and a subscription that is cancelled
    // hears no more.
    view.take(&Take::Folder("/home/alice".into()));
    view.send(&json!({ "cancel": { "id": 1 } }));
    view.take(&page);
    assert_eq!(
        view.said(),
        json!({ "push": { "id": 2, "value": { "url": "http://localhost:3000/" } } })
    );
    assert!(view.says_nothing_for(Duration::from_millis(100)));
    view.end();
}

fn only_the_last_eight_takes_wait_for_a_view_that_does_not_listen<S: Side>() {
    let mut view = S::start(|options| options.takes(&[TakeKind::Folder]));
    for n in 1..=10 {
        view.take(&Take::Folder(format!("/srv/{n}")));
    }
    view.send(&json!({ "subscribe": { "id": 1, "topic": "pencere.take" } }));
    for n in 3..=10 {
        assert_eq!(
            view.said(),
            json!({ "push": { "id": 1, "value": { "folder": format!("/srv/{n}") } } })
        );
    }
    assert!(view.says_nothing_for(Duration::from_millis(100)));
    view.end();
}

fn a_program_that_takes_nothing_has_no_topic_for_it<S: Side>() {
    let mut view = S::start(|options| options);
    view.take(&Take::Url("http://localhost:3000/".into()));
    view.send(&json!({ "subscribe": { "id": 1, "topic": "pencere.take" } }));
    let message = view.said();
    assert_eq!(message["response"]["id"], 1);
    assert_eq!(message["response"]["error"]["code"], "not-found");
    assert!(view.says_nothing_for(Duration::from_millis(100)));
    view.end();
}

crate::both_ways!(
    what_the_terminal_hands_the_program_is_pushed_to_the_view_that_listens_and_kept_for_the_first,
    only_the_last_eight_takes_wait_for_a_view_that_does_not_listen,
    a_program_that_takes_nothing_has_no_topic_for_it,
);

crate::both_ways!(
    a_call_is_answered_with_its_result_its_error_nothing_or_not_found,
    a_call_that_takes_a_while_reports_its_progress_and_stops_when_it_is_cancelled,
    a_handler_that_panics_is_an_internal_error_of_its_call_and_nothing_more,
    a_result_over_the_limit_of_a_message_is_an_error_not_a_hang,
    the_limit_of_a_message_is_counted_before_the_wire_escapes_it_in_both_directions,
    the_answer_to_a_call_of_a_view_that_is_gone_is_not_the_next_views_answer_of_the_same_id,
    a_subscription_pushes_until_it_is_cancelled_and_its_cleanup_runs,
    a_topic_whose_handler_fails_ends_the_subscription_with_its_error,
);

/// The lines a program's `log` sink was given, as the scenarios read them.
type Lines = Arc<Mutex<Vec<(LogLevel, String)>>>;

fn a_line_of_the_views_log_reaches_the_sink_and_is_answered_with_nothing<S: Side>() {
    let lines = Lines::default();
    let kept = Arc::clone(&lines);
    let mut view = S::start(move |options| {
        options.log(move |level, text| {
            kept.lock().expect("lines").push((level, text.to_owned()));
        })
    });
    let said = |view: &mut S, id: u64, params: Value| {
        view.send(&call(id, "pencere.log", &params));
        assert_eq!(
            view.said(),
            json!({ "response": { "id": id, "result": {} } }),
            "{params}"
        );
    };
    said(&mut view, 1, json!({ "text": "ready", "level": "warn" }));
    said(&mut view, 2, json!({ "text": "no level" }));
    said(
        &mut view,
        3,
        json!({ "text": "a level it does not know", "level": "loud" }),
    );
    said(&mut view, 4, json!({ "text": "two\nlines\tand a tab" }));
    // A view is untrusted: what it says cannot act on a terminal that shows the log.
    said(
        &mut view,
        5,
        json!({ "text": "\u{1b}[31mred\u{1b}[0m\r\u{7f}" }),
    );
    // No text, or text that is not a string, is a line left out and a call answered all the same.
    said(&mut view, 6, json!({ "level": "warn" }));
    said(&mut view, 7, json!({ "text": 3 }));
    said(&mut view, 8, json!(null));
    assert_eq!(
        *lines.lock().expect("lines"),
        vec![
            (LogLevel::Warn, "ready".to_owned()),
            (LogLevel::Info, "no level".to_owned()),
            (LogLevel::Info, "a level it does not know".to_owned()),
            (LogLevel::Info, "two\nlines\tand a tab".to_owned()),
            (LogLevel::Info, "\\x1b[31mred\\x1b[0m\\x0d\\x7f".to_owned()),
        ]
    );
    // It is a call like another: the number is free again as soon as it is answered.
    said(&mut view, 1, json!({ "text": "again" }));
    view.end();
}

fn a_view_is_answered_when_the_program_has_no_place_for_its_log<S: Side>() {
    let mut view = S::start(|options| options);
    view.send(&call(
        1,
        "pencere.log",
        &json!({ "text": "nobody reads it" }),
    ));
    assert_eq!(
        view.said(),
        json!({ "response": { "id": 1, "result": {} } })
    );
    view.end();
}

fn a_reserved_name_is_not_found_when_the_library_has_nothing_at_it<S: Side>() {
    let mut view = S::start(|options| options);
    view.send(&call(1, "pencere.nothing", &json!({})));
    assert_eq!(view.said()["response"]["error"]["code"], "not-found");
    view.send(&json!({ "subscribe": { "id": 2, "topic": "pencere.nothing" } }));
    assert_eq!(view.said()["response"]["error"]["code"], "not-found");
    view.end();
}

fn what_a_page_leaves_is_given_back_to_the_view_that_asks_for_it<S: Side>() {
    let mut view = S::start(|options| options);
    let said = |view: &mut S, id: u64, method: &str, params: Value| {
        view.send(&call(id, method, &params));
        view.said()
    };
    let refused = |answer: &Value, id: u64, code: &str| {
        assert_eq!(answer["response"]["id"], id, "{answer}");
        assert_eq!(answer["response"]["error"]["code"], code, "{answer}");
    };

    // A view that has not asked for what was left cannot leave a value.
    let answer = said(&mut view, 1, "pencere.keep", json!({ "value": 1 }));
    refused(&answer, 1, "not-read");
    // Nothing was left: the answer says `null`, and params it does not know are no matter.
    let answer = said(&mut view, 2, "pencere.kept", json!({ "unknown": true }));
    assert_eq!(
        answer,
        json!({ "response": { "id": 2, "result": { "value": null } } })
    );
    let answer = said(
        &mut view,
        3,
        "pencere.keep",
        json!({ "value": { "tab": 2 } }),
    );
    assert_eq!(answer, json!({ "response": { "id": 3, "result": {} } }));
    let answer = said(&mut view, 4, "pencere.kept", json!(null));
    assert_eq!(
        answer,
        json!({ "response": { "id": 4, "result": { "value": { "tab": 2 } } } })
    );

    // Params with no `value` are refused and what was left stays; `null` is a value.
    for (id, params) in [
        (5, json!(null)),
        (6, json!({})),
        (7, json!([1])),
        (8, json!({ "val": 1 })),
    ] {
        let answer = said(&mut view, id, "pencere.keep", params);
        refused(&answer, id, "bad-params");
    }
    let answer = said(&mut view, 9, "pencere.kept", json!({}));
    assert_eq!(
        answer["response"]["result"],
        json!({ "value": { "tab": 2 } })
    );
    let answer = said(&mut view, 10, "pencere.keep", json!({ "value": null }));
    assert_eq!(answer["response"]["result"], json!({}));
    let answer = said(&mut view, 11, "pencere.kept", json!(null));
    assert_eq!(answer["response"]["result"], json!({ "value": null }));
    let answer = said(
        &mut view,
        12,
        "pencere.keep",
        json!({ "value": [1, "two", { "three": 3 }] }),
    );
    assert_eq!(answer["response"]["result"], json!({}));

    // The view ends and another is shown: what was left is still there, and the new view has to
    // ask for it before it may leave a value.
    view.reopened();
    let answer = said(
        &mut view,
        1,
        "pencere.keep",
        json!({ "value": "too early" }),
    );
    refused(&answer, 1, "not-read");
    let answer = said(&mut view, 2, "pencere.kept", json!(null));
    assert_eq!(
        answer,
        json!({ "response": { "id": 2, "result": { "value": [1, "two", { "three": 3 }] } } })
    );
    view.end();
}

fn a_value_the_answer_cannot_carry_is_refused_and_the_one_before_stays<S: Side>() {
    let mut view = S::start(|options| options);
    let said = |view: &mut S, id: u64, method: &str, params: Value| {
        view.send(&call(id, method, &params));
        view.said()
    };
    said(&mut view, 1, "pencere.kept", json!(null));
    said(&mut view, 2, "pencere.keep", json!({ "value": "before" }));

    // The widest answer is the one with `failed`, and with the greatest `id` a view can use: a text
    // one byte over what it can carry is asked in a request that is within a message's limit itself.
    let answer_of = |text: &str| {
        json!({ "response": { "id": 9_007_199_254_740_991_u64, "result": { "value": text, "failed": true } } })
            .to_string()
            .len()
    };
    let room = MAX_BYTES - answer_of("");
    let over = "x".repeat(room + 1);
    assert!(
        call(3, "pencere.keep", &json!({ "value": over }))
            .to_string()
            .len()
            <= MAX_BYTES
    );
    let answer = said(&mut view, 3, "pencere.keep", json!({ "value": over }));
    assert_eq!(
        answer["response"]["error"]["code"], "message-too-long",
        "{answer}"
    );
    let answer = said(&mut view, 4, "pencere.kept", json!(null));
    assert_eq!(answer["response"]["result"], json!({ "value": "before" }));

    // One byte less is left, and given back.
    let fits = "x".repeat(room);
    let answer = said(&mut view, 5, "pencere.keep", json!({ "value": fits }));
    assert_eq!(answer["response"]["result"], json!({}));
    let answer = said(&mut view, 6, "pencere.kept", json!(null));
    assert_eq!(
        answer["response"]["result"]["value"].as_str().map(str::len),
        Some(room)
    );
    view.end();
}

fn a_value_is_measured_by_the_bytes_the_wire_counts_not_by_its_characters_or_its_escapes<
    S: Side,
>() {
    let mut view = S::start(|options| options);
    let said = |view: &mut S, id: u64, method: &str, params: Value| {
        view.send(&call(id, method, &params));
        view.said()
    };
    said(&mut view, 1, "pencere.kept", json!(null));
    // é is 2 bytes, an emoji 4, a quote and a line break 1 each once their escapes are undone, and
    // DEL 1: nine bytes a unit. The library of the TypeScript half counts the same unit.
    let unit = "é😀\"\n\u{7f}";
    let room = MAX_BYTES
        - json!({ "response": { "id": 9_007_199_254_740_991_u64, "result": { "failed": true, "value": "" } } })
            .to_string()
            .len();
    let wide = |extra: usize| format!("{}{}", unit.repeat(room / 9), "x".repeat(room % 9 + extra));
    let answer = said(&mut view, 2, "pencere.keep", json!({ "value": wide(1) }));
    assert_eq!(
        answer["response"]["error"]["code"], "message-too-long",
        "{answer}"
    );
    let answer = said(&mut view, 3, "pencere.keep", json!({ "value": wide(0) }));
    assert_eq!(answer["response"]["result"], json!({}), "{answer}");
    let answer = said(&mut view, 4, "pencere.kept", json!(null));
    assert_eq!(
        answer["response"]["result"]["value"].as_str(),
        Some(wide(0).as_str())
    );
    view.end();
}

crate::both_ways!(
    a_line_of_the_views_log_reaches_the_sink_and_is_answered_with_nothing,
    a_view_is_answered_when_the_program_has_no_place_for_its_log,
    a_reserved_name_is_not_found_when_the_library_has_nothing_at_it,
    what_a_page_leaves_is_given_back_to_the_view_that_asks_for_it,
    a_value_is_measured_by_the_bytes_the_wire_counts_not_by_its_characters_or_its_escapes,
    a_value_the_answer_cannot_carry_is_refused_and_the_one_before_stays,
);

#[test]
fn what_a_page_leaves_is_asked_and_answered_in_the_bytes_of_the_fixtures() {
    let Some(kept) = fixture_payload("to-program/msg-call-kept.frame") else {
        return;
    };
    let keep = fixture_payload("to-program/msg-call-keep.frame").expect("a fixture");
    let mut conversation = Conversation::new(Options::new());
    let mut said = |payload: &str| -> String {
        assert!(conversation.send(payload));
        match conversation.receive(WITHIN) {
            Some(Said::Message(answer)) => answer,
            other => panic!("an answer: {other:?}"),
        }
    };
    assert_eq!(
        said(&kept),
        r#"{"response":{"id":1,"result":{"value":null}}}"#
    );
    assert_eq!(
        said(&keep),
        fixture_payload("to-host/msg-keep-done.frame").expect("a fixture")
    );
    assert_eq!(
        said(&kept),
        fixture_payload("to-host/msg-kept.frame").expect("a fixture")
    );
}

#[test]
fn a_program_that_gives_a_method_or_a_topic_a_reserved_name_is_refused_by_serve() {
    for (calls, topics) in [
        (&["pencere.log"][..], &[][..]),
        (&["pencere.other"], &[]),
        (&[], &["pencere.stats"]),
    ] {
        let pane = Pane::new();
        let handle = serve_on(pane.terminal(), move |mut options| {
            for name in calls {
                options = options.call(*name, |_params, _call| Ok(()));
            }
            for name in topics {
                options = options.topic(*name, |_params, _subscription| Ok(()));
            }
            options
        });
        let refused = handle
            .join()
            .expect("serve does not panic")
            .expect_err("serve is refused");
        let Error::Options(why) = refused else {
            panic!("an error of the options, not {refused:?}");
        };
        assert!(why.contains("pencere."), "{why}");
        assert!(
            why.contains(calls.first().or(topics.first()).expect("a name")),
            "{why}"
        );
    }
}

#[test]
fn a_conversation_never_asks_a_handler_for_a_reserved_name() {
    let asked = Arc::new(AtomicBool::new(false));
    let (call_asked, topic_asked) = (Arc::clone(&asked), Arc::clone(&asked));
    let mut conversation = Conversation::new(
        Options::new()
            .call("pencere.log", move |_params, _call| {
                call_asked.store(true, Ordering::SeqCst);
                Ok(json!({ "mine": true }))
            })
            .topic("pencere.stats", move |_params, _subscription| {
                topic_asked.store(true, Ordering::SeqCst);
                Ok(())
            }),
    );
    conversation.send(&call(1, "pencere.log", &json!({ "text": "x" })).to_string());
    let Some(Said::Message(answer)) = conversation.receive(Duration::from_secs(5)) else {
        panic!("an answer");
    };
    assert_eq!(answer, r#"{"response":{"id":1,"result":{}}}"#);
    conversation.send(&json!({ "subscribe": { "id": 2, "topic": "pencere.stats" } }).to_string());
    let Some(Said::Message(answer)) = conversation.receive(Duration::from_secs(5)) else {
        panic!("an answer");
    };
    assert!(answer.contains("not-found"), "{answer}");
    assert!(!asked.load(Ordering::SeqCst));
}

// ---- what only a conversation has ------------------------------------------------------------

#[test]
fn a_terminal_that_starts_the_view_again_ends_what_it_asked_and_leaves_what_the_page_left() {
    let (call_stopped, topic_ended) = (
        Arc::new(AtomicBool::new(false)),
        Arc::new(AtomicBool::new(false)),
    );
    let (stopped, ended) = (Arc::clone(&call_stopped), Arc::clone(&topic_ended));
    let mut conversation = Conversation::new(
        Options::new()
            .call("slow", move |_params, call| {
                while !call.sleep(Duration::from_millis(10)) {}
                stopped.store(true, Ordering::SeqCst);
                Ok(json!(null))
            })
            .topic("ticks", move |_params, subscription| {
                let ended = Arc::clone(&ended);
                subscription.on_end(move || ended.store(true, Ordering::SeqCst));
                Ok(())
            }),
    );
    let ask = |conversation: &mut Conversation, message: Value| -> Value {
        assert!(conversation.send(&message.to_string()));
        match conversation.receive(Duration::from_secs(5)) {
            Some(Said::Message(answer)) => serde_json::from_str(&answer).expect("JSON"),
            other => panic!("an answer: {other:?}"),
        }
    };
    ask(&mut conversation, call(1, "pencere.kept", &json!(null)));
    ask(
        &mut conversation,
        call(2, "pencere.keep", &json!({ "value": { "tab": 2 } })),
    );
    assert!(conversation.send(&call(3, "slow", &json!(null)).to_string()));
    conversation.send(&json!({ "subscribe": { "id": 4, "topic": "ticks" } }).to_string());

    // The terminal starts the view again: what it asked is over.
    assert!(conversation.restart());
    wait_for("the call to be told", || {
        call_stopped.load(Ordering::SeqCst)
    });
    wait_for("the topic to end", || topic_ended.load(Ordering::SeqCst));
    // What the handler returned after is not the next view's answer, which numbers from 1 again.
    assert!(
        conversation
            .receive(Duration::from_millis(100))
            .is_none_or(|said| !matches!(said, Said::Message(_)))
    );

    // The next view has to ask, is given what was left, and is not told `failed`.
    let answer = ask(
        &mut conversation,
        call(1, "pencere.keep", &json!({ "value": "too early" })),
    );
    assert_eq!(answer["response"]["error"]["code"], "not-read");
    let answer = ask(&mut conversation, call(2, "pencere.kept", &json!(null)));
    assert_eq!(
        answer["response"]["result"],
        json!({ "value": { "tab": 2 } })
    );

    // The page failed and the program shows it again: that view is told, and the one after is not.
    assert!(conversation.restart_after_failure());
    let answer = ask(&mut conversation, call(1, "pencere.kept", &json!(null)));
    assert_eq!(
        answer["response"]["result"],
        json!({ "failed": true, "value": { "tab": 2 } })
    );
    assert!(conversation.restart());
    let answer = ask(&mut conversation, call(1, "pencere.kept", &json!(null)));
    assert_eq!(
        answer["response"]["result"],
        json!({ "value": { "tab": 2 } })
    );
}

#[test]
fn a_closing_the_program_asked_for_is_not_a_view_the_terminal_starts_again() {
    let control = ViewControl::new();
    let mut conversation = Conversation::new(Options::new().control(control.clone()));
    let closer = {
        let control = control.clone();
        asking(move || control.close())
    };
    // The request is on its way to the conversation, which has not looked at it yet.
    std::thread::sleep(Duration::from_millis(100));
    assert!(!conversation.restart());
    assert!(matches!(conversation.receive(WITHIN), Some(Said::Closed)));
    assert_eq!(joined(closer), CloseResult::Closed);
    assert!(!conversation.restart_after_failure());
}

#[test]
fn what_the_program_said_to_a_view_the_terminal_starts_again_does_not_reach_the_next_one() {
    let control = ViewControl::new();
    let mut conversation = Conversation::new(Options::new().control(control.clone()));
    // A file attached, a showing anew and a piece asked for, none of them taken by the holder yet.
    let attacher = {
        let control = control.clone();
        asking(move || control.attach(b"bytes".to_vec()))
    };
    let reader = {
        let control = control.clone();
        asking(move || control.read("h1", 0, 8))
    };
    let page = pencere::Bundle::single("page.lua", &b"return {}"[..]).expect("a bundle");
    let reopener = {
        let control = control.clone();
        asking(move || control.reopen(Some(vec![View::new(Kind::Lua, &["0.1"], page)])))
    };
    std::thread::sleep(Duration::from_millis(100));
    assert!(conversation.restart());
    // They are the old view's: none is said, and the program is told as a view that is over tells it.
    assert!(conversation.receive(Duration::from_millis(100)).is_none());
    assert!(matches!(joined(attacher), Err(FileError::Unsupported)));
    assert!(matches!(joined(reader), Err(FileError::Unsupported)));
    assert_eq!(
        joined(reopener).expect("a reopening"),
        ReopenResult::Reopened
    );
    // The next view is heard.
    assert!(conversation.send(&call(1, "pencere.kept", &json!(null)).to_string()));
    assert!(matches!(
        conversation.receive(WITHIN),
        Some(Said::Message(_))
    ));
}

#[test]
fn a_conversation_can_be_handed_to_another_thread() {
    fn sendable<T: Send>() {}
    sendable::<Conversation>();
}

#[test]
fn the_programs_closing_and_reopening_are_said_and_answered_at_once() {
    let control = ViewControl::new();
    let mut conversation = Conversation::new(
        Options::new()
            .control(control.clone())
            .call("ping", |_params, _call| Ok(json!("pong"))),
    );
    let page = pencere::Bundle::single("page.lua", &b"return {}"[..]).expect("a bundle");
    let reopener = {
        let control = control.clone();
        asking(move || control.reopen(Some(vec![View::new(Kind::Lua, &["0.1"], page)])))
    };
    match conversation.receive(WITHIN) {
        Some(Said::Reopened(Some(views))) => assert_eq!(views.len(), 1),
        other => panic!("the view shown again, with its kinds: {other:?}"),
    }
    assert_eq!(
        joined(reopener).expect("a reopening"),
        ReopenResult::Reopened
    );
    // The view shown again is heard.
    assert!(conversation.send(&call(1, "ping", &json!(null)).to_string()));
    assert!(matches!(
        conversation.receive(WITHIN),
        Some(Said::Message(_))
    ));
    let closer = {
        let control = control.clone();
        asking(move || control.close())
    };
    assert!(matches!(conversation.receive(WITHIN), Some(Said::Closed)));
    assert_eq!(joined(closer), CloseResult::Closed);
    // There is no view any more: nothing is heard, and there is nothing to close.
    assert!(!conversation.send(&call(2, "ping", &json!(null)).to_string()));
    assert!(conversation.receive(Duration::from_millis(100)).is_none());
    assert_eq!(control.close(), CloseResult::Unavailable);
    // Nor is there a view for a terminal to start again.
    assert!(!conversation.restart());
    assert!(!conversation.restart_after_failure());
}

/// A conversation whose handler `attach` attaches the bytes it is given and answers with how that went:
/// the name of the file, or the error.
fn attaching(control: &ViewControl) -> Conversation {
    let attaching = control.clone();
    Conversation::new(Options::new().control(control.clone()).call(
        "attach",
        move |params, _call| {
            let bytes = params["bytes"].as_str().unwrap_or("").as_bytes().to_vec();
            Ok(json!(match attaching.attach(bytes) {
                Ok(name) => name,
                Err(why) => format!("error: {why:?}"),
            }))
        },
    ))
}

#[test]
fn a_file_the_program_attaches_is_said_before_the_message_that_names_it_and_is_the_holders_to_hold()
{
    let control = ViewControl::new();
    let mut conversation = attaching(&control);
    assert!(conversation.send(&call(1, "attach", &json!({ "bytes": "hello" })).to_string()));
    // The program waits for the holder: what names the file is not said before it holds it.
    let Some(Said::Attached(attached)) = conversation.receive(WITHIN) else {
        panic!("the file said first");
    };
    let [(name, bytes)] = attached.files() else {
        panic!("one file: {:?}", attached.files());
    };
    assert!(
        name.starts_with("sha256:") && name.len() == "sha256:".len() + 64,
        "{name}"
    );
    assert_eq!(&bytes[..], b"hello");
    let name = name.clone();
    assert!(conversation.receive(Duration::from_millis(100)).is_none());
    attached.held();
    let Some(Said::Message(answer)) = conversation.receive(WITHIN) else {
        panic!("the answer that names the file");
    };
    assert!(answer.contains(&name), "{answer}");
    // Letting it go is said by its name.
    control.detach(&name);
    match conversation.receive(WITHIN) {
        Some(Said::Detached(names)) => assert_eq!(names, vec![name]),
        other => panic!("the file let go: {other:?}"),
    }
}

#[test]
fn a_file_that_is_not_held_is_a_refusal_to_the_program_or_none_that_has_files() {
    let control = ViewControl::new();
    let mut conversation = attaching(&control);
    // The holder refuses it, by a code.
    conversation.send(&call(1, "attach", &json!({ "bytes": "big" })).to_string());
    let Some(Said::Attached(attached)) = conversation.receive(WITHIN) else {
        panic!("the file said first");
    };
    attached.refused("limit");
    let Some(Said::Message(answer)) = conversation.receive(WITHIN) else {
        panic!("an answer");
    };
    assert!(
        answer.contains("Refused") && answer.contains("limit"),
        "{answer}"
    );
    // One that does not answer at all (a reader that holds no files) is no view that has them.
    conversation.send(&call(2, "attach", &json!({ "bytes": "x" })).to_string());
    let Some(Said::Attached(attached)) = conversation.receive(WITHIN) else {
        panic!("the file said first");
    };
    drop(attached);
    let Some(Said::Message(answer)) = conversation.receive(WITHIN) else {
        panic!("an answer");
    };
    assert!(answer.contains("Unsupported"), "{answer}");
    // And with no view up, the program is told so at once.
    let closer = {
        let control = control.clone();
        asking(move || control.close())
    };
    assert!(matches!(conversation.receive(WITHIN), Some(Said::Closed)));
    assert_eq!(joined(closer), CloseResult::Closed);
    assert!(matches!(
        control.attach(b"late".to_vec()),
        Err(FileError::Unsupported)
    ));
}

/// A conversation whose handlers `read` and `write` ask the program's control for a piece of a file
/// of the person's, and for one to be written to a place the person chose, and answer with how that
/// went.
fn moving(control: &ViewControl) -> Conversation {
    let (reading, writing) = (control.clone(), control.clone());
    Conversation::new(
        Options::new()
            .control(control.clone())
            .call("read", move |params, _call| {
                let handle = params["handle"].as_str().unwrap_or("");
                let offset = params["offset"].as_u64().unwrap_or(0);
                Ok(json!(match reading.read(handle, offset, 8) {
                    Ok(bytes) => format!("bytes {}", String::from_utf8_lossy(&bytes)),
                    Err(why) => format!("error: {why:?}"),
                }))
            })
            .call("write", move |params, _call| {
                let handle = params["handle"].as_str().unwrap_or("");
                let bytes = params["bytes"].as_str().unwrap_or("").as_bytes().to_vec();
                let end = params["end"].as_bool().unwrap_or(false);
                Ok(json!(match writing.write(
                    handle,
                    params["offset"].as_u64().unwrap_or(0),
                    bytes,
                    end
                ) {
                    Ok(()) => "written".to_owned(),
                    Err(why) => format!("error: {why:?}"),
                }))
            }),
    )
}

#[test]
fn a_piece_the_program_reads_or_writes_is_said_to_the_holder_of_the_files_and_answered_by_it() {
    let control = ViewControl::new();
    let mut conversation = moving(&control);
    // A read is said by the handle, where it starts and how much; the holder gives the bytes.
    conversation.send(&call(1, "read", &json!({ "handle": "h1", "offset": 3 })).to_string());
    let Some(Said::Read(reading)) = conversation.receive(WITHIN) else {
        panic!("the read said");
    };
    assert_eq!(
        (reading.handle(), reading.offset(), reading.length()),
        ("h1", 3, 8)
    );
    reading.bytes(b"piece".to_vec());
    let Some(Said::Message(answer)) = conversation.receive(WITHIN) else {
        panic!("an answer");
    };
    assert!(answer.contains("bytes piece"), "{answer}");
    // Or refuses it, by a code of §8.9.
    conversation.send(&call(2, "read", &json!({ "handle": "h2" })).to_string());
    let Some(Said::Read(reading)) = conversation.receive(WITHIN) else {
        panic!("the read said");
    };
    reading.refused("gone");
    let Some(Said::Message(answer)) = conversation.receive(WITHIN) else {
        panic!("an answer");
    };
    assert!(
        answer.contains("Refused") && answer.contains("gone"),
        "{answer}"
    );
    // A write comes with the piece, where it goes and whether it is the last.
    let sent = json!({ "handle": "h3", "offset": 0, "bytes": "abc", "end": true });
    conversation.send(&call(3, "write", &sent).to_string());
    let Some(Said::Write(writing)) = conversation.receive(WITHIN) else {
        panic!("the write said");
    };
    assert_eq!(
        (
            writing.handle(),
            writing.offset(),
            writing.bytes(),
            writing.end()
        ),
        ("h3", 0, &b"abc"[..], true)
    );
    writing.written();
    let Some(Said::Message(answer)) = conversation.receive(WITHIN) else {
        panic!("an answer");
    };
    assert!(answer.contains("written"), "{answer}");
    conversation.send(&call(4, "write", &json!({ "handle": "h3", "offset": 9 })).to_string());
    let Some(Said::Write(writing)) = conversation.receive(WITHIN) else {
        panic!("the write said");
    };
    writing.refused("order");
    let Some(Said::Message(answer)) = conversation.receive(WITHIN) else {
        panic!("an answer");
    };
    assert!(
        answer.contains("Refused") && answer.contains("order"),
        "{answer}"
    );
}

#[test]
fn a_read_or_a_write_nobody_answers_is_no_view_that_has_files_and_with_no_view_up_it_is_said_at_once()
 {
    let control = ViewControl::new();
    let mut conversation = moving(&control);
    conversation.send(&call(1, "read", &json!({ "handle": "h" })).to_string());
    let Some(Said::Read(reading)) = conversation.receive(WITHIN) else {
        panic!("the read said");
    };
    drop(reading);
    let Some(Said::Message(answer)) = conversation.receive(WITHIN) else {
        panic!("an answer");
    };
    assert!(answer.contains("Unsupported"), "{answer}");
    conversation.send(&call(2, "write", &json!({ "handle": "h" })).to_string());
    let Some(Said::Write(writing)) = conversation.receive(WITHIN) else {
        panic!("the write said");
    };
    drop(writing);
    let Some(Said::Message(answer)) = conversation.receive(WITHIN) else {
        panic!("an answer");
    };
    assert!(answer.contains("Unsupported"), "{answer}");
    let closer = {
        let control = control.clone();
        asking(move || control.close())
    };
    assert!(matches!(conversation.receive(WITHIN), Some(Said::Closed)));
    assert_eq!(joined(closer), CloseResult::Closed);
    assert!(matches!(
        control.read("h", 0, 8),
        Err(FileError::Unsupported)
    ));
    assert!(matches!(
        control.write("h", 0, Vec::new(), true),
        Err(FileError::Unsupported)
    ));
}

#[test]
fn a_hand_off_is_said_after_the_answer_of_the_handler_that_asked_and_the_reader_ends_it() {
    let control = ViewControl::new();
    let lender = control.clone();
    let result: Arc<Mutex<Option<HandOffResult>>> = Arc::new(Mutex::new(None));
    let slot = Arc::clone(&result);
    let mut conversation = Conversation::new(
        Options::new()
            .control(control.clone())
            .call("shell", move |_params, _call| {
                let mut command = Command::new("zsh");
                command.arg("-l");
                let handoff = lender.hand_off(command);
                let slot = Arc::clone(&slot);
                std::thread::spawn(move || {
                    *slot.lock().expect("the slot") = Some(handoff.wait());
                });
                Ok(json!("starting"))
            })
            .call("ping", |_params, _call| Ok(json!("pong"))),
    );
    // What the page leaves before the terminal is lent is the program's to hold through the lending.
    for (id, method, params) in [
        (8, "pencere.kept", json!(null)),
        (9, "pencere.keep", json!({ "value": "draft" })),
    ] {
        assert!(conversation.send(&call(id, method, &params).to_string()));
        assert!(matches!(
            conversation.receive(WITHIN),
            Some(Said::Message(_))
        ));
    }
    assert!(conversation.send(&call(1, "shell", &json!(null)).to_string()));
    match conversation.receive(WITHIN) {
        Some(Said::Message(text)) => assert_eq!(
            serde_json::from_str::<Value>(&text).expect("JSON"),
            json!({ "response": { "id": 1, "result": "starting" } })
        ),
        other => panic!("the answer first: {other:?}"),
    }
    let Some(Said::HandedOff(lent)) = conversation.receive(WITHIN) else {
        panic!("the hand-off");
    };
    assert_eq!(lent.command().get_program(), "zsh");
    // The terminal is lent: there is no view to hear, and one hand-off at a time.
    assert!(!conversation.send(&call(2, "ping", &json!(null)).to_string()));
    let second = {
        let control = control.clone();
        asking(move || control.hand_off(Command::new("true")).wait())
    };
    assert!(conversation.receive(Duration::from_millis(100)).is_none());
    assert!(matches!(joined(second), HandOffResult::Busy));
    lent.returned(ExitStatus::from_raw(7 << 8));
    // The view shown again is heard, and the program told how the command ended.
    assert!(conversation.send(&call(3, "ping", &json!(null)).to_string()));
    assert!(matches!(
        conversation.receive(WITHIN),
        Some(Said::Message(_))
    ));
    // It is another view: it is given back what the page left, once it has asked for it.
    for (id, method, params, answer) in [
        (
            4,
            "pencere.keep",
            json!({ "value": "early" }),
            json!({ "error": { "code": "not-read" } }),
        ),
        (
            5,
            "pencere.kept",
            json!(null),
            json!({ "result": { "value": "draft" } }),
        ),
    ] {
        assert!(conversation.send(&call(id, method, &params).to_string()));
        let Some(Said::Message(text)) = conversation.receive(WITHIN) else {
            panic!("an answer to {method}");
        };
        let said: Value = serde_json::from_str(&text).expect("JSON");
        assert_eq!(said["response"]["id"], id, "{said}");
        match answer.get("result") {
            Some(result) => assert_eq!(&said["response"]["result"], result, "{said}"),
            None => assert_eq!(
                said["response"]["error"]["code"], answer["error"]["code"],
                "{said}"
            ),
        }
    }
    wait_for("the hand-off to be over", || {
        result.lock().expect("the slot").is_some()
    });
    match result.lock().expect("the slot").take() {
        Some(HandOffResult::Returned(Ok(status))) => assert_eq!(status.code(), Some(7)),
        other => panic!("the command's status: {other:?}"),
    }
    // A hand-off whose `Lent` is dropped was not run.
    let third = {
        let control = control.clone();
        asking(move || control.hand_off(Command::new("true")).wait())
    };
    let Some(Said::HandedOff(lent)) = conversation.receive(WITHIN) else {
        panic!("the hand-off");
    };
    drop(lent);
    assert!(conversation.try_receive().is_none());
    match joined(third) {
        HandOffResult::Returned(Err(why)) => {
            assert_eq!(why.kind(), std::io::ErrorKind::Unsupported);
        }
        other => panic!("a command that did not run: {other:?}"),
    }
}

#[test]
fn a_handler_that_says_more_than_is_read_waits_for_the_reader() {
    let pushed = Arc::new(AtomicU32::new(0));
    let counted = Arc::clone(&pushed);
    let mut conversation =
        Conversation::new(Options::new().topic("flood", move |_params, subscription| {
            let feed = subscription.clone();
            let counted = Arc::clone(&counted);
            std::thread::spawn(move || {
                // 10 KiB a push, as fast as it is taken.
                let text = "x".repeat(10 * 1024);
                while feed.push(json!({ "text": text })) {
                    counted.fetch_add(1, Ordering::SeqCst);
                }
            });
            Ok(())
        }));
    assert!(conversation.send(&json!({ "subscribe": { "id": 1, "topic": "flood" } }).to_string()));
    // Nobody reads: the pushes stop once what waits for the reader is full.
    let settled = || {
        let mut before = pushed.load(Ordering::SeqCst);
        loop {
            std::thread::sleep(Duration::from_millis(100));
            let now = pushed.load(Ordering::SeqCst);
            if now == before {
                return now;
            }
            before = now;
        }
    };
    let unread = settled();
    assert!(
        unread > 0 && unread < 1000,
        "{unread} pushes with nobody reading"
    );
    // One message read lets the handlers' words be taken up to the room of the reader, and then
    // they wait again.
    assert!(matches!(conversation.try_receive(), Some(Said::Message(_))));
    let read_one = settled();
    assert!(read_one > unread, "{read_one} after {unread}");
    assert!(read_one < unread + 1000, "{read_one} after {unread}");
    drop(conversation);
}

#[test]
fn a_reopening_while_the_terminal_is_lent_is_the_view_that_comes_back() {
    let control = ViewControl::new();
    let mut conversation = Conversation::new(Options::new().control(control.clone()));
    let lending = {
        let control = control.clone();
        asking(move || control.hand_off(Command::new("vi")).wait())
    };
    let Some(Said::HandedOff(lent)) = conversation.receive(WITHIN) else {
        panic!("the hand-off");
    };
    // The files of the view change while the command has the terminal.
    let page = pencere::Bundle::single("page.lua", &b"return {}"[..]).expect("a bundle");
    let reopening = {
        let control = control.clone();
        asking(move || control.reopen(Some(vec![View::new(Kind::Lua, &["0.1"], page)])))
    };
    assert!(conversation.receive(Duration::from_millis(100)).is_none());
    lent.returned(ExitStatus::from_raw(0));
    match conversation.receive(WITHIN) {
        Some(Said::Reopened(Some(views))) => assert_eq!(views.len(), 1),
        other => panic!("the view that comes back, with its kinds: {other:?}"),
    }
    assert_eq!(
        joined(reopening).expect("a reopening"),
        ReopenResult::Reopened
    );
    match joined(lending) {
        HandOffResult::Returned(Ok(status)) => assert_eq!(status.code(), Some(0)),
        other => panic!("the command's status: {other:?}"),
    }
}
