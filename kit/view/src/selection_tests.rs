//! The engine's guards for selecting the words of a page. The host's measuring is a fixed-width
//! stand-in (every character half the size wide) and its letters a small one: a mark over a letter
//! and what is joined to an emoji go with it.

use crate::{
    Align, Copied, DrawList, Family, Font, Id, Laid, Letters, Measure, Metrics, Paint, Point, Rect,
    Role, RowMark, Selection, Size, Taken, Unit, div, layout, region_at, rich, span, text,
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

struct Plain;

impl Letters for Plain {
    fn graphemes(&self, text: &str) -> Vec<usize> {
        let mut out = Vec::new();
        let mut joined = false;
        for (at, c) in text.char_indices() {
            let goes_on = matches!(c, '\u{300}'..='\u{36f}' | '\u{200d}' | '\u{fe0f}');
            if !goes_on && !joined {
                out.push(at);
            }
            joined = c == '\u{200d}';
        }
        out.push(text.len());
        out
    }

    fn word_at(&self, text: &str, at: usize) -> (usize, usize) {
        let word = |c: char| c.is_alphanumeric();
        let from = text[..at]
            .char_indices()
            .rev()
            .take_while(|(_, c)| word(*c))
            .last()
            .map_or(at, |(found, _)| found);
        let to = text[at..]
            .find(|c: char| !word(c))
            .map_or(text.len(), |found| at + found);
        (from, to)
    }
}

/// Text of size 10: a character is 5 pixels wide and a line 12.5 tall.
fn words(content: &str) -> crate::Element {
    text(content).text_size(10.0)
}

fn lay(root: crate::Element) -> Laid {
    layout(root, Size::new(200.0, 400.0), 1.0, &mut Fixed)
}

fn begin(laid: &Laid, x: f32, y: f32, unit: Unit) -> Selection {
    Selection::begin(laid, Point::new(x, y), unit, &mut Fixed, &Plain).expect("a region there")
}

/// What a press at `from` and a drag to `to` select.
fn drag(laid: &Laid, from: (f32, f32), to: (f32, f32)) -> Selection {
    let mut selection = begin(laid, from.0, from.1, Unit::Letter);
    selection.extend(laid, Point::new(to.0, to.1), &mut Fixed, &Plain);
    selection
}

/// The words the page has of what is selected, and a `[from-to]` for the rows it has not, with
/// `key@at` at an end that is one of the selection's.
fn copied(selection: &Selection, laid: &Laid) -> String {
    let mut out = String::new();
    for Copied { between, taken } in selection.copied(laid) {
        out.push_str(&between);
        match taken {
            Taken::Words(words) => out.push_str(&words),
            Taken::Rows {
                from,
                to,
                first,
                last,
                ..
            } => {
                let marked = |mark: Option<RowMark>| {
                    mark.map_or_else(String::new, |mark| format!(" {}@{}", mark.key, mark.at))
                };
                let to = to.map_or_else(|| "end".to_owned(), |to| to.to_string());
                let (first, last) = (marked(first), marked(last));
                out.push_str(&format!("[{from}{first}-{to}{last}]"));
            }
        }
    }
    out
}

fn all(root: crate::Element) -> String {
    let laid = lay(root);
    let mut selection = begin(&laid, 1.0, 1.0, Unit::Letter);
    selection.all(&laid);
    copied(&selection, &laid)
}

/// The grounds of what is selected, as they are drawn.
fn grounds(mut laid: Laid, selection: &Selection) -> Vec<Rect> {
    laid.highlight(Some(selection), 1.0);
    let list: DrawList = laid.paint(&mut Fixed);
    list.items
        .iter()
        .filter_map(|item| match item {
            Paint::Quad(quad) if quad.fill == Some(Role::Selection.solid()) => Some(quad.rect),
            _ => None,
        })
        .collect()
}

#[test]
fn only_the_words_of_a_box_that_says_so_are_in_a_region() {
    let laid = lay(div()
        .child(words("title"))
        .child(div().selectable(true).child(words("body"))));
    assert_eq!(region_at(&laid, Point::new(1.0, 1.0)), None);
    assert!(region_at(&laid, Point::new(1.0, 14.0)).is_some());
    // The outermost box that says so is the region, unless one between says not.
    let nested = lay(div()
        .selectable(true)
        .child(words("outer"))
        .child(div().selectable(true).child(words("inner")))
        .child(
            div()
                .selectable(false)
                .child(words("button"))
                .child(div().selectable(true).child(words("own"))),
        ));
    let outer = region_at(&nested, Point::new(1.0, 1.0));
    assert_eq!(region_at(&nested, Point::new(1.0, 14.0)), outer);
    assert_eq!(region_at(&nested, Point::new(1.0, 27.0)), None);
    assert_ne!(region_at(&nested, Point::new(1.0, 40.0)), outer);
    assert!(region_at(&nested, Point::new(1.0, 40.0)).is_some());
}

#[test]
fn a_column_is_lines_a_row_is_words_and_a_grid_is_a_table() {
    let table = div()
        .grid([crate::Track::Fr(1.0), crate::Track::Fr(1.0)])
        .child(words("a"))
        .child(words("b"))
        .child(words("c"))
        .child(words("d"));
    let item = div()
        .row()
        .child(words("\u{2022}"))
        .child(div().child(words("one")).child(words("two")));
    let page = div()
        .selectable(true)
        .child(table)
        .child(item)
        .child(div().selectable(false).child(words("left out")))
        .child(words("end"));
    assert_eq!(all(page), "a\tb\nc\td\n\u{2022} one\ntwo\nend");
}

#[test]
fn a_box_says_what_goes_between_its_children() {
    // Code drawn in two texts, the first ending in its own line break: no second one.
    let code = div().child(words("first\n")).child(words("second"));
    let page = div()
        .selectable(true)
        .copy_between("\n\n")
        .child(words("para"))
        .child(code)
        .child(words(""))
        .child(words("after"));
    assert_eq!(all(page), "para\n\nfirst\nsecond\n\nafter");
}

#[test]
fn text_that_wraps_is_copied_whole_and_text_that_is_cut_is_copied_past_its_cut() {
    // 50 pixels: ten characters to a line.
    let narrow =
        |text: crate::Element| lay(div().child(div().w(50.0).selectable(true).child(text)));
    let wrapped = narrow(words("alpha beta  gamma").wrap());
    let selection = drag(&wrapped, (1.0, 1.0), (49.0, 14.0));
    assert_eq!(copied(&selection, &wrapped), "alpha beta  gamma");
    // The grounds are each line's words, and no more.
    let under: Vec<(f32, f32)> = grounds(wrapped, &selection)
        .iter()
        .map(|ground| (ground.x, ground.w))
        .collect();
    assert_eq!(under, [(0.0, 50.0), (0.0, 25.0)]);
    let cut = narrow(words("alpha beta gamma").truncate());
    // Past the "…": the end of the words.
    let selection = drag(&cut, (1.0, 1.0), (60.0, 1.0));
    assert_eq!(copied(&selection, &cut), "alpha beta gamma");
    let under: Vec<(f32, f32)> = grounds(cut, &selection)
        .iter()
        .map(|ground| (ground.x, ground.w))
        .collect();
    assert_eq!(under, [(0.0, 50.0)]);
}

#[test]
fn a_double_click_takes_a_word_a_triple_click_a_line_and_a_drag_goes_by_them() {
    let laid = lay(div()
        .selectable(true)
        .child(words("alpha beta"))
        .child(words("gamma delta")));
    let word = begin(&laid, 34.0, 1.0, Unit::Word);
    assert_eq!(copied(&word, &laid), "beta");
    let line = begin(&laid, 34.0, 1.0, Unit::Paragraph);
    assert_eq!(copied(&line, &laid), "alpha beta");
    let mut dragged = begin(&laid, 34.0, 1.0, Unit::Word);
    dragged.extend(&laid, Point::new(8.0, 14.0), &mut Fixed, &Plain);
    assert_eq!(copied(&dragged, &laid), "beta\ngamma");
    // Back before the word the click took: it stays in.
    dragged.extend(&laid, Point::new(8.0, 1.0), &mut Fixed, &Plain);
    assert_eq!(copied(&dragged, &laid), "alpha beta");
}

#[test]
fn a_point_off_the_words_is_the_nearest_place_among_them() {
    let laid = lay(div()
        .selectable(true)
        .p(10.0)
        .child(words("alpha"))
        .child(words("beta")));
    let selection = drag(&laid, (16.0, 11.0), (190.0, 300.0));
    assert_eq!(copied(&selection, &laid), "lpha\nbeta");
    let back = drag(&laid, (190.0, 300.0), (0.0, 0.0));
    assert_eq!(copied(&back, &laid), "alpha\nbeta");
    // Beside a line: its start or its end.
    let line = drag(&laid, (0.0, 14.0), (190.0, 14.0));
    assert_eq!(copied(&line, &laid), "alpha");
}

#[test]
fn a_click_is_a_place_that_shift_and_a_click_extends_from() {
    let laid = lay(div().selectable(true).child(words("alpha beta")));
    let mut selection = begin(&laid, 10.0, 1.0, Unit::Letter);
    assert!(selection.is_empty());
    assert!(selection.copied(&laid).is_empty());
    assert!(grounds(laid.clone(), &selection).is_empty());
    selection.extend(&laid, Point::new(40.0, 1.0), &mut Fixed, &Plain);
    assert_eq!(copied(&selection, &laid), "pha be");
    assert!(selection.holds(&laid, Point::new(20.0, 6.0), &mut Fixed));
    assert!(!selection.holds(&laid, Point::new(45.0, 6.0), &mut Fixed));
}

#[test]
fn a_point_and_the_ground_up_to_it_agree_on_every_letter() {
    // Turkish letters, one of them written as two characters, and an emoji of three.
    let content = "I\u{307}g\u{306}de \u{15f}u\u{131} \u{1f469}\u{200d}\u{1f4bb} e\u{301}t";
    let places = Plain.graphemes(content);
    for (scale, align) in [(1.0, Align::Start), (2.0, Align::Center)] {
        let laid = layout(
            div().selectable(true).child(words(content).align(align)),
            Size::new(200.0 * scale, 100.0 * scale),
            scale,
            &mut Fixed,
        );
        let chars = |to: usize| content[..to].chars().count() as f32 * 5.0;
        let left = match align {
            Align::Center => (200.0 - chars(content.len())) / 2.0,
            _ => 0.0,
        };
        for &from in &places {
            for &to in places.iter().filter(|&&to| to > from) {
                let selection = drag(&laid, (left + chars(from), 1.0), (left + chars(to), 1.0));
                assert_eq!(copied(&selection, &laid), content[from..to]);
                // Its box is of whole pixels and the line in the middle of it: the ground is
                // where the words are, down as across.
                let under: Vec<(f32, f32, f32)> = grounds(laid.clone(), &selection)
                    .iter()
                    .map(|ground| (ground.x, ground.w, ground.h))
                    .collect();
                assert_eq!(
                    under,
                    [(
                        (left + chars(from)) * scale,
                        (chars(to) - chars(from)) * scale,
                        12.5 * scale
                    )]
                );
            }
        }
    }
}

#[test]
fn the_parts_of_a_text_of_many_looks_are_one_run_of_words() {
    let paragraph = rich([
        span("one "),
        span("two").weight(700),
        span(", three four "),
        span("five").family(Family::Terminal),
    ])
    .text_size(10.0)
    .wrap();
    let laid = lay(div().child(div().w(80.0).selectable(true).child(paragraph)));
    let selection = drag(&laid, (21.0, 1.0), (79.0, 14.0));
    assert_eq!(copied(&selection, &laid), "two, three four five");
}

/// A long list of rows of one line each, the ones from `made` built, of `count`.
fn list(
    count: u32,
    made: std::ops::Range<u32>,
    words_of: impl Fn(u32) -> String,
) -> crate::Element {
    let mut rows = div()
        .id(Id::named("rows"))
        .selectable(true)
        .list_box()
        .scroll()
        .h(100.0)
        .child(div().h(made.start as f32 * 20.0).no_shrink());
    for index in made.clone() {
        let said = words_of(index);
        rows = rows.child(
            div()
                .h(20.0)
                .no_shrink()
                .row_of(index, said.clone())
                .child(words(&said)),
        );
    }
    rows.child(div().h((count - made.end) as f32 * 20.0).no_shrink())
}

fn numbered(index: u32) -> String {
    format!("row {index}")
}

#[test]
fn a_long_list_copies_the_rows_it_has_not_built_by_where_they_are() {
    let laid = lay(list(100, 0..8, numbered));
    let mut selection = drag(&laid, (20.0, 30.0), (20.0, 50.0));
    assert_eq!(copied(&selection, &laid), "1\nrow ");
    // Scrolled far down: the rows of the ends are gone, and the list is asked for them, by their
    // keys and where in their words the selection begins and ends.
    let far = lay(list(100, 0..8, numbered).scrolled(0.0, 50.0 * 20.0));
    let far_rows = lay(list(100, 48..58, numbered).scrolled(0.0, 50.0 * 20.0));
    assert!(selection.keep(&far));
    assert!(selection.keep(&far_rows));
    assert_eq!(copied(&selection, &far_rows), "[1 row 1@4-2 row 2@4]");
    selection.extend(&far_rows, Point::new(25.0, 10.0), &mut Fixed, &Plain);
    assert!(selection.keep(&far_rows));
    assert_eq!(
        copied(&selection, &far_rows),
        "[1 row 1@4-47]\nrow 48\nrow 49\nrow 5"
    );
    selection.all(&far_rows);
    assert_eq!(
        copied(&selection, &far_rows),
        "[0-47]\nrow 48\nrow 49\nrow 50\nrow 51\nrow 52\nrow 53\nrow 54\nrow 55\nrow 56\nrow 57\n[58-end]"
    );
}

#[test]
fn rows_put_in_before_a_selection_move_it_and_words_that_change_drop_it() {
    let laid = lay(list(3, 0..3, numbered));
    let mut selection = drag(&laid, (0.0, 30.0), (15.0, 50.0));
    assert_eq!(copied(&selection, &laid), "row 1\nrow");
    // Two rows put in at the top.
    let pushed = lay(list(5, 0..5, |index| match index {
        0 | 1 => format!("new {index}"),
        index => numbered(index - 2),
    }));
    assert!(selection.keep(&pushed));
    assert_eq!(copied(&selection, &pushed), "row 1\nrow");
    assert_eq!(grounds(pushed, &selection).len(), 2);
}

#[test]
fn an_answer_that_grows_keeps_what_is_selected_and_one_that_changes_drops_it() {
    let page = |said: &str| lay(div().selectable(true).child(words(said).wrap()));
    let laid = page("alpha beta");
    let mut selection = drag(&laid, (0.0, 1.0), (25.0, 1.0));
    assert!(selection.keep(&page("alpha beta gamma delta")));
    assert_eq!(copied(&selection, &laid), "alpha");
    assert!(!selection.keep(&page("alpine beta")));
    assert!(!selection.keep(&lay(div().child(words("alpha beta")))));
}

#[test]
fn the_ground_of_what_is_selected_is_under_the_words_and_over_their_own() {
    let code = rich([span("ab"), span("cd").bg(Role::Border)]).text_size(10.0);
    let mut laid = lay(div().selectable(true).child(code));
    let mut selection = begin(&laid, 0.0, 1.0, Unit::Letter);
    selection.all(&laid);
    laid.highlight(Some(&selection), 0.5);
    let list = laid.paint(&mut Fixed);
    let drawn: Vec<String> = list
        .items
        .iter()
        .map(|item| match item {
            Paint::Quad(quad) if quad.fill == Some(Role::Selection.alpha(0.5)) => "selected".into(),
            Paint::Quad(_) => "ground".into(),
            Paint::Text(run) => run.text.clone(),
            _ => "other".into(),
        })
        .collect();
    assert_eq!(drawn, ["selected", "ab", "ground", "selected", "cd"]);
    laid.highlight(None, 1.0);
    assert_eq!(laid.paint(&mut Fixed).items.len(), 3);
}

#[test]
fn all_the_words_are_held_against_what_they_were() {
    let page = |said: &str| lay(div().selectable(true).child(words(said).wrap()));
    let laid = page("alpha beta");
    let mut selection = begin(&laid, 1.0, 1.0, Unit::Letter);
    selection.all(&laid);
    assert!(selection.keep(&page("alpha beta gamma")));
    // Other words in the same box, the same ends, are not what was selected.
    assert!(!selection.keep(&page("omega beta gamma")));
}

#[test]
fn a_region_with_no_name_that_the_page_puts_elsewhere_is_found_by_its_words() {
    let answer = || div().selectable(true).child(words("alpha beta"));
    let laid = lay(div().child(answer()));
    let mut selection = drag(&laid, (0.0, 1.0), (25.0, 1.0));
    let under_a_banner = lay(div().child(words("banner")).child(answer()));
    assert!(selection.keep(&under_a_banner));
    assert_eq!(copied(&selection, &under_a_banner), "alpha");
    // A new box of other words where it stood is not it.
    let other = lay(div()
        .child(div().selectable(true).child(words("gamma")))
        .child(answer()));
    assert!(selection.keep(&other));
    assert_eq!(copied(&selection, &other), "alpha");
}

#[test]
fn two_presses_on_the_end_of_a_word_take_the_word_under_the_pointer() {
    let laid = lay(div().selectable(true).child(words("alpha beta")));
    // The right half of the last letter of "alpha": nearer the space's edge than the letter's.
    let selection = begin(&laid, 24.0, 1.0, Unit::Word);
    assert_eq!(copied(&selection, &laid), "alpha");
}
