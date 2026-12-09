//! The helper of the templates (`lib/kept.lua`) against a program's library that fails the calls it
//! is told to, by the code it is told: the page is driven by the host with no screen, and the test
//! stands for the program's library (it holds the value as the library does) and moves the clock.
//! `pencere test` cannot make the library fail a call, so what the helper does with each kind of
//! failure is looked at here; the rest of what it does is looked at in `run.rs`, as a person's test
//! of an app does. What the program heard of the two calls is counted: a call that failed is heard
//! all the same.

// A test fails by panicking.
#![allow(clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use std::collections::VecDeque;
use std::path::{Path, PathBuf};

use pencere_drive::headless::{Calls, Error, Files, Headless, Peer, Value};

const KEPT: &str = include_str!("../../../cli/templates/lua/src/view/lib/kept.lua");

/// The page: the helper, what the page keeps (`state`), what it shows of what it read (`shown`) and
/// the keys that do something to it. `a` changes the state and leaves it, `b` leaves it as it is, `q`
/// changes it and leaves it once it has stood still for two seconds, `z` leaves one value and, before
/// the program has answered, changes it and leaves the next as `q` does, and `y` changes the table it
/// left in place right after. `r` leaves 1, the value the program is first given. `w` leaves 2, 3 and
/// 2 and `v` leaves 2, 1 and 2, each as one event, so that the program has answered none of them
/// when the next is left. `p` leaves 1 and then a value too long to send, `k` leaves 7 and then 8, and
/// `j` leaves 7.
const PAGE: &str = r#"
local kept = require("./lib/kept")
local keys, state, shown = {}, { n = 0 }, "waiting"
kept.read(function(was, failed)
	shown = (was == nil and "nothing" or pencere.json.encode(was)) .. " failed=" .. tostring(failed)
	if type(was) == "table" then
		state = was
	end
	return true
end)
keys.a = function()
	state = { n = state.n + 1 }
	kept.keep(state)
end
keys.b = function()
	kept.keep(state)
end
keys.q = function()
	state = { n = state.n + 1 }
	kept.keep(state, 2)
end
keys.z = function()
	state = { n = state.n + 1 }
	kept.keep(state)
	state = { n = state.n + 1 }
	kept.keep(state, 2)
end
keys.y = function()
	state = { n = state.n + 1 }
	kept.keep(state)
	state.n = 100
end
keys.r = function()
	state = { n = 1 }
	kept.keep(state)
end
keys.w = function()
	kept.keep({ n = 2 })
	kept.keep({ n = 3 })
	state = { n = 2 }
	kept.keep(state)
end
keys.v = function()
	kept.keep({ n = 2 })
	kept.keep({ n = 1 })
	state = { n = 2 }
	kept.keep(state)
end
keys.p = function()
	state = { n = 1 }
	kept.keep(state)
	kept.keep({ s = string.rep("x", 999993) })
end
keys.k = function()
	kept.keep({ n = 7 })
	state = { n = 8 }
	kept.keep(state)
end
keys.j = function()
	kept.keep({ n = 7 })
end
return {
	render = function()
		return pencere.text("read " .. shown .. " n=" .. state.n)
	end,
	handle = function(event)
		if event.type == "key" and keys[event.key] ~= nil then
			keys[event.key]()
			return true
		end
	end,
}
"#;

/// The page and the helper, in a directory of their own: the bundle the page is opened from.
struct Bundle {
    dir: PathBuf,
}

impl Bundle {
    fn new(name: &str) -> Self {
        static COUNTER: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let dir = std::env::temp_dir().join(format!(
            "pencere-kept-it-{name}-{}-{}",
            std::process::id(),
            COUNTER.fetch_add(1, std::sync::atomic::Ordering::SeqCst)
        ));
        let _ = std::fs::remove_dir_all(&dir);
        write(&dir.join("page.lua"), PAGE);
        write(&dir.join("lib/kept.lua"), KEPT);
        Self { dir }
    }

    /// The page opened with the program's library as given, at a time of its own.
    fn open_with(&self, library: Library) -> Result<Headless<Library>, Error> {
        Headless::bundle(Files::dir(&self.dir), "page.lua")
            .at(100.0)
            .peer(library)
            .open()
    }

    fn open(&self) -> Result<Headless<Library>, Error> {
        self.open_with(Library::default())
    }

    /// The page is opened again with the program that went on, as a terminal shows the view anew.
    fn reopen(&self, page: Headless<Library>) -> Result<Headless<Library>, Error> {
        self.open_with(page.into_peer())
    }
}

impl Drop for Bundle {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn write(path: &Path, text: &str) {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).expect("a directory");
    }
    std::fs::write(path, text).expect("a file");
}

/// The program's library for a page's `pencere.kept` and `pencere.keep`: the one `Calls` is, with
/// calls it fails first, by the code it is told, and a count of what the page said.
#[derive(Default)]
struct Library {
    calls: Calls,
    /// The code each of the next `pencere.kept` calls fails with, in order; `None` lets one through.
    reads: VecDeque<Option<&'static str>>,
    /// The same for `pencere.keep`.
    keeps: VecDeque<Option<&'static str>>,
    /// How many of the next failures are held back instead of said: the page is answered when the
    /// test says so ([`Library::release`]), and what it does meanwhile is what it does before the
    /// program has answered.
    parking: usize,
    parked: VecDeque<String>,
    /// How many `pencere.kept` calls the program heard, a failed one included.
    asked: usize,
    /// The value of every `pencere.keep` the program heard, a failed one included, in order.
    left: Vec<Value>,
}

impl Library {
    /// The next `pencere.kept` calls fail, one with each code.
    fn failing_reads(mut self, codes: &[&'static str]) -> Self {
        self.reads.extend(codes.iter().map(|code| Some(*code)));
        self
    }

    /// The next `pencere.keep` calls fail, one with each code.
    fn failing_keeps(mut self, codes: &[&'static str]) -> Self {
        self.keeps.extend(codes.iter().map(|code| Some(*code)));
        self
    }

    /// The next `pencere.keep` calls are answered as given: a code fails the call, `None` lets it
    /// through.
    fn keeps_as(mut self, plan: &[Option<&'static str>]) -> Self {
        self.keeps.extend(plan.iter().copied());
        self
    }

    /// The first `count` failures are not said until they are released.
    fn parking(mut self, count: usize) -> Self {
        self.parking = count;
        self
    }

    /// The program says the first `count` failures it held back.
    fn release(&mut self, count: usize) {
        for _ in 0..count {
            if let Some(failure) = self.parked.pop_front() {
                self.calls.say(&failure);
            }
        }
    }
}

impl Peer for Library {
    fn opened(&mut self) {
        self.calls.opened();
    }

    fn heard(&mut self, message: &str) {
        if let Ok(heard) = serde_json::from_str::<Value>(message)
            && let Some(call) = heard.get("call")
        {
            let id = call.get("id").and_then(Value::as_u64).unwrap_or(0);
            let planned = match call.get("method").and_then(Value::as_str) {
                Some("pencere.kept") => {
                    self.asked += 1;
                    self.reads.pop_front()
                }
                Some("pencere.keep") => {
                    self.left.push(
                        call.get("params")
                            .and_then(|params| params.get("value"))
                            .cloned()
                            .unwrap_or(Value::Null),
                    );
                    self.keeps.pop_front()
                }
                _ => None,
            };
            if let Some(code) = planned.flatten() {
                let failure = serde_json::json!({
                    "response": { "id": id, "error": { "code": code, "message": "refused for a test" } }
                });
                if self.parking > 0 {
                    self.parking -= 1;
                    self.parked.push_back(failure.to_string());
                } else {
                    self.calls.say(&failure.to_string());
                }
                return;
            }
        }
        self.calls.heard(message);
    }

    fn said(&mut self) -> Vec<String> {
        self.calls.said()
    }
}

/// The clock goes on `seconds`, and the page is made for it.
fn after(page: &mut Headless<Library>, seconds: f64) -> Result<(), Error> {
    page.advance(seconds)?;
    page.refresh()
}

/// What the program's library holds of the page.
fn held(page: &Headless<Library>) -> Value {
    page.peer().calls.kept().clone()
}

/// The numbers the page left, in the order the program heard them (`null` where it left none).
fn left(page: &Headless<Library>) -> Vec<Value> {
    page.peer()
        .left
        .iter()
        .map(|value| value.get("n").cloned().unwrap_or(Value::Null))
        .collect()
}

fn numbers(of: &[i64]) -> Vec<Value> {
    of.iter().map(|n| Value::from(*n)).collect()
}

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn a_program_whose_library_does_not_know_the_pair_silences_the_page_and_the_read_ends_empty()
-> Result<(), Error> {
    let bundle = Bundle::new("not-found-read");
    let mut page = bundle.open_with(Library::default().failing_reads(&["not-found"]))?;
    assert!(
        page.says("read nothing failed=false n=0"),
        "{:?}",
        page.words()
    );
    page.press("a")?;
    page.press("a")?;
    after(&mut page, 10.0)?;
    assert_eq!(left(&page), numbers(&[]));
    assert_eq!(page.peer().asked, 1, "the read is not asked again");

    // The same where it is the keep the library does not know: the page says nothing after it, and
    // what waits to stand still is not sent.
    let bundle = Bundle::new("not-found-keep");
    let mut page = bundle.open_with(Library::default().failing_keeps(&["not-found"]))?;
    page.press("z")?;
    page.press("a")?;
    page.press("a")?;
    after(&mut page, 10.0)?;
    assert_eq!(left(&page), numbers(&[1]), "it is not tried again");
    Ok(())
}

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn a_value_the_program_refuses_is_not_sent_again_and_another_is() -> Result<(), Error> {
    for code in ["message-too-long", "bad-params"] {
        let bundle = Bundle::new("refused");
        let mut page = bundle.open_with(Library::default().failing_keeps(&[code]))?;
        page.press("a")?;
        assert_eq!(left(&page), numbers(&[1]), "{code}");
        assert_eq!(
            held(&page),
            Value::Null,
            "{code}: the refused value is not held"
        );
        page.press("b")?;
        page.press("b")?;
        after(&mut page, 10.0)?;
        assert_eq!(
            left(&page),
            numbers(&[1]),
            "{code}: not sent again, however long it waits"
        );
        // A different value is sent, and held.
        page.press("a")?;
        assert_eq!(left(&page), numbers(&[1, 2]), "{code}");
        assert_eq!(held(&page), serde_json::json!({ "n": 2 }), "{code}");
    }
    Ok(())
}

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn a_value_the_program_could_not_take_for_the_moment_is_sent_again_until_it_is_held()
-> Result<(), Error> {
    let bundle = Bundle::new("again");
    let mut page = bundle.open_with(Library::default().failing_keeps(&["busy", "internal"]))?;
    page.press("a")?;
    assert_eq!(left(&page), numbers(&[1]));
    assert_eq!(held(&page), Value::Null);
    // The page asks for it again in the meantime: nothing more is sent on that account.
    page.press("b")?;
    assert_eq!(left(&page), numbers(&[1]));
    after(&mut page, 1.1)?;
    assert_eq!(
        left(&page),
        numbers(&[1, 1]),
        "sent again, and failed again"
    );
    after(&mut page, 1.1)?;
    assert_eq!(left(&page), numbers(&[1, 1, 1]));
    assert_eq!(held(&page), serde_json::json!({ "n": 1 }), "and held now");
    after(&mut page, 10.0)?;
    assert_eq!(left(&page), numbers(&[1, 1, 1]), "no more once it is held");
    Ok(())
}

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn a_value_that_was_not_taken_in_all_its_tries_is_let_go_of_and_tried_again_by_the_next_keep()
-> Result<(), Error> {
    let bundle = Bundle::new("tries");
    let mut page = bundle.open_with(Library::default().failing_keeps(&["busy"; 8]))?;
    page.press("a")?;
    after(&mut page, 30.0)?;
    // The first time and three more, and then it is let go of: not held, and not refused.
    assert_eq!(left(&page), numbers(&[1, 1, 1, 1]));
    assert_eq!(held(&page), Value::Null);
    // The same value, left again, has tries of its own, as few: the program is still failing.
    page.press("b")?;
    after(&mut page, 30.0)?;
    assert_eq!(left(&page), numbers(&[1, 1, 1, 1, 1, 1, 1, 1]));
    assert_eq!(held(&page), Value::Null);
    // The program is well again, and the value is left.
    page.press("b")?;
    assert_eq!(left(&page).len(), 9);
    assert_eq!(held(&page), serde_json::json!({ "n": 1 }));
    after(&mut page, 30.0)?;
    assert_eq!(
        left(&page).len(),
        9,
        "and once it is held it is not sent again"
    );
    Ok(())
}

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn a_value_that_waits_to_be_sent_again_is_let_go_of_when_a_different_one_comes() -> Result<(), Error>
{
    let bundle = Bundle::new("different");
    let mut page = bundle.open_with(Library::default().failing_keeps(&["busy"]))?;
    page.press("a")?;
    assert_eq!(left(&page), numbers(&[1]));
    page.press("a")?;
    assert_eq!(left(&page), numbers(&[1, 2]), "the new one is sent at once");
    after(&mut page, 10.0)?;
    assert_eq!(
        left(&page),
        numbers(&[1, 2]),
        "the old one is not sent again"
    );
    assert_eq!(held(&page), serde_json::json!({ "n": 2 }));
    Ok(())
}

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn a_value_that_could_not_be_taken_is_let_go_of_when_a_different_one_waits_to_stand_still()
-> Result<(), Error> {
    let bundle = Bundle::new("waiting");
    let mut page = bundle.open_with(Library::default().failing_keeps(&["busy"]))?;
    // The first value is out when the second is given, and the program fails the first.
    page.press("z")?;
    assert_eq!(left(&page), numbers(&[1]));
    after(&mut page, 1.5)?;
    assert_eq!(left(&page), numbers(&[1]), "the first is not sent again");
    after(&mut page, 10.0)?;
    assert_eq!(
        left(&page),
        numbers(&[1, 2]),
        "the second is, once it stood still"
    );
    assert_eq!(held(&page), serde_json::json!({ "n": 2 }));
    Ok(())
}

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn a_value_sent_again_is_the_value_as_it_was_given_and_not_the_table_the_page_changed_after()
-> Result<(), Error> {
    let bundle = Bundle::new("given");
    let mut page = bundle.open_with(Library::default().failing_keeps(&["busy"]))?;
    page.press("y")?;
    after(&mut page, 3.0)?;
    assert_eq!(left(&page), numbers(&[1, 1]));
    assert_eq!(held(&page), serde_json::json!({ "n": 1 }));
    Ok(())
}

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn a_read_that_fails_for_the_moment_is_asked_again_and_the_page_gets_the_answer()
-> Result<(), Error> {
    let bundle = Bundle::new("read-again");
    let mut page = bundle.open()?;
    page.press("a")?;
    page.press("a")?;
    // The view starts again, and the program fails the first two asks of the page that opens.
    page.peer_mut().calls.restart();
    page.peer_mut().reads.extend([Some("busy"), Some("busy")]);
    let asked = page.peer().asked;
    let mut page = bundle.reopen(page)?;
    assert!(page.says("read waiting"), "{:?}", page.words());
    after(&mut page, 0.3)?;
    assert!(page.says("read waiting"), "{:?}", page.words());
    after(&mut page, 0.3)?;
    assert!(
        page.says(r#"read {"n":2} failed=false n=2"#),
        "{:?}",
        page.words()
    );
    assert_eq!(page.peer().asked - asked, 3);
    Ok(())
}

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn a_read_that_keeps_failing_ends_empty_and_the_page_leaves_nothing_over_what_the_program_holds()
-> Result<(), Error> {
    let bundle = Bundle::new("read-gives-up");
    let mut page = bundle.open()?;
    page.press("a")?;
    page.press("a")?;
    assert_eq!(held(&page), serde_json::json!({ "n": 2 }));
    // The view starts again, and the program fails every ask of the page that opens.
    page.peer_mut().calls.restart();
    page.peer_mut().reads.extend([Some("busy"); 4]);
    let asked = page.peer().asked;
    let mut page = bundle.reopen(page)?;
    for _ in 0..4 {
        after(&mut page, 0.3)?;
    }
    assert!(
        page.says("read nothing failed=false n=0"),
        "{:?}",
        page.words()
    );
    assert_eq!(
        page.peer().asked - asked,
        4,
        "the first time and three more"
    );
    // The page was not told what it left, and leaves nothing over it: what the program holds stays.
    let heard = left(&page).len();
    page.press("a")?;
    page.press("a")?;
    after(&mut page, 30.0)?;
    assert_eq!(left(&page).len(), heard, "nothing more was said");
    assert_eq!(page.peer().asked - asked, 4, "nor was the program asked");
    assert_eq!(held(&page), serde_json::json!({ "n": 2 }));
    Ok(())
}

/// The program holds 1. The page leaves 2, another value and 2 again before any answer has come (`key`
/// does it), and the program fails the first of them for the moment: that answer is of no account,
/// the later two are taken, and the program holds 2. The page then goes back to 1, and leaves it.
fn goes_back_after_an_answer_that_came_late(key: &str) -> Result<(), Error> {
    let bundle = Bundle::new("older");
    let library = Library::default().keeps_as(&[None, Some("busy"), None, None]);
    let mut page = bundle.open_with(library)?;
    page.press("r")?;
    assert_eq!(held(&page), serde_json::json!({ "n": 1 }));
    page.press(key)?;
    assert_eq!(
        held(&page),
        serde_json::json!({ "n": 2 }),
        "what was left last"
    );
    assert_eq!(left(&page).len(), 4);
    page.press("r")?;
    assert_eq!(left(&page).len(), 5, "left again");
    assert_eq!(
        held(&page),
        serde_json::json!({ "n": 1 }),
        "the program holds what the page has"
    );
    after(&mut page, 10.0)?;
    assert_eq!(left(&page).len(), 5, "and nothing is sent again");
    Ok(())
}

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn a_value_is_left_again_when_the_answer_of_the_first_of_three_calls_fails_after_they_were_made()
-> Result<(), Error> {
    // 2, 3, 2: the failed call and the last are the same value.
    goes_back_after_an_answer_that_came_late("w")
}

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn a_value_is_left_again_when_the_page_went_to_a_value_and_back_while_the_first_call_failed()
-> Result<(), Error> {
    // 2, 1, 2: the page went to the value the program held and came back.
    goes_back_after_an_answer_that_came_late("v")
}

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn a_value_on_its_way_is_not_sent_again_once_the_page_has_a_value_that_is_not_sent()
-> Result<(), Error> {
    let bundle = Bundle::new("not-sent");
    let mut page = bundle.open_with(Library::default().failing_keeps(&["busy"]))?;
    // The page leaves 1, and before the answer comes it has a value that is over the limit.
    page.press("p")?;
    assert_eq!(left(&page), numbers(&[1]));
    after(&mut page, 10.0)?;
    assert_eq!(
        left(&page),
        numbers(&[1]),
        "1 is not the page's value, and is not sent again"
    );
    assert_eq!(held(&page), Value::Null);
    // The page is back at 1, and the program does not hold it: it is left.
    page.press("b")?;
    assert_eq!(left(&page), numbers(&[1, 1]));
    assert_eq!(held(&page), serde_json::json!({ "n": 1 }));
    Ok(())
}

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn a_value_on_its_way_is_not_sent_again_once_the_page_is_back_at_a_value_the_program_refused()
-> Result<(), Error> {
    let bundle = Bundle::new("back");
    // The program refuses 7 and fails 8 for the moment, and says neither until the test lets it.
    let library = Library::default()
        .keeps_as(&[Some("message-too-long"), Some("busy")])
        .parking(2);
    let mut page = bundle.open_with(library)?;
    page.press("k")?;
    assert_eq!(left(&page), numbers(&[7, 8]));
    page.peer_mut().release(1);
    page.settle()?;
    // The refusal of 7 has come, and the page is back at 7: nothing is sent for it.
    page.press("j")?;
    assert_eq!(left(&page), numbers(&[7, 8]));
    // The answer for 8 comes: the page does not have 8 any more, and it is not sent again.
    page.peer_mut().release(1);
    page.settle()?;
    after(&mut page, 10.0)?;
    assert_eq!(left(&page), numbers(&[7, 8]));
    assert_eq!(held(&page), Value::Null);
    Ok(())
}
