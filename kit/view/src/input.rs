//! What the host tells a page, and what a page tells the host back.
//!
//! The engine reads no device: the host turns what the person did (a pointer move, a press, a
//! wheel, a key) into an [`Input`], in the page's points, and a page answers with a [`Reply`] —
//! whether anything it shows changed (so a frame is worth drawing), and the few things only the
//! host can do: pop up a menu, move the keyboard into a text field, copy, close the page.

use crate::edit::{Edited, EditorAsk, Found, Refusal, Selection};
use crate::haptic::Haptic;
use crate::selection::Copied;
use crate::sound::Ask as SoundAsk;
use crate::{
    BrowserAsk, BrowserRefusal, BrowserState, CarryFile, Fill, Id, Phase, Point, Shortcut,
};

/// A key the page reads. Letters, symbols and the space bar come as [`Key::Character`] — the
/// character the key makes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Key {
    Up,
    Down,
    Left,
    Right,
    PageUp,
    PageDown,
    Home,
    End,
    Enter,
    Escape,
    Tab,
    /// Deletes the character before the caret (⌫).
    Backspace,
    /// Deletes the character after it (⌦, fn-⌫ on a Mac's keyboard).
    Delete,
    /// A function key, F1 to F20.
    Function(u8),
    Character(char),
    /// A key that types no character with the modifiers held (⌥E on a US keyboard, ⇧3 on a Turkish
    /// one): the character it types alone, which the system makes an accent of with the next key. No
    /// shortcut reads it ([`crate::Shortcut::matches`]), and an editor or a field is told it as the
    /// system's text.
    Dead(char),
}

/// The modifiers held with a key or a pointer event.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Mods {
    pub shift: bool,
    pub control: bool,
    /// The alt key: ⌥, the option key on a Mac.
    pub alt: bool,
    pub command: bool,
}

impl Mods {
    /// Whether control, alt or command is held. This is not whether a press is a command: that is ⌘ or
    /// ⌃ (a press with neither is text, and what ⌥ typed is its character, [`Press`]); ⌥ alone is held
    /// here but makes no shortcut of the key.
    pub fn any_command(self) -> bool {
        self.control || self.alt || self.command
    }
}

/// A key pressed, as the host tells it: **two characters** for a key that makes one, because which
/// of them a shortcut means depends on what the shortcut says ([`crate::Shortcut::matches`]).
///
/// - `key` is what the key **typed**. A press with ⌘ or ⌃ held is a command: its character is the
///   key's with shift as it is held and no other modifier applied (`?` for the key that types `?`
///   with shift, on every keyboard, and `/` for the one that types it alone). A press with neither
///   held is text: its character is the key's with every modifier held applied (`[` for ⌥8 on a
///   Turkish keyboard, `÷` for ⌥/ on a US one), as a field or an editor takes it. A key that is no
///   character is itself.
/// - `base` is what the same key types with **no modifier** held, shift included: the `/` of the key
///   that types `?` with shift on a US keyboard, the `7` of the Turkish one. `None` where the host
///   cannot tell (a terminal does not say which key a character came from): it is the typed one.
///
/// A key that types no character with the modifiers held (⌥E on a US keyboard, ⇧3 on a Turkish one)
/// is a **dead press**: its `key` is [`Key::Dead`] with the character the key types alone. No
/// shortcut reads it, and an editor or a field is told it as the system's text, to make an accent of.
///
/// A host that reads a keyboard gives both; a character a page types is a press with the one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Press {
    pub key: Key,
    pub base: Option<char>,
    pub mods: Mods,
}

impl Press {
    /// A key pressed with `mods`, the host telling no second character.
    pub const fn new(key: Key, mods: Mods) -> Self {
        Self {
            key,
            base: None,
            mods,
        }
    }

    /// The same press with the character its key types alone.
    #[must_use]
    pub const fn with_base(mut self, base: char) -> Self {
        self.base = Some(base);
        self
    }

    /// The character the key types alone: the one the host said, else the typed one. `None` for a
    /// key that is no character.
    pub fn base_char(self) -> Option<char> {
        match self.key {
            Key::Character(typed) | Key::Dead(typed) => Some(self.base.unwrap_or(typed)),
            _ => None,
        }
    }
}

impl Input {
    /// A key pressed.
    pub const fn key(press: Press) -> Self {
        Self::Key {
            key: press.key,
            base: press.base,
            mods: press.mods,
        }
    }

    /// A key let go.
    pub const fn key_up(press: Press) -> Self {
        Self::KeyUp {
            key: press.key,
            base: press.base,
            mods: press.mods,
        }
    }
}

/// A pointer button.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Button {
    Left,
    Right,
    /// The wheel pressed down, or the third button.
    Middle,
}

/// A box the host scrolled or zoomed ([`Event::Scrolled`]).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Scrolled {
    pub id: Id,
    /// How far it is scrolled, across and down, points.
    pub offset: Point,
    /// How many times the size the page gave it the content is at (1 where it does not zoom).
    pub zoom: f32,
}

impl Scrolled {
    /// A box scrolled to `offset` that is not zoomed.
    pub fn at(id: Id, offset: Point) -> Self {
        Self {
            id,
            offset,
            zoom: 1.0,
        }
    }
}

/// What part of a pinch or a rotation an event of it is, as the system says.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GesturePhase {
    /// The fingers came to it.
    Begin,
    /// The fingers move.
    Move,
    /// The fingers left, or the system gave it up.
    End,
}

/// One thing the person did, in the page's points (the page's top-left corner is the origin).
///
/// A pointer event carries the modifiers held with it, and the host says them again with
/// [`Input::Mods`] when they change with no other event.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Input {
    /// The pointer moved over the page.
    Move { at: Point, mods: Mods },
    /// The pointer left the page.
    Leave,
    Press {
        at: Point,
        button: Button,
        mods: Mods,
        /// Which press of a quick run of them this is, from 1: `2` is the second of a double
        /// click, as the system counts them.
        count: u32,
    },
    Release {
        at: Point,
        button: Button,
        mods: Mods,
    },
    /// A button of the pointer beyond the third (the ones a mouse has at its side) went down or
    /// came up. `button` counts from 1 as the system does, left, right and middle being 1 to 3: 4
    /// is the first of the others, a mouse's "back", and 5 its "forward". The page is told of it by
    /// its own event, never as a press, so that a page that takes every button but the left for
    /// the one that opens a menu does not open one for these.
    Extra {
        at: Point,
        button: u8,
        down: bool,
        mods: Mods,
    },
    /// The wheel or the trackpad, where no box the host scrolls took it ([`crate::Scrolls`]):
    /// `dx` points the content would move *left* by and `dy` points it would move *up* by
    /// (positive scrolls across and down the page). A page that does something of its own with
    /// the wheel (a zoom, a value that steps) reads it here. `phase` is the part of a gesture it
    /// is, as the system says (a wheel that turns in steps has none: [`Phase::Wheel`]) and
    /// `precise` whether it is a trackpad's, whose points are the fingers' and not a wheel's steps.
    Scroll {
        at: Point,
        dx: f32,
        dy: f32,
        phase: Phase,
        precise: bool,
        mods: Mods,
    },
    /// The fingers of a pinch: the content is to be `1 + by` times as large as it was at the
    /// last event of this gesture (`by` is negative when they come together). `at` is where they
    /// are, the point to keep in place.
    Magnify {
        at: Point,
        by: f32,
        phase: GesturePhase,
        mods: Mods,
    },
    /// A double tap with two fingers, what a trackpad says is a request for the content to be
    /// shown larger or at its size.
    SmartMagnify { at: Point },
    /// The fingers of a rotation, by `degrees` since the last event of this gesture, positive
    /// counter-clockwise as a person sees the page.
    Rotate {
        at: Point,
        degrees: f32,
        phase: GesturePhase,
        mods: Mods,
    },
    /// A swipe of three fingers, one step: `dx` is 1 for one to the right and −1 for one to the
    /// left, `dy` 1 down and −1 up (the other is 0). A system that gives the gesture another meaning
    /// of its own (back and forward in a browser) is the host's to decide.
    Swipe { dx: i32, dy: i32 },
    /// The force of a press on a trackpad that feels it: `stage` is 0 (no click), 1 (a click) or
    /// 2 (a deep click) and `pressure` how hard it is, from 0 to 1.
    Pressure { at: Point, stage: u8, pressure: f32 },
    /// A key went down: the character it typed and the one it types alone ([`Press`]).
    Key {
        key: Key,
        base: Option<char>,
        mods: Mods,
    },
    /// A key the page was told of went up.
    KeyUp {
        key: Key,
        base: Option<char>,
        mods: Mods,
    },
    /// The modifiers held changed, with no other key: what a page that shows something else while
    /// a modifier is held (alt for the other action of a button) follows.
    Mods(Mods),
}

/// Whether a key is the system's own copy or cut: ⌘C or ⌘X, and no more than the command key held.
/// The pasteboard is the person's, and only these keys are the person's word for writing it: a
/// page may bind any other key to a copy, and a program can have its page do so, which is not the
/// person asking. A host that keeps a program from the pasteboard (the terminal's
/// `osc52 = "off"`) writes what a key copies only when this is `true` for it.
pub fn copy_key(key: Key, mods: Mods) -> bool {
    matches!(key, Key::Character('c' | 'C' | 'x' | 'X'))
        && mods.command
        && !mods.shift
        && !mods.control
        && !mods.alt
}

/// A place in the document of an editor ([`crate::Element::editor`]): the editor's name and the
/// place, in bytes ([`crate::edit`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Place {
    pub editor: Id,
    pub at: usize,
    /// The place was in a selection, or at a caret, when the pointer did this (before a press that
    /// puts the caret moved it): a press that opens a menu ([`crate::edit::Pressing::Context`])
    /// keeps the selections where it is so, and puts one caret there where it is not.
    pub inside: bool,
    /// The editor's document version after it took what the pointer did.
    pub version: u64,
}

/// Everything a page is told: what the person did to the page, the text a text field of the
/// host's now holds, the entry picked of a menu the page asked for. A page that lives apart from
/// the host is told by this one type.
#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    Input(Input),
    /// The host's field named `field` holds this now: the person typed, pasted or deleted (not
    /// said for a text the page put in itself, [`Reply::fill`]).
    Text {
        field: Id,
        text: String,
    },
    /// The keyboard went to the field (or the editor, or the browser) the person clicked into, or
    /// back to the page (`None`) when it let it go of itself; not said when it went where the page
    /// sent it.
    Focus(Option<Id>),
    /// Where the host's browser named `browser` is and what it is doing, all of it, told each time
    /// any of it changes ([`BrowserState`]).
    Browser {
        browser: Id,
        state: Box<BrowserState>,
    },
    /// What the page asked of the browser named `browser` was not done, and nothing of it was
    /// ([`BrowserRefusal`]).
    BrowserRefused {
        browser: Id,
        reason: BrowserRefusal,
    },
    /// A link of the browser named `browser` opens a new window, and the page said it opens none
    /// itself ([`crate::BrowserWindows::Page`]): the address, for the page to do with as it likes.
    BrowserWindow {
        browser: Id,
        url: String,
        /// The person asked for it behind the page they are on (a click with the command key, a
        /// click of the middle button): the page opens it so, where it has a place to keep it.
        background: bool,
    },
    /// The person picked the entry with this `index` (from 0, separators counted) of the menu the
    /// host showed, the one that had this `serial` ([`Menu::serial`]): the host gives the number
    /// back with the pick, so that the page is told the entry of the menu the person saw even when
    /// it has asked for another since, one the host did not show because this one was up.
    MenuPick {
        serial: u64,
        index: usize,
    },
    /// The person copies what they have selected, where words of it are of rows of a long list
    /// that are not on the page: the page is asked for those words and puts the text on the
    /// pasteboard. The page's author is not told of it.
    CopySelection(Vec<Copied>),
    /// The person asked for the command named this, from the host's list of the page's commands
    /// or by its keys ([`crate::Command`]): the key is not told as well.
    Command(Id),
    /// The command `id` of the element `target` (one of the actions it lists: a command the page
    /// defined on it) was asked for, by the person, a screen reader or an agent: the page does it
    /// on that element.
    CommandOn {
        id: Id,
        target: Id,
    },
    /// `target` is to be shown: a screen reader moved to it, or an agent asked to see it. The
    /// element of that id; or, where `index` is there, the row of that number (from 1) of the list, the
    /// table or the tree of that id. The page scrolls it into view, loads it where it builds only
    /// what is in view, and moves its cursor to it.
    Reveal {
        target: Id,
        index: Option<u32>,
    },
    /// The person gave the page files at `at` (the point dropped on, the caret's for a paste, the
    /// page's corner for the Open panel): how, the files, and the paths of those that have one, as
    /// the system that the host runs on writes them.
    Files {
        at: Point,
        source: FileSource,
        entries: Vec<FileEntry>,
        paths: Vec<String>,
        /// Of [`FileSource::Pane`] and [`FileSource::Paste`]: the person moves them, not copies.
        moving: bool,
    },
    /// The system drag of what the page let be carried out of the view ([`crate::Element::carry`])
    /// of the element named `id` is over: it went where the person let it go (`done`) or came to
    /// nothing (they gave it up, or let it go where nothing takes it). The page does not hear the
    /// pointer's moves nor its release while the system carries it, so a page that kept what it
    /// pressed (a drag of its own, an element held down) ends it here.
    Carried {
        id: Id,
        done: bool,
    },
    /// `count` files dragged from outside the page are over it, at `at`.
    FilesOver {
        at: Point,
        count: usize,
    },
    /// The files dragged over the page went from it without being dropped.
    FilesLeft,
    /// A drag that began on the page became a selection of its words: the pointer is the
    /// selection's from here on, and the release of that press will not come.
    PressTaken,
    /// The person dropped an address on the page at `at`, from another application or from the
    /// terminal: the address as text, which the host has found to be one a page may open (an `http`
    /// or `https` link, as a reply's `link` is).
    LinkDropped {
        at: Point,
        url: String,
    },
    /// The person chose a place in the Save panel the page asked for ([`Panel::Save`]), or turned
    /// it away (`None`).
    Saving(Option<Saving>),
    /// The application a drag out of the view ([`crate::Element::carry`]) was let go on asks for
    /// the `index`th (from 0) of the files the element named `carry` said it carries
    /// ([`crate::Carry::files`]): the place the host made to write it to (`Some`), which the page
    /// passes on to its program as it does for the Save panel's; or none, where that file will not
    /// be written (it was given up, or the host could not make a place). It comes after
    /// [`Event::Carried`], for each file, in any order.
    Delivering {
        carry: Id,
        index: usize,
        /// What the drag carried at `index`, as the page said it when the drag began: the
        /// application asks by number, and the page takes this and not the number for the file or
        /// folder that is delivered. None where the drag carried nothing there (and then `place`
        /// is none too).
        entry: Option<CarryFile>,
        place: Option<Saving>,
        /// Which drag of the element this is (the number [`Event::Lending`] has too): a page that
        /// carries other files in a later drag of the same element is not taken for this one.
        drag: u64,
        /// The asker is a pane of this application, not another one: the page shows no transfer of
        /// its own for it.
        pane: bool,
    },
    /// A pane of the application a drag out of the view ([`crate::Element::carry`], with
    /// [`crate::Carry::lends`]) was let go on asks where the `index`th (from 0) of the files the
    /// element named `carry` said it carries is, on the machine the view's program is on: the page
    /// passes `handle` on to its program, which says the path. `entry` is what the drag carried
    /// there (see [`Event::Delivering`]).
    Lending {
        carry: Id,
        index: usize,
        entry: Option<CarryFile>,
        drag: u64,
        handle: String,
    },
    /// The host scrolled or zoomed these boxes (the wheel, the trackpad, a scroll bar, a pinch, or
    /// what the page asked): each one's name, how far it is scrolled now, across and down, points,
    /// and the scale its content is at. A page that builds only what is in view builds what has
    /// come into it.
    Scrolled(Vec<Scrolled>),
    /// The pointer over an editor: what it did (a move, a press, a release), and the place in the
    /// editor's document under it — what a page that shows what a word is when the pointer rests
    /// on it, or goes to where a name is defined at a ⌘-click, reads. The press is the editor's
    /// as well: it puts the caret.
    Pointer {
        input: Input,
        place: Place,
    },
    /// The document of the editor named `editor` changed ([`Edited`]): the copy of its text the
    /// page reads (`Queries` of the sandbox) is of this version when the page is told.
    Edit {
        editor: Id,
        edited: Edited,
    },
    /// Its carets and selections are elsewhere, or an input method began or stopped composing.
    Selection {
        editor: Id,
        selection: Selection,
    },
    /// Its lines in view are these now, the first and the last.
    Viewport {
        editor: Id,
        first: usize,
        last: usize,
    },
    /// What the page asked of it was not done, for this reason, and nothing of it was.
    EditorRefused {
        editor: Id,
        refusal: Refusal,
    },
    /// What its search finds now ([`Found`]): said after every search the page asks for, and
    /// whenever the count, or the match the main selection is on, changes.
    Found {
        editor: Id,
        found: Found,
    },
    /// The pointer did something in a gutter column that takes events ([`crate::edit::Column::events`]).
    Gutter(crate::edit::GutterEvent),
    /// The pointer rested over a word of an editor that hears of it, or left it
    /// ([`crate::edit::EditorEvents::hover`]).
    Hover(crate::edit::HoverEvent),
    /// The pointer came to a word, or went from it, with the modifiers of a press that is the
    /// page's held, or that press ([`crate::edit::EditorEvents::target`]).
    Target(crate::edit::TargetEvent),
    /// A chord of keys is waited on (the keys so far, as written), or is not waited on any more
    /// (an empty list).
    KeymapPending {
        editor: crate::Id,
        keys: Vec<String>,
    },
    /// The host made the editor named `editor`: the page named it and it was laid out, hidden or
    /// not, and what the page asks of it from now on is done. Its text is posted before it is
    /// told (the version `version`, empty where the editor is new): a page loads a document into
    /// an editor it has just made, or a tab's that is not in front, when it hears this — as a
    /// component library tells a component that it is mounted.
    EditorReady {
        editor: Id,
        version: u64,
    },
    /// The time the page asked to be woken at ([`Reply::wake`]) has come: `now` is the time of the
    /// frame it is woken at, seconds on the clock the page is rendered by. Told only to a page that
    /// asked, and at most once a frame; the page answers as it answers any event.
    Wake {
        now: f64,
    },
    /// What the host says of how its terminal draws its cursor and its selection changed
    /// ([`crate::TerminalLook`]): the person changed a setting. The page asks again; the host tells it
    /// nothing else of it, and tells it only when what it says is not what it said.
    TerminalLook,
}

/// The shape the pointer takes over the page.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Cursor {
    #[default]
    Arrow,
    /// Over something that answers a click.
    Pointer,
    /// Over the room of a text field or an editor the host has put over the page.
    Text,
    /// Over an edge that is dragged left and right (a column's, a divider's).
    ResizeHorizontal,
    /// Over an edge that is dragged up and down.
    ResizeVertical,
    /// Over something that cannot be used now.
    NotAllowed,
    /// Over something that can be picked up and moved.
    Grab,
    /// While it is being moved.
    Grabbing,
    /// Where a point is picked.
    Crosshair,
}

/// Where the keyboard goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Keyboard {
    /// The page's own keys.
    Page,
    /// The text field, the editor or the browser named by this id, which the host put over the
    /// page (the room of an element that said it is one): the page asks for the keyboard to type
    /// into it.
    Field(Id),
}

/// One line of a menu the host pops up for the page.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MenuEntry {
    Item {
        title: String,
        /// The keys that do the same on the page, shown at the end of the line, written as a
        /// command's are (`ctrl+w`, `f2`).
        keys: Option<Shortcut>,
        enabled: bool,
    },
    Separator,
    /// A line the host performs itself when it is picked: the pasteboard's text pasted in the
    /// editor `editor`, as its paste key would. A page cannot read the pasteboard, nor ask the editor
    /// to paste: text comes from it only on the person's key or the person's pick of this entry, and
    /// the page is told the pick as any. `title` is the kit's ("Paste"; what the page wrote is not
    /// carried), so that the person is told what the pick does; the drive pastes only into the editor
    /// the person had the keyboard in when the page asked for the menu. It has no keys: no key the
    /// page chose picks it, and the person's own paste key is the editor's.
    Paste {
        title: String,
        enabled: bool,
        editor: Id,
    },
}

/// A menu to pop up at `at` (the page's points); the host answers with the index of the entry
/// picked ([`MenuEntry`]s in order, separators counted) and the `serial` of the menu it showed.
#[derive(Clone, Debug, PartialEq)]
pub struct Menu {
    pub at: Point,
    pub entries: Vec<MenuEntry>,
    /// The page's number for this menu. The host keeps it with the menu it shows and gives it back
    /// with the pick ([`Event::MenuPick`]); it is the page's to make, and a host reads nothing
    /// else into it. A page that does not tell its menus apart gives them all the same (0), and
    /// a pick is then of whichever of them it is given to.
    pub serial: u64,
}

impl Menu {
    /// Whether a Paste line ([`MenuEntry::Paste`]) of a menu asked for in the reply to `event` is on:
    /// only for a press of the right button, which is what asks for a menu (a Mac's ⌃ with the main
    /// button is told the page as one, `menu_press_of`), in an editor, a gutter or elsewhere. The line
    /// reads the pasteboard when it is picked, and the person's other acts are not for a menu: a key
    /// (Shift F10 is a command a key did), the second click of a double click, a release, a pick in
    /// another menu, a command of the host's list. A page that opens a menu for any of them, or a
    /// program that has the page do so by the keyboard it moved, gets no pick that reads it.
    pub fn pastes_for(event: &Event) -> bool {
        use crate::edit::GutterKind;
        match event {
            Event::Input(Input::Press { button, .. })
            | Event::Pointer {
                input: Input::Press { button, .. },
                ..
            } => *button == Button::Right,
            Event::Gutter(gutter) => gutter.kind == GutterKind::Context,
            _ => false,
        }
    }

    /// The menu as the person is shown it for the reply to `event`: its Paste lines off where
    /// [`Menu::pastes_for`] says no. They stay in their places, for the page counts its lines and is
    /// told a pick by its number, so that the line after one is the line it was.
    pub fn for_event(&mut self, event: &Event) {
        if Self::pastes_for(event) {
            return;
        }
        for entry in &mut self.entries {
            if let MenuEntry::Paste { enabled, .. } = entry {
                *enabled = false;
            }
        }
    }
}

/// How the person gave the page files ([`Event::Files`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FileSource {
    /// Dropped them on it from outside it.
    Drop,
    /// Pasted them.
    Paste,
    /// Chose them in the Open panel the page asked for ([`Panel::Pick`]); none: turned it away.
    Pick,
    /// Dragged them, or pasted them, from another view of the same application (a pane of the
    /// terminal): [`Event::Files::moving`] says whether they are to be moved.
    Pane,
}

/// A file the person gave the page. The page draws it as `file:` and the handle
/// ([`crate::Element::image`]) and passes the handle on to its program, which reads the file by it
/// (specification §8.9); the handle is nothing once the view has ended. The name is the person's
/// and the type the host's guess: words, never a path to join to another.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileEntry {
    /// 32 lowercase hex digits; `None` for a folder where the host does not read folders (a folder
    /// the person gave has one where it does: its program lists it and opens its files by it,
    /// specification §8.14).
    pub handle: Option<String>,
    pub name: String,
    /// Bytes.
    pub size: u64,
    /// A media type (`image/png`), the host's guess.
    pub media_type: String,
    /// Where the file is, only when the host knows the program reads the same files as the person.
    pub path: Option<String>,
    /// It is a folder.
    pub folder: bool,
    /// Of a file another view lent ([`FileSource::Pane`]): the mark its program made of it, which
    /// the page passes on with the path. The words are the program's: the host does not read them.
    pub mark: Option<String>,
    /// The `here` token of the program that lent it, passed on with the path.
    pub token: Option<String>,
}

/// The place the person chose in the Save panel: its handle, which the page passes on to its
/// program, which writes the file by it (specification §8.10), and the name the person gave it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Saving {
    pub handle: String,
    pub name: String,
}

/// A panel of the host's for the person to give the page files or a place to save in
/// ([`Reply::panel`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Panel {
    /// The Open panel: what the person chooses comes as [`Event::Files`] with [`FileSource::Pick`].
    Pick { multiple: bool },
    /// The Save panel, proposing `name`: the place chosen comes as [`Event::Saving`].
    Save {
        name: String,
        media_type: Option<String>,
    },
    /// Paste: the files the person last copied come as [`Event::Files`] (`source` [`FileSource::Paste`]
    /// for the system's, [`FileSource::Pane`] for a pane's), `moving` as asked (a cut's paste).
    Paste { moving: bool },
}

/// The files a page puts on the pasteboard ([`Reply::copy_files`]): what the page calls them (the
/// `carry` of [`Event::Delivering`] and [`Event::Lending`] when they are asked for), the entries by
/// name and never by path, and whether it is a cut.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CopyFiles {
    pub id: Id,
    pub files: Vec<CarryFile>,
    pub cut: bool,
    /// Which drag of the page this copy is counted as, set by the drive and never by the page (0
    /// until then): what [`Event::Delivering`] and [`Event::Lending`] give back when the host asks
    /// for a file of it, as for a drag's files.
    pub drag: u64,
}

impl Panel {
    /// Whether a panel (and a menu: [`Reply::menu`]) asked for in the reply to `event` is shown:
    /// only for something the person did — a press or its release (a button acts on the release),
    /// a key, a pick in a menu, a command. The pointer moving, a wake, a message of the program are
    /// not, so that a page cannot open panel after panel by itself, nor put a menu under a person
    /// who did not ask for one.
    pub fn follows(event: &Event) -> bool {
        use crate::edit::{GutterKind, TargetKind};
        match event {
            Event::Input(Input::Press { .. } | Input::Release { .. } | Input::Key { .. })
            | Event::MenuPick { .. }
            | Event::CopySelection(_)
            | Event::Command(_)
            | Event::CommandOn { .. } => true,
            // The press an editor takes is the person's as much as one the page takes: the pointer
            // over an editor is told with the editor's place, and a press in a gutter or on a word
            // the page holds is a press.
            Event::Pointer { input, .. } => {
                matches!(input, Input::Press { .. } | Input::Release { .. })
            }
            Event::Gutter(gutter) => matches!(gutter.kind, GutterKind::Press | GutterKind::Context),
            Event::Target(target) => target.kind == TargetKind::Press,
            _ => false,
        }
    }
}

/// What a page asks to be opened ([`Open`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum OpenTarget {
    /// An address, by the rule of a web page's `link` (specification §9.7, §9.8): `http` or
    /// `https`, every byte of it printable ASCII without the space, at most 8192 bytes.
    Url(String),
    /// A file of the program's machine, by its absolute path, and the line and the column (from 1,
    /// a column only with a line) to show.
    File {
        /// The path, as the program's machine writes it.
        path: String,
        /// The line to show.
        line: Option<u32>,
        /// The column to show.
        column: Option<u32>,
    },
    /// A folder of the program's machine, by its absolute path.
    Folder(String),
}

/// Something a page asks its host to open ([`Reply::open`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Open {
    /// What to open.
    pub target: OpenTarget,
    /// In the person's own browser and not in what they chose for addresses in the host. Only an
    /// address is asked for so: a file is opened outside by the program, on its own machine.
    pub outside: bool,
}

/// What a page says back after an [`Input`].
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Reply {
    /// Something the page shows changed: a frame is worth drawing. An input that changed
    /// nothing (a pointer moving inside the same row) answers `false`, and a page at rest
    /// costs no frames.
    pub redraw: bool,
    /// The page asks to be closed.
    pub close: bool,
    /// A menu to pop up.
    pub menu: Option<Menu>,
    /// The keyboard goes somewhere else than where it was.
    pub keyboard: Option<Keyboard>,
    /// What fields are to hold from now on, in place of what they hold (a field emptied after what
    /// was typed was taken, one filled with what is to be edited), and what is selected in them
    /// ([`Fill`]): by the field's id. A field the page does not name keeps what the person typed.
    pub fill: Vec<(Id, Fill)>,
    /// Text for the pasteboard.
    pub copy: Option<String>,
    /// Files for the pasteboard, by name ([`CopyFiles`]): taken only for the reply to what the
    /// person did ([`Panel::follows`]).
    pub copy_files: Option<CopyFiles>,
    /// The pointer's shape after this input.
    pub cursor: Cursor,
    /// What the page asks of its editors, in order: a piece of a document to load, changes,
    /// selections, colours and marks ([`EditorAsk`]), each with the editor's name.
    pub editor: Vec<(Id, EditorAsk)>,
    /// What the page asks of its browsers, in order, each with the browser's name
    /// ([`BrowserAsk`]). The drive holds an address in them to the rule of `link`, below.
    pub browser: Vec<(Id, BrowserAsk)>,
    /// Something the page asks the host to open ([`Open`]). In the reply to something the person did
    /// the host opens it as it is; in any other an address is asked about first, and a file or a
    /// folder is passed over. The page is never told what came of it. It is the host's, not a
    /// message to the program.
    pub open: Option<Open>,
    /// The page asks to be woken this many seconds from now (0: at the next frame): once the time
    /// has come it is told [`Event::Wake`], and answers as it answers any event — the work a page
    /// does over time (a long document read a piece at a time, a save after the person stops
    /// typing) goes on with no event of the person's. Of the times a page asks, the earliest
    /// stands, so that what one part of it asks is not put off by another; a wake that came is
    /// gone, and the page asks again for another. A number of seconds: 0 or more, finite.
    pub wake: Option<f64>,
    /// How many points larger than the host's own text (a terminal's) the page is to be drawn, as
    /// the page asks (0: as large as the text; negative: smaller). The host puts it into the size
    /// it draws this view at, within what it can draw, and leaves its own text as it was: it is the
    /// view's size and not the terminal's. The page says it when it wants it (a code editor
    /// larger for a person who reads small print) and is not told what came of it; a host that
    /// has no such size ignores it. Not the person's act: any reply may carry it.
    pub text_size: Option<i32>,
    /// What the page asks of the vibration of its view ([`Haptic`]): a pattern to play on the
    /// trackpad in place of the one playing, or the end of it. Not the person's act: any reply may
    /// carry it, and the page is not told what came of it. Whether it is felt is the host's rule
    /// (`kit/spec/host.md`).
    pub haptic: Option<Haptic>,
    /// What the page asks of the sounds of its view, in order ([`SoundAsk`]): sounds to play over
    /// what is playing and the end of every one. Not the person's act: any reply may carry them,
    /// and the page is not told what came of them. The drive makes ready what a host is given to
    /// play ([`crate::sound::Play::samples`]).
    pub sound: Vec<SoundAsk>,
    /// Sentences for the page's author about what the reply asked and the kit could not do (a name
    /// of a pattern it does not have): the rest of the reply goes through. The drive hands them to
    /// the host as it does an image's.
    pub diagnostics: Vec<String>,
    /// A panel the page asks the host to show ([`Panel`]): only for a reply to something the person
    /// did ([`Panel::follows`]: a press or its release, a key, a pick in a menu, a command); asked
    /// for in another, it is passed over. One is shown at a time.
    pub panel: Option<Panel>,
    /// The page asks that nothing of its words be selected any more.
    pub clear_selection: bool,
}

impl Reply {
    /// Nothing changed.
    pub fn none() -> Self {
        Self::default()
    }

    /// Something changed: draw.
    pub fn redraw() -> Self {
        Self {
            redraw: true,
            ..Self::default()
        }
    }

    /// The same reply with the pointer's shape `cursor`.
    #[must_use]
    pub fn with_cursor(mut self, cursor: Cursor) -> Self {
        self.cursor = cursor;
        self
    }

    /// The same reply, asking to be woken `seconds` from now ([`Reply::wake`]); where it asks
    /// already, the earlier of the two.
    #[must_use]
    pub fn with_wake(mut self, seconds: f64) -> Self {
        self.wake = Some(self.wake.map_or(seconds, |asked| asked.min(seconds)));
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_panel_follows_only_what_the_person_did() {
        let at = Point::new(1.0, 1.0);
        let mods = Mods::default();
        for gesture in [
            Event::Input(Input::Press {
                at,
                button: Button::Left,
                count: 1,
                mods,
            }),
            Event::Input(Input::Key {
                key: Key::Enter,
                base: None,
                mods,
            }),
            Event::Input(Input::Release {
                at,
                button: Button::Left,
                mods: Mods::default(),
            }),
            Event::MenuPick {
                serial: 1,
                index: 0,
            },
            Event::Command(crate::Id::named("upload")),
        ] {
            assert!(Panel::follows(&gesture), "{gesture:?}");
        }
        for not in [
            Event::Input(Input::Move {
                at,
                mods: Mods::default(),
            }),
            Event::Input(Input::Leave),
            // A button beyond the third and what a trackpad's fingers do are not a press: a page
            // that opens a menu for them has none shown.
            Event::Input(Input::Extra {
                at,
                button: 4,
                down: true,
                mods,
            }),
            Event::Input(Input::Extra {
                at,
                button: 4,
                down: false,
                mods,
            }),
            Event::Input(Input::Magnify {
                at,
                by: 0.5,
                phase: GesturePhase::End,
                mods,
            }),
            Event::Input(Input::SmartMagnify { at }),
            Event::Input(Input::Rotate {
                at,
                degrees: 1.0,
                phase: GesturePhase::End,
                mods,
            }),
            Event::Input(Input::Swipe { dx: 1, dy: 0 }),
            Event::Input(Input::Pressure {
                at,
                stage: 2,
                pressure: 1.0,
            }),
            Event::Wake { now: 1.0 },
            Event::FilesOver { at, count: 1 },
            Event::Focus(None),
        ] {
            assert!(!Panel::follows(&not), "{not:?}");
        }
    }

    #[test]
    fn a_press_over_an_editor_is_a_press() {
        let at = Point::new(1.0, 1.0);
        let place = Place {
            editor: crate::Id::named("e"),
            at: 0,
            inside: false,
            version: 0,
        };
        let press = Input::Press {
            at,
            button: Button::Right,
            count: 1,
            mods: Mods::default(),
        };
        let release = Input::Release {
            at,
            button: Button::Right,
            mods: Mods::default(),
        };
        for input in [press, release] {
            assert!(Panel::follows(&Event::Pointer { input, place }));
        }
        for input in [
            Input::Move {
                at,
                mods: Mods::default(),
            },
            Input::Leave,
        ] {
            assert!(!Panel::follows(&Event::Pointer { input, place }));
        }
    }

    #[test]
    fn a_paste_line_is_on_only_for_a_press_of_the_right_button() {
        use crate::edit::{GutterEvent, GutterKind};
        let at = Point::new(1.0, 1.0);
        let place = Place {
            editor: crate::Id::named("e"),
            at: 0,
            inside: false,
            version: 0,
        };
        let press = |button| Input::Press {
            at,
            button,
            count: 1,
            mods: Mods::default(),
        };
        let gutter = |kind, button| {
            Event::Gutter(GutterEvent {
                editor: crate::Id::named("e"),
                column: String::new(),
                line: 0,
                kind,
                button,
                count: 1,
                mods: Mods::default(),
                marker: None,
                rect: crate::Rect::default(),
            })
        };
        for on in [
            Event::Input(press(Button::Right)),
            Event::Pointer {
                input: press(Button::Right),
                place,
            },
            gutter(GutterKind::Context, Button::Right),
        ] {
            assert!(Menu::pastes_for(&on), "{on:?}");
        }
        for off in [
            Event::Input(press(Button::Left)),
            Event::Input(press(Button::Middle)),
            Event::Input(Input::Release {
                at,
                button: Button::Right,
                mods: Mods::default(),
            }),
            // The right button beyond the third is no right button.
            Event::Input(Input::Extra {
                at,
                button: 4,
                down: true,
                mods: Mods::default(),
            }),
            Event::Input(Input::Key {
                key: Key::Enter,
                base: None,
                mods: Mods::default(),
            }),
            Event::Pointer {
                input: press(Button::Left),
                place,
            },
            gutter(GutterKind::Press, Button::Left),
            Event::MenuPick {
                serial: 1,
                index: 0,
            },
            Event::Command(crate::Id::named("menu")),
            Event::Wake { now: 1.0 },
        ] {
            assert!(!Menu::pastes_for(&off), "{off:?}");
        }
        // A menu for a key keeps the line where it was, off; for a right press it is left as it is.
        let menu = Menu {
            at,
            entries: vec![
                MenuEntry::Separator,
                MenuEntry::Paste {
                    title: "Paste".into(),
                    enabled: true,
                    editor: crate::Id::named("e"),
                },
            ],
            serial: 0,
        };
        let mut by_key = menu.clone();
        by_key.for_event(&Event::Command(crate::Id::named("menu")));
        assert!(matches!(
            by_key.entries[1],
            MenuEntry::Paste { enabled: false, .. }
        ));
        assert_eq!(by_key.entries.len(), 2);
        let mut by_press = menu.clone();
        by_press.for_event(&Event::Input(press(Button::Right)));
        assert_eq!(by_press, menu);
    }

    #[test]
    fn only_command_c_and_command_x_are_the_copy_keys() {
        let command = Mods {
            command: true,
            ..Mods::default()
        };
        for key in ['c', 'x', 'C', 'X'] {
            assert!(copy_key(Key::Character(key), command), "{key}");
            assert!(!copy_key(Key::Character(key), Mods::default()), "{key}");
            for held in [
                Mods {
                    shift: true,
                    ..command
                },
                Mods {
                    alt: true,
                    ..command
                },
                Mods {
                    control: true,
                    ..command
                },
                Mods {
                    control: true,
                    ..Mods::default()
                },
            ] {
                assert!(!copy_key(Key::Character(key), held), "{key} {held:?}");
            }
        }
        for key in [Key::Character('v'), Key::Enter, Key::Function(6)] {
            assert!(!copy_key(key, command), "{key:?}");
        }
    }
}
