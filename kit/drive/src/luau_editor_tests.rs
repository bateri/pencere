//! A Lua page with an editor, driven by the host with no screen: the page laid out with the host's
//! editors (`pencere-editor`), what they tell sent to the page with the text it reads posted before
//! it, what the page asks of them done, its wakes given as the clock moves. The page is the example's
//! (`examples/editor-lua`), and some short scripts besides. Heavy: the interpreter is compiled and run
//! (`make check-heavy`).

use pencere_sandbox::Fault;
use pencere_view::Press;
use pencere_view::edit::{
    Caret, CaretHeight, CaretMotion, CaretShape, CaretUnfocused, CommentTokens, EditorAsk,
    EditorColors, EditorOptions, Folds, IndentRules, LineHighlight, Mark, Matches, Numbers, Origin,
    SelectionLook, Tint, Whitespace,
};
use pencere_view::{Event, Id, Key, KeyConvention, Mods, Paint, Point, Role};

use crate::Route;
use crate::headless::{Error, Headless};

const PAGE: &str = include_str!("../../../examples/editor-lua/src/view/page.lua");

/// A page under the host with no screen, of the size the tests of the sandbox lay a page out at.
fn open(script: &str) -> Result<Headless, Error> {
    Headless::script(script).size(1000.0, 700.0).open()
}

/// Why a page that is to fail failed, in a script's words.
fn failing(script: &str) -> String {
    failed(open(script).map(drop))
}

/// Why what was done failed the page.
fn failed(done: Result<(), Error>) -> String {
    match done {
        Err(Error::Ended(Fault::Failed(why))) => why,
        other => panic!("expected the page to fail, it is {other:?}"),
    }
}

/// The events of its editors the page was told, in order.
fn editor_events(page: &Headless) -> Vec<&Event> {
    page.told()
        .iter()
        .filter(|event| {
            matches!(
                event,
                Event::Edit { .. }
                    | Event::Selection { .. }
                    | Event::Viewport { .. }
                    | Event::EditorRefused { .. }
                    | Event::Found { .. }
            )
        })
        .collect()
}

/// The most decorations one reply of the page's handed the editors.
fn most(page: &Headless) -> usize {
    page.replies()
        .iter()
        .map(|answer| {
            answer
                .reply
                .editor
                .iter()
                .map(|(_, ask)| match ask {
                    EditorAsk::Decorate(decorate) => decorate.decorations.len(),
                    _ => 0,
                })
                .sum()
        })
        .max()
        .unwrap_or(0)
}

fn text(page: &Headless, editor: &str) -> String {
    page.editor_text(editor).expect("the editor")
}

fn cmd() -> Mods {
    Mods {
        command: true,
        ..Mods::default()
    }
}

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn the_example_loads_its_document_in_pieces_colours_what_is_in_view_and_folds_its_statements()
-> Result<(), Error> {
    let page = open(PAGE)?;
    let text = text(&page, "sql");
    assert!(
        text.starts_with("-- A sample of SQL"),
        "{:?}",
        text.get(..40)
    );
    assert!(text.len() > 30_000);
    let loads = page
        .told()
        .iter()
        .filter(
            |event| matches!(event, Event::Edit { edited, .. } if edited.origin == Origin::Load),
        )
        .count();
    assert!(loads > 2, "the sample came in {loads} pieces");
    let buffer = page.editor("sql").expect("the editor");
    assert_eq!(buffer.layer_names(), vec!["syntax", "folds"]);
    // The first statement's words are coloured; one far out of view is not.
    let first = buffer.line_start(1);
    let coloured = |from: usize, to: usize| {
        buffer
            .decorations_in(from, to)
            .iter()
            .filter(|(_, d)| matches!(d.mark, Mark::Style(_)))
            .count()
    };
    assert!(coloured(first, first + 6) > 0, "`select` is coloured");
    let far = buffer.line_start(1500);
    assert_eq!(coloured(far, far + 40), 0, "a line out of view is not");
    assert!(buffer.folds().len() > 100, "each statement folds");
    // What a person sees: the lines in view, and the page's note below them.
    assert!(page.says("-- A sample of SQL"), "{:?}", page.words());
    assert!(page.says("runs the statement under the caret"));
    // A page that searches for nothing is told nothing of a search.
    assert!(
        !page
            .told()
            .iter()
            .any(|event| matches!(event, Event::Found { .. })),
        "nothing was searched for"
    );
    Ok(())
}

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn the_examples_completions_stand_by_the_caret_and_take_their_keys_only_while_open()
-> Result<(), Error> {
    let mut page = open(PAGE)?;
    let sql = Id::named("sql");
    page.focus_editor("sql")?;
    assert_eq!(page.key(Press::new(Key::Up, cmd()))?, Route::Done);
    // ↓ is the editor's while no popup is open.
    assert_eq!(
        page.key(Press::new(Key::Down, Mods::default()))?,
        Route::Done
    );
    assert_eq!(page.key(Press::new(Key::Up, Mods::default()))?, Route::Done);
    assert_eq!(
        page.key(Press::new(Key::Character('s'), Mods::default()))?,
        Route::Type
    );
    page.type_text("e")?;
    let popup = page.bounds("completions").expect("the popup is open");
    let caret = page
        .laid()
        .and_then(|laid| laid.bounds(sql.caret()))
        .expect("the caret is on the page");
    assert_eq!(popup.y, caret.bottom() + 2.0, "it stands below the caret");
    assert_eq!(popup.x, caret.x);
    assert_eq!(page.words_in("completions"), ["select", "set"]);
    // `se`: `select`, then `set`. ↓ is the page's now, and ↩ puts the chosen word in.
    assert_eq!(
        page.press("down")?,
        Route::Command(Id::named("completion-next"))
    );
    assert_eq!(
        page.press("enter")?,
        Route::Command(Id::named("completion-accept"))
    );
    assert!(
        text(&page, "sql").starts_with("set -- A sample"),
        "{:?}",
        text(&page, "sql").get(..20)
    );
    assert!(page.bounds("completions").is_none(), "it closed");
    assert_eq!(page.press("enter")?, Route::Done);
    // ⌘↩ sends the statement under the caret to the program.
    assert_eq!(page.press("cmd+enter")?, Route::Command(Id::named("run")));
    assert_eq!(page.methods(), ["run"]);
    assert!(
        page.sent()
            .iter()
            .any(|said| said.contains("\"method\":\"run\""))
    );
    Ok(())
}

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn a_page_reads_the_text_of_the_version_it_is_told_of_in_the_event_that_tells_it()
-> Result<(), Error> {
    let page = open(
        r#"
        local seen = "nothing"
        local asked = false
        return {
            render = function()
                return pencere.div():size_full()
                    :child(pencere.editor("e", { gutter = false }):grow(1))
                    :child(pencere.text(seen))
            end,
            handle = function(event)
                if event.type == "viewport" and not asked then
                    asked = true
                    pencere.tell_editor("e", { load = "hello\nwörld" })
                    return false
                elseif event.type == "edit" then
                    local length = pencere.layout.editor_length("e")
                    seen = string.format("v%d=%s %s lines %d line1 %d of %s",
                        event.version, tostring(pencere.layout.editor_version("e")),
                        pencere.layout.editor_text("e", 7, length + 1), pencere.layout.editor_lines("e"),
                        pencere.layout.line_start("e", 2), event.changes[1].insert)
                    return true
                end
            end,
        }
        "#,
    )?;
    assert_eq!(text(&page, "e"), "hello\nwörld");
    assert_eq!(
        page.tree_words(),
        vec!["v1=1 wörld lines 2 line1 7 of hello\nwörld".to_owned()]
    );
    Ok(())
}

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn an_editor_that_gives_its_keys_to_the_page_is_driven_by_the_page() -> Result<(), Error> {
    let mut page = open(
        r#"
        local keys = 0
        return {
            render = function()
                return pencere.div():size_full()
                    :child(pencere.editor("vim", { input = "page" }):grow(1))
                    :child(pencere.text("keys " .. keys))
            end,
            handle = function(event)
                if event.type == "key" then
                    keys += 1
                    if event.key == "i" then
                        pencere.tell_editor("vim", { command = "insert", text = "x" })
                        return true
                    end
                    return true
                end
            end,
        }
        "#,
    )?;
    page.focus_editor("vim")?;
    // Every key is the page's, told it as the key, and the page drives the editor.
    for key in ['i', 'i', 'j'] {
        assert_eq!(
            page.key(Press::new(Key::Character(key), Mods::default()))?,
            Route::Page
        );
    }
    assert_eq!(text(&page, "vim"), "xx");
    assert_eq!(page.tree_words(), vec!["keys 3".to_owned()]);
    Ok(())
}

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn a_change_the_editor_cannot_make_is_refused_and_the_page_told_why() -> Result<(), Error> {
    let page = open(
        r#"
        local said = "nothing"
        local asked = false
        return {
            render = function()
                return pencere.div():size_full()
                    :child(pencere.editor("e"):grow(1))
                    :child(pencere.text(said))
            end,
            handle = function(event)
                if event.type == "viewport" and not asked then
                    asked = true
                    pencere.tell_editor("e", {
                        { change = { { from = 1, to = 1, insert = "x" } }, base = 99 },
                        { change = { { from = 3, to = 1, insert = "" } }, base = 0 },
                    })
                    return false
                elseif event.type == "editor_refused" then
                    said = said == "nothing" and event.reason or (said .. ", " .. event.reason)
                    return true
                end
            end,
        }
        "#,
    )?;
    assert_eq!(text(&page, "e"), "");
    assert_eq!(
        page.tree_words(),
        vec!["future-version, reversed".to_owned()]
    );
    Ok(())
}

/// What a script that finds with `string.find` reads back with the places `find` gives, a place
/// being a byte from 1 and a range `[from, to)`: no `utf8` call is made, and the text has a letter
/// of two bytes and a sign of four before what is looked for.
const FIND_BY_BYTES: &str = r#"
local said = "nothing"
local text = "let é = 🙂; word\nsecond"
return {
    render = function()
        return pencere.div():size_full()
            :child(pencere.editor("e", { gutter = false }):grow(1))
            :child(pencere.text(said))
    end,
    handle = function(event)
        if event.type == "editor_ready" then
            pencere.tell_editor("e", { load = text })
            return false
        elseif event.type == "edit" then
            local length = pencere.layout.editor_length("e")
            local whole = pencere.layout.editor_text("e", 1, length + 1)
            local i, j = string.find(whole, "word", 1, true)
            local k, l = string.find(whole, "🙂", 1, true)
            said = table.concat({
                length, whole == text and "same" or "differ",
                i .. "-" .. j, pencere.layout.editor_text("e", i, j + 1),
                k .. "-" .. l, pencere.layout.editor_text("e", k, l + 1),
                "line " .. pencere.layout.line_of("e", i) .. pencere.layout.line_of("e", length + 1),
                pencere.layout.line_start("e", 2),
            }, " ")
            return true
        end
    end,
}
"#;

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn what_string_find_finds_is_read_back_from_the_editor_by_the_places_it_gives_with_no_utf8_call()
-> Result<(), Error> {
    assert!(!FIND_BY_BYTES.contains("utf8"));
    let page = open(FIND_BY_BYTES)?;
    // 26 bytes: `word` is bytes 16 to 19 (the end, 20, not in it), the sign 10 to 13, the second
    // line starts at 21, and the end of the text is on it.
    assert_eq!(
        page.tree_words(),
        vec!["26 same 16-19 word 10-13 🙂 line 12 21".to_owned()]
    );
    Ok(())
}

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn a_place_inside_a_code_point_is_an_error_at_the_scripts_line_in_a_query_and_not_rounded() {
    // The letter `é` is bytes 2 and 3 of "aéb": a place at 3 is inside it.
    let why = failing(
        r#"
return {
    render = function()
        return pencere.editor("e", { gutter = false })
    end,
    handle = function(event)
        if event.type == "editor_ready" then
            pencere.tell_editor("e", { load = "aéb" })
            return false
        elseif event.type == "edit" then
            pencere.layout.editor_text("e", 1, 3)
        end
    end,
}"#,
    );
    assert!(
        why.contains(":11:") && why.contains("is inside a character"),
        "{why}"
    );
    for query in [
        "pencere.layout.line_of('e', 3)",
        "pencere.layout.word_at('e', 3)",
    ] {
        let why = failing(&format!(
            r#"
return {{
    render = function()
        return pencere.editor("e", {{ gutter = false }})
    end,
    handle = function(event)
        if event.type == "editor_ready" then
            pencere.tell_editor("e", {{ load = "aéb" }})
        elseif event.type == "edit" then
            {query}
        end
    end,
}}"#
        ));
        assert!(
            why.contains(":10:") && why.contains("is inside a character"),
            "{query}: {why}"
        );
    }
}

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn a_place_inside_a_code_point_in_an_ask_is_refused_as_mid_character_and_the_text_is_as_it_was()
-> Result<(), Error> {
    let page = open(
        r#"
local said = {}
local stage = 0
return {
    render = function()
        return pencere.div():size_full()
            :child(pencere.editor("e", { gutter = false }):grow(1))
            :child(pencere.text(table.concat(said, "|")))
    end,
    handle = function(event)
        if event.type == "editor_ready" then
            pencere.tell_editor("e", { load = "aéb" })
            return false
        elseif event.type == "edit" and event.origin == "load" then
            -- Bytes 2 and 3 are `é`: a change at 3, a selection at 3 and a decoration from 3.
            pencere.tell_editor("e", {
                { change = { { from = 3, to = 3, insert = "x" } }, base = event.version },
                { select = { { anchor = 3, head = 3 } }, version = event.version },
                { decorate = "d", version = event.version, from = 1, to = 4,
                    decorations = { { from = 3, to = 4, background = "accent" } } },
            })
            return false
        elseif event.type == "editor_refused" then
            said[#said + 1] = event.reason
            return true
        end
    end,
}"#,
    )?;
    assert_eq!(text(&page, "e"), "aéb");
    assert_eq!(
        page.tree_words(),
        vec!["mid-character|mid-character|mid-character".to_owned()]
    );
    Ok(())
}

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn a_selection_and_a_change_are_told_and_asked_in_bytes_from_1_and_an_empty_range_is_an_insertion()
-> Result<(), Error> {
    let page = open(
        r#"
local said = {}
local stage = 0
local function note(words)
    said[#said + 1] = words
end
return {
    render = function()
        return pencere.div():size_full()
            :child(pencere.editor("e", { gutter = false }):grow(1))
            :child(pencere.text(table.concat(said, "|")))
    end,
    handle = function(event)
        if event.type == "editor_ready" then
            pencere.tell_editor("e", { load = "héllo\nwörld" })
            return false
        elseif event.type == "edit" and event.origin == "load" then
            -- `llo` after the letter of two bytes: bytes 4 to 6, so the range is [4, 7).
            pencere.tell_editor("e", { select = { { anchor = 4, head = 7 } }, version = event.version })
            return false
        elseif event.type == "selection" and stage == 0 then
            stage = 1
            local range = event.ranges[1]
            note("selected " .. range.anchor .. "-" .. range.head .. " main " .. event.main)
            pencere.tell_editor("e", {
                change = { { from = range.anchor, to = range.head, insert = "Z" } },
                base = event.version,
            })
            return false
        elseif event.type == "edit" and event.origin == "page" and stage == 1 then
            stage = 2
            local change = event.changes[1]
            note("replaced " .. change.from .. "-" .. change.to .. " by " .. change.insert)
            -- An empty range is an insertion: before the letter of two bytes.
            pencere.tell_editor("e", {
                change = { { from = 2, to = 2, insert = "[" } },
                base = event.version,
            })
            return true
        elseif event.type == "edit" and event.origin == "page" and stage == 2 then
            stage = 3
            local change = event.changes[1]
            note("inserted " .. change.from .. "-" .. change.to .. " " .. change.insert)
            note("line " .. pencere.layout.line_of("e", pencere.layout.editor_length("e") + 1))
            return true
        end
    end,
}"#,
    )?;
    assert_eq!(text(&page, "e"), "h[éZ\nwörld");
    assert_eq!(
        page.tree_words(),
        vec!["selected 4-7 main 1|replaced 4-7 by Z|inserted 2-2 [|line 2".to_owned()]
    );
    Ok(())
}

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn a_page_is_told_what_its_search_finds_and_replaces_every_match_in_one_ask() -> Result<(), Error> {
    let page = open(
        r#"
        local said = {}
        local asked, replaced = false, false
        return {
            render = function()
                return pencere.div():size_full()
                    :child(pencere.editor("e"):grow(1))
                    :child(pencere.text(table.concat(said, " ")))
            end,
            handle = function(event)
                if event.type == "viewport" and not asked then
                    asked = true
                    pencere.tell_editor("e", {
                        { load = "çiçek bir çiçekçi, Çiçek" },
                        { command = "find", pattern = "çiçek", word = true, case = false },
                    })
                    return false
                elseif event.type == "found" then
                    table.insert(said, string.format("v%d:%d/%s%s", event.version, event.count,
                        tostring(event.current or "-"), event.more and "+" or ""))
                    if event.count == 2 and not replaced then
                        replaced = true
                        pencere.tell_editor("e", { command = "replace_all", text = "gül" })
                        return true
                    end
                    return true
                end
            end,
        }
        "#,
    )?;
    // Whole words in either case: `çiçekçi` is not one. Every match went in one change, and the
    // search, gone through the document again at once, finds none.
    assert_eq!(text(&page, "e"), "gül bir çiçekçi, gül");
    assert_eq!(page.tree_words(), vec!["v1:2/1 v2:0/-".to_owned()]);
    assert_eq!(page.editor("e").expect("the editor").version(), 2);
    let found = page
        .told()
        .iter()
        .filter(|event| matches!(event, Event::Found { .. }))
        .count();
    assert_eq!(
        found, 2,
        "a `found` for each search the editor went through"
    );
    Ok(())
}

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn how_an_editor_looks_is_the_pages_to_say_and_what_it_leaves_out_is_the_theme() -> Result<(), Error>
{
    let page = open(
        r#"
        return {
            render = function()
                return pencere.div():size_full():child(pencere.editor("vim", {
                    line_height = 1.8,
                    padding = 9,
                    fade = 30,
                    scroll_margin = 3,
                    numbers = "relative",
                    current_line = "all",
                    matches = "word",
                    caret = { shape = "block", height = "text", width = 3, color = "accent", text = { "magenta", 0.5 },
                        radius = 0.15, glow = 1, blink = false, blink_interval = 0.25, blink_for = 4, unfocused = "hollow",
                        motion = { spring = 45 } },
                    selection = { radius = 0.22 },
                    colors = { current_line = false, selection = "raised1", numbers = "dim", matches = "info" },
                }):grow(1))
            end,
        }
        "#,
    )?;
    let room = page
        .laid()
        .expect("laid out")
        .editors()
        .into_iter()
        .find(|room| room.id == Id::named("vim"))
        .expect("the editor's room");
    assert_eq!(
        room.options,
        EditorOptions {
            line_height: 1.8,
            padding: 9.0,
            fade: 30.0,
            scroll_margin: 3,
            numbers: Numbers::Relative,
            current_line: LineHighlight::All,
            matches: Matches::Word,
            caret: Caret {
                shape: CaretShape::Block,
                height: CaretHeight::Text,
                width: 3.0,
                color: Tint::Color(Role::Accent.solid()),
                text: Tint::Color(Role::Magenta.alpha(0.5)),
                radius: 0.15,
                glow: 1.0,
                blink: false,
                blink_interval: 0.25,
                blink_for: 4.0,
                unfocused: CaretUnfocused::Hollow,
                motion: CaretMotion::Spring(45.0),
            },
            selection: SelectionLook { radius: 0.22 },
            colors: EditorColors {
                current_line: Tint::Off,
                selection: Tint::Color(Role::Raised(1).solid()),
                numbers: Tint::Color(Role::Dim.solid()),
                matches: Tint::Color(Role::Info.solid()),
                ..EditorColors::default()
            },
            ..EditorOptions::default()
        }
    );
    // What a page leaves out is the editor's default: the theme's colours, its rows and caret.
    let plain = open(r#"return { render = function() return pencere.editor("e") end }"#)?;
    let room = plain
        .laid()
        .expect("laid out")
        .editors()
        .into_iter()
        .next()
        .expect("the editor's room");
    assert_eq!(room.options, EditorOptions::default());
    Ok(())
}

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn a_page_says_how_its_language_comments_indents_and_folds_and_the_editor_does_it()
-> Result<(), Error> {
    let mut page = open(
        r#"
        local asked = false
        return {
            render = function()
                return pencere.div():size_full()
                    :child(pencere.editor("lua", {
                        comment = { line = "--", block = { "--[[", "]]" } },
                        indent = { increase = "\\b(then|do|else)\\s*$", decrease = "^\\s*(end|else)\\b" },
                        folds = "indent",
                    }):grow(1))
                    :child(pencere.editor("css", { comment = { block = { open = "/*", close = "*/" } } }):grow(1))
            end,
            handle = function(event)
                if event.type == "viewport" and not asked then
                    asked = true
                    pencere.tell_editor("css", { { load = "a { }" }, { command = "toggle_comment" } })
                    return false
                end
            end,
        }
        "#,
    )?;
    let room = |page: &Headless, name: &str| {
        page.laid()
            .expect("laid out")
            .editors()
            .into_iter()
            .find(|room| room.id == Id::named(name))
            .expect("the editor's room")
            .options
    };
    assert_eq!(
        room(&page, "lua"),
        EditorOptions {
            comment: CommentTokens {
                line: Some("--".into()),
                block: Some(("--[[".into(), "]]".into())),
            },
            indent: IndentRules {
                increase: Some(r"\b(then|do|else)\s*$".into()),
                decrease: Some(r"^\s*(end|else)\b".into()),
            },
            folds: Folds::Indent,
            ..EditorOptions::default()
        }
    );
    assert_eq!(room(&page, "css").comment, CommentTokens::block("/*", "*/"));
    // A language of block comments alone comments a line with them.
    assert_eq!(text(&page, "css"), "/* a { } */");
    // A line break after `then` indents, and `end` typed goes back out.
    page.focus_editor("lua")?;
    page.insert_text("if x then")?;
    page.press("enter")?;
    page.insert_text("y()")?;
    page.press("enter")?;
    page.insert_text("end")?;
    assert_eq!(text(&page, "lua"), "if x then\n    y()\nend");
    // The line with further-in lines after it folds by the indent.
    let buffer = page.editor("lua").expect("the editor");
    assert_eq!(buffer.fold_region(0), Some((9, 17)));
    assert_eq!(buffer.fold_lines(0, 2), vec![0]);
    Ok(())
}

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn a_page_says_which_spaces_and_tabs_its_editor_shows_and_whether_its_indent_has_guides()
-> Result<(), Error> {
    let mut page = open(
        r#"
        local asked = false
        return {
            render = function()
                return pencere.div():size_full():child(pencere.editor("code", {
                    gutter = false,
                    whitespace = "boundary",
                    indent_guides = true,
                    colors = { whitespace = "accent", indent_guides = "magenta", active_indent_guide = false },
                }):grow(1))
            end,
            handle = function(event)
                if event.type == "viewport" and not asked then
                    asked = true
                    pencere.tell_editor("code", { { load = "if a then\n\tb  c\nend" } })
                    return false
                end
            end,
        }
        "#,
    )?;
    let code = Id::named("code");
    let room = page
        .laid()
        .expect("laid out")
        .editors()
        .into_iter()
        .find(|room| room.id == code)
        .expect("the editor's room");
    assert_eq!(
        room.options,
        EditorOptions {
            gutter: false,
            whitespace: Whitespace::Boundary,
            indent_guides: true,
            colors: EditorColors {
                whitespace: Tint::Color(Role::Accent.solid()),
                indent_guides: Tint::Color(Role::Magenta.solid()),
                active_indent_guide: Tint::Off,
                ..EditorColors::default()
            },
            ..EditorOptions::default()
        }
    );
    assert_eq!(text(&page, "code"), "if a then\n\tb  c\nend");
    // The tab and the two spaces together are shown, not a space alone between words; the line
    // further in has a guide.
    page.focus_editor("code")?;
    let painted = &page.list().items;
    let role = |color: Option<pencere_view::Color>| color.and_then(|color| color.role());
    let dots = painted
        .iter()
        .filter(|item| matches!(item, Paint::Quad(quad) if role(quad.fill) == Some(Role::Accent)))
        .count();
    let arrows = painted
        .iter()
        .filter(|item| {
            matches!(item, Paint::Figure(figure)
                if figure.paths.iter().any(|path| role(path.stroke.as_ref().and_then(|line| line.brush.color())) == Some(Role::Accent)))
        })
        .count();
    let guides = painted
        .iter()
        .filter(|item| matches!(item, Paint::Quad(quad) if role(quad.fill) == Some(Role::Magenta)))
        .count();
    assert_eq!((dots, arrows, guides), (2, 1, 1));
    Ok(())
}

// --- A language of the kit's library (`@pencere/syntax`) -----------------------------------------

/// A language of C's block comments, strings and numbers, for the tests of `@pencere/syntax`. It
/// counts the lines it reads (`read`) and the most one call of the page read (`most`, with
/// `counted`).
const C_LIKE: &str = r#"
local Syntax = require("@pencere/syntax")
local read, most = 0, 0
local language = Syntax.define({
    name = "c",
    start = function()
        return { comment = false }
    end,
    token = function(stream, state)
        if stream:sol() then
            read += 1
        end
        if state.comment then
            if stream:skip_to("*/") then
                stream:match("%*/")
                state.comment = false
            else
                stream:skip_to_end()
            end
            return "comment"
        end
        if stream:eat_space() then
            return nil
        end
        if stream:match("/%*") then
            state.comment = true
            return "comment"
        end
        if stream:match('"[^"]*"?') then
            return "string"
        end
        if stream:match("'[^']*'?") then
            return "string.single"
        end
        if stream:match("%d+") then
            return "number"
        end
        local word = stream:match("[%a_][%w_]*")
        if word == "if" then
            return "keyword strong"
        end
        if word == nil then
            stream:next()
        end
        return nil
    end,
    blank = function()
        read += 1
    end,
    styles = {
        comment = { color = "dim", italic = true },
        string = { weight = 600 },
        number = { weight = 700 },
        keyword = { color = "accent" },
        strong = { weight = 800 },
    },
})
local function counted(work)
    local before = read
    work()
    most = math.max(most, read - before)
end
"#;

/// A page of one editor coloured by `C_LIKE`, with the `options` of its syntax, which loads what
/// `document` (the body of a function) returns when it is first in view and shows what the language
/// read. Its commands change the document: `uncomment` and `comment` take the `/*` at the start of
/// line 20 out and put it back, `open` puts one at the start of line 100, `touch` puts a digit there
/// (no state changes), `split` breaks line 100 in two (the lines after it move down), `far` shows
/// line 15 000 and `end` the last line. The syntax goes on by itself (its timer wakes the page):
/// `render` does nothing for it.
fn coloured(document: &str, options: &str) -> String {
    coloured_by(C_LIKE, document, options)
}

/// The page of `coloured`, with another language: `language` defines `language`, `read`, `most`
/// and `counted` as `C_LIKE` does.
fn coloured_by(language: &str, document: &str, options: &str) -> String {
    let page = r#"
local syntax = Syntax.new(language, "e", OPTIONS)
-- Each call's reading counted, the calls of the syntax's own timer as well.
local work = syntax.work
function syntax:work()
    counted(function()
        work(self)
    end)
end
local loaded = false
local function document()
    DOCUMENT
end
local function change(line, take, insert)
    local at = pencere.layout.line_start("e", line + 1)
    return { change = { { from = at, to = at + take, insert = insert } }, base = pencere.layout.editor_version("e") }
end
return {
    render = function()
        return pencere.div():size_full()
            :command("uncomment", "Uncomment")
            :command("comment", "Comment")
            :command("open", "Open a comment")
            :command("far", "Go far down")
            :command("end", "Go to the end")
            :command("touch", "Touch line 100")
            :command("split", "Split line 100")
            :command("nothing", "Do nothing")
            :child(pencere.editor("e", { gutter = false }):grow(1))
            :child(pencere.text(string.format("read %d most %d", read, most)))
    end,
    handle = function(event)
        local ask = nil
        if event.type == "viewport" and not loaded then
            loaded = true
            ask = { load = document() }
        elseif event.type == "command" then
            if event.id == "uncomment" then
                ask = change(20, 2, "")
            elseif event.id == "comment" then
                ask = change(20, 0, "/*")
            elseif event.id == "open" then
                ask = change(100, 0, "/*")
            elseif event.id == "touch" then
                ask = change(100, 0, "1")
            elseif event.id == "split" then
                ask = change(100, 0, "\n")
            elseif event.id == "far" then
                ask = { reveal = pencere.layout.line_start("e", 15001), version = pencere.layout.editor_version("e") }
            elseif event.id == "end" then
                local last = pencere.layout.editor_lines("e")
                ask = { reveal = pencere.layout.line_start("e", last), version = pencere.layout.editor_version("e") }
            end
        end
        syntax:handle(event)
        if ask then pencere.tell_editor("e", ask) end
    end,
}
"#;
    format!(
        "{language}{}",
        page.replace("OPTIONS", options)
            .replace("DOCUMENT", document)
    )
}

/// The lines the language read, and the most one call read, as the page shows them.
fn read(page: &Headless) -> (usize, usize) {
    let shown = page.tree_words();
    let line = shown
        .iter()
        .find(|words| words.starts_with("read "))
        .expect("the page shows what it read");
    let numbers: Vec<usize> = line
        .split(' ')
        .filter_map(|word| word.parse().ok())
        .collect();
    (numbers[0], numbers[1])
}

/// What the `syntax` layer gives line `line` of the editor: each look from where to where in the
/// line (characters), by the style of `C_LIKE` it is.
fn looks(page: &Headless, line: usize) -> Vec<(usize, usize, &'static str)> {
    let buffer = page.editor("e").expect("the editor");
    let Some(layer) = buffer
        .layer_names()
        .iter()
        .position(|name| name == "syntax")
    else {
        return Vec::new();
    };
    let start = buffer.line_start(line);
    buffer
        .decorations_in(start, buffer.line_end(line))
        .into_iter()
        .filter(|(index, _)| *index == layer)
        .map(|(_, decoration)| {
            let Mark::Style(look) = &decoration.mark else {
                panic!("a syntax colours, it does not mark: {decoration:?}");
            };
            let style = match (look.italic, look.weight) {
                (Some(true), _) => "comment",
                (_, Some(600)) => "string",
                (_, Some(700)) => "number",
                (_, Some(800)) if look.color.is_some() => "keyword strong",
                _ => "other",
            };
            (decoration.from - start, decoration.to - start, style)
        })
        .collect()
}

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn a_language_colours_a_block_comment_over_its_lines_and_only_the_lines_in_view()
-> Result<(), Error> {
    let mut page = open(&coloured(
        r#"local lines = {}
        for i = 1, 3000 do
            lines[i] = string.format("v = %05d", i)
        end
        lines[3] = "a /* one"
        lines[4] = "two"
        lines[5] = "three */ 12"
        lines[6] = "if 'it' \"is\""
        return table.concat(lines, "\n")"#,
        "{}",
    ))?;
    page.idle()?;
    page.refresh()?;
    assert_eq!(looks(&page, 1), vec![(4, 9, "number")]);
    assert_eq!(looks(&page, 2), vec![(2, 8, "comment")]);
    assert_eq!(looks(&page, 3), vec![(0, 3, "comment")]);
    assert_eq!(
        looks(&page, 4),
        vec![(0, 8, "comment"), (9, 11, "number")],
        "the comment ends where it says"
    );
    // A token of two names has both looks; a dotted name the look of what is before its dot.
    assert_eq!(
        looks(&page, 5),
        vec![
            (0, 2, "keyword strong"),
            (3, 7, "string"),
            (8, 12, "string")
        ]
    );
    assert_eq!(looks(&page, 6), vec![(4, 9, "number")]);
    assert!(
        looks(&page, 2500).is_empty(),
        "a line far out of view is not coloured"
    );
    let (lines, most) = read(&page);
    assert!(
        lines < 200 && most < 200,
        "only what is in view is read: {lines}, {most}"
    );
    Ok(())
}

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn a_language_colours_a_line_of_letters_of_many_bytes_where_the_editor_holds_its_characters()
-> Result<(), Error> {
    let mut page = open(&coloured(
        r#"local lines = {}
        for i = 1, 30 do
            lines[i] = string.format("v = %05d", i)
        end
        lines[3] = 'é "é😀" 12 /* ü */ 7'
        return table.concat(lines, "\n")"#,
        "{}",
    ))?;
    page.idle()?;
    page.refresh()?;
    // The tokens are bytes of the line from 1, and the editor holds characters: the string is the
    // characters 2 to 5 of `é "é😀" 12 /* ü */ 7`, the number after it 7 and 8, the comment 10 to
    // 16 and the last number 18.
    assert_eq!(
        looks(&page, 2),
        vec![
            (2, 6, "string"),
            (7, 9, "number"),
            (10, 17, "comment"),
            (18, 19, "number")
        ]
    );
    assert_eq!(looks(&page, 3), vec![(4, 9, "number")]);
    Ok(())
}

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn a_chunk_of_the_text_cut_inside_a_letter_is_read_up_to_where_the_letter_starts()
-> Result<(), Error> {
    // The first chunk is 32 768 bytes: the first line is "123" and 16 384 letters of two bytes, so
    // that the cut falls between the two bytes of the 16 383rd letter. The lines after it are read
    // from where the next chunk starts.
    let mut page = open(&coloured(
        r#"return "123" .. string.rep("é", 16384) .. "\n45\n67""#,
        "{}",
    ))?;
    page.idle()?;
    page.refresh()?;
    assert_eq!(looks(&page, 0), vec![(0, 3, "number")]);
    assert_eq!(looks(&page, 1), vec![(0, 2, "number")]);
    assert_eq!(looks(&page, 2), vec![(0, 2, "number")]);
    Ok(())
}

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn an_edit_reads_the_lines_again_only_until_their_state_is_what_it_was() -> Result<(), Error> {
    let mut page = open(&coloured(
        r#"local lines = {}
        for i = 1, 2000 do
            lines[i] = string.format("v = %05d", i)
        end
        lines[21] = "/* open"
        lines[26] = "close */"
        return table.concat(lines, "\n")"#,
        "{}",
    ))?;
    page.idle()?;
    page.refresh()?;
    let (before, _) = read(&page);
    assert_eq!(looks(&page, 22), vec![(0, 9, "comment")]);
    // Without its `/*`, lines 20 to 25 are read again: the state after line 25 is what it was, and
    // the lines after it are not read.
    page.command("uncomment")?;
    page.idle()?;
    page.refresh()?;
    let (after, _) = read(&page);
    assert_eq!(after - before, 6);
    assert_eq!(looks(&page, 22), vec![(4, 9, "number")]);
    assert_eq!(looks(&page, 26), vec![(4, 9, "number")]);
    page.command("comment")?;
    page.idle()?;
    page.refresh()?;
    assert_eq!(read(&page).0 - after, 6);
    assert_eq!(looks(&page, 22), vec![(0, 9, "comment")]);
    Ok(())
}

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn a_language_colours_characters_where_a_line_has_characters_of_many_bytes() -> Result<(), Error> {
    let mut page = open(&coloured(r#"return "çay \"şeker\" 12\né /* ğ */ x""#, "{}"))?;
    page.idle()?;
    page.refresh()?;
    assert_eq!(looks(&page, 0), vec![(4, 11, "string"), (12, 14, "number")]);
    assert_eq!(looks(&page, 1), vec![(2, 9, "comment")]);
    Ok(())
}

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn a_long_document_is_coloured_to_its_end_a_step_a_wake_with_no_event_of_the_persons()
-> Result<(), Error> {
    let mut page = open(&coloured(
        r#"local lines = {}
        for i = 1, 20000 do
            lines[i] = string.format("v = %05d", i)
        end
        return table.concat(lines, "\n")"#,
        "{ step = 20000 }",
    ))?;
    page.idle()?;
    assert_eq!(looks(&page, 1), vec![(4, 9, "number")]);
    // From line 100 on, everything is a comment; far down, out of view, it is not read yet. The
    // editor scrolls there when the page is laid out, which the command's frame does.
    page.command("open")?;
    page.command("far")?;
    // The lines in view are coloured at once, from a guess, and the reading goes on by itself:
    // one call reads no more than its step (20 000 bytes, of lines of 10).
    assert_eq!(looks(&page, 15000), vec![(4, 9, "number")]);
    assert!(
        page.asks_at().is_some(),
        "the page asks to be woken while there is more to read"
    );
    // Nothing of the person's comes now: only the wakes the page asks for, a frame apart, each
    // a call's reading, what it found handed to the editor with the wake's reply.
    let told = editor_events(&page).len();
    let woken = page.idle()?;
    assert_eq!(
        editor_events(&page).len(),
        told,
        "the editor told the page nothing in the wakes"
    );
    assert!(woken >= 5, "the reading went on over {woken} wakes");
    assert_eq!(page.asks_at(), None, "the reading came to an end");
    assert_eq!(
        looks(&page, 15000),
        vec![(0, 9, "comment")],
        "what the guess got wrong is coloured again"
    );
    // The lines out of view are not coloured any more.
    assert!(looks(&page, 1).is_empty());
    page.refresh()?;
    let (_, most) = read(&page);
    assert!(most <= 2001, "one call read {most} lines");
    Ok(())
}

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn a_syntax_reads_nothing_for_an_event_that_is_not_its_editors_edit_or_view() -> Result<(), Error> {
    let mut page = open(&coloured(
        r#"local lines = {}
        for i = 1, 20000 do
            lines[i] = string.format("v = %05d", i)
        end
        return table.concat(lines, "\n")"#,
        "{ step = 2000 }",
    ))?;
    page.idle()?;
    // Far down, the reading toward the lines in view goes on for many wakes.
    page.command("far")?;
    assert!(page.asks_at().is_some(), "there is more to read");
    let (before, _) = read(&page);
    let told = editor_events(&page).len();
    // The pointer moves over the page, and the page gives the syntax the event: it is no edit and
    // no view of its editor, and it reads nothing for it.
    for x in 0..20 {
        page.move_to(Point::new(10.0 + x as f32, 40.0))?;
    }
    assert_eq!(
        editor_events(&page).len(),
        told,
        "the editor told the page nothing"
    );
    assert_eq!(read(&page).0, before, "a pointer's moves read no line");
    // What is left is its timer's.
    assert!(page.step()?);
    page.refresh()?;
    assert!(read(&page).0 > before);
    Ok(())
}

/// A language of `C_LIKE`'s block comments whose state is large and the state of no two lines the
/// same: the count of the lines read before, and a kibibyte of text of its own. A syntax that kept
/// the state after each line would hold 60 000 of them, more than the memory a page has (64 MiB).
/// With `KEEP` true the language keeps each state's text itself, as such a syntax would.
const FAT: &str = r#"
local Syntax = require("@pencere/syntax")
local read, most = 0, 0
local FILLER = string.rep("x", 1024)
local kept = KEEP and {} or nil
local language = Syntax.define({
    name = "fat",
    start = function()
        return { comment = false, n = 0, note = "" }
    end,
    copy = function(state)
        return { comment = state.comment, n = state.n, note = state.note }
    end,
    token = function(stream, state)
        if stream:sol() then
            read += 1
            state.n += 1
            state.note = state.n .. FILLER
            if kept then
                kept[#kept + 1] = state.note
            end
        end
        if state.comment then
            if stream:skip_to("*/") then
                stream:match("%*/")
                state.comment = false
            else
                stream:skip_to_end()
            end
            return "comment"
        end
        if stream:eat_space() then
            return nil
        end
        if stream:match("/%*") then
            state.comment = true
            return "comment"
        end
        if stream:match("%d+") then
            return "number"
        end
        stream:next()
        return nil
    end,
    styles = { comment = { color = "dim", italic = true }, number = { weight = 700 } },
})
local function counted(work)
    local before = read
    work()
    most = math.max(most, read - before)
end
"#;

/// 60 000 lines of `v = 00001`, a block comment over lines 59 990 to 59 995.
const SIXTY_THOUSAND: &str = r#"local lines = table.create(60000)
        for i = 1, 60000 do
            lines[i] = string.format("v = %05d", i)
        end
        lines[59991] = "/* open"
        lines[59996] = "close */ 1"
        return table.concat(lines, "\n")"#;

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn a_syntax_holds_a_state_a_checkpoint_and_not_a_line_and_colours_sixty_thousand_lines_to_the_end()
-> Result<(), Error> {
    // The proof that the states are large: a page that keeps each one's text does not fit.
    let mut keeping = open(&coloured_by(
        &FAT.replace("KEEP", "true"),
        SIXTY_THOUSAND,
        "{}",
    ))?;
    keeping.idle()?;
    let kept = keeping
        .command("end")
        .and_then(|()| keeping.idle().map(drop));
    assert!(
        matches!(kept, Err(Error::Ended(Fault::Memory))),
        "a page that keeps 60 000 states of a kibibyte is closed for its memory: {kept:?}"
    );
    // The syntax keeps them a checkpoint at a time: it reads to the end and the page stays open.
    let mut page = open(&coloured_by(
        &FAT.replace("KEEP", "false"),
        SIXTY_THOUSAND,
        "{}",
    ))?;
    page.idle()?;
    assert_eq!(looks(&page, 1), vec![(4, 9, "number")]);
    page.command("end")?;
    page.idle()?;
    assert_eq!(page.asks_at(), None, "the reading came to the end");
    assert!(!page.closed(), "{:?}", page.ended());
    assert_eq!(looks(&page, 59_992), vec![(0, 9, "comment")]);
    assert_eq!(
        looks(&page, 59_995),
        vec![(0, 8, "comment"), (9, 10, "number")]
    );
    assert_eq!(looks(&page, 59_999), vec![(4, 9, "number")]);
    page.refresh()?;
    let (lines, most) = read(&page);
    assert!(lines >= 60_000, "every line was read: {lines}");
    assert!(most <= 2001, "one call read {most} lines");
    // Far up again, the lines in view are read from the checkpoint before them.
    page.command("far")?;
    page.idle()?;
    page.refresh()?;
    let (again, _) = read(&page);
    assert!(
        again - lines < 300,
        "the view up again read {} lines",
        again - lines
    );
    assert_eq!(looks(&page, 15_000), vec![(4, 9, "number")]);
    assert!(!page.closed(), "{:?}", page.ended());
    Ok(())
}

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn an_edit_out_of_view_reads_on_only_to_the_checkpoint_where_the_state_is_what_it_was()
-> Result<(), Error> {
    let mut page = open(&coloured(
        r#"local lines = {}
        for i = 1, 20000 do
            lines[i] = string.format("v = %05d", i)
        end
        lines[15003] = "/* open"
        lines[15005] = "close */"
        return table.concat(lines, "\n")"#,
        "{}",
    ))?;
    page.idle()?;
    page.command("far")?;
    page.idle()?;
    assert_eq!(looks(&page, 15_003), vec![(0, 9, "comment")]);
    page.refresh()?;
    let (before, _) = read(&page);
    // A digit at the start of line 100, far above the view: the reading goes from the checkpoint
    // before it (line 96) to the first kept state after it (line 128), and stops there.
    page.command("touch")?;
    page.idle()?;
    page.refresh()?;
    let (touched, _) = read(&page);
    assert!(
        touched - before <= 2 * 32,
        "an edit out of view read {} lines",
        touched - before
    );
    // A line break there moves every line after it, and the checkpoints with them: the reading
    // stops as soon, and the comment is coloured where it is now.
    page.command("split")?;
    page.idle()?;
    page.refresh()?;
    let (split, _) = read(&page);
    assert!(
        split - touched <= 2 * 32,
        "a line break out of view read {} lines",
        split - touched
    );
    assert_eq!(looks(&page, 15_002), vec![(4, 9, "number")]);
    assert_eq!(looks(&page, 15_003), vec![(0, 7, "comment")]);
    assert_eq!(looks(&page, 15_004), vec![(0, 9, "comment")]);
    assert_eq!(looks(&page, 15_006), vec![(4, 9, "number")]);
    // The lines the syntax has kept no state of, up again, are read from what it kept: right.
    page.command("end")?;
    page.idle()?;
    page.command("far")?;
    page.idle()?;
    assert_eq!(looks(&page, 15_005), vec![(0, 8, "comment")]);
    assert_eq!(looks(&page, 14_990), vec![(4, 9, "number")]);
    Ok(())
}

/// A language of letters and what is not, which gives every character of `a1a1…` a decoration of its
/// own: a line of 10 000 characters is 10 000 decorations, half what one reply may hand the editors.
const DENSE: &str = r#"
local Syntax = require("@pencere/syntax")
local dense = Syntax.define({
    name = "dense",
    start = function()
        return {}
    end,
    token = function(stream)
        if stream:match("%a") then
            return "letter"
        end
        stream:next()
        return "other"
    end,
    styles = { letter = { color = "accent" }, other = { color = "warning" } },
})
"#;

/// How many decorations the layer `layer` of the editor `editor` has on line `line`.
fn decorated(page: &Headless, editor: &str, layer: &str, line: usize) -> usize {
    let buffer = page.editor(editor).expect("the editor");
    let Some(index) = buffer.layer_names().iter().position(|name| name == layer) else {
        return 0;
    };
    let start = buffer.line_start(line);
    buffer
        .decorations_in(start, buffer.line_end(line))
        .into_iter()
        .filter(|(at, decoration)| *at == index && decoration.from >= start)
        .count()
}

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn two_syntaxes_and_the_page_that_ask_more_than_a_reply_may_at_one_wake_hand_it_over_two()
-> Result<(), Error> {
    let mut page = open(&format!(
        "{DENSE}{}",
        r#"
local a = Syntax.new(dense, "a")
local b = Syntax.new(dense, "b")
local loaded, marked = {}, false
local line = string.rep("a1", 5000)
local document = table.concat({ line, line, line, line }, "\n")
-- The page's own decorations of `a`'s first ten characters, in the layer `layer`.
local function marks(layer)
    local made = {}
    for k = 1, 10 do
        made[#made + 1] = { from = k, to = k + 1, background = "accent" }
    end
    pencere.tell_editor("a", { decorate = layer, from = 1, to = 11,
        version = pencere.layout.editor_version("a"), decorations = made })
    return false
end
return {
    render = function()
        return pencere.div():size_full()
            :child(pencere.editor("a", { gutter = false }):grow(1))
            :child(pencere.editor("b", { gutter = false }):grow(1))
    end,
    handle = function(event)
        if event.type == "viewport" and not loaded[event.editor] then
            loaded[event.editor] = true
            pencere.tell_editor(event.editor, { load = document })
        end
        a:handle(event)
        b:handle(event)
        if event.type == "edit" and event.editor == "b" and not marked then
            marked = true
            -- The page's own, with the line `b` colours now, and at the wake both syntaxes go on
            -- at with a line each: there, 10 more than the 20 000 a reply may hand the editors.
            marks("marks")
            pencere.time.after(0, function()
                return marks("more")
            end)
        end
        return false
    end,
}
"#
    ))?;
    page.idle()?;
    assert!(most(&page) <= 20_000, "a reply handed {}", most(&page));
    for editor in ["a", "b"] {
        for line in 0..4 {
            assert_eq!(
                decorated(&page, editor, "syntax", line),
                10_000,
                "{editor}, line {line}"
            );
        }
    }
    assert_eq!(decorated(&page, "a", "marks", 0), 10);
    assert_eq!(decorated(&page, "a", "more", 0), 10);
    Ok(())
}

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn a_syntax_holds_at_most_half_a_reply_however_many_decorations_a_line_has() -> Result<(), Error> {
    let mut page = open(&format!(
        "{DENSE}{}",
        r#"
local syntax = Syntax.new(dense, "e")
local loaded = false
return {
    render = function()
        return pencere.editor("e", { gutter = false })
    end,
    handle = function(event)
        if event.type == "viewport" and not loaded then
            loaded = true
            -- Half a line, then lines of 10 000 decorations: the second does not go with the first.
            pencere.tell_editor("e", { load = string.rep("a1", 2500) .. "\n" .. string.rep("a1", 5000)
                .. "\n" .. string.rep("a1", 5000) })
        end
        syntax:handle(event)
    end,
}
"#
    ))?;
    page.idle()?;
    assert!(most(&page) <= 10_000, "a reply handed {}", most(&page));
    assert_eq!(decorated(&page, "e", "syntax", 0), 5_000);
    assert_eq!(decorated(&page, "e", "syntax", 1), 10_000);
    assert_eq!(decorated(&page, "e", "syntax", 2), 10_000);
    Ok(())
}

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn a_closed_syntax_empties_its_layer_and_colours_no_more() -> Result<(), Error> {
    let mut page = open(&format!(
        "{DENSE}{}",
        r#"
local syntax = Syntax.new(dense, "e")
local loaded, status = false, "open"
local line = string.rep("a1", 5000)
local document = table.concat({ line, line, line, line }, "\n")
return {
    render = function()
        return pencere.div():size_full():col()
            :child(pencere.editor("e", { gutter = false }):grow(1))
            :child(pencere.text(status):id("close"):press("close"))
    end,
    handle = function(event)
        if event.type == "viewport" and not loaded then
            loaded = true
            pencere.tell_editor("e", { load = document })
        elseif event.type == "press" and pencere.layout.hit({ x = event.x, y = event.y }) == "close" then
            syntax:close()
            syntax:close()
            status = "closed"
            return true
        end
        syntax:handle(event)
    end,
}
"#
    ))?;
    // It has coloured some of the document and goes on at the next frame, with a timer of its own.
    assert!(decorated(&page, "e", "syntax", 0) > 0);
    assert!(page.asks_at().is_some());
    page.click("close")?;
    // The layer is emptied, and a second `close` does nothing.
    assert!(page.says("closed"), "{:?}", page.words());
    page.idle()?;
    assert!(page.asks_at().is_none());
    for line in 0..4 {
        assert_eq!(decorated(&page, "e", "syntax", line), 0, "line {line}");
    }
    // An edit after it colours nothing.
    page.focus_editor("e")?;
    page.type_text("z")?;
    page.idle()?;
    for line in 0..4 {
        assert_eq!(decorated(&page, "e", "syntax", line), 0, "line {line}");
    }
    Ok(())
}

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn a_token_that_reads_nothing_fails_the_page_with_its_languages_name_and_its_line() {
    let why = failing(
        r#"
        local Syntax = require("@pencere/syntax")
        local language = Syntax.define({
            name = "stuck",
            start = function() return {} end,
            token = function(stream)
                if stream:peek() == "!" then
                    return "x"
                end
                stream:next()
            end,
        })
        local syntax = Syntax.new(language, "e")
        local loaded = false
        return {
            render = function()
                return pencere.editor("e", { gutter = false })
            end,
            handle = function(event)
                if event.type == "viewport" and not loaded then
                    loaded = true
                    pencere.tell_editor("e", { load = "fine\nnot!" })
                end
                syntax:handle(event)
            end,
        }"#,
    );
    assert!(
        why.contains("stuck: line 2: token read nothing at column 4"),
        "{why}"
    );
}

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn a_language_reads_a_line_from_a_stream_as_codemirrors_does() -> Result<(), Error> {
    let page = open(
        r#"
        local seen = {}
        local language = require("@pencere/syntax").define({
            name = "probe",
            start = function() return { n = 0 } end,
            token = function(stream, state)
                state.n += 1
                if stream:sol() then
                    seen[#seen + 1] = stream:indentation()
                    stream:eat_space()
                    seen[#seen + 1] = stream:sol()
                    -- A pattern is read where the stream is, not further on.
                    seen[#seen + 1] = stream:match("b") or "no b"
                    seen[#seen + 1] = stream:match("(%a+)=(%d+)", false)
                    seen[#seen + 1] = stream:match("KEY", false, true)
                    seen[#seen + 1] = stream:match("[j-l]+", false, true)
                    seen[#seen + 1] = stream:eat(".") or "no dot"
                    seen[#seen + 1] = stream:eat("%a")
                    stream:backup(1)
                    stream:eat_while("[%w=]")
                    seen[#seen + 1] = stream:current()
                    stream:eat_space()
                    stream.start = stream.pos
                    seen[#seen + 1] = stream:column()
                    seen[#seen + 1] = stream:next()
                    seen[#seen + 1] = stream:skip_to("b") and stream.pos or "no b"
                    return "word"
                end
                stream:skip_to_end()
                return "rest"
            end,
        })
        local tokens, after = language:tokens("\t  Key=42 é ab")
        local said = {}
        for _, value in ipairs(seen) do
            said[#said + 1] = tostring(value)
        end
        for _, token in ipairs(tokens) do
            said[#said + 1] = token.name .. " " .. token.from .. "-" .. token.to
        end
        said[#said + 1] = "states " .. after.n
        return {
            render = function()
                return pencere.text(table.concat(said, ", "))
            end,
        }"#,
    )?;
    assert_eq!(
        page.tree_words(),
        vec![
            "6, false, no b, Key, Key, K, no dot, K, \t  Key=42, 13, é, 15, word 1-15, rest 15-16, \
             states 2"
                .to_owned()
        ]
    );
    Ok(())
}

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn a_language_gives_the_look_of_a_token_as_it_colours_one_for_a_text_not_in_an_editor()
-> Result<(), Error> {
    let page = open(
        r#"
        local Syntax = require("@pencere/syntax")
        local language = Syntax.define({
            name = "looks",
            start = function() return {} end,
            token = function(stream) stream:skip_to_end() return "x" end,
            styles = { keyword = { color = "accent" }, strong = { weight = 800 },
                string = { color = "success" } },
        })
        local function said(name)
            local look = language:look(name)
            if look == nil then
                return "none"
            end
            return tostring(look.color) .. "/" .. tostring(look.weight)
        end
        local copy = language:look("keyword")
        copy.color = "error"
        local ok, why = pcall(language.look, language, 5)
        return {
            render = function()
                return pencere.text(table.concat({
                    said("keyword"), said("keyword strong"), said("string.special"),
                    said("nothing"), said("keyword"), tostring(ok), why,
                }, ", "))
            end,
        }"#,
    )?;
    assert_eq!(
        page.tree_words(),
        vec![
            "accent/nil, accent/800, success/nil, none, accent/nil, false, \
             look takes the name of a token's style, not a number"
                .to_owned()
        ]
    );
    Ok(())
}

// --- Wakes and the kit's timers (`pencere.time`) -------------------------------------------------

/// The words of the page that start with `head`, the rest of the line.
fn shown(page: &Headless, head: &str) -> String {
    page.tree_words()
        .into_iter()
        .find_map(|line| line.strip_prefix(head).map(str::to_owned))
        .unwrap_or_else(|| panic!("the page shows no {head:?}: {:?}", page.tree_words()))
}

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn timers_run_in_the_order_of_their_times_a_stopped_one_never_and_what_they_return_is_one_reply()
-> Result<(), Error> {
    let mut page = open(
        r#"
local ran = {}
local told = {}
local stopped = nil
return {
    render = function()
        return pencere.div():size_full():command("start", "Start")
            :child(pencere.editor("e", { gutter = false }):grow(1))
            :child(pencere.text("ran " .. table.concat(ran, " ")))
            :child(pencere.text("told " .. table.concat(told, " ")))
    end,
    handle = function(event)
        told[#told + 1] = event.type
        if event.type == "command" and event.id == "start" then
            pencere.time.after(0.3, function()
                ran[#ran + 1] = "c"
                return true
            end)
            pencere.time.after(0.1, function()
                ran[#ran + 1] = "a"
                pencere.tell_editor("e", { load = "from a timer", more = true })
                return false
            end)
            stopped = pencere.time.after(0.2, function()
                ran[#ran + 1] = "never"
                return true
            end)
            -- At the time of the first: run after it, in the order they were made.
            pencere.time.after(0.1, function()
                ran[#ran + 1] = "b"
                ran[#ran + 1] = tostring(stopped:cancel()) .. "/" .. tostring(stopped:cancel())
                    .. "/" .. tostring(stopped:active())
                pencere.tell_editor("e", { load = ", and another" })
                return true
            end)
        end
    end,
}
"#,
    )?;
    assert_eq!(
        page.asks_at(),
        None,
        "a page with no timer asks to be woken for nothing"
    );
    page.command("start")?;
    // Set where the time was not known: the kit asks to be woken at once, to count from then.
    assert_eq!(page.asks_at(), Some(page.now()));
    let woken = page.idle()?;
    assert_eq!(woken, 3, "placed, then a and b together, then c");
    assert_eq!(shown(&page, "ran "), "a b true/false/false c");
    // What two timers returned at one wake went to the editor as one reply, in their order.
    assert_eq!(text(&page, "e"), "from a timer, and another");
    // The page's own `handle` never heard of the wakes its timers took.
    assert!(
        !shown(&page, "told ").contains("wake"),
        "{}",
        shown(&page, "told ")
    );
    Ok(())
}

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn a_timer_set_as_the_script_starts_ticks_with_no_event_and_the_page_hears_only_its_own_wake()
-> Result<(), Error> {
    let mut page = open(
        r#"
local ticks = 0
local own = {}
local clock
clock = pencere.time.every(0.5, function()
    ticks += 1
    if ticks == 3 then
        -- The page's own wake, asked from a timer: its `handle` is told of it.
        pencere.time.wake(0.25)
        return false
    end
    return true
end)
return {
    render = function()
        return pencere.div()
            :child(pencere.text("ticks " .. ticks))
            :child(pencere.text("own " .. table.concat(own, " ")))
    end,
    handle = function(event)
        if event.type == "wake" then
            own[#own + 1] = event.now == pencere.time.now() and "now" or "not now"
            clock:cancel()
            return true
        end
    end,
}
"#,
    )?;
    // The first page asked for it: nothing else could, for nothing of the person's comes. The frame
    // that draws the page is the first at that time, and placed the timer: the first tick is half
    // a second on.
    assert_eq!(page.asks_at(), Some(0.5));
    assert_eq!(shown(&page, "ticks "), "0");
    assert!(page.step()?);
    assert_eq!(shown(&page, "ticks "), "1");
    // A view out of sight for two seconds: its host wakes the page a second apart at the soonest,
    // and each wake runs the timer once, not once for each run it fell behind on.
    page.hide(2.0)?;
    // Seen again: what it shows now.
    page.refresh()?;
    assert_eq!(shown(&page, "ticks "), "3");
    assert_eq!(shown(&page, "own "), "");
    // The page's own wake, a quarter of a second after the third tick: its `handle` is told, with
    // the time it is given as `pencere.time.now()`.
    assert!(page.step()?);
    assert_eq!(shown(&page, "own "), "now");
    assert_eq!(
        page.asks_at(),
        None,
        "the clock was stopped and nothing is asked"
    );
    assert!(!page.step()?);
    assert_eq!(shown(&page, "ticks "), "3");
    Ok(())
}

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn a_page_that_sets_no_timer_and_asks_no_wake_is_asked_nothing_new_and_told_nothing_new()
-> Result<(), Error> {
    let mut page = open(
        r#"
local told = {}
return {
    render = function(size, now)
        return pencere.div():size_full():command("go", "Go")
            :child(pencere.editor("e", { gutter = false }):grow(1))
            :child(pencere.text("told " .. table.concat(told, " ")))
            :child(pencere.text(string.format("now %s", tostring(pencere.time.now() == now))))
    end,
    handle = function(event)
        told[#told + 1] = event.type
        return true
    end,
}
"#,
    )?;
    page.focus_editor("e")?;
    page.type_text("plain words")?;
    page.command("go")?;
    page.advance(0.1)?;
    assert_eq!(page.asks_at(), None);
    assert!(!page.step()?);
    assert!(!shown(&page, "told ").contains("wake"));
    assert!(shown(&page, "told ").contains("command"));
    assert_eq!(shown(&page, "now "), "true");
    Ok(())
}

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn a_timer_set_as_the_page_settles_is_asked_for_with_no_event() -> Result<(), Error> {
    let page = open(
        r#"
local set, ran = false, false
return {
    render = function()
        return pencere.text(ran and "ran" or "waits")
    end,
    settle = function()
        if not set then
            set = true
            pencere.time.after(0, function()
                ran = true
                return true
            end)
        end
        return false
    end,
}
"#,
    )?;
    // A settle has no reply: the kit asks for the page again, and its frame asks to be woken — at
    // once, which the frame that draws that page does, at the time the page opened.
    assert_eq!(page.tree_words(), vec!["ran".to_owned()]);
    assert_eq!(page.now(), 0.0, "no time went by for it");
    assert_eq!(page.asks_at(), None);
    assert!(
        page.told()
            .iter()
            .all(|event| !matches!(event, Event::Input(_))),
        "with no event of the person's"
    );
    Ok(())
}

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn a_timer_that_fails_fails_the_page_at_its_line_and_a_wake_that_is_no_time_is_a_mistake() {
    // An error in a timer is the page's, said with its line.
    let mut page = open(
        "pencere.time.after(0.1, function()\n    error(\"the timer broke\")\nend)\nreturn { render = function() return pencere.div() end }",
    )
    .expect("the page opens");
    let why = failed(page.idle().map(drop));
    assert!(why.starts_with("page.lua:2: the timer broke"), "{why}");
    assert!(page.ended().is_some());
    // Set with what is not a time, a timer is a mistake where it is set.
    for (set, what) in [
        (
            "pencere.time.after(-1, print)",
            "pencere.time.after takes a number of seconds",
        ),
        (
            "pencere.time.every(0, print)",
            "the time between two runs is more than 0 seconds",
        ),
        ("pencere.time.after(1, 2)", "the function to run"),
    ] {
        let why = failing(&format!(
            "local x = 1\n{set}\nreturn {{ render = function() return pencere.div() end }}"
        ));
        assert!(why.starts_with("page.lua:2:"), "{set}: {why}");
        assert!(why.contains(what), "{set}: {why}");
    }
    // A wake asked in what is no number of seconds fails the page, at the line that asked.
    for wake in ["-1", "\"soon\"", "0/0"] {
        let mut page = open(&format!(
            r#"return {{
    render = function() return pencere.div():command("go", "Go") end,
    handle = function(event) if event.type == "command" then pencere.time.wake({wake}) end end,
}}"#
        ))
        .expect("the page opens");
        let why = failed(page.command("go"));
        assert!(
            why.contains("page.lua:3: pencere.time.wake takes a number of seconds, 0 or more"),
            "{why}"
        );
    }
}

/// An editor the page names is made when the page is laid out, shown or hidden, and the page is
/// told so with its text posted: the documents of a page of tabs are loaded as the editors come,
/// the one in front and the hidden ones alike, with no guess at when the layout came.
#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn an_editor_says_it_is_ready_shown_or_hidden_and_takes_a_load_then() -> Result<(), Error> {
    let page = open(
        r#"
        local said = {}
        return {
            render = function()
                local hidden = pencere.editor("back"):grow(1):hidden()
                return pencere.div():size_full()
                    :child(pencere.editor("front"):grow(1))
                    :child(hidden)
                    :child(pencere.text(table.concat(said, "|")))
            end,
            handle = function(event)
                if event.type == "editor_ready" then
                    said[#said + 1] = event.editor .. " v" .. event.version .. " read "
                        .. tostring(pencere.layout.editor_version(event.editor))
                    pencere.tell_editor(event.editor, { load = event.editor .. " text" })
                    return true
                elseif event.type == "editor_refused" then
                    said[#said + 1] = "refused " .. event.reason
                    return true
                end
            end,
        }
        "#,
    )?;
    assert_eq!(text(&page, "front"), "front text");
    assert_eq!(text(&page, "back"), "back text");
    assert_eq!(
        page.tree_words(),
        vec!["front v0 read 0|back v0 read 0".to_owned()]
    );
    Ok(())
}

/// A change the page makes without a place in the history (a file read again from disk) is not
/// undone, what the person did before it still is, over it; and the page's name for a change is
/// told back with it.
#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn a_change_kept_out_of_the_history_leaves_what_was_done_before_it_to_undo() -> Result<(), Error> {
    let mut page = open(
        r#"
        local said = {}
        return {
            render = function()
                return pencere.div():size_full()
                    :child(pencere.editor("e"):grow(1))
                    :child(pencere.text(table.concat(said, "|")))
            end,
            handle = function(event)
                if event.type == "editor_ready" then
                    pencere.tell_editor("e", { load = "abc" })
                    return false
                elseif event.type == "edit" then
                    said[#said + 1] = event.origin .. (event.tag and (":" .. event.tag) or "")
                    return true
                end
            end,
            message = function(message)
                local at = pencere.layout.editor_length("e") + 1
                pencere.tell_editor("e", {
                    change = { { from = at, to = at, insert = message.insert } },
                    base = pencere.layout.editor_version("e"),
                    history = false,
                    tag = "disk",
                })
                return false
            end,
        }
        "#,
    )?;
    page.focus_editor("e")?;
    page.type_text("x")?;
    page.tell(r#"{"insert":"!"}"#)?;
    assert_eq!(text(&page, "e"), "xabc!");
    page.press("cmd+z")?;
    assert_eq!(text(&page, "e"), "abc!");
    page.press("cmd+shift+z")?;
    assert_eq!(text(&page, "e"), "xabc!");
    assert_eq!(
        page.tree_words(),
        vec!["load|person|page:disk|undo|redo".to_owned()]
    );
    Ok(())
}

/// A place revealed goes where the page asks in the room: as near as it takes (the default), at
/// the top, in the middle or at the bottom; and the commands of whole lines are the page's to ask.
#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn a_place_is_revealed_where_the_page_asks_and_the_commands_of_lines_are_asked_by_name()
-> Result<(), Error> {
    let mut page = open(
        r#"
        local lines = {}
        for n = 1, 400 do lines[n] = "line " .. n end
        return {
            render = function()
                return pencere.div():size_full():child(pencere.editor("e", { gutter = false }):h(200))
            end,
            handle = function(event)
                if event.type == "editor_ready" then
                    pencere.tell_editor("e", { load = table.concat(lines, "\n") })
                    return false
                end
            end,
            message = function(message)
                local version = pencere.layout.editor_version("e")
                if message.command then
                    pencere.tell_editor("e", { command = message.command })
                    return false
                end
                pencere.tell_editor("e", {
                    reveal = pencere.layout.line_start("e", message.line),
                    version = version,
                    align = message.align,
                })
                return false
            end,
        }
        "#,
    )?;
    let offset = |page: &Headless| {
        page.laid()
            .and_then(|laid| laid.scroll_extent(Id::named("e")))
            .map_or(-1.0, |extent| extent.offset.y)
    };
    let row = page
        .laid()
        .and_then(|laid| laid.scroll_extent(Id::named("e")))
        .map_or(0.0, |extent| extent.content.h / 400.0);
    // Line 201 (from 1) is the row 200 from the top.
    page.tell(r#"{"line":201,"align":"start"}"#)?;
    let start = offset(&page);
    assert!((start - 200.0 * row).abs() <= row, "{start} {row}");
    page.tell(r#"{"line":201,"align":"center"}"#)?;
    let center = offset(&page);
    assert!((center - (200.5 * row - 100.0)).abs() <= row, "{center}");
    page.tell(r#"{"line":201,"align":"end"}"#)?;
    let end = offset(&page);
    assert!((end - (201.0 * row - 200.0)).abs() <= row, "{end}");
    // Already in view: the nearest way does not move it.
    page.tell(r#"{"line":200}"#)?;
    assert_eq!(offset(&page), end);
    page.focus_editor("e")?;
    page.caret_to("e", 0)?;
    page.tell(r#"{"command":"delete_lines"}"#)?;
    page.tell(r#"{"command":"select_line"}"#)?;
    page.tell(r#"{"command":"fold_all"}"#)?;
    assert!(text(&page, "e").starts_with("line 2\nline 3"));
    assert_eq!(
        page.editor("e").map(|buffer| buffer.ranges().to_vec()),
        Some(vec![pencere_view::edit::Range::new(0, 7)])
    );
    Ok(())
}

// --- The gutter -----------------------------------------------------------------------------------

const GUTTER: &str = include_str!("../../../examples/gutter-lua/src/view/page.lua");

fn gutter_events(page: &Headless) -> Vec<&pencere_view::edit::GutterEvent> {
    page.told()
        .iter()
        .filter_map(|event| match event {
            Event::Gutter(gutter) => Some(gutter),
            _ => None,
        })
        .collect()
}

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn the_pointer_is_the_i_beam_over_the_text_the_arrow_in_the_gutter_and_the_hand_where_it_answers()
-> Result<(), Error> {
    use pencere_view::Cursor;
    let mut page = open(GUTTER)?;
    let cell = |page: &Headless, column: &str, line: usize| {
        let rect = page
            .gutter_cell("code", column, line)
            .expect("a cell in view");
        Point::new(rect.x + rect.w / 2.0, rect.y + rect.h / 2.0)
    };
    // The column of breakpoints answers a press, the numbers and the buttons that fold (where none
    // does) do not, the text is the editor's.
    page.move_to(cell(&page, "breakpoints", 2))?;
    assert_eq!(page.cursor(), Some(Cursor::Pointer));
    page.move_to(cell(&page, "numbers", 2))?;
    assert_eq!(page.cursor(), Some(Cursor::Arrow));
    page.move_to(cell(&page, "folds", 2))?;
    assert_eq!(page.cursor(), Some(Cursor::Arrow));
    let numbers = cell(&page, "numbers", 2);
    page.move_to(Point::new(numbers.x + 300.0, numbers.y))?;
    assert_eq!(page.cursor(), Some(Cursor::Text));
    // Back over the gutter: the arrow again, not the I-beam the text had left.
    page.move_to(cell(&page, "changes", 20))?;
    assert_eq!(page.cursor(), Some(Cursor::Pointer));
    Ok(())
}

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn a_press_in_a_column_of_the_pages_puts_a_breakpoint_where_there_is_none_and_takes_it_away()
-> Result<(), Error> {
    let mut page = open(GUTTER)?;
    let marks = |page: &Headless| {
        let buffer = page.editor("code").expect("the editor");
        buffer
            .decorations_in(0, buffer.len_chars())
            .into_iter()
            .filter(|(_, d)| matches!(&d.mark, Mark::Gutter(m) if m.column == "breakpoints"))
            .count()
    };
    assert_eq!(marks(&page), 0);
    // Over an empty cell the column shows a faint dot, the breakpoint to be put.
    page.hover_gutter("code", "breakpoints", 6)?;
    let faint = |page: &Headless| {
        page.list()
            .items
            .iter()
            .filter(|item| matches!(item, Paint::Quad(q) if q.fill.is_some_and(|f| f.role() == Some(Role::Red)) && q.radii[0] > 0.0))
            .count()
    };
    assert_eq!(faint(&page), 1);
    page.click_gutter("code", "breakpoints", 6, pencere_view::Button::Left)?;
    assert_eq!(marks(&page), 1);
    // The page was told: which column and line, where the cell was and that nothing was there.
    let event = gutter_events(&page)
        .into_iter()
        .find(|e| e.kind == pencere_view::edit::GutterKind::Press)
        .expect("a press");
    assert_eq!((event.column.as_str(), event.line), ("breakpoints", 6));
    assert!(event.marker.is_none());
    assert_eq!(page.gutter_cell("code", "breakpoints", 6), Some(event.rect));
    // The caret did not move and nothing was selected: the press was the page's.
    assert_eq!(page.editor("code").map(|b| b.ranges().len()), Some(1));
    assert_eq!(
        page.editor("code").map(|b| b.ranges()[0].is_empty()),
        Some(true)
    );
    // The marker has a label: the screen reader says it and the host shows it while the pointer rests.
    assert!(
        page.outline()
            .tips
            .iter()
            .any(|tip| tip.words == "Breakpoint on line 7")
    );
    assert!(
        page.outline()
            .accessible
            .iter()
            .any(|item| item.words == "Breakpoint on line 7")
    );
    // A press on it takes it away; another button is the menu, told and nothing else here.
    page.click_gutter("code", "breakpoints", 6, pencere_view::Button::Right)?;
    assert_eq!(marks(&page), 1);
    assert!(
        gutter_events(&page)
            .iter()
            .any(|e| e.button == pencere_view::Button::Right)
    );
    page.click_gutter("code", "breakpoints", 6, pencere_view::Button::Left)?;
    assert_eq!(marks(&page), 0);
    // The numbers are the editor's: a press selects the line.
    page.click_gutter("code", "numbers", 2, pencere_view::Button::Left)?;
    let ranges = page
        .editor("code")
        .map(|b| b.ranges().to_vec())
        .unwrap_or_default();
    assert_eq!(ranges.len(), 1);
    assert!(!ranges[0].is_empty());
    Ok(())
}

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn a_press_that_opens_a_menu_in_a_column_that_hears_it_is_told_as_context_and_the_main_one_as_press()
-> Result<(), Error> {
    let mut page = open(
        r#"
local told = {}
return {
	render = function()
		return pencere.div():size_full()
			:child(pencere.editor("code", { gutters = { { name = "dots", width = 14, events = { "press", "context" } }, "numbers" } }):grow(1))
			:child(pencere.text(table.concat(told, " ")))
	end,
	handle = function(event)
		if event.type == "editor_ready" then
			pencere.tell_editor("code", { { load = "a\nb\nc" } })
			return false
		elseif event.type == "gutter" then
			told[#told + 1] = event.kind .. ":" .. event.button
			return true
		end
	end,
}
"#,
    )?;
    page.click_gutter("code", "dots", 1, pencere_view::Button::Left)?;
    page.click_gutter("code", "dots", 1, pencere_view::Button::Right)?;
    page.click_gutter("code", "dots", 1, pencere_view::Button::Middle)?;
    assert!(
        page.says("press:left context:right context:middle"),
        "{:?}",
        page.words()
    );
    // The word of a column's events was `menu`.
    let failed = failing(
        r#"return { render = function() return pencere.editor("e", { gutters = { { name = "dots", events = { "menu" } } } }) end }"#,
    );
    assert!(failed.contains("\"context\""), "{failed}");
    Ok(())
}

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn a_press_on_a_bar_opens_a_zone_the_pages_element_stands_in_and_scrolls_with_the_text()
-> Result<(), Error> {
    let mut page = open(GUTTER)?;
    assert!(page.zone("code", "peek").is_none());
    assert!(page.bounds("peek").is_none());
    // The bar of the modified lines (3 to 5): a press on its second line opens the peek after the
    // last of them.
    page.click_gutter("code", "changes", 4, pencere_view::Button::Left)?;
    let gap = page.zone("code", "peek").expect("a gap is open");
    assert!(gap.h >= 60.0, "{gap:?}");
    let element = page.bounds("peek").expect("the page's element");
    assert_eq!((element.x, element.y), (gap.x, gap.y));
    assert!(
        element.h <= gap.h + 0.01,
        "the element {element:?} fits its gap {gap:?}"
    );
    // The text after the gap went down by it: line 6 is a gap below where it was.
    let after = page.gutter_cell("code", "numbers", 6).expect("line 6");
    assert!(after.y >= gap.y + gap.h - 0.01, "{after:?} {gap:?}");
    // Scrolled, the gap and the element go up together, as the text does.
    page.scroll_to("code", 60.0)?;
    let moved = page.zone("code", "peek").expect("still open");
    let element = page.bounds("peek").expect("the element");
    assert!((gap.y - moved.y - 60.0).abs() < 1.0, "{gap:?} {moved:?}");
    assert!((element.y - moved.y).abs() < 0.01, "{element:?} {moved:?}");
    // Esc closes it, and the gap with it.
    page.press("escape")?;
    assert!(page.zone("code", "peek").is_none());
    assert!(page.bounds("peek").is_none());
    Ok(())
}

// --- What the pointer rests on -----------------------------------------------------------------------

/// A page that shows a card by the word the pointer rests on, as a page of a language server's
/// client does: it hears of the rest (`hover`), names the word's range, and puts a card beside it.
const HOVER: &str = r#"
local b = pencere
local text = "alpha beta\ngamma delta"
local card = nil
local version = 0

local function layer(from, to)
	return { decorate = "card", version = version, from = 1, to = #text + 1, decorations = card and {
		{ from = card.from, to = card.to, anchor = "card" },
	} or {} }
end

local function render()
	local root = b.div():size_full():child(
		b.editor("code", { gutter = false, events = { "hover" }, hover = { delay = 0.5 } }):size_full()
	)
	if card then
		root:child(b.div():id("card"):w(120):h(40):bg("raised2")
			:anchor(pencere.range_of("code", "card"), "below")
			:child(b.text("card " .. card.word)))
	end
	return root
end

local function handle(event)
	if event.type == "editor_ready" then
		pencere.tell_editor("code", { { load = text } })
		return false
	elseif event.type == "edit" then
		version = event.version
		pencere.tell_editor("code", { { decorate = "diagnostics", version = version, from = 1, to = #text + 1,
			decorations = { { from = 1, to = 6, underline = { wavy = "error" }, id = "e1" } } } })
		return false
	elseif event.type == "hover" and event.kind == "dwell" then
		card = { from = event.from, to = event.to,
			word = pencere.layout.editor_text("code", event.from, event.to) .. #event.hits }
		pencere.tell_editor("code", { layer() })
		return true
	elseif event.type == "hover" and event.kind == "leave" then
		card = nil
		pencere.tell_editor("code", { layer() })
		return true
	end
	return nil
end

return { render = render, handle = handle }
"#;

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn a_page_that_hears_of_the_rest_puts_a_card_by_the_word_and_takes_it_away_when_the_pointer_goes()
-> Result<(), Error> {
    let mut page = open(HOVER)?;
    // The pointer is over `alpha` (4 in from the room's edge, a letter is some 7 wide).
    page.dwell("code", 12.0, 12.0)?;
    assert!(page.says("card alpha1"), "{:?}", page.words());
    let word = page
        .anchor_rect("code", "card")
        .expect("the range is a box");
    let card = page.bounds("card").expect("the card");
    assert_eq!((card.x, card.y), (word.x, word.bottom()));
    // The rest was told with the styles of an `id` that hold the place: the one that is under.
    let told = page
        .told()
        .iter()
        .find_map(|event| match event {
            Event::Hover(hover) if hover.kind == pencere_view::edit::HoverKind::Dwell => {
                Some(hover)
            }
            _ => None,
        })
        .expect("a rest");
    assert_eq!((told.from, told.to), (0, 5));
    assert_eq!(told.hits.len(), 1);
    assert_eq!(told.hits[0].id, "e1");
    // The word at a place, by the same rule the pointer's rest uses.
    // On `beta`: the card for the first goes, and one for the second comes.
    page.dwell("code", 60.0, 12.0)?;
    assert!(page.says("card beta0"), "{:?}", page.words());
    assert!(!page.says("card alpha1"));
    // Off the page: the card goes.
    page.leave()?;
    page.advance(0.1)?;
    assert!(!page.says("card beta0"), "{:?}", page.words());
    assert_eq!(page.anchor_rect("code", "card"), None);
    Ok(())
}

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn the_word_at_a_place_is_the_double_clicks_and_an_option_the_editor_has_not_is_an_error()
-> Result<(), Error> {
    let page = open(
        r#"
local b = pencere
local said = nil
return {
	render = function()
		return b.div():size_full():child(b.editor("code", { gutter = false }):size_full()):child(b.text(said or "none"))
	end,
	handle = function(event)
		if event.type == "editor_ready" then
			pencere.tell_editor("code", { { load = "foo.bar  baz" } })
			return false
		elseif event.type == "edit" then
			local word, run = pencere.layout.word_at("code", 5), pencere.layout.word_at("code", 8)
			said = word.from .. "-" .. word.to .. " " .. run.from .. "-" .. run.to .. " " .. tostring(pencere.layout.word_at("code", 99))
			return true
		end
		return nil
	end,
}
"#,
    )?;
    // `bar` is 5 to 8 (from 1, the end not in it); a place in the spaces is their run, 8 to 10; none
    // past the end.
    assert!(page.says("5-8 8-10 nil"), "{:?}", page.words());
    let why = failing(
        r#"
return { render = function() return pencere.editor("code", { hover = 1, hovr = {} }) end }
"#,
    );
    assert!(why.contains("an editor has no option hovr"), "{why}");
    Ok(())
}

// --- A press that is the page's, links while a modifier is held, and the editor's keys -----------------

/// A page that makes a link of the word under the pointer while ⌘ is held: it hears of the word the
/// pointer came to, asks its (pretend) language server, and draws a look that is `held` and `over`
/// where the answer says; a ⌘-press on it is told with the link's name.
pub(crate) const LINKS: &str = r#"
local b = pencere
local text = "alpha beta\ngamma delta"
local version = 0
local told = {}
local function layer(links)
	local marks = {}
	for _, link in links do
		table.insert(marks, { from = link.from, to = link.to, color = "accent", underline = "accent",
			held = "mod", over = true, id = "def:" .. link.from })
	end
	return { decorate = "links", version = version, from = 1, to = #text + 1, decorations = marks }
end
return {
	render = function()
		local says = table.concat(told, " ")
		return b.div():size_full():child(
			b.editor("code", {
				gutter = false,
				events = { "target" },
				gestures = { ["mod+press"] = "target", ["alt+press"] = "add_caret" },
				keymap = { ["mod+d"] = "select_all", ["mod+a"] = false, ["mod+k mod+u"] = "undo" },
			}):grow(1)):child(b.text(says):id("told"))
	end,
	handle = function(event)
		if event.type == "editor_ready" then
			pencere.tell_editor("code", { { load = text } })
			return false
		elseif event.type == "edit" then
			version = event.version
		elseif event.type == "target" then
			table.insert(told, event.kind .. ":" .. event.source .. ":" .. tostring(event.id))
			if event.kind == "enter" then
				pencere.tell_editor("code", { layer({ { from = event.from, to = event.to } }) })
				return true
			elseif event.kind == "leave" then
				pencere.tell_editor("code", { layer({}) })
				return true
			end
			return true
		elseif event.type == "keymap_pending" then
			table.insert(told, "chord:" .. table.concat(event.keys, ","))
			return true
		end
		return nil
	end,
}
"#;

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn a_modifier_makes_a_link_of_the_word_under_the_pointer_and_a_press_on_it_is_the_pages()
-> Result<(), Error> {
    use pencere_view::Cursor;
    let mut page = open(LINKS)?;
    let command = Mods {
        command: true,
        ..Mods::default()
    };
    page.move_to(Point::new(12.0, 12.0))?;
    assert_eq!(page.cursor(), Some(Cursor::Text));
    // ⌘ held over a word: the page is told of the word, answers with a look, and the pointer is the hand
    // though it did not move.
    page.hold(command)?;
    page.advance(0.2)?;
    assert!(page.says("enter:word:nil"), "{:?}", page.words());
    assert_eq!(page.cursor(), Some(Cursor::Pointer));
    // The look is the editor's to draw, by the modifier: let go, it is gone from the draw list and the
    // page is told the word was left.
    page.release()?;
    page.advance(0.2)?;
    assert!(
        page.says("enter:word:nil leave:word:nil"),
        "{:?}",
        page.words()
    );
    assert_eq!(page.cursor(), Some(Cursor::Text));
    // A ⌘-press: the caret stays, the page is told it with the link's name when it is on one.
    page.hold(command)?;
    page.advance(0.2)?;
    let before = page.editor("code").map(|b| b.ranges().to_vec());
    page.click_holding(Point::new(12.0, 12.0), command)?;
    assert!(page.says("press:link:def:1"), "{:?}", page.words());
    assert_eq!(page.editor("code").map(|b| b.ranges().to_vec()), before);
    Ok(())
}

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn the_keys_a_page_changes_and_the_chords_it_adds_work_and_a_bad_table_fails_where_it_is_written()
-> Result<(), Error> {
    let mut page = open(LINKS)?;
    page.focus_editor("code")?;
    page.press("cmd+d")?;
    assert_eq!(
        page.editor("code").map(|b| b.ranges()[0].is_empty()),
        Some(false),
        "⌘D selects all here"
    );
    page.press("cmd+k")?;
    assert!(page.says("chord:cmd+k"), "{:?}", page.words());
    page.press("cmd+u")?;
    assert!(page.says("chord:cmd+k chord:"), "{:?}", page.words());
    for (table, why) in [
        (
            r#"{ ["mod+q"] = "no_such_command" }"#,
            "no command of an editor",
        ),
        (r#"{ ["mod+q"] = "move" }"#, "needs more than its name"),
        // The words of the keymap are an editor's commands and a few of its own: `to_line_start` is
        // `delete_to_line_start`.
        (
            r#"{ ["mod+q"] = "to_line_start" }"#,
            "no command of an editor",
        ),
        (
            r#"{ ["mod+q"] = "to_line_end" }"#,
            "no command of an editor",
        ),
        (
            r#"{ ["mod+q mod+q mod+q mod+q mod+q"] = "undo" }"#,
            "one to four keys",
        ),
    ] {
        let failed = failing(&format!(
            "return {{ render = function() return pencere.editor(\"e\", {{ keymap = {table} }}) end }}"
        ));
        assert!(failed.contains(why), "{failed}");
    }
    // What the sandbox refuses (a press of the page's with no word of it in the events) it says as it
    // does a malformed reply.
    let refused = Headless::script(
        r#"return { render = function() return pencere.editor("e", { gestures = { ["mod+press"] = "target" } }) end }"#,
    )
    .size(1000.0, 700.0)
    .open()
    .map(drop);
    assert!(
        matches!(&refused, Err(Error::Ended(Fault::Malformed(why))) if why.contains("needs the editor's events")),
        "{refused:?}"
    );
    let failed = failing(
        r#"return { render = function() return pencere.editor("e", { gestures = { ["mod+tap"] = "word" } }) end }"#,
    );
    assert!(failed.contains("ends in \"press\""), "{failed}");
    // A count is written `press*2` and no other way, and a press that does nothing is `false`.
    for gesture in ["press\u{d7}2", "pressx2", "press*4", "press*1"] {
        let failed = failing(&format!(
            r#"return {{ render = function() return pencere.editor("e", {{ gestures = {{ ["{gesture}"] = "word" }} }}) end }}"#
        ));
        assert!(
            failed.contains("counts its presses as"),
            "{gesture}: {failed}"
        );
    }
    let failed = failing(
        r#"return { render = function() return pencere.editor("e", { gestures = { ["press"] = "nothing" } }) end }"#,
    );
    assert!(failed.contains("does \"nothing\""), "{failed}");
    // What an editor's keys do is its `input`; `keys` was its name.
    let failed = failing(
        r#"return { render = function() return pencere.editor("e", { keys = "page" }) end }"#,
    );
    assert!(failed.contains("keys"), "{failed}");
    Ok(())
}

/// A modifier has one name wherever a page writes it: a press, the keys of an editor and the
/// modifiers a look or a group of widgets waits for read the words the keys of a command read.
#[test]
#[ignore = "heavy: compiles the interpreter and drives it for seconds; make check-heavy"]
fn a_modifier_has_one_name_wherever_a_page_writes_it() -> Result<(), Error> {
    for other in ["command", "super", "meta", "control", "option", "opt"] {
        let failed = failing(&format!(
            r#"return {{ render = function() return pencere.editor("e", {{ gestures = {{ ["{other}+press"] = "word" }} }}) end }}"#
        ));
        assert!(
            failed.contains("no modifier or button"),
            "{other}: {failed}"
        );
        let failed = failing(&format!(
            r#"return {{ render = function() return pencere.editor("e", {{ widgets = {{ hints = {{ show = "unless_held", hold = "{other}" }} }} }}) end }}"#
        ));
        assert!(failed.contains("modifiers joined by"), "{other}: {failed}");
        let refused = open(&format!(
            r#"return {{ render = function() return pencere.editor("e", {{ keymap = {{ ["{other}+d"] = "undo" }} }}) end }}"#
        ))
        .map(drop);
        assert!(
            matches!(&refused, Err(Error::Ended(Fault::Malformed(why))) if why.contains("are not keys")),
            "{other}: {refused:?}"
        );
    }
    open(
        r#"return { render = function() return pencere.editor("e", {
            gestures = { ["cmd+press"] = "word", ["ctrl+press"] = "add_caret", ["alt+press"] = "column" },
            keymap = { ["cmd+d"] = "undo", ["ctrl+d"] = "undo", ["alt+d"] = false },
            widgets = { hints = { show = "unless_held", hold = "cmd+ctrl+alt+shift" } },
        }) end }"#,
    )?;
    Ok(())
}

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn a_window_that_loses_the_keyboard_lets_go_of_the_modifiers_and_the_links_they_made()
-> Result<(), Error> {
    use pencere_view::Cursor;
    let mut page = open(LINKS)?;
    let command = Mods {
        command: true,
        ..Mods::default()
    };
    page.move_to(Point::new(12.0, 12.0))?;
    page.hold(command)?;
    page.advance(0.2)?;
    assert_eq!(page.cursor(), Some(Cursor::Pointer));
    page.set_active(false)?;
    page.advance(0.2)?;
    assert!(page.says("leave:word:nil"), "{:?}", page.words());
    assert_eq!(page.cursor(), Some(Cursor::Text));
    Ok(())
}

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn a_key_that_is_a_command_of_the_page_and_the_start_of_a_chord_of_an_editor_is_said_where_it_is_written()
 {
    let refused = Headless::script(
        r#"return { render = function()
            return pencere.div():command("run", "Run", "cmd+d", true)
                :child(pencere.editor("e", { keymap = { ["mod+d mod+x"] = "select_all" } }))
        end }"#,
    )
    .size(1000.0, 700.0)
    .open()
    .map(drop);
    assert!(
        matches!(&refused, Err(Error::Ended(Fault::Malformed(why))) if why.contains("also a key of an editor's keymap")),
        "{refused:?}"
    );
}

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn what_an_editors_keys_do_is_read_back_as_the_page_changed_them_and_a_double_press_is_a_line_if_it_says()
-> Result<(), Error> {
    let mut page = open(
        r#"
local b = pencere
local said = nil
return {
	render = function()
		return b.div():size_full():child(b.editor("code", { gutter = false,
			keymap = { ["mod+d"] = "undo", ["mod+a"] = false, ["mod+k mod+u"] = { command = "move", movement = "down" } },
			gestures = { ["press*2"] = "line" } }):grow(1)):child(b.text(said or "none"))
	end,
	handle = function(event)
		if event.type == "editor_ready" then
			pencere.tell_editor("code", { { load = "alpha beta\ngamma" } })
			return false
		elseif event.type == "edit" then
			local table_of = {}
			for _, entry in pencere.layout.keymap("code") do
				table_of[entry.keys] = entry.does
			end
			said = tostring(table_of["cmd+d"]) .. " " .. tostring(table_of["cmd+a"]) .. " "
				.. tostring(table_of["cmd+k cmd+u"] ~= nil) .. " " .. tostring(table_of["cmd+c"]) .. " "
				.. tostring(type(table_of["left"])) .. " " .. tostring(table_of["cmd+backspace"])
			return true
		end
		return nil
	end,
}
"#,
    )?;
    // The page's: ⌘D is Undo now, ⌘A is none, the chord is there, ⌘C is what it was, ← a table.
    assert!(
        page.says("undo nil true copy table delete_to_line_start"),
        "{:?}",
        page.words()
    );
    // Two quick presses are the line, as it says (the editor took them for a word).
    page.pointer(pencere_view::Input::Press {
        at: Point::new(12.0, 12.0),
        button: pencere_view::Button::Left,
        mods: Mods::default(),
        count: 2,
    })?;
    page.pointer(pencere_view::Input::Release {
        at: Point::new(12.0, 12.0),
        button: pencere_view::Button::Left,
        mods: Mods::default(),
    })?;
    let selected = page.editor("code").map(|b| b.ranges()[0]);
    assert_eq!(selected.map(|r| (r.start(), r.end())), Some((0, 11)));
    Ok(())
}

// --- Text that is not the document's ---------------------------------------------------------------------

/// A page that puts an inlay hint before the second word and an error at the end of the first line, the
/// hint with a name and a card standing by it, in a group that is hidden while ⌃⌥ are held.
pub(crate) const HINTS: &str = r#"
local b = pencere
local text = "alpha beta\ngamma delta"
local version = 0
local told = {}
local function layer()
	return { decorate = "hints", version = version, from = 1, to = #text + 1, decorations = {
		{ from = 7, to = 7, widget = { "name:", { " int", id = "type:int", color = "accent" } }, side = "before",
			group = "hints", id = "hint", anchor = "hint" },
		{ from = 1, to = 1, widget = "expected `;` here, and a rather long message about it", side = "end",
			group = "errors", color = "error" },
	} }
end
return {
	render = function()
		return b.div():size_full():child(
			b.editor("code", { gutter = false, events = { "hover", "target" },
				widgets = { hints = { show = "unless_held" }, errors = { gap = 24 } } }):grow(1))
			:child(b.text(table.concat(told, " ")):id("told"))
	end,
	handle = function(event)
		if event.type == "editor_ready" then
			pencere.tell_editor("code", { { load = text } })
			return false
		elseif event.type == "edit" then
			version = event.version
			pencere.tell_editor("code", { layer() })
			return false
		elseif event.type == "target" then
			table.insert(told, event.kind .. ":" .. event.source .. ":" .. tostring(event.id))
			return true
		elseif event.type == "hover" then
			table.insert(told, "hover:" .. event.over .. ":" .. tostring(event.id))
			return true
		end
		return nil
	end,
}
"#;

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn a_page_puts_a_hint_in_a_line_and_one_at_its_end_and_presses_and_rests_on_the_hint_are_told()
-> Result<(), Error> {
    let mut page = open(HINTS)?;
    let hint = page.anchor_rect("code", "hint").expect("the hint's box");
    // It stands before `beta`, in the first line: the text of the line goes on after it.
    assert!(page.says("alpha "), "{:?}", page.words());
    assert!(
        page.words().iter().any(|w| w.contains("name:")),
        "{:?}",
        page.words()
    );
    assert!(
        page.words().iter().any(|w| w.contains("expected")),
        "{:?}",
        page.words()
    );
    // The text of the document is as it was.
    assert_eq!(
        page.editor("code").map(|b| b.text()),
        Some("alpha beta\ngamma delta".to_string())
    );
    // A press on it is the page's with no modifier, by the part's name, and the caret stays.
    let before = page.editor("code").map(|b| b.ranges().to_vec());
    let at = Point::new(hint.x + hint.w - 6.0, hint.y + hint.h / 2.0);
    page.click_at(at)?;
    assert!(page.says("press:widget:type:int"), "{:?}", page.words());
    assert_eq!(page.editor("code").map(|b| b.ranges().to_vec()), before);
    // A rest on it is told as a rest on a widget.
    page.move_to(Point::new(at.x - 1.0, at.y))?;
    page.advance(0.5)?;
    assert!(page.says("hover:widget:type:int"), "{:?}", page.words());
    // ⌃⌥ held: the group is hidden, and the line is as it was.
    page.hold(Mods {
        control: true,
        alt: true,
        ..Mods::default()
    })?;
    page.advance(0.2)?;
    assert!(
        page.anchor_rect("code", "hint").is_none(),
        "hidden while held"
    );
    assert!(!page.words().iter().any(|w| w.contains("name:")));
    Ok(())
}

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn a_widget_too_long_or_in_parts_too_many_is_refused() -> Result<(), Error> {
    let mut page = Headless::script(
        r#"
return {
	render = function() return pencere.editor("code", { gutter = false }):size_full() end,
	handle = function(event)
		if event.type == "editor_ready" then
			pencere.tell_editor("code", { { load = "abc" } })
			return false
		elseif event.type == "edit" then
			pencere.tell_editor("code", { { decorate = "w", version = event.version, from = 1, to = 4,
				decorations = { { from = 2, to = 2, widget = string.rep("x", 201) } } } })
			return false
		end
		return nil
	end,
}
"#,
    )
    .size(400.0, 200.0)
    .open()
    .map(drop);
    let _ = &mut page;
    assert!(
        matches!(&page, Err(Error::Ended(Fault::Malformed(why))) if why.contains("characters")),
        "{page:?}"
    );
    Ok(())
}

// --- A gap above a line: a code lens ---------------------------------------------------------------------

/// A page with a code lens above the second line: a row of buttons the page makes (an element in a
/// zone that is above the line), which goes with the text as it scrolls.
pub(crate) const LENS: &str = r#"
local b = pencere
local text = "function one()\nfunction two()\nlocal x = 1"
local version = 0
local pressed = "none"
return {
	render = function()
		return b.div():size_full():col():child(
			b.editor("code", { gutter = false }):grow(1)
				:child(b.div():id("lens"):zone("lens"):h(20):row():gap(10):items_center():px(6)
					:child(b.text("2 references"):id("refs"):press("refs"):color("accent"))
					:child(b.text("Run Test"):id("run"):press("run"):color("accent"))))
			:child(b.text("pressed " .. pressed):id("said"))
	end,
	handle = function(event)
		if event.type == "editor_ready" then
			pencere.tell_editor("code", { { load = text } })
			return false
		elseif event.type == "edit" then
			version = event.version
			pencere.tell_editor("code", { { decorate = "lens", version = version, from = 1, to = #text + 1,
				decorations = { { from = 16, to = 16, zone = "lens", height = 20, side = "above" } } } })
			return false
		elseif event.type == "press" and pencere.layout.hit({ x = event.x, y = event.y }) == "run" then
			pressed = "run"
			return true
		end
		return nil
	end,
}
"#;

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn a_code_lens_is_an_element_in_a_gap_above_a_line_that_the_page_presses_like_any()
-> Result<(), Error> {
    let mut page = open(LENS)?;
    let gap = page.zone("code", "lens").expect("the gap is open");
    // It is between the first line and the second, as tall as the page said.
    assert_eq!(gap.h, 20.0);
    let first = page.words().iter().position(|w| w.contains("function one"));
    let second = page.words().iter().position(|w| w.contains("function two"));
    assert!(first.is_some() && second.is_some());
    let lens = page.bounds("lens").expect("the element is there");
    assert_eq!((lens.y, lens.h), (gap.y, gap.h));
    // And it is pressed as any element is.
    page.click("run")?;
    assert!(page.says("pressed run"), "{:?}", page.words());
    Ok(())
}

// --- text-lua: the page that shows what an editor page does with a server's answers ------------------

const TEXT: &str = include_str!("../../../examples/text-lua/src/view/page.lua");

/// Where the run `text` was drawn, the host's points (the pointer is put a little in).
fn run_at(page: &Headless, text: &str) -> Point {
    let at = page
        .list()
        .items
        .iter()
        .find_map(|item| match item {
            Paint::Text(run) if run.text == text => Some(run.origin),
            _ => None,
        })
        .unwrap_or_else(|| panic!("no run {text:?}: {:?}", page.words()));
    Point::new(at.x + 3.0, at.y + 6.0)
}

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn the_example_that_answers_what_a_server_would_shows_hints_a_lens_a_card_and_a_link()
-> Result<(), Error> {
    let mut page = Headless::app(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/text-lua"),
    )
    .size(640.0, 300.0)
    .open()?;
    let _ = TEXT;
    // The hints, the line's end error and the lens are there; the text is the document's.
    for word in ["left:", "right:", "1 reference", "Run Test"] {
        assert!(page.words().contains(&word), "{word} in {:?}", page.words());
    }
    assert!(page.words().iter().any(|w| w.contains("expected `;`")));
    assert_eq!(
        page.editor("code").map(|b| b.text().lines().count()),
        Some(8)
    );
    // The pointer rests on `add`: a card stands by it and says what the style under it is named.
    let at = run_at(&page, "add");
    page.move_to(at)?;
    page.advance(0.4)?;
    assert!(
        page.says("warning: warn:unused-result"),
        "{:?}",
        page.words()
    );
    let word = page.anchor_rect("code", "card").expect("the card's range");
    let card = page.bounds("card").expect("the card");
    assert_eq!(card.x, word.x);
    // ⌘ held over a word makes a link of it and a ⌘-press on it is the page's.
    let command = Mods {
        command: true,
        ..Mods::default()
    };
    page.hold(command)?;
    page.advance(0.2)?;
    page.click_holding(at, command)?;
    assert!(page.says("Go to the definition of"), "{:?}", page.words());
    // ⌃⌥ held: the group of hints is hidden.
    page.release()?;
    page.hold(Mods {
        control: true,
        alt: true,
        ..Mods::default()
    })?;
    page.advance(0.2)?;
    assert!(!page.words().contains(&"left:"), "{:?}", page.words());
    Ok(())
}

// --- The terminal's look: what the host says of it, and that it changed -------------------------

/// A page that says, in its words, each time the host told it the terminal's look changed, what it
/// reads then, and the options of its editor as `terminal.editor` makes them.
const LOOK: &str = r#"
local terminal = require("@pencere/terminal")
local seen = {}
local function glow(look)
	return look.caret and look.caret.glow or "none"
end
return {
	render = function()
		local made = terminal.editor({ gutter = false, caret = { shape = "bar" } })
		return pencere.div():size_full()
			:child(pencere.editor("e", made))
			:child(pencere.text("seen " .. table.concat(seen, ",") .. " draws " .. tostring(pencere.draws().shadow)):id("said"))
	end,
	handle = function(event)
		if event.type == "terminal_look" then
			seen[#seen + 1] = tostring(glow(pencere.terminal_look()))
			return true
		end
		return nil
	end,
}
"#;

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn the_page_is_told_the_terminals_look_changed_once_for_each_change_and_not_for_the_same_look()
-> Result<(), Error> {
    use pencere_view::{TerminalCaret, TerminalLook};
    let glowing = |glow: f32| TerminalLook {
        caret: TerminalCaret {
            glow: Some(glow),
            shape: Some(CaretShape::Block),
            ..TerminalCaret::default()
        },
        ..TerminalLook::default()
    };
    let told = |page: &Headless| {
        page.told()
            .iter()
            .filter(|event| **event == Event::TerminalLook)
            .count()
    };
    let mut page = Headless::script(LOOK).size(400.0, 200.0).open()?;
    assert!(page.says("seen  draws true"), "{:?}", page.words());
    assert_eq!(
        told(&page),
        0,
        "nothing is told of what was there from the start"
    );
    // The same look: nothing is told.
    page.set_terminal_look(TerminalLook::default())?;
    assert_eq!(told(&page), 0);
    // A change: told once, and the page reads the new look then.
    page.set_terminal_look(glowing(1.0))?;
    assert_eq!(told(&page), 1);
    assert!(page.says("seen 1 draws true"), "{:?}", page.words());
    page.set_terminal_look(glowing(1.0))?;
    assert_eq!(told(&page), 1, "not told again for the same");
    page.set_terminal_look(glowing(2.0))?;
    assert_eq!(told(&page), 2);
    assert!(page.says("seen 1,2 draws true"), "{:?}", page.words());
    // The editor's options are the page's, with the terminal's put in where it said nothing: a bar it
    // wrote stays, and the glow is the terminal's.
    let room = page
        .laid()
        .expect("laid out")
        .editors()
        .into_iter()
        .next()
        .expect("the editor's room");
    assert_eq!(room.options.caret.shape, CaretShape::Bar);
    assert_eq!(room.options.caret.glow, 2.0);
    // A host that draws no shadow says so.
    let page = Headless::script(LOOK)
        .size(400.0, 200.0)
        .draws(vec![])
        .open()?;
    assert!(page.says("draws nil"), "{:?}", page.words());
    Ok(())
}

/// A page whose editor opens its menu on a right press (`gestures`): the press is told with where
/// it was and whether it was in a selection, and the menu's Copy and Cut are the page's asks, its
/// Paste a line the host performs. `%READ_ONLY%` is `true` or `false`.
const MENU: &str = r#"
local b = pencere
local told = {}
local version = 0
return {
	render = function()
		return b.div():size_full():child(
			b.editor("e", { gutter = false, read_only = %READ_ONLY%, gestures = { ["right+press"] = "context" } }):grow(1)
		):child(b.text(table.concat(told, " ")):id("told"))
	end,
	handle = function(event)
		if event.type == "editor_ready" then
			pencere.tell_editor("e", { { load = "alpha beta\ngamma delta" } })
			return false
		elseif event.type == "edit" then
			version = event.version
		elseif event.type == "press" and event.button == "right" and event.place then
			table.insert(told, "ctx:" .. tostring(event.place.inside) .. ":" .. event.place.at .. ":v" .. event.place.version)
			pencere.menu({ at = { x = event.x, y = event.y }, entries = {
				{ title = "Cut" }, { title = "Copy" }, "-",
				{ title = "Paste", paste = "e", enabled = not %READ_ONLY% },
			} })
			return true
		elseif event.type == "menu" then
			table.insert(told, "pick:" .. event.index)
			if event.index == 1 then
				pencere.tell_editor("e", { { command = "cut" } })
				return true
			elseif event.index == 2 then
				pencere.tell_editor("e", { { command = "copy" } })
				return true
			end
			return true
		end
		return nil
	end,
}
"#;

fn right_press(page: &mut Headless, at: Point) -> Result<(), Error> {
    page.pointer(pencere_view::Input::Press {
        at,
        button: pencere_view::Button::Right,
        mods: Mods::default(),
        count: 1,
    })?;
    page.pointer(pencere_view::Input::Release {
        at,
        button: pencere_view::Button::Right,
        mods: Mods::default(),
    })
}

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn a_right_press_puts_the_caret_by_the_text_views_rule_and_the_page_opens_its_menu_from_it()
-> Result<(), Error> {
    use pencere_view::edit::Range;
    let mut page = open(&MENU.replace("%READ_ONLY%", "false"))?;
    page.select("e", 0, 5)?;
    // In the selection: it stays, the page is told it was inside, and the menu opens.
    right_press(&mut page, Point::new(12.0, 12.0))?;
    assert_eq!(
        page.editor("e").map(|b| b.ranges().to_vec()),
        Some(vec![Range::new(0, 5)])
    );
    assert!(page.says("ctx:true:"), "{:?}", page.words());
    assert!(page.menu().is_some());
    // Copy is the page's ask, and the text goes to the host's pasteboard.
    page.pick_titled("Copy")?;
    assert_eq!(page.pasteboard(), Some("alpha"));
    // Outside it: one caret there, and the page is told it was not inside.
    right_press(&mut page, Point::new(500.0, 12.0))?;
    assert!(
        page.says("ctx:true:") && page.words().iter().any(|w| w.contains("ctx:false:")),
        "{:?}",
        page.words()
    );
    let ranges = page
        .editor("e")
        .map(|b| b.ranges().to_vec())
        .expect("editor");
    assert_eq!(ranges.len(), 1);
    assert!(ranges[0].is_empty());
    // Paste is the host's: the pasteboard's text goes in as the key's does, at the caret; the page is
    // told the pick and never the text.
    let before = page.editor("e").map(|b| b.text()).expect("text");
    page.pick_titled("Paste")?;
    let after = page.editor("e").map(|b| b.text()).expect("text");
    assert_eq!(after, before.replacen("alpha beta", "alpha betaalpha", 1));
    assert!(page.says("pick:4"), "{:?}", page.words());
    // A Mac's ⌃ with the main button is the right press: inside the selection it stays.
    page.select("e", 0, 5)?;
    let control = Mods {
        control: true,
        ..Mods::default()
    };
    page.pointer(pencere_view::Input::Press {
        at: Point::new(12.0, 12.0),
        button: pencere_view::Button::Left,
        mods: control,
        count: 1,
    })?;
    page.pointer(pencere_view::Input::Release {
        at: Point::new(12.0, 12.0),
        button: pencere_view::Button::Left,
        mods: Mods::default(),
    })?;
    assert_eq!(
        page.editor("e").map(|b| b.ranges().to_vec()),
        Some(vec![Range::new(0, 5)])
    );
    // The page is told the right button's press, and opens its menu from it.
    assert!(page.menu().is_some(), "the menu opened");
    page.pick_titled("Copy")?;
    // Cut takes the selection out and puts it on the pasteboard.
    page.select("e", 0, 5)?;
    right_press(&mut page, Point::new(12.0, 12.0))?;
    page.pick_titled("Cut")?;
    assert_eq!(page.pasteboard(), Some("alpha"));
    assert!(
        page.editor("e")
            .map(|b| b.text())
            .expect("text")
            .starts_with(" beta")
    );
    Ok(())
}

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn the_host_paste_entry_of_a_read_only_editor_is_off_and_a_page_cannot_ask_an_editor_to_paste()
-> Result<(), Error> {
    let mut page = open(&MENU.replace("%READ_ONLY%", "true"))?;
    right_press(&mut page, Point::new(12.0, 12.0))?;
    let menu = page.menu().expect("a menu").clone();
    assert!(matches!(
        menu.entries.last(),
        Some(pencere_view::MenuEntry::Paste { enabled: false, .. })
    ));
    assert!(matches!(page.pick(3), Err(Error::NoEntry(_))));
    // No editor command pastes: the word is an error where the page writes it.
    let mut page = open(
        r#"return { render = function() return pencere.div():size_full():child(pencere.editor("e", {}):grow(1)) end,
            handle = function(e) if e.type == "press" then pencere.tell_editor("e", { { command = "paste" } }); return false end end }"#,
    )?;
    let refused = page.click_at(Point::new(12.0, 12.0));
    let why = failed(refused);
    assert!(why.contains("paste"), "{why}");
    // Nor does a key the page chose: the `keymap` has no word that pastes, so the text of the
    // pasteboard cannot go into an editor on a key of the page's (a plain one, the paste key's own, a
    // chord) where the person is not asking for it. The page fails where it writes the word.
    for table in [
        r#"{ enter = "paste" }"#,
        r#"{ ["mod+k mod+v"] = "paste" }"#,
        r#"{ ["cmd+shift+v"] = "paste" }"#,
        r#"{ ["ctrl+v"] = "paste" }"#,
    ] {
        let why = failing(&format!(
            "return {{ render = function() return pencere.editor(\"e\", {{ keymap = {table} }}) end }}"
        ));
        assert!(
            why.contains("\"paste\"") && why.contains("no command of an editor"),
            "{table}: {why}"
        );
    }
    Ok(())
}

/// The keys of an editor are listed by `pencere.layout.keymap`, the person's paste key among them
/// as `"paste"`, and a page that gives the list back as its `keymap` (to change one key of it) is
/// not failed for the word: the key is the editor's anyway and goes on pasting. A key the page
/// chooses is still no paste.
#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn the_list_of_the_keys_of_an_editor_is_given_back_with_the_persons_paste_key_in_it()
-> Result<(), Error> {
    let mut page = open(
        r#"
local function keys_of(name)
	local map = {}
	for _, row in ipairs(pencere.layout.keymap(name)) do map[row.keys] = row.does or false end
	map["mod+d"] = "select_all"
	return map
end
return { render = function()
	return pencere.div():size_full()
		:child(pencere.editor("e", {}):grow(1))
		:child(pencere.editor("f", { keymap = keys_of("e"), gutter = false }):grow(1))
end }"#,
    )?;
    let says_paste = |table: &str| {
        open(&format!(
            "return {{ render = function() return pencere.editor(\"e\", {{ keymap = {table} }}) end }}"
        ))
        .map(drop)
    };
    // The key as the list has it, and as the system's main modifier spells it.
    says_paste(r#"{ ["cmd+v"] = "paste" }"#)?;
    says_paste(r#"{ ["mod+v"] = "paste" }"#)?;
    // The person's key still pastes in the editor that was given the list back, and the key the
    // page added to the list is the page's.
    page.focus_editor("f")?;
    page.type_text("ab")?;
    page.press("cmd+a")?;
    page.press("cmd+c")?;
    page.press("right")?;
    page.press("cmd+v")?;
    assert_eq!(page.editor("f").map(|f| f.text()), Some("abab".to_owned()));
    Ok(())
}

/// Two editors; the menu of the first has a paste line the page aims at the second, and words of its own
/// for it.
const AIMED: &str = r#"
local b = pencere
return {
	render = function()
		return b.div():size_full()
			:child(b.editor("a", { gutter = false, gestures = { ["right+press"] = "context" } }):grow(1))
			:child(b.editor("b", { gutter = false }):grow(1))
	end,
	handle = function(event)
		if event.type == "editor_ready" and event.editor == "a" then
			pencere.tell_editor("a", { { load = "alpha beta" } })
			return false
		elseif event.type == "press" and event.button == "right" and event.place then
			pencere.menu({ at = { x = event.x, y = event.y }, entries = {
				{ title = "Close", paste = "b" }, { title = "Also close", paste = "a" },
			} })
			return false
		end
		return nil
	end,
}
"#;

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn a_paste_line_has_the_kits_words_and_pastes_only_into_the_editor_the_person_is_in()
-> Result<(), Error> {
    let mut page = open(AIMED)?;
    page.select("a", 0, 5)?;
    page.press("cmd+c")?;
    assert_eq!(page.pasteboard(), Some("alpha"));
    right_press(&mut page, Point::new(12.0, 12.0))?;
    // What the page called the lines is not what they are called.
    let menu = page.menu().expect("a menu").clone();
    assert!(menu.entries.iter().all(|entry| matches!(
        entry,
        pencere_view::MenuEntry::Paste { title, .. } if title == "Paste"
    )));
    // The page aimed the first at the editor the person is not in: nothing is pasted there, and the
    // page is not told a text.
    page.pick(0)?;
    assert_eq!(page.editor("b").map(|b| b.text()), Some(String::new()));
    assert_eq!(
        page.editor("a").map(|b| b.text()),
        Some("alpha beta".to_owned())
    );
    // The second is the editor the person is in.
    right_press(&mut page, Point::new(300.0, 12.0))?;
    page.pick(1)?;
    assert_eq!(
        page.editor("a").map(|b| b.text()),
        Some("alpha betaalpha".to_owned())
    );
    Ok(())
}

/// A page's editors have the keys of a host whose system has no ⌘: where ⌃ is the main modifier
/// they select all, undo and redo and go by words, and the keys of a Mac do not change.
#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn the_editors_of_a_page_have_the_keys_of_the_hosts_keyboard() -> Result<(), Error> {
    const SCRIPT: &str = r#"
        return {
            render = function()
                return pencere.div():size_full():child(pencere.editor("e"):grow(1))
            end,
            handle = function(event)
                if event.type == "editor_ready" then
                    pencere.tell_editor("e", { load = "one two" })
                    return false
                end
            end,
        }"#;
    let opened = |keyboard| {
        let mut page = Headless::script(SCRIPT)
            .size(1000.0, 700.0)
            .keyboard(keyboard)
            .open()?;
        page.focus_editor("e")?;
        Ok::<_, Error>(page)
    };
    let selected = |page: &Headless| {
        let buffer = page.editor("e").expect("the editor");
        let range = buffer.main();
        (range.anchor.min(range.head), range.anchor.max(range.head))
    };

    let mut page = opened(KeyConvention::Linux)?;
    page.press("ctrl+a")?;
    assert_eq!(selected(&page), (0, 7));
    page.type_text("x")?;
    assert_eq!(text(&page, "e"), "x");
    page.press("ctrl+z")?;
    assert_eq!(text(&page, "e"), "one two");
    page.press("ctrl+y")?;
    assert_eq!(text(&page, "e"), "x");
    page.press("ctrl+z")?;
    page.press("ctrl+home")?;
    page.press("ctrl+shift+right")?;
    assert_eq!(selected(&page), (0, 3));
    page.press("ctrl+end")?;
    page.press("ctrl+left")?;
    assert_eq!(selected(&page), (4, 4));

    // A Mac's: ⌃A is what it was (the start of the line), ⌘A selects all.
    let mut page = opened(KeyConvention::Mac)?;
    page.press("end")?;
    page.press("ctrl+a")?;
    assert_eq!(selected(&page), (0, 0));
    page.press("cmd+a")?;
    assert_eq!(selected(&page), (0, 7));
    Ok(())
}

/// The keys a page reads for its editors (`pencere.layout.keymap`) are the host's keyboard's: a
/// Mac's have ⌃A at the start of the line, the others have ⌃A select all, ⌃Z and ⌃Y undo and redo
/// and ⌃ with the arrows go by words, first in the list, and the list can be given back as the
/// page's `keymap` there as well.
#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn the_keys_an_editor_lists_are_those_of_the_hosts_keyboard() -> Result<(), Error> {
    const SCRIPT: &str = r#"
        local map, first = {}, {}
        for _, row in ipairs(pencere.layout.keymap("e")) do
            map[row.keys] = row.does or false
            if type(row.does) == "string" and first[row.does] == nil then
                first[row.does] = row.keys
            end
        end
        local function does(keys)
            local d = map[keys]
            if type(d) == "table" then
                return d.movement .. (d.extend and "+" or "")
            end
            return tostring(d)
        end
        local said = {}
        for _, keys in { "ctrl+a", "ctrl+z", "ctrl+y", "ctrl+left", "ctrl+shift+end", "ctrl+c", "ctrl+x",
            "ctrl+e", "cmd+a" } do
            said[#said + 1] = keys .. "=" .. does(keys)
        end
        said[#said + 1] = "undo:" .. tostring(first.undo)
        return {
            render = function()
                local root = pencere.div():size_full()
                for _, line in said do
                    root:child(pencere.text(line))
                end
                return root
                    :child(pencere.editor("e", { gutter = false }):grow(1))
                    :child(pencere.editor("f", { gutter = false, keymap = map }):grow(1))
            end,
        }"#;
    let said = |keyboard| -> Result<Vec<String>, Error> {
        let page = Headless::script(SCRIPT)
            .size(1000.0, 700.0)
            .keyboard(keyboard)
            .open()?;
        Ok(page.words().into_iter().map(str::to_owned).collect())
    };
    for keyboard in [KeyConvention::Linux, KeyConvention::Windows] {
        assert_eq!(
            said(keyboard)?,
            [
                "ctrl+a=select_all",
                "ctrl+z=undo",
                "ctrl+y=redo",
                "ctrl+left=word_left",
                "ctrl+shift+end=document_end+",
                "ctrl+c=nil",
                "ctrl+x=nil",
                "ctrl+e=line_end",
                "cmd+a=select_all",
                "undo:ctrl+z",
            ],
            "{keyboard:?}"
        );
    }
    assert_eq!(
        said(KeyConvention::Mac)?,
        [
            "ctrl+a=line_start",
            "ctrl+z=nil",
            "ctrl+y=nil",
            "ctrl+left=nil",
            "ctrl+shift+end=nil",
            "ctrl+c=nil",
            "ctrl+x=nil",
            "ctrl+e=line_end",
            "cmd+a=select_all",
            "undo:cmd+z",
        ]
    );
    Ok(())
}

/// The editor's keys for fold and unfold, the next match and a caret above and below are pressed as
/// a person presses them on a US and on a Turkish QWERTY PC keyboard (⌃+ is ⌃⇧= and ⌃⇧4, ⌃= is ⌃= and
/// ⌃⇧0), and the keys they were (⌥⌘ with a bracket or an arrow, ⌘D) are no keys of the editor.
#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn the_keys_chosen_for_the_editor_are_pressed_on_both_layouts_and_the_old_ones_are_none_of_its()
-> Result<(), Error> {
    use crate::keyboards::Layout;
    const SCRIPT: &str = r#"
        return {
            render = function()
                return pencere.div():size_full():child(pencere.editor("e", { gutter = false, folds = "indent" }):grow(1))
            end,
            handle = function(event)
                if event.type == "editor_ready" then
                    pencere.tell_editor("e", { load = "fn a {\n    if b {\n        c\n        d\n    }\n}\nfoo foo" })
                    return false
                end
            end,
        }"#;
    for layout in Layout::all() {
        let mut page = open(SCRIPT)?;
        page.focus_editor("e")?;
        // The check of the keys a page binds holds the editor's own keys to the layouts, with none
        // left out, and has nothing to say of them.
        assert_eq!(page.check_keys().len(), 0, "{:?}", page.check_keys());
        let hidden = |page: &Headless| page.editor("e").expect("the editor").hidden_lines();
        // Fold the block the caret is on by ⌃-, and unfold it by ⌃+ and by ⌃=, one after the other.
        for unfold in ["ctrl++", "ctrl+="] {
            page.select("e", 10, 10)?;
            assert_eq!(
                page.press_on("ctrl+-", layout)?,
                Route::Done,
                "{}",
                layout.title()
            );
            assert_eq!(hidden(&page), [(2, 3)], "{}", layout.title());
            assert_eq!(
                page.press_on(unfold, layout)?,
                Route::Done,
                "{unfold} on {}",
                layout.title()
            );
            assert!(hidden(&page).is_empty(), "{unfold} on {}", layout.title());
        }
        // The keys they were: the page's now, and nothing is folded.
        for old in ["cmd+alt+[", "cmd+alt+]"] {
            page.select("e", 10, 10)?;
            assert_eq!(page.press(old)?, Route::Page, "{old}");
            assert!(hidden(&page).is_empty(), "{old}");
        }
        // The next match is ⌃G.
        page.select("e", 46, 49)?;
        assert_eq!(
            page.press_on("ctrl+g", layout)?,
            Route::Done,
            "{}",
            layout.title()
        );
        let ranges = |page: &Headless| -> Vec<(usize, usize)> {
            let buffer = page.editor("e").expect("the editor");
            buffer
                .ranges()
                .iter()
                .map(|range| (range.start(), range.end()))
                .collect()
        };
        assert_eq!(ranges(&page), [(46, 49), (50, 53)], "{}", layout.title());
        page.select("e", 46, 49)?;
        assert_eq!(page.press("cmd+d")?, Route::Page);
        assert_eq!(ranges(&page), [(46, 49)]);
        // A caret above and below, with ⌃⇧ and an arrow.
        page.select("e", 13, 13)?;
        assert_eq!(
            page.press_on("ctrl+shift+up", layout)?,
            Route::Done,
            "{}",
            layout.title()
        );
        assert_eq!(ranges(&page).len(), 2, "{}", layout.title());
        assert_eq!(
            page.press_on("ctrl+shift+down", layout)?,
            Route::Done,
            "{}",
            layout.title()
        );
        assert_eq!(ranges(&page).len(), 3, "{}", layout.title());
        page.select("e", 13, 13)?;
        for old in ["cmd+alt+up", "cmd+alt+down"] {
            assert_eq!(page.press(old)?, Route::Page, "{old}");
            assert_eq!(ranges(&page), [(13, 13)], "{old}");
        }
    }
    Ok(())
}

// --- Zones that are rows, and editors that scroll together -------------------------------------------

/// A side by side diff as a page writes it with the kit's help: the left editor holds a gap of two
/// rows where the right one has two lines of its own, the two scroll together, and the page has no
/// `scrolled` handler, no number of its own for the height of a row and nothing to tell its own
/// `scroll_to` from the person's. A button makes the rows taller (`line_height`).
const DIFF: &str = r#"
local b = pencere
local line_height = 1.6
local function lines(prefix, count, extra_after, extra)
	local out = {}
	for i = 1, count do
		out[#out + 1] = prefix .. i
		if i == extra_after then
			for _, more in ipairs(extra) do
				out[#out + 1] = more
			end
		end
	end
	return table.concat(out, "\n") .. "\n"
end
local left = lines("l", 40)
local right = lines("r", 40, 3, { "r3a", "r3b" })
-- Line 4 of the left starts after "l1\nl2\nl3\n".
local ZONE_AT = 10

local function render()
	local options = { line_height = line_height }
	return b.div():col():size_full()
		:child(b.div():id("bigger"):press("bigger"):w(60):h(20):child(b.text("taller")))
		:child(b.div():row():grow(1):min_h(0)
			:child(b.editor("left", options):scroll_link("diff"):w(300):h_full()
				:child(b.div():id("blank"):zone("blank"):child(b.div():absolute():inset(0):bg("raised2"))))
			:child(b.editor("right", options):scroll_link("diff"):w(300):h_full()))
end

local function handle(event)
	if event.type == "editor_ready" then
		pencere.tell_editor(event.editor, { load = event.editor == "left" and left or right })
		return false
	elseif event.type == "edit" and event.editor == "left" then
		pencere.tell_editor("left", { { decorate = "gap", version = event.version, from = 1, to = #left + 1,
			decorations = { { from = ZONE_AT, to = ZONE_AT, zone = "blank", rows = 2 } } } })
		return false
	elseif event.type == "press" and pencere.layout.hit({ x = event.x, y = event.y }) == "bigger" then
		line_height = 2.2
		return true
	end
	return nil
end

return { render = render, handle = handle }
"#;

/// How far down the fourth line of the left editor and the sixth of the right (`r4`, after the two
/// lines its gap stands for) are, as the numbers of their gutters stand.
fn diff_lines(page: &Headless) -> (f32, f32) {
    let top = |editor: &str, line: usize| {
        page.gutter_cell(editor, "numbers", line)
            .expect("the line is in view")
            .y
    };
    (top("left", 4), top("right", 6))
}

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn the_rows_of_a_zone_and_the_scrolling_of_two_editors_are_the_kits_and_the_page_does_neither()
-> Result<(), Error> {
    let mut page = open(DIFF)?;
    assert_eq!(
        page.zone("left", "blank").map(|gap| gap.h),
        Some(2.0 * row_of(&page, "left")),
        "the gap is two rows"
    );
    let (left, right) = diff_lines(&page);
    assert_eq!(left, right, "the lines are level");

    // The wheel over either moves both, at that frame, and the page is told of both with no handler
    // of its own for it.
    page.wheel("right", 0.0, 57.0)?;
    let (a, b) = (offset_of(&page, "left"), offset_of(&page, "right"));
    assert_eq!(a, b);
    assert!(a > 0.0, "{a}");
    let told: Vec<_> = page
        .told()
        .iter()
        .filter_map(|event| match event {
            Event::Scrolled(boxes) => Some(boxes.len()),
            _ => None,
        })
        .collect();
    assert!(told.contains(&2), "the page is told of both: {told:?}");
    // `scroll_to` of one takes both.
    page.scroll_to("left", 0.0)?;
    assert_eq!(
        (offset_of(&page, "left"), offset_of(&page, "right")),
        (0.0, 0.0)
    );
    page.scroll_to("right", 100.0)?;
    assert_eq!(
        (offset_of(&page, "left"), offset_of(&page, "right")),
        (100.0, 100.0)
    );
    page.scroll_to("right", 0.0)?;

    // The rows grow (the page says a `line_height`): the gap is as tall as two of the new rows, and
    // the lines are level, and the page worked out nothing.
    let before = row_of(&page, "left");
    page.click("bigger")?;
    let after = row_of(&page, "left");
    assert!(after > before, "{before} {after}");
    assert_eq!(
        page.zone("left", "blank").map(|gap| gap.h),
        Some(2.0 * after)
    );
    let element = page.bounds("blank").expect("the element in the gap");
    assert_eq!(element.h, 2.0 * after, "the element is as tall as the gap");
    let (left, right) = diff_lines(&page);
    assert_eq!(left, right, "the lines are still level");
    Ok(())
}

fn row_of(page: &Headless, editor: &str) -> f32 {
    page.scroll_extent(editor)
        .and_then(|extent| extent.row)
        .expect("the row of an editor that is laid out")
}

fn offset_of(page: &Headless, editor: &str) -> f32 {
    page.scroll_extent(editor)
        .map(|extent| extent.offset.y)
        .expect("an editor that scrolls")
}

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn a_script_asks_for_the_row_and_the_link_and_is_refused_a_zone_of_both_rows_and_height()
-> Result<(), Error> {
    let page = open(
        r#"
        local seen = ""
        return {
            render = function()
                return pencere.div():size_full()
                    :child(pencere.text("link " .. tostring(pencere.has("element.scroll_link"))
                        .. " zone_rows " .. tostring(pencere.has("editor.zone_rows"))
                        .. " row " .. tostring(pencere.layout.scroll_extent("code") and pencere.layout.scroll_extent("code").row)))
                    :child(pencere.editor("code"):size_full())
            end,
            handle = function(event)
                if event.type == "editor_ready" then
                    pencere.tell_editor("code", { load = "a\nb\n" })
                    return true
                end
            end,
        }
        "#,
    )?;
    let words = page.tree_words().join(" ");
    assert!(words.contains("link true zone_rows true"), "{words}");
    assert!(
        words.contains(" row ") && !words.contains("row nil"),
        "the editor says how tall its row is once it is laid out: {words}"
    );
    let why = failing(
        r#"
        return { render = function()
            return pencere.div():size_full():child(pencere.editor("code"):size_full())
        end, handle = function(event)
            if event.type == "editor_ready" then
                pencere.tell_editor("code", { { load = "a\nb\n" }, { decorate = "z", version = 1, from = 1, to = 5,
                    decorations = { { from = 1, to = 1, zone = "peek", height = 40, rows = 2 } } } })
                return false
            end
        end }
        "#,
    );
    assert!(why.contains("rows or a height"), "{why}");
    let why = failing(
        r#"
        return { render = function()
            return pencere.div():size_full():child(pencere.editor("code"):size_full():scroll_link("d", "sideways"))
        end }
        "#,
    );
    assert!(why.contains("\"y\", \"x\" or \"both\""), "{why}");
    Ok(())
}

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn a_script_thins_a_line_out_in_an_editor_and_in_a_text_and_asks_the_kit_for_both()
-> Result<(), Error> {
    let page = open(
        r#"
        local long = string.rep("m", 400)
        return {
            render = function()
                return pencere.div():size_full()
                    :child(pencere.text("link " .. tostring(pencere.has("editor.fade")) .. " " ..
                        tostring(pencere.has("text.truncate_fade"))))
                    :child(pencere.text(long):id("thin"):truncate("fade"):w(120))
                    :child(pencere.text(long):id("ellipsis"):truncate():w(120))
                    :child(pencere.editor("code", { fade = 40 }):w(300):h(120))
            end,
            handle = function(event)
                if event.type == "editor_ready" then
                    pencere.tell_editor("code", { load = long .. "\n" })
                    return true
                end
            end,
        }
        "#,
    )?;
    assert!(
        page.tree_words().join(" ").contains("link true true"),
        "{:?}",
        page.tree_words()
    );
    let runs: Vec<_> = page
        .list()
        .items
        .iter()
        .filter_map(|item| match item {
            Paint::Text(run) => Some((run.text.clone(), run.clip)),
            _ => None,
        })
        .collect();
    // The text that thins out is whole, with no ellipsis, and its clip fades at its end; the one that
    // is cut with an ellipsis is shorter and has no soft edge.
    let thin = runs
        .iter()
        .find(|(text, _)| text.starts_with("mmm") && text.len() == 400)
        .expect("the whole line");
    assert_eq!(thin.1.fade.map(|fade| fade.widths[2] > 0.0), Some(true));
    assert!(
        runs.iter()
            .any(|(text, clip)| text.ends_with('\u{2026}') && clip.fade.is_none()),
        "the ellipsis one"
    );
    // The editor's own: the page said 40, in points.
    let editor = runs
        .iter()
        .find(|(text, clip)| {
            text.starts_with("mmm") && text.len() == 400 && clip.fade != thin.1.fade
        })
        .expect("the editor's line");
    assert_eq!(
        editor.1.fade.map(|fade| fade.widths),
        Some([0.0, 0.0, 40.0, 0.0])
    );
    // A word that is no way to cut a line is the script's error.
    let why = failing(
        r#"
        return { render = function()
            return pencere.div():child(pencere.text("a"):truncate("sideways"))
        end }
        "#,
    );
    assert!(
        why.contains("truncate takes true, false or \"fade\""),
        "{why}"
    );
    Ok(())
}

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn an_editor_in_a_box_with_a_border_and_a_padding_stands_in_its_padding_box_and_the_page_can_ask_for_it()
-> Result<(), Error> {
    let page = open(
        r#"
        return {
            render = function()
                return pencere.div():size_full()
                    :child(pencere.text(tostring(pencere.has("layout.replaced_content_box"))))
                    :child(pencere.editor("code"):w(300):h(150):border(2, "border"):p(4))
            end,
        }
        "#,
    )?;
    assert_eq!(page.tree_words()[0], "true");
    let room = page
        .laid()
        .expect("laid out")
        .editors()
        .into_iter()
        .find(|room| room.id == Id::named("code"))
        .expect("the editor's room");
    let element = page.bounds("code").expect("the element");
    // The padding box is 2 in from the element's, 4 less across than 300 (the border on both sides)
    // and the padding of the element is the editor's to put before its text.
    assert_eq!(
        (room.rect.x - element.x, room.rect.y - element.y),
        (2.0, 2.0)
    );
    assert_eq!((room.rect.w, room.rect.h), (296.0, 146.0));
    assert_eq!(room.inset, [4.0; 4]);
    Ok(())
}
