//! What a page leaves with the program for when it starts again: the reserved calls `pencere.kept`
//! and `pencere.keep` (specification §9.2).
//!
//! A page that starts again begins with nothing, and the terminal keeps nothing of it (§10.7). So a
//! page hands the program one JSON value of its own to hold, and asks for it when it opens. The
//! program's library holds it for as long as it runs and never reads it: the value is the page's, and
//! each `pencere.keep` replaces the one before it. Like `pencere.log`, both calls are answered by the
//! library itself, with no handler of the program's.
//!
//! This is the memory itself, for whatever answers those two calls: the library of a program, and a
//! program that stands for one in a test. They answer alike because they are the same code.

use serde_json::{Map, Value, json};

use crate::json;
use crate::messages::{Error, MAX_BYTES, MAX_ID, Message};

/// The method of the call that asks for what the page left.
pub const KEPT: &str = "pencere.kept";

/// The method of the call that leaves a value.
pub const KEEP: &str = "pencere.keep";

/// What the page left, and what the view shown now has done with it.
#[derive(Clone, Debug, Default)]
pub struct Kept {
    /// What the page left last, or `null` when it has left nothing.
    value: Value,
    /// Whether the view shown now has asked for it: until it has, it cannot leave a value, so that
    /// a page that starts with nothing does not overwrite what it was left.
    asked: bool,
    /// Whether the view shown now is the one the program showed again after the page failed (§9.8).
    after_failure: bool,
}

impl Kept {
    /// What the page left, `null` for nothing.
    #[must_use]
    pub fn value(&self) -> &Value {
        &self.value
    }

    /// The result of `pencere.kept`: what the page left, and `failed` for the view shown again after
    /// the page failed. The view has asked from now on.
    pub fn ask(&mut self) -> Value {
        self.asked = true;
        let mut answer = Map::new();
        answer.insert("value".to_owned(), self.value.clone());
        if self.after_failure {
            answer.insert("failed".to_owned(), Value::Bool(true));
        }
        Value::Object(answer)
    }

    /// The result of `pencere.keep` with `params`: `{}` and the value kept, or why not (`bad-params`
    /// for params that have no `value`, `not-read` for a view that has not asked for what was left,
    /// `message-too-long` for a value the answer to `pencere.kept` could not carry). Nothing changes
    /// when the call is refused.
    ///
    /// # Errors
    ///
    /// The call is refused, and the error says why.
    pub fn leave(&mut self, params: &Value) -> Result<Value, Error> {
        let Some(value) = params.get("value") else {
            return Err(refused("bad-params", "there is no `value` to keep"));
        };
        if !self.asked {
            return Err(refused(
                "not-read",
                "this view has not asked for what was kept (`pencere.kept`) yet",
            ));
        }
        // The widest answer it can be given in: the one of the view shown again after a failure, to
        // a request that has the greatest `id` a view can use.
        let mut widest = Map::new();
        widest.insert("value".to_owned(), value.clone());
        widest.insert("failed".to_owned(), Value::Bool(true));
        let answer = Message::answer(MAX_ID, Value::Object(widest)).text();
        if json::unescaped_len(&json::to_frame(&answer)) > MAX_BYTES {
            return Err(refused(
                "message-too-long",
                "the value is over what an answer can carry",
            ));
        }
        self.value = value.clone();
        Ok(json!({}))
    }

    /// The program shows the view again after the page failed (§9.8): each answer of that view says
    /// so, until the view is over ([`Kept::end_view`]).
    pub fn failed(&mut self) {
        self.after_failure = true;
    }

    /// The view is over: the next one asks again, and is not the one shown after a failure unless it
    /// is told to be ([`Kept::failed`]). What was left stays.
    pub fn end_view(&mut self) {
        self.asked = false;
        self.after_failure = false;
    }
}

fn refused(code: &str, message: &str) -> Error {
    Error {
        code: code.to_owned(),
        message: message.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn code(result: Result<Value, Error>) -> String {
        result.expect_err("refused").code
    }

    #[test]
    fn nothing_left_is_null_and_a_view_can_leave_a_value_only_after_it_asked() {
        let mut kept = Kept::default();
        assert_eq!(code(kept.leave(&json!({ "value": 1 }))), "not-read");
        assert_eq!(kept.ask(), json!({ "value": null }));
        assert_eq!(
            kept.leave(&json!({ "value": { "tab": 2 } })).unwrap(),
            json!({})
        );
        assert_eq!(kept.ask(), json!({ "value": { "tab": 2 } }));
        assert_eq!(kept.value(), &json!({ "tab": 2 }));
    }

    #[test]
    fn what_was_left_stays_when_the_view_ends_and_the_next_view_has_to_ask_again() {
        let mut kept = Kept::default();
        kept.ask();
        kept.leave(&json!({ "value": "a" })).unwrap();
        kept.end_view();
        assert_eq!(code(kept.leave(&json!({ "value": "b" }))), "not-read");
        assert_eq!(kept.ask(), json!({ "value": "a" }));
    }

    #[test]
    fn params_without_a_value_are_refused_and_null_is_a_value() {
        let mut kept = Kept::default();
        kept.ask();
        kept.leave(&json!({ "value": 7 })).unwrap();
        assert_eq!(code(kept.leave(&Value::Null)), "bad-params");
        assert_eq!(code(kept.leave(&json!({}))), "bad-params");
        assert_eq!(code(kept.leave(&json!([1]))), "bad-params");
        assert_eq!(kept.ask(), json!({ "value": 7 }));
        kept.leave(&json!({ "value": null })).unwrap();
        assert_eq!(kept.ask(), json!({ "value": null }));
    }

    #[test]
    fn a_value_that_does_not_fit_an_answer_is_refused_and_the_one_before_stays() {
        let mut kept = Kept::default();
        kept.ask();
        kept.leave(&json!({ "value": "before" })).unwrap();
        let big = "x".repeat(1 << 20);
        assert_eq!(
            code(kept.leave(&json!({ "value": big }))),
            "message-too-long"
        );
        assert_eq!(kept.ask(), json!({ "value": "before" }));
    }

    #[test]
    fn the_failed_mark_is_for_the_one_view_shown_after_the_failure() {
        let mut kept = Kept::default();
        kept.failed();
        assert_eq!(kept.ask(), json!({ "value": null, "failed": true }));
        kept.end_view();
        assert_eq!(kept.ask(), json!({ "value": null }));
    }
}
