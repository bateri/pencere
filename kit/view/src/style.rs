//! The style of an element: what it takes, where its children stand, how it looks and how
//! the text inside it is set. Written in the builder methods of [`crate::Element`]; the
//! values are **points** (a page does not know the screen's density), the engine turns them
//! into pixels when it lays the page out.

use crate::{Align, Color, Family};

/// A size along one axis.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Length {
    /// As much as the content and the siblings leave.
    #[default]
    Auto,
    /// Points.
    Px(f32),
    /// A share of the parent's size, `0.0..=100.0`.
    Percent(f32),
}

/// A column or a row of a grid.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Track {
    /// Points.
    Px(f32),
    /// A share of what the fixed tracks leave (CSS's `fr`).
    Fr(f32),
    /// At least `min` points, then a share of what is left (CSS's `minmax(min, fr)`).
    Range { min: f32, fr: f32 },
    /// As much as the content wants.
    Auto,
}

impl Track {
    pub const fn px(points: f32) -> Self {
        Self::Px(points)
    }

    pub const fn fr(share: f32) -> Self {
        Self::Fr(share)
    }

    /// `minmax(min points, share fr)`.
    pub const fn range(min: f32, share: f32) -> Self {
        Self::Range { min, fr: share }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Display {
    #[default]
    Flex,
    Grid,
    None,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Direction {
    Row,
    #[default]
    Column,
}

/// What becomes of a line of text that does not fit its box (`truncate`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Truncate {
    /// It runs past its box.
    #[default]
    No,
    /// It is cut where the box ends and ends in "…".
    Ellipsis,
    /// It is cut at the box's end where it thins out, with no "…" ([`crate::FadeEdge`]).
    Fade,
}

impl Truncate {
    /// Whether a line that does not fit is cut, whichever way.
    pub fn cuts(self) -> bool {
        self != Self::No
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Items {
    Start,
    Center,
    End,
    Stretch,
    /// The children of a row stand on the same baseline, that of their first line of words.
    Baseline,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Justify {
    Start,
    Center,
    End,
    Between,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Overflow {
    /// Children may spill out of the box.
    #[default]
    Visible,
    /// Nothing is drawn outside the box, and the box does not grow to its children's size.
    Hidden,
    /// As `Hidden`, and the children move with the box's scroll offset.
    Scroll,
}

/// A border drawn inside the box, over its fill.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Border {
    pub width: f32,
    pub color: Color,
}

/// A ring around a box, drawn over the box and what is inside it, that takes no room: `width`
/// thick, its inner edge `offset` from the box's edge (less than nothing: inside it).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ring {
    pub width: f32,
    pub color: Color,
    pub offset: f32,
}

/// A soft shadow: the box's silhouette moved by `(dx, dy)` and blurred over `blur`, never
/// drawn under the box itself.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shadow {
    pub dx: f32,
    pub dy: f32,
    pub blur: f32,
    pub color: Color,
}

/// A fill that runs from one colour to another along a line, as a style sheet's
/// `linear-gradient(angle, from, to)`: `angle` is in degrees and says where the line goes, as there
/// (`180`, the default of a style sheet, from the top down; `90` from the left to the right).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Gradient {
    pub angle: f32,
    pub from: Color,
    pub to: Color,
}

impl Gradient {
    /// The colour half way along: what a line of text on it is read against.
    pub fn middle(self) -> Color {
        self.from.toward(self.to, 0.5)
    }
}

/// Which side of the element it is anchored to an overlay stands on ([`crate::Element::anchor`]).
/// Where there is not the room on that side of it in the page, the overlay goes on the other.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Side {
    #[default]
    Below,
    Above,
    Right,
    Left,
}

/// Where an overlay stands: beside the element named `to`, on `side`, `gap` points away from it,
/// its edge lined up with the element's start, middle or end along that side (`align`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Anchor {
    pub to: crate::Id,
    pub side: Side,
    pub align: Align,
    pub gap: f32,
}

/// What a box that scrolls lets its person do to the size of what it holds: the content is at
/// `min` to `max` times the size the page gave it, a double tap of two fingers goes between 1 and
/// `smart`, and a turn of the wheel with the command key held makes it `wheel` times its points
/// larger as the wheel moves them (`exp`: 12 points of a mouse's wheel, a step, make it a tenth
/// larger at 0.008).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Zoom {
    pub min: f32,
    pub max: f32,
    pub smart: f32,
    pub wheel: f32,
}

impl Default for Zoom {
    fn default() -> Self {
        Self {
            min: 1.0,
            max: 4.0,
            smart: 2.0,
            wheel: 0.008,
        }
    }
}

/// The text properties an element sets for itself and the elements under it, as a style
/// sheet's `font` and `color` are inherited. A property an element does not set is the
/// nearest ancestor's.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct TextStyle {
    pub family: Option<Family>,
    /// Points.
    pub size: Option<f32>,
    pub weight: Option<u16>,
    /// The face's italic (or oblique) form, where it has one.
    pub italic: Option<bool>,
    /// A line under the words.
    pub underline: Option<bool>,
    /// A line through the words.
    pub strike: Option<bool>,
    pub color: Option<Color>,
    pub align: Option<Align>,
}

impl TextStyle {
    /// `self` over `outer`: what this element sets, then what it inherits.
    pub(crate) fn over(self, outer: Self) -> Self {
        Self {
            family: self.family.or(outer.family),
            size: self.size.or(outer.size),
            weight: self.weight.or(outer.weight),
            italic: self.italic.or(outer.italic),
            underline: self.underline.or(outer.underline),
            strike: self.strike.or(outer.strike),
            color: self.color.or(outer.color),
            align: self.align.or(outer.align),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Style {
    pub display: Display,
    pub direction: Direction,
    /// A row that is too long goes on in a new line below.
    pub wrap: bool,
    /// Taken out of the flow and placed by `inset` against the parent's box.
    pub absolute: bool,
    /// Taken out of the flow and out of the boxes around it: placed against the page by `inset`
    /// (or beside the element `anchor` names), drawn over everything else and cut by nothing
    /// that holds it.
    pub overlay: bool,
    /// For an overlay: the element it stands beside.
    pub anchor: Option<Anchor>,
    /// Top, right, bottom, left; points.
    pub inset: [Option<f32>; 4],
    pub width: Length,
    pub height: Length,
    pub min_width: Length,
    pub min_height: Length,
    pub max_width: Length,
    pub max_height: Length,
    /// Top, right, bottom, left; points.
    pub padding: [f32; 4],
    pub margin: [f32; 4],
    /// Between columns, between rows; points.
    pub gap: (f32, f32),
    pub grow: f32,
    /// `None` is the usual 1: the item gives way when the line is too long.
    pub shrink: Option<f32>,
    pub items: Option<Items>,
    pub justify: Option<Justify>,
    pub columns: Vec<Track>,
    pub rows: Vec<Track>,
    /// How many grid columns the element takes (`0` or `1`: one).
    pub column_span: u16,
    pub overflow: Overflow,
    /// How far a scrolling box's content is moved up and left, points.
    pub scroll: (f32, f32),
    /// For a scrolling box: what its content may be zoomed to. The host zooms it ([`crate::Scrolls`]).
    pub zoom: Option<Zoom>,
    /// For a box that says a `zoom`: how many times the size it was given its content is laid out
    /// at now, as the host keeps it (`None`: 1). Its padding and everything inside it are that
    /// many times as large; the box itself is not.
    pub zoomed: Option<f32>,
    pub fill: Option<Color>,
    /// A fill that runs from one colour to another, over `fill` where there are both.
    pub gradient: Option<Gradient>,
    pub border: Option<Border>,
    /// Top-left, top-right, bottom-right, bottom-left; points.
    pub radii: [f32; 4],
    pub shadow: Option<Shadow>,
    /// A ring over the box that takes no room and answers no press.
    pub outline: Option<Ring>,
    /// How much of the element shows with everything inside it, `0.0..=1.0`: each thing it draws
    /// is that much fainter. `None` is all of it.
    pub opacity: Option<f32>,
    /// How far its picture or its canvas is turned, degrees clockwise about its middle (its box
    /// and the boxes around do not move). Of no other element.
    pub turn: f32,
    /// How many times as large its picture or its canvas is drawn, about its middle (`None`: as
    /// it is). Of no other element.
    pub scale: Option<f32>,
    pub text: TextStyle,
    /// A line that does not fit is cut, ends in "…" or thins out, and gives its room away first.
    pub truncate: Truncate,
    /// For a line that thins out ([`Truncate::Fade`]): how far in from the end of its box it is
    /// whole, points. `None` is two of its letters' widths.
    pub fade: Option<f32>,
}
