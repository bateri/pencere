//! The words of a page a person selects with the pointer and copies: what a press and a drag take
//! of them ([`Selection`]), what keeps it as the page is built again, the drag past an edge that
//! scrolls on, the keys that copy it and the menu that offers to.
//!
//! An editor, a field, a browser and an element that is dragged or carried come first: a press on
//! one is theirs. A press on the page's words is told the page as ever; once the pointer has moved
//! [`DRAG_START`] points it is a selection, the page is told the pointer left and not the release,
//! so that a link or a button under the press is not clicked.

use pencere_editor::Letters;
use pencere_view::{
    Button, Copied, Cursor, DRAG_START, Input, Key, KeyConvention, Laid, Measure, Mods, Point,
    Press, ScrollTo, Selection, Taken, Unit, region_at, scrollers_at, scrolls_past,
};

/// How often a drag held past an edge scrolls on, seconds.
const SCROLL_EVERY: f64 = 1.0 / 30.0;

/// The number of the menu the drive shows of its own, which no page's is.
pub(crate) const COPY_MENU: u64 = u64::MAX;

/// What the page is told of a pointer's input once the selection has had its say in it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Tell {
    /// The input, as it is.
    Input,
    /// The input, and then that the pointer left: a press that extends the selection, whose release
    /// is the selection's.
    InputThenLeave,
    /// That the pointer left, and not the move that began the selection.
    Leave,
    /// Nothing: the input is the selection's.
    Nothing,
}

/// What a copy of the selection comes to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Copying {
    Words(String),
    /// The page is asked for the words of rows it has not ([`pencere_view::Event::CopySelection`]).
    Ask(Vec<Copied>),
}

/// A key that is the selection's and not the page's.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Own {
    /// The system's copy.
    Copy(Copying),
    /// The select-all of the region the selection is in.
    All,
}

/// The main button held since a press on the page's words.
#[derive(Debug)]
struct Held {
    from: Point,
    /// Where the pointer is now, over the page or past it.
    at: Point,
    /// The drag has begun: the moves and the release are the selection's.
    selecting: bool,
    /// The boxes that scroll around where it began, innermost first.
    scrollers: Vec<pencere_view::Id>,
}

/// The page's selection, and the pointer's part in it.
#[derive(Debug, Default)]
pub(crate) struct Selecting {
    selection: Option<Selection>,
    held: Option<Held>,
    /// When a drag held past an edge scrolls on next, on the frames' clock.
    scroll_at: Option<f64>,
    /// Where the pointer last was, while over the view.
    pointer: Option<Point>,
    /// A press on the selection that asks for a menu, not yet answered by the page: where.
    menu: Option<Point>,
    /// Which page the selection was last held against.
    kept: u64,
}

impl Selecting {
    /// Whether there are words selected.
    fn selected(&self) -> bool {
        self.selection
            .as_ref()
            .is_some_and(|selection| !selection.is_empty())
    }

    /// Whether words are selected, as far as the last page says.
    pub(crate) fn holds_words(&self) -> bool {
        self.selected()
    }

    /// Takes the selection away; whether words were selected. A drag that was selecting is still
    /// not the page's: what is left of it, its release too, is nobody's.
    pub(crate) fn clear(&mut self) -> bool {
        let had = self.selected();
        self.selection = None;
        self.held = self.held.take().filter(|held| held.selecting);
        self.scroll_at = None;
        self.menu = None;
        had
    }

    /// The words selected that are on the page, as they are copied; none where nothing is.
    pub(crate) fn text(&self, laid: &Laid) -> Option<String> {
        let mut out = String::new();
        for copied in self.selection.as_ref()?.copied(laid) {
            if let Taken::Words(words) = copied.taken {
                if !out.is_empty() && !words.is_empty() {
                    out.push_str(&copied.between);
                }
                out.push_str(&words);
            }
        }
        (!out.is_empty()).then_some(out)
    }

    /// What a copy of the selection comes to: its words, or, where words of it are of rows of a
    /// long list that are not on the page, the pieces the page is asked the words of.
    pub(crate) fn copy(&self, laid: &Laid) -> Option<Copying> {
        let pieces = self.selection.as_ref()?.copied(laid);
        if pieces
            .iter()
            .any(|copied| matches!(copied.taken, Taken::Rows { .. }))
        {
            return Some(Copying::Ask(pieces));
        }
        self.text(laid).map(Copying::Words)
    }

    /// A pointer's input (the page's points) over the page as `laid`, after the page's editors had
    /// it: `editor`, whether it was over one. What the page is told of it, and whether what is drawn
    /// selected changed.
    pub(crate) fn pointer(
        &mut self,
        input: &Input,
        editor: bool,
        laid: &Laid,
        measure: &mut dyn Measure,
    ) -> (Tell, bool) {
        match *input {
            Input::Press {
                at,
                button: Button::Left,
                mods,
                count,
            } => {
                self.pointer = Some(at);
                self.press(at, mods, count, editor, laid, measure)
            }
            Input::Press {
                at,
                button: Button::Right,
                ..
            } => {
                self.menu = self
                    .selection
                    .as_ref()
                    .is_some_and(|selection| selection.holds(laid, at, measure))
                    .then_some(at);
                (Tell::Input, false)
            }
            Input::Move { at, .. } => {
                self.pointer = Some(at);
                let Some(held) = &mut self.held else {
                    return (Tell::Input, false);
                };
                held.at = at;
                let began = !held.selecting;
                if began {
                    let (dx, dy) = (at.x - held.from.x, at.y - held.from.y);
                    if dx * dx + dy * dy < DRAG_START * DRAG_START {
                        return (Tell::Input, false);
                    }
                    held.selecting = true;
                }
                if let Some(selection) = &mut self.selection {
                    selection.extend(laid, at, measure, &Letters);
                }
                (if began { Tell::Leave } else { Tell::Nothing }, true)
            }
            Input::Release {
                button: Button::Left,
                ..
            } => {
                self.scroll_at = None;
                match self.held.take() {
                    Some(held) if held.selecting => (Tell::Nothing, false),
                    _ => (Tell::Input, false),
                }
            }
            // The host sends no leave while the button is held: one that comes means the release was
            // lost, and a move after it is no drag.
            Input::Leave => {
                self.pointer = None;
                self.held = None;
                self.scroll_at = None;
                (Tell::Input, false)
            }
            _ => (Tell::Input, false),
        }
    }

    fn press(
        &mut self,
        at: Point,
        mods: Mods,
        count: u32,
        editor: bool,
        laid: &Laid,
        measure: &mut dyn Measure,
    ) -> (Tell, bool) {
        self.held = None;
        self.scroll_at = None;
        self.menu = None;
        // What is dragged or carried is the press's: the selection is as it was.
        if laid.drag_source(at).is_some() || laid.carry_at(at).is_some() {
            return (Tell::Input, false);
        }
        if editor {
            return (Tell::Input, self.clear());
        }
        let pressable = laid.hit(at).is_some();
        let Some(region) = region_at(laid, at) else {
            // A button beside the words leaves them selected (it may be the one that copies them);
            // a press anywhere else takes the selection away.
            let changed = !pressable && self.clear();
            return (Tell::Input, changed);
        };
        let held = |selecting| Held {
            from: at,
            at,
            selecting,
            scrollers: scrollers_at(laid, at),
        };
        if mods.shift
            && let Some(selection) = &mut self.selection
            && selection.region() == region
        {
            selection.extend(laid, at, measure, &Letters);
            if !selection.is_empty() {
                self.held = Some(held(true));
                return (Tell::InputThenLeave, true);
            }
        }
        let unit = match count {
            0 | 1 => Unit::Letter,
            // Two presses on what answers a press are the page's.
            _ if pressable => return (Tell::Input, self.clear()),
            2 => Unit::Word,
            _ => Unit::Paragraph,
        };
        let had = self.selected();
        self.selection = Selection::begin(laid, at, unit, measure, &Letters);
        self.held = self.selection.is_some().then(|| held(false));
        (Tell::Input, had || self.selected())
    }

    /// Whether the point `at` is on the ground of what is selected.
    pub(crate) fn holds(&self, laid: &Laid, at: Point, measure: &mut dyn Measure) -> bool {
        self.selection
            .as_ref()
            .is_some_and(|selection| selection.holds(laid, at, measure))
    }

    /// The page was laid out as `laid`, the `made`th page the module handed out: what is selected is
    /// held against it, and a drag takes in what came under the pointer. `taken`: an editor or a
    /// field has the keyboard, and so there is no selection of the page's words.
    pub(crate) fn settle(
        &mut self,
        laid: &Laid,
        made: u64,
        taken: bool,
        measure: &mut dyn Measure,
    ) {
        let rebuilt = std::mem::replace(&mut self.kept, made) != made;
        if taken {
            self.clear();
        }
        let Some(selection) = &mut self.selection else {
            return;
        };
        if rebuilt && !selection.keep(laid) {
            self.clear();
            return;
        }
        if let Some(held) = self.held.as_ref().filter(|held| held.selecting) {
            selection.extend(laid, held.at, measure, &Letters);
        }
    }

    /// The boxes a drag held past an edge scrolls at the frame at `now`, on the page as `laid`; the
    /// next such time is [`Selecting::scroll_at`].
    pub(crate) fn scroll(&mut self, laid: &Laid, now: f64) -> Vec<ScrollTo> {
        let held = self
            .held
            .as_ref()
            .filter(|held| held.selecting && self.selection.is_some());
        let Some(held) = held else {
            self.scroll_at = None;
            return Vec::new();
        };
        let due = self.scroll_at.is_none_or(|at| now >= at);
        let asks = scrolls_past(laid, &held.scrollers, held.at);
        if asks.is_empty() {
            self.scroll_at = None;
            Vec::new()
        } else if due {
            self.scroll_at = Some(now + SCROLL_EVERY);
            asks
        } else {
            Vec::new()
        }
    }

    pub(crate) fn scroll_at(&self) -> Option<f64> {
        self.scroll_at
    }

    /// Whether the press `press` is a key of the selection's, on the keyboard `keyboard`: the
    /// system's copy and select-all, while words are selected.
    pub(crate) fn binds(&self, press: Press, keyboard: KeyConvention) -> bool {
        self.selected() && own(press, keyboard).is_some()
    }

    /// Does what the key `press` asks of the selection, where it is one of its own; `None` leaves it
    /// to the page.
    pub(crate) fn key(
        &mut self,
        press: Press,
        keyboard: KeyConvention,
        laid: &Laid,
    ) -> Option<Own> {
        if !self.selected() {
            return None;
        }
        match own(press, keyboard)? {
            Letter::C => self.copy(laid).map(Own::Copy),
            Letter::A => {
                self.selection.as_mut()?.all(laid);
                Some(Own::All)
            }
        }
    }

    /// The shape of the pointer at `at` (points) as far as the words go: the I-beam over a region's,
    /// and nothing where the page's own shape is to stand (over what answers a press, outside).
    pub(crate) fn cursor(&self, laid: &Laid, at: Point) -> Option<Cursor> {
        if self.held.as_ref().is_some_and(|held| held.selecting) {
            return Some(Cursor::Text);
        }
        region_at(laid, at)?;
        if laid.on_link(at) {
            return Some(Cursor::Pointer);
        }
        laid.hit(at).is_none().then_some(Cursor::Text)
    }

    /// As [`Selecting::cursor`], where the pointer last was.
    pub(crate) fn cursor_here(&self, laid: &Laid) -> Option<Cursor> {
        self.pointer.and_then(|at| self.cursor(laid, at))
    }

    /// Draws the selection's ground behind its words: whole where the keyboard is in the page
    /// (`active`), half where it is not.
    pub(crate) fn highlight(&self, laid: &mut Laid, active: bool) {
        laid.highlight(self.selection.as_ref(), if active { 1.0 } else { 0.5 });
    }

    /// The page answered with a menu of its own: the drive offers none.
    pub(crate) fn page_has_menu(&mut self) {
        self.menu = None;
    }

    /// Where the drive's own menu is to be shown, once the page has answered the press with none.
    pub(crate) fn take_menu(&mut self) -> Option<Point> {
        self.menu.take()
    }
}

/// A letter whose key the selection has.
#[derive(Clone, Copy)]
enum Letter {
    A,
    C,
}

/// The key of the selection `press` is: the system's copy, and its select-all, which on a keyboard
/// where ⌃ is the main modifier is ⌃A too (as in an editor).
fn own(press: Press, keyboard: KeyConvention) -> Option<Letter> {
    let Press { key, mods, .. } = press;
    let Key::Character(typed) = key else {
        return None;
    };
    let alone = |command: bool, control: bool| {
        mods.command == command && mods.control == control && !mods.shift && !mods.alt
    };
    match typed.to_ascii_lowercase() {
        'c' if alone(true, false) => Some(Letter::C),
        'a' if alone(true, false) => Some(Letter::A),
        'a' if keyboard != KeyConvention::Mac && alone(false, true) => Some(Letter::A),
        _ => None,
    }
}
