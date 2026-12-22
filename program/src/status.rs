//! What a program tells its terminal about itself outside the messages of its view (specification
//! §7.3): what the view shows (`OSC 2`) and what the program is doing (`OSC 7501`).
//!
//! The program says it with [`crate::ViewControl`] and its page with the calls `pencere.title` and
//! `pencere.status`; both are held here ([`Spoken`]). The loop of a `serve` writes what changed,
//! between two frames ([`Told`]), and keeps ready what takes it back for every way out of the
//! terminal.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use pencere_wire::{base64, text};
use serde_json::Value;

use crate::handlers::{Outbox, Work};
use crate::resume::Wish;

/// The method of the call a page names what its view shows with.
pub(crate) const TITLE_METHOD: &str = "pencere.title";
/// The method of the call a page says what it is doing with.
pub(crate) const STATUS_METHOD: &str = "pencere.status";

/// Saves the terminal's title on its stack (xterm's window operations).
const SAVE_TITLE: &[u8] = b"\x1b[22;2t";
/// Gives the title back.
pub(crate) const RESTORE_TITLE: &[u8] = b"\x1b[23;2t";

// The limits of `OSC 7501`, as the terminals that read it hold a report to them: a report that
// breaks one is dropped whole, so a text is cut and an id is held to them here.
/// The bytes of a `title`, decoded. The title of `OSC 2` is cut to the same.
const MAX_TITLE: usize = 192;
/// The bytes of an `id`.
const MAX_ID: usize = 128;
/// The bytes of one segment of an `id`.
const MAX_SEGMENT: usize = 32;
/// The segments of an `id`.
const MAX_DEPTH: usize = 8;
/// The bytes of an `app`.
const MAX_APP: usize = 32;
/// The records a terminal keeps; a page does not open one past them.
const MAX_RECORDS: usize = 256;

/// What a program is doing, as [`Status`] says it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StatusState {
    /// At rest, waiting for the person's next instruction.
    Idle,
    /// Working.
    Working,
    /// Cannot go on until the person acts.
    Blocked,
    /// Finished, with a result the person has not seen.
    Done,
    /// Failed and stopped.
    Error,
}

impl StatusState {
    const fn word(self) -> &'static str {
        match self {
            Self::Idle => "idle",
            Self::Working => "working",
            Self::Blocked => "blocked",
            Self::Done => "done",
            Self::Error => "error",
        }
    }

    fn of(word: &str) -> Option<Self> {
        [
            Self::Idle,
            Self::Working,
            Self::Blocked,
            Self::Done,
            Self::Error,
        ]
        .into_iter()
        .find(|state| state.word() == word)
    }

    /// Says the program is still there, and so is taken back when it leaves; a result is not.
    const fn live(self) -> bool {
        matches!(self, Self::Idle | Self::Working | Self::Blocked)
    }

    /// Says something is under way, which a page that is gone cannot finish.
    const fn under_way(self) -> bool {
        matches!(self, Self::Working | Self::Blocked)
    }
}

/// What a program is doing, for its terminal to show where the person can see it while they look
/// elsewhere (`OSC 7501`). Said with [`crate::ViewControl::status`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Status {
    /// What the program is doing.
    pub state: StatusState,
    /// How far it has got, 0 to 100.
    pub percent: Option<u8>,
    /// What it calls the work, at most 192 bytes (a longer text is cut).
    pub text: Option<String>,
    /// Which of its works this is: a path of names of letters, digits and `_ . + -` (`copy`,
    /// `build/test`), none for the program's own.
    pub id: Option<String>,
}

impl Status {
    /// A status that says `state` and nothing else.
    #[must_use]
    pub fn new(state: StatusState) -> Self {
        Self {
            state,
            percent: None,
            text: None,
            id: None,
        }
    }

    /// How far the work has got, 0 to 100.
    #[must_use]
    pub fn percent(mut self, percent: u8) -> Self {
        self.percent = Some(percent);
        self
    }

    /// What the program calls the work.
    #[must_use]
    pub fn text(mut self, text: impl Into<String>) -> Self {
        self.text = Some(text.into());
        self
    }

    /// Which of the program's works this is.
    #[must_use]
    pub fn id(mut self, id: impl Into<String>) -> Self {
        self.id = Some(id.into());
        self
    }

    /// The status as it is held and told: cleaned and within the limits.
    fn held(&self) -> Self {
        let id = held_id(self.id.as_deref().unwrap_or_default());
        Self {
            state: self.state,
            percent: self.percent.map(|percent| percent.min(100)),
            text: self.text.as_deref().and_then(|text| clean(text, MAX_TITLE)),
            id: (!id.is_empty()).then_some(id),
        }
    }
}

/// `text` without what a terminal would act on or a person could not see, without the blanks at
/// its ends and at most `most` bytes; none when nothing is left.
fn clean(text: &str, most: usize) -> Option<String> {
    let mut kept = String::new();
    for c in text.chars().filter(|c| !text::is_hostile(*c)) {
        if kept.len() + c.len_utf8() > most {
            break;
        }
        kept.push(c);
    }
    let kept = kept.trim();
    (!kept.is_empty()).then(|| kept.to_owned())
}

fn name_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | '+' | '-')
}

/// `id` within the protocol's limits: what is no name is left out of a segment, and segments that
/// are empty or too many are dropped. Empty is the program's own record.
fn held_id(id: &str) -> String {
    let mut held = String::new();
    let segments = id
        .split('/')
        .map(|segment| {
            segment
                .chars()
                .filter(|c| name_char(*c))
                .take(MAX_SEGMENT)
                .collect::<String>()
        })
        .filter(|segment| !segment.is_empty())
        .take(MAX_DEPTH);
    for segment in segments {
        let separator = usize::from(!held.is_empty());
        if held.len() + separator + segment.len() > MAX_ID {
            break;
        }
        if separator == 1 {
            held.push('/');
        }
        held.push_str(&segment);
    }
    held
}

/// Whether the record `id` is one below `above`, which a `clear` of `above` takes with it.
fn below(id: &str, above: &str) -> bool {
    if above.is_empty() {
        return !id.is_empty();
    }
    id.strip_prefix(above)
        .is_some_and(|rest| rest.starts_with('/'))
}

/// The title the terminal is told for what the view shows: `{program} · {shown}`, or the one of
/// the two there is.
fn titled(program: Option<&str>, shown: Option<&str>) -> Option<String> {
    let program = program.and_then(|name| clean(name, MAX_TITLE));
    let joined = match (program, shown) {
        (Some(program), Some(shown)) => format!("{program} \u{b7} {shown}"),
        (Some(program), None) => program,
        (None, Some(shown)) => shown.to_owned(),
        (None, None) => return None,
    };
    clean(&joined, MAX_TITLE)
}

/// The `app` of the reports of a program called `program`.
fn app_name(program: Option<&str>) -> Option<String> {
    let name: String = program?
        .chars()
        .filter(|c| name_char(*c))
        .take(MAX_APP)
        .collect();
    (!name.is_empty()).then_some(name)
}

fn id_pair(id: &str) -> String {
    if id.is_empty() {
        String::new()
    } else {
        format!(":id={id}")
    }
}

/// The payload of the report of `status`, which is held ([`Status::held`]).
fn report(id: &str, status: &Status, app: Option<&str>) -> String {
    let mut report = format!("state={}{}", status.state.word(), id_pair(id));
    if let Some(percent) = status.percent {
        let _ = write!(report, ":progress={percent}");
    }
    if let Some(app) = app {
        let _ = write!(report, ":app={app}");
    }
    if let Some(text) = &status.text {
        let _ = write!(report, ":title={}", base64::encode(text.as_bytes()));
    }
    report
}

fn status_bytes(report: &str) -> Vec<u8> {
    format!("\x1b]7501;{report}\x1b\\").into_bytes()
}

fn clear_bytes(id: &str) -> Vec<u8> {
    status_bytes(&format!("state=clear{}", id_pair(id)))
}

/// What the params of a `pencere.title` ask: a title, or none for the program's name back. `None`
/// where they ask neither, and the title is left as it is.
pub(crate) fn read_title(params: &Value) -> Option<Option<&str>> {
    if !(params.is_null() || params.is_object()) {
        return None;
    }
    match params.get("title") {
        None | Some(Value::Null) => Some(None),
        Some(Value::String(title)) => Some(Some(title)),
        Some(_) => None,
    }
}

/// What the params of a `pencere.status` say: a status, or none for taking back what was said.
/// `None` where they say neither.
pub(crate) fn read_status(params: &Value) -> Option<Option<Status>> {
    if !(params.is_null() || params.is_object()) {
        return None;
    }
    let state = match params.get("state") {
        None | Some(Value::Null) => return Some(None),
        Some(state) => StatusState::of(state.as_str()?)?,
    };
    let text = |name| params.get(name).and_then(Value::as_str).map(str::to_owned);
    // The casts take a number held to 0 to 100.
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let percent = params
        .get("percent")
        .and_then(Value::as_f64)
        .map(|percent| percent.clamp(0.0, 100.0).round() as u8);
    Some(Some(Status {
        state,
        percent,
        text: text("text"),
        id: text("id"),
    }))
}

/// Who said a status.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Speaker {
    Program,
    Page,
}

/// The words for one id: the program's, and the page's where it spoke last.
#[derive(Debug, Default)]
struct Record {
    program: Option<Status>,
    page: Option<Status>,
}

impl Record {
    fn stands(&self) -> Option<&Status> {
        self.page.as_ref().or(self.program.as_ref())
    }
}

/// What has been said.
#[derive(Debug, Default)]
pub(crate) struct Words {
    /// What the view shows, as last said: none where nothing was said, `Some(None)` where the
    /// program's name alone was asked back.
    title: Option<Option<String>>,
    records: BTreeMap<String, Record>,
    /// How the program is brought back after a restart, which is told beside these
    /// ([`crate::resume`]).
    pub(crate) resume: Wish,
}

impl Words {
    pub(crate) fn name(&mut self, shown: Option<&str>) {
        self.title = Some(shown.and_then(|shown| clean(shown, MAX_TITLE)));
    }

    pub(crate) fn say(&mut self, by: Speaker, status: Option<&Status>) {
        match status {
            Some(status) => {
                let held = status.held();
                let id = held.id.clone().unwrap_or_default();
                // A page is not trusted with the program's memory.
                if by == Speaker::Page
                    && self.records.len() >= MAX_RECORDS
                    && !self.records.contains_key(&id)
                {
                    return;
                }
                let record = self.records.entry(id).or_default();
                match by {
                    Speaker::Program => {
                        record.program = Some(held);
                        record.page = None;
                    }
                    Speaker::Page => record.page = Some(held),
                }
            }
            None => self.records.retain(|_, record| {
                match by {
                    Speaker::Program => record.program = None,
                    Speaker::Page => record.page = None,
                }
                record.stands().is_some()
            }),
        }
    }

    /// The page is gone: what it said was under way is not, and what the program had said of the
    /// same stands again.
    fn page_gone(&mut self) {
        self.records.retain(|_, record| {
            if record.page.as_ref().is_some_and(|s| s.state.under_way()) {
                record.page = None;
            }
            record.stands().is_some()
        });
    }

    fn standing(&self) -> impl Iterator<Item = (&String, &Status)> {
        self.records
            .iter()
            .filter_map(|(id, record)| Some((id, record.stands()?)))
    }

    /// The title the terminal of a program called `program` is told, if anything was said.
    pub(crate) fn title(&self, program: Option<&str>) -> Option<String> {
        titled(program, self.title.as_ref()?.as_deref())
    }

    /// Lets go of the results the terminal has: they stay with it, and are no news for a view
    /// that another `serve` shows.
    fn settle(&mut self, told: &Told) {
        self.records.retain(|id, record| {
            let result = record.stands().is_some_and(|status| !status.state.live());
            !(result
                && told
                    .statuses
                    .get(id)
                    .is_some_and(|(state, _)| !state.live()))
        });
    }

    /// The status that stands for `id` (empty is the program's own).
    pub(crate) fn status(&self, id: &str) -> Option<Status> {
        self.records.get(id)?.stands().cloned()
    }
}

/// What the program and its page say, shared by whoever says it and the loop that writes it.
#[derive(Clone, Debug, Default)]
pub(crate) struct Spoken {
    words: Arc<Mutex<Words>>,
    /// The loop has been told there is something new and has not looked yet.
    pending: Arc<AtomicBool>,
}

impl Spoken {
    /// Changes what is said and, where a loop listens (`outbox`), has it look.
    pub(crate) fn change(&self, outbox: Option<&Outbox>, change: impl FnOnce(&mut Words)) {
        change(&mut self.words.lock().unwrap_or_else(PoisonError::into_inner));
        // One `Said` is enough for any number of changes: the loop reads what stands.
        if let Some(outbox) = outbox
            && !self.pending.swap(true, Ordering::SeqCst)
        {
            outbox.send_without_waiting(Work::Said);
        }
    }

    pub(crate) fn read<T>(&self, read: impl FnOnce(&Words) -> T) -> T {
        read(&self.words.lock().unwrap_or_else(PoisonError::into_inner))
    }

    /// The loop looks now: what changes from here on tells it again. A new loop begins so too.
    pub(crate) fn listen(&self) {
        self.pending.store(false, Ordering::SeqCst);
    }

    /// A `serve` is over, with what `told` the terminal.
    pub(crate) fn settle(&self, told: &Told) {
        self.words
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .settle(told);
    }

    pub(crate) fn page_gone(&self) {
        self.words
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .page_gone();
    }
}

/// What a queued word is about: a newer one of the same takes its place.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Tag {
    /// The title is saved: the word that gives it back is owed from when this is written.
    Save,
    Title,
    /// The title is given back.
    Restore,
    Status(String),
    /// A record and those below it are cleared.
    Clear(String),
    /// How the program is brought back (`OSC 7577`).
    Resume,
}

impl Tag {
    /// Whether a queued word of this tag is one that `newer` takes out of the queue: a clear
    /// takes what was to be said of its records, a title given back the title.
    pub(crate) fn taken_by(&self, newer: &Tag) -> bool {
        match (self, newer) {
            (Self::Title, Tag::Restore) => true,
            (Self::Status(id) | Self::Clear(id), Tag::Clear(above)) => {
                id == above || below(id, above)
            }
            _ => false,
        }
    }
}

/// A word for the terminal: bytes that are no frame.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Word {
    pub(crate) tag: Tag,
    pub(crate) bytes: Vec<u8>,
}

/// What the terminal has been told, so that what changed is written and nothing twice.
#[derive(Debug, Default)]
pub(crate) struct Told {
    title: Option<String>,
    /// The title was saved on the terminal's stack and not given back.
    saved: bool,
    /// By id: the state said, and the report.
    statuses: BTreeMap<String, (StatusState, String)>,
}

impl Told {
    /// What is to be written for the terminal to have `words`, of a program called `program`.
    pub(crate) fn changes(&mut self, words: &Words, program: Option<&str>) -> Vec<Word> {
        let mut out = Vec::new();
        if words.title.is_some() {
            self.retitle(words.title(program), &mut out);
        }
        let app = app_name(program);
        let app = app.as_deref();
        // What no longer stands is taken back first: a clear takes the records below too.
        let gone: Vec<String> = self
            .statuses
            .keys()
            .filter(|id| words.status(id).is_none())
            .cloned()
            .collect();
        for id in gone {
            if !self.statuses.contains_key(&id) {
                continue;
            }
            // Where a record below still stands, this one is put to rest and not cleared.
            if words.standing().any(|(other, _)| below(other, &id)) {
                let rest = Status::new(StatusState::Idle);
                self.report(&id, &rest, app, &mut out);
            } else {
                out.push(Word {
                    tag: Tag::Clear(id.clone()),
                    bytes: clear_bytes(&id),
                });
                self.statuses
                    .retain(|other, _| *other != id && !below(other, &id));
            }
        }
        for (id, status) in words.standing() {
            self.report(id, status, app, &mut out);
        }
        out
    }

    fn retitle(&mut self, title: Option<String>, out: &mut Vec<Word>) {
        match title {
            Some(title) if self.title.as_ref() != Some(&title) => {
                if !self.saved {
                    self.saved = true;
                    out.push(Word {
                        tag: Tag::Save,
                        bytes: SAVE_TITLE.to_vec(),
                    });
                }
                out.push(Word {
                    tag: Tag::Title,
                    bytes: format!("\x1b]2;{title}\x1b\\").into_bytes(),
                });
                self.title = Some(title);
            }
            None if self.saved => {
                out.push(Word {
                    tag: Tag::Restore,
                    bytes: RESTORE_TITLE.to_vec(),
                });
                self.saved = false;
                self.title = None;
            }
            _ => {}
        }
    }

    fn report(&mut self, id: &str, status: &Status, app: Option<&str>, out: &mut Vec<Word>) {
        let report = report(id, status, app);
        if self
            .statuses
            .get(id)
            .is_some_and(|(_, told)| *told == report)
        {
            return;
        }
        out.push(Word {
            tag: Tag::Status(id.to_owned()),
            bytes: status_bytes(&report),
        });
        self.statuses.insert(id.to_owned(), (status.state, report));
    }

    /// The words `dropped` were let go of before they were written: the terminal has what it had
    /// before them. What it has of a record is not known any more, and is taken for something under
    /// way: it is taken back on the way out, and what stands is said again.
    pub(crate) fn unheard(&mut self, dropped: Vec<Tag>) {
        for tag in dropped {
            match tag {
                Tag::Save => self.saved = false,
                Tag::Title => self.title = None,
                Tag::Restore => self.saved = true,
                Tag::Status(id) | Tag::Clear(id) => {
                    self.statuses
                        .insert(id, (StatusState::Working, String::new()));
                }
                // Told whole again where the program goes on (`Session::tell_resume`).
                Tag::Resume => {}
            }
        }
    }

    /// What takes back, on the way out of the terminal, what would go on saying the program is
    /// there: its idle, working and blocked records. Results stay. The title is the caller's to
    /// give back ([`RESTORE_TITLE`]), once the save of it has been written.
    pub(crate) fn unsaid(&self) -> Vec<u8> {
        let mut out = Vec::new();
        let mut cleared: Vec<&str> = Vec::new();
        for (id, (state, _)) in &self.statuses {
            if !state.live() || cleared.iter().any(|above| below(id, above)) {
                continue;
            }
            // A `clear` would take a result below with it.
            if self
                .statuses
                .iter()
                .any(|(other, (state, _))| !state.live() && below(other, id))
            {
                out.extend(status_bytes(&format!("state=idle{}", id_pair(id))));
            } else {
                out.extend(clear_bytes(id));
                cleared.push(id);
            }
        }
        out
    }

    /// Whether the terminal was told nothing that still stands with it.
    pub(crate) fn is_empty(&self) -> bool {
        self.title.is_none() && !self.saved && self.statuses.is_empty()
    }

    /// A view is asked for anew: the terminal may be another one, or have forgotten, so what is
    /// under way is said once more. A result is not: it would be news again. What no longer
    /// stands in `words` is still remembered, to be taken back.
    pub(crate) fn anew(&mut self, words: &Words) {
        self.title = None;
        self.statuses
            .retain(|id, (state, _)| !state.live() || words.status(id).is_none());
    }

    /// What [`Told::unsaid`] gives was written, and the title given back.
    pub(crate) fn taken_back(&mut self) {
        self.title = None;
        self.saved = false;
        self.statuses.retain(|_, (state, _)| !state.live());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// What is said and the bytes it is told with: the TypeScript SDK writes the same.
    const FIXTURE: &str = include_str!("../../spec/draft/fixtures/terminal/status.json");

    /// Does what a step of a case says: a title, a status of the program or of its page, or the
    /// page gone.
    fn take(words: &mut Words, step: &Value) {
        if let Some(title) = step.get("title") {
            words.name(title.as_str());
        }
        for (key, by) in [("status", Speaker::Program), ("page", Speaker::Page)] {
            if let Some(status) = step.get(key) {
                let status = read_status(status).expect("a status the fixture means");
                words.say(by, status.as_ref());
            }
        }
        if step.get("page_gone").is_some() {
            words.page_gone();
        }
    }

    fn text_of(words: &[Word]) -> String {
        words
            .iter()
            .map(|word| String::from_utf8(word.bytes.clone()).expect("text"))
            .collect()
    }

    #[test]
    fn the_fixtures_are_written_byte_for_byte() {
        let fixture: Value = serde_json::from_str(FIXTURE).expect("the fixture");
        for case in fixture["cases"].as_array().expect("the cases") {
            let name = case["name"].as_str().expect("a name");
            let program = case["program"].as_str();
            let mut words = Words::default();
            let mut told = Told::default();
            for step in case["steps"].as_array().expect("the steps") {
                take(&mut words, step);
                if step.get("new_view").is_some() {
                    told.anew(&words);
                }
                let written = if step.get("no_view").is_some() {
                    String::new()
                } else {
                    text_of(&told.changes(&words, program))
                };
                assert_eq!(
                    written,
                    step["writes"].as_str().expect("writes"),
                    "{name}: {step}"
                );
            }
            let mut leaves = String::from_utf8(told.unsaid()).expect("text");
            if told.saved {
                leaves.push_str("\x1b[23;2t");
            }
            assert_eq!(leaves, case["leaves"].as_str().expect("leaves"), "{name}");
        }
    }

    #[test]
    fn a_word_that_did_not_get_out_is_taken_back_and_said_again() {
        let mut words = Words::default();
        let mut told = Told::default();
        words.say(Speaker::Program, Some(&Status::new(StatusState::Working)));
        told.changes(&words, None);
        // The work is over, and neither end of it reached the terminal: it has "working" still.
        for end in [None, Some(Status::new(StatusState::Done))] {
            words.say(Speaker::Program, end.as_ref());
            let dropped = told.changes(&words, None).into_iter().map(|word| word.tag);
            let dropped: Vec<Tag> = dropped.collect();
            assert_eq!(dropped.len(), 1, "{end:?}");
            let had = told.unsaid();
            told.unheard(dropped);
            assert!(
                had.is_empty(),
                "told as said, there was nothing to take back"
            );
            assert_eq!(told.unsaid(), clear_bytes(""), "{end:?}");
            // The terminal is taken again: the result is said, and a clear is not owed.
            told.taken_back();
            let again = text_of(&told.changes(&words, None));
            assert_eq!(again.contains("state=done"), end.is_some(), "{again}");
            words.say(Speaker::Program, Some(&Status::new(StatusState::Working)));
            told.changes(&words, None);
        }
        // Where the program goes on without giving the terminal back, the clear is said again.
        words.say(Speaker::Program, None);
        let dropped = told.changes(&words, None).into_iter().map(|word| word.tag);
        told.unheard(dropped.collect());
        assert_eq!(
            text_of(&told.changes(&words, None)).into_bytes(),
            clear_bytes("")
        );
    }

    #[test]
    fn the_limits_are_those_of_the_protocol() {
        // What `OSC 7501` holds a report to; over one of them a terminal drops the report whole.
        assert_eq!(
            (MAX_TITLE, MAX_ID, MAX_SEGMENT, MAX_DEPTH, MAX_APP),
            (192, 128, 32, 8, 32)
        );
        let long = Status::new(StatusState::Working)
            .text("\u{e9}".repeat(200))
            .id(format!("{}/a b//c", "x".repeat(40)))
            .percent(250)
            .held();
        assert_eq!(MAX_RECORDS, 256);
        let mut words = Words::default();
        for id in 0..=MAX_RECORDS {
            words.say(
                Speaker::Page,
                Some(&Status::new(StatusState::Done).id(id.to_string())),
            );
        }
        assert_eq!(words.standing().count(), MAX_RECORDS);
        // The program's own word is taken past what a page may open.
        words.say(Speaker::Program, Some(&Status::new(StatusState::Done)));
        assert!(words.status("").is_some());
        assert_eq!(long.text.as_deref(), Some("\u{e9}".repeat(96).as_str()));
        assert_eq!(long.id, Some(format!("{}/ab/c", "x".repeat(32))));
        assert_eq!(long.percent, Some(100));
        let deep = Status::new(StatusState::Idle).id("a/".repeat(20)).held();
        assert_eq!(deep.id.as_deref(), Some("a/a/a/a/a/a/a/a"));
        let wide = Status::new(StatusState::Idle)
            .id([
                "y".repeat(32),
                "y".repeat(32),
                "y".repeat(32),
                "y".repeat(32),
            ]
            .join("/"))
            .held();
        assert_eq!(wide.id.map(|id| id.len()), Some(98));
        assert_eq!(app_name(Some("My App! 2")).as_deref(), Some("MyApp2"));
        assert_eq!(app_name(Some(&"n".repeat(40))), Some("n".repeat(32)));
        assert_eq!(app_name(Some("\u{e9}")), None);
        assert_eq!(
            titled(Some("p\u{202e}en"), Some("a\u{1b}]2;x\u{7}b")).as_deref(),
            Some("pen \u{b7} a]2;xb")
        );
        assert_eq!(
            titled(None, Some(&"t".repeat(300))).map(|t| t.len()),
            Some(192)
        );
    }

    #[test]
    fn the_params_of_a_page_say_a_status_or_nothing() {
        assert_eq!(read_status(&Value::Null), Some(None));
        assert_eq!(read_status(&json!({})), Some(None));
        assert_eq!(read_status(&json!({ "state": null })), Some(None));
        assert_eq!(read_status(&json!({ "state": "clear" })), None);
        assert_eq!(read_status(&json!({ "state": 3 })), None);
        assert_eq!(read_status(&json!([1])), None);
        assert_eq!(
            read_status(&json!({ "state": "working", "percent": -4, "text": 7 })),
            Some(Some(Status::new(StatusState::Working).percent(0)))
        );
        assert_eq!(read_title(&Value::Null), Some(None));
        assert_eq!(read_title(&json!({ "title": "a" })), Some(Some("a")));
        assert_eq!(read_title(&json!({ "title": 3 })), None);
        assert_eq!(read_title(&json!("a")), None);
    }

    #[test]
    fn a_clear_takes_the_words_still_queued_for_what_it_takes() {
        let clear = Tag::Clear("a".into());
        assert!(Tag::Status("a".into()).taken_by(&clear));
        assert!(Tag::Status("a/b".into()).taken_by(&clear));
        assert!(!Tag::Status("ab".into()).taken_by(&clear));
        assert!(!Tag::Title.taken_by(&clear));
        assert!(Tag::Status("x".into()).taken_by(&Tag::Clear(String::new())));
        assert!(Tag::Title.taken_by(&Tag::Restore));
        assert!(!Tag::Save.taken_by(&Tag::Restore));
    }
}
