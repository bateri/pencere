//! The page interface (`wit/view.wit`) and the two crossings it asks for: what a module hands
//! out is read into the engine's own types — checked, because the module is not trusted — and
//! what the engine tells a module is put into the interface's.

use std::collections::HashSet;
use std::sync::Arc;

use pencere_view::edit::{
    Caret, CaretHeight, CaretMotion, CaretShape, CaretUnfocused, Change, Column, ColumnEvents,
    CommentTokens, Decorate, Decoration, EditCommand, EditorAsk, EditorColors, EditorEvents,
    EditorOptions, Folds, Gesture, GutterKind, GutterMark, GutterShape, HoverKind, HoverOptions,
    HoverOver, IndentRules, KeyAction, Keybinding, Keys, LineHighlight, LinkOptions, Look, Mark,
    MarkLooks, Matches, Movement, Numbers, Origin, Pressing, Preview, Range, Refusal, RevealAlign,
    RulerLane, RulerMark, SelectionLook, TargetKind, TargetSource, Tint, Underline, Whitespace,
    Widget, WidgetGroup, WidgetPart, WidgetShow, WidgetSide, Zone, ZoneSide, limits,
};
use pencere_view::haptic::{self, Haptic, Pattern};
use pencere_view::sound::{self, Play};
use pencere_view::wire::{
    self, Direction, Display, FieldKind, Fit, Image, Items, Justify, Kind, Length, Meta, Node,
    Overflow, Spark, Style, TextStyle,
};
use pencere_view::{
    AccessibleRole, Align, Anchor, Blend, Border, BrowserAsk, BrowserOptions, BrowserRefusal,
    BrowserWindows, Brush, Button, Cap, Carry, CarryFile, Color, Command, CopyFiles, Cursor, Cycle,
    Ease, Element, Event, Extent, Family, FileSource, Fill, GesturePhase, Gradient, Id, Input,
    Join, Key, KeyConvention, Keyboard, Laid, LinkAxis, MOST_KEYS, Matrix, Menu, MenuEntry, Mix,
    Mods, Motion, Open, OpenTarget, PROFILE_CHARS, Panel, Path, Payload, Phase, Point, Rect, Reply,
    Rgba, Ring, Role, ScrollLink, ScrollTo, ScrollbarWidth, Segment, Shadow, Shift, Shortcut, Side,
    Size, Sort, Source, Span, State, Stop, Stroke, Tip, Track, Truncate, Zoom, profile_allowed,
};
use pencere_view::{Copied, ListRow, RowMark, Taken};
use pencere_wire::bundle::{LUA_MEDIA_TYPE, is_path};
use pencere_wire::json::unescaped_len;
use pencere_wire::take::Take;
use wasmtime::Store;
use wasmtime::component::{Component, HasSelf, Linker};

use crate::images::Assets;
use crate::library;
use crate::luau::Script;
use crate::module::{Frame, Runner};
use crate::sandbox::{self, Fault, Host, ModuleLimits, Program, TimeLimit};

// The interface is read from the crate's own copy, `wit/view.wit`: a published crate cannot read
// outside itself. `kit/wit/view.wit` is the source; `make check` fails while they differ.
wasmtime::component::bindgen!({
    path: "wit",
    world: "view",
});

use pencere::view::types as wit;

// --- What the module asks of the layout ----------------------------------------------------

impl pencere::view::types::Host for Host {}

impl pencere::view::program::Host for Host {
    fn send(&mut self, message: String) -> pencere::view::program::Delivery {
        use pencere::view::program::Delivery;
        let (messages, bytes) = self.allowed;
        // A message is as long as the protocol counts it (escapes undone), as the terminal and
        // the program count it: a page that writes ASCII is not held to less than one that need
        // not.
        let size = unescaped_len(&message);
        if self.sent.len() >= messages || size > bytes {
            // Not kept, and the application closes the module when the call is over: these
            // are limits on the work of a call, not on what the program can take.
            self.overflowed = true;
            return Delivery::Full;
        }
        // The program may not have read what it was told before. Not an error: the module
        // keeps the message and is called again when the program has read.
        if !self.program.may_say(size) {
            return Delivery::Full;
        }
        self.sent.push(message);
        Delivery::Accepted
    }
}

impl pencere::view::system::Host for Host {
    fn wall_clock(&mut self) -> pencere::view::system::WallTime {
        let wall = self.program.wall_clock();
        // A time that is no number of seconds is no time of day: the start of Unix time.
        pencere::view::system::WallTime {
            seconds: if wall.seconds.is_finite() {
                wall.seconds
            } else {
                0.0
            },
            utc_offset: wall.utc_offset,
        }
    }

    fn terminal_look(&mut self) -> pencere::view::system::TerminalSettings {
        use pencere::view::system as sys;
        let look = self.program.terminal_look();
        let caret = look.caret;
        let number = |said: Option<f32>| said.filter(|number| number.is_finite());
        sys::TerminalSettings {
            caret: sys::TerminalCaret {
                shape: caret.shape.map(|shape| match shape {
                    CaretShape::Bar => wit::CaretShape::Bar,
                    CaretShape::Block => wit::CaretShape::Block,
                    CaretShape::Underline => wit::CaretShape::Underline,
                }),
                width: number(caret.width),
                radius: number(caret.radius),
                glow: number(caret.glow),
                blink: caret.blink,
                blink_interval: number(caret.blink_interval),
                unfocused: caret.unfocused.map(|unfocused| match unfocused {
                    CaretUnfocused::Hidden => wit::CaretUnfocused::Hidden,
                    CaretUnfocused::Hollow => wit::CaretUnfocused::Hollow,
                    CaretUnfocused::Solid => wit::CaretUnfocused::Solid,
                }),
                motion: caret.motion.map(|motion| match motion {
                    CaretMotion::Snap => wit::CaretMotion::Snap,
                    CaretMotion::Ease(seconds) => wit::CaretMotion::Ease(number(Some(seconds))),
                    CaretMotion::Spring(stiffness) => {
                        wit::CaretMotion::Spring(number(Some(stiffness)))
                    }
                }),
            },
            selection: sys::TerminalSelection {
                radius: number(look.selection.radius),
            },
        }
    }

    fn draws(&mut self) -> Vec<pencere::view::system::Drawing> {
        self.program
            .draws()
            .into_iter()
            .map(|drawing| match drawing {
                pencere_view::Drawing::Shadow => pencere::view::system::Drawing::Shadow,
                pencere_view::Drawing::Cells => pencere::view::system::Drawing::Cells,
                pencere_view::Drawing::CoarseImages => pencere::view::system::Drawing::CoarseImages,
            })
            .collect()
    }

    fn keyboard(&mut self) -> pencere::view::system::KeyConvention {
        use pencere::view::system::KeyConvention as Wit;
        match self.program.keyboard() {
            KeyConvention::Mac => Wit::Mac,
            KeyConvention::Windows => Wit::Windows,
            KeyConvention::Linux => Wit::Linux,
        }
    }

    fn opens_files(&mut self) -> bool {
        self.program.opens_files()
    }
}

impl pencere::view::diagnostics::Host for Host {
    fn fail(&mut self, message: String) {
        // The first thing a module says is why; what it says after is a consequence.
        if self.failed.is_none() {
            self.failed = Some(sandbox::failure_words(&message));
        }
    }
}

impl pencere::view::script::Host for Host {
    fn path(&mut self) -> String {
        self.script
            .as_ref()
            .map_or_else(String::new, |script| script.path.clone())
    }

    fn source(&mut self) -> Vec<u8> {
        self.script
            .as_ref()
            .map_or_else(Vec::new, |script| script.source.clone())
    }

    fn has_module(&mut self, path: String) -> bool {
        self.library_module(&path).is_some() || self.bundle_script(&path).is_some()
    }

    fn module(&mut self, path: String) -> Result<Vec<u8>, String> {
        // The kit's own: not the page's, and not counted with its scripts.
        if let Some(source) = self.library_module(&path) {
            return Ok(source.as_bytes().to_vec());
        }
        let Some(bundle) = self.bundle_script(&path) else {
            return Err(format!(
                "{path:?} is not a script of the bundle (a file the manifest types {LUA_MEDIA_TYPE})"
            ));
        };
        let Some(bytes) = bundle.read(&path) else {
            return Err(format!("{path:?} cannot be read from the bundle"));
        };
        let total = self.given.saturating_add(bytes.len());
        if total > self.most {
            return Err(format!(
                "the scripts of the page are held to {} bytes together, and {path:?} would make them {total}",
                self.most
            ));
        }
        self.given = total;
        Ok(bytes.to_vec())
    }
}

impl Host {
    /// The module of the kit's library at `path` (`@pencere/…`), for a page that is a script.
    fn library_module(&self, path: &str) -> Option<&'static str> {
        self.script.as_ref()?;
        library::source(path)
    }

    /// The bundle, if `path` is a script of it: a path the manifest could list, typed as Lua.
    /// A module's `require` is text a script wrote, so nothing but the manifest's word on a
    /// well-formed path is taken for a script.
    fn bundle_script(&self, path: &str) -> Option<Arc<dyn Assets>> {
        let bundle = self.script.as_ref()?.bundle.as_ref()?;
        let typed = is_path(path) && bundle.media_type(path).as_deref() == Some(LUA_MEDIA_TYPE);
        typed.then(|| Arc::clone(bundle))
    }
}

fn rect_of(rect: Rect) -> wit::Rect {
    wit::Rect {
        x: rect.x,
        y: rect.y,
        w: rect.w,
        h: rect.h,
    }
}

impl Host {
    /// The layout the module asks of, if the application has laid anything out yet.
    fn laid(&self) -> Option<&Laid> {
        self.laid.as_deref()
    }
}

impl pencere::view::layout::Host for Host {
    fn hit(&mut self, at: wit::Point) -> Option<u64> {
        let laid = self.laid()?;
        laid.hit(Point::new(at.x, at.y)).map(id_out)
    }

    fn ids_at(&mut self, at: wit::Point) -> Vec<u64> {
        self.laid().map_or_else(Vec::new, |laid| {
            laid.ids_at(Point::new(at.x, at.y))
                .into_iter()
                .map(id_out)
                .collect()
        })
    }

    fn bounds(&mut self, id: u64) -> Option<wit::Rect> {
        self.laid()?.bounds(Id::new(id)).map(rect_of)
    }

    fn scroll_extent(&mut self, id: u64) -> Option<wit::Extent> {
        let Extent {
            content,
            view,
            offset,
            zoom,
            row,
        } = self.laid()?.scroll_extent(Id::new(id))?;
        let size = |size: Size| wit::Size {
            w: size.w,
            h: size.h,
        };
        Some(wit::Extent {
            content: size(content),
            view: size(view),
            offset: point_in(offset),
            zoom,
            row,
        })
    }

    fn zoom_to(&mut self, id: u64, scale: f32, at: Option<wit::Point>, animate: bool) {
        // As `scroll_to`: not kept asking, and not for what is no scale.
        if self.asks.len() >= MOST_ASKS || !(scale.is_finite() && scale > 0.0) {
            return;
        }
        let at = at
            .filter(|at| at.x.is_finite() && at.y.is_finite())
            .map(|at| Point::new(at.x, at.y));
        self.asks.push(ScrollTo {
            id: Id::new(id),
            x: None,
            y: None,
            animate,
            zoom: Some(scale),
            at,
        });
    }

    fn scroll_to(&mut self, id: u64, x: Option<f32>, y: Option<f32>, animate: bool) {
        // What a page may ask before the application takes it: a page that asks without end is
        // not kept asking (the newest ask of a box is the one that counts).
        if self.asks.len() >= MOST_ASKS {
            return;
        }
        let at = |value: Option<f32>| {
            value
                .filter(|v| !v.is_nan())
                .map(|v| v.clamp(0.0, f32::MAX))
        };
        self.asks.push(ScrollTo {
            id: Id::new(id),
            x: at(x),
            y: at(y),
            animate,
            zoom: None,
            at: None,
        });
    }

    fn focus_order(&mut self) -> Vec<u64> {
        self.laid().map_or_else(Vec::new, |laid| {
            laid.focus_order().into_iter().map(id_out).collect()
        })
    }

    fn path_of(&mut self, id: u64) -> Vec<u64> {
        self.laid().map_or_else(Vec::new, |laid| {
            laid.path_of(Id::new(id)).into_iter().map(id_out).collect()
        })
    }

    fn selection(&mut self) -> Vec<wit::SelectedPiece> {
        self.laid().map_or_else(Vec::new, |laid| {
            laid.selection.iter().map(piece_in).collect()
        })
    }

    fn selection_ends(&mut self) -> Vec<wit::SelectedEnd> {
        self.laid().map_or_else(Vec::new, |laid| {
            laid.selection_ends
                .iter()
                .map(|end| wit::SelectedEnd {
                    list: id_out(end.list),
                    row: end.row,
                    key: end.key.clone(),
                })
                .collect()
        })
    }

    fn drag_source(&mut self, at: wit::Point) -> Option<u64> {
        let laid = self.laid()?;
        laid.drag_source(Point::new(at.x, at.y)).map(id_out)
    }

    fn drop_target(&mut self, at: wit::Point) -> Option<u64> {
        let laid = self.laid()?;
        laid.drop_target(Point::new(at.x, at.y)).map(id_out)
    }

    fn editor_version(&mut self, editor: u64) -> Option<u64> {
        Some(self.texts.get(&Id::new(editor))?.version())
    }

    fn editor_length(&mut self, editor: u64) -> Option<u32> {
        u32::try_from(self.texts.get(&Id::new(editor))?.len_bytes()).ok()
    }

    fn editor_lines(&mut self, editor: u64) -> Option<u32> {
        u32::try_from(self.texts.get(&Id::new(editor))?.len_lines()).ok()
    }

    fn editor_text(&mut self, editor: u64, from: u32, to: u32) -> Result<Option<String>, String> {
        let Some(text) = self.texts.get(&Id::new(editor)) else {
            return Ok(None);
        };
        let (from, to) = (place_out(from), place_out(to));
        // A byte inside a character is the script's mistake, not a range the text has not.
        for (name, at) in [("from", from), ("to", to)] {
            if text.inside_character(at) {
                return Err(inside_character(name));
            }
        }
        if to.saturating_sub(from) > self.query_text {
            return Ok(None);
        }
        Ok(text
            .slice(from, to)
            .filter(|words| words.len() <= self.query_text))
    }

    fn line_start(&mut self, editor: u64, line: u32) -> Option<u32> {
        let text = self.texts.get(&Id::new(editor))?;
        u32::try_from(text.line_start(usize::try_from(line).ok()?)?).ok()
    }

    fn line_of(&mut self, editor: u64, at: u32) -> Result<Option<u32>, String> {
        let Some(text) = self.texts.get(&Id::new(editor)) else {
            return Ok(None);
        };
        let at = place_out(at);
        if text.inside_character(at) {
            return Err(inside_character("a place"));
        }
        Ok(text.line_of(at).and_then(|line| u32::try_from(line).ok()))
    }

    fn word_at(&mut self, editor: u64, at: u32) -> Result<Option<wit::WordRange>, String> {
        let Some(text) = self.texts.get(&Id::new(editor)) else {
            return Ok(None);
        };
        let at = place_out(at);
        if text.inside_character(at) {
            return Err(inside_character("a place"));
        }
        Ok(text.word_range(at).and_then(|(from, to)| {
            Some(wit::WordRange {
                from: u32::try_from(from).ok()?,
                to: u32::try_from(to).ok()?,
            })
        }))
    }
}

/// What a script is told of a place of its editor's text that is inside a character (the bridge
/// puts the line of the script before it).
fn inside_character(name: &str) -> String {
    format!("{name} is inside a character: a place is where one starts")
}

fn id_out(id: Id) -> u64 {
    id.number()
}

/// The most asks for a box to be scrolled the module keeps before the application takes them.
const MOST_ASKS: usize = 256;

// --- What the engine tells the module -----------------------------------------------------

fn point_in(at: Point) -> wit::Point {
    wit::Point { x: at.x, y: at.y }
}

fn button_in(button: Button) -> wit::Button {
    match button {
        Button::Left => wit::Button::Left,
        Button::Right => wit::Button::Right,
        Button::Middle => wit::Button::Middle,
    }
}

fn gesture_phase_in(phase: GesturePhase) -> wit::GesturePhase {
    match phase {
        GesturePhase::Begin => wit::GesturePhase::Begin,
        GesturePhase::Move => wit::GesturePhase::Move,
        GesturePhase::End => wit::GesturePhase::End,
    }
}

fn mods_in(mods: Mods) -> wit::Mods {
    wit::Mods {
        shift: mods.shift,
        control: mods.control,
        alt: mods.alt,
        command: mods.command,
    }
}

fn key_in(key: Key) -> wit::Key {
    match key {
        Key::Up => wit::Key::Up,
        Key::Down => wit::Key::Down,
        Key::Left => wit::Key::Left,
        Key::Right => wit::Key::Right,
        Key::PageUp => wit::Key::PageUp,
        Key::PageDown => wit::Key::PageDown,
        Key::Home => wit::Key::Home,
        Key::End => wit::Key::End,
        Key::Enter => wit::Key::Enter,
        Key::Escape => wit::Key::Escape,
        Key::Tab => wit::Key::Tab,
        Key::Backspace => wit::Key::Backspace,
        Key::Delete => wit::Key::Delete,
        Key::Function(n) => wit::Key::Function(n),
        Key::Character(c) => wit::Key::Character(c),
        Key::Dead(c) => wit::Key::Dead(c),
    }
}

/// A file the drag carried, as the page is told it.
fn carried_entry_in(entry: CarryFile) -> wit::CarriedEntry {
    wit::CarriedEntry {
        name: entry.name,
        size: entry.size,
        type_: entry.media_type,
        folder: entry.folder,
    }
}

/// What a reply says it copies, held to the rule of a drag's files (`pencere_wire::carry`): a name of
/// one line, a type of one line, a folder with neither a size nor a type, at most 64 of them.
fn copy_files_out(copy: wit::CopyFiles) -> Result<CopyFiles, Fault> {
    if copy.files.len() > pencere_wire::carry::MAX_FILES {
        return Err(Fault::Malformed(format!(
            "a copy of {} files (at most {})",
            copy.files.len(),
            pencere_wire::carry::MAX_FILES
        )));
    }
    let files = copy
        .files
        .into_iter()
        .map(|file| {
            if !pencere_wire::carry::is_carriable_name(&file.name) {
                return Err(Fault::Malformed(format!(
                    "the name of a copied file of {} bytes that is not one line of at most {} bytes with no control character",
                    file.name.len(),
                    pencere_wire::carry::MAX_NAME
                )));
            }
            if let Some(media_type) = &file.type_
                && !pencere_wire::carry::is_carriable_type(media_type)
            {
                return Err(Fault::Malformed(
                    "the type of a copied file is one line of at most 255 bytes with no control character"
                        .to_owned(),
                ));
            }
            if file.folder && (file.size != 0 || file.type_.is_some()) {
                return Err(Fault::Malformed(
                    "a copied folder has no size and no type".to_owned(),
                ));
            }
            Ok(CarryFile {
                name: file.name,
                size: file.size,
                media_type: file.type_,
                folder: file.folder,
            })
        })
        .collect::<Result<Vec<_>, Fault>>()?;
    Ok(CopyFiles {
        id: Id::new(copy.id),
        files,
        cut: copy.cut,
        drag: 0,
    })
}

fn piece_in(piece: &Copied) -> wit::SelectedPiece {
    let mut said = wit::SelectedPiece {
        between: piece.between.clone(),
        words: None,
        rows: None,
    };
    match &piece.taken {
        Taken::Words(words) => said.words = Some(words.clone()),
        Taken::Rows {
            list,
            from,
            to,
            first,
            last,
            between,
        } => {
            let mark = |mark: &RowMark| wit::RowMark {
                key: mark.key.clone(),
                at: mark.at,
            };
            said.rows = Some(wit::SelectedRows {
                list: id_out(*list),
                first: *from,
                last: *to,
                starts: first.as_ref().map(mark),
                ends: last.as_ref().map(mark),
                between: between.clone(),
            });
        }
    }
    said
}

fn event_in(event: Event) -> wit::Event {
    match event {
        Event::Input(Input::Move { at, mods }) => wit::Event::PointerMove(wit::PointerMove {
            at: point_in(at),
            mods: mods_in(mods),
        }),
        Event::Input(Input::Leave) => wit::Event::PointerLeave,
        Event::Input(Input::Press {
            at,
            button,
            mods,
            count,
        }) => wit::Event::Press(wit::Press {
            at: point_in(at),
            button: button_in(button),
            mods: mods_in(mods),
            count,
        }),
        Event::Input(Input::Release { at, button, mods }) => wit::Event::Release(wit::Release {
            at: point_in(at),
            button: button_in(button),
            mods: mods_in(mods),
        }),
        Event::Input(Input::Extra {
            at,
            button,
            down,
            mods,
        }) => {
            let extra = wit::ExtraButton {
                at: point_in(at),
                button,
                mods: mods_in(mods),
            };
            if down {
                wit::Event::ExtraPress(extra)
            } else {
                wit::Event::ExtraRelease(extra)
            }
        }
        Event::Input(Input::Scroll {
            at,
            dx,
            dy,
            phase,
            precise,
            mods,
        }) => wit::Event::Scroll(wit::Scroll {
            at: point_in(at),
            dx,
            dy,
            phase: match phase {
                Phase::Wheel => wit::ScrollPhase::Wheel,
                Phase::Begin => wit::ScrollPhase::Begin,
                Phase::Move => wit::ScrollPhase::Move,
                Phase::Lift | Phase::Stop => wit::ScrollPhase::End,
                Phase::Coast => wit::ScrollPhase::Coast,
            },
            precise,
            mods: mods_in(mods),
        }),
        Event::Input(Input::Magnify {
            at,
            by,
            phase,
            mods,
        }) => wit::Event::Magnify(wit::Magnify {
            at: point_in(at),
            by,
            phase: gesture_phase_in(phase),
            mods: mods_in(mods),
        }),
        Event::Input(Input::SmartMagnify { at }) => wit::Event::SmartMagnify(point_in(at)),
        Event::Input(Input::Rotate {
            at,
            degrees,
            phase,
            mods,
        }) => wit::Event::Rotate(wit::Rotate {
            at: point_in(at),
            degrees,
            phase: gesture_phase_in(phase),
            mods: mods_in(mods),
        }),
        Event::Input(Input::Swipe { dx, dy }) => wit::Event::Swipe(wit::Swipe { dx, dy }),
        Event::Input(Input::Pressure {
            at,
            stage,
            pressure,
        }) => wit::Event::Pressure(wit::Pressure {
            at: point_in(at),
            stage,
            pressure,
        }),
        Event::Input(Input::Key { key, base, mods }) => wit::Event::Key(wit::KeyPress {
            key: key_in(key),
            base,
            mods: mods_in(mods),
        }),
        Event::Text { field, text } => wit::Event::Text(wit::FieldText {
            field: id_out(field),
            text,
        }),
        Event::Input(Input::KeyUp { key, base, mods }) => wit::Event::KeyUp(wit::KeyPress {
            key: key_in(key),
            base,
            mods: mods_in(mods),
        }),
        Event::Input(Input::Mods(mods)) => wit::Event::Mods(mods_in(mods)),
        Event::Focus(field) => wit::Event::Focus(field.map(id_out)),
        Event::CopySelection(pieces) => {
            wit::Event::CopySelection(pieces.iter().map(piece_in).collect())
        }
        Event::MenuPick { serial, index } => wit::Event::MenuPick(wit::MenuPick {
            serial,
            index: u32::try_from(index).unwrap_or(u32::MAX),
        }),
        Event::Command(id) => wit::Event::Command(id_out(id)),
        Event::CommandOn { id, target } => wit::Event::CommandOn(wit::CommandOn {
            id: id_out(id),
            target: id_out(target),
        }),
        Event::Reveal { target, index } => wit::Event::Reveal(wit::RevealRequest {
            target: id_out(target),
            index,
        }),
        Event::Files {
            at,
            source,
            entries,
            paths,
            moving,
        } => wit::Event::Files(wit::DroppedFiles {
            at: point_in(at),
            source: match source {
                FileSource::Drop => wit::FileSource::Drop,
                FileSource::Paste => wit::FileSource::Paste,
                FileSource::Pick => wit::FileSource::Pick,
                FileSource::Pane => wit::FileSource::Pane,
            },
            entries: entries
                .into_iter()
                .map(|entry| wit::FileEntry {
                    handle: entry.handle,
                    name: entry.name,
                    size: entry.size,
                    type_: entry.media_type,
                    path: entry.path,
                    folder: entry.folder,
                    mark: entry.mark,
                    token: entry.token,
                })
                .collect(),
            paths,
            moving,
        }),
        Event::FilesOver { at, count } => wit::Event::FilesOver(wit::FilesOver {
            at: point_in(at),
            count: u32::try_from(count).unwrap_or(u32::MAX),
        }),
        Event::FilesLeft => wit::Event::FilesLeft,
        Event::PressTaken => wit::Event::PressTaken,
        Event::LinkDropped { at, url } => wit::Event::LinkDropped(wit::LinkDropped {
            at: point_in(at),
            url,
        }),
        Event::Carried { id, done } => wit::Event::Carried(wit::Carried {
            id: id_out(id),
            done,
        }),
        Event::Saving(saving) => wit::Event::Saving(saving.map(|saving| wit::Saving {
            handle: saving.handle,
            name: saving.name,
        })),
        Event::Delivering {
            carry,
            index,
            entry,
            place,
            drag,
            pane,
        } => wit::Event::Delivering(wit::Delivering {
            carry: id_out(carry),
            index: u32::try_from(index).unwrap_or(u32::MAX),
            entry: entry.map(carried_entry_in),
            place: place.map(|place| wit::Saving {
                handle: place.handle,
                name: place.name,
            }),
            drag,
            pane,
        }),
        Event::Lending {
            carry,
            index,
            entry,
            drag,
            handle,
        } => wit::Event::Lending(wit::Lending {
            carry: id_out(carry),
            index: u32::try_from(index).unwrap_or(u32::MAX),
            entry: entry.map(carried_entry_in),
            drag,
            handle,
        }),
        Event::Scrolled(boxes) => wit::Event::Scrolled(
            boxes
                .into_iter()
                .map(|scrolled| wit::Scrolled {
                    id: id_out(scrolled.id),
                    offset: point_in(scrolled.offset),
                    zoom: scrolled.zoom,
                })
                .collect(),
        ),
        Event::Pointer { input, place } => {
            let place = wit::Place {
                editor: id_out(place.editor),
                at: place_in(place.at),
                inside: place.inside,
                version: place.version,
            };
            let input = match input {
                Input::Press {
                    at,
                    button,
                    mods,
                    count,
                } => wit::PointerInput::Press(wit::Press {
                    at: point_in(at),
                    button: button_in(button),
                    mods: mods_in(mods),
                    count,
                }),
                Input::Release { at, button, mods } => wit::PointerInput::Release(wit::Release {
                    at: point_in(at),
                    button: button_in(button),
                    mods: mods_in(mods),
                }),
                Input::Move { at, mods } => wit::PointerInput::Move(wit::PointerMove {
                    at: point_in(at),
                    mods: mods_in(mods),
                }),
                // Nothing else of the pointer's has a place: it is the page's as it is.
                other => return event_in(Event::Input(other)),
            };
            wit::Event::EditorPointer(wit::EditorPointer { input, place })
        }
        Event::Edit { editor, edited } => wit::Event::Edit(wit::Edited {
            editor: id_out(editor),
            version: edited.version,
            changes: edited
                .changes
                .into_iter()
                .map(|change| wit::Change {
                    from: place_in(change.from),
                    to: place_in(change.to),
                    insert: change.insert,
                })
                .collect(),
            origin: match edited.origin {
                Origin::Person => wit::Origin::Person,
                Origin::Compose => wit::Origin::Compose,
                Origin::Page => wit::Origin::Page,
                Origin::Undo => wit::Origin::Undo,
                Origin::Redo => wit::Origin::Redo,
                Origin::Load => wit::Origin::Load,
            },
            tag: edited.tag,
        }),
        Event::Selection { editor, selection } => wit::Event::Selection(wit::EditorSelection {
            editor: id_out(editor),
            version: selection.version,
            ranges: selection
                .ranges
                .into_iter()
                .map(|range| wit::TextRange {
                    anchor: place_in(range.anchor),
                    head: place_in(range.head),
                })
                .collect(),
            main: place_in(selection.main),
            composing: selection.composing,
        }),
        Event::Viewport {
            editor,
            first,
            last,
        } => wit::Event::Viewport(wit::Viewport {
            editor: id_out(editor),
            first: place_in(first),
            last: place_in(last),
        }),
        Event::EditorRefused { editor, refusal } => wit::Event::EditorRefused(wit::EditorRefused {
            editor: id_out(editor),
            reason: match refusal {
                Refusal::Reversed => wit::Refusal::Reversed,
                Refusal::OutOfDocument => wit::Refusal::OutOfDocument,
                Refusal::Overlapping => wit::Refusal::Overlapping,
                Refusal::StaleVersion => wit::Refusal::StaleVersion,
                Refusal::FutureVersion => wit::Refusal::FutureVersion,
                Refusal::TooLarge => wit::Refusal::TooLarge,
                Refusal::TooManyDecorations => wit::Refusal::TooManyDecorations,
                Refusal::OutsideRange => wit::Refusal::OutsideRange,
                Refusal::BadPattern => wit::Refusal::BadPattern,
                Refusal::NoEditor => wit::Refusal::NoEditor,
                Refusal::MidCharacter => wit::Refusal::MidCharacter,
            },
        }),
        Event::Found { editor, found } => wit::Event::Found(wit::Found {
            editor: id_out(editor),
            version: found.version,
            count: place_in(found.count),
            current: found.current.map(place_in),
            more: found.more,
        }),
        Event::Wake { now } => wit::Event::Wake(now),
        Event::TerminalLook => wit::Event::TerminalLook,
        Event::Browser { browser, state } => wit::Event::Browser(wit::BrowserState {
            browser: id_out(browser),
            url: state.url,
            title: state.title,
            loading: state.loading,
            back: state.back,
            forward: state.forward,
            status: state.status,
            message: state.message,
            error: state.error.map(|error| wit::BrowserError {
                url: error.url,
                code: error.code,
                message: error.message,
                certificate: error.certificate,
            }),
            found: state.found.map(|found| wit::BrowserFound {
                count: found.count,
                current: found.current,
            }),
            zoom: state.zoom,
        }),
        Event::BrowserRefused { browser, reason } => {
            wit::Event::BrowserRefused(wit::BrowserRefused {
                browser: id_out(browser),
                reason: match reason {
                    BrowserRefusal::Scheme => wit::BrowserRefusal::Scheme,
                    BrowserRefusal::Address => wit::BrowserRefusal::Address,
                    BrowserRefusal::Ask => wit::BrowserRefusal::Ask,
                    BrowserRefusal::Pattern => wit::BrowserRefusal::Pattern,
                },
            })
        }
        Event::BrowserWindow {
            browser,
            url,
            background,
        } => wit::Event::BrowserWindow(wit::BrowserWindow {
            browser: id_out(browser),
            url,
            background,
        }),
        Event::EditorReady { editor, version } => wit::Event::EditorReady(wit::EditorReady {
            editor: id_out(editor),
            version,
        }),
        Event::Gutter(gutter) => wit::Event::EditorGutter(wit::EditorGutter {
            editor: id_out(gutter.editor),
            column: gutter.column,
            line: place_in(gutter.line),
            kind: match gutter.kind {
                GutterKind::Press => wit::GutterKind::Press,
                GutterKind::Context => wit::GutterKind::Context,
                GutterKind::Enter => wit::GutterKind::Enter,
                GutterKind::Leave => wit::GutterKind::Leave,
            },
            button: button_in(gutter.button),
            count: gutter.count,
            mods: mods_in(gutter.mods),
            marker: gutter.marker.map(|hit| wit::GutterHit {
                id: hit.id,
                layer: hit.layer,
                from: place_in(hit.from),
                to: place_in(hit.to),
            }),
            cell: rect_of(gutter.rect),
        }),
        Event::Target(target) => wit::Event::EditorTarget(wit::EditorTarget {
            editor: id_out(target.editor),
            kind: match target.kind {
                TargetKind::Enter => wit::TargetKind::Enter,
                TargetKind::Leave => wit::TargetKind::Leave,
                TargetKind::Press => wit::TargetKind::Press,
            },
            source: match target.source {
                TargetSource::Word => wit::TargetSource::Word,
                TargetSource::Link => wit::TargetSource::Link,
                TargetSource::Widget => wit::TargetSource::Widget,
            },
            at: place_in(target.at),
            from: place_in(target.from),
            to: place_in(target.to),
            link: target.id,
            word: rect_of(target.rect),
            mods: mods_in(target.mods),
            button: button_in(target.button),
            count: target.count,
            version: target.version,
        }),
        Event::KeymapPending { editor, keys } => wit::Event::KeymapPending(wit::KeymapPending {
            editor: id_out(editor),
            keys,
        }),
        Event::Hover(hover) => wit::Event::EditorHover(wit::EditorHover {
            editor: id_out(hover.editor),
            kind: match hover.kind {
                HoverKind::Dwell => wit::HoverKind::Dwell,
                HoverKind::Leave => wit::HoverKind::Leave,
            },
            at: place_in(hover.at),
            from: place_in(hover.from),
            to: place_in(hover.to),
            line: place_in(hover.line),
            over: match hover.over {
                HoverOver::Text => wit::HoverOver::Text,
                HoverOver::Widget => wit::HoverOver::Widget,
            },
            id: hover.id,
            hits: hover
                .hits
                .into_iter()
                .map(|hit| wit::HoverHit {
                    layer: hit.layer,
                    id: hit.id,
                    from: place_in(hit.from),
                    to: place_in(hit.to),
                })
                .collect(),
            word: rect_of(hover.rect),
            mods: mods_in(hover.mods),
            version: hover.version,
        }),
    }
}

/// A place (a count of bytes) as the interface carries it: a document holds fewer than four
/// billion of them.
fn place_in(at: usize) -> u32 {
    u32::try_from(at).unwrap_or(u32::MAX)
}

fn place_out(at: u32) -> usize {
    usize::try_from(at).unwrap_or(usize::MAX)
}

// --- What the module hands out ------------------------------------------------------------

/// A coordinate or a length from the module: finite and within what a page can mean. A page
/// that says NaN or a billion points is not trusted to lay anything out with it.
fn pt(value: f32) -> f32 {
    if value.is_finite() {
        value.clamp(-1.0e6, 1.0e6)
    } else {
        0.0
    }
}

fn opt_pt(value: Option<f32>) -> Option<f32> {
    value.map(pt)
}

fn share(value: f32) -> f32 {
    pt(value).max(0.0)
}

fn role_out(role: &wit::Role) -> Role {
    match role {
        wit::Role::Background => Role::Background,
        wit::Role::Foreground => Role::Foreground,
        wit::Role::Dim => Role::Dim,
        wit::Role::Accent => Role::Accent,
        wit::Role::Cursor => Role::Cursor,
        wit::Role::Success => Role::Success,
        wit::Role::Error => Role::Error,
        wit::Role::Info => Role::Info,
        wit::Role::Warning => Role::Warning,
        wit::Role::Raised(steps) => Role::Raised(*steps),
        wit::Role::Quiet => Role::Quiet,
        wit::Role::Border => Role::Border,
        wit::Role::Shadow => Role::Shadow,
        wit::Role::Selection => Role::Selection,
        wit::Role::Black => Role::Black,
        wit::Role::Red => Role::Red,
        wit::Role::Green => Role::Green,
        wit::Role::Yellow => Role::Yellow,
        wit::Role::Blue => Role::Blue,
        wit::Role::Magenta => Role::Magenta,
        wit::Role::Cyan => Role::Cyan,
        wit::Role::White => Role::White,
        wit::Role::BrightBlack => Role::BrightBlack,
        wit::Role::BrightRed => Role::BrightRed,
        wit::Role::BrightGreen => Role::BrightGreen,
        wit::Role::BrightYellow => Role::BrightYellow,
        wit::Role::BrightBlue => Role::BrightBlue,
        wit::Role::BrightMagenta => Role::BrightMagenta,
        wit::Role::BrightCyan => Role::BrightCyan,
        wit::Role::BrightWhite => Role::BrightWhite,
    }
}

fn rgba_out(value: &wit::Rgba) -> Rgba {
    Rgba::new(value.r, value.g, value.b, value.a)
}

fn source_out(source: &wit::Source) -> Source {
    match source {
        wit::Source::Role(role) => Source::Role(role_out(role)),
        wit::Source::Rgba(forms) => Source::Rgba {
            light: rgba_out(&forms.light),
            dark: forms.dark.as_ref().map(rgba_out),
        },
    }
}

/// A share from the module, `0.0..=1.0`: one that is not a number is `otherwise`.
fn unit(value: f32, otherwise: f32) -> f32 {
    if value.is_finite() {
        value.clamp(0.0, 1.0)
    } else {
        otherwise
    }
}

fn color_out(color: &wit::Color) -> Color {
    Color {
        source: source_out(&color.source),
        // A mix by an amount that is not one is no mix.
        mix: color.mix.as_ref().map(|mix| Mix {
            toward: source_out(&mix.toward),
            amount: unit(mix.amount, 0.0),
        }),
        alpha: unit(color.alpha, 1.0),
    }
}

fn length_out(length: &wit::Length) -> Length {
    match length {
        wit::Length::Auto => Length::Auto,
        wit::Length::Px(points) => Length::Px(pt(*points)),
        wit::Length::Percent(percent) => Length::Percent(pt(*percent).clamp(0.0, 100.0)),
    }
}

fn track_out(track: &wit::Track) -> Track {
    match track {
        wit::Track::Px(points) => Track::Px(share(*points)),
        wit::Track::Fr(fr) => Track::Fr(share(*fr)),
        wit::Track::Range(wit::Range { min, fr }) => Track::Range {
            min: share(*min),
            fr: share(*fr),
        },
        wit::Track::Auto => Track::Auto,
    }
}

/// The three lists a frame says its words, values and tracks in (and a menu its titles in), and
/// what has been taken out of them so far.
///
/// An element names the part it means, and a part is read once for every element that names it:
/// what a module can make the application copy is counted here, where the copy is made, as the
/// sum of what the elements ask for, and not guessed from how large the lists are. The lists
/// themselves were taken in once, and are as large as the module's memory lets them be.
struct Lists<'a> {
    text: &'a str,
    numbers: &'a [f32],
    tracks: &'a [wit::Track],
    spans: &'a [wit::Span],
    paths: &'a [wit::Path],
    segments: &'a [wit::Segment],
    stops: &'a [wit::Stop],
    commands: &'a [wit::Command],
    editors: &'a [wit::EditorOptions],
    browsers: &'a [wit::BrowserOptions],
    carry_files: &'a [wit::CarryFile],
    /// Bytes of parts read so far.
    read: usize,
    /// The most bytes a frame may say.
    most: usize,
}

impl<'a> Lists<'a> {
    /// The lists of a frame, if they are no larger together than a frame may be.
    fn new(frame: &'a wit::Frame, most: usize) -> Result<Self, Fault> {
        let lists = Self {
            text: &frame.text,
            numbers: &frame.numbers,
            tracks: &frame.tracks,
            spans: &frame.spans,
            paths: &frame.paths,
            segments: &frame.segments,
            stops: &frame.stops,
            commands: &frame.commands,
            editors: &frame.editors,
            browsers: &frame.browsers,
            carry_files: &frame.carry_files,
            read: 0,
            most,
        };
        let held = lists
            .text
            .len()
            .saturating_add(size_of_val(lists.numbers))
            .saturating_add(lists.tracks.len().saturating_mul(size_of::<Track>()))
            .saturating_add(size_of_val(lists.spans))
            .saturating_add(size_of_val(lists.paths))
            .saturating_add(size_of_val(lists.segments))
            .saturating_add(size_of_val(lists.stops))
            .saturating_add(size_of_val(lists.commands))
            .saturating_add(size_of_val(lists.editors))
            .saturating_add(size_of_val(lists.browsers))
            .saturating_add(size_of_val(lists.carry_files));
        if held > most {
            return Err(Fault::Malformed(format!(
                "a page that says {held} bytes (at most {most})"
            )));
        }
        Ok(lists)
    }

    /// The lists a menu says its titles in: its titles alone.
    fn titles(text: &'a str, most: usize) -> Result<Self, Fault> {
        if text.len() > most {
            return Err(Fault::Malformed(format!(
                "a menu that says {} bytes (at most {most})",
                text.len()
            )));
        }
        Ok(Self {
            text,
            numbers: &[],
            tracks: &[],
            spans: &[],
            paths: &[],
            segments: &[],
            stops: &[],
            commands: &[],
            editors: &[],
            browsers: &[],
            carry_files: &[],
            read: 0,
            most,
        })
    }

    /// The items `part` names of `list`, no more than `most`, each counted at its size.
    fn items<T>(
        &mut self,
        list: &'a [T],
        part: &wit::Slice,
        most: usize,
        what: &str,
    ) -> Result<&'a [T], Fault> {
        let range = Self::within(part, list.len(), what)?;
        if range.len() > most {
            return Err(Fault::Malformed(format!(
                "{what} of {} items (at most {most})",
                range.len()
            )));
        }
        self.charge(range.len().saturating_mul(size_of::<T>()))?;
        Ok(list.get(range).unwrap_or_default())
    }

    /// The options of the editor at `index` of the frame's editors, counted at their size.
    fn editor(&mut self, index: u32) -> Result<&'a wit::EditorOptions, Fault> {
        let editors = self.editors;
        let options = usize::try_from(index)
            .ok()
            .and_then(|at| editors.get(at))
            .ok_or_else(|| {
                Fault::Malformed(format!(
                    "an editor's options: the {index}th of a list of {}",
                    editors.len()
                ))
            })?;
        self.charge(size_of::<wit::EditorOptions>())?;
        Ok(options)
    }

    /// The options of the browser at `index` of the frame's browsers, counted at their size.
    fn browser(&mut self, index: u32) -> Result<&'a wit::BrowserOptions, Fault> {
        let browsers = self.browsers;
        let options = usize::try_from(index)
            .ok()
            .and_then(|at| browsers.get(at))
            .ok_or_else(|| {
                Fault::Malformed(format!(
                    "a browser's options: the {index}th of a list of {}",
                    browsers.len()
                ))
            })?;
        self.charge(size_of::<wit::BrowserOptions>())?;
        Ok(options)
    }

    /// Where `part` stands in a list of `held` items, if it is within it.
    fn within(part: &wit::Slice, held: usize, what: &str) -> Result<std::ops::Range<usize>, Fault> {
        let start = usize::try_from(part.start).unwrap_or(usize::MAX);
        let len = usize::try_from(part.len).unwrap_or(usize::MAX);
        match start.checked_add(len) {
            Some(end) if end <= held => Ok(start..end),
            _ => Err(Fault::Malformed(format!(
                "{what}: {len} items from the {start}th of a list of {held}"
            ))),
        }
    }

    /// Counts `bytes` more against what a frame may say.
    fn charge(&mut self, bytes: usize) -> Result<(), Fault> {
        self.read = self.read.saturating_add(bytes);
        if self.read > self.most {
            return Err(Fault::Malformed(format!(
                "a page that says more than {} bytes",
                self.most
            )));
        }
        Ok(())
    }

    /// The words of `part`, no longer than `most` bytes.
    fn words(&mut self, part: &wit::Slice, most: usize, what: &str) -> Result<&'a str, Fault> {
        let range = Self::within(part, self.text.len(), what)?;
        if range.len() > most {
            return Err(Fault::Malformed(format!(
                "{what} of {} bytes (at most {most})",
                range.len()
            )));
        }
        self.charge(range.len())?;
        self.text.get(range).ok_or_else(|| {
            Fault::Malformed(format!(
                "{what} that does not begin and end between characters"
            ))
        })
    }

    /// The values of `part`, no more than `most`.
    fn values(&mut self, part: &wit::Slice, most: usize) -> Result<Vec<f32>, Fault> {
        let range = Self::within(part, self.numbers.len(), "a sparkline")?;
        if range.len() > most {
            return Err(Fault::Malformed(format!(
                "a sparkline of {} values (at most {most})",
                range.len()
            )));
        }
        self.charge(range.len().saturating_mul(size_of::<f32>()))?;
        Ok(self
            .numbers
            .get(range)
            .unwrap_or_default()
            .iter()
            .copied()
            .map(pt)
            .collect())
    }

    /// The tracks of `part`, no more than `most`.
    fn tracks(&mut self, part: &wit::Slice, most: usize) -> Result<Vec<Track>, Fault> {
        let range = Self::within(part, self.tracks.len(), "a grid")?;
        if range.len() > most {
            return Err(Fault::Malformed(format!(
                "a grid with {} tracks (at most {most})",
                range.len()
            )));
        }
        self.charge(range.len().saturating_mul(size_of::<Track>()))?;
        Ok(self
            .tracks
            .get(range)
            .unwrap_or_default()
            .iter()
            .map(track_out)
            .collect())
    }
}

fn edges_out(edges: &wit::Edges) -> [f32; 4] {
    [
        pt(edges.top),
        pt(edges.right),
        pt(edges.bottom),
        pt(edges.left),
    ]
}

fn family_out(family: wit::Family) -> Family {
    match family {
        wit::Family::System => Family::System,
        wit::Family::Terminal => Family::Terminal,
    }
}

fn align_out(align: wit::Align) -> Align {
    match align {
        wit::Align::Start => Align::Start,
        wit::Align::Center => Align::Center,
        wit::Align::End => Align::End,
    }
}

fn text_style_out(text: &wit::TextStyle) -> TextStyle {
    TextStyle {
        family: text.family.map(family_out),
        // A line of text set in a size that is not one is not drawn at all. Sizes go in half
        // points and weights in fifties: each new pair opens a font on the application's thread
        // and is kept, so a page that said a new one every frame would open fonts without end.
        size: text
            .size
            .map(|size| (pt(size).clamp(1.0, 256.0) * 2.0).round() / 2.0),
        weight: text
            .weight
            .map(|weight| (weight.clamp(100, 900) + 25) / 50 * 50),
        italic: text.italic,
        underline: text.underline,
        strike: text.strike,
        color: text.color.as_ref().map(color_out),
        align: text.align.map(align_out),
    }
}

fn side_out(side: wit::Side) -> Side {
    match side {
        wit::Side::Below => Side::Below,
        wit::Side::Above => Side::Above,
        wit::Side::Right => Side::Right,
        wit::Side::Left => Side::Left,
    }
}

/// An angle of a gradient from the module, in degrees: one that is not a number is the default of
/// a style sheet (from the top down).
fn angle_out(angle: f32) -> f32 {
    if angle.is_finite() {
        angle.rem_euclid(360.0)
    } else {
        180.0
    }
}

/// What a box that scrolls lets be zoomed to, as the page said it: a box that does not scroll has
/// none to say, and a range is a range of sizes.
fn zoom_out(style: &wit::Style) -> Result<Option<Zoom>, Fault> {
    let Some(zoom) = &style.zoom else {
        return Ok(None);
    };
    if !matches!(style.overflow, wit::Overflow::Scroll) {
        return Err(Fault::Malformed(
            "a box that says a zoom must scroll".to_owned(),
        ));
    }
    let size = |value: f32| value.is_finite() && value > 0.0;
    if !(size(zoom.min)
        && size(zoom.max)
        && size(zoom.smart)
        && zoom.min <= zoom.max
        && zoom.wheel.is_finite()
        && zoom.wheel >= 0.0)
    {
        return Err(Fault::Malformed(format!(
            "a zoom of min {}, max {}, smart {} and wheel {} (sizes above 0, min not above max, a wheel of 0 or more)",
            zoom.min, zoom.max, zoom.smart, zoom.wheel
        )));
    }
    Ok(Some(Zoom {
        min: zoom.min,
        max: zoom.max,
        smart: zoom.smart,
        wheel: zoom.wheel,
    }))
}

/// Whether an editor or a browser is inside a box that zooms (or is one): an editor's text is
/// measured and drawn at the size of the page's, which a zoom of what is inside it does not move, and
/// a browser's room is the engine's, which a zoom does not reach.
fn editor_in_zoom(nodes: &[Node]) -> bool {
    // For each node still open: how many of its children are yet to come, and whether it zooms.
    let mut open: Vec<(u32, bool)> = Vec::new();
    for node in nodes {
        while let Some(top) = open.last_mut() {
            if top.0 == 0 {
                open.pop();
            } else {
                top.0 -= 1;
                break;
            }
        }
        let zooms = node.style.zoom.is_some();
        if (node.meta.editor.is_some() || node.meta.browser.is_some())
            && (zooms || open.iter().any(|(_, zooms)| *zooms))
        {
            return true;
        }
        open.push((node.children, zooms));
    }
    false
}

fn style_out(
    style: &wit::Style,
    limits: &ModuleLimits,
    lists: &mut Lists<'_>,
) -> Result<Style, Fault> {
    Ok(Style {
        display: match style.display {
            wit::Display::Flex => Display::Flex,
            wit::Display::Grid => Display::Grid,
            wit::Display::None => Display::None,
        },
        direction: match style.direction {
            wit::Direction::Row => Direction::Row,
            wit::Direction::Column => Direction::Column,
        },
        wrap: style.wrap,
        absolute: style.absolute,
        overlay: style.overlay,
        anchor: style.anchor.map(|anchor| Anchor {
            to: Id::new(anchor.to),
            side: side_out(anchor.side),
            align: align_out(anchor.align),
            gap: pt(anchor.gap),
        }),
        inset: [
            opt_pt(style.inset.top),
            opt_pt(style.inset.right),
            opt_pt(style.inset.bottom),
            opt_pt(style.inset.left),
        ],
        width: length_out(&style.width),
        height: length_out(&style.height),
        min_width: length_out(&style.min_width),
        min_height: length_out(&style.min_height),
        max_width: length_out(&style.max_width),
        max_height: length_out(&style.max_height),
        padding: edges_out(&style.padding),
        margin: edges_out(&style.margin),
        gap: (pt(style.gap_x), pt(style.gap_y)),
        grow: share(style.grow),
        shrink: style.shrink.map(share),
        items: style.items.map(|items| match items {
            wit::Items::Start => Items::Start,
            wit::Items::Center => Items::Center,
            wit::Items::End => Items::End,
            wit::Items::Stretch => Items::Stretch,
            wit::Items::Baseline => Items::Baseline,
        }),
        justify: style.justify.map(|justify| match justify {
            wit::Justify::Start => Justify::Start,
            wit::Justify::Center => Justify::Center,
            wit::Justify::End => Justify::End,
            wit::Justify::Between => Justify::Between,
        }),
        columns: lists.tracks(&style.columns, limits.tracks)?,
        rows: lists.tracks(&style.rows, limits.tracks)?,
        // A span past the tracks a grid may have would make the layout build an implicit grid
        // that wide, on the application's thread and outside the module's time.
        column_span: style
            .column_span
            .min(u16::try_from(limits.tracks).unwrap_or(u16::MAX)),
        overflow: match style.overflow {
            wit::Overflow::Visible => Overflow::Visible,
            wit::Overflow::Hidden => Overflow::Hidden,
            wit::Overflow::Scroll => Overflow::Scroll,
        },
        // How far a box is scrolled is the application's: put in when it lays the page out.
        scroll: (0.0, 0.0),
        zoom: zoom_out(style)?,
        // So is the scale of a box that zooms.
        zoomed: None,
        fill: style.fill.as_ref().map(color_out),
        gradient: style.gradient.as_ref().map(|gradient| Gradient {
            angle: angle_out(gradient.angle),
            from: color_out(&gradient.start),
            to: color_out(&gradient.end),
        }),
        border: style.border.as_ref().map(|border| Border {
            width: share(border.width),
            color: color_out(&border.color),
        }),
        radii: [
            share(style.radii.top_left),
            share(style.radii.top_right),
            share(style.radii.bottom_right),
            share(style.radii.bottom_left),
        ],
        shadow: style.shadow.as_ref().map(shadow_out),
        outline: style.outline.as_ref().map(|outline| Ring {
            width: share(outline.width),
            color: color_out(&outline.color),
            offset: pt(outline.offset),
        }),
        // Not a share of an element that is not one: all of it shows.
        opacity: Some(unit(style.opacity, 1.0)).filter(|opacity| *opacity < 1.0),
        turn: if style.turn.is_finite() {
            style.turn
        } else {
            0.0
        },
        scale: style
            .scale
            .filter(|scale| scale.is_finite())
            .map(|scale| scale.max(0.0)),
        text: text_style_out(&style.text),
        truncate: match style.truncate {
            wit::TextTruncate::None => Truncate::No,
            wit::TextTruncate::Ellipsis => Truncate::Ellipsis,
            wit::TextTruncate::Fade => Truncate::Fade,
        },
        fade: style
            .fade
            .filter(|points| points.is_finite() && *points > 0.0),
    })
}

fn kind_out(
    content: &wit::Content,
    limits: &ModuleLimits,
    lists: &mut Lists<'_>,
) -> Result<Kind, Fault> {
    Ok(match content {
        wit::Content::Box => Kind::Box,
        wit::Content::Text(part) => {
            Kind::Text(lists.words(part, limits.text, "a line of text")?.to_owned())
        }
        wit::Content::Spark(spark) => Kind::Spark(Spark {
            values: lists.values(&spark.values, limits.values)?,
            color: color_out(&spark.color),
            peak: spark.peak.map(pt),
        }),
        wit::Content::Image(image) => Kind::Image(Image {
            src: lists
                .words(&image.src, limits.text, "an image path")?
                .to_owned(),
            fit: match image.fit {
                wit::Fit::Contain => Fit::Contain,
                wit::Fit::Cover => Fit::Cover,
            },
            tint: image.tint.as_ref().map(color_out),
            page: image.page.max(1),
        }),
        wit::Content::Rich(part) => {
            let spans = lists.items(lists.spans, part, limits.parts, "a text of many looks")?;
            let mut out = Vec::with_capacity(spans.len());
            for span in spans {
                out.push(span_out(span, limits, lists)?);
            }
            Kind::Rich(out)
        }
        wit::Content::Canvas(part) => {
            let paths = lists.items(lists.paths, part, limits.parts, "a canvas")?;
            let mut out = Vec::with_capacity(paths.len());
            for path in paths {
                let segments =
                    lists.items(lists.segments, &path.segments, limits.values, "a path")?;
                let fill = path
                    .fill
                    .as_ref()
                    .map(|brush| brush_out(brush, lists))
                    .transpose()?;
                let stroke = path
                    .stroke
                    .as_ref()
                    .map(|stroke| stroke_out(stroke, lists))
                    .transpose()?;
                out.push(Path {
                    segments: segments.iter().map(segment_out).collect(),
                    fill,
                    stroke,
                    crisp: path.crisp,
                    blend: match path.blend {
                        wit::Blend::Normal => Blend::Normal,
                        wit::Blend::Add => Blend::Add,
                        wit::Blend::Screen => Blend::Screen,
                        wit::Blend::Multiply => Blend::Multiply,
                    },
                    shadow: path.shadow.as_ref().map(shadow_out),
                    transform: path.transform.as_ref().map_or(Matrix::IDENTITY, |t| {
                        Matrix::from_parts(
                            (pt(t.scale_x), pt(t.scale_y)),
                            pt(t.rotate),
                            (pt(t.translate_x), pt(t.translate_y)),
                            Point::new(pt(t.origin.x), pt(t.origin.y)),
                        )
                    }),
                });
            }
            Kind::Canvas(out)
        }
    })
}

fn span_out(span: &wit::Span, limits: &ModuleLimits, lists: &mut Lists<'_>) -> Result<Span, Fault> {
    Ok(Span {
        text: lists
            .words(&span.text, limits.text, "a part of a text")?
            .to_owned(),
        color: span.color.as_ref().map(color_out),
        // Weights in fifties, as an element's are: each opens a font on the application's thread.
        weight: span
            .weight
            .map(|weight| (weight.clamp(100, 900) + 25) / 50 * 50),
        italic: span.italic,
        underline: span.underline,
        strike: span.strike,
        family: span.family.map(family_out),
        background: span.background.as_ref().map(color_out),
        link: span.link.map(Id::new),
    })
}

fn shadow_out(shadow: &wit::Shadow) -> Shadow {
    Shadow {
        dx: pt(shadow.dx),
        dy: pt(shadow.dy),
        blur: share(shadow.blur),
        color: color_out(&shadow.color),
    }
}

/// The most stops a gradient has and the most lengths a dash list has: a path that says more is not a
/// page.
const MOST_STOPS: usize = 16;
const MOST_DASH: usize = 16;

/// A point of a gradient: a number of it that is not one is kept as it is, for a gradient that has such
/// a point is its last stop's colour all over; any other is as [`pt`] has it.
fn gradient_point(point: &wit::Point) -> Point {
    let keep = |value: f32| {
        if value.is_finite() {
            pt(value)
        } else {
            f32::NAN
        }
    };
    Point::new(keep(point.x), keep(point.y))
}

fn brush_out(brush: &wit::Brush, lists: &mut Lists<'_>) -> Result<Brush, Fault> {
    let at = gradient_point;
    let mut stops = |part: &wit::Slice| -> Result<Vec<Stop>, Fault> {
        let stops = lists.items(lists.stops, part, MOST_STOPS, "a gradient")?;
        Ok(stops
            .iter()
            .map(|stop| Stop {
                offset: unit(stop.offset, 0.0),
                color: color_out(&stop.color),
            })
            .collect())
    };
    Ok(match brush {
        wit::Brush::Color(color) => Brush::Color(color_out(color)),
        wit::Brush::Linear(line) => Brush::Linear {
            from: at(&line.start),
            to: at(&line.end),
            stops: stops(&line.stops)?,
        },
        wit::Brush::Radial(ring) => Brush::Radial {
            center: at(&ring.center),
            radius: share(ring.radius),
            stops: stops(&ring.stops)?,
        },
    })
}

fn stroke_out(stroke: &wit::Stroke, lists: &mut Lists<'_>) -> Result<Stroke, Fault> {
    let dash = lists.items(lists.numbers, &stroke.dash, MOST_DASH, "a dash")?;
    // A length that is not a number makes the line one with no gaps, not one with a gap of nothing.
    let dash = if dash.iter().all(|length| length.is_finite()) {
        dash.iter().map(|length| pt(*length)).collect()
    } else {
        Vec::new()
    };
    Ok(Stroke {
        width: share(stroke.width),
        brush: brush_out(&stroke.brush, lists)?,
        dash,
        dash_offset: pt(stroke.dash_offset),
        cap: match stroke.cap {
            wit::Cap::Round => Cap::Round,
            wit::Cap::Butt => Cap::Butt,
            wit::Cap::Square => Cap::Square,
        },
        join: match stroke.join {
            wit::Join::Round => Join::Round,
            wit::Join::Miter => Join::Miter,
            wit::Join::Bevel => Join::Bevel,
        },
    })
}

fn segment_out(segment: &wit::Segment) -> Segment {
    let at = |point: &wit::Point| Point::new(pt(point.x), pt(point.y));
    match segment {
        wit::Segment::MoveTo(point) => Segment::Move(at(point)),
        wit::Segment::LineTo(point) => Segment::Line(at(point)),
        wit::Segment::QuadTo(quad) => Segment::Quad {
            control: at(&quad.control),
            to: at(&quad.to),
        },
        wit::Segment::CubicTo(cubic) => Segment::Cubic {
            a: at(&cubic.a),
            b: at(&cubic.b),
            to: at(&cubic.to),
        },
        wit::Segment::Close => Segment::Close,
    }
}

fn accessible_role_out(role: wit::AccessibleRole) -> AccessibleRole {
    match role {
        wit::AccessibleRole::Button => AccessibleRole::Button,
        wit::AccessibleRole::Text => AccessibleRole::Text,
        wit::AccessibleRole::Link => AccessibleRole::Link,
        wit::AccessibleRole::Checkbox => AccessibleRole::Checkbox,
        wit::AccessibleRole::Switch => AccessibleRole::Switch,
        wit::AccessibleRole::Radio => AccessibleRole::Radio,
        wit::AccessibleRole::Tab => AccessibleRole::Tab,
        wit::AccessibleRole::MenuItem => AccessibleRole::MenuItem,
        // A heading is of a level from 1 to 6, as a style sheet's.
        wit::AccessibleRole::Heading(level) => AccessibleRole::Heading(level.clamp(1, 6)),
        wit::AccessibleRole::Image => AccessibleRole::Image,
        wit::AccessibleRole::Progress => AccessibleRole::Progress,
        wit::AccessibleRole::Slider => AccessibleRole::Slider,
        wit::AccessibleRole::None => AccessibleRole::None,
        wit::AccessibleRole::Dialog => AccessibleRole::Dialog,
        wit::AccessibleRole::AlertDialog => AccessibleRole::AlertDialog,
        wit::AccessibleRole::Group => AccessibleRole::Group,
        wit::AccessibleRole::List => AccessibleRole::List,
        wit::AccessibleRole::ListItem => AccessibleRole::ListItem,
        wit::AccessibleRole::ListBox => AccessibleRole::ListBox,
        wit::AccessibleRole::Option => AccessibleRole::ListOption,
        wit::AccessibleRole::Table => AccessibleRole::Table,
        wit::AccessibleRole::Row => AccessibleRole::Row,
        wit::AccessibleRole::Cell => AccessibleRole::Cell,
        wit::AccessibleRole::ColumnHeader => AccessibleRole::ColumnHeader,
        wit::AccessibleRole::Tree => AccessibleRole::Tree,
        wit::AccessibleRole::TreeItem => AccessibleRole::TreeItem,
        wit::AccessibleRole::TabList => AccessibleRole::TabList,
        wit::AccessibleRole::Status => AccessibleRole::Status,
        wit::AccessibleRole::Alert => AccessibleRole::Alert,
    }
}

fn key_out(key: wit::Key) -> Key {
    match key {
        wit::Key::Up => Key::Up,
        wit::Key::Down => Key::Down,
        wit::Key::Left => Key::Left,
        wit::Key::Right => Key::Right,
        wit::Key::PageUp => Key::PageUp,
        wit::Key::PageDown => Key::PageDown,
        wit::Key::Home => Key::Home,
        wit::Key::End => Key::End,
        wit::Key::Enter => Key::Enter,
        wit::Key::Escape => Key::Escape,
        wit::Key::Tab => Key::Tab,
        wit::Key::Backspace => Key::Backspace,
        wit::Key::Delete => Key::Delete,
        // A function key past the twentieth is no key a keyboard has: the twentieth.
        wit::Key::Function(n) => Key::Function(n.clamp(1, 20)),
        wit::Key::Character(c) => Key::Character(c),
        wit::Key::Dead(c) => Key::Dead(c),
    }
}

fn shortcut_out(keys: &wit::Shortcut) -> Shortcut {
    Shortcut {
        key: key_out(keys.key),
        mods: Mods {
            shift: keys.mods.shift,
            control: keys.mods.control,
            alt: keys.mods.alt,
            command: keys.mods.command,
        },
    }
}

fn commands_out(
    part: &wit::Slice,
    limits: &ModuleLimits,
    lists: &mut Lists<'_>,
) -> Result<Vec<Command>, Fault> {
    let commands = lists.items(
        lists.commands,
        part,
        limits.parts,
        "the commands of an element",
    )?;
    let mut out = Vec::with_capacity(commands.len());
    for command in commands {
        // A command's keys are held to the limit an element's commands are held to.
        if command.keys.len() > limits.parts {
            return Err(Fault::Malformed(format!(
                "a command with {} sets of keys (at most {})",
                command.keys.len(),
                limits.parts
            )));
        }
        out.push(Command {
            id: Id::new(command.id),
            title: lists
                .words(&command.title, limits.text, "a command's title")?
                .to_owned(),
            keys: command.keys.iter().map(shortcut_out).collect(),
            enabled: command.enabled,
        });
    }
    Ok(out)
}

/// The longest a move may take, seconds: a page asks for a change to be seen, not for the
/// application to keep drawing it.
const MOTION_SECONDS: f32 = 2.0;

/// A time of a move, held to what a move may take (one that is not a number is none).
fn seconds_out(seconds: f32) -> f32 {
    if seconds.is_finite() {
        seconds.clamp(0.0, MOTION_SECONDS)
    } else {
        0.0
    }
}

fn shift_out(shift: wit::Shift) -> Shift {
    let finite = |value: f32| if value.is_finite() { value } else { 0.0 };
    Shift {
        opacity: finite(shift.opacity).clamp(0.0, 1.0),
        dx: finite(shift.dx),
        dy: finite(shift.dy),
        rotate: finite(shift.rotate),
        // How many times as large: not a number, or less than nothing, is the size it is.
        scale: if shift.scale.is_finite() {
            shift.scale.max(0.0)
        } else {
            1.0
        },
        seconds: seconds_out(shift.seconds),
    }
}

/// A cycle, or none where its seconds are not a time more than 0. Where it fades it takes at least
/// [`Cycle::FASTEST_FADE`] for a turn, and its ease is one a cycle has.
fn cycle_out(cycle: wit::Cycle) -> Option<Cycle> {
    if !(cycle.seconds.is_finite() && cycle.seconds > 0.0) {
        return None;
    }
    let finite = |value: f32| if value.is_finite() { value } else { 0.0 };
    let base = Cycle::new(cycle.seconds)
        .ease(match cycle.ease {
            wit::Ease::Linear => Ease::Linear,
            wit::Ease::Out => Ease::Out,
            wit::Ease::InOut | wit::Ease::Spring => Ease::InOut,
        })
        .fade(if cycle.opacity.is_finite() {
            cycle.opacity
        } else {
            1.0
        })
        .by(finite(cycle.dx), finite(cycle.dy))
        .turned(finite(cycle.rotate))
        .scaled(if cycle.scale.is_finite() {
            cycle.scale.max(0.0)
        } else {
            1.0
        });
    Some(if cycle.alternate { base } else { base.once() })
}

/// A number for the set a page says (a list's folder): the same words are the same number.
fn set_token(words: &str) -> u64 {
    use std::hash::{DefaultHasher, Hash, Hasher};
    let mut hasher = DefaultHasher::new();
    words.hash(&mut hasher);
    hasher.finish()
}

fn motion_out(
    motion: &wit::Motion,
    limits: &ModuleLimits,
    lists: &mut Lists<'_>,
) -> Result<Motion, Fault> {
    Ok(Motion {
        seconds: seconds_out(motion.seconds),
        ease: match motion.ease {
            wit::Ease::Linear => Ease::Linear,
            wit::Ease::Out => Ease::Out,
            wit::Ease::InOut => Ease::InOut,
            wit::Ease::Spring => Ease::Spring,
        },
        bounce: if motion.bounce.is_finite() {
            motion.bounce.clamp(0.0, 0.9)
        } else {
            0.0
        },
        color: motion.color,
        opacity: motion.opacity,
        size: motion.size,
        place: motion.place,
        rounded: motion.rounded,
        border: motion.border,
        shadow: motion.shadow,
        padding: motion.padding,
        text_size: motion.text_size,
        auto_size: motion.auto_size,
        transform: motion.transform,
        cycle: motion.cycle.and_then(cycle_out),
        enter: motion.enter.map(shift_out),
        exit: motion.exit.map(shift_out),
        // A turn of no time, of less, or of no number of seconds is no turning.
        spin: motion
            .spin
            .filter(|seconds| seconds.is_finite() && *seconds > 0.0),
        set: motion
            .set
            .as_ref()
            .map(|part| lists.words(part, limits.text, "a set").map(set_token))
            .transpose()?,
    })
}

fn node_out(node: &wit::Node, limits: &ModuleLimits, lists: &mut Lists<'_>) -> Result<Node, Fault> {
    Ok(Node {
        style: style_out(&node.style, limits, lists)?,
        kind: kind_out(&node.content, limits, lists)?,
        meta: Meta {
            id: node.id.map(Id::new),
            pressable: node.pressable,
            focusable: node.focusable,
            field: node.field.map(|kind| match kind {
                wit::FieldKind::Line => FieldKind::Line,
                wit::FieldKind::Lines => FieldKind::Lines,
                wit::FieldKind::Secret => FieldKind::Secret,
            }),
            field_rows: node.field_rows,
            editor: node
                .editor
                .map(|index| {
                    let options = lists.editor(index)?;
                    editor_options_out(options, limits, lists).map(Box::new)
                })
                .transpose()?,
            browser: node
                .browser
                .map(|index| {
                    let options = lists.browser(index)?;
                    browser_options_out(options, limits, lists).map(Box::new)
                })
                .transpose()?,
            label: node
                .label
                .as_ref()
                .map(|part| lists.words(part, limits.text, "a label").map(str::to_owned))
                .transpose()?,
            zone: node.zone.map(Id::new),
            scroll_link: node.scroll_link.map(|link| ScrollLink {
                name: Id::new(link.name),
                axis: match link.axis {
                    wit::ScrollLinkAxis::Y => LinkAxis::Y,
                    wit::ScrollLinkAxis::X => LinkAxis::X,
                    wit::ScrollLinkAxis::Both => LinkAxis::Both,
                },
            }),
            scrollbar_width: match node.scrollbar_width {
                wit::ScrollbarWidth::Auto => ScrollbarWidth::Auto,
                wit::ScrollbarWidth::None => ScrollbarWidth::None,
            },
            scroll_fade: if node.scroll_fade.is_finite() && node.scroll_fade > 0.0 {
                node.scroll_fade
            } else {
                0.0
            },
            motion: node
                .motion
                .as_ref()
                .map(|motion| motion_out(motion, limits, lists))
                .transpose()?,
            tip: node
                .tip
                .as_ref()
                .map(|tip| -> Result<Tip, Fault> {
                    Ok(Tip {
                        words: lists.words(&tip.words, limits.text, "a tip")?.to_owned(),
                        keys: tip
                            .keys
                            .as_ref()
                            .map(|keys| lists.words(keys, limits.text, "a tip").map(str::to_owned))
                            .transpose()?,
                    })
                })
                .transpose()?,
            role: node.role.map(accessible_role_out),
            layer: node.layer,
            fallback: node
                .fallback_name
                .as_ref()
                .map(|part| {
                    lists
                        .words(part, limits.text, "a fallback name")
                        .map(str::to_owned)
                })
                .transpose()?,
            role_description: node
                .role_description
                .as_ref()
                .map(|part| {
                    lists
                        .words(part, limits.text, "a role description")
                        .map(str::to_owned)
                })
                .transpose()?,
            description: node
                .description
                .as_ref()
                .map(|part| {
                    lists
                        .words(part, limits.text, "a description")
                        .map(str::to_owned)
                })
                .transpose()?,
            state: State {
                checked: node.state.checked,
                selected: node.state.selected,
                expanded: node.state.expanded,
                disabled: node.state.disabled,
                mixed: node.state.mixed,
                level: node.state.level,
                setsize: node.state.setsize,
                posinset: node.state.posinset,
                rowcount: node.state.rowcount,
                colcount: node.state.colcount,
                rowindex: node.state.rowindex,
                colindex: node.state.colindex,
                sort: node.state.sort.map(|order| match order {
                    wit::SortOrder::Ascending => Sort::Ascending,
                    wit::SortOrder::Descending => Sort::Descending,
                }),
                value: node
                    .state
                    .value
                    .as_ref()
                    .map(|part| lists.words(part, limits.text, "a value").map(str::to_owned))
                    .transpose()?,
            },
            commands: commands_out(&node.commands, limits, lists)?,
            focused: node.focused,
            draggable: node.draggable,
            drop_target: node.drop_target,
            carry: node
                .carry
                .as_ref()
                .map(|carry| carry_out(carry, limits, lists))
                .transpose()?,
            selectable: node.selectable,
            copy_between: node
                .copy_between
                .as_ref()
                .map(|part| {
                    lists
                        .words(part, limits.text, "a separator")
                        .map(str::to_owned)
                })
                .transpose()?,
            list: node.list,
            row: node
                .row
                .as_ref()
                .map(|row| -> Result<ListRow, Fault> {
                    Ok(ListRow {
                        index: row.index,
                        key: lists
                            .words(&row.key, limits.text, "a row's key")?
                            .to_owned(),
                        words: row
                            .words
                            .as_ref()
                            .map(|part| {
                                lists
                                    .words(part, limits.text, "a row's words")
                                    .map(str::to_owned)
                            })
                            .transpose()?,
                    })
                })
                .transpose()?,
        },
        children: node.children,
    })
}

/// What a drag out of the view takes, as the page said it: a payload of one line with no control
/// character, within 64 KiB, and an address only of the kind a `link` may be. A page that says more
/// is not a page: what leaves the view by a drag is the person's own act (as a `copy`), and a
/// terminal pane is handed it as it is (`pencere_wire::carry`).
fn carry_out(
    carry: &wit::Carry,
    limits: &ModuleLimits,
    lists: &mut Lists<'_>,
) -> Result<Carry, Fault> {
    let (part, text) = match &carry.payload {
        wit::CarryPayload::Text(part) => (part, true),
        wit::CarryPayload::Path(part) => (part, false),
    };
    let words = lists.words(part, limits.text, "a carry")?.to_owned();
    if !pencere_wire::carry::is_carriable(&words) {
        return Err(Fault::Malformed(format!(
            "a carry of {} bytes that is not one line of at most {} bytes with no control character",
            words.len(),
            pencere_wire::carry::MAX_CARRY
        )));
    }
    let url = carry
        .url
        .as_ref()
        .map(|part| {
            lists
                .words(part, limits.text, "a carry's address")
                .map(str::to_owned)
        })
        .transpose()?;
    if let Some(url) = &url
        && !pencere_wire::carry::is_carriable_url(url)
    {
        return Err(Fault::Malformed(
            "the address of a carry is an http or https address of printable ASCII without spaces, at most 8192 bytes"
                .to_owned(),
        ));
    }
    let files = lists
        .items(
            lists.carry_files,
            &carry.files,
            pencere_wire::carry::MAX_FILES,
            "a carry's files",
        )?
        .iter()
        .map(|file| {
            let name = lists
                .words(&file.name, pencere_wire::carry::MAX_NAME, "a carried file's name")?
                .to_owned();
            if !pencere_wire::carry::is_carriable_name(&name) {
                return Err(Fault::Malformed(format!(
                    "the name of a carried file of {} bytes that is not one line of at most {} bytes with no control character",
                    name.len(),
                    pencere_wire::carry::MAX_NAME
                )));
            }
            let media_type = file
                .type_
                .as_ref()
                .map(|part| {
                    lists
                        .words(part, pencere_wire::carry::MAX_NAME, "a carried file's type")
                        .map(str::to_owned)
                })
                .transpose()?;
            if let Some(media_type) = &media_type
                && !pencere_wire::carry::is_carriable_type(media_type)
            {
                return Err(Fault::Malformed(
                    "the type of a carried file is one line of at most 255 bytes with no control character"
                        .to_owned(),
                ));
            }
            // A folder has neither a size nor a type to say: its bytes are the program's, and a
            // page that gives it some is not one.
            if file.folder && (file.size != 0 || media_type.is_some()) {
                return Err(Fault::Malformed(
                    "a carried folder has no size and no type".to_owned(),
                ));
            }
            Ok(CarryFile {
                name,
                size: file.size,
                media_type,
                folder: file.folder,
            })
        })
        .collect::<Result<Vec<_>, Fault>>()?;
    Ok(Carry {
        payload: if text {
            Payload::Text(words)
        } else {
            Payload::Path(words)
        },
        url,
        files,
        lends: carry.lends,
    })
}

/// The tree a module handed out, if it is one within the limits (and the rules of its editors'
/// indent are regular expressions: `patterns` are those known to be).
fn frame_out(
    frame: wit::Frame,
    limits: &ModuleLimits,
    patterns: &mut Patterns,
) -> Result<Frame, Fault> {
    if frame.nodes.len() > limits.nodes {
        return Err(Fault::Malformed(format!(
            "a page of {} elements (at most {})",
            frame.nodes.len(),
            limits.nodes
        )));
    }
    let mut lists = Lists::new(&frame, limits.frame_bytes)?;
    // Room for every element at once. A list that is collected from results does not know how long
    // it will be and grows by doubling: on every frame it asked for twice the page in blocks that
    // big, which a system keeps for a while after they are let go.
    let mut nodes = Vec::with_capacity(frame.nodes.len());
    for node in &frame.nodes {
        nodes.push(node_out(node, limits, &mut lists)?);
    }
    if editor_in_zoom(&nodes) {
        return Err(Fault::Malformed(
            "an editor or a browser inside a box that zooms (or one that zooms): a zoom does not reach an editor's text or a browser's page"
                .to_owned(),
        ));
    }
    patterns.check(
        nodes
            .iter()
            .filter_map(|node| node.meta.editor.as_deref())
            .map(|options| &options.indent),
    )?;
    // A key that is a command of the page (done wherever the keyboard is, before the editor's own) and
    // is also a key the page gave an editor is two meanings for one key, said where the page wrote
    // them: no silent precedence.
    let commands: Vec<&Command> = nodes
        .iter()
        .flat_map(|node| node.meta.commands.iter())
        .filter(|command| command.enabled)
        .collect();
    for options in nodes.iter().filter_map(|node| node.meta.editor.as_deref()) {
        // Only the first key of a chord: a key that is a command of the page alone is the page's to do,
        // and a library's own commands for a moment (a popup's) are among them.
        for binding in options
            .keymap
            .iter()
            .filter(|binding| binding.keys.len() > 1)
        {
            let first = binding.keys.first();
            if let Some(command) = commands
                .iter()
                .find(|command| command.keys.iter().any(|keys| Some(keys) == first))
            {
                return Err(Fault::Malformed(format!(
                    "the keys of the page's command \"{}\" are also a key of an editor's keymap",
                    command.title
                )));
            }
        }
    }
    let root = Element::unfold(nodes, limits.depth)
        .map_err(|why: wire::Malformed| Fault::Malformed(why.to_string()))?;
    Ok(Frame {
        root,
        animating: frame.animating,
        // A time that is not one (NaN, an infinity) asks for nothing.
        wake_at: frame.wake_at.filter(|at| at.is_finite()),
        wake: wake_out(frame.wake, "a frame")?,
    })
}

/// When a page asks to be woken (`reply.wake`, `frame.wake`), as it is handed on: a number of
/// seconds from now, 0 or more. Anything else (below 0, not a number, infinite) is not what the page
/// could have meant, and what carries it is not a reply, or not a page.
fn wake_out(wake: Option<f64>, what: &str) -> Result<Option<f64>, Fault> {
    match wake {
        Some(seconds) if !(seconds.is_finite() && seconds >= 0.0) => Err(Fault::Malformed(
            format!("{what} asks to be woken in {seconds} seconds (a number, 0 or more)"),
        )),
        // -0 is 0. Not by `max(0.0)`: which of two equal zeros it gives is the machine's choice
        // (x86_64 keeps -0).
        wake => Ok(wake.map(|seconds| if seconds == 0.0 { 0.0 } else { seconds })),
    }
}

/// What a page asks to open, held to what the wire carries of such a thing (`pencere_wire::take`: an
/// address by the rule of a web page's `link`, §9.7, an absolute path of at most 4096 bytes with no
/// control character, a column only with a line). What is not that is dropped, and the page is neither
/// closed for it nor told; so is a file or a folder asked for outside, which is the program's to open.
fn open_out(open: wit::Open) -> Option<Open> {
    let (target, take) = match open.target {
        wit::OpenTarget::Url(url) => (OpenTarget::Url(url.clone()), Take::Url(url)),
        wit::OpenTarget::File(wit::OpenFile { path, line, column }) => (
            OpenTarget::File {
                path: path.clone(),
                line,
                column,
            },
            Take::File { path, line, column },
        ),
        wit::OpenTarget::Folder(path) => (OpenTarget::Folder(path.clone()), Take::Folder(path)),
    };
    let outside = open.outside;
    (take.is_valid() && (!outside || matches!(target, OpenTarget::Url(_))))
        .then_some(Open { target, outside })
}

/// A text of a reply, held to `most` bytes.
fn reply_text(text: String, most: usize) -> Result<String, Fault> {
    if text.len() > most {
        Err(Fault::Malformed(format!(
            "a text of {} bytes in a reply",
            text.len()
        )))
    } else {
        Ok(text)
    }
}

fn reply_out(reply: wit::Reply, limits: &ModuleLimits) -> Result<Reply, Fault> {
    reply_copying(reply, limits, limits.text.saturating_mul(16))
}

/// [`reply_out`], where what the reply copies may be `copy_most` bytes.
fn reply_copying(
    reply: wit::Reply,
    limits: &ModuleLimits,
    copy_most: usize,
) -> Result<Reply, Fault> {
    let text = |text: String| reply_text(text, limits.text.saturating_mul(16));
    let menu = match reply.menu {
        None => None,
        Some(menu) => {
            if menu.entries.len() > limits.menu {
                return Err(Fault::Malformed(format!(
                    "a menu of {} entries (at most {})",
                    menu.entries.len(),
                    limits.menu
                )));
            }
            let mut titles = Lists::titles(&menu.titles, limits.frame_bytes)?;
            let mut entries = Vec::with_capacity(menu.entries.len());
            for entry in &menu.entries {
                entries.push(match entry {
                    wit::MenuEntry::Separator => MenuEntry::Separator,
                    wit::MenuEntry::Item(item) => MenuEntry::Item {
                        title: titles
                            .words(&item.title, limits.text, "a menu title")?
                            .to_owned(),
                        keys: item.keys.as_ref().map(shortcut_out),
                        enabled: item.enabled,
                    },
                    wit::MenuEntry::Paste(paste) => MenuEntry::Paste {
                        // The words are the kit's: a page cannot label what pastes as something else.
                        title: "Paste".to_owned(),
                        enabled: paste.enabled,
                        editor: Id::new(paste.editor),
                    },
                });
            }
            Some(Menu {
                at: Point::new(pt(menu.at.x), pt(menu.at.y)),
                entries,
                serial: menu.serial,
            })
        }
    };
    // As many texts as a page may have fields of (one for each element it may have), each
    // within what a text in a reply may be.
    if reply.fill.len() > limits.nodes {
        return Err(Fault::Malformed(format!(
            "texts for {} fields in a reply (at most {})",
            reply.fill.len(),
            limits.nodes
        )));
    }
    let fill = reply
        .fill
        .into_iter()
        .map(|said| {
            let fill = Fill {
                text: said.text.map(text).transpose()?,
                select: said
                    .select
                    .map(|range| range.from as usize..range.to as usize),
            };
            Ok((Id::new(said.field), fill))
        })
        .collect::<Result<Vec<_>, Fault>>()?;
    let mut diagnostics = Vec::new();
    let haptic = reply
        .haptic
        .map(|ask| haptic_out(ask, &mut diagnostics))
        .transpose()?
        .flatten();
    let sound = sound_out(reply.sound, &mut diagnostics)?;
    Ok(Reply {
        redraw: reply.redraw,
        close: reply.close,
        menu,
        keyboard: reply.keyboard.map(|keyboard| match keyboard {
            wit::Keyboard::Page => Keyboard::Page,
            wit::Keyboard::Field(id) => Keyboard::Field(Id::new(id)),
        }),
        fill,
        copy: reply
            .copy
            .map(|copy| reply_text(copy, copy_most))
            .transpose()?,
        copy_files: reply.copy_files.map(copy_files_out).transpose()?,
        editor: editor_asks_out(reply.editor, limits)?,
        browser: browser_asks_out(reply.browser)?,
        open: reply.open.and_then(open_out),
        wake: wake_out(reply.wake, "a reply")?,
        // A number of points more than the host's text: the host holds it within what it draws.
        text_size: reply.text_size,
        clear_selection: reply.clear_selection,
        haptic,
        sound,
        diagnostics,
        panel: reply
            .panel
            .map(|panel| -> Result<Panel, Fault> {
                Ok(match panel {
                    wit::Panel::Pick(pick) => Panel::Pick {
                        multiple: pick.multiple,
                    },
                    wit::Panel::Save(save) => Panel::Save {
                        name: text(save.name)?,
                        media_type: save.type_.map(text).transpose()?,
                    },
                    wit::Panel::Paste(paste) => Panel::Paste {
                        moving: paste.moving,
                    },
                })
            })
            .transpose()?,
        cursor: match reply.cursor {
            wit::Cursor::Arrow => Cursor::Arrow,
            wit::Cursor::Pointer => Cursor::Pointer,
            wit::Cursor::Text => Cursor::Text,
            wit::Cursor::ResizeHorizontal => Cursor::ResizeHorizontal,
            wit::Cursor::ResizeVertical => Cursor::ResizeVertical,
            wit::Cursor::NotAllowed => Cursor::NotAllowed,
            wit::Cursor::Grab => Cursor::Grab,
            wit::Cursor::Grabbing => Cursor::Grabbing,
            wit::Cursor::Crosshair => Cursor::Crosshair,
        },
    })
}

/// What a page asks of the vibration of its view, as the host is given it: the kit's own pattern
/// for a name (as the kit made it, or with its strongest moment as strong as the page said), the
/// pattern of the page's own, or the end of what plays. A name the kit has no pattern for is the page author's to be told, in `diagnostics`, and
/// the reply goes on without it; a pattern with nothing in it plays nothing, which is to end what
/// plays.
fn haptic_out(ask: wit::HapticAsk, diagnostics: &mut Vec<String>) -> Result<Option<Haptic>, Fault> {
    Ok(match ask {
        wit::HapticAsk::Stop => Some(Haptic::Stop),
        wit::HapticAsk::Named(named) => match haptic::preset(&named.name) {
            Some(pattern) => Some(Haptic::Play(match named.intensity {
                Some(peak) => pattern.with_peak(peak),
                None => pattern,
            })),
            None => {
                diagnostics.push(format!(
                    "haptic {:?} is not a pattern of the kit's (they are {})",
                    named.name,
                    haptic::NAMES.join(", ")
                ));
                None
            }
        },
        wit::HapticAsk::Pattern(own) => {
            let pattern = Pattern::new(own.events.iter().map(|event| haptic::Event {
                at: event.at,
                seconds: event.seconds,
                intensity: event.intensity,
                intensity_end: event.intensity_end,
                sharpness: event.sharpness,
                sharpness_end: event.sharpness_end,
            }))
            .map_err(|refusal| Fault::Malformed(format!("a haptic pattern: {refusal}")))?;
            Some(if pattern.is_empty() {
                Haptic::Stop
            } else {
                Haptic::Play(pattern)
            })
        }
    })
}

/// What a page asks of the sounds of its view, as the drive is given it: the asks in the order they
/// were made. A name the kit has no sound for is the page author's to be told, in `diagnostics`, and
/// the reply goes on without it; a file is the drive's to find and decode.
fn sound_out(
    asks: Vec<wit::SoundAsk>,
    diagnostics: &mut Vec<String>,
) -> Result<Vec<sound::Ask>, Fault> {
    if asks.len() > sound::MOST_ASKS {
        return Err(Fault::Malformed(format!(
            "a reply asks for at most {} sounds",
            sound::MOST_ASKS
        )));
    }
    let mut out = Vec::with_capacity(asks.len());
    for ask in asks {
        match ask {
            wit::SoundAsk::Stop => out.push(sound::Ask::Stop),
            wit::SoundAsk::Play(play) => {
                let (volume, pitch) = (play.volume, play.pitch);
                if !(0.0..=1.0).contains(&volume)
                    || !(sound::LOWEST_PITCH..=sound::HIGHEST_PITCH).contains(&pitch)
                {
                    return Err(Fault::Malformed(
                        "a sound's volume is from 0 to 1 and its pitch from 0.5 to 2".into(),
                    ));
                }
                let source = match play.source {
                    wit::SoundSource::Kit(name) if sound::is_name(&name) => {
                        sound::Source::Kit(name)
                    }
                    wit::SoundSource::Kit(name) => {
                        diagnostics.push(format!(
                            "sound {name:?} is not a sound of the kit's (they are {})",
                            sound::NAMES.join(", ")
                        ));
                        continue;
                    }
                    wit::SoundSource::File(path) => sound::Source::File(path),
                };
                out.push(sound::Ask::Play(Play {
                    source,
                    volume,
                    pitch,
                    samples: None,
                }));
            }
        }
    }
    Ok(out)
}

// --- What a page says of its editors -----------------------------------------------------

/// The rules of an editor's indent that a page says and that are regular expressions, each
/// compiled once, as the editor compiles it, when a frame first says it, and not again at each frame
/// after that says it too: a page says its options every frame. What is kept is what the last frame
/// said, and a frame says at most [`Patterns::MOST`] different ones: however many editors a page
/// has, and however it changes their rules, a frame compiles no more than that many.
///
/// The editor compiles the rules itself, in the same way, and nothing but the code makes the two
/// one; the sandbox does not depend on the editor (it reads the text of one through
/// `TextSnapshot`). What keeps them the same is a test: both take, and refuse, the same patterns.
#[derive(Default)]
pub(crate) struct Patterns {
    /// Those the last frame said, each a regular expression.
    known: HashSet<String>,
    /// How many it compiled, for the tests to count.
    #[cfg(test)]
    compiled: usize,
}

impl Patterns {
    /// The most different patterns the editors of one frame may say.
    const MOST: usize = 64;

    /// Whether the rules of a frame's editors (`rules`, each editor's) are regular expressions: a
    /// page that says one that is not fails, the words naming the option, as a page that names an
    /// option an editor has not; and so does one that says more different ones than a frame may.
    fn check<'a>(&mut self, rules: impl IntoIterator<Item = &'a IndentRules>) -> Result<(), Fault> {
        let mut said = HashSet::new();
        for rules in rules {
            for (name, pattern) in [("increase", &rules.increase), ("decrease", &rules.decrease)] {
                let Some(pattern) = pattern else {
                    continue;
                };
                if said.contains(pattern) {
                    continue;
                }
                if said.len() >= Self::MOST {
                    return Err(Fault::Malformed(format!(
                        "more than {} different rules of the indent of editors in a page",
                        Self::MOST
                    )));
                }
                if let Some(known) = self.known.take(pattern) {
                    said.insert(known);
                    continue;
                }
                regex::RegexBuilder::new(pattern)
                    .size_limit(limits::PATTERN_SIZE)
                    .build()
                    .map_err(|why| {
                        Fault::Malformed(format!(
                            "the indent.{name} of an editor, {pattern:?}, is not a regular \
                             expression (the syntax of Rust's regex): {why}"
                        ))
                    })?;
                #[cfg(test)]
                {
                    self.compiled += 1;
                }
                said.insert(pattern.clone());
            }
        }
        self.known = said;
        Ok(())
    }
}

/// The options of a browser, read: its profile is a part of the frame's text. The profile is a name
/// the host keeps a folder by, so one that is not a name is a page that fails, and so is a list of
/// keys longer than [`MOST_KEYS`].
fn browser_options_out(
    options: &wit::BrowserOptions,
    limits: &ModuleLimits,
    lists: &mut Lists<'_>,
) -> Result<BrowserOptions, Fault> {
    let profile = options
        .profile
        .as_ref()
        .map(|part| {
            lists
                .words(part, limits.text, "the profile of a browser")
                .map(str::to_owned)
        })
        .transpose()?;
    if let Some(profile) = &profile
        && !profile_allowed(profile)
    {
        return Err(Fault::Malformed(format!(
            "the profile of a browser is 1 to {PROFILE_CHARS} of a to z, 0 to 9 and -"
        )));
    }
    if options.keys.len() > MOST_KEYS {
        return Err(Fault::Malformed(format!(
            "a browser that keeps {} keys for the page (at most {MOST_KEYS})",
            options.keys.len()
        )));
    }
    Ok(BrowserOptions {
        profile,
        windows: match options.windows {
            wit::BrowserWindows::Here => BrowserWindows::Here,
            wit::BrowserWindows::Page => BrowserWindows::Page,
        },
        keys: options.keys.iter().map(shortcut_out).collect(),
    })
}

/// The options of an editor, read: its hint, its comments, its pairs and the rules of its indent
/// are parts of the frame's text; pairs are characters two by two (an odd last one is no pair).
fn editor_options_out(
    options: &wit::EditorOptions,
    limits: &ModuleLimits,
    lists: &mut Lists<'_>,
) -> Result<EditorOptions, Fault> {
    let mut words = |part: &Option<wit::Slice>, what: &str| -> Result<Option<String>, Fault> {
        part.as_ref()
            .map(|part| lists.words(part, limits.text, what).map(str::to_owned))
            .transpose()
    };
    let default = EditorOptions::default();
    let hint = words(&options.hint, "the hint of an editor")?;
    let line = words(&options.comment.line, "the line comment of an editor")?;
    let block = match &options.comment.block {
        None => None,
        Some(block) => {
            let open = words(&Some(block.open), "the block comment of an editor")?;
            let close = words(&Some(block.close), "the block comment of an editor")?;
            open.zip(close)
        }
    };
    let increase = words(&options.indent.increase, "the indent.increase of an editor")?;
    let decrease = words(&options.indent.decrease, "the indent.decrease of an editor")?;
    let pairs: Vec<char> = words(&options.pairs, "the pairs of an editor")?
        .unwrap_or_default()
        .chars()
        .collect();
    if pairs.len() > limits.parts.saturating_mul(2) {
        return Err(Fault::Malformed(format!(
            "an editor of {} pairs (at most {})",
            pairs.len() / 2,
            limits.parts
        )));
    }
    if options.gestures.len() > limits::BINDINGS
        || options.keymap.len() > limits::BINDINGS
        || options.widgets.len() > limits::BINDINGS
    {
        return Err(Fault::Malformed(format!(
            "an editor with more than {} gestures or keys",
            limits::BINDINGS
        )));
    }
    let gestures: Vec<(Gesture, Pressing)> = options
        .gestures
        .iter()
        .map(|binding| {
            (
                Gesture {
                    button: button_out(binding.button),
                    mods: mods_out(&binding.mods),
                    count: binding.count.clamp(1, 3),
                },
                match binding.pressing {
                    wit::Pressing::Place => Pressing::Place,
                    wit::Pressing::Extend => Pressing::Extend,
                    wit::Pressing::AddCaret => Pressing::AddCaret,
                    wit::Pressing::Column => Pressing::Column,
                    wit::Pressing::Word => Pressing::Word,
                    wit::Pressing::Line => Pressing::Line,
                    wit::Pressing::Target => Pressing::Target,
                    wit::Pressing::Nothing => Pressing::Nothing,
                    wit::Pressing::Context => Pressing::Context,
                },
            )
        })
        .collect();
    if gestures
        .iter()
        .any(|(_, pressing)| *pressing == Pressing::Target)
        && !options.events.target
    {
        return Err(Fault::Malformed(
            "a gesture that is the page's (\"target\") needs the editor's events to say \"target\""
                .into(),
        ));
    }
    let keymap = options
        .keymap
        .iter()
        .map(|binding| {
            if binding.keys.is_empty() || binding.keys.len() > limits::CHORD_KEYS {
                return Err(Fault::Malformed(format!(
                    "a chord of keys has one to {} keys",
                    limits::CHORD_KEYS
                )));
            }
            let keys = binding
                .keys
                .iter()
                .map(|words| {
                    Shortcut::parse(words)
                        .ok_or_else(|| Fault::Malformed(format!("\"{words}\" are not keys")))
                })
                .collect::<Result<Vec<_>, _>>()?;
            Ok(Keybinding {
                keys,
                action: binding.action.clone().map(key_action_out),
            })
        })
        .collect::<Result<Vec<_>, Fault>>()?;
    Ok(EditorOptions {
        wrap: options.wrap,
        tab_width: options.tab_width.clamp(1, 16),
        hard_tabs: options.hard_tabs,
        gutter: options.gutter,
        read_only: options.read_only,
        keys: match options.input {
            wit::EditorInput::Editor => Keys::Editor,
            wit::EditorInput::Page => Keys::Page,
        },
        hint,
        comment: CommentTokens { line, block },
        pairs: pairs
            .as_chunks::<2>()
            .0
            .iter()
            .map(|&[open, close]| (open, close))
            .collect(),
        indent: IndentRules { increase, decrease },
        folds: match options.folds {
            wit::EditorFolds::Page => Folds::Page,
            wit::EditorFolds::Indent => Folds::Indent,
        },
        line_height: options.line_height.unwrap_or(default.line_height),
        padding: options.padding.unwrap_or(default.padding),
        fade: options.fade.unwrap_or(default.fade),
        scroll_margin: options.scroll_margin.unwrap_or(default.scroll_margin),
        numbers: match options.numbers {
            wit::LineNumbers::Absolute => Numbers::Absolute,
            wit::LineNumbers::Relative => Numbers::Relative,
            wit::LineNumbers::Hidden => Numbers::Hidden,
        },
        whitespace: match options.whitespace {
            wit::EditorWhitespace::None => Whitespace::None,
            wit::EditorWhitespace::Boundary => Whitespace::Boundary,
            wit::EditorWhitespace::Selection => Whitespace::Selection,
            wit::EditorWhitespace::Trailing => Whitespace::Trailing,
            wit::EditorWhitespace::All => Whitespace::All,
        },
        indent_guides: options.indent_guides,
        matches: match options.matches {
            wit::EditorMatches::None => Matches::None,
            wit::EditorMatches::Selection => Matches::Selection,
            wit::EditorMatches::Word => Matches::Word,
        },
        current_line: match options.current_line {
            wit::LineHighlight::Text => LineHighlight::Text,
            wit::LineHighlight::Gutter => LineHighlight::Gutter,
            wit::LineHighlight::All => LineHighlight::All,
        },
        caret: Caret {
            shape: match options.caret.shape {
                wit::CaretShape::Bar => CaretShape::Bar,
                wit::CaretShape::Block => CaretShape::Block,
                wit::CaretShape::Underline => CaretShape::Underline,
            },
            height: match options.caret.height {
                wit::CaretHeight::Row => CaretHeight::Row,
                wit::CaretHeight::Text => CaretHeight::Text,
            },
            width: options.caret.width.unwrap_or(default.caret.width),
            color: tint_out(&options.caret.color),
            text: tint_out(&options.caret.text),
            radius: number_out(options.caret.radius, default.caret.radius),
            glow: number_out(options.caret.glow, default.caret.glow),
            blink: options.caret.blink.unwrap_or(default.caret.blink),
            blink_interval: number_out(options.caret.blink_interval, default.caret.blink_interval),
            blink_for: number_out(options.caret.blink_for, default.caret.blink_for),
            unfocused: match options.caret.unfocused {
                wit::CaretUnfocused::Hidden => CaretUnfocused::Hidden,
                wit::CaretUnfocused::Hollow => CaretUnfocused::Hollow,
                wit::CaretUnfocused::Solid => CaretUnfocused::Solid,
            },
            motion: match options.caret.motion {
                wit::CaretMotion::Snap => CaretMotion::Snap,
                wit::CaretMotion::Ease(seconds) => {
                    CaretMotion::Ease(number_out(seconds, CaretMotion::EASE))
                }
                wit::CaretMotion::Spring(stiffness) => {
                    CaretMotion::Spring(number_out(stiffness, CaretMotion::SPRING))
                }
            },
        },
        selection: SelectionLook {
            radius: options
                .selection
                .radius
                .filter(|radius| radius.is_finite())
                .unwrap_or(default.selection.radius),
        },
        gutters: options
            .gutters
            .iter()
            .take(limits::COLUMNS)
            .map(gutter_column_out)
            .collect::<Result<Vec<_>, _>>()?,
        marks: MarkLooks {
            bar: options.marks.bar.unwrap_or(default.marks.bar),
            hover: options.marks.hover.unwrap_or(default.marks.hover),
            ruler: options.marks.ruler.unwrap_or(default.marks.ruler),
        },
        colors: editor_colors_out(&options.colors),
        events: EditorEvents {
            hover: options.events.hover,
            target: options.events.target,
        },
        gestures,
        keymap,
        links: LinkOptions {
            delay: options.links.delay.unwrap_or(default.links.delay),
        },
        chord_timeout: options.chord_timeout.unwrap_or(default.chord_timeout),
        widgets: options
            .widgets
            .iter()
            .map(|group| {
                let room = |points: Option<f32>, default: f32| {
                    points
                        .filter(|points| points.is_finite())
                        .map_or(default, |points| {
                            points.clamp(*limits::WIDGET_ROOM.start(), *limits::WIDGET_ROOM.end())
                        })
                };
                let standard = WidgetGroup::default();
                (
                    group.name.clone(),
                    WidgetGroup {
                        show: match group.show {
                            wit::WidgetShow::On => WidgetShow::On,
                            wit::WidgetShow::Off => WidgetShow::Off,
                            wit::WidgetShow::UnlessHeld => WidgetShow::UnlessHeld,
                            wit::WidgetShow::WhenHeld => WidgetShow::WhenHeld,
                        },
                        hold: group.hold.as_ref().map_or(standard.hold, mods_out),
                        size: group.size.filter(|size| size.is_finite()).map_or(
                            standard.size,
                            |size| {
                                size.clamp(*limits::WIDGET_SIZE.start(), *limits::WIDGET_SIZE.end())
                            },
                        ),
                        color: group.color.as_ref().map(color_out),
                        background: group.background.as_ref().map(color_out),
                        radius: room(group.radius, standard.radius),
                        pad: room(group.pad, standard.pad),
                        gap: room(group.gap, standard.gap),
                        margin: room(group.margin, standard.margin),
                    },
                )
            })
            .collect(),
        hover: HoverOptions {
            delay: options.hover.delay.unwrap_or(default.hover.delay),
        },
    }
    .held())
}

/// A number the page said, or `default` where it said none or none that is a number.
fn number_out(said: Option<f32>, default: f32) -> f32 {
    said.filter(|number| number.is_finite()).unwrap_or(default)
}

fn tint_out(tint: &wit::EditorTint) -> Tint {
    match tint {
        wit::EditorTint::Theme => Tint::Theme,
        wit::EditorTint::Off => Tint::Off,
        wit::EditorTint::Color(color) => Tint::Color(color_out(color)),
    }
}

fn editor_colors_out(colors: &wit::EditorColors) -> EditorColors {
    EditorColors {
        current_line: tint_out(&colors.current_line),
        selection: tint_out(&colors.selection),
        selection_blurred: tint_out(&colors.selection_blurred),
        found: tint_out(&colors.found),
        brackets: tint_out(&colors.brackets),
        numbers: tint_out(&colors.numbers),
        current_number: tint_out(&colors.current_number),
        gutter: tint_out(&colors.gutter),
        folds: tint_out(&colors.folds),
        folded: tint_out(&colors.folded),
        hint: tint_out(&colors.hint),
        whitespace: tint_out(&colors.whitespace),
        indent_guides: tint_out(&colors.indent_guides),
        active_indent_guide: tint_out(&colors.active_indent_guide),
        matches: tint_out(&colors.matches),
        mark_hover: tint_out(&colors.mark_hover),
    }
}

/// The most asks of browsers one reply makes. An ask is a few bytes and a browser one that many a
/// person's click makes, so the number is a bound on a page that does not stop and no more.
const MOST_BROWSER_ASKS: usize = 64;

/// What a reply asks of its browsers. An address is not looked at here: the drive holds it to the
/// rule of an address a browser goes to ([`pencere_view::go_refusal`]) and tells the page of one that
/// is not, as a page is told of an editor's ask that was refused; a reply that asks more than
/// [`MOST_BROWSER_ASKS`] is not one.
fn browser_asks_out(asks: Vec<wit::BrowserAsk>) -> Result<Vec<(Id, BrowserAsk)>, Fault> {
    if asks.len() > MOST_BROWSER_ASKS {
        return Err(Fault::Malformed(format!(
            "{} asks of browsers in a reply (at most {MOST_BROWSER_ASKS})",
            asks.len()
        )));
    }
    Ok(asks
        .into_iter()
        .map(|ask| {
            (
                Id::new(ask.browser),
                match ask.ask {
                    wit::BrowserAskKind::Go(url) => BrowserAsk::Go(url),
                    wit::BrowserAskKind::Back => BrowserAsk::Back,
                    wit::BrowserAskKind::Forward => BrowserAsk::Forward,
                    wit::BrowserAskKind::Reload(cache) => BrowserAsk::Reload { cache },
                    wit::BrowserAskKind::Stop => BrowserAsk::Stop,
                    wit::BrowserAskKind::Find(find) => BrowserAsk::Find {
                        pattern: find.pattern,
                        case: find.matching_case,
                    },
                    wit::BrowserAskKind::FindNext => BrowserAsk::FindNext,
                    wit::BrowserAskKind::FindPrevious => BrowserAsk::FindPrevious,
                    wit::BrowserAskKind::StopFinding => BrowserAsk::StopFinding,
                    wit::BrowserAskKind::Zoom(zoom) => BrowserAsk::Zoom(zoom),
                    wit::BrowserAskKind::Devtools => BrowserAsk::Devtools,
                    wit::BrowserAskKind::ClearCache => BrowserAsk::ClearCache,
                    wit::BrowserAskKind::ClearSiteData => BrowserAsk::ClearSiteData,
                    wit::BrowserAskKind::Proceed => BrowserAsk::Proceed,
                    wit::BrowserAskKind::Unknown => BrowserAsk::Unknown,
                },
            )
        })
        .collect())
}

/// What a reply asks of its editors, held to what one reply may hand them: text, decorations,
/// and asks (and the changes, ranges and decorations of each) by count. A reply past them is not
/// one; what an ask means for the document is the editor's to check, and to refuse.
fn editor_asks_out(
    asks: Vec<wit::EditorAsk>,
    limits: &ModuleLimits,
) -> Result<Vec<(Id, EditorAsk)>, Fault> {
    let mut text = 0_usize;
    let mut decorations = 0_usize;
    let mut items = asks.len();
    let mut out = Vec::with_capacity(asks.len());
    let too_many = |what: &str, count: usize, most: usize| {
        Fault::Malformed(format!("{what} of {count} in a reply (at most {most})"))
    };
    for ask in asks {
        let editor = Id::new(ask.editor);
        let ask = match ask.ask {
            wit::EditorAskKind::Load(load) => {
                text = text.saturating_add(load.text.len());
                EditorAsk::Load {
                    text: load.text,
                    more: load.more,
                }
            }
            wit::EditorAskKind::Change(set) => {
                items = items.saturating_add(set.changes.len());
                // The page's name for them is text it hands the editor, as the changes are.
                text = text.saturating_add(set.tag.as_ref().map_or(0, String::len));
                EditorAsk::Change {
                    base: set.base,
                    history: set.history,
                    tag: set.tag,
                    changes: set
                        .changes
                        .into_iter()
                        .map(|change| {
                            text = text.saturating_add(change.insert.len());
                            Change {
                                from: place_out(change.from),
                                to: place_out(change.to),
                                insert: change.insert,
                            }
                        })
                        .collect(),
                }
            }
            wit::EditorAskKind::Select(select) => {
                items = items.saturating_add(select.ranges.len());
                EditorAsk::Select {
                    version: select.version,
                    ranges: select
                        .ranges
                        .into_iter()
                        .map(|range| Range::new(place_out(range.anchor), place_out(range.head)))
                        .collect(),
                    main: place_out(select.main),
                }
            }
            wit::EditorAskKind::Reveal(reveal) => EditorAsk::Reveal {
                version: reveal.version,
                at: place_out(reveal.at),
                align: match reveal.align {
                    wit::RevealAlign::Nearest => RevealAlign::Nearest,
                    wit::RevealAlign::Start => RevealAlign::Start,
                    wit::RevealAlign::Center => RevealAlign::Center,
                    wit::RevealAlign::End => RevealAlign::End,
                },
            },
            wit::EditorAskKind::Command(command) => {
                let command = command_out(command);
                if let EditCommand::Insert(words)
                | EditCommand::Find { pattern: words, .. }
                | EditCommand::Replace(words)
                | EditCommand::ReplaceAll(words) = &command
                {
                    text = text.saturating_add(words.len());
                }
                EditorAsk::Command(command)
            }
            wit::EditorAskKind::Decorate(decorate) => {
                text = text.saturating_add(decorate.layer.len());
                for item in &decorate.decorations {
                    text = text.saturating_add(mark_text(&item.mark));
                    if let wit::Mark::Widget(widget) = &item.mark {
                        let words: usize = widget
                            .parts
                            .iter()
                            .map(|part| part.text.chars().count())
                            .sum();
                        if widget.parts.len() > limits::WIDGET_PARTS || words > limits::WIDGET_TEXT
                        {
                            return Err(Fault::Malformed(format!(
                                "a widget of {} parts and {words} characters (at most {} and {})",
                                widget.parts.len(),
                                limits::WIDGET_PARTS,
                                limits::WIDGET_TEXT
                            )));
                        }
                    }
                }
                decorations = decorations.saturating_add(decorate.decorations.len());
                if decorations > limits.editor_decorations {
                    return Err(too_many(
                        "decorations",
                        decorations,
                        limits.editor_decorations,
                    ));
                }
                EditorAsk::Decorate(Decorate {
                    layer: decorate.layer,
                    version: decorate.version,
                    from: place_out(decorate.from),
                    to: place_out(decorate.to),
                    decorations: decorate
                        .decorations
                        .iter()
                        .map(|item| Decoration {
                            from: place_out(item.from),
                            to: place_out(item.to),
                            mark: mark_out(&item.mark),
                        })
                        .collect(),
                })
            }
        };
        if items > limits.editor_asks {
            return Err(too_many(
                "asks of editors and their changes and ranges",
                items,
                limits.editor_asks,
            ));
        }
        if text > limits.editor_text {
            return Err(Fault::Malformed(format!(
                "{text} bytes of text for editors in a reply (at most {})",
                limits.editor_text
            )));
        }
        out.push((editor, ask));
    }
    Ok(out)
}

fn mark_out(mark: &wit::Mark) -> Mark {
    match mark {
        wit::Mark::Style(look) => Mark::Style(Look {
            color: look.color.as_ref().map(color_out),
            background: look.background.as_ref().map(color_out),
            weight: look.weight.map(|weight| weight.clamp(100, 900)),
            italic: look.italic,
            underline: look.underline.as_ref().map(|line| match line {
                wit::Underline::Straight(color) => Underline::Straight(color_out(color)),
                wit::Underline::Wavy(color) => Underline::Wavy(color_out(color)),
            }),
            strike: look.strike,
            id: look.id.clone(),
            held: look.held.as_ref().map(mods_out),
            over: look.over,
            cursor: look.cursor.map(cursor_out),
        }),
        wit::Mark::Line(color) => Mark::Line(color_out(color)),
        wit::Mark::Gutter(mark) => Mark::Gutter(gutter_mark_out(mark)),
        wit::Mark::Fold => Mark::Fold,
        wit::Mark::Ruler(mark) => Mark::Ruler(RulerMark {
            color: color_out(&mark.color),
            lane: match mark.lane {
                wit::RulerLane::Full => RulerLane::Full,
                wit::RulerLane::Left => RulerLane::Left,
                wit::RulerLane::Center => RulerLane::Center,
                wit::RulerLane::Right => RulerLane::Right,
            },
        }),
        wit::Mark::Zone(zone) => Mark::Zone(Zone {
            id: Id::new(zone.id),
            height: pt(zone.height).clamp(0.0, 4096.0),
            rows: zone
                .rows
                .map(|rows| rows.clamp(1, pencere_view::edit::limits::ZONE_ROWS as u16)),
            side: match zone.side {
                wit::ZoneSide::Below => ZoneSide::Below,
                wit::ZoneSide::Above => ZoneSide::Above,
            },
        }),
        wit::Mark::Anchor(name) => Mark::Anchor(name.clone()),
        wit::Mark::Widget(widget) => Mark::Widget(Widget {
            parts: widget
                .parts
                .iter()
                .take(limits::WIDGET_PARTS)
                .map(|part| WidgetPart {
                    text: part.text.clone(),
                    color: part.color.as_ref().map(color_out),
                    background: part.background.as_ref().map(color_out),
                    weight: part.weight.map(|weight| weight.clamp(100, 900)),
                    italic: part.italic,
                    id: part.id.clone(),
                })
                .collect(),
            side: match widget.side {
                wit::WidgetSide::Before => WidgetSide::Before,
                wit::WidgetSide::After => WidgetSide::After,
                wit::WidgetSide::End => WidgetSide::End,
            },
            group: widget.group.clone(),
            id: widget.id.clone(),
            label: widget.label.clone(),
            cursor: widget.cursor.map(cursor_out),
            anchor: widget.anchor.clone(),
            color: widget.color.as_ref().map(color_out),
            background: widget.background.as_ref().map(color_out),
            pad_left: widget.pad_left.filter(|pad| pad.is_finite()),
            pad_right: widget.pad_right.filter(|pad| pad.is_finite()),
            margin_left: widget.margin_left.filter(|margin| margin.is_finite()),
            margin_right: widget.margin_right.filter(|margin| margin.is_finite()),
        }),
    }
}

fn shape_out(shape: &wit::GutterShape) -> GutterShape {
    match shape {
        wit::GutterShape::Dot => GutterShape::Dot,
        wit::GutterShape::Bar => GutterShape::Bar,
        wit::GutterShape::Above => GutterShape::Above,
        wit::GutterShape::Below => GutterShape::Below,
        wit::GutterShape::Image(src) => GutterShape::Image(src.clone()),
    }
}

fn mods_out(mods: &wit::Mods) -> Mods {
    Mods {
        shift: mods.shift,
        control: mods.control,
        alt: mods.alt,
        command: mods.command,
    }
}

fn button_out(button: wit::Button) -> Button {
    match button {
        wit::Button::Left => Button::Left,
        wit::Button::Right => Button::Right,
        wit::Button::Middle => Button::Middle,
    }
}

fn key_action_out(action: wit::KeyAction) -> KeyAction {
    match action {
        wit::KeyAction::Command(command) => KeyAction::Command(command_out(command)),
        wit::KeyAction::Tab => KeyAction::Tab,
        wit::KeyAction::Copy => KeyAction::Copy,
        wit::KeyAction::Cut => KeyAction::Cut,
        wit::KeyAction::Escape => KeyAction::Escape,
        wit::KeyAction::DeleteToLineStart => KeyAction::DeleteToLineStart,
        wit::KeyAction::DeleteToLineEnd => KeyAction::DeleteToLineEnd,
    }
}

fn cursor_out(cursor: wit::Cursor) -> Cursor {
    match cursor {
        wit::Cursor::Arrow => Cursor::Arrow,
        wit::Cursor::Pointer => Cursor::Pointer,
        wit::Cursor::Text => Cursor::Text,
        wit::Cursor::ResizeHorizontal => Cursor::ResizeHorizontal,
        wit::Cursor::ResizeVertical => Cursor::ResizeVertical,
        wit::Cursor::NotAllowed => Cursor::NotAllowed,
        wit::Cursor::Grab => Cursor::Grab,
        wit::Cursor::Grabbing => Cursor::Grabbing,
        wit::Cursor::Crosshair => Cursor::Crosshair,
    }
}

fn gutter_mark_out(mark: &wit::GutterMark) -> GutterMark {
    GutterMark {
        column: mark.column.clone(),
        shape: shape_out(&mark.shape),
        color: color_out(&mark.color),
        id: mark.id.clone(),
        label: mark.label.clone(),
        cursor: mark.cursor.map(cursor_out),
        hover: mark.hover.as_ref().map(color_out),
        pressed: mark.pressed.as_ref().map(color_out),
    }
}

/// The bytes of text a mark carries, which count against what one reply may hand an editor.
fn mark_text(mark: &wit::Mark) -> usize {
    match mark {
        wit::Mark::Gutter(mark) => {
            mark.column.len()
                + mark.id.as_ref().map_or(0, String::len)
                + mark.label.as_ref().map_or(0, String::len)
                + match &mark.shape {
                    wit::GutterShape::Image(src) => src.len(),
                    _ => 0,
                }
        }
        wit::Mark::Style(look) => look.id.as_ref().map_or(0, String::len),
        wit::Mark::Anchor(name) => name.len(),
        wit::Mark::Widget(widget) => {
            widget
                .parts
                .iter()
                .map(|part| part.text.len() + part.id.as_ref().map_or(0, String::len))
                .sum::<usize>()
                + widget.id.as_ref().map_or(0, String::len)
                + widget.label.as_ref().map_or(0, String::len)
                + widget.anchor.as_ref().map_or(0, String::len)
        }
        _ => 0,
    }
}

/// The most bytes a name of a gutter column may have.
const NAME_BYTES: usize = 256;

/// One column of the gutter a page says: its name is a name the page and the editor go by, so it
/// is held to what a name is.
fn gutter_column_out(column: &wit::GutterColumn) -> Result<Column, Fault> {
    if column.name.len() > NAME_BYTES {
        return Err(Fault::Malformed(format!(
            "a gutter column named with {} bytes (at most {})",
            column.name.len(),
            NAME_BYTES
        )));
    }
    Ok(Column {
        name: column.name.clone(),
        width: column.width.filter(|width| width.is_finite()),
        events: column.events.map(|events| ColumnEvents {
            press: events.press,
            context: events.context,
            hover: events.hover,
        }),
        hover: column.hover.as_ref().map(|preview| Preview {
            shape: shape_out(&preview.shape),
            color: color_out(&preview.color),
        }),
        pad: column.pad.filter(|pad| pad.is_finite()),
    })
}

fn command_out(command: wit::EditorCommand) -> EditCommand {
    use wit::EditorCommand as C;
    match command {
        C::Move(by) => EditCommand::Move {
            movement: match by.movement {
                wit::Movement::Left => Movement::Left,
                wit::Movement::Right => Movement::Right,
                wit::Movement::WordLeft => Movement::WordLeft,
                wit::Movement::WordRight => Movement::WordRight,
                wit::Movement::Up => Movement::Up,
                wit::Movement::Down => Movement::Down,
                wit::Movement::PageUp => Movement::PageUp,
                wit::Movement::PageDown => Movement::PageDown,
                wit::Movement::LineStart => Movement::LineStart,
                wit::Movement::LineEnd => Movement::LineEnd,
                wit::Movement::DocumentStart => Movement::DocumentStart,
                wit::Movement::DocumentEnd => Movement::DocumentEnd,
                wit::Movement::Bracket => Movement::Bracket,
            },
            extend: by.extend,
        },
        C::Insert(text) => EditCommand::Insert(text),
        C::Newline => EditCommand::Newline,
        C::DeleteBackward => EditCommand::DeleteBackward,
        C::DeleteForward => EditCommand::DeleteForward,
        C::DeleteWordBackward => EditCommand::DeleteWordBackward,
        C::DeleteWordForward => EditCommand::DeleteWordForward,
        C::Indent => EditCommand::Indent,
        C::Outdent => EditCommand::Outdent,
        C::MoveLinesUp => EditCommand::MoveLinesUp,
        C::MoveLinesDown => EditCommand::MoveLinesDown,
        C::DuplicateLines => EditCommand::DuplicateLines,
        C::ToggleComment => EditCommand::ToggleComment,
        C::SelectAll => EditCommand::SelectAll,
        C::AddCaretAbove => EditCommand::AddCaretAbove,
        C::AddCaretBelow => EditCommand::AddCaretBelow,
        C::SelectNext => EditCommand::SelectNext,
        C::SingleSelection => EditCommand::SingleSelection,
        C::Undo => EditCommand::Undo,
        C::Redo => EditCommand::Redo,
        C::Fold => EditCommand::Fold,
        C::Unfold => EditCommand::Unfold,
        C::ToggleFold => EditCommand::ToggleFold,
        C::UnfoldAll => EditCommand::UnfoldAll,
        C::Find(find) => EditCommand::Find {
            pattern: find.pattern,
            regex: find.regex,
            case: find.matching_case,
            word: find.word,
        },
        C::FindNext => EditCommand::FindNext,
        C::FindPrevious => EditCommand::FindPrevious,
        C::StopFinding => EditCommand::StopFinding,
        C::Replace(text) => EditCommand::Replace(text),
        C::ReplaceAll(text) => EditCommand::ReplaceAll(text),
        C::SelectFound => EditCommand::SelectFound,
        C::SelectOccurrences => EditCommand::SelectOccurrences,
        C::ToggleBlockComment => EditCommand::ToggleBlockComment,
        C::FoldAll => EditCommand::FoldAll,
        C::DeleteLines => EditCommand::DeleteLines,
        C::SelectLine => EditCommand::SelectLine,
        C::DuplicateLinesUp => EditCommand::DuplicateLinesUp,
        C::JoinLines => EditCommand::JoinLines,
        C::InsertBlankLine => EditCommand::InsertBlankLine,
        C::SplitLine => EditCommand::SplitLine,
        C::TransposeChars => EditCommand::TransposeChars,
        C::DeleteToLineStart => EditCommand::DeleteToLineStart,
        C::DeleteToLineEnd => EditCommand::DeleteToLineEnd,
        C::Copy => EditCommand::Copy,
        C::Cut => EditCommand::Cut,
    }
}

// --- The module --------------------------------------------------------------------------

/// A module of the page interface that is running: its store, and the budget its calls have.
pub(crate) struct World {
    store: Store<Host>,
    view: View,
    limits: ModuleLimits,
    patterns: Patterns,
}

impl World {
    /// Starts the interpreter on `script`: the component of [`crate::luau`] (compiled once for
    /// the process, so that the next page of a script starts at once) and the script it runs.
    pub(crate) fn load_script(
        script: Script,
        limits: ModuleLimits,
        program: Arc<dyn Program>,
    ) -> Result<Self, Fault> {
        if script.source.len() > limits.component {
            return Err(Fault::Load(format!(
                "the script is {} bytes; the most that is run is {}",
                script.source.len(),
                limits.component
            )));
        }
        let engine = sandbox::engine()?;
        let component = crate::luau::component(&engine)?;
        let mut world = Self::start(engine, &component, limits, program, Some(script))?;
        // The interpreter starts the script when it is first called. Call it now, under the time
        // a module has to start in: a script that does not start (it has an error, or it never
        // finishes) is found out here, and its first page is not charged for its start.
        let page = world.view.pencere_view_page();
        sandbox::call(&mut world.store, &world.limits, TimeLimit::Start, |store| {
            page.call_settle(store)
        })?;
        Ok(world)
    }

    fn start(
        engine: wasmtime::Engine,
        component: &Component,
        limits: ModuleLimits,
        program: Arc<dyn Program>,
        script: Option<Script>,
    ) -> Result<Self, Fault> {
        let mut linker = Linker::<Host>::new(&engine);
        View::add_to_linker::<Host, HasSelf<Host>>(&mut linker, |host| host)
            .map_err(|why| Fault::Load(format!("{why:#}")))?;
        let mut store = sandbox::store(&engine, &limits, program, script);
        // The module's own start runs under the start budget; what it does not offer to the
        // page is found out here (an import nobody gave).
        let view = sandbox::call(&mut store, &limits, TimeLimit::Start, |store| {
            View::instantiate(store, component, &linker)
        })
        .map_err(|fault| match fault {
            Fault::Trap(why) => Fault::Load(why),
            other => other,
        })?;
        Ok(Self {
            store,
            view,
            limits,
            patterns: Patterns::default(),
        })
    }
}

impl World {
    /// A call that sent more than a call may is the end of the module: what it sent is dropped.
    fn within_what_a_call_may_send(&mut self) -> Result<(), Fault> {
        let host = self.store.data_mut();
        if std::mem::take(&mut host.overflowed) {
            host.sent.clear();
            return Err(Fault::Flooded(format!(
                "at most {} messages of {} bytes in one call",
                self.limits.messages, self.limits.message
            )));
        }
        Ok(())
    }
}

impl Runner for World {
    fn interrupter(&self) -> Option<Box<dyn Fn() + Send + Sync>> {
        let engine = self.store.engine().clone();
        Some(Box::new(move || engine.increment_epoch()))
    }

    fn render(&mut self, size: Size, now: f64, reduce_motion: bool) -> Result<Frame, Fault> {
        let page = self.view.pencere_view_page();
        let size = wit::Size {
            w: size.w,
            h: size.h,
        };
        let frame = sandbox::call(&mut self.store, &self.limits, TimeLimit::Call, |store| {
            page.call_render(store, size, now, reduce_motion)
        })?;
        self.within_what_a_call_may_send()?;
        frame_out(frame, &self.limits, &mut self.patterns)
    }

    fn settle(&mut self) -> Result<bool, Fault> {
        let page = self.view.pencere_view_page();
        let changed = sandbox::call(&mut self.store, &self.limits, TimeLimit::Call, |store| {
            page.call_settle(store)
        })?;
        self.within_what_a_call_may_send()?;
        Ok(changed)
    }

    fn handle(&mut self, event: Event) -> Result<Reply, Fault> {
        let page = self.view.pencere_view_page();
        // The person's own copy of words that are not all on the page: every row of a long list
        // is asked its words, and they come back as one text, so it has the time a start has and
        // may be as long as such a copy is.
        let (limit, copy_most) = if matches!(event, Event::CopySelection(_)) {
            (TimeLimit::Start, self.limits.text.saturating_mul(256))
        } else {
            (TimeLimit::Call, self.limits.text.saturating_mul(16))
        };
        let event = event_in(event);
        let reply = sandbox::call(&mut self.store, &self.limits, limit, |store| {
            page.call_handle(store, &event)
        })?;
        self.within_what_a_call_may_send()?;
        reply_copying(reply, &self.limits, copy_most)
    }

    fn message(&mut self, text: String) -> Result<Reply, Fault> {
        let page = self.view.pencere_view_page();
        let reply = sandbox::call(&mut self.store, &self.limits, TimeLimit::Call, |store| {
            page.call_message(store, &text)
        })?;
        self.within_what_a_call_may_send()?;
        reply_out(reply, &self.limits)
    }

    fn room(&mut self) -> Result<Reply, Fault> {
        let page = self.view.pencere_view_page();
        let reply = sandbox::call(&mut self.store, &self.limits, TimeLimit::Call, |store| {
            page.call_room(store)
        })?;
        self.within_what_a_call_may_send()?;
        reply_out(reply, &self.limits)
    }

    fn take_sent(&mut self) -> Vec<String> {
        std::mem::take(&mut self.store.data_mut().sent)
    }

    fn take_asks(&mut self) -> Vec<ScrollTo> {
        std::mem::take(&mut self.store.data_mut().asks)
    }

    fn lay_out(&mut self, laid: Arc<Laid>) {
        self.store.data_mut().laid = Some(laid);
    }

    fn texts(&mut self, texts: Vec<(Id, Arc<dyn pencere_view::edit::TextSnapshot>)>) {
        self.store.data_mut().texts = texts.into_iter().collect();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sandbox::Unbounded;

    /// A frame read by a page that has said no rules of an editor's indent before.
    fn frame_out(frame: wit::Frame, limits: &ModuleLimits) -> Result<Frame, Fault> {
        super::frame_out(frame, limits, &mut Patterns::default())
    }

    fn named(name: &str, intensity: Option<f32>) -> wit::HapticAsk {
        wit::HapticAsk::Named(wit::HapticNamed {
            name: name.to_owned(),
            intensity,
        })
    }

    fn rules(increase: &str, decrease: &str) -> IndentRules {
        IndentRules {
            increase: Some(increase.to_owned()),
            decrease: Some(decrease.to_owned()),
        }
    }

    #[test]
    fn a_ready_pattern_is_as_the_kit_made_it_unless_the_page_says_how_strong_its_strongest_moment_is()
     {
        let mut told = Vec::new();
        let made = haptic::preset("thud").expect("a name");
        assert_eq!(
            haptic_out(named("thud", None), &mut told).expect("an ask"),
            Some(Haptic::Play(made.clone()))
        );
        let Some(Haptic::Play(asked)) =
            haptic_out(named("thud", Some(0.5)), &mut told).expect("an ask")
        else {
            panic!("a pattern");
        };
        assert_eq!(asked.peak(), 0.5);
        assert_eq!(asked, made.with_peak(0.5));
        // Stronger than it was made is as good a thing to ask as weaker.
        let Some(Haptic::Play(asked)) =
            haptic_out(named("tick", Some(1.0)), &mut told).expect("an ask")
        else {
            panic!("a pattern");
        };
        assert_eq!(asked.peak(), 1.0);
        assert!(told.is_empty(), "{told:?}");
        // A name the kit has not is told to the author, whatever the strength.
        assert_eq!(
            haptic_out(named("nope", Some(0.5)), &mut told).expect("an ask"),
            None
        );
        assert_eq!(told.len(), 1);
    }

    #[test]
    fn a_rule_of_an_editors_indent_that_is_no_regular_expression_fails_the_page_by_its_name() {
        let mut patterns = Patterns::default();
        assert!(
            patterns
                .check([&rules(r"\bthen\s*$", r"^\s*end\b")])
                .is_ok()
        );
        assert!(patterns.check([&IndentRules::default()]).is_ok());
        let fault = patterns
            .check([&rules(r"\bthen\s*$", "^(end")])
            .expect_err("no pattern");
        assert!(
            matches!(&fault, Fault::Malformed(why) if why.contains("indent.decrease") && why.contains("^(end")),
            "{fault:?}"
        );
        // Look-around is no pattern of Rust's.
        assert!(patterns.check([&rules("(?=x)", "x")]).is_err());
    }

    #[test]
    fn a_frame_compiles_only_the_rules_of_indent_the_frame_before_did_not_say_and_says_at_most_64()
    {
        let mut patterns = Patterns::default();
        let many: Vec<IndentRules> = (0..32)
            .map(|n| rules(&format!("a{{{n}}}"), &format!("b{{{n}}}")))
            .collect();
        // As many as a frame may say, compiled once, and not again while the frames say them.
        for _ in 0..3 {
            assert!(patterns.check(&many).is_ok());
        }
        assert_eq!(patterns.compiled, 64);
        // However many editors say them.
        let shared = rules("a{0}", "b{0}");
        assert!(patterns.check(vec![&shared; 500]).is_ok());
        assert_eq!(patterns.compiled, 64);
        // What a frame no longer says is forgotten: said again, it is compiled again.
        assert!(patterns.check([&rules("a{1}", "b{1}")]).is_ok());
        assert_eq!(patterns.compiled, 66);
        // One more than a frame may say fails the page, in words.
        let mut more = many.clone();
        more.push(rules("c", "a{0}"));
        let fault = patterns.check(&more).expect_err("too many");
        assert!(
            matches!(&fault, Fault::Malformed(why) if why.contains("more than 64 different rules")),
            "{fault:?}"
        );
    }

    /// The editor compiles the rules of its indent itself; the sandbox refuses the page whose rules
    /// the editor would not compile. Nothing but this keeps the two the same: each pattern here is
    /// said to both, with a line it matches, and the editor indents after that line exactly where the
    /// sandbox takes the pattern.
    #[test]
    fn the_sandbox_takes_the_rules_of_indent_the_editor_compiles_and_refuses_those_it_does_not() {
        use pencere_editor::Buffer;
        use pencere_view::edit::{EditCommand, EditorOptions, Range};
        let corpus = [
            (r"\b(then|do)\s*$", "if x then", true),
            (r"^\s*\p{Greek}+:$", "λόγος:", true),
            ("(?i)THEN$", "then", true),
            (r"\w{80}$", &"x".repeat(80), true),
            // Past what a pattern may take compiled (`limits::PATTERN_SIZE`), though within what
            // `regex` takes by default.
            (r"\w{150}$", &"x".repeat(150), false),
            ("(then", "(then", false),
            ("(?=then)then", "then", false),
            (r"(a)\1", "aa", false),
            (r"\p{NotAScript}", "x", false),
        ];
        for (pattern, line, takes) in corpus {
            let rules = IndentRules {
                increase: Some(pattern.to_owned()),
                decrease: None,
            };
            let taken = Patterns::default().check([&rules]).is_ok();
            assert_eq!(taken, takes, "the sandbox and {pattern:?}");
            let mut buffer = Buffer::new(line).expect("a document");
            buffer.set_options(EditorOptions {
                indent: rules,
                ..EditorOptions::default()
            });
            let end = line.chars().count();
            buffer.select(vec![Range::caret(end)], 0);
            buffer.command(EditCommand::Newline, 0.0);
            let indented = buffer.text() != format!("{line}\n");
            assert_eq!(
                indented,
                takes,
                "the editor and {pattern:?}: {:?}",
                buffer.text()
            );
        }
        // In the case written: a pattern of another case is taken and matches nothing.
        let rules = IndentRules {
            increase: Some("THEN$".to_owned()),
            decrease: None,
        };
        assert!(Patterns::default().check([&rules]).is_ok());
        let mut buffer = Buffer::new("then").expect("a document");
        buffer.set_options(EditorOptions {
            indent: rules,
            ..EditorOptions::default()
        });
        buffer.select(vec![Range::caret(4)], 0);
        buffer.command(EditCommand::Newline, 0.0);
        assert_eq!(buffer.text(), "then\n");
    }

    fn edges() -> wit::Edges {
        wit::Edges {
            top: 0.0,
            right: 0.0,
            bottom: 0.0,
            left: 0.0,
        }
    }

    /// A style that sets nothing.
    fn style() -> wit::Style {
        wit::Style {
            zoom: None,
            display: wit::Display::Flex,
            direction: wit::Direction::Column,
            wrap: false,
            absolute: false,
            overlay: false,
            anchor: None,
            inset: wit::Inset {
                top: None,
                right: None,
                bottom: None,
                left: None,
            },
            width: wit::Length::Auto,
            height: wit::Length::Auto,
            min_width: wit::Length::Auto,
            min_height: wit::Length::Auto,
            max_width: wit::Length::Auto,
            max_height: wit::Length::Auto,
            padding: edges(),
            margin: edges(),
            gap_x: 0.0,
            gap_y: 0.0,
            grow: 0.0,
            shrink: None,
            items: None,
            justify: None,
            columns: nothing(),
            rows: nothing(),
            column_span: 0,
            overflow: wit::Overflow::Visible,
            fill: None,
            gradient: None,
            border: None,
            radii: wit::Corners {
                top_left: 0.0,
                top_right: 0.0,
                bottom_right: 0.0,
                bottom_left: 0.0,
            },
            shadow: None,
            outline: None,
            opacity: 1.0,
            turn: 0.0,
            scale: None,
            text: wit::TextStyle {
                family: None,
                size: None,
                weight: None,
                italic: None,
                underline: None,
                strike: None,
                color: None,
                align: None,
            },
            truncate: wit::TextTruncate::None,
            fade: None,
        }
    }

    fn node(content: wit::Content, children: u32) -> wit::Node {
        wit::Node {
            content,
            style: style(),
            id: None,
            pressable: false,
            focusable: false,
            field: None,
            field_rows: None,
            editor: None,
            browser: None,
            label: None,
            zone: None,
            scroll_link: None,
            scrollbar_width: wit::ScrollbarWidth::Auto,
            scroll_fade: 0.0,
            motion: None,
            tip: None,
            role: None,
            layer: None,
            fallback_name: None,
            role_description: None,
            description: None,
            state: wit::State {
                checked: None,
                selected: false,
                expanded: None,
                disabled: false,
                value: None,
                mixed: false,
                level: None,
                setsize: None,
                posinset: None,
                rowcount: None,
                colcount: None,
                rowindex: None,
                colindex: None,
                sort: None,
            },
            commands: nothing(),
            focused: false,
            draggable: false,
            drop_target: false,
            carry: None,
            selectable: None,
            copy_between: None,
            list: false,
            row: None,
            children,
        }
    }

    /// No part of any list.
    fn nothing() -> wit::Slice {
        wit::Slice { start: 0, len: 0 }
    }

    /// What a module writes of a frame besides its elements: the lists they name the parts of.
    #[derive(Default)]
    struct Lists {
        text: String,
        numbers: Vec<f32>,
        tracks: Vec<wit::Track>,
        spans: Vec<wit::Span>,
        paths: Vec<wit::Path>,
        segments: Vec<wit::Segment>,
        stops: Vec<wit::Stop>,
        commands: Vec<wit::Command>,
        editors: Vec<wit::EditorOptions>,
        carry_files: Vec<wit::CarryFile>,
    }

    impl Lists {
        fn words(&mut self, words: &str) -> wit::Slice {
            let start = self.text.len();
            self.text.push_str(words);
            wit::Slice {
                start: start as u32,
                len: words.len() as u32,
            }
        }

        fn values(&mut self, values: &[f32]) -> wit::Slice {
            let start = self.numbers.len();
            self.numbers.extend_from_slice(values);
            wit::Slice {
                start: start as u32,
                len: values.len() as u32,
            }
        }

        fn tracks(&mut self, tracks: &[wit::Track]) -> wit::Slice {
            let start = self.tracks.len();
            self.tracks.extend_from_slice(tracks);
            wit::Slice {
                start: start as u32,
                len: tracks.len() as u32,
            }
        }

        fn frame(self, nodes: Vec<wit::Node>) -> wit::Frame {
            wit::Frame {
                nodes,
                text: self.text,
                numbers: self.numbers,
                tracks: self.tracks,
                spans: self.spans,
                paths: self.paths,
                segments: self.segments,
                stops: self.stops,
                commands: self.commands,
                editors: self.editors,
                browsers: Vec::new(),
                carry_files: self.carry_files,
                animating: false,
                wake_at: None,
                wake: None,
            }
        }
    }

    fn frame(nodes: Vec<wit::Node>) -> wit::Frame {
        Lists::default().frame(nodes)
    }

    fn container(children: u32) -> wit::Node {
        node(wit::Content::Box, children)
    }

    fn wired(children: u32) -> Node {
        Node {
            kind: Kind::Box,
            style: Style::default(),
            meta: Meta::default(),
            children,
        }
    }

    fn zooms(mut node: Node) -> Node {
        node.style.zoom = Some(Zoom::default());
        node
    }

    fn edits(mut node: Node) -> Node {
        node.meta.editor = Some(Box::new(pencere_view::edit::EditorOptions::default()));
        node
    }

    #[test]
    fn an_editor_inside_a_box_that_zooms_or_one_that_zooms_is_found_and_one_beside_it_is_not() {
        // A page of an editor, and of a box that zooms beside it.
        let beside = [wired(2), edits(wired(0)), zooms(wired(0))];
        assert!(!editor_in_zoom(&beside));
        // Inside, however deep.
        let inside = [wired(2), zooms(wired(1)), wired(1), edits(wired(0))];
        assert!(editor_in_zoom(&inside));
        // Inside one that does not zoom, with a box that zooms before it.
        let after = [
            wired(2),
            zooms(wired(1)),
            wired(0),
            wired(1),
            edits(wired(0)),
        ];
        assert!(!editor_in_zoom(&after), "an editor that is no child of it");
        // The box that zooms is the editor.
        assert!(editor_in_zoom(&[edits(zooms(wired(0)))]));
        assert!(!editor_in_zoom(&[wired(1), edits(wired(0))]));
    }

    #[test]
    fn a_browser_is_found_in_a_box_that_zooms_as_an_editor_is() {
        let browses = |mut node: Node| {
            node.meta.browser = Some(Box::default());
            node
        };
        assert!(editor_in_zoom(&[
            wired(2),
            zooms(wired(1)),
            browses(wired(0))
        ]));
        assert!(!editor_in_zoom(&[
            wired(2),
            browses(wired(0)),
            zooms(wired(0))
        ]));
        assert!(editor_in_zoom(&[browses(zooms(wired(0)))]));
    }

    #[test]
    fn why_a_certificate_failed_a_load_reaches_the_page_with_the_error() {
        let failed = |certificate: Option<&str>| {
            let state = pencere_view::BrowserState {
                error: Some(pencere_view::BrowserError {
                    url: "https://localhost:8443/".to_owned(),
                    code: -202,
                    message: "ERR_CERT_AUTHORITY_INVALID".to_owned(),
                    certificate: certificate.map(str::to_owned),
                }),
                ..pencere_view::BrowserState::default()
            };
            let wit::Event::Browser(told) = event_in(Event::Browser {
                browser: Id::new(1),
                state: Box::new(state),
            }) else {
                panic!("not a browser's state");
            };
            told.error.expect("the error").certificate
        };
        assert_eq!(failed(Some("self-signed")).as_deref(), Some("self-signed"));
        assert_eq!(failed(None), None);
    }

    #[test]
    fn what_a_reply_asks_of_browsers_is_read_by_its_names_and_held_to_a_count() {
        let ask = |browser: u64, ask: wit::BrowserAskKind| wit::BrowserAsk { browser, ask };
        let read = browser_asks_out(vec![
            ask(
                7,
                wit::BrowserAskKind::Go("https://example.com/".to_owned()),
            ),
            ask(7, wit::BrowserAskKind::Back),
            ask(8, wit::BrowserAskKind::Forward),
            ask(8, wit::BrowserAskKind::Reload(false)),
            ask(9, wit::BrowserAskKind::Stop),
            // An address is held to a rule by the drive and not here.
            ask(7, wit::BrowserAskKind::Go("file:///etc/passwd".to_owned())),
            ask(
                7,
                wit::BrowserAskKind::Find(wit::BrowserFind {
                    pattern: "word".to_owned(),
                    matching_case: false,
                }),
            ),
            ask(7, wit::BrowserAskKind::FindNext),
            ask(7, wit::BrowserAskKind::FindPrevious),
            ask(7, wit::BrowserAskKind::StopFinding),
            ask(7, wit::BrowserAskKind::Zoom(9.0)),
            ask(7, wit::BrowserAskKind::Devtools),
            ask(7, wit::BrowserAskKind::ClearCache),
            ask(7, wit::BrowserAskKind::ClearSiteData),
            ask(7, wit::BrowserAskKind::Proceed),
            ask(7, wit::BrowserAskKind::Unknown),
        ])
        .expect("asks");
        assert_eq!(
            read,
            [
                (
                    Id::new(7),
                    BrowserAsk::Go("https://example.com/".to_owned())
                ),
                (Id::new(7), BrowserAsk::Back),
                (Id::new(8), BrowserAsk::Forward),
                (Id::new(8), BrowserAsk::Reload { cache: false }),
                (Id::new(9), BrowserAsk::Stop),
                (Id::new(7), BrowserAsk::Go("file:///etc/passwd".to_owned())),
                (
                    Id::new(7),
                    BrowserAsk::Find {
                        pattern: "word".to_owned(),
                        case: false
                    }
                ),
                (Id::new(7), BrowserAsk::FindNext),
                (Id::new(7), BrowserAsk::FindPrevious),
                (Id::new(7), BrowserAsk::StopFinding),
                // The zoom is held to its range by the drive and not here.
                (Id::new(7), BrowserAsk::Zoom(9.0)),
                (Id::new(7), BrowserAsk::Devtools),
                (Id::new(7), BrowserAsk::ClearCache),
                (Id::new(7), BrowserAsk::ClearSiteData),
                (Id::new(7), BrowserAsk::Proceed),
                (Id::new(7), BrowserAsk::Unknown),
            ]
        );
        let many = (0..=MOST_BROWSER_ASKS)
            .map(|_| ask(1, wit::BrowserAskKind::Stop))
            .collect();
        assert!(matches!(browser_asks_out(many), Err(Fault::Malformed(_))));
    }

    #[test]
    fn a_zoom_is_a_range_of_sizes_in_a_box_that_scrolls_and_no_other_is_a_page() {
        let said = |overflow: wit::Overflow, zoom: Option<wit::ZoomRange>| {
            let mut style = style();
            style.overflow = overflow;
            style.zoom = zoom;
            zoom_out(&style)
        };
        let range = |min: f32, max: f32, smart: f32, wheel: f32| {
            Some(wit::ZoomRange {
                min,
                max,
                smart,
                wheel,
            })
        };
        assert_eq!(said(wit::Overflow::Visible, None).unwrap(), None);
        let zoom = said(wit::Overflow::Scroll, range(0.5, 8.0, 3.0, 0.01))
            .unwrap()
            .expect("a zoom");
        assert_eq!(
            (zoom.min, zoom.max, zoom.smart, zoom.wheel),
            (0.5, 8.0, 3.0, 0.01)
        );
        // A wheel of nothing is a zoom the wheel does not move.
        assert!(said(wit::Overflow::Scroll, range(1.0, 1.0, 1.0, 0.0)).is_ok());
        for (why, overflow, rule) in [
            (
                "no scroll",
                wit::Overflow::Visible,
                range(1.0, 4.0, 2.0, 0.008),
            ),
            (
                "no scroll, clipped",
                wit::Overflow::Hidden,
                range(1.0, 4.0, 2.0, 0.008),
            ),
            (
                "min above max",
                wit::Overflow::Scroll,
                range(5.0, 4.0, 2.0, 0.008),
            ),
            (
                "min of 0",
                wit::Overflow::Scroll,
                range(0.0, 4.0, 2.0, 0.008),
            ),
            (
                "min below 0",
                wit::Overflow::Scroll,
                range(-1.0, 4.0, 2.0, 0.008),
            ),
            (
                "max that is no number",
                wit::Overflow::Scroll,
                range(1.0, f32::NAN, 2.0, 0.008),
            ),
            (
                "max of infinity",
                wit::Overflow::Scroll,
                range(1.0, f32::INFINITY, 2.0, 0.008),
            ),
            (
                "smart of 0",
                wit::Overflow::Scroll,
                range(1.0, 4.0, 0.0, 0.008),
            ),
            (
                "wheel below 0",
                wit::Overflow::Scroll,
                range(1.0, 4.0, 2.0, -0.1),
            ),
            (
                "wheel that is no number",
                wit::Overflow::Scroll,
                range(1.0, 4.0, 2.0, f32::NAN),
            ),
        ] {
            assert!(
                matches!(said(overflow, rule), Err(Fault::Malformed(_))),
                "{why} was taken"
            );
        }
    }

    #[test]
    fn a_page_asks_for_a_scale_of_a_box_only_for_one_that_is_a_scale() {
        use pencere::view::layout::Host as _;
        let mut host = Host::new(&ModuleLimits::default(), Arc::new(Unbounded));
        host.zoom_to(7, 2.0, Some(wit::Point { x: 3.0, y: 4.0 }), true);
        host.zoom_to(7, 0.0, None, false);
        host.zoom_to(7, -1.0, None, false);
        host.zoom_to(7, f32::NAN, None, false);
        host.zoom_to(7, f32::INFINITY, None, false);
        // A place that is no place is the middle of the box.
        host.zoom_to(
            8,
            1.5,
            Some(wit::Point {
                x: f32::NAN,
                y: 1.0,
            }),
            false,
        );
        let asks = std::mem::take(&mut host.asks);
        assert_eq!(
            asks,
            [
                ScrollTo {
                    id: Id::new(7),
                    x: None,
                    y: None,
                    animate: true,
                    zoom: Some(2.0),
                    at: Some(Point::new(3.0, 4.0)),
                },
                ScrollTo {
                    id: Id::new(8),
                    x: None,
                    y: None,
                    animate: false,
                    zoom: Some(1.5),
                    at: None,
                },
            ]
        );
    }

    /// A page whose one element, named 7, carries what is said: the payload (words or a path) and
    /// the address that goes with it.
    fn carrying(payload: &str, path: bool, url: Option<&str>) -> wit::Frame {
        let mut lists = Lists::default();
        let words = lists.words(payload);
        let url = url.map(|url| lists.words(url));
        let mut node = container(0);
        node.id = Some(7);
        node.carry = Some(wit::Carry {
            payload: if path {
                wit::CarryPayload::Path(words)
            } else {
                wit::CarryPayload::Text(words)
            },
            url,
            files: wit::Slice { start: 0, len: 0 },
            lends: false,
        });
        lists.frame(vec![node])
    }

    /// A page whose one element, named 7, carries the text "x" and these files: each a name, a size
    /// and a type.
    fn carrying_files(files: &[(&str, u64, Option<&str>)]) -> wit::Frame {
        let entries: Vec<(&str, u64, Option<&str>, bool)> = files
            .iter()
            .map(|(name, size, media_type)| (*name, *size, *media_type, false))
            .collect();
        carrying_entries(&entries)
    }

    /// The same, where an entry may be a folder (the last of its four).
    fn carrying_entries(files: &[(&str, u64, Option<&str>, bool)]) -> wit::Frame {
        let mut lists = Lists::default();
        let words = lists.words("x");
        let made: Vec<wit::CarryFile> = files
            .iter()
            .map(|(name, size, media_type, folder)| wit::CarryFile {
                name: lists.words(name),
                size: *size,
                type_: media_type.map(|media_type| lists.words(media_type)),
                folder: *folder,
            })
            .collect();
        let start = lists.carry_files.len() as u32;
        let len = made.len() as u32;
        lists.carry_files.extend(made);
        let mut node = container(0);
        node.id = Some(7);
        node.carry = Some(wit::Carry {
            payload: wit::CarryPayload::Text(words),
            url: None,
            files: wit::Slice { start, len },
            lends: false,
        });
        lists.frame(vec![node])
    }

    #[test]
    fn a_folder_an_element_says_it_carries_is_a_name_with_no_size_and_no_type() {
        let made = frame_out(
            carrying_entries(&[("photos", 0, None, true), ("a.png", 12, None, false)]),
            &ModuleLimits::default(),
        )
        .expect("a page");
        let nodes = made.root.fold();
        let files = &nodes[0].meta.carry.as_ref().expect("a carry").files;
        assert_eq!(
            files
                .iter()
                .map(|file| (file.name.as_str(), file.size, file.folder))
                .collect::<Vec<_>>(),
            [("photos", 0, true), ("a.png", 12, false)]
        );
        // A folder has neither a size nor a type to say, and its name is held to the rule of a
        // file's.
        for (why, frame) in [
            (
                "a folder of 12 bytes",
                carrying_entries(&[("p", 12, None, true)]),
            ),
            (
                "a folder with a type",
                carrying_entries(&[("p", 0, Some("text/plain"), true)]),
            ),
            (
                "a folder with a line break",
                carrying_entries(&[("a\nb", 0, None, true)]),
            ),
        ] {
            let result = frame_out(frame, &ModuleLimits::default());
            assert!(
                matches!(&result, Err(Fault::Malformed(_))),
                "{why} was taken: {:?}",
                result.map(|_| ())
            );
        }
    }

    #[test]
    fn the_files_an_element_says_it_carries_are_read_by_name_size_and_type() {
        let made = frame_out(
            carrying_files(&[("a.png", 12, Some("image/png")), ("b b.txt", 0, None)]),
            &ModuleLimits::default(),
        )
        .expect("a page");
        assert_eq!(
            made.root.fold()[0].meta.carry,
            Some(Carry::text("x").files(vec![
                CarryFile {
                    name: "a.png".to_owned(),
                    size: 12,
                    media_type: Some("image/png".to_owned()),
                    folder: false,
                },
                CarryFile {
                    name: "b b.txt".to_owned(),
                    size: 0,
                    media_type: None,
                    folder: false,
                },
            ]))
        );
        // At most 64 of them, and each is one line of at most 255 bytes.
        let names: Vec<String> = (0..64).map(|n| format!("{n}.txt")).collect();
        let many: Vec<(&str, u64, Option<&str>)> =
            names.iter().map(|name| (name.as_str(), 1, None)).collect();
        assert!(frame_out(carrying_files(&many), &ModuleLimits::default()).is_ok());
        let names: Vec<String> = (0..65).map(|n| format!("{n}.txt")).collect();
        let many: Vec<(&str, u64, Option<&str>)> =
            names.iter().map(|name| (name.as_str(), 1, None)).collect();
        let too_long = "a".repeat(pencere_wire::carry::MAX_NAME + 1);
        let most = "a".repeat(pencere_wire::carry::MAX_NAME);
        assert!(
            frame_out(
                carrying_files(&[(most.as_str(), 1, None)]),
                &ModuleLimits::default()
            )
            .is_ok()
        );
        for (why, frame) in [
            ("sixty-five files", carrying_files(&many)),
            (
                "a name of 256 bytes",
                carrying_files(&[(&too_long, 1, None)]),
            ),
            (
                "a name with a line break",
                carrying_files(&[("a\nb", 1, None)]),
            ),
            ("a name with a tab", carrying_files(&[("a\tb", 1, None)])),
            (
                "a name with an override",
                carrying_files(&[("\u{202e}gnp", 1, None)]),
            ),
            ("no name", carrying_files(&[("", 1, None)])),
            (
                "a type with a line break",
                carrying_files(&[("a", 1, Some("text/plain\nx"))]),
            ),
            (
                "a type of 256 bytes",
                carrying_files(&[("a", 1, Some(too_long.as_str()))]),
            ),
        ] {
            let result = frame_out(frame, &ModuleLimits::default());
            assert!(
                matches!(&result, Err(Fault::Malformed(_))),
                "{why} was taken: {:?}",
                result.map(|_| ())
            );
        }
    }

    #[test]
    fn a_file_that_is_not_within_the_frames_list_of_them_is_not_a_page() {
        let mut frame = carrying_files(&[("a", 1, None)]);
        frame.carry_files.clear();
        assert!(matches!(
            frame_out(frame, &ModuleLimits::default()),
            Err(Fault::Malformed(_))
        ));
    }

    #[test]
    fn what_an_element_says_it_carries_is_read_as_it_says_it() {
        let made = frame_out(
            carrying("/tmp/a b.txt", true, Some("https://example.com/a")),
            &ModuleLimits::default(),
        )
        .expect("a page");
        let nodes = made.root.fold();
        assert_eq!(
            nodes[0].meta.carry,
            Some(Carry::path("/tmp/a b.txt").url("https://example.com/a"))
        );
        let made =
            frame_out(carrying("a tab", false, None), &ModuleLimits::default()).expect("a page");
        assert_eq!(made.root.fold()[0].meta.carry, Some(Carry::text("a tab")));
        // Past what a text of a page may be, it is the page's text that is refused first.
        let most = "a".repeat(pencere_wire::carry::MAX_CARRY);
        assert!(frame_out(carrying(&most, false, None), &ModuleLimits::default()).is_ok());
    }

    #[test]
    fn a_carry_of_more_than_one_line_or_with_a_control_character_or_a_far_address_is_not_a_page() {
        let limits = ModuleLimits::default();
        let too_long = "a".repeat(pencere_wire::carry::MAX_CARRY + 1);
        for (why, frame) in [
            ("a line break", carrying("rm -rf ~\nls", false, None)),
            ("a carriage return", carrying("a\rb", true, None)),
            ("an escape", carrying("\u{1b}[31m", false, None)),
            ("a tab", carrying("a\tb", false, None)),
            ("a line separator", carrying("a\u{2028}b", false, None)),
            ("a paragraph separator", carrying("a\u{2029}b", false, None)),
            ("a byte order mark", carrying("\u{feff}a", false, None)),
            ("a delete", carrying("a\u{7f}b", false, None)),
            ("a next line", carrying("a\u{85}b", true, None)),
            ("an eight-bit CSI", carrying("\u{9b}31m", false, None)),
            ("a NUL", carrying("a\0b", false, None)),
            (
                "a right-to-left override",
                carrying("\u{202e}gnp.exe", true, None),
            ),
            (
                "a left-to-right isolate",
                carrying("a\u{2066}b", false, None),
            ),
            ("nothing", carrying("", false, None)),
            ("too many bytes", carrying(&too_long, false, None)),
            (
                "a file address",
                carrying("x", false, Some("file:///etc/passwd")),
            ),
            (
                "a script address",
                carrying("x", false, Some("javascript:alert(1)")),
            ),
            (
                "an address with a line break",
                carrying("x", false, Some("https://a.b/\n")),
            ),
        ] {
            let result = frame_out(frame, &limits);
            assert!(
                matches!(&result, Err(Fault::Malformed(_))),
                "{why} was taken: {:?}",
                result.map(|_| ())
            );
        }
    }

    #[test]
    fn the_end_of_a_system_drag_reaches_the_module_as_what_it_was() {
        assert!(matches!(
            event_in(Event::Carried {
                id: Id::new(7),
                done: true
            }),
            wit::Event::Carried(wit::Carried { id: 7, done: true })
        ));
    }

    #[test]
    fn the_ask_of_an_application_for_a_carried_file_reaches_the_module_from_1_or_not_at_all() {
        assert!(matches!(
            event_in(Event::Delivering {
                carry: Id::new(7),
                index: 1,
                entry: Some(CarryFile {
                    name: "a.txt".to_owned(),
                    size: 3,
                    media_type: None,
                    folder: false,
                }),
                place: Some(pencere_view::Saving {
                    handle: "h".to_owned(),
                    name: "a.txt".to_owned(),
                }),
                drag: 4,
                pane: false,
            }),
            wit::Event::Delivering(wit::Delivering {
                carry: 7,
                index: 1,
                entry: Some(wit::CarriedEntry {
                    size: 3,
                    folder: false,
                    ..
                }),
                place: Some(wit::Saving { .. }),
                drag: 4,
                pane: false,
            })
        ));
        assert!(matches!(
            event_in(Event::Delivering {
                carry: Id::new(7),
                index: 0,
                entry: None,
                place: None,
                drag: 0,
                pane: true,
            }),
            wit::Event::Delivering(wit::Delivering {
                carry: 7,
                index: 0,
                entry: None,
                place: None,
                drag: 0,
                pane: true,
            })
        ));
    }

    #[test]
    fn an_editor_that_names_options_the_frame_has_not_is_not_a_page() {
        // The options of an editor are in the frame's list of them, and the element names its place:
        // a place past the list is a page that does not hold together.
        let mut editor = container(0);
        editor.id = Some(7);
        editor.editor = Some(0);
        let Err(Fault::Malformed(why)) = frame_out(frame(vec![editor]), &ModuleLimits::default())
        else {
            panic!("an editor with no options was taken");
        };
        assert!(why.contains("an editor's options"), "{why}");
    }

    #[test]
    fn a_page_within_the_limits_is_the_tree_it_says() {
        let mut row = container(1);
        row.id = Some(7);
        row.pressable = true;
        row.style.width = wit::Length::Px(120.0);
        row.style.fill = Some(wit::Color {
            mix: None,
            source: wit::Source::Role(wit::Role::Raised(2)),
            alpha: 0.5,
        });
        let mut lists = Lists::default();
        row.style.columns = lists.tracks(&[
            wit::Track::Fr(1.0),
            wit::Track::Range(wit::Range { min: 10.0, fr: 2.0 }),
        ]);
        let words = lists.words("api");
        let mut page = lists.frame(vec![row, node(wit::Content::Text(words), 0)]);
        page.animating = true;
        let made = frame_out(page, &ModuleLimits::default()).expect("a page");
        assert!(made.animating);
        let nodes = made.root.fold();
        assert_eq!(nodes.len(), 2);
        assert_eq!(nodes[0].meta.id, Some(Id::new(7)));
        assert!(nodes[0].meta.pressable);
        assert_eq!(nodes[0].style.width, Length::Px(120.0));
        assert_eq!(nodes[0].style.fill, Some(Role::Raised(2).alpha(0.5)));
        assert_eq!(
            nodes[0].style.columns,
            vec![Track::Fr(1.0), Track::Range { min: 10.0, fr: 2.0 }]
        );
        assert_eq!(nodes[1].kind, Kind::Text("api".into()));
    }

    #[test]
    fn numbers_that_are_not_numbers_a_page_can_mean_are_made_ones_it_can() {
        let mut odd = container(0);
        odd.style.width = wit::Length::Px(f32::NAN);
        odd.style.height = wit::Length::Percent(1.0e9);
        odd.style.padding.top = f32::INFINITY;
        odd.style.margin.left = -1.0e30;
        odd.style.grow = f32::NEG_INFINITY;
        odd.style.text.size = Some(f32::NAN);
        odd.style.fill = Some(wit::Color {
            mix: None,
            source: wit::Source::Role(wit::Role::Accent),
            alpha: f32::NAN,
        });
        odd.style.shadow = Some(wit::Shadow {
            dx: f32::NAN,
            dy: 1.0e30,
            blur: -5.0,
            color: wit::Color {
                mix: None,
                source: wit::Source::Role(wit::Role::Shadow),
                alpha: 7.0,
            },
        });
        let made = frame_out(frame(vec![odd]), &ModuleLimits::default()).expect("a page");
        let style = &made.root.fold()[0].style;
        assert_eq!(style.width, Length::Px(0.0));
        assert_eq!(style.height, Length::Percent(100.0));
        assert_eq!(style.padding[0], 0.0);
        assert_eq!(style.margin[3], -1.0e6);
        assert_eq!(style.grow, 0.0);
        assert_eq!(style.text.size, Some(1.0));
        assert_eq!(style.fill, Some(Role::Accent.alpha(1.0)));
        let shadow = style.shadow.expect("a shadow");
        assert_eq!((shadow.dx, shadow.dy, shadow.blur), (0.0, 1.0e6, 0.0));
        assert_eq!(shadow.color, Role::Shadow.alpha(1.0));
    }

    #[test]
    fn the_roles_and_values_a_page_can_say_are_read_as_the_engines_own() {
        use wit::Role as W;
        // The palette in the interface's order is the engine's, colour for colour.
        let palette = [
            W::Black,
            W::Red,
            W::Green,
            W::Yellow,
            W::Blue,
            W::Magenta,
            W::Cyan,
            W::White,
            W::BrightBlack,
            W::BrightRed,
            W::BrightGreen,
            W::BrightYellow,
            W::BrightBlue,
            W::BrightMagenta,
            W::BrightCyan,
            W::BrightWhite,
        ];
        for (at, role) in palette.iter().enumerate() {
            assert_eq!(role_out(role), Role::ANSI[at]);
        }
        assert_eq!(role_out(&W::Selection), Role::Selection);
        let role = |tone, alpha| wit::Color {
            mix: None,
            source: wit::Source::Role(tone),
            alpha,
        };
        assert_eq!(
            color_out(&role(W::BrightRed, 0.25)),
            Role::BrightRed.alpha(0.25)
        );
        // A value comes with both its forms, untouched, and its own opacity on top.
        let forms = |light: wit::Rgba, dark| wit::Color {
            mix: None,
            source: wit::Source::Rgba(wit::RgbaForms { light, dark }),
            alpha: 2.0,
        };
        let ink = wit::Rgba {
            r: 1,
            g: 2,
            b: 3,
            a: 4,
        };
        let night = wit::Rgba {
            r: 250,
            g: 251,
            b: 252,
            a: 255,
        };
        assert_eq!(
            color_out(&forms(ink, Some(night))),
            Color {
                source: Source::Rgba {
                    light: Rgba::new(1, 2, 3, 4),
                    dark: Some(Rgba::rgb(250, 251, 252)),
                },
                mix: None,
                alpha: 1.0,
            }
        );
        assert_eq!(
            color_out(&forms(ink, None)).source,
            Source::Rgba {
                light: Rgba::new(1, 2, 3, 4),
                dark: None,
            }
        );
    }

    #[test]
    fn a_page_past_any_limit_is_not_a_page() {
        let limits = ModuleLimits {
            nodes: 3,
            depth: 3,
            text: 8,
            tracks: 2,
            values: 2,
            ..ModuleLimits::default()
        };
        let refused =
            |page: wit::Frame| matches!(frame_out(page, &limits), Err(Fault::Malformed(_)));
        // Four elements where three are allowed.
        assert!(refused(frame(vec![
            container(3),
            container(0),
            container(0),
            container(0)
        ])));
        // Three deep is allowed and a fourth level is not (a chain of four, with room for them).
        let roomy = ModuleLimits {
            nodes: 10,
            ..limits.clone()
        };
        let chain = |n: u32| {
            (0..n)
                .map(|i| container(u32::from(i + 1 < n)))
                .collect::<Vec<_>>()
        };
        assert!(frame_out(frame(chain(3)), &roomy).is_ok());
        assert!(matches!(
            frame_out(frame(chain(4)), &roomy),
            Err(Fault::Malformed(_))
        ));
        // A line of text that long; a grid with that many tracks; a sparkline with that many values.
        let mut lists = Lists::default();
        let words = lists.words("123456789");
        assert!(refused(
            lists.frame(vec![node(wit::Content::Text(words), 0)])
        ));
        let mut lists = Lists::default();
        let mut grid = container(0);
        grid.style.columns = lists.tracks(&[wit::Track::Auto; 3]);
        assert!(refused(lists.frame(vec![grid])));
        let mut lists = Lists::default();
        let values = lists.values(&[1.0; 3]);
        let line = node(
            wit::Content::Spark(wit::Spark {
                values,
                color: wit::Color {
                    mix: None,
                    source: wit::Source::Role(wit::Role::Accent),
                    alpha: 1.0,
                },
                peak: None,
            }),
            0,
        );
        assert!(refused(lists.frame(vec![line])));
        // Children it has not got, children beyond the root, and nothing at all.
        assert!(refused(frame(vec![container(2), container(0)])));
        assert!(refused(frame(vec![container(0), container(0)])));
        assert!(refused(frame(Vec::new())));
    }

    /// A text an editor posted, as plain text: its places are bytes.
    #[derive(Debug)]
    struct Plain(String);

    impl Plain {
        fn word(&self, at: usize) -> bool {
            self.0
                .get(at..)
                .and_then(|rest| rest.chars().next())
                .is_some_and(char::is_alphanumeric)
        }
    }

    impl pencere_view::edit::TextSnapshot for Plain {
        fn version(&self) -> u64 {
            4
        }
        fn len_bytes(&self) -> usize {
            self.0.len()
        }
        fn len_lines(&self) -> usize {
            self.0.matches('\n').count() + 1
        }
        fn inside_character(&self, at: usize) -> bool {
            at <= self.0.len() && !self.0.is_char_boundary(at)
        }
        fn slice(&self, from: usize, to: usize) -> Option<String> {
            self.0.get(from..to).map(str::to_owned)
        }
        fn line_start(&self, line: usize) -> Option<usize> {
            if line == 0 {
                return Some(0);
            }
            self.0
                .match_indices('\n')
                .nth(line - 1)
                .map(|(at, _)| at + 1)
        }
        fn line_of(&self, at: usize) -> Option<usize> {
            self.0.get(..at).map(|before| before.matches('\n').count())
        }
        fn word_range(&self, at: usize) -> Option<(usize, usize)> {
            if !self.word(at) {
                return None;
            }
            let mut from = at;
            while let Some((start, _)) = self.0[..from]
                .char_indices()
                .next_back()
                .filter(|(_, c)| c.is_alphanumeric())
            {
                from = start;
            }
            let to = at
                + self.0[at..]
                    .char_indices()
                    .find(|(_, c)| !c.is_alphanumeric())
                    .map_or(self.0.len() - at, |(end, _)| end);
            Some((from, to))
        }
    }

    #[test]
    fn a_module_reads_the_text_of_an_editor_from_what_the_application_posted() {
        use pencere::view::layout::Host as _;
        let limits = ModuleLimits {
            editor_text: 6,
            ..ModuleLimits::default()
        };
        let mut host = Host::new(&limits, Arc::new(Unbounded));
        assert_eq!(host.editor_version(3), None);
        // Four bytes of two characters, a line break, and six of a word: eleven bytes.
        host.texts
            .insert(Id::new(3), Arc::new(Plain("ğü\nselect".into())));
        assert_eq!(host.editor_version(3), Some(4));
        assert_eq!(host.editor_length(3), Some(11));
        assert_eq!(host.editor_lines(3), Some(2));
        assert_eq!(host.editor_text(3, 0, 4), Ok(Some("ğü".into())));
        assert_eq!(host.line_start(3, 1), Some(5));
        assert_eq!(host.line_of(3, 7), Ok(Some(1)));
        assert_eq!(
            host.word_at(3, 7).map(|word| word.map(|w| (w.from, w.to))),
            Ok(Some((5, 11)))
        );
        // Past the end, the wrong way round, or more than a query answers with: none.
        assert_eq!(host.editor_text(3, 5, 99), Ok(None));
        assert_eq!(host.editor_text(3, 4, 2), Ok(None));
        assert_eq!(host.editor_text(3, 0, 11), Ok(None));
        assert_eq!(host.editor_text(4, 0, 1), Ok(None));
        // A place inside a character is the script's mistake: an error, not none.
        assert!(host.editor_text(3, 1, 4).is_err());
        assert!(host.editor_text(3, 0, 3).is_err());
        assert!(host.line_of(3, 1).is_err());
        assert!(host.word_at(3, 3).is_err());
    }

    #[test]
    fn what_an_editor_tells_reaches_the_module_as_it_was() {
        let edited = event_in(Event::Edit {
            editor: Id::new(3),
            edited: pencere_view::edit::Edited {
                version: 5,
                changes: vec![Change::new(1, 2, "ğ")],
                origin: Origin::Undo,
                tag: Some("disk".into()),
            },
        });
        let wit::Event::Edit(edited) = edited else {
            panic!("an edit, not {edited:?}");
        };
        assert_eq!((edited.editor, edited.version), (3, 5));
        assert!(matches!(edited.origin, wit::Origin::Undo));
        assert_eq!(edited.tag.as_deref(), Some("disk"));
        let change = &edited.changes[0];
        assert_eq!(
            (change.from, change.to, change.insert.as_str()),
            (1, 2, "ğ")
        );
        let pressed = event_in(Event::Pointer {
            input: Input::Press {
                at: Point::new(1.0, 2.0),
                button: Button::Left,
                mods: Mods::default(),
                count: 2,
            },
            place: pencere_view::Place {
                editor: Id::new(3),
                at: 7,
                inside: true,
                version: 4,
            },
        });
        let wit::Event::EditorPointer(pointer) = pressed else {
            panic!("an editor's pointer event, not {pressed:?}");
        };
        assert_eq!((pointer.place.editor, pointer.place.at), (3, 7));
        assert_eq!((pointer.place.inside, pointer.place.version), (true, 4));
        assert!(matches!(
            pointer.input,
            wit::PointerInput::Press(wit::Press { count: 2, .. })
        ));
        let refused = event_in(Event::EditorRefused {
            editor: Id::new(3),
            refusal: Refusal::StaleVersion,
        });
        assert!(matches!(
            refused,
            wit::Event::EditorRefused(wit::EditorRefused {
                editor: 3,
                reason: wit::Refusal::StaleVersion,
            })
        ));
        let found = event_in(Event::Found {
            editor: Id::new(3),
            found: pencere_view::edit::Found {
                version: 9,
                count: 12,
                current: Some(3),
                more: true,
            },
        });
        assert!(matches!(
            found,
            wit::Event::Found(wit::Found {
                editor: 3,
                version: 9,
                count: 12,
                current: Some(3),
                more: true,
            })
        ));
    }

    #[test]
    fn what_a_reply_asks_of_editors_is_read_and_held_to_what_a_reply_may_hand_them() {
        let limits = ModuleLimits {
            editor_text: 8,
            editor_decorations: 2,
            ..ModuleLimits::default()
        };
        let reply = |editor: Vec<wit::EditorAsk>| wit::Reply {
            redraw: false,
            close: false,
            menu: None,
            keyboard: None,
            fill: Vec::new(),
            copy: None,
            copy_files: None,
            cursor: wit::Cursor::Arrow,
            editor,
            browser: Vec::new(),
            open: None,
            wake: None,
            text_size: None,
            clear_selection: false,
            haptic: None,
            sound: Vec::new(),

            panel: None,
        };
        let ask = |ask: wit::EditorAskKind| wit::EditorAsk { editor: 3, ask };
        let fold = || wit::Decoration {
            from: 0,
            to: 4,
            mark: wit::Mark::Fold,
        };
        let read = reply_out(
            reply(vec![
                ask(wit::EditorAskKind::Load(wit::Load {
                    text: "abc".into(),
                    more: true,
                })),
                ask(wit::EditorAskKind::Change(wit::ChangeSet {
                    base: 2,
                    changes: vec![wit::Change {
                        from: 0,
                        to: 1,
                        insert: "x".into(),
                    }],
                    history: false,
                    // Counted with the text: 3 + 1 + 2 + 1 of the 8 bytes.
                    tag: Some("re".into()),
                })),
                ask(wit::EditorAskKind::Command(wit::EditorCommand::Undo)),
                ask(wit::EditorAskKind::Decorate(wit::Decorate {
                    layer: "f".into(),
                    version: 2,
                    from: 0,
                    to: 9,
                    decorations: vec![fold()],
                })),
            ]),
            &limits,
        )
        .expect("within the limits");
        assert_eq!(
            read.editor,
            vec![
                (
                    Id::new(3),
                    EditorAsk::Load {
                        text: "abc".into(),
                        more: true
                    }
                ),
                (
                    Id::new(3),
                    EditorAsk::Change {
                        base: 2,
                        changes: vec![Change::new(0, 1, "x")],
                        history: false,
                        tag: Some("re".into()),
                    }
                ),
                (Id::new(3), EditorAsk::Command(EditCommand::Undo)),
                (
                    Id::new(3),
                    EditorAsk::Decorate(Decorate {
                        layer: "f".into(),
                        version: 2,
                        from: 0,
                        to: 9,
                        decorations: vec![Decoration::new(0, 4, Mark::Fold)],
                    })
                ),
            ]
        );
        // More text than a reply may hand the editors, together, is not a reply.
        let much = reply(vec![
            ask(wit::EditorAskKind::Load(wit::Load {
                text: "abcde".into(),
                more: true,
            })),
            ask(wit::EditorAskKind::Command(wit::EditorCommand::Insert(
                "1234".into(),
            ))),
        ]);
        assert!(matches!(reply_out(much, &limits), Err(Fault::Malformed(_))));
        // What a replacement puts in is text it hands them too.
        let replaced = reply(vec![
            ask(wit::EditorAskKind::Command(wit::EditorCommand::Replace(
                "abcde".into(),
            ))),
            ask(wit::EditorAskKind::Command(wit::EditorCommand::ReplaceAll(
                "1234".into(),
            ))),
        ]);
        assert!(matches!(
            reply_out(replaced, &limits),
            Err(Fault::Malformed(_))
        ));
        let many = reply(vec![ask(wit::EditorAskKind::Decorate(wit::Decorate {
            layer: "f".into(),
            version: 2,
            from: 0,
            to: 9,
            decorations: vec![fold(), fold(), fold()],
        }))]);
        assert!(matches!(reply_out(many, &limits), Err(Fault::Malformed(_))));
    }

    #[test]
    fn a_reply_past_a_limit_is_refused_and_one_within_them_is_read() {
        let limits = ModuleLimits {
            menu: 2,
            text: 4,
            ..ModuleLimits::default()
        };
        let reply = |menu: Option<wit::Menu>, copy: Option<String>| wit::Reply {
            redraw: true,
            close: false,
            menu,
            keyboard: Some(wit::Keyboard::Field(7)),
            fill: vec![
                wit::FieldFill {
                    field: 7,
                    text: Some(String::new()),
                    select: None,
                },
                wit::FieldFill {
                    field: 8,
                    text: None,
                    select: Some(wit::ByteRange { from: 5, to: 1 }),
                },
            ],
            copy,
            copy_files: None,
            cursor: wit::Cursor::Pointer,
            editor: Vec::new(),
            browser: Vec::new(),
            open: None,
            wake: None,
            text_size: None,
            clear_selection: false,
            haptic: None,
            sound: Vec::new(),

            panel: None,
        };
        // A menu as a module writes it: the titles are one string and each entry names its part.
        // `None` is a line between entries.
        let menu = |entries: &[Option<&str>]| {
            let mut titles = String::new();
            let entries = entries
                .iter()
                .map(|entry| match entry {
                    None => wit::MenuEntry::Separator,
                    Some(title) => {
                        let start = titles.len() as u32;
                        titles.push_str(title);
                        wit::MenuEntry::Item(wit::MenuItem {
                            title: wit::Slice {
                                start,
                                len: title.len() as u32,
                            },
                            keys: Some(wit::Shortcut {
                                key: wit::Key::Character('x'),
                                mods: wit::Mods {
                                    shift: false,
                                    control: true,
                                    alt: false,
                                    command: false,
                                },
                            }),
                            enabled: true,
                        })
                    }
                })
                .collect();
            wit::Menu {
                at: wit::Point {
                    x: 1.0,
                    y: f32::NAN,
                },
                entries,
                titles,
                serial: 9,
            }
        };
        let read = reply_out(
            reply(Some(menu(&[Some("go"), None])), Some("id".into())),
            &limits,
        )
        .expect("a reply");
        assert_eq!(read.keyboard, Some(Keyboard::Field(Id::new(7))));
        assert_eq!(
            read.fill,
            [
                (Id::new(7), Fill::text("")),
                (
                    Id::new(8),
                    Fill::selection(std::ops::Range { start: 5, end: 1 })
                )
            ]
        );
        assert_eq!(read.cursor, Cursor::Pointer);
        assert_eq!(read.copy.as_deref(), Some("id"));
        let menu_read = read.menu.expect("a menu");
        assert_eq!((menu_read.at.x, menu_read.at.y), (1.0, 0.0));
        assert!(matches!(
            menu_read.entries.as_slice(),
            [MenuEntry::Item { title, keys: Some(keys), .. }, MenuEntry::Separator]
                if title == "go" && keys.key == Key::Character('x') && keys.mods.control
        ));
        assert!(
            reply_out(
                reply(Some(menu(&[Some("a"), Some("b"), Some("c")])), None),
                &limits
            )
            .is_err()
        );
        assert!(reply_out(reply(Some(menu(&[Some("too long")])), None), &limits).is_err());
        assert!(reply_out(reply(None, Some("x".repeat(65))), &limits).is_err());
        // A title that names a part past the titles, or one that ends inside a character.
        let mut past = menu(&[Some("go")]);
        past.titles.truncate(1);
        assert!(reply_out(reply(Some(past), None), &limits).is_err());
        let mut inside = menu(&[Some("é")]);
        if let wit::MenuEntry::Item(item) = &mut inside.entries[0] {
            item.title.len = 1;
        }
        assert!(reply_out(reply(Some(inside), None), &limits).is_err());
    }

    #[test]
    fn a_reply_asks_for_a_panel_and_its_name_is_held_to_the_length_of_a_text() {
        let reply = |panel: Option<wit::Panel>| wit::Reply {
            redraw: false,
            close: false,
            menu: None,
            keyboard: None,
            fill: Vec::new(),
            copy: None,
            copy_files: None,
            cursor: wit::Cursor::Arrow,
            editor: Vec::new(),
            browser: Vec::new(),
            open: None,
            wake: None,
            text_size: None,
            clear_selection: false,
            haptic: None,
            sound: Vec::new(),
            panel,
        };
        // A text of a reply is at most sixteen lines' worth.
        let limits = ModuleLimits {
            text: 1,
            ..ModuleLimits::default()
        };
        let pick = reply_out(
            reply(Some(wit::Panel::Pick(wit::PickPanel { multiple: true }))),
            &limits,
        )
        .expect("a reply");
        assert_eq!(pick.panel, Some(Panel::Pick { multiple: true }));
        let save = reply_out(
            reply(Some(wit::Panel::Save(wit::SavePanel {
                name: "a.txt".into(),
                type_: Some("text/plain".into()),
            }))),
            &ModuleLimits::default(),
        )
        .expect("a reply");
        assert_eq!(
            save.panel,
            Some(Panel::Save {
                name: "a.txt".into(),
                media_type: Some("text/plain".into()),
            })
        );
        assert!(
            reply_out(
                reply(Some(wit::Panel::Save(wit::SavePanel {
                    name: "a name that is too long".into(),
                    type_: None,
                }))),
                &limits,
            )
            .is_err()
        );
        assert_eq!(
            reply_out(reply(None), &limits).expect("a reply").panel,
            None
        );
    }

    #[test]
    fn what_the_host_may_open_is_handed_on_and_the_rest_is_dropped_without_failing_the_page() {
        // A text of a reply is held to 64 bytes here: what is to be opened is held to the rule of
        // the wire, not to that, and what is past the rule is dropped, never a fault.
        let limits = ModuleLimits {
            text: 4,
            ..ModuleLimits::default()
        };
        let reply = |open: Option<wit::Open>| wit::Reply {
            redraw: true,
            close: false,
            menu: None,
            keyboard: None,
            fill: Vec::new(),
            copy: None,
            copy_files: None,
            cursor: wit::Cursor::Arrow,
            editor: Vec::new(),
            browser: Vec::new(),
            open,
            wake: None,
            text_size: None,
            clear_selection: false,
            haptic: None,
            sound: Vec::new(),

            panel: None,
        };
        let read = |target: wit::OpenTarget, outside: bool| {
            reply_out(reply(Some(wit::Open { target, outside })), &limits)
                .expect("a reply")
                .open
        };
        let url = |url: &str| wit::OpenTarget::Url(url.to_owned());
        let file = |path: &str, line, column| {
            wit::OpenTarget::File(wit::OpenFile {
                path: path.to_owned(),
                line,
                column,
            })
        };
        let at_the_limit = format!("https://example.com/{}", "a".repeat(8192 - 20));
        for good in [
            "https://example.com/docs",
            "HTTP://example.com",
            at_the_limit.as_str(),
        ] {
            for outside in [false, true] {
                let target = OpenTarget::Url(good.to_owned());
                assert_eq!(read(url(good), outside), Some(Open { target, outside }));
            }
        }
        for bad in [
            "file:///etc/passwd",
            "javascript:alert(1)",
            "mailto:a@example.com",
            "https://example.com/a b",
            "https://example.com/café",
            "https://example.com/\n",
            "",
            &format!("{at_the_limit}a"),
        ] {
            assert_eq!(read(url(bad), false), None, "{bad:?}");
        }
        assert_eq!(
            read(file("/home/me/a b.txt", Some(12), Some(3)), false),
            Some(Open {
                target: OpenTarget::File {
                    path: "/home/me/a b.txt".into(),
                    line: Some(12),
                    column: Some(3),
                },
                outside: false,
            })
        );
        assert_eq!(
            read(wit::OpenTarget::Folder("/home/me".into()), false),
            Some(Open {
                target: OpenTarget::Folder("/home/me".into()),
                outside: false,
            })
        );
        for bad in [
            file("notes.txt", None, None),
            file("/a\nb", None, None),
            file("/a", Some(0), None),
            file("/a", None, Some(3)),
            file(&format!("/{}", "a".repeat(4096)), None, None),
            wit::OpenTarget::Folder("src".into()),
        ] {
            assert_eq!(read(bad.clone(), false), None, "{bad:?}");
        }
        // Outside, a file and a folder are the program's to open, on its own machine.
        assert_eq!(read(file("/a", None, None), true), None);
        assert_eq!(read(wit::OpenTarget::Folder("/a".into()), true), None);
        // Dropped, it leaves the rest of the reply as it was.
        let dropped = reply_out(
            reply(Some(wit::Open {
                target: url("ssh://host"),
                outside: false,
            })),
            &limits,
        )
        .expect("a reply");
        assert!(dropped.redraw);
        assert_eq!(reply_out(reply(None), &limits).expect("a reply").open, None);
    }

    #[test]
    fn a_wake_is_a_number_of_seconds_and_anything_else_is_not_a_reply_or_a_page() {
        let reply = |wake: Option<f64>| wit::Reply {
            redraw: false,
            close: false,
            menu: None,
            keyboard: None,
            fill: Vec::new(),
            copy: Some("kept".into()),
            copy_files: None,
            cursor: wit::Cursor::Arrow,
            editor: Vec::new(),
            browser: Vec::new(),
            open: None,
            wake,
            text_size: None,
            clear_selection: false,
            haptic: None,
            sound: Vec::new(),

            panel: None,
        };
        let limits = ModuleLimits::default();
        // What a module asks is handed on as it asked it, with the rest of the reply.
        let woken = reply_out(reply(Some(0.25)), &limits).expect("a reply");
        assert_eq!(woken.wake, Some(0.25));
        assert_eq!(woken.copy.as_deref(), Some("kept"));
        assert_eq!(
            reply_out(reply(Some(0.0)), &limits).expect("a reply").wake,
            Some(0.0)
        );
        let negative_zero = reply_out(reply(Some(-0.0)), &limits).expect("a reply");
        assert!(negative_zero.wake.is_some_and(f64::is_sign_positive));
        assert_eq!(reply_out(reply(None), &limits).expect("a reply").wake, None);
        // A time that is not a number of seconds is the module's mistake: what carries it is not a
        // reply, and the page is closed for it as for any reply that is not one.
        for bad in [-1.0, f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
            let Err(Fault::Malformed(why)) = reply_out(reply(Some(bad)), &limits) else {
                panic!("a wake of {bad} is not a reply");
            };
            assert!(why.contains("asks to be woken"), "{why}");
        }
        // A frame asks the same way, held to the same rule.
        let mut page = frame(vec![container(0)]);
        page.wake = Some(2.0);
        assert_eq!(frame_out(page, &limits).expect("a page").wake, Some(2.0));
        let mut page = frame(vec![container(0)]);
        page.wake = Some(-3.0);
        assert!(matches!(frame_out(page, &limits), Err(Fault::Malformed(_))));
        // And the time of a wake reaches the module as it was.
        assert!(matches!(
            event_in(Event::Wake { now: 12.5 }),
            wit::Event::Wake(now) if now == 12.5
        ));
    }

    #[test]
    fn what_a_trackpad_and_a_mouse_did_reaches_the_module_as_what_it_was() {
        use pencere_view::GesturePhase;
        let at = Point::new(3.0, 4.0);
        let held = Mods {
            command: true,
            ..Mods::default()
        };
        assert!(matches!(
            event_in(Event::Input(Input::Magnify {
                at,
                by: -0.5,
                phase: GesturePhase::Begin,
                mods: held,
            })),
            wit::Event::Magnify(wit::Magnify {
                by,
                phase: wit::GesturePhase::Begin,
                mods: wit::Mods { command: true, .. },
                ..
            }) if by == -0.5
        ));
        assert!(matches!(
            event_in(Event::Input(Input::Rotate {
                at,
                degrees: 12.0,
                phase: GesturePhase::End,
                mods: Mods::default(),
            })),
            wit::Event::Rotate(wit::Rotate {
                degrees,
                phase: wit::GesturePhase::End,
                ..
            }) if degrees == 12.0
        ));
        assert!(matches!(
            event_in(Event::Input(Input::SmartMagnify { at })),
            wit::Event::SmartMagnify(wit::Point { x, y }) if (x, y) == (3.0, 4.0)
        ));
        assert!(matches!(
            event_in(Event::Input(Input::Swipe { dx: -1, dy: 0 })),
            wit::Event::Swipe(wit::Swipe { dx: -1, dy: 0 })
        ));
        assert!(matches!(
            event_in(Event::Input(Input::Pressure {
                at,
                stage: 2,
                pressure: 0.75,
            })),
            wit::Event::Pressure(wit::Pressure { stage: 2, pressure, .. }) if pressure == 0.75
        ));
        // A button beyond the third is its own event, down and up, and never a press or a release.
        for (down, told) in [(true, "press"), (false, "release")] {
            let event = event_in(Event::Input(Input::Extra {
                at,
                button: 5,
                down,
                mods: held,
            }));
            match event {
                wit::Event::ExtraPress(extra) | wit::Event::ExtraRelease(extra) => {
                    assert_eq!(extra.button, 5);
                    assert!(extra.mods.command);
                    assert_eq!(told == "press", down);
                }
                other => panic!("{other:?}"),
            }
        }
        // Every phase of a turn of the wheel is told, the end of the fingers and of the coasting both
        // as the end.
        for (phase, told) in [
            (Phase::Wheel, wit::ScrollPhase::Wheel),
            (Phase::Begin, wit::ScrollPhase::Begin),
            (Phase::Move, wit::ScrollPhase::Move),
            (Phase::Lift, wit::ScrollPhase::End),
            (Phase::Stop, wit::ScrollPhase::End),
            (Phase::Coast, wit::ScrollPhase::Coast),
        ] {
            let event = event_in(Event::Input(Input::Scroll {
                at,
                dx: 1.0,
                dy: 2.0,
                phase,
                precise: true,
                mods: held,
            }));
            let wit::Event::Scroll(scroll) = event else {
                panic!("{event:?}")
            };
            assert!(scroll.phase == told && scroll.precise && scroll.mods.command);
        }
        // Over an editor the pointer carries its modifiers too.
        let place = pencere_view::Place {
            editor: Id::named("e"),
            at: 0,
            inside: false,
            version: 0,
        };
        let event = event_in(Event::Pointer {
            input: Input::Move { at, mods: held },
            place,
        });
        assert!(matches!(
            event,
            wit::Event::EditorPointer(wit::EditorPointer {
                input: wit::PointerInput::Move(wit::PointerMove {
                    mods: wit::Mods { command: true, .. },
                    ..
                }),
                ..
            })
        ));
        let event = event_in(Event::Pointer {
            input: Input::Release {
                at,
                button: Button::Left,
                mods: held,
            },
            place,
        });
        assert!(matches!(
            event,
            wit::Event::EditorPointer(wit::EditorPointer {
                input: wit::PointerInput::Release(wit::Release {
                    mods: wit::Mods { command: true, .. },
                    ..
                }),
                ..
            })
        ));
    }

    #[test]
    fn what_the_person_did_reaches_the_module_as_what_it_was() {
        let at = Point::new(3.0, 4.0);
        assert!(matches!(
            event_in(Event::Input(Input::Move { at, mods: Mods::default() })),
            wit::Event::PointerMove(wit::PointerMove { at: wit::Point { x, y }, .. })
                if (x, y) == (3.0, 4.0)
        ));
        assert!(matches!(
            event_in(Event::Input(Input::Press {
                at,
                button: Button::Right,
                mods: Mods {
                    shift: true,
                    control: false,
                    alt: true,
                    command: false
                },
                count: 2,
            })),
            wit::Event::Press(wit::Press {
                button: wit::Button::Right,
                count: 2,
                mods: wit::Mods {
                    shift: true,
                    alt: true,
                    control: false,
                    command: false
                },
                ..
            })
        ));
        assert!(matches!(
            event_in(Event::Input(Input::Key {
                key: Key::Character('ç'),
                base: None,
                mods: Mods::default()
            })),
            wit::Event::Key(wit::KeyPress {
                key: wit::Key::Character('ç'),
                ..
            })
        ));
        assert!(matches!(
            event_in(Event::Text { field: Id::new(7), text: "api".into() }),
            wit::Event::Text(wit::FieldText { field: 7, text }) if text == "api"
        ));
        assert!(matches!(
            event_in(Event::Focus(Some(Id::new(7)))),
            wit::Event::Focus(Some(7))
        ));
        assert!(matches!(
            event_in(Event::Input(Input::Scroll {
                at,
                dx: 5.0,
                dy: -2.0,
                phase: Phase::Wheel,
                precise: false,
                mods: Mods::default(),
            })),
            wit::Event::Scroll(wit::Scroll { dx, dy, .. }) if (dx, dy) == (5.0, -2.0)
        ));
        assert!(matches!(
            event_in(Event::Input(Input::Key {
                key: Key::Function(12),
                base: None,
                mods: Mods::default()
            })),
            wit::Event::Key(wit::KeyPress {
                key: wit::Key::Function(12),
                ..
            })
        ));
        assert!(matches!(
            event_in(Event::MenuPick {
                serial: 4,
                index: usize::MAX
            }),
            wit::Event::MenuPick(wit::MenuPick {
                serial: 4,
                index: u32::MAX
            })
        ));
        assert!(matches!(
            event_in(Event::Input(Input::Release {
                at,
                button: Button::Middle,
                mods: Mods::default(),
            })),
            wit::Event::Release(wit::Release {
                button: wit::Button::Middle,
                ..
            })
        ));
        assert!(matches!(
            event_in(Event::Input(Input::KeyUp {
                key: Key::Character('a'),
                base: None,
                mods: Mods::default()
            })),
            wit::Event::KeyUp(wit::KeyPress {
                key: wit::Key::Character('a'),
                ..
            })
        ));
        assert!(matches!(
            event_in(Event::Input(Input::Mods(Mods {
                alt: true,
                ..Mods::default()
            }))),
            wit::Event::Mods(wit::Mods { alt: true, .. })
        ));
        assert!(matches!(
            event_in(Event::Command(Id::new(9))),
            wit::Event::Command(9)
        ));
        assert!(matches!(
            event_in(Event::Files {
                at,
                source: FileSource::Drop,
                entries: Vec::new(),
                paths: vec!["/tmp/a b.png".into()],
                moving: false,
            }),
            wit::Event::Files(wit::DroppedFiles { paths, .. }) if paths == ["/tmp/a b.png"]
        ));
        // A file the person gave, with its handle and what the host knows of it.
        let given = event_in(Event::Files {
            at,
            source: FileSource::Paste,
            entries: vec![pencere_view::FileEntry {
                handle: Some("0".repeat(32)),
                name: "a.png".into(),
                size: 3,
                media_type: "image/png".into(),
                path: None,
                folder: false,
                mark: None,
                token: None,
            }],
            paths: Vec::new(),
            moving: false,
        });
        let wit::Event::Files(given) = given else {
            panic!("not files");
        };
        assert!(matches!(given.source, wit::FileSource::Paste));
        assert_eq!(
            given.entries[0].handle.as_deref(),
            Some("0".repeat(32).as_str())
        );
        assert_eq!(given.entries[0].type_, "image/png");
        assert!(matches!(
            event_in(Event::FilesOver { at, count: 2 }),
            wit::Event::FilesOver(wit::FilesOver { count: 2, .. })
        ));
        assert!(matches!(event_in(Event::FilesLeft), wit::Event::FilesLeft));
        assert!(matches!(
            event_in(Event::LinkDropped {
                at,
                url: "https://example.com/a".into(),
            }),
            wit::Event::LinkDropped(wit::LinkDropped { url, .. }) if url == "https://example.com/a"
        ));
        assert!(matches!(
            event_in(Event::Saving(Some(pencere_view::Saving {
                handle: "1".repeat(32),
                name: "a.txt".into(),
            }))),
            wit::Event::Saving(Some(wit::Saving { name, .. })) if name == "a.txt"
        ));
        assert!(matches!(
            event_in(Event::Saving(None)),
            wit::Event::Saving(None)
        ));
    }

    fn accent() -> wit::Color {
        wit::Color {
            mix: None,
            source: wit::Source::Role(wit::Role::Accent),
            alpha: 1.0,
        }
    }

    #[test]
    fn texts_of_many_looks_canvases_commands_and_what_a_page_says_of_itself_are_read() {
        let mut lists = Lists::default();
        let one = lists.words("run ");
        let two = lists.words("make");
        let start = lists.spans.len() as u32;
        lists.spans.push(wit::Span {
            text: one,
            color: None,
            weight: None,
            italic: None,
            underline: None,
            strike: None,
            family: None,
            background: None,
            link: None,
        });
        lists.spans.push(wit::Span {
            text: two,
            color: Some(accent()),
            weight: Some(1000),
            italic: Some(true),
            underline: None,
            strike: None,
            family: Some(wit::Family::Terminal),
            background: None,
            link: Some(5),
        });
        let rich = node(wit::Content::Rich(wit::Slice { start, len: 2 }), 0);

        lists.segments.extend([
            wit::Segment::MoveTo(wit::Point { x: 0.0, y: 0.0 }),
            wit::Segment::LineTo(wit::Point {
                x: f32::NAN,
                y: 4.0,
            }),
            wit::Segment::Close,
        ]);
        lists.paths.push(wit::Path {
            segments: wit::Slice { start: 0, len: 3 },
            fill: None,
            stroke: Some(wit::Stroke {
                width: -2.0,
                brush: wit::Brush::Color(accent()),
                dash: nothing(),
                dash_offset: 0.0,
                cap: wit::Cap::Round,
                join: wit::Join::Round,
            }),
            crisp: false,
            blend: wit::Blend::Normal,
            shadow: None,
            transform: None,
        });
        let mut canvas = node(wit::Content::Canvas(wit::Slice { start: 0, len: 1 }), 0);
        canvas.style.overlay = true;
        canvas.style.anchor = Some(wit::Anchor {
            to: 3,
            side: wit::Side::Above,
            align: wit::Align::End,
            gap: 4.0,
        });
        canvas.style.gradient = Some(wit::Gradient {
            angle: f32::NAN,
            start: accent(),
            end: accent(),
        });

        let title = lists.words("Find");
        lists.commands.push(wit::Command {
            id: 11,
            title,
            keys: vec![
                wit::Shortcut {
                    key: wit::Key::Function(99),
                    mods: wit::Mods {
                        shift: false,
                        control: false,
                        alt: false,
                        command: true,
                    },
                },
                wit::Shortcut {
                    key: wit::Key::PageDown,
                    mods: wit::Mods {
                        shift: false,
                        control: true,
                        alt: false,
                        command: false,
                    },
                },
            ],
            enabled: false,
        });
        let mut root = container(2);
        root.commands = wit::Slice { start: 0, len: 1 };
        root.focused = true;
        root.draggable = true;
        root.drop_target = true;
        root.role = Some(wit::AccessibleRole::Heading(9));
        let value = lists.words("40%");
        root.state.value = Some(value);
        root.state.checked = Some(true);

        let made = frame_out(
            lists.frame(vec![root, rich, canvas]),
            &ModuleLimits::default(),
        )
        .expect("a page");
        let nodes = made.root.fold();
        let meta = &nodes[0].meta;
        assert_eq!(meta.role, Some(AccessibleRole::Heading(6)));
        assert_eq!(meta.state.value.as_deref(), Some("40%"));
        assert_eq!(meta.state.checked, Some(true));
        assert!(meta.focused && meta.draggable && meta.drop_target);
        assert_eq!(meta.commands.len(), 1);
        let command = &meta.commands[0];
        assert_eq!((command.id, command.title.as_str()), (Id::new(11), "Find"));
        assert!(!command.enabled);
        assert_eq!(command.keys.len(), 2);
        assert_eq!(command.keys[0].key, Key::Function(20));
        assert!(command.keys[0].mods.command);
        assert_eq!(command.keys[1].key, Key::PageDown);

        let Kind::Rich(spans) = &nodes[1].kind else {
            panic!("a text of many looks");
        };
        assert_eq!(spans.len(), 2);
        assert_eq!(spans[0].text, "run ");
        assert_eq!(spans[1].text, "make");
        assert_eq!(spans[1].weight, Some(900));
        assert_eq!(spans[1].link, Some(Id::new(5)));
        assert_eq!(spans[1].family, Some(Family::Terminal));

        let Kind::Canvas(paths) = &nodes[2].kind else {
            panic!("a canvas");
        };
        assert_eq!(
            paths[0].segments,
            vec![
                Segment::Move(Point::new(0.0, 0.0)),
                Segment::Line(Point::new(0.0, 4.0)),
                Segment::Close
            ]
        );
        assert_eq!(
            paths[0].stroke.as_ref().map(|stroke| stroke.width),
            Some(0.0)
        );
        let style = &nodes[2].style;
        assert!(style.overlay);
        let anchor = style.anchor.expect("an anchor");
        assert_eq!(
            (anchor.to, anchor.side, anchor.align, anchor.gap),
            (Id::new(3), Side::Above, Align::End, 4.0)
        );
        assert_eq!(style.gradient.map(|gradient| gradient.angle), Some(180.0));
    }

    #[test]
    fn a_text_of_more_parts_or_a_path_of_more_steps_than_the_limits_is_not_a_page() {
        let limits = ModuleLimits {
            parts: 2,
            values: 2,
            ..ModuleLimits::default()
        };
        let mut lists = Lists::default();
        for _ in 0..3 {
            let words = lists.words("a");
            lists.spans.push(wit::Span {
                text: words,
                color: None,
                weight: None,
                italic: None,
                underline: None,
                strike: None,
                family: None,
                background: None,
                link: None,
            });
        }
        let rich = node(wit::Content::Rich(wit::Slice { start: 0, len: 3 }), 0);
        assert!(matches!(
            frame_out(lists.frame(vec![rich]), &limits),
            Err(Fault::Malformed(why)) if why.contains("a text of many looks of 3 items")
        ));

        let mut lists = Lists::default();
        lists.segments.extend([
            wit::Segment::Close,
            wit::Segment::Close,
            wit::Segment::Close,
        ]);
        lists.paths.push(wit::Path {
            segments: wit::Slice { start: 0, len: 3 },
            fill: None,
            stroke: None,
            crisp: false,
            blend: wit::Blend::Normal,
            shadow: None,
            transform: None,
        });
        let canvas = node(wit::Content::Canvas(wit::Slice { start: 0, len: 1 }), 0);
        assert!(matches!(
            frame_out(lists.frame(vec![canvas]), &limits),
            Err(Fault::Malformed(why)) if why.contains("a path of 3 items")
        ));

        // A part past the end of its list is no part.
        let canvas = node(wit::Content::Canvas(wit::Slice { start: 0, len: 1 }), 0);
        assert!(matches!(
            frame_out(frame(vec![canvas]), &limits),
            Err(Fault::Malformed(_))
        ));
    }

    #[test]
    fn the_effects_of_a_path_come_out_as_the_engine_has_them_and_too_many_stops_or_lengths_are_no_page()
     {
        let limits = ModuleLimits::default();
        let dim = wit::Color {
            mix: None,
            source: wit::Source::Role(wit::Role::Dim),
            alpha: 1.0,
        };
        let at = |x: f32, y: f32| wit::Point { x, y };
        let canvas = || node(wit::Content::Canvas(wit::Slice { start: 0, len: 1 }), 0);
        let path = |fill: Option<wit::Brush>, stroke: Option<wit::Stroke>| wit::Path {
            segments: wit::Slice { start: 0, len: 1 },
            fill,
            stroke,
            crisp: false,
            blend: wit::Blend::Add,
            shadow: Some(wit::Shadow {
                dx: 1.0,
                dy: 2.0,
                blur: -3.0,
                color: dim,
            }),
            transform: Some(wit::Transform {
                scale_x: 2.0,
                scale_y: 1.0,
                rotate: 90.0,
                translate_x: 10.0,
                translate_y: 0.0,
                origin: at(0.0, 0.0),
            }),
        };
        let slice = |start: u32, len: u32| wit::Slice { start, len };

        let mut lists = Lists::default();
        lists.segments.push(wit::Segment::Close);
        lists.stops.extend([
            wit::Stop {
                offset: 0.0,
                color: accent(),
            },
            wit::Stop {
                offset: 3.0,
                color: dim,
            },
        ]);
        lists.numbers.extend([3.0, f32::NAN]);
        lists.paths.push(path(
            Some(wit::Brush::Linear(wit::LinearGradient {
                start: at(0.0, 0.0),
                end: at(10.0, 0.0),
                stops: slice(0, 2),
            })),
            Some(wit::Stroke {
                width: 2.0,
                brush: wit::Brush::Radial(wit::RadialGradient {
                    center: at(5.0, 5.0),
                    radius: -1.0,
                    stops: slice(0, 1),
                }),
                dash: slice(0, 2),
                dash_offset: 1.0,
                cap: wit::Cap::Butt,
                join: wit::Join::Miter,
            }),
        ));
        let made = frame_out(lists.frame(vec![canvas()]), &limits).expect("a page");
        let nodes = made.root.fold();
        let Kind::Canvas(paths) = &nodes[0].kind else {
            panic!("a canvas");
        };
        let path = &paths[0];
        assert_eq!(
            path.fill,
            Some(Brush::Linear {
                from: Point::new(0.0, 0.0),
                to: Point::new(10.0, 0.0),
                stops: vec![Stop::new(0.0, Role::Accent), Stop::new(1.0, Role::Dim),],
            }),
            "an offset past the end is at the end"
        );
        let stroke = path.stroke.as_ref().expect("a line");
        assert_eq!(
            stroke.brush,
            Brush::Radial {
                center: Point::new(5.0, 5.0),
                radius: 0.0,
                stops: vec![Stop::new(0.0, Role::Accent)],
            }
        );
        assert_eq!(
            (
                stroke.dash.clone(),
                stroke.dash_offset,
                stroke.cap,
                stroke.join
            ),
            (vec![], 1.0, Cap::Butt, Join::Miter),
            "a length that is not a number makes a line with no gaps"
        );
        assert_eq!(path.blend, Blend::Add);
        let shadow = path.shadow.expect("a shadow");
        assert_eq!((shadow.dx, shadow.dy, shadow.blur), (1.0, 2.0, 0.0));
        assert_eq!(
            path.transform,
            Matrix::from_parts((2.0, 1.0), 90.0, (10.0, 0.0), Point::new(0.0, 0.0))
        );

        // A point of a gradient that is not a number is kept: the gradient is its last colour.
        let mut lists = Lists::default();
        lists.segments.push(wit::Segment::Close);
        lists.stops.push(wit::Stop {
            offset: 0.0,
            color: accent(),
        });
        lists
            .paths
            .push(path_with(Some(wit::Brush::Linear(wit::LinearGradient {
                start: at(f32::NAN, 0.0),
                end: at(10.0, 1.0e9),
                stops: slice(0, 1),
            }))));
        let made = frame_out(lists.frame(vec![canvas()]), &limits).expect("a page");
        let nodes = made.root.fold();
        let Kind::Canvas(paths) = &nodes[0].kind else {
            panic!("a canvas");
        };
        let Some(Brush::Linear { from, to, .. }) = &paths[0].fill else {
            panic!("a linear gradient: {:?}", paths[0].fill);
        };
        assert!(from.x.is_nan() && from.y == 0.0 && (to.x, to.y) == (10.0, 1.0e6));

        // A gradient of more stops than a page may say, and a dash of more lengths.
        let mut lists = Lists::default();
        lists.segments.push(wit::Segment::Close);
        lists.stops.extend((0..17).map(|_| wit::Stop {
            offset: 0.5,
            color: accent(),
        }));
        lists.numbers.extend([1.0; 17]);
        lists
            .paths
            .push(path_with(Some(wit::Brush::Radial(wit::RadialGradient {
                center: at(0.0, 0.0),
                radius: 4.0,
                stops: slice(0, 17),
            }))));
        assert!(matches!(
            frame_out(lists.frame(vec![canvas()]), &limits),
            Err(Fault::Malformed(why)) if why.contains("a gradient of 17 items (at most 16)")
        ));
        let mut lists = Lists::default();
        lists.segments.push(wit::Segment::Close);
        lists.numbers.extend([1.0; 17]);
        let mut dashed = path_with(None);
        dashed.stroke = Some(wit::Stroke {
            width: 1.0,
            brush: wit::Brush::Color(accent()),
            dash: slice(0, 17),
            dash_offset: 0.0,
            cap: wit::Cap::Round,
            join: wit::Join::Round,
        });
        lists.paths.push(dashed);
        assert!(matches!(
            frame_out(lists.frame(vec![canvas()]), &limits),
            Err(Fault::Malformed(why)) if why.contains("a dash of 17 items (at most 16)")
        ));
    }

    /// A path of the canvas tests: one step, filled as `fill` says, with none of the effects.
    fn path_with(fill: Option<wit::Brush>) -> wit::Path {
        wit::Path {
            segments: wit::Slice { start: 0, len: 1 },
            fill,
            stroke: None,
            crisp: false,
            blend: wit::Blend::Normal,
            shadow: None,
            transform: None,
        }
    }

    #[test]
    fn what_a_module_says_to_its_program_is_kept_within_what_a_call_may_send() {
        use pencere::view::program::Host as _;
        let limits = ModuleLimits {
            messages: 2,
            message: 10,
            ..ModuleLimits::default()
        };
        let mut host = Host::new(&limits, Arc::new(Unbounded));
        host.send("{}".into());
        host.send(r#"{"a":1}"#.into());
        assert_eq!(host.sent, ["{}", r#"{"a":1}"#]);
        assert!(!host.overflowed);
        // A third in one call, or one that is too long: not kept, and the call is past its limit.
        host.send("{}".into());
        assert!(host.overflowed);
        assert_eq!(host.sent.len(), 2);
        let mut host = Host::new(&limits, Arc::new(Unbounded));
        host.send(r#"{"too":"long"}"#.into());
        assert!(host.overflowed);
        assert!(host.sent.is_empty());
    }

    #[test]
    fn a_message_is_as_long_as_the_protocol_counts_it_with_its_escapes_undone() {
        use pencere::view::program::Host as _;
        let limits = ModuleLimits {
            message: 20,
            ..ModuleLimits::default()
        };
        // Four escapes of two bytes each, and the braces and quotes: 16 bytes where the text is 32.
        let escaped = r#"{"a":"\u00e9\u00e9\u00e9\u00e9"}"#;
        assert!(escaped.len() > 20 && pencere_wire::json::unescaped_len(escaped) == 16);
        let mut host = Host::new(&limits, Arc::new(Unbounded));
        host.send(escaped.into());
        assert!(!host.overflowed);
        assert_eq!(host.sent.len(), 1);
        // The program is asked for room for the same number.
        struct Counted(std::sync::atomic::AtomicUsize);
        impl Program for Counted {
            fn may_say(&self, bytes: usize) -> bool {
                self.0.store(bytes, std::sync::atomic::Ordering::SeqCst);
                true
            }
            fn taken(&self, _bytes: usize) {}
        }
        let counted = Arc::new(Counted(std::sync::atomic::AtomicUsize::new(0)));
        let mut host = Host::new(&limits, counted.clone());
        host.send(escaped.into());
        assert_eq!(counted.0.load(std::sync::atomic::Ordering::SeqCst), 16);
        // Past the limit once the escapes are undone.
        let mut host = Host::new(&limits, Arc::new(Unbounded));
        host.send(r#"{"a":"\u00e9\u00e9\u00e9\u00e9\u00e9\u00e9\u00e9\u00e9"}"#.into());
        assert!(host.overflowed);
    }

    #[test]
    fn elements_that_name_one_large_part_over_and_over_say_it_each_time() {
        // What a hostile module does: one buffer, a hundred elements that all point at it. The
        // buffer was taken in once; what the elements ask for is counted each time.
        let limits = ModuleLimits {
            text: 1 << 20,
            values: 1 << 20,
            frame_bytes: 1000,
            ..ModuleLimits::default()
        };
        let mut lists = Lists::default();
        let words = lists.words(&"x".repeat(400));
        let reading = |lists: Lists, content: &dyn Fn() -> wit::Content, n: usize| {
            let mut nodes = vec![container(u32::try_from(n).unwrap())];
            nodes.extend((0..n).map(|_| node(content(), 0)));
            frame_out(lists.frame(nodes), &limits)
        };
        // Two elements say it twice: 800 bytes is within the 1000 a frame may say.
        assert!(reading(lists, &|| wit::Content::Text(words), 2).is_ok());
        // Three say 1200, and a hundred say forty thousand: refused at the third.
        for n in [3, 100] {
            let mut lists = Lists::default();
            let words = lists.words(&"x".repeat(400));
            let outcome = reading(lists, &|| wit::Content::Text(words), n);
            assert!(
                matches!(&outcome, Err(Fault::Malformed(why)) if why.contains("1000")),
                "{outcome:?}"
            );
        }
        // A sparkline's values, and the tracks of a grid, are counted by what they take.
        let mut lists = Lists::default();
        let values = lists.values(&[1.0; 200]);
        let color = wit::Color {
            mix: None,
            source: wit::Source::Role(wit::Role::Accent),
            alpha: 1.0,
        };
        let line = || {
            wit::Content::Spark(wit::Spark {
                values,
                color,
                peak: None,
            })
        };
        assert!(reading(lists, &line, 2).is_err());
        let mut lists = Lists::default();
        let tracks = lists.tracks(&[wit::Track::Auto; 40]);
        let mut nodes = vec![container(30)];
        nodes.extend((0..30).map(|_| {
            let mut grid = container(0);
            grid.style.columns = tracks;
            grid
        }));
        assert!(frame_out(lists.frame(nodes), &limits).is_err());
    }

    #[test]
    fn a_part_that_is_not_in_its_list_or_not_between_characters_is_not_a_page() {
        let limits = ModuleLimits::default();
        let text = |page: Lists, part: wit::Slice| {
            frame_out(page.frame(vec![node(wit::Content::Text(part), 0)]), &limits)
        };
        let mut lists = Lists::default();
        let ok = lists.words("abc");
        assert!(text(lists, ok).is_ok());
        for part in [
            wit::Slice { start: 0, len: 4 },
            wit::Slice { start: 3, len: 1 },
            wit::Slice {
                start: u32::MAX,
                len: u32::MAX,
            },
        ] {
            let mut lists = Lists::default();
            lists.words("abc");
            assert!(
                matches!(text(lists, part), Err(Fault::Malformed(_))),
                "{part:?}"
            );
        }
        // "é" is two bytes: a part that begins or ends between them is not words.
        for part in [
            wit::Slice { start: 1, len: 1 },
            wit::Slice { start: 0, len: 1 },
        ] {
            let mut lists = Lists::default();
            lists.words("é");
            assert!(
                matches!(text(lists, part), Err(Fault::Malformed(why)) if why.contains("between characters")),
                "{part:?}"
            );
        }
        // Lists that are larger together than a frame may be are refused before any is read.
        let small = ModuleLimits {
            frame_bytes: 100,
            ..ModuleLimits::default()
        };
        let mut lists = Lists::default();
        lists.words(&"y".repeat(101));
        assert!(frame_out(lists.frame(vec![container(0)]), &small).is_err());
        let mut lists = Lists::default();
        lists.values(&[0.0; 26]);
        assert!(frame_out(lists.frame(vec![container(0)]), &small).is_err());
    }

    /// A program that has room for so many bytes in all.
    struct Room(std::sync::atomic::AtomicUsize);

    impl Program for Room {
        fn may_say(&self, bytes: usize) -> bool {
            self.0
                .try_update(
                    std::sync::atomic::Ordering::SeqCst,
                    std::sync::atomic::Ordering::SeqCst,
                    |left| left.checked_sub(bytes),
                )
                .is_ok()
        }

        fn taken(&self, _bytes: usize) {}
    }

    #[test]
    fn a_program_without_the_room_makes_the_module_full_and_not_closed() {
        use pencere::view::program::{Delivery, Host as _};
        let mut host = Host::new(
            &ModuleLimits::default(),
            Arc::new(Room(std::sync::atomic::AtomicUsize::new(10))),
        );
        assert!(matches!(host.send("{}".into()), Delivery::Accepted));
        // Not kept, and the module is not at fault: it is told, and keeps the message.
        assert!(matches!(
            host.send(r#"{"a":1234567}"#.into()),
            Delivery::Full
        ));
        assert!(!host.overflowed);
        assert_eq!(host.sent, ["{}"]);
        // A smaller one still fits.
        assert!(matches!(host.send(r#"{"a":1}"#.into()), Delivery::Accepted));
        assert_eq!(host.sent.len(), 2);
    }
}
