//! What a laid-out page draws, as a flat list in painter's order: later items cover earlier
//! ones. Everything is in **pixels** of the page, top-left origin, and colours are still
//! what the page said ([`Color`]): the host resolves them in the pane's theme and turns the items
//! into whatever its renderer draws.

use crate::element::Fit;
use crate::layout::{Content, Laid, Node, Placed, Rich, TextLine, rich_boxes};
use crate::style::{Border, Gradient, Shadow, Truncate};
use crate::text::{lines_top, wrap_lines};
use crate::{Align, Clip, Color, Font, Id, Measure, Path, Point, Rect, Size};

/// A box: an optional fill, a fill that runs from one colour to another over it, a border (drawn
/// inside, over the fills) and a soft shadow (never under the box), cut at `clip`. `radii` are
/// top-left, top-right, bottom-right, bottom-left.
#[derive(Clone, Debug, PartialEq)]
pub struct Quad {
    pub rect: Rect,
    pub radii: [f32; 4],
    pub fill: Option<Color>,
    /// From `from` to `to` along a line at `angle` degrees through the middle of the box, long
    /// enough that its ends are the box's corners, as a style sheet's `linear-gradient`.
    pub gradient: Option<Gradient>,
    pub border: Option<Border>,
    pub shadow: Option<Shadow>,
    pub clip: Clip,
}

/// One line of text: `origin` is the top-left of its line box. Already cut to fit its box
/// (ending in "…" where it did not) — what the host shapes is what to draw.
///
/// `grounds` is what the line is read against: the fills under it, **nearest first** — its own
/// box's, then each box that holds it, outward — up to and including the first that is
/// opaque ([`Color::is_opaque`]), or all of them where none is. Where the last of them is
/// translucent, or there is none, the page's background is under it (the host knows it:
/// `Role::Background` in its theme). They are what the page said, unresolved: a host that keeps
/// text readable resolves them, lays them over each other from the last to the first, and
/// holds `color` to its lowest contrast against that. A fill the line does not stand on (the
/// box that holds it ends before the line does) is still named; the engine does not
/// intersect boxes.
///
/// `color` is the words' own, its opacity included; `opacity` is how much of the words shows:
/// that of their element and the boxes that hold it (`opacity`, and what a motion fades). A host
/// that holds `color` to its contrast lays `opacity` over what it holds, so that words fade with
/// their box all the way, as its fill does, and a page can make them fainter than the floor.
#[derive(Clone, Debug, PartialEq)]
pub struct Run {
    pub origin: Point,
    pub text: String,
    pub font: Font,
    pub color: Color,
    pub opacity: f32,
    pub grounds: Vec<Color>,
    pub clip: Clip,
    /// A line under the words, which the host draws where its font puts one, in `color`.
    pub underline: bool,
    /// A line through the words, likewise.
    pub strike: bool,
}

/// An image: the file of the view's bundle at `src`, drawn into `rect`, the part of it `crop` says.
///
/// The host asks for the pixels of the image by its path and the size it is drawn at
/// ([`Picture::full`]), and draws them as a textured, rounded rectangle: `crop` is what the
/// rectangle shows of the image, `tint` and `opacity` how it is coloured, `radii` how it is
/// rounded. It is cut at `clip`. A box whose image the host did not know when the page was laid
/// out (it was still being decoded, or it is not an image) has a quad if it has a fill and no
/// picture, and so has one whose image is all outside its clip (a page of a long document scrolled
/// out of its box): what a host asks the pixels of is what is seen, and what is not seen holds no
/// room of the images the view may hold.
#[derive(Clone, Debug, PartialEq)]
pub struct Picture {
    /// The path of the image in the view's bundle.
    pub src: String,
    /// The page of the file that is drawn, from 1 (1 for an image that has no pages).
    pub page: u32,
    /// Where the image is drawn, pixels: the box it is in for `cover`; for `contain` the part of
    /// the box the whole image takes, centred.
    pub rect: Rect,
    /// What `rect` shows of the image, as shares of it: `(0, 0, 1, 1)` is all of it, and `cover`
    /// is the middle of it where the proportions of the box are not its own.
    pub crop: Rect,
    /// What of the **whole** image is inside `clip` (and so is seen), as shares of it like `crop`:
    /// the part of `crop` that `rect` shows where it is not cut off. A host that rasterises a
    /// picture (a page of a PDF, an SVG) draws this part and not the rest, so that what it holds is
    /// what is seen and not the size of a long page; `crop` where the picture turns.
    pub shown: Rect,
    /// Where there is one, the image is a shape and this is its colour (unresolved: the host
    /// resolves it in the pane's theme, as it does any colour): every pixel of the image is this
    /// colour with the image's opacity at that pixel.
    pub tint: Option<Color>,
    /// How much of the image shows, `0.0..=1.0`, on top of its own opacity and the tint's: the
    /// opacity of its element and the boxes that hold it.
    pub opacity: f32,
    /// The corners of `rect`, pixels: top-left, top-right, bottom-right, bottom-left. The corners
    /// the element asked for, taken in where the room that is drawn is smaller than its box.
    pub radii: [f32; 4],
    pub clip: Clip,
    /// How far it is turned, degrees clockwise about the middle of `rect`: the host draws it
    /// turned so (a spinner's, [`crate::Motion::spin`]), cut at `clip` as it is. 0 for one that is
    /// not.
    pub turn: f32,
}

impl Picture {
    /// The size in pixels the **whole** image comes to when it is drawn as `rect` and `crop` say
    /// (for `cover`, more than `rect`): what a host rasterises a vector image at, and rounds up
    /// to whole pixels. The image is never smaller than a pixel.
    pub fn full(&self) -> Size {
        Size::new(
            (self.rect.w / self.crop.w.max(f32::EPSILON)).max(1.0),
            (self.rect.h / self.crop.h.max(f32::EPSILON)).max(1.0),
        )
    }
}

/// Paths to draw in a box: what a canvas has ([`crate::canvas`]). The paths are in **points** of
/// the box, from its top-left corner; `rect` is the box on the page, pixels, and `scale` the pixels
/// to a point, so a host draws a path's point `(x, y)` at `(rect.x + x * scale, rect.y + y * scale)`
/// and a line `width` points wide `width * scale` pixels wide. The colours are unresolved, with the
/// element's opacity on them. The sandbox crate turns a figure into pixels for every host
/// (`pencere_sandbox::figure`).
#[derive(Clone, Debug, PartialEq)]
pub struct Figure {
    pub rect: Rect,
    pub scale: f32,
    pub paths: Vec<Path>,
    pub clip: Clip,
}

/// Where an editor of the host's is drawn ([`crate::Element::editor`]): the host puts what its editor
/// draws (its lines, carets, selections, gutter) in this place of the list, over the room's fill
/// and border and under what covers it (the overlays, the bars of the boxes that scroll).
#[derive(Clone, Debug, PartialEq)]
pub struct EditorSlot {
    pub id: Id,
    /// The border box of its element, pixels.
    pub rect: Rect,
    /// The room less the border: where the editor draws and cuts, and from the corner of which it
    /// counts its places (pixels).
    pub padding_box: Rect,
    /// The padding box less the padding of its element, pixels: where its text starts, with the
    /// editor's own padding before it.
    pub content: Rect,
    /// What of the padding box is seen: nothing is drawn outside it.
    pub clip: Clip,
    /// How far the room is scrolled, across and down, pixels.
    pub scroll: Point,
    /// How much of what is drawn shows: the opacity of the room and the boxes that hold it.
    pub opacity: f32,
    /// What its text is read against, nearest first, as a line of text's ([`Run::grounds`]).
    pub grounds: Vec<Color>,
}

/// Where a browser of the host's is drawn ([`crate::Element::browser`]): the host puts what its
/// engine draws in this place of the list, over the room's fill and border and under what covers it
/// (what the page drew inside the room, the overlays, the bars of the boxes that scroll).
#[derive(Clone, Debug, PartialEq)]
pub struct BrowserSlot {
    pub id: Id,
    /// The border box of its element, pixels.
    pub rect: Rect,
    /// The room less the border, pixels.
    pub padding_box: Rect,
    /// The padding box less the padding of its element, pixels: the browser's room.
    pub content: Rect,
    /// What of the room is seen: nothing is drawn outside it.
    pub clip: Clip,
    /// How much of what is drawn shows: the opacity of the room and the boxes that hold it.
    pub opacity: f32,
}

/// One thing the page draws.
#[derive(Clone, Debug, PartialEq)]
pub enum Paint {
    Quad(Quad),
    Text(Run),
    Image(Picture),
    Figure(Figure),
    /// The place of an editor: the host draws its editor there.
    Editor(EditorSlot),
    /// The place of a browser: the host draws its engine's page there.
    Browser(BrowserSlot),
}

/// A page's draw list.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct DrawList {
    pub items: Vec<Paint>,
}

/// How much of a sparkline's colour the area under it is.
const SPARK_AREA: f32 = 0.18;
/// A sparkline holds this many samples across its width: older ones are cut, a shorter
/// history leaves the left of the box empty.
const SPARK_SLOTS: usize = 30;

/// Where something drawn after a box and what is inside it goes among the rest: after the node at
/// `end` (where the content of the box ends, or the layer it is in), farther in boxes first, and the
/// bars of a box before its ring.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct After {
    end: usize,
    inner: std::cmp::Reverse<usize>,
    ring: bool,
}

impl After {
    fn new(end: usize, index: usize, ring: bool) -> Self {
        Self {
            end,
            inner: std::cmp::Reverse(index),
            ring,
        }
    }
}

/// The ring of a box that has an outline and shows: a border and nothing else, whose inner edge
/// stands `offset` out from the box's edge, with the corners of the box taken out by as much as the
/// ring reaches (a box with square corners has a square ring), cut by the boxes around the box.
fn ring_of(node: &Node) -> Option<Quad> {
    let outline = node.outline?;
    if node.hidden || node.rect.w <= 0.0 || node.rect.h <= 0.0 || node.opacity <= 0.0 {
        return None;
    }
    let color = outline.color.faded(node.opacity);
    if color.alpha <= 0.0 {
        return None;
    }
    let reach = outline.offset + outline.width;
    let rect = Rect::new(
        node.rect.x - reach,
        node.rect.y - reach,
        node.rect.w + 2.0 * reach,
        node.rect.h + 2.0 * reach,
    );
    if rect.w <= 0.0 || rect.h <= 0.0 {
        return None;
    }
    Some(Quad {
        rect,
        radii: node.radii.map(|radius| {
            if radius > 0.0 {
                (radius + reach).max(0.0)
            } else {
                0.0
            }
        }),
        fill: None,
        gradient: None,
        border: Some(Border {
            width: outline.width.min(rect.w / 2.0).min(rect.h / 2.0),
            color,
        }),
        shadow: None,
        clip: node.clip,
    })
}

impl Laid {
    /// The page's draw list. `measure` is asked again for a line that has to be cut to fit.
    pub fn paint(&self, measure: &mut dyn Measure) -> DrawList {
        let mut list = DrawList::default();
        // The bars of a box that scrolls go after what is inside it: by where that ends. The ring of a
        // box that has one goes at the end of its layer (the page, or the overlay it is in), as a style
        // sheet's outline is drawn at the end of its stacking context, over the boxes that follow its
        // own. Where several end together the box farther in goes first, and a box's bars before its
        // ring.
        let mut bars: Vec<(After, Vec<Quad>)> = self
            .bars
            .iter()
            .map(|(index, quads)| {
                (
                    After::new(self.subtree_end(*index), *index, false),
                    quads.clone(),
                )
            })
            .collect();
        for (index, node) in self.nodes.iter().enumerate() {
            if let Some(ring) = ring_of(node) {
                bars.push((After::new(self.layer_end(index), index, true), vec![ring]));
            }
        }
        bars.sort_by(|(a, _), (b, _)| b.cmp(a));
        // A browser is drawn in one room: the first of its name, the one `Laid::browsers` holds.
        let mut browsers = std::collections::HashSet::new();
        for (index, node) in self.nodes.iter().enumerate() {
            while let Some((_, quads)) = bars.pop_if(|(after, _)| after.end <= index) {
                list.items.extend(quads.into_iter().map(Paint::Quad));
            }
            if node.hidden || node.rect.w <= 0.0 || node.rect.h <= 0.0 {
                continue;
            }
            // An element that does not show at all draws nothing (and what is inside it shows no
            // more than it does).
            let opacity = node.opacity;
            if opacity <= 0.0 {
                continue;
            }
            let faded = |color: Color| color.faded(opacity);
            if node.fill.is_some()
                || node.gradient.is_some()
                || node.border.is_some()
                || node.shadow.is_some()
            {
                list.items.push(Paint::Quad(Quad {
                    rect: node.rect,
                    radii: node.radii,
                    fill: node.fill.map(faded),
                    gradient: node.gradient.map(|gradient| Gradient {
                        from: faded(gradient.from),
                        to: faded(gradient.to),
                        ..gradient
                    }),
                    border: node.border.map(|border| Border {
                        color: faded(border.color),
                        ..border
                    }),
                    shadow: node.shadow.map(|shadow| Shadow {
                        color: faded(shadow.color),
                        ..shadow
                    }),
                    clip: node.clip,
                }));
            }
            match &node.content {
                Content::None => {}
                Content::Editor(_) => {
                    if let Some(id) = node.meta.id {
                        // An editor is cut at its padding box with the corners of its own box (less its
                        // border), as a box that clips cuts what is in it: its words, the ground of its
                        // gutter and the line of its caret all go through that cut.
                        list.items.push(Paint::Editor(EditorSlot {
                            id,
                            rect: node.rect,
                            padding_box: node.padding_box(),
                            content: node.content_box(),
                            clip: node.cut(),
                            scroll: Point::new(node.scroll.0, node.scroll.1),
                            opacity,
                            grounds: self.grounds_under(index),
                        }));
                    }
                }
                Content::Browser => {
                    if let Some(id) = node.meta.id
                        && node.meta.browser.is_some()
                        && browsers.insert(id)
                    {
                        let content = node.content_box();
                        list.items.push(Paint::Browser(BrowserSlot {
                            id,
                            rect: node.rect,
                            padding_box: node.padding_box(),
                            content,
                            clip: node.clip.intersect(content),
                            opacity,
                        }));
                    }
                }
                // The words in the room of the host's field are what it says while it is empty:
                // the host's field draws them (`Laid::text_field_hint`).
                Content::Text(_) if self.in_text_field(index) => {}
                Content::Text(line) => {
                    for mut run in place_text(node, line, measure) {
                        run.opacity = opacity;
                        run.grounds = self.grounds_under(index);
                        list.items.push(Paint::Text(run));
                    }
                }
                Content::Rich(_) if self.in_text_field(index) => {}
                Content::Rich(rich) => {
                    let grounds = self.grounds_under(index);
                    paint_rich(&mut list, node, rich, &grounds);
                }
                Content::Image(image) => {
                    if let Some(picture) = place_image(node, image).filter(seen) {
                        list.items.push(Paint::Image(picture));
                    }
                }
                Content::Canvas(paths) => {
                    if !paths.is_empty() {
                        // A canvas that spins is turned here, about its middle in its own points:
                        // the one rasteriser draws it, and a host draws nothing new for it.
                        let scale = self.scale.max(f32::MIN_POSITIVE);
                        // A canvas drawn larger or smaller has its room grown or shrunk about its
                        // middle, and so is not cut at the box it has.
                        let rect = grown(node.content_box(), node.scaled);
                        let middle = Point::new(rect.w / scale / 2.0, rect.h / scale / 2.0);
                        list.items.push(Paint::Figure(Figure {
                            rect,
                            scale: self.scale,
                            paths: paths
                                .iter()
                                .map(|path| {
                                    let path = path.faded(opacity);
                                    if node.scaled == 1.0 {
                                        if node.turn == 0.0 {
                                            path
                                        } else {
                                            path.turned(node.turn, middle)
                                        }
                                    } else {
                                        path.posed(node.turn, node.scaled, middle)
                                    }
                                })
                                .collect(),
                            clip: node.clip.intersect(rect),
                        }));
                    }
                }
                Content::Spark(spark) => {
                    let room = node.content_box();
                    let clip = node.clip.intersect(room);
                    paint_spark(
                        &mut list,
                        room,
                        clip,
                        &spark.values,
                        faded(spark.color),
                        spark.peak,
                        self.scale,
                    );
                }
            }
        }
        while let Some((_, quads)) = bars.pop() {
            list.items.extend(quads.into_iter().map(Paint::Quad));
        }
        list
    }

    /// The fills under the element at `index`, nearest first: its own, then those of the boxes
    /// that hold it, until one is opaque (see [`Run::grounds`]); only fills that are drawn.
    fn grounds_under(&self, index: usize) -> Vec<Color> {
        let mut grounds = Vec::new();
        let mut at = Some(index);
        while let Some(node) = at.and_then(|at| self.nodes.get(at)) {
            // A box with no room is not drawn, and so is not a ground.
            let drawn = !node.hidden && node.rect.w > 0.0 && node.rect.h > 0.0;
            // A fill that runs from one colour to another is read as its middle, over the plain
            // fill under it.
            if let Some(gradient) = node.gradient.filter(|_| drawn) {
                let middle = gradient.middle().faded(node.opacity);
                grounds.push(middle);
                if middle.is_opaque() {
                    break;
                }
            }
            if let Some(fill) = node.fill.filter(|_| drawn) {
                let fill = fill.faded(node.opacity);
                grounds.push(fill);
                if fill.is_opaque() {
                    break;
                }
            }
            at = node.parent;
        }
        grounds
    }
}

/// The lines of a text of many looks: for each piece, the ground of its part where it has one and
/// its words, in the look of its part, read against that ground and then `grounds`.
fn paint_rich(list: &mut DrawList, node: &Node, rich: &Rich, grounds: &[Color]) {
    let opacity = node.opacity;
    let clip = match rich.base.truncate {
        Truncate::No => node.clip,
        Truncate::Ellipsis => node.clip.intersect(node.rect),
        Truncate::Fade => {
            // The lines that run past the room thin out at its end, where they are cut.
            let room = node.content_box();
            let past = rich.lines.iter().any(|line| line.width > room.w + 1.0);
            let cut = node.clip.intersect(node.rect);
            if past && !rich.base.wrap {
                cut.faded(
                    room,
                    [
                        0.0,
                        0.0,
                        text_fade(&rich.base.font, rich.base.fade, room.w),
                        0.0,
                    ],
                )
            } else {
                cut
            }
        }
    };
    for (rect, piece) in rich_boxes(node, rich) {
        let Some(look) = rich.looks.get(piece.span) else {
            continue;
        };
        let mut under = grounds.to_vec();
        if let Some(background) = look.background {
            let background = background.faded(opacity);
            list.items.push(Paint::Quad(Quad {
                rect,
                radii: [0.0; 4],
                fill: Some(background),
                gradient: None,
                border: None,
                shadow: None,
                clip,
            }));
            under.insert(0, background);
        }
        if piece.text.trim().is_empty() {
            continue;
        }
        // The parts of a line stand on one baseline: a part that reaches less above it than the
        // part that reaches most is put down by the difference (`layout::rich_line`).
        let drop = rich.drops.get(piece.span).copied().unwrap_or(0.0);
        list.items.push(Paint::Text(Run {
            origin: Point::new(rect.x, rect.y + drop),
            text: piece.text.clone(),
            font: look.font,
            color: look.color,
            opacity,
            grounds: under,
            clip,
            underline: look.underline,
            strike: look.strike,
        }));
    }
}

/// `rect` drawn `scale` times as large about its middle.
fn grown(rect: Rect, scale: f32) -> Rect {
    if scale == 1.0 {
        return rect;
    }
    let (w, h) = (rect.w * scale, rect.h * scale);
    Rect::new(
        rect.x + (rect.w - w) / 2.0,
        rect.y + (rect.h - h) / 2.0,
        w,
        h,
    )
}

/// Whether any of `picture` is inside its clip: the square it sweeps about its middle where it is
/// turned (a spinner's), its rectangle where not.
fn seen(picture: &Picture) -> bool {
    let rect = picture.rect;
    let bounds = if picture.turn == 0.0 {
        rect
    } else {
        let reach = rect.w.hypot(rect.h) / 2.0;
        let (x, y) = (rect.x + rect.w / 2.0, rect.y + rect.h / 2.0);
        Rect::new(x - reach, y - reach, 2.0 * reach, 2.0 * reach)
    };
    let shown = bounds.intersect(picture.clip.rect);
    shown.w > 0.0 && shown.h > 0.0
}

/// The part of the whole image that is inside `clip`: what `rect` shows of it (`crop`) where `rect` is
/// not cut off, as shares of the whole image. A picture that turns sweeps a square about its middle
/// and is seen where that is: all of what it shows.
fn shown_of(rect: Rect, crop: Rect, clip: Rect, turn: f32) -> Rect {
    if turn != 0.0 || rect.w <= 0.0 || rect.h <= 0.0 {
        return crop;
    }
    let seen = rect.intersect(clip);
    if seen.w <= 0.0 || seen.h <= 0.0 {
        return crop;
    }
    Rect::new(
        crop.x + (seen.x - rect.x) / rect.w * crop.w,
        crop.y + (seen.y - rect.y) / rect.h * crop.h,
        seen.w / rect.w * crop.w,
        seen.h / rect.h * crop.h,
    )
}

/// Where an image stands in its box, and what of it shows; nothing for an image the host did not
/// know, or a box with no room left inside its padding and border.
fn place_image(node: &Node, image: &Placed) -> Option<Picture> {
    let natural = image.natural?;
    let [top, right, bottom, left] = image.inset;
    let room = Rect::new(
        node.rect.x + left,
        node.rect.y + top,
        node.rect.w - left - right,
        node.rect.h - top - bottom,
    );
    if room.w <= 0.0 || room.h <= 0.0 {
        return None;
    }
    let (rect, crop) = match image.fit {
        Fit::Contain => {
            let along = (room.w / natural.w).min(room.h / natural.h);
            let (w, h) = (natural.w * along, natural.h * along);
            (
                Rect::new(
                    room.x + (room.w - w) / 2.0,
                    room.y + (room.h - h) / 2.0,
                    w,
                    h,
                ),
                Rect::new(0.0, 0.0, 1.0, 1.0),
            )
        }
        Fit::Cover => {
            let along = (room.w / natural.w).max(room.h / natural.h);
            let (shown_w, shown_h) = (room.w / (natural.w * along), room.h / (natural.h * along));
            (
                room,
                Rect::new(
                    (1.0 - shown_w) / 2.0,
                    (1.0 - shown_h) / 2.0,
                    shown_w,
                    shown_h,
                ),
            )
        }
    };
    // A picture drawn larger or smaller has its rect grown or shrunk about its middle: it is not cut
    // at the box it has, only by what holds that.
    let rect = grown(rect, node.scaled);
    let most = rect.w.min(rect.h) / 2.0;
    let shown = shown_of(rect, crop, node.clip.rect, node.turn);
    Some(Picture {
        src: image.src.clone(),
        page: image.page,
        rect,
        crop,
        shown,
        tint: image.tint,
        opacity: node.opacity,
        radii: node
            .radii
            .map(|radius| (radius * node.scaled).clamp(0.0, most)),
        clip: node.clip,
        turn: node.turn,
    })
}

/// Where a line stands in its box, cut where it does not fit and is allowed to be cut; or, for
/// text that wraps, its lines one under the other, in the middle of the box as one line is.
fn place_text(node: &Node, line: &TextLine, measure: &mut dyn Measure) -> Vec<Run> {
    if line.text.is_empty() {
        return Vec::new();
    }
    let whole = measure.measure(&line.font, &line.text);
    if whole.width <= 0.0 {
        // The host draws no words (no proportional text): nothing to place.
        return Vec::new();
    }
    // The words stand in the room inside the border and the padding.
    let room = node.content_box();
    let box_width = room.w;
    let lines: Vec<(String, f32)> = if line.wrap {
        let mut width = |run: &str| measure.measure(&line.font, run).width;
        wrap_lines(&line.text, node.wraps_at, &mut width)
            .into_iter()
            .map(|text| {
                let width = width(&text);
                (text, width)
            })
            .collect()
    } else if line.truncate == Truncate::Ellipsis && whole.width > box_width + 1.0 {
        match cut(&line.text, &line.font, box_width, measure) {
            Some(cut) => vec![cut],
            None => return Vec::new(),
        }
    } else {
        vec![(line.text.clone(), whole.width)]
    };
    // One line stands in the middle of its box, whatever its height; lines that do not all fit
    // start at the top, so that the first is the one seen. The layout is told where the baseline of
    // the first line is from the same place (`lines_top`).
    let top = room.y + lines_top(room.h, whole.height, lines.len(), line.wrap);
    // A line that thins out where its box ends starts at the start of it, whatever its align: it is
    // its end that is cut.
    let fading = line.truncate == Truncate::Fade && !line.wrap && whole.width > box_width + 1.0;
    let align = if fading { Align::Start } else { line.align };
    // A line that may be cut stays in its box; the rest is the boxes around it.
    let clip = if line.truncate.cuts() {
        let clip = node.clip.intersect(node.rect);
        if fading {
            clip.faded(
                room,
                [0.0, 0.0, text_fade(&line.font, line.fade, box_width), 0.0],
            )
        } else {
            clip
        }
    } else {
        node.clip
    };
    lines
        .into_iter()
        .enumerate()
        .filter(|(_, (text, _))| !text.is_empty())
        .map(|(index, (text, width))| {
            let x = match align {
                Align::Start => room.x,
                Align::Center => room.x + (box_width - width) / 2.0,
                Align::End => room.right() - width,
            };
            #[allow(clippy::cast_precision_loss)]
            let y = top + whole.height * index as f32;
            Run {
                origin: Point::new(x, y),
                text,
                font: line.font,
                color: line.color,
                opacity: 1.0,
                grounds: Vec::new(),
                clip,
                underline: line.underline,
                strike: line.strike,
            }
        })
        .collect()
}

/// How far from the end of its box a line of text that thins out is there in full: what the page
/// says (`fade`, pixels) or two of its letters' widths of its size, and no more than the box is wide.
fn text_fade(font: &Font, fade: Option<f32>, room: f32) -> f32 {
    fade.unwrap_or(font.size * 2.0).min(room.max(0.0))
}

/// The longest start of `text` that fits `budget` pixels with a "…" after it; `None` when not
/// even the "…" fits.
fn cut(text: &str, font: &Font, budget: f32, measure: &mut dyn Measure) -> Option<(String, f32)> {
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
        cut.push(ELLIPSIS);
        cut
    };
    // `fits` characters are known to fit (0: only the ellipsis, checked last), `over` is a
    // count known not to.
    let (mut fits, mut over) = (0_usize, ends.len());
    let mut best: Option<(String, f32)> = None;
    while fits + 1 < over {
        let middle = fits + (over - fits) / 2;
        let candidate = with(middle);
        let width = measure.measure(font, &candidate).width;
        if width <= budget {
            fits = middle;
            best = Some((candidate, width));
        } else {
            over = middle;
        }
    }
    if best.is_none() {
        let candidate = with(0);
        let width = measure.measure(font, &candidate).width;
        if width <= budget {
            best = Some((candidate, width));
        }
    }
    best
}

/// A sparkline in `rect`: the area under the line softly filled and the line a thin stroke on
/// top, in boxes one point wide — the kit draws boxes, and a line read at every point of its
/// width and drawn as a box per point (as tall as the line climbs or falls there) is the line
/// to the eye at a sparkline's size.
fn paint_spark(
    list: &mut DrawList,
    rect: Rect,
    clip: Clip,
    values: &[f32],
    color: Color,
    peak: Option<f32>,
    scale: f32,
) {
    let kept = values
        .get(values.len().saturating_sub(SPARK_SLOTS)..)
        .unwrap_or_default();
    let Some(last) = kept.len().checked_sub(1) else {
        return;
    };
    let peak = peak
        .unwrap_or_else(|| kept.iter().copied().fold(0.0_f32, f32::max).max(1e-9) * 1.15)
        .max(1e-9);
    let offset = (SPARK_SLOTS - kept.len()) as f32;
    let stroke = (1.1 * scale).round().max(1.0);
    let margin = scale.max(1.0);
    let height = (rect.h - 2.0 * margin).max(0.0);
    let y_at = |v: f32| rect.y + margin + height * (1.0 - v.clamp(0.0, peak) / peak);
    // Where the line is `x` pixels from the box's left: between two samples, a straight line;
    // nothing before the first.
    let line_at = |x: f32| -> Option<f32> {
        let at = x / rect.w * (SPARK_SLOTS - 1) as f32 - offset;
        if at < 0.0 {
            return None;
        }
        let at = at.min(last as f32);
        let (i, along) = (at.floor() as usize, at.fract());
        let (Some(&a), Some(&b)) = (kept.get(i), kept.get((i + 1).min(last))) else {
            return None;
        };
        Some(y_at(a + (b - a) * along))
    };
    let solid = |rect: Rect, color: Color| {
        Paint::Quad(Quad {
            rect,
            radii: [0.0; 4],
            fill: Some(color),
            gradient: None,
            border: None,
            shadow: None,
            clip,
        })
    };
    let area = Color {
        alpha: color.alpha * SPARK_AREA,
        ..color
    };
    let step = scale.round().max(1.0);
    let columns = (rect.w / step).floor() as usize;
    for column in 0..columns {
        let x = column as f32 * step;
        let (here, next) = (line_at(x), line_at(x + step));
        let (y0, y1) = match (here, next) {
            (Some(y0), Some(y1)) => (y0, y1),
            (None, Some(y1)) => (y1, y1),
            _ => continue,
        };
        let left = rect.x + x;
        let mid = (y0 + y1) / 2.0;
        let floor = rect.bottom();
        if floor > mid {
            list.items
                .push(solid(Rect::new(left, mid, step, floor - mid), area));
        }
        // The line: the rise or fall across this column, at least a stroke thick.
        let top = y0.min(y1) - stroke / 2.0;
        let bottom = y0.max(y1) + stroke / 2.0;
        list.items
            .push(solid(Rect::new(left, top, step, bottom - top), color));
    }
}
