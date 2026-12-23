//! Selecting the words of a page with the pointer, under the host with no screen: what a press
//! and a drag come to, what the page is told of them, the keys and the menu that copy, and the drag
//! past an edge that scrolls on. Heavy: the interpreter is compiled and run (`make check-heavy`).

use pencere_view::{Button, Cursor, Event, Input, Key, MenuEntry, Mods, Paint, Point, Press, Rect};

use crate::headless::{Calls, Error, Headless};

/// A page whose column says its words can be selected (where `selectable`), with a link, a button,
/// a row that is dragged, a command of its own on the system's copy and an editor beside it all. It
/// writes what it was told of at its foot.
fn page(selectable: bool) -> Result<Headless<Calls>, Error> {
    let source = r#"
local seen = {}
return {
    render = function()
        local words = pencere.div():id("words"):col():p(10)
        if SELECTABLE then
            words:selectable()
        end
        words:child(pencere.text("alpha beta"):id("first"))
        words:child(pencere.rich({ pencere.span("see "), pencere.span("docs"):link("docs") }):id("link"))
        words:child(pencere.div():press("button"):child(pencere.text("press me"):id("label")))
        return pencere.div():col():size_full():command("mine", "Mine", "cmd+c")
            :child(words)
            :child(pencere.div():draggable("row"):child(pencere.text("drag me")))
            :child(pencere.editor("e", {}):h(40))
            :child(pencere.text(table.concat(seen, " ")):id("seen"))
    end,
    handle = function(event)
        if event.type == "command" then
            seen[#seen + 1] = "command"
            return true
        end
        return false
    end,
}
"#
    .replace("SELECTABLE", if selectable { "true" } else { "false" });
    Headless::script(source).size(400.0, 300.0).open()
}

/// A press and its release at `at` with `button`, the `count`th of a run of them.
fn press(page: &mut Headless<Calls>, at: Point, button: Button, count: u32) -> Result<(), Error> {
    page.pointer(Input::Press {
        at,
        button,
        mods: Mods::default(),
        count,
    })?;
    page.pointer(Input::Release {
        at,
        button,
        mods: Mods::default(),
    })
}

fn bounds<P>(page: &Headless<P>, name: &str) -> Rect
where
    P: crate::headless::Peer,
{
    page.bounds(name).expect("on the page")
}

/// A point `across` into the element named `name`, on its first line.
fn at(page: &Headless<Calls>, name: &str, across: f32) -> Point {
    let found = bounds(page, name);
    Point::new(found.x + across, found.y + found.h / 2.0)
}

fn end(page: &Headless<Calls>, name: &str) -> Point {
    let found = bounds(page, name);
    at(page, name, found.w - 1.0)
}

/// A point on the link of the line named `link`, just inside the run of its words.
fn on_link(page: &Headless<Calls>) -> Point {
    let x = page
        .list()
        .items
        .iter()
        .find_map(|item| match item {
            Paint::Text(run) if run.text == "docs" => Some(run.origin.x),
            _ => None,
        })
        .expect("the link is drawn");
    let line = bounds(page, "link");
    Point::new(x + 4.0, line.y + line.h / 2.0)
}

/// What the page was told of the pointer since `from`, in short.
fn told(page: &Headless<Calls>, from: usize) -> Vec<&'static str> {
    page.told()[from..]
        .iter()
        .filter_map(|event| match event {
            Event::Input(Input::Press { .. }) => Some("press"),
            Event::Input(Input::Move { .. }) => Some("move"),
            Event::Input(Input::Release { .. }) => Some("release"),
            Event::Input(Input::Leave) | Event::PressTaken => Some("leave"),
            _ => None,
        })
        .collect()
}

fn command_a() -> Press {
    Press::new(
        Key::Character('a'),
        Mods {
            command: true,
            ..Mods::default()
        },
    )
}

fn command_c() -> Press {
    Press::new(
        Key::Character('c'),
        Mods {
            command: true,
            ..Mods::default()
        },
    )
}

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn a_click_is_the_pages_and_a_drag_is_a_selection_the_page_is_left_by() -> Result<(), Error> {
    let mut page = page(true)?;
    let link = on_link(&page);
    let before = page.told().len();
    page.click_at(link)?;
    assert_eq!(told(&page, before), ["press", "release"]);
    assert_eq!(page.selected_text(), None);

    let before = page.told().len();
    let from = at(&page, "first", 0.0);
    page.drag_between(from, end(&page, "link"))?;
    assert_eq!(told(&page, before), ["press", "leave"]);
    assert_eq!(
        page.selected_text().as_deref(),
        Some("alpha beta\nsee docs")
    );
    // A press that moves less than a drag does is a click still.
    let before = page.told().len();
    page.drag_between(link, Point::new(link.x + 2.0, link.y))?;
    assert!(told(&page, before).ends_with(&["release"]));
    assert_eq!(page.selected_text(), None);
    Ok(())
}

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn a_page_with_no_box_that_says_so_is_told_all_it_was() -> Result<(), Error> {
    let mut page = page(false)?;
    let before = page.told().len();
    page.drag_between(at(&page, "first", 0.0), end(&page, "link"))?;
    let heard = told(&page, before);
    assert_eq!(heard.first(), Some(&"press"));
    assert_eq!(heard.last(), Some(&"release"));
    assert!(!heard.contains(&"leave"));
    assert_eq!(page.selected_text(), None);
    Ok(())
}

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn the_pages_command_is_the_pages_while_nothing_is_selected_and_the_copy_is_the_selections()
-> Result<(), Error> {
    let mut page = page(true)?;
    assert!(page.page().binds(command_c()));
    page.key(command_c())?;
    assert!(page.words().contains(&"command"));
    assert_eq!(page.pasteboard(), None);

    page.drag_between(at(&page, "first", 0.0), end(&page, "first"))?;
    let before = page.words().join("|");
    assert!(page.page().binds(command_c()));
    page.key(command_c())?;
    assert_eq!(page.pasteboard(), Some("alpha beta"));
    assert!(page.copies().last().is_some_and(|copy| copy.by_person));
    assert_eq!(page.words().join("|"), before);
    // Select-all takes the region the selection is in.
    page.key(Press::new(
        Key::Character('a'),
        Mods {
            command: true,
            ..Mods::default()
        },
    ))?;
    assert_eq!(
        page.selected_text().as_deref(),
        Some("alpha beta\nsee docs\npress me")
    );
    Ok(())
}

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn two_clicks_take_a_word_three_a_line_and_shift_takes_the_words_up_to_it() -> Result<(), Error> {
    let mut page = page(true)?;
    let first = at(&page, "first", 2.0);
    let twice = |page: &mut Headless<Calls>, at: Point, count: u32| -> Result<(), Error> {
        for count in 1..=count {
            press(page, at, Button::Left, count)?;
        }
        Ok(())
    };
    twice(&mut page, first, 2)?;
    assert_eq!(page.selected_text().as_deref(), Some("alpha"));
    twice(&mut page, first, 3)?;
    assert_eq!(page.selected_text().as_deref(), Some("alpha beta"));
    page.click_at(first)?;
    assert_eq!(page.selected_text(), None);
    let shift = Mods {
        shift: true,
        ..Mods::default()
    };
    page.click_holding(end(&page, "link"), shift)?;
    assert!(
        page.selected_text()
            .is_some_and(|words| words.ends_with("beta\nsee docs"))
    );
    // On what answers a press two clicks are the page's.
    let label = at(&page, "label", 2.0);
    twice(&mut page, label, 2)?;
    assert_eq!(page.selected_text(), None);
    Ok(())
}

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn what_is_dragged_is_dragged_as_before_and_an_editor_that_takes_the_keyboard_ends_the_selection()
-> Result<(), Error> {
    let mut page = page(true)?;
    page.drag_between(at(&page, "first", 0.0), end(&page, "first"))?;
    let before = page.told().len();
    let row = at(&page, "row", 2.0);
    page.drag_between(row, Point::new(row.x + 40.0, row.y))?;
    let heard = told(&page, before);
    assert_eq!(heard.last(), Some(&"release"));
    assert!(!heard.contains(&"leave"));
    // A press on a row that is dragged leaves the words as they were.
    assert_eq!(page.selected_text().as_deref(), Some("alpha beta"));
    let editor = at(&page, "e", 5.0);
    page.click_at(editor)?;
    assert_eq!(page.selected_text(), None);
    Ok(())
}

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn the_pointer_is_the_text_one_over_words_and_the_hand_over_a_link() -> Result<(), Error> {
    let mut page = page(true)?;
    page.move_to(at(&page, "first", 2.0))?;
    assert_eq!(page.cursor(), Some(Cursor::Text));
    page.move_to(on_link(&page))?;
    assert_eq!(page.cursor(), Some(Cursor::Pointer));
    // What answers a press keeps the page's own shape.
    page.move_to(at(&page, "label", 2.0))?;
    assert_eq!(page.cursor(), Some(Cursor::Arrow));
    page.move_to(at(&page, "seen", 2.0))?;
    assert_eq!(page.cursor(), Some(Cursor::Arrow));
    Ok(())
}

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn a_right_press_on_what_is_selected_offers_to_copy_it_where_the_page_shows_no_menu()
-> Result<(), Error> {
    let mut page = page(true)?;
    page.drag_between(at(&page, "first", 0.0), end(&page, "first"))?;
    // Beside the selection there is no menu.
    let label = at(&page, "label", 2.0);
    press(&mut page, label, Button::Right, 1)?;
    assert!(page.menu().is_none());
    let first = at(&page, "first", 2.0);
    press(&mut page, first, Button::Right, 1)?;
    let titles: Vec<&str> = page
        .menu()
        .expect("a menu")
        .entries
        .iter()
        .filter_map(|entry| match entry {
            MenuEntry::Item { title, .. } => Some(title.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(titles, ["Copy"]);
    page.pick(0)?;
    assert_eq!(page.pasteboard(), Some("alpha beta"));

    let mut own = Headless::script(
        r#"
return {
    render = function()
        return pencere.div():col():selectable():child(pencere.text("alpha beta"):id("first"))
    end,
    handle = function(event)
        if event.type == "press" and event.button == "right" then
            pencere.menu({ at = { x = event.x, y = event.y }, entries = { { title = "Mine" } } })
        end
    end,
}
"#,
    )
    .size(400.0, 300.0)
    .open()?;
    own.drag_between(at(&own, "first", 0.0), end(&own, "first"))?;
    let first = at(&own, "first", 2.0);
    press(&mut own, first, Button::Right, 1)?;
    assert!(matches!(
        own.menu().expect("the page's").entries.as_slice(),
        [MenuEntry::Item { title, .. }] if title == "Mine"
    ));
    Ok(())
}

/// A list of forty lines in a box that shows a few, and a button under it.
const LONG: &str = r#"
local lines = {}
for index = 1, 40 do
    lines[index] = "line " .. index
end
local said = "last"
return {
    render = function()
        local list = pencere.div():id("list"):col():h(100):scroll():selectable()
        for _, line in ipairs(lines) do
            list:child(pencere.text(line):id(line):no_shrink())
        end
        list:child(pencere.text(said):id("said"):no_shrink())
        return pencere.div():col():size_full():child(list)
    end,
    handle = function(event)
        if event.type == "key" and event.key == "m" then
            said = said .. " more"
            return true
        elseif event.type == "key" and event.key == "c" then
            lines[1] = "changed"
            return true
        end
        return false
    end,
}
"#;

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn a_drag_held_past_an_edge_scrolls_on_and_takes_what_comes_under_it() -> Result<(), Error> {
    let mut page = Headless::script(LONG).size(400.0, 300.0).open()?;
    let from = at(&page, "line 1", 0.0);
    page.hold_drag_between(from, Point::new(from.x + 200.0, 140.0))?;
    let offset = |page: &Headless<Calls>| page.scroll_extent("list").expect("it scrolls").offset.y;
    let (first, taken) = (offset(&page), page.selected_text().expect("selected"));
    // The pointer stands still and the box goes on.
    page.advance(0.5)?;
    let then = offset(&page);
    assert!(then > first + 100.0, "{first} then {then}");
    let more = page.selected_text().expect("selected");
    assert!(more.len() > taken.len() && more.starts_with("line 1\nline 2"));
    page.let_go()?;
    let after = offset(&page);
    page.advance(0.5)?;
    assert!((offset(&page) - after).abs() < 0.5);
    Ok(())
}

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn a_page_built_again_keeps_the_selection_while_the_words_up_to_its_end_are_the_same()
-> Result<(), Error> {
    let mut page = Headless::script(LONG).size(400.0, 300.0).open()?;
    page.drag_between(at(&page, "line 1", 0.0), end(&page, "line 2"))?;
    let taken = page.selected_text().expect("selected");
    let type_key = |page: &mut Headless<Calls>, key: char| {
        page.key(Press::new(Key::Character(key), Mods::default()))
    };
    type_key(&mut page, 'm')?;
    assert_eq!(page.selected_text().as_ref(), Some(&taken));
    type_key(&mut page, 'c')?;
    assert_eq!(page.selected_text(), None);
    Ok(())
}

/// A long list of `count` rows in a box that can be selected, where a key puts rows in before the
/// first, takes the first away or copies or clears the selection by the page's own words.
const LIST: &str = r#"
local count, before, gone = 10000, 0, 0
local function name(i)
    if i <= before then
        return "new " .. i
    end
    return "row " .. (i - before + gone)
end
return {
    render = function()
        local rows = pencere.Rows.even(count, 20)
        return pencere.div():col():size_full()
            :child(pencere.div():id("list"):col():h(200):scroll():selectable()
                :list(rows, function(i) return pencere.div():h(20):no_shrink():child(pencere.text(name(i))) end,
                    { key = name, words = name }))
    end,
    handle = function(event)
        if event.type == "key" and event.key == "p" then
            before, count = before + 50, count + 50
        elseif event.type == "key" and event.key == "d" then
            gone, count = gone + 1, count - 1
        elseif event.type == "key" and event.key == "y" then
            pencere.copy(pencere.selection() or "nothing")
            return false
        elseif event.type == "key" and event.key == "u" then
            pencere.copy_selection()
            return false
        elseif event.type == "key" and event.key == "x" then
            pencere.clear_selection()
            return false
        else
            return false
        end
        return true
    end,
}
"#;

/// Where the words `said` are drawn.
fn drawn(page: &Headless<Calls>, said: &str) -> Point {
    page.list()
        .items
        .iter()
        .find_map(|item| match item {
            Paint::Text(run) if run.text == said => Some(run.origin),
            _ => None,
        })
        .unwrap_or_else(|| panic!("{said:?} is not drawn: {:?}", page.words()))
}

/// A list with the rows "row `from`" to "row `to`" selected: dragged over at the top, then, the
/// box scrolled far down, shift and a click past the end of the last.
fn selected_rows(from: u32, to: u32) -> Result<Headless<Calls>, Error> {
    let mut page = Headless::script(LIST).size(400.0, 300.0).open()?;
    let first = drawn(&page, &format!("row {from}"));
    let second = drawn(&page, &format!("row {}", from + 1));
    page.drag_between(
        Point::new(first.x, first.y + 2.0),
        Point::new(second.x + 200.0, second.y + 2.0),
    )?;
    page.scroll_to("list", (to - 3) as f32 * 20.0)?;
    let last = drawn(&page, &format!("row {to}"));
    page.click_holding(
        Point::new(last.x + 200.0, last.y + 2.0),
        Mods {
            shift: true,
            ..Mods::default()
        },
    )?;
    Ok(page)
}

fn lines(from: u32, to: u32) -> String {
    (from..=to)
        .map(|row| format!("row {row}"))
        .collect::<Vec<_>>()
        .join("\n")
}

fn key(page: &mut Headless<Calls>, key: char) -> Result<(), Error> {
    page.key(Press::new(Key::Character(key), Mods::default()))?;
    Ok(())
}

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn a_copy_of_a_long_list_has_every_row_once_and_in_order_the_ones_never_built_too()
-> Result<(), Error> {
    let mut page = selected_rows(1, 9000)?;
    page.key(command_c())?;
    assert_eq!(page.pasteboard(), Some(lines(1, 9000).as_str()));
    assert!(page.copies().last().is_some_and(|copy| copy.by_person));
    // The page's own words for it, and its own copy of it, are the same.
    key(&mut page, 'u')?;
    assert_eq!(page.pasteboard(), Some(lines(1, 9000).as_str()));
    key(&mut page, 'y')?;
    assert_eq!(page.pasteboard(), Some(lines(1, 9000).as_str()));
    key(&mut page, 'x')?;
    assert_eq!(page.selected_text(), None);
    key(&mut page, 'y')?;
    assert_eq!(page.pasteboard(), Some("nothing"));
    Ok(())
}

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn rows_put_in_before_the_selection_leave_it_on_the_same_words() -> Result<(), Error> {
    // With the ends on the page.
    let mut page = Headless::script(LIST).size(400.0, 300.0).open()?;
    let first = drawn(&page, "row 2");
    let second = drawn(&page, "row 4");
    page.drag_between(
        Point::new(first.x, first.y + 2.0),
        Point::new(second.x + 200.0, second.y + 2.0),
    )?;
    key(&mut page, 'p')?;
    // The rows are fifty further down now, and the selection went with them.
    page.scroll_to("list", 50.0 * 20.0)?;
    assert_eq!(page.selected_text().as_deref(), Some(lines(2, 4).as_str()));
    page.key(command_c())?;
    assert_eq!(page.pasteboard(), Some(lines(2, 4).as_str()));
    // With an end far from the page.
    let mut page = selected_rows(2, 500)?;
    key(&mut page, 'p')?;
    page.key(command_c())?;
    assert_eq!(page.pasteboard(), Some(lines(2, 500).as_str()));
    Ok(())
}

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn a_row_that_was_an_end_of_the_selection_and_is_gone_takes_it_away() -> Result<(), Error> {
    let mut page = selected_rows(1, 500)?;
    key(&mut page, 'd')?;
    page.key(command_c())?;
    assert_eq!(page.pasteboard(), None);
    assert_eq!(page.selected_text(), None);
    Ok(())
}

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn a_long_list_that_can_be_selected_is_refused_without_its_words() -> Result<(), Error> {
    let source = r#"
return {
    render = function()
        return pencere.div():col():size_full():selectable()
            :child(pencere.div():id("list"):col():h(100):scroll()
                :list(pencere.Rows.even(10, 20), function(i) return pencere.text("row " .. i) end))
    end,
}
"#;
    let Err(why) = Headless::script(source).size(400.0, 300.0).open() else {
        panic!("it opened");
    };
    assert!(
        format!("{why}").contains("the long list list can be selected"),
        "{why}"
    );
    Ok(())
}

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn a_long_list_that_says_other_words_than_its_rows_draw_is_told_for_a_test() -> Result<(), Error> {
    let page_of = |said: &str, selectable: &str| {
        let source = r#"
return {
    render = function()
        local function name(i) return "row " .. i end
        return pencere.div():col():size_full()
            :child(pencere.div():id("list"):col():h(100):scroll():selectable(SELECTABLE)
                :list(pencere.Rows.even(10, 20),
                    function(i) return pencere.div():row():h(20):no_shrink():child(pencere.text("row")):child(pencere.text(tostring(i))) end,
                    { key = name, words = function(i) return SAID end }))
    end,
}
"#
        .replace("SAID", said)
        .replace("SELECTABLE", selectable);
        Headless::script(source).size(400.0, 300.0).open()
    };
    let page = |said: &str| page_of(said, "true");
    assert!(page("name(i)")?.check_words().is_empty());
    let wrong = page(r#""row" .. i"#)?;
    let found = wrong.check_words().first().expect("told");
    assert_eq!(
        (found.row, found.drawn.as_str(), found.said.as_str()),
        (0, "row 1", "row1")
    );
    // A list none of whose words can be selected is never copied: they are not looked at.
    assert_eq!(page_of(r#""row" .. i"#, "false")?.check_words(), []);
    Ok(())
}

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn a_press_that_became_a_selection_leaves_nothing_of_the_page_held() -> Result<(), Error> {
    let source = r#"
local ui = pencere.Ui.new()
local button = "button"
return {
    render = function()
        return pencere.div():col():size_full():selectable()
            :child(pencere.div():press(button):child(pencere.text("push me")))
            :child(pencere.text(ui.pressed ~= nil and "held" or "let go"))
    end,
    handle = function(event)
        if event.type == "press" then
            ui:press(pencere.layout, event)
        elseif event.type == "release" then
            ui:release(pencere.layout, event)
        else
            return false
        end
        return true
    end,
}
"#;
    let mut page = Headless::script(source).size(400.0, 300.0).open()?;
    let from = page
        .list()
        .items
        .iter()
        .find_map(|item| match item {
            Paint::Text(run) if run.text == "push me" => Some(run.origin),
            _ => None,
        })
        .expect("drawn");
    page.drag_between(
        Point::new(from.x + 1.0, from.y + 2.0),
        Point::new(from.x + 40.0, from.y + 2.0),
    )?;
    assert!(page.selected_text().is_some());
    assert!(page.says("let go"), "{:?}", page.words());
    Ok(())
}

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn a_selection_taken_away_under_a_drag_leaves_the_release_nobodys() -> Result<(), Error> {
    let source = r#"
local said, released, clicked = "read the docs here", 0, 0
return {
    render = function()
        return pencere.div():col():size_full():selectable()
            :child(pencere.rich({ pencere.span(said):link("docs") }))
            :child(pencere.text("released " .. released))
    end,
    handle = function(event)
        if event.type == "leave" then
            -- The words change under the drag, as an answer that is rewritten.
            said = "something else entirely"
        elseif event.type == "release" then
            released += 1
        else
            return false
        end
        return true
    end,
}
"#;
    let mut page = Headless::script(source).size(400.0, 300.0).open()?;
    let from = page
        .list()
        .items
        .iter()
        .find_map(|item| match item {
            Paint::Text(run) if run.text.starts_with("read") => Some(run.origin),
            _ => None,
        })
        .expect("drawn");
    page.drag_between(
        Point::new(from.x + 1.0, from.y + 2.0),
        Point::new(from.x + 60.0, from.y + 2.0),
    )?;
    assert_eq!(page.selected_text(), None);
    assert!(page.says("released 0"), "{:?}", page.words());
    Ok(())
}

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn a_selection_is_cleared_by_a_timer_of_the_pages() -> Result<(), Error> {
    let source = r#"
return {
    render = function()
        return pencere.div():col():size_full():selectable()
            :child(pencere.text("some words to take"))
    end,
    handle = function(event)
        if event.type == "key" and event.key == "t" then
            pencere.time.after(1, function() pencere.clear_selection() end)
        end
        return false
    end,
}
"#;
    let mut page = Headless::script(source).size(400.0, 300.0).open()?;
    let from = page
        .list()
        .items
        .iter()
        .find_map(|item| match item {
            Paint::Text(run) if run.text.starts_with("some") => Some(run.origin),
            _ => None,
        })
        .expect("drawn");
    page.drag_between(
        Point::new(from.x + 1.0, from.y + 2.0),
        Point::new(from.x + 60.0, from.y + 2.0),
    )?;
    key(&mut page, 't')?;
    assert!(page.selected_text().is_some());
    page.advance(2.0)?;
    assert_eq!(page.selected_text(), None);
    Ok(())
}

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn a_copy_of_a_long_list_may_be_longer_than_a_page_may_copy_at_once() -> Result<(), Error> {
    let source = r#"
local function said(i) return string.rep("x", 400) .. i end
return {
    render = function()
        return pencere.div():col():size_full()
            :child(pencere.div():id("list"):col():h(200):scroll():selectable()
                :list(pencere.Rows.even(5000, 20),
                    function(i) return pencere.div():h(20):no_shrink():child(pencere.text(said(i))) end,
                    { key = tostring, words = said }))
    end,
}
"#;
    let mut page = Headless::script(source).size(400.0, 300.0).open()?;
    let from = page
        .list()
        .items
        .iter()
        .find_map(|item| match item {
            Paint::Text(run) => Some(run.origin),
            _ => None,
        })
        .expect("drawn");
    page.drag_between(
        Point::new(from.x + 1.0, from.y + 2.0),
        Point::new(from.x + 60.0, from.y + 2.0),
    )?;
    page.key(command_a())?;
    page.key(command_c())?;
    let copied = page.pasteboard().expect("copied");
    assert!(copied.len() > 1 << 20, "{}", copied.len());
    assert!(copied.ends_with("5000"));
    Ok(())
}
