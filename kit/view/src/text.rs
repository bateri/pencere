//! Text, as the engine sees it: a font, a string and the size the host says it takes. The
//! engine has no fonts of its own — the host shapes and measures (it is also what draws, so
//! what was measured is what appears) and answers through [`Measure`]. It has no images of its own
//! either: the host says how large the image of a path is.

use crate::{Id, Rect, Size};

/// The face a line is set in.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Family {
    /// The system's interface font.
    System,
    /// The terminal's own face: the page reads as part of the terminal it sits in.
    Terminal,
}

/// A font as the host is asked for it: the size is in **pixels** (the engine multiplies the
/// points a page is written in by the scale), the weight on the CSS scale (100–900,
/// 400 regular, 700 bold), and whether it is the face's italic.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Font {
    pub family: Family,
    pub size: f32,
    pub weight: u16,
    pub italic: bool,
}

impl Eq for Font {}

impl std::hash::Hash for Font {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        self.family.hash(state);
        self.size.to_bits().hash(state);
        self.weight.hash(state);
        self.italic.hash(state);
    }
}

/// What a line of text takes, in pixels: the width of the line and the height of its line
/// box (ascent, descent and leading), and how far down in the line box its baseline is.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Metrics {
    pub width: f32,
    pub height: f32,
    /// From the top of the line box to its baseline, in the unit of `height`: where the glyphs of
    /// the line stand when its box is drawn. A host draws a line's text with the baseline this far
    /// below the origin the kit gives it, so that what the page is laid out by (`items_baseline`) is
    /// what is drawn.
    pub ascent: f32,
}

/// How far below the top of its room the first of `lines` lines of `line` pixels each is, in a room
/// `room` pixels tall: the lines stand in the middle of it, and lines that do not all fit start at the
/// top where the text `wrap`s, so that the first is the one seen. What draws the lines and what the
/// layout is told of their baseline ([`first_baseline`]) both take their place from this, so that the
/// words stand on the baseline the layout aligned.
pub(crate) fn lines_top(room: f32, line: f32, lines: usize, wrap: bool) -> f32 {
    #[allow(clippy::cast_precision_loss)]
    let total = line * lines as f32;
    let middle = (room - total) / 2.0;
    if wrap { middle.max(0.0) } else { middle }
}

/// How far below the top of its room the baseline of the first line is: [`lines_top`] and the
/// line's ascent.
pub(crate) fn first_baseline(room: f32, line: f32, ascent: f32, lines: usize, wrap: bool) -> f32 {
    lines_top(room, line, lines, wrap) + ascent
}

/// The size of the kit's text where a page does not say one, points: what a box that says nothing
/// of its text is set in, and so a text field of the host's in it (a host whose text is this large
/// draws a page at its size).
pub const ZOOM_TEXT: f32 = 12.5;

/// How tall one line of a text field of the host's is, pixels, set in `font`: the font of the
/// field ([`crate::Field::font`], the text of its element at the layout's scale). What the host
/// says ([`Measure::field_line`]), or the height of a line it measures in that font where it says
/// nothing.
pub fn field_line_height(measure: &mut dyn Measure, font: &Font) -> f32 {
    measure
        .field_line(font)
        .unwrap_or_else(|| measure.measure(font, "M").height)
}

/// How far below the top of its line box, pixels, the baseline of the words of a text field of the
/// host's is, set in `font`, the line being `line` ([`field_line_height`]). What the host says
/// ([`Measure::field_baseline`]), or where the baseline of a line it measures in that font stands
/// in a line of `line` (the line has the room above and below the words that it is taller than
/// them by, in halves) where it says nothing.
pub fn field_baseline_in(measure: &mut dyn Measure, font: &Font, line: f32) -> f32 {
    measure.field_baseline(font).unwrap_or_else(|| {
        let sample = measure.measure(font, "M");
        (line - sample.height) / 2.0 + sample.ascent
    })
}

/// The rows `text` is broken into where a room is `budget` across (in the unit of `width`, which is
/// the width of a run of text set in one line), as a field of lines breaks its text: at its line
/// breaks, and where a word does not fit on a row at its start, so that each row is as many words as
/// fit and a word wider than a row is broken where it must be (one character, at the least, to a
/// row). A space is kept where it stands and ends its row where the row is broken there (it hangs
/// past the edge, it does not break a row of its own); the line breaks are between the rows. Each row is
/// a range of bytes of `text`, and there is at least one (an empty text is a row of nothing).
pub fn break_rows(
    text: &str,
    budget: f32,
    width: &mut dyn FnMut(&str) -> f32,
) -> Vec<std::ops::Range<usize>> {
    let budget = budget + FITS;
    let mut rows = Vec::new();
    let mut start = 0;
    for paragraph in text.split('\n') {
        let end = start + paragraph.len();
        break_paragraph(text, start..end, budget, width, &mut rows);
        start = end + 1;
    }
    rows
}

/// The rows of one paragraph (no line break in it) of `text`, put in `rows`.
fn break_paragraph(
    text: &str,
    span: std::ops::Range<usize>,
    budget: f32,
    width: &mut dyn FnMut(&str) -> f32,
    rows: &mut Vec<std::ops::Range<usize>>,
) {
    let part = |from: usize, to: usize| text.get(from..to).unwrap_or("");
    let before = rows.len();
    let mut from = span.start;
    let mut at = span.start;
    while at < span.end {
        // The word at `at` and the spaces after it, which go with it.
        let rest = part(at, span.end);
        let word_end = at + rest.find(' ').unwrap_or(rest.len());
        let tail = part(word_end, span.end);
        let token_end = word_end + (tail.len() - tail.trim_start_matches(' ').len());
        if width(part(from, word_end)) <= budget {
            at = token_end;
            continue;
        }
        if from < at {
            // The word goes to the next row.
            rows.push(from..at);
            from = at;
            continue;
        }
        // The word alone is wider than a row: broken where it must be.
        let mut cut = from;
        for (index, c) in part(from, word_end).char_indices() {
            let next = from + index + c.len_utf8();
            if cut > from && width(part(from, next)) > budget {
                break;
            }
            cut = next;
        }
        rows.push(from..cut);
        from = cut;
        at = cut;
    }
    if from < span.end || rows.len() == before {
        rows.push(from..span.end);
    }
}

/// The host's side of text: how large one line is.
///
/// A host with no proportional text answers [`Metrics::default`] (nothing): the boxes of the
/// page are laid out and drawn and its words are not.
pub trait Measure {
    /// The size of `text` set in one line in `font`.
    fn measure(&mut self, font: &Font, text: &str) -> Metrics;

    /// The size in **pixels of the image itself** of the image at `src` (the path of a file of
    /// the view's bundle), or `None` while it is not known: the image is still being decoded, is
    /// not a file the host can read as an image, or is one that was refused. The engine takes one
    /// point to a pixel. The host that has an image asked for here lays the page out again once
    /// it knows it; until then the element has the room its style gives it and draws nothing.
    ///
    /// `page` is the page of the file the element shows, from 1 (a PDF has many; for an image that
    /// has one, any other is `None`, as a page the file does not have is).
    ///
    /// A host with no images answers `None` (the default).
    fn image(&mut self, _src: &str, _page: u32) -> Option<Size> {
        None
    }

    /// How tall one line of a text field of the host's is, set in `font` (the field's: the text of
    /// its element, [`crate::Field::font`]), in the unit of [`Measure::measure`]; `None` where the host
    /// has not said, and the engine takes the height of a line it measures in `font`. A page
    /// that says how many lines a field is as tall as ([`crate::Element::field_rows`]) gets a box
    /// of that many of these: the host that draws the field is the one that knows what its line
    /// is, and a line measured by the engine's own measure (the page's) can differ from it, by
    /// a little that adds up with every line and cuts the last.
    fn field_line(&mut self, _font: &Font) -> Option<f32> {
        None
    }

    /// How far down from the top of that line box ([`Measure::field_line`]) the baseline of the
    /// words of a text field of the host's stands, set in `font`, in the same unit; `None` where the
    /// host has not said, and the engine works it out from the line and the ascent of a line it
    /// measures in `font`. A row that stands its children on a baseline
    /// ([`crate::Element::items_baseline`]) puts the field's words on the line of its label by this
    /// number, so that the host that draws the field is the one that says where its words are.
    fn field_baseline(&mut self, _font: &Font) -> Option<f32> {
        None
    }

    /// Where across `text` set in one line in `font` each of the places `at` is (bytes into the
    /// text, each where a character starts or at its end), pixels from the start of the line: what an
    /// editor places its carets and the characters a person reads (graphemes) at. A place that is not
    /// one of the text is where the text ends.
    ///
    /// By default the start of the text up to each place is measured ([`Measure::measure`]); a host
    /// that shapes a line once and knows where each part of it went answers from that.
    fn offsets(&mut self, font: &Font, text: &str, at: &[usize]) -> Vec<f32> {
        at.iter()
            .map(|place| match text.get(..*place) {
                Some("") => 0.0,
                Some(start) => self.measure(font, start).width,
                None => self.measure(font, text).width,
            })
            .collect()
    }

    /// What the host's editor named `id` has laid out of its document ([`crate::Element::editor`]),
    /// from its last layout: where its caret is and how large its content is. The engine makes
    /// the room scroll that far and stands what is anchored to the caret ([`Id::caret`]) beside
    /// it. The room's size is decided in the same layout, so what is said here is of the room as it
    /// was: an editor whose room changed size says what it comes to the next time.
    ///
    /// A host with no editors answers `None` (the default): the room scrolls nothing and the caret
    /// is nowhere.
    fn editor(&mut self, _id: Id) -> Option<EditorMetrics> {
        None
    }

    /// The gaps the host's editor named `id` keeps open for the page ([`crate::edit::Zone`]), each
    /// by the zone's name and its box in the content (pixels, from the top-left corner of the
    /// content as it is when nothing is scrolled): what an element of the page that says it is a
    /// zone's is put in. A host with no editors answers none.
    fn zones(&mut self, _id: Id) -> Vec<(Id, Rect)> {
        Vec::new()
    }

    /// How tall the gaps the page said in rows ([`crate::edit::Zone::rows`]) of the editor named
    /// `id` are now, each by the zone's name, pixels: the height of the element of the page that is the
    /// zone's, in the place of the one it says. A host with no editors answers none.
    fn zone_heights(&mut self, _id: Id) -> Vec<(Id, f32)> {
        Vec::new()
    }

    /// The ranges of the editor named `id` that the page named ([`crate::edit::Mark::Anchor`]): each
    /// by its [`Id::anchor`] and its box in the content (pixels, as the caret's: from the top-left
    /// corner of the content as it is when nothing is scrolled). A host with no editors answers
    /// none.
    fn anchors(&mut self, _id: Id) -> Vec<(Id, Rect)> {
        Vec::new()
    }
}

/// What an editor has laid out of its document ([`Measure::editor`]), pixels.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct EditorMetrics {
    /// The main caret's box, from the top-left corner of the content as it is when nothing is
    /// scrolled; `None` where it is not on a line that shows (one that is folded away).
    pub caret: Option<Rect>,
    /// How large the content is: what the room scrolls over.
    pub content: Size,
    /// How tall one of its rows is, as it is laid out now; none until it has been (0).
    pub row: f32,
}

/// How much wider than its room a line may come out and still fit, pixels: what adding up the
/// same widths in another order can make of the sum, so that a line measured to fit a box is
/// drawn in one line there. Far less than can be seen.
pub(crate) const FITS: f32 = 1.0 / 64.0;

/// The lines `text` takes in `budget` pixels, broken where it has spaces (and at its line
/// breaks): each line is as many words as fit, and a word longer than a line is broken where it
/// must be. `width` is the width of a run of text set in one line. A budget of nothing gives
/// each word a line of its own, which is how narrow the text can be.
pub(crate) fn wrap_lines(
    text: &str,
    budget: f32,
    width: &mut dyn FnMut(&str) -> f32,
) -> Vec<String> {
    let budget = budget + FITS;
    let mut lines = Vec::new();
    for paragraph in text.split('\n') {
        let mut line = String::new();
        for word in paragraph.split_whitespace() {
            let joined = if line.is_empty() {
                word.to_owned()
            } else {
                format!("{line} {word}")
            };
            if width(&joined) <= budget {
                line = joined;
                continue;
            }
            if !line.is_empty() {
                lines.push(std::mem::take(&mut line));
            }
            // The word alone: on a line of its own, or broken where it must be.
            let mut rest = word;
            while width(rest) > budget {
                let fits = rest
                    .char_indices()
                    .skip(1)
                    .map(|(at, _)| at)
                    .take_while(|&at| width(&rest[..at]) <= budget)
                    .last();
                let Some(at) = fits else {
                    // Not even one character fits: it has the line to itself.
                    break;
                };
                lines.push(rest[..at].to_owned());
                rest = &rest[at..];
            }
            line = rest.to_owned();
        }
        lines.push(line);
    }
    lines
}

/// A run of a line laid out that stands in the line as it does in the words of the text: where it
/// starts in the line and where in the words, and how many bytes it is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Stretch {
    pub at: usize,
    pub from: usize,
    pub len: usize,
}

/// One line of a text of one look, as it is drawn: what it shows, how wide that is, and where in
/// the words of the text each run of it is (a "…" a cut line ends in is in none).
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct PlainLine {
    pub text: String,
    pub width: f32,
    pub stretches: Vec<Stretch>,
}

impl PlainLine {
    /// The whole of a text in one line.
    pub(crate) fn whole(text: &str, width: f32) -> Self {
        Self {
            text: text.to_owned(),
            width,
            stretches: vec![Stretch {
                at: 0,
                from: 0,
                len: text.len(),
            }],
        }
    }
}

/// The lines [`wrap_lines`] broke `text` into, each with where its words are in `text`: they come
/// in order, with nothing but spaces and line breaks between them.
pub(crate) fn placed_lines(
    text: &str,
    lines: Vec<String>,
    width: &mut dyn FnMut(&str) -> f32,
) -> Vec<PlainLine> {
    let mut from = 0;
    lines
        .into_iter()
        .map(|line| {
            let mut stretches = Vec::new();
            let mut at = 0;
            for word in line.split(' ') {
                if !word.is_empty()
                    && let Some(found) = text.get(from..).and_then(|rest| rest.find(word))
                {
                    stretches.push(Stretch {
                        at,
                        from: from + found,
                        len: word.len(),
                    });
                    from += found + word.len();
                }
                at += word.len() + 1;
            }
            PlainLine {
                width: width(&line),
                text: line,
                stretches,
            }
        })
        .collect()
}

/// Where a line stands in the box it is given.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Align {
    #[default]
    Start,
    Center,
    End,
}
