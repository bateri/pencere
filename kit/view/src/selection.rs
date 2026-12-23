//! The words a person selects on a page, and copies: which place among them the pointer is at,
//! what they are from one place to another, and where the ground behind them is drawn.
//!
//! A selection is in one **region**: the outermost box that says
//! [`crate::Element::selectable`], with none between that says it is not. The region's words are
//! flattened in the order of the tree and a place is a byte among them. The rows of a long list are
//! flattened each on its own, so that a place in a row stays one as rows are put in before it.
//!
//! Nothing here reads or writes anything of the host's: [`Measure`] says where a letter stands and
//! [`Letters`] where one begins.

use std::ops::Range;

use crate::layout::{Content, Flow, Laid, Node, rich_boxes, text_origins};
use crate::text::Stretch;
use crate::{Color, Font, Id, Measure, Point, Rect, Role, ScrollTo};

/// Where the characters and the words of a text begin: the host's to say, as the engine links to
/// nothing that knows.
pub trait Letters {
    /// The places a caret may stand in `text`, bytes, in order: where each character a person reads
    /// (a grapheme) starts, and the end.
    fn graphemes(&self, text: &str) -> Vec<usize>;

    /// What a double click at `at` takes: a word, a run of marks or a run of spaces.
    fn word_at(&self, text: &str, at: usize) -> (usize, usize);
}

/// What a click takes, and what a drag then goes by.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Unit {
    #[default]
    Letter,
    Word,
    /// The words between two line breaks.
    Paragraph,
}

/// A stretch of what a selection copies.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Copied {
    /// What goes before it, where words were copied before it and it has words of its own.
    pub between: String,
    pub taken: Taken,
}

/// Where the words of a stretch come from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Taken {
    /// Words the page was laid out with.
    Words(String),
    /// Rows of the long list `list` that are not on the page: from the row `from` to the row `to`,
    /// that one too (to the last where `None`), with `between` between two of them. Their words are
    /// the page's to say. Where the first of them, or the last, is an end of the selection, `first`
    /// or `last` says which row it is by its key (rows put in before it move it: it is found
    /// where it is now) and where in its words the selection begins or ends.
    Rows {
        list: Id,
        from: u32,
        to: Option<u32>,
        first: Option<RowMark>,
        last: Option<RowMark>,
        between: String,
    },
}

/// A row of the long list `list` that is an end of a selection: which row it was, and its key.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SelectedEnd {
    pub list: Id,
    pub row: u32,
    pub key: String,
}

/// The index a list says for an end of a selection whose row it no longer has.
pub const GONE: u32 = u32::MAX;

/// A row of a long list whose words, as its list says them, are not the ones it draws.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Misspoken {
    pub list: Id,
    /// Which row, from 0.
    pub row: u32,
    pub drawn: String,
    pub said: String,
}

/// A row that is an end of a selection: its key, and the byte of its words the selection begins or
/// ends at.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RowMark {
    pub key: String,
    pub at: u32,
}

/// A place among the words of a region.
#[derive(Clone, Debug, PartialEq)]
struct End {
    /// Which run of the region's words: the ones outside its lists that come before the nth list
    /// (2n), or the rows of the nth list (2n + 1).
    part: u32,
    /// Which row of the list, by where it was when last seen; 0 outside a list.
    row: u32,
    /// Bytes into the words of that row or run; past them for its end.
    at: usize,
    /// For a row: its list, and the key the row keeps.
    key: Option<(Id, String)>,
    /// The words of the row or run as they were last seen, where the place was taken from them.
    seen: Option<String>,
}

impl End {
    fn order(&self) -> (u32, u32, usize) {
        (self.part, self.row, self.at)
    }
}

/// A run of the region's words, or a row of a list, as it was last seen.
#[derive(Clone, Debug, PartialEq)]
struct Stood {
    part: u32,
    row: u32,
    key: Option<(Id, String)>,
    words: String,
}

/// The words of a region as they are.
fn snapshot(flat: &Flat) -> Vec<Stood> {
    flat.chunks
        .iter()
        .map(|chunk| Stood {
            part: chunk.part,
            row: chunk.row,
            key: chunk.key.clone(),
            words: chunk.words.clone(),
        })
        .collect()
}

/// Whether the words seen as `whole` are what they were: the last run may have more after it, and
/// a row of a list that is not on the page says nothing.
fn stood(flat: &Flat, whole: &[Stood]) -> bool {
    whole.iter().enumerate().all(|(at, seen)| {
        let chunk = flat.chunks.iter().find(|chunk| {
            chunk.part == seen.part
                && match &seen.key {
                    Some(_) => chunk.key == seen.key,
                    None => chunk.row == seen.row,
                }
        });
        match chunk {
            Some(chunk) if at + 1 == whole.len() => chunk.words.starts_with(&seen.words),
            Some(chunk) => chunk.words == seen.words,
            None => seen.key.is_some(),
        }
    })
}

/// The end of a region, whatever it holds.
const LAST: End = End {
    part: u32::MAX,
    row: u32::MAX,
    at: usize::MAX,
    key: None,
    seen: None,
};

/// What a person has selected, or the place they clicked (an empty selection, which shift and a
/// click extends from).
#[derive(Clone, Debug, PartialEq)]
pub struct Selection {
    region: u64,
    unit: Unit,
    /// What the first click took, by its two ends.
    origin: [End; 2],
    /// What is where the pointer was last.
    head: [End; 2],
    /// Where all the region's words were taken: the words as they were last seen.
    whole: Option<Vec<Stood>>,
}

/// The words of one row of a long list, or of a run of the region's words outside its lists.
struct Chunk {
    part: u32,
    row: u32,
    key: Option<(Id, String)>,
    words: String,
    /// The texts in it: each node, where its words start in these and how long they are.
    texts: Vec<(usize, usize, usize)>,
}

/// A region's words.
struct Flat {
    chunks: Vec<Chunk>,
    /// The long lists of the region, in order: each name and what goes between its rows.
    lists: Vec<(Id, String)>,
    /// Where each row of them that the page says is: its part, list, key and index.
    rows: Vec<(u32, Id, String, u32)>,
    /// What goes between words outside a list and a list's.
    between: String,
}

impl Flat {
    fn chunk(&self, part: u32, row: u32) -> Option<&Chunk> {
        self.chunks
            .iter()
            .find(|chunk| chunk.part == part && chunk.row == row)
    }

    /// The part the words after the last list are in.
    fn last_part(&self) -> u32 {
        u32::try_from(self.lists.len()).map_or(u32::MAX, |lists| lists.saturating_mul(2))
    }
}

/// What is drawn selected: a node, the bytes of its words and the colour of the ground.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Marked {
    pub node: usize,
    pub range: Range<usize>,
    pub color: Color,
}

/// The words of a text drawn as one: where they stand, in which font, what they show and where that
/// is in the words of their node.
struct Drawn<'a> {
    rect: Rect,
    font: Font,
    text: &'a str,
    stretches: Vec<Stretch>,
}

impl Drawn<'_> {
    /// How much of what it shows is in the words: less than all of it for a line that was cut.
    fn covered(&self) -> usize {
        self.stretches.last().map_or(0, |last| last.at + last.len)
    }
}

/// The words of a node that has them.
fn words_of(node: &Node) -> Option<String> {
    match &node.content {
        Content::Text(line) => Some(line.text.clone()),
        Content::Rich(rich) => Some(crate::rich::words(&rich.spans)),
        _ => None,
    }
}

/// The words of a node as they are drawn.
fn drawn(node: &Node) -> Vec<Drawn<'_>> {
    match &node.content {
        Content::Text(line) => text_origins(node, line)
            .into_iter()
            .filter(|(_, shown)| !shown.stretches.is_empty())
            .map(|(origin, shown)| Drawn {
                rect: Rect::new(origin.x, origin.y, shown.width, line.line_height),
                font: line.font,
                text: &shown.text,
                stretches: shown.stretches.clone(),
            })
            .collect(),
        Content::Rich(rich) => rich_boxes(node, rich)
            .into_iter()
            .filter_map(|(rect, piece)| {
                Some(Drawn {
                    rect,
                    font: rich.looks.get(piece.span)?.font,
                    text: &piece.text,
                    stretches: vec![Stretch {
                        at: 0,
                        from: piece.range.start,
                        len: piece.range.len(),
                    }],
                })
            })
            .collect(),
        _ => Vec::new(),
    }
}

/// Where across a run of words the ground of the bytes `range` of its node's words is: how far in
/// from its start, and how wide. `None` where none of them are shown in it.
pub(crate) fn ground(
    text: &str,
    stretches: &[Stretch],
    range: &Range<usize>,
    font: &Font,
    measure: &mut dyn Measure,
) -> Option<(f32, f32)> {
    let (mut start, mut end) = (usize::MAX, 0);
    for stretch in stretches {
        let last = stretch.from + stretch.len;
        if range.start <= last && range.end >= stretch.from {
            let shown =
                |place: usize| stretch.at + (place.clamp(stretch.from, last) - stretch.from);
            start = start.min(shown(range.start));
            end = end.max(shown(range.end));
        }
    }
    // A line that was cut ends in a "…", which stands for what is past it.
    let covered = stretches
        .last()
        .map_or((0, 0), |last| (last.at + last.len, last.from + last.len));
    if text.len() > covered.0 && range.end > covered.1 {
        start = start.min(covered.0);
        end = text.len();
    }
    if start >= end {
        return None;
    }
    let across = measure.offsets(font, text, &[start, end]);
    let (from, to) = (*across.first()?, *across.get(1)?);
    (to > from).then_some((from, to - from))
}

/// Whether nothing of the node is among the words of what holds it.
fn skipped(node: &Node) -> bool {
    node.hidden
        || node.exiting
        || node.overlay
        || node.opacity <= 0.0
        || node.meta.selectable == Some(false)
        || node.meta.field.is_some()
        || matches!(node.content, Content::Editor(_) | Content::Browser)
}

/// What names the box at `index` from one build of a page to the next: its own name, or else where
/// it stands in the tree.
fn name_of(laid: &Laid, index: usize) -> u64 {
    let mut node = laid.nodes.get(index);
    if let Some(id) = node.and_then(|node| node.meta.id) {
        return id.number();
    }
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    while let Some(found) = node {
        for byte in found.slot.to_le_bytes() {
            hash ^= u64::from(byte);
            hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
        }
        node = found.parent.and_then(|parent| laid.nodes.get(parent));
    }
    hash
}

/// The region named `region`: the box, on the page as it is now.
fn find(laid: &Laid, region: u64) -> Option<usize> {
    (0..laid.nodes.len()).find(|&index| {
        laid.nodes
            .get(index)
            .is_some_and(|node| node.meta.selectable == Some(true) && !node.hidden && !node.exiting)
            && name_of(laid, index) == region
    })
}

/// The box of the region at `(x, y)`, pixels.
fn node_at(laid: &Laid, x: f32, y: f32) -> Option<usize> {
    let mut held = laid
        .nodes
        .iter()
        .rposition(|node| !node.hidden && !node.exiting && Laid::seen_at(node, x, y));
    let mut found = None;
    while let Some(index) = held {
        let node = laid.nodes.get(index)?;
        // The room of a field, an editor or a browser is the host's: a press there is its own.
        if node.meta.field.is_some()
            || matches!(node.content, Content::Editor(_) | Content::Browser)
        {
            return None;
        }
        match node.meta.selectable {
            Some(true) => found = Some(index),
            Some(false) => break,
            None => {}
        }
        // What is laid over the page is no part of the region it is written in.
        if node.overlay {
            break;
        }
        held = node.parent;
    }
    found
}

/// The name of the region at `at` (points), where there is one: a press there may select.
pub fn region_at(laid: &Laid, at: Point) -> Option<u64> {
    node_at(laid, at.x * laid.scale, at.y * laid.scale).map(|index| name_of(laid, index))
}

/// The boxes that scroll around what is at `at` (points), innermost first: what a drag from there
/// scrolls once it goes past their edges ([`scrolls_past`]).
pub fn scrollers_at(laid: &Laid, at: Point) -> Vec<Id> {
    let (x, y) = (at.x * laid.scale, at.y * laid.scale);
    let mut held = laid
        .nodes
        .iter()
        .rposition(|node| !node.hidden && !node.exiting && Laid::seen_at(node, x, y));
    let mut out = Vec::new();
    while let Some(node) = held.and_then(|index| laid.nodes.get(index)) {
        if let Some(id) = node.meta.id.filter(|_| node.extent.is_some()) {
            out.push(id);
        }
        held = node.parent;
    }
    out
}

/// Where the boxes of `scrollers` ([`scrollers_at`]) are to go for a drag held at `at` (points):
/// down or up by the innermost of them that has further to go that way, by as far as the pointer is
/// past its edge, and across the same way; none where the pointer is past none.
pub fn scrolls_past(laid: &Laid, scrollers: &[Id], at: Point) -> Vec<ScrollTo> {
    let found = |across: bool| {
        scrollers.iter().find_map(|&id| {
            let extent = laid.scroll_extent(id)?;
            let shown = laid.showing(id)?;
            let (point, from, to, offset, most) = if across {
                (
                    at.x,
                    shown.x,
                    shown.right(),
                    extent.offset.x,
                    extent.max_offset_x(),
                )
            } else {
                (
                    at.y,
                    shown.y,
                    shown.bottom(),
                    extent.offset.y,
                    extent.max_offset(),
                )
            };
            let past = (point - from).min(0.0) + (point - to).max(0.0);
            let next = (offset + past).clamp(0.0, most);
            (past != 0.0 && (next - offset).abs() > f32::EPSILON).then_some((id, next))
        })
    };
    let ask = |id| ScrollTo {
        id,
        x: None,
        y: None,
        animate: false,
        zoom: None,
        at: None,
    };
    let mut out: Vec<ScrollTo> = Vec::new();
    if let Some((id, x)) = found(true) {
        out.push(ScrollTo {
            x: Some(x),
            ..ask(id)
        });
    }
    if let Some((id, y)) = found(false) {
        match out.iter_mut().find(|asked| asked.id == id) {
            Some(asked) => asked.y = Some(y),
            None => out.push(ScrollTo {
                y: Some(y),
                ..ask(id)
            }),
        }
    }
    out
}

/// The walk of a region's tree that flattens its words.
struct Walk<'a> {
    laid: &'a Laid,
    /// The region's box, and the children of each box of it, by where the box is from it.
    region: usize,
    children: Vec<Vec<usize>>,
    flat: Flat,
    /// Which run of words the walk is in ([`End::part`]), and in which row of a list.
    part: u32,
    row: Option<(u32, String)>,
    /// Whether the chunk of where the walk is has been begun.
    open: bool,
    /// What goes before the next words of the chunk, and whether a box said so itself
    /// (`copy_between`).
    between: Option<(String, bool)>,
}

impl Walk<'_> {
    /// Puts the words under the box at `index` where the walk is; whether it had any.
    fn walk(&mut self, index: usize) -> bool {
        let Some(node) = self.laid.nodes.get(index) else {
            return false;
        };
        if index != self.region && skipped(node) {
            return false;
        }
        if let Some(words) = words_of(node) {
            return !words.is_empty() && self.put(index, &words);
        }
        if let Some(row) = node
            .meta
            .row
            .as_ref()
            .filter(|_| !self.part.is_multiple_of(2) && self.row.is_none())
        {
            self.row = Some((row.index, row.key.clone()));
            if let Some(&(list, _)) = self.flat.lists.last() {
                self.flat
                    .rows
                    .push((self.part, list, row.key.clone(), row.index));
            }
            self.open = false;
            let had = self.walk_children(index, node);
            self.row = None;
            self.open = false;
            return had;
        }
        if let Some(id) = node
            .meta
            .id
            .filter(|_| node.meta.list && self.part.is_multiple_of(2))
        {
            let between = node.meta.copy_between.clone();
            self.flat
                .lists
                .push((id, between.unwrap_or_else(|| "\n".to_owned())));
            self.part = self.flat.last_part().saturating_sub(1);
            self.open = false;
            let had = self.walk_children(index, node);
            self.part = self.flat.last_part();
            self.open = false;
            return had;
        }
        self.walk_children(index, node)
    }

    fn walk_children(&mut self, index: usize, node: &Node) -> bool {
        let children = index
            .checked_sub(self.region)
            .and_then(|at| self.children.get_mut(at))
            .map(std::mem::take)
            .unwrap_or_default();
        // The box of the last child that had words.
        let mut last: Option<Rect> = None;
        for child in children {
            // A box farther out said already what goes before the next words.
            let ours = self.between.is_none() && last.is_some();
            let rect = self
                .laid
                .nodes
                .get(child)
                .map_or_else(Rect::default, |n| n.rect);
            if ours && let Some(last) = last {
                self.between = Some(between(node, last, rect));
            }
            if self.walk(child) {
                last = Some(rect);
            } else if ours {
                self.between = None;
            }
        }
        last.is_some()
    }

    /// Puts the words of the text at `index` in the chunk of where the walk is; `false` for the
    /// words a long list's box has outside its rows, which are no row's.
    fn put(&mut self, index: usize, words: &str) -> bool {
        if !self.part.is_multiple_of(2) && self.row.is_none() {
            return false;
        }
        if !self.open {
            let (row, key) = match (&self.row, self.flat.lists.last()) {
                (Some((row, key)), Some((list, _))) => (*row, Some((*list, key.clone()))),
                _ => (0, None),
            };
            self.flat.chunks.push(Chunk {
                part: self.part,
                row,
                key,
                words: String::new(),
                texts: Vec::new(),
            });
            self.open = true;
            self.between = None;
        }
        let between = self.between.take();
        let Some(chunk) = self.flat.chunks.last_mut() else {
            return false;
        };
        if let Some((between, its_own)) = between.filter(|_| !chunk.words.is_empty()) {
            // Words that end in the break themselves, or in a space, are not given a second; what a
            // box says it puts between its words is put as it is.
            let said = !its_own
                && ((between == "\n" && chunk.words.ends_with('\n'))
                    || (between == " "
                        && (chunk.words.ends_with(char::is_whitespace)
                            || words.starts_with(char::is_whitespace))));
            if !said {
                chunk.words.push_str(&between);
            }
        }
        chunk.texts.push((index, chunk.words.len(), words.len()));
        chunk.words.push_str(words);
        true
    }
}

/// What goes between the words of two children of `node`, the one in `last` and the one in `next`.
fn between(node: &Node, last: Rect, next: Rect) -> (String, bool) {
    if let Some(between) = &node.meta.copy_between {
        return (between.clone(), true);
    }
    let by_its_flow = match node.flow {
        Flow::Column => "\n",
        Flow::Row => " ",
        // Cells side by side are a row of a table.
        Flow::Grid if next.y < last.bottom() - 0.5 && last.y < next.bottom() - 0.5 => "\t",
        Flow::Grid => "\n",
    };
    (by_its_flow.to_owned(), false)
}

/// The words of the region whose box is at `region`.
fn flatten(laid: &Laid, region: usize) -> Flat {
    let end = laid.subtree_end(region);
    let mut children = vec![Vec::new(); end - region];
    for index in region + 1..end {
        if let Some(parent) = laid.nodes.get(index).and_then(|node| node.parent)
            && let Some(of) = parent
                .checked_sub(region)
                .and_then(|at| children.get_mut(at))
        {
            of.push(index);
        }
    }
    let between = laid
        .nodes
        .get(region)
        .and_then(|node| node.meta.copy_between.clone())
        .unwrap_or_else(|| "\n".to_owned());
    let mut walk = Walk {
        laid,
        region,
        children,
        flat: Flat {
            chunks: Vec::new(),
            lists: Vec::new(),
            rows: Vec::new(),
            between,
        },
        part: 0,
        row: None,
        open: false,
        between: None,
    };
    walk.walk(region);
    walk.flat
}

/// A line of words on the page: what a point is told among.
struct Across<'a> {
    chunk: &'a Chunk,
    /// Where the words of its node start in the chunk's, and how long they are.
    start: usize,
    length: usize,
    drawn: Vec<Drawn<'a>>,
}

impl Across<'_> {
    fn rect(&self) -> Rect {
        let first = self.drawn.first().map_or_else(Rect::default, |d| d.rect);
        let right = self.drawn.last().map_or(first.x, |d| d.rect.right());
        Rect::new(first.x, first.y, right - first.x, first.h)
    }

    /// The place in its node's words its first letter is at.
    fn first(&self) -> usize {
        self.drawn
            .first()
            .and_then(|drawn| drawn.stretches.first())
            .map_or(0, |stretch| stretch.from)
    }

    /// The place after its last letter: the end of the words, for a line that was cut.
    fn after(&self) -> usize {
        self.drawn.last().map_or(0, |drawn| {
            if drawn.text.len() > drawn.covered() {
                self.length
            } else {
                drawn
                    .stretches
                    .last()
                    .map_or(0, |stretch| stretch.from + stretch.len)
            }
        })
    }

    /// The place in its node's words nearest `x`, pixels; or, `under`, the start of the letter
    /// that is under it.
    fn place(
        &self,
        x: f32,
        under: bool,
        measure: &mut dyn Measure,
        letters: &dyn Letters,
    ) -> usize {
        let rect = self.rect();
        if x <= rect.x {
            return self.first();
        }
        if x >= rect.right() {
            return self.after();
        }
        let Some(drawn) = self
            .drawn
            .iter()
            .rfind(|drawn| drawn.rect.x <= x)
            .or_else(|| self.drawn.first())
        else {
            return self.first();
        };
        let at = letters.graphemes(drawn.text);
        let across = measure.offsets(&drawn.font, drawn.text, &at);
        let from = x - drawn.rect.x;
        let edges = at.iter().zip(&across);
        let nearest = if under {
            edges.take_while(|(_, edge)| **edge <= from).last()
        } else {
            edges.min_by(|(_, a), (_, b)| (**a - from).abs().total_cmp(&(**b - from).abs()))
        }
        .map_or(0, |(at, _)| *at);
        if nearest > drawn.covered() {
            return self.length;
        }
        let stretch = drawn
            .stretches
            .iter()
            .find(|stretch| nearest <= stretch.at + stretch.len);
        stretch.map_or(self.length, |stretch| {
            stretch.from + nearest.saturating_sub(stretch.at)
        })
    }
}

/// The lines of a region's words that show, in the order of its words.
fn lines<'a>(laid: &'a Laid, flat: &'a Flat) -> Vec<Across<'a>> {
    let mut out: Vec<Across<'a>> = Vec::new();
    for chunk in &flat.chunks {
        for &(index, start, length) in &chunk.texts {
            let Some(node) = laid.nodes.get(index) else {
                continue;
            };
            let clip = node.clip.rect;
            let mut top = None;
            for drawn in drawn(node) {
                if drawn.rect.y >= clip.bottom() || drawn.rect.bottom() <= clip.y {
                    continue;
                }
                match out.last_mut() {
                    Some(line) if top == Some(drawn.rect.y.to_bits()) => line.drawn.push(drawn),
                    _ => {
                        top = Some(drawn.rect.y.to_bits());
                        out.push(Across {
                            chunk,
                            start,
                            length,
                            drawn: vec![drawn],
                        });
                    }
                }
            }
        }
    }
    out
}

/// The chunk of `flat` the point `(x, y)`, pixels, is nearest the words of, and the place in them.
fn place_at<'a>(
    laid: &'a Laid,
    flat: &'a Flat,
    (x, y): (f32, f32),
    unit: Unit,
    measure: &mut dyn Measure,
    letters: &dyn Letters,
) -> Option<(&'a Chunk, usize)> {
    let away = |value: f32, from: f32, to: f32| (from - value).max(value - to).max(0.0);
    let lines = lines(laid, flat);
    let (line, down) = lines
        .iter()
        .map(|line| {
            let rect = line.rect();
            (
                line,
                away(y, rect.y, rect.bottom()),
                away(x, rect.x, rect.right()),
            )
        })
        .min_by(|a, b| a.1.total_cmp(&b.1).then(a.2.total_cmp(&b.2)))
        .map(|(line, down, _)| (line, down))?;
    let place = if down <= 0.0 {
        line.place(x, unit != Unit::Letter, measure, letters)
    } else if y < line.rect().y {
        line.first()
    } else {
        line.after()
    };
    Some((line.chunk, line.start + place.min(line.length)))
}

/// The two ends of what a click at `at` among the words of `chunk` takes.
fn ends(chunk: &Chunk, at: usize, unit: Unit, letters: &dyn Letters) -> [End; 2] {
    let words = &chunk.words;
    let (from, to) = match unit {
        Unit::Letter => (at, at),
        Unit::Word => letters.word_at(words, at),
        Unit::Paragraph => {
            let from = words
                .get(..at)
                .and_then(|before| before.rfind('\n'))
                .map_or(0, |found| found + 1);
            let to = words
                .get(at..)
                .and_then(|after| after.find('\n'))
                .map_or(words.len(), |found| at + found);
            (from, to)
        }
    };
    [from, to].map(|at| End {
        part: chunk.part,
        row: chunk.row,
        at,
        key: chunk.key.clone(),
        seen: Some(words.clone()),
    })
}

/// Whether the words up to `end` (all the words of its row or run, where `whole`) are what they
/// were when it was last seen. A row that is not on the page says nothing.
fn stands(flat: &Flat, end: &End, whole: bool) -> bool {
    let chunk = flat.chunk(end.part, end.row);
    let chunk = match &end.key {
        Some((list, _)) => {
            if flat.lists.get((end.part / 2) as usize).map(|(id, _)| *id) != Some(*list) {
                return false;
            }
            match chunk {
                Some(chunk) if chunk.key == end.key => chunk,
                _ => return true,
            }
        }
        None => match chunk {
            Some(chunk) => chunk,
            None => return end.seen.is_none(),
        },
    };
    match &end.seen {
        None => true,
        Some(seen) if whole => chunk.words == *seen,
        Some(seen) => chunk.words.get(..end.at) == seen.get(..end.at),
    }
}

impl Selection {
    /// What a click at `at` (points) takes, `unit` of it; `None` where there is no region with
    /// words that show.
    pub fn begin(
        laid: &Laid,
        at: Point,
        unit: Unit,
        measure: &mut dyn Measure,
        letters: &dyn Letters,
    ) -> Option<Self> {
        let at = (at.x * laid.scale, at.y * laid.scale);
        let region = node_at(laid, at.0, at.1)?;
        let flat = flatten(laid, region);
        let (chunk, place) = place_at(laid, &flat, at, unit, measure, letters)?;
        let taken = ends(chunk, place, unit, letters);
        Some(Self {
            region: name_of(laid, region),
            unit,
            origin: taken.clone(),
            head: taken,
            whole: None,
        })
    }

    /// Takes the selection to `at` (points), from what the first click took: a drag, or shift and
    /// a click. The point may be anywhere: the place is the nearest one among the region's words.
    pub fn extend(
        &mut self,
        laid: &Laid,
        at: Point,
        measure: &mut dyn Measure,
        letters: &dyn Letters,
    ) {
        let Some(region) = find(laid, self.region) else {
            return;
        };
        let flat = flatten(laid, region);
        let at = (at.x * laid.scale, at.y * laid.scale);
        if let Some((chunk, place)) = place_at(laid, &flat, at, self.unit, measure, letters) {
            self.head = ends(chunk, place, self.unit, letters);
        }
    }

    /// Takes all the words of the region, as the page is now.
    pub fn all(&mut self, laid: &Laid) {
        self.whole = find(laid, self.region).map(|region| snapshot(&flatten(laid, region)));
        let first = End {
            part: 0,
            row: 0,
            at: 0,
            key: None,
            seen: None,
        };
        self.unit = Unit::Letter;
        self.origin = [first, LAST];
        self.head = self.origin.clone();
    }

    /// The name of its region ([`region_at`]).
    pub fn region(&self) -> u64 {
        self.region
    }

    /// The first and the last place of what is selected.
    fn range(&self) -> (&End, &End) {
        let [from, to] = &self.origin;
        let [head_from, head_to] = &self.head;
        (
            if head_from.order() < from.order() {
                head_from
            } else {
                from
            },
            if head_to.order() > to.order() {
                head_to
            } else {
                to
            },
        )
    }

    /// Whether it is a place and no words.
    pub fn is_empty(&self) -> bool {
        let (from, to) = self.range();
        from.order() >= to.order()
    }

    /// The page was built again: whether the selection stands, as it does while its region is
    /// there and the words up to its end are what they were. A region is named by its box, and a
    /// box with no name of its own by where it stands: where other elements put it elsewhere, it is
    /// the one that has the words.
    pub fn keep(&mut self, laid: &Laid) -> bool {
        let named = find(laid, self.region);
        let others = (0..laid.nodes.len()).filter(|&at| {
            Some(at) != named
                && laid.nodes.get(at).is_some_and(|node| {
                    node.meta.selectable == Some(true) && !node.hidden && !node.exiting
                })
        });
        for region in named.into_iter().chain(others) {
            let mut kept = self.clone();
            if kept.keep_in(laid, region) {
                kept.region = name_of(laid, region);
                *self = kept;
                return true;
            }
        }
        false
    }

    /// [`Selection::keep`], as far as the region whose box is at `region` goes.
    fn keep_in(&mut self, laid: &Laid, region: usize) -> bool {
        let flat = flatten(laid, region);
        if !self.follow(&flat) {
            return false;
        }
        let (from, to) = self.range();
        let same = (from.part, from.row) == (to.part, to.row);
        if !stands(&flat, to, false) || (!same && !stands(&flat, from, true)) {
            return false;
        }
        if let Some(whole) = &self.whole {
            if !stood(&flat, whole) {
                return false;
            }
            self.whole = Some(snapshot(&flat));
        }
        for end in self.origin.iter_mut().chain(&mut self.head) {
            if end.seen.is_some()
                && let Some(chunk) = flat.chunk(end.part, end.row)
                && chunk.key == end.key
            {
                end.seen = Some(chunk.words.clone());
            }
        }
        true
    }

    /// Rows put in before the ones of the ends, or taken out, move them: an end is found by its
    /// key on the page, or where its list says its row is now ([`Laid::selection_ends`]); `false`
    /// where the list says the row is gone.
    fn follow(&mut self, flat: &Flat) -> bool {
        for end in self.origin.iter_mut().chain(&mut self.head) {
            let Some((list, key)) = &end.key else {
                continue;
            };
            let found = flat
                .rows
                .iter()
                .find(|(part, at, said, _)| *part == end.part && at == list && said == key);
            match found {
                Some(&(.., GONE)) => return false,
                Some(&(.., row)) => end.row = row,
                None => {}
            }
        }
        true
    }

    /// The rows of long lists that are ends of the selection, for the lists to say where they are
    /// once rows are put in or taken out.
    fn row_ends(&self) -> Vec<SelectedEnd> {
        let mut out: Vec<SelectedEnd> = Vec::new();
        for end in self.origin.iter().chain(&self.head) {
            if let Some((list, key)) = &end.key {
                let end = SelectedEnd {
                    list: *list,
                    row: end.row,
                    key: key.clone(),
                };
                if !out.contains(&end) {
                    out.push(end);
                }
            }
        }
        out
    }

    /// What is selected, as it is copied: the words the page has, and the rows of its long lists
    /// the page is to be asked the words of.
    pub fn copied(&self, laid: &Laid) -> Vec<Copied> {
        let (from, to) = self.range();
        let Some(region) = find(laid, self.region).filter(|_| from.order() < to.order()) else {
            return Vec::new();
        };
        let flat = flatten(laid, region);
        let mut out: Vec<Copied> = Vec::new();
        // The part the last stretch was of: rows of one list have the list's own break between.
        let mut last: Option<u32> = None;
        for part in from.part..=to.part.min(flat.last_part()) {
            let list = (!part.is_multiple_of(2))
                .then(|| flat.lists.get((part / 2) as usize))
                .flatten();
            let mut push = |taken: Taken| {
                let between = match list {
                    _ if out.is_empty() => String::new(),
                    Some((_, rows)) if last == Some(part) => rows.clone(),
                    _ => flat.between.clone(),
                };
                last = Some(part);
                out.push(Copied { between, taken });
            };
            // The words of a row or a run, cut at the ends that are in it.
            let cut = |row: u32, words: &str| {
                let start = if (part, row) == (from.part, from.row) {
                    from.at.min(words.len())
                } else {
                    0
                };
                let end = if (part, row) == (to.part, to.row) {
                    to.at.min(words.len())
                } else {
                    words.len()
                };
                Taken::Words(words.get(start..end).unwrap_or_default().to_owned())
            };
            let Some((id, rows)) = list else {
                if let Some(chunk) = flat.chunk(part, 0) {
                    push(cut(0, &chunk.words));
                }
                continue;
            };
            let low = if part == from.part { from.row } else { 0 };
            let high = (part == to.part).then_some(to.row);
            // The rows whose words are known: those on the page.
            let mut built: Vec<(u32, &str)> = flat
                .chunks
                .iter()
                .filter(|chunk| chunk.part == part)
                .map(|chunk| (chunk.row, chunk.words.as_str()))
                .filter(|(row, _)| *row >= low && high.is_none_or(|high| *row <= high))
                .collect();
            built.sort_by_key(|(row, _)| *row);
            let mark = |end: &End| {
                end.key.as_ref().map(|(_, key)| RowMark {
                    key: key.clone(),
                    at: u32::try_from(end.at).unwrap_or(u32::MAX),
                })
            };
            let unbuilt = |first_row: u32, last_row: Option<u32>| Taken::Rows {
                list: *id,
                from: first_row,
                to: last_row,
                first: (part == from.part && first_row == from.row)
                    .then(|| mark(from))
                    .flatten(),
                last: (part == to.part && last_row == Some(to.row))
                    .then(|| mark(to))
                    .flatten(),
                between: rows.clone(),
            };
            let mut next = low;
            for (row, words) in built {
                if row > next {
                    push(unbuilt(next, Some(row - 1)));
                }
                push(cut(row, words));
                next = row.saturating_add(1);
            }
            if high.is_none_or(|high| next <= high) {
                push(unbuilt(next, high));
            }
        }
        out
    }

    /// What is drawn selected of `laid`, in the order of its nodes.
    fn marks(&self, laid: &Laid, color: Color) -> Vec<Marked> {
        let (from, to) = self.range();
        let Some(region) = find(laid, self.region).filter(|_| from.order() < to.order()) else {
            return Vec::new();
        };
        let mut out = Vec::new();
        for chunk in &flatten(laid, region).chunks {
            let of = (chunk.part, chunk.row);
            if of < (from.part, from.row) || of > (to.part, to.row) {
                continue;
            }
            let start = if of == (from.part, from.row) {
                from.at
            } else {
                0
            };
            let end = if of == (to.part, to.row) {
                to.at
            } else {
                usize::MAX
            };
            for &(node, at, length) in &chunk.texts {
                let (first, last) = (start.max(at), end.min(at + length));
                if first < last {
                    out.push(Marked {
                        node,
                        range: first - at..last - at,
                        color,
                    });
                }
            }
        }
        out.sort_by_key(|marked| marked.node);
        out
    }

    /// Whether the point `at` (points) is on the ground of what is selected.
    pub fn holds(&self, laid: &Laid, at: Point, measure: &mut dyn Measure) -> bool {
        let (x, y) = (at.x * laid.scale, at.y * laid.scale);
        self.marks(laid, Role::Selection.solid())
            .iter()
            .any(|marked| {
                laid.nodes.get(marked.node).is_some_and(|node| {
                    node.clip.contains(x, y)
                        && drawn(node).iter().any(|drawn| {
                            ground(
                                drawn.text,
                                &drawn.stretches,
                                &marked.range,
                                &drawn.font,
                                measure,
                            )
                            .is_some_and(|(from, width)| {
                                Rect::new(drawn.rect.x + from, drawn.rect.y, width, drawn.rect.h)
                                    .contains(x, y)
                            })
                        })
                })
            })
    }
}

impl Laid {
    /// Draws the ground of `selection` behind its words from the next [`Laid::paint`] on, `strength`
    /// (`0.0..=1.0`) of the theme's colour of what is selected; `None` draws none.
    pub fn highlight(&mut self, selection: Option<&Selection>, strength: f32) {
        self.selected = selection.map_or_else(Vec::new, |selection| {
            selection.marks(self, Role::Selection.alpha(strength))
        });
        self.selection = selection.map_or_else(Vec::new, |selection| selection.copied(self));
        self.selection_ends = selection.map_or_else(Vec::new, Selection::row_ends);
    }

    /// The rows of long lists on the page whose words, as their lists say them, are not the ones
    /// they draw: what a copy would not have of a row not on the page.
    #[must_use]
    pub fn misspoken_rows(&self) -> Vec<Misspoken> {
        let mut out = Vec::new();
        for (at, node) in self.nodes.iter().enumerate() {
            let listed = node.meta.id.filter(|_| node.meta.list && !node.hidden);
            // A list whose words cannot be selected is never copied: its words are not looked at.
            let Some(id) = listed.filter(|_| self.may_be_selected(at)) else {
                continue;
            };
            let flat = flatten(self, at);
            for row in self
                .nodes
                .iter()
                .take(self.subtree_end(at))
                .skip(at + 1)
                .filter(|row| !row.hidden && !row.exiting)
                .filter_map(|row| row.meta.row.as_ref())
            {
                let Some(said) = &row.words else {
                    continue;
                };
                let drawn = flat
                    .chunk(1, row.index)
                    .map_or("", |chunk| chunk.words.as_str());
                if drawn != said {
                    out.push(Misspoken {
                        list: id,
                        row: row.index,
                        drawn: drawn.to_owned(),
                        said: said.clone(),
                    });
                }
            }
        }
        out
    }

    /// Whether the words in the box at `at` can be selected: the nearest box that says either way
    /// says they can.
    fn may_be_selected(&self, at: usize) -> bool {
        std::iter::successors(self.nodes.get(at), |node| {
            node.parent.and_then(|parent| self.nodes.get(parent))
        })
        .find_map(|node| node.meta.selectable)
        .unwrap_or(false)
    }

    /// The part of the box named `id` that shows, points: what it has of itself within the boxes
    /// around it.
    fn showing(&self, id: Id) -> Option<Rect> {
        let node = self.nodes.iter().find(|node| node.meta.id == Some(id))?;
        let shown = node.rect.intersect(node.clip.rect);
        let s = self.scale;
        Some(Rect::new(
            shown.x / s,
            shown.y / s,
            shown.w / s,
            shown.h / s,
        ))
    }

    /// What of the node at `index` is drawn selected.
    pub(crate) fn marked(&self, index: usize) -> Option<&Marked> {
        let at = self
            .selected
            .binary_search_by_key(&index, |marked| marked.node)
            .ok()?;
        self.selected.get(at)
    }
}
