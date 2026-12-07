//! What a page's text is: lines, with where each letter of them begins, and what holds the reading
//! of it to a size. The reader is the PDF's (`pdf`); these are the same with or without it.

use std::time::Duration;

/// What a page's text is held to.
#[derive(Clone, Copy, Debug)]
pub struct Limits {
    /// The most glyphs kept.
    pub glyphs: usize,
    /// How long they are kept for.
    pub time: Duration,
}

/// A line of text: the glyphs of a baseline, in the order they are read.
#[derive(Clone, Debug, PartialEq)]
pub struct Line {
    /// Where the line begins, in points from the left of the page, and the top of its box: the
    /// size of the font above the baseline, less a fifth of it, which is below.
    pub x: f32,
    pub y: f32,
    /// How wide the line is, and its height, which is the size of the font.
    pub w: f32,
    pub h: f32,
    pub text: String,
    /// Where each letter of `text` begins: one for each character, in points from the left of the
    /// page. The letters of a ligature share the width of its glyph; a space made between two words
    /// begins where the word before it ends.
    pub xs: Vec<f32>,
}

/// What `Document::text` gives.
#[derive(Clone, Debug, PartialEq)]
pub struct Text {
    /// From the top of the page down (and from left to right on one baseline).
    pub lines: Vec<Line>,
    /// `false` where a limit cut the page short.
    pub whole: bool,
}
