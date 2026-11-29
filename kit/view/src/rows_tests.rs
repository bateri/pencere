//! The engine's guards for a long list whose content is as wide as its widest row
//! ([`crate::ContentWidth::Widest`]): the width comes from the layout, is kept while the row is
//! not made, never grows by itself, and takes no part where the rows fit.

use crate::{
    ContentWidth, Element, Font, Id, Laid, List, Measure, Metrics, Rows, Size, div, layout,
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
const ROWS: usize = 1000;
const ROW: f32 = 20.0;
const WIDE: f32 = 420.0;

/// Row 3 is as wide as `WIDE` points, the others 120.
fn row(index: usize) -> Element {
    let wide = if index == 3 { WIDE } else { 120.0 };
    div()
        .row()
        .h(ROW)
        .no_shrink()
        .child(div().w(wide).h(ROW).no_shrink())
}

/// The page: a box of 200 × 100 points (with `pad` points of padding on its sides) that holds the
/// list as it is built for `list`.
fn page(list: &List, pad: f32) -> Element {
    let rows = Rows::even(ROWS, ROW);
    let body = div().col().w(200.0).h(100.0).px(pad).min_h(0.0);
    list.build(body, rows, 100.0, row)
}

fn lay(list: &List, pad: f32) -> Laid {
    layout(
        div().col().child(page(list, pad)),
        Size::new(200.0, 100.0),
        1.0,
        &mut Fixed,
    )
}

fn content_width(laid: &Laid) -> f32 {
    laid.scroll_extent(LIST).expect("it scrolls").content.w
}

/// Builds, lays out and settles the list at `offset` (the host moved it there).
fn frame(list: &mut List, pad: f32, offset: f32) -> Laid {
    list.scrolled(&[(LIST, crate::Point::new(0.0, offset))]);
    let laid = lay(list, pad);
    list.settle(&laid);
    laid
}

#[test]
fn the_content_of_a_list_is_as_wide_as_the_box_until_it_is_asked_to_be_as_wide_as_its_widest_row() {
    let mut list = List::new(LIST);
    let laid = frame(&mut list, 0.0, 0.0);
    assert_eq!(
        content_width(&laid),
        200.0,
        "the rows are as wide as the box"
    );
    assert_eq!(list.widest(), 0.0);
    assert!(
        laid.bounds(list.content()).is_none(),
        "no box of the rows' own"
    );
}

#[test]
fn a_list_is_as_wide_as_its_widest_row_and_no_narrower_once_the_row_is_not_made() {
    let mut list = List::new(LIST);
    list.content_width(ContentWidth::Widest);
    let laid = frame(&mut list, 0.0, 0.0);
    assert_eq!(
        content_width(&laid),
        WIDE,
        "row 3 is made, and it is as wide as it is"
    );
    assert_eq!(list.widest(), WIDE);
    // Scrolled so far that row 3 is not made: the content is as wide as it was.
    let laid = frame(&mut list, 0.0, 10_000.0);
    assert!(!list.made().contains(&3));
    assert_eq!(content_width(&laid), WIDE);
    // And every row's ground goes as far as the content does.
    let at = list.made().start;
    assert!(at > 3);
    let content = laid.bounds(list.content()).expect("the rows' box");
    assert_eq!(content.w, WIDE);
}

#[test]
fn what_a_list_remembers_of_the_widths_of_its_rows_does_not_grow_with_the_builds_of_a_box_that_has_padding()
 {
    let mut list = List::new(LIST);
    list.content_width(ContentWidth::Widest);
    frame(&mut list, 10.0, 0.0);
    let first = content_width(&frame(&mut list, 10.0, 10_000.0));
    for step in 0..12 {
        let at = if step % 2 == 0 {
            0.0
        } else {
            10_000.0 + 40.0 * step as f32
        };
        let laid = frame(&mut list, 10.0, at);
        assert_eq!(content_width(&laid), first, "build {step}");
    }
    assert_eq!(
        list.widest(),
        WIDE,
        "what the rows are, not the box that holds them"
    );
}

#[test]
fn a_list_whose_rows_fit_its_box_remembers_nothing_of_the_box() {
    let mut list = List::new(LIST);
    list.content_width(ContentWidth::Widest);
    // The rows are 120 points and the box 200: row 3 is made at the top, so scroll past it.
    let laid = frame(&mut list, 0.0, 10_000.0);
    assert!(!list.made().contains(&3));
    assert_eq!(list.widest(), 0.0);
    assert_eq!(content_width(&laid), 200.0, "as wide as the box");
}

#[test]
fn a_list_forgotten_or_told_another_width_forgets_how_wide_its_rows_were() {
    let mut list = List::new(LIST);
    list.content_width(ContentWidth::Widest);
    frame(&mut list, 0.0, 0.0);
    assert_eq!(list.widest(), WIDE);
    list.forget();
    assert_eq!(list.widest(), 0.0);
    frame(&mut list, 0.0, 0.0);
    assert_eq!(list.widest(), WIDE);
    list.content_width(ContentWidth::View);
    assert_eq!(list.widest(), 0.0);
}
