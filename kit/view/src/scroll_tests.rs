//! The engine's guards for the host's scrolling ([`crate::Scrolls`]): a box moved on the page
//! already laid out is where laying it out scrolled puts it; a gesture stays with the box it
//! started on; a box pulled past its end springs back; what the page asks is done; the bars show,
//! go, are drawn where they belong and can be dragged. The host's measuring is a fixed-width
//! stand-in.

use crate::{
    Bars, Element, Font, Id, Laid, Measure, Metrics, Paint, Phase, Point, Rect, Role, ScrollTo,
    ScrollbarWidth, Scrolled, Scrolls, Size, div, layout, text,
};

struct Fixed;

impl Measure for Fixed {
    fn measure(&mut self, font: &Font, text: &str) -> Metrics {
        Metrics {
            width: text.chars().count() as f32 * font.size * 0.5,
            height: font.size * 1.25,
            ascent: font.size,
        }
    }
}

const LIST: Id = Id::new(1);
const INNER: Id = Id::new(2);
const COVER: Id = Id::new(3);
const BORDERED: Id = Id::new(5);

fn rows(n: u64) -> impl Iterator<Item = Element> {
    (0..n).map(|n| {
        div()
            .h(20.0)
            .no_shrink()
            .press(Id::new(100 + n))
            .child(text("row"))
    })
}

/// A header over a list of 10 rows of 20 points (80 of them shown) on a page of 200 × 100.
fn list() -> Element {
    div()
        .col()
        .size_full()
        .child(div().h(20.0).no_shrink())
        .child(
            div()
                .id(LIST)
                .col()
                .grow(1.0)
                .min_h(0.0)
                .scroll()
                .children(rows(10)),
        )
}

fn lay(root: Element) -> Laid {
    layout(root, Size::new(200.0, 100.0), 1.0, &mut Fixed)
}

/// The page laid out and placed by `scrolls` at `now`.
fn placed(scrolls: &mut Scrolls, root: Element, now: f64) -> Laid {
    let mut root = root;
    scrolls.apply(&mut root);
    let mut laid = lay(root);
    scrolls.place(&mut laid, now, false);
    laid
}

fn ask(id: Id, y: f32, animate: bool) -> ScrollTo {
    ScrollTo {
        id,
        x: None,
        y: Some(y),
        animate,
        zoom: None,
        at: None,
    }
}

fn row_y(laid: &Laid, n: u64) -> f32 {
    laid.bounds(Id::new(100 + n)).map_or(f32::NAN, |r| r.y)
}

const OVER: Point = Point::new(50.0, 60.0);

#[test]
fn a_box_moved_on_the_page_laid_out_is_where_laying_it_out_scrolled_puts_it() {
    // A list that scrolls, with a box that clips and a list that scrolls inside it.
    let page = |outer: f32, inner: f32| {
        div().size(200.0, 100.0).child(
            div()
                .id(LIST)
                .col()
                .size(200.0, 100.0)
                .scroll()
                .scrolled(0.0, outer)
                .child(div().h(30.0).no_shrink().child(text("head")))
                .child(
                    div().h(25.0).no_shrink().clip().child(
                        div()
                            .h(50.0)
                            .no_shrink()
                            .bg(Role::Accent)
                            .child(text("cut")),
                    ),
                )
                .child(
                    div()
                        .id(INNER)
                        .col()
                        .h(40.0)
                        .no_shrink()
                        .scroll()
                        .scrolled(0.0, inner)
                        .children(rows(6)),
                )
                .children(rows(8)),
        )
    };
    let laid_scrolled = lay(page(35.0, 12.0));
    let mut moved = lay(page(0.0, 0.0));
    let mut scrolls = Scrolls::new();
    scrolls.set_bars(Bars::Hidden);
    scrolls.ask(ask(LIST, 35.0, false));
    scrolls.ask(ask(INNER, 12.0, false));
    scrolls.place(&mut moved, 0.0, false);
    assert_eq!(
        moved.nodes, laid_scrolled.nodes,
        "every box, and what each lets be drawn"
    );
    assert_eq!(moved.paint(&mut Fixed), laid_scrolled.paint(&mut Fixed));
    assert_eq!(moved.scroll_extent(LIST).map(|e| e.offset.y), Some(35.0));
}

#[test]
fn the_page_is_told_where_its_boxes_went_once() {
    let mut scrolls = Scrolls::new();
    let laid = placed(&mut scrolls, list(), 0.0);
    assert!(
        scrolls
            .wheel(&laid, OVER, 0.0, 30.0, Phase::Wheel, 0.0)
            .took
    );
    assert!(
        scrolls
            .wheel(&laid, OVER, 0.0, 10.0, Phase::Wheel, 0.0)
            .took
    );
    assert_eq!(
        scrolls.take_moved(),
        vec![Scrolled::at(LIST, Point::new(0.0, 40.0))]
    );
    assert!(scrolls.take_moved().is_empty());
    // The rows are moved on the page already laid out, and the page asks of it where they are.
    let mut laid = laid;
    scrolls.place(&mut laid, 0.0, false);
    assert_eq!(row_y(&laid, 2), 20.0 + 40.0 - 40.0);
    assert_eq!(laid.hit(Point::new(5.0, 25.0)), Some(Id::new(102)));
}

/// A list of four rows of 20 in a box of 40, inside a list of the page.
fn nested() -> Element {
    div().col().size_full().child(
        div()
            .id(LIST)
            .col()
            .size(200.0, 100.0)
            .scroll()
            .child(
                div()
                    .id(INNER)
                    .col()
                    .h(40.0)
                    .no_shrink()
                    .scroll()
                    .children(rows(4)),
            )
            .children(rows(8)),
    )
}

#[test]
fn a_gesture_stays_with_the_box_it_started_on_and_the_next_one_goes_on() {
    let mut scrolls = Scrolls::new();
    let laid = placed(&mut scrolls, nested(), 0.0);
    let over_inner = Point::new(50.0, 10.0);
    assert!(
        scrolls
            .wheel(&laid, over_inner, 0.0, 0.0, Phase::Begin, 0.0)
            .took
    );
    assert!(
        scrolls
            .wheel(&laid, over_inner, 0.0, 30.0, Phase::Move, 0.0)
            .took
    );
    assert!(
        scrolls
            .wheel(&laid, over_inner, 0.0, 30.0, Phase::Move, 0.0)
            .took
    );
    assert_eq!(scrolls.offset(INNER).y, 40.0, "the inner list at its end");
    assert_eq!(
        scrolls.offset(LIST).y,
        0.0,
        "and the gesture did not go on to the outer one"
    );
    scrolls.wheel(&laid, over_inner, 0.0, 0.0, Phase::Lift, 0.0);
    // A new gesture down over the inner list, which cannot go further: the outer one moves.
    assert!(
        scrolls
            .wheel(&laid, over_inner, 0.0, 0.0, Phase::Begin, 1.0)
            .took
    );
    assert!(
        scrolls
            .wheel(&laid, over_inner, 0.0, 30.0, Phase::Move, 1.0)
            .took
    );
    assert_eq!(scrolls.offset(LIST).y, 30.0);
    assert_eq!(scrolls.offset(INNER).y, 40.0);
}

#[test]
fn a_box_pulled_past_its_end_springs_back_when_the_fingers_leave() {
    let mut scrolls = Scrolls::new();
    scrolls.set_elastic(true);
    let mut laid = placed(&mut scrolls, list(), 0.0);
    scrolls.wheel(&laid, OVER, 0.0, 0.0, Phase::Begin, 0.0);
    assert!(
        scrolls
            .wheel(&laid, OVER, 0.0, -100.0, Phase::Move, 0.0)
            .took
    );
    assert_eq!(scrolls.offset(LIST).y, 0.0, "still at the start");
    scrolls.place(&mut laid, 0.0, false);
    let pulled = row_y(&laid, 0) - 20.0;
    assert!(
        pulled > 10.0 && pulled < 80.0,
        "drawn down, less than the fingers went: {pulled}"
    );
    assert!(
        scrolls.take_moved().is_empty(),
        "the page is not told of a pull"
    );
    scrolls.wheel(&laid, OVER, 0.0, 0.0, Phase::Lift, 0.0);
    assert!(scrolls.moving(0.0));
    scrolls.place(&mut laid, 0.1, false);
    let coming = row_y(&laid, 0) - 20.0;
    assert!(coming > 0.0 && coming < pulled, "on its way back: {coming}");
    scrolls.place(&mut laid, 1.0, false);
    assert_eq!(row_y(&laid, 0), 20.0, "back at the start");
    assert!(!scrolls.moving(1.0) || scrolls.wake_at(1.0).is_some());
}

#[test]
fn momentum_that_runs_into_an_end_bounces_once_and_is_spent() {
    let mut scrolls = Scrolls::new();
    scrolls.set_elastic(true);
    let mut laid = placed(&mut scrolls, list(), 0.0);
    scrolls.wheel(&laid, OVER, 0.0, 0.0, Phase::Begin, 0.0);
    scrolls.wheel(&laid, OVER, 0.0, 100.0, Phase::Move, 0.0);
    scrolls.wheel(&laid, OVER, 0.0, 0.0, Phase::Lift, 0.0);
    assert!(
        scrolls
            .wheel(&laid, OVER, 0.0, 40.0, Phase::Coast, 0.02)
            .took
    );
    assert_eq!(
        scrolls.offset(LIST).y,
        120.0,
        "at the end, the rest of it a bounce"
    );
    scrolls.place(&mut laid, 0.02, false);
    assert!(scrolls.moving(0.02), "springing back");
    assert!(
        scrolls
            .wheel(&laid, OVER, 0.0, -40.0, Phase::Coast, 0.04)
            .took,
        "what momentum is left is the box's, and moves nothing"
    );
    assert_eq!(scrolls.offset(LIST).y, 120.0);
    scrolls.wheel(&laid, OVER, 0.0, 0.0, Phase::Stop, 0.05);
}

#[test]
fn without_elastic_or_with_motion_reduced_nothing_is_pulled() {
    for (elastic, reduce) in [(false, false), (true, true)] {
        let mut scrolls = Scrolls::new();
        scrolls.set_elastic(elastic);
        let mut laid = lay(list());
        scrolls.place(&mut laid, 0.0, reduce);
        scrolls.wheel(&laid, OVER, 0.0, 0.0, Phase::Begin, 0.0);
        scrolls.wheel(&laid, OVER, 0.0, -100.0, Phase::Move, 0.0);
        scrolls.place(&mut laid, 0.0, reduce);
        assert_eq!(row_y(&laid, 0), 20.0, "elastic {elastic}, reduce {reduce}");
    }
}

#[test]
fn a_page_asks_and_the_box_glides_there_and_past_the_end_is_the_end() {
    let mut scrolls = Scrolls::new();
    let mut laid = placed(&mut scrolls, list(), 0.0);
    scrolls.ask(ask(LIST, 1.0e9, true));
    scrolls.place(&mut laid, 1.0, false);
    assert_eq!(scrolls.offset(LIST).y, 0.0, "it starts where it was");
    assert!(scrolls.moving(1.0));
    scrolls.place(&mut laid, 1.1, false);
    let on_the_way = scrolls.offset(LIST).y;
    assert!(on_the_way > 0.0 && on_the_way < 120.0, "{on_the_way}");
    scrolls.place(&mut laid, 1.5, false);
    assert_eq!(scrolls.offset(LIST).y, 120.0);
    assert_eq!(row_y(&laid, 9), 20.0 + 180.0 - 120.0);
    // With motion reduced, at once.
    scrolls.ask(ask(LIST, 0.0, true));
    scrolls.place(&mut laid, 2.0, true);
    assert_eq!(scrolls.offset(LIST).y, 0.0);
}

#[test]
fn a_box_that_leaves_the_page_mid_glide_leaves_nothing_moving_and_is_where_it_was_sent_when_it_comes_back()
 {
    let mut scrolls = Scrolls::new();
    let mut laid = placed(&mut scrolls, list(), 0.0);
    scrolls.ask(ask(LIST, 60.0, true));
    scrolls.place(&mut laid, 1.0, false);
    scrolls.place(&mut laid, 1.1, false);
    assert!(scrolls.moving(1.1), "on its way");
    // The page lays out without the box (a panel closed), and for as long as it stays so.
    for now in [1.15, 1.2, 5.0] {
        placed(&mut scrolls, div().size(200.0, 100.0), now);
        assert!(!scrolls.moving(now), "nothing to move at {now}");
        assert_eq!(scrolls.wake_at(now), None, "nothing to wake for at {now}");
    }
    // It comes back where the page sent it (where an ask that does not animate puts it), not where
    // it was a frame before it went.
    let back = placed(&mut scrolls, list(), 6.0);
    let mut at_once = Scrolls::new();
    let mut at_once_laid = placed(&mut at_once, list(), 0.0);
    at_once.ask(ask(LIST, 60.0, false));
    at_once.place(&mut at_once_laid, 1.0, false);
    assert_eq!(scrolls.offset(LIST), at_once.offset(LIST));
    assert_eq!(scrolls.offset(LIST).y, 60.0);
    assert_eq!(row_y(&back, 3), row_y(&at_once_laid, 3));
    assert_eq!(row_y(&back, 3), 20.0);
    assert!(!scrolls.moving(6.0));
}

#[test]
fn a_box_that_leaves_the_page_springing_back_leaves_nothing_moving() {
    let mut scrolls = Scrolls::new();
    scrolls.set_elastic(true);
    let laid = placed(&mut scrolls, list(), 0.0);
    scrolls.wheel(&laid, OVER, 0.0, 0.0, Phase::Begin, 0.0);
    scrolls.wheel(&laid, OVER, 0.0, -100.0, Phase::Move, 0.0);
    scrolls.wheel(&laid, OVER, 0.0, 0.0, Phase::Lift, 0.0);
    assert!(scrolls.moving(0.0), "springing back");
    placed(&mut scrolls, div().size(200.0, 100.0), 0.1);
    assert!(!scrolls.moving(0.1));
    assert_eq!(scrolls.wake_at(0.1), None);
    // On the page again it is at rest, not drawn pulled.
    let back = placed(&mut scrolls, list(), 5.0);
    assert_eq!(row_y(&back, 0), 20.0);
    assert!(!scrolls.moving(5.0));
}

/// On the right edge of the list's box, where its bar stands.
const LIST_BAR: Point = Point::new(197.0, 60.0);

#[test]
fn a_box_that_left_the_page_has_no_bar_to_press_or_point_at() {
    let mut scrolls = Scrolls::new();
    placed(&mut scrolls, list(), 0.0);
    placed(&mut scrolls, div().size(200.0, 100.0), 0.1);
    assert!(
        !scrolls.point(Some(LIST_BAR), 0.2),
        "nothing to light where the bar was"
    );
    assert!(!scrolls.press(LIST_BAR, 0.2), "the press is the page's");
    assert!(!scrolls.holding());
    // Another box where it stood answers for itself.
    let other = div().size(200.0, 100.0).child(
        div()
            .id(INNER)
            .size(200.0, 100.0)
            .scroll()
            .child(div().h(300.0).no_shrink()),
    );
    placed(&mut scrolls, other, 0.3);
    assert!(
        scrolls.press(LIST_BAR, 0.3),
        "the box that is there has its bar"
    );
    scrolls.release(0.3);
    assert_eq!(
        scrolls.offset(LIST).y,
        0.0,
        "and the gone box was not moved"
    );
}

#[test]
fn a_bar_held_when_its_box_leaves_the_page_is_let_go() {
    let mut scrolls = Scrolls::new();
    scrolls.set_track_jumps(true);
    placed(&mut scrolls, list(), 0.0);
    assert!(scrolls.press(LIST_BAR, 0.1));
    assert!(scrolls.holding());
    placed(&mut scrolls, div().size(200.0, 100.0), 0.2);
    assert!(!scrolls.holding(), "nothing to hold");
    let was = scrolls.offset(LIST);
    scrolls.point(Some(Point::new(197.0, 90.0)), 0.3);
    assert_eq!(scrolls.offset(LIST), was, "the pointer moves nothing");
    assert!(
        scrolls.release(0.4),
        "the release is the press's, the bar's"
    );
}

#[test]
fn a_gesture_that_began_on_a_box_that_left_the_page_is_the_pages_again() {
    let mut scrolls = Scrolls::new();
    let laid = placed(&mut scrolls, list(), 0.0);
    scrolls.wheel(&laid, OVER, 0.0, 0.0, Phase::Begin, 0.0);
    assert!(scrolls.wheel(&laid, OVER, 0.0, 10.0, Phase::Move, 0.1).took);
    let gone = placed(&mut scrolls, div().size(200.0, 100.0), 0.2);
    let wheeled = scrolls.wheel(&gone, OVER, 0.0, 10.0, Phase::Move, 0.3);
    assert!(!wheeled.took, "no box is under the fingers");
    assert_eq!(wheeled.left, Point::new(0.0, 10.0));
}

#[test]
fn an_ask_for_a_box_that_is_not_on_the_page_yet_waits_for_it() {
    let mut scrolls = Scrolls::new();
    let mut empty = lay(div());
    scrolls.ask(ask(LIST, 60.0, false));
    scrolls.place(&mut empty, 0.0, false);
    let laid = placed(&mut scrolls, list(), 0.1);
    assert_eq!(scrolls.offset(LIST).y, 60.0);
    assert_eq!(row_y(&laid, 3), 20.0);
}

fn knobs(laid: &Laid) -> Vec<crate::Quad> {
    laid.paint(&mut Fixed)
        .items
        .into_iter()
        .filter_map(|item| match item {
            Paint::Quad(quad)
                if quad
                    .fill
                    .is_some_and(|fill| fill.alpha < 0.7 && fill.alpha > 0.0) =>
            {
                Some(quad)
            }
            _ => None,
        })
        .collect()
}

#[test]
fn overlay_bars_show_while_a_box_moves_and_go_a_while_after() {
    let mut scrolls = Scrolls::new();
    let mut laid = placed(&mut scrolls, list(), 0.0);
    assert!(
        knobs(&laid).is_empty(),
        "a box that has not moved shows none"
    );
    scrolls.wheel(&laid, OVER, 0.0, 60.0, Phase::Wheel, 0.0);
    scrolls.place(&mut laid, 0.0, false);
    let shown = knobs(&laid);
    assert_eq!(shown.len(), 1, "the knob down the right edge");
    let knob = shown.first().map(|q| q.rect).unwrap_or_default();
    // 80 of 200 shown: the knob is 2/5 of the track, half way down it at 60 of 120.
    assert!(knob.x > 190.0 && knob.right() <= 200.0, "{knob:?}");
    let track = 80.0 - 4.0;
    assert!((knob.h - track * 0.4).abs() < 0.01, "{knob:?}");
    assert!(
        (knob.y - (20.0 + 2.0 + (track - knob.h) * 0.5)).abs() < 0.01,
        "{knob:?}"
    );
    assert_eq!(
        scrolls.wake_at(0.0),
        Some(0.9),
        "the knob starts to go then"
    );
    scrolls.place(&mut laid, 1.0, false);
    assert!(scrolls.moving(1.0), "going");
    let fading = knobs(&laid);
    assert!(
        fading
            .first()
            .is_some_and(|q| q.fill.is_some_and(|f| f.alpha < 0.42))
    );
    scrolls.place(&mut laid, 2.0, false);
    assert!(knobs(&laid).is_empty());
    assert!(!scrolls.moving(2.0));
    // Always: there without moving.
    scrolls.set_bars(Bars::Always);
    scrolls.place(&mut laid, 3.0, false);
    assert!(!knobs(&laid).is_empty());
}

#[test]
fn a_box_s_bars_are_drawn_over_what_it_holds_and_under_what_covers_it() {
    let mut scrolls = Scrolls::new();
    scrolls.set_bars(Bars::Always);
    let page = || {
        list().child(
            div()
                .id(COVER)
                .overlay()
                .inset(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                .bg(Role::Raised(2)),
        )
    };
    let laid = placed(&mut scrolls, page(), 0.0);
    let items = laid.paint(&mut Fixed).items;
    let place_of = |find: &dyn Fn(&Paint) -> bool| items.iter().position(find);
    let knob = place_of(
        &|item| matches!(item, Paint::Quad(q) if q.fill.is_some_and(|f| f.alpha > 0.3 && f.alpha < 0.5)),
    );
    let last_row = place_of(&|item| matches!(item, Paint::Text(run) if run.origin.y >= 180.0));
    let cover = place_of(
        &|item| matches!(item, Paint::Quad(q) if q.fill.is_some_and(|f| f.source == crate::Source::Role(Role::Raised(2)))),
    );
    assert!(knob.is_some() && cover.is_some(), "{items:?}");
    assert!(
        last_row < knob && knob < cover,
        "{last_row:?} {knob:?} {cover:?}"
    );
}

#[test]
fn the_ring_of_a_box_in_a_box_that_scrolls_is_under_the_bars_of_that_box() {
    let mut scrolls = Scrolls::new();
    scrolls.set_bars(Bars::Always);
    // The first row is ringed, inside itself: the ring is cut at the box that scrolls, and the bars
    // of that box are drawn over everything it holds, rings too, though a box follows it.
    let page = div()
        .col()
        .size_full()
        .child(div().id(LIST).col().h(60.0).no_shrink().scroll().children(
            rows(10).enumerate().map(|(n, row)| {
                if n == 0 {
                    row.outline(2.0, Role::Accent, -2.0)
                } else {
                    row
                }
            }),
        ))
        .child(div().h(20.0).no_shrink().bg(Role::Raised(1)));
    let laid = placed(&mut scrolls, page, 0.0);
    let items = laid.paint(&mut Fixed).items;
    let ring = items
        .iter()
        .position(|item| matches!(item, Paint::Quad(q) if q.fill.is_none() && q.border.is_some()));
    let knob = items.iter().position(
        |item| matches!(item, Paint::Quad(q) if q.fill.is_some_and(|f| f.alpha > 0.3 && f.alpha < 0.5)),
    );
    assert!(ring.is_some() && knob.is_some(), "{items:?}");
    assert!(ring < knob, "the ring at {ring:?}, the knob at {knob:?}");
}

#[test]
fn a_knob_dragged_moves_the_box_and_a_click_in_its_track_goes_a_page() {
    let mut scrolls = Scrolls::new();
    scrolls.set_bars(Bars::Always);
    let mut laid = placed(&mut scrolls, list(), 0.0);
    // The knob: 30.4 points long at the top of a track from 22 to 98.
    let on_knob = Point::new(196.0, 30.0);
    assert!(scrolls.press(on_knob, 0.0));
    assert!(scrolls.holding());
    assert!(scrolls.point(Some(Point::new(196.0, 30.0 + 22.8)), 0.0));
    let room = 76.0 - 76.0 * 0.4;
    assert!((scrolls.offset(LIST).y - 22.8 * 120.0 / room).abs() < 0.01);
    assert!(scrolls.release(0.0));
    assert!(!scrolls.holding());
    // Below the knob: a page down, over a glide.
    let was = scrolls.offset(LIST).y;
    scrolls.place(&mut laid, 0.0, false);
    assert!(scrolls.press(Point::new(196.0, 96.0), 1.0));
    assert!(!scrolls.holding());
    assert!(
        scrolls.release(1.0),
        "the release of a press the bar took is the bar's"
    );
    scrolls.place(&mut laid, 2.0, false);
    assert!((scrolls.offset(LIST).y - (was + 72.0).min(120.0)).abs() < 0.01);
    // Away from the bars a press is the page's, and so is its release.
    assert!(!scrolls.press(Point::new(100.0, 50.0), 3.0));
    assert!(!scrolls.release(3.0));
}

/// A box that scrolls with a border of 2 points, filling a page of 200 × 100: its padding box is
/// 2 points in from every side.
fn bordered() -> Element {
    div()
        .id(BORDERED)
        .col()
        .size_full()
        .border(2.0, Role::Border)
        .scroll()
        .children(rows(10))
}

#[test]
fn the_bars_of_a_box_with_a_border_stand_inside_it_and_are_pressed_there_and_not_on_it() {
    let mut scrolls = Scrolls::new();
    scrolls.set_bars(Bars::Always);
    let laid = placed(&mut scrolls, bordered(), 0.0);
    // The inner edge of the border is at 198 and its top edge at 2: the knob is 2 points in from
    // them (in a style sheet the bars are in the padding box, and not over the border).
    let knob = knobs(&laid)
        .into_iter()
        .find(|quad| quad.fill.is_some_and(|fill| fill.alpha > 0.2))
        .expect("a knob");
    assert_eq!(knob.rect.right(), 196.0);
    assert_eq!(knob.rect.y, 4.0);
    // A press on the border is the page's; one in the padding box, on the knob, is the bar's.
    assert!(!scrolls.press(Point::new(199.0, 30.0), 0.0));
    assert!(scrolls.press(Point::new(196.0, 10.0), 0.0));
    assert!(scrolls.holding());
}

#[test]
fn a_click_in_the_track_goes_there_where_the_system_says_so() {
    let mut scrolls = Scrolls::new();
    scrolls.set_bars(Bars::Always);
    scrolls.set_track_jumps(true);
    let _laid = placed(&mut scrolls, list(), 0.0);
    assert!(scrolls.press(Point::new(196.0, 96.0), 0.0));
    assert_eq!(
        scrolls.offset(LIST).y,
        120.0,
        "the knob's middle under the pointer, at the end"
    );
    assert!(scrolls.holding(), "and held from there");
}

#[test]
fn a_box_that_scrolls_only_down_leaves_the_turn_across_to_the_page() {
    let mut scrolls = Scrolls::new();
    let laid = placed(&mut scrolls, list(), 0.0);
    // A wheel: down is the list's, across no box's.
    let wheel = scrolls.wheel(&laid, OVER, 25.0, 30.0, Phase::Wheel, 0.0);
    assert!(wheel.took);
    assert_eq!(wheel.left, Point::new(25.0, 0.0));
    // A gesture: the list it is with takes down, and across is the page's all along.
    scrolls.wheel(&laid, OVER, 0.0, 0.0, Phase::Begin, 1.0);
    let moving = scrolls.wheel(&laid, OVER, 12.0, 4.0, Phase::Move, 1.0);
    assert!(moving.took);
    assert_eq!(moving.left, Point::new(12.0, 0.0));
    // Over what does not scroll, all of it is the page's.
    let header = scrolls.wheel(&laid, Point::new(50.0, 5.0), 3.0, 7.0, Phase::Wheel, 2.0);
    assert!(!header.took);
    assert_eq!(header.left, Point::new(3.0, 7.0));
}

#[test]
fn a_bar_answers_the_pointer_only_where_nothing_is_drawn_over_it() {
    let mut scrolls = Scrolls::new();
    scrolls.set_bars(Bars::Always);
    // A card over the top of the list (a dialog, a popup): the knob at the top is under it.
    let page = || {
        list().child(
            div()
                .id(COVER)
                .overlay()
                .inset(Some(0.0), Some(0.0), Some(50.0), Some(0.0))
                .bg(Role::Raised(2)),
        )
    };
    let _laid = placed(&mut scrolls, page(), 0.0);
    let on_knob = Point::new(196.0, 30.0);
    assert!(
        !scrolls.point(Some(on_knob), 0.0),
        "the bar under the card is not lit"
    );
    assert!(!scrolls.press(on_knob, 0.0), "the press is the card's");
    assert!(!scrolls.holding());
    // Below the card the bar is the bar.
    assert!(scrolls.press(Point::new(196.0, 96.0), 1.0));
}

// --- Boxes that go together -------------------------------------------------------------------------

const LEFT: Id = Id::new(10);
const RIGHT: Id = Id::new(11);
const LEFT_FIRST: Id = Id::new(201);
const RIGHT_FIRST: Id = Id::new(301);

/// Two lists side by side, 100 points wide and 100 high, linked down under the name `together`: the
/// left of `left` rows and the right of `right` rows of 20 points, so that they scroll `20 * rows - 100`.
/// The right is painted after the left.
fn pair(left: u64, right: u64, axis: crate::LinkAxis) -> Element {
    let list = |id: Id, first: Id, rows: u64, wide: f32| {
        div()
            .id(id)
            .col()
            .size(100.0, 100.0)
            .no_shrink()
            .scroll()
            .scroll_link(Id::named("together"), axis)
            .child(div().id(first).w(wide).h(20.0).no_shrink())
            .children((1..rows).map(|_| div().w(wide).h(20.0).no_shrink()))
    };
    div()
        .row()
        .size(200.0, 100.0)
        .child(list(LEFT, LEFT_FIRST, left, 100.0))
        .child(list(RIGHT, RIGHT_FIRST, right, 100.0))
}

fn wheel(scrolls: &mut Scrolls, laid: &Laid, at: Point, dy: f32, now: f64) {
    scrolls.wheel(laid, at, 0.0, dy, Phase::Wheel, now);
}

const ON_LEFT: Point = Point::new(50.0, 50.0);
const ON_RIGHT: Point = Point::new(150.0, 50.0);

#[test]
fn boxes_that_go_together_are_at_one_offset_in_the_frame_one_of_them_moves() {
    let mut scrolls = Scrolls::new();
    scrolls.set_bars(Bars::Hidden);
    let laid = placed(&mut scrolls, pair(10, 10, crate::LinkAxis::Y), 0.0);
    // The wheel over the box that is painted second: the first is where it is, and the page is told
    // of both before the page is placed again.
    wheel(&mut scrolls, &laid, ON_RIGHT, 30.0, 0.1);
    assert_eq!(scrolls.offset(LEFT).y, 30.0);
    assert_eq!(scrolls.offset(RIGHT).y, 30.0);
    assert_eq!(
        scrolls.take_moved(),
        vec![
            Scrolled {
                id: LEFT,
                offset: Point::new(0.0, 30.0),
                zoom: 1.0
            },
            Scrolled {
                id: RIGHT,
                offset: Point::new(0.0, 30.0),
                zoom: 1.0
            },
        ]
    );
    // Laid out and placed again, they are drawn at the same place.
    let again = placed(&mut scrolls, pair(10, 10, crate::LinkAxis::Y), 0.2);
    assert_eq!(row_of(&again, LEFT_FIRST), -30.0);
    assert_eq!(row_of(&again, RIGHT_FIRST), -30.0);
    // The same on the page already laid out, painted from what is placed.
    let mut moved = placed(&mut scrolls, pair(10, 10, crate::LinkAxis::Y), 0.3);
    wheel(&mut scrolls, &moved, ON_LEFT, 20.0, 0.4);
    scrolls.place(&mut moved, 0.4, false);
    assert_eq!(row_of(&moved, LEFT_FIRST), -50.0);
    assert_eq!(row_of(&moved, RIGHT_FIRST), -50.0);
}

#[test]
fn a_box_cut_short_does_not_take_the_others_back_with_it() {
    let mut scrolls = Scrolls::new();
    scrolls.set_bars(Bars::Hidden);
    let laid = placed(&mut scrolls, pair(10, 10, crate::LinkAxis::Y), 0.0);
    wheel(&mut scrolls, &laid, ON_LEFT, 80.0, 0.1);
    assert_eq!(
        (scrolls.offset(LEFT).y, scrolls.offset(RIGHT).y),
        (80.0, 80.0)
    );
    // The right comes to be 60 at most: it stands at its end, the left where it was moved to.
    let shorter = placed(&mut scrolls, pair(10, 8, crate::LinkAxis::Y), 0.2);
    assert_eq!(
        (scrolls.offset(LEFT).y, scrolls.offset(RIGHT).y),
        (80.0, 60.0)
    );
    assert_eq!(row_of(&shorter, LEFT_FIRST), -80.0);
    assert_eq!(row_of(&shorter, RIGHT_FIRST), -60.0);
    // Where it is as long again the right goes on to where the group is.
    let _ = placed(&mut scrolls, pair(10, 10, crate::LinkAxis::Y), 0.3);
    assert_eq!(
        (scrolls.offset(LEFT).y, scrolls.offset(RIGHT).y),
        (80.0, 80.0)
    );
}

fn row_of(laid: &Laid, id: Id) -> f32 {
    laid.bounds(id).map_or(f32::NAN, |r| r.y)
}

#[test]
fn each_box_stops_at_its_own_end_and_the_one_that_was_moved_is_kept_to_go_back_to() {
    let mut scrolls = Scrolls::new();
    scrolls.set_bars(Bars::Hidden);
    // The left scrolls 100, the right 20.
    let laid = placed(&mut scrolls, pair(10, 6, crate::LinkAxis::Y), 0.0);
    wheel(&mut scrolls, &laid, ON_LEFT, 50.0, 0.1);
    assert_eq!(
        (scrolls.offset(LEFT).y, scrolls.offset(RIGHT).y),
        (50.0, 20.0)
    );
    wheel(&mut scrolls, &laid, ON_LEFT, 60.0, 0.2);
    assert_eq!(
        (scrolls.offset(LEFT).y, scrolls.offset(RIGHT).y),
        (100.0, 20.0)
    );
    // Back: the longer goes on to where the shorter is, and when it is within the shorter's reach
    // they are level again.
    wheel(&mut scrolls, &laid, ON_LEFT, -70.0, 0.3);
    assert_eq!(
        (scrolls.offset(LEFT).y, scrolls.offset(RIGHT).y),
        (30.0, 20.0)
    );
    wheel(&mut scrolls, &laid, ON_LEFT, -20.0, 0.4);
    assert_eq!(
        (scrolls.offset(LEFT).y, scrolls.offset(RIGHT).y),
        (10.0, 10.0)
    );
    // The shorter, at its end, taken back by the person's turn over it: the longer follows.
    wheel(&mut scrolls, &laid, ON_LEFT, 30.0, 0.5);
    assert_eq!(
        (scrolls.offset(LEFT).y, scrolls.offset(RIGHT).y),
        (40.0, 20.0)
    );
    wheel(&mut scrolls, &laid, ON_RIGHT, -5.0, 0.6);
    assert_eq!(
        (scrolls.offset(LEFT).y, scrolls.offset(RIGHT).y),
        (15.0, 15.0)
    );
    // A turn forward over a box at its end moves none.
    wheel(&mut scrolls, &laid, ON_RIGHT, 50.0, 0.7);
    assert_eq!(
        (scrolls.offset(LEFT).y, scrolls.offset(RIGHT).y),
        (20.0, 20.0)
    );
    wheel(&mut scrolls, &laid, ON_RIGHT, 50.0, 0.8);
    assert_eq!(
        (scrolls.offset(LEFT).y, scrolls.offset(RIGHT).y),
        (20.0, 20.0)
    );
}

#[test]
fn a_box_that_can_reach_further_when_the_page_changes_goes_on_to_where_the_group_is() {
    let mut scrolls = Scrolls::new();
    scrolls.set_bars(Bars::Hidden);
    let laid = placed(&mut scrolls, pair(10, 6, crate::LinkAxis::Y), 0.0);
    wheel(&mut scrolls, &laid, ON_LEFT, 80.0, 0.1);
    assert_eq!(scrolls.offset(RIGHT).y, 20.0);
    // The right one grows to be as long as the left: it is where the left is.
    placed(&mut scrolls, pair(10, 10, crate::LinkAxis::Y), 0.2);
    assert_eq!(
        (scrolls.offset(LEFT).y, scrolls.offset(RIGHT).y),
        (80.0, 80.0)
    );
}

#[test]
fn an_ask_of_the_page_for_one_box_scrolls_the_group_and_a_glide_takes_them_together() {
    let mut scrolls = Scrolls::new();
    scrolls.set_bars(Bars::Hidden);
    let mut laid = placed(&mut scrolls, pair(10, 10, crate::LinkAxis::Y), 0.0);
    scrolls.ask(ask(RIGHT, 40.0, false));
    scrolls.place(&mut laid, 0.1, false);
    assert_eq!(
        (scrolls.offset(LEFT).y, scrolls.offset(RIGHT).y),
        (40.0, 40.0)
    );
    assert_eq!(row_of(&laid, LEFT_FIRST), -40.0);
    assert_eq!(row_of(&laid, RIGHT_FIRST), -40.0);
    scrolls.ask(ask(LEFT, 90.0, true));
    scrolls.place(&mut laid, 1.0, false);
    scrolls.place(&mut laid, 1.1, false);
    let on_the_way = scrolls.offset(LEFT).y;
    assert!(on_the_way > 40.0 && on_the_way < 90.0, "{on_the_way}");
    assert_eq!(scrolls.offset(RIGHT).y, on_the_way);
    assert_eq!(row_of(&laid, RIGHT_FIRST), row_of(&laid, LEFT_FIRST));
    scrolls.place(&mut laid, 2.0, false);
    assert_eq!(
        (scrolls.offset(LEFT).y, scrolls.offset(RIGHT).y),
        (90.0, 90.0)
    );
}

#[test]
fn a_link_goes_the_way_it_says_and_a_box_with_no_link_goes_alone() {
    let wide = |axis: crate::LinkAxis| {
        let page = move || {
            div()
                .row()
                .size(200.0, 100.0)
                .child(
                    div()
                        .id(LEFT)
                        .size(100.0, 100.0)
                        .no_shrink()
                        .scroll()
                        .scroll_link(Id::named("together"), axis)
                        .child(div().size(300.0, 300.0).no_shrink()),
                )
                .child(
                    div()
                        .id(RIGHT)
                        .size(100.0, 100.0)
                        .no_shrink()
                        .scroll()
                        .scroll_link(Id::named("together"), axis)
                        .child(div().size(300.0, 300.0).no_shrink()),
                )
                .child(
                    div()
                        .id(COVER)
                        .size(10.0, 10.0)
                        .no_shrink()
                        .scroll()
                        .child(div().size(300.0, 300.0).no_shrink()),
                )
        };
        let mut scrolls = Scrolls::new();
        scrolls.set_bars(Bars::Hidden);
        let laid = placed(&mut scrolls, page(), 0.0);
        scrolls.wheel(&laid, ON_LEFT, 30.0, 40.0, Phase::Wheel, 0.1);
        (
            scrolls.offset(LEFT),
            scrolls.offset(RIGHT),
            scrolls.offset(COVER),
        )
    };
    let down = wide(crate::LinkAxis::Y);
    assert_eq!(down.0, Point::new(30.0, 40.0));
    assert_eq!(down.1, Point::new(0.0, 40.0), "down, and not across");
    assert_eq!(down.2, Point::new(0.0, 0.0), "no link, no company");
    let across = wide(crate::LinkAxis::X);
    assert_eq!(across.1, Point::new(30.0, 0.0), "across, and not down");
    let both = wide(crate::LinkAxis::Both);
    assert_eq!(both.1, both.0);
}

#[test]
fn the_pull_past_an_end_is_the_persons_alone_and_the_box_that_follows_is_not_stretched() {
    let mut scrolls = Scrolls::new();
    scrolls.set_bars(Bars::Hidden);
    scrolls.set_elastic(true);
    let mut laid = placed(&mut scrolls, pair(10, 10, crate::LinkAxis::Y), 0.0);
    // At the end already, the fingers go on: the box they hold is drawn past it, the other is at its
    // end and no further.
    scrolls.wheel(&laid, ON_LEFT, 0.0, 0.0, Phase::Begin, 0.1);
    scrolls.wheel(&laid, ON_LEFT, 0.0, 100.0, Phase::Move, 0.1);
    scrolls.wheel(&laid, ON_LEFT, 0.0, 60.0, Phase::Move, 0.2);
    scrolls.place(&mut laid, 0.2, false);
    let held = row_of(&laid, LEFT_FIRST);
    let other = row_of(&laid, RIGHT_FIRST);
    assert!(held < -100.0, "the box held is pulled: {held}");
    assert_eq!(other, -100.0, "the other is at its end");
}

#[test]
fn boxes_that_go_together_keep_their_place_when_they_leave_the_page_and_come_back() {
    let mut scrolls = Scrolls::new();
    scrolls.set_bars(Bars::Hidden);
    let laid = placed(&mut scrolls, pair(10, 10, crate::LinkAxis::Y), 0.0);
    wheel(&mut scrolls, &laid, ON_LEFT, 40.0, 0.1);
    assert_eq!(scrolls.offset(LEFT).y, 40.0);
    // Another page for a frame (another tab of the program), then the pair again: both stand where
    // they were, and neither goes back to the top.
    placed(&mut scrolls, div().size(200.0, 100.0), 0.2);
    let back = placed(&mut scrolls, pair(10, 10, crate::LinkAxis::Y), 0.3);
    assert_eq!(scrolls.offset(LEFT).y, 40.0);
    assert_eq!(scrolls.offset(RIGHT).y, 40.0);
    assert_eq!(row_of(&back, LEFT_FIRST), -40.0);
    assert_eq!(row_of(&back, RIGHT_FIRST), -40.0);
}

const STRIP: Id = Id::new(6);
const TAB: u64 = 200;

/// A strip of 20 tabs, each 60 points across and the strip's height, 24 points tall at the top of
/// the page and as wide as it: it scrolls across, and the bar is along its bottom edge.
fn strip(width: ScrollbarWidth) -> Element {
    div().col().size_full().child(
        div()
            .id(STRIP)
            .row()
            .w_full()
            .h(24.0)
            .scroll()
            .scrollbar_width(width)
            .children((0..20).map(|n| {
                div()
                    .w(60.0)
                    .h_full()
                    .no_shrink()
                    .press(Id::new(TAB + n))
                    .child(text("tab"))
            })),
    )
}

/// On the strip's bottom edge, over the first tab.
const EDGE: Point = Point::new(30.0, 22.0);

fn scrolled_across(scrolls: &mut Scrolls, laid: &mut Laid, now: f64) {
    scrolls.wheel(laid, Point::new(30.0, 10.0), 40.0, 0.0, Phase::Wheel, now);
    scrolls.place(laid, now, false);
}

#[test]
fn a_press_on_the_edge_of_a_strip_that_says_no_bars_is_a_press_on_its_tab() {
    for bars in [Bars::Overlay, Bars::Always] {
        let mut scrolls = Scrolls::new();
        scrolls.set_bars(bars);
        let laid = placed(&mut scrolls, strip(ScrollbarWidth::Auto), 0.0);
        // The same strip with its bar: the press is the bar's.
        assert!(scrolls.press(EDGE, 0.0), "{bars:?}: the bar takes it");
        assert!(scrolls.holding());
        scrolls.release(0.0);
        let mut scrolls = Scrolls::new();
        scrolls.set_bars(bars);
        let laid_none = placed(&mut scrolls, strip(ScrollbarWidth::None), 0.0);
        assert!(!scrolls.press(EDGE, 0.0), "{bars:?}: no bar to take it");
        assert!(!scrolls.holding());
        assert!(!scrolls.release(0.0));
        assert_eq!(laid_none.hit(EDGE), Some(Id::new(TAB)), "{bars:?}");
        assert_eq!(laid.hit(EDGE), Some(Id::new(TAB)), "{bars:?}");
    }
}

#[test]
fn the_pointer_on_the_edge_of_a_strip_that_says_no_bars_lights_none() {
    for width in [ScrollbarWidth::Auto, ScrollbarWidth::None] {
        let mut scrolls = Scrolls::new();
        let mut laid = placed(&mut scrolls, strip(width), 0.0);
        scrolled_across(&mut scrolls, &mut laid, 0.0);
        // Long after the bar has gone: only the pointer on it shows it.
        scrolls.place(&mut laid, 5.0, false);
        assert!(knobs(&laid).is_empty(), "{width:?}: gone by itself");
        let changed = scrolls.point(Some(EDGE), 5.0);
        scrolls.place(&mut laid, 5.0, false);
        match width {
            ScrollbarWidth::Auto => {
                assert!(changed, "the pointer came to the bar");
                assert!(!knobs(&laid).is_empty(), "the bar shows under it");
                assert!(scrolls.press(EDGE, 5.0));
            }
            ScrollbarWidth::None => {
                assert!(!changed, "nothing changed for a frame to draw");
                assert!(knobs(&laid).is_empty(), "the bar does not show");
                assert!(!scrolls.press(EDGE, 5.0), "and is not held");
                assert!(!scrolls.holding());
            }
        }
    }
}

#[test]
fn a_strip_that_says_no_bars_asks_for_no_frame_and_no_wake_for_them() {
    for width in [ScrollbarWidth::Auto, ScrollbarWidth::None] {
        let mut scrolls = Scrolls::new();
        let mut laid = placed(&mut scrolls, strip(width), 0.0);
        scrolled_across(&mut scrolls, &mut laid, 0.0);
        let shown = !knobs(&laid).is_empty();
        match width {
            ScrollbarWidth::Auto => {
                assert!(shown, "the twin shows its bar while it moves");
                assert_eq!(scrolls.wake_at(0.0), Some(0.9));
                assert!(scrolls.moving(1.0), "going");
            }
            ScrollbarWidth::None => {
                assert!(!shown, "nothing to show");
                assert_eq!(scrolls.wake_at(0.0), None);
                assert!(!scrolls.moving(1.0), "nothing is going");
                assert!(!scrolls.moving(0.0));
            }
        }
        assert_eq!(scrolls.offset(STRIP).x, 40.0, "{width:?}: it scrolled");
    }
}

#[test]
fn bars_that_are_always_there_are_not_on_a_box_that_says_none() {
    for width in [ScrollbarWidth::Auto, ScrollbarWidth::None] {
        let mut scrolls = Scrolls::new();
        scrolls.set_bars(Bars::Always);
        let laid = placed(&mut scrolls, strip(width), 0.0);
        assert_eq!(
            knobs(&laid).is_empty(),
            width == ScrollbarWidth::None,
            "{width:?}"
        );
    }
    // A box that says none beside one that does not: only the one has its bar.
    let mut scrolls = Scrolls::new();
    scrolls.set_bars(Bars::Always);
    let page = div()
        .col()
        .size_full()
        .child(
            div()
                .id(STRIP)
                .row()
                .w_full()
                .h(24.0)
                .no_shrink()
                .scroll()
                .scrollbar_width(ScrollbarWidth::None)
                .child(div().w(600.0).h_full().no_shrink()),
        )
        .child(
            div()
                .id(LIST)
                .col()
                .grow(1.0)
                .min_h(0.0)
                .scroll()
                .children(rows(10)),
        );
    let laid = placed(&mut scrolls, page, 0.0);
    let bars = knobs(&laid);
    assert_eq!(
        bars.len(),
        2,
        "the track and the knob of the list's: {bars:?}"
    );
    assert!(bars.iter().all(|bar| bar.rect.y >= 24.0), "{bars:?}");
}

#[test]
fn a_box_that_says_no_bars_scrolls_and_is_read_and_asked_as_any() {
    let mut scrolls = Scrolls::new();
    scrolls.set_bars(Bars::Always);
    let mut laid = placed(&mut scrolls, strip(ScrollbarWidth::None), 0.0);
    let extent = laid.scroll_extent(STRIP).expect("it is a box that scrolls");
    assert_eq!(extent.content.w, 1200.0);
    assert_eq!(extent.view.w, 200.0);
    scrolls.ask(ScrollTo {
        id: STRIP,
        x: Some(500.0),
        y: None,
        animate: false,
        zoom: None,
        at: None,
    });
    scrolls.place(&mut laid, 1.0, false);
    assert_eq!(scrolls.offset(STRIP).x, 500.0);
    assert_eq!(laid.scroll_extent(STRIP).map(|e| e.content.w), Some(1200.0));
    // Brought to the end by the wheel: past it is the end.
    scrolls.wheel(
        &laid,
        Point::new(30.0, 10.0),
        5000.0,
        0.0,
        Phase::Wheel,
        2.0,
    );
    assert_eq!(scrolls.offset(STRIP).x, 1000.0);
}

fn runs_of(laid: &Laid) -> Vec<crate::Run> {
    laid.paint(&mut Fixed)
        .items
        .into_iter()
        .filter_map(|item| match item {
            Paint::Text(run) => Some(run),
            _ => None,
        })
        .collect()
}

/// The soft edge, left, above, right, below, of the words of a strip (they are all cut by the same
/// box).
fn fades(laid: &Laid) -> Option<[f32; 4]> {
    let runs = runs_of(laid);
    let first = runs.first().expect("a tab with words");
    assert!(
        runs.iter().all(|run| run.clip.fade == first.clip.fade),
        "one edge for all of them"
    );
    first.clip.fade.map(|fade| fade.widths)
}

fn soft_strip(tabs: u64, points: f32) -> Element {
    div().col().size_full().child(
        div()
            .id(STRIP)
            .row()
            .w_full()
            .h(24.0)
            .no_shrink()
            .scroll()
            .scroll_fade(points)
            .children((0..tabs).map(|n| {
                div()
                    .w(60.0)
                    .h_full()
                    .no_shrink()
                    .press(Id::new(TAB + n))
                    .child(text("tab"))
            })),
    )
}

#[test]
fn a_box_that_says_scroll_fade_thins_out_at_the_edges_that_have_more_past_them() {
    let mut scrolls = Scrolls::new();
    let mut laid = placed(&mut scrolls, soft_strip(20, 20.0), 0.0);
    assert_eq!(
        fades(&laid),
        Some([0.0, 0.0, 20.0, 0.0]),
        "the start: the end goes on"
    );
    let fade = runs_of(&laid)[0].clip.fade.expect("a soft edge");
    assert_eq!(
        fade.rect,
        Rect::new(0.0, 0.0, 200.0, 24.0),
        "of the padding box"
    );
    // The page is not laid out again: the box moves where it stands (a wheel), and its edges are
    // where there is more past them.
    scrolls.wheel(&laid, Point::new(30.0, 10.0), 40.0, 0.0, Phase::Wheel, 1.0);
    scrolls.place(&mut laid, 1.0, false);
    assert_eq!(scrolls.offset(STRIP).x, 40.0);
    assert_eq!(
        fades(&laid),
        Some([20.0, 0.0, 20.0, 0.0]),
        "the middle: both"
    );
    scrolls.wheel(
        &laid,
        Point::new(30.0, 10.0),
        5000.0,
        0.0,
        Phase::Wheel,
        2.0,
    );
    scrolls.place(&mut laid, 2.0, false);
    assert_eq!(scrolls.offset(STRIP).x, 1000.0);
    assert_eq!(
        fades(&laid),
        Some([20.0, 0.0, 0.0, 0.0]),
        "the end: the start goes on"
    );
    // The same where the page is laid out at the offset (a page that changes).
    let again = placed(&mut scrolls, soft_strip(20, 20.0), 3.0);
    assert_eq!(fades(&again), Some([20.0, 0.0, 0.0, 0.0]));
    // What thins out can still be pressed, and a box that takes it off, or one that fits, is whole.
    assert_eq!(laid.hit(Point::new(196.0, 10.0)), Some(Id::new(TAB + 19)));
    // The start, which is where the fade is at the end of the box, is pressed as well.
    assert_eq!(laid.hit(Point::new(4.0, 10.0)), Some(Id::new(TAB + 16)));
    for page in [soft_strip(20, 0.0), soft_strip(3, 20.0)] {
        let laid = placed(&mut Scrolls::new(), page, 0.0);
        assert_eq!(fades(&laid), None);
    }
    // At a scale of two, the same points are twice the pixels.
    let big = layout(
        soft_strip(20, 20.0),
        Size::new(200.0, 100.0),
        2.0,
        &mut Fixed,
    );
    assert_eq!(fades(&big), Some([0.0, 0.0, 40.0, 0.0]));
}

#[test]
fn a_box_that_scrolls_down_thins_out_above_and_below() {
    let page = |points: f32| {
        div().col().size_full().child(
            div()
                .id(LIST)
                .col()
                .grow(1.0)
                .min_h(0.0)
                .scroll()
                .scroll_fade(points)
                .children(rows(10)),
        )
    };
    let mut scrolls = Scrolls::new();
    let mut laid = placed(&mut scrolls, page(12.0), 0.0);
    assert_eq!(fades(&laid), Some([0.0, 0.0, 0.0, 12.0]));
    scrolls.wheel(&laid, OVER, 0.0, 60.0, Phase::Wheel, 1.0);
    scrolls.place(&mut laid, 1.0, false);
    assert_eq!(fades(&laid), Some([0.0, 12.0, 0.0, 12.0]));
    scrolls.wheel(&laid, OVER, 0.0, 500.0, Phase::Wheel, 2.0);
    scrolls.place(&mut laid, 2.0, false);
    assert_eq!(fades(&laid), Some([0.0, 12.0, 0.0, 0.0]));
}

#[test]
fn a_text_that_thins_out_by_itself_in_a_box_that_fades_keeps_its_own_edge() {
    // Only the innermost box that fades fades what is in it: the words that thin out where their box
    // ends have that edge, and the words that fit have the strip's.
    let page = div().col().size_full().child(
        div()
            .id(STRIP)
            .row()
            .w_full()
            .h(24.0)
            .no_shrink()
            .scroll()
            .scroll_fade(20.0)
            .child(
                text("a line that does not fit its box at all")
                    .truncate_fade()
                    .w(50.0)
                    .no_shrink(),
            )
            .child(div().w(600.0).h_full().no_shrink().child(text("tab"))),
    );
    let laid = placed(&mut Scrolls::new(), page, 0.0);
    let runs = runs_of(&laid);
    let long = runs
        .iter()
        .find(|run| run.text.starts_with("a line"))
        .expect("the long line");
    let short = runs.iter().find(|run| run.text == "tab").expect("a tab");
    assert_eq!(
        short.clip.fade.map(|fade| fade.widths),
        Some([0.0, 0.0, 20.0, 0.0])
    );
    let own = long.clip.fade.expect("its own edge");
    assert_eq!(own.rect.w, 50.0, "the box of the words, not the strip");
}

#[test]
fn a_knob_held_while_its_box_comes_to_say_none_is_let_go() {
    let mut scrolls = Scrolls::new();
    scrolls.set_bars(Bars::Always);
    let _ = placed(&mut scrolls, strip(ScrollbarWidth::Auto), 0.0);
    assert!(scrolls.press(EDGE, 0.0));
    assert!(scrolls.holding());
    let _ = placed(&mut scrolls, strip(ScrollbarWidth::None), 1.0);
    assert!(!scrolls.holding(), "there is no bar to hold");
    assert!(
        !scrolls.release(1.5),
        "the release is the page's: the bar is gone"
    );
    scrolls.point(Some(Point::new(150.0, 22.0)), 2.0);
    assert_eq!(scrolls.offset(STRIP).x, 0.0, "the pointer drags nothing");
}
