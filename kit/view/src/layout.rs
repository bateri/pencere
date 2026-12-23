//! Laying a page out: the element tree becomes a Taffy tree (flexbox and grid, in pixels),
//! the host measures the lines of text, and what comes back is every element's box in the
//! page's pixels, ready to be painted ([`Laid::paint`]).

use std::collections::{HashMap, HashSet, VecDeque};

use taffy::geometry::{Line, Point as TPoint, Rect as TRect, Size as TSize};
use taffy::style::{
    AlignItems, AvailableSpace, Dimension, Display as TDisplay, FlexDirection, FlexWrap,
    GridPlacement, GridTemplateComponent, JustifyContent, LengthPercentage, LengthPercentageAuto,
    MaxTrackSizingFunction, MinTrackSizingFunction, Overflow as TOverflow, Position,
    Style as TStyle,
};
use taffy::{Baselines, NodeId, TaffyTree, compute_leaf_layout};

use crate::BrowserOptions;
use crate::edit::EditorOptions;
use crate::element::{Carry, FieldKind, Fit, Kind, Meta, Spark, State};
use crate::paint::Quad;
use crate::rich::{Look, RichLine, cut_line, lay_lines};
use crate::selection::{Copied, Marked, SelectedEnd};
use crate::style::{
    Anchor, Border, Direction, Display, Gradient, Items, Justify, Length, Overflow, Ring, Shadow,
    Side, Style, TextStyle, Track, Truncate, Zoom,
};
use crate::text::{
    FITS, PlainLine, Stretch, ZOOM_TEXT, field_baseline_in, field_line_height, first_baseline,
    lines_top, placed_lines, wrap_lines,
};
use crate::{
    Align, Clip, Color, Command, Element, FadeEdge, Family, Font, Id, Measure, Metrics, Path,
    Point, Press, Rect, Role, Size, Span,
};

/// The fewest and the most lines a field of lines is as tall as ([`Element::field_rows`]).
const MOST_FIELD_ROWS: (u16, u16) = (1, 100);

/// The text a page is written in until a box says otherwise: the terminal's face at 12.5
/// points, regular, in the foreground, at the start of its box.
pub(crate) const DEFAULT_TEXT: TextStyle = TextStyle {
    family: Some(Family::Terminal),
    size: Some(ZOOM_TEXT),
    weight: Some(400),
    italic: Some(false),
    underline: Some(false),
    strike: Some(false),
    color: Some(Role::Foreground.solid()),
    align: Some(Align::Start),
};

/// A line of text laid out (or, `wrap`, the lines its words take in its box).
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct TextLine {
    pub text: String,
    pub font: Font,
    pub color: Color,
    pub align: Align,
    pub truncate: Truncate,
    /// How far in from the end of the box a line that thins out is whole, pixels; two letters'
    /// widths where it is not said.
    pub fade: Option<f32>,
    pub wrap: bool,
    pub underline: bool,
    pub strike: bool,
    /// The lines of the text as they are drawn ([`lay_text`]): none before the page is laid out,
    /// and none where the host draws no words.
    pub lines: Vec<PlainLine>,
    /// How tall each of them is, and how wide the text is set in one, pixels.
    pub line_height: f32,
    pub whole: f32,
}

/// An image laid out: what the host said of its size when the page was laid out, so that what
/// is drawn is what the room was made for.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Placed {
    pub src: String,
    pub page: u32,
    pub fit: Fit,
    pub tint: Option<Color>,
    /// The size of the image itself, pixels (a point to a pixel, times the scale); `None` while
    /// the host did not know it.
    pub natural: Option<Size>,
    /// What the element keeps between its box and the image: padding and border, pixels (top,
    /// right, bottom, left).
    pub inset: [f32; 4],
}

/// A text of many looks laid out: its parts, the look each comes to over the element's, and the
/// lines they take in the element's box (pieces placed against its left edge, pixels).
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Rich {
    /// The element's own look: what a part does not say.
    pub base: TextLine,
    pub spans: Vec<Span>,
    pub looks: Vec<Look>,
    /// The height of each line, pixels.
    pub line_height: f32,
    /// How far down from the top of its line each part is drawn, pixels: a part that reaches less
    /// above its baseline than the one that reaches most is put down by the difference, so that the
    /// parts of a line stand on one baseline ([`rich_line`]).
    pub drops: Vec<f32>,
    pub lines: Vec<RichLine>,
}

/// The text an editor's room is in: the face, the size and the colour of the boxes around it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct EditorLook {
    pub font: Font,
    pub color: Color,
}

/// What a laid-out element draws besides its box.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Content {
    None,
    /// The room of an editor of the host's: the host draws in it.
    Editor(EditorLook),
    /// The room of a browser of the host's: the host draws in it.
    Browser,
    Text(TextLine),
    Rich(Rich),
    Spark(Spark),
    Image(Placed),
    Canvas(Vec<Path>),
}

/// Which way a box stands its children: what goes between their words when they are copied
/// follows it ([`crate::Element::copy_between`]).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Flow {
    #[default]
    Column,
    Row,
    Grid,
}

impl Flow {
    fn of(style: &Style) -> Self {
        match (style.display, style.direction) {
            (Display::Grid, _) => Self::Grid,
            (_, Direction::Row) => Self::Row,
            _ => Self::Column,
        }
    }
}

/// An element after layout: its box on the page, in pixels, and how it is drawn.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Node {
    /// The box, in the page's pixels.
    pub rect: Rect,
    /// What the boxes around it let be drawn: a rectangle, and the corners of the innermost of them
    /// that clips and is rounded.
    pub clip: Clip,
    /// A box nothing of which is drawn (it, or an ancestor, is `hidden`).
    pub hidden: bool,
    pub content: Content,
    pub fill: Option<Color>,
    pub gradient: Option<Gradient>,
    /// In pixels.
    pub border: Option<Border>,
    pub radii: [f32; 4],
    pub shadow: Option<Shadow>,
    /// The ring over it, in pixels: it takes no room and is drawn after what is inside the box.
    pub outline: Option<Ring>,
    /// How much of what it draws shows: its own opacity times those of the boxes that hold it.
    pub opacity: f32,
    /// The element that holds this one (its place in the paint order): for an overlay, the one it
    /// is written in, not the page.
    pub parent: Option<usize>,
    /// Which of the children of the element that holds it this one is, as the page wrote them
    /// (an overlay and a box that is not shown among them): with `parent`, its place in the page's
    /// tree ([`Laid::inspect`]).
    pub slot: u32,
    /// It is what is going out ([`crate::Motion::exit`]): drawn where it was, and no part of the
    /// page's tree.
    pub exiting: bool,
    pub meta: Meta,
    /// For a box that scrolls: how large its content is and how large the box is, pixels.
    pub extent: Option<(Size, Size)>,
    /// How far in from an edge of a box that scrolls what is in it thins out where there is more past
    /// that edge, pixels; 0 for none ([`Element::scroll_fade`]).
    pub scroll_fade: f32,
    /// For the room of an editor: how tall one of its rows is, pixels; 0 until it has been laid out.
    pub row: f32,
    /// How far the box moves its children up and left, pixels.
    pub scroll: (f32, f32),
    /// For a box that scrolls and may be zoomed: what it may be zoomed to, and what its content is
    /// laid out at now.
    pub zoom: Option<Zoom>,
    pub zoomed: f32,
    /// It is an overlay: placed against the page and drawn over the rest ([`Element::overlay`]).
    pub overlay: bool,
    /// Nothing inside it is drawn outside it (it clips, or it scrolls).
    pub clips: bool,
    /// How far its picture or its canvas is turned, degrees clockwise about its middle: where it
    /// spins ([`crate::Motion::spin`]).
    pub turn: f32,
    /// How many times as large its picture or its canvas is drawn, about its middle: where it is
    /// scaled ([`crate::Style::scale`], [`crate::Motion::cycle`]).
    pub scaled: f32,
    /// How far a loop ([`crate::Motion::cycle`]) has moved it from where the page put it, pixels:
    /// what is read of the page is read where the page put it.
    pub cycled: (f32, f32),
    /// The room the border takes inside the box, pixels: left, above, right, below (Taffy's).
    pub edge: [f32; 4],
    /// The room inside the box, in the border, around what is in it, pixels: left, above, right,
    /// below.
    pub pad: [f32; 4],
    /// It is put where the page says (laid over the rest, or an overlay), not where the box it is
    /// in has room for it.
    pub placed: bool,
    /// How wide a line of its text may be, pixels: the room inside its box before the box was
    /// rounded to whole pixels, which is what the text was measured in. Its lines are broken there
    /// when it is drawn, so that it draws as many as its box was made tall for.
    pub wraps_at: f32,
    /// For a text field of the host's: the font its words are set in, the text of the element
    /// (what it says or inherits) at the layout's scale.
    pub field_font: Option<Font>,
    pub flow: Flow,
}

impl Node {
    /// The room inside the border and the padding, where what the box holds (its words, its
    /// picture, what is in it) stands: empty where they are more than the box.
    pub(crate) fn content_box(&self) -> Rect {
        less(self.padding_box(), self.pad)
    }

    /// The box less its border, pixels: where a box that clips cuts, and a room of an editor scrolls.
    pub(crate) fn padding_box(&self) -> Rect {
        less(self.rect, self.edge)
    }

    /// What it lets the boxes inside it draw, where it clips: its clip cut at its padding box, with the
    /// corners of the box less its border (whether it clips or not; [`Node::child_clip`] is the one that
    /// asks).
    pub(crate) fn cut(&self) -> Clip {
        cut_at(self.clip, self.rect, self.edge, self.radii)
    }

    /// What the boxes inside it may draw: [`Node::cut`] where it clips, and its own clip where it does
    /// not.
    pub(crate) fn child_clip(&self) -> Clip {
        if !self.clips {
            return self.clip;
        }
        let cut = self.cut();
        match self.fade_widths() {
            Some(widths) => cut.faded(self.padding_box(), widths),
            None => cut,
        }
    }

    /// How far in from each edge, left, above, right, below, what a box that scrolls and says it
    /// fades thins out: its `scroll_fade` at each edge that has more past it, nothing at the others.
    fn fade_widths(&self) -> Option<[f32; 4]> {
        if self.scroll_fade <= 0.0 {
            return None;
        }
        let (content, view) = self.extent?;
        let along = |scroll: f32, content: f32, view: f32| {
            let reach = (content - view).max(0.0);
            let scrolled = scroll.clamp(0.0, reach);
            let (start, end) = FadeEdge::continues(scrolled, reach - scrolled);
            let width = |on: bool| if on { self.scroll_fade } else { 0.0 };
            (width(start), width(end))
        };
        let (left, right) = along(self.scroll.0, content.w, view.w);
        let (above, below) = along(self.scroll.1, content.h, view.h);
        Some([left, above, right, below])
    }
}

/// `outer` cut at the padding box of a box (its `rect` less its `edge`, the border), with the corners
/// of the box less its border: `radii` are the box's, pixels, and what a border takes of a corner is
/// the widest of its sides (they are all one width), never more than the radius is.
fn cut_at(outer: Clip, rect: Rect, edge: [f32; 4], radii: [f32; 4]) -> Clip {
    let border = edge.into_iter().fold(0.0_f32, f32::max);
    outer.within(
        less(rect, edge),
        radii.map(|radius| (radius - border).max(0.0)),
    )
}

/// A page laid out: every element's box, in the order they are painted.
#[derive(Clone, Debug, PartialEq)]
pub struct Laid {
    pub(crate) nodes: Vec<Node>,
    /// The scroll bars of the boxes that scroll, drawn after what is inside each box (and so under
    /// what covers it): the place of the box in `nodes` and its bars, pixels
    /// ([`crate::Scrolls::place`]).
    pub(crate) bars: Vec<(usize, Vec<Quad>)>,
    /// The page's size, pixels.
    pub size: Size,
    /// Pixels per point.
    pub scale: f32,
    /// The carets of the editors on the page: the editor's place in `nodes`, the caret's name and
    /// its box from the top-left of the editor's content as it is when nothing is scrolled, pixels
    /// ([`crate::Measure::editor`]).
    pub(crate) carets: Vec<(usize, Id, Rect)>,
    /// The ranges the page named in the editors: the editor's place in `nodes`, the range's name
    /// ([`Id::anchor`]) and its box in the content.
    pub(crate) ranges: Vec<(usize, Id, Rect)>,
    /// What the overlays of the page are anchored to.
    pub(crate) anchored: Vec<Id>,
    /// An editor with an overlay anchored to its caret was scrolled since the page was laid out:
    /// the overlay stands where the caret was ([`Laid::wants_layout`]).
    pub(crate) stale: bool,
    /// What is drawn selected, in the order of the nodes ([`Laid::highlight`]).
    pub(crate) selected: Vec<Marked>,
    /// What is selected of the page's words, as it is copied ([`Laid::highlight`]): what the
    /// page's own module is told of it.
    pub selection: Vec<Copied>,
    /// The rows of long lists that are ends of what is selected ([`Laid::highlight`]).
    pub selection_ends: Vec<SelectedEnd>,
}

/// What a Taffy leaf needs to be measured.
enum Leaf {
    Text {
        text: String,
        font: Font,
        /// Its words go on in new lines where the box is too narrow for them.
        wrap: bool,
        /// What the box keeps for its padding across, pixels: a width that is given is the box's,
        /// and the words have what is left of it.
        inset: f32,
        /// What it keeps above and below, pixels: the baseline is told from the room between.
        edges: (f32, f32),
    },
    /// A text of many looks: its parts, the fonts they are in, whether it wraps, and what its box
    /// keeps for its padding across, and above and below.
    Rich {
        spans: Vec<Span>,
        looks: Vec<Look>,
        wrap: bool,
        inset: f32,
        edges: (f32, f32),
    },
    /// A text field of the host's: where the baseline of its first line is, as far as the page knows
    /// it (the host draws the words): in the middle of the text box for a field of one line, and at
    /// the top of it for a field of lines.
    Field { foot: Foot },
    /// An image, with its size in pixels where the host knew it, and what the box keeps for its
    /// padding and border across and down: a side that is given is the box's, and the picture
    /// has what is left of it.
    Image {
        natural: Option<Size>,
        inset: (f32, f32),
    },
}

/// An element between the walk down (the tree being made) and the walk back (the boxes
/// being read).
struct Pending {
    id: NodeId,
    parent: Option<usize>,
    /// Which of the children of `parent` it is, as the page wrote them.
    slot: u32,
    meta: Meta,
    overflow: Overflow,
    /// Pixels.
    scroll: (f32, f32),
    zoom: Option<Zoom>,
    /// What the content is laid out at (1 for a box that is not zoomed).
    zoomed: f32,
    /// The room inside the box below and to the right of its content, pixels.
    pad_bottom: f32,
    pad_right: f32,
    hidden: bool,
    /// Its own opacity, `0.0..=1.0`.
    opacity: f32,
    /// How far its picture or canvas is turned and how large it is drawn, as the page says.
    turn: f32,
    scaled: f32,
    content: Content,
    fill: Option<Color>,
    gradient: Option<Gradient>,
    border: Option<Border>,
    radii: [f32; 4],
    shadow: Option<Shadow>,
    outline: Option<Ring>,
    /// For a text field of the host's: the font the host sets its words in (the element's text).
    field_font: Option<Font>,
    /// It is an overlay: a child of the page's box in the layout, whatever holds it.
    overlay: bool,
    /// It is laid over the rest of the box it is in, where the page says.
    absolute: bool,
    anchor: Option<Anchor>,
    flow: Flow,
}

/// An overlay met on the walk down, laid out after the rest as a child of the page: the element,
/// the text it inherits where it is written, the element that holds it there and which of its
/// children it is.
struct Lifted {
    element: Element,
    text: TextStyle,
    parent: usize,
    slot: u32,
}

/// Lays `root` out on a page of `viewport` pixels. A page is written in points: `scale` is
/// the pixels to a point. `measure` is asked for every line of text.
pub fn layout(mut root: Element, viewport: Size, scale: f32, measure: &mut dyn Measure) -> Laid {
    // The root is exactly the page: the percentages below it are the page's.
    root.style.width = Length::Px(viewport.w / scale);
    root.style.height = Length::Px(viewport.h / scale);
    // Room for every box at once: the tree and the list are as long as the page has elements, and
    // one that grows to that by doubling asks for twice the memory on every layout.
    let boxes = count(&root);
    let mut tree: TaffyTree<Leaf> = TaffyTree::with_capacity(boxes);
    let mut pending = Vec::with_capacity(boxes);
    let mut lifted = VecDeque::new();
    let (_, root_id) = build(
        &mut tree,
        &mut pending,
        &mut lifted,
        root,
        None,
        0,
        DEFAULT_TEXT,
        scale,
        measure,
    );
    // The overlays, after everything else (so drawn over it), each a child of the page's box: its
    // insets are the page's. An overlay inside an overlay is lifted in its turn.
    while let Some(Lifted {
        element,
        text,
        parent,
        slot,
    }) = lifted.pop_front()
    {
        let (index, id) = build(
            &mut tree,
            &mut pending,
            &mut lifted,
            element,
            Some(parent),
            slot,
            text,
            scale,
            measure,
        );
        if let Some(entry) = pending.get_mut(index) {
            entry.overlay = true;
        }
        let _ = tree.add_child(root_id, id);
    }

    let mut cache: HashMap<(Font, String), Metrics> = HashMap::new();
    let space = TSize {
        width: AvailableSpace::Definite(viewport.w),
        height: AvailableSpace::Definite(viewport.h),
    };
    let measured = tree.compute_layout_with_measure(root_id, space, |input, _node, leaf, style| {
        // Where the words of a leaf have their first baseline, which is told once the box is as tall
        // as it is: a line that is in the middle of its box has its baseline there.
        let mut foot: Option<Foot> = None;
        // taffy places a leaf (its padding, border and the sizes its style gives) around the room
        // its content measures, which is all that is the engine's to say. No style of the kit's
        // is a `calc()`, so there is none to resolve.
        let mut out = compute_leaf_layout(
            input,
            style,
            |_, _| 0.0,
            |known, available| {
                let natural = match leaf {
                    Some(Leaf::Text {
                        text,
                        font,
                        wrap: true,
                        inset,
                        edges,
                    }) => {
                        // As wide as the box it is given less its padding, or as the room there is
                        // (none at all when the layout asks how narrow it can be: the longest word),
                        // and as tall as the lines it then takes.
                        let given = known.width.map(|side| (side - *inset).max(0.0));
                        let budget = given.unwrap_or(match available.width {
                            AvailableSpace::Definite(room) => room,
                            AvailableSpace::MinContent => 0.0,
                            AvailableSpace::MaxContent => f32::INFINITY,
                        });
                        let mut metrics = |run: &str| {
                            *cache
                                .entry((*font, run.to_owned()))
                                .or_insert_with(|| measure.measure(font, run))
                        };
                        let whole = metrics(text);
                        let line_height = whole.height;
                        let lines = wrap_lines(text, budget, &mut |run| metrics(run).width);
                        let widest = lines
                            .iter()
                            .map(|line| metrics(line).width)
                            .fold(0.0, f32::max);
                        #[allow(clippy::cast_precision_loss)]
                        let height = line_height * lines.len() as f32;
                        foot = Some(Foot::Words {
                            edges: *edges,
                            line: line_height,
                            ascent: whole.ascent,
                            lines: lines.len(),
                            wrap: true,
                        });
                        Metrics {
                            width: widest,
                            height,
                            ascent: whole.ascent,
                        }
                    }
                    Some(Leaf::Text {
                        text, font, edges, ..
                    }) => {
                        let whole = *cache
                            .entry((*font, text.clone()))
                            .or_insert_with(|| measure.measure(font, text));
                        foot = Some(Foot::Words {
                            edges: *edges,
                            line: whole.height,
                            ascent: whole.ascent,
                            lines: 1,
                            wrap: false,
                        });
                        whole
                    }
                    Some(Leaf::Rich {
                        spans,
                        looks,
                        wrap,
                        inset,
                        edges,
                    }) => {
                        let budget = if *wrap {
                            let given = known.width.map(|side| (side - *inset).max(0.0));
                            given.unwrap_or(match available.width {
                                AvailableSpace::Definite(room) => room,
                                AvailableSpace::MinContent => 0.0,
                                AvailableSpace::MaxContent => f32::INFINITY,
                            })
                        } else {
                            f32::INFINITY
                        };
                        let mut width = |font: &Font, run: &str| {
                            cache
                                .entry((*font, run.to_owned()))
                                .or_insert_with(|| measure.measure(font, run))
                                .width
                        };
                        let lines = lay_lines(spans, looks, budget, *wrap, &mut width);
                        let widest = lines.iter().map(|line| line.width).fold(0.0, f32::max);
                        // The baseline of the line is the one all its pieces are drawn on.
                        let RichLineBox {
                            height: line_height,
                            ascent,
                            ..
                        } = rich_line(spans, looks, &mut |font, run| {
                            *cache
                                .entry((*font, run.to_owned()))
                                .or_insert_with(|| measure.measure(font, run))
                        });
                        #[allow(clippy::cast_precision_loss)]
                        let height = line_height * lines.len() as f32;
                        foot = Some(Foot::Words {
                            edges: *edges,
                            line: line_height,
                            ascent,
                            lines: lines.len(),
                            wrap: *wrap,
                        });
                        Metrics {
                            width: widest,
                            height,
                            ascent,
                        }
                    }
                    Some(Leaf::Field { foot: of }) => {
                        foot = Some(*of);
                        Metrics::default()
                    }
                    Some(Leaf::Image { natural, inset }) => {
                        // The sides given are the box's; the room measured is the picture's, inside
                        // the padding and the border that the box adds to it.
                        let (width, height) = image_room(
                            known.width.map(|side| (side - inset.0).max(0.0)),
                            known.height.map(|side| (side - inset.1).max(0.0)),
                            *natural,
                        );
                        return TSize { width, height };
                    }
                    None => Metrics::default(),
                };
                TSize {
                    width: known.width.unwrap_or(natural.width),
                    height: known.height.unwrap_or(natural.height),
                }
            },
        );
        // A leaf with no words (a picture, an empty box) tells no baseline, and a row that aligns
        // by baseline puts it on its bottom edge, as a style sheet does.
        if let Some(foot) = foot {
            let baseline = match foot {
                Foot::At(baseline) => baseline,
                Foot::Words {
                    edges: (above, below),
                    line,
                    ascent,
                    lines,
                    wrap,
                } => {
                    above
                        + first_baseline(out.size.height - above - below, line, ascent, lines, wrap)
                }
            };
            out.baselines = Baselines::from_first(Some(baseline));
        }
        out
    });
    if measured.is_err() {
        return Laid {
            nodes: Vec::new(),
            bars: Vec::new(),
            size: viewport,
            scale,
            carets: Vec::new(),
            ranges: Vec::new(),
            anchored: Vec::new(),
            stale: false,
            selected: Vec::new(),
            selection: Vec::new(),
            selection_ends: Vec::new(),
        };
    }

    let page = Rect::new(0.0, 0.0, viewport.w, viewport.h);
    let mut nodes: Vec<Node> = Vec::with_capacity(pending.len());
    // The overlays that stand beside an element, by their place in `nodes`.
    let mut anchors: Vec<(usize, Anchor)> = Vec::new();
    // Where each element's children are measured from, and the clip they inherit.
    let mut origins: Vec<(f32, f32, Clip, bool)> = Vec::with_capacity(pending.len());
    // How far down and across each box's children reach, where the box does not scroll them:
    // the size of what a scrolling box holds.
    let mut reach: Vec<(f32, f32)> = Vec::with_capacity(pending.len());
    // What each box scrolls its children by (across, down), and the room it keeps to the right
    // of and below them, pixels.
    let mut inside: Vec<[f32; 4]> = Vec::with_capacity(pending.len());
    for entry in pending {
        let Ok(laid) = tree.layout(entry.id) else {
            // A node Taffy does not know: nothing of it (cannot happen — its own ids).
            nodes.push(empty(page));
            origins.push((0.0, 0.0, Clip::new(page), true));
            reach.push((0.0, 0.0));
            inside.push([0.0; 4]);
            continue;
        };
        let (ox, oy, outer_clip, outer_hidden) = entry
            .parent
            .and_then(|parent| origins.get(parent).copied())
            .map(|(ox, oy, clip, hidden)| {
                // An overlay stands against the page and is cut by nothing that holds it; it is
                // hidden with it all the same.
                if entry.overlay {
                    (0.0, 0.0, Clip::new(page), hidden)
                } else {
                    (ox, oy, clip, hidden)
                }
            })
            .unwrap_or((0.0, 0.0, Clip::new(page), false));
        let rect = Rect::new(
            ox + laid.location.x,
            oy + laid.location.y,
            laid.size.width,
            laid.size.height,
        );
        let hidden = outer_hidden || entry.hidden;
        let edge = [
            laid.border.left,
            laid.border.top,
            laid.border.right,
            laid.border.bottom,
        ];
        let own_clip = if entry.overflow == Overflow::Visible {
            outer_clip
        } else {
            cut_at(outer_clip, rect, edge, entry.radii)
        };
        origins.push((
            rect.x - entry.scroll.0,
            rect.y - entry.scroll.1,
            own_clip,
            hidden,
        ));
        if let Some(parent) = entry.parent.filter(|_| !entry.overlay) {
            let scrolled = inside.get(parent).copied().unwrap_or([0.0; 4]);
            let held = (rect.right() + scrolled[0], rect.bottom() + scrolled[1]);
            if let Some(reach) = reach.get_mut(parent) {
                *reach = (reach.0.max(held.0), reach.1.max(held.1));
            }
        }
        reach.push((0.0, 0.0));
        inside.push([
            entry.scroll.0,
            entry.scroll.1,
            entry.pad_right,
            entry.pad_bottom,
        ]);
        let held_opacity = entry
            .parent
            .and_then(|parent| nodes.get(parent))
            .map_or(1.0, |parent| parent.opacity);
        if let Some(anchor) = entry.anchor.filter(|_| entry.overlay) {
            anchors.push((nodes.len(), anchor));
        }
        nodes.push(Node {
            rect,
            clip: outer_clip,
            hidden,
            content: entry.content,
            fill: entry.fill,
            gradient: entry.gradient,
            border: entry.border,
            radii: entry.radii,
            shadow: entry.shadow,
            outline: entry.outline,
            opacity: entry.opacity * held_opacity,
            parent: entry.parent,
            slot: entry.slot,
            exiting: false,
            scroll_fade: snap(entry.meta.scroll_fade, scale),
            meta: entry.meta,
            extent: (entry.overflow == Overflow::Scroll)
                .then_some((Size::new(0.0, 0.0), Size::new(rect.w, rect.h))),
            row: 0.0,
            scroll: entry.scroll,
            zoom: entry.zoom,
            zoomed: entry.zoomed,
            overlay: entry.overlay,
            clips: entry.overflow != Overflow::Visible,
            turn: entry.turn,
            scaled: entry.scaled,
            cycled: (0.0, 0.0),
            edge,
            pad: [
                laid.padding.left,
                laid.padding.top,
                laid.padding.right,
                laid.padding.bottom,
            ],
            placed: entry.overlay || entry.absolute,
            wraps_at: inner_width(tree.unrounded_layout(entry.id)),
            field_font: entry.field_font,
            flow: entry.flow,
        });
    }
    // `nodes`, `reach` and `inside` get one entry for every element: they are the same length.
    for ((node, reach), inside) in nodes.iter_mut().zip(&reach).zip(&inside) {
        if let Some((content, _)) = &mut node.extent {
            *content = Size::new(
                (reach.0 - node.rect.x).max(0.0) + inside[2],
                (reach.1 - node.rect.y).max(0.0) + inside[3],
            );
        }
    }
    // An editor's room scrolls over what the host's editor laid out, and its caret is where the
    // editor last put it.
    let mut carets = Vec::new();
    let mut ranges = Vec::new();
    for index in 0..nodes.len() {
        let Some(node) = nodes.get_mut(index) else {
            continue;
        };
        let (Some(id), Content::Editor(_)) = (node.meta.id, &node.content) else {
            continue;
        };
        let Some(said) = measure.editor(id) else {
            continue;
        };
        let zones = measure.zones(id);
        for (name, rect) in measure.anchors(id) {
            if rect.x.is_finite() && rect.y.is_finite() && rect.w.is_finite() && rect.h.is_finite()
            {
                ranges.push((index, name, rect));
            }
        }
        node.row = if said.row.is_finite() && said.row > 0.0 {
            said.row
        } else {
            0.0
        };
        // The editor stands in the padding box of its element, as a box that scrolls does: what it says
        // of its places is from the corner of that.
        let (room, scroll) = (node.padding_box(), node.scroll);
        place_zones(&mut nodes, index, &zones, room, scroll);
        let Some(node) = nodes.get_mut(index) else {
            continue;
        };
        let [left, above, right, below] = node.edge;
        if let Some((content, view)) = &mut node.extent {
            let fits = |side: f32| side.is_finite() && side >= 0.0;
            // The editor's content is from its padding box and the view is the border box: the
            // border is what the view has more.
            *content = Size::new(
                if fits(said.content.w) {
                    said.content.w + left + right
                } else {
                    view.w
                },
                if fits(said.content.h) {
                    said.content.h + above + below
                } else {
                    view.h
                },
            );
        }
        if let Some(caret) = said.caret.filter(|r| r.x.is_finite() && r.y.is_finite()) {
            carets.push((index, id.caret(), caret));
        }
    }
    let anchored = anchors.iter().map(|(_, anchor)| anchor.to).collect();
    for (index, anchor) in anchors {
        place_beside(&mut nodes, (&carets, &ranges), index, anchor, page, scale);
    }
    for node in &mut nodes {
        let (room, width, wraps_at) = (node.content_box().w, node.rect.w, node.wraps_at);
        match &mut node.content {
            Content::Text(line) => lay_text(line, room, wraps_at, measure),
            Content::Rich(rich) => lay_rich(rich, width, wraps_at, measure),
            _ => {}
        }
    }
    let mut laid = Laid {
        nodes,
        bars: Vec::new(),
        size: viewport,
        scale,
        carets,
        ranges,
        anchored,
        stale: false,
        selected: Vec::new(),
        selection: Vec::new(),
        selection_ends: Vec::new(),
    };
    laid.fade_scrollers();
    laid
}

/// The elements that are the content of the editor at `index`'s zones, put in the gaps the editor
/// keeps open (`zones`: their boxes in its content): each moves down to where its gap starts, and what
/// is inside it with it, and is hidden where the editor has no such gap.
fn place_zones(
    nodes: &mut [Node],
    index: usize,
    zones: &[(Id, Rect)],
    room: Rect,
    scroll: (f32, f32),
) {
    let mut at = index + 1;
    while at < nodes.len() && is_inside_of(nodes, at, index) {
        let Some(node) = nodes.get(at) else {
            break;
        };
        let end = (at + 1..nodes.len())
            .find(|next| !is_inside_of(nodes, *next, at))
            .unwrap_or(nodes.len());
        if node.parent == Some(index)
            && let Some(zone) = node.meta.zone
        {
            let found = zones
                .iter()
                .find(|(id, _)| *id == zone)
                .map(|(_, rect)| *rect);
            let dy = found.map_or(0.0, |rect| room.y - scroll.1 + rect.y - node.rect.y);
            // A zone is as wide as the room and does not go sideways with the text: it is put where
            // the room starts.
            let dx = scroll.0;
            let outer = node.clip;
            for inside in nodes.get_mut(at..end).unwrap_or_default() {
                inside.rect = inside.rect.translate(dx, dy);
                // A clip of a box inside it moves with it, and the room cuts it where it ends; the
                // editor's does not move.
                if inside.clip != outer {
                    inside.clip = inside.clip.translate(dx, dy).intersect(outer.rect);
                }
                inside.hidden |= found.is_none();
            }
        }
        at = end;
    }
}

/// Where the caret of an editor is on the page, pixels: its box in the content, from the corner of the
/// padding box of its element, moved as the room is scrolled.
fn caret_on_page(nodes: &[Node], (index, _, caret): &(usize, Id, Rect)) -> Option<Rect> {
    let room = nodes.get(*index)?;
    let corner = room.padding_box();
    Some(caret.translate(corner.x - room.scroll.0, corner.y - room.scroll.1))
}

/// A line of a text of many looks, as a style sheet's line box has the parts that stand in it: the
/// parts stand on one baseline (`vertical-align: baseline`), so the line reaches as far above it as
/// the part that reaches highest and as far below it as the part that reaches lowest. What lays the
/// line out, what tells a row its baseline and what draws the parts all read it from here.
struct RichLineBox {
    /// How tall the line is.
    height: f32,
    /// How far down from its top the baseline is.
    ascent: f32,
    /// How far down from the top of the line the line box of each part is put, so that its own
    /// baseline is this one.
    drops: Vec<f32>,
}

fn rich_line(
    spans: &[Span],
    looks: &[Look],
    metrics: &mut dyn FnMut(&Font, &str) -> Metrics,
) -> RichLineBox {
    let parts: Vec<Metrics> = spans
        .iter()
        .zip(looks)
        .map(|(span, look)| metrics(&look.font, rich_sample(span)))
        .collect();
    let ascent = parts.iter().map(|part| part.ascent).fold(0.0, f32::max);
    let drops: Vec<f32> = parts.iter().map(|part| ascent - part.ascent).collect();
    let height = parts
        .iter()
        .zip(&drops)
        .map(|(part, drop)| drop + part.height)
        .fold(0.0, f32::max);
    RichLineBox {
        height,
        ascent,
        drops,
    }
}

/// The words a part of a text of many looks is measured by: its own, or an "x" where it has none.
fn rich_sample(span: &Span) -> &str {
    if span.text.trim().is_empty() {
        "x"
    } else {
        span.text.as_str()
    }
}

/// The lines of a text of many looks in a box `width` pixels wide: as many as its words take in
/// `wraps_at` ([`Node::wraps_at`]) where it wraps, and where it does not, one for each of its line
/// breaks, cut to fit with "…" where it may be.
fn lay_rich(rich: &mut Rich, width: f32, wraps_at: f32, measure: &mut dyn Measure) {
    let mut cache: HashMap<(Font, String), Metrics> = HashMap::new();
    let mut metrics = |font: &Font, run: &str| {
        *cache
            .entry((*font, run.to_owned()))
            .or_insert_with(|| measure.measure(font, run))
    };
    let line = rich_line(&rich.spans, &rich.looks, &mut metrics);
    rich.line_height = line.height;
    rich.drops = line.drops;
    let budget = if rich.base.wrap {
        wraps_at
    } else {
        f32::INFINITY
    };
    let mut lines = lay_lines(
        &rich.spans,
        &rich.looks,
        budget,
        rich.base.wrap,
        &mut |font, run| metrics(font, run).width,
    );
    if rich.base.truncate == Truncate::Ellipsis && !rich.base.wrap {
        for line in &mut lines {
            if line.width > width + 1.0 {
                *line = cut_line(line, &rich.looks, width, measure);
            }
        }
    }
    rich.lines = lines;
}

/// The lines of a text of one look in its box: its words broken at `wraps_at` ([`Node::wraps_at`])
/// where it wraps, and one line otherwise, cut with "…" where the box, `room` wide inside, has no
/// room for it and it may be cut. What draws the text and what selects it read the same lines.
fn lay_text(line: &mut TextLine, room: f32, wraps_at: f32, measure: &mut dyn Measure) {
    line.lines.clear();
    if line.text.is_empty() {
        return;
    }
    let whole = measure.measure(&line.font, &line.text);
    if whole.width <= 0.0 {
        // The host draws no words (no proportional text): nothing to place.
        return;
    }
    (line.line_height, line.whole) = (whole.height, whole.width);
    line.lines = if line.wrap {
        let mut width = |run: &str| measure.measure(&line.font, run).width;
        let lines = wrap_lines(&line.text, wraps_at, &mut width);
        placed_lines(&line.text, lines, &mut width)
    } else if line.truncate == Truncate::Ellipsis && whole.width > room + 1.0 {
        cut(&line.text, &line.font, room, measure)
            .into_iter()
            .collect()
    } else {
        vec![PlainLine::whole(&line.text, whole.width)]
    };
}

/// The longest start of `text` that fits `budget` pixels with a "…" after it; `None` when not
/// even the "…" fits.
fn cut(text: &str, font: &Font, budget: f32, measure: &mut dyn Measure) -> Option<PlainLine> {
    const ELLIPSIS: char = '\u{2026}';
    let ends: Vec<usize> = text
        .char_indices()
        .map(|(at, c)| at + c.len_utf8())
        .collect();
    let with = |count: usize| {
        let start = count
            .checked_sub(1)
            .and_then(|last| ends.get(last))
            .copied()
            .unwrap_or(0);
        let mut cut = text.get(..start).unwrap_or_default().trim_end().to_owned();
        let kept = cut.len();
        cut.push(ELLIPSIS);
        (cut, kept)
    };
    // `fits` characters are known to fit (0: only the ellipsis, checked last), `over` is a
    // count known not to.
    let (mut fits, mut over) = (0_usize, ends.len());
    let mut best: Option<(String, usize, f32)> = None;
    while fits + 1 < over {
        let middle = fits + (over - fits) / 2;
        let (candidate, kept) = with(middle);
        let width = measure.measure(font, &candidate).width;
        if width <= budget {
            fits = middle;
            best = Some((candidate, kept, width));
        } else {
            over = middle;
        }
    }
    if best.is_none() {
        let (candidate, kept) = with(0);
        let width = measure.measure(font, &candidate).width;
        if width <= budget {
            best = Some((candidate, kept, width));
        }
    }
    best.map(|(text, kept, width)| PlainLine {
        text,
        width,
        stretches: vec![Stretch {
            at: 0,
            from: 0,
            len: kept,
        }],
    })
}

/// Where each line of a text of one look stands on the page: its top-left corner, pixels.
pub(crate) fn text_origins<'a>(node: &Node, line: &'a TextLine) -> Vec<(Point, &'a PlainLine)> {
    // The words stand in the room inside the border and the padding.
    let room = node.content_box();
    // One line stands in the middle of its box, whatever its height; lines that do not all fit
    // start at the top, so that the first is the one seen. The layout is told where the baseline of
    // the first line is from the same place (`lines_top`).
    let top = room.y + lines_top(room.h, line.line_height, line.lines.len(), line.wrap);
    // A line that thins out where its box ends starts at the start of it, whatever its align: it is
    // its end that is cut.
    let align = if fades(line, room.w) {
        Align::Start
    } else {
        line.align
    };
    line.lines
        .iter()
        .enumerate()
        .map(|(index, shown)| {
            let x = match align {
                Align::Start => room.x,
                Align::Center => room.x + (room.w - shown.width) / 2.0,
                Align::End => room.right() - shown.width,
            };
            #[allow(clippy::cast_precision_loss)]
            let y = top + line.line_height * index as f32;
            (Point::new(x, y), shown)
        })
        .collect()
}

/// Whether a line of one look thins out where its box, `room` wide inside, ends.
pub(crate) fn fades(line: &TextLine, room: f32) -> bool {
    line.truncate == Truncate::Fade && !line.wrap && line.whole > room + 1.0
}

/// What an editor says of a box in its content: the editor's place in the nodes, the box's name
/// (the caret's, a range's) and the box.
type Boxed = (usize, Id, Rect);

/// Moves the overlay at `index`, and what is inside it, beside the element its anchor names: on
/// the side asked where the page has the room, on the other where it has not (and there it has),
/// and along that side as far as it takes to stay on the page.
fn place_beside(
    nodes: &mut [Node],
    (carets, ranges): (&[Boxed], &[Boxed]),
    index: usize,
    anchor: Anchor,
    page: Rect,
    scale: f32,
) {
    let Some(me) = nodes.get(index).map(|node| node.rect) else {
        return;
    };
    // The element it stands beside: the first by that name that is not inside the overlay itself;
    // or the caret of an editor, where its room is shown.
    let element = nodes
        .iter()
        .enumerate()
        .find(|(at, node)| {
            node.meta.id == Some(anchor.to) && !node.hidden && !is_inside_of(nodes, *at, index)
        })
        .map(|(_, node)| node.rect);
    let caret = || {
        let found = carets.iter().find(|(_, id, _)| *id == anchor.to)?;
        let room = nodes.get(found.0)?;
        if room.hidden {
            return None;
        }
        caret_on_page(nodes, found)
    };
    // A range of an editor's text the page named: where it is on the page, and whether any of it is
    // in the room (one that scrolled out of it takes what stands by it along: it is not shown).
    let range = || {
        let found = ranges.iter().find(|(_, id, _)| *id == anchor.to)?;
        let room = nodes.get(found.0)?;
        if room.hidden {
            return None;
        }
        let rect = caret_on_page(nodes, found)?;
        let seen = room.padding_box().intersect(room.clip.rect);
        Some((rect, rect.y < seen.bottom() && rect.bottom() > seen.y))
    };
    let (to, seen) = match element.or_else(caret) {
        Some(to) => (to, true),
        None => match range() {
            Some(found) => found,
            None => return,
        },
    };
    if !seen {
        let mut end = index + 1;
        while end < nodes.len() && is_inside_of(nodes, end, index) {
            end += 1;
        }
        for node in nodes.get_mut(index..end).unwrap_or_default() {
            node.hidden = true;
        }
        return;
    }
    let gap = anchor.gap * scale;
    // Where it starts along the side of the element, kept on the page.
    let along = |start: f32, length: f32, mine: f32, room: f32| {
        let at = match anchor.align {
            Align::Start => start,
            Align::Center => start + (length - mine) / 2.0,
            Align::End => start + length - mine,
        };
        at.min(room - mine).max(0.0)
    };
    // `before` is where it starts on the side before the element (above it, or to its left) and
    // `after` on the side after it; `wanted_after` is the side asked for.
    let side = |before: f32, after: f32, mine: f32, room: f32, wanted_after: bool| {
        let fits_before = before >= 0.0;
        let fits_after = after + mine <= room;
        if wanted_after {
            if fits_after || !fits_before {
                after
            } else {
                before
            }
        } else if fits_before || !fits_after {
            before
        } else {
            after
        }
    };
    let (x, y) = match anchor.side {
        Side::Below | Side::Above => (
            along(to.x, to.w, me.w, page.w),
            side(
                to.y - gap - me.h,
                to.bottom() + gap,
                me.h,
                page.h,
                anchor.side == Side::Below,
            ),
        ),
        Side::Right | Side::Left => (
            side(
                to.x - gap - me.w,
                to.right() + gap,
                me.w,
                page.w,
                anchor.side == Side::Right,
            ),
            along(to.y, to.h, me.h, page.h),
        ),
    };
    let (dx, dy) = (x - me.x, y - me.y);
    if dx == 0.0 && dy == 0.0 {
        return;
    }
    let mut end = index + 1;
    while end < nodes.len() && is_inside_of(nodes, end, index) {
        end += 1;
    }
    let Some(boxes) = nodes.get_mut(index..end) else {
        return;
    };
    let Some(outer_clip) = boxes.first().map(|node| node.clip) else {
        return;
    };
    for node in boxes {
        node.rect = node.rect.translate(dx, dy);
        // A clip of a box inside it moves with it; the page's does not.
        if node.clip != outer_clip {
            node.clip = node.clip.translate(dx, dy);
        }
    }
}

/// Whether the node at `index` is inside (or is) the one at `outer`.
fn is_inside_of(nodes: &[Node], index: usize, outer: usize) -> bool {
    let mut at = Some(index);
    while let Some(here) = at {
        if here == outer {
            return true;
        }
        at = nodes.get(here).and_then(|node| node.parent);
    }
    false
}

/// The room an image takes: the sides its style gives it, and for one that is not given the
/// other's with the proportions of the image; both of them when it gives neither (its own size);
/// nothing of a side while the image is not known and the style has not said it.
fn image_room(width: Option<f32>, height: Option<f32>, natural: Option<Size>) -> (f32, f32) {
    let Some(natural) = natural else {
        return (width.unwrap_or(0.0), height.unwrap_or(0.0));
    };
    match (width, height) {
        (Some(w), Some(h)) => (w, h),
        (Some(w), None) => (w, w * natural.h / natural.w),
        (None, Some(h)) => (h * natural.w / natural.h, h),
        (None, None) => (natural.w, natural.h),
    }
}

/// The size an image is laid out with, from what the host said of it: nothing unless it is a size
/// (more than nothing, no bigger than a number a layout can be trusted with).
fn natural_size(said: Option<Size>, scale: f32) -> Option<Size> {
    /// More than the images a view may hold are wide (`ImageLimits`), by far; a size past it is
    /// not one.
    const MOST: f32 = 65_536.0;
    let said = said?;
    let fits = |side: f32| side.is_finite() && side > 0.0 && side <= MOST;
    (fits(said.w) && fits(said.h)).then(|| Size::new(said.w * scale, said.h * scale))
}

fn empty(page: Rect) -> Node {
    Node {
        rect: Rect::default(),
        clip: Clip::new(page),
        hidden: true,
        content: Content::None,
        fill: None,
        gradient: None,
        border: None,
        radii: [0.0; 4],
        shadow: None,
        outline: None,
        opacity: 1.0,
        parent: None,
        slot: 0,
        exiting: false,
        meta: Meta::default(),
        extent: None,
        scroll_fade: 0.0,
        row: 0.0,
        scroll: (0.0, 0.0),
        zoom: None,
        zoomed: 1.0,
        overlay: false,
        clips: false,
        turn: 0.0,
        cycled: (0.0, 0.0),
        scaled: 1.0,
        edge: [0.0; 4],
        pad: [0.0; 4],
        placed: false,
        wraps_at: 0.0,
        field_font: None,
        flow: Flow::Column,
    }
}

/// The width inside a box Taffy laid out (less its padding and border), as Taffy gave it to the
/// box's content to be measured in.
fn inner_width(laid: &taffy::Layout) -> f32 {
    laid.size.width
        - ((laid.padding.left + laid.border.left) + (laid.padding.right + laid.border.right))
}

/// The width of a box's border, pixels, as it is drawn and as Taffy has it ([`convert`]): whole
/// pixels, at least one, and none where there is no border.
fn border_px(style: &Style, scale: f32) -> f32 {
    style
        .border
        .map_or(0.0, |border| (border.width * scale).round().max(1.0))
}

/// The padding and the border of a text's box across, pixels: what a width of the box is less of
/// for the words.
fn inset_across(style: &Style, scale: f32) -> f32 {
    let [_, right, _, left] = style.padding;
    snap(left, scale) + snap(right, scale) + 2.0 * border_px(style, scale)
}

/// What the box of a text keeps above and below its words for its padding and its border, pixels.
fn edges_down(style: &Style, scale: f32) -> (f32, f32) {
    let [top, _, bottom, _] = style.padding;
    let border = border_px(style, scale);
    (snap(top, scale) + border, snap(bottom, scale) + border)
}

/// Where the first line of a leaf's words has its baseline, which the layout is told once the leaf
/// is as tall as it is.
#[derive(Clone, Copy)]
enum Foot {
    /// Words in a room: the first of `lines` lines of `line` pixels, `ascent` of it above the
    /// baseline, in the room between `edges` (what the box keeps above and below).
    Words {
        edges: (f32, f32),
        line: f32,
        ascent: f32,
        lines: usize,
        wrap: bool,
    },
    /// A baseline the leaf knew, from the top of its box.
    At(f32),
}

/// How many elements `root` is, itself among them.
fn count(root: &Element) -> usize {
    let mut count = 0;
    let mut open = vec![root];
    while let Some(element) = open.pop() {
        count += 1;
        open.extend(&element.children);
    }
    count
}

/// Makes the Taffy node of `element` and of what is inside it; returns the element's place in
/// `pending` (the pre-order the boxes are painted in) and its node.
#[allow(clippy::too_many_arguments)]
fn build(
    tree: &mut TaffyTree<Leaf>,
    pending: &mut Vec<Pending>,
    lifted: &mut VecDeque<Lifted>,
    element: Element,
    parent: Option<usize>,
    slot: u32,
    outer: TextStyle,
    scale: f32,
    measure: &mut dyn Measure,
) -> (usize, NodeId) {
    let Element {
        kind,
        mut style,
        children,
        meta,
    } = element;
    // A box that scrolls and says a zoom lays what it holds out at the scale it is at: the box
    // itself, with its room, is the page's size, and its padding is part of what is held.
    let zoom = style.zoom.filter(|_| style.overflow == Overflow::Scroll);
    let zoomed = zoom
        .and(style.zoomed)
        .filter(|zoomed| zoomed.is_finite() && *zoomed > 0.0)
        .unwrap_or(1.0);
    if zoomed != 1.0 {
        style.padding = style.padding.map(|room| room * zoomed);
        // The gaps between what it holds and its fixed tracks are part of what is held too.
        style.gap = (style.gap.0 * zoomed, style.gap.1 * zoomed);
        for track in style.columns.iter_mut().chain(style.rows.iter_mut()) {
            *track = match *track {
                Track::Px(points) => Track::Px(points * zoomed),
                Track::Range { min, fr } => Track::Range {
                    min: min * zoomed,
                    fr,
                },
                other => other,
            };
        }
    }
    let text = style.text.over(outer);
    let font = Font {
        family: text.family.unwrap_or(Family::Terminal),
        size: text.size.unwrap_or(ZOOM_TEXT) * scale,
        weight: text.weight.unwrap_or(400),
        italic: text.italic.unwrap_or(false),
    };
    let color = text.color.unwrap_or(Role::Foreground.solid());

    // A field of lines whose page says how many lines it is as tall as ([`Element::field_rows`]).
    let rows = meta
        .field
        .filter(|kind| *kind == FieldKind::Lines)
        .and(meta.field_rows);
    // The element in a gap the page said in rows ([`crate::edit::Zone::rows`]): the editor says how tall
    // the gap is now.
    let in_rows = match (meta.zone, parent.and_then(|at| pending.get(at))) {
        (Some(zone), Some(holder)) => holder.meta.id.and_then(|editor| {
            measure
                .zone_heights(editor)
                .into_iter()
                .find_map(|(id, height)| (id == zone).then_some(height))
        }),
        _ => None,
    };
    // The host draws the words of a field in the text of its element, as a style sheet's
    // `font: inherit` has a field take what is around it: the same font a text in the box would be.
    let field_font = meta.field.map(|_| font);
    let index = pending.len();
    let px = |points: f32| snap(points, scale);
    pending.push(Pending {
        id: NodeId::new(0),
        parent,
        slot,
        meta,
        flow: Flow::of(&style),
        overflow: style.overflow,
        scroll: (px(style.scroll.0), px(style.scroll.1)),
        zoom,
        zoomed,
        pad_bottom: px(style.padding[2]) + border_px(&style, scale),
        pad_right: px(style.padding[1]) + border_px(&style, scale),
        hidden: style.display == Display::None,
        opacity: style
            .opacity
            .filter(|opacity| opacity.is_finite())
            .map_or(1.0, |opacity| opacity.clamp(0.0, 1.0)),
        turn: if style.turn.is_finite() {
            style.turn
        } else {
            0.0
        },
        scaled: style
            .scale
            .filter(|scale| scale.is_finite())
            .map_or(1.0, |scale| scale.max(0.0)),
        content: Content::None,
        fill: style.fill,
        gradient: style.gradient,
        border: style.border.map(|b| Border {
            width: border_px(&style, scale),
            color: b.color,
        }),
        radii: style.radii.map(px),
        shadow: style.shadow.map(|s| Shadow {
            dx: px(s.dx),
            dy: px(s.dy),
            blur: px(s.blur),
            color: s.color,
        }),
        // A ring that is no width, or whose offset is no number, is none.
        outline: style
            .outline
            .filter(|o| o.width > 0.0 && o.width.is_finite() && o.offset.is_finite())
            .map(|o| Ring {
                width: (o.width * scale).round().max(1.0),
                color: o.color,
                offset: px(o.offset),
            }),
        field_font,
        overlay: false,
        absolute: style.absolute,
        anchor: style.anchor,
    });

    let mut taffy_style = convert(&style, scale, matches!(kind, Kind::Text(_) | Kind::Rich(_)));
    if let Some(rows) = rows {
        // The box is the lines, the padding and the border: the height the page gave is not used,
        // the least and the most are.
        let border = border_px(&style, scale);
        let line = field_line_height(measure, &font);
        let room = px(style.padding[0]) + px(style.padding[2]) + 2.0 * border;
        // Whole pixels, upward: a box rounded down is shorter than the lines it holds, and the
        // host cuts the last.
        let height =
            f32::from(rows.clamp(MOST_FIELD_ROWS.0, MOST_FIELD_ROWS.1)) * line + room - FITS;
        taffy_style.size.height = Dimension::length(height.ceil());
        // Its rows are what it is as tall as: no parent takes a row of them away.
        taffy_style.flex_shrink = 0.0;
    }
    if let Some(height) = in_rows.filter(|height| height.is_finite() && *height >= 0.0) {
        // The gap is as tall as its rows, and so is the element in it, whatever height the page gave.
        taffy_style.size.height = Dimension::length(height);
        taffy_style.flex_shrink = 0.0;
    }
    let id = match kind {
        Kind::Text(content) => {
            let leaf = Leaf::Text {
                text: content.clone(),
                font,
                wrap: style.wrap,
                inset: inset_across(&style, scale),
                edges: edges_down(&style, scale),
            };
            if let Some(entry) = pending.get_mut(index) {
                entry.content = Content::Text(TextLine {
                    text: content,
                    font,
                    color,
                    align: text.align.unwrap_or(Align::Start),
                    truncate: style.truncate,
                    fade: style.fade.map(|points| points * scale),
                    wrap: style.wrap,
                    underline: text.underline.unwrap_or(false),
                    strike: text.strike.unwrap_or(false),
                    lines: Vec::new(),
                    line_height: 0.0,
                    whole: 0.0,
                });
            }
            tree.new_leaf_with_context(taffy_style, leaf)
        }
        Kind::Rich(spans) => {
            let base = TextLine {
                text: String::new(),
                font,
                color,
                align: text.align.unwrap_or(Align::Start),
                truncate: style.truncate,
                fade: style.fade.map(|points| points * scale),
                wrap: style.wrap,
                underline: text.underline.unwrap_or(false),
                strike: text.strike.unwrap_or(false),
                lines: Vec::new(),
                line_height: 0.0,
                whole: 0.0,
            };
            let looks: Vec<Look> = spans.iter().map(|span| span.over(&base)).collect();
            let leaf = Leaf::Rich {
                spans: spans.clone(),
                looks: looks.clone(),
                wrap: style.wrap,
                inset: inset_across(&style, scale),
                edges: edges_down(&style, scale),
            };
            if let Some(entry) = pending.get_mut(index) {
                entry.content = Content::Rich(Rich {
                    base,
                    spans,
                    looks,
                    line_height: 0.0,
                    drops: Vec::new(),
                    lines: Vec::new(),
                });
            }
            tree.new_leaf_with_context(taffy_style, leaf)
        }
        Kind::Spark(spark) => {
            if let Some(entry) = pending.get_mut(index) {
                entry.content = Content::Spark(spark);
            }
            tree.new_leaf(taffy_style)
        }
        Kind::Canvas(paths) => {
            if let Some(entry) = pending.get_mut(index) {
                entry.content = Content::Canvas(paths);
            }
            tree.new_leaf(taffy_style)
        }
        Kind::Image(image) => {
            let natural = natural_size(measure.image(&image.src, image.page), scale);
            let [top, right, bottom, left] = style.padding;
            let border = border_px(&style, scale);
            // The picture is drawn inside the padding and the border, which are part of the box,
            // and the room they leave is what the picture is measured for: a box that takes its
            // size from the image is the image's, and the border and the padding besides. And the
            // proportions are the box's whatever limits one side: an image held to a
            // largest width keeps its height in proportion. (A ratio is the box's, border and
            // padding included, so it is the picture's only where there are none; with some, the
            // sides the style gives are measured as ever and a limit on one is not followed.)
            let bare = border == 0.0 && [top, right, bottom, left].iter().all(|edge| *edge == 0.0);
            if let (Some(natural), true) = (natural, bare) {
                taffy_style.aspect_ratio = Some(natural.w / natural.h);
            }
            if let Some(entry) = pending.get_mut(index) {
                entry.content = Content::Image(Placed {
                    src: image.src,
                    page: image.page,
                    fit: image.fit,
                    tint: image.tint,
                    natural,
                    inset: [top, right, bottom, left].map(|edge| edge * scale + border),
                });
            }
            let inset = (
                (left + right) * scale + 2.0 * border,
                (top + bottom) * scale + 2.0 * border,
            );
            tree.new_leaf_with_context(taffy_style, Leaf::Image { natural, inset })
        }
        Kind::Box => {
            if let Some(entry) = pending.get_mut(index)
                && entry.meta.editor.is_some()
            {
                entry.content = Content::Editor(EditorLook { font, color });
            } else if let Some(entry) = pending.get_mut(index)
                && entry.meta.browser.is_some()
            {
                entry.content = Content::Browser;
            }
            let mut ids: Vec<NodeId> = Vec::with_capacity(children.len());
            for (slot, child) in (0_u32..).zip(children) {
                if child.style.overlay {
                    // Laid out after the rest, as a child of the page.
                    lifted.push_back(Lifted {
                        element: child,
                        text,
                        parent: index,
                        slot,
                    });
                    continue;
                }
                ids.push(
                    build(
                        tree,
                        pending,
                        lifted,
                        child,
                        Some(index),
                        slot,
                        text,
                        scale * zoomed,
                        measure,
                    )
                    .1,
                );
            }
            if let Some(kind) = pending
                .get(index)
                .and_then(|e| e.meta.field)
                .filter(|_| ids.is_empty())
            {
                // The host draws the words of a field: where its first line stands is a line of the
                // host's field in the text box (the room inside the border and the padding), as far as
                // the kit can tell it (what the host says of its line, and the face the field is drawn
                // in as the kit measures it). A host that says where its words stand in that line
                // (`Measure::field_baseline`) is the one that knows; where it does not, the kit works
                // it out. A field of one line has its line in the middle of the box, as the host
                // draws it, so the baseline waits for the field's height; a field of lines starts at
                // the top of it.
                let line = field_line_height(measure, &font);
                let ascent = field_baseline_in(measure, &font, line);
                let edges = edges_down(&style, scale);
                let foot = if kind == FieldKind::Lines {
                    Foot::At(edges.0 + ascent)
                } else {
                    Foot::Words {
                        edges,
                        line,
                        ascent,
                        lines: 1,
                        wrap: false,
                    }
                };
                tree.new_leaf_with_context(taffy_style, Leaf::Field { foot })
            } else {
                tree.new_with_children(taffy_style, &ids)
            }
        }
    };
    // Taffy cannot refuse a node it is given a valid style for; if it ever does, the
    // placeholder id stands and the element lays out as nothing.
    let id = id.unwrap_or(NodeId::new(0));
    if let Some(entry) = pending.get_mut(index) {
        entry.id = id;
    }
    (index, id)
}

/// `points` as whole pixels. A page's lengths are points and a pixel is not a whole number of
/// them where the page is drawn larger than its points (a terminal's zoom); a length that is a
/// fraction of a pixel is rounded on its own, so that a box's padding is as many pixels on each
/// side and the boxes inside it stand in its middle, instead of the edges each being rounded
/// where the fractions add up to (two pixels above, three below).
pub(crate) fn snap(points: f32, scale: f32) -> f32 {
    (points * scale).round()
}

fn dimension(length: Length, scale: f32) -> Dimension {
    match length {
        Length::Auto => Dimension::auto(),
        Length::Px(points) => Dimension::length(snap(points, scale)),
        Length::Percent(percent) => Dimension::percent(percent / 100.0),
    }
}

/// A least or a most size, which taffy takes as a length, a share or nothing (`auto`).
fn bound(length: Length, scale: f32) -> LengthPercentageAuto {
    match length {
        Length::Auto => LengthPercentageAuto::auto(),
        Length::Px(points) => LengthPercentageAuto::length(snap(points, scale)),
        Length::Percent(percent) => LengthPercentageAuto::percent(percent / 100.0),
    }
}

fn convert(style: &Style, scale: f32, is_text: bool) -> TStyle {
    let px = |points: f32| snap(points, scale);
    let edge = |points: f32| LengthPercentage::length(snap(points, scale));
    // The border takes room in every box, as it does in a style sheet's `border-box`: the width and
    // the height a page gives are the box's, border included, and what is in the box stands inside
    // it.
    let border = LengthPercentage::length(border_px(style, scale));
    let margin = |points: f32| LengthPercentageAuto::length(snap(points, scale));
    let inset = |value: Option<f32>| value.map_or_else(LengthPercentageAuto::auto, margin);
    let [top, right, bottom, left] = style.padding;
    let [m_top, m_right, m_bottom, m_left] = style.margin;
    let [i_top, i_right, i_bottom, i_left] = style.inset;
    let mut min_size = TSize {
        width: bound(style.min_width, scale),
        height: bound(style.min_height, scale),
    };
    // A line that may be cut gives its room away down to nothing, as a style sheet's
    // `min-width: 0` on an ellipsis would.
    if is_text && style.truncate.cuts() && style.min_width == Length::Auto {
        min_size.width = LengthPercentageAuto::length(0.0);
    }
    let overflow = match style.overflow {
        Overflow::Visible => TOverflow::Visible,
        Overflow::Hidden => TOverflow::Hidden,
        Overflow::Scroll => TOverflow::Scroll,
    };
    TStyle {
        display: match style.display {
            Display::Flex => TDisplay::Flex,
            Display::Grid => TDisplay::Grid,
            Display::None => TDisplay::None,
        },
        flex_direction: match style.direction {
            Direction::Row => FlexDirection::Row,
            Direction::Column => FlexDirection::Column,
        },
        flex_wrap: if style.wrap {
            FlexWrap::Wrap
        } else {
            FlexWrap::NoWrap
        },
        position: if style.absolute || style.overlay {
            Position::Absolute
        } else {
            Position::Relative
        },
        inset: TRect {
            top: inset(i_top),
            right: inset(i_right),
            bottom: inset(i_bottom),
            left: inset(i_left),
        },
        size: TSize {
            width: dimension(style.width, scale),
            height: dimension(style.height, scale),
        },
        min_size,
        max_size: TSize {
            width: bound(style.max_width, scale),
            height: bound(style.max_height, scale),
        },
        margin: TRect {
            top: margin(m_top),
            right: margin(m_right),
            bottom: margin(m_bottom),
            left: margin(m_left),
        },
        padding: TRect {
            top: edge(top),
            right: edge(right),
            bottom: edge(bottom),
            left: edge(left),
        },
        border: TRect {
            top: border,
            right: border,
            bottom: border,
            left: border,
        },
        gap: TSize {
            width: edge(style.gap.0),
            height: edge(style.gap.1),
        },
        flex_grow: style.grow,
        flex_shrink: style.shrink.unwrap_or(1.0),
        // Not said is the box's `normal`: stretched across, packed from the start along.
        align_items: style.items.map_or(AlignItems::NORMAL, |items| match items {
            Items::Start => AlignItems::FLEX_START,
            Items::Center => AlignItems::CENTER,
            Items::End => AlignItems::FLEX_END,
            Items::Stretch => AlignItems::STRETCH,
            Items::Baseline => AlignItems::BASELINE,
        }),
        justify_content: style
            .justify
            .map_or(JustifyContent::NORMAL, |justify| match justify {
                Justify::Start => JustifyContent::FLEX_START,
                Justify::Center => JustifyContent::CENTER,
                Justify::End => JustifyContent::FLEX_END,
                Justify::Between => JustifyContent::SPACE_BETWEEN,
            }),
        grid_template_columns: style.columns.iter().map(|t| track(*t, px)).collect(),
        grid_template_rows: style.rows.iter().map(|t| track(*t, px)).collect(),
        grid_column: Line {
            start: GridPlacement::Auto,
            end: if style.column_span > 1 {
                GridPlacement::Span(style.column_span)
            } else {
                GridPlacement::Auto
            },
        },
        overflow: TPoint {
            x: overflow,
            y: overflow,
        },
        scrollbar_width: 0.0,
        ..TStyle::default()
    }
}

fn track(track: Track, px: impl Fn(f32) -> f32) -> GridTemplateComponent<String> {
    let (min, max) = match track {
        Track::Px(points) => (
            MinTrackSizingFunction::length(px(points)),
            MaxTrackSizingFunction::length(px(points)),
        ),
        Track::Fr(share) => (
            MinTrackSizingFunction::auto(),
            MaxTrackSizingFunction::fr(share),
        ),
        Track::Range { min, fr } => (
            MinTrackSizingFunction::length(px(min)),
            MaxTrackSizingFunction::fr(fr),
        ),
        Track::Auto => (
            MinTrackSizingFunction::auto(),
            MaxTrackSizingFunction::auto(),
        ),
    };
    GridTemplateComponent::Single(taffy::MinMax { min, max })
}

/// A box that stands past the inside of the box it is in ([`Laid::spills`]): what a page that
/// works a size out from another gets wrong where its lengths are rounded, and a test of a page
/// looks for at every size of its window.
#[derive(Clone, Debug, PartialEq)]
pub struct Spill {
    /// The box, pixels.
    pub rect: Rect,
    /// The inside of the box it is in (that box less its border and padding), pixels.
    pub inside: Rect,
    /// How far the box stands past that inside, pixels: to the left, above, to the right, below;
    /// nothing on a side it does not pass.
    pub past: [f32; 4],
    /// The names of the box and of the box it is in, where they have one.
    pub id: Option<Id>,
    pub within: Option<Id>,
    /// What the box says, and what the box it is in says: the first words in each, to find them
    /// on the page by.
    pub words: String,
    pub around: String,
}

/// As far as a box may stand past the inside of the one it is in and not be said to
/// ([`Laid::spills`]), pixels: what the rounding of a pixel comes to.
const SPILL: f32 = 0.5;

/// The most letters of what a box says that a [`Spill`] carries.
const SPILL_WORDS: usize = 48;

impl Laid {
    /// The boxes that stand past the inside of the box they are in: a box that is drawn, takes
    /// room in the box it is in (it is not laid over the rest, and is no overlay) and reaches
    /// further than that box's padding lets what is in it reach, by more than half a pixel. What a
    /// box that scrolls holds is not looked at (it is as far past the box as it is scrolled to),
    /// nor what stands in an editor's room (the host's editor places it).
    pub fn spills(&self) -> Vec<Spill> {
        let mut out = Vec::new();
        for (index, node) in self.nodes.iter().enumerate() {
            if node.hidden || node.placed || node.rect.w <= 0.0 || node.rect.h <= 0.0 {
                continue;
            }
            let Some((place, parent)) = node
                .parent
                .and_then(|place| self.nodes.get(place).map(|parent| (place, parent)))
            else {
                continue;
            };
            if parent.extent.is_some() || matches!(parent.content, Content::Editor(_)) {
                continue;
            }
            let inside = parent.content_box();
            let past = [
                inside.x - node.rect.x,
                inside.y - node.rect.y,
                node.rect.right() - inside.right(),
                node.rect.bottom() - inside.bottom(),
            ]
            .map(|far| if far > SPILL { far } else { 0.0 });
            if past.iter().any(|far| *far > 0.0) {
                out.push(Spill {
                    rect: node.rect,
                    inside,
                    past,
                    id: node.meta.id,
                    within: parent.meta.id,
                    words: self.words(index),
                    around: self.words(place),
                });
            }
        }
        out
    }

    /// The first words the element at `index` says, or what is in it says.
    fn words(&self, index: usize) -> String {
        let mut out = String::new();
        // The elements are in the order they are written: what is in one comes after it, until an
        // element that is not in it.
        for (place, node) in self.nodes.iter().enumerate().skip(index) {
            if place != index && !self.holds(index, place) {
                break;
            }
            let said = match &node.content {
                Content::Text(line) => line.text.as_str(),
                Content::Rich(rich) => rich.spans.first().map_or("", |span| span.text.as_str()),
                _ => "",
            };
            if said.is_empty() {
                continue;
            }
            if !out.is_empty() {
                out.push_str(" | ");
            }
            out.push_str(said);
            if out.chars().count() >= SPILL_WORDS {
                return out.chars().take(SPILL_WORDS).collect();
            }
        }
        out
    }

    /// Whether the element at `inner` is in the one at `outer`.
    fn holds(&self, outer: usize, inner: usize) -> bool {
        let mut at = inner;
        while let Some(parent) = self.nodes.get(at).and_then(|node| node.parent) {
            if parent == outer {
                return true;
            }
            at = parent;
        }
        false
    }

    /// The number of elements on the page.
    pub fn len(&self) -> usize {
        self.nodes.len()
    }

    pub fn is_empty(&self) -> bool {
        self.nodes.is_empty()
    }

    /// The boxes of the elements in paint order, pixels — what a test or a host that has to
    /// know where things stand reads.
    pub fn rects(&self) -> impl Iterator<Item = Rect> + '_ {
        self.nodes.iter().map(|node| node.rect)
    }

    // --- Asking the page where things are ------------------------------------------------
    //
    // Everything below speaks in points, the page's own unit: a pointer's place goes in and
    // a box comes out the way the page was written.

    /// Pixels to a point.
    pub fn scale(&self) -> f32 {
        self.scale
    }

    /// The part of `node` that shows, pixels: its box where the boxes around it let it be seen.
    pub(crate) fn shown(node: &Node) -> Rect {
        node.rect.intersect(node.clip.rect)
    }

    /// Whether the point (`x`, `y`, pixels) is on what shows of `node`: in [`Laid::shown`] and not in
    /// a corner the box that clips cuts off, so that what is not drawn there does not answer either.
    pub(crate) fn seen_at(node: &Node, x: f32, y: f32) -> bool {
        Self::shown(node).contains(x, y) && node.clip.round.is_none_or(|round| round.contains(x, y))
    }

    fn named(&self, id: Id) -> Option<&Node> {
        self.nodes.iter().find(|node| node.meta.id == Some(id))
    }

    /// The box of the element named `id`, points (where it is on the page now, whatever of it
    /// is cut off by a box around it).
    pub fn bounds(&self, id: Id) -> Option<Rect> {
        let s = self.scale;
        let rect = match self.named(id) {
            Some(node) => node.rect,
            None => {
                let caret = self
                    .carets
                    .iter()
                    .chain(&self.ranges)
                    .find(|(_, caret, _)| *caret == id)?;
                caret_on_page(&self.nodes, caret)?
            }
        };
        Some(Rect::new(rect.x / s, rect.y / s, rect.w / s, rect.h / s))
    }

    /// Whether a press where the element named `id` shows reaches it: at the middle of what shows of
    /// it and at four points around that, nothing that answers the pointer ([`Laid::hit`]: a box that
    /// answers it, a link in a text) is painted over it, other than what is inside it or holds it. A box
    /// over it that does not answer the pointer (a shade, a badge) does not cover it, nor does one that
    /// is painted under it (a scrim, whose card is over it), nor one of a layer that is not modal (a
    /// popover, a toast: the page it stands over is read and is meant to be covered there). A link in a
    /// text of many looks is an element too: it is tried where it stands in its text.
    /// `Some(false)` where none of the five is reached; `None` where the element is not on the page, or
    /// none of it shows (what a box around it cuts off is not covered by anything).
    pub fn reached_where_shown(&self, id: Id) -> Option<bool> {
        let (index, seen) = match self.nodes.iter().position(|node| node.meta.id == Some(id)) {
            Some(index) => {
                let node = self.nodes.get(index)?;
                if node.hidden {
                    return None;
                }
                (index, Self::shown(node))
            }
            None => self.nodes.iter().enumerate().find_map(|(at, node)| {
                if node.hidden {
                    return None;
                }
                self.links_of(node)
                    .into_iter()
                    .find(|(_, link)| *link == id)
                    .map(|(rect, _)| (at, rect.intersect(Self::shown(node))))
            })?,
        };
        if seen.w <= 0.0 || seen.h <= 0.0 {
            return None;
        }
        let reached = |x: f32, y: f32| {
            let over = self.nodes.iter().rposition(|other| {
                !other.hidden
                    && !other.meta.state.disabled
                    && Self::shown(other).contains(x, y)
                    && (other.meta.pressable
                        || other.meta.draggable
                        || self
                            .links_of(other)
                            .iter()
                            .any(|(rect, _)| rect.contains(x, y)))
            });
            let Some(over) = over else {
                return true;
            };
            over < index
                || self.is_inside(over, index)
                || self.is_inside(index, over)
                || self.in_passing_layer(over)
        };
        let (mid_x, mid_y) = (seen.x + seen.w / 2.0, seen.y + seen.h / 2.0);
        let (near_x, near_y) = (seen.w / 4.0, seen.h / 4.0);
        let points = [
            (mid_x, mid_y),
            (mid_x - near_x, mid_y),
            (mid_x + near_x, mid_y),
            (mid_x, mid_y - near_y),
            (mid_x, mid_y + near_y),
        ];
        Some(points.iter().any(|&(x, y)| reached(x, y)))
    }

    /// Whether the node at `index` is in a layer that is not modal (`layer(false)`): the nearest layer
    /// that holds it is one.
    fn in_passing_layer(&self, index: usize) -> bool {
        let mut at = Some(index);
        while let Some(here) = at {
            let Some(node) = self.nodes.get(here) else {
                return false;
            };
            if let Some(modal) = node.meta.layer {
                return !modal;
            }
            at = node.parent;
        }
        false
    }

    /// Whether an overlay of the page stands beside `id` (an element, or an editor's caret).
    pub fn anchored_to(&self, id: Id) -> bool {
        self.anchored.contains(&id)
    }

    /// Whether the page is to be laid out again, as it is (its tree, not a new one asked of the
    /// page): an editor was scrolled ([`crate::Scrolls::place`]) that has an overlay anchored to its
    /// caret, which still stands where the caret was.
    pub fn wants_layout(&self) -> bool {
        self.stale
    }

    /// The named elements under `at` that hold one another: the topmost there, then what holds
    /// it, out to the page — where a wheel or a click goes, as an event bubbles in a browser. What
    /// lies under the topmost without holding it (the list an overlay covers) is not there, nor an
    /// element that is `hidden`, or whose place at `at` is cut off by a box around it.
    pub fn ids_at(&self, at: Point) -> Vec<Id> {
        let (x, y) = (at.x * self.scale, at.y * self.scale);
        // What is going out is only seen: the pointer is over what is under it.
        let under = |node: &Node| !node.hidden && !node.exiting && Self::seen_at(node, x, y);
        let mut held = self.nodes.iter().rposition(under);
        let mut ids = Vec::new();
        while let Some(node) = held.and_then(|index| self.nodes.get(index)) {
            if let Some(id) = node.meta.id.filter(|_| under(node)) {
                ids.push(id);
            }
            held = node.parent;
        }
        ids
    }

    /// The element under `at` that answers the pointer ([`crate::Element::press`],
    /// [`crate::Element::draggable`], a link of a text of many looks): the topmost. One that is
    /// [`crate::Element::disabled`] does not answer, and what is under it does.
    pub fn hit(&self, at: Point) -> Option<Id> {
        let (x, y) = (at.x * self.scale, at.y * self.scale);
        self.nodes.iter().rev().find_map(|node| {
            if node.hidden || node.meta.state.disabled || !Self::seen_at(node, x, y) {
                return None;
            }
            if let Some(link) = self
                .links_of(node)
                .into_iter()
                .find(|(rect, _)| rect.contains(x, y))
            {
                return Some(link.1);
            }
            (node.meta.pressable || node.meta.draggable)
                .then_some(node.meta.id)
                .flatten()
        })
    }

    /// Whether what answers the pointer at `at` (points) is a link of a run of words.
    #[must_use]
    pub fn on_link(&self, at: Point) -> bool {
        let Some(found) = self.hit(at) else {
            return false;
        };
        let (x, y) = (at.x * self.scale, at.y * self.scale);
        self.nodes.iter().any(|node| {
            !node.hidden
                && Self::seen_at(node, x, y)
                && self
                    .links_of(node)
                    .iter()
                    .any(|(rect, id)| *id == found && rect.contains(x, y))
        })
    }

    /// The element under `at` that can be picked up and moved ([`crate::Element::draggable`]):
    /// the topmost, when nothing that answers the pointer lies over it.
    pub fn drag_source(&self, at: Point) -> Option<Id> {
        let hit = self.hit(at)?;
        self.nodes
            .iter()
            .any(|node| node.meta.id == Some(hit) && node.meta.draggable && !node.hidden)
            .then_some(hit)
    }

    /// What a drag out of the view picks up at `at`: the topmost element there that says what it
    /// carries ([`crate::Element::carry`], and a name), when nothing that answers the pointer lies
    /// over it (a button in a row that is carried is the button's, as a text field or an editor
    /// is). One that is [`crate::Element::disabled`] or hidden does not.
    pub fn carry_at(&self, at: Point) -> Option<Carrying> {
        let (x, y) = (at.x * self.scale, at.y * self.scale);
        let under =
            |node: &Node| !node.hidden && !node.meta.state.disabled && Self::seen_at(node, x, y);
        for node in self.nodes.iter().rev().filter(|node| under(node)) {
            // A text field, an editor and a browser take the pointer for their own (a selection is
            // dragged), whether or not they are what carries.
            if node.meta.field.is_some()
                || node.meta.editor.is_some()
                || node.meta.browser.is_some()
                || matches!(node.content, Content::Editor(_) | Content::Browser)
            {
                return None;
            }
            if let (Some(carry), Some(id)) = (&node.meta.carry, node.meta.id) {
                return Some(Carrying {
                    id,
                    carry: carry.clone(),
                    rect: self.bounds(id)?,
                    draggable: node.meta.draggable,
                });
            }
            if node.meta.pressable
                || node.meta.draggable
                || self
                    .links_of(node)
                    .iter()
                    .any(|(rect, _)| rect.contains(x, y))
            {
                return None;
            }
        }
        None
    }

    /// The element under `at` that what is dragged can be put down on
    /// ([`crate::Element::drop_target`]): the topmost.
    pub fn drop_target(&self, at: Point) -> Option<Id> {
        let (x, y) = (at.x * self.scale, at.y * self.scale);
        self.nodes
            .iter()
            .rev()
            .find(|node| {
                node.meta.drop_target
                    && !node.hidden
                    && !node.meta.state.disabled
                    && Self::seen_at(node, x, y)
            })
            .and_then(|node| node.meta.id)
    }

    /// The links of a text of many looks, each with the box of its words (pixels), in order.
    fn links_of(&self, node: &Node) -> Vec<(Rect, Id)> {
        let Content::Rich(rich) = &node.content else {
            return Vec::new();
        };
        rich_boxes(node, rich)
            .into_iter()
            .filter_map(|(rect, piece)| {
                let link = rich.looks.get(piece.span)?.link?;
                Some((rect, link))
            })
            .collect()
    }

    /// Every command of the page, wherever the keyboard is, and enabled or not: what a check of the
    /// keys a page binds reads ([`Laid::commands`] is those that can be done now).
    pub fn every_command(&self) -> impl Iterator<Item = &Command> {
        self.nodes.iter().flat_map(|node| node.meta.commands.iter())
    }

    /// What the page can be told to do now ([`crate::Element::command`]): the commands of the
    /// element the keyboard is on ([`crate::Element::focused`]) and of each box around it, out to
    /// the page's own, the nearest first. A command already listed by a nearer box is not listed
    /// again, and keys a nearer one has are not a farther one's.
    pub fn commands(&self) -> Vec<Command> {
        let focused = self
            .nodes
            .iter()
            .position(|node| node.meta.focused && !node.hidden);
        let mut path = Vec::new();
        let mut at = focused.or(if self.nodes.is_empty() { None } else { Some(0) });
        while let Some(here) = at {
            path.push(here);
            at = self.nodes.get(here).and_then(|node| node.parent);
        }
        let mut ids = HashSet::new();
        let mut taken: Vec<crate::Shortcut> = Vec::new();
        let mut out = Vec::new();
        for index in path {
            let Some(node) = self.nodes.get(index) else {
                continue;
            };
            for command in &node.meta.commands {
                if !ids.insert(command.id) {
                    continue;
                }
                let mut command = command.clone();
                // Keys a nearer command has are that one's: this one keeps the rest of its own.
                command.keys.retain(|keys| {
                    let press = Press::new(keys.key, keys.mods);
                    !taken.iter().any(|k| k.matches(press))
                });
                taken.extend(command.keys.iter().copied());
                out.push(command);
            }
        }
        out
    }

    /// The command that a key pressed does now, if one does and can be done: what the host tells
    /// the page in place of the key ([`crate::Event::Command`]).
    pub fn command_for(&self, press: Press) -> Option<Id> {
        self.commands()
            .into_iter()
            .find(|command| command.done_by(press))
            .filter(|command| command.enabled)
            .map(|command| command.id)
    }

    /// The page with what a loop moved ([`crate::Motion::cycle`]) put back where the page had it,
    /// or `None` where no loop moved anything: what the host is told of the page (for a screen
    /// reader, its fields) does not go back and forth with a bobbing arrow.
    #[must_use]
    pub fn without_loops(&self) -> Option<Self> {
        if self.nodes.iter().all(|node| node.cycled == (0.0, 0.0)) {
            return None;
        }
        let mut laid = self.clone();
        for node in &mut laid.nodes {
            let (dx, dy) = node.cycled;
            node.rect = node.rect.translate(-dx, -dy);
            node.cycled = (0.0, 0.0);
        }
        Some(laid)
    }

    /// How large the content of the scrolling box named `id` is, how large the box is, and how far
    /// it is scrolled.
    pub fn scroll_extent(&self, id: Id) -> Option<Extent> {
        self.named(id).and_then(|node| self.extent_of(node))
    }

    fn extent_of(&self, node: &Node) -> Option<Extent> {
        let (content, view) = node.extent?;
        let s = self.scale;
        let mut extent = Extent {
            content: Size::new(content.w / s, content.h / s),
            view: Size::new(view.w / s, view.h / s),
            offset: Point::new(0.0, 0.0),
            zoom: node.zoomed,
            row: (node.row > 0.0).then_some(node.row / s),
        };
        // Where the box is pulled past an end, it is at that end.
        extent.offset = Point::new(
            (node.scroll.0 / s).clamp(0.0, extent.max_offset_x()),
            (node.scroll.1 / s).clamp(0.0, extent.max_offset()),
        );
        Some(extent)
    }

    /// The boxes that scroll and have a name, in the paint order: each with how far it is scrolled
    /// and the part of it that shows, points. What a reader of the page tells of what is above and
    /// below what it shows.
    pub fn scroll_areas(&self) -> Vec<(Id, Extent, Rect)> {
        self.scrollers()
            .into_iter()
            .filter_map(|at| self.scroller_at(at))
            .collect()
    }

    /// The places in the paint order of the boxes that scroll, have a name and are not hidden.
    pub(crate) fn scrollers(&self) -> Vec<usize> {
        self.nodes
            .iter()
            .enumerate()
            .filter(|(_, node)| !node.hidden && node.meta.id.is_some() && node.extent.is_some())
            .map(|(index, _)| index)
            .collect()
    }

    /// The box that scrolls at `index` in the paint order: its name, its extent, and the part of
    /// the page it shows, points.
    pub(crate) fn scroller_at(&self, index: usize) -> Option<(Id, Extent, Rect)> {
        let node = self.nodes.get(index)?;
        let s = self.scale;
        let shown = self.shown_at(index)?;
        Some((
            node.meta.id?,
            self.extent_of(node)?,
            Rect::new(shown.x / s, shown.y / s, shown.w / s, shown.h / s),
        ))
    }

    /// Where the bars of the box that scrolls at `index` stand, points: its padding box (the box less
    /// its border, as a style sheet's scroll bars are in), where the boxes around it let it be seen.
    pub(crate) fn bar_room_at(&self, index: usize) -> Option<Rect> {
        let node = self.nodes.get(index)?;
        let s = self.scale;
        let room = node.padding_box().intersect(node.clip.rect);
        Some(Rect::new(room.x / s, room.y / s, room.w / s, room.h / s))
    }

    /// The group the box that scrolls at `index` goes with ([`Element::scroll_link`]).
    pub(crate) fn scroll_link_at(&self, index: usize) -> Option<crate::element::ScrollLink> {
        self.nodes.get(index)?.meta.scroll_link
    }

    /// Whether the box that scrolls at `index` has bars ([`Element::scrollbar_width`]).
    pub(crate) fn scrollbar_width_at(&self, index: usize) -> crate::element::ScrollbarWidth {
        self.nodes
            .get(index)
            .map(|node| node.meta.scrollbar_width)
            .unwrap_or_default()
    }

    /// What the box that scrolls at `index` may be zoomed to, and where the whole of it is (not
    /// the part of it that shows), points.
    pub(crate) fn zoomer_at(&self, index: usize) -> Option<(Zoom, Rect)> {
        let node = self.nodes.get(index)?;
        let s = self.scale;
        Some((
            node.zoom?,
            Rect::new(
                node.rect.x / s,
                node.rect.y / s,
                node.rect.w / s,
                node.rect.h / s,
            ),
        ))
    }

    /// What is drawn over the box that scrolls at `index` where it shows, points: what comes after
    /// it in the paint order and is not inside it (an overlay, wherever it is written, comes after
    /// everything). Its bars answer the pointer only where none of it is, as its elements do
    /// ([`Laid::ids_at`]).
    pub(crate) fn covering(&self, index: usize) -> Vec<Rect> {
        let Some(node) = self.nodes.get(index) else {
            return Vec::new();
        };
        let shown = Self::shown(node);
        let inside = |mut at: usize| loop {
            if at == index {
                return true;
            }
            match self.nodes.get(at).and_then(|node| node.parent) {
                Some(parent) => at = parent,
                None => return false,
            }
        };
        // What is inside it follows it; an overlay written inside it is lifted to the end, a child
        // of the page's box, so all that comes after the first that is not inside it is over it.
        let after = (index + 1..self.nodes.len())
            .find(|at| !inside(*at))
            .unwrap_or(self.nodes.len());
        let s = self.scale;
        self.nodes
            .iter()
            .skip(after)
            .filter(|other| !other.hidden && !other.exiting)
            .map(|other| Self::shown(other).intersect(shown))
            .filter(|cut| cut.w > 0.0 && cut.h > 0.0)
            .map(|cut| Rect::new(cut.x / s, cut.y / s, cut.w / s, cut.h / s))
            .collect()
    }

    /// The part of the page the box at `index` shows, pixels: its box, cut by those around it.
    pub(crate) fn shown_at(&self, index: usize) -> Option<Rect> {
        self.nodes.get(index).map(Self::shown)
    }

    /// Scrolls the box at `index` in the paint order to `to` pixels across and down (past an end,
    /// where it is pulled there), without laying the page out again: what is inside it moves, and
    /// what each box inside it lets be drawn is cut again. An overlay written inside it stands
    /// where it was put until the page is laid out again.
    pub(crate) fn rescroll(&mut self, index: usize, to: (f32, f32)) {
        let Some(node) = self.nodes.get_mut(index) else {
            return;
        };
        let (dx, dy) = (node.scroll.0 - to.0, node.scroll.1 - to.1);
        node.scroll = to;
        if dx == 0.0 && dy == 0.0 {
            return;
        }
        let editor = match (&node.content, node.meta.id) {
            (Content::Editor(_), Some(id)) => Some(id),
            _ => None,
        };
        if editor.is_some_and(|id| {
            self.anchored.contains(&id.caret())
                || self
                    .ranges
                    .iter()
                    .any(|(at, name, _)| *at == index && self.anchored.contains(name))
        }) {
            self.stale = true;
        }
        // What is inside a box follows it in the paint order, the overlays aside (they come after
        // everything else).
        for at in index + 1..self.subtree_end(index) {
            let parent = self.nodes.get(at).and_then(|node| node.parent);
            let held = parent
                .and_then(|parent| self.nodes.get(parent))
                .map(Node::child_clip);
            // What stands in a zone of an editor goes up and down with its text, and not across.
            let across = if editor.is_some() && self.in_zone_of(at, index) {
                0.0
            } else {
                dx
            };
            if let Some(node) = self.nodes.get_mut(at) {
                node.rect.x += across;
                node.rect.y += dy;
                if let Some(held) = held {
                    node.clip = held;
                }
            }
        }
    }

    /// What is inside each box that says `scroll_fade` cut again, now that how far it reaches is known
    /// (it is only once what is in it is laid out): the soft edges are where there is more past an edge.
    fn fade_scrollers(&mut self) {
        for index in 0..self.nodes.len() {
            if self
                .nodes
                .get(index)
                .is_none_or(|node| node.scroll_fade <= 0.0)
            {
                continue;
            }
            for at in index + 1..self.flow_end(index) {
                let held = self
                    .nodes
                    .get(at)
                    .and_then(|node| node.parent)
                    .and_then(|parent| self.nodes.get(parent))
                    .map(Node::child_clip);
                if let (Some(held), Some(node)) = (held, self.nodes.get_mut(at)) {
                    node.clip = held;
                }
            }
        }
    }

    /// The place in the paint order just after the box at `index` and what is inside it.
    pub(crate) fn subtree_end(&self, index: usize) -> usize {
        let mut end = index + 1;
        while end < self.nodes.len() && self.is_inside(end, index) {
            end += 1;
        }
        end
    }

    /// As [`Laid::subtree_end`], but an overlay written inside the box is left out: it is drawn after
    /// everything, and what is drawn over the box goes under it.
    pub(crate) fn flow_end(&self, index: usize) -> usize {
        let mut end = index + 1;
        while self.nodes.get(end).is_some_and(|node| !node.overlay) && self.is_inside(end, index) {
            end += 1;
        }
        end
    }

    /// The place in the paint order where what is drawn over the box at `index` and what follows it
    /// (a ring) ends: at the end of the layer the box is in, which is the overlay that holds it (the
    /// innermost) or the page, and at the end of the box around it that cuts what is inside it (it
    /// clips or scrolls) where there is one nearer, as the ring is cut there and the bars of a box
    /// that scrolls are drawn over what it holds. Overlays written inside the box are left out.
    pub(crate) fn layer_end(&self, index: usize) -> usize {
        let mut at = Some(index);
        let mut layer = 0;
        while let Some(here) = at {
            let node = self.nodes.get(here);
            if node.is_some_and(|node| node.overlay || (here != index && node.clips)) {
                layer = here;
                break;
            }
            at = node.and_then(|node| node.parent);
        }
        self.flow_end(layer)
    }

    /// The elements the keyboard can be on, in the order they are written (one that is
    /// [`crate::Element::disabled`] is not one of them).
    pub fn focus_order(&self) -> Vec<Id> {
        self.nodes
            .iter()
            .filter(|node| node.meta.focusable && !node.hidden && !node.meta.state.disabled)
            .filter_map(|node| node.meta.id)
            .collect()
    }

    /// The text fields the host puts over the page ([`crate::Element::field`]), in the order they
    /// are written: each named, of its kind, where its room, its padding box and its text stand
    /// (points), what it says while it is empty, and what it is to a screen reader. An element that
    /// says it is a field and has no name, or is hidden, is not one.
    pub fn fields(&self) -> Vec<Field> {
        let s = self.scale;
        self.nodes
            .iter()
            .enumerate()
            .filter(|(_, node)| !node.hidden)
            .filter_map(|(index, node)| {
                let (Some(id), Some(kind), Some(font)) =
                    (node.meta.id, node.meta.field, node.field_font)
                else {
                    return None;
                };
                let (padding_box, text) = inner_boxes(node);
                Some(Field {
                    id,
                    kind,
                    font,
                    rect: Rect::new(
                        node.rect.x / s,
                        node.rect.y / s,
                        node.rect.w / s,
                        node.rect.h / s,
                    ),
                    padding_box: scaled(padding_box, s),
                    text: scaled(text, s),
                    hint: self.hint_of(index).map(str::to_owned),
                    label: node.meta.label.clone(),
                    covered: !self.covering(index).is_empty(),
                })
            })
            .collect()
    }

    /// The editors the host puts on the page ([`crate::Element::editor`]), in the order they are
    /// written: each named, with its options, where its room stands, the text it is in, what it says
    /// while it is empty and what it is to a screen reader — the hidden ones too (a hidden editor
    /// keeps its document: a page with tabs hides the editors of the files not in front). Of two by
    /// the same name, the first is the editor. One with no name is none.
    pub fn editors(&self) -> Vec<EditorRoom> {
        let s = self.scale;
        let mut seen = HashSet::new();
        self.nodes
            .iter()
            .enumerate()
            .filter_map(|(index, node)| {
                let (Some(id), Some(options), Content::Editor(look)) =
                    (node.meta.id, node.meta.editor.as_deref(), &node.content)
                else {
                    return None;
                };
                if !seen.insert(id) {
                    return None;
                }
                // The room is the padding box: where the editor draws and cuts, and from the corner of
                // which it counts its places. What the element has of padding is the editor's to put
                // before its text.
                let (padding_box, _) = inner_boxes(node);
                Some(EditorRoom {
                    id,
                    options: options.clone(),
                    rect: scaled(padding_box, s),
                    pixels: padding_box,
                    inset: node.pad,
                    clip: padding_box.intersect(node.clip.rect),
                    hidden: node.hidden,
                    font: look.font,
                    color: look.color,
                    hint: options
                        .hint
                        .clone()
                        .or_else(|| self.hint_of(index).map(str::to_owned)),
                    label: node.meta.label.clone(),
                })
            })
            .collect()
    }

    /// The browsers the host puts on the page ([`crate::Element::browser`]), in the order they are
    /// written: each named, with its options and where its room stands — the hidden ones too (a
    /// hidden browser keeps its page: a page with tabs hides the browsers of the tabs not in
    /// front). Of two by the same name, the first is the browser. One with no name is none.
    pub fn browsers(&self) -> Vec<BrowserRoom> {
        let s = self.scale;
        let mut seen = HashSet::new();
        self.nodes
            .iter()
            .filter_map(|node| {
                let (Some(id), Some(options), Content::Browser) =
                    (node.meta.id, node.meta.browser.as_deref(), &node.content)
                else {
                    return None;
                };
                if !seen.insert(id) {
                    return None;
                }
                // The room is the content box, as a replaced element's is: the border and the padding
                // of its element stand around it.
                let (_, content) = inner_boxes(node);
                Some(BrowserRoom {
                    id,
                    options: options.clone(),
                    rect: scaled(content, s),
                    pixels: content,
                    clip: content.intersect(node.clip.rect),
                    hidden: node.hidden,
                    label: node.meta.label.clone(),
                })
            })
            .collect()
    }

    /// The elements that say something while the pointer rests on them ([`crate::Element::tip`]),
    /// with the part of each that is seen, in points; the innermost last, so a host that looks
    /// for the tip under the pointer takes the last that holds it.
    pub fn tips(&self) -> Vec<(Rect, crate::Tip)> {
        let s = self.scale;
        self.nodes
            .iter()
            .filter(|node| !node.hidden)
            .filter_map(|node| {
                let tip = node.meta.tip.clone()?;
                let seen = Self::shown(node);
                (seen.w > 0.0 && seen.h > 0.0).then(|| {
                    (
                        Rect::new(seen.x / s, seen.y / s, seen.w / s, seen.h / s),
                        tip,
                    )
                })
            })
            .collect()
    }

    /// What the page is to a screen reader, in the order it is written: each element that says what
    /// it is ([`crate::Element::role`]) is that, and each other that answers the pointer is a
    /// button, said by its label or else by the words inside it (which are not said again apart),
    /// or, where it has none (an icon alone), by the words of its tip ([`crate::Element::tip`],
    /// not its keys);
    /// each text field is a field, said by its label or else by its hint; each line of text that is
    /// in none of them is said as it is (and each link in it, apart, as a link), and so is an
    /// element that is none of them but has a label (an icon that says what it shows), whose words
    /// inside are not said again. What is hidden, has no room or is cut off altogether by the boxes
    /// around it is not there. Boxes are points.
    ///
    /// An element that carries a control (one that answers the pointer, a pressed heading or picture
    /// too, or is one a person works on, a field, an editor, a browser, a link; not a heading, a
    /// picture or a progress that is not pressed, which only show) is not one name for all it holds:
    /// its controls are each read apart, in their place after it. Where it has a label that is its
    /// name alone, and the words inside it that are in none of the controls are read apart in their
    /// place, as words, except those the label says already (the label's words, or one part of it set
    /// off by a comma, a colon or a semicolon, not between digits: "1,024", "10:30"); where it has
    /// none it is said by the words that are in none of the controls (said once), or else by its tip,
    /// and where it has none of these it is not read at all, unless it says what it is or is in a
    /// state (a row, chosen), when it is read by no words. So a dialog laid over a scrim that answers
    /// the pointer and has a label ("Close dialog") is read as the scrim, the dialog's words, its
    /// buttons and its fields, and a row with a checkbox in it as the row and the checkbox. An
    /// element with no control in it is said by its label, or else by all the words inside it. What
    /// stands in a zone of an editor, or in an overlay written inside it, is the page's own and is
    /// read apart, whatever the label says.
    pub fn accessible(&self) -> Vec<Accessible> {
        self.accessible_behind().0
    }

    /// Whether `node` is on the page to be seen and read: not hidden, not going out (that is only
    /// seen), with a size, and some of it showing.
    fn drawn(node: &Node) -> bool {
        !node.hidden && !node.exiting && node.rect.w > 0.0 && node.rect.h > 0.0 && {
            let seen = Self::shown(node);
            seen.w > 0.0 && seen.h > 0.0
        }
    }

    /// With a layer in front that is modal, whether each element (by its place in the paint order) is
    /// in what is read: the layer in front is the nearest modal one, which is the last drawn. What
    /// stands outside it is behind it, unless it is in a layer that is not modal and is drawn after
    /// it. `None` where no modal layer is in front, and all is read.
    fn read_nodes(&self) -> Option<Vec<bool>> {
        let front = self
            .nodes
            .iter()
            .enumerate()
            .rev()
            .find(|(_, node)| node.meta.layer == Some(true) && Self::drawn(node))
            .map(|(index, _)| index)?;
        // The parent of an element comes before it in `nodes`, an overlay's too (it is the element
        // that holds it where it is written), so one pass says what is in a layer. A layer that is
        // not modal is read, though it is not in the one in front, where it is the page's own (a
        // toast): not where it was opened from inside another layer, which is behind the one in front.
        let mut read = vec![false; self.nodes.len()];
        let mut nested = vec![false; self.nodes.len()];
        for (index, node) in self.nodes.iter().enumerate() {
            let outer = node.parent.filter(|outer| *outer < index);
            let held = outer.is_some_and(|outer| on(&read, outer));
            let inside = outer.is_some_and(|outer| {
                on(&nested, outer)
                    || self
                        .nodes
                        .get(outer)
                        .is_some_and(|node| node.meta.layer.is_some())
            });
            if let Some(slot) = nested.get_mut(index) {
                *slot = inside;
            }
            if let Some(slot) = read.get_mut(index) {
                *slot = index == front
                    || held
                    || (index > front && node.meta.layer == Some(false) && !inside);
            }
        }
        Some(read)
    }

    /// The names of the elements that a modal layer in front shuts out (what [`Laid::accessible_behind`]
    /// does not say): none where no modal layer is in front. What reads the page by its fields, its
    /// editors and its boxes that scroll leaves these out.
    pub fn ids_behind(&self) -> HashSet<Id> {
        let Some(read) = self.read_nodes() else {
            return HashSet::new();
        };
        self.nodes
            .iter()
            .enumerate()
            .filter(|(index, _)| !on(&read, *index))
            .filter_map(|(_, node)| node.meta.id)
            .collect()
    }

    /// [`Laid::accessible`], and how many items the page behind a modal layer would have said: with a
    /// layer in front that is modal (`Element::layer`), what is outside it is neither read nor
    /// pressable to a screen reader, as behind a sheet or an `aria-modal`; a layer that is not modal
    /// and stands in front of it (a toast) is read too. A popover, a menu or a tip that a modal
    /// opens is in it, by where it was written. An element that has a role and holds controls is
    /// a group, and so is a dialog, a group, a list, a table, a tree or a row of tabs that has a label
    /// whatever is in it: what is inside it is its children ([`Accessible::parent`]).
    pub fn accessible_behind(&self) -> (Vec<Accessible>, usize) {
        let (items, _, behind) = self.accessible_owned();
        (items, behind)
    }

    /// [`Laid::accessible_behind`], and for each item the element it is said for (its place in the
    /// paint order): what [`Laid::inspect`] says of an element's place in what is read.
    pub(crate) fn accessible_owned(&self) -> (Vec<Accessible>, Vec<usize>, usize) {
        let s = self.scale;
        let points = |rect: Rect| Rect::new(rect.x / s, rect.y / s, rect.w / s, rect.h / s);
        let shown = Self::drawn;
        let mut items = Vec::new();
        // The element each item is said for, and whether it is a group.
        let mut owners: Vec<(usize, bool)> = Vec::new();
        let (controls, holds) = self.controls(&shown);
        // The elements whose words are said for them (a button, a field, a labelled box), the
        // innermost last, and what each lets be said apart: nothing, where it carries no control
        // (the words inside it are its name), the controls, where it carries some and has no label
        // (the words that are in none of them are its name), or all, where it is a group that has a
        // label, with a control in it or not (its name is the label, and the words inside it are read
        // under it). With a label, the label's words too: a text inside that says no more than they do
        // is not said again.
        let mut said_by: Vec<(usize, Apart, Vec<Vec<String>>)> = Vec::new();
        for (index, node) in self.nodes.iter().enumerate() {
            while said_by
                .last()
                .is_some_and(|(outer, ..)| !self.is_inside(index, *outer))
            {
                said_by.pop();
            }
            if !shown(node) {
                continue;
            }
            if let Some(&(outer, apart, _)) = said_by.last()
                && apart != Apart::All
                && !self.in_zone_of(index, outer)
                && !(apart == Apart::Controls
                    && (on(&controls, index)
                        || self.lifted_from(index, outer)
                        || (node.meta.label.is_some()
                            && Self::role_of(node).is_some_and(holds_content))))
            {
                // Said for the element around it: the words, but not the links in them, which are
                // controls of their own.
                if apart == Apart::Controls {
                    self.say_links(node, &mut items);
                    owners.resize(items.len(), (index, false));
                }
                continue;
            }
            let role = Self::role_of(node);
            if let Some(role) = role {
                // A scrim that answers the pointer, a card that takes the click: not read, and what
                // is inside it is read as if it were not there.
                if role == AccessibleRole::None {
                    continue;
                }
                let carrier = on(&holds, index)
                    && !matches!(
                        role,
                        AccessibleRole::Field(_) | AccessibleRole::Editor | AccessibleRole::Browser
                    );
                // A role that holds a content (a dialog, a group, a list, a table, a tree, tabs) and has a
                // label is a group whether or not a control is in it, as on the web: its name is the label,
                // and what is written in it is read under it, apart from what the label says already. The
                // roles of an item (a row, a cell, a tab, an option, a status) with no control in them are
                // named by what is in them.
                let labelled = node.meta.label.is_some();
                let group = carrier || (holds_content(role) && labelled);
                let apart = match (group, labelled) {
                    (false, _) => Apart::Nothing,
                    (true, false) => Apart::Controls,
                    (true, true) => Apart::All,
                };
                said_by.push((
                    index,
                    apart,
                    node.meta
                        .label
                        .as_deref()
                        .map(label_parts)
                        .unwrap_or_default(),
                ));
                let words = node.meta.label.clone().unwrap_or_else(|| match role {
                    AccessibleRole::Field(_) => self.hint_of(index).unwrap_or_default().to_owned(),
                    AccessibleRole::Editor => node
                        .meta
                        .editor
                        .as_ref()
                        .and_then(|options| options.hint.clone())
                        .or_else(|| self.hint_of(index).map(str::to_owned))
                        .unwrap_or_default(),
                    _ if carrier => self.words_outside(index, &controls),
                    _ => self.words_in(index),
                });
                // A control with no words, whether of a label or inside it (an icon alone), is named by
                // its tip: the words the pointer is told, which say what it does.
                let words = match &node.meta.tip {
                    Some(tip) if named_by_tip(role) && words.trim().is_empty() => tip.words.clone(),
                    _ => words,
                };
                // What the page says the element is called where it has no name: a row of controls.
                let words = match &node.meta.fallback {
                    Some(name) if words.trim().is_empty() => name.clone(),
                    _ => words,
                };
                // A box that holds controls and has no name of its own, says nothing of what it is and
                // is in no state (a scrim), is not said; one that is a row, a tab or chosen is, though
                // every word in it be a control's.
                if carrier
                    && words.trim().is_empty()
                    && node.meta.role.is_none()
                    && node.meta.state == State::default()
                {
                    continue;
                }
                // What the page says the element is for (its description), else what the tip says more
                // than the name does; the tip's keys are the ones that do what it does; what else the
                // page can do on it is the commands it defined here (the outermost box's are the page's).
                let said = words.trim();
                let detail = Detail {
                    description: node
                        .meta
                        .description
                        .as_deref()
                        .map(str::trim)
                        .filter(|words| !words.is_empty())
                        .or_else(|| {
                            node.meta
                                .tip
                                .as_ref()
                                .map(|tip| tip.words.trim())
                                .filter(|tip| !tip.is_empty() && !said.is_empty() && *tip != said)
                        })
                        .map(str::to_owned),
                    keys: node
                        .meta
                        .tip
                        .as_ref()
                        .and_then(|tip| tip.keys.clone())
                        .filter(|keys| !keys.is_empty()),
                    role_description: node.meta.role_description.clone(),
                    actions: match node.meta.id {
                        Some(_) if index > 0 => node
                            .meta
                            .commands
                            .iter()
                            .map(|command| Action {
                                id: command.id,
                                title: command.title.clone(),
                                enabled: command.enabled,
                            })
                            .collect(),
                        _ => Vec::new(),
                    },
                };
                items.push(Accessible {
                    role,
                    id: node.meta.id,
                    rect: points(node.rect),
                    words,
                    state: node.meta.state.clone(),
                    pressable: node.meta.pressable,
                    parent: None,
                    detail,
                });
                // A role and controls inside make a group of it, and so does a label on a dialog, a group, a
                // list, a table, a tree or a row of tabs: its children are its own.
                owners.resize(
                    items.len(),
                    (
                        index,
                        // A `none` that is read for its label is no group: it is as with no role.
                        group
                            && node
                                .meta
                                .role
                                .is_some_and(|role| role != AccessibleRole::None),
                    ),
                );
                continue;
            }
            if let Content::Text(line) = &node.content
                && !line.text.is_empty()
                && !Self::said_by_label(&said_by, self, index, &line.text)
            {
                items.push(Accessible {
                    role: AccessibleRole::Text,
                    id: node.meta.id,
                    rect: points(node.rect),
                    words: line.text.clone(),
                    state: node.meta.state.clone(),
                    pressable: false,
                    parent: None,
                    detail: Detail::default(),
                });
                owners.resize(items.len(), (index, false));
            }
            if let Content::Rich(rich) = &node.content {
                let words = crate::rich::words(&rich.spans);
                if !words.trim().is_empty() && !Self::said_by_label(&said_by, self, index, &words) {
                    items.push(Accessible {
                        role: AccessibleRole::Text,
                        id: node.meta.id,
                        rect: points(node.rect),
                        words,
                        state: node.meta.state.clone(),
                        pressable: false,
                        parent: None,
                        detail: Detail::default(),
                    });
                }
                self.say_links(node, &mut items);
                owners.resize(items.len(), (index, false));
            }
        }
        let mut behind = 0;
        if let Some(read) = self.read_nodes() {
            let keep: Vec<bool> = owners.iter().map(|(node, _)| on(&read, *node)).collect();
            let before = items.len();
            let mut kept = keep.iter();
            items.retain(|_| kept.next().copied().unwrap_or(false));
            let mut kept = keep.iter();
            owners.retain(|_| kept.next().copied().unwrap_or(false));
            behind = before - items.len();
        }
        // Who holds whom: a group holds what is inside its element after it.
        let mut groups: Vec<(usize, usize)> = Vec::new();
        for (at, item) in items.iter_mut().enumerate() {
            let Some(&(node, group)) = owners.get(at) else {
                continue;
            };
            while groups
                .last()
                .is_some_and(|(_, outer)| !self.is_inside(node, *outer))
            {
                groups.pop();
            }
            item.parent = groups.last().map(|(held, _)| *held);
            if group {
                groups.push((at, node));
            }
        }
        let nodes = owners.into_iter().map(|(node, _)| node).collect();
        (items, nodes, behind)
    }

    /// Whether the words at `index` are said already by the label of the group they are in (the
    /// nearest, one that has a label, with a control in it or not): they are the label's words, or one part of it
    /// set off by a comma, a colon or a semicolon (case, spacing and the marks between words aside). A label
    /// says "name, sorted ascending" and the title in it is "Name"; a label "ACM-412, Add rate
    /// limiting to the public API" does not say a chip "api" in it, which is a word of a part.
    fn said_by_label(
        said_by: &[(usize, Apart, Vec<Vec<String>>)],
        laid: &Self,
        index: usize,
        words: &str,
    ) -> bool {
        let parts = word_parts(words);
        if parts.is_empty() {
            return false;
        }
        let Some((outer, Apart::All, label)) = said_by.last() else {
            return false;
        };
        // What a zone or an overlay in it says is the page's own, whatever the label says.
        !laid.in_zone_of(index, *outer)
            && !laid.lifted_from(index, *outer)
            && label.contains(&parts)
    }

    /// What `node` is to a screen reader, where it is anything but words: a field, an editor, a
    /// browser, what the page said it is, a button or a box with a label.
    fn role_of(node: &Node) -> Option<AccessibleRole> {
        let field = node.meta.field.filter(|_| node.meta.id.is_some());
        let editor = node.meta.id.is_some() && matches!(node.content, Content::Editor(_));
        let browser = node.meta.id.is_some() && matches!(node.content, Content::Browser);
        if let Some(kind) = field {
            Some(AccessibleRole::Field(kind))
        } else if editor {
            Some(AccessibleRole::Editor)
        } else if browser {
            Some(AccessibleRole::Browser)
        } else if let Some(role) = node
            .meta
            .role
            // `none` is for what has nothing to say (a scrim that answers the pointer): an element
            // that has a label says it, and is read by it as with no role at all (with the tip and the
            // commands it has, as such an element is). Without one it is not read, nor are the tip and
            // the commands it has: they are said by what is read.
            .filter(|role| *role != AccessibleRole::None || node.meta.label.is_none())
        {
            Some(role)
        } else if node.meta.pressable {
            Some(AccessibleRole::Button)
        } else if node.meta.label.is_some() {
            Some(AccessibleRole::Text)
        } else {
            None
        }
    }

    /// Which elements are controls that are read (a field, an editor, a browser, an element that
    /// answers the pointer or says it is one a person works on: a button, a link, a checkbox, a
    /// switch, a radio, a tab, a menu item, a slider; a label alone is not one, and neither is what
    /// only shows, a heading, a picture, a progress), and which of the elements hold at least one
    /// inside, a control or a link, that is read. A cell of a table is read apart as a control is:
    /// its row holds it, so that a screen reader goes from cell to cell, and the row is a group of
    /// its cells whether or not a control is in them.
    fn controls(&self, shown: &impl Fn(&Node) -> bool) -> (Vec<bool>, Vec<bool>) {
        // What answers the pointer is a control whatever it says it is (a heading that is pressed).
        let controls: Vec<bool> = self
            .nodes
            .iter()
            .map(|node| {
                shown(node)
                    && Self::role_of(node) != Some(AccessibleRole::None)
                    && (node.meta.pressable
                        || Self::role_of(node)
                            .is_some_and(|role| works_on(role) || role == AccessibleRole::Cell))
            })
            .collect();
        let linked: Vec<bool> = self
            .nodes
            .iter()
            .map(|node| {
                shown(node)
                    && matches!(&node.content, Content::Rich(rich)
                        if rich.spans.iter().any(|span| span.link.is_some()))
            })
            .collect();
        let mut holds = vec![false; self.nodes.len()];
        // A box comes before what is in it, so one pass from the end tells each what it holds.
        for (index, node) in self.nodes.iter().enumerate().rev() {
            if (on(&controls, index) || on(&linked, index) || on(&holds, index))
                && let Some(slot) = node.parent.and_then(|outer| holds.get_mut(outer))
            {
                *slot = true;
            }
        }
        (controls, holds)
    }

    /// The words of the lines of text inside the element at `outer` that are in none of the
    /// controls inside it, of a zone, of an overlay or of a labelled container (each is read apart), in
    /// order, a space between.
    fn words_outside(&self, outer: usize, controls: &[bool]) -> String {
        let mut words: Vec<String> = Vec::new();
        let mut apart: Option<usize> = None;
        for (index, node) in self.nodes.iter().enumerate().skip(outer) {
            if !self.is_inside(index, outer) {
                if index > outer {
                    break;
                }
                continue;
            }
            if apart.is_some_and(|inner| self.is_inside(index, inner)) {
                continue;
            }
            apart = None;
            // A labelled container is a group of its own (read under the element, not in its name).
            let group = Self::drawn(node)
                && node.meta.label.is_some()
                && Self::role_of(node).is_some_and(holds_content);
            // A cell is read apart and is in its row's name too: its words are what the row shows
            // (what a control in it says is not, as it is not in the row's).
            let control = on(controls, index) && Self::role_of(node) != Some(AccessibleRole::Cell);
            if index > outer && (control || node.meta.zone.is_some() || node.overlay || group) {
                apart = Some(index);
                continue;
            }
            // What shows: the rows a list builds past the edge of what it shows are not its name.
            if Self::drawn(node) {
                match &node.content {
                    Content::Text(line) if !line.text.is_empty() => words.push(line.text.clone()),
                    Content::Rich(rich) => words.push(crate::rich::words(&rich.spans)),
                    _ => {}
                }
            }
        }
        words.join(" ")
    }

    /// Each link in the text of `node`, apart, as a link: the words of all its pieces, and the box
    /// of the first.
    fn say_links(&self, node: &Node, items: &mut Vec<Accessible>) {
        let Content::Rich(rich) = &node.content else {
            return;
        };
        let s = self.scale;
        let mut said: Vec<Id> = Vec::new();
        for (rect, link) in self.links_of(node) {
            if said.contains(&link) {
                continue;
            }
            said.push(link);
            let words = rich
                .spans
                .iter()
                .filter(|span| span.link == Some(link))
                .map(|span| span.text.as_str())
                .collect::<String>();
            items.push(Accessible {
                role: AccessibleRole::Link,
                id: Some(link),
                rect: Rect::new(rect.x / s, rect.y / s, rect.w / s, rect.h / s),
                words,
                state: State::default(),
                pressable: false,
                parent: None,
                detail: Detail::default(),
            });
        }
    }

    /// The words of the lines of text inside the element at `outer`, in order, a space between.
    fn words_in(&self, outer: usize) -> String {
        let mut words: Vec<String> = Vec::new();
        for (index, node) in self.nodes.iter().enumerate().skip(outer) {
            if !self.is_inside(index, outer) {
                if index > outer {
                    break;
                }
                continue;
            }
            if !node.hidden {
                match &node.content {
                    Content::Text(line) if !line.text.is_empty() => words.push(line.text.clone()),
                    Content::Rich(rich) => words.push(crate::rich::words(&rich.spans)),
                    _ => {}
                }
            }
        }
        words.join(" ")
    }

    /// What the field at `index` says while it is empty: the words of the first text inside it
    /// (`div().text_field(id).child(text("Filter by name…"))`). The page does not draw them; the
    /// host's field does.
    fn hint_of(&self, field: usize) -> Option<&str> {
        self.nodes
            .iter()
            .enumerate()
            .skip(field + 1)
            .filter(|(index, _)| self.is_inside(*index, field) && !self.lifted_from(*index, field))
            .find_map(|(_, node)| match &node.content {
                Content::Text(line) => Some(line.text.as_str()),
                _ => None,
            })
    }

    /// Whether the element at `index`, inside the one at `outer`, stands in a zone of it: the
    /// page's own, said apart.
    fn in_zone_of(&self, index: usize, outer: usize) -> bool {
        let mut at = Some(index);
        while let Some(here) = at.filter(|here| *here != outer) {
            let Some(node) = self.nodes.get(here) else {
                return false;
            };
            if node.meta.zone.is_some() {
                return true;
            }
            at = node.parent;
        }
        false
    }

    /// Whether the element at `index`, inside the one at `outer`, is in an overlay written inside
    /// it (and so stands apart from it).
    fn lifted_from(&self, index: usize, outer: usize) -> bool {
        let mut at = Some(index);
        while let Some(here) = at.filter(|here| *here != outer) {
            let Some(node) = self.nodes.get(here) else {
                return false;
            };
            // An overlay, and what stands in an editor's zone, is not the field's or the editor's
            // own (not its hint).
            if node.overlay || node.meta.zone.is_some() {
                return true;
            }
            at = node.parent;
        }
        false
    }

    /// Whether the element at `index` is inside (or is) the one at `outer`.
    pub(crate) fn is_inside(&self, index: usize, outer: usize) -> bool {
        let mut at = Some(index);
        while let Some(here) = at {
            if here == outer {
                return true;
            }
            at = self.nodes.get(here).and_then(|node| node.parent);
        }
        false
    }

    /// Whether the element at `index` is in the room of a text field or an editor of the host's,
    /// which the host draws over: what is there is the host's, not the page's.
    pub(crate) fn in_text_field(&self, index: usize) -> bool {
        let mut at = Some(index);
        while let Some(here) = at {
            let Some(node) = self.nodes.get(here) else {
                return false;
            };
            if (node.meta.field.is_some() || matches!(node.content, Content::Editor(_)))
                && node.meta.id.is_some()
            {
                return true;
            }
            // An overlay is drawn over the page, not in the room it is written in; what stands in an
            // editor's zone is the page's too.
            if node.overlay || node.meta.zone.is_some() {
                return false;
            }
            at = node.parent;
        }
        false
    }

    /// `id` and the named elements that hold it, innermost first: where a key goes, from the
    /// element the keyboard is on out to the boxes around it.
    pub fn path_of(&self, id: Id) -> Vec<Id> {
        let mut path = Vec::new();
        let mut at = self.nodes.iter().position(|node| node.meta.id == Some(id));
        while let Some(index) = at {
            let Some(node) = self.nodes.get(index) else {
                break;
            };
            if let Some(named) = node.meta.id {
                path.push(named);
            }
            at = node.parent;
        }
        path
    }
}

/// What a page asks of itself laid out: where things stand, what is under the pointer, how far
/// a box can scroll. [`Laid`] answers it, and so does anything that can reach one — a page kept
/// elsewhere than the host that laid it out (a module in a sandbox, asking across the border)
/// is written against this and not against [`Laid`].
pub trait Queries {
    /// The box of the element named `id`, points.
    fn bounds(&self, id: Id) -> Option<Rect>;
    /// The named elements whose visible part holds `at`, innermost first.
    fn ids_at(&self, at: Point) -> Vec<Id>;
    /// The element under `at` that answers the pointer: the topmost.
    fn hit(&self, at: Point) -> Option<Id>;
    /// How large the content of the scrolling box named `id` is and how large the box is.
    fn scroll_extent(&self, id: Id) -> Option<Extent>;
    /// The elements the keyboard can be on, in the order they are written.
    fn focus_order(&self) -> Vec<Id>;
    /// `id` and the named elements that hold it, innermost first.
    fn path_of(&self, id: Id) -> Vec<Id>;
    /// The element under `at` that can be picked up and moved: the topmost.
    fn drag_source(&self, at: Point) -> Option<Id>;
    /// The element under `at` that what is dragged can be put down on: the topmost.
    fn drop_target(&self, at: Point) -> Option<Id>;

    // The text of the page's editors ([`crate::Element::editor`]): what the host posted of each,
    // of the version the last [`crate::Event::Edit`] said. A page that lives in the host that
    // shows it reads its editors there, and these say none.

    /// The version of the text of the editor named `editor` that is read.
    fn editor_version(&self, _editor: Id) -> Option<u64> {
        None
    }
    /// How many bytes it has.
    fn editor_length(&self, _editor: Id) -> Option<usize> {
        None
    }
    /// How many lines it has.
    fn editor_lines(&self, _editor: Id) -> Option<usize> {
        None
    }
    /// The bytes `from..to`: none for a range it has not, or of more than a query answers with
    /// ([`crate::edit::limits::REPLY_TEXT_BYTES`]).
    fn editor_text(&self, _editor: Id, _from: usize, _to: usize) -> Option<String> {
        None
    }
    /// Where line `line` starts.
    fn line_start(&self, _editor: Id, _line: usize) -> Option<usize> {
        None
    }
    /// The line the place `at` is on.
    fn line_of(&self, _editor: Id, _at: usize) -> Option<usize> {
        None
    }
    /// The word at the place `at` (or the run of marks or of spaces), by the rule a double click
    /// has: its range.
    fn word_at(&self, _editor: Id, _at: usize) -> Option<(usize, usize)> {
        None
    }
}

impl Queries for Laid {
    fn bounds(&self, id: Id) -> Option<Rect> {
        Laid::bounds(self, id)
    }
    fn ids_at(&self, at: Point) -> Vec<Id> {
        Laid::ids_at(self, at)
    }
    fn hit(&self, at: Point) -> Option<Id> {
        Laid::hit(self, at)
    }
    fn scroll_extent(&self, id: Id) -> Option<Extent> {
        Laid::scroll_extent(self, id)
    }
    fn focus_order(&self) -> Vec<Id> {
        Laid::focus_order(self)
    }
    fn path_of(&self, id: Id) -> Vec<Id> {
        Laid::path_of(self, id)
    }
    fn drag_source(&self, at: Point) -> Option<Id> {
        Laid::drag_source(self, at)
    }
    fn drop_target(&self, at: Point) -> Option<Id> {
        Laid::drop_target(self, at)
    }
}

/// What a drag out of the view picks up ([`Laid::carry_at`]).
#[derive(Clone, Debug, PartialEq)]
pub struct Carrying {
    /// The element that carries.
    pub id: Id,
    /// What it carries.
    pub carry: Carry,
    /// Its box on the page, points: the host draws what the person holds from it.
    pub rect: Rect,
    /// It is also the page's own to drag ([`crate::Element::draggable`]): the page's drag while
    /// the pointer is in the view.
    pub draggable: bool,
}

/// The size of what a scrolling box holds against the box's own, and how far it is scrolled
/// across and down (within its reach), points.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Extent {
    pub content: Size,
    pub view: Size,
    pub offset: Point,
    /// How many times the size the page gave it the content is at (1 for a box that does not
    /// zoom, and until it is zoomed).
    pub zoom: f32,
    /// For the room of an editor: how tall one of its rows is, points, as it is laid out now; none
    /// for any other box, and for an editor until it has been laid out.
    pub row: Option<f32>,
}

impl Extent {
    /// The furthest the content can be scrolled down: 0 when it fits.
    pub fn max_offset(self) -> f32 {
        (self.content.h - self.view.h).max(0.0)
    }

    /// The furthest it can be scrolled across: 0 when it fits.
    pub fn max_offset_x(self) -> f32 {
        (self.content.w - self.view.w).max(0.0)
    }
}

/// What an element that is said for its words lets be said apart from it ([`Laid::accessible`]).
#[derive(Clone, Copy, PartialEq, Eq)]
enum Apart {
    Nothing,
    Controls,
    All,
}

/// The boxes of an element that holds a field, an editor or a browser inside its border box (the
/// element's `rect`), pixels: the padding box (the box less the border, where a field of lines or an
/// editor cuts and scrolls) and the content box (the padding box less the padding, where a field
/// starts its text and a browser stands). The one place that says where the border and the padding are
/// in the box; each box is inside the one before, and empty where what is taken off it is more than
/// there is.
fn inner_boxes(node: &Node) -> (Rect, Rect) {
    (node.padding_box(), node.content_box())
}

/// `rect` less `[left, above, right, below]`, and no more of it than there is. (`max` and `min`, not
/// `clamp`: this is asked of every field on every frame, and `clamp` panics where a bound is not a
/// number.)
fn less(rect: Rect, [left, above, right, below]: [f32; 4]) -> Rect {
    let (w, h) = (rect.w.max(0.0), rect.h.max(0.0));
    let left = left.max(0.0).min(w);
    let right = right.max(0.0).min(w - left);
    let above = above.max(0.0).min(h);
    let below = below.max(0.0).min(h - above);
    Rect::new(
        rect.x + left,
        rect.y + above,
        w - left - right,
        h - above - below,
    )
}

/// `rect` in points, from pixels at `scale`.
fn scaled(rect: Rect, scale: f32) -> Rect {
    Rect::new(
        rect.x / scale,
        rect.y / scale,
        rect.w / scale,
        rect.h / scale,
    )
}

/// Whether the flag at `index` is set (one that is not there is not).
fn on(flags: &[bool], index: usize) -> bool {
    flags.get(index).copied().unwrap_or(false)
}

/// Whether an element of this role that has no label and no words inside it is said by its tip: the
/// ones a person presses, and nothing that only shows (a heading, a picture, a progress).
fn named_by_tip(role: AccessibleRole) -> bool {
    matches!(
        role,
        AccessibleRole::Button
            | AccessibleRole::Link
            | AccessibleRole::Checkbox
            | AccessibleRole::Switch
            | AccessibleRole::Radio
            | AccessibleRole::Tab
            | AccessibleRole::MenuItem
    )
}

/// Whether an element of this role is one a person works on, so one that is read apart from the
/// element around it: the ones that are named by a tip, a slider, and a field, an editor, a browser.
fn works_on(role: AccessibleRole) -> bool {
    named_by_tip(role)
        || matches!(
            role,
            AccessibleRole::Slider
                | AccessibleRole::Field(_)
                | AccessibleRole::Editor
                | AccessibleRole::Browser
        )
}

/// The roles that hold a content, as a dialog, a group, a list, a table, a tree or a row of tabs does: with
/// a label, such an element is a group whatever is in it.
fn holds_content(role: AccessibleRole) -> bool {
    matches!(
        role,
        AccessibleRole::Dialog
            | AccessibleRole::AlertDialog
            | AccessibleRole::Group
            | AccessibleRole::List
            | AccessibleRole::ListBox
            | AccessibleRole::Table
            | AccessibleRole::Tree
            | AccessibleRole::TabList
    )
}

/// What a label says by its parts: the words of the whole of it, and of each part set off by a comma,
/// a colon or a semicolon.
fn label_parts(label: &str) -> Vec<Vec<String>> {
    let mut parts = vec![word_parts(label)];
    // A comma or a colon between two digits is a number's or a time's ("1,024", "10:30").
    let chars: Vec<char> = label.chars().collect();
    let mut part = String::new();
    for (at, c) in chars.iter().enumerate() {
        let between_digits = at > 0
            && chars.get(at - 1).is_some_and(char::is_ascii_digit)
            && chars.get(at + 1).is_some_and(char::is_ascii_digit);
        if matches!(c, ',' | ':' | ';') && !between_digits {
            parts.push(word_parts(&part));
            part.clear();
        } else {
            part.push(*c);
        }
    }
    parts.push(word_parts(&part));
    parts.retain(|part| !part.is_empty());
    parts
}

/// The words of a text, lowercase, with the spacing and the marks between them gone: what two texts
/// that say alike have the same.
fn word_parts(text: &str) -> Vec<String> {
    text.split(|c: char| !c.is_alphanumeric())
        .filter(|part| !part.is_empty())
        .map(str::to_lowercase)
        .collect()
}

/// What an element is to a screen reader ([`Laid::accessible`], [`crate::Element::role`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AccessibleRole {
    /// It answers the pointer: pressing it does what it says.
    Button,
    /// A text field of the host's, of its kind.
    Field(FieldKind),
    /// An editor of text of the host's ([`crate::Element::editor`]).
    Editor,
    /// A browser of the host's ([`crate::Element::browser`]): its label and its title are what a
    /// screen reader says of it, the page inside is the engine's.
    Browser,
    /// Words to read.
    Text,
    /// It goes somewhere: a link of a text, or an element that is one.
    Link,
    /// It is checked or not ([`crate::Element::checked`]).
    Checkbox,
    /// It is on or off ([`crate::Element::checked`]): a switch, or a button that stays down.
    Switch,
    /// One of a set of which one is chosen ([`crate::Element::checked`]).
    Radio,
    /// A tab of a set of them; the one in front is [`crate::Element::selected`].
    Tab,
    /// An entry of a menu or a list that is picked from.
    MenuItem,
    /// The title of what follows, of a level from 1 (the page's title) down.
    Heading(u8),
    /// A picture, said by its label.
    Image,
    /// How far something has come ([`crate::Element::value`]).
    Progress,
    /// A value that is set by moving something along a line ([`crate::Element::value`]).
    Slider,
    /// It answers the pointer or holds words, and is no control to a person who reads by ear: it is
    /// not read, and what is inside it is (a scrim that closes a dialog, a card that takes the
    /// click).
    None,
    /// A window over the page that asks something of the person, or tells them something, before
    /// the page goes on.
    Dialog,
    /// A dialog that tells of something that needs an answer at once.
    AlertDialog,
    /// What belongs together, with a name: what is inside it is its children.
    Group,
    /// Items one after the other (a list that is not picked from).
    List,
    /// An item of such a list.
    ListItem,
    /// A list that is picked from.
    ListBox,
    /// An item of a list that is picked from: the one chosen is [`crate::Element::selected`].
    ListOption,
    /// Rows and columns of cells, with the size of the whole ([`crate::Element::table_size`]).
    Table,
    /// A row of a table.
    Row,
    /// A cell of a row.
    Cell,
    /// The head of a column; how it sorts the table is [`crate::Element::sorted`].
    ColumnHeader,
    /// A list of which some items open into more of them.
    Tree,
    /// An item of a tree, of a level ([`crate::Element::level`]).
    TreeItem,
    /// The row of tabs of a set of them.
    TabList,
    /// A part of the page that says how things stand, and changes: a screen reader tells of the
    /// change without moving the person.
    Status,
    /// A message of the same kind that cannot wait.
    Alert,
}

/// What a screen reader says of an element besides its role, name and state: what it does, the
/// keys that do it, what the page calls it, and what else can be done with it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Detail {
    /// What the element is for: what the page said ([`crate::Element::description`]), else its tip
    /// where that says more than its name does.
    pub description: Option<String>,
    /// The keys that do what it does, as its tip writes them.
    pub keys: Option<String>,
    /// What the page calls the kind of element it is ([`crate::Element::role_description`]).
    pub role_description: Option<String>,
    /// What else can be done with it: the commands the page defined on this element
    /// ([`crate::Element::command`]), and not on the page's outermost box.
    pub actions: Vec<Action>,
}

/// A command of an element, to be done on it ([`Detail::actions`]).
#[derive(Clone, Debug, PartialEq)]
pub struct Action {
    pub id: Id,
    pub title: String,
    pub enabled: bool,
}

/// One thing a screen reader says of the page ([`Laid::accessible`]).
#[derive(Clone, Debug, PartialEq)]
pub struct Accessible {
    pub role: AccessibleRole,
    /// The element's name, where it has one (a button's is what a press on it names).
    pub id: Option<Id>,
    /// Where it stands, points.
    pub rect: Rect,
    /// What is said.
    pub words: String,
    /// Whether it is checked, chosen, open or of no use, and the value it shows.
    pub state: State,
    /// Whether it answers the pointer: a press on it does something, whatever its role says it is.
    pub pressable: bool,
    /// The item that holds this one, as an index of the list it is in: a dialog, a row, a tab that
    /// has a role and carries controls reads as a group, and what is inside it is its children.
    pub parent: Option<usize>,
    /// What it is for, the keys, the page's name for its kind and its actions.
    pub detail: Detail,
}

/// A text field the host puts over the page ([`Laid::fields`]).
#[derive(Clone, Debug, PartialEq)]
pub struct Field {
    /// Its name: the id of the element that is its room.
    pub id: Id,
    pub kind: FieldKind,
    /// The font its words are set in: the text of its element (the face, the size, the weight and
    /// the italic it says, or the boxes around it do, as a style sheet's `font: inherit` has a field
    /// take them), where nothing says, the terminal's face at [`crate::ZOOM_TEXT`], regular. **Its
    /// size is in pixels**, as [`crate::Measure`]'s are (the page's points times the scale), where
    /// `rect`, `padding_box` and `text` are in points: it is the font the layout asks the host
    /// [`crate::Measure::field_line`] of, and a host that sets the field in points takes
    /// `font.size / scale` of it (the drive's `Field` does so, in the host's points).
    pub font: Font,
    /// Where its room stands, points: all of it is the field's for the pointer.
    pub rect: Rect,
    /// The room less its border, points: the box a field of lines cuts its text at and scrolls it
    /// in. The padding is inside it, and scrolls with the text.
    pub padding_box: Rect,
    /// Where its text stands, points: the padding box less the padding of the element. A field of
    /// lines starts its text at the top of this box and breaks its lines at its width.
    pub text: Rect,
    /// What it says while it is empty: the first text inside its room.
    pub hint: Option<String>,
    /// What it is to a screen reader, where the page said ([`crate::Element::label`]).
    pub label: Option<String>,
    /// Whether something the page draws after it lies over it: a popover, a dialog, a menu. A host
    /// draws its fields above the page, so it does not show one that is covered: its text would
    /// stand over what covers it.
    pub covered: bool,
}

/// An editor the host puts on the page ([`Laid::editors`]).
#[derive(Clone, Debug, PartialEq)]
pub struct EditorRoom {
    /// Its name: the id of the element that is its room.
    pub id: Id,
    pub options: EditorOptions,
    /// Where its room stands, points: the padding box of its element, as a box that scrolls has it.
    pub rect: Rect,
    /// The same, pixels.
    pub pixels: Rect,
    /// The room the element has inside its padding box before its text on each side, pixels: left,
    /// above, right, below. It scrolls with the text.
    pub inset: [f32; 4],
    /// The part of the room that shows, pixels: its box, cut by the boxes around it.
    pub clip: Rect,
    /// It, or a box that holds it, is hidden: it keeps its document and draws nothing.
    pub hidden: bool,
    /// The face its text is in (its size in pixels) and the colour, from the boxes around it.
    pub font: Font,
    pub color: Color,
    /// What it says while its document is empty: its options' hint, or the first text inside it.
    pub hint: Option<String>,
    /// What it is to a screen reader, where the page said ([`crate::Element::label`]).
    pub label: Option<String>,
}

/// A browser the host puts on the page ([`Laid::browsers`]).
#[derive(Clone, Debug, PartialEq)]
pub struct BrowserRoom {
    /// Its name: the id of the element that is its room.
    pub id: Id,
    pub options: BrowserOptions,
    /// Where its room stands, points: the content box of its element, as a replaced element's room
    /// is, the border and the padding around it.
    pub rect: Rect,
    /// The same, pixels.
    pub pixels: Rect,
    /// The part of the room that shows, pixels: its box, cut by the boxes around it.
    pub clip: Rect,
    /// It, or a box that holds it, is hidden: it keeps its page and draws nothing.
    pub hidden: bool,
    /// What it is to a screen reader, where the page said ([`crate::Element::label`]).
    pub label: Option<String>,
}

/// The pieces of a text of many looks with the box each takes on the page, pixels, in order: the
/// lines one under the other as the lines of a text that wraps are (one in the middle of its box),
/// each where its element's alignment puts it.
pub(crate) fn rich_boxes<'a>(node: &Node, rich: &'a Rich) -> Vec<(Rect, &'a crate::rich::Piece)> {
    let room = node.content_box();
    let top = room.y + lines_top(room.h, rich.line_height, rich.lines.len(), rich.base.wrap);
    let mut out = Vec::new();
    for (index, line) in rich.lines.iter().enumerate() {
        // A line that thins out where its box ends starts at the start of it, whatever its align: it
        // is its end that is cut (as a line of one look is, `paint::place_text`).
        let fading =
            rich.base.truncate == Truncate::Fade && !rich.base.wrap && line.width > room.w + 1.0;
        let align = if fading {
            Align::Start
        } else {
            rich.base.align
        };
        let x = match align {
            Align::Start => room.x,
            Align::Center => room.x + (room.w - line.width) / 2.0,
            Align::End => room.right() - line.width,
        };
        #[allow(clippy::cast_precision_loss)]
        let y = top + rich.line_height * index as f32;
        for piece in &line.pieces {
            out.push((
                Rect::new(x + piece.x, y, piece.width, rich.line_height),
                piece,
            ));
        }
    }
    out
}
