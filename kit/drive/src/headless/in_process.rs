//! A program in this process, with the program library's own handlers (`pencere::Conversation`):
//! the program a page under the headless host speaks to when a test has its `Options` at hand.

use std::collections::BTreeSet;
use std::process::{Command, ExitStatus};
use std::time::{Duration, Instant};

use pencere::{Conversation, Host, Lent, Options, Said, Take};
use pencere_wire::json;
use pencere_wire::messages::{MAX_BYTES, Message};

use super::{Error, Headless, Peer};

/// The most a host takes of what the program said at once, bytes: what a terminal reads at once. A
/// handler that says more waits for the next taking, as it waits for a terminal, and one that never
/// stops cannot hold the host in a single taking.
const READ: usize = 64 * 1024;

/// A program's handlers served in this process — its calls, lanes, topics and control, from the
/// same [`Options`] it gives `pencere::serve`, served by the same code ([`Conversation`]) — as the
/// program a page under the headless host speaks to. What the handlers say comes on their own
/// threads and in their own time: a settling of a page at rest waits for the answers they owe
/// ([`Peer::busy`]), and `Headless::wait_for` for what they say of themselves.
///
/// What the program does to its view ends the page's, as a terminal ends it, and the test opens the
/// page anew with the same program (`Headless::into_peer`) where a terminal would show it again:
///
/// - it **closes** its view: the page's is over (`Error::Closed`), and the program shows none
///   again — a page opened with it after is over at once;
/// - it **shows another** in its place: the page's view is over, and the program speaks to the page
///   opened next with it, as to the view a terminal opens in its place (which of the kinds of view
///   it brings is shown is a terminal's choice: the test opens the page it means to);
/// - it **lends the terminal** to a command, which no terminal runs here: the page's view is over
///   until the test says how the command ended ([`InProcess::lent`], [`InProcess::give_back`]), as a
///   person's editor or shell ends, and the program speaks to the page opened next with it, as to
///   the view a terminal shows again;
/// - the **terminal starts the view again** ([`InProcess::restart`], [`InProcess::restart_after_failure`]),
///   which the program did not ask for: the page's view is over, and the page opened next with the
///   program is the view shown anew, as it is after an update of the terminal or when the page
///   failed, and asks the program for what its page left.
///
/// A page is opened with the program only for a view the program shows: the first, or one it shows
/// anew. A page opened on a view an earlier page had (it ended, or the test put it away) is over at
/// once — the program still holds what the earlier one asked.
pub struct InProcess {
    conversation: Conversation,
    /// What the program said to the page that the host has not taken.
    said: Vec<String>,
    /// The page's calls the program has not answered yet, by their numbers.
    owed: BTreeSet<u64>,
    /// The terminal the program lent to a command, until the test says how it ended.
    lent: Option<Lent>,
    /// Why the page's view is over, once it is; until a page is opened anew.
    over: Option<String>,
    /// The program closed its view: it shows none again.
    ended: bool,
    /// The view the program shows now has had no page yet.
    fresh: bool,
}

/// The call that a message the program said answers, if it is a response. What the program says
/// comes as the wire carries it, escaped, and its size is counted before the escapes (specification
/// §9.3), not on that text, which is [`Message::parse`]'s way and refuses an answer of the size the
/// program may write: a call whose answer was refused would be owed for ever.
fn answered(text: &str) -> Option<u64> {
    if json::unescaped_len(text) > MAX_BYTES || json::too_deep(text) {
        return None;
    }
    match serde_json::from_str::<Message>(text).ok()? {
        Message::Response(response) => Some(response.id),
        _ => None,
    }
}

impl InProcess {
    /// The handlers of `options`, serving a view that is up.
    pub fn new(options: Options) -> Self {
        Self {
            conversation: Conversation::new(options),
            said: Vec::new(),
            owed: BTreeSet::new(),
            lent: None,
            over: None,
            ended: false,
            fresh: true,
        }
    }

    /// The terminal's `welcome` names the host `name` and `version` (specification §5.2): the program
    /// is told as `serve` tells it, by [`Options::on_host`], and its control has it. A terminal says
    /// it once, before the view is used, as the first `welcome` does.
    pub fn welcome(&mut self, name: &str, version: &str) {
        self.conversation.welcome(Some(Host {
            name: name.to_owned(),
            version: version.to_owned(),
        }));
    }

    /// The terminal hands the program `take` (specification §10.9), as a host that has an address,
    /// a file or a folder for it writes a `take`: the page that subscribed to `pencere.take` is
    /// told at its next [`Peer::said`]. Whether the program heard it: not one of a kind it did not
    /// say it takes ([`Options::takes`]), nor one that comes after the page's view is over.
    pub fn hand_over(&mut self, take: &Take) -> bool {
        self.over.is_none() && self.conversation.hand_over(take)
    }

    /// The terminal starts the view again while the program runs on (specification §10.7: it was
    /// updated, or the pane moved to another computer): the page's view is over, with what it had
    /// asked, and the page opened next with this program is the view shown anew. What the page left
    /// with its program (`pencere.keep`) stays. Whether there was a view up to start again: not when
    /// the program closed it or lent the terminal.
    pub fn restart(&mut self) -> bool {
        self.start_again(false)
    }

    /// The page failed and the program shows it again from the start (specification §9.8): as
    /// [`InProcess::restart`], and the `pencere.kept` of the page opened next says `failed`.
    pub fn restart_after_failure(&mut self) -> bool {
        self.start_again(true)
    }

    fn start_again(&mut self, after_failure: bool) -> bool {
        // What the program asked of its view meanwhile (a closing, a lending) is seen first.
        self.take(None);
        if self.ended || self.lent.is_some() {
            return false;
        }
        let started = if after_failure {
            self.conversation.restart_after_failure()
        } else {
            self.conversation.restart()
        };
        if started {
            self.end(
                if after_failure {
                    "the page failed and the program showed it again"
                } else {
                    "the terminal started the view again"
                }
                .to_owned(),
            );
        }
        started
    }

    /// The command the program lent the terminal to, until the test says how it ended
    /// ([`InProcess::give_back`]).
    pub fn lent(&self) -> Option<&Command> {
        self.lent.as_ref().map(Lent::command)
    }

    /// The command the program lent the terminal to ended with `status`: the program is told, and
    /// shows its view again — to the page opened next with it. Whether a command had the terminal.
    pub fn give_back(&mut self, status: ExitStatus) -> bool {
        let Some(lent) = self.lent.take() else {
            return false;
        };
        lent.returned(status);
        // The hand-off is over at the conversation's next word: a reopening the program asked for
        // meanwhile is said then, and is the view shown again, not another.
        self.take(None);
        true
    }

    /// Takes what the program said into what the page is told, at most [`READ`] bytes of it, waiting
    /// `within` for the first of it.
    fn take(&mut self, within: Option<Duration>) {
        let mut next = match within {
            Some(within) => self.conversation.receive(within),
            None => self.conversation.try_receive(),
        };
        let mut taken = 0;
        while let Some(said) = next {
            match said {
                Said::Message(text) => {
                    if let Some(id) = answered(&text) {
                        self.owed.remove(&id);
                    }
                    taken += text.len();
                    self.said.push(text);
                }
                Said::Closed => {
                    self.ended = true;
                    self.end("the program closed its view".to_owned());
                }
                Said::Reopened(_) => {
                    self.end("the program showed its view anew, in place of this one".to_owned());
                }
                Said::HandedOff(lent) => {
                    let program = lent.command().get_program().to_string_lossy().into_owned();
                    self.lent = Some(lent);
                    self.end(format!("the program lent the terminal to `{program}`"));
                }
                // What a later version of the library says, which this one does not know.
                _ => {}
            }
            if taken >= READ {
                return;
            }
            next = self.conversation.try_receive();
        }
    }

    /// The page's view is over: what it asked is (the conversation dropped it). Any view the program
    /// shows from here on is a new one.
    fn end(&mut self, why: String) {
        self.owed.clear();
        self.fresh = true;
        self.over.get_or_insert(why);
    }
}

impl Headless<InProcess> {
    /// The terminal hands the program `take` (specification §10.9) and the page is settled: what the
    /// program pushes to the page that subscribed to `pencere.take` has reached it. Whether the
    /// program heard it ([`InProcess::hand_over`]).
    ///
    /// # Errors
    ///
    /// As [`Headless::settle`].
    pub fn hand_over(&mut self, take: &Take) -> Result<bool, Error> {
        let heard = self.peer_mut().hand_over(take);
        self.settle()?;
        Ok(heard)
    }
}

impl Peer for InProcess {
    fn opened(&mut self) {
        // What the program said to a page that is gone is not this one's.
        self.said.clear();
        self.owed.clear();
        if self.ended || self.lent.is_some() {
            // Over still, as it was.
            return;
        }
        if self.fresh {
            self.fresh = false;
            self.over = None;
        } else {
            self.over = Some(
                "the program's view is an earlier page's: a page is opened anew for a view the \
                 program shows anew"
                    .to_owned(),
            );
        }
    }

    fn heard(&mut self, message: &str) {
        // A page whose view is over speaks to nobody: not to the view the program shows next.
        if self.over.is_some() {
            return;
        }
        let taken = self.conversation.send(message);
        match Message::parse(message) {
            Ok(Message::Call(call)) if taken => {
                self.owed.insert(call.id);
            }
            Ok(Message::Cancel(cancel)) => {
                self.owed.remove(&cancel.id);
            }
            _ => {}
        }
    }

    fn said(&mut self) -> Vec<String> {
        self.take(None);
        std::mem::take(&mut self.said)
    }

    fn busy(&mut self) -> bool {
        !self.owed.is_empty() && self.over.is_none()
    }

    fn wait(&mut self, within: Duration) {
        let deadline = Instant::now() + within;
        while self.said.is_empty() && self.over.is_none() {
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return;
            }
            self.take(Some(left));
        }
    }

    fn closed(&mut self) -> Option<String> {
        self.over.clone()
    }
}

#[cfg(test)]
mod tests {
    use std::thread;
    use std::time::{Duration, Instant};

    use pencere::{Options, ReopenResult, Take, TakeKind, ViewControl};
    use serde_json::{Value, json};

    use super::{InProcess, READ};
    use crate::headless::Peer;

    const ADD: &str = r#"{"call":{"id":2,"method":"add","params":{"a":2,"b":3}}}"#;

    /// Slowly, as a handler may.
    fn adding() -> Options {
        Options::new().call("add", |params, _call| {
            thread::sleep(Duration::from_millis(100));
            let number = |name: &str| params.get(name).and_then(Value::as_i64).unwrap_or(0);
            Ok(json!(number("a") + number("b")))
        })
    }

    /// A program that never stops pushing is taken a terminal's read at a time: its handler waits
    /// for the next taking, and no taking waits for it to stop.
    #[test]
    fn a_program_that_never_stops_pushing_is_taken_a_read_at_a_time() {
        let mut program = InProcess::new(Options::new().topic("count", |_params, subscription| {
            let feed = subscription.clone();
            thread::spawn(move || {
                let mut n = 0u64;
                while feed.push(json!({ "n": n })) {
                    n += 1;
                }
            });
            Ok(())
        }));
        program.opened();
        program.heard(r#"{"subscribe":{"id":1,"topic":"count"}}"#);
        let (mut takings, began) = (0, Instant::now());
        while takings < 3 {
            assert!(
                began.elapsed() < Duration::from_secs(10),
                "nothing was pushed"
            );
            let said = program.said();
            let bytes: usize = said.iter().map(String::len).sum();
            assert!(bytes < READ + 64, "{bytes} bytes taken at once");
            takings += usize::from(!said.is_empty());
        }
    }

    /// An answer is as large as the program may write it counted before the wire's escapes (§9.3),
    /// not as the text it is taken in: one of 300 000 two-byte characters is 1.8 MB of `\u00e9`s
    /// and a message all the same, and the call it answers is no longer owed.
    #[test]
    fn a_large_answer_that_is_within_the_limit_before_the_wire_escapes_it_is_an_answer() {
        let mut program = InProcess::new(
            Options::new().call("big", |_params, _call| Ok(json!("\u{e9}".repeat(300_000)))),
        );
        program.opened();
        program.heard(r#"{"call":{"id":2,"method":"big","params":{}}}"#);
        assert!(program.busy());
        program.wait(Duration::from_secs(10));
        let said = program.said();
        assert_eq!(said.len(), 1, "the answer");
        assert!(
            said[0].len() > 1 << 20,
            "longer than a message as the wire has it"
        );
        assert!(!program.busy(), "the call was answered");
    }

    /// What the terminal hands the program is the page's at once, to the subscription it made.
    #[test]
    fn what_the_terminal_hands_the_program_reaches_the_page_that_subscribed() {
        let mut program = InProcess::new(Options::new().takes(&[TakeKind::Url]));
        program.opened();
        program.heard(r#"{"subscribe":{"id":1,"topic":"pencere.take"}}"#);
        assert!(program.hand_over(&Take::Url("http://localhost:3000/".into())));
        let said = program.said();
        assert_eq!(said.len(), 1, "{said:?}");
        assert_eq!(
            serde_json::from_str::<Value>(&said[0]).expect("JSON"),
            json!({ "push": { "id": 1, "value": { "url": "http://localhost:3000/" } } })
        );
        assert!(
            !program.hand_over(&Take::Folder("/srv".into())),
            "a kind it did not say it takes"
        );
    }

    /// A page speaks to the view it was opened for and no other: the words of a page whose view the
    /// program showed anew reach nobody, the page opened next is the new view's, and a page opened on
    /// a view an earlier page had is over at once.
    #[test]
    fn a_page_speaks_to_the_view_it_was_opened_for_and_no_other() {
        let control = ViewControl::new();
        let mut program = InProcess::new(adding().control(control.clone()));
        program.opened();
        let reopened = thread::spawn(move || control.reopen(None));
        program.wait(Duration::from_secs(5));
        assert!(program.closed().is_some_and(|why| why.contains("anew")));
        assert!(matches!(reopened.join(), Ok(Ok(ReopenResult::Reopened))));
        // Had it reached the new view, the new page's call of the same number would be its double,
        // and the answer the old one's.
        program.heard(r#"{"call":{"id":2,"method":"add","params":{"a":1,"b":1}}}"#);
        program.opened();
        assert_eq!(program.closed(), None);
        program.heard(ADD);
        assert!(program.busy());
        program.wait(Duration::from_secs(5));
        assert_eq!(program.said(), [r#"{"response":{"id":2,"result":5}}"#]);
        program.opened();
        assert!(
            program
                .closed()
                .is_some_and(|why| why.contains("an earlier page's"))
        );
    }
}
