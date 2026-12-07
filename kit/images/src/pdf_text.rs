//! The text of a PDF page: the letters the page draws, with where each begins, gathered into lines.
//!
//! The page is read by the same interpreter that draws it, with a device that draws nothing and
//! keeps the glyphs: the letter each stands for (the font's own map, where the file has one) and
//! the place its origin comes to on the page, in points from the top left of the page as it is
//! shown (turned by `/Rotate`). A glyph the font has no letter for is left out, as a scanned page's
//! picture of text is: this reads the text a file carries, and recognises none.
//!
//! What it is held to is two numbers the caller gives: the most glyphs it keeps and the time it
//! keeps them for. Past either the page's text is the part gathered by then (`whole` says so).

use std::time::Instant;

use hayro::hayro_interpret::font::{Glyph, GlyphRun};
use hayro::hayro_interpret::hayro_cmap::{BfString, WritingMode};
use hayro::hayro_interpret::kurbo::{BezPath, Point, Rect};
use hayro::hayro_interpret::{
    BlendMode, ClipPath, Context, Device, DrawMode, DrawProps, Image, ImageDrawProps,
    InterpreterCache, InterpreterSettings, SoftMask, TransformExt as _, interpret_page,
};
use hayro::hayro_syntax::page::Page;

use crate::text::{Limits, Line, Text};

/// The em of the glyph space the interpreter draws a font in.
const EM: f64 = 1000.0;

/// How far the baseline of a glyph may be from its line's, as a share of the font's size.
const SAME_LINE: f64 = 0.3;

/// A gap wider than this share of the font's size is a space between two words.
const SPACE: f64 = 0.2;

/// A gap wider than this many sizes is more than a space: the next glyph is another line, a column
/// beside this one.
const COLUMN: f64 = 3.0;

/// A glyph with its letters, where it begins and what it measures, on the page.
struct Placed {
    chars: String,
    x: f64,
    y: f64,
    advance: f64,
    size: f64,
}

/// The device: keeps the glyphs and draws nothing.
struct Gatherer {
    limits: Limits,
    began: Instant,
    kept: Vec<Placed>,
    whole: bool,
}

impl Gatherer {
    fn cut(&mut self) -> bool {
        if !self.whole {
            return true;
        }
        if self.kept.len() >= self.limits.glyphs || self.began.elapsed() >= self.limits.time {
            self.whole = false;
            return true;
        }
        false
    }
}

impl<'a> Device<'a> for Gatherer {
    fn draw_path(&mut self, _: &BezPath, _: DrawProps<'a>, _: &DrawMode) {}

    fn push_clip_path(&mut self, _: &ClipPath) {}

    fn push_transparency_group(&mut self, _: f32, _: Option<SoftMask<'a>>, _: BlendMode) {}

    fn draw_glyph_run(&mut self, run: &GlyphRun<'_, 'a>, props: DrawProps<'a>, _: &DrawMode) {
        // The mode is no matter: text drawn invisibly is the layer a scanned page carries its
        // recognised text in. Vertical writing is not set in lines.
        if run.writing_mode() != WritingMode::Horizontal {
            return;
        }
        for glyph in run.glyphs() {
            if self.cut() {
                return;
            }
            let Some(unicode) = glyph.as_unicode() else {
                continue;
            };
            let chars = match unicode {
                BfString::Char(letter) => letter.to_string(),
                BfString::String(text) => text,
            };
            let at = props.transform * glyph.transform();
            let origin = at * Point::new(0.0, 0.0);
            let wide = match &**glyph {
                Glyph::Outline(outline) => outline.advance_width(),
                Glyph::Type3(drawn) => drawn.advance_width(),
            };
            let along = at * Point::new(wide.map_or(0.0, f64::from), 0.0);
            let up = at * Point::new(0.0, EM);
            let size = ((up.x - origin.x).powi(2) + (up.y - origin.y).powi(2)).sqrt();
            // Text that is turned is not set in lines either: a glyph that does not run along the
            // page is its own line.
            let advance = along.x - origin.x;
            self.kept.push(Placed {
                chars,
                x: origin.x,
                y: origin.y,
                advance,
                size,
            });
        }
    }

    fn draw_image(&mut self, _: Image<'a, '_>, _: ImageDrawProps<'a>) {}

    fn pop_clip(&mut self) {}

    fn pop_transparency_group(&mut self) {}
}

/// The text of `page`, read at its size as shown.
pub fn read(page: &Page<'_>, limits: Limits) -> Text {
    let (width, height) = page.render_dimensions();
    let mut gatherer = Gatherer {
        limits,
        began: Instant::now(),
        kept: Vec::new(),
        whole: true,
    };
    let cache = InterpreterCache::default();
    let mut state = Context::new(
        page.initial_transform(true).to_kurbo(),
        Rect::new(0.0, 0.0, f64::from(width), f64::from(height)),
        &cache,
        page.xref(),
        InterpreterSettings::default(),
    );
    interpret_page(page, &mut state, &mut gatherer);
    Text {
        lines: lines(&gatherer.kept),
        whole: gatherer.whole,
    }
}

/// The glyphs set in lines: the ones on one baseline, no more than a few sizes apart, are one line.
/// A gap of more than a fifth of a size has a space put in it (a PDF has no space for most of the
/// gaps between words: it moves the pen).
fn lines(glyphs: &[Placed]) -> Vec<Line> {
    struct Open {
        x: f64,
        baseline: f64,
        size: f64,
        end: f64,
        text: String,
        xs: Vec<f64>,
    }
    fn close(open: Open, into: &mut Vec<Line>) {
        if open.text.trim().is_empty() {
            return;
        }
        into.push(Line {
            x: open.x as f32,
            y: (open.baseline - open.size * 0.8) as f32,
            w: (open.end - open.x).max(0.0) as f32,
            h: open.size as f32,
            text: open.text,
            xs: open.xs.into_iter().map(|x| x as f32).collect(),
        });
    }
    let mut done = Vec::new();
    let mut open: Option<Open> = None;
    for glyph in glyphs {
        let size = glyph.size.max(f64::EPSILON);
        let runs_along = glyph.advance.is_finite();
        let joins = open.as_ref().is_some_and(|line| {
            runs_along
                && (glyph.y - line.baseline).abs() <= SAME_LINE * line.size.max(size)
                && glyph.x >= line.end - SAME_LINE * line.size.max(size)
                && glyph.x - line.end <= COLUMN * line.size.max(size)
        });
        if !joins {
            if let Some(line) = open.take() {
                close(line, &mut done);
            }
            open = Some(Open {
                x: glyph.x,
                baseline: glyph.y,
                size,
                end: glyph.x,
                text: String::new(),
                xs: Vec::new(),
            });
        }
        let Some(line) = open.as_mut() else { continue };
        let gap = glyph.x - line.end;
        if !line.text.is_empty()
            && gap > SPACE * line.size
            && !line.text.ends_with(' ')
            && !glyph.chars.starts_with(' ')
        {
            line.text.push(' ');
            line.xs.push(line.end);
        }
        let count = glyph.chars.chars().count().max(1);
        for (index, letter) in glyph.chars.chars().enumerate() {
            line.text.push(letter);
            line.xs
                .push(glyph.x + glyph.advance * index as f64 / count as f64);
        }
        line.end = glyph.x + glyph.advance;
        line.size = line.size.max(size);
    }
    if let Some(line) = open.take() {
        close(line, &mut done);
    }
    // From the top of the page down by baseline (to two points: what stands on one baseline is one
    // row), and from left to right in a row; stable, so that what is drawn in an order keeps it.
    let row = |line: &Line| ((line.y + line.h * 0.8) / 2.0).round();
    done.sort_by(|a, b| row(a).total_cmp(&row(b)).then(a.x.total_cmp(&b.x)));
    done
}
