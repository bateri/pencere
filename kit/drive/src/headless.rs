//! A host with no screen: a page run as a terminal runs it — in the kit's sandbox, laid out with the
//! kit's editors, driven by this crate's [`Page`] — with a clock that moves only when the test moves
//! it, a person whose hands are methods, and eyes that read what the page shows as words.
//!
//! ```no_run
//! use pencere_drive::headless::Headless;
//! # fn main() -> Result<(), pencere_drive::headless::Error> {
//! let mut page = Headless::script(r#"return { render = function() return pencere.text("hello") end }"#)
//!     .size(400.0, 300.0)
//!     .open()?;
//! assert!(page.says("hello"));
//! page.press("cmd+f")?; // a key, as a person presses it
//! page.advance(1.5)?; // a second and a half later, every frame and wake on the way drawn and given
//! # Ok(())
//! # }
//! ```
//!
//! **Everything a method does is done when it returns.** The page is told, then driven until it has
//! nothing more to say ([`Headless::settle`]): the module has done everything it was told (the
//! sandbox says so: nothing is waited for by the clock), its images are decoded, its replies are done
//! as a host does them, its program has heard what it said and answered, and the frames that came of
//! it are drawn — all at the time the clock shows. Time moves only by [`Headless::advance`] and
//! [`Headless::idle`], which draw every frame and give every wake on the way as a host's frames
//! would: the kit's timers, the `found` of a search that settles and a language read a piece at a
//! time are as determined as the rest. So is what an editor undoes together, which goes by the same
//! clock: what is typed with no `advance` between is one group, and an `advance` past the editor's
//! pause ([`pencere_editor::UNDO_PAUSE`], a second) puts what is typed after in a group of its own.
//!
//! A page that goes wrong is an [`Error`], with why: a method of a page that ended returns
//! [`Error::Ended`]. The text is measured by a fixed measure ([`Fixed`]: every character the same
//! width) unless the test gives another. The program is a table of calls ([`Calls`]) unless the test
//! gives another [`Peer`] — the program's own handlers in this process (`InProcess`, with the
//! feature `program`), or a program in another process. Every point is the host's: with no strip
//! and no zoom, the page's own.

mod browsing;
mod field;
mod files;
#[cfg(feature = "program")]
mod in_process;
mod peer;

use std::collections::HashMap;
use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, channel};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use pencere_editor::Buffer;
use pencere_sandbox::{Answer, Assets, Fault, Images, ModuleLimits, Program, Runner, Script};
use pencere_view::haptic::Haptic;
use pencere_view::sound::Ask as SoundAsk;
use pencere_view::wire::Kind;
use pencere_view::{
    BrowserAsk, Button, Cursor, DrawList, Drawing, Element, Event, FieldKind, FileEntry,
    FileSource, Fill, Font, GesturePhase, Id, Input, Key, KeyConvention, Keyboard, Laid, Measure,
    Menu, MenuEntry, Metrics, Misspoken, Mods, Open, OpenTarget, Paint, Panel, Phase, Point, Press,
    Rect, Saving, Shortcut, Size, TerminalLook, WallTime,
};

use field::{Done, Held};
pub use files::Files;
#[cfg(feature = "program")]
pub use in_process::InProcess;
pub use peer::{Calls, Heard, LOG_METHOD, Logged, Peer, STATUS_METHOD, Subscription, TITLE_METHOD};
pub use pencere_wire::messages::Error as Failure;
pub use serde_json::Value;

use crate::keyboards;
use crate::reading::{Reading, ReadingInput};
use crate::{
    Browser, CarryOut, Copied, Field, FrameAt, Host, Outline, Page, Route, Setup, Unreachable,
};

/// A frame of a host that draws sixty a second: how far apart [`Headless::advance`] draws the
/// frames of a page that moves, and the soonest after one that the next is drawn.
pub const FRAME: f64 = 1.0 / 60.0;

/// The most rounds of telling and taking one settling goes through before it says the page never
/// came to rest.
const ROUNDS: usize = 1000;

/// The most frames [`Headless::idle`] draws before it says the page never stopped asking for them.
const IDLE_FRAMES: usize = 10_000;

/// Text measured with no fonts: every character `advance` pixels across and a line `line` pixels
/// high, whatever the font and the scale (the engine measures text in the pixels it lays it out in:
/// at a scale of 1, points). By default 7 and 16.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Fixed {
    pub advance: f32,
    pub line: f32,
}

impl Default for Fixed {
    fn default() -> Self {
        Self {
            advance: 7.0,
            line: 16.0,
        }
    }
}

impl Measure for Fixed {
    fn measure(&mut self, _font: &Font, text: &str) -> Metrics {
        #[allow(clippy::cast_precision_loss)]
        let characters = text.chars().count() as f32;
        Metrics {
            width: characters * self.advance,
            height: self.line,
            ascent: self.line * 0.8,
        }
    }
}

/// The environment variable that says, in milliseconds, how long one call of a page may take where
/// the test does not say ([`Opening::limits`]): the floor's 250 ms ([`ModuleLimits::floor`], the
/// least a host gives a page, and so what an author writes a page to) unless it is set.
///
/// That limit is the wall clock's, so a test of what a page shows and does fails for the machine,
/// not for the page, when it runs on one that is busy or slow: a runner that is compiling the
/// interpreter for other tests at the same time takes several times what one at rest does. A gate
/// that runs there sets this to a time the page never takes (`PENCERE_CALL_MS=5000`); a run on a
/// machine at rest leaves it unset and holds the page to the floor. A terminal gives a page more
/// ([`ModuleLimits::default`]), so a page that passes here is within what it will be held to. A
/// value that is not a whole number of milliseconds above zero is not read.
pub const CALL_MS: &str = "PENCERE_CALL_MS";

/// What a page is held to where a test does not say: the floor, with the time a call may take from
/// the environment ([`CALL_MS`]).
fn default_limits() -> ModuleLimits {
    let mut limits = ModuleLimits::floor();
    let said = std::env::var(CALL_MS)
        .ok()
        .and_then(|value| value.trim().parse::<u64>().ok())
        .filter(|ms| *ms > 0);
    if let Some(ms) = said {
        limits.call = Duration::from_millis(ms);
    }
    limits
}

/// The time of day the headless host's clock reads 0 at, unless a test says another
/// ([`Opening::wall_clock`]): 2027-01-15 08:00:00 UTC.
pub const WALL_ORIGIN: f64 = 1_800_000_000.0;

/// The headless host's clock: what the module, the editors and the scrolling read
/// ([`Program::now`]), where the test moves it; and the system it says it is: the time of day,
/// which goes on with the clock, and how its keys are written.
struct Clock {
    now: Mutex<f64>,
    system: System,
    /// How the host's terminal draws its cursor and selection, as the test says: what the page reads
    /// as it asks.
    look: Mutex<TerminalLook>,
    /// What the host draws that not every host does.
    draws: Vec<Drawing>,
    /// The host opens the files a page asks for ([`Opening::opens_files`]).
    opens_files: bool,
}

/// The system the headless host says it runs on.
#[derive(Clone, Copy, Debug)]
struct System {
    /// The time of day when the clock reads 0, Unix seconds.
    wall: f64,
    utc_offset: i32,
    keyboard: KeyConvention,
}

impl Clock {
    fn now(&self) -> f64 {
        *self.now.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn set(&self, now: f64) {
        *self.now.lock().unwrap_or_else(PoisonError::into_inner) = now;
    }
}

impl Program for Clock {
    fn may_say(&self, _bytes: usize) -> bool {
        true
    }

    fn taken(&self, _bytes: usize) {}

    fn now(&self) -> Option<f64> {
        Some(Clock::now(self))
    }

    fn wall_clock(&self) -> WallTime {
        WallTime {
            seconds: self.system.wall + Clock::now(self),
            utc_offset: self.system.utc_offset,
        }
    }

    fn keyboard(&self) -> KeyConvention {
        self.system.keyboard
    }

    fn terminal_look(&self) -> TerminalLook {
        *self.look.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn draws(&self) -> Vec<Drawing> {
        self.draws.clone()
    }

    fn opens_files(&self) -> bool {
        self.opens_files
    }
}

/// What went wrong with a page under the headless host, in words a test's author can act on.
#[derive(Clone, Debug, PartialEq)]
pub enum Error {
    /// The page is gone, and why: it failed, or its module could not be made.
    Ended(Fault),
    /// The page's view is over, and why: its program closed it, or ended ([`Peer::closed`]).
    Closed(String),
    /// Something did not come within the patience the host was given ([`Opening::patience`]).
    Slow {
        what: &'static str,
        waited: Duration,
    },
    /// The page never came to rest: it went on changing at one time for this many rounds.
    Unsettled { rounds: usize },
    /// The page asked for frames or wakes without end, at a time that went on.
    Restless { frames: usize },
    /// Nothing of this name is on the page (its last frame).
    NoSuch(String),
    /// The element is on the page, but a press at its middle reaches something else or nothing: it
    /// is covered, or scrolled out of view.
    Unreachable(String),
    /// No editor and no field has the keyboard.
    NoEditor,
    /// No menu is open to pick from.
    NoMenu,
    /// No panel of the kind is up to choose in.
    NoPanel,
    /// The drag out of the view the test named did not carry that file: no such drag began, or it
    /// said fewer files.
    NoCarriedFile { carry: usize, index: usize },
    /// The open menu has no entry of that place or title.
    NoEntry(String),
    /// A menu is open: it takes the keyboard until an entry is picked or it is closed with escape.
    MenuOpen,
    /// The page cannot be told this command now: it does not list it, or lists it as of no use.
    NoCommand(String),
    /// Not a key a person can press (`cmd+shift+k`, `f5`, `page_down`, `escape`, …).
    NoKey(String),
    /// Keys no key of the named keyboard layout makes.
    NoKeyOn(String, &'static str),
    /// The bundle has no file at the entry it was told to start from.
    NoFile(String),
    /// Not a time to move the clock by: a number of seconds, 0 or more.
    NoTime(f64),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Ended(why) => write!(f, "the page ended: {why}"),
            Self::Closed(why) => write!(f, "the page's view is over: {why}"),
            Self::Slow { what, waited } => write!(f, "{what} within {waited:?}"),
            Self::Unsettled { rounds } => write!(
                f,
                "the page never came to rest: it changed again after each of {rounds} rounds at one time"
            ),
            Self::Restless { frames } => write!(
                f,
                "the page never stopped asking for frames or wakes: {frames} were drawn"
            ),
            Self::NoSuch(name) => write!(f, "nothing named {name:?} is on the page"),
            Self::Unreachable(name) => write!(
                f,
                "{name:?} is on the page, but a press at its middle does not reach it (it is covered or scrolled away)"
            ),
            Self::NoEditor => f.write_str("no editor and no field has the keyboard"),
            Self::NoMenu => f.write_str("no menu is open"),
            Self::NoPanel => f.write_str("no panel of that kind is up"),
            Self::NoCarriedFile { carry, index } => write!(
                f,
                "no drag out of the view, the {carry}th, said it carries a file at {index} (from 0)"
            ),
            Self::NoEntry(entry) => write!(f, "the menu has no entry {entry}"),
            Self::MenuOpen => {
                f.write_str("a menu is open: pick an entry from it, or press escape to close it")
            }
            Self::NoCommand(name) => {
                write!(f, "the page cannot be told the command {name:?} now")
            }
            Self::NoKey(keys) => write!(f, "{keys:?} is not a key a person can press"),
            Self::NoKeyOn(keys, layout) => write!(
                f,
                "{keys:?} cannot be pressed on {layout}: no key of it makes them (with ⌘ or ⌃ held a character that needs ⌥ is no key's, nor is one that shift makes of a key where the keys name shift)"
            ),
            Self::NoFile(path) => write!(f, "the bundle has no file at {path:?}"),
            Self::NoTime(seconds) => write!(f, "{seconds} is not a time the clock can move by"),
        }
    }
}

impl std::error::Error for Error {}

/// Where the keyboard is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Focus {
    /// The page's own keys.
    Page,
    /// The host's text field over the page that has this id.
    Field(Id),
    /// The page's editor of this id.
    Editor(Id),
    /// The host's browser of this id: its keys are the browser's, but for those the page keeps
    /// ([`pencere_view::BrowserOptions::keys`]) and those it has no use for
    /// ([`Headless::browser_unused`]).
    Browser(Id),
}

/// What the page is made of.
enum Source {
    Script(Script),
    /// The script at `entry` of a bundle.
    Bundle {
        files: Arc<dyn Assets>,
        entry: String,
    },
    /// A module the test makes: the page started with what the host sets up.
    Spawn(Box<dyn FnOnce(Setup, Wake) -> Page>),
}

/// What wakes the host, from the module's thread.
type Wake = Box<dyn Fn() + Send + Sync>;

/// A page about to be opened under the headless host: how large its view is, what measures its text,
/// who its program is. [`Opening::open`] opens it.
#[must_use = "a page is opened by `open`"]
pub struct Opening<P: Peer = Calls> {
    source: Source,
    size: Size,
    scale: f64,
    reduce_motion: bool,
    limits: ModuleLimits,
    assets: Option<Arc<dyn Assets>>,
    measure: Box<dyn Measure>,
    start: f64,
    system: System,
    look: TerminalLook,
    draws: Vec<Drawing>,
    opens_files: bool,
    patience: Duration,
    /// Files the program attached before the page opened (`sha256:` names).
    attached: Vec<Arc<[u8]>>,
    /// The host shows browsers ([`Opening::browsers`]).
    browsers: bool,
    peer: P,
}

/// A page under a host with no screen. See the module's documentation.
pub struct Headless<P: Peer = Calls> {
    page: Page,
    clock: Arc<Clock>,
    peer: P,
    woken: Receiver<()>,
    /// The view, in points, and its pixels to a point.
    size: Size,
    scale: f64,
    reduce_motion: bool,
    patience: Duration,
    /// The last frame's list.
    list: DrawList,
    /// The view changed (it was opened, resized): a frame is due.
    dirty: bool,
    seen: Seen,
    /// The files beside the bundle: attached, and given the page.
    beside: Arc<Beside>,
}

/// What the host made of a file an application asked for of a drag out of the view
/// ([`Headless::deliver`]): the place it will write the file to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Delivery {
    /// The handle of the place, which the page was told and passes on to its program.
    pub handle: String,
    /// What the host calls the file: the name the page said, cut to one part of a path, and
    /// another where a file of that name is in the folder (or is to be written there by another of
    /// the files), as the host never replaces a file.
    pub name: String,
    /// Where the file will be: the name, in the folder the test gave.
    pub path: PathBuf,
    /// It is a folder (the page said `folder = true`), whose tree the program writes into the place
    /// ([`Headless::deliver`]): it is built beside `path` and has its name there when the program
    /// says it is whole, never in place of what is there.
    pub folder: bool,
}

/// `name` in `directory`, or the name with ` 2`, ` 3`, … before its extension where a file of that
/// name is there, or is the place of another of the files being delivered (`taken`): a host never
/// replaces a file. Cut to a name a disk takes (255 bytes) where the number makes it longer.
fn free_name(directory: &Path, name: &str, taken: &[PathBuf]) -> String {
    let free = |candidate: &str| {
        let path = directory.join(candidate);
        !taken.contains(&path) && path.symlink_metadata().is_err()
    };
    for number in 1u32.. {
        let candidate = numbered_name(name, number);
        if free(&candidate) {
            return candidate;
        }
    }
    unreachable!("a number is found")
}

/// The `number`th name `name` may have: itself for the first, then `name 2.ext`, `name 3.ext`, …,
/// the number before the extension and the stem cut so that the whole is a name a disk takes (255
/// bytes).
fn numbered_name(name: &str, number: u32) -> String {
    if number <= 1 {
        return name.to_owned();
    }
    let (stem, extension) = match name.rfind('.') {
        Some(at) if at > 0 => name.split_at(at),
        _ => (name, ""),
    };
    let tail = format!(" {number}{extension}");
    let mut end = stem.len().min(255usize.saturating_sub(tail.len()));
    while !stem.is_char_boundary(end) {
        end -= 1;
    }
    format!("{}{tail}", &stem[..end])
}

/// What the host did of what the page asked, and what it keeps of its own.
#[derive(Default)]
struct Seen {
    cursor: Option<Cursor>,
    pasteboard: Option<String>,
    /// Every write to the pasteboard that a page or the person's copy key made, oldest first.
    copies: Vec<Copied>,
    /// Files the page put on the pasteboard ([`Host::copy_files`]), oldest first.
    copied_files: Vec<pencere_view::CopyFiles>,
    opened: Vec<(Open, bool)>,
    /// Every vibration the page asked for, in order, whatever a device would have done with it.
    haptics: Vec<Haptic>,
    /// Every sound the page asked for and the end of every sound, in order, whatever a device would
    /// have done with them: a sound as it was given, with its samples.
    sounds: Vec<SoundAsk>,
    /// How many points larger than the host's text the page last asked to be drawn.
    text_size: i32,
    /// Every drag out of the view the person began, oldest first: the system's drag of what an
    /// element carries, which goes on until the test ends it ([`Headless::finish_carry`]).
    carries: Vec<CarryOut>,
    /// The handle the host made for each file asked for of a drag out of the view, by the drag's
    /// place in `carries` and the file's: what a test that gives one up takes back.
    deliveries: HashMap<(usize, usize), (String, PathBuf)>,
    menu: Option<Menu>,
    closed: bool,
    /// The first rows of a long list found to say words other than the ones they draw.
    misspoken: Vec<Misspoken>,
    /// Where the pointer last was: where a drag that is held ([`Headless::hold_drag`]) is let go.
    at: Option<Point>,
    /// The host's field that has the keyboard, where one has it.
    field: Option<Id>,
    /// A press the host took (a field's, or one that closed a menu): its moves and its release are
    /// the host's too, and never the page's.
    taken: bool,
    /// What the host's fields hold, and what is selected in them.
    fields: HashMap<Id, Held>,
    diagnostics: Vec<String>,
    ended: Option<Fault>,
    sent: Vec<String>,
    /// What the program said to the page.
    received: Vec<String>,
    replies: Vec<Answer>,
    /// The panel the page asked for, while it is up.
    panel: Option<Panel>,
    /// The panels the page asked for while one was up: dropped, as a terminal drops them.
    dropped_panels: usize,
    /// What the page asked of its browsers, oldest first.
    browser_asks: Vec<(Id, BrowserAsk)>,
    /// The keys the browser that had the keyboard was given, oldest first.
    browser_keys: Vec<(Id, Key, Mods)>,
}

/// The files beside the page's bundle, as the headless host holds them: those the test attached
/// (`sha256:` names) and those it gave the page (`file:` and the handle it made). Read only by
/// these names, from this table; every other name is the bundle's.
#[derive(Default)]
struct Beside {
    files: Mutex<HashMap<String, Arc<[u8]>>>,
    /// The handles made so far.
    made: Mutex<u64>,
}

impl Beside {
    fn get(&self, name: &str) -> Option<Arc<[u8]>> {
        self.files
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(name)
            .cloned()
    }

    fn put(&self, name: String, bytes: Arc<[u8]>) {
        self.files
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(name, bytes);
    }

    fn remove(&self, name: &str) -> bool {
        self.files
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(name)
            .is_some()
    }

    /// A handle: 32 lowercase hex digits, made in order, so that a test knows them.
    fn handle(&self) -> String {
        let mut made = self.made.lock().unwrap_or_else(PoisonError::into_inner);
        *made += 1;
        format!("{:032x}", *made)
    }
}

/// The bundle's files, and the files beside it by their names.
struct WithBeside {
    bundle: Option<Arc<dyn Assets>>,
    beside: Arc<Beside>,
}

impl Assets for WithBeside {
    fn read(&self, path: &str) -> Option<Arc<[u8]>> {
        if path.starts_with("sha256:") || path.starts_with("file:") {
            return self.beside.get(path);
        }
        self.bundle.as_ref()?.read(path)
    }

    fn media_type(&self, path: &str) -> Option<String> {
        // A file beside the bundle is never a script.
        if path.contains(':') {
            return None;
        }
        self.bundle.as_ref()?.media_type(path)
    }
}

/// The headless host's pasteboard, for an entry of a menu it performs itself: what it reads there,
/// and what the drive's own entry put on it.
struct ReadPasteboard<'a> {
    pasteboard: Option<&'a str>,
    copied: Option<Copied>,
}

impl Host for ReadPasteboard<'_> {
    fn paste(&mut self) -> Option<String> {
        self.pasteboard.map(str::to_owned)
    }

    fn copy(&mut self, text: String, by_person: bool) {
        self.copied = Some(Copied { text, by_person });
    }
}

/// The headless host as a [`Host`]: what it does with what the page said.
struct Deliver<'a, P> {
    seen: &'a mut Seen,
    peer: &'a mut P,
    /// The fields the host has put over the page: those of the last frame's outline. A real host
    /// has a field of its own only once a frame has laid it out, so a text for another is passed
    /// over, and the keyboard sent to one goes back to the page.
    fields: &'a [Field],
    /// The browsers the host has put on the page, as the last frame laid them out.
    browsers: &'a [Browser],
}

impl<P: Peer> Host for Deliver<'_, P> {
    fn send(&mut self, message: String) {
        self.peer.heard(&message);
        self.seen.sent.push(message);
    }

    fn close(&mut self) {
        self.seen.closed = true;
    }

    fn cursor(&mut self, cursor: Cursor) {
        self.seen.cursor = Some(cursor);
    }

    fn fill(&mut self, field: Id, fill: Fill) {
        if self.fields.iter().any(|laid| laid.id == field) {
            self.seen.fields.entry(field).or_default().fill(&fill);
        }
    }

    fn keyboard(&mut self, to: Keyboard) {
        // An editor's is the drive's, and the drive has given it: a field of the host's that has it
        // is told apart from an editor when the keyboard is used.
        self.seen.field = match to {
            Keyboard::Field(id)
                if self.fields.iter().any(|laid| laid.id == id)
                    || self.browsers.iter().any(|laid| laid.id == id) =>
            {
                Some(id)
            }
            Keyboard::Field(_) | Keyboard::Page => None,
        };
    }

    fn browser(&mut self, browser: Id, ask: BrowserAsk) {
        // A browser the host has not made yet (one the page names in this reply) is passed over, as a
        // field's is.
        if self.browsers.iter().any(|laid| laid.id == browser) {
            self.seen.browser_asks.push((browser, ask));
        }
    }

    fn text_size(&mut self, points: i32) {
        self.seen.text_size = points;
    }

    fn haptic(&mut self, haptic: Haptic) {
        self.seen.haptics.push(haptic);
    }

    fn sound(&mut self, ask: SoundAsk) {
        self.seen.sounds.push(ask);
    }

    fn carry(&mut self, carry: CarryOut) {
        self.seen.carries.push(carry);
    }

    fn copy(&mut self, text: String, by_person: bool) {
        self.seen.pasteboard = Some(text.clone());
        self.seen.copies.push(Copied { text, by_person });
    }

    fn copy_files(&mut self, files: pencere_view::CopyFiles) {
        self.seen.copied_files.push(files);
    }

    fn open(&mut self, open: Open, by_person: bool) {
        self.seen.opened.push((open, by_person));
    }

    fn menu(&mut self, menu: Menu) {
        // One menu is up at a time, as a pane's pop-up is one: a menu asked for while another is
        // open is not shown, and the page is not told (what the person picks is what they saw).
        if self.seen.menu.is_none() {
            self.seen.menu = Some(menu);
        }
    }

    fn panel(&mut self, panel: Panel) {
        if self.seen.panel.is_some() {
            self.seen.dropped_panels += 1;
        } else {
            self.seen.panel = Some(panel);
        }
    }

    fn diagnostic(&mut self, words: String) {
        self.seen.diagnostics.push(words);
    }

    fn ended(&mut self, why: Fault) {
        self.seen.ended = Some(why);
    }
}

impl Headless<Calls> {
    /// A page that is the Lua script `source` (at `page.lua` of a bundle of none but it).
    pub fn script(source: impl Into<String>) -> Opening<Calls> {
        Opening::new(Source::Script(Script {
            path: "page.lua".to_owned(),
            source: source.into().into_bytes(),
            bundle: None,
        }))
    }

    /// A page that is the script at `entry` of the bundle `files`: what it requires and the
    /// pictures it shows are read from it too.
    pub fn bundle(files: impl Assets, entry: &str) -> Opening<Calls> {
        Opening::new(Source::Bundle {
            files: Arc::new(files),
            entry: entry.to_owned(),
        })
    }

    /// The page of the pencere app in `dir`, as its program carries it ([`Files::app`]): its
    /// `src/view/page.lua`, with the rest of `src/view/` and `src/assets/`.
    pub fn app(dir: impl AsRef<Path>) -> Opening<Calls> {
        Self::bundle(Files::app(dir), "page.lua")
    }

    /// A page that is a module the test makes (`make` runs on the module's thread): a page written
    /// in Rust, run as a module is ([`Page::spawn`]).
    pub fn spawn<R: Runner>(
        make: impl FnOnce() -> Result<R, Fault> + Send + 'static,
    ) -> Opening<Calls> {
        Opening::new(Source::Spawn(Box::new(move |setup, wake| {
            Page::spawn(make, setup, wake)
        })))
    }
}

impl Opening<Calls> {
    fn new(source: Source) -> Self {
        Self {
            source,
            size: Size::new(800.0, 600.0),
            scale: 1.0,
            reduce_motion: false,
            limits: default_limits(),
            assets: None,
            measure: Box::new(Fixed::default()),
            start: 0.0,
            system: System {
                wall: WALL_ORIGIN,
                utc_offset: 0,
                keyboard: KeyConvention::Mac,
            },
            look: TerminalLook::default(),
            draws: vec![Drawing::Shadow],
            opens_files: true,
            patience: Duration::from_secs(60),
            attached: Vec::new(),
            browsers: true,
            peer: Calls::new(),
        }
    }
}

impl<P: Peer> Opening<P> {
    /// The view is `width` × `height` points (800 × 600 unless said).
    pub fn size(mut self, width: f32, height: f32) -> Self {
        self.size = Size::new(width, height);
        self
    }

    /// Its pixels to a point (1 unless said).
    pub fn scale(mut self, scale: f64) -> Self {
        self.scale = scale;
        self
    }

    /// The person asked for less motion.
    pub fn reduce_motion(mut self, reduce: bool) -> Self {
        self.reduce_motion = reduce;
        self
    }

    /// What measures the page's text ([`Fixed`] unless said).
    pub fn measure(mut self, measure: impl Measure + 'static) -> Self {
        self.measure = Box::new(measure);
        self
    }

    /// What the page's module is held to (the kit's limits unless said, with the time of a call from
    /// the environment: [`CALL_MS`]).
    pub fn limits(mut self, limits: ModuleLimits) -> Self {
        self.limits = limits;
        self
    }

    /// Where the page's pictures are read from, for a page whose bundle does not say.
    pub fn assets(mut self, assets: impl Assets) -> Self {
        self.assets = Some(Arc::new(assets));
        self
    }

    /// The time on the clock when the page opens (0 unless said).
    pub fn at(mut self, time: f64) -> Self {
        self.start = time;
        self
    }

    /// The time of day the page reads (`pencere.time.wall()`) when the clock reads 0, Unix
    /// seconds, and the person's offset from UTC, seconds: it goes on as the clock does
    /// ([`WALL_ORIGIN`] in UTC unless said).
    pub fn wall_clock(mut self, seconds: f64, utc_offset: i32) -> Self {
        self.system.wall = seconds;
        self.system.utc_offset = utc_offset;
        self
    }

    /// How the host's system makes and writes its keyboard shortcuts (`pencere.keyboard()`, and
    /// what `mod` means): a Mac's unless said.
    pub fn keyboard(mut self, keyboard: KeyConvention) -> Self {
        self.system.keyboard = keyboard;
        self
    }

    /// How the host's terminal draws its cursor and its selection (`pencere.terminal_look()`): none
    /// of it unless said, as a host with no such settings.
    pub fn terminal_look(mut self, look: TerminalLook) -> Self {
        self.look = look;
        self
    }

    /// What the host draws that not every host does (`pencere.draws()`): a soft shadow unless said.
    pub fn draws(mut self, draws: Vec<Drawing>) -> Self {
        self.draws = draws;
        self
    }

    /// Whether the host opens a file or a folder a page asks for (`pencere.has("open.file")`): it does
    /// unless said. A terminal of plain cells opens an address and no file.
    pub fn opens_files(mut self, opens: bool) -> Self {
        self.opens_files = opens;
        self
    }

    /// How long the host waits for what takes real time — the module made and doing what it was
    /// told, an image decoded, a program in another process answering — before it says so
    /// ([`Error::Slow`]): a minute unless said.
    pub fn patience(mut self, patience: Duration) -> Self {
        self.patience = patience;
        self
    }

    /// The program attached `bytes` to the page before it opened (specification §8.8): a picture the
    /// page draws from its first frame, by `sha256:` and the digest the program tells it.
    pub fn attached(mut self, bytes: &[u8]) -> Self {
        self.attached.push(bytes.into());
        self
    }

    /// The program the page speaks to.
    pub fn peer<Q: Peer>(self, peer: Q) -> Opening<Q> {
        Opening {
            source: self.source,
            size: self.size,
            scale: self.scale,
            reduce_motion: self.reduce_motion,
            limits: self.limits,
            assets: self.assets,
            measure: self.measure,
            start: self.start,
            system: self.system,
            look: self.look,
            draws: self.draws,
            opens_files: self.opens_files,
            patience: self.patience,
            attached: self.attached,
            browsers: self.browsers,
            peer,
        }
    }

    /// Opens the page and drives it until it is at rest: its first page drawn, what it asked of its
    /// program answered.
    ///
    /// # Errors
    ///
    /// The page ended before it was at rest ([`Error::Ended`]: a script's error is its file and its
    /// line), or did not come to rest ([`Error::Slow`], [`Error::Unsettled`]); the bundle has no
    /// file at the entry ([`Error::NoFile`]).
    pub fn open(self) -> Result<Headless<P>, Error> {
        let clock = Arc::new(Clock {
            now: Mutex::new(self.start),
            system: self.system,
            look: Mutex::new(self.look),
            draws: self.draws,
            opens_files: self.opens_files,
        });
        let beside = Arc::new(Beside::default());
        for bytes in self.attached {
            let name = format!("sha256:{}", pencere_wire::bundle::Digest::of(&bytes));
            beside.put(name, bytes);
        }
        let bundle = self.assets.or_else(|| match &self.source {
            Source::Script(script) => script.bundle.clone(),
            Source::Bundle { files, .. } => Some(Arc::clone(files)),
            Source::Spawn(_) => None,
        });
        let setup = Setup {
            limits: self.limits,
            program: Arc::clone(&clock) as Arc<dyn Program>,
            assets: Some(Arc::new(WithBeside {
                bundle,
                beside: Arc::clone(&beside),
            })),
            measure: self.measure,
            ..Setup::default()
        };
        let (told, woken) = channel();
        let told = Mutex::new(told);
        let wake = move || {
            let _ = told.lock().unwrap_or_else(PoisonError::into_inner).send(());
        };
        let mut page = match self.source {
            Source::Script(script) => Page::script(script, setup, wake),
            Source::Spawn(start) => start(setup, Box::new(wake)),
            Source::Bundle { files, entry } => {
                let source = files
                    .read(&entry)
                    .ok_or_else(|| Error::NoFile(entry.clone()))?;
                let script = Script {
                    path: entry,
                    source: source.to_vec(),
                    bundle: Some(files),
                };
                Page::script(script, setup, wake)
            }
        };
        page.record(true);
        page.set_carry(true);
        page.set_browsers(self.browsers);
        let mut headless = Headless {
            page,
            clock,
            peer: self.peer,
            woken,
            size: self.size,
            scale: self.scale,
            reduce_motion: self.reduce_motion,
            patience: self.patience,
            list: DrawList::default(),
            dirty: false,
            seen: Seen::default(),
            beside,
        };
        headless.peer.opened();
        // The line that stands for the page, which asks the module for its first.
        headless.frame();
        headless.settle()?;
        Ok(headless)
    }
}

impl<P: Peer> Headless<P> {
    // --- Settling and the clock ------------------------------------------------------------------

    /// Drives the page until it has nothing more to say at the time the clock shows: what the module
    /// was told done, its images decoded, its replies done, its program's answers told it, and the
    /// frames that came of it drawn. Every method that tells the page something settles it before
    /// it returns; a test that tells the page through [`Headless::page_mut`] settles it itself.
    ///
    /// # Errors
    ///
    /// The page ended ([`Error::Ended`]), something did not come within the host's patience
    /// ([`Error::Slow`]), or the page went on changing ([`Error::Unsettled`]).
    pub fn settle(&mut self) -> Result<(), Error> {
        self.take(true)
    }

    /// How long the host waits for what takes real time from the next settling on, as
    /// [`Opening::patience`] says for the opening: a test that opens the page with the patience
    /// every test has (a page opens in the time a busy machine gives it) and then wants a program
    /// that does not answer found out sooner gives the shorter patience here, once the page is
    /// open.
    pub fn set_patience(&mut self, patience: Duration) {
        self.patience = patience;
    }

    /// Settles the page, drawing the frames that come of it where `frames` (a view that is not seen
    /// draws none).
    fn take(&mut self, frames: bool) -> Result<(), Error> {
        let settling = Instant::now();
        for _ in 0..ROUNDS {
            if let Some(why) = &self.seen.ended {
                return Err(Error::Ended(why.clone()));
            }
            if !self.page.module().flush(self.patience) {
                return Err(Error::Slow {
                    what: "the page did not do what it was told",
                    waited: self.patience,
                });
            }
            // The images decoded and drawn at their sizes: what the drive takes of them (and the
            // wake it is given for them) is the drive's, so the host looks only at whether any is
            // still on its way.
            let began = Instant::now();
            while self.page.images().is_some_and(Images::busy) {
                if began.elapsed() > self.patience {
                    return Err(Error::Slow {
                        what: "the page's images were not decoded",
                        waited: self.patience,
                    });
                }
                let _ = self.woken.recv_timeout(Duration::from_millis(2));
            }
            // The sounds the page asked for that are decoded on a thread of their own: waited for
            // as long as the page waits for them (a sound not decoded by then is dropped, and the
            // author told), never past the host's patience.
            while self.page.sounds_waiting() {
                if began.elapsed() > self.patience {
                    return Err(Error::Slow {
                        what: "the page's sounds were not decoded",
                        waited: self.patience,
                    });
                }
                let _ = self.woken.recv_timeout(Duration::from_millis(2));
            }
            let drained = self.page.drain();
            let framing = frames && (self.dirty || drained.redraw || self.page.unsettled());
            self.seen.replies.extend(drained.replies.iter().cloned());
            drained.deliver(&mut Deliver {
                seen: &mut self.seen,
                peer: &mut self.peer,
                fields: self.page.fields(),
                browsers: self.page.browsers(),
            });
            // A program that owes the page an answer is given the time it takes, all of the
            // settling's patience at the most: one that says nothing in all of it never answered.
            // Not while the page moves: what it waits for may be what the page goes on to say at a
            // later frame, which only a clock that moves draws.
            let waits = self.peer.busy() && !self.page.animating();
            if waits {
                let left = self.patience.saturating_sub(settling.elapsed());
                if left.is_zero() {
                    return Err(Error::Slow {
                        what: "the program did not answer the page",
                        waited: self.patience,
                    });
                }
                self.peer.wait(left);
            }
            let said = self.peer.said();
            let posted = !said.is_empty();
            for message in said {
                self.page.message(&message);
                self.seen.received.push(message);
            }
            if let Some(why) = &self.seen.ended {
                return Err(Error::Ended(why.clone()));
            }
            if let Some(why) = self.peer.closed() {
                return Err(Error::Closed(why));
            }
            if framing {
                self.frame();
            } else if !posted && !waits && !self.page.sounds_waiting() {
                // What the host was woken for is all taken.
                while self.woken.try_recv().is_ok() {}
                if self.seen.misspoken.is_empty()
                    && let Some(laid) = self.page.laid()
                {
                    self.seen.misspoken = laid.misspoken_rows();
                }
                return Ok(());
            }
        }
        Err(Error::Unsettled { rounds: ROUNDS })
    }

    /// The time on the host's clock, seconds.
    pub fn now(&self) -> f64 {
        self.clock.now()
    }

    /// Moves the clock `seconds` on, as a host's time goes: every frame the page wants on the way is
    /// drawn at its time — a page that moves at sixty a second, one that asked to be drawn or woken
    /// at its time, a caret's blink — the page woken where its time came, and settled at each; and a
    /// frame at the end.
    ///
    /// # Errors
    ///
    /// Not a time ([`Error::NoTime`]), or as [`Headless::settle`].
    pub fn advance(&mut self, seconds: f64) -> Result<(), Error> {
        if !(seconds.is_finite() && seconds >= 0.0) {
            return Err(Error::NoTime(seconds));
        }
        let end = self.now() + seconds;
        while let Some(next) = self.next_frame(true, true).filter(|next| *next < end) {
            self.clock.set(next);
            self.frame();
            self.settle()?;
        }
        self.clock.set(end);
        self.frame();
        self.settle()
    }

    /// Moves the clock on until the page asks for nothing more — no wake, no time to be drawn at,
    /// nothing moving that comes to an end — drawing every frame on the way as [`Headless::advance`]
    /// does (a caret's blink and the scroll bars going are the host's, and do not keep it; nor does
    /// what moves for as long as it is on the page, a spin: it is drawn on the way of what ends, and
    /// is not waited for). How many frames that took.
    ///
    /// # Errors
    ///
    /// The page never stopped asking ([`Error::Restless`]), or as [`Headless::settle`].
    pub fn idle(&mut self) -> Result<usize, Error> {
        let mut frames = 0;
        while let Some(next) = self.next_frame(false, false) {
            frames += 1;
            if frames > IDLE_FRAMES {
                return Err(Error::Restless { frames });
            }
            self.clock.set(next);
            self.frame();
            self.settle()?;
        }
        Ok(frames)
    }

    /// Moves the clock to the next time the page asked for — to be woken or drawn at, or a frame on
    /// for a page that moves; a frame after now at the soonest — and draws that frame, the page
    /// woken where its time came: whether the page asked for one. (A caret's blink and the scroll
    /// bars going are the host's, and are not one.)
    ///
    /// # Errors
    ///
    /// As [`Headless::settle`].
    pub fn step(&mut self) -> Result<bool, Error> {
        let Some(next) = self.next_frame(false, true) else {
            return Ok(false);
        };
        self.clock.set(next);
        self.frame();
        self.settle()?;
        Ok(true)
    }

    /// The view is not seen for `seconds`: no frame is drawn, and the host wakes the page from a
    /// clock of its own as a host does while its view is out of sight — at the time the page asked
    /// for, a second after the last wake at the soonest ([`Page::wake_unseen`]); what the page says
    /// meanwhile is taken and done as ever. The view is seen again after it: the next frame is drawn
    /// by [`Headless::advance`] or [`Headless::step`].
    ///
    /// # Errors
    ///
    /// Not a time ([`Error::NoTime`]), or as [`Headless::settle`].
    pub fn hide(&mut self, seconds: f64) -> Result<(), Error> {
        if !(seconds.is_finite() && seconds >= 0.0) {
            return Err(Error::NoTime(seconds));
        }
        let end = self.now() + seconds;
        for _ in 0..IDLE_FRAMES {
            let now = self.now();
            // The wake, if its time has come; then what it brought, and the time the page asks for
            // now (asked again at the same time, which gives no second wake).
            self.page.wake_unseen(now);
            self.take(false)?;
            match self.page.wake_unseen(now) {
                Some(next) if next > now && next <= end => self.clock.set(next),
                _ => {
                    self.clock.set(end);
                    return self.take(false);
                }
            }
        }
        Err(Error::Restless {
            frames: IDLE_FRAMES,
        })
    }

    /// The page is asked for itself again, now, as a host asks a view shown anew: what it shows
    /// of what changed in it with no reply that asked for a frame (a count a timer keeps).
    ///
    /// # Errors
    ///
    /// As [`Headless::settle`].
    pub fn refresh(&mut self) -> Result<(), Error> {
        self.page.refresh();
        self.settle()
    }

    /// Waits, as long as `within` of the machine's own time, for the page to come to what `done`
    /// says of it — a frame drawn at a time a frame later each round, what its program says taken
    /// as it comes: for a program in another process ([`Peer::wait`]), which speaks on the clock of
    /// the machine and not on this host's.
    ///
    /// # Errors
    ///
    /// It did not come to it within the time ([`Error::Slow`]), or as [`Headless::settle`].
    pub fn wait_for(
        &mut self,
        within: Duration,
        mut done: impl FnMut(&Self) -> bool,
    ) -> Result<(), Error> {
        let began = Instant::now();
        loop {
            if done(self) {
                return Ok(());
            }
            if began.elapsed() > within {
                return Err(Error::Slow {
                    what: "the page did not come to what was waited for",
                    waited: within,
                });
            }
            self.tick()?;
        }
    }

    /// Gives a program that keeps its own time a moment to say something (at most twenty
    /// milliseconds of the machine's time), takes what it said, and moves the clock a frame on:
    /// one round of [`Headless::wait_for`], for a test that waits for what it looks for in its own
    /// way.
    ///
    /// # Errors
    ///
    /// As [`Headless::advance`].
    pub fn tick(&mut self) -> Result<(), Error> {
        self.peer.wait(Duration::from_millis(20));
        self.advance(FRAME)
    }

    /// The earliest of the times the page itself asked for: to be woken at, or drawn at.
    pub fn asks_at(&self) -> Option<f64> {
        self.page.asks_at()
    }

    /// When the next frame is wanted, a frame after this one at the soonest: what the page asked
    /// for, what moves (`forever`: and what moves for as long as it is on the page, a spin), and
    /// where `host` the host's own (the caret's blink, the bars).
    fn next_frame(&self, host: bool, forever: bool) -> Option<f64> {
        let after = self.now() + FRAME;
        let asked = if host {
            self.page.wake_at()
        } else {
            self.page.asks_at()
        };
        let moves = if forever {
            self.page.animating()
        } else {
            self.page.animating_to_rest()
        };
        let next = if moves {
            Some(asked.map_or(after, |asked| asked.min(after)))
        } else {
            asked
        };
        next.map(|next| next.max(after))
    }

    /// A frame of the page, now.
    fn frame(&mut self) {
        let at = FrameAt {
            size: (self.pixels(self.size.w), self.pixels(self.size.h)),
            scale: self.scale,
            now: self.now(),
            reduce_motion: self.reduce_motion,
        };
        let painted = self.page.frame(at);
        self.list = painted.list;
        self.dirty = false;
        // The fields this frame laid out are the host's now, and what replies asked of them before
        // it is told them, in order.
        let mut host = Deliver {
            seen: &mut self.seen,
            peer: &mut self.peer,
            fields: self.page.fields(),
            browsers: self.page.browsers(),
        };
        for held in painted.held {
            held.deliver(&mut host);
        }
        // The pictures drawn as a host draws them: their pixels asked for at the size they are
        // drawn at, and as far as they are seen (an SVG is drawn at it), which the next settling
        // waits for.
        if let Some(images) = self.page.images() {
            for item in &self.list.items {
                if let Paint::Image(picture) = item {
                    let _ = images.picture(picture);
                }
            }
        }
    }

    // --- The keyboard ------------------------------------------------------------------------------

    /// The person presses `key` with `mods`, and where it went: as a host does it, to the host's
    /// field that has the keyboard, else to the page's editor that has it (the page's command for
    /// the key first, the editor's own, then the text: the character typed as the system's handling
    /// of text would, `Copy` and `Cut` to the host's pasteboard, `Paste` from it), else to the page
    /// (its command for the key first). A key into a host's field is [`Route::NotEditor`].
    ///
    /// # Errors
    ///
    /// A menu is open ([`Error::MenuOpen`]; escape closes it), or as [`Headless::settle`].
    pub fn key(&mut self, press: Press) -> Result<Route, Error> {
        let (key, mods) = (press.key, press.mods);
        if self.seen.menu.is_some() {
            if key == Key::Escape {
                self.seen.menu = None;
                return Ok(Route::NotEditor);
            }
            return Err(Error::MenuOpen);
        }
        if let Focus::Field(field) = self.focus() {
            self.field_key(field, press);
            self.settle()?;
            return Ok(Route::NotEditor);
        }
        if let Focus::Browser(browser) = self.focus() {
            self.browser_key(browser, press);
            self.settle()?;
            return Ok(Route::NotEditor);
        }
        let route = self.page.key(press);
        match &route {
            Route::Type => {
                if let Key::Character(typed) = key {
                    self.page.editors().type_text(&typed.to_string());
                }
            }
            Route::Copy(text) | Route::Cut(text) => {
                self.seen.pasteboard = Some(text.clone());
                self.seen.copies.push(Copied {
                    text: text.clone(),
                    // A key the page chose for a copy (`keymap = { f6 = "copy" }`) is not the
                    // person's word for writing the pasteboard; the system's own is.
                    by_person: pencere_view::copy_key(key, mods),
                });
            }
            Route::Paste => {
                if let Some(text) = self.seen.pasteboard.clone() {
                    self.page.editors().paste(&text);
                }
            }
            Route::NotEditor | Route::Command(_) | Route::Page | Route::Done => {}
        }
        self.settle()?;
        Ok(route)
    }

    /// The person presses the keys `keys` say, as a page writes a command's (`cmd+shift+k`, `f5`,
    /// `page_down`, `escape`, `a`, and `mod+s` with the main modifier of the system the host says
    /// it is), on a US keyboard: the key of the layout that makes them, as a host tells it
    /// ([`Headless::key`], [`Press`]). A character no key of the layout types is pressed as written,
    /// the same character twice; see [`Headless::press_on`] for a layout that holds the keys to what
    /// its keys type.
    ///
    /// # Errors
    ///
    /// Not keys ([`Error::NoKey`]), or as [`Headless::key`].
    pub fn press(&mut self, keys: &str) -> Result<Route, Error> {
        let shortcut = Shortcut::parse_for(keys, self.clock.system.keyboard)
            .ok_or_else(|| Error::NoKey(keys.to_owned()))?;
        let press = keyboards::Layout::us()
            .press_for(&shortcut)
            .unwrap_or_else(|| Press::new(shortcut.key, shortcut.mods));
        self.key(press)
    }

    /// The person presses the keys `keys` say on the keyboard `layout`: some key of it that makes
    /// them ([`keyboards::Layout::presses_for`]), as that key is told to the page (`key`, what it
    /// typed; `base`, what it types alone). Keys no key of the layout makes (`cmd+[` on a Turkish
    /// keyboard, which types `[` with ⌥ only) cannot be pressed there.
    ///
    /// # Errors
    ///
    /// Not keys ([`Error::NoKey`]), keys the layout has no key for ([`Error::NoKeyOn`]), or as
    /// [`Headless::key`].
    pub fn press_on(&mut self, keys: &str, layout: &keyboards::Layout) -> Result<Route, Error> {
        let shortcut = Shortcut::parse_for(keys, self.clock.system.keyboard)
            .ok_or_else(|| Error::NoKey(keys.to_owned()))?;
        let press = layout
            .press_for(&shortcut)
            .ok_or_else(|| Error::NoKeyOn(keys.to_owned(), layout.title()))?;
        self.key(press)
    }

    /// The rows of the page's long lists whose words, as their lists say them (`words`), were not
    /// the ones drawn: what a copy of rows that are not on the page would get wrong. Those of the
    /// first time the page came to rest with any. Empty where it had none.
    pub fn check_words(&self) -> &[Misspoken] {
        &self.seen.misspoken
    }

    /// What is wrong with the keys the page binds on the layouts there are ([`keyboards::audit`]):
    /// those that cannot be pressed on one of them as they are written, signs ⌥ changes and keys
    /// bateri keeps from a page. Each with where it is bound. Empty where the page has none.
    pub fn check_keys(&self) -> Vec<(keyboards::Problem, keyboards::Source)> {
        self.page.laid().map(keyboards::audit).unwrap_or_default()
    }

    /// The person types `text`, a key at a time ([`Headless::key`]): a line break is the enter key,
    /// a tab the tab key.
    ///
    /// # Errors
    ///
    /// As [`Headless::key`].
    pub fn type_text(&mut self, text: &str) -> Result<(), Error> {
        for typed in text.chars() {
            let key = match typed {
                '\n' => Key::Enter,
                '\t' => Key::Tab,
                other => Key::Character(other),
            };
            self.key(Press::new(key, Mods::default()))?;
        }
        Ok(())
    }

    /// What the system's handling of text gives the editor or the field that has the keyboard in
    /// one piece — what an input method commits: no key is pressed for it.
    ///
    /// # Errors
    ///
    /// Neither an editor nor a field has the keyboard ([`Error::NoEditor`]), or as
    /// [`Headless::settle`].
    pub fn insert_text(&mut self, text: &str) -> Result<(), Error> {
        match self.focus() {
            Focus::Field(field) => {
                let held = self.seen.fields.entry(field).or_default();
                held.insert(text);
                let held = held.text.clone();
                self.page.text(field, &held);
            }
            Focus::Editor(_) => self.page.editors().type_text(text),
            Focus::Page | Focus::Browser(_) => return Err(Error::NoEditor),
        }
        self.settle()
    }

    /// The person pastes `text`: it is put on the host's pasteboard and ⌘V pressed.
    ///
    /// # Errors
    ///
    /// As [`Headless::key`].
    pub fn paste(&mut self, text: &str) -> Result<(), Error> {
        self.seen.pasteboard = Some(text.to_owned());
        self.key(Press::new(
            Key::Character('v'),
            Mods {
                command: true,
                ..Mods::default()
            },
        ))
        .map(drop)
    }

    /// An input method composes `text` in the editor that has the keyboard: the part of it selected
    /// (where it starts, how long, in units of UTF-16) and the range of the document it replaces
    /// (`None`: what it composed before, else the selection).
    ///
    /// # Errors
    ///
    /// No editor has the keyboard ([`Error::NoEditor`]), or as [`Headless::settle`].
    pub fn compose(
        &mut self,
        text: &str,
        selected: (usize, usize),
        replace: Option<(usize, usize)>,
    ) -> Result<(), Error> {
        if self.page.focused_editor().is_none() {
            return Err(Error::NoEditor);
        }
        self.page.editors().compose(text, selected, replace);
        self.settle()
    }

    /// The person puts the keyboard in the page's editor named `name` some way other than a click
    /// (the tab key, a screen reader): its caret stays where it was.
    ///
    /// # Errors
    ///
    /// No editor of that name ([`Error::NoSuch`]), or as [`Headless::settle`].
    pub fn focus_editor(&mut self, name: &str) -> Result<(), Error> {
        let id = Id::named(name);
        if self.page.editor(id).is_none() {
            return Err(Error::NoSuch(name.to_owned()));
        }
        if self.seen.field.take().is_some() {
            self.page.focus(None);
        }
        self.page.editors().focus(Some(id));
        self.settle()
    }

    /// The person selects from `anchor` to `head` (characters of the document) of the page's editor
    /// named `name`, which takes the keyboard: as a click there and a drag, without the pointer.
    ///
    /// # Errors
    ///
    /// No editor of that name ([`Error::NoSuch`]), or as [`Headless::settle`].
    pub fn select(&mut self, name: &str, anchor: usize, head: usize) -> Result<(), Error> {
        let id = Id::named(name);
        if self.page.editor(id).is_none() {
            return Err(Error::NoSuch(name.to_owned()));
        }
        if self.seen.field.take().is_some() {
            self.page.focus(None);
        }
        self.page
            .editors()
            .select(id, vec![pencere_view::edit::Range::new(anchor, head)]);
        self.settle()
    }

    /// The caret of the page's editor named `name` put at `at` (a character of the document), the
    /// editor taking the keyboard: [`Headless::select`] of nothing.
    ///
    /// # Errors
    ///
    /// As [`Headless::select`].
    pub fn caret_to(&mut self, name: &str, at: usize) -> Result<(), Error> {
        self.select(name, at, at)
    }

    /// The editor that has the keyboard does `command`, as one of its keys or an entry of the host's
    /// menus does (`EditCommand::ToggleFold`, `Undo`, a move by a word).
    ///
    /// # Errors
    ///
    /// No editor has the keyboard ([`Error::NoEditor`]), or as [`Headless::settle`].
    pub fn edit(&mut self, command: pencere_view::edit::EditCommand) -> Result<(), Error> {
        if self.page.focused_editor().is_none() {
            return Err(Error::NoEditor);
        }
        self.page.editors().command(command);
        self.settle()
    }

    /// The input method is done: what it composed stays, as typed.
    ///
    /// # Errors
    ///
    /// As [`Headless::settle`].
    pub fn unmark(&mut self) -> Result<(), Error> {
        self.page.editors().unmark();
        self.settle()
    }

    /// A key typed into the host's field `field`, as a field of a system takes it (a stand-in's,
    /// [`field`]): what the field has a use for where its caret is, it does, the page told what it
    /// holds when that changed; any other key is the page's (its command first), by the kit's rule
    /// ([`pencere_view::FieldState::takes`]).
    fn field_key(&mut self, field: Id, press: Press) {
        let (key, mods) = (press.key, press.mods);
        let kind = self
            .page
            .fields()
            .iter()
            .find(|held| held.id == field)
            .map_or(FieldKind::Line, |held| held.kind);
        let held = self.seen.fields.entry(field).or_default();
        match held.key(kind, key, mods, &mut self.seen.pasteboard) {
            Done::Passed => self.page.input(Input::key(press)),
            Done::Moved => {}
            Done::Changed => {
                let text = held.text.clone();
                self.page.text(field, &text);
            }
        }
    }

    // --- The pointer -------------------------------------------------------------------------------

    /// The person clicks the middle of the element named `name`.
    ///
    /// # Errors
    ///
    /// No such element ([`Error::NoSuch`]), or one a click there does not reach
    /// ([`Error::Unreachable`]), or as [`Headless::settle`].
    pub fn click(&mut self, name: &str) -> Result<(), Error> {
        let at = self.reach(name)?;
        self.click_with(at, Button::Left, 1)
    }

    /// The person clicks the element named `name` twice, as a double click.
    ///
    /// # Errors
    ///
    /// As [`Headless::click`].
    pub fn double_click(&mut self, name: &str) -> Result<(), Error> {
        let at = self.reach(name)?;
        self.click_with(at, Button::Left, 1)?;
        self.click_with(at, Button::Left, 2)
    }

    /// The person clicks the element named `name` with the right button.
    ///
    /// # Errors
    ///
    /// As [`Headless::click`].
    pub fn right_click(&mut self, name: &str) -> Result<(), Error> {
        let at = self.reach(name)?;
        self.click_with(at, Button::Right, 1)
    }

    /// The person presses the cell of column `column` at line `line` (from 0) of the editor named
    /// `editor`, with `button`, and lets go.
    ///
    /// # Errors
    ///
    /// No such cell: the editor has no such column, or the line is not in view
    /// ([`Error::NoSuch`]); or as [`Headless::settle`].
    pub fn click_gutter(
        &mut self,
        editor: &str,
        column: &str,
        line: usize,
        button: Button,
    ) -> Result<(), Error> {
        let cell = self
            .gutter_cell(editor, column, line)
            .ok_or_else(|| Error::NoSuch(format!("{column} at line {line} of {editor}")))?;
        let at = Point::new(cell.x + cell.w / 2.0, cell.y + cell.h / 2.0);
        self.click_with(at, button, 1)
    }

    /// The pointer moves to the cell of column `column` at line `line` of the editor named `editor`.
    ///
    /// # Errors
    ///
    /// As [`Headless::click_gutter`].
    pub fn hover_gutter(&mut self, editor: &str, column: &str, line: usize) -> Result<(), Error> {
        let cell = self
            .gutter_cell(editor, column, line)
            .ok_or_else(|| Error::NoSuch(format!("{column} at line {line} of {editor}")))?;
        self.pointer(Input::Move {
            at: Point::new(cell.x + cell.w / 2.0, cell.y + cell.h / 2.0),
            mods: self.page.mods(),
        })
    }

    /// Where the cell of column `column` at line `line` of the editor named `editor` is, the host's
    /// points, as of the last frame; none where it is not in view.
    pub fn gutter_cell(&self, editor: &str, column: &str, line: usize) -> Option<Rect> {
        self.page.gutter_cell(Id::named(editor), column, line)
    }

    /// Where the gap the editor named `editor` keeps open for the zone named `zone` is, the host's
    /// points, as of the last frame.
    pub fn zone(&self, editor: &str, zone: &str) -> Option<Rect> {
        let zone = Id::named(zone);
        self.page
            .zones(Id::named(editor))
            .into_iter()
            .find(|(id, _)| *id == zone)
            .map(|(_, rect)| rect)
    }

    /// Where the range the page named `name` in the editor named `editor` is, the host's points, as
    /// of the last frame; none where there is no such range or it is not on a line that shows.
    pub fn anchor_rect(&self, editor: &str, name: &str) -> Option<Rect> {
        self.page.anchor_rect(Id::named(editor), name)
    }

    /// The person holds the modifiers `mods` (and nothing else) down: what the page and its editors do
    /// of them, as the host tells the drive of them.
    ///
    /// # Errors
    ///
    /// As [`Headless::settle`].
    pub fn hold(&mut self, mods: Mods) -> Result<(), Error> {
        self.pointer(Input::Mods(mods))
    }

    /// The person lets every modifier go.
    ///
    /// # Errors
    ///
    /// As [`Headless::settle`].
    pub fn release(&mut self) -> Result<(), Error> {
        self.pointer(Input::Mods(Mods::default()))
    }

    /// The person clicks at `at` (the host's points) with `mods` held: a press and its release.
    ///
    /// # Errors
    ///
    /// As [`Headless::settle`].
    pub fn click_holding(&mut self, at: Point, mods: Mods) -> Result<(), Error> {
        self.pointer(Input::Mods(mods))?;
        self.pointer(Input::Press {
            at,
            button: Button::Left,
            mods,
            count: 1,
        })?;
        self.pointer(Input::Release {
            at,
            button: Button::Left,
            mods,
        })
    }

    /// The pointer moves to `x`, `y` points from the top-left corner of the element named `name` and
    /// rests there as long as an editor that hears of it takes to tell the page (the clock moves on
    /// to it, a frame at the time): what a person's pointer does over a word.
    ///
    /// # Errors
    ///
    /// No such element ([`Error::NoSuch`]), or as [`Headless::settle`].
    pub fn dwell(&mut self, name: &str, x: f32, y: f32) -> Result<(), Error> {
        let bounds = self
            .bounds(name)
            .ok_or_else(|| Error::NoSuch(name.to_owned()))?;
        self.pointer(Input::Move {
            at: Point::new(bounds.x + x, bounds.y + y),
            mods: self.page.mods(),
        })?;
        match self.page.rest_due() {
            Some(due) => self.advance((due - self.now()).max(0.0)),
            None => Ok(()),
        }
    }

    /// The person clicks `x`, `y` points from the top-left corner of the element named `name`.
    ///
    /// # Errors
    ///
    /// No such element ([`Error::NoSuch`]), or a click there does not reach it
    /// ([`Error::Unreachable`]), or as [`Headless::settle`].
    pub fn click_in(&mut self, name: &str, x: f32, y: f32) -> Result<(), Error> {
        let bounds = self
            .bounds(name)
            .ok_or_else(|| Error::NoSuch(name.to_owned()))?;
        let at = Point::new(bounds.x + x, bounds.y + y);
        if !self.reaches(name, at) {
            return Err(Error::Unreachable(name.to_owned()));
        }
        self.click_at(at)
    }

    /// The person clicks at `at`, the host's points.
    ///
    /// # Errors
    ///
    /// As [`Headless::settle`].
    pub fn click_at(&mut self, at: Point) -> Result<(), Error> {
        self.click_with(at, Button::Left, 1)
    }

    /// A press and its release at `at` with `button`, the `count`th of a run of clicks.
    fn click_with(&mut self, at: Point, button: Button, count: u32) -> Result<(), Error> {
        self.pointer(Input::Press {
            at,
            button,
            mods: Mods::default(),
            count,
        })?;
        self.pointer(Input::Release {
            at,
            button,
            mods: Mods::default(),
        })
    }

    /// The pointer moves to the middle of the element named `name`.
    ///
    /// # Errors
    ///
    /// As [`Headless::click`].
    pub fn hover(&mut self, name: &str) -> Result<(), Error> {
        let at = self.reach(name)?;
        self.pointer(Input::Move {
            at,
            mods: self.page.mods(),
        })
    }

    /// The pointer moves to `at`, the host's points.
    ///
    /// # Errors
    ///
    /// As [`Headless::settle`].
    pub fn move_to(&mut self, at: Point) -> Result<(), Error> {
        self.pointer(Input::Move {
            at,
            mods: self.page.mods(),
        })
    }

    /// The pointer leaves the page.
    ///
    /// # Errors
    ///
    /// As [`Headless::settle`].
    pub fn leave(&mut self) -> Result<(), Error> {
        self.pointer(Input::Leave)
    }

    /// The person drags from the middle of the element named `from` to the middle of the one named
    /// `to`, the button held through moves on the way.
    ///
    /// # Errors
    ///
    /// As [`Headless::click`].
    pub fn drag(&mut self, from: &str, to: &str) -> Result<(), Error> {
        let start = self.reach(from)?;
        let end = self
            .bounds(to)
            .ok_or_else(|| Error::NoSuch(to.to_owned()))?;
        self.drag_between(start, middle(end))
    }

    /// The person drags from `from` to `to`, the host's points: pressed, moved there in steps, let
    /// go.
    ///
    /// # Errors
    ///
    /// As [`Headless::settle`].
    pub fn drag_between(&mut self, from: Point, to: Point) -> Result<(), Error> {
        self.press_and_move(from, to)?;
        self.pointer(Input::Release {
            at: to,
            button: Button::Left,
            mods: self.page.mods(),
        })
    }

    /// The person takes hold of the element named `from` and moves to the middle of the one named
    /// `to`, and does not let go: the page is as it is while a hand holds a drag there (the card at
    /// the pointer, the rows faint, the pointer's shape). It goes on with [`Headless::move_to`], ends
    /// with [`Headless::let_go`] or with the escape key ([`Headless::press`]).
    ///
    /// # Errors
    ///
    /// As [`Headless::click`].
    pub fn hold_drag(&mut self, from: &str, to: &str) -> Result<(), Error> {
        let start = self.reach(from)?;
        let end = self
            .bounds(to)
            .ok_or_else(|| Error::NoSuch(to.to_owned()))?;
        self.hold_drag_between(start, middle(end))
    }

    /// The person takes hold at `from` and moves to `to`, the host's points, and does not let go
    /// ([`Headless::hold_drag`]).
    ///
    /// # Errors
    ///
    /// As [`Headless::settle`].
    pub fn hold_drag_between(&mut self, from: Point, to: Point) -> Result<(), Error> {
        self.press_and_move(from, to)
    }

    /// The person lets go of the button where the pointer is, which ends a drag that is held
    /// ([`Headless::hold_drag`]); a click where none is.
    ///
    /// # Errors
    ///
    /// As [`Headless::settle`].
    pub fn let_go(&mut self) -> Result<(), Error> {
        let at = self.seen.at.unwrap_or_default();
        self.pointer(Input::Release {
            at,
            button: Button::Left,
            mods: self.page.mods(),
        })
    }

    /// The button goes down at `from` and the pointer moves to `to` in steps, the button held.
    fn press_and_move(&mut self, from: Point, to: Point) -> Result<(), Error> {
        const STEPS: u8 = 8;
        self.pointer(Input::Press {
            at: from,
            button: Button::Left,
            mods: Mods::default(),
            count: 1,
        })?;
        for step in 1..=STEPS {
            let part = f32::from(step) / f32::from(STEPS);
            self.pointer(Input::Move {
                at: Point::new(
                    from.x + (to.x - from.x) * part,
                    from.y + (to.y - from.y) * part,
                ),
                mods: self.page.mods(),
            })?;
        }
        Ok(())
    }

    /// The person drags the element named `from` out of the view, to `to` (the host's points,
    /// where the view ends and the terminal's other panes or another application begin): pressed at
    /// its middle and moved there in steps. An element that says what it carries
    /// ([`Headless::carries`]) hands the drag to the system once the pointer has moved far enough
    /// (or, if the page also drags it, once it is outside the view), and the page hears no more of
    /// the pointer until the test ends the drag ([`Headless::finish_carry`]); any other is let go
    /// at `to` as a drag of the page's is.
    ///
    /// # Errors
    ///
    /// As [`Headless::click`].
    pub fn drag_out(&mut self, from: &str, to: Point) -> Result<(), Error> {
        let start = self.reach(from)?;
        let before = self.seen.carries.len();
        self.press_and_move(start, to)?;
        if self.seen.carries.len() == before {
            self.pointer(Input::Release {
                at: to,
                button: Button::Left,
                mods: self.page.mods(),
            })?;
        }
        Ok(())
    }

    /// Every drag out of the view the person began, oldest first (what the host starts the system's
    /// drag with: the words or the path, the address, where the pointer was and the element's
    /// room).
    pub fn carries(&self) -> &[CarryOut] {
        &self.seen.carries
    }

    /// The system's drag out of the view is over, `done` where something took what it carried: the
    /// page is told ([`Page::carried`]) and hears the pointer again.
    ///
    /// # Errors
    ///
    /// As [`Headless::settle`].
    pub fn finish_carry(&mut self, done: bool) -> Result<(), Error> {
        self.page.carried(done);
        self.settle()
    }

    /// The application the `carry`th drag out of the view ([`Headless::carries`], from 0) was let go
    /// on asks for its `index`th file (from 0, of those the element said it carries): the host makes a
    /// place for it in `directory`, under its name cut to one part of a path (the page's word is
    /// never a path the host writes to) and another name where a file of that name is already there
    /// (the host replaces none), and the page is told ([`Page::delivering`]) the handle and the
    /// name. Asked for again, the file has the new place and the first is taken back. What the program then writes by the handle (`files.send`) is written there, and the
    /// file has its name once the last piece has. Where the entry is a folder the place is a folder's
    /// ([`Delivery::folder`], specification §8.12): the program writes its tree by the handle
    /// (`files.send_folder`), and the folder has its name when the program says it is whole. `None` where nothing is left of the name to give
    /// the file: the page is told that file will not be written.
    ///
    /// The page may be told after [`Headless::finish_carry`], as an application asks once the drag
    /// is let go, and for each file, in any order.
    ///
    /// # Errors
    ///
    /// [`Error::NoCarriedFile`] where no such drag or file is, and as [`Headless::settle`].
    pub fn deliver(
        &mut self,
        carry: usize,
        index: usize,
        directory: &Path,
    ) -> Result<Option<Delivery>, Error> {
        let (id, name, folder) = self.carried_file(carry, index)?;
        let drag = self.drag_of(carry);
        // Asked for again, the file has the place it is given now: the one before is taken back.
        if let Some((before, _)) = self.seen.deliveries.remove(&(carry, index)) {
            self.peer.displace(&before);
        }
        let taken: Vec<PathBuf> = self
            .seen
            .deliveries
            .values()
            .map(|(_, path)| path.clone())
            .collect();
        let delivery = pencere_wire::carry::file_name(&name).map(|name| {
            let name = free_name(directory, &name, &taken);
            Delivery {
                handle: self.beside.handle(),
                path: directory.join(&name),
                name,
                folder,
            }
        });
        if let Some(delivery) = &delivery {
            if folder {
                self.peer
                    .place_folder(&delivery.handle, delivery.path.clone());
            } else {
                self.peer.place(&delivery.handle, delivery.path.clone());
            }
            self.seen.deliveries.insert(
                (carry, index),
                (delivery.handle.clone(), delivery.path.clone()),
            );
        }
        let place = delivery.as_ref().map(|delivery| Saving {
            handle: delivery.handle.clone(),
            name: delivery.name.clone(),
        });
        self.page.delivering(id, drag, index, place);
        self.settle()?;
        Ok(delivery)
    }

    /// The person gave up the `index`th file of the `carry`th drag out of the view in the
    /// application that asked for it (Finder's progress, closed): the host takes the place it made
    /// for it back, throws away what was written there, and the page is told that file will not be
    /// written ([`Page::delivering`], with no place). A file the host made no place for is told so
    /// as well.
    ///
    /// # Errors
    ///
    /// [`Error::NoCarriedFile`] where no such drag or file is, and as [`Headless::settle`].
    pub fn give_up_delivery(&mut self, carry: usize, index: usize) -> Result<(), Error> {
        let (id, _, _) = self.carried_file(carry, index)?;
        let drag = self.drag_of(carry);
        if let Some((handle, _)) = self.seen.deliveries.remove(&(carry, index)) {
            self.peer.displace(&handle);
        }
        self.page.delivering(id, drag, index, None);
        self.settle()
    }

    /// The number the page gave the `carry`th drag ([`CarryOut::drag`]).
    fn drag_of(&self, carry: usize) -> u64 {
        self.seen.carries.get(carry).map_or(0, |out| out.drag)
    }

    /// The element, the name and whether it is a folder, of the `index`th file the `carry`th drag
    /// out of the view said.
    fn carried_file(&self, carry: usize, index: usize) -> Result<(Id, String, bool), Error> {
        self.seen
            .carries
            .get(carry)
            .and_then(|out| {
                out.carry
                    .files
                    .get(index)
                    .map(|file| (out.id, file.name.clone(), file.folder))
            })
            .ok_or(Error::NoCarriedFile { carry, index })
    }

    /// The wheel turns over the middle of the element named `name`, by `dx` and `dy` points
    /// (positive: the content moves left and up).
    ///
    /// # Errors
    ///
    /// As [`Headless::click`].
    pub fn wheel(&mut self, name: &str, dx: f32, dy: f32) -> Result<(), Error> {
        let at = self.reach(name)?;
        self.wheel_at(at, dx, dy)
    }

    /// The wheel turns over `at`, the host's points.
    ///
    /// # Errors
    ///
    /// As [`Headless::settle`].
    pub fn wheel_at(&mut self, at: Point, dx: f32, dy: f32) -> Result<(), Error> {
        self.page.wheel(at, dx, dy, Phase::Wheel, false);
        self.settle()
    }

    /// The fingers of a trackpad move over `at`, the host's points, by `dx` and `dy` points (as
    /// [`Headless::wheel_at`]), `phase` the part of the gesture it is.
    ///
    /// # Errors
    ///
    /// As [`Headless::settle`].
    pub fn trackpad_at(&mut self, at: Point, dx: f32, dy: f32, phase: Phase) -> Result<(), Error> {
        self.page.wheel(at, dx, dy, phase, true);
        self.settle()
    }

    /// A whole pinch over the middle of the element named `name`: the fingers come to the trackpad,
    /// move so that the content is `1 + by` times as large, and leave.
    ///
    /// # Errors
    ///
    /// As [`Headless::click`].
    pub fn pinch(&mut self, name: &str, by: f32) -> Result<(), Error> {
        let at = self.reach(name)?;
        self.pinch_at(at, by)
    }

    /// A whole pinch over `at`, the host's points: [`Headless::pinch`].
    ///
    /// # Errors
    ///
    /// As [`Headless::settle`].
    pub fn pinch_at(&mut self, at: Point, by: f32) -> Result<(), Error> {
        self.magnify_at(at, 0.0, GesturePhase::Begin)?;
        self.magnify_at(at, by, GesturePhase::Move)?;
        self.magnify_at(at, 0.0, GesturePhase::End)
    }

    /// One event of a pinch over `at`, the host's points: the content `1 + by` times as large as at
    /// the last, `phase` the part of the gesture it is.
    ///
    /// # Errors
    ///
    /// As [`Headless::settle`].
    pub fn magnify_at(&mut self, at: Point, by: f32, phase: GesturePhase) -> Result<(), Error> {
        self.page.magnify(at, by, phase);
        self.settle()
    }

    /// A double tap with two fingers over the middle of the element named `name`.
    ///
    /// # Errors
    ///
    /// As [`Headless::click`].
    pub fn smart_magnify(&mut self, name: &str) -> Result<(), Error> {
        let at = self.reach(name)?;
        self.smart_magnify_at(at)
    }

    /// A double tap with two fingers over `at`, the host's points.
    ///
    /// # Errors
    ///
    /// As [`Headless::settle`].
    pub fn smart_magnify_at(&mut self, at: Point) -> Result<(), Error> {
        self.page.smart_magnify(at);
        self.settle()
    }

    /// A rotation by `degrees` (counter-clockwise is positive) over the middle of the element named
    /// `name`: the fingers come, turn and leave.
    ///
    /// # Errors
    ///
    /// As [`Headless::click`].
    pub fn rotate(&mut self, name: &str, degrees: f32) -> Result<(), Error> {
        let at = self.reach(name)?;
        self.rotate_at(at, degrees)
    }

    /// A rotation over `at`, the host's points: [`Headless::rotate`].
    ///
    /// # Errors
    ///
    /// As [`Headless::settle`].
    pub fn rotate_at(&mut self, at: Point, degrees: f32) -> Result<(), Error> {
        self.page.rotate(at, 0.0, GesturePhase::Begin);
        self.settle()?;
        self.page.rotate(at, degrees, GesturePhase::Move);
        self.settle()?;
        self.page.rotate(at, 0.0, GesturePhase::End);
        self.settle()
    }

    /// A swipe of three fingers, one step: `dx` and `dy` are −1, 0 or 1.
    ///
    /// # Errors
    ///
    /// As [`Headless::settle`].
    pub fn swipe(&mut self, dx: i32, dy: i32) -> Result<(), Error> {
        self.page.swipe(dx, dy);
        self.settle()
    }

    /// The force of a press on a trackpad over the middle of the element named `name`: `stage` 0, 1
    /// or 2 and `pressure` from 0 to 1.
    ///
    /// # Errors
    ///
    /// As [`Headless::click`].
    pub fn force(&mut self, name: &str, stage: u8, pressure: f32) -> Result<(), Error> {
        let at = self.reach(name)?;
        self.force_at(at, stage, pressure)
    }

    /// The force of a press over `at`, the host's points: [`Headless::force`].
    ///
    /// # Errors
    ///
    /// As [`Headless::settle`].
    pub fn force_at(&mut self, at: Point, stage: u8, pressure: f32) -> Result<(), Error> {
        self.page.pressure(at, stage, pressure);
        self.settle()
    }

    /// The person clicks the element named `name` with a button of the pointer beyond the third
    /// (`button` 4 is the first of them, a mouse's "back"): it goes down and comes up.
    ///
    /// # Errors
    ///
    /// As [`Headless::click`].
    pub fn click_extra(&mut self, name: &str, button: u8) -> Result<(), Error> {
        let at = self.reach(name)?;
        self.click_extra_at(at, button)
    }

    /// The same at `at`, the host's points.
    ///
    /// # Errors
    ///
    /// As [`Headless::settle`].
    pub fn click_extra_at(&mut self, at: Point, button: u8) -> Result<(), Error> {
        for down in [true, false] {
            let mods = self.page.mods();
            self.pointer(Input::Extra {
                at,
                button,
                down,
                mods,
            })?;
        }
        Ok(())
    }

    /// How many times the size the page gave it the content of the box named `name` is shown at:
    /// 1 for a box that does not zoom ([`Headless::pinch`] over one that does changes it).
    ///
    /// # Errors
    ///
    /// No such box, or one that does not scroll ([`Error::NoSuch`]).
    pub fn zoom_of(&self, name: &str) -> Result<f32, Error> {
        self.page
            .laid()
            .and_then(|laid| laid.scroll_extent(Id::named(name)))
            .map(|extent| extent.zoom)
            .ok_or_else(|| Error::NoSuch(name.to_owned()))
    }

    /// How far the box named `name` scrolls and how far it is scrolled, as of the last frame; for an
    /// editor, how tall its row is. None where there is no such box, or it does not scroll.
    pub fn scroll_extent(&self, name: &str) -> Option<pencere_view::Extent> {
        self.page
            .laid()
            .and_then(|laid| laid.scroll_extent(Id::named(name)))
    }

    /// The box named `name` scrolled down to `y` points, as the wheel over it takes it there.
    ///
    /// # Errors
    ///
    /// No such box, or one that does not scroll ([`Error::NoSuch`]), or as [`Headless::click`].
    pub fn scroll_to(&mut self, name: &str, y: f32) -> Result<(), Error> {
        let offset = self
            .page
            .laid()
            .and_then(|laid| laid.scroll_extent(Id::named(name)))
            .map(|extent| extent.offset.y)
            .ok_or_else(|| Error::NoSuch(name.to_owned()))?;
        let zoom = self.page.placement().zoom;
        self.wheel(name, 0.0, (y - offset) * zoom)
    }

    /// The person does `input` with the pointer or a key, as it is: a press in a host's field gives
    /// the field the keyboard and is the field's, to its release; a press elsewhere takes the
    /// keyboard back to the page; a press while a menu is open closes the menu, and is not the
    /// page's.
    ///
    /// # Errors
    ///
    /// As [`Headless::settle`].
    pub fn pointer(&mut self, input: Input) -> Result<(), Error> {
        if let Input::Press { at, .. } | Input::Move { at, .. } | Input::Release { at, .. } = input
        {
            self.seen.at = Some(at);
        }
        if self.seen.taken {
            match input {
                Input::Release { .. } => {
                    self.seen.taken = false;
                    return self.settle();
                }
                Input::Move { .. } | Input::Leave => return self.settle(),
                _ => self.seen.taken = false,
            }
        }
        if let Input::Press { at, .. } = input {
            if self.seen.menu.take().is_some() {
                self.seen.taken = true;
                return self.settle();
            }
            // (A field something is drawn over is not shown by a host, and a press there is on what
            // covers it.)
            let field = self
                .page
                .fields()
                .iter()
                .find(|field| !field.covered && contains(field.rect, at))
                .map(|field| field.id);
            if let Some(field) = field {
                self.seen.taken = true;
                if self.focus() != Focus::Field(field) {
                    self.seen.field = Some(field);
                    self.page.focus(Some(field));
                }
                return self.settle();
            }
            // A browser is the host's, drawn over the page: a press in it is its own, to its release,
            // and gives it the keyboard. One that page content covers there is not pressed.
            let browser = self
                .page
                .browsers()
                .iter()
                .find(|browser| {
                    !browser.hidden && contains(browser.rect, at) && self.reaches_id(browser.id, at)
                })
                .map(|browser| browser.id);
            if let Some(browser) = browser {
                self.seen.taken = true;
                if self.focus() != Focus::Browser(browser) {
                    self.seen.field = Some(browser);
                    self.page.focus(Some(browser));
                }
                return self.settle();
            }
            if self.seen.field.take().is_some() {
                self.page.focus(None);
            }
        }
        self.page.input(input);
        self.settle()
    }

    /// The middle of the element named `name`, where a press there reaches it.
    fn reach(&self, name: &str) -> Result<Point, Error> {
        self.page.reach(Id::named(name)).map_err(|why| match why {
            Unreachable::Absent => Error::NoSuch(name.to_owned()),
            Unreachable::Covered => Error::Unreachable(name.to_owned()),
        })
    }

    /// Whether a press at `at` (the host's points) reaches the element named `name`.
    fn reaches(&self, name: &str, at: Point) -> bool {
        self.reaches_id(Id::named(name), at)
    }

    /// As [`Headless::reaches`], for the element of `id`.
    fn reaches_id(&self, id: Id, at: Point) -> bool {
        self.page.reaches(id, at)
    }

    // --- What else the host does -------------------------------------------------------------------

    /// The person asks for the page's command named `name` from the host's list of what the page can
    /// be told to do now.
    ///
    /// # Errors
    ///
    /// The page does not list it now, or lists it as of no use ([`Error::NoCommand`]), or as
    /// [`Headless::settle`].
    pub fn command(&mut self, name: &str) -> Result<(), Error> {
        let id = Id::named(name);
        let listed = self
            .page
            .outline()
            .commands
            .iter()
            .any(|command| command.id == id && command.enabled);
        if !listed {
            return Err(Error::NoCommand(name.to_owned()));
        }
        self.page.command(id);
        self.settle()
    }

    /// The person (a screen reader, an agent) asks for the command `command` on the element named
    /// `target`: one of the actions the element lists.
    ///
    /// # Errors
    ///
    /// The page has no such element in what is read ([`Error::NoSuch`]), or it lists no such action,
    /// or one that is of no use now ([`Error::NoCommand`]), or as [`Headless::settle`].
    pub fn command_on(&mut self, target: &str, command: &str) -> Result<(), Error> {
        let (target_id, id) = (Id::named(target), Id::named(command));
        let item = self
            .page
            .outline()
            .accessible
            .iter()
            .find(|item| item.id == Some(target_id))
            .ok_or_else(|| Error::NoSuch(target.to_owned()))?;
        if !item
            .detail
            .actions
            .iter()
            .any(|action| action.id == id && action.enabled)
        {
            return Err(Error::NoCommand(command.to_owned()));
        }
        self.page.command_on(id, target_id);
        self.settle()
    }

    /// `target` is to be shown, as a screen reader's move to it or an agent's request says: the
    /// element named so, or, with `index` (from 1), that row of the list, table or tree of that name.
    ///
    /// # Errors
    ///
    /// As [`Headless::settle`].
    pub fn reveal(&mut self, target: &str, index: Option<u32>) -> Result<(), Error> {
        self.page.reveal(Id::named(target), index);
        self.settle()
    }

    /// The person picks the `index`th entry (from 0, separators counted) of the menu the page asked
    /// for.
    ///
    /// # Errors
    ///
    /// No menu is open ([`Error::NoMenu`]), it has no entry there ([`Error::NoEntry`]), or as
    /// [`Headless::settle`].
    pub fn pick(&mut self, index: usize) -> Result<(), Error> {
        let menu = self.seen.menu.as_ref().ok_or(Error::NoMenu)?;
        let serial = menu.serial;
        if !matches!(
            menu.entries.get(index),
            Some(MenuEntry::Item { enabled: true, .. } | MenuEntry::Paste { enabled: true, .. })
        ) {
            return Err(Error::NoEntry(index.to_string()));
        }
        self.seen.menu = None;
        // The host's part of an entry it performs itself is its pasteboard, read here.
        let mut host = ReadPasteboard {
            pasteboard: self.seen.pasteboard.as_deref(),
            copied: None,
        };
        self.page.pick(serial, index, &mut host);
        if let Some(copied) = host.copied {
            self.seen.pasteboard = Some(copied.text.clone());
            self.seen.copies.push(copied);
        }
        self.settle()
    }

    /// The person picks the entry titled `title` of the menu the page asked for.
    ///
    /// # Errors
    ///
    /// As [`Headless::pick`].
    pub fn pick_titled(&mut self, title: &str) -> Result<(), Error> {
        let menu = self.seen.menu.as_ref().ok_or(Error::NoMenu)?;
        let index = menu
            .entries
            .iter()
            .position(
                |entry| matches!(entry, MenuEntry::Item { title: named, .. } | MenuEntry::Paste { title: named, .. } if named == title),
            )
            .ok_or_else(|| Error::NoEntry(format!("{title:?}")))?;
        self.pick(index)
    }

    /// The person clicks into the host's field named `name` and types `text` over what it held.
    ///
    /// # Errors
    ///
    /// No field of that name ([`Error::NoSuch`]), or as [`Headless::settle`].
    pub fn fill(&mut self, name: &str, text: &str) -> Result<(), Error> {
        let field = Id::named(name);
        if !self.page.fields().iter().any(|held| held.id == field) {
            return Err(Error::NoSuch(name.to_owned()));
        }
        self.fill_field(field, text)
    }

    /// The person types `text` into the host's field `field` (one of [`Headless::outline`]'s
    /// fields), as [`Headless::fill`] does for one it names.
    ///
    /// # Errors
    ///
    /// As [`Headless::settle`].
    pub fn fill_field(&mut self, field: Id, text: &str) -> Result<(), Error> {
        if self.focus() != Focus::Field(field) {
            self.seen.field = Some(field);
            self.page.focus(Some(field));
        }
        self.seen.fields.insert(field, Held::holding(text));
        self.page.text(field, text);
        self.settle()
    }

    /// Files are dropped on the middle of the element named `name`: their paths.
    ///
    /// # Errors
    ///
    /// As [`Headless::click`].
    pub fn drop_files(&mut self, name: &str, paths: Vec<String>) -> Result<(), Error> {
        let at = self.reach(name)?;
        self.page.files(at, paths);
        self.settle()
    }

    /// An address is dropped on the middle of the element named `name`: the link, as text.
    ///
    /// # Errors
    ///
    /// As [`Headless::click`].
    pub fn drop_link(&mut self, name: &str, url: &str) -> Result<(), Error> {
        let at = self.reach(name)?;
        self.page.link_dropped(at, url.to_owned());
        self.settle()
    }

    /// The program attached `bytes` to the page (specification §8.8): the name the page draws them
    /// by, `sha256:` and their digest. The page is not told; its program says the name.
    pub fn attach(&mut self, bytes: &[u8]) -> String {
        let name = format!("sha256:{}", pencere_wire::bundle::Digest::of(bytes));
        self.beside.put(name.clone(), bytes.into());
        name
    }

    /// The program let go of the attached file `name`: the host forgets it, and so do the page's
    /// images.
    ///
    /// # Errors
    ///
    /// As [`Headless::settle`].
    pub fn detach(&mut self, name: &str) -> Result<(), Error> {
        if self.beside.remove(name)
            && let Some(images) = self.page.images()
        {
            images.forget(&[name.to_owned()]);
        }
        self.settle()
    }

    /// The person gives the page `files` (each its name and its bytes) as `source` says, on the
    /// middle of the element named `name`: the host makes each a handle (in order, so that the
    /// first of a page is `000…01`) and tells the page. The handles, in order.
    ///
    /// # Errors
    ///
    /// As [`Headless::click`].
    pub fn give_files(
        &mut self,
        name: &str,
        source: FileSource,
        files: &[(&str, &[u8])],
    ) -> Result<Vec<String>, Error> {
        let at = self.reach(name)?;
        let entries = self.entries(files);
        let handles = entries.iter().filter_map(|e| e.handle.clone()).collect();
        self.page.give(at, source, entries);
        self.settle()?;
        Ok(handles)
    }

    fn entries(&self, files: &[(&str, &[u8])]) -> Vec<FileEntry> {
        files
            .iter()
            .map(|(name, bytes)| {
                let handle = self.beside.handle();
                self.beside.put(format!("file:{handle}"), (*bytes).into());
                FileEntry {
                    handle: Some(handle),
                    name: (*name).to_owned(),
                    size: bytes.len() as u64,
                    media_type: pencere_wire::bundle::media_type_of(name).to_owned(),
                    path: None,
                    folder: false,
                    mark: None,
                    token: None,
                }
            })
            .collect()
    }

    /// The person gives the page the folder at `dir` (a real directory), as `source` says, on the
    /// middle of the element named `name`: the host makes a handle of it, and the program lists it a
    /// page at a time and opens its files by that handle (specification §8.14), as a terminal that
    /// reads folders does ([`Peer::give_folder`]). The handle.
    ///
    /// # Errors
    ///
    /// As [`Headless::click`].
    pub fn give_folder(
        &mut self,
        name: &str,
        source: FileSource,
        dir: &std::path::Path,
    ) -> Result<String, Error> {
        let at = self.reach(name)?;
        let handle = self.beside.handle();
        self.peer.give_folder(&handle, dir.to_owned());
        let entry = FileEntry {
            handle: Some(handle.clone()),
            name: dir
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_default(),
            size: 0,
            media_type: String::new(),
            path: None,
            folder: true,
            mark: None,
            token: None,
        };
        self.page.give(at, source, vec![entry]);
        self.settle()?;
        Ok(handle)
    }

    /// The host gives the page `entries` as it made them (a pane's, with a path and a mark of what
    /// another view lent, or a handle only), as `source` says, on the middle of the element named
    /// `name`; `moving` says whether they are to be moved.
    ///
    /// # Errors
    ///
    /// As [`Headless::click`].
    pub fn give_entries(
        &mut self,
        name: &str,
        source: FileSource,
        entries: Vec<FileEntry>,
        moving: bool,
    ) -> Result<(), Error> {
        let at = self.reach(name)?;
        self.page.give_moving(at, source, entries, moving);
        self.settle()
    }

    /// A pane of the application the `carry`th drag out of the view ([`Headless::carries`], from 0)
    /// was let go on asks where its `index`th file is: the host makes a handle for the answer, and
    /// the page is told ([`Page::lending`]). The handle.
    ///
    /// # Errors
    ///
    /// [`Error::NoCarriedFile`] where no such drag or file is, and as [`Headless::settle`].
    pub fn lend(&mut self, carry: usize, index: usize) -> Result<String, Error> {
        let (id, _, _) = self.carried_file(carry, index)?;
        let drag = self.drag_of(carry);
        let handle = self.beside.handle();
        self.page.lending(id, drag, index, handle.clone());
        self.settle()?;
        Ok(handle)
    }

    /// As [`Headless::lend`], for the `copy`th put of files on the pasteboard
    /// ([`Headless::copied_files`], from 0).
    ///
    /// # Errors
    ///
    /// [`Error::NoCarriedFile`] where there is no such copy, and as [`Headless::settle`].
    pub fn lend_copied(&mut self, copy: usize, index: usize) -> Result<String, Error> {
        let copied = self
            .seen
            .copied_files
            .get(copy)
            .ok_or(Error::NoCarriedFile { carry: copy, index })?;
        let (id, drag) = (copied.id, copied.drag);
        let handle = self.beside.handle();
        self.page.lending(id, drag, index, handle.clone());
        self.settle()?;
        Ok(handle)
    }

    /// The host is asked, by a pane of the application or another application, for the `index`th file
    /// of the `copy`th put of files on the pasteboard, and the page is told as it is for a drag's
    /// ([`Page::delivering_to`]); no place is made.
    ///
    /// # Errors
    ///
    /// [`Error::NoCarriedFile`] where there is no such copy, and as [`Headless::settle`].
    pub fn give_up_copied(&mut self, copy: usize, index: usize) -> Result<(), Error> {
        let copied = self
            .seen
            .copied_files
            .get(copy)
            .ok_or(Error::NoCarriedFile { carry: copy, index })?;
        let (id, drag) = (copied.id, copied.drag);
        self.page.delivering_to(id, drag, index, None, true);
        self.settle()
    }

    /// Every put of files on the pasteboard the page made by the person's act, oldest first
    /// ([`Host::copy_files`]).
    pub fn copied_files(&self) -> &[pencere_view::CopyFiles] {
        &self.seen.copied_files
    }

    /// `count` files are dragged from outside over the middle of the element named `name`.
    ///
    /// # Errors
    ///
    /// As [`Headless::click`].
    pub fn drag_files_over(&mut self, name: &str, count: usize) -> Result<(), Error> {
        let at = self.reach(name)?;
        self.page.files_over(at, count);
        self.settle()
    }

    /// The files dragged over the page go from it without being dropped.
    ///
    /// # Errors
    ///
    /// As [`Headless::settle`].
    pub fn drag_files_away(&mut self) -> Result<(), Error> {
        self.page.files_left();
        self.settle()
    }

    /// The panel the page asked for, while it is up.
    pub fn panel(&self) -> Option<&Panel> {
        self.seen.panel.as_ref()
    }

    /// How many panels the page asked for while one was up: dropped.
    pub fn dropped_panels(&self) -> usize {
        self.seen.dropped_panels
    }

    /// The person chooses `files` in the Open panel that is up (none: turns it away); the page is
    /// told them as given with `source` `pick`, and the handles made, in order, are returned.
    ///
    /// # Errors
    ///
    /// [`Error::NoPanel`] where no Open panel is up, and as [`Headless::settle`].
    pub fn choose_files(&mut self, files: &[(&str, &[u8])]) -> Result<Vec<String>, Error> {
        if !matches!(self.seen.panel, Some(Panel::Pick { .. })) {
            return Err(Error::NoPanel);
        }
        self.seen.panel = None;
        let entries = self.entries(files);
        let handles = entries.iter().filter_map(|e| e.handle.clone()).collect();
        self.page.give(Point::default(), FileSource::Pick, entries);
        self.settle()?;
        Ok(handles)
    }

    /// The person chooses a place named `name` in the Save panel that is up (none: turns it away);
    /// the page is told the handle made of it, which is returned.
    ///
    /// # Errors
    ///
    /// [`Error::NoPanel`] where no Save panel is up, and as [`Headless::settle`].
    pub fn choose_place(&mut self, name: Option<&str>) -> Result<Option<String>, Error> {
        if !matches!(self.seen.panel, Some(Panel::Save { .. })) {
            return Err(Error::NoPanel);
        }
        self.seen.panel = None;
        let saving = name.map(|name| Saving {
            handle: self.beside.handle(),
            name: name.to_owned(),
        });
        let handle = saving.as_ref().map(|saving| saving.handle.clone());
        self.page.saving(saving);
        self.settle()?;
        Ok(handle)
    }

    /// The view is `width` × `height` points from now on.
    ///
    /// # Errors
    ///
    /// As [`Headless::settle`].
    pub fn resize(&mut self, width: f32, height: f32) -> Result<(), Error> {
        self.size = Size::new(width, height);
        self.dirty = true;
        self.settle()
    }

    /// The page is drawn `zoom` times as large as its own points ([`crate::Placement::zoom`]).
    ///
    /// # Errors
    ///
    /// As [`Headless::settle`].
    pub fn zoom(&mut self, zoom: f32) -> Result<(), Error> {
        self.page.set_zoom(zoom);
        self.settle()
    }

    /// Whether the keyboard is in the page, in the person's window: a caret is drawn only then.
    ///
    /// # Errors
    ///
    /// As [`Headless::settle`].
    pub fn set_active(&mut self, active: bool) -> Result<(), Error> {
        self.page.set_active(active);
        self.settle()
    }

    /// The host's terminal draws its cursor and its selection as `look` says from now on: the page
    /// is told it changed where it is not what it was (`event.terminal_look`), and reads it again.
    ///
    /// # Errors
    ///
    /// As [`Headless::settle`].
    pub fn set_terminal_look(&mut self, look: TerminalLook) -> Result<(), Error> {
        let changed = {
            let mut said = self
                .clock
                .look
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            let changed = *said != look;
            *said = look;
            changed
        };
        if changed {
            self.page.terminal_look_changed();
        }
        self.settle()
    }

    // --- The program -------------------------------------------------------------------------------

    /// The program says `message` (one JSON object, as written) to the page.
    ///
    /// # Errors
    ///
    /// As [`Headless::settle`].
    pub fn tell(&mut self, message: &str) -> Result<(), Error> {
        self.page.message(message);
        self.seen.received.push(message.to_owned());
        self.settle()
    }

    /// The program the page speaks to.
    pub fn peer(&self) -> &P {
        &self.peer
    }

    /// The program the page speaks to, to change; what it says is told the page at the next
    /// settling.
    pub fn peer_mut(&mut self) -> &mut P {
        &mut self.peer
    }

    /// The page is put away and its program kept, for a page opened anew with it
    /// ([`Opening::peer`]): as a terminal opens a view again for the program that showed it, when
    /// the program showed another in its place or had the terminal back.
    pub fn into_peer(self) -> P {
        self.peer
    }

    // --- What the person sees ----------------------------------------------------------------------

    /// The words drawn in the last frame, in the order they are drawn: what a person sees (the lines
    /// of an editor in view among them).
    pub fn words(&self) -> Vec<&str> {
        self.list
            .items
            .iter()
            .filter_map(|item| match item {
                Paint::Text(run) => Some(run.text.as_str()),
                _ => None,
            })
            .collect()
    }

    /// The words of the element named `name` and of everything in it, in the order of the page's
    /// tree (an editor's text is [`Headless::editor_text`]).
    pub fn words_in(&self, name: &str) -> Vec<String> {
        let Some(root) = self.page.root() else {
            return Vec::new();
        };
        let nodes = root.fold();
        let id = Id::named(name);
        let Some(at) = nodes.iter().position(|node| node.meta.id == Some(id)) else {
            return Vec::new();
        };
        let end = subtree_end(&nodes, at);
        nodes
            .into_iter()
            .take(end)
            .skip(at)
            .filter_map(|node| match node.kind {
                Kind::Text(words) => Some(words),
                _ => None,
            })
            .collect()
    }

    /// Whether a word drawn in the last frame has `text` in it.
    pub fn says(&self, text: &str) -> bool {
        self.words().iter().any(|word| word.contains(text))
    }

    /// The words of the page as the module last made it, in the order of its tree, whether they are
    /// drawn or not (scrolled away, cut off).
    pub fn tree_words(&self) -> Vec<String> {
        self.page
            .root()
            .map(|root| {
                root.fold()
                    .into_iter()
                    .filter_map(|node| match node.kind {
                        Kind::Text(words) => Some(words),
                        _ => None,
                    })
                    .collect()
            })
            .unwrap_or_default()
    }

    /// Where the element named `name` is, the host's points, as of the last frame.
    pub fn bounds(&self, name: &str) -> Option<Rect> {
        let place = self.page.placement();
        self.page
            .laid()?
            .bounds(Id::named(name))
            .map(|rect| place.to_host(rect))
    }

    /// A picture of the page as the last frame drew it: a PNG of the view's pixels, the words in
    /// `fonts` (the page laid out with the same, [`Opening::measure`], for its words to fill their
    /// boxes; [`crate::shot::Fonts::none`] draws each character as a box, the same on every
    /// machine), in a dark terminal's colours. The host's text fields are drawn over the page as a
    /// system's are: what each holds in the font of its element (`Field::font`; a secret as
    /// dots), or its hint, quiet, where it holds nothing; what is selected in it, and the caret of
    /// the one that has the keyboard.
    ///
    /// # Errors
    ///
    /// A view of no pixels, or a picture that could not be written.
    #[cfg(feature = "shot")]
    pub fn shot(&self, fonts: &crate::shot::Fonts) -> Result<Vec<u8>, crate::shot::Error> {
        self.shot_in(fonts, crate::shot::Palette::Dark)
    }

    /// A picture of the page as [`Headless::shot`] makes it, in the colours of `palette`.
    ///
    /// # Errors
    ///
    /// As [`Headless::shot`].
    #[cfg(feature = "shot")]
    pub fn shot_in(
        &self,
        fonts: &crate::shot::Fonts,
        palette: crate::shot::Palette,
    ) -> Result<Vec<u8>, crate::shot::Error> {
        // The fields are the host's, drawn over the page as a system's are.
        let focus = match self.focus() {
            Focus::Field(id) => Some(id),
            Focus::Page | Focus::Editor(_) | Focus::Browser(_) => None,
        };
        #[allow(clippy::cast_possible_truncation)]
        let scale = self.scale as f32;
        let mut list = self.list.clone();
        // A browser's engine is not here: where its room is, a box.
        for item in &mut list.items {
            if let Paint::Browser(slot) = item {
                *item = crate::browsers::frame(slot);
            }
        }
        list.items.extend(field::drawn(
            self.page.fields(),
            &self.seen.fields,
            focus,
            scale,
            fonts,
        ));
        crate::shot::png(
            &list,
            (self.pixels(self.size.w), self.pixels(self.size.h)),
            fonts,
            self.page.images(),
            palette,
        )
    }

    /// `points` of the view in its pixels.
    fn pixels(&self, points: f32) -> u32 {
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let pixels = (f64::from(points) * self.scale).round().max(0.0) as u32;
        pixels
    }

    /// The last frame's draw list (pixels, from the top-left corner of the view).
    pub fn list(&self) -> &DrawList {
        &self.list
    }

    /// The page as it was last laid out (its own points).
    pub fn laid(&self) -> Option<&Laid> {
        self.page.laid()
    }

    /// The boxes of the last frame that stand past the inside of the box they are in
    /// ([`Laid::spills`]), in the host's points as [`Headless::bounds`] is: none on a page whose
    /// sizes come out as they were written. What a test looks at for every size of the window a page
    /// is to be drawn in.
    pub fn spills(&self) -> Vec<pencere_view::Spill> {
        let Some(laid) = self.page.laid() else {
            return Vec::new();
        };
        let place = self.page.placement();
        let scale = laid.scale().max(f32::MIN_POSITIVE);
        let points = |rect: Rect| {
            Rect::new(
                rect.x / scale,
                rect.y / scale,
                rect.w / scale,
                rect.h / scale,
            )
        };
        laid.spills()
            .into_iter()
            .map(|spill| pencere_view::Spill {
                rect: place.to_host(points(spill.rect)),
                inside: place.to_host(points(spill.inside)),
                past: spill.past.map(|far| far / scale * place.zoom),
                ..spill
            })
            .collect()
    }

    /// The pictures of the page, decoded: what a picture of the last frame's draw list is drawn
    /// with ([`crate::shot::png`]).
    pub fn images(&self) -> Option<&Images> {
        self.page.images()
    }

    /// The page as the module last made it.
    pub fn root(&self) -> Option<&Element> {
        self.page.root()
    }

    /// The document of the page's editor named `name`: its text, its selections, its version, its
    /// decorations.
    pub fn editor(&self, name: &str) -> Option<&Buffer> {
        self.page.editor(Id::named(name))
    }

    /// The text of the page's editor named `name`.
    pub fn editor_text(&self, name: &str) -> Option<String> {
        self.editor(name).map(Buffer::text)
    }

    /// Where the keyboard is.
    pub fn focus(&self) -> Focus {
        if let Some(editor) = self.page.focused_editor() {
            return Focus::Editor(editor);
        }
        match self.seen.field {
            Some(field) if self.page.fields().iter().any(|held| held.id == field) => {
                Focus::Field(field)
            }
            Some(browser) if self.page.browsers().iter().any(|held| held.id == browser) => {
                Focus::Browser(browser)
            }
            _ => Focus::Page,
        }
    }

    /// What the host's field named `name` holds: what the person typed, or what the page filled it
    /// with.
    pub fn field(&self, name: &str) -> Option<&str> {
        self.seen
            .fields
            .get(&Id::named(name))
            .map(|held| held.text.as_str())
    }

    /// What the host's field `id` holds, for a field known by its id alone ([`Headless::outline`]).
    pub fn field_of(&self, id: Id) -> Option<&str> {
        self.seen.fields.get(&id).map(|held| held.text.as_str())
    }

    /// What is selected in the host's field named `name`, characters from 0: the caret alone where
    /// the range is empty.
    pub fn field_selection(&self, name: &str) -> Option<std::ops::Range<usize>> {
        self.seen.fields.get(&Id::named(name)).map(Held::selection)
    }

    /// Looks at the page from now on, or no more ([`Page::inspect`]): what its frames cost is
    /// measured and [`Headless::inspection`] says it.
    pub fn inspect(&mut self, on: bool) {
        self.page.inspect(on);
    }

    /// The page element by element and what the last frame cost ([`Page::inspection`]).
    pub fn inspection(&self) -> Option<crate::Inspection> {
        self.page.inspection()
    }

    /// The place in the page's tree of the topmost element that shows at `at`, in the host's points
    /// ([`Page::inspect_at`]).
    pub fn inspect_at(&self, at: Point) -> Option<Vec<usize>> {
        self.page.inspect_at(at)
    }

    /// The page's fields, what a screen reader says of it, its tooltips and its commands.
    pub fn outline(&self) -> &Outline {
        self.page.outline()
    }

    /// What is wrong with the page's reading ([`Reading::audit`]): a control with no name, the same
    /// words twice, a control with no id, one that answers the pointer and says it only shows, and what
    /// is read where a press does not reach it ([`crate::audit::Flaw::Covered`]). Empty where the page is
    /// read well; what a page's test holds it to.
    pub fn audit(&mut self) -> Vec<crate::audit::Finding> {
        use crate::audit::{Finding, Flaw};
        use pencere_view::Id;
        let reading = self.reading();
        let mut found = reading.audit();
        // What the reading says and a press does not reach: an item, a field or an editor that
        // something lies over (a scrim over a page whose layer was not said to be a modal one).
        let at = reading.written();
        let mut said: Vec<(Id, usize, String, String)> = Vec::new();
        for (item, line) in reading.items.iter().zip(&at.items) {
            if let Some(id) = item.id
                && !item.behind
            {
                said.push((id, *line, item.role.clone(), item.words.clone()));
            }
        }
        for (field, line) in reading.fields.iter().zip(&at.fields) {
            let words = field.label.as_deref().or(field.hint.as_deref());
            said.push((
                field.id,
                *line,
                "field".to_owned(),
                words.unwrap_or_default().to_owned(),
            ));
        }
        for (editor, line) in reading.editors.iter().zip(&at.editors) {
            said.push((
                editor.id,
                *line,
                "editor".to_owned(),
                editor.label.clone().unwrap_or_default(),
            ));
        }
        for (id, line, role, words) in said {
            if self.page.reached_where_shown(id) == Some(false) {
                found.push(Finding {
                    flaw: Flaw::Covered,
                    line,
                    at: Some(id),
                    role,
                    words,
                });
            }
        }
        found.sort_by_key(|finding| finding.line);
        found
    }

    /// What an agent reads of the page as it stands, as the host of a terminal would give it: the
    /// elements by the names they are told by, the fields with what they hold, the editors'
    /// lines and selections, the boxes that scroll, the commands, where the keyboard is and
    /// whether the page is at rest. It does not wait for the page: [`Headless::settle`] first
    /// where what was told is to have come to something. What a page author sees here is what an
    /// agent sees, so a page can be tested for being read.
    pub fn reading(&mut self) -> Reading {
        let keyboard = match self.focus() {
            Focus::Field(id) | Focus::Browser(id) => Some(id),
            Focus::Page | Focus::Editor(_) => None,
        };
        let seen = &self.seen;
        let text = |id: Id| seen.fields.get(&id).map(|held| held.text.clone());
        self.page.reading(&ReadingInput {
            field_text: Some(&text),
            field_focus: keyboard,
            menu: None,
        })
    }

    /// The pointer's shape the page last asked for, answering the pointer.
    pub fn cursor(&self) -> Option<Cursor> {
        self.seen.cursor
    }

    /// What is on the host's pasteboard: what the page or an editor copied, or the test pasted.
    pub fn pasteboard(&self) -> Option<&str> {
        self.seen.pasteboard.as_deref()
    }

    /// The words of the page the person has selected, as the system's copy takes them.
    #[must_use]
    pub fn selected_text(&self) -> Option<String> {
        self.page.selected_text()
    }

    /// Every write to the host's pasteboard that the page or an editor's copy key made, oldest
    /// first, each with whether the person asked for it ([`Host::copy`]'s `by_person`: the editor's
    /// own key always is). What the test pastes with [`Headless::paste`] is not among them.
    pub fn copies(&self) -> &[Copied] {
        &self.seen.copies
    }

    /// How many points larger than the host's own text the page last asked to be drawn (0: as
    /// large; below 0: smaller), in whatever reply it said it.
    pub fn text_size(&self) -> i32 {
        self.seen.text_size
    }

    /// The vibrations the page asked for, in order, each the pattern the host was given or the end
    /// of what was playing ([`Haptic`]): a host with no screen has no finger and no device, so it
    /// keeps every one.
    #[must_use]
    pub fn haptics(&self) -> &[Haptic] {
        &self.seen.haptics
    }

    /// The sounds the page asked for, in order, each as the host was given it (the kit's own and
    /// the files decoded, with their samples at the pitch asked for) or the end of every sound
    /// ([`SoundAsk`]): a host with no speaker keeps every one, however many play at once. A sound
    /// that was not decoded when the page asked for it comes in the order it was decoded in.
    #[must_use]
    pub fn sounds(&self) -> &[SoundAsk] {
        &self.seen.sounds
    }

    /// What the page asked to open, in order (each one the sandbox let through), and whether it was
    /// in answer to something the person did.
    pub fn opened(&self) -> &[(Open, bool)] {
        &self.seen.opened
    }

    /// The addresses among what the page asked to open, in order.
    pub fn links(&self) -> Vec<&str> {
        self.seen
            .opened
            .iter()
            .filter_map(|(open, _)| match &open.target {
                OpenTarget::Url(url) => Some(url.as_str()),
                OpenTarget::File { .. } | OpenTarget::Folder(_) => None,
            })
            .collect()
    }

    /// The menu the page asked for, while it is open (its place in the host's points).
    pub fn menu(&self) -> Option<&Menu> {
        self.seen.menu.as_ref()
    }

    /// Whether the page asked to be closed.
    pub fn closed(&self) -> bool {
        self.seen.closed
    }

    /// The words for the page's author of the images that could not be shown.
    pub fn diagnostics(&self) -> &[String] {
        &self.seen.diagnostics
    }

    /// Why the page ended, once it has.
    pub fn ended(&self) -> Option<&Fault> {
        self.seen.ended.as_ref()
    }

    /// What the page said to its program, in order: JSON objects, as written.
    pub fn sent(&self) -> &[String] {
        &self.seen.sent
    }

    /// What the page's program said to it, in order: JSON objects, as written.
    pub fn received(&self) -> &[String] {
        &self.seen.received
    }

    /// Every reply of the page, in order, each with whether it answered the pointer — as the module
    /// put it out, before the host did any of it.
    pub fn replies(&self) -> &[Answer] {
        &self.seen.replies
    }

    /// Every event the page was told, in order: what the person did, the editors' events, the boxes
    /// scrolled, the commands.
    pub fn told(&self) -> &[Event] {
        self.page.told()
    }

    /// The drive of the page, as it is.
    pub fn page(&self) -> &Page {
        &self.page
    }

    /// The drive of the page, to do to it what this host has no method for; settle it after
    /// ([`Headless::settle`]).
    pub fn page_mut(&mut self) -> &mut Page {
        &mut self.page
    }
}

impl Headless<Calls> {
    /// The program pushes `value` to the page's subscriptions of `topic`: how many there were.
    ///
    /// # Errors
    ///
    /// As [`Headless::settle`].
    pub fn push(&mut self, topic: &str, value: &Value) -> Result<usize, Error> {
        let pushed = self.peer.push(topic, value);
        self.settle()?;
        Ok(pushed)
    }

    /// The program answers the oldest call of `method` that waits for an answer: whether one did.
    ///
    /// # Errors
    ///
    /// As [`Headless::settle`].
    pub fn answer(&mut self, method: &str, answer: Result<Value, Failure>) -> Result<bool, Error> {
        let answered = self.peer.answer(method, answer);
        self.settle()?;
        Ok(answered)
    }

    /// The methods the page called, in order. Not the lines it printed ([`Headless::logged`]).
    pub fn methods(&self) -> Vec<&str> {
        self.peer.methods()
    }

    /// The lines the page printed (`print`, `warn`), in order, as it sent them: what its program,
    /// which is a test, was told to write to its log. Each was answered at once.
    pub fn logged(&self) -> &[Logged] {
        self.peer.logged()
    }
}

/// Where the tree of the node at `at` of `nodes` ends (the index after its last node): each node is
/// followed by its children, each by its own.
fn subtree_end(nodes: &[pencere_view::wire::Node], at: usize) -> usize {
    let mut end = at.saturating_add(1);
    let mut owed = nodes.get(at).map_or(0, |node| node.children);
    while owed > 0 {
        let Some(node) = nodes.get(end) else {
            break;
        };
        owed = owed - 1 + node.children;
        end += 1;
    }
    end
}

fn middle(rect: Rect) -> Point {
    Point::new(rect.x + rect.w / 2.0, rect.y + rect.h / 2.0)
}

fn contains(rect: Rect, at: Point) -> bool {
    at.x >= rect.x && at.y >= rect.y && at.x < rect.x + rect.w && at.y < rect.y + rect.h
}
