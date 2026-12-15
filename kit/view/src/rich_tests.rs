//! The engine's guards for text of many looks: how its parts run from line to line, how each is
//! drawn, and what a link in it answers. The host's measuring is a fixed-width stand-in: every
//! character is half the size wide, a bold one too.

use crate::{
    AccessibleRole, DrawList, Family, Font, Id, Laid, Measure, Metrics, Paint, Point, Rect, Role,
    Run, Size, div, layout, rich, span,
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

const LINK: Id = Id::new(7);

fn lay(root: crate::Element, w: f32, h: f32) -> Laid {
    layout(root, Size::new(w, h), 1.0, &mut Fixed)
}

fn runs(list: &DrawList) -> Vec<&Run> {
    list.items
        .iter()
        .filter_map(|item| match item {
            Paint::Text(run) => Some(run),
            _ => None,
        })
        .collect()
}

/// Text of size 10: a character is 5 pixels wide and a line 12.5 tall.
fn paragraph() -> crate::Element {
    rich([
        span("one "),
        span("two").weight(700).color(Role::Accent),
        span(", three four "),
        span("five").link(LINK),
    ])
    .text_size(10.0)
}

#[test]
fn the_parts_of_a_text_run_on_from_line_to_line_each_in_its_own_look() {
    // 80 pixels: sixteen characters to a line.
    let laid = lay(
        div().child(div().w(80.0).child(paragraph().wrap())),
        200.0,
        200.0,
    );
    let list = laid.paint(&mut Fixed);
    let drawn: Vec<(&str, f32, f32, u16)> = runs(&list)
        .iter()
        .map(|run| {
            (
                run.text.as_str(),
                run.origin.x,
                run.origin.y,
                run.font.weight,
            )
        })
        .collect();
    assert_eq!(
        drawn,
        vec![
            ("one ", 0.0, 0.0, 400),
            ("two", 20.0, 0.0, 700),
            // "two," is one word of two parts: the line does not break between them.
            (", three", 35.0, 0.0, 400),
            ("four ", 0.0, 12.5, 400),
            ("five", 25.0, 12.5, 400),
        ]
    );
    let accent = runs(&list)[1].color.role();
    assert_eq!(accent, Some(Role::Accent));
    // The link is underlined; the rest is not.
    assert!(runs(&list)[4].underline && !runs(&list)[0].underline);
    // Two lines tall (as whole pixels).
    assert_eq!(laid.rects().nth(2).map(|r| r.h), Some(25.0));
}

#[test]
fn a_word_of_two_parts_goes_to_the_next_line_whole() {
    let text = rich([span("aaaa b"), span("bb").weight(700)])
        .wrap()
        .text_size(10.0);
    // 30 pixels: six characters to a line, and "bbb" does not fit after "aaaa ".
    let laid = lay(div().child(div().w(30.0).child(text)), 200.0, 200.0);
    let list = laid.paint(&mut Fixed);
    let drawn: Vec<(&str, f32, f32)> = runs(&list)
        .iter()
        .map(|run| (run.text.as_str(), run.origin.x, run.origin.y))
        .collect();
    assert_eq!(
        drawn,
        vec![("aaaa", 0.0, 0.0), ("b", 0.0, 12.5), ("bb", 5.0, 12.5)]
    );
}

#[test]
fn a_text_of_many_looks_that_does_not_wrap_is_one_line_cut_to_fit_where_it_may_be() {
    let laid = lay(
        div().child(div().w(50.0).child(paragraph().truncate())),
        200.0,
        200.0,
    );
    let list = laid.paint(&mut Fixed);
    let words: String = runs(&list).iter().map(|run| run.text.as_str()).collect();
    // Three characters are left where the third part starts: "," and the "…".
    assert_eq!(words, "one two,\u{2026}");
    assert!(
        runs(&list)
            .iter()
            .all(|run| run.origin.x + run.text.chars().count() as f32 * 5.0 <= 50.0)
    );
}

#[test]
fn a_text_of_many_looks_thins_out_as_far_in_as_the_page_says() {
    let laid = lay(
        div().child(div().w(50.0).child(paragraph().truncate_fade_by(14.0))),
        200.0,
        200.0,
    );
    let list = laid.paint(&mut Fixed);
    assert!(!runs(&list).is_empty());
    for run in runs(&list) {
        let fade = run.clip.fade.expect("the soft edge");
        assert_eq!(fade.widths, [0.0, 0.0, 14.0, 0.0]);
    }
}

#[test]
fn a_text_of_many_looks_that_may_thin_out_is_whole_and_its_parts_fade_at_the_end_of_the_box() {
    // The same 50 pixels: the whole text is drawn, with no "…", cut at the box where it fades over
    // two of its letters' widths (20); one that fits has no soft edge.
    let laid = lay(
        div().child(div().w(50.0).child(paragraph().truncate_fade())),
        200.0,
        200.0,
    );
    let list = laid.paint(&mut Fixed);
    let words: String = runs(&list).iter().map(|run| run.text.as_str()).collect();
    assert_eq!(words, "one two, three four five");
    for run in runs(&list) {
        let fade = run.clip.fade.expect("the soft edge");
        assert_eq!(fade.widths, [0.0, 0.0, 20.0, 0.0]);
        assert_eq!(fade.rect.w, 50.0, "of the box it was cut at");
    }
    let laid = lay(
        div().child(div().w(300.0).child(paragraph().truncate_fade())),
        400.0,
        200.0,
    );
    let list = laid.paint(&mut Fixed);
    assert!(runs(&list).iter().all(|run| run.clip.fade.is_none()));
}

#[test]
fn a_text_of_many_looks_that_thins_out_starts_at_the_start_of_its_box_whatever_its_align() {
    // The line is 120 pixels in a box of 50, centred: its end is what is cut, so it is the start of it
    // that is in the box.
    let laid = lay(
        div().child(
            div()
                .w(50.0)
                .child(paragraph().truncate_fade().align(crate::Align::Center)),
        ),
        200.0,
        200.0,
    );
    let list = laid.paint(&mut Fixed);
    let first = runs(&list).first().map(|run| run.origin.x);
    assert_eq!(first, Some(0.0));
    // A line that fits is where its align puts it.
    let laid = lay(
        div().child(
            div()
                .w(300.0)
                .child(paragraph().truncate_fade().align(crate::Align::End)),
        ),
        400.0,
        200.0,
    );
    let list = laid.paint(&mut Fixed);
    assert!(runs(&list).first().is_some_and(|run| run.origin.x > 100.0));
}

#[test]
fn a_link_answers_the_pointer_by_its_name_and_is_read_as_a_link() {
    let laid = lay(
        div().child(div().w(80.0).child(paragraph().wrap())),
        200.0,
        200.0,
    );
    // "five" is on the second line, 25 to 45 pixels across.
    assert_eq!(laid.hit(Point::new(30.0, 15.0)), Some(LINK));
    assert_eq!(laid.hit(Point::new(10.0, 15.0)), None);
    let read = laid.accessible();
    assert_eq!(read[0].role, AccessibleRole::Text);
    assert_eq!(read[0].words, "one two, three four five");
    assert_eq!(read[1].role, AccessibleRole::Link);
    assert_eq!(read[1].id, Some(LINK));
    assert_eq!(read[1].words, "five");
    assert_eq!(read[1].rect, Rect::new(25.0, 12.5, 20.0, 12.5));
}

#[test]
fn a_part_with_a_ground_is_drawn_on_it_and_read_against_it() {
    // Size 8: a character is 4 pixels wide and a line 10 tall.
    let text = rich([
        span("run "),
        span("make").family(Family::Terminal).bg(Role::Raised(2)),
    ])
    .text_size(8.0);
    let laid = lay(div().bg(Role::Background).child(text), 200.0, 200.0);
    let list = laid.paint(&mut Fixed);
    let ground = list.items.iter().find_map(|item| match item {
        Paint::Quad(quad) if quad.fill.and_then(|fill| fill.role()) == Some(Role::Raised(2)) => {
            Some(quad.rect)
        }
        _ => None,
    });
    assert_eq!(ground, Some(Rect::new(16.0, 0.0, 16.0, 10.0)));
    let make = runs(&list)
        .into_iter()
        .find(|run| run.text == "make")
        .expect("the part is drawn");
    let grounds: Vec<Option<Role>> = make.grounds.iter().map(|ground| ground.role()).collect();
    assert_eq!(grounds, vec![Some(Role::Raised(2)), Some(Role::Background)]);
}

#[test]
fn a_text_of_many_looks_in_a_row_gives_its_room_away_down_to_its_longest_word() {
    let root = div().child(
        div()
            .row()
            .w(40.0)
            .child(rich([span("aa "), span("bbbb")]).wrap().text_size(10.0))
            .child(div().w(30.0).h(5.0)),
    );
    let laid = lay(root, 200.0, 200.0);
    let text = laid.rects().nth(2).expect("the text is laid out");
    // "bbbb" is 20 pixels: no narrower, though the row has 10 to give.
    assert!(text.w >= 20.0, "{text:?}");
    let list = laid.paint(&mut Fixed);
    assert_eq!(runs(&list).len(), 2);
}

#[test]
fn a_text_of_many_looks_that_wraps_is_drawn_in_as_many_lines_as_its_box_was_made_for() {
    // 5.05 px a character: "aaaaaaa bbbbbbbb" is 80.8 px, a little wider than the 80 it is
    // given. 4.6 px a character: "aaaa bbbb" is 41.4 px, a little wider than half of 81.
    let long = || {
        rich([span("aaaaaaa "), span("bbbbbbbb").weight(700)])
            .wrap()
            .text_size(10.1)
    };
    let pages = [
        ("its own width", div().child(long().w(80.0))),
        ("the width of the box it is in", div().w(80.0).child(long())),
        ("its padding", div().child(long().w(88.0).px(4.0))),
        ("its padding in a box", div().w(88.0).child(long().px(4.0))),
        (
            "its border",
            div().child(long().w(82.0).border(1.0, Role::Border)),
        ),
        (
            "what a row leaves it",
            div().row().items_start().w(80.0).child(long()),
        ),
        (
            "a width of a fraction of a pixel",
            div().w(81.0).child(
                rich([span("aaaa "), span("bbbb")])
                    .wrap()
                    .text_size(9.2)
                    .w_pct(50.0),
            ),
        ),
    ];
    for (case, page) in pages {
        // The room above and below the lines that the box has besides them: the border's.
        let room = if case == "its border" { 2.0 } else { 0.0 };
        let laid = lay(page, 200.0, 200.0);
        let height = laid.rects().nth(1).map(|r| r.h);
        let list = laid.paint(&mut Fixed);
        let drawn = runs(&list);
        let mut tops: Vec<f32> = drawn.iter().map(|run| run.origin.y).collect();
        tops.dedup();
        let line = drawn.first().map_or(0.0, |run| run.font.size * 1.25);
        #[allow(clippy::cast_precision_loss)]
        let lines = (line * tops.len() as f32).round();
        assert_eq!(height, Some(lines + room), "{case}: {} lines", tops.len());
    }
}

#[test]
fn a_text_of_many_looks_as_wide_as_its_words_is_drawn_in_one_line_at_any_size() {
    // Its last word is of three parts, each in its own look: its box is as wide as the parts add
    // up to, one after the other, and the word fits there whatever the size makes of the sums.
    for step in 0..600_u16 {
        let size = 7.0 + f32::from(step) * 0.0217;
        let text = rich([
            span("The old build "),
            span("still runs").italic(),
            span("."),
            span("!").weight(700),
        ])
        .wrap()
        .text_size(size);
        let laid = lay(div().row().items_start().child(text), 2000.0, 200.0);
        let list = laid.paint(&mut Fixed);
        let mut tops: Vec<f32> = runs(&list).iter().map(|run| run.origin.y).collect();
        tops.dedup();
        assert_eq!(tops.len(), 1, "size {size}");
    }
}

#[test]
fn line_breaks_in_a_text_of_many_looks_start_new_lines() {
    let text = rich([span("a\n"), span("b").weight(700)]).text_size(8.0);
    let laid = lay(div().child(text), 200.0, 200.0);
    let list = laid.paint(&mut Fixed);
    let drawn: Vec<(&str, f32)> = runs(&list)
        .iter()
        .map(|run| (run.text.as_str(), run.origin.y))
        .collect();
    assert_eq!(drawn, vec![("a", 0.0), ("b", 10.0)]);
}

/// Two faces that sit differently in their lines, as a system face and the terminal's do: at size 10
/// the terminal's is 14 tall with its baseline 12 down (2 below it), the system's 12.5 tall with its
/// baseline 8 down (4.5 below it).
struct Faces;

impl Measure for Faces {
    fn measure(&mut self, font: &Font, text: &str) -> Metrics {
        let (height, ascent) = if font.family == Family::Terminal {
            (1.4, 1.2)
        } else {
            (1.25, 0.8)
        };
        Metrics {
            width: text.chars().count() as f32 * font.size * 0.5,
            height: height * font.size,
            ascent: ascent * font.size,
        }
    }
}

/// Where each run of words stands on, from the top of the page: its top and the ascent of its font.
fn standing(list: &DrawList) -> Vec<f32> {
    runs(list)
        .iter()
        .map(|run| {
            let ascent = if run.font.family == Family::Terminal {
                12.0
            } else {
                8.0
            };
            run.origin.y + ascent
        })
        .collect()
}

#[test]
fn the_parts_of_a_line_that_sit_differently_in_their_lines_stand_on_one_baseline() {
    let text = rich([span("make "), span("check").family(Family::Terminal)])
        .family(Family::System)
        .text_size(10.0);
    let laid = layout(div().child(text), Size::new(200.0, 100.0), 1.0, &mut Faces);
    let list = laid.paint(&mut Faces);
    let on = standing(&list);
    assert_eq!(on.len(), 2, "{on:?}");
    assert!((on[0] - on[1]).abs() < 0.01, "{on:?}");
    // One piece is put down by what the other reaches higher.
    let tops: Vec<f32> = runs(&list).iter().map(|run| run.origin.y).collect();
    assert!((tops[0] - tops[1] - 4.0).abs() < 0.01, "{tops:?}");
}

#[test]
fn a_line_is_as_high_as_its_parts_reach_above_the_baseline_and_below_it_and_a_row_stands_on_it() {
    let root = div()
        .row()
        .items_baseline()
        .child(
            rich([span("make "), span("check").family(Family::Terminal)])
                .family(Family::System)
                .text_size(10.0),
        )
        .child(crate::text("beside").family(Family::System).text_size(10.0));
    let laid = layout(root, Size::new(200.0, 100.0), 1.0, &mut Faces);
    let boxes: Vec<Rect> = laid.rects().collect();
    // 12 above the baseline (the terminal's face) and 4.5 below it (the system's): 16.5, where the
    // taller of the faces is 14.
    assert!((boxes[1].h - 16.5).abs() <= 0.5, "{:?}", boxes[1]);
    let list = laid.paint(&mut Faces);
    let on = standing(&list);
    assert_eq!(on.len(), 3, "{on:?}");
    assert!(
        on.windows(2).all(|pair| (pair[0] - pair[1]).abs() <= 0.5),
        "{on:?}"
    );
}
