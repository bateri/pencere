//! A page of the kit — a module or a script in a sandbox ([`pencere_sandbox`]) — driven: what the
//! person does told to it, its frames laid out with its editors and its scrolling, and what it says
//! handed to the host.
//!
//! The module runs on a thread of its own and **the host never waits for it**: a frame takes the
//! newest page the module has handed out, lays it out, paints it, tells the module how it stands (so
//! the module can answer where the pointer is) and, if the page is for another size or is moving,
//! asks for the next one. What comes back calls the host's `woken`, from another thread; the host
//! then drains the page ([`Page::drain`]) and draws a frame. A page that does not change costs
//! nothing: nothing is asked, nothing is woken, no frame is drawn.
//!
//! **The page's images come the same way.** A file of the bundle is decoded on a thread of its own
//! ([`Images`]); the layout asks for its size, the paint for its pixels, and what is not there yet
//! is a box with nothing in it. The decoder calls the same `woken` — once for everything that
//! arrived since it last looked — and the drain reads what came ([`Images::poll`]): a size is a page
//! laid out again, pixels a page drawn again, a refusal a word for the page's author
//! ([`Drained::diagnostics`]).
//!
//! Until the module has handed out its first page — it is compiled first, which takes a moment —
//! the frame shows a line saying so, laid out like any page but not told to the module. A module
//! that goes wrong is gone: the host is told why ([`Drained::ended`]) and takes the page down.
//!
//! **A page's editors are the drive's** ([`crate::editing`]): the frame makes them for the rooms the
//! page laid out, does what its replies asked of them and draws them, and the host's keys, input
//! method, pasteboard and pointer reach them between frames ([`PageEditors`]), measured by the
//! host's measure (the object that measures is the object that draws).
//!
//! **A page can ask to be woken** ([`crate::waking`]): the sandbox keeps the time, the drain tells
//! the host when it changed ([`Drained::wake`]), and the first frame at or after it wakes the page
//! before it asks for the page; a host whose view is not seen wakes it itself
//! ([`Page::wake_unseen`]).
//!
//! **One clock.** The frames are given their time by the host; between frames, what the person does
//! (an edit, for what is undone together; a box let go, for where it springs back from) is put on
//! the same clock: the host's own reading where its program has one ([`Program::now`]), else the
//! last frame's time and what the system's clock says has passed since. A host whose clock is
//! driven by hand (a test) is the clock of everything the page does. **The program's readings and
//! the frames' times must be one clock** — the same origin, the same seconds: a reading behind the
//! last frame is taken as the frame's time, so a clock of another origin would stand still between
//! frames (what is typed undone as one, a caret that does not blink, a timer late). A reading more
//! than a second behind the last frame stops a debug build; a release build takes it for no reading.

use std::sync::Arc;
use std::time::{Duration, Instant};

use pencere_editor::{Buffer, CaretPhase, Editors, Route};
use pencere_sandbox::sounds::SoundLimits;
use pencere_sandbox::{
    Answer, Assets, Fault, ImageLimits, Images, Module, ModuleLimits, Program, Runner, Script,
    Unbounded,
};
use pencere_view::edit::{EditCommand, EditorAsk, Range};
use pencere_view::{
    BrowserState, Button, CarryFile, Carrying, Cursor, DRAG_START, DrawList, EditorMetrics,
    Element, Event, FileEntry, FileSource, Font, GesturePhase, Id, Input, Key, KeyConvention,
    Keyboard, Laid, Measure, Menu, MenuEntry, Metrics, Mods, Motions, OpenTarget, Phase, Place,
    Point, Press, Rect, Reply, Role, Saving, ScrollTo, Shortcut, Size, div, text,
};

use crate::browsers::{self, Browser, Browsers};
use crate::editing::{Editing, Told, in_a_room};
use crate::host::{CarryOut, Copied, Drained, Held, Host};
use crate::inspect::{Inspection, Meter};
use crate::outline::{Field, Outline, Placement, ZOOM_TEXT};
use crate::reading::{Owed, Reading, ReadingInput, Rest};
use crate::scrolling::{HostScrolls, Scrolling};
use crate::selecting::{COPY_MENU, Copying, Own, Selecting, Tell};
use crate::sounding::Desk;
use crate::waking::Wakes;

/// What a host gives a page: what it is held to, who it speaks for and on what clock, where its
/// files and its images come from, where it stands in the host's view, how its
/// boxes scroll, and what measures its text.
pub struct Setup {
    /// What the module is held to.
    pub limits: ModuleLimits,
    /// The program the page speaks to, as far as the page's speed goes (what it can take of what the
    /// page says), and the host's clock where it keeps one that can be read from any thread
    /// ([`Program::now`]). [`Unbounded`] by default: a program that always has room, and no clock.
    /// Its clock is the one the frames are given their time on ([`FrameAt::now`]): the same origin
    /// and the same seconds (a reading more than a second behind the last frame stops a debug build,
    /// and a release build takes it for no reading).
    pub program: Arc<dyn Program>,
    /// Where the files of the page's bundle are read from, for its images; a page without them draws
    /// no image. A script's page takes its own bundle's when this is `None`.
    pub assets: Option<Arc<dyn Assets>>,
    /// What the page's images are held to.
    pub images: ImageLimits,
    /// What the page's sounds of its own files are held to.
    pub sounds: SoundLimits,
    /// Where the page stands in the host's view.
    pub placement: Placement,
    /// How the page's boxes scroll on the host's system.
    pub scrolling: Scrolling,
    /// What measures the page's text, in frames and between them: the host's, as it draws it.
    pub measure: Box<dyn Measure>,
}

impl Default for Setup {
    fn default() -> Self {
        Self {
            limits: ModuleLimits::default(),
            program: Arc::new(Unbounded),
            assets: None,
            images: ImageLimits::default(),
            sounds: SoundLimits::default(),
            placement: Placement::default(),
            scrolling: Scrolling::default(),
            measure: Box::new(NoText),
        }
    }
}

/// A measure that has no text to measure: every line takes no room. What a page is measured with
/// until the host says how its text is set.
pub struct NoText;

impl Measure for NoText {
    fn measure(&mut self, _font: &Font, _text: &str) -> Metrics {
        Metrics::default()
    }
}

/// What a frame is asked for: the host's view in pixels (its strip included, [`Placement::inset`]),
/// its pixels to a point, the frame's time on the host's clock, and whether the person asked for
/// less motion.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FrameAt {
    pub size: (u32, u32),
    pub scale: f64,
    /// The frame's time, seconds, on the host's one clock: the clock of [`Setup::program`]'s
    /// readings where it has one ([`Program::now`]), never another.
    pub now: f64,
    pub reduce_motion: bool,
}

/// A frame of the page: what to draw — pixels, from the top-left corner of the page's area, below
/// the host's strip — with every editor drawn in its place, and the page's outline where it changed
/// since the last frame (the host moves its fields and tells its screen reader).
#[derive(Clone, Debug, PartialEq)]
pub struct Painted {
    pub list: DrawList,
    pub outline: Option<Outline>,
    /// What replies asked of fields that this frame lays out (their texts and the keyboard), held
    /// by [`Page::drain`] until the page had them: the host tells them to its fields once it has
    /// put them over the page by `outline`, in order ([`Painted::deliver_held`]). A name the frame
    /// does not have either is passed over, as the host passes over any name that is no field.
    pub held: Vec<Held>,
}

impl Painted {
    /// Hands what was held for this frame to `host`, in the order the replies asked it: after the
    /// host has the fields `outline` names.
    pub fn deliver_held(&mut self, host: &mut dyn Host) {
        for held in std::mem::take(&mut self.held) {
            held.deliver(host);
        }
    }
}

/// How long a resized view waits, at most, for the page of its new size: two frames at 60 Hz. The
/// wait ends as soon as that page comes (a module answers in a millisecond or two), and the frame it
/// is drawn into is presented with the resize itself, so a longer wait costs a slow module's drag
/// some smoothness and never a picture of the wrong size. Bounded, so a module that does not answer
/// cannot hold the host.
const RESIZE_WAIT: Duration = Duration::from_millis(32);

/// How many times a frame lays the page out again for its editors (a caret an overlay stands by
/// moved, an editor's content grew): the overlay stands by the caret after one. What is left after
/// the last is the next frame's.
const RELAYOUTS: usize = 2;

/// How many of the menus a page asked for the drive keeps what they would paste for: a host shows
/// one at a time and may show an earlier than the last, but a page that asks for more than this
/// while one is up has the first of them picked without the paste. The script's prelude keeps as
/// many menus (the entries it tells a pick with), so that a pick it tells has its paste.
const MENUS_KEPT: usize = 16;

/// Why [`Page::reach`] found no place to press an element.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unreachable {
    /// The element is not on the page.
    Absent,
    /// It is, but a press at its middle reaches something else or nothing: it is covered, or
    /// scrolled out of view.
    Covered,
}

/// A page of the kit, driven. See the module's documentation for how; every point it is told and
/// tells is the host's ([`Placement`]).
pub struct Page {
    /// What measures the page's text: the host's.
    measure: Box<dyn Measure>,
    /// The page's images, if it has a bundle to read them from.
    images: Option<Images>,
    /// The sounds the page asks for, made ready for the host.
    sounding: Desk,
    state: State,
}

/// Everything of the page but what measures it: so that a measure made of the host's and the
/// images ([`Measured`]) can be held while the rest is worked on.
struct State {
    module: Module,
    clock: Clock,
    /// Refused images the host has not been told of.
    diagnostics: Vec<String>,
    /// The page as the module last handed it out.
    root: Option<Element>,
    /// The page as it was last laid out: what a key is asked against, for the command it does,
    /// and what the wheel moves a box on.
    laid: Option<Arc<Laid>>,
    /// The viewport (points), scale and whether motion is reduced `laid` is for.
    laid_for: Option<(Size, f32, bool)>,
    /// The page has to be laid out again (a new page, an image's size): until it is, a frame for
    /// what only the scrolling changed moves the boxes of the page last laid out.
    fresh: bool,
    /// Which page of the module's `root` is, counted from the first, and which of them `laid` was
    /// laid out from: what says whether the tree is the one the layout is of.
    root_made: u64,
    laid_from: u64,
    /// How many pages the module has handed out that this took, and how many times the page was
    /// laid out: what a test counts.
    #[cfg(test)]
    counts: (usize, usize),
    /// What a frame costs, kept while the page is looked at ([`Page::inspect`]).
    meter: Meter,
    /// How far the host has the page's boxes scrolled.
    scrolls: HostScrolls,
    /// The scrolls the module asked for that the next frame does.
    asks: Vec<ScrollTo>,
    /// The page is moving: it is asked for again at every frame, until it says it is not.
    animating: bool,
    /// The time the page at rest wants to be asked for again, on the frames' clock.
    draw_at: Option<f64>,
    /// The time the page asked to be woken at, and the wakes it was given.
    wakes: Wakes,
    /// That time changed in a drain, which the host has not been told of ([`Drained::wake`]).
    rewake: bool,
    /// The viewport (points) and the scale the module was last asked for a page for, and the time.
    asked: Option<(Size, f32)>,
    asked_at: Option<f64>,
    /// Every event the page was told, where the host keeps them ([`Page::record`]).
    told: Option<Vec<Event>>,
    /// Where the page stands in the host's view.
    place: Placement,
    /// The fields and what a screen reader says, as last told, in the host's points.
    outline: Outline,
    /// A page arrived that the host has not been told of.
    redraw: bool,
    /// The host was told of a page to draw ([`Drained::redraw`]) and has not drawn it yet: a frame
    /// is owed, and what is read before it is read of the page as it was.
    owed_frame: bool,
    /// What the module said that the host has not taken.
    replies: Vec<Answer>,
    /// The editor each entry of the menus last asked for pastes into where the host performs the
    /// pick ([`MenuEntry::Paste`]), by the menu's serial and then the entry's place; `None` for the
    /// rest and for a line that is off, or that names an editor but the one that had the keyboard
    /// when the page asked. The last [`MENUS_KEPT`] menus are kept, not one: the host may show an
    /// earlier menu than the last the page asked for, and the pick is read against what it showed.
    menu_pastes: Vec<(u64, Vec<Option<Id>>)>,
    /// Text the page had an editor copy or cut that the host has not put on its pasteboard.
    copied: Vec<Copied>,
    /// A press of the main button with ⌃ was taken as the right button's (a Mac's): its release is
    /// told as the right button's too.
    control_menu: bool,
    /// What replies asked of fields the page had not laid out when the host took them, in order: a
    /// frame that lays the page out gives it ([`Painted::held`]).
    held: Vec<Held>,
    /// Why the module is gone, until the host has been told.
    ended: Option<Fault>,
    told_end: bool,
    /// What the module said to its program that the host has not carried.
    sent: Vec<String>,
    /// The calls the page made that its program has not answered.
    owed: Owed,
    /// The page's editors.
    editing: Editing,
    /// The words of the page the person has selected.
    selecting: Selecting,
    /// Whether the host's keyboard is in the page ([`Page::set_active`]).
    active: bool,
    /// The page's browsers: whether the host shows them, and what each was last said to be.
    browsers: Browsers,
    /// The shape the editor says the pointer has where it last was, over an editor's room.
    cursor_over: Option<Cursor>,
    /// The shape changed with no move of the pointer (a modifier held that makes a link) and the host
    /// has not been told ([`Drained::cursor`]).
    cursor_told: Option<Cursor>,
    /// The frame just drawn left something for the next (a scroll an editor asked, a layout): the
    /// host is asked for it.
    again: bool,
    /// When the caret of the editor with the keyboard next blinks, on the frames' clock.
    blink_at: Option<f64>,
    /// The modifiers held as far as the drive knows: what the host last said of them, or of a key or
    /// a press (the host's `flagsChanged` is not heard while another window is in front).
    mods: Mods,
    /// Where the elements of the page that move were: the host moves them between the module's
    /// frames, laying the same page out again at each frame while one moves.
    motions: Motions,
    /// The host starts the system's drag of what an element carries ([`Page::set_carry`]).
    can_carry: bool,
    /// Where the pointer stands in what an element that carries asks of it.
    carrier: Carrier,
    /// The system's drag the pointer began that the host has not taken ([`Drained::carry`]).
    carry_out: Option<CarryOut>,
    /// The files each drag said when it began, newest last, by the drag ([`CarryOut::drag`]) and
    /// the element that carried: what [`Page::delivering`] gives the page back for the number an
    /// application asks by (the page may have said other files since, in this drag's element or
    /// another drag of it).
    carried: Vec<(u64, Id, Vec<CarryFile>)>,
    /// How many drags out of the view have begun: the number of the last ([`CarryOut::drag`]).
    drags: u64,
}

/// How many drags' files [`Page::delivering`] remembers: an application asks for the files of a
/// drag soon after it is let go, and more than this are drags nobody asks about.
const CARRIED_KEPT: usize = 16;

/// What the main button, pressed on an element that carries, is on its way to ([`Page::input`]).
#[derive(Clone, Debug, Default)]
enum Carrier {
    #[default]
    Idle,
    /// Pressed on an element that carries, at `from` (the page's points), and not yet moved far
    /// enough (or, for an element that is also dragged by the page, not yet out of the view).
    Pressed { from: Point, held: Carrying },
    /// The system's drag is going: the pointer's moves and its release are its, and the page is
    /// told none of them. It ends with [`Page::carried`].
    Going { id: Id },
}

/// Whether what an element carries may be handed to the host's system drag: the rule of
/// `pencere_wire::carry`, which the sandbox holds a page to as well (a page written in Rust never
/// went through it). The drive holds a drag to it where the pointer begins it; a host that keeps
/// what it was handed (a [`CarryOut`](crate::CarryOut)) until the drag is let go holds it to the
/// rule again where it takes it, whatever the system's pasteboard says.
pub fn carriable(carry: &pencere_view::Carry) -> bool {
    pencere_wire::carry::is_carriable(carry.words())
        && carry
            .url
            .as_deref()
            .is_none_or(pencere_wire::carry::is_carriable_url)
        && carry.files.len() <= pencere_wire::carry::MAX_FILES
        && carry.files.iter().all(|file| {
            pencere_wire::carry::is_carriable_name(&file.name)
                && file
                    .media_type
                    .as_deref()
                    .is_none_or(pencere_wire::carry::is_carriable_type)
                // A folder has neither a size nor a type.
                && (!file.folder || (file.size == 0 && file.media_type.is_none()))
        })
}

/// The drive's clock: the host's reading where its program has one, else the last frame's time and
/// what the system's clock says has passed since; never earlier than the last frame. The reading and
/// the frames' times are one clock; a debug build stops on a reading that is not ([`BEHIND`]).
struct Clock {
    program: Arc<dyn Program>,
    /// The time of the last frame, on the frames' clock, and when that was here.
    frame: f64,
    at: Instant,
}

/// How far the program's reading may be behind the last frame's time, seconds, before it is taken
/// for a host's mistake: a frame is stamped with when it will be shown, a little ahead of the clock.
const BEHIND: f64 = 1.0;

impl Clock {
    fn now(&self) -> f64 {
        let reading = self.program.now().filter(|now| now.is_finite());
        // A reading far behind the last frame is of another clock than the frames': taken as the
        // frame's time, it would stand still between frames.
        debug_assert!(
            reading.is_none_or(|now| now >= self.frame - BEHIND),
            "the program's clock reads {reading:?}, behind the last frame ({}) by more than {BEHIND} \
             s: `Setup::program` and `FrameAt::now` must be one clock",
            self.frame,
        );
        reading
            // Where a build does not stop on it, a reading of another clock is no reading.
            .filter(|now| *now >= self.frame - BEHIND)
            .unwrap_or_else(|| self.frame + self.at.elapsed().as_secs_f64())
            .max(self.frame)
    }

    /// A frame is being built at `now`.
    fn frame(&mut self, now: f64) {
        if now.is_finite() {
            self.frame = now;
            self.at = Instant::now();
        }
    }
}

/// The host's measure, with the page's images for the sizes of its pictures: the host measures
/// text, the drive knows the images.
struct Measured<'a> {
    text: &'a mut dyn Measure,
    images: Option<&'a Images>,
}

impl Measure for Measured<'_> {
    fn measure(&mut self, font: &Font, text: &str) -> Metrics {
        self.text.measure(font, text)
    }

    fn image(&mut self, src: &str, page: u32) -> Option<Size> {
        match self.images {
            Some(images) => images.size(src, page),
            None => self.text.image(src, page),
        }
    }

    fn offsets(&mut self, font: &Font, text: &str, at: &[usize]) -> Vec<f32> {
        self.text.offsets(font, text, at)
    }

    fn field_line(&mut self, font: &Font) -> Option<f32> {
        self.text.field_line(font)
    }

    fn field_baseline(&mut self, font: &Font) -> Option<f32> {
        self.text.field_baseline(font)
    }

    fn editor(&mut self, id: Id) -> Option<EditorMetrics> {
        self.text.editor(id)
    }
}

impl Page {
    /// The page of a script: the interpreter of the script's language as the module, and `script`
    /// as what it runs (its text, its path in its bundle — what its errors name and what a
    /// `require` of it is relative to — and the bundle). The other scripts of the bundle it can load
    /// are the ones that say they are of the type `text/x-lua`; the bundle is where its images come
    /// from too, unless the setup names other files. `woken` is called from the module's thread,
    /// and from the images', when something is waiting to be taken: it hops to wherever the host
    /// listens and has the host drain the page, **and never lays out or draws itself** (the images
    /// may call it from inside a frame). Returns at once: the interpreter is compiled and started
    /// on its thread.
    pub fn script(
        script: Script,
        mut setup: Setup,
        woken: impl Fn() + Send + Sync + 'static,
    ) -> Self {
        if setup.assets.is_none() {
            setup.assets.clone_from(&script.bundle);
        }
        let limits = setup.limits.clone();
        Self::start(
            |program, wake| Module::from_script(script, limits, program, wake),
            setup,
            woken,
        )
    }

    /// The page of a module the host makes itself (`make` runs on the module's thread): a page
    /// written in Rust, run as a module is. Otherwise as [`Page::script`].
    pub fn spawn<R: Runner>(
        make: impl FnOnce() -> Result<R, Fault> + Send + 'static,
        setup: Setup,
        woken: impl Fn() + Send + Sync + 'static,
    ) -> Self {
        Self::start(
            |program, wake| Module::spawn(make, program, wake),
            setup,
            woken,
        )
    }

    fn start(
        start: impl FnOnce(Arc<dyn Program>, Box<dyn Fn() + Send + Sync>) -> Module,
        setup: Setup,
        woken: impl Fn() + Send + Sync + 'static,
    ) -> Self {
        // One way to the host for the module and for the images.
        let woken: Arc<dyn Fn() + Send + Sync> = Arc::new(woken);
        let images = setup.assets.clone().map(|assets| {
            let woken = Arc::clone(&woken);
            Images::new(assets, setup.images, move || woken())
        });
        let sounding = {
            let woken = Arc::clone(&woken);
            Desk::new(setup.assets, setup.sounds, move || woken())
        };
        let module = start(Arc::clone(&setup.program), Box::new(move || woken()));
        let mut scrolls = HostScrolls::new();
        scrolls.set(setup.scrolling);
        Self {
            measure: setup.measure,
            images,
            sounding,
            state: State {
                module,
                clock: Clock {
                    program: setup.program,
                    frame: 0.0,
                    at: Instant::now(),
                },
                diagnostics: Vec::new(),
                root: None,
                laid: None,
                laid_for: None,
                fresh: true,
                root_made: 0,
                laid_from: 0,
                #[cfg(test)]
                counts: (0, 0),
                meter: Meter::default(),
                scrolls,
                asks: Vec::new(),
                animating: false,
                draw_at: None,
                wakes: Wakes::default(),
                rewake: false,
                asked: None,
                asked_at: None,
                told: None,
                place: setup.placement,
                outline: Outline::default(),
                redraw: false,
                owed_frame: false,
                replies: Vec::new(),
                menu_pastes: Vec::new(),
                copied: Vec::new(),
                control_menu: false,
                held: Vec::new(),
                ended: None,
                told_end: false,
                sent: Vec::new(),
                owed: Owed::default(),
                editing: Editing::new(),
                selecting: Selecting::default(),
                active: true,
                browsers: Browsers::default(),
                cursor_over: None,
                cursor_told: None,
                again: false,
                blink_at: None,
                mods: Mods::default(),
                motions: Motions::default(),
                can_carry: false,
                carrier: Carrier::Idle,
                carry_out: None,
                carried: Vec::new(),
                drags: 0,
            },
        }
    }

    // --- What the person does ---------------------------------------------------------------------

    /// The person did something with the pointer or a key, in the host's points. A pointer input
    /// over a box's scroll bar is the bar's, not the page's. A key that does one of the commands the
    /// page can be told to do now is that command, and the page is told the command and not the key
    /// (`kit/spec/host.md`). Over an editor, the pointer is the editor's as well (a left
    /// press puts its caret and gives it the keyboard; a left press outside every editor's room takes
    /// the keyboard back to the page), and the page is told the place under it. A press ends what an
    /// input method composes in an editor, which stays as typed: the host lets its own system forget
    /// it ([`PageEditors::marked`] says, before).
    ///
    /// A key while an editor has the keyboard is [`Page::key`]'s.
    pub fn input(&mut self, input: Input) {
        if matches!(input, Input::Press { .. })
            && self.state.editing.editors.marked_utf16().is_some()
        {
            self.editors().unmark();
        }
        match input {
            Input::Mods(mods)
            | Input::Key { mods, .. }
            | Input::KeyUp { mods, .. }
            | Input::Move { mods, .. }
            | Input::Press { mods, .. }
            | Input::Release { mods, .. }
            | Input::Extra { mods, .. }
            | Input::Scroll { mods, .. }
            | Input::Magnify { mods, .. }
            | Input::Rotate { mods, .. } => self.track_mods(mods),
            Input::Leave
            | Input::SmartMagnify { .. }
            | Input::Swipe { .. }
            | Input::Pressure { .. } => {}
        }
        let state = &mut self.state;
        let place = state.place;
        let now = state.clock.now();
        let (took, redraw) =
            state
                .scrolls
                .pointer(&into_page(input, place), state.laid.as_deref(), now);
        state.redraw |= redraw;
        if took {
            state.tell_scrolled();
            return;
        }
        if let Input::Key { key, base, mods } = input {
            let press = Press { key, base, mods };
            if let Some(route) = self.selection_key(press) {
                if let Route::Copy(text) = route {
                    let by_person = pencere_view::copy_key(key, mods);
                    self.state.copied.push(Copied { text, by_person });
                }
                return;
            }
            let state = &mut self.state;
            if let Some(command) = state.laid.as_ref().and_then(|laid| laid.command_for(press)) {
                state.event_by_key(Event::Command(command), key, mods);
                return;
            }
        }
        let input = self.menu_press_of(into_page(input, place));
        let Some(input) = self.carrying(input) else {
            return;
        };
        // Over an editor, the pointer is the editor's as well, and the page is told the place under
        // it; after what the editor told (the keyboard it took, the caret it put).
        let due = self.state.editing.editors.rest_due();
        let (under, left) = self.pointer_in_editors(&input);
        // The time a rest is told at is the host's clock to arm, and the pointer's move alone says
        // no frame is wanted: the host is told (`Drained::wake`).
        if self.state.editing.editors.rest_due() != due {
            self.state.rewake = true;
        }
        let tell = self.pointer_in_words(&input, under.is_some());
        let state = &mut self.state;
        state.cursor_over = match input {
            Input::Move { at, .. } | Input::Press { at, .. } | Input::Release { at, .. } => {
                state.laid.as_ref().and_then(|laid| {
                    state
                        .editing
                        .editors
                        .cursor_at(laid, at)
                        .or_else(|| state.selecting.cursor(laid, at))
                })
            }
            Input::Leave => None,
            _ => state.cursor_over,
        };
        if left {
            state.event(Event::Focus(None));
        }
        let told = match under {
            Some(place) => Event::Pointer { input, place },
            None => Event::Input(input),
        };
        match tell {
            Tell::Input => state.event(told),
            Tell::InputThenLeave => {
                state.event(told);
                state.event(Event::PressTaken);
            }
            Tell::Leave => state.event(Event::PressTaken),
            Tell::Nothing => {}
        }
    }

    /// The words' part in a pointer's input, after the editors had it (`editor`: it was over one):
    /// what the page is told of it. What is drawn selected changing wants a frame, and a drag held
    /// past an edge a time to scroll on at.
    fn pointer_in_words(&mut self, input: &Input, editor: bool) -> Tell {
        let state = &mut self.state;
        let Some(laid) = state.laid.clone() else {
            return Tell::Input;
        };
        let mut measured = Measured {
            text: &mut *self.measure,
            images: self.images.as_ref(),
        };
        let (tell, changed) = state.selecting.pointer(input, editor, &laid, &mut measured);
        state.redraw |= changed;
        // A drag held past an edge scrolls on at the next frame.
        if matches!(input, Input::Move { .. }) {
            let asks = state.selecting.scroll(&laid, state.clock.now());
            state.redraw |= !asks.is_empty();
            state.asks.extend(asks);
        }
        tell
    }

    /// The key `press` where it is the selection's: the system's copy and select-all, while words of
    /// the page are selected and no editor has the keyboard. They come before the page's commands.
    fn selection_key(&mut self, press: Press) -> Option<Route> {
        let state = &mut self.state;
        if state.editing.editors.focused().is_some() {
            return None;
        }
        let keyboard = state.clock.program.keyboard();
        let laid = state.laid.as_deref()?;
        match state.selecting.key(press, keyboard, laid)? {
            Own::Copy(Copying::Words(text)) => Some(Route::Copy(text)),
            Own::Copy(Copying::Ask(pieces)) => {
                state.event(Event::CopySelection(pieces));
                Some(Route::Done)
            }
            Own::All => {
                state.redraw = true;
                Some(Route::Done)
            }
        }
    }

    /// Whether the person has words of the page selected, on the page as it shows or not: a
    /// host's own Copy is on while they have, and does what the system's copy key does here.
    #[must_use]
    pub fn has_selection(&self) -> bool {
        self.state.selecting.holds_words()
    }

    /// The words of what the person has selected that are on the page, as they are copied; `None`
    /// where none of them are. The rows of a long list that are not on the page are not among
    /// them: the copy key ([`Page::key`]) copies every one.
    #[must_use]
    pub fn selected_text(&self) -> Option<String> {
        let laid = self.state.laid.as_deref()?;
        self.state.selecting.text(laid)
    }

    /// The host starts the system's drag of what an element carries ([`Host::carry`], and it ends
    /// the drag with [`Page::carried`]): `on` makes the pointer's moves of an element that carries
    /// begin one. A host that does not says nothing (it is off), and an element that carries is
    /// then like any other: the page is told every move and the release.
    ///
    /// A host that carries keeps the contract of the pointer: the moves of a held button come to
    /// the page whether the pointer is over it or not, and the release of it always; a `Leave`
    /// comes only where no button is held (one that comes while a press is waiting to become a drag
    /// ends the wait). The drag begins in the `input` that moved the pointer, so the host drains the
    /// page and delivers what it said ([`Drained::deliver`]) at once, in that same event: it is
    /// the system's event it opens the drag with. The view an element that is also dragged by the
    /// page leaves is the page's room, not the strip a host keeps over it ([`Placement::inset`]).
    pub fn set_carry(&mut self, on: bool) {
        let state = &mut self.state;
        state.can_carry = on;
        if !on {
            // A drag that was going has no host to end it: it is over, not done.
            if let Carrier::Going { id } = state.carrier {
                state.event(Event::Carried { id, done: false });
            }
            state.carrier = Carrier::Idle;
            state.carry_out = None;
        }
    }

    /// Where the pointer is, in the page's points, about what an element that carries asks of it:
    /// pressed on one with the main button, it is a drag out of the view once it has moved
    /// [`DRAG_START`] points (one that the page also drags, once it is out of the view); from then
    /// on the page is told none of the pointer's moves nor its release (but that the pointer left the
    /// view as it began, where the page also drags the element), and `Drained::carry` has what the
    /// host starts the system's drag with. The input, or none where it is the system's now.
    fn carrying(&mut self, input: Input) -> Option<Input> {
        let state = &mut self.state;
        if !state.can_carry {
            return Some(input);
        }
        if let Carrier::Going { id } = state.carrier {
            match input {
                Input::Move { .. } | Input::Release { .. } | Input::Leave => return None,
                // A press says the host lost the end of the drag: it is over.
                Input::Press { .. } => {
                    state.carrier = Carrier::Idle;
                    state.event(Event::Carried { id, done: false });
                }
                _ => {}
            }
        }
        match input {
            Input::Press {
                at,
                button: Button::Left,
                ..
            } => {
                state.carrier = match state.laid.as_ref().and_then(|laid| laid.carry_at(at)) {
                    Some(held) => Carrier::Pressed { from: at, held },
                    None => Carrier::Idle,
                };
            }
            // The host sends no leave while the button is held: one that comes means the release
            // was lost, and a move after it is no drag.
            Input::Release {
                button: Button::Left,
                ..
            }
            | Input::Leave => state.carrier = Carrier::Idle,
            Input::Move { at, .. } => {
                let Carrier::Pressed { from, held } = &state.carrier else {
                    return Some(input);
                };
                let begins = if held.draggable {
                    state.laid_for.is_some_and(|(size, _, _)| {
                        at.x < 0.0 || at.y < 0.0 || at.x > size.w || at.y > size.h
                    })
                } else {
                    let (dx, dy) = (at.x - from.x, at.y - from.y);
                    dx * dx + dy * dy >= DRAG_START * DRAG_START
                };
                if !begins {
                    return Some(input);
                }
                let (id, carry, rect, draggable) =
                    (held.id, held.carry.clone(), held.rect, held.draggable);
                // The sandbox held what a page says to the rule already; a host does not hand on
                // what breaks it whatever the page was made of.
                if !carriable(&carry) {
                    state.carrier = Carrier::Idle;
                    return Some(input);
                }
                let place = state.place;
                // What the page says it carries now is what it carried when the drag began, for
                // as long as the application takes to ask.
                state.drags += 1;
                let drag = state.drags;
                state.carried.push((drag, id, carry.files.clone()));
                if state.carried.len() > CARRIED_KEPT {
                    state.carried.remove(0);
                }
                state.carry_out = Some(CarryOut {
                    id,
                    carry,
                    at: place.point_to_host(at),
                    rect: place.to_host(rect),
                    drag,
                });
                state.carrier = Carrier::Going { id };
                state.redraw = true;
                // Where the element is the page's own drag too, the page is told the pointer left the view as the system
                // takes the drag: what it showed of its drag (a card at the pointer) is not left where the pointer
                // was before, under the system's. The move itself is the system's.
                return draggable.then_some(Input::Leave);
            }
            _ => {}
        }
        Some(input)
    }

    /// The system's drag that [`Host::carry`] began is over, `done` where something took what was
    /// carried: the page is told ([`Event::Carried`], which lets go of what the pointer held in its
    /// `Ui`s) and hears the pointer again. Nothing happens where no drag is going (a host that
    /// tells the end twice, or of a drag the drive never began).
    pub fn carried(&mut self, done: bool) {
        let state = &mut self.state;
        let Carrier::Going { id } = state.carrier else {
            return;
        };
        state.carrier = Carrier::Idle;
        // The pointer went where the system took it: where it was over the page is not known now.
        state.cursor_over = None;
        state.event(Event::Carried { id, done });
    }

    /// The modifiers held, as far as the host has said.
    pub fn mods(&self) -> Mods {
        self.state.mods
    }

    /// The modifiers held are `mods` (as far as the host says): what the editors draw by them is drawn
    /// again, a word the pointer is on is told of or taken back, and the pointer's shape over it is
    /// the host's to take ([`Drained::cursor`]) though the pointer did not move.
    fn track_mods(&mut self, mods: Mods) {
        if mods == self.state.mods {
            return;
        }
        self.state.mods = mods;
        let due = self.state.editing.editors.rest_due();
        self.edit(false, |editors, laid, measure, now| {
            editors.set_mods(laid, mods, now, measure);
        });
        let state = &mut self.state;
        if state.editing.editors.rest_due() != due {
            state.rewake = true;
        }
        let over = state.laid.as_ref().and_then(|laid| {
            state
                .editing
                .editors
                .cursor_here(laid)
                .or_else(|| state.selecting.cursor_here(laid))
        });
        if over != state.cursor_over {
            state.cursor_over = over;
            state.cursor_told = over;
        }
    }

    /// Whether the page binds the key pressed to a command, or the words selected on it do (the
    /// system's copy and select-all). Such a key is told the page as that command and not as a key
    /// ([`Page::input`]), or is the selection's ([`Page::key`]).
    #[must_use]
    pub fn binds(&self, press: Press) -> bool {
        let state = &self.state;
        let selected = state.editing.editors.focused().is_none()
            && state.selecting.binds(press, state.clock.program.keyboard());
        selected
            || state
                .laid
                .as_ref()
                .is_some_and(|laid| laid.command_for(press).is_some())
    }

    /// A key pressed, and where it went: to the editor with the keyboard first — the page's command
    /// for the key, the editor's own, the text ([`PageEditors::key`]) — and where no editor has the
    /// keyboard, to the page ([`Page::input`]), which is [`Route::NotEditor`]. The rest of the route
    /// is the host's: `Type`, the key to its system's handling of text, which says what is typed
    /// ([`PageEditors::type_text`]); `Copy` and `Cut`, the text to its pasteboard; `Paste`, its
    /// pasteboard's text to [`PageEditors::paste`].
    pub fn key(&mut self, press: Press) -> Route {
        self.track_mods(press.mods);
        if let Some(route) = self.selection_key(press) {
            return route;
        }
        let route = self.editors().key(press);
        if route == Route::NotEditor {
            self.input(Input::key(press));
        }
        route
    }

    /// A key went up. An editor with the keyboard took the keys that went down, so the page heard
    /// none of them go down, and hears none go up.
    pub fn key_up(&mut self, press: Press) {
        self.track_mods(press.mods);
        if self.state.editing.editors.focused().is_none() {
            self.input(Input::key_up(press));
        }
    }

    /// The wheel or the trackpad over `at`, in the host's points, by `dx` and `dy` (positive: the
    /// content moves left and up), `phase` the part of the gesture the system says it is and
    /// `precise` whether the device says its points as fingers do and not as steps of a wheel. The
    /// drive scrolls the box under the pointer itself, on the page as it was last laid out; a turn no
    /// box took is the page's, as [`Input::Scroll`], with the modifiers held ([`Input::Mods`]). A
    /// turn that moves nothing (the fingers that came down, the ones that left) is told to no box
    /// and no page: the gesture is told when it moves.
    pub fn wheel(&mut self, at: Point, dx: f32, dy: f32, phase: Phase, precise: bool) {
        let state = &mut self.state;
        let place = state.place;
        let (page_at, zoom) = (place.to_page(at), place.zoom);
        let (dx, dy) = (dx / zoom, dy / zoom);
        let now = state.clock.now();
        let left = match state.laid.clone() {
            Some(laid) => {
                let zoom = state.mods.command;
                let wheel = state
                    .scrolls
                    .wheel(&laid, page_at, (dx, dy), phase, zoom, now);
                state.redraw |= wheel.took;
                state.tell_scrolled();
                wheel.left
            }
            None => Point::new(dx, dy),
        };
        // What no box took is the page's.
        if left.x != 0.0 || left.y != 0.0 {
            let mods = state.mods;
            state.event(Event::Input(Input::Scroll {
                at: page_at,
                dx: left.x,
                dy: left.y,
                phase,
                precise,
                mods,
            }));
        }
    }

    /// A pinch over `at`, in the host's points: the content is to be `1 + by` times as large as it
    /// was at the gesture's last event, `phase` the part of the gesture it is.
    pub fn magnify(&mut self, at: Point, by: f32, phase: GesturePhase) {
        let mods = self.state.mods;
        self.input(Input::Magnify {
            at,
            by,
            phase,
            mods,
        });
    }

    /// A double tap with two fingers over `at`, in the host's points.
    pub fn smart_magnify(&mut self, at: Point) {
        self.input(Input::SmartMagnify { at });
    }

    /// A rotation over `at`, in the host's points, by `degrees` (counter-clockwise is positive)
    /// since the gesture's last event.
    pub fn rotate(&mut self, at: Point, degrees: f32, phase: GesturePhase) {
        let mods = self.state.mods;
        self.input(Input::Rotate {
            at,
            degrees,
            phase,
            mods,
        });
    }

    /// A swipe of three fingers, one step in the direction `dx` and `dy` say (−1, 0 or 1).
    pub fn swipe(&mut self, dx: i32, dy: i32) {
        self.input(Input::Swipe { dx, dy });
    }

    /// A press on a trackpad that feels its force, over `at`, in the host's points: `stage` is 0, 1
    /// or 2 and `pressure` from 0 to 1.
    pub fn pressure(&mut self, at: Point, stage: u8, pressure: f32) {
        self.input(Input::Pressure {
            at,
            stage,
            pressure,
        });
    }

    /// The text of the host's field named `field` changed: the person typed, pasted or deleted.
    pub fn text(&mut self, field: Id, text: &str) {
        self.state.event(Event::Text {
            field,
            text: text.to_owned(),
        });
    }

    /// The host says whether it shows browsers (the rooms of [`pencere_view::Element::browser`]): it
    /// puts its engine's page where [`pencere_view::Paint::Browser`] says and does what the page asks
    /// ([`crate::Host::browser`]), telling the page what each is and does ([`Page::browser`]). A
    /// host that says nothing shows none: the drive draws a placeholder in each room and tells the
    /// page, once for each browser, that this host shows none, so that a page never waits for a state
    /// no host will give.
    ///
    /// The keyboard goes to a browser as it does to a field ([`pencere_view::Keyboard::Field`]): a
    /// key in the browser's [`pencere_view::BrowserOptions::keys`] is the page's and the host gives
    /// it to the page ([`Page::input`]) without the browser seeing it, and every other key the host
    /// gives the browser first. The host's engine runs apart from the host, so it says some time after
    /// whether the web page and the engine had a use for the key: a key they had none for the host
    /// then gives the page, as it does a field's key the field has no use for.
    pub fn set_browsers(&mut self, shown: bool) {
        self.state.browsers.shown = shown;
    }

    /// The host's browser named `browser` is, or does, what `state` says: all of it, told each time
    /// any of it changes. What is said of a browser the page does not name (any more) is passed over.
    pub fn browser(&mut self, browser: Id, state: BrowserState) {
        if let Some(event) = self.state.browsers.said(browser, state) {
            self.state.event(event);
        }
    }

    /// A link of the host's browser named `browser` opens a new window at `url`, and the page said it
    /// is the page that opens it ([`pencere_view::BrowserWindows::Page`]). `background` is that the
    /// person asked for it behind the page they are on (a click with the command key, a click of the
    /// middle button).
    pub fn browser_window(&mut self, browser: Id, url: &str, background: bool) {
        self.state.event(Event::BrowserWindow {
            browser,
            url: url.to_owned(),
            background,
        });
    }

    /// The browsers of the page, as of the last frame, in the host's points.
    pub fn browsers(&self) -> &[Browser] {
        &self.state.outline.browsers
    }

    /// The person clicked into the host's field named `field`, or the keyboard went back to the
    /// page of itself (`None`); not told when it went where the page's reply sent it.
    pub fn focus(&mut self, field: Option<Id>) {
        let state = &mut self.state;
        // The person clicked into a field: the keyboard is not an editor's any more.
        if field.is_some() {
            state.editing.editors.set_focus(None);
            state.editing.person_moved_keyboard();
            state.selecting.clear();
            state.redraw = true;
        }
        state.event(Event::Focus(field));
    }

    /// The person picked the `index`th entry of the menu the host showed, the one with this `serial`
    /// ([`pencere_view::Menu::serial`]): the page asked for it, though not necessarily last, since a host shows
    /// one at a time and not the ones asked for while it is up. An entry the host performs itself
    /// ([`MenuEntry::Paste`]) is done first: the pasteboard's text is asked of `host`
    /// ([`Host::paste`]) and pasted in the editor as its paste key would, so that the page, which is
    /// told the pick as any, never reads it.
    pub fn pick(&mut self, serial: u64, index: usize, host: &mut dyn Host) {
        // The drive's own menu: its one line copies what is selected, and the page is not told.
        if serial == COPY_MENU {
            let state = &mut self.state;
            match state
                .laid
                .as_deref()
                .and_then(|laid| state.selecting.copy(laid))
            {
                Some(Copying::Words(text)) => host.copy(text, true),
                Some(Copying::Ask(pieces)) => state.event(Event::CopySelection(pieces)),
                None => {}
            }
            return;
        }
        // The menu is picked from once: what it held is not asked of again.
        let at = self
            .state
            .menu_pastes
            .iter()
            .position(|(held, _)| *held == serial);
        let pastes = at.map(|at| self.state.menu_pastes.remove(at).1);
        let paste = pastes
            .and_then(|pastes| pastes.get(index).copied())
            .flatten();
        if let Some(editor) = paste
            && self.state.editing.editors.focused() == Some(editor)
            && let Some(text) = host.paste()
        {
            self.edit(true, |editors, laid, measure, now| {
                editors.paste(laid, &text, measure, now);
            });
        }
        self.state.event(Event::MenuPick { serial, index });
    }

    /// The person asked for the command named `id`, from the host's list of what the page can be
    /// told to do ([`Outline::commands`]). The keys of a command are not told here: the drive tells
    /// the page the command in place of a key it is told that does one, and that command is a key's
    /// (its answer has the person's word for the pasteboard only where the key is a copy or a cut).
    pub fn command(&mut self, id: Id) {
        self.state.event(Event::Command(id));
    }

    /// The command `id` was asked for on the element `target`, one of the actions it lists
    /// ([`pencere_view::Detail::actions`]): the page does it on that element.
    pub fn command_on(&mut self, id: Id, target: Id) {
        self.state.event(Event::CommandOn { id, target });
    }

    /// `target` is to be shown (a screen reader moved to it, or an agent asked to see it): the
    /// element of that id, or, with `index` (from 1), that row of the list, table or tree of that id.
    pub fn reveal(&mut self, target: Id, index: Option<u32>) {
        self.state.event(Event::Reveal { target, index });
    }

    /// Files were dropped on the page at `at`, in the host's points: their paths, and nothing more
    /// of them (a host that gives the page files with handles says [`Page::give`]).
    pub fn files(&mut self, at: Point, paths: Vec<String>) {
        let at = self.state.place.to_page(at);
        self.state.event(Event::Files {
            at,
            source: FileSource::Drop,
            entries: Vec::new(),
            paths,
            moving: false,
        });
    }

    /// The person dropped an address on the page at `at`, in the host's points: the address as
    /// text. The host has found it a link a page may open (`http` or `https`, as the `link` of a
    /// reply is); a page is not told of any other.
    pub fn link_dropped(&mut self, at: Point, url: String) {
        let at = self.state.place.to_page(at);
        self.state.event(Event::LinkDropped { at, url });
    }

    /// The person gave the page `entries` at `at`, in the host's points, as `source` says: dropped
    /// there, pasted at the caret, chosen in the Open panel the page asked for (no entries: the
    /// person turned it away). Each with the handle the host made of it (specification §8.9): the
    /// page draws a file as `file:` and the handle, and the host's [`pencere_sandbox::Assets`]
    /// answers that name from its own table of handles, never from a path.
    pub fn give(&mut self, at: Point, source: FileSource, entries: Vec<FileEntry>) {
        self.give_moving(at, source, entries, false);
    }

    /// As [`Page::give`], with whether the person moves the files (of [`FileSource::Pane`] and of a
    /// paste that follows a cut): the page tells its program, which moves them only where it knows
    /// it can.
    pub fn give_moving(
        &mut self,
        at: Point,
        source: FileSource,
        entries: Vec<FileEntry>,
        moving: bool,
    ) {
        let at = self.state.place.to_page(at);
        let paths = entries
            .iter()
            .filter_map(|entry| entry.path.clone())
            .collect();
        self.state.event(Event::Files {
            at,
            source,
            entries,
            paths,
            moving,
        });
    }

    /// `count` files dragged from outside the page are over it at `at`, in the host's points.
    pub fn files_over(&mut self, at: Point, count: usize) {
        let at = self.state.place.to_page(at);
        self.state.event(Event::FilesOver { at, count });
    }

    /// The files dragged over the page went from it without being dropped.
    pub fn files_left(&mut self) {
        self.state.event(Event::FilesLeft);
    }

    /// The person chose a place in the Save panel the page asked for ([`pencere_view::Panel::Save`]), or turned
    /// it away (`None`).
    pub fn saving(&mut self, saving: Option<Saving>) {
        self.state.event(Event::Saving(saving));
    }

    /// The application the drag `drag` ([`CarryOut::drag`]) out of the view of the element named
    /// `carry` was let go on asks for its `index`th (from 0) file ([`pencere_view::Carry::files`]): `place` is the place the host
    /// made to write it to, which the page passes on to its program; none, where that file will not
    /// be written (it was given up, or the host could not make a place). The page is told whenever
    /// it comes, which is after [`Page::carried`], for each file, in any order: nothing of the
    /// drag the host held back or of the page's own state is waited for.
    ///
    /// The page is told, with the place, the file as it said it when that drag began
    /// ([`Event::Delivering::entry`]): the application asks by number, and the page may have said
    /// other files since, in a later drag of the same element too. Where the drag carried nothing at
    /// that number, or is not one this page began of that element (or is too old to be remembered),
    /// there is no entry, and no place either: nothing is delivered that the drag did not carry.
    pub fn delivering(&mut self, carry: Id, drag: u64, index: usize, place: Option<Saving>) {
        self.delivering_to(carry, drag, index, place, false);
    }

    /// As [`Page::delivering`], where `pane` says the asker is a pane of this application (not another
    /// one): the page does not show a transfer of its own for it.
    pub fn delivering_to(
        &mut self,
        carry: Id,
        drag: u64,
        index: usize,
        place: Option<Saving>,
        pane: bool,
    ) {
        let entry = self
            .state
            .carried
            .iter()
            .find(|(number, carrier, _)| *number == drag && *carrier == carry)
            .and_then(|(_, _, files)| files.get(index))
            .cloned();
        let place = place.filter(|_| entry.is_some());
        self.state.event(Event::Delivering {
            carry,
            index,
            entry,
            place,
            drag,
            pane,
        });
    }

    /// A pane of this application the drag `drag` ([`CarryOut::drag`], or [`crate::host::CopiedFiles`]'s)
    /// out of the view of the element named `carry` was let go on asks where the `index`th (from 0) of
    /// the files it carried is: `handle` is what the page passes on to its program, which answers
    /// `files.lend(handle, path)`. The page is told with the file as it said it when the drag began
    /// ([`Event::Lending::entry`]); a drag it does not remember has none, and its program has nothing
    /// to lend.
    pub fn lending(&mut self, carry: Id, drag: u64, index: usize, handle: String) {
        let entry = self
            .state
            .carried
            .iter()
            .find(|(number, carrier, _)| *number == drag && *carrier == carry)
            .and_then(|(_, _, files)| files.get(index))
            .cloned();
        self.state.event(Event::Lending {
            carry,
            index,
            entry,
            drag,
            handle,
        });
    }

    /// The program that opened the page said something: one JSON object, as it wrote it.
    pub fn message(&mut self, text: &str) {
        self.state.owed.heard(text);
        self.state.module.message(text.to_owned());
    }

    /// The program has read enough that the page may say what it was told the program had no room
    /// for.
    pub fn room(&mut self) {
        self.state.module.room();
    }

    // --- What the host is like ---------------------------------------------------------------------

    /// How the page's boxes scroll on the host's system.
    pub fn set_scrolling(&mut self, scrolling: Scrolling) {
        self.state.scrolls.set(scrolling);
        self.state.redraw = true;
    }

    /// The host's text is this much larger than the kit's own ([`Placement::zoom_for`]): the page is
    /// drawn that much larger, and laid out again. What is not a size (none, less, not a number)
    /// changes nothing.
    pub fn set_zoom(&mut self, zoom: f32) {
        if !(zoom.is_finite() && zoom > 0.0) {
            return;
        }
        let state = &mut self.state;
        if state.place.zoom != zoom {
            state.place.zoom = zoom;
            state.redraw = true;
        }
    }

    /// What measures the page's text from now on: the host's, as it now draws it (another font,
    /// another renderer). The page is laid out again.
    pub fn set_measure(&mut self, measure: Box<dyn Measure>) {
        self.measure = measure;
        self.state.fresh = true;
        self.state.redraw = true;
    }

    /// Whether the host's keyboard is in the page (not one of its fields, not another view) of the
    /// person's window: an editor's caret is drawn, and blinks, only then.
    pub fn set_active(&mut self, active: bool) {
        if !active {
            // The pointer's rest, and the modifiers, are of a window that has the keyboard.
            self.track_mods(Mods::default());
            self.state.editing.editors.end_rest();
        }
        let state = &mut self.state;
        let was = state.editing.blink;
        state.editing.blink.set_active(active);
        if state.editing.blink != was && state.editing.editors.focused().is_some() {
            state.redraw = true;
        }
        // What is selected is drawn half while the keyboard is elsewhere.
        state.redraw |= state.active != active && state.selecting.holds_words();
        state.active = active;
    }

    /// Whether the host draws the caret itself, as a terminal host does with its cursor: the page
    /// draws none of its own (the selection stays) and asks for no frame to blink one. The host
    /// finds where the caret is from [`Page::editors`]. Off, as for a host that draws what the page
    /// paints.
    pub fn set_host_caret(&mut self, host: bool) {
        let state = &mut self.state;
        if state.editing.blink.is_host() != host {
            state.editing.blink.set_host(host);
            state.redraw = true;
        }
    }

    /// What the host says of how its terminal draws its cursor and its selection
    /// ([`pencere_sandbox::Program::terminal_look`]) is not what it was: the page is told
    /// ([`Event::TerminalLook`]) and reads it again. Called where the host calls the page's other
    /// methods (the thread of the pane): a host that reloads its settings on another thread wakes
    /// the pane's by the way it wakes it for anything, and calls this there, and only when what it
    /// says changed.
    pub fn terminal_look_changed(&mut self) {
        self.state.event(Event::TerminalLook);
    }

    /// Where the page stands in the host's view.
    pub fn placement(&self) -> Placement {
        self.state.place
    }

    // --- Frames, wakes and what the page said ------------------------------------------------------

    /// The page for the frame `at`, laid out and painted, its editors in their places. The frame
    /// takes what the module has put out, wakes the page if the time it asked for has come (before
    /// it asks for the frame's page), and asks for a page for this size, for the next step of one
    /// that is moving, or for the time the page asked to be drawn at; a page that is none of these
    /// is not asked for.
    pub fn frame(&mut self, at: FrameAt) -> Painted {
        let mut measured = Measured {
            text: &mut *self.measure,
            images: self.images.as_ref(),
        };
        self.state.frame(at, &mut measured, self.images.as_ref())
    }

    /// Whether the page wants the next frame: it is moving, its boxes are, or the frame just drawn
    /// left something for it.
    pub fn animating(&self) -> bool {
        self.moves() || self.state.again
    }

    /// Whether something moves: the page's own program asks for its next step, a transition, a box
    /// that scrolls or a caret that glides. What is left for the next frame to settle is not motion.
    fn moves(&self) -> bool {
        let state = &self.state;
        state.animating
            || state.motions.moving()
            || state.scrolls.moving(state.clock.frame)
            || state.editing.glide.moving()
    }

    /// Whether the page wants the next frame for something that comes to an end: as
    /// [`Page::animating`], but not for what moves for as long as it is on the page (a spin), which
    /// has no end to wait for. A host that waits for the page to rest ([`crate::Headless::idle`])
    /// asks this.
    pub fn animating_to_rest(&self) -> bool {
        let state = &self.state;
        state.animating
            || state.motions.ends()
            || state.scrolls.moving(state.clock.frame)
            || state.editing.glide.moving()
            || state.again
    }

    /// Asks the page for itself again at the next frame, though nothing the drive knows of changed:
    /// what a host does when its view is shown anew, or a test that reads what the page shows of
    /// what changed in it with no reply that asked for a frame.
    pub fn refresh(&mut self) {
        self.state.asked = None;
        self.state.redraw = true;
    }

    /// Whether the frame just drawn left work for the next one that is not motion — a layout an
    /// editor asked for, a scroll to keep its caret in view — which a frame at the same time does. A
    /// host that draws frames by its clock need not ask: [`Page::animating`] says it too; a host
    /// that drives the page by hand and moves time itself draws the next frame at once for it, and
    /// draws none for what only moves.
    pub fn unsettled(&self) -> bool {
        self.state.again
    }

    /// The earliest of the times the page itself asked for, on the frames' clock: to be drawn at
    /// (its frame's `wake_at`) or woken at (a reply's `wake`). Not the caret's blink nor the scroll
    /// bars', which are the drive's ([`Page::wake_at`] has every one).
    pub fn asks_at(&self) -> Option<f64> {
        let state = &self.state;
        [state.draw_at, state.wakes.waiting()]
            .into_iter()
            .flatten()
            .reduce(f64::min)
    }

    /// Whether the page is looked at from now on: what its frames cost is measured (how many pages
    /// its script made, how long each call into it took, how long laying the page out and painting
    /// it took) and [`Page::inspection`] says the page element by element. Off to begin with and
    /// when turned off: nothing is measured, no clock is read and no model is built, so that a page
    /// nobody looks at pays nothing for it.
    pub fn inspect(&mut self, on: bool) {
        self.state.meter.set(on, self.state.module.renders());
        self.state.module.time_calls(on);
    }

    /// Whether the page is looked at ([`Page::inspect`]).
    pub fn inspecting(&self) -> bool {
        self.state.meter.on
    }

    /// The page as the last frame left it, element by element, with what that frame cost: `None`
    /// while the page is not looked at ([`Page::inspect`]) and before its first frame. What
    /// shows of a secret field's value is nothing, as in a reading ([`crate::Reading`]).
    pub fn inspection(&self) -> Option<Inspection> {
        if !self.state.meter.on {
            return None;
        }
        let laid = self.state.laid.as_deref()?;
        // Where the page put the elements, as what a screen reader is told is read.
        let resting = laid.without_loops();
        let laid = resting.as_ref().unwrap_or(laid);
        // The style is read from the page the layout was made from: a page the script made since
        // is not it (a layout that is only due again, for the host's measure or an editor's room,
        // is of the same page).
        let page = self
            .state
            .root
            .as_ref()
            .filter(|_| self.state.laid_from == self.state.root_made);
        Some(Inspection::of(
            laid,
            page,
            self.state.place,
            self.state.meter.frames(),
        ))
    }

    /// The place in the page's tree ([`pencere_view::Inspected::path`]) of the topmost element
    /// that shows at `at`, in the host's points: named or not, the layers over the rest and what a
    /// box cuts off cut, where the page put it (as [`Page::inspection`] has it, with no loop's
    /// movement). `None` where none shows or the page is not laid out.
    pub fn inspect_at(&self, at: Point) -> Option<Vec<usize>> {
        let laid = self.state.laid.as_deref()?;
        let resting = laid.without_loops();
        resting
            .as_ref()
            .unwrap_or(laid)
            .inspect_at(self.state.place.to_page(at))
    }

    /// Whether the drive keeps, from now on, every event it tells the page ([`Page::told`]) and
    /// every reply whole ([`Drained::replies`] with what they asked of the editors, which the drive
    /// otherwise takes out of them as it does it): what a host that tests a page reads. Off unless
    /// asked; turned off, what was kept goes.
    pub fn record(&mut self, record: bool) {
        match (record, self.state.told.is_some()) {
            (true, false) => self.state.told = Some(Vec::new()),
            (false, true) => self.state.told = None,
            _ => {}
        }
    }

    /// The events the drive told the page since it was asked to keep them ([`Page::record`]), in
    /// order: what the person did, the editors' events, the boxes scrolled, the commands.
    pub fn told(&self) -> &[Event] {
        self.state.told.as_deref().unwrap_or_default()
    }

    /// The time a frame of the page at rest is next wanted at, on the frames' clock: the earliest of
    /// the time the page asked to be drawn at, the one it asked to be woken at (a wake is given from
    /// a frame), when the scroll bars go and when the caret next blinks.
    pub fn wake_at(&self) -> Option<f64> {
        let state = &self.state;
        [
            state.draw_at,
            state.wakes.waiting(),
            state.scrolls.wake_at(state.clock.frame),
            state.blink_at,
            state.editing.editors.rest_due(),
            state.selecting.scroll_at(),
        ]
        .into_iter()
        .flatten()
        .reduce(f64::min)
    }

    /// The host's view is not seen and draws no frames, and it is `now` on the frames' clock: the
    /// page is woken if the time it asked to be woken at has come and a second has passed since it
    /// was last woken (the frames wake it while the view is seen). When to ask again, if the page
    /// waits for a wake.
    pub fn wake_unseen(&mut self, now: f64) -> Option<f64> {
        let state = &mut self.state;
        if state.wakes.unseen(now) {
            state.module.wake(now);
        }
        state.wakes.unseen_at()
    }

    /// Hands over what the page has said since the last call ([`Drained::deliver`] does it to a
    /// [`crate::Host`]). Never waits.
    pub fn drain(&mut self) -> Drained {
        let state = &mut self.state;
        // Asked before the module's answers are taken: with nothing left to do, what is taken holds
        // the answer to every press it was told.
        let answered = state.module.idle();
        state.sync(false, self.images.as_ref());
        if answered {
            state.offer_copy();
        }
        // What was decoded since the host last looked comes before what the replies say now: an end
        // of every sound among them ends it too.
        self.sounding.take(&mut state.diagnostics);
        let ended = if state.told_end {
            None
        } else {
            state.ended.clone().inspect(|_| state.told_end = true)
        };
        let mut replies = std::mem::take(&mut state.replies);
        // What the page asks of its browsers is held to the rule of the addresses a browser goes to
        // before the host sees it, and the page is told what was refused.
        for answer in &mut replies {
            for event in state.browsers.check(&mut answer.reply.browser) {
                state.event(event);
                state.redraw = true;
            }
            let asks = std::mem::take(&mut answer.reply.sound);
            answer.reply.sound = self.sounding.resolve(asks, &mut state.diagnostics);
        }
        let held = state.held.len();
        hold(
            &mut replies,
            &state.outline.fields,
            &state.outline.browsers,
            state.browsers.shown,
            &mut state.held,
        );
        // What was held waits for the frame that lays its field out, and a reply that a frame took
        // (so that it asked for none) has no other frame coming: the host is to draw one.
        state.redraw |= state.held.len() > held;
        let redraw = std::mem::take(&mut state.redraw);
        state.owed_frame |= redraw;
        Drained {
            replies,
            copied: std::mem::take(&mut state.copied),
            redraw,
            diagnostics: std::mem::take(&mut state.diagnostics),
            ended,
            sent: std::mem::take(&mut state.sent),
            wake: std::mem::take(&mut state.rewake),
            cursor: state.cursor_told.take(),
            carry: state.carry_out.take(),
            sounds: self.sounding.late(),
        }
    }

    /// Whether a sound the page asked for is still being decoded, once what the decoder has done is
    /// taken (a sound that took more than [`SoundLimits::wait`] is given up on here, and the page's
    /// author told with the next drain's diagnostics): what a host that settles a page waits for, as it
    /// waits for its images ([`Page::images`]).
    pub fn sounds_waiting(&mut self) -> bool {
        self.sounding.take(&mut self.state.diagnostics);
        self.sounding.waiting()
    }

    /// When the page gives up on the oldest sound that is being decoded, if one is: a host that plays
    /// the page's sounds drains it then, for the page's author is told and the host does not wait
    /// for what is not coming. Anything the decoder finishes wakes the host before that.
    pub fn sounds_deadline(&self) -> Option<Instant> {
        self.sounding.deadline()
    }

    // --- What the page is now ----------------------------------------------------------------------

    /// The middle of the element named `id`, in the host's points, where a press reaches it: it is
    /// the topmost there, or holds it. What the pointer does to an element is done there, so that
    /// what a person clicks on is what an agent clicks on.
    ///
    /// # Errors
    ///
    /// The element is not on the page (or the page is not laid out), or what lies over its middle
    /// (a box over it, the edge of a box that scrolls) is what a press there reaches.
    pub fn reach(&self, id: Id) -> Result<Point, Unreachable> {
        let laid = self.state.laid.as_deref().ok_or(Unreachable::Absent)?;
        let rect = laid.bounds(id).ok_or(Unreachable::Absent)?;
        let rect = self.state.place.to_host(rect);
        let at = Point::new(rect.x + rect.w / 2.0, rect.y + rect.h / 2.0);
        if self.reaches(id, at) {
            Ok(at)
        } else {
            Err(Unreachable::Covered)
        }
    }

    /// Whether a press at the middle of what shows of the element named `id` reaches it: `Some(false)`
    /// where something lies over it (a scrim over a page that a modal layer does not shut out), `None`
    /// where it is not on the page or none of it shows ([`pencere_view::Laid::reached_where_shown`]).
    pub fn reached_where_shown(&self, id: Id) -> Option<bool> {
        self.state.laid.as_deref()?.reached_where_shown(id)
    }

    /// Whether a press at `at` (the host's points) reaches the element named `id`: it is the
    /// topmost there, or holds it.
    pub fn reaches(&self, id: Id, at: Point) -> bool {
        self.state
            .laid
            .as_deref()
            .is_some_and(|laid| laid.ids_at(self.state.place.to_page(at)).contains(&id))
    }

    /// What is still going on after what the page was told: whether the module has more to do, how
    /// many calls to the program have no answer, whether an image is on its way, whether the page
    /// is laid out for what it last was, and whether anything moves. Never waits: a host that
    /// has an agent wait looks at every drain and every wake. It takes in what the module has put
    /// out (the drain after it has it all), and asks the module before it takes, so that a page
    /// that says it is idle has said everything it will say to what it was told.
    pub fn rest(&mut self) -> Rest {
        let idle = self.state.module.idle();
        // Asked before what has come is taken in, as the module is: an image that arrives between
        // the two is then taken in by `sync` and was still on its way when asked.
        let images = self.images.as_ref().is_some_and(Images::busy);
        self.state.sync(false, self.images.as_ref());
        let state = &self.state;
        Rest {
            unprocessed: !idle,
            calls: state.owed.count(),
            images,
            unsettled: state.again || state.fresh || state.redraw || state.owed_frame,
            moving: self.moves(),
        }
    }

    /// What an agent reads of the page as it was last laid out: its elements, fields, editors,
    /// boxes that scroll, commands, where the keyboard is and whether it is at rest
    /// ([`Page::rest`]). `input` is what only the host has (what its fields hold).
    pub fn reading(&mut self, input: &ReadingInput<'_>) -> Reading {
        let rest = self.rest();
        crate::reading::read(self, input, rest)
    }

    /// The editor under `at` (the host's points), whether or not it has the keyboard, and the place
    /// in its document there: what a reading finds the lines an editor shows by.
    pub(crate) fn place_in_editor(&mut self, at: Point) -> Option<(Id, usize)> {
        let at = self.state.place.to_page(at);
        self.edit(false, |editors, laid, measure, _| {
            editors.place_at(laid, at, measure)
        })
        .flatten()
    }

    /// The fields, what a screen reader says, the tooltips and the commands of the page, as of the
    /// last frame, in the host's points.
    pub fn outline(&self) -> &Outline {
        &self.state.outline
    }

    /// The fields of the page, as of the last frame, in the host's points.
    pub fn fields(&self) -> &[Field] {
        &self.state.outline.fields
    }

    /// The page as the module last handed it out; `None` before its first.
    pub fn root(&self) -> Option<&Element> {
        self.state.root.as_ref()
    }

    /// The page as it was last laid out, in the page's own points; `None` before its first frame.
    pub fn laid(&self) -> Option<&Laid> {
        self.state.laid.as_deref()
    }

    /// The page's images, if it has a bundle: a host draws an image of the draw list with
    /// [`Images::bitmap`].
    pub fn images(&self) -> Option<&Images> {
        self.images.as_ref()
    }

    /// The pages the page took from its module, and the times it laid itself out.
    #[cfg(test)]
    pub(crate) fn counts(&self) -> (usize, usize) {
        self.state.counts
    }

    /// How many times the clock was read to measure what a frame costs: what a test counts.
    #[cfg(test)]
    pub(crate) fn clock_reads(&self) -> usize {
        self.state.meter.reads
    }

    /// The module the page is: what a host that drives a page by hand waits for
    /// ([`Module::flush`]). Telling it anything past the drive is the host's own business.
    pub fn module(&self) -> &Module {
        &self.state.module
    }

    /// The page's editors, as the host's keys, input method, pasteboard and screen reader reach
    /// them.
    pub fn editors(&mut self) -> PageEditors<'_> {
        PageEditors { page: self }
    }

    /// The document of the page's editor named `id`, wherever the keyboard is.
    pub fn editor(&self, id: Id) -> Option<&Buffer> {
        self.state.editing.editors.buffer(id)
    }

    /// The cell of column `column` at line `line` of the page's editor named `id`, in the host's
    /// points, as of the last frame; none where it is not in view, or the editor has no such column.
    pub fn gutter_cell(&self, id: Id, column: &str, line: usize) -> Option<Rect> {
        let laid = self.state.laid.as_ref()?;
        let cell = self
            .state
            .editing
            .editors
            .cell_rect(laid, id, column, line)?;
        Some(self.state.place.to_host(cell))
    }

    /// The gaps the page's editor named `id` keeps open for the page, each by its name and its box in
    /// the host's points, as of the last frame.
    pub fn zones(&self, id: Id) -> Vec<(Id, Rect)> {
        let Some(laid) = self.state.laid.as_ref() else {
            return Vec::new();
        };
        let s = laid.scale();
        let Some(room) = laid.editors().into_iter().find(|room| room.id == id) else {
            return Vec::new();
        };
        let scroll = laid.scroll_extent(id).map_or(0.0, |extent| extent.offset.y);
        self.state
            .editing
            .editors
            .zones(id)
            .into_iter()
            .map(|(zone, rect)| {
                let at = Rect::new(
                    room.pixels.x / s + rect.x / s,
                    room.pixels.y / s + rect.y / s - scroll,
                    rect.w / s,
                    rect.h / s,
                );
                (zone, self.state.place.to_host(at))
            })
            .collect()
    }

    /// The box of the range the page named `name` in the page's editor named `id`, in the host's
    /// points, as of the last frame; none where there is no such range or it is not on a line that
    /// shows.
    pub fn anchor_rect(&self, id: Id, name: &str) -> Option<Rect> {
        let laid = self.state.laid.as_ref()?;
        Some(self.state.place.to_host(laid.bounds(id.anchor(name))?))
    }

    /// The time the pointer's rest over a word is told at, on the frames' clock, where it rests on
    /// one an editor that hears of it ([`pencere_view::edit::EditorEvents::hover`]) has.
    pub fn rest_due(&self) -> Option<f64> {
        self.state.editing.editors.rest_due()
    }

    /// The editor with the keyboard.
    pub fn focused_editor(&self) -> Option<Id> {
        self.state.editing.editors.focused()
    }

    // --- Within ------------------------------------------------------------------------------------

    /// Does `run` to the page's editors, on the page as it was last laid out, measuring as its
    /// frames do, at the drive's time; and tells the page and the host what came of it — a frame
    /// where anything did, or always where `drawn` (a key, the input method). `None` (and nothing
    /// done) before the page is laid out.
    fn edit<T>(
        &mut self,
        drawn: bool,
        run: impl FnOnce(&mut Editors, &Laid, &mut dyn Measure, f64) -> T,
    ) -> Option<T> {
        let state = &mut self.state;
        let laid = state.laid.clone()?;
        let now = state.clock.now();
        let mut measured = Measured {
            text: &mut *self.measure,
            images: self.images.as_ref(),
        };
        let out = run(&mut state.editing.editors, &laid, &mut measured, now);
        let told = state.editing.told();
        state.tell(told, false, drawn);
        Some(out)
    }

    /// A pointer input (the page's points) over the page's editors: a left press in one is the
    /// editor's (it puts the caret, and the editor has the keyboard), a move with it held drags,
    /// the release ends it; a left press outside every editor's room takes the keyboard from the
    /// one that had it, back to the page, as a press outside a field does. The place under the
    /// pointer, where it is over an editor, and whether the page is to be told the keyboard left.
    /// A Mac's ⌃ with the main button is the right button: an editor whose `gestures` say a right press
    /// opens a menu (and say nothing of ⌃ with the main button) is pressed, and the page told, with the
    /// right button and without the ⌃; the release that follows is the right button's too.
    fn menu_press_of(&mut self, input: Input) -> Input {
        let mac = self.state.clock.program.keyboard() == KeyConvention::Mac;
        match input {
            Input::Press {
                at,
                button: Button::Left,
                mods,
                count: 1,
            } if mac
                && self.state.laid.as_ref().is_some_and(|laid| {
                    let mut measured = Measured {
                        text: &mut *self.measure,
                        images: self.images.as_ref(),
                    };
                    self.state
                        .editing
                        .editors
                        .control_click_opens_menu(laid, at, mods)
                        || (mods.control && self.state.selecting.holds(laid, at, &mut measured))
                }) =>
            {
                self.state.control_menu = true;
                Input::Press {
                    at,
                    button: Button::Right,
                    mods: Mods {
                        control: false,
                        ..mods
                    },
                    count: 1,
                }
            }
            Input::Release {
                at,
                button: Button::Left,
                mods,
            } if std::mem::take(&mut self.state.control_menu) => Input::Release {
                at,
                button: Button::Right,
                mods: Mods {
                    control: false,
                    ..mods
                },
            },
            other => other,
        }
    }

    fn pointer_in_editors(&mut self, input: &Input) -> (Option<Place>, bool) {
        let mods = self.state.mods;
        if matches!(input, Input::Leave) {
            let mods = Mods::default();
            self.edit(false, |editors, laid, measure, now| {
                editors.hover(laid, None);
                editors.rest(laid, None, mods, now, measure);
            });
            self.track_mods(mods);
            return (None, false);
        }
        if !matches!(
            input,
            Input::Press { .. } | Input::Move { .. } | Input::Release { .. }
        ) {
            return (None, false);
        }
        let done = self.edit(false, |editors, laid, measure, now| {
            let mut left = false;
            // Whether the place the pointer is at is in a selection before what it does is done.
            let before = match *input {
                Input::Press { at, .. } => Some(editors.selection_holds(laid, at, measure)),
                _ => None,
            };
            let at = match *input {
                Input::Press {
                    at,
                    button: Button::Left,
                    mods,
                    count,
                } => {
                    let took = editors.press(laid, at, mods, count, measure);
                    if !took && editors.focused().is_some() && !in_a_room(laid, at) {
                        editors.set_focus(None);
                        left = true;
                    }
                    at
                }
                Input::Press {
                    at,
                    button,
                    mods,
                    count,
                } => {
                    editors.press_other(laid, at, (button, mods, count), measure);
                    at
                }
                Input::Move { at, .. } => {
                    editors.drag_to(laid, at, measure);
                    editors.hover(laid, Some(at));
                    editors.rest(laid, Some(at), mods, now, measure);
                    at
                }
                Input::Release { at, button, .. } => {
                    if button == Button::Left {
                        editors.release();
                    }
                    at
                }
                Input::Scroll { .. }
                | Input::Magnify { .. }
                | Input::SmartMagnify { .. }
                | Input::Rotate { .. }
                | Input::Swipe { .. }
                | Input::Pressure { .. }
                | Input::Extra { .. }
                | Input::Leave
                | Input::Key { .. }
                | Input::KeyUp { .. }
                | Input::Mods(_) => return (None, false),
            };
            let place = editors
                .place_at(laid, at, measure)
                .map(|(editor, place)| Place {
                    editor,
                    // The page is told the place in bytes; the editor holds it in characters.
                    at: editors
                        .buffer(editor)
                        .map_or(place, |buffer| buffer.byte_of(place)),
                    inside: before.unwrap_or_else(|| editors.in_selection(editor, place)),
                    version: editors.buffer(editor).map_or(0, Buffer::version),
                });
            (place, left)
        });
        if matches!(input, Input::Press { .. }) {
            self.state.editing.person_moved_keyboard();
        }
        done.unwrap_or((None, false))
    }
}

impl State {
    /// Tells the module what the person did, or what came of it: the one way an event goes to it.
    fn event(&mut self, event: Event) {
        // A dropped address the module would not tell the page of is not in the log either.
        let reaches = !matches!(&event, Event::LinkDropped { url, .. }
            if !pencere_wire::link::is_openable(url));
        if reaches && let Some(told) = &mut self.told {
            told.push(event.clone());
        }
        self.module.event(event);
    }

    /// The command that `key` held with `mods` is bound to ([`Module::event_by_key`]): told to the
    /// page as any event, with the key saying whose word the pasteboard has in the answer.
    fn event_by_key(&mut self, event: Event, key: Key, mods: Mods) {
        if let Some(told) = &mut self.told {
            told.push(event.clone());
        }
        self.module.event_by_key(event, key, mods);
    }

    /// What the editors said, told the module in the order they said it. What is the editors' own
    /// news of one act (the text changed, the carets moved, what is in view, what a search found)
    /// goes as one command, so that the page is made once for it, not once for each: a letter
    /// typed is a change and a move of the carets. Any other (the keyboard's, an editor made,
    /// the pointer over a gutter or a word) is told alone, as ever: it is the page's to answer from
    /// the page that was made before it, and it ends the run before it.
    fn tell_editors(&mut self, events: Vec<Event>) {
        let mut run = Vec::new();
        for event in events {
            if matches!(
                event,
                Event::Edit { .. }
                    | Event::Selection { .. }
                    | Event::Viewport { .. }
                    | Event::EditorRefused { .. }
                    | Event::Found { .. }
            ) {
                run.push(event);
            } else {
                self.party(std::mem::take(&mut run));
                self.event(event);
            }
        }
        self.party(run);
    }

    /// The events of one act of the editors, told the module as one ([`Module::party`]).
    fn party(&mut self, events: Vec<Event>) {
        if let Some(told) = &mut self.told {
            told.extend(events.iter().cloned());
        }
        self.module.party(events);
    }

    /// Takes what the module has put out into what the page keeps. `building`: a frame is being
    /// laid out and drawn from what is taken, so it is that frame that shows it — the host is not
    /// told to draw another for it (the wake that came with it finds nothing new to say). The drain,
    /// which is not a frame, is the one that says a page is to be drawn.
    fn sync(&mut self, building: bool, images: Option<&Images>) {
        let update = self.module.poll();
        self.meter.take(update.calls);
        if let Some(frame) = update.frame {
            #[cfg(test)]
            {
                self.counts.0 += 1;
            }
            // A page made again that is the page it was (what a reply that changed nothing the
            // page shows, a timer that fired, asks) is not laid out again: the layout it has is its
            // own. What lays out differently with the same page (an image's size, the host's
            // measure, the room an editor asked for) says so itself.
            if self.root.as_ref() != Some(&frame.root) {
                self.root = Some(frame.root);
                self.root_made += 1;
                self.fresh = true;
            }
            self.animating = frame.animating;
            self.draw_at = frame.wake_at;
            self.redraw |= !building;
        }
        self.asks.extend(update.asks);
        // The time the page asked to be woken at, told at every taking while it stands: one a
        // frame takes is read with that frame's (`Page::wake_at`), one a drain takes is the host's
        // to arm its clock for, with no frame drawn for it.
        if self.wakes.told(update.wake) && !building {
            self.rewake = true;
        }
        if let Some(images) = images {
            let arrived = images.poll();
            // A size the layout was waiting for, pixels the paint was: either way a frame of the
            // page, the one that lays it out again and draws it.
            if (arrived.relayout || arrived.redraw) && !building {
                self.redraw = true;
            }
            self.fresh |= arrived.relayout || arrived.redraw;
            self.diagnostics
                .extend(arrived.diagnostics.iter().map(ToString::to_string));
        }
        let place = self.place;
        for mut answer in update.replies {
            // What it asks of the editors is done at the next frame, once they are made for the
            // page it came with: a frame is worth drawing.
            let keep = self.told.is_some();
            let keyboard_was = self.editing.editors.focused();
            if self
                .editing
                .take_reply(&mut answer.reply, keep, answer.person)
                && !building
            {
                self.redraw = true;
            }
            // The shape of the pointer over an editor's room is the editor's (the I-beam over its text,
            // the arrow in its gutter, the hand over what answers a press there), unless the page asks
            // for one of the shapes that mean something it does itself (a divider's, a drag's).
            if answer.pointer
                && matches!(
                    answer.reply.cursor,
                    Cursor::Arrow | Cursor::Text | Cursor::Pointer
                )
                && let Some(over) = self.cursor_over
            {
                answer.reply.cursor = over;
            }
            if answer.reply.menu.is_some() {
                self.selecting.page_has_menu();
            }
            if answer.reply.clear_selection {
                self.redraw |= self.selecting.clear();
            }
            if let Some(Keyboard::Field(_)) = answer.reply.keyboard {
                self.redraw |= self.selecting.clear();
            }
            if let Some(menu) = &answer.reply.menu {
                // A menu pastes only into the editor the person had the keyboard in when the page
                // asked for it (before its reply moved the keyboard), and only a line that is on:
                // the page cannot send a paste, whose text it would read as an edit, to an editor
                // the person is not in.
                let pastes = menu
                    .entries
                    .iter()
                    .map(|entry| match entry {
                        MenuEntry::Paste {
                            editor,
                            enabled: true,
                            ..
                        } if keyboard_was == Some(*editor) => Some(*editor),
                        _ => None,
                    })
                    .collect();
                self.menu_pastes
                    .retain(|(serial, _)| *serial != menu.serial);
                self.menu_pastes.push((menu.serial, pastes));
                if self.menu_pastes.len() > MENUS_KEPT {
                    self.menu_pastes.remove(0);
                }
            }
            // Files a page copies are the person's act as a drag is: they are counted as one, and what
            // they are is kept for as long as the host takes to ask for them (`delivering`, `lending`).
            if let Some(copy) = answer.reply.copy_files.as_mut() {
                self.drags += 1;
                copy.drag = self.drags;
                self.carried.push((copy.drag, copy.id, copy.files.clone()));
                if self.carried.len() > CARRIED_KEPT {
                    self.carried.remove(0);
                }
            }
            if !answer.person {
                answer.reply.copy_files = None;
            }
            if !answer.acted {
                // An address may be asked about; a file or a folder opens a program, and that is only
                // the person's to ask.
                answer
                    .reply
                    .open
                    .take_if(|open| !matches!(open.target, OpenTarget::Url(_)));
            }
            // What the kit has to say to the page's author about a reply goes with the image's.
            self.diagnostics.append(&mut answer.reply.diagnostics);
            answer.reply = to_host(answer.reply, place);
            self.replies.push(answer);
        }
        // How much the module may say is not decided here: it was told *full* by the program when
        // the program had no room, and what it said is what the program has room for.
        if self.ended.is_none() {
            for text in &update.sent {
                self.owed.said(text);
            }
            self.sent.extend(update.sent);
        }
        if let Some(fault) = update.closed
            && self.ended.is_none()
        {
            self.ended = Some(fault);
            self.owed.clear();
        }
    }

    /// Shows the drive's own menu for a press on what is selected that the page answered with no
    /// menu of its own.
    fn offer_copy(&mut self) {
        let Some(at) = self.selecting.take_menu() else {
            return;
        };
        let menu = Menu {
            at: self.place.point_to_host(at),
            entries: vec![MenuEntry::Item {
                title: "Copy".to_owned(),
                keys: Shortcut::parse("cmd+c"),
                enabled: true,
            }],
            serial: COPY_MENU,
        };
        self.replies.push(Answer {
            reply: Reply {
                menu: Some(menu),
                ..Reply::default()
            },
            pointer: false,
            person: false,
            acted: true,
        });
    }

    /// Tells the module where the boxes went that moved since it was last told: at once, not at the
    /// next frame, so that the page starts on the rows that come into view while the frame that
    /// moves the boxes is drawn.
    fn tell_scrolled(&mut self) {
        let moved = self.scrolls.scrolls.take_moved();
        if !moved.is_empty() {
            self.event(Event::Scrolled(moved));
        }
    }

    /// What came of something done to the editors: told the module (the texts first, so that it
    /// reads the version the events tell of), the scrolls they ask for done by the next frame, the
    /// page laid out again there where they want it. `building`: a frame is being drawn, and a next
    /// one is asked for if there is anything for it; otherwise the host is to draw one
    /// ([`Drained::redraw`]) where anything came of it, or `drawn` says the editors changed.
    fn tell(&mut self, told: Told, building: bool, drawn: bool) {
        let more = !told.scrolls.is_empty() || told.relayout;
        let anything = !told.is_empty();
        if !told.events.is_empty() {
            self.module.texts(told.texts);
            self.tell_editors(told.events);
        }
        self.asks.extend(told.scrolls);
        let copied = !told.copied.is_empty();
        if building {
            // Within a frame: the host puts it on its pasteboard with the frame, as it gives its
            // fields what replies asked of them.
            self.held.extend(told.copied.into_iter().map(Held::Copy));
        } else {
            self.copied.extend(told.copied);
        }
        self.fresh |= told.relayout;
        if building {
            self.again |= more;
        } else if anything || copied || drawn {
            self.redraw = true;
        }
    }

    /// The page for the frame `at`, laid out and painted measuring with `measure`, its editors in
    /// their places: the draw list, and the outline where it changed.
    fn frame(
        &mut self,
        at: FrameAt,
        measure: &mut dyn Measure,
        images: Option<&Images>,
    ) -> Painted {
        #[allow(clippy::cast_possible_truncation)]
        let pixels = at.scale as f32;
        let inset = (self.place.inset * pixels).round();
        let scale = pixels * self.place.zoom;
        #[allow(clippy::cast_precision_loss)]
        let (width, height) = (at.size.0 as f32, at.size.1 as f32);
        let height = (height - inset).max(0.0);
        let size = Size::new(width / scale, height / scale);
        let viewport = Size::new(width, height);
        self.again = false;
        self.owed_frame = false;
        self.meter.frame_begins();
        self.clock.frame(at.now);
        self.sync(true, images);
        // The time the page asked to be woken at has come: it is woken at this frame's time, before
        // its page is asked for, and once a frame however often it asks (`kit/spec/host.md`). Its answer comes as any reply does, and a frame with it where it changed the page:
        // none is asked for the wake itself.
        if self.wakes.frame(at.now) {
            self.module.wake(at.now);
        }
        // A page for this size, the next step of one that is moving and the page whose time has
        // come; a page that is none of these is not asked for.
        // A page that moves is asked for its next step at a later time: a frame built again at the
        // time it was asked for (a host that draws twice in a tick, one driven by hand) would be
        // given the page it has, an event that changed it having made it again already.
        let due = self.draw_at.is_some_and(|draw| at.now >= draw);
        let moving = self.animating && self.asked_at.is_none_or(|asked| at.now > asked);
        let resized = self.asked.is_some_and(|asked| asked != (size, scale));
        if self.asked != Some((size, scale)) || moving || due {
            self.asked = Some((size, scale));
            self.asked_at = Some(at.now);
            self.draw_at = None;
            self.module.render(size, at.now, at.reduce_motion);
        }
        // A resized view waits a little for the page made for its size rather than draw, for a
        // frame, the one laid out for the size it was: that frame is what flickers. A page that
        // comes meanwhile for another size (one asked before) does not end it.
        if resized && self.module.wait_for_frame(size, RESIZE_WAIT) {
            self.sync(true, images);
        }
        // A drag held past an edge scrolls on.
        if let Some(laid) = &self.laid {
            let asks = self.selecting.scroll(laid, at.now);
            self.asks.extend(asks);
        }
        let asks = std::mem::take(&mut self.asks);
        self.scrolls.ask(asks);
        // Only the scrolling changed: the boxes move on the page as it was laid out. Where what moves
        // only paints (a colour, an opacity, a slide, a turn), the page is not laid out again either:
        // it is drawn from the layout it has.
        let steady = !self.fresh
            && self.laid_for == Some((size, scale, at.reduce_motion))
            && !self.scrolls.scrolls.zooming();
        let still = steady && !self.motions.moving();
        let cached = self.laid.clone().filter(|_| still);
        let root = self.root.clone();
        let root_made = self.root_made;
        let starting = root.is_none();
        let mut laid = match cached {
            Some(laid) if !starting => {
                let mut laid = (*laid).clone();
                self.scrolls
                    .scrolls
                    .place(&mut laid, at.now, at.reduce_motion);
                laid
            }
            _ => match self.repaint(steady && !starting && !self.motions.lays(), at) {
                Some(laid) => laid,
                None => self.lay(root.clone(), viewport, scale, at, measure),
            },
        };
        let mut caret = CaretPhase::Dark;
        let mut told = Told::default();
        if !starting {
            // The editors made for the rooms there, and what the page asked of them done; where a
            // caret an overlay stands by moved (an edit, the scrolling), the same tree is laid out
            // again, the page asked nothing.
            for pass in 0..=RELAYOUTS {
                self.editing.settle(&laid, measure, at.now);
                // What is under the pointer may not be what was (the text scrolled, grew or
                // folded): its shape is found again.
                let over = self
                    .editing
                    .editors
                    .cursor_here(&laid)
                    .or_else(|| self.selecting.cursor_here(&laid));
                if over != self.cursor_over {
                    self.cursor_over = over;
                    // The shape changed with no move of the pointer: the host is told.
                    self.cursor_told = over;
                }
                if !self.editing.editors.wants_layout() && !laid.wants_layout() {
                    break;
                }
                if pass == RELAYOUTS {
                    // What is left is the next frame's, which lays the page out again.
                    self.again = true;
                    break;
                }
                laid = self.lay(root.clone(), viewport, scale, at, measure);
            }
            told = self.editing.told();
            // A caret that glides is lit.
            if self.editing.glide.moving() {
                self.editing.blink.moved();
            }
            let (phase, next) = self.editing.blink.at(
                at.now,
                at.reduce_motion,
                self.editing.editors.focused_caret(),
            );
            caret = phase;
            self.blink_at = next;
            // What is selected, held against this page and drawn behind its words.
            let taken = self.editing.editors.focused().is_some();
            self.selecting.settle(&laid, root_made, taken, measure);
            self.selecting.highlight(&mut laid, self.active);
        }
        let laid = Arc::new(laid);
        let began = self.meter.began();
        let draws = laid.paint(measure);
        let editing = &mut self.editing;
        let (now, still) = (at.now, at.reduce_motion);
        let mut list = editing.editors.paint(draws, measure, caret, &mut |spots| {
            editing.glide.shifts(spots, now, still)
        });
        editing.glide.drawn();
        // A host that shows no browser has a placeholder where the room of one is.
        browsers::settle(
            &mut list.items,
            self.browsers.shown,
            ZOOM_TEXT * scale,
            measure,
        );
        self.meter.painted(began);
        // The module may ask of this layout from now on, and brings what depends on it back within
        // it; a page that was already within it answers nothing. The line that stands in for a page
        // is not the module's.
        if !starting {
            self.module.lay_out(Arc::clone(&laid));
            self.laid = Some(Arc::clone(&laid));
            self.laid_for = Some((size, scale, at.reduce_motion));
            self.laid_from = root_made;
            self.fresh = false;
            // Where the boxes went (a spring, a glide, an ask, a list that got shorter): the page
            // builds what came into view.
            self.tell_scrolled();
            // And what the editors have for it, read against this layout.
            self.tell(told, true, false);
        }
        if !starting {
            // A browser seen for the first time is told what the drive can say of it (a host that
            // shows none: that it is unsupported), and the next frame has what the page makes of it.
            let told = self.browsers.meet(&laid.browsers());
            self.again |= !told.is_empty();
            for event in told {
                self.event(event);
            }
        }
        // What is read of the page is read where the page put it, not where a loop has it for now.
        let resting = laid.without_loops();
        let mut outline = Outline::of(resting.as_ref().unwrap_or(&laid), self.place);
        outline.add_markers(self.editing.editors.labels(&laid), self.place);
        let changed = (outline != self.outline).then(|| outline.clone());
        self.outline = outline;
        // The host has the fields this frame names once it has the outline: what replies asked of
        // them goes with the frame, a name it does not have either passed over there. A line that
        // stands in for a page names none, so what waits goes on waiting.
        let held = if starting {
            Vec::new()
        } else {
            std::mem::take(&mut self.held)
        };
        self.meter
            .frame_ends(self.module.renders(), || laid.elements());
        Painted {
            list,
            outline: changed,
            held,
        }
    }

    /// The page as it was laid out, drawn again at the frame `at` where what moves only paints
    /// (`able`), and the boxes placed where the host has them scrolled.
    fn repaint(&mut self, able: bool, at: FrameAt) -> Option<Laid> {
        if !able {
            return None;
        }
        let began = self.meter.began();
        let mut laid = self.motions.repaint(at.now, at.reduce_motion)?;
        self.scrolls
            .scrolls
            .place(&mut laid, at.now, at.reduce_motion);
        // Drawn again from the layout it has: that is painting's time, and no layout.
        self.meter.painted(began);
        Some(laid)
    }

    /// `root` (the line that stands in for a page, where there is none yet) laid out where the host
    /// has its boxes scrolled, measuring with the page's editors, and the boxes placed.
    fn lay(
        &mut self,
        root: Option<Element>,
        viewport: Size,
        scale: f32,
        at: FrameAt,
        measure: &mut dyn Measure,
    ) -> Laid {
        #[cfg(test)]
        {
            self.counts.1 += 1;
        }
        let starting = root.is_none();
        let began = self.meter.began();
        let mut root = root.unwrap_or_else(starting_line);
        self.scrolls.scrolls.advance_zoom(at.now);
        self.scrolls.scrolls.apply(&mut root);
        let mut measured = self.editing.editors.measure(measure);
        let mut laid = self.motions.layout(
            root,
            viewport,
            scale,
            &mut measured,
            at.now,
            at.reduce_motion,
        );
        if !starting {
            self.scrolls
                .scrolls
                .place(&mut laid, at.now, at.reduce_motion);
        }
        self.meter.laid(began);
        laid
    }
}

/// The editors of a page, as the host's keys, input method, pasteboard and screen reader reach them
/// ([`Page::editors`]). What is done is done to the editor with the keyboard, on the page as it was
/// last laid out, and what comes of it is told the page at once; the host drains the page after it
/// ([`Page::drain`]) and draws the frame that shows it. The ranges an input method speaks of are in
/// units of UTF-16, as macOS counts them; the points are the host's.
pub struct PageEditors<'a> {
    page: &'a mut Page,
}

impl PageEditors<'_> {
    /// The editor with the keyboard.
    pub fn focused(&self) -> Option<Id> {
        self.page.state.editing.editors.focused()
    }

    /// A key pressed while an editor has the keyboard, and where it went ([`Route`]): the page's
    /// command for it first, then the editor's own, then the text. A command, or a key that is the
    /// page's, is told the page here, and what the editor does is done. The rest is the host's:
    /// `Type`, the key to its system's handling of text (an input method, which says what is
    /// typed: [`PageEditors::type_text`], [`PageEditors::compose`]); `Copy` and `Cut`, the text to
    /// its pasteboard; `Paste`, its pasteboard's text to [`PageEditors::paste`]. `NotEditor`: no
    /// editor has the keyboard, or the page is not laid out yet.
    pub fn key(&mut self, press: Press) -> Route {
        let (key, mods) = (press.key, press.mods);
        // The editors' own keys follow how the host's system makes its shortcuts.
        let keyboard = self.page.state.clock.program.keyboard();
        self.page.state.editing.editors.set_keyboard(keyboard);
        let route = self
            .page
            .edit(true, |editors, laid, measure, now| {
                editors.key(laid, press, measure, now)
            })
            .unwrap_or(Route::NotEditor);
        let state = &mut self.page.state;
        match route {
            Route::Command(id) => state.event_by_key(Event::Command(id), key, mods),
            Route::Page => state.event(Event::Input(Input::key(press))),
            _ => {}
        }
        route
    }

    /// The person put the keyboard in the editor named `id` some way other than a press in it (the
    /// tab key, a screen reader), or took it back to the page (`None`): the caret stays where it was.
    pub fn focus(&mut self, id: Option<Id>) {
        self.page.state.editing.person_moved_keyboard();
        self.page
            .edit(true, |editors, _, _, _| editors.set_focus(id));
    }

    /// The person selected `ranges` (each where it starts and where it ends, in characters of the
    /// document as it is) of the editor named `id`, the first the main one, some way other than the
    /// pointer and the keys — a screen reader, the host's own command — and the editor's is the
    /// keyboard.
    pub fn select(&mut self, id: Id, ranges: Vec<Range>) {
        self.page.state.editing.person_moved_keyboard();
        self.page.edit(true, |editors, laid, measure, now| {
            editors.set_focus(Some(id));
            let Some(buffer) = editors.buffer(id) else {
                return;
            };
            // A page is asked in bytes; the host says characters.
            let ranges = ranges
                .into_iter()
                .map(|range| Range::new(buffer.byte_of(range.anchor), buffer.byte_of(range.head)))
                .collect();
            let ask = EditorAsk::Select {
                version: buffer.version(),
                ranges,
                main: 0,
            };
            editors.ask(laid, id, ask, measure, now);
        });
    }

    /// The person had the editor with the keyboard do `command`, as a key of its own or an entry of
    /// the host's menus does (fold the region the caret is in, undo, move by a word).
    pub fn command(&mut self, command: EditCommand) {
        self.page.edit(true, |editors, laid, measure, now| {
            if let Some(id) = editors.focused() {
                editors.ask(laid, id, EditorAsk::Command(command), measure, now);
            }
        });
    }

    /// Text typed, from the system's handling of text: in place of what an input method composed,
    /// where it did.
    pub fn type_text(&mut self, text: &str) {
        self.page.edit(true, |editors, laid, measure, now| {
            editors.type_text(laid, text, measure, now);
        });
    }

    /// The pasteboard's text, pasted.
    pub fn paste(&mut self, text: &str) {
        self.page.edit(true, |editors, laid, measure, now| {
            editors.paste(laid, text, measure, now);
        });
    }

    /// An input method composes `text`: the part of it selected (where it starts, how long), and
    /// the range of the document it replaces (`None`: what it composed before, else the selection).
    pub fn compose(
        &mut self,
        text: &str,
        selected: (usize, usize),
        replace: Option<(usize, usize)>,
    ) {
        self.page.edit(true, |editors, laid, measure, now| {
            editors.set_marked_utf16(laid, text, selected, replace, measure, now);
        });
    }

    /// The input method is done: what it composed stays, as typed.
    pub fn unmark(&mut self) {
        self.page.edit(true, |editors, laid, measure, _| {
            editors.unmark(laid, measure);
        });
    }

    /// The main selection of the editor with the keyboard: where it starts and how long it is.
    pub fn selected(&self) -> Option<(usize, usize)> {
        self.page.state.editing.editors.selected_utf16()
    }

    /// Where the caret of its main selection is, likewise: the end of it that moves, not the one
    /// that stays. A host that draws the caret itself ([`Page::set_host_caret`]) asks for its box
    /// with [`PageEditors::rect`].
    pub fn caret(&self) -> Option<usize> {
        self.page.state.editing.editors.caret_utf16()
    }

    /// What the input method composes there, likewise.
    pub fn marked(&self) -> Option<(usize, usize)> {
        self.page.state.editing.editors.marked_utf16()
    }

    /// The text of a range of it (cut to the document).
    pub fn text(&self, start: usize, len: usize) -> Option<String> {
        self.page.state.editing.editors.text_utf16(start, len)
    }

    /// How long its text is.
    pub fn length(&self) -> Option<usize> {
        let editors = &self.page.state.editing.editors;
        let buffer = editors.buffer(editors.focused()?)?;
        buffer.utf16_of(buffer.len_chars())
    }

    /// The box, in the host's points, of the place `units` into its text: where an input method
    /// opens its window.
    pub fn rect(&mut self, units: usize) -> Option<Rect> {
        let rect = self
            .page
            .edit(false, |editors, laid, measure, _| {
                editors.rect_utf16(laid, units, measure)
            })
            .flatten()?;
        Some(self.page.state.place.to_host(rect))
    }

    /// The place of its text under `at` (the host's points), where `at` is over it.
    pub fn index_at(&mut self, at: Point) -> Option<usize> {
        let at = self.page.state.place.to_page(at);
        let (id, place) = self
            .page
            .edit(false, |editors, laid, measure, _| {
                editors.place_at(laid, at, measure)
            })
            .flatten()?;
        let editors = &self.page.state.editing.editors;
        if editors.focused() != Some(id) {
            return None;
        }
        editors.buffer(id)?.utf16_of(place)
    }

    /// What a screen reader is told of the editor named `id`, whether it has the keyboard or not:
    /// its text, and its main selection (where it starts, how long).
    pub fn contents(&self, id: Id) -> Option<(String, (usize, usize))> {
        let buffer = self.page.state.editing.editors.buffer(id)?;
        let main = buffer.main();
        let start = buffer.utf16_of(main.start())?;
        let end = buffer.utf16_of(main.end())?;
        Some((buffer.text(), (start, end.saturating_sub(start))))
    }
}

/// What stands where the page will be until the module has handed out its first.
fn starting_line() -> Element {
    div()
        .size_full()
        .items_center()
        .justify_center()
        .child(text("Starting the page\u{2026}").color(Role::Dim))
}

/// An input in the host's points as the page's: the strip's room is not the page's, and a page
/// drawn larger has fewer points.
fn into_page(input: Input, place: Placement) -> Input {
    let at = |at: Point| place.to_page(at);
    match input {
        Input::Move { at: here, mods } => Input::Move { at: at(here), mods },
        Input::Press {
            at: here,
            button,
            mods,
            count,
        } => Input::Press {
            at: at(here),
            button,
            mods,
            count,
        },
        Input::Release {
            at: here,
            button,
            mods,
        } => Input::Release {
            at: at(here),
            button,
            mods,
        },
        Input::Extra {
            at: here,
            button,
            down,
            mods,
        } => Input::Extra {
            at: at(here),
            button,
            down,
            mods,
        },
        Input::Scroll {
            at: here,
            dx,
            dy,
            phase,
            precise,
            mods,
        } => Input::Scroll {
            at: at(here),
            dx: dx / place.zoom,
            dy: dy / place.zoom,
            phase,
            precise,
            mods,
        },
        Input::Magnify {
            at: here,
            by,
            phase,
            mods,
        } => Input::Magnify {
            at: at(here),
            by,
            phase,
            mods,
        },
        Input::SmartMagnify { at: here } => Input::SmartMagnify { at: at(here) },
        Input::Rotate {
            at: here,
            degrees,
            phase,
            mods,
        } => Input::Rotate {
            at: at(here),
            degrees,
            phase,
            mods,
        },
        Input::Pressure {
            at: here,
            stage,
            pressure,
        } => Input::Pressure {
            at: at(here),
            stage,
            pressure,
        },
        other @ (Input::Leave
        | Input::Swipe { .. }
        | Input::Key { .. }
        | Input::KeyUp { .. }
        | Input::Mods(_)) => other,
    }
}

/// A reply of the page with its points in the host's.
/// Takes out of `replies` what they ask of a field of the host's that `fields` (the outline the host
/// has) does not name yet — the texts and the keyboard — and puts it, in order, in `held`. Once
/// anything is held, what comes after it is held too, so that what a reply asked is done in the
/// order it asked it.
pub(crate) fn hold(
    replies: &mut [Answer],
    fields: &[Field],
    browsers: &[Browser],
    shown: bool,
    held: &mut Vec<Held>,
) {
    // A field, an editor or a browser of the page: the names the keyboard goes to. A host that
    // shows no browser has none to give it to.
    let is_browser = |id: Id| browsers.iter().any(|browser| browser.id == id);
    let has = |id: Id| fields.iter().any(|field| field.id == id) || (shown && is_browser(id));
    for Answer { reply, .. } in replies {
        for (browser, ask) in std::mem::take(&mut reply.browser) {
            if held.is_empty() && browsers.iter().any(|room| room.id == browser) {
                reply.browser.push((browser, ask));
            } else {
                held.push(Held::Browser(browser, ask));
            }
        }
        for (field, fill) in std::mem::take(&mut reply.fill) {
            if held.is_empty() && has(field) {
                reply.fill.push((field, fill));
            } else {
                held.push(Held::Fill(field, fill));
            }
        }
        if let Some(Keyboard::Field(field)) = reply.keyboard
            && !shown
            && is_browser(field)
        {
            reply.keyboard = None;
        }
        if let Some(to) = reply.keyboard {
            let waits = match to {
                Keyboard::Field(field) => !has(field),
                Keyboard::Page => false,
            };
            if waits || !held.is_empty() {
                reply.keyboard = None;
                held.push(Held::Keyboard(to));
            }
        }
    }
}

fn to_host(mut reply: Reply, place: Placement) -> Reply {
    if let Some(menu) = &mut reply.menu {
        let at = place.to_host(Rect::new(menu.at.x, menu.at.y, 0.0, 0.0));
        menu.at = Point::new(at.x, at.y);
    }
    reply
}
