//! `pencere-view`: the engine of the UI kit's pages — a tree of boxes and lines of text, laid out
//! as flexbox and grid, that comes out as a draw list.
//!
//! A page is written as a function from the size it is given to an [`Element`] tree, in the
//! chain of a style sheet's properties (`div().row().gap(8.0).child(...)`), in **points**,
//! with colours named for the theme ([`Role`]) or, where a role does not say it, given as a value
//! ([`Rgba`]). [`layout`] puts the tree on a page of pixels —
//! asking the host, through [`Measure`], how large each line of text is — and
//! [`Laid::paint`] turns it into a [`DrawList`] of boxes and lines of text.
//!
//! The engine draws nothing and links to nothing of the terminal: not its fonts (the host
//! measures what it also draws), not its colours (the host resolves the names in the pane's
//! theme), not its renderer (the host turns the list into what it draws). It depends only on
//! the layout crate and stands apart from the rest of the workspace, so that what a page is
//! written in can be taken, as it is, to wherever a page is shown.
//!
//! A page is not only drawn: it answers the pointer, the wheel and the keyboard. Elements are
//! named ([`Id`]) and the ones that answer the pointer say so ([`Element::press`]); what a page
//! keeps between builds — what is hovered, pressed, focused, how far a list is scrolled, how
//! far a highlight has faded — is a [`Ui`] kept by those names; a long list builds only the
//! rows near what is in view ([`List`], over [`Rows`] and [`Built`]). What the host tells a page
//! is an [`Input`], and what the page tells back a [`Reply`].
//!
//! A page shows images too ([`image`]): files of the bundle it came in, which the host decodes
//! and says the size of ([`Measure::image`]); the engine makes the room for an image and says
//! how it fills it ([`Picture`]), and has no pixels of its own.
//!
//! A page can hold an editor of text, as it holds a text field: the host's, which edits, lays out and
//! draws its document (the `pencere-editor` crate); [`edit`] is what the page and the editor say to
//! each other.
//!
//! A page can hold a browser too, which is the host's as an editor is: it loads the pages and draws
//! them; [`browser`] is what the page and the browser say to each other.
//!
//! A page need not live in the host that shows it: [`wire`] lays an [`Element`] tree down as a flat
//! list and picks it up again, and [`Queries`] is what a page asks of itself laid out — the pair a
//! page kept in a sandbox is written against, as [`Laid`] answers the same questions to one that
//! is not.
//!
//! A page laid out says what each of its elements is, named or not — where it stands in the tree
//! the page wrote, its box, its room, how the page placed it ([`Laid::inspect`]) — and what shows at
//! a point ([`Laid::inspect_at`]): what a reader that is not the person at the screen asks.

pub mod bands;
mod browser;
mod color;
mod command;
pub mod edit;
mod element;
mod fades;
mod field;
mod figure;
mod geometry;
pub mod haptic;
mod id;
mod input;
mod inspect;
mod layout;
mod motion;
mod paint;
mod rich;
mod rows;
mod scrolls;
mod selection;
pub mod sound;
mod spring;
mod style;
mod system;
mod text;
mod ui;
pub mod wire;

pub use browser::{
    ADDRESS_BYTES, BrowserAsk, BrowserError, BrowserFound, BrowserOptions, BrowserRefusal,
    BrowserState, BrowserWindows, MOST_KEYS, PATTERN_BYTES, PROFILE_CHARS, ZOOM_LEAST, ZOOM_MOST,
    find_refusal, go_refusal, profile_allowed, zoom_allowed,
};
pub use color::{Color, Mix, Rgba, Role, Source};
pub use command::{Command, Shortcut};
pub use element::{
    Carry, CarryFile, Element, FieldKind, Fit, Image, LinkAxis, ListRow, Payload, ScrollLink,
    ScrollbarWidth, Sort, State, canvas, div, image, rich, spacer, spark, text,
};
pub use fades::{FADE_SECONDS, Fades};
pub use field::{FieldState, Fill};
pub use figure::{Blend, Brush, Cap, Join, Matrix, Path, Segment, Stop, Stroke, path};
pub use geometry::{Clip, FadeEdge, Point, Rect, Round, Size};
pub use id::Id;
pub use input::{
    Button, CopyFiles, Cursor, Event, FileEntry, FileSource, GesturePhase, Input, Key, Keyboard,
    Menu, MenuEntry, Mods, Open, OpenTarget, Panel, Place, Press, Reply, Saving, Scrolled,
    copy_key,
};
pub use inspect::{Inspected, Placing, Shape};
pub use layout::{
    Accessible, AccessibleRole, Action, BrowserRoom, Carrying, Detail, EditorRoom, Extent, Field,
    Laid, Queries, Spill, layout,
};
pub use motion::{Cycle, Ease, Motion, Motions, Shift, Tip};
pub use paint::{BrowserSlot, DrawList, EditorSlot, Figure, Paint, Picture, Quad, Run};
pub use rich::{Span, span};
pub use rows::{Built, ContentWidth, List, Rows};
pub use scrolls::{Bars, Phase, ScrollTo, Scrolls, Wheeled};
pub use selection::{
    Copied, GONE, Letters, Misspoken, RowMark, SelectedEnd, Selection, Taken, Unit, region_at,
    scrollers_at, scrolls_past,
};
pub use spring::spring_step;
pub use style::{
    Anchor, Border, Direction, Display, Gradient, Items, Justify, Length, Overflow, Ring, Shadow,
    Side, Track, Truncate, Zoom,
};
pub use system::{
    Drawing, KeyConvention, TerminalCaret, TerminalLook, TerminalSelection, WallTime,
};
pub use text::{
    Align, EditorMetrics, Family, Font, Measure, Metrics, ZOOM_TEXT, break_rows, field_baseline_in,
    field_line_height,
};
pub use ui::{DRAG_START, Drag, Dropped, Ui};

#[cfg(test)]
mod bands_tests;
#[cfg(test)]
mod baseline_tests;
#[cfg(test)]
mod browser_tests;
#[cfg(test)]
mod carry_tests;
#[cfg(test)]
mod commands_tests;
#[cfg(test)]
mod editor_tests;
#[cfg(test)]
mod field_font_tests;
#[cfg(test)]
mod figure_tests;
#[cfg(test)]
mod haptic_tests;
#[cfg(test)]
mod image_tests;
#[cfg(test)]
mod inspect_tests;
#[cfg(test)]
mod interact_tests;
#[cfg(test)]
mod margins_tests;
#[cfg(test)]
mod motion_tests;
#[cfg(test)]
mod outline_tests;
#[cfg(test)]
mod overlay_tests;
#[cfg(test)]
mod rich_tests;
#[cfg(test)]
mod rows_tests;
#[cfg(test)]
mod scroll_tests;
#[cfg(test)]
mod selection_tests;
#[cfg(test)]
mod sound_tests;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod zoom_tests;
