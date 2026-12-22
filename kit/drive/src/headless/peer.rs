//! The program's side of a page under the headless host: what hears what the page says to its
//! program and answers it.

use std::collections::{BTreeMap, HashMap};
use std::time::Duration;

use pencere_wire::kept::{self, Kept};
use pencere_wire::messages::{Error as Failure, Message};
use serde_json::Value;

/// The program a page under the headless host speaks to: it hears what the page says (`call`,
/// `subscribe`, `cancel`) and says what the program says back (`response`, `push`, `progress`),
/// each one JSON object as written.
///
/// A table of calls ([`Calls`]) answers at once, while it hears. A program that keeps its own time —
/// its own handlers in this process (`InProcess`, with the feature `program`), or a program in
/// another process — answers when it has: [`Peer::busy`] says it still owes the page an answer, and
/// the host gives it [`Peer::wait`] before it takes what it said. **A peer that stands for a host
/// and not for the program** (one that carries the page's words to a real program) reads nothing of
/// what they say: the name of a message's one member and the number it belongs to tell it which
/// calls are owed.
pub trait Peer {
    /// A page was opened to speak to this program: the first, or one opened anew after the last
    /// one's view was over ([`Peer::closed`]). What the program says from here on is its.
    fn opened(&mut self) {}
    /// The page said `message` to its program.
    fn heard(&mut self, message: &str);
    /// What the program has said to the page since it was last asked, in order.
    fn said(&mut self) -> Vec<String>;
    /// Whether the program owes the page an answer it is still working on: the host waits for it
    /// ([`Peer::wait`]) before it calls the page settled. A peer that answers at once owes nothing.
    fn busy(&mut self) -> bool {
        false
    }
    /// Waits, at most `within`, for the program to say something it owes.
    fn wait(&mut self, _within: Duration) {}
    /// Why the page's view is over, once it is: the program closed it, showed another in its place,
    /// lent the terminal, or ended. [`Calls`] never closes it.
    fn closed(&mut self) -> Option<String> {
        None
    }
    /// The host made a place for the program to write a file to, as the Save panel's or an
    /// application's that took files dragged out of the view: the file is written to `target` as
    /// the program sends it by `handle`. A peer that does not write files holds none.
    fn place(&mut self, _handle: &str, _target: std::path::PathBuf) {}
    /// The host made a place for the program to write a **folder** to, as an application that takes
    /// folders makes (specification §8.12): the program says what is in it, entry by entry, and the
    /// folder has the name of `target` once the program says it is whole, never in place of what is
    /// there. A peer that does not write files holds none.
    fn place_folder(&mut self, _handle: &str, _target: std::path::PathBuf) {}
    /// The person gave the page a **folder** (specification §8.14): the program lists it a page at a
    /// time and opens its files by handle, and the host reads the real directory `dir` for it. A
    /// peer that does not read folders holds none.
    fn give_folder(&mut self, _handle: &str, _dir: std::path::PathBuf) {}
    /// The host took the place of `handle` back (the person gave the file or the folder up): what
    /// was written to it is thrown away, and a piece that comes for it is refused.
    fn displace(&mut self, _handle: &str) {}
}

/// A call the page made, as its program heard it.
#[derive(Clone, Debug, PartialEq)]
pub struct Heard {
    /// The page's number for it.
    pub id: u64,
    pub method: String,
    /// What the method was given; `null` for nothing.
    pub params: Value,
    /// It was answered (a result or an error).
    pub answered: bool,
    /// The page gave it up before it was answered.
    pub cancelled: bool,
}

/// A topic the page asked to hear.
#[derive(Clone, Debug, PartialEq)]
pub struct Subscription {
    /// The page's number for it: what a push of it carries.
    pub id: u64,
    pub topic: String,
    pub params: Value,
    /// The page has not cancelled it.
    pub live: bool,
}

/// A line the page printed (`print`, `warn`), as its program heard it: a call of the reserved method
/// [`LOG_METHOD`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Logged {
    /// `"info"` for `print`, `"warn"` for `warn`. A call that names no level, or one this kit does not
    /// know, is read as `"info"`, as the program libraries read it.
    pub level: String,
    /// The line, exactly as the page sent it. A program that writes the lines to a terminal makes
    /// them safe to write first; this one stands for a program that is a test, and keeps what was
    /// said.
    pub text: String,
}

/// The method the page's `print` and `warn` call, which the program's library answers itself.
pub const LOG_METHOD: &str = "pencere.log";

/// The method by which the page names what its view shows (specification §9.2).
pub const TITLE_METHOD: &str = "pencere.title";

/// The method by which the page says what it is doing (specification §9.2).
pub const STATUS_METHOD: &str = "pencere.status";

type Handler = Box<dyn FnMut(&Value) -> Result<Value, Failure>>;

/// A program made of a table of calls, in this process: each method the page may call has a
/// handler that answers it at once, and the topics it subscribes to are pushed to by the test
/// ([`Calls::push`]). **A call no handler is written for is not refused**: it waits, as a slow
/// program's would, until the test answers it ([`Calls::answer`]) — so that what the page shows
/// while it waits can be looked at. What the page asked is kept ([`Calls::calls`],
/// [`Calls::methods`], [`Calls::subscriptions`]).
///
/// **The page's own lines are not the application's calls.** What the page prints (`print`, `warn`)
/// is a call of the reserved method [`LOG_METHOD`], which a program's library answers itself, and so
/// does this one, at once with `{}`: the lines are kept apart ([`Calls::logged`]), they are not in
/// [`Calls::calls`], [`Calls::methods`] or [`Calls::waiting`], and a handler given for that name
/// ([`Calls::on`]) is never called.
///
/// **What the page leaves for when it starts again is not the application's either.** A program's
/// library holds one value for its page (`pencere.keep`) and gives it back to the view that asks
/// (`pencere.kept`, specification §9.2), and so does this one, by the same code: the value is held
/// ([`Calls::kept`]), `null` where the page left none, and a view that has not asked cannot leave one.
/// Neither call is in [`Calls::calls`], [`Calls::methods`] or [`Calls::waiting`], and a handler given
/// for either name is never called. A page opened again with this program is given the value back
/// ([`Calls::restart`] and [`Calls::restart_after_failure`] end the view the way a terminal that starts
/// it again does).
///
/// **What the page says for its terminal is kept too** (`pencere.title`, `pencere.status`): answered
/// at once, kept as the page said it ([`Calls::title`], [`Calls::status`]), and in none of the lists
/// of calls. What a page left working or blocked goes when the view does, as a program's library
/// takes it back.
#[derive(Default)]
pub struct Calls {
    handlers: HashMap<String, Handler>,
    calls: Vec<Heard>,
    logged: Vec<Logged>,
    /// What the page left for when it starts again.
    kept: Kept,
    title: Option<String>,
    /// What the page said it is doing, by id (empty where it named none).
    statuses: BTreeMap<String, Value>,
    /// The next page opened is the one shown again after the page failed.
    failure_next: bool,
    subscriptions: Vec<Subscription>,
    /// What the page said that was not one of the messages a page says.
    noise: Vec<String>,
    outbox: Vec<String>,
}

impl Calls {
    /// A program that answers nothing yet.
    pub fn new() -> Self {
        Self::default()
    }

    /// The program answers a call of `method` with what `handler` returns for its params: the
    /// result, or why it failed ([`Failure`]: a short code and words for the person).
    #[must_use]
    pub fn on(
        mut self,
        method: &str,
        handler: impl FnMut(&Value) -> Result<Value, Failure> + 'static,
    ) -> Self {
        self.handlers.insert(method.to_owned(), Box::new(handler));
        self
    }

    /// The program pushes `value` to every live subscription of `topic`: how many there were.
    pub fn push(&mut self, topic: &str, value: &Value) -> usize {
        let ids: Vec<u64> = self
            .subscriptions
            .iter()
            .filter(|subscription| subscription.live && subscription.topic == topic)
            .map(|subscription| subscription.id)
            .collect();
        for id in &ids {
            self.outbox.push(Message::push(*id, value.clone()).text());
        }
        ids.len()
    }

    /// The program answers the oldest call of `method` that is still waiting, with a result or why
    /// it failed: whether there was one.
    pub fn answer(&mut self, method: &str, answer: Result<Value, Failure>) -> bool {
        let Some(call) = self
            .calls
            .iter_mut()
            .find(|call| call.method == method && !call.answered && !call.cancelled)
        else {
            return false;
        };
        call.answered = true;
        let id = call.id;
        self.outbox.push(response(id, answer));
        true
    }

    /// The program says `message` (one JSON object, as written) to the page, as it is.
    pub fn say(&mut self, message: &str) {
        self.outbox.push(message.to_owned());
    }

    /// What the page left for when it starts again (`pencere.keep`), `null` where it left none.
    pub fn kept(&self) -> &Value {
        self.kept.value()
    }

    /// The terminal starts the page's view again while this program runs on (specification §10.7):
    /// what the view asked is over — its calls are given up, its subscriptions end, what was to be
    /// said to it is not said — and the page opened next is given what the last one left. The value
    /// stays.
    pub fn restart(&mut self) {
        self.start_again(false);
    }

    /// The page failed and the program shows it again (specification §9.8): as [`Calls::restart`],
    /// and the `pencere.kept` of the page opened next says `failed`.
    pub fn restart_after_failure(&mut self) {
        self.start_again(true);
    }

    fn start_again(&mut self, after_failure: bool) {
        for call in &mut self.calls {
            if !call.answered {
                call.cancelled = true;
            }
        }
        for subscription in &mut self.subscriptions {
            subscription.live = false;
        }
        self.outbox.clear();
        self.kept.end_view();
        self.statuses.retain(|_, status| {
            !matches!(
                status.get("state").and_then(Value::as_str),
                Some("working" | "blocked")
            )
        });
        self.failure_next = after_failure;
    }

    /// The title the page last said (`pencere.title`); none where it said none or took it back.
    pub fn title(&self) -> Option<&str> {
        self.title.as_deref()
    }

    /// The status the page last said for `id` (empty where it named none), as it said it.
    pub fn status(&self, id: &str) -> Option<&Value> {
        self.statuses.get(id)
    }

    /// Every call the page made, in order. Not the lines it printed ([`Calls::logged`]), nor what it
    /// left for when it starts again ([`Calls::kept`]).
    pub fn calls(&self) -> &[Heard] {
        &self.calls
    }

    /// The methods the page called, in order. Not [`LOG_METHOD`], which its `print` and `warn` call,
    /// nor the two it leaves a value and asks for it by.
    pub fn methods(&self) -> Vec<&str> {
        self.calls.iter().map(|call| call.method.as_str()).collect()
    }

    /// Every line the page printed (`print`, `warn`), in order, as it sent it ([`Logged`]). Each was
    /// answered at once with `{}`.
    pub fn logged(&self) -> &[Logged] {
        &self.logged
    }

    /// The calls still waiting for an answer.
    pub fn waiting(&self) -> Vec<&Heard> {
        self.calls
            .iter()
            .filter(|call| !call.answered && !call.cancelled)
            .collect()
    }

    /// Every topic the page subscribed to, in order.
    pub fn subscriptions(&self) -> &[Subscription] {
        &self.subscriptions
    }

    /// What the page said that is not a message a page says (not JSON, not `call`, `subscribe` or
    /// `cancel`): a program reads it as noise.
    pub fn noise(&self) -> &[String] {
        &self.noise
    }
}

/// A response to the call `id`.
fn response(id: u64, answer: Result<Value, Failure>) -> String {
    match answer {
        Ok(result) => Message::answer(id, result).text(),
        Err(failure) => Message::failure(id, &failure.code, &failure.message).text(),
    }
}

impl Calls {
    /// The page printed: the line is kept and answered, as a program's library does. A call that has
    /// no `text` to write leaves no line and is answered all the same (specification §9.2).
    fn log(&mut self, id: u64, params: &Value) {
        if let Some(text) = params.get("text").and_then(Value::as_str) {
            let level = match params.get("level").and_then(Value::as_str) {
                Some("warn") => "warn",
                _ => "info",
            };
            self.logged.push(Logged {
                level: level.to_owned(),
                text: text.to_owned(),
            });
        }
        self.answer_empty(id);
    }

    fn name(&mut self, id: u64, params: &Value) {
        self.title = params
            .get("title")
            .and_then(Value::as_str)
            .map(str::to_owned);
        self.answer_empty(id);
    }

    /// With no state the page takes back all it said.
    fn report(&mut self, id: u64, params: &Value) {
        if params.get("state").is_some() {
            let of = params.get("id").and_then(Value::as_str).unwrap_or_default();
            self.statuses.insert(of.to_owned(), params.clone());
        } else {
            self.statuses.clear();
        }
        self.answer_empty(id);
    }

    fn answer_empty(&mut self, id: u64) {
        self.outbox
            .push(response(id, Ok(Value::Object(serde_json::Map::new()))));
    }
}

impl Peer for Calls {
    fn opened(&mut self) {
        // A page that opens is a view that has asked for nothing yet.
        self.kept.end_view();
        if std::mem::take(&mut self.failure_next) {
            self.kept.failed();
        }
    }

    fn heard(&mut self, message: &str) {
        match Message::parse(message) {
            Ok(Message::Call(call)) if call.method == LOG_METHOD => {
                self.log(call.id, &call.params);
            }
            Ok(Message::Call(call)) if call.method == TITLE_METHOD => {
                self.name(call.id, &call.params);
            }
            Ok(Message::Call(call)) if call.method == STATUS_METHOD => {
                self.report(call.id, &call.params);
            }
            Ok(Message::Call(call)) if call.method == kept::KEPT => {
                let answer = self.kept.ask();
                self.outbox.push(response(call.id, Ok(answer)));
            }
            Ok(Message::Call(call)) if call.method == kept::KEEP => {
                let answer = self.kept.leave(&call.params);
                self.outbox.push(response(call.id, answer));
            }
            Ok(Message::Call(call)) => {
                let answered = match self.handlers.get_mut(&call.method) {
                    Some(handler) => {
                        let answer = handler(&call.params);
                        self.outbox.push(response(call.id, answer));
                        true
                    }
                    None => false,
                };
                self.calls.push(Heard {
                    id: call.id,
                    method: call.method,
                    params: call.params,
                    answered,
                    cancelled: false,
                });
            }
            Ok(Message::Subscribe(subscribe)) => self.subscriptions.push(Subscription {
                id: subscribe.id,
                topic: subscribe.topic,
                params: subscribe.params,
                live: true,
            }),
            Ok(Message::Cancel(cancel)) => {
                for call in &mut self.calls {
                    if call.id == cancel.id && !call.answered {
                        call.cancelled = true;
                    }
                }
                for subscription in &mut self.subscriptions {
                    if subscription.id == cancel.id {
                        subscription.live = false;
                    }
                }
            }
            Ok(Message::Response(_) | Message::Push(_) | Message::Progress(_)) | Err(_) => {
                self.noise.push(message.to_owned());
            }
        }
    }

    fn said(&mut self) -> Vec<String> {
        std::mem::take(&mut self.outbox)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_call_with_a_handler_is_answered_at_once_and_one_without_waits_for_the_test() {
        let mut calls = Calls::new().on("list", |params| Ok(json!({ "asked": params })));
        calls.heard(r#"{"call":{"id":1,"method":"list","params":{"all":true}}}"#);
        calls.heard(r#"{"call":{"id":2,"method":"save"}}"#);
        assert_eq!(
            calls.said(),
            [r#"{"response":{"id":1,"result":{"asked":{"all":true}}}}"#]
        );
        assert_eq!(calls.methods(), ["list", "save"]);
        assert_eq!(calls.waiting().len(), 1);
        assert!(calls.answer(
            "save",
            Err(Failure {
                code: "busy".into(),
                message: "not now".into(),
            })
        ));
        assert_eq!(
            calls.said(),
            [r#"{"response":{"id":2,"error":{"code":"busy","message":"not now"}}}"#]
        );
        assert!(!calls.answer("save", Ok(json!({}))), "nothing waits");
    }

    #[test]
    fn a_line_the_page_printed_is_kept_and_answered_at_once_and_is_not_one_of_its_calls() {
        let mut calls = Calls::new().on("pencere.log", |_| panic!("never called"));
        calls.heard(
            r#"{"call":{"id":1,"method":"pencere.log","params":{"text":"a\t1","level":"info"}}}"#,
        );
        calls.heard(r#"{"call":{"id":2,"method":"list"}}"#);
        calls.heard(r#"{"call":{"id":3,"method":"pencere.log","params":{"text":"careful \u001b[0m","level":"warn"}}}"#);
        // No level, and one that is not known, are `info`.
        calls.heard(r#"{"call":{"id":4,"method":"pencere.log","params":{"text":"plain"}}}"#);
        calls.heard(
            r#"{"call":{"id":5,"method":"pencere.log","params":{"text":"odd","level":"debug"}}}"#,
        );
        assert_eq!(
            calls.said(),
            [
                r#"{"response":{"id":1,"result":{}}}"#,
                r#"{"response":{"id":3,"result":{}}}"#,
                r#"{"response":{"id":4,"result":{}}}"#,
                r#"{"response":{"id":5,"result":{}}}"#,
            ]
        );
        let logged = |level: &str, text: &str| Logged {
            level: level.to_owned(),
            text: text.to_owned(),
        };
        // The text is kept as the page sent it.
        assert_eq!(
            calls.logged(),
            [
                logged("info", "a\t1"),
                logged("warn", "careful \u{1b}[0m"),
                logged("info", "plain"),
                logged("info", "odd"),
            ]
        );
        // The application's calls are the one `list`, which waits; the lines are none of them.
        assert_eq!(calls.methods(), ["list"]);
        assert_eq!(calls.calls().len(), 1);
        assert_eq!(calls.waiting().len(), 1);
        assert!(calls.noise().is_empty());
    }

    #[test]
    fn what_the_page_leaves_is_held_and_given_back_and_is_not_one_of_its_calls() {
        let mut calls = Calls::new().on("pencere.kept", |_| panic!("never called"));
        calls.opened();
        // A view that has not asked cannot leave a value, and params with none are refused.
        calls.heard(r#"{"call":{"id":1,"method":"pencere.keep","params":{"value":1}}}"#);
        calls.heard(r#"{"call":{"id":2,"method":"pencere.kept"}}"#);
        calls.heard(r#"{"call":{"id":3,"method":"pencere.keep","params":{}}}"#);
        calls.heard(r#"{"call":{"id":4,"method":"pencere.keep","params":{"value":{"tab":2}}}}"#);
        calls.heard(r#"{"call":{"id":5,"method":"list"}}"#);
        let said = calls.said();
        assert!(
            said[0].contains(r#""id":1"#) && said[0].contains("not-read"),
            "{said:?}"
        );
        assert_eq!(said[1], r#"{"response":{"id":2,"result":{"value":null}}}"#);
        assert!(
            said[2].contains(r#""id":3"#) && said[2].contains("bad-params"),
            "{said:?}"
        );
        assert_eq!(said[3], r#"{"response":{"id":4,"result":{}}}"#);
        assert_eq!(calls.kept(), &json!({ "tab": 2 }));
        // The application's calls are the one `list`, which waits.
        assert_eq!(calls.methods(), ["list"]);
        assert_eq!(calls.waiting().len(), 1);
        assert!(calls.noise().is_empty());
        // A value the answer could not carry (one byte over, in the widest answer there is) is
        // refused though its request is within a message's limit, and the one before stays.
        let widest = Message::answer(
            pencere_wire::messages::MAX_ID,
            json!({ "failed": true, "value": "" }),
        )
        .text()
        .len();
        let over = "x".repeat(pencere_wire::messages::MAX_BYTES - widest + 1);
        let request =
            json!({ "call": { "id": 6, "method": "pencere.keep", "params": { "value": over } } })
                .to_string();
        assert!(request.len() <= pencere_wire::messages::MAX_BYTES);
        calls.heard(&request);
        assert!(calls.said()[0].contains("message-too-long"));
        assert_eq!(calls.kept(), &json!({ "tab": 2 }));
    }

    #[test]
    fn a_page_opened_again_is_given_back_what_the_one_before_left_and_is_told_it_failed_once() {
        let mut calls = Calls::new();
        calls.opened();
        calls.heard(r#"{"call":{"id":1,"method":"pencere.kept"}}"#);
        calls.heard(r#"{"call":{"id":2,"method":"pencere.keep","params":{"value":"draft"}}}"#);
        calls.heard(r#"{"call":{"id":3,"method":"slow"}}"#);
        calls.heard(r#"{"subscribe":{"id":4,"topic":"ticks"}}"#);
        calls.said();

        // The terminal starts the view again: what it asked is over, the value stays, the next view
        // has to ask before it may leave one.
        calls.restart();
        assert!(calls.waiting().is_empty(), "the call is given up");
        assert!(calls.calls()[0].cancelled);
        assert!(!calls.subscriptions()[0].live);
        assert!(calls.said().is_empty());
        calls.opened();
        calls.heard(r#"{"call":{"id":1,"method":"pencere.keep","params":{"value":"early"}}}"#);
        calls.heard(r#"{"call":{"id":2,"method":"pencere.kept"}}"#);
        let said = calls.said();
        assert!(said[0].contains("not-read"), "{said:?}");
        assert_eq!(
            said[1],
            r#"{"response":{"id":2,"result":{"value":"draft"}}}"#
        );

        // The page failed and is shown again: that view is told, each time it asks, and not the next.
        calls.restart_after_failure();
        calls.opened();
        for id in [1, 2] {
            calls.heard(&format!(
                r#"{{"call":{{"id":{id},"method":"pencere.kept"}}}}"#
            ));
        }
        assert_eq!(
            calls.said(),
            [
                r#"{"response":{"id":1,"result":{"failed":true,"value":"draft"}}}"#,
                r#"{"response":{"id":2,"result":{"failed":true,"value":"draft"}}}"#,
            ]
        );
        calls.restart();
        calls.opened();
        calls.heard(r#"{"call":{"id":1,"method":"pencere.kept"}}"#);
        assert_eq!(
            calls.said(),
            [r#"{"response":{"id":1,"result":{"value":"draft"}}}"#]
        );
    }

    #[test]
    fn a_call_of_the_log_method_with_no_text_is_no_line_and_is_answered_all_the_same() {
        let mut calls = Calls::new();
        calls.heard(r#"{"call":{"id":1,"method":"pencere.log","params":{"level":"warn"}}}"#);
        calls.heard(r#"{"call":{"id":2,"method":"pencere.log","params":{"text":7}}}"#);
        assert!(calls.logged().is_empty());
        assert!(calls.methods().is_empty());
        assert!(calls.noise().is_empty());
        assert_eq!(
            calls.said(),
            [
                r#"{"response":{"id":1,"result":{}}}"#,
                r#"{"response":{"id":2,"result":{}}}"#,
            ]
        );
    }

    #[test]
    fn a_push_reaches_the_live_subscriptions_of_its_topic_and_a_cancel_ends_one() {
        let mut calls = Calls::new();
        calls.heard(r#"{"subscribe":{"id":3,"topic":"stats"}}"#);
        calls.heard(r#"{"subscribe":{"id":4,"topic":"stats"}}"#);
        calls.heard(r#"{"subscribe":{"id":5,"topic":"other"}}"#);
        assert_eq!(calls.push("stats", &json!(1)), 2);
        assert_eq!(
            calls.said(),
            [
                r#"{"push":{"id":3,"value":1}}"#,
                r#"{"push":{"id":4,"value":1}}"#
            ]
        );
        calls.heard(r#"{"cancel":{"id":3}}"#);
        assert_eq!(calls.push("stats", &json!(2)), 1);
        calls.heard("not a message");
        assert_eq!(calls.noise(), ["not a message"]);
    }
}
