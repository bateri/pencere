//! Pages with `@pencere/ui` of the kit's library, driven by the host with no screen: each test draws
//! a component on a page that writes down the actions the context gave it (the element `log`, a
//! line each), and does what a person does to it — clicks, keys, drags — then reads what the page
//! says, what it is to a screen reader and where the keyboard is. Heavy: the interpreter is compiled
//! and run (`make check-heavy`).

use pencere_sandbox::Fault;
use pencere_view::{AccessibleRole, Font, Key, Measure, Metrics, Mods, Paint, Press, Rect};

use crate::audit::Flaw;
use crate::headless::{Error, Focus, Headless};

/// What every test page begins with: the library, and the page's parts left for the test to give
/// (`options` for `ui.new`, `view(u)` the element the test draws, `on_action(act, u)` a reply to an
/// action).
const HEAD: &str = r#"
local ui = require("@pencere/ui")
local options, view, on_action, on_event, finish = nil, nil, nil, nil, nil
local S = {}
"#;

/// What every test page ends with: the context, the log of actions, and the page. `on_event` hears every
/// event, and whether the library took it (`taken`) as its third word.
const TAIL: &str = r#"
local u = ui.new(options)
local log = {}
local function describe(act)
    local words = { tostring(act.from), act.kind }
    local names = {}
    for name in act do
        if name ~= "from" and name ~= "kind" and type(act[name]) ~= "table" then
            table.insert(names, name)
        end
    end
    table.sort(names)
    for _, name in names do
        table.insert(words, name .. "=" .. tostring(act[name]))
    end
    return table.concat(words, " ")
end
return {
    render = function(size, now, reduce_motion)
        u:begin(size, now, reduce_motion)
        local logged = pencere.div():id("log")
        for _, line in log do
            logged:child(pencere.text(line))
        end
        local root = pencere.div():size_full():p(8):gap(8):family("terminal")
            :child(view(u))
            :child(pencere.text("keys at " .. tostring(u:target()) .. " in " .. u:keyboard()):id("where"))
            :child(logged)
        if finish then
            finish(u, root)
        end
        return u:finish(root)
    end,
    settle = function()
        return u:settle()
    end,
    handle = function(event)
        local reply, actions, taken = u:handle(event)
        for _, act in actions do
            table.insert(log, describe(act))
            if on_action then
                reply = on_action(act, u) or reply
            end
            reply = true
        end
        if on_event then
            reply = on_event(event, u, taken) or reply
        end
        return reply
    end,
}
"#;

/// A test page: `body` sets `view` (and `options`, `on_action`) between the head and the tail.
fn page_of(body: &str) -> String {
    format!("{HEAD}{body}{TAIL}")
}

fn open(body: &str) -> Result<Headless, Error> {
    Headless::script(page_of(body)).size(800.0, 500.0).open()
}

/// Why a page that is to fail failed.
fn failing(body: &str) -> String {
    match open(body).map(drop) {
        Err(Error::Ended(Fault::Failed(why))) => why,
        other => panic!("expected the page to fail, it is {other:?}"),
    }
}

/// The actions the page was given, as it wrote them down.
fn log(page: &Headless) -> Vec<String> {
    page.words_in("log")
}

/// Where the page says the keyboard is: what a key goes to, and the field or editor that has it.
fn keys_at(page: &Headless) -> String {
    page.words_in("where").join("")
}

/// Whether the words on the page, as one text, say `text`: a text of many looks is many words.
fn said(page: &Headless, text: &str) -> bool {
    page.words().concat().contains(text)
}

/// What a screen reader is told of the element named `name`.
fn accessible<'a>(page: &'a Headless, name: &str) -> &'a pencere_view::Accessible {
    let id = pencere_view::Id::named(name);
    page.outline()
        .accessible
        .iter()
        .find(|item| item.id == Some(id))
        .unwrap_or_else(|| panic!("nothing named {name} for a screen reader"))
}

// --- The small parts --------------------------------------------------------------------------------

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn a_button_is_pressed_by_the_pointer_and_by_the_keys_that_have_it() -> Result<(), Error> {
    let mut page = open(
        r#"
view = function(u)
    return pencere.div():row():gap(8)
        :child(u:button("save", { title = "Save", tone = "primary", keys = "cmd+s" }))
        :child(u:button("off", { title = "Off", disabled = true }))
end
"#,
    )?;
    page.click("save")?;
    page.click("off")?;
    assert_eq!(log(&page), ["save press"]);
    page.press("tab")?;
    assert_eq!(keys_at(&page), "keys at save in page");
    page.press("enter")?;
    page.press("space")?;
    assert_eq!(log(&page), ["save press", "save press", "save press"]);
    let save = accessible(&page, "save");
    assert_eq!(save.role, AccessibleRole::Button);
    assert_eq!(save.words, "Save");
    let off = accessible(&page, "off");
    assert!(off.state.disabled);
    let tips: Vec<&str> = page
        .outline()
        .tips
        .iter()
        .map(|tip| tip.words.as_str())
        .collect();
    assert!(tips.is_empty() || tips.iter().all(|tip| tip.contains("Save")));
    Ok(())
}

/// A control is as large as the theme says and its words and padding make it, ringed or not: the ring
/// is an outline, which takes no room.
#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn a_control_is_as_large_as_its_theme_says_ringed_or_not() -> Result<(), Error> {
    let mut page = open(
        r#"
view = function(u)
    return pencere.div():gap(8):items_start()
        :child(pencere.text("Save"):weight(500):id("words"))
        :child(u:button("save", { title = "Save" }))
        :child(u:input("q", { hint = "Search", label = "Search" }))
        :child(u:toggle("t", { on = false, glyph = "Aa", label = "Match case" }))
end
"#,
    )?;
    let sizes = |page: &Headless| {
        let size = |name: &str| {
            let rect = page.bounds(name).unwrap_or_else(|| panic!("no {name}"));
            (rect.w, rect.h)
        };
        (size("words"), size("save"), size("q"), size("t"))
    };
    let (words, button, input, toggle) = sizes(&page);
    // The regular theme: a control is 26 points tall, 10 of padding each side of a button's words,
    // and a toggle 4 points less tall than a control.
    assert_eq!(button, (words.0 + 20.0, 26.0));
    assert_eq!(input.1, 26.0);
    assert_eq!(toggle.1, 22.0);
    // The ring a key gives the button takes nothing.
    page.press("tab")?;
    assert_eq!(sizes(&page), (words, button, input, toggle));
    Ok(())
}

/// Whether `inner` is inside `outer`, a hair apart.
fn inside(inner: Rect, outer: Rect) -> bool {
    const HAIR: f32 = 0.01;
    inner.x >= outer.x - HAIR
        && inner.y >= outer.y - HAIR
        && inner.right() <= outer.right() + HAIR
        && inner.bottom() <= outer.bottom() + HAIR
}

/// The keyboard goes through the controls of the library one by one: each is as large with its ring
/// as without it, has one ring, and the ring is whole where the control is in a box that cuts what is
/// outside it (the strip of tabs, the track of a choice).
#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn the_ring_of_each_control_takes_no_room_and_is_whole_in_the_box_that_cuts_it() -> Result<(), Error>
{
    let mut page = open(
        r#"
view = function(u)
    return pencere.div():gap(8):items_start()
        :child(u:button("save", { title = "Save" }))
        :child(u:input("q", { hint = "Search", label = "Search" }))
        :child(u:toggle("t", { on = false, glyph = "Aa", label = "Match case" }))
        :child(u:segments("seg", { items = { { key = "a", title = "Alpha" }, { key = "b", title = "Beta" } }, value = "a" }))
        :child(u:icon_button("ib", { icon = "close", label = "Close" }))
        :child(pencere.div():w(300):child(u:tabs("tabs", { items = { { key = "x", title = "One" }, { key = "y", title = "Two" } }, active = "x" })))
end
"#,
    )?;
    let names = ["save", "q", "t", "seg/item/a", "ib", "tabs/tab/x"];
    let sizes = |page: &Headless| {
        names.map(|name| {
            let rect = page.bounds(name).unwrap_or_else(|| panic!("no {name}"));
            (rect.w, rect.h)
        })
    };
    let rest = sizes(&page);
    // A ring is a border and nothing of a fill: the quads of the page that are one.
    let rings = |page: &Headless| -> Vec<(Rect, Rect)> {
        page.list()
            .items
            .iter()
            .filter_map(|item| match item {
                Paint::Quad(quad) if quad.fill.is_none() && quad.border.is_some() => {
                    Some((quad.rect, quad.clip.rect))
                }
                _ => None,
            })
            .collect()
    };
    assert!(rings(&page).is_empty(), "no ring before a key");
    for name in names {
        page.press("tab")?;
        // The ring that was on the control before fades out, and this one in.
        page.advance(0.5)?;
        assert_eq!(sizes(&page), rest, "{name} ringed");
        let found = rings(&page);
        assert_eq!(found.len(), 1, "{name}: {found:?}");
        let (ring, clip) = found[0];
        assert!(
            inside(ring, clip),
            "{name}: the ring {ring:?} is cut at {clip:?}"
        );
    }
    Ok(())
}

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn a_button_says_its_keys_in_its_tip_as_the_platform_writes_them() -> Result<(), Error> {
    let page = open(
        r#"
view = function(u)
    return u:button("save", { title = "Save", keys = "cmd+s" })
end
"#,
    )?;
    let tips: Vec<&str> = page
        .outline()
        .tips
        .iter()
        .map(|tip| tip.words.as_str())
        .collect();
    assert!(
        tips.iter()
            .any(|tip| tip.contains("Save") && tip.contains("⌘S")),
        "{tips:?}"
    );
    Ok(())
}

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn an_icon_button_is_named_in_words_and_one_that_stays_down_is_a_switch() -> Result<(), Error> {
    let why = failing(
        r#"
view = function(u)
    return u:icon_button("close", { icon = "close" })
end
"#,
    );
    assert!(why.contains("says what it does in words"), "{why}");
    let mut page = open(
        r#"
S.shown = false
view = function(u)
    return pencere.div():row()
        :child(u:icon_button("close", { icon = "close", label = "Close" }))
        :child(u:icon_button("preview", { icon = "dot", label = "Preview", on = S.shown, keys = "cmd+k" }))
end
on_action = function(act)
    if act.from == "preview" then
        S.shown = not S.shown
    end
end
"#,
    )?;
    assert_eq!(accessible(&page, "close").role, AccessibleRole::Button);
    assert_eq!(accessible(&page, "close").words, "Close");
    assert_eq!(accessible(&page, "preview").role, AccessibleRole::Switch);
    assert_eq!(accessible(&page, "preview").state.checked, Some(false));
    page.click("preview")?;
    assert_eq!(accessible(&page, "preview").state.checked, Some(true));
    page.click("close")?;
    assert_eq!(log(&page), ["preview press", "close press"]);
    Ok(())
}

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn a_toggle_says_what_it_is_to_become_and_is_checked_as_the_page_keeps_it() -> Result<(), Error> {
    let mut page = open(
        r#"
S.case = false
view = function(u)
    return u:toggle("case", { on = S.case, glyph = "Aa", label = "Match case", keys = "alt+cmd+c" })
end
on_action = function(act)
    S.case = act.on
end
"#,
    )?;
    let case = accessible(&page, "case");
    assert_eq!(case.role, AccessibleRole::Checkbox);
    assert_eq!(case.state.checked, Some(false));
    assert!(page.says("Aa"));
    page.click("case")?;
    assert_eq!(accessible(&page, "case").state.checked, Some(true));
    page.press("tab")?;
    page.press("space")?;
    assert_eq!(log(&page), ["case toggle on=true", "case toggle on=false"]);
    Ok(())
}

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn a_banner_answers_with_the_key_of_its_button_and_is_dismissed() -> Result<(), Error> {
    let mut page = open(
        r#"
view = function(u)
    return u:banner("conflict", {
        tone = "warn",
        icon = "warning",
        words = "a.lua changed on disk",
        actions = { { key = "reload", title = "Reload", primary = true }, { key = "keep", title = "Keep mine" } },
        dismiss = true,
    })
end
"#,
    )?;
    assert!(page.says("a.lua changed on disk"));
    page.click("conflict/action/reload")?;
    page.click("conflict/action/keep")?;
    page.click("conflict/dismiss")?;
    assert_eq!(
        log(&page),
        [
            "conflict press key=reload",
            "conflict press key=keep",
            "conflict dismiss"
        ]
    );
    assert_eq!(accessible(&page, "conflict/dismiss").words, "Dismiss");
    Ok(())
}

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn a_badge_the_caps_of_a_shortcut_and_a_rule_are_drawn_and_answer_nothing() -> Result<(), Error> {
    let page = open(
        r#"
view = function(u)
    return pencere.div():row():gap(6)
        :child(u:badge(12, { tone = "info", round = true }))
        :child(u:badge("draft"))
        :child(u:rule("y"))
        :child(u:kbd("cmd+shift+k"))
        :child(u:kbd("ctrl+enter", { quiet = true }))
end
"#,
    )?;
    let words = page.words();
    for word in ["12", "draft", "⇧", "⌘", "K", "⌃Enter"] {
        assert!(words.contains(&word), "{word} in {words:?}");
    }
    Ok(())
}

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn what_a_component_is_given_wrong_is_an_error_at_the_line_of_the_page() {
    let tone = failing(
        r#"
view = function(u)
    return u:button("save", { title = "Save", tone = "loud" })
end
"#,
    );
    assert!(tone.contains("a button's tone is"), "{tone}");
    assert!(tone.contains(":7:"), "the line of the page: {tone}");
    let named = failing("view = function(u) return u:button(5, { title = \"Five\" }) end\n");
    assert!(named.contains("a button is named by a string"), "{named}");
    let twice = failing(
        "view = function(u) return pencere.div():child(u:button('a', { title = 'A' })):child(u:button('a', { title = 'B' })) end\n",
    );
    assert!(
        twice.contains("two components on the page are named a"),
        "{twice}"
    );
    let glyph =
        failing("view = function(u) return u:button('a', { title = 'A', icon = 'sparkle' }) end\n");
    assert!(glyph.contains("there is no glyph sparkle"), "{glyph}");
    let theme = failing(
        "options = { theme = { loud = 'red' } }\nview = function(u) return pencere.div() end\n",
    );
    assert!(theme.contains("a theme has no token loud"), "{theme}");
}

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn a_motion_that_is_not_one_is_an_error_where_the_theme_or_the_component_says_it() {
    for (theme, said) in [
        ("fade = '22'", "the theme's fade is a number"),
        ("fade = -1", "the theme's fade is a number"),
        (
            "moves = { ease = 'bounce' }",
            "the theme's moves: the ease of a motion",
        ),
        (
            "moves = { seconds = -1 }",
            "the theme's moves: the seconds of a motion",
        ),
        (
            "moves = { rise = 0 / 0 }",
            "the theme's moves: the rise of a motion",
        ),
    ] {
        let page = format!(
            "options = {{ theme = {{ {theme} }} }}\nview = function(u) return pencere.div() end\n"
        );
        let error = failing(&page);
        assert!(error.contains(said), "{theme}: {error}");
    }
    for (made, said) in [
        (
            "u:dialog('d', { title = 'T', actions = { { key = 'ok', title = 'OK' } }, motion = { seconds = -1 } })",
            "a dialog's motion: the seconds of a motion",
        ),
        (
            "u:modal('m', { label = 'M', motion = { ease = 'bounce' } }, pencere.div())",
            "a modal's motion: the ease of a motion",
        ),
        (
            "u:list('l', { items = {}, motion = { ease = 'bounce' } })",
            "the ease of a motion",
        ),
        (
            "u:list('l', { items = {}, motion = { seconds = 1 / 0 } })",
            "the seconds of a motion",
        ),
        (
            "u:progress(0.5, { id = 'p', motion = { seconds = -1 } })",
            "the seconds of a motion",
        ),
        (
            "u:progress(0.5, { motion = true })",
            "a progress that moves is named",
        ),
    ] {
        let page = format!("view = function(u) return {made} end\n");
        let error = failing(&page);
        assert!(error.contains(said), "{made}: {error}");
    }
}

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn a_component_is_drawn_in_render_alone() -> Result<(), Error> {
    let mut page = open(
        r#"
view = function(u)
    return u:button("go", { title = "Go" })
end
on_action = function(act, u)
    u:button("late", { title = "Late" })
end
"#,
    )?;
    match page.click("go") {
        Err(Error::Ended(Fault::Failed(why))) => {
            assert!(why.contains("drawn in render"), "{why}");
        }
        other => panic!("expected the page to fail, it is {other:?}"),
    }
    Ok(())
}

// --- The context ----------------------------------------------------------------------------------

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn the_library_does_not_hand_a_page_the_way_it_makes_its_components() -> Result<(), Error> {
    let page = open(
        r#"
view = function(u)
    return pencere.text("component is " .. tostring(ui.component))
end
"#,
    )?;
    assert!(page.says("component is nil"), "{:?}", page.words());
    Ok(())
}

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn what_a_component_keeps_by_its_name_is_forgotten_when_it_is_not_drawn() -> Result<(), Error> {
    let mut page = open(
        r#"
S.shown = true
S.items = { { key = "a", title = "Item a" }, { key = "b", title = "Item b" } }
view = function(u)
    local root = pencere.div():gap(4):child(u:button("hide", { title = "Hide" }))
    if S.shown then
        root:child(u:list("results", { items = S.items, height = 24 }))
    end
    return root
end
on_action = function(act)
    if act.from == "hide" then
        S.shown = not S.shown
    end
end
"#,
    )?;
    page.click("results/row/b")?;
    assert!(accessible(&page, "results/row/b").state.selected);
    page.click("hide")?;
    assert!(!page.says("Item b"));
    page.click("hide")?;
    assert!(
        !accessible(&page, "results/row/b").state.selected,
        "drawn again, it starts again"
    );
    Ok(())
}

/// A layer: what is inside it takes the keyboard while it is in front.
const SHEET: &str = r#"
S.open = false
view = function(u)
    local root = pencere.div():gap(8)
        :child(u:button("open", { title = "Open" }))
        :child(u:button("after", { title = "After" }))
    if S.open then
        root:child(u:modal("sheet", { label = "Sheet", width = 300 }, pencere.div():p(12):gap(8)
            :child(u:button("first", { title = "First" }))
            :child(u:button("second", { title = "Second" }))))
    end
    return root
end
on_action = function(act)
    if act.from == "open" then
        S.open = true
    elseif act.from == "sheet" and act.kind == "dismiss" then
        S.open = false
    end
end
"#;

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn a_layer_takes_the_keyboard_holds_it_and_gives_it_back_when_it_closes() -> Result<(), Error> {
    let mut page = open(SHEET)?;
    page.press("tab")?;
    assert_eq!(keys_at(&page), "keys at open in page");
    page.press("enter")?;
    // A render has no reply: the keyboard goes in with the kit's timer, at the next frame.
    page.step()?;
    assert_eq!(keys_at(&page), "keys at first in page");
    page.press("tab")?;
    assert_eq!(keys_at(&page), "keys at second in page");
    page.press("tab")?;
    assert_eq!(
        keys_at(&page),
        "keys at first in page",
        "round within the layer, never out to the page behind it"
    );
    page.press("shift+tab")?;
    assert_eq!(keys_at(&page), "keys at second in page");
    page.press("escape")?;
    page.step()?;
    assert_eq!(log(&page), ["open press", "sheet dismiss"]);
    page.advance(0.5)?;
    assert!(!page.says("First"), "it is gone once it has gone out");
    assert_eq!(keys_at(&page), "keys at open in page", "back where it was");
    assert_eq!(page.focus(), Focus::Page);
    Ok(())
}

/// A page with two fields, a find field it makes when it is asked for, a layer and a question the layer
/// leads to: what each of the layer's buttons does with the keyboard as the layer goes.
const GOING: &str = r#"
S.sheet, S.ask, S.find = false, false, false
S.cmds = ui.commands({ { id = "save", title = "Save", keys = "mod+s" } })
finish = function(u, root)
    S.cmds:write(u, root)
end
view = function(u)
    local root = pencere.div():gap(8)
        :child(u:input("one", { label = "One" }))
        :child(u:input("two", { label = "Two" }))
        :child(u:button("open", { title = "Open" }))
    if S.find then
        root:child(u:input("find", { label = "Find" }))
    end
    if S.sheet then
        root:child(u:modal("sheet", { label = "Sheet", width = 300 }, pencere.div():p(12):gap(8)
            :child(u:button("close", { title = "Close" }))
            :child(u:button("to_two", { title = "Two" }))
            :child(u:button("to_find", { title = "Find" }))
            :child(u:button("to_ask", { title = "Ask" }))
            :child(u:button("over", { title = "Over" }))))
    end
    if S.ask then
        root:child(u:modal("ask", { label = "Ask", width = 200 }, pencere.div():p(12)
            :child(u:button("yes", { title = "Yes" }))))
    end
    return root
end
on_action = function(act, u)
    if act.from == "open" then
        S.sheet = true
    elseif act.from == "close" then
        S.sheet = false
    elseif act.from == "to_two" then
        S.sheet = false
        u:focus("two")
    elseif act.from == "to_find" then
        S.sheet, S.find = false, true
        u:focus("find")
    elseif act.from == "to_ask" then
        S.sheet, S.ask = false, true
    elseif act.from == "over" then
        S.ask = true
    elseif act.from == "yes" then
        S.sheet, S.ask = false, false
    end
end
"#;

/// [`GOING`] with the keyboard in its first field and the layer opened by a key.
fn on_the_sheet() -> Result<Headless, Error> {
    let mut page = open(GOING)?;
    page.click("one/field")?;
    assert_eq!(keys_at(&page), "keys at one/field in one/field");
    page.press("tab")?;
    page.press("tab")?;
    assert_eq!(keys_at(&page), "keys at open in page");
    page.press("enter")?;
    page.advance(0.5)?;
    assert_eq!(keys_at(&page), "keys at close in page");
    Ok(page)
}

/// Where the page sends the keyboard as a layer goes is where it stays: the layer gives it back only where
/// nobody else has it.
#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn a_layer_that_goes_leaves_the_keyboard_where_the_page_sent_it() -> Result<(), Error> {
    let mut page = on_the_sheet()?;
    page.click("close")?;
    page.advance(0.5)?;
    assert_eq!(keys_at(&page), "keys at open in page", "back where it was");

    let mut page = on_the_sheet()?;
    page.click("to_two")?;
    page.advance(0.5)?;
    assert_eq!(keys_at(&page), "keys at two/field in two/field");

    // The page's shortcuts are on again as after any layer, though nothing else asks for a frame.
    page.press("mod+s")?;
    assert_eq!(
        log(&page).last().map(String::as_str),
        Some("commands command id=save")
    );

    // A field the page makes in the same answer is not laid out yet as the layer goes.
    let mut page = on_the_sheet()?;
    page.click("to_find")?;
    page.advance(0.5)?;
    assert_eq!(keys_at(&page), "keys at find/field in find/field");
    Ok(())
}

/// A layer that gives way to another, and one that goes with the one under it, give the keyboard back to where
/// it was before the first of them: never to a thing of a layer that is gone.
#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn layers_that_follow_one_another_give_the_keyboard_back_to_the_page() -> Result<(), Error> {
    for to in ["to_ask", "over"] {
        let mut page = on_the_sheet()?;
        page.click(to)?;
        page.advance(0.5)?;
        assert_eq!(keys_at(&page), "keys at yes in page", "{to}");
        page.click("yes")?;
        page.advance(0.5)?;
        assert_eq!(keys_at(&page), "keys at open in page", "{to}");
    }
    Ok(())
}

// --- The controls -----------------------------------------------------------------------------------

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn an_input_is_a_labelled_field_that_tells_what_is_typed_and_holds_what_the_page_says()
-> Result<(), Error> {
    let why = failing(
        r#"
view = function(u)
    return u:input("q", { hint = "Search" })
end
"#,
    );
    assert!(why.contains("says what it is in words"), "{why}");
    let mut page = open(
        r#"
S.q = { value = "start" }
view = function(u)
    return pencere.div():gap(6)
        :child(u:input("q", { state = S.q, hint = "Search", label = "Search in files",
            trail = { u:toggle("q:case", { on = false, glyph = "Aa", label = "Match case" }) } }))
        :child(u:button("clear", { title = "Clear" }))
end
on_action = function(act, u)
    if act.from == "clear" then
        S.q.value = ""
    elseif act.from == "q" and act.kind == "submit" then
        S.sent = act.text
    end
end
"#,
    )?;
    assert_eq!(
        page.field("q/field"),
        Some("start"),
        "the page's text is in the field"
    );
    let fields = &page.outline().fields;
    assert_eq!(fields.len(), 1);
    assert_eq!(fields[0].label.as_deref(), Some("Search in files"));
    assert_eq!(fields[0].hint.as_deref(), Some("Search"));
    page.click("q/field")?;
    assert_eq!(keys_at(&page), "keys at q/field in q/field");
    page.type_text("!")?;
    assert_eq!(page.field("q/field"), Some("start!"));
    assert!(
        log(&page).contains(&"q change text=start!".to_string()),
        "{:?}",
        log(&page)
    );
    page.press("enter")?;
    assert_eq!(
        log(&page).last().map(String::as_str),
        Some("q submit text=start!")
    );
    page.click("clear")?;
    // A render has no reply: what puts the text in the field is the kit's timer, at the next frame.
    page.step()?;
    assert_eq!(
        page.field("q/field"),
        Some(""),
        "what the page says again is put in the field"
    );
    Ok(())
}

/// An input of lines is the field itself in a box of the theme: its ground, border and padding are the
/// field element's own (so that the host scrolls the text in the padding), and with `rows` it is as tall
/// as that many of the host's lines, its padding and its border.
#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn an_input_of_lines_is_as_tall_as_its_rows_and_its_field_is_the_box() -> Result<(), Error> {
    let page = open(
        r#"
view = function(u)
    return pencere.div():row():gap(8):items_stretch():w(400)
        :child(pencere.div():col():gap(8):w(190)
            :child(u:input("one", { kind = "lines", rows = 1, label = "One" }))
            :child(u:input("three", { kind = "lines", rows = 3, label = "Three" }))
            :child(u:input("plain", { kind = "lines", label = "Plain" }))
            :child(u:input("line", { label = "Line" })))
        :child(pencere.div():col():gap(8):w(190)
            :child(u:input("lead", { kind = "lines", rows = 2, label = "Lead", lead = pencere.text("@") }))
            :child(pencere.div():h(150)))
end
"#,
    )?;
    let fields = &page.outline().fields;
    let field = |name: &str| {
        fields
            .iter()
            .find(|field| field.id == pencere_view::Id::named(name))
            .unwrap_or_else(|| panic!("no field {name}"))
    };
    let (one, three) = (field("one/field"), field("three/field"));
    // The text box is the lines and nothing else: three lines are three times one.
    let line = one.text.h;
    assert!(line > 0.0);
    assert_eq!(three.text.h, 3.0 * line);
    // The padding (4 above and below, 7 at the sides) and the border (1) are the field's own: the
    // padding box holds the text box and the border is outside it.
    assert_eq!(
        (
            one.text.x - one.padding_box.x,
            one.text.y - one.padding_box.y
        ),
        (7.0, 4.0)
    );
    assert_eq!(one.padding_box.h, line + 8.0);
    assert_eq!(one.rect.h, line + 10.0);
    assert_eq!(three.rect.h, 3.0 * line + 10.0);
    // The element that carries the name is as large as the field, whatever is around it.
    for name in ["one", "three"] {
        assert_eq!(
            page.bounds(name),
            Some(field(&format!("{name}/field")).rect)
        );
    }
    // Without rows the box is as tall as a control, as the field of a line is.
    assert_eq!(field("plain/field").rect.h, 26.0);
    assert_eq!(page.bounds("line").map(|rect| rect.h), Some(26.0));
    // With a lead the box is around the field, and rows are the field's: no least height.
    assert_eq!(field("lead/field").text.h, 2.0 * line);
    Ok(())
}

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn rows_are_for_an_input_of_lines() {
    let why = failing(
        r#"
view = function(u)
    return u:input("q", { label = "Search", rows = 3 })
end
"#,
    );
    assert!(
        why.contains("only an input of kind \"lines\" has rows"),
        "{why}"
    );
}

/// A text field is set in the text of its element: the box an input stands in says its size and its
/// face, and the input says its own size (and its hint is in it).
#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn an_input_is_set_in_the_text_of_its_box_and_says_its_size_where_the_page_gives_one()
-> Result<(), Error> {
    let page = open(
        r#"
view = function(u)
    return pencere.div():col():gap(8):w(300)
        :child(u:input("plain", { label = "Plain" }))
        :child(pencere.div():text_size(15):weight(700):family("system")
            :child(u:input("inside", { label = "Inside", hint = "Search" })))
        :child(u:input("said", { label = "Said", hint = "Search", text_size = 14 }))
        :child(u:input("lines", { kind = "lines", rows = 2, label = "Lines", text_size = 16 }))
        :child(u:input("small", { kind = "lines", rows = 2, label = "Small" }))
        :child(u:input("big", { label = "Big", text_size = 20 }))
end
"#,
    )?;
    let fields = &page.outline().fields;
    let field = |name: &str| {
        fields
            .iter()
            .find(|field| field.id == pencere_view::Id::named(name))
            .unwrap_or_else(|| panic!("no field {name}"))
    };
    use pencere_view::Family;
    // Where nothing says, the terminal's face at the kit's size, regular.
    let plain = field("plain/field").font;
    assert_eq!(
        (plain.family, plain.size, plain.weight, plain.italic),
        (Family::Terminal, pencere_view::ZOOM_TEXT, 400, false)
    );
    // The box around the input says it, and the field takes all three.
    let inside = field("inside/field").font;
    assert_eq!(
        (inside.family, inside.size, inside.weight),
        (Family::System, 15.0, 700)
    );
    // The input says its own size, the face stays the page's default.
    assert_eq!(field("said/field").font.size, 14.0);
    assert_eq!(field("said/field").font.family, Family::Terminal);
    // A field of lines says it as well as one of a line does (how tall its rows come to is the host's
    // line of that font).
    assert_eq!(field("lines/field").font.size, 16.0);
    assert_eq!(field("small/field").font.size, pencere_view::ZOOM_TEXT);
    // A box of one line is as tall as a control, and where the text says a size it is as tall as a line of
    // it comes to at the least, whether there is a hint in it to make it so or not.
    assert_eq!(page.bounds("plain").map(|rect| rect.h), Some(26.0));
    assert!(
        page.bounds("big").is_some_and(|rect| rect.h > 26.0),
        "{:?}",
        page.bounds("big")
    );
    Ok(())
}

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn an_input_that_says_a_size_that_is_not_a_size_fails_the_page() {
    let why = failing(
        r#"
view = function(u)
    return u:input("q", { label = "Search", text_size = 0 })
end
"#,
    );
    assert!(why.contains("text_size is a number of points"), "{why}");
}

/// A page of fields, one under another, each named for what it holds: the height of each is read from its
/// name, in the theme of `density`.
fn fields_of(density: &str) -> Result<Headless, Error> {
    open(&format!(
        r#"
options = {{ density = "{density}" }}
view = function(u)
    local function clear(name) return u:icon_button(name, {{ icon = "close", label = "Clear" }}) end
    return pencere.div():gap(8):items_start():w(400)
        :child(u:input("plain", {{ label = "Plain", hint = "Plain" }}))
        :child(u:input("trail", {{ label = "Trail", hint = "Trail", trail = {{ clear("c1") }} }}))
        :child(u:input("lead", {{ label = "Lead", hint = "Lead", lead = clear("c2") }}))
        :child(u:input("both", {{ label = "Both", hint = "Both", lead = clear("c3"), trail = {{ clear("c4"), clear("c5") }} }}))
        :child(u:input("secret", {{ label = "Secret", kind = "secret", trail = {{ clear("c6") }} }}))
        :child(u:input("tall", {{ label = "Tall", trail = {{ pencere.div():size(30, 60) }} }}))
        :child(u:input("big", {{ label = "Big", text_size = 20 }}))
        :child(u:input("big_trail", {{ label = "Big trail", text_size = 20, trail = {{ clear("c7") }} }}))
        :child(u:input("rows1", {{ label = "Rows 1", kind = "lines", rows = 1, trail = {{ clear("c8") }} }}))
        :child(u:input("rows3", {{ label = "Rows 3", kind = "lines", rows = 3, trail = {{ clear("c9") }} }}))
        :child(u:input("rows1_small", {{ label = "Rows 1 small", kind = "lines", rows = 1, trail = {{ pencere.div():size(4, 4) }} }}))
        :child(u:input("rows3_small", {{ label = "Rows 3 small", kind = "lines", rows = 3, trail = {{ pencere.div():size(4, 4) }} }}))
        :child(pencere.div():row():gap(8):child(u:input("beside", {{ label = "Beside", hint = "Beside" }})):child(pencere.div():size(30, 60):id("tall_beside")))
        :child(pencere.div():w(70):child(u:input("narrow", {{ label = "Narrow", hint = "Narrow", trail = {{ clear("c10") }} }})))
end
"#
    ))
}

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn a_field_of_one_line_stays_as_tall_as_a_control_with_a_slot_as_tall_as_a_control()
-> Result<(), Error> {
    for (density, control) in [("regular", 26.0), ("compact", 22.0)] {
        let page = fields_of(density)?;
        let height = |name: &str| bounds_of(&page, name).h;
        // The theme's control, border included, with nothing in the slots.
        assert_eq!(height("plain"), control, "{density}: plain");
        // A button of the control's size, and a button at each end, do not make the field taller.
        for name in ["trail", "lead", "both", "secret"] {
            assert_eq!(height(name), control, "{density}: {name}");
        }
        // What is taller than a control makes the field as tall as itself, as it did before the border took
        // room; and a field beside what is taller than it is as tall as that, as a box is that stretches.
        assert_eq!(height("tall"), 60.0, "{density}: tall");
        assert_eq!(height("beside"), 60.0, "{density}: beside");
        // What is taller than the room inside the border is in the middle of the field, over the border
        // at both sides, and not hung from the top of the room: a button of the control's size fills the
        // field from edge to edge, as it did before the border took room.
        for (name, button) in [("trail", "c1"), ("lead", "c2"), ("secret", "c6")] {
            let (field, button) = (bounds_of(&page, name), bounds_of(&page, button));
            assert_eq!(
                (button.y, button.h),
                (field.y, field.h),
                "{density}: {name} {field:?} {button:?}"
            );
        }
        // In a field that has no room for more, the button keeps its size and stays in the field.
        let (narrow, button) = (bounds_of(&page, "narrow"), bounds_of(&page, "c10"));
        assert_eq!(
            (button.w, button.h),
            (control, control),
            "{density}: {button:?}"
        );
        assert!(
            inside(button, narrow),
            "{density}: {button:?} in {narrow:?}"
        );
        // The text that says its size makes the field as tall as a line of it, as before, and the slots
        // still do not add to it.
        assert!(height("big") > control, "{density}: big {}", height("big"));
        assert_eq!(height("big_trail"), height("big"), "{density}: big_trail");
        // A field of lines is as tall as its rows, and a slot does not change that either.
        assert!(
            height("rows3") > height("rows1"),
            "{density}: {} {}",
            height("rows3"),
            height("rows1")
        );
        assert_eq!(height("rows3"), height("rows3_small"), "{density}: rows3");
        assert_eq!(height("rows1"), height("rows1_small"), "{density}: rows1");
    }
    Ok(())
}

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn segments_choose_one_and_move_with_the_arrow_keys_as_radio_buttons_do() -> Result<(), Error> {
    let mut page = open(
        r#"
S.view = "list"
view = function(u)
    return u:segments("view", { value = S.view, items = {
        { key = "list", title = "List" }, { key = "grid", title = "Grid" }, { key = "tree", title = "Tree" } } })
end
on_action = function(act)
    if act.kind == "select" then
        S.view = act.key
    end
end
"#,
    )?;
    assert_eq!(
        accessible(&page, "view/item/list").role,
        AccessibleRole::Radio
    );
    assert_eq!(
        accessible(&page, "view/item/list").state.checked,
        Some(true)
    );
    assert_eq!(
        accessible(&page, "view/item/grid").state.checked,
        Some(false)
    );
    page.click("view/item/tree")?;
    assert_eq!(log(&page), ["view select key=tree"]);
    assert_eq!(
        accessible(&page, "view/item/tree").state.checked,
        Some(true)
    );
    page.press("left")?;
    page.press("left")?;
    assert_eq!(
        log(&page)[1..],
        ["view select key=grid", "view select key=list"]
    );
    assert_eq!(keys_at(&page), "keys at view/item/list in page");
    page.press("left")?;
    assert_eq!(log(&page).len(), 3, "no change at the end");
    page.click("view/item/list")?;
    assert_eq!(
        log(&page).len(),
        3,
        "the chosen one chosen again is no change"
    );
    Ok(())
}

const TABS: &str = r#"
S.tabs = {
    { key = "a.lua", title = "a.lua", closable = true },
    { key = "b.lua", title = "b.lua", closable = true, dirty = true },
    { key = "c.lua", title = "c.lua", closable = true },
}
S.active = "a.lua"
view = function(u)
    return u:tabs("tabs", { items = S.tabs, active = S.active, reorder = true })
end
on_action = function(act, u)
    if act.kind == "select" then
        S.active = act.key
    elseif act.kind == "close" then
        for index, tab in S.tabs do
            if tab.key == act.key then
                table.remove(S.tabs, index)
                break
            end
        end
    elseif act.kind == "move" then
        local from
        for index, tab in S.tabs do
            if tab.key == act.key then
                from = index
            end
        end
        local tab = table.remove(S.tabs, from)
        local to = #S.tabs + 1
        for index, other in S.tabs do
            if other.key == act.before then
                to = index
            end
        end
        table.insert(S.tabs, to, tab)
    elseif act.from == "tabs" and act.kind == "context" then
        return u:menu("tab-menu", { { key = "close", title = "Close" }, "-", { key = "rename", title = "Rename" } },
            { at = act.at })
    end
end
"#;

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn tabs_choose_close_move_and_ask_for_a_menu() -> Result<(), Error> {
    let mut page = open(TABS)?;
    assert_eq!(
        accessible(&page, "tabs/tab/a.lua").role,
        AccessibleRole::Tab
    );
    assert!(accessible(&page, "tabs/tab/a.lua").state.selected);
    assert!(!accessible(&page, "tabs/tab/c.lua").state.selected);
    page.click("tabs/tab/c.lua")?;
    assert_eq!(log(&page), ["tabs select key=c.lua"]);
    assert!(accessible(&page, "tabs/tab/c.lua").state.selected);
    // Where the pointer rests a tab shows its cross; with changes unsaved a dot stands in its place.
    page.hover("tabs/tab/c.lua")?;
    page.click("tabs/close/c.lua")?;
    assert_eq!(log(&page)[1], "tabs close key=c.lua");
    assert!(page.bounds("tabs/tab/c.lua").is_none());
    page.drag("tabs/tab/a.lua", "tabs/tab/b.lua")?;
    assert!(
        log(&page).contains(&"tabs move key=a.lua".to_string()),
        "{:?}",
        log(&page)
    );
    page.right_click("tabs/tab/b.lua")?;
    assert!(page.menu().is_some());
    page.pick_titled("Rename")?;
    assert_eq!(
        log(&page).last().map(String::as_str),
        Some("tab-menu menu entry=rename")
    );
    Ok(())
}

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn a_tab_that_carries_is_handed_to_the_systems_drag_when_it_leaves_the_view() -> Result<(), Error> {
    use pencere_view::Point;
    let mut page = open(
        &TABS.replace(
            r#"{ key = "a.lua", title = "a.lua", closable = true },"#,
            r#"{ key = "a.lua", title = "a.lua", closable = true, carry = { text = "https://example.com/a", url = "https://example.com/a" } },"#,
        ),
    )?;
    page.drag_out("tabs/tab/b.lua", Point::new(5000.0, 400.0))?;
    assert!(
        page.carries().is_empty(),
        "a tab with no carry hands nothing out"
    );
    page.drag_out("tabs/tab/a.lua", Point::new(5000.0, 400.0))?;
    let [carry] = page.carries() else {
        panic!("one drag out of the view: {:?}", page.carries());
    };
    assert_eq!(
        carry.carry,
        pencere_view::Carry::text("https://example.com/a").url("https://example.com/a")
    );
    Ok(())
}

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn tabs_move_among_themselves_with_the_arrow_keys() -> Result<(), Error> {
    let mut page = open(TABS)?;
    page.press("tab")?;
    assert_eq!(keys_at(&page), "keys at tabs/tab/a.lua in page");
    page.press("right")?;
    assert_eq!(log(&page), ["tabs select key=b.lua"]);
    assert_eq!(keys_at(&page), "keys at tabs/tab/b.lua in page");
    page.press("end")?;
    assert_eq!(log(&page)[1], "tabs select key=c.lua");
    Ok(())
}

// --- The layers ---------------------------------------------------------------------------------------

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn a_modal_with_more_than_the_page_is_tall_stays_on_the_page_and_its_list_gives_way()
-> Result<(), Error> {
    // A card of a title and a list that scrolls, whose rows come to more than the page: the page
    // has not worked out how tall the list may be.
    let mut page = open(
        r#"
view = function(u)
    local list = pencere.div():gap(2)
    for index = 1, 60 do
        list:child(pencere.text("row " .. index):h(18):no_shrink())
    end
    return pencere.div():child(u:modal("long", { width = 400, label = "Long", top = 40 },
        pencere.div():p(16):gap(8)
            :child(pencere.text("A long list"))
            :child(pencere.div():id("rows"):scroll():child(list))))
end
"#,
    )?;
    // The card has come in.
    page.advance(0.5)?;
    let card = page.bounds("long/card").expect("the card");
    assert_eq!(card.y, 40.0);
    assert!(
        card.y + card.h <= 500.0,
        "the card ends at {} on a page of 500",
        card.y + card.h
    );
    let rows = page.bounds("rows").expect("the list");
    assert!(
        rows.y + rows.h <= card.y + card.h,
        "the list ends at {} and the card at {}",
        rows.y + rows.h,
        card.y + card.h
    );
    assert_eq!(page.spills(), [], "nothing stands past the card");
    Ok(())
}

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn a_modal_is_closed_by_its_scrim_and_by_escape_and_not_by_a_click_on_its_card() -> Result<(), Error>
{
    let mut page = open(
        r#"
S.open = false
view = function(u)
    local root = pencere.div():gap(8):child(u:button("open", { title = "Open" }))
    if S.open then
        root:child(u:modal("settings", { width = 400, label = "Settings" },
            pencere.div():p(16):gap(8)
                :child(pencere.text("Settings"))
                :child(u:input("name", { label = "Name" }))
                :child(u:button("ok", { title = "OK" }))))
    end
    return root
end
on_action = function(act)
    if act.from == "open" then
        S.open = true
    elseif act.from == "settings" and act.kind == "dismiss" then
        S.open = false
    end
end
"#,
    )?;
    page.click("open")?;
    page.step()?;
    assert!(page.says("Settings"));
    assert_eq!(
        page.focus(),
        Focus::Field(pencere_view::Id::named("name/field")),
        "the keyboard goes into the first thing in it that takes it"
    );
    page.click("settings/card")?;
    assert_eq!(
        log(&page),
        ["open press"],
        "a click on the card is not one on the scrim"
    );
    page.click("settings/scrim")?;
    page.step()?;
    assert_eq!(log(&page), ["open press", "settings dismiss"]);
    page.advance(0.5)?;
    assert!(!page.says("Settings"), "it is gone once it has gone out");
    assert_eq!(page.focus(), Focus::Page, "back where it was");
    page.click("open")?;
    page.step()?;
    page.press("escape")?;
    page.step()?;
    assert_eq!(
        log(&page).last().map(String::as_str),
        Some("settings dismiss")
    );
    Ok(())
}

const DIALOG: &str = r#"
S.asking = false
view = function(u)
    local root = pencere.div():gap(8):child(u:button("open", { title = "Open" }))
    if S.asking then
        root:child(u:dialog("unsaved", {
            title = "Save changes to a.lua?", message = "Your changes will be lost.",
            input = S.named and { value = "a.lua", hint = "File name", label = "File name" } or nil,
            actions = { { key = "drop", title = "Don't Save", danger = true }, { key = "save", title = "Save", primary = true } } }))
    end
    return root
end
finish = function(u, root)
    S.cmds:write(u, root)
end
S.cmds = ui.commands({
    { id = "save", title = "Save", keys = "mod+s", group = "File" },
    { id = "help", title = "Help", keys = "f1", global = true },
})
on_action = function(act)
    if act.from == "open" then
        S.asking = true
    elseif act.from == "unsaved" and act.kind == "answer" then
        S.asking = false
    elseif act.from == "commands" and act.id == "save" then
        S.saved = (S.saved or 0) + 1
    end
end
"#;

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn a_dialog_is_answered_by_a_button_by_enter_and_by_giving_up() -> Result<(), Error> {
    let mut page = open(DIALOG)?;
    page.click("open")?;
    page.step()?;
    assert_eq!(keys_at(&page), "keys at unsaved/action/save in page");
    page.advance(0.5)?;
    page.press("enter")?;
    page.step()?;
    assert_eq!(log(&page), ["open press", "unsaved answer key=save"]);
    page.advance(0.5)?;
    assert!(!page.says("Don't Save"), "it is gone once it has gone out");
    page.click("open")?;
    page.step()?;
    page.click("unsaved/action/drop")?;
    assert_eq!(log(&page)[2..], ["open press", "unsaved answer key=drop"]);
    page.click("open")?;
    page.step()?;
    page.press("escape")?;
    assert_eq!(
        log(&page).last().map(String::as_str),
        Some("unsaved answer")
    );
    Ok(())
}

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn a_layer_lists_its_way_out_and_is_given_up_by_it_as_by_escape() -> Result<(), Error> {
    // The dialog lists "Close" (what a screen reader's actions and `bateri view command` do); doing it on
    // the card gives the dialog up as escape does.
    let mut page = open(DIALOG)?;
    page.click("open")?;
    page.step()?;
    let text = page.reading().text();
    assert!(
        text.contains("alertdialog \"Save changes to a.lua?\" [action \"Close\"]"),
        "{text}"
    );
    page.command_on("unsaved/card", "ui.dismiss")?;
    page.step()?;
    assert_eq!(
        log(&page).last().map(String::as_str),
        Some("unsaved answer")
    );
    page.advance(0.5)?;
    assert!(!page.says("Don't Save"), "the dialog is gone");
    // The same "Close", done with no element named, as a terminal's list of commands does it where the keyboard
    // is in the card: it gives up the layer in front.
    let mut kept = open(
        r#"
S.asking = false
view = function(u)
    local root = pencere.div():child(u:button("open", { title = "Open" }))
    if S.asking then
        root:child(u:modal("m", { label = "Pick" }, pencere.div():focused(true):child(pencere.text("Inside"))))
    end
    return root
end
on_action = function(act)
    if act.from == "open" then
        S.asking = true
    elseif act.from == "m" and act.kind == "dismiss" then
        S.asking = false
    end
end
"#,
    )?;
    kept.click("open")?;
    kept.step()?;
    assert!(kept.says("Inside"));
    kept.command("ui.dismiss")?;
    kept.step()?;
    kept.advance(0.5)?;
    assert!(!kept.says("Inside"), "the layer is given up");
    // A modal that cannot be given up lists no way out.
    let mut modal = open(
        r#"
view = function(u)
    return pencere.div():child(u:button("open", { title = "Open" }))
        :child(u:modal("m", { label = "Pick", dismiss = false }, pencere.div():child(pencere.text("Inside"))))
end
"#,
    )?;
    modal.step()?;
    let text = modal.reading().text();
    assert!(
        text.contains("dialog \"Pick\"") && !text.contains("action"),
        "{text}"
    );
    Ok(())
}

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn a_dialog_and_a_modal_take_the_width_of_their_card() -> Result<(), Error> {
    let sized = DIALOG.replace(
        "title = \"Save changes to a.lua?\",",
        "width = 300, title = \"Save changes to a.lua?\",",
    );
    let mut page = open(&sized)?;
    page.click("open")?;
    page.step()?;
    let card = page.bounds("unsaved/card").expect("the card");
    assert_eq!(card.w, 300.0, "{card:?}");
    // A modal takes the width as a dialog does.
    let mut modal = open(
        r#"
S.on = true
view = function(u)
    local root = pencere.div():child(u:button("open", { title = "Open" }))
    if S.on then
        root:child(u:modal("m", { label = "Pick", width = 260 },
            pencere.div():child(pencere.text("Inside"))))
    end
    return root
end
"#,
    )?;
    modal.step()?;
    let card = modal.bounds("m/card").expect("the card");
    assert_eq!(card.w, 260.0, "{card:?}");
    Ok(())
}

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn a_dialog_with_an_input_answers_with_what_is_typed() -> Result<(), Error> {
    let mut page = open(&DIALOG.replace("S.asking = false", "S.asking = false\nS.named = true"))?;
    page.click("open")?;
    page.step()?;
    assert_eq!(
        page.focus(),
        Focus::Field(pencere_view::Id::named("unsaved/input/field"))
    );
    assert_eq!(page.field("unsaved/input/field"), Some("a.lua"));
    page.type_text("x")?;
    page.advance(0.5)?;
    page.press("enter")?;
    assert_eq!(
        log(&page).last().map(String::as_str),
        Some("unsaved answer key=save value=a.luax")
    );
    Ok(())
}

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn the_commands_of_the_page_are_not_done_while_a_modal_is_in_front_unless_they_are_global()
-> Result<(), Error> {
    let mut page = open(DIALOG)?;
    let enabled = |page: &Headless| -> Vec<String> {
        page.outline()
            .commands
            .iter()
            .filter(|command| command.enabled)
            .map(|command| command.title.clone())
            .collect()
    };
    assert_eq!(enabled(&page), ["Save", "Help"]);
    page.command("save")?;
    assert_eq!(log(&page), ["commands command id=save"]);
    page.click("open")?;
    page.step()?;
    assert_eq!(
        enabled(&page),
        ["Help"],
        "the dialog is in front: only what is global"
    );
    assert!(page.command("save").is_err());
    page.press("escape")?;
    page.step()?;
    assert_eq!(enabled(&page), ["Save", "Help"]);
    Ok(())
}

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn toasts_are_shown_for_their_time_and_closed_with_their_cross() -> Result<(), Error> {
    let mut page = open(
        r#"
S.items = {}
view = function(u)
    ui.toasts_prune(S.items, u.now)
    return pencere.div():gap(8)
        :child(u:button("say", { title = "Say" }))
        :child(u:toasts("toasts", { items = S.items }))
end
on_action = function(act)
    if act.from == "say" then
        ui.toast(S.items, "Saved a.lua", "ok", 2)
        ui.toast(S.items, "Disk is full", "bad", 0)
    elseif act.kind == "close" then
        for index, item in S.items do
            if item.key == act.key then
                table.remove(S.items, index)
                break
            end
        end
    end
end
"#,
    )?;
    page.click("say")?;
    page.advance(0.3)?;
    assert!(page.says("Saved a.lua") && page.says("Disk is full"));
    page.advance(2.5)?;
    assert!(!page.says("Saved a.lua"), "it ran out");
    assert!(page.says("Disk is full"), "one with no time stays");
    page.click("toasts/close/2")?;
    page.advance(0.5)?;
    assert!(!page.says("Disk is full"));
    assert_eq!(
        log(&page).last().map(String::as_str),
        Some("toasts close key=2")
    );
    Ok(())
}

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn a_menu_is_asked_of_the_host_at_an_element_and_what_is_picked_comes_back() -> Result<(), Error> {
    let mut page = open(
        r#"
view = function(u)
    return u:button("more", { title = "More" })
end
on_action = function(act, u)
    if act.from == "more" then
        return u:menu("more-menu", { { key = "copy", title = "Copy", keys = "cmd+c" }, "-",
            { key = "paste", title = "Paste", enabled = false }, { key = "delete", title = "Delete" } },
            { near = "more" })
    end
end
"#,
    )?;
    page.click("more")?;
    let menu = page.menu().expect("a menu");
    assert_eq!(menu.entries.len(), 4);
    page.pick_titled("Delete")?;
    assert_eq!(log(&page), ["more press", "more-menu menu entry=delete"]);
    Ok(())
}

/// A menu by an element that is not laid out opens at the place the page gave, and at none when it
/// gave none; with neither it is a mistake.
#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn a_menu_by_an_element_that_is_not_laid_out_opens_at_its_place_or_not_at_all() -> Result<(), Error>
{
    let script = |options: &str| {
        format!(
            r#"
view = function(u)
    return u:button("more", {{ title = "More" }})
end
on_action = function(act, u)
    if act.from == "more" then
        return u:menu("more-menu", {{ {{ key = "copy", title = "Copy" }} }}, {options})
    end
end
"#
        )
    };
    let mut page = open(&script(r#"{ near = "gone", at = { x = 30, y = 40 } }"#))?;
    page.click("more")?;
    assert!(page.menu().is_some(), "it opens at the place");
    let mut page = open(&script(r#"{ near = "gone" }"#))?;
    page.click("more")?;
    assert!(page.menu().is_none(), "there is no place for it");
    assert_eq!(log(&page), ["more press"], "and the page goes on");
    let mut page = open(&script("{}"))?;
    match page.click("more") {
        Err(Error::Ended(Fault::Failed(why))) => {
            assert!(why.contains("a menu is at an element"), "{why}");
        }
        other => panic!("expected the page to fail, it is {other:?}"),
    }
    Ok(())
}

/// The host shows one menu at a time and does not show one asked for while another is up: what is
/// picked is a line of the menu shown, whichever menu the page asked for last.
#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn a_pick_of_a_menu_is_a_line_of_that_menu_when_the_page_asked_for_another_since()
-> Result<(), Error> {
    let mut page = open(
        r#"
view = function(u)
    return u:button("more", { title = "More" })
end
on_action = function(act, u)
    if act.from == "more" then
        pencere.time.after(1, function()
            return u:menu("late-menu", { { key = "wipe", title = "Wipe" }, "-", { key = "rename", title = "Rename" },
                { key = "burn", title = "Burn" }, { key = "bury", title = "Bury" } }, { at = { x = 1, y = 1 } })
        end)
        return u:menu("more-menu", { { key = "copy", title = "Copy" }, "-", { key = "paste", title = "Paste" },
            { key = "delete", title = "Delete" } }, { near = "more" })
    end
end
"#,
    )?;
    page.click("more")?;
    page.advance(2.0)?;
    let shown = page.menu().expect("the first menu is up");
    assert_eq!(shown.entries.len(), 4, "the second was not shown");
    page.pick_titled("Delete")?;
    assert_eq!(
        log(&page).last().map(String::as_str),
        Some("more-menu menu entry=delete")
    );
    Ok(())
}

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn a_popover_stands_by_its_anchor_and_a_press_outside_it_closes_it() -> Result<(), Error> {
    let mut page = open(
        r#"
S.open = false
view = function(u)
    local root = pencere.div():gap(8):p(20)
        :child(u:button("anchor", { title = "Anchor" }))
        :child(u:button("elsewhere", { title = "Elsewhere" }))
    if S.open then
        root:child(u:popover("card", { anchor = "anchor", side = "below" }, pencere.div():p(8):child(pencere.text("Hello"))))
    end
    return root
end
on_action = function(act)
    if act.from == "anchor" then
        S.open = not S.open
    elseif act.from == "card" and act.kind == "dismiss" then
        S.open = false
    end
end
"#,
    )?;
    page.click("anchor")?;
    page.advance(0.3)?;
    assert!(page.says("Hello"));
    let card = page.bounds("card").expect("the card");
    let anchor = page.bounds("anchor").expect("the anchor");
    assert!(card.y >= anchor.y + anchor.h, "below its anchor");
    assert_eq!(page.focus(), Focus::Page, "the keyboard stays where it was");
    page.click("elsewhere")?;
    // (It goes out over its time, and is drawn while it does.)
    page.advance(0.5)?;
    assert!(!page.says("Hello"));
    assert_eq!(
        log(&page),
        ["anchor press", "card dismiss", "elsewhere press"]
    );
    page.click("anchor")?;
    page.press("escape")?;
    page.advance(0.5)?;
    assert!(!page.says("Hello"));
    page.click("anchor")?;
    page.click("anchor")?;
    page.advance(0.5)?;
    assert!(
        !page.says("Hello"),
        "the anchor's own press toggles it, and does not close then open it"
    );
    Ok(())
}

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn a_popover_by_a_field_stays_at_a_click_into_that_field_and_goes_at_one_into_another()
-> Result<(), Error> {
    let mut page = open(
        r#"
S.open = true
view = function(u)
    local root = pencere.div():gap(8):p(20)
        :child(u:input("search", { label = "Search" }))
        :child(u:input("other", { label = "Other" }))
    if S.open then
        root:child(u:popover("card", { anchor = "search", side = "right" }, pencere.div():p(8):child(pencere.text("Hello"))))
    end
    return root
end
on_action = function(act)
    if act.from == "card" and act.kind == "dismiss" then
        S.open = false
    end
end
"#,
    )?;
    page.advance(0.3)?;
    assert!(page.says("Hello"));
    page.click("search/field")?;
    assert!(
        page.says("Hello"),
        "a click into its own field is on its anchor"
    );
    page.click("other/field")?;
    page.advance(0.5)?;
    assert!(
        !page.says("Hello"),
        "a click into another field is outside it"
    );
    assert_eq!(log(&page), ["card dismiss"]);
    Ok(())
}

/// A page with an editor and a card by the word the pointer rests on: the card is a popover that stands
/// by the range the page named, goes at what its `dismiss` lists, and waits `hide_delay` after the
/// pointer left the word.
const CARD: &str = r#"
local ui = require("@pencere/ui")
local text = "alpha beta\ngamma delta"
local u = ui.new()
local card = nil
local version = 0
local function layer()
	return { decorate = "card", version = version, from = 1, to = #text + 1, decorations = card and {
		{ from = card.from, to = card.to, anchor = "card" } } or {} }
end
local function render(size, now, reduce_motion)
	u:begin(size, now, reduce_motion)
	local root = pencere.div():size_full():child(
		pencere.editor("code", { gutter = false, events = { "hover" }, hover = { delay = 0.2 } }):size_full())
	if card then
		root:child(u:popover("card", { anchor = pencere.range_of("code", "card"), focus = true,
			dismiss = card.dismiss }, pencere.div():p(8):child(pencere.text("About " .. card.word))))
	end
	return u:finish(root)
end
local function handle(event)
	local reply, actions = u:handle(event)
	if event.type == "editor_ready" then
		pencere.tell_editor("code", { load = text })
		return reply
	elseif event.type == "edit" then
		version = event.version
	elseif event.type == "hover" and event.kind == "dwell" then
		card = { from = event.from, to = event.to, dismiss = DISMISS,
			word = pencere.layout.editor_text("code", event.from, event.to) }
		pencere.tell_editor("code", layer())
		return true
	end
	for _, act in actions do
		if act.from == "card" and act.kind == "dismiss" then
			card = nil
			pencere.tell_editor("code", layer())
			reply = true
		end
	end
	return reply
end
return { render = render, handle = handle, settle = function() return u:settle() end }
"#;

fn card_page(dismiss: &str) -> Result<Headless, Error> {
    Headless::script(format!("DISMISS = {dismiss}\n{CARD}"))
        .size(800.0, 500.0)
        .open()
}

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn a_popover_by_a_range_of_an_editor_waits_for_the_pointer_to_come_back_and_goes_when_the_text_changes()
-> Result<(), Error> {
    let mut page = card_page("nil")?;
    page.dwell("code", 12.0, 12.0)?;
    page.advance(0.3)?;
    assert!(page.says("About alpha"), "{:?}", page.words());
    let word = page.anchor_rect("code", "card").expect("the range");
    let card = page.bounds("card").expect("the card");
    assert_eq!(card.x, word.x);
    assert!(card.y >= word.bottom(), "{card:?} {word:?}");
    // The pointer goes off the word: the card stays the delay.
    page.move_to(pencere_view::Point::new(600.0, 400.0))?;
    page.advance(0.2)?;
    assert!(page.says("About alpha"), "the card waits");
    page.advance(0.2)?;
    assert!(!page.says("About alpha"), "and goes: {:?}", page.words());
    // The pointer goes onto the card in that time: it stays.
    page.dwell("code", 12.0, 12.0)?;
    page.advance(0.3)?;
    assert!(page.says("About alpha"));
    page.move_to(pencere_view::Point::new(600.0, 400.0))?;
    page.advance(0.1)?;
    page.hover("card")?;
    page.advance(0.5)?;
    assert!(page.says("About alpha"), "the pointer is on the card");
    // And goes off the card: then it goes after the delay... the card's own leaving is the page's
    // to tell; the text changing under it is the library's.
    page.focus_editor("code")?;
    page.insert_text("x")?;
    assert!(
        !page.says("About alpha"),
        "an edit closes it: {:?}",
        page.words()
    );
    Ok(())
}

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn a_popover_that_lists_what_dismisses_it_is_dismissed_by_that_alone() -> Result<(), Error> {
    let mut page = card_page(r#"{ "escape" }"#)?;
    page.dwell("code", 12.0, 12.0)?;
    page.advance(0.3)?;
    assert!(page.says("About alpha"));
    page.move_to(pencere_view::Point::new(600.0, 400.0))?;
    page.advance(1.0)?;
    assert!(page.says("About alpha"), "leaving does not close it");
    page.focus_editor("code")?;
    page.insert_text("x")?;
    assert!(page.says("About alpha"), "nor does an edit");
    let why = failing(
        r#"
view = function(u)
    return u:popover("card", { anchor = pencere.range_of("code", "x"), dismiss = { "never" } }, pencere.text("x"))
end
"#,
    );
    assert!(why.contains("is dismissed by"), "{why}");
    Ok(())
}

// --- The lists ----------------------------------------------------------------------------------------

const LIST: &str = r#"
S.items = {}
for index = 1, 200 do
    table.insert(S.items, { key = "k" .. index, title = "Item " .. index })
end
S.state = { cursor = nil, marks = {} }
view = function(u)
    return pencere.div():size_full():gap(4)
        :child(u:button("before", { title = "Before" }))
        :child(u:list("results", { items = S.items, state = S.state, height = 24, multi = true,
            key_map = S.vim and { j = "down", k = "up" } or nil,
            count = S.count }))
        :child(pencere.text(S.marked or "none marked"))
end
on_action = function(act)
    if act.kind == "mark" then
        S.marked = #act.marked .. " marked"
    end
end
"#;

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn a_list_builds_the_rows_in_view_and_is_chosen_and_opened_with_the_pointer() -> Result<(), Error> {
    let mut page = open(LIST)?;
    assert!(page.bounds("results/row/k1").is_some());
    assert!(
        page.bounds("results/row/k150").is_none(),
        "only the rows near what is in view are built"
    );
    assert_eq!(
        accessible(&page, "results/row/k1").role,
        AccessibleRole::ListOption
    );
    page.click("results/row/k2")?;
    assert_eq!(log(&page), ["results select how=pointer key=k2"]);
    assert!(accessible(&page, "results/row/k2").state.selected);
    page.double_click("results/row/k3")?;
    assert!(
        log(&page).contains(&"results open how=pointer key=k3".to_string()),
        "{:?}",
        log(&page)
    );
    page.right_click("results/row/k4")?;
    assert_eq!(
        log(&page).last().map(String::as_str),
        Some("results context key=k4")
    );
    Ok(())
}

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn a_list_is_asked_to_show_a_row_that_is_not_built_and_builds_it_and_moves_its_cursor_there()
-> Result<(), Error> {
    let mut page = open(LIST)?;
    assert!(page.bounds("results/row/k150").is_none());
    // The row 150 of the 200: not built, and not where the pointer or the keys went.
    page.reveal("results", Some(150))?;
    assert!(
        page.bounds("results/row/k150").is_some(),
        "the row asked for is built and in view"
    );
    assert!(accessible(&page, "results/row/k150").state.selected);
    assert_eq!(
        accessible(&page, "results/row/k150").state.posinset,
        Some(150)
    );
    assert_eq!(
        accessible(&page, "results/row/k150").state.setsize,
        Some(200)
    );
    assert!(
        log(&page).contains(&"results select how=reveal key=k150".to_string()),
        "{:?}",
        log(&page)
    );
    // A row there is none of is not an error: nothing moves.
    page.reveal("results", Some(500))?;
    assert!(accessible(&page, "results/row/k150").state.selected);
    Ok(())
}

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn a_list_is_named_by_its_fallback_and_not_by_the_rows_built_past_the_edge_of_what_it_shows()
-> Result<(), Error> {
    let mut page = open(LIST)?;
    let reading = page.reading();
    let boxes: Vec<_> = reading
        .items
        .iter()
        .filter(|item| item.role == "listbox")
        .collect();
    assert_eq!(boxes.len(), 1, "{}", reading.text());
    assert_eq!(boxes[0].words, "List", "{}", reading.text());
    assert!(reading.audit().is_empty(), "{:?}", reading.audit());
    Ok(())
}

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn a_list_is_shown_the_row_that_is_the_target_of_a_reveal_and_a_grid_its_row() -> Result<(), Error>
{
    let mut page = open(LIST)?;
    // The row itself is asked for, as a screen reader's move to it is: by its name.
    page.reveal("results/row/k2", None)?;
    assert!(
        log(&page).contains(&"results select how=reveal key=k2".to_string()),
        "{:?}",
        log(&page)
    );
    // A grid shows the row, in the column the cursor is in, by its place and by its row.
    let mut page = open(GRID)?;
    assert!(page.bounds("g/row/250").is_none());
    page.reveal("g", Some(250))?;
    assert!(
        page.bounds("g/row/250").is_some(),
        "the row asked for is built"
    );
    assert_eq!(log(&page), ["g select column=1 how=reveal row=250"]);
    // A row that is built is a target by its name too.
    page.reveal("g/row/248", None)?;
    assert_eq!(
        log(&page).last().map(String::as_str),
        Some("g select column=1 how=reveal row=248")
    );
    page.reveal("g", Some(9999))?;
    assert_eq!(log(&page).len(), 2, "a row there is none of moves nothing");
    Ok(())
}

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn a_command_done_on_an_element_reaches_the_page_with_the_element() -> Result<(), Error> {
    let mut page = open(
        r#"
view = function(u)
    return pencere.div():gap(8)
        :child(u:button("stop", { title = "Stop" }):command("kill", "Kill", {}))
end
"#,
    )?;
    page.command_on("stop", "kill")?;
    assert_eq!(log(&page), ["commands command id=kill target=stop"]);
    Ok(())
}

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn a_list_with_the_keyboard_goes_by_the_arrow_keys_and_keeps_the_row_in_view() -> Result<(), Error>
{
    let mut page = open(LIST)?;
    page.press("tab")?;
    page.press("tab")?;
    assert_eq!(keys_at(&page), "keys at results in page");
    page.press("down")?;
    page.press("down")?;
    assert_eq!(
        log(&page),
        [
            "results select how=key key=k1",
            "results select how=key key=k2"
        ]
    );
    page.press("enter")?;
    assert_eq!(
        log(&page).last().map(String::as_str),
        Some("results open how=key key=k2 with=enter")
    );
    page.press("end")?;
    page.settle()?;
    let list = page.bounds("results").expect("the list");
    let last = page
        .bounds("results/row/k200")
        .expect("the last row is built when it is the cursor");
    assert!(
        last.y >= list.y && last.y + last.h <= list.y + list.h + 0.5,
        "{last:?} in {list:?}"
    );
    page.press("home")?;
    page.settle()?;
    assert!(page.bounds("results/row/k1").is_some());
    page.press("page_down")?;
    let moved = log(&page).last().cloned().unwrap();
    assert!(
        moved.starts_with("results select how=key key=k") && !moved.ends_with("k2"),
        "{moved}"
    );
    page.press("space")?;
    assert!(
        log(&page).last().unwrap().starts_with("results mark"),
        "{:?}",
        log(&page).last()
    );
    assert!(page.says("1 marked"), "the keys marked are in `marked`");
    Ok(())
}

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn a_list_is_given_the_keys_a_page_maps_and_asks_for_rows_it_has_not_read() -> Result<(), Error> {
    let mut page = open(&LIST.replace("S.items = {}", "S.vim = true\nS.items = {}"))?;
    page.press("tab")?;
    page.press("tab")?;
    page.press("j")?;
    page.press("j")?;
    page.press("k")?;
    assert_eq!(
        log(&page).last().map(String::as_str),
        Some("results select how=key key=k1")
    );
    let mut lazy = open(
        &LIST
            .replace("for index = 1, 200 do", "for index = 1, 30 do")
            .replace("S.state =", "S.count = 1000\nS.state ="),
    )?;
    lazy.scroll_to("results", 2000.0)?;
    let asked = log(&lazy)
        .into_iter()
        .find(|line| line.starts_with("results need"))
        .expect("a need");
    assert!(
        asked.contains("first=") && asked.contains("last="),
        "{asked}"
    );
    Ok(())
}

// --- A palette ----------------------------------------------------------------------------------------

const PALETTE: &str = r#"
S.open = false
S.items = {
    { key = "save", title = "Save File", hint = "File", keys = "mod+s" },
    { key = "save_all", title = "Save All Files", hint = "File" },
    { key = "close", title = "Close Tab", hint = "View", keys = "mod+w" },
    { key = "find", title = "Find in Files", hint = "Search", keys = "mod+shift+f" },
    { key = "off", title = "Turned Off", enabled = false },
}
S.state = { query = "", cursor = nil }
view = function(u)
    local root = pencere.div():gap(8):child(u:button("open", { title = "Open" }))
    if S.open then
        root:child(u:palette("palette", { items = S.items, state = S.state, label = "Command palette",
            hint = "Type a command", footer = { { keys = "enter", title = "Run" } } }))
    end
    return root
end
on_action = function(act)
    if act.from == "open" then
        S.open = true
    elseif act.from == "palette" and (act.kind == "pick" or act.kind == "dismiss") then
        S.open = false
    end
end
"#;

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn a_palette_finds_by_what_is_typed_moves_with_the_arrows_and_picks_with_enter() -> Result<(), Error>
{
    let mut page = open(PALETTE)?;
    page.click("open")?;
    page.step()?;
    page.advance(0.3)?;
    assert_eq!(
        page.focus(),
        Focus::Field(pencere_view::Id::named("palette/input/field"))
    );
    assert_eq!(
        page.outline().fields[0].label.as_deref(),
        Some("Command palette")
    );
    assert!(said(&page, "Save File") && said(&page, "Close Tab"));
    assert!(
        accessible(&page, "palette/list/row/save").state.selected,
        "the first is chosen"
    );
    page.type_text("sf")?;
    page.advance(0.3)?;
    assert!(said(&page, "Save File") && said(&page, "Save All Files"));
    assert!(
        !page.says("Close Tab"),
        "what the query is not in is not shown"
    );
    page.press("down")?;
    assert!(
        accessible(&page, "palette/list/row/save_all")
            .state
            .selected
    );
    page.press("enter")?;
    page.step()?;
    assert_eq!(
        log(&page)
            .iter()
            .filter(|line| line.starts_with("palette pick"))
            .count(),
        1,
        "{:?}",
        log(&page)
    );
    assert!(!page.says("Command palette"));
    assert_eq!(page.focus(), Focus::Page);
    Ok(())
}

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn a_palette_row_the_pointer_comes_to_is_chosen_where_it_is_and_the_list_does_not_scroll()
-> Result<(), Error> {
    let many = PALETTE.replace(
        "S.state = { query = \"\", cursor = nil }",
        "for index = 1, 40 do\n    table.insert(S.items, { key = \"k\" .. index, title = \"Command \" .. index })\nend\nS.state = { query = \"\", cursor = nil }",
    );
    let mut page = open(&many)?;
    page.click("open")?;
    page.step()?;
    page.advance(0.3)?;
    let list = page.bounds("palette/list").expect("the palette's list");
    let first = page
        .bounds("palette/list/row/save")
        .expect("the first row")
        .y;
    // The pointer comes to the foot of the list, where the last row in view is cut by its edge, and
    // goes a point at a time down it, as a hand does.
    for step in 0..6 {
        let at = pencere_view::Point::new(list.x + 40.0, list.y + list.h - 6.0 + step as f32);
        page.move_to(at)?;
        page.advance(0.05)?;
    }
    assert_eq!(
        page.bounds("palette/list/row/save").map(|row| row.y),
        Some(first),
        "the list stays where it is under the pointer"
    );
    let chosen = page
        .outline()
        .accessible
        .iter()
        .filter(|item| item.state.selected)
        .count();
    assert_eq!(chosen, 1, "the row under the pointer is chosen");
    // The keys still bring the row they choose into view.
    for _ in 0..20 {
        page.press("down")?;
    }
    page.advance(0.1)?;
    assert_ne!(
        page.bounds("palette/list/row/save").map(|row| row.y),
        Some(first),
        "the arrows scroll to the row they choose"
    );
    Ok(())
}

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn a_palette_picks_with_a_click_gives_up_with_escape_and_says_back_in_an_empty_field()
-> Result<(), Error> {
    let mut page = open(PALETTE)?;
    page.click("open")?;
    page.step()?;
    page.advance(0.3)?;
    page.press("backspace")?;
    assert_eq!(log(&page).last().map(String::as_str), Some("palette back"));
    page.type_text("c")?;
    page.press("backspace")?;
    assert_eq!(
        log(&page).last().map(String::as_str),
        Some("palette query text="),
        "{:?}",
        log(&page)
    );
    page.click("palette/list/row/find")?;
    assert!(
        log(&page)
            .iter()
            .any(|line| line.starts_with("palette pick")),
        "{:?}",
        log(&page)
    );
    page.click("open")?;
    page.step()?;
    page.advance(0.3)?;
    page.click_in("palette/card", 4.0, 4.0)?;
    page.press("escape")?;
    page.step()?;
    assert_eq!(
        log(&page).last().map(String::as_str),
        Some("palette dismiss")
    );
    page.click("open")?;
    page.step()?;
    page.advance(0.3)?;
    page.type_text("zzzz")?;
    page.advance(0.3)?;
    assert!(page.says("No results"));
    page.press("enter")?;
    Ok(())
}

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn a_palette_picks_the_row_the_pointer_rests_on_with_one_click() -> Result<(), Error> {
    // The page writes down the key of the item it is given, which the log leaves out (a table).
    let source = PALETTE.replace(
        "        S.open = false\n    end\nend",
        "        S.open = false\n        if act.kind == \"pick\" then\n            S.picked = act.item.key\n        end\n    end\nend\nfinish = function(_, root)\n    root:child(pencere.text(\"picked \" .. tostring(S.picked)):id(\"picked\"))\nend",
    );
    assert_ne!(source, PALETTE, "the page writes down what it picks");
    let mut page = open(&source)?;
    let picks = |page: &Headless| {
        log(page)
            .iter()
            .filter(|line| line.starts_with("palette pick"))
            .count()
    };
    let picked = |page: &Headless| page.words_in("picked").join("");
    // The first row is chosen as the palette opens: one click on it picks it.
    page.click("open")?;
    page.step()?;
    page.advance(0.3)?;
    page.click("palette/list/row/save")?;
    page.step()?;
    assert_eq!(picks(&page), 1, "{:?}", log(&page));
    assert_eq!(picked(&page), "picked save");
    assert!(page.bounds("palette/card").is_none(), "the palette is gone");
    // The pointer that comes to a row chooses it, as a hand does before it clicks: the click then
    // picks it, and not only a second one.
    page.click("open")?;
    page.step()?;
    page.advance(0.3)?;
    page.hover("palette/list/row/close")?;
    assert!(accessible(&page, "palette/list/row/close").state.selected);
    page.click("palette/list/row/close")?;
    page.step()?;
    assert_eq!(picks(&page), 2, "{:?}", log(&page));
    assert_eq!(picked(&page), "picked close");
    assert!(page.bounds("palette/card").is_none(), "the palette is gone");
    // A double click picks once: the first press picks and the palette is gone at the second.
    page.click("open")?;
    page.step()?;
    page.advance(0.3)?;
    page.hover("palette/list/row/find")?;
    page.double_click("palette/list/row/find")?;
    page.step()?;
    assert_eq!(picks(&page), 3, "{:?}", log(&page));
    assert_eq!(picked(&page), "picked find");
    // A row that cannot be done now is not picked by the pointer either.
    page.click("open")?;
    page.step()?;
    page.advance(0.3)?;
    page.hover("palette/list/row/off")?;
    page.click("palette/list/row/off")?;
    page.step()?;
    assert_eq!(picks(&page), 3, "{:?}", log(&page));
    assert!(page.bounds("palette/card").is_some(), "the palette stays");
    Ok(())
}

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn a_palette_searches_a_long_list_a_step_at_a_frame() -> Result<(), Error> {
    let mut page = open(
        &PALETTE
            .replace(
                "S.state = { query = \"\", cursor = nil }",
                "for index = 1, 6000 do table.insert(S.items, { key = \"i\" .. index, title = \"Entry number \" .. index }) end\nS.state = { query = \"\", cursor = nil }",
            ),
    )?;
    page.click("open")?;
    page.step()?;
    page.advance(0.3)?;
    page.type_text("number 5999")?;
    page.advance(1.0)?;
    assert!(
        said(&page, "Entry ") && said(&page, "5999"),
        "{:?}",
        page.words()
    );
    Ok(())
}

// --- A picker -----------------------------------------------------------------------------------------

/// A page with a control that opens a picker of labels by it: the page holds what is on, a toggle
/// turns it, and a pick or a dismissal closes the card (`MULTI` and `SEARCH` say which picker).
const PICKER: &str = r#"
S.open = false
S.items = {
    { key = "bug", title = "Bug", on = true },
    { key = "api", title = "API" },
    { key = "ui", title = "Interface" },
    { key = "off", title = "Turned Off", enabled = false },
}
S.state = { query = "" }
view = function(u)
    local root = pencere.div():gap(8):p(20)
        :child(u:button("labels", { title = "Labels" }))
        :child(u:button("elsewhere", { title = "Elsewhere" }))
        :child(u:input("other", { label = "Other" }))
    if S.open then
        root:child(u:picker("picker", { anchor = "labels", items = S.items, multi = MULTI, search = SEARCH,
            state = S.state, label = "Labels", hint = "Change labels" }))
    end
    return root
end
on_action = function(act)
    if act.from == "labels" then
        S.open = not S.open
        S.state = { query = "" }
    elseif act.from == "picker" and act.kind == "toggle" then
        for _, item in S.items do
            if item.key == act.item.key then
                item.on = act.on
            end
        end
    elseif act.from == "picker" and (act.kind == "pick" or act.kind == "dismiss") then
        if act.kind == "pick" then
            for _, item in S.items do
                item.on = item.key == act.item.key
            end
        end
        S.open = false
    end
end
"#;

fn picker(multi: bool, search: bool) -> Result<Headless, Error> {
    open(&format!("MULTI = {multi}\nSEARCH = {search}\n{PICKER}"))
}

/// The lines of the log that are the picker's.
fn picked(page: &Headless) -> Vec<String> {
    log(page)
        .into_iter()
        .filter(|line| line.starts_with("picker"))
        .collect()
}

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn a_picker_of_several_turns_each_on_and_off_and_stays_open() -> Result<(), Error> {
    let mut page = picker(true, true)?;
    page.click("labels")?;
    page.step()?;
    page.advance(0.3)?;
    let card = page.bounds("picker").expect("the card");
    let anchor = page.bounds("labels").expect("the anchor");
    assert!(card.y >= anchor.y + anchor.h, "below its anchor");
    assert_eq!(
        page.focus(),
        Focus::Field(pencere_view::Id::named("picker/input/field")),
        "the keyboard is in its field"
    );
    assert_eq!(
        accessible(&page, "picker/list/row/bug").state.checked,
        Some(true)
    );
    assert_eq!(
        accessible(&page, "picker/list/row/api").state.checked,
        Some(false)
    );
    assert!(
        accessible(&page, "picker/list/row/bug").state.selected,
        "the first is chosen"
    );
    page.click("picker/list/row/api")?;
    page.click("picker/list/row/bug")?;
    assert_eq!(
        picked(&page),
        ["picker toggle on=true", "picker toggle on=false"]
    );
    assert!(page.says("Interface"), "the card stays");
    assert_eq!(
        accessible(&page, "picker/list/row/api").state.checked,
        Some(true)
    );
    assert_eq!(
        accessible(&page, "picker/list/row/bug").state.checked,
        Some(false)
    );
    assert_eq!(page.bounds("picker"), Some(card), "it does not move");
    assert_eq!(
        page.focus(),
        Focus::Field(pencere_view::Id::named("picker/input/field")),
        "the keyboard stays in its field"
    );
    // What is typed narrows the rows, and enter turns the one the cursor is on.
    page.type_text("int")?;
    page.advance(0.3)?;
    assert!(!page.says("API"), "what the query is not in is not shown");
    page.press("enter")?;
    assert_eq!(
        picked(&page).last().map(String::as_str),
        Some("picker toggle on=true")
    );
    assert_eq!(
        accessible(&page, "picker/list/row/ui").state.checked,
        Some(true)
    );
    // What was typed is selected after enter: the next word replaces it. An item that is off is not
    // chosen.
    page.type_text("turned")?;
    page.advance(0.3)?;
    assert_eq!(
        picked(&page).last().map(String::as_str),
        Some("picker query text=turned")
    );
    page.press("enter")?;
    page.click("picker/list/row/off")?;
    let toggles = |page: &Headless| {
        picked(page)
            .into_iter()
            .filter(|line| line.starts_with("picker toggle"))
            .count()
    };
    assert_eq!(toggles(&page), 3, "{:?}", picked(&page));
    page.press("escape")?;
    assert_eq!(
        picked(&page).last().map(String::as_str),
        Some("picker dismiss")
    );
    assert!(page.bounds("picker").is_none(), "the card is gone");
    page.step()?;
    assert_eq!(page.focus(), Focus::Page, "the keyboard is back");
    Ok(())
}

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn a_picker_goes_at_a_press_outside_it_and_its_anchor_is_the_pages() -> Result<(), Error> {
    let mut page = picker(true, true)?;
    page.click("labels")?;
    page.advance(0.3)?;
    page.click("elsewhere")?;
    assert!(page.bounds("picker").is_none());
    assert_eq!(
        log(&page),
        ["labels press", "picker dismiss", "elsewhere press"]
    );
    page.click("labels")?;
    page.advance(0.3)?;
    page.click("labels")?;
    assert!(
        page.bounds("picker").is_none(),
        "the anchor's own press closes it, and does not close then open it"
    );
    assert_eq!(picked(&page), ["picker dismiss"]);
    // A click into a field outside it is a press outside it, which the host keeps.
    page.click("labels")?;
    page.advance(0.3)?;
    page.click("other/field")?;
    assert!(page.bounds("picker").is_none(), "the card is gone");
    assert_eq!(picked(&page), ["picker dismiss", "picker dismiss"]);
    Ok(())
}

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn a_picker_of_one_marks_the_one_on_and_a_pick_closes_it() -> Result<(), Error> {
    let mut page = picker(false, true)?;
    page.click("labels")?;
    page.advance(0.3)?;
    assert_eq!(
        accessible(&page, "picker/list/row/bug").state.checked,
        None,
        "a row of one is no box"
    );
    page.press("down")?;
    page.press("enter")?;
    assert_eq!(picked(&page), ["picker pick"]);
    assert!(page.bounds("picker").is_none());
    page.click("labels")?;
    page.advance(0.3)?;
    page.click("picker/list/row/ui")?;
    assert_eq!(picked(&page), ["picker pick", "picker pick"]);
    Ok(())
}

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn a_picker_with_no_field_gives_its_list_the_keyboard_and_the_space_bar_chooses()
-> Result<(), Error> {
    let mut page = picker(true, false)?;
    page.click("labels")?;
    page.step()?;
    page.advance(0.3)?;
    assert!(page.bounds("picker/input").is_none(), "no field of its own");
    assert_eq!(keys_at(&page), "keys at picker/list in page");
    page.press("down")?;
    page.press("space")?;
    page.press("enter")?;
    assert_eq!(
        picked(&page),
        ["picker toggle on=true", "picker toggle on=false"]
    );
    Ok(())
}

/// The ground of the row chosen stands inside the card on every side, inside its border and the rows'
/// inset, its corners the card's less the border and the inset, so that it does not stand out of the
/// card's round corners.
#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn the_row_chosen_in_a_picker_stands_inside_the_round_corners_of_its_card() -> Result<(), Error> {
    let mut page = picker(false, false)?;
    page.click("labels")?;
    page.step()?;
    page.advance(0.3)?;
    let card = page.bounds("picker").expect("the card");
    let row = page.bounds("picker/list/row/bug").expect("the first row");
    assert!(row.y >= card.y + 5.0, "{row:?} in {card:?}");
    assert!(
        row.x >= card.x + 5.0 && row.x + row.w <= card.x + card.w - 5.0,
        "{row:?} in {card:?}"
    );
    let ground = page.list().items.iter().find_map(|item| match item {
        pencere_view::Paint::Quad(quad) if quad.rect == row && quad.fill.is_some() => Some(quad),
        _ => None,
    });
    assert_eq!(
        ground.expect("the ground of the row chosen").radii,
        [5.0; 4]
    );
    Ok(())
}

// --- Completions --------------------------------------------------------------------------------------

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn completions_stand_by_the_caret_and_take_their_keys_only_while_they_are_open() -> Result<(), Error>
{
    let mut page = open(
        r#"
S.items = {}
view = function(u)
    return pencere.div():size_full():gap(6)
        :child(u:button("show", { title = "Show" }))
        :child(pencere.editor("doc", {}):w_full():h(120))
        :child(u:completions("complete", { editor = "doc", items = S.items }))
end
on_action = function(act)
    if act.from == "show" then
        S.items = { { key = "print", title = "print" }, { key = "pairs", title = "pairs" }, { key = "pcall", title = "pcall" } }
    elseif act.from == "complete" then
        S.items = {}
    end
end
"#,
    )?;
    let keys_of = |page: &Headless| -> Vec<String> {
        page.outline()
            .commands
            .iter()
            .map(|command| command.title.clone())
            .collect()
    };
    assert!(
        keys_of(&page).is_empty(),
        "no keys of its own while there is nothing to complete"
    );
    page.click("show")?;
    page.focus_editor("doc")?;
    page.advance(0.3)?;
    assert!(page.says("pairs"));
    assert!(
        keys_of(&page)
            .iter()
            .any(|title| title == "Next completion")
    );
    page.press("down")?;
    assert!(accessible(&page, "complete/list/row/pairs").state.selected);
    page.press("enter")?;
    assert_eq!(log(&page).last().map(String::as_str), Some("complete pick"));
    assert!(!page.says("pairs"));
    assert!(keys_of(&page).is_empty());
    Ok(())
}

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn a_completion_the_pointer_rests_on_is_picked_with_one_click() -> Result<(), Error> {
    let mut page = open(
        r#"
S.items = {}
view = function(u)
    return pencere.div():size_full():gap(6)
        :child(u:button("show", { title = "Show" }))
        :child(pencere.editor("doc", {}):w_full():h(120))
        :child(u:completions("complete", { editor = "doc", items = S.items }))
        :child(pencere.text("picked " .. tostring(S.picked)):id("picked"))
end
on_action = function(act)
    if act.from == "show" then
        S.items = { { key = "print", title = "print" }, { key = "pairs", title = "pairs" }, { key = "pcall", title = "pcall" } }
    elseif act.from == "complete" then
        if act.kind == "pick" then
            S.picked = act.item.key
        end
        S.items = {}
    end
end
"#,
    )?;
    let picks = |page: &Headless| {
        log(page)
            .iter()
            .filter(|line| line.starts_with("complete pick"))
            .count()
    };
    let picked = |page: &Headless| page.words_in("picked").join("");
    // The first is chosen as the card comes: one click on it picks it.
    page.click("show")?;
    page.focus_editor("doc")?;
    page.advance(0.3)?;
    page.click("complete/list/row/print")?;
    assert_eq!(picks(&page), 1, "{:?}", log(&page));
    assert_eq!(picked(&page), "picked print");
    assert!(!page.says("pairs"));
    // The pointer that comes to one chooses it; the click then picks it.
    page.click("show")?;
    page.focus_editor("doc")?;
    page.advance(0.3)?;
    page.hover("complete/list/row/pcall")?;
    assert!(accessible(&page, "complete/list/row/pcall").state.selected);
    page.click("complete/list/row/pcall")?;
    assert_eq!(picks(&page), 2, "{:?}", log(&page));
    assert_eq!(picked(&page), "picked pcall");
    assert!(!page.says("pairs"));
    Ok(())
}

// --- Tree, split, status ------------------------------------------------------------------------------

const TREE: &str = r#"
S.kids = {
    src = { "src/a.lua", "src/lib", "src/z.lua" },
    ["src/lib"] = { "src/lib/x.lua", "src/lib/y.lua" },
}
S.state = { expanded = {}, cursor = nil }
view = function(u)
    return pencere.div():size_full()
        :child(u:tree("files", { roots = { "src" }, state = S.state, height = 24,
            children = function(key) return S.kids[key] end,
            item = function(key) return { title = string.match(key, "[^/]+$"), badge = key == "src/z.lua" and "M" or nil } end,
            key_map = S.vim and { j = "down", k = "up", h = "left", l = "right" } or nil }))
end
"#;

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn a_tree_opens_and_closes_folders_with_the_pointer_and_the_arrow_keys() -> Result<(), Error> {
    let mut page = open(TREE)?;
    assert!(page.says("src") && !page.says("a.lua"));
    assert_eq!(
        accessible(&page, "files/list/row/src").role,
        AccessibleRole::TreeItem
    );
    assert_eq!(
        accessible(&page, "files/list/row/src").state.expanded,
        Some(false)
    );
    page.click("files/chevron/src")?;
    assert_eq!(log(&page), ["files expand key=src open=true"]);
    assert!(page.says("a.lua") && page.says("lib"));
    assert_eq!(
        accessible(&page, "files/list/row/src").state.expanded,
        Some(true)
    );
    assert_eq!(
        accessible(&page, "files/list/row/src/a.lua").state.expanded,
        None
    );
    // A press on a file chooses it, a second opens it.
    page.click("files/list/row/src/a.lua")?;
    page.double_click("files/list/row/src/z.lua")?;
    assert!(
        log(&page).contains(&"files select how=pointer key=src/a.lua".to_string()),
        "{:?}",
        log(&page)
    );
    assert!(
        log(&page).contains(&"files open how=pointer key=src/z.lua".to_string()),
        "{:?}",
        log(&page)
    );
    // A press on a folder opens it.
    page.click("files/list/row/src/lib")?;
    assert!(page.says("x.lua"));
    page.press("left")?;
    assert_eq!(
        log(&page).last().map(String::as_str),
        Some("files expand key=src/lib open=false")
    );
    assert!(!page.says("x.lua"));
    page.press("left")?;
    assert_eq!(
        log(&page).last().map(String::as_str),
        Some("files select how=key key=src")
    );
    page.press("right")?;
    assert_eq!(
        log(&page).last().map(String::as_str),
        Some("files select how=key key=src/a.lua"),
        "right on an open folder goes into it"
    );
    Ok(())
}

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn a_tree_is_moved_with_the_keys_a_page_maps() -> Result<(), Error> {
    let mut page = open(&TREE.replace("S.state =", "S.vim = true\nS.state ="))?;
    page.click("files/list/row/src")?;
    assert!(page.says("a.lua") && !page.says("x.lua"));
    page.press("j")?;
    page.press("j")?;
    assert_eq!(
        log(&page).last().map(String::as_str),
        Some("files select how=key key=src/lib")
    );
    page.press("l")?;
    assert!(page.says("x.lua"));
    page.press("h")?;
    assert!(!page.says("x.lua"));
    page.press("k")?;
    assert_eq!(
        log(&page).last().map(String::as_str),
        Some("files select how=key key=src/a.lua")
    );
    Ok(())
}

const SPLIT: &str = r#"
S.side = { size = 240 }
S.drawer = false
view = function(u)
    S.side.drawer = S.drawer
    return pencere.div():size_full():gap(0)
        :child(u:button("toggle", { title = "Toggle" }))
        :child(pencere.div():grow(1):min_h(0):child(
            u:split("side", { state = S.side, min = 160, max = 400, narrow_below = S.narrow, label = "Sidebar width",
                side = S.edge,
                first = pencere.div():id("first"):size_full():child(pencere.text("Sidebar")),
                second = pencere.div():id("second"):size_full():child(pencere.text("Main")) })))
end
on_action = function(act)
    if act.from == "toggle" then
        S.drawer = not S.drawer
    elseif act.from == "side" and act.kind == "drawer" then
        S.drawer = act.open
    end
end
"#;

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn a_split_is_dragged_held_between_its_limits_and_sized_with_the_arrow_keys() -> Result<(), Error> {
    let mut page = open(SPLIT)?;
    assert_eq!(page.bounds("first").expect("pane").w, 240.0);
    let handle = accessible(&page, "side/handle").clone();
    assert_eq!(handle.role, AccessibleRole::Slider);
    assert_eq!(handle.words, "Sidebar width");
    assert_eq!(handle.state.value.as_deref(), Some("240 pt"));
    page.drag_between(
        pencere_view::Point::new(handle.rect.x + 3.0, 200.0),
        pencere_view::Point::new(handle.rect.x + 63.0, 200.0),
    )?;
    assert_eq!(page.bounds("first").expect("pane").w, 300.0);
    let said = log(&page);
    assert!(
        said.iter()
            .any(|line| line == "side resize final=false size=300"),
        "{said:?}"
    );
    assert_eq!(
        said.last().map(String::as_str),
        Some("side resize final=true size=300"),
        "let go, it says it is the last"
    );
    page.drag_between(
        pencere_view::Point::new(handle.rect.x + 63.0, 200.0),
        pencere_view::Point::new(handle.rect.x + 900.0, 200.0),
    )?;
    assert_eq!(
        page.bounds("first").expect("pane").w,
        400.0,
        "held at its limit"
    );
    let told = log(&page).len();
    page.click("side/handle")?;
    assert_eq!(
        log(&page).len(),
        told,
        "a press on the edge that does not move it says nothing"
    );
    page.press("left")?;
    assert_eq!(page.bounds("first").expect("pane").w, 384.0);
    assert_eq!(
        log(&page).last().map(String::as_str),
        Some("side resize final=true size=384")
    );
    Ok(())
}

/// Every reply to the pointer says its shape, and one that says none is the arrow: the shape a
/// component asks for is said at each move over it, at a press and a release there and at a turn of
/// the wheel, not only when the pointer comes onto it.
#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn the_shape_a_component_asks_for_is_said_at_each_input_of_the_pointer_over_it() -> Result<(), Error>
{
    use pencere_view::{Button, Cursor, Input, Mods, Point};
    let mut page = open(SPLIT)?;
    let handle = accessible(&page, "side/handle").rect;
    let at = |y: f32| Point::new(handle.x + handle.w / 2.0, y);
    for (step, y) in [180.0, 200.0, 220.0].into_iter().enumerate() {
        page.move_to(at(y))?;
        assert_eq!(page.cursor(), Some(Cursor::ResizeHorizontal), "move {step}");
    }
    page.pointer(Input::Press {
        at: at(220.0),
        button: Button::Left,
        mods: Mods::default(),
        count: 1,
    })?;
    assert_eq!(page.cursor(), Some(Cursor::ResizeHorizontal), "pressed");
    page.pointer(Input::Release {
        at: at(220.0),
        button: Button::Left,
        mods: Mods::default(),
    })?;
    assert_eq!(page.cursor(), Some(Cursor::ResizeHorizontal), "let go");
    page.wheel_at(at(220.0), 0.0, -1.0)?;
    assert_eq!(
        page.cursor(),
        Some(Cursor::ResizeHorizontal),
        "the wheel turned"
    );
    // Off it, the arrow.
    page.move_to(Point::new(handle.x + 120.0, 220.0))?;
    assert_eq!(page.cursor(), Some(Cursor::Arrow), "off the handle");
    Ok(())
}

/// Where no component asks for a shape, the one the page asks for stands, whether the page asked
/// before the library had the input or after: also at the move that takes the pointer off a
/// component that did ask.
#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn the_shape_the_page_asks_for_stands_at_the_move_off_a_component() -> Result<(), Error> {
    use pencere_view::{Cursor, Point};
    for asked in ["before", "after"] {
        let mut page = Headless::script(format!(
            r#"
local ui = require("@pencere/ui")
local u = ui.new()
local side = {{ size = 240 }}
local function hand(event)
    if event.type == "move" and event.x > 300 then
        pencere.cursor("pointer")
    end
end
return {{
    render = function(size, now, reduce_motion)
        u:begin(size, now, reduce_motion)
        return u:finish(pencere.div():size_full():child(u:split("side", {{
            state = side, min = 160, max = 400, label = "Sidebar width",
            first = pencere.div():size_full(), second = pencere.div():size_full() }})))
    end,
    handle = function(event)
        if "{asked}" == "before" then hand(event) end
        local frame = u:handle(event)
        if "{asked}" == "after" then hand(event) end
        return frame
    end,
}}
"#
        ))
        .size(800.0, 500.0)
        .open()?;
        let handle = accessible(&page, "side/handle").rect;
        page.move_to(Point::new(handle.x + handle.w / 2.0, 200.0))?;
        assert_eq!(page.cursor(), Some(Cursor::ResizeHorizontal), "{asked}");
        page.move_to(Point::new(400.0, 200.0))?;
        assert_eq!(page.cursor(), Some(Cursor::Pointer), "{asked}");
        page.move_to(Point::new(100.0, 200.0))?;
        assert_eq!(page.cursor(), Some(Cursor::Arrow), "{asked}");
    }
    Ok(())
}

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn a_split_that_is_narrow_gives_its_sized_pane_as_a_drawer_over_the_other() -> Result<(), Error> {
    let mut page = open(&SPLIT.replace("S.drawer = false", "S.drawer = false\nS.narrow = 1000"))?;
    assert!(page.says("Main") && !page.says("Sidebar"));
    assert!(page.bounds("side/handle").is_none());
    page.click("toggle")?;
    page.advance(0.3)?;
    assert!(page.says("Sidebar"));
    page.click("side/scrim")?;
    assert_eq!(
        log(&page).last().map(String::as_str),
        Some("side drawer open=false")
    );
    page.advance(0.3)?;
    assert!(!page.says("Sidebar"));
    page.click("toggle")?;
    page.advance(0.3)?;
    page.press("escape")?;
    assert_eq!(
        log(&page).last().map(String::as_str),
        Some("side drawer open=false")
    );
    Ok(())
}

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn a_split_sized_at_its_end_grows_the_other_way() -> Result<(), Error> {
    let mut page = open(&SPLIT.replace("S.drawer = false", "S.drawer = false\nS.edge = \"end\""))?;
    assert_eq!(page.bounds("second").expect("pane").w, 240.0);
    let handle = accessible(&page, "side/handle").clone();
    page.drag_between(
        pencere_view::Point::new(handle.rect.x + 3.0, 200.0),
        pencere_view::Point::new(handle.rect.x - 37.0, 200.0),
    )?;
    assert_eq!(page.bounds("second").expect("pane").w, 280.0);
    Ok(())
}

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn a_status_bar_answers_its_items_and_drops_the_least_important_where_it_is_narrow()
-> Result<(), Error> {
    let source = r#"
view = function(u)
    return u:status("status", {
        start = { { key = "branch", words = "main", icon = "dot", press = true, priority = 9 } },
        center = { { key = "saved", words = "Saved", priority = 1 } },
        finish = {
            { key = "pos", words = "Ln 12, Col 4", press = true, priority = 6, tip = "Go to line", keys = "ctrl+g" },
            { key = "lang", words = "Lua", priority = 3 },
            { key = "enc", words = "UTF-8 with a very long name", priority = 2 },
        },
    })
end
"#;
    let mut page = open(source)?;
    assert!(page.says("main") && page.says("Saved") && page.says("Lua"));
    page.click("status/item/pos")?;
    assert_eq!(log(&page), ["status press key=pos"]);
    assert_eq!(
        accessible(&page, "status/item/branch").role,
        AccessibleRole::Button
    );
    let narrow = Headless::script(page_of(source))
        .size(320.0, 200.0)
        .open()?;
    assert!(
        narrow.says("main") && narrow.says("Ln 12, Col 4"),
        "{:?}",
        narrow.words()
    );
    assert!(
        !narrow.says("Saved") && !narrow.says("UTF-8 with a very long name"),
        "{:?}",
        narrow.words()
    );
    Ok(())
}

/// A measure whose letters are twice as wide as the library's guess of them: what a bar guessed it had
/// room for, it has not.
struct Wide;

impl Measure for Wide {
    fn measure(&mut self, _: &Font, text: &str) -> Metrics {
        #[allow(clippy::cast_precision_loss)]
        let width = text.chars().count() as f32 * 14.0;
        Metrics {
            width,
            height: 16.0,
            ascent: 12.0,
        }
    }
}

const STATUS_GROUPS: &str = r#"
view = function(u)
    return u:status("status", {
        start = { { key = "branch", words = "main", priority = 9 } },
        finish = {
            { key = "pos", words = "Ln 12, Col 4", priority = 6, group = "cursor" },
            { key = "sel", words = "3 selected", priority = 1, group = "cursor" },
            { key = "lang", words = "Lua", priority = 3 },
        },
    })
end
"#;

/// The bar does not guess a text's width and keep to it: where the words come out wider than the guess,
/// the bar is laid out again once it has measured them, and what does not fit goes.
#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn a_status_bar_is_laid_out_again_once_it_has_measured_its_items() -> Result<(), Error> {
    let page = Headless::script(page_of(
        r#"
view = function(u)
    return u:status("status", {
        start = { { key = "branch", words = "main", priority = 9 } },
        center = { { key = "saved", words = "Saved", priority = 1 } },
        finish = {
            { key = "pos", words = "Ln 12, Col 4", priority = 6 },
            { key = "lang", words = "Lua", priority = 3 },
        },
    })
end
"#,
    ))
    .size(400.0, 200.0)
    .measure(Wide)
    .open()?;
    // The guess puts the four in 400 points; measured, they are 424 and the one of the least priority goes.
    assert!(
        page.says("main") && page.says("Ln 12, Col 4") && page.says("Lua"),
        "{:?}",
        page.words()
    );
    assert!(!page.says("Saved"), "{:?}", page.words());
    let bar = bounds_of(&page, "status");
    let last = bounds_of(&page, "status/item/lang");
    assert!(last.right() <= bar.right(), "{bar:?} {last:?}");
    Ok(())
}

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn a_status_bar_measures_the_items_whose_icon_is_an_element_made_anew_by_each_render()
-> Result<(), Error> {
    let page = Headless::script(page_of(
        r#"
view = function(u)
    local function mark()
        return pencere.div():size(14, 14)
    end
    return u:status("status", {
        start = { { key = "branch", words = "main", icon = mark(), priority = 9 } },
        center = { { key = "saved", words = "Saved", icon = mark(), priority = 1 } },
        finish = {
            { key = "pos", words = "Ln 12, Col 4", icon = mark(), priority = 6 },
            { key = "lang", words = "Lua", icon = mark(), priority = 3 },
        },
    })
end
"#,
    ))
    .size(340.0, 200.0)
    .measure(Wide)
    .open()?;
    // The guess puts the four in the 324 points of the bar; measured, they are 500 and two of the least priority go: the
    // bar goes by what it measured, not by the guess again at each render (an element is not the same
    // from one render to the next).
    assert!(
        page.says("main") && page.says("Ln 12, Col 4"),
        "{:?}",
        page.words()
    );
    assert!(
        !page.says("Saved") && !page.says("Lua"),
        "{:?}",
        page.words()
    );
    Ok(())
}

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn a_status_bar_measures_an_item_again_when_what_it_says_changes() -> Result<(), Error> {
    let mut page = Headless::script(page_of(
        r#"
S.words = "Ln 1"
view = function(u)
    return pencere.div():size_full()
        :child(u:button("grow", { title = "Grow" }))
        :child(u:status("status", {
            start = { { key = "pos", words = S.words, priority = 6 } },
            finish = { { key = "lang", words = "Lua", priority = 3 } },
        }))
end
on_action = function(act)
    if act.from == "grow" then
        S.words = string.rep("x", 24)
    end
end
"#,
    ))
    .size(400.0, 200.0)
    .measure(Wide)
    .open()?;
    assert!(page.says("Ln 1") && page.says("Lua"), "{:?}", page.words());
    page.click("grow")?;
    page.advance(0.2)?;
    // What it says is 352 points now, and the two are too many for 400: the one of the less priority goes.
    assert!(page.says(&"x".repeat(24)), "{:?}", page.words());
    assert!(!page.says("Lua"), "{:?}", page.words());
    Ok(())
}

/// An item that says it `shrink`s is cut short, thinning out at its end, where it does not fit, and is
/// kept where another item would have gone.
#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn an_item_of_a_status_bar_that_shrinks_is_cut_short_and_not_dropped() -> Result<(), Error> {
    let source = |shrink: &str| {
        page_of(&format!(
            r#"
view = function(u)
    return u:status("status", {{
        start = {{ {{ key = "branch", words = "feature/a-long-branch-name-that-is-long", priority = 2{shrink} }} }},
        finish = {{ {{ key = "pos", words = "Ln 12, Col 4", priority = 6 }} }},
    }})
end
"#
        ))
    };
    let narrow = |shrink: &str| -> Result<Headless, Error> {
        Headless::script(source(shrink)).size(220.0, 200.0).open()
    };
    // Without `shrink` the least important item goes, as it always did.
    let page = narrow("")?;
    assert!(!page.says("feature/a-long-branch-name-that-is-long"));
    let page = narrow(", shrink = true")?;
    assert!(page.says("Ln 12, Col 4"), "{:?}", page.words());
    let bar = bounds_of(&page, "status");
    let branch = bounds_of(&page, "status/item/branch");
    let pos = bounds_of(&page, "status/item/pos");
    // 38 letters of 7 points and the padding come to 282: it is cut to what the bar has left.
    assert!(branch.w < 200.0 && branch.w > 20.0, "{branch:?}");
    assert!(branch.right() <= pos.x + 0.5, "{branch:?} {pos:?}");
    assert!(pos.right() <= bar.right(), "{bar:?} {pos:?}");
    // Its words are whole, thin out at the end of it and are not cut with a mark.
    let run = page
        .list()
        .items
        .iter()
        .find_map(|item| match item {
            Paint::Text(run) if run.text == "feature/a-long-branch-name-that-is-long" => {
                Some(run.clone())
            }
            _ => None,
        })
        .expect("the words of the branch, whole");
    assert!(
        run.clip.fade.is_some_and(|fade| fade.widths[2] > 0.0),
        "{:?}",
        run.clip
    );
    Ok(())
}

/// The items of one `group` go together: where one of them is the next to go, all of them are.
#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn the_items_of_one_group_of_a_status_bar_go_together() -> Result<(), Error> {
    let wide = Headless::script(page_of(STATUS_GROUPS))
        .size(400.0, 200.0)
        .open()?;
    assert!(
        wide.says("Ln 12, Col 4") && wide.says("3 selected") && wide.says("Lua"),
        "{:?}",
        wide.words()
    );
    // 280 points have no room for the item of the least priority; the other of its group goes with it
    // (alone it would have stayed: it is above `Lua`'s priority), and `Lua` stays.
    let narrow = Headless::script(page_of(STATUS_GROUPS))
        .size(280.0, 200.0)
        .open()?;
    assert!(!narrow.says("3 selected"), "{:?}", narrow.words());
    assert!(!narrow.says("Ln 12, Col 4"), "{:?}", narrow.words());
    assert!(
        narrow.says("Lua") && narrow.says("main"),
        "{:?}",
        narrow.words()
    );
    Ok(())
}

// --- The find bar and the grid ------------------------------------------------------------------------

const FIND: &str = r#"
S.find = nil
S.open = false
view = function(u)
    local root = pencere.div():size_full():gap(0)
        :child(u:button("open", { title = "Find" }))
    if S.open then
        root:child(u:find_bar("find", { editor = "doc", state = S.find, read_only = S.read_only }))
    end
    return root:child(pencere.editor("doc", {}):w_full():h(160):id("doc"))
end
on_action = function(act, u)
    if act.from == "open" then
        S.open = true
        S.find = S.find or { query = "", replacement = "" }
        S.find.query = "foo"
        return u:focus("find/query")
    elseif act.from == "find" and act.kind == "close" then
        S.open = false
    end
end
"#;

fn opened_find(source: &str) -> Result<Headless, Error> {
    let mut page = open(source)?;
    page.focus_editor("doc")?;
    page.insert_text("foo bar Foo\nfoo baz foofoo\n")?;
    page.click("open")?;
    page.step()?;
    page.advance(0.3)?;
    Ok(page)
}

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn a_find_bar_drives_the_editor_and_says_how_many_it_found() -> Result<(), Error> {
    let mut page = opened_find(FIND)?;
    assert_eq!(
        page.focus(),
        Focus::Field(pencere_view::Id::named("find/query/field"))
    );
    assert_eq!(
        page.field("find/query/field"),
        Some("foo"),
        "what the page seeds it with"
    );
    assert!(said(&page, "1 / 5"), "{:?}", page.words());
    page.press("enter")?;
    assert!(said(&page, "2 / 5"), "{:?}", page.words());
    page.press("shift+enter")?;
    assert!(said(&page, "1 / 5"));
    page.click("find/case")?;
    assert!(said(&page, "/ 4"), "{:?}", page.words());
    assert_eq!(accessible(&page, "find/case").state.checked, Some(true));
    page.click("find/regex")?;
    page.click("find/query/field")?;
    page.type_text("(")?;
    page.advance(0.3)?;
    assert!(said(&page, "Invalid pattern"), "{:?}", page.words());
    Ok(())
}

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn a_find_bar_replaces_and_stops_the_search_when_it_closes() -> Result<(), Error> {
    let mut page = opened_find(FIND)?;
    page.click("find/replacing")?;
    page.click("find/replace/field")?;
    page.type_text("qux")?;
    page.click("find/replace_one")?;
    assert!(
        page.editor_text("doc").unwrap().starts_with("qux bar Foo"),
        "{:?}",
        page.editor_text("doc")
    );
    page.click("find/replace_all")?;
    assert_eq!(
        page.editor_text("doc").unwrap(),
        "qux bar qux\nqux baz quxqux\n"
    );
    page.click("find/query/field")?;
    page.press("escape")?;
    page.step()?;
    assert!(log(&page).iter().any(|line| line == "find close"));
    assert!(page.bounds("find").is_none());
    Ok(())
}

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn a_find_bar_of_a_read_only_editor_does_not_replace() -> Result<(), Error> {
    let mut page =
        opened_find(&FIND.replace("S.open = false", "S.open = false\nS.read_only = true"))?;
    page.click("find/replacing")?;
    assert!(accessible(&page, "find/replace_one").state.disabled);
    assert!(accessible(&page, "find/replace_all").state.disabled);
    Ok(())
}

const GRID: &str = r#"
S.rows = {}
for row = 1, (S.loaded or 300) do
    S.rows[row] = { id = row, name = "name " .. row, qty = row * 7 }
end
S.state = { cursor = nil, widths = {}, sort = nil }
view = function(u)
    local columns = {
        { key = "id", title = "id", type = "int", align = "end" },
        { key = "name", title = "name", type = "text" },
        { key = "qty", title = "qty", type = "int", align = "end" },
    }
    for index = 1, (S.wide or 0) do
        table.insert(columns, { key = "c" .. index, title = "column " .. index })
    end
    return pencere.div():size_full():child(u:grid("g", { columns = columns, count = S.count or 300, state = S.state,
        numbers = S.numbers, select = S.select,
        cell = function(row, column)
            local values = S.rows[row]
            if values == nil then return nil end
            return values[column.key] ~= nil and tostring(values[column.key]) or ("v" .. row)
        end }))
end
on_action = function(act)
    if act.kind == "sort" then
        S.state.sort = { column = act.column, descending = false }
    end
end
"#;

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn a_grid_builds_the_rows_in_view_and_chooses_a_cell_with_the_pointer_and_the_keys()
-> Result<(), Error> {
    let mut page = open(GRID)?;
    assert!(said(&page, "name 1") && said(&page, "int"));
    assert!(
        page.bounds("g/row/250").is_none(),
        "a long grid builds the rows near what is in view"
    );
    let row = page.bounds("g/row/3").expect("a row");
    let id = page.bounds("g/head/id").expect("a column's head");
    assert!(row.x <= id.x, "the rows and the header start together");
    page.click_in("g/row/3", 160.0, 5.0)?;
    assert_eq!(log(&page), ["g select column=2 row=3"]);
    page.right_click("g/row/5")?;
    assert!(
        log(&page).last().unwrap().starts_with("g context column="),
        "{:?}",
        log(&page).last()
    );
    page.double_click("g/row/4")?;
    assert!(
        log(&page).iter().any(|line| line.starts_with("g open")),
        "{:?}",
        log(&page)
    );
    page.press("tab")?;
    page.press("down")?;
    page.press("right")?;
    let last = log(&page).last().cloned().unwrap();
    assert!(last.starts_with("g select column=3 row="), "{last}");
    page.press("home")?;
    assert!(log(&page).last().unwrap().contains("column=1"));
    page.press("page_down")?;
    page.settle()?;
    let after = log(&page).last().cloned().unwrap();
    assert!(after.starts_with("g select column=1 row="), "{after}");
    Ok(())
}

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn a_grid_that_chooses_rows_goes_from_row_to_row_and_leaves_left_and_right_to_the_page()
-> Result<(), Error> {
    let mut page = open(&GRID.replace("S.rows = {}", "S.select = \"row\"\nS.rows = {}"))?;
    page.click_in("g/row/3", 160.0, 5.0)?;
    assert_eq!(log(&page), ["g select column=2 row=3"]);
    page.press("right")?;
    page.press("left")?;
    assert_eq!(
        log(&page).len(),
        1,
        "left and right choose nothing: {:?}",
        log(&page)
    );
    page.press("down")?;
    assert_eq!(
        log(&page).last().map(String::as_str),
        Some("g select column=2 row=4")
    );
    page.press("end")?;
    page.settle()?;
    assert_eq!(
        log(&page).last().map(String::as_str),
        Some("g select column=2 row=300")
    );
    page.press("home")?;
    page.settle()?;
    assert_eq!(
        log(&page).last().map(String::as_str),
        Some("g select column=2 row=1")
    );
    Ok(())
}

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn a_grid_row_is_read_by_the_words_of_its_cells_and_the_controls_in_it_apart() -> Result<(), Error>
{
    // A row with words only is said by them (its number first), not by "Row 3".
    let mut page = open(GRID)?;
    let row = accessible(&page, "g/row/3");
    assert_eq!(row.role, pencere_view::AccessibleRole::Row);
    assert_eq!(row.state.rowindex, Some(3));
    assert_eq!(row.words, "3 3 name 3 21");
    assert!(!row.state.selected);
    page.click_in("g/row/3", 40.0, 5.0)?;
    assert!(accessible(&page, "g/row/3").state.selected);
    assert!(!accessible(&page, "g/row/4").state.selected);

    // A row that holds a mark and a fold button is said by the words that are in neither, and
    // each of the two is read apart, with its state.
    let controls = GRID.replace(
        "return values[column.key] ~= nil and tostring(values[column.key]) or (\"v\" .. row)",
        "if column.key == \"id\" then
                return pencere.div():id(\"mark/\" .. row):press(\"mark/\" .. row):role(\"checkbox\")
                    :checked(row == 2):label(\"Marked\"):size(12, 12)
            elseif column.key == \"qty\" then
                return pencere.div():id(\"fold/\" .. row):press(\"fold/\" .. row):role(\"button\")
                    :expanded(false):label(\"Fold\"):size(12, 12)
            end
            return tostring(values[column.key])",
    );
    let page = open(&controls)?;
    assert_eq!(accessible(&page, "g/row/3").words, "3 name 3");
    let mark = accessible(&page, "mark/2");
    assert_eq!(mark.role, pencere_view::AccessibleRole::Checkbox);
    assert_eq!(
        (mark.words.as_str(), mark.state.checked),
        ("Marked", Some(true))
    );
    assert_eq!(accessible(&page, "mark/3").state.checked, Some(false));
    let fold = accessible(&page, "fold/3");
    assert_eq!(
        (fold.words.as_str(), fold.state.expanded),
        ("Fold", Some(false))
    );

    // A name the page gives a row wins.
    let named = open(&GRID.replace(
        "numbers = S.numbers,",
        "numbers = S.numbers, row_label = function(row) return \"Item \" .. row end,",
    ))?;
    assert_eq!(accessible(&named, "g/row/3").words, "Item 3");
    Ok(())
}

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn a_grid_without_numbers_puts_each_head_over_its_column() -> Result<(), Error> {
    let page = open(&GRID.replace("S.rows = {}", "S.numbers = false\nS.rows = {}"))?;
    let row = page.bounds("g/row/3").expect("a row");
    let id = page.bounds("g/head/id").expect("a column's head");
    let name = page.bounds("g/head/name").expect("a column's head");
    assert_eq!(
        id.x, row.x,
        "the first head starts where the first cell does"
    );
    assert_eq!(
        name.x - id.x,
        id.w,
        "each head starts where the one before it ends"
    );
    Ok(())
}

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn a_grid_sorts_by_a_press_on_a_head_and_sizes_a_column_by_its_edge() -> Result<(), Error> {
    let mut page = open(GRID)?;
    page.click("g/head/name")?;
    assert_eq!(log(&page), ["g sort column=name"]);
    let head = accessible(&page, "g/head/name");
    assert_eq!(head.role, pencere_view::AccessibleRole::ColumnHeader);
    assert_eq!(head.words, "name");
    assert_eq!(head.state.sort, Some(pencere_view::Sort::Ascending));
    let before = page.bounds("g/head/qty").expect("head").x;
    let edge = page.bounds("g/edge/id").expect("an edge");
    page.drag_between(
        pencere_view::Point::new(edge.x + 3.0, edge.y + 8.0),
        pencere_view::Point::new(edge.x + 53.0, edge.y + 8.0),
    )?;
    let after = page.bounds("g/head/qty").expect("head").x;
    assert_eq!(after - before, 50.0, "the columns after it move over");
    assert!(
        log(&page)
            .iter()
            .any(|line| line.starts_with("g resize column=id final=false width=")),
        "{:?}",
        log(&page)
    );
    assert!(
        log(&page)
            .last()
            .unwrap()
            .starts_with("g resize column=id final=true width="),
        "{:?}",
        log(&page).last()
    );
    let told = log(&page).len();
    page.click("g/edge/id")?;
    assert_eq!(
        log(&page).len(),
        told,
        "a press on the edge that does not move it says nothing"
    );
    Ok(())
}

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn a_grid_asks_for_the_rows_it_has_not_read_and_builds_the_columns_as_it_goes_across()
-> Result<(), Error> {
    let mut lazy =
        open(&GRID.replace("S.rows = {}", "S.loaded = 40\nS.count = 4000\nS.rows = {}"))?;
    lazy.scroll_to("g/body", 6000.0)?;
    let asked = log(&lazy)
        .into_iter()
        .find(|line| line.starts_with("g need"))
        .expect("a need");
    assert!(
        asked.contains("first=") && asked.contains("last="),
        "{asked}"
    );
    let mut wide = open(&GRID.replace("S.rows = {}", "S.wide = 40\nS.rows = {}"))?;
    assert!(wide.bounds("g/head/c1").is_some());
    assert!(
        wide.bounds("g/head/c40").is_none(),
        "only the columns near what is in view"
    );
    wide.wheel("g", 6000.0, 0.0)?;
    wide.settle()?;
    assert!(
        wide.bounds("g/head/c40").is_some(),
        "{:?}",
        wide.bounds("g/head/c1")
    );
    // What a frame costs is the cells it makes, a row made at each of the columns made, and the
    // wall clock of the machine is no measure of it: the columns made are a view of them each way
    // of what is in view, however many the grid has.
    let made = (1..=40)
        .filter(|column| wide.bounds(&format!("g/head/c{column}")).is_some())
        .count();
    assert!(
        (10..=30).contains(&made),
        "{made} columns made with an 800 point view and columns 100 points wide"
    );
    Ok(())
}

/// A page whose editor opens the library's editor menu on a right press and on the command that asks
/// for it at the caret; `%OPTIONS%` is the editor's options besides the gesture, `%MENU%` the menu's.
fn editor_menu_page(options: &str, menu: &str) -> String {
    r#"
S.text = "alpha beta\ngamma delta"
local cmds = ui.commands({ ui.EDITOR_MENU_COMMAND })
view = function(u)
    return pencere.editor("code", { gutter = false, %OPTIONS% gestures = { ["right+press"] = "context" } }):grow(1)
end
finish = function(u, root)
    cmds:write(u, root)
end
on_event = function(event, u)
    if event.type == "editor_ready" then
        pencere.tell_editor("code", { { load = S.text } })
        return false
    elseif event.type == "press" and event.button == "right" and event.place then
        return u:editor_menu("code-menu", { editor = event.place.editor, at = { x = event.x, y = event.y }, %MENU% })
    end
end
on_action = function(act, u)
    if act.from == "commands" and act.id == "editor_menu" then
        return u:editor_menu("code-menu", { editor = "code", %MENU% })
    elseif act.from == "code-menu" then
        return u:editor_menu_pick(act)
    end
end
"#
    .replace("%OPTIONS%", options)
    .replace("%MENU%", menu)
}

fn right_press_in(page: &mut Headless, editor: &str) -> Result<(), Error> {
    let room = page.bounds(editor).expect("the editor");
    let at = pencere_view::Point::new(room.x + 6.0, room.y + 6.0);
    page.pointer(pencere_view::Input::Press {
        at,
        button: pencere_view::Button::Right,
        mods: pencere_view::Mods::default(),
        count: 1,
    })?;
    page.pointer(pencere_view::Input::Release {
        at,
        button: pencere_view::Button::Right,
        mods: Mods::default(),
    })
}

fn menu_titles(page: &Headless) -> Vec<String> {
    use pencere_view::MenuEntry;
    page.menu()
        .expect("a menu")
        .entries
        .iter()
        .map(|entry| match entry {
            MenuEntry::Item { title, enabled, .. } | MenuEntry::Paste { title, enabled, .. } => {
                format!("{title}{}", if *enabled { "" } else { " (off)" })
            }
            MenuEntry::Separator => "-".to_owned(),
        })
        .collect()
}

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn an_editors_menu_has_the_standard_lines_with_the_editors_keys_and_the_pages_own_around_them()
-> Result<(), Error> {
    use pencere_view::MenuEntry;
    let mut page = open(&editor_menu_page(
        "",
        r#"before = { { key = "definition", title = "Go to Definition", keys = "f12" } },
            after = { { key = "palette", title = "Command Palette" } }"#,
    ))?;
    right_press_in(&mut page, "code")?;
    assert_eq!(
        menu_titles(&page),
        [
            "Go to Definition",
            "-",
            "Cut",
            "Copy",
            "Paste",
            "-",
            "Select All",
            "-",
            "Toggle Line Comment",
            "Select All Occurrences",
            "-",
            "Command Palette"
        ]
    );
    // The keys are the editor's now, written as a command's are: ⌘ and a letter, not the word Enter.
    // The host's line of a paste has none: no key picks it.
    let keys: Vec<Option<String>> = page
        .menu()
        .expect("a menu")
        .entries
        .iter()
        .filter_map(|entry| match entry {
            MenuEntry::Item { title, keys, .. } => {
                Some((title.clone(), keys.as_ref().map(|k| format!("{k:?}"))))
            }
            MenuEntry::Paste { .. } | MenuEntry::Separator => None,
        })
        .filter(|(title, _)| ["Cut", "Copy", "Select All"].contains(&title.as_str()))
        .map(|(_, keys)| keys)
        .collect();
    assert_eq!(keys.len(), 3);
    assert!(keys.iter().all(Option::is_some), "{keys:?}");
    // Paste is the host's line; the rest are the page's.
    assert!(matches!(
        page.menu().expect("a menu").entries[4],
        MenuEntry::Paste { enabled: true, .. }
    ));
    // The page's own line comes back to the page, and the helper has nothing to ask for it.
    page.pick_titled("Go to Definition")?;
    assert_eq!(log(&page), ["code-menu menu editor=code entry=definition"]);
    Ok(())
}

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn a_line_of_the_menu_asks_the_editor_and_paste_is_the_hosts_with_its_pasteboard()
-> Result<(), Error> {
    let mut page = open(&editor_menu_page("", ""))?;
    page.select("code", 0, 5)?;
    right_press_in(&mut page, "code")?;
    page.pick_titled("Copy")?;
    assert_eq!(page.pasteboard(), Some("alpha"));
    right_press_in(&mut page, "code")?;
    page.pick_titled("Select All Occurrences")?;
    right_press_in(&mut page, "code")?;
    page.pick_titled("Select All")?;
    assert_eq!(
        page.editor("code").map(|b| b.ranges().to_vec()),
        Some(vec![pencere_view::edit::Range::new(0, 22)])
    );
    right_press_in(&mut page, "code")?;
    page.pick_titled("Cut")?;
    assert_eq!(page.editor("code").map(|b| b.text()), Some(String::new()));
    assert_eq!(page.pasteboard(), Some("alpha beta\ngamma delta"));
    // Paste: the host reads its pasteboard, and the text goes in as the paste key's does.
    right_press_in(&mut page, "code")?;
    page.pick_titled("Paste")?;
    assert_eq!(
        page.editor("code").map(|b| b.text()),
        Some("alpha beta\ngamma delta".to_owned())
    );
    right_press_in(&mut page, "code")?;
    page.pick_titled("Toggle Line Comment")?;
    Ok(())
}

/// The command that asks for the editor's menu at the caret (Shift F10) is a key's, and a key is not
/// the person's word to read the pasteboard: the menu has the Paste line, off, so that the lines
/// after it keep their places. The right press the page asked its editor for is, and its line pastes.
#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn the_editors_menu_a_key_asks_for_has_no_paste_to_pick_and_the_one_a_right_press_opens_has()
-> Result<(), Error> {
    let mut page = open(&editor_menu_page("", ""))?;
    page.select("code", 0, 5)?;
    right_press_in(&mut page, "code")?;
    page.pick_titled("Copy")?;
    assert_eq!(page.pasteboard(), Some("alpha"));
    page.select("code", 0, 0)?;
    page.focus_editor("code")?;
    page.press("shift+f10")?;
    let shown = menu_titles(&page);
    assert!(shown.contains(&"Paste (off)".to_owned()), "{shown:?}");
    assert!(
        matches!(page.pick_titled("Paste"), Err(Error::NoEntry(_))),
        "the menu a key asked for pastes"
    );
    assert_eq!(
        page.editor("code").map(|b| b.text()),
        Some("alpha beta\ngamma delta".to_owned())
    );
    // The lines after Paste are still the ones the person sees: Select All is picked as itself.
    page.pick_titled("Select All")?;
    assert_eq!(
        page.editor("code").map(|b| b.ranges().to_vec()),
        Some(vec![pencere_view::edit::Range::new(0, 22)])
    );
    right_press_in(&mut page, "code")?;
    assert!(menu_titles(&page).contains(&"Paste".to_owned()));
    page.press("escape")?;
    // A Mac's ⌃ with the main button in the editor is the right button the page is told (the drive
    // turns it into one before the page hears it), so it is a context press as well.
    let room = page.bounds("code").expect("the editor");
    let at = pencere_view::Point::new(room.x + 6.0, room.y + 6.0);
    page.pointer(pencere_view::Input::Press {
        at,
        button: pencere_view::Button::Left,
        mods: pencere_view::Mods {
            control: true,
            ..pencere_view::Mods::default()
        },
        count: 1,
    })?;
    assert!(
        menu_titles(&page).contains(&"Paste".to_owned()),
        "{:?}",
        menu_titles(&page)
    );
    Ok(())
}

/// The editor a line of the menu asks is the editor of the menu the person was shown, not of the last
/// menu the page asked for under the same name.
#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn a_line_of_an_editors_menu_asks_the_editor_it_was_shown_for_when_another_was_asked_under_its_name()
-> Result<(), Error> {
    let mut page = open(
        r#"
view = function(u)
    return pencere.div():row():size_full()
        :child(pencere.editor("one", { gutter = false, gestures = { ["right+press"] = "context" } }):grow(1))
        :child(pencere.editor("two", { gutter = false, gestures = { ["right+press"] = "context" } }):grow(1))
end
on_event = function(event, u)
    if event.type == "editor_ready" then
        pencere.tell_editor(event.editor, { { load = event.editor == "one" and "alpha" or "beta" } })
        return false
    elseif event.type == "press" and event.button == "right" and event.place then
        pencere.time.after(1, function()
            return u:editor_menu("shared", { editor = "two", at = { x = 5, y = 5 } })
        end)
        return u:editor_menu("shared", { editor = event.place.editor, at = { x = event.x, y = event.y } })
    end
end
on_action = function(act, u)
    if act.from == "shared" then
        return u:editor_menu_pick(act)
    end
end
"#,
    )?;
    page.select("one", 0, 5)?;
    right_press_in(&mut page, "one")?;
    page.advance(2.0)?;
    page.pick_titled("Copy")?;
    assert_eq!(page.pasteboard(), Some("alpha"));
    Ok(())
}

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn a_read_only_editors_menu_greys_what_changes_the_text_and_not_what_the_keys_leave_on()
-> Result<(), Error> {
    let mut page = open(&editor_menu_page("read_only = true,", "read_only = true"))?;
    right_press_in(&mut page, "code")?;
    let titles = menu_titles(&page);
    assert!(titles.contains(&"Cut (off)".to_owned()), "{titles:?}");
    assert!(titles.contains(&"Paste (off)".to_owned()), "{titles:?}");
    assert!(
        titles.contains(&"Toggle Line Comment (off)".to_owned()),
        "{titles:?}"
    );
    // Nothing is greyed for an empty selection: the keys copy and cut the caret's line.
    assert!(titles.contains(&"Copy".to_owned()), "{titles:?}");
    assert!(titles.contains(&"Select All".to_owned()), "{titles:?}");
    Ok(())
}

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn the_keys_an_editors_menu_shows_are_those_the_page_left_it_and_the_keyboard_opens_it_at_the_caret()
-> Result<(), Error> {
    let mut page = open(&editor_menu_page(
        r#"keymap = { ["mod+shift+c"] = "copy", ["mod+c"] = false, ["mod+k mod+c"] = "toggle_comment" },"#,
        "",
    ))?;
    page.focus_editor("code")?;
    page.press("shift+f10")?;
    let menu = page.menu().expect("a menu at the caret");
    assert!(menu.at.x.is_finite() && menu.at.y > 0.0, "{:?}", menu.at);
    let copy = menu
        .entries
        .iter()
        .find_map(|entry| match entry {
            pencere_view::MenuEntry::Item { title, keys, .. } if title == "Copy" => *keys,
            _ => None,
        })
        .expect("Copy has keys");
    assert_eq!(
        copy,
        pencere_view::Shortcut::parse("cmd+shift+c").expect("keys")
    );
    Ok(())
}

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn a_page_cannot_name_a_line_of_its_own_as_one_of_the_menus() -> Result<(), Error> {
    let mut page = open(
        r#"
view = function(u)
    return u:button("more", { title = "More" })
end
on_action = function(act, u)
    return u:editor_menu("m", { editor = "code", at = { x = 1, y = 1 }, before = { { key = "copy", title = "Mine" } } })
end
"#,
    )?;
    match page.click("more") {
        Err(Error::Ended(Fault::Failed(why))) => {
            assert!(
                why.contains("copy") && why.contains("the menu's own"),
                "{why}"
            );
        }
        other => panic!("expected the page to fail, it is {other:?}"),
    }
    Ok(())
}

// --- What a screen reader is told of a component, whole -----------------------------------------------
//
// A golden reading: the whole of what a component says to a screen reader and to an agent, item by item,
// set against the text it is expected to be, which is a file of `src/goldens/` (`golden_tests`). The
// parts' own tests look at one item each; what they miss is an item that is gone, twice there, or
// nameless, which is only seen in the whole. A change of what is read is a change of those files, in
// the diff, where it is reviewed; `PENCERE_BLESS=1` writes them again.

/// What a screen reader is told of the page, a line for each item: its role, its words and its state.
/// The page's own lines (where the keyboard is, what the log says), which every test page has, are
/// left out.
fn reading_of(page: &Headless) -> Vec<String> {
    let logged = log(page);
    page.outline()
        .accessible
        .iter()
        .filter(|item| !item.words.starts_with("keys at ") && !logged.contains(&item.words))
        .map(|item| {
            let mut line = format!("{:?} {:?}", item.role, item.words);
            let state = &item.state;
            let flags = [
                state.selected.then(|| "selected".to_owned()),
                state
                    .checked
                    .map(|on| if on { "checked" } else { "unchecked" }.to_owned()),
                state
                    .expanded
                    .map(|on| if on { "expanded" } else { "collapsed" }.to_owned()),
                state.disabled.then(|| "disabled".to_owned()),
                state.value.as_ref().map(|value| format!("value {value}")),
            ];
            for flag in flags.into_iter().flatten() {
                line.push_str(&format!(" [{flag}]"));
            }
            line
        })
        .collect()
}

/// Sets what the page says of itself, whole, against the golden `name`: what a screen reader is told,
/// item by item, and what an agent reads, line by line. The page's own lines (where the keyboard is,
/// what the log says) are left out of both.
fn golden(name: &str, page: &mut Headless) {
    let logged = log(page);
    let agent = page.reading().text();
    let mut text = String::from("== screen reader\n");
    for line in reading_of(page) {
        text.push_str(&line);
        text.push('\n');
    }
    text.push_str("== agent\n");
    for line in agent.lines() {
        let own = line.contains("\"keys at ")
            || logged
                .iter()
                .any(|entry| line.contains(&format!("\"{entry}\"")));
        if !own {
            text.push_str(line);
            text.push('\n');
        }
    }
    // The host holds a menu the page asked for, and tells its lines.
    if page.menu().is_some() {
        text.push_str("== menu\n");
        for title in menu_titles(page) {
            text.push_str(&format!("{title}\n"));
        }
    }
    crate::golden_tests::check(name, &text);
}

/// A grid of three rows of words, with widths, a sort and the cursor on a cell, for a golden reading.
const GRID_READ: &str = r#"
S.state = { cursor = { row = 2, column = 2 }, widths = {}, sort = { column = "name", descending = false } }
view = function(u)
    local columns = {
        { key = "id", title = "id", type = "int", align = "end", width = 60 },
        { key = "name", title = "name", width = 100 },
        { key = "qty", title = "qty", width = 70 },
    }
    return pencere.div():size_full():child(u:grid("g", { columns = columns, count = 3, state = S.state,
        numbers = S.numbers,
        cell = function(row, column)
            if S.loading then return nil end
            return ({ id = row, name = "name " .. row, qty = row * 7 })[column.key]
        end }))
end
"#;

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn a_grid_row_is_named_by_the_text_its_cells_show_and_not_by_the_data_behind_them()
-> Result<(), Error> {
    // The page's `cell` gives what is shown ("101.0%", "110 MiB"); the raw data is never the name.
    let page = open(
        r#"
S.state = { cursor = nil, widths = {}, sort = nil }
S.data = { { name = "bateri", cpu = 101.0, mem = 115343360 }, { name = "toppen", cpu = 0.5, mem = 2048 } }
view = function(u)
    local columns = {
        { key = "name", title = "name", width = 80 },
        { key = "cpu", title = "cpu", width = 70 },
        { key = "mem", title = "mem", width = 90 },
        { key = "rows", title = "rows", width = 60 },
    }
    return pencere.div():size_full():child(u:grid("g", { columns = columns, count = 2, state = S.state, numbers = false,
        cell = function(row, column)
            local data = S.data[row]
            if column.key == "cpu" then return string.format("%.1f%%", data.cpu) end
            if column.key == "mem" then return string.format("%d MiB", data.mem / 1048576) end
            if column.key == "rows" then return data.mem % 7 end
            return data.name
        end }))
end
"#,
    )?;
    let row = accessible(&page, "g/row/1").words.clone();
    assert_eq!(row, "bateri 101.0% 110 MiB 6");
    // What it says is what the cells draw, word for word.
    let drawn = page.words();
    for word in ["bateri", "101.0%", "110 MiB", "6"] {
        assert!(drawn.contains(&word), "{word} is drawn: {drawn:?}");
    }
    assert!(!row.contains("101 ") && !row.contains("115343360"), "{row}");
    Ok(())
}

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn a_grid_row_label_that_is_not_a_function_is_refused() {
    let why = failing(&GRID_READ.replace("numbers = S.numbers,", "row_label = \"Item\","));
    assert!(why.contains("row_label is a function"), "{why}");
}

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn an_icon_of_an_item_that_is_no_icon_is_refused_by_the_components_that_draw_it() {
    let items = "items = { { key = 'a', title = 'A', icon = 'function' } }";
    for page in [
        format!("u:list('l', {{ {items} }})"),
        format!("u:completions('c', {{ editor = 'doc', {items} }})"),
        format!("u:palette('p', {{ label = 'Commands', {items} }})"),
        format!("u:picker('k', {{ anchor = 'doc', label = 'Pick', {items} }})"),
    ] {
        let why = failing(&format!("view = function(u) return {page} end\n"));
        assert!(why.contains("there is no glyph function"), "{page}: {why}");
        assert!(why.contains("item 1"), "{page}: {why}");
    }
    // A glyph's name, and the path of a file of the bundle, are icons; a row of the page's own makes
    // what it likes of the field.
    for icon in ["'chevron_down'", "'icons/function.svg'"] {
        open(&format!(
            "view = function(u) return u:list('l', {{ items = {{ {{ key = 'a', title = 'A', icon = {icon} }} }} }}) end\n"
        ))
        .unwrap_or_else(|why| panic!("{icon}: {why:?}"));
    }
    open("view = function(u) return u:list('l', { items = { { key = 'a', title = 'A', icon = 'function' } }, row = function(item) return pencere.text(item.title) end }) end\n")
        .expect("the page's own row");
}

/// The person presses at (`x`, `y`), moves to each of `xs` in turn (one move each), and lets go there.
fn drag_through(page: &mut Headless, x: f32, y: f32, xs: &[f32]) -> Result<(), Error> {
    use pencere_view::{Button, Input, Point};
    page.pointer(Input::Press {
        at: Point::new(x, y),
        button: Button::Left,
        mods: Mods::default(),
        count: 1,
    })?;
    for to in xs {
        page.pointer(Input::Move {
            at: Point::new(*to, y),
            mods: Mods::default(),
        })?;
    }
    let at = Point::new(xs.last().copied().unwrap_or(x), y);
    page.pointer(Input::Release {
        at,
        button: Button::Left,
        mods: Mods::default(),
    })
}

/// How many times the page asked the trackpad for the ready pattern `name`.
fn taps(page: &Headless, name: &str) -> usize {
    use pencere_view::haptic::{self, Haptic};
    let pattern = Haptic::Play(haptic::preset(name).expect("a name"));
    page.haptics().iter().filter(|ask| **ask == pattern).count()
}

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn a_press_within_three_points_of_the_line_of_a_split_holds_the_edge_and_not_what_the_pane_has_there()
-> Result<(), Error> {
    // A button that fills the pane after the line, whichever pane is the sized one.
    let page_of = |edge: &str| {
        SPLIT
            .replace("side = S.edge,", &format!("side = {edge},"))
            .replace(
                r#"pencere.div():id("second"):size_full():child(pencere.text("Main"))"#,
                r#"pencere.div():id("second"):size_full():child(u:button("target", { title = "Target" }):w_full():h_full())"#,
            )
    };
    for edge in ["nil", "\"end\""] {
        let mut page = open(&page_of(edge))?;
        let mut sized = page.bounds("first").expect("pane").w;
        let mut done = 0;
        // On the pane before the line, on the line, and on the pane after it: its first, middle and last
        // point of the grip's reach.
        for across in [0.5, 2.5, 3.5, 5.0, 6.5] {
            let grip = page.bounds("side/handle").expect("the edge");
            let (x, y) = (grip.x + across, grip.y + 10.0);
            // The sized pane grows, and has room to, as the pointer goes toward the other pane.
            let way = if edge == "nil" { 1.0 } else { -1.0 };
            drag_through(
                &mut page,
                x,
                y,
                &[x + way * 10.0, x + way * 20.0, x + way * 30.0],
            )?;
            let now = page.bounds("first").expect("pane").w;
            assert_ne!(
                now, sized,
                "{edge}: a press {across} points into the grip holds the edge"
            );
            sized = now;
            done += 1;
            assert!(
                !log(&page).iter().any(|line| line.starts_with("target")),
                "{edge}: {across}: {:?}",
                log(&page)
            );
        }
        assert_eq!(done, 5);
        // Where the grip does not reach, the pane's own is pressed.
        page.click("target")?;
        assert!(
            log(&page).iter().any(|line| line.starts_with("target")),
            "{edge}: {:?}",
            log(&page)
        );
        // A press that holds the edge puts the keyboard on it: the arrow keys size it.
        let grip = page.bounds("side/handle").expect("the edge");
        let (x, y) = (grip.x + 5.0, grip.y + 10.0);
        let before = page.bounds("first").expect("pane").w;
        drag_through(&mut page, x, y, &[])?;
        // The sized pane is near its limit: the key that makes it smaller.
        page.press(if edge == "nil" { "left" } else { "right" })?;
        assert_eq!(
            (page.bounds("first").expect("pane").w - before).abs(),
            16.0,
            "{edge}: the keyboard is on the edge"
        );
        // The box that is there for the pointer alone is not read, and covers nothing that is.
        assert_eq!(
            page.audit(),
            [],
            "{edge}: {}",
            crate::audit::report(&page.audit())
        );
    }
    Ok(())
}

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn the_edge_of_a_split_ticks_once_as_the_pointer_takes_it_to_a_limit_and_not_for_the_keys()
-> Result<(), Error> {
    let mut page = open(SPLIT)?;
    let handle = page.bounds("side/handle").expect("the edge");
    let (x, y) = (handle.x + 3.0, 200.0);
    assert_eq!(page.haptics(), []);
    // Inside its limits (160 to 400, from 240): nothing. At the limit: one. Past it, and held there: none.
    // Back inside and to the limit again: one more.
    drag_through(&mut page, x, y, &[x + 40.0, x + 100.0])?;
    assert_eq!(page.haptics(), [], "inside the limits");
    let again = page.bounds("side/handle").expect("the edge").x + 3.0;
    drag_through(
        &mut page,
        again,
        y,
        &[x + 100.0, x + 200.0, x + 260.0, x + 300.0],
    )?;
    assert_eq!(page.bounds("first").expect("pane").w, 400.0);
    assert_eq!(
        taps(&page, "tick"),
        1,
        "once, as it got there: {:?}",
        page.haptics()
    );
    assert_eq!(page.haptics().len(), 1);
    // Pressed at the limit: pushing on does not tick, leaving it and coming back does.
    let edge = page.bounds("side/handle").expect("the edge").x + 3.0;
    drag_through(&mut page, edge, y, &[edge + 50.0, edge + 90.0])?;
    assert_eq!(
        page.haptics().len(),
        1,
        "pressed at the limit and pushed on"
    );
    drag_through(
        &mut page,
        edge,
        y,
        &[edge - 100.0, edge - 40.0, edge + 40.0, edge + 80.0],
    )?;
    assert_eq!(taps(&page, "tick"), 2, "left it and came back");
    // The keys size it and say nothing to the trackpad.
    page.press("left")?;
    page.press("right")?;
    page.press("right")?;
    assert_eq!(page.haptics().len(), 2, "not for the keys");
    Ok(())
}

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn the_haptic_of_a_split_is_the_pages_to_name_or_to_switch_off() -> Result<(), Error> {
    let go = |page: &mut Headless| -> Result<(), Error> {
        let handle = page.bounds("side/handle").expect("the edge");
        drag_through(
            page,
            handle.x + 3.0,
            200.0,
            &[handle.x + 100.0, handle.x + 300.0],
        )
    };
    let mut off = open(&SPLIT.replace(
        "label = \"Sidebar width\",",
        "label = \"Sidebar width\", haptic = false,",
    ))?;
    go(&mut off)?;
    assert_eq!(off.bounds("first").expect("pane").w, 400.0);
    assert_eq!(off.haptics(), [], "false is none");
    let mut thud = open(&SPLIT.replace(
        "label = \"Sidebar width\",",
        "label = \"Sidebar width\", haptic = \"thud\",",
    ))?;
    go(&mut thud)?;
    assert_eq!(taps(&thud, "thud"), 1);
    assert_eq!(thud.haptics().len(), 1);
    let why = failing(&SPLIT.replace(
        "label = \"Sidebar width\",",
        "label = \"Sidebar width\", haptic = true,",
    ));
    assert!(why.contains("a split's haptic is"), "{why}");
    Ok(())
}

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn the_edge_of_a_column_ticks_once_as_the_pointer_takes_it_to_a_limit() -> Result<(), Error> {
    let mut page = open(GRID)?;
    let edge = page.bounds("g/edge/id").expect("an edge");
    let (x, y) = (edge.x + 3.0, edge.y + 8.0);
    // Wider, and back: inside the limits, nothing.
    drag_through(&mut page, x, y, &[x + 40.0, x + 80.0, x - 10.0])?;
    assert_eq!(page.haptics(), [], "inside the limits");
    // To the narrowest and past it, and held there: one tick.
    let x = page.bounds("g/edge/id").expect("an edge").x + 3.0;
    drag_through(&mut page, x, y, &[x - 20.0, x - 400.0, x - 450.0])?;
    assert_eq!(taps(&page, "tick"), 1, "{:?}", page.haptics());
    assert_eq!(page.haptics().len(), 1);
    // Pressed at the limit and pushed on: none.
    let x = page.bounds("g/edge/id").expect("an edge").x + 3.0;
    drag_through(&mut page, x, y, &[x - 20.0, x - 40.0])?;
    assert_eq!(
        page.haptics().len(),
        1,
        "pressed at the limit and pushed on"
    );
    // Out and in again: one for each time it gets there.
    drag_through(
        &mut page,
        x,
        y,
        &[
            x + 60.0,
            x + 120.0,
            x - 400.0,
            x - 450.0,
            x + 30.0,
            x - 400.0,
        ],
    )?;
    assert_eq!(taps(&page, "tick"), 3, "{:?}", page.haptics());
    assert_eq!(page.haptics().len(), 3);
    Ok(())
}

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn the_haptic_of_a_grid_is_the_pages_to_name_or_to_switch_off() -> Result<(), Error> {
    let go = |page: &mut Headless| -> Result<(), Error> {
        let edge = page.bounds("g/edge/id").expect("an edge");
        let x = edge.x + 3.0;
        drag_through(page, x, edge.y + 8.0, &[x + 80.0, x - 300.0])
    };
    let mut off = open(&GRID.replace(
        "numbers = S.numbers,",
        "numbers = S.numbers, haptic = false,",
    ))?;
    go(&mut off)?;
    assert_eq!(off.haptics(), []);
    let mut snap = open(&GRID.replace(
        "numbers = S.numbers,",
        "numbers = S.numbers, haptic = \"snap\",",
    ))?;
    go(&mut snap)?;
    assert_eq!(taps(&snap, "snap"), 1);
    let why = failing(&GRID.replace("numbers = S.numbers,", "numbers = S.numbers, haptic = 3,"));
    assert!(why.contains("a grid's haptic is"), "{why}");
    Ok(())
}

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn a_grid_is_read_whole_by_its_heads_edges_and_rows() -> Result<(), Error> {
    // What the label does not say (the type under the title) is read apart; the title is not.
    golden("grid", &mut open(GRID_READ)?);
    // Without the numbers the rows are as they were, less the number.
    golden(
        "grid-plain",
        &mut open(&GRID_READ.replace("numbers = S.numbers,", "numbers = false,"))?,
    );
    // A row the page has not read is said so, and a name the page gives wins.
    golden(
        "grid-loading",
        &mut open(&GRID_READ.replace("S.state =", "S.loading = true\nS.state ="))?,
    );
    golden(
        "grid-labelled",
        &mut open(&GRID_READ.replace(
            "numbers = S.numbers,",
            "row_label = function(row) return \"Item \" .. row end,",
        ))?,
    );
    Ok(())
}

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn a_grid_with_a_control_in_every_cell_and_no_numbers_is_read_by_its_rows_and_its_controls()
-> Result<(), Error> {
    // Each row is there, with what it is and whether it is chosen, though every cell in it is a control
    // and it has no words of its own; each control is there apart.
    golden(
        "grid-controls",
        &mut open(&GRID_READ.replace(
            r#"            if S.loading then return nil end
            return ({ id = row, name = "name " .. row, qty = row * 7 })[column.key]"#,
            r#"            local name = "c/" .. row .. "/" .. column.key
            return pencere.div():id(name):press(name):role("button"):label(column.title .. " " .. row):size(12, 12)"#,
        ).replace("numbers = S.numbers,", "numbers = false,"))?,
    );
    Ok(())
}

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn a_tree_is_read_whole_by_its_rows_and_its_arrows() -> Result<(), Error> {
    let mut page = open(TREE)?;
    golden("tree-collapsed", &mut page);
    page.click("files/chevron/src")?;
    golden("tree-expanded", &mut page);
    Ok(())
}

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn tabs_are_read_whole_by_their_titles_and_their_close_buttons() -> Result<(), Error> {
    let mut page = open(TABS)?;
    golden("tabs", &mut page);
    page.click("tabs/tab/b.lua")?;
    golden("tabs-second", &mut page);
    Ok(())
}

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn a_list_is_read_whole_with_a_button_in_a_row_and_the_row_not_said_twice() -> Result<(), Error> {
    let mut page = open(
        r#"
S.items = {
    { key = "a", title = "Alpha", hint = "first" },
    { key = "b", title = "Beta", expanded = false },
    { key = "c", title = "Gamma", checked = true },
}
S.state = { cursor = "b", marks = {} }
view = function(u)
    return pencere.div():size_full():child(u:list("things", { items = S.items, state = S.state, height = 24,
        row = function(item)
            local row = pencere.div():row():items_center():gap(8):w_full()
                :child(pencere.text(item.title):grow(1))
            if item.key == "c" then
                row:child(u:button("open/" .. item.key, { title = "Open" }))
            end
            return row
        end }))
end
"#,
    )?;
    // The row's title is not said again by the words in it, and a button in it is apart.
    golden("list", &mut page);
    Ok(())
}

/// A modal over a page, for a golden reading.
const MODAL_READ: &str = r#"
view = function(u)
    return pencere.div():gap(8):child(u:button("open", { title = "Open" }))
        :child(u:modal("settings", { width = 400, label = "Settings" },
            pencere.div():p(16):gap(8)
                :child(pencere.text("Settings"))
                :child(u:input("name", { label = "Name" }))
                :child(u:button("ok", { title = "OK" }))))
end
"#;

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn a_modal_is_read_whole_by_its_scrim_its_words_its_field_and_its_button() -> Result<(), Error> {
    // The scrim says what a press on it does; the card is no element, so its words are words.
    golden("modal", &mut open(MODAL_READ)?);
    Ok(())
}

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn a_dialog_is_read_whole_by_its_title_its_message_its_field_and_its_buttons() -> Result<(), Error>
{
    let mut page = open(&DIALOG.replace("S.asking = false", "S.asking = true\nS.named = true"))?;
    golden("dialog", &mut page);
    // Closed, the commands the page asks for are what is read besides the button.
    golden("commands", &mut open(DIALOG)?);
    Ok(())
}

const DIALOG_FIELD: &str = r#"
view = function(u)
    return pencere.div():gap(8):child(u:dialog("ask", {
        title = "Rename it",
        input = { value = "a.lua", label = "New name", description = "A name another file has is refused." },
        actions = { { key = "cancel", title = "Cancel" }, { key = "rename", title = "Rename", primary = true } } }))
end
"#;

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn the_description_of_the_field_of_a_dialog_is_said_once_to_a_screen_reader_and_to_an_agent()
-> Result<(), Error> {
    let mut page = open(DIALOG_FIELD)?;
    page.advance(0.3)?;
    let words = "A name another file has is refused.";
    // The field says it as its description, and that is where it is said; the words under the field are
    // what a person sees, and a screen reader does not come to them again.
    assert_eq!(
        accessible(&page, "ask/input/field")
            .detail
            .description
            .as_deref(),
        Some(words)
    );
    let apart: Vec<_> = page
        .outline()
        .accessible
        .iter()
        .filter(|item| item.words == words)
        .map(|item| item.role)
        .collect();
    assert_eq!(apart, [], "{:?}", reading_of(&page));
    assert!(said(&page, words), "drawn: {:?}", page.words());
    // An agent is told it on the line of the field, once.
    let reading = page.reading().text();
    assert_eq!(reading.matches(words).count(), 1, "{reading}");
    let line = reading
        .lines()
        .find(|line| line.contains("field \"New name\""))
        .unwrap_or_else(|| panic!("no line for the field: {reading}"));
    assert!(
        line.ends_with(&format!(" = \"a.lua\" [description \"{words}\"]")),
        "{line}"
    );
    let json: serde_json::Value = serde_json::from_str(&page.reading().json()).expect("json");
    assert_eq!(json["fields"][0]["description"], words, "{json}");
    Ok(())
}

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn a_popover_toasts_and_a_menu_are_read_whole() -> Result<(), Error> {
    golden(
        "popover",
        &mut open(
            r#"
view = function(u)
    return pencere.div():gap(8):p(20)
        :child(u:button("anchor", { title = "Anchor" }))
        :child(u:button("elsewhere", { title = "Elsewhere" }))
        :child(u:popover("card", { anchor = "anchor", side = "below" }, pencere.div():p(8):child(pencere.text("Hello"))))
end
"#,
        )?,
    );
    // A toast of each tone, each with its own button to close it.
    golden(
        "toasts",
        &mut open(
            r#"
S.items = {}
ui.toast(S.items, "Saved a.lua", "ok", 0)
ui.toast(S.items, "Disk is full", "bad", 0)
view = function(u)
    ui.toasts_prune(S.items, u.now)
    return pencere.div():gap(8)
        :child(u:button("say", { title = "Say" }))
        :child(u:toasts("toasts", { items = S.items }))
end
"#,
        )?,
    );
    // The page's side of a menu is the button that opened it; the host holds the menu, whose lines
    // are told after.
    let mut page = open(
        r#"
view = function(u)
    return u:button("more", { title = "More" })
end
on_action = function(act, u)
    if act.from == "more" then
        return u:menu("more-menu", { { key = "copy", title = "Copy", keys = "cmd+c" }, "-",
            { key = "paste", title = "Paste", enabled = false }, { key = "delete", title = "Delete" } },
            { near = "more" })
    end
end
"#,
    )?;
    page.click("more")?;
    golden("menu", &mut page);
    assert_eq!(menu_titles(&page), ["Copy", "-", "Paste (off)", "Delete"]);
    Ok(())
}

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn a_palette_the_controls_and_the_bars_are_read_whole() -> Result<(), Error> {
    let mut page = open(PALETTE)?;
    page.click("open")?;
    golden("palette", &mut page);
    golden(
        "controls",
        &mut open(
            r#"
S.view = "list"
S.case = true
view = function(u)
    return pencere.div():gap(8):p(8)
        :child(u:segments("view", { value = S.view, items = {
            { key = "list", title = "List" }, { key = "grid", title = "Grid" }, { key = "tree", title = "Tree" } } }))
        :child(u:toggle("case", { on = S.case, glyph = "Aa", label = "Match case", keys = "alt+cmd+c" }))
        :child(u:input("name", { label = "Name", value = "a.lua" }))
        :child(u:banner("conflict", {
            tone = "warn", icon = "warning", words = "a.lua changed on disk",
            actions = { { key = "reload", title = "Reload", primary = true }, { key = "keep", title = "Keep mine" } },
            dismiss = true }))
        :child(pencere.div():row():gap(6)
            :child(u:badge(12, { tone = "info", round = true }))
            :child(u:badge("draft"))
            :child(u:kbd("cmd+shift+k"))
            :child(u:kbd("ctrl+enter", { quiet = true })))
end
"#,
        )?,
    );
    golden(
        "status",
        &mut open(
            r#"
view = function(u)
    return u:status("status", {
        start = { { key = "branch", words = "main", icon = "dot", press = true, priority = 9 } },
        center = { { key = "saved", words = "Saved", priority = 1 } },
        finish = {
            { key = "pos", words = "Ln 12, Col 4", press = true, priority = 6, tip = "Go to line", keys = "ctrl+g" },
            { key = "lang", words = "Lua", priority = 3 },
        },
    })
end
"#,
        )?,
    );
    golden("split", &mut open(SPLIT)?);
    let mut page = open(FIND)?;
    page.click("open")?;
    golden("find", &mut page);
    let mut page = open(&editor_menu_page("", ""))?;
    right_press_in(&mut page, "code")?;
    golden("editor-menu", &mut page);
    Ok(())
}

/// A modal that holds a button that opens a popover and one that opens a menu, an icon button that
/// has a tip and no words, and a button that opens a dialog; the page behind it has a button and a
/// toast. What is open is `S.open` (`popover`, `dialog`) and `S.toast`.
const LAYERS: &str = r#"
S.open = nil
S.items = {}
view = function(u)
    ui.toasts_prune(S.items, u.now)
    local root = pencere.div():gap(8):p(8)
        :child(u:button("behind", { title = "Behind" }))
        :child(u:modal("sheet", { label = "Sheet", width = 300 }, pencere.div():p(12):gap(8)
            :child(pencere.text("Sheet"))
            :child(u:button("inside/popover", { title = "Hint" }))
            :child(u:button("inside/menu", { title = "Menu" }))
            :child(u:button("inside/tip", { title = "" }):child(pencere.div():size(12, 12)):tip("Search"))
            :child(u:button("inside/dialog", { title = "Delete" }))
            :child(S.open == "popover"
                and u:popover("hint", { anchor = "inside/popover", side = "below" }, pencere.div():p(8):child(pencere.text("Help")))
                or pencere.div())))
    if S.open == "dialog" then
        root:child(u:dialog("sure", { title = "Delete it?", message = "It cannot be undone.",
            actions = { { key = "no", title = "Keep" }, { key = "yes", title = "Delete", danger = true } } }))
    end
    return root:child(u:toasts("toasts", { items = S.items }))
end
on_action = function(act, u)
    if act.from == "inside/popover" then
        S.open = "popover"
    elseif act.from == "inside/menu" then
        return u:menu("sheet-menu", { { key = "copy", title = "Copy" }, { key = "paste", title = "Paste" } },
            { near = "inside/menu" })
    elseif act.from == "inside/dialog" then
        S.open = "dialog"
    elseif act.from == "behind" then
        ui.toast(S.items, "Saved", "ok", 0)
    end
end
"#;

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn what_is_read_of_a_page_under_a_modal_and_of_what_opens_over_it_is_pinned() -> Result<(), Error> {
    // A modal in front of a page: the page behind it is read today, which phase 2 of the model
    // takes out (the golden is where that shows).
    let mut page = open(LAYERS)?;
    golden("layer-modal", &mut page);
    // A popover, a menu and a tip opened from inside the modal are in it.
    page.click("inside/popover")?;
    golden("layer-modal-popover", &mut page);
    page.click("inside/menu")?;
    golden("layer-modal-menu", &mut page);
    assert_eq!(menu_titles(&page), ["Copy", "Paste"]);
    // A toast that comes up while the modal is open is a layer of its own, over both.
    let mut page = open(&LAYERS.replace(
        "S.items = {}",
        "S.items = {}\nui.toast(S.items, \"Saved\", \"ok\", 0)",
    ))?;
    golden("layer-modal-toast", &mut page);
    // A dialog over a sheet is the front layer: the sheet and the page are behind it.
    let mut page = open(LAYERS)?;
    page.click("inside/dialog")?;
    golden("layer-sheet-dialog", &mut page);
    Ok(())
}

/// A layer as the pens write one by hand: a scrim that answers the pointer over the whole page and holds a
/// card that answers it too (so that a press on the card is not one on the scrim), a button behind. What is
/// marked is what a test puts in `CARD_MARKS` and `SCRIM_MARKS`.
const PEN_LAYER: &str = r#"
view = function(u)
    local card = pencere.div():id("card"):press("card"):col():w(240):p(12):gap(8)
        :child(pencere.text("Delete it?"))
        :child(pencere.div():id("yes"):press("yes"):label("Delete"):size(80, 24))
        :child(pencere.div():id("no"):press("no"):label("Keep"):size(80, 24))
    CARD_MARKS
    local scrim = pencere.div():id("scrim"):press("scrim"):overlay():inset(0, 0, 0, 0):col():items_center():pt(40)
        :child(card)
    SCRIM_MARKS
    local root = pencere.div():gap(8):p(8):child(u:button("behind", { title = "Behind" }))
    if not S.shut then
        root:child(scrim)
    end
    return root
end
-- A press on the scrim gives the layer up: the page's own, as a pen's is.
on_event = function(event)
    if event.type == "release" and pencere.layout.hit({ x = event.x, y = event.y }) == "scrim" then
        S.shut = true
        return true
    end
end
"#;

/// [`PEN_LAYER`] with `card` and `scrim` marked as the statements say (Lua, one per line).
fn pen_layer(card: &str, scrim: &str) -> String {
    PEN_LAYER
        .replace("CARD_MARKS", card)
        .replace("SCRIM_MARKS", scrim)
}

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn a_layer_a_pen_marks_by_hand_with_three_marks_is_read_as_a_dialog_and_one_it_forgot_is_found()
-> Result<(), Error> {
    // The three marks: the scrim is a layer and is not read, the card is the dialog. The page behind
    // is out of the reading, and the reading has nothing to be found fault with.
    let mut page = open(&pen_layer(
        "card:role(\"dialog\"):label(\"Delete it?\")",
        "scrim:role(\"none\"):layer(true)",
    ))?;
    golden("layer-pen-dialog", &mut page);
    assert_eq!(page.audit(), [], "{}", crate::audit::report(&page.audit()));
    // The card's press holds a press on it: the card is no scrim.
    page.click("card")?;
    assert!(
        page.bounds("scrim").is_some(),
        "a press on the card does not close the layer"
    );
    // A press on the scrim, which the card does not cover, does.
    page.click("scrim")?;
    assert!(
        page.bounds("scrim").is_none(),
        "a press on the scrim gives the layer up"
    );
    // Forgotten: no mark at all. The page behind is read in full, under a scrim that lies over it, and the
    // audit finds what is read and cannot be reached.
    let mut page = open(&pen_layer("card:label(\"Delete it?\")", ""))?;
    golden("layer-pen-unmarked", &mut page);
    let found = page.audit();
    assert!(
        found
            .iter()
            .any(|finding| finding.flaw == Flaw::Covered && finding.words == "Behind"),
        "{}",
        crate::audit::report(&found)
    );
    Ok(())
}

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn a_layer_marked_the_wrong_way_has_a_reading_of_its_own_that_is_pinned() -> Result<(), Error> {
    // A dialog that is no layer: the page behind it is read in full, and the audit finds it covered.
    let mut page = open(&pen_layer(
        "card:role(\"dialog\"):label(\"Delete it?\")",
        "",
    ))?;
    golden("layer-dialog-no-layer", &mut page);
    assert!(
        page.audit()
            .iter()
            .any(|finding| finding.flaw == Flaw::Covered && finding.words == "Behind"),
        "{}",
        crate::audit::report(&page.audit())
    );
    // A layer with no dialog in it: the page behind is out, and what is in front is read as it is.
    let mut page = open(&pen_layer("", "scrim:role(\"none\"):layer(true)"))?;
    golden("layer-no-dialog", &mut page);
    // `none` on an element that has a label: the label is read, and the element is the button it is with no
    // role at all (what is in the card is not under it).
    let mut page = open(&pen_layer(
        "card:role(\"dialog\"):label(\"Delete it?\")",
        "scrim:role(\"none\"):layer(true):label(\"Close dialog\")",
    ))?;
    golden("none-with-label", &mut page);
    // `none` with a label and a command: read as with no role at all, with the action it lists.
    let mut page = open(&pen_layer(
        "card:role(\"dialog\"):label(\"Delete it?\")",
        "scrim:role(\"none\"):layer(true):label(\"Close dialog\"):command(\"close\", \"Close\")",
    ))?;
    golden("none-with-label-and-command", &mut page);
    // `none` on an element that lists a command and has no label: it is not read, and the command it lists
    // is not listed with it (a command is listed on what is read: the card).
    let mut page = open(&pen_layer(
        "card:role(\"dialog\"):label(\"Delete it?\")",
        "scrim:role(\"none\"):layer(true):command(\"close\", \"Close\", \"escape\")",
    ))?;
    golden("none-with-command", &mut page);
    // Two modal layers: the one drawn last is in front, the other is behind it with the page.
    let mut page = open(
        &pen_layer(
            "card:role(\"dialog\"):label(\"Delete it?\")",
            "scrim:role(\"none\"):layer(true)",
        )
        .replace(
            "        root:child(scrim)\n    end\n",
            "        root:child(scrim)\n    end\n    root:child(pencere.div():id(\"second\"):press(\"second\"):overlay():inset(0, 0, 0, 0):layer(true):role(\"none\")\n        :child(pencere.div():id(\"other\"):role(\"dialog\"):label(\"Other\"):press(\"other\"):w(120):h(60)\n            :child(pencere.div():id(\"ok\"):press(\"ok\"):label(\"OK\"):size(40, 24))))\n",
        ),
    )?;
    golden("layer-two-modals", &mut page);
    Ok(())
}

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn a_link_in_a_text_is_found_covered_as_a_control_is() -> Result<(), Error> {
    // A link is read with the name of its part of the text, not of a box: it is tried where it stands in its
    // text, and a scrim that was not marked, over the page it stands in, covers it.
    let with_link = |card: &str, scrim: &str| {
        pen_layer(card, scrim).replace(
            ":child(u:button(\"behind\", { title = \"Behind\" }))",
            ":child(u:button(\"behind\", { title = \"Behind\" })):child(pencere.rich({ pencere.span(\"see \"), pencere.span(\"the docs\"):link(\"docs\") }))",
        )
    };
    let mut page = open(&with_link("card:label(\"Delete it?\")", ""))?;
    let found = page.audit();
    assert!(
        found
            .iter()
            .any(|finding| finding.flaw == Flaw::Covered && finding.words == "the docs"),
        "{}",
        crate::audit::report(&found)
    );
    // Marked, the page behind is out of the reading and so is the link.
    let mut page = open(&with_link(
        "card:role(\"dialog\"):label(\"Delete it?\")",
        "scrim:role(\"none\"):layer(true)",
    ))?;
    assert_eq!(page.audit(), [], "{}", crate::audit::report(&page.audit()));
    Ok(())
}

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn a_layer_of_the_kit_is_never_found_covered_by_the_scrim_it_stands_in() -> Result<(), Error> {
    // The card of a modal is over its scrim (a press on the scrim is one on the scrim only where the card is
    // not): what is in the card is not covered by it, whatever it is (a field, a text, a disabled button).
    let covered = |page: &mut Headless| {
        page.audit()
            .into_iter()
            .filter(|finding| finding.flaw == Flaw::Covered)
            .map(|finding| format!("{} {}", finding.role, finding.words))
            .collect::<Vec<_>>()
    };
    let mut page = open(&DIALOG.replace("S.asking = false", "S.asking = false\nS.named = true"))?;
    page.click("open")?;
    page.step()?;
    assert_eq!(
        covered(&mut page),
        Vec::<String>::new(),
        "a dialog with a field"
    );
    let mut modal = open(
        r#"
view = function(u)
    return pencere.div():child(u:button("open", { title = "Open" }))
        :child(u:modal("m", { label = "Pick" }, pencere.div():child(pencere.text("Inside"))))
end
"#,
    )?;
    modal.step()?;
    assert_eq!(
        covered(&mut modal),
        Vec::<String>::new(),
        "a modal with only text"
    );
    // A layer behind another is not listed for doing, so a reference that is old does nothing.
    let mut two = open(
        r#"
view = function(u)
    return pencere.div():child(u:button("open", { title = "Open" }))
        :child(u:modal("a", { label = "First" }, pencere.div():child(pencere.text("One"))))
        :child(u:modal("b", { label = "Second" }, pencere.div():child(pencere.text("Two"))))
end
"#,
    )?;
    two.step()?;
    let read = two.reading().text();
    assert!(
        read.contains("dialog \"Second\"") && !read.contains("dialog \"First\""),
        "the layer in front is read: {read}"
    );
    assert!(
        two.command_on("a/card", "ui.dismiss").is_err(),
        "a layer behind another has no way out listed"
    );
    assert!(
        two.reading().text().contains("dialog \"Second\""),
        "and the one in front is not given up"
    );
    Ok(())
}

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn a_labelled_container_is_a_group_with_no_control_in_it_and_an_item_is_named_by_what_is_in_it()
-> Result<(), Error> {
    // As on the web: a dialog, a group or a list with a label is its name and what is written in it is read
    // under it (apart from what the label says already, in the nearest group: the label of a dialog is not
    // said of a group of its own in it); a heading that names it is read after it, as on the web; a row, a tab
    // or an option with no control in it is named by its label or else by what is in it, and is a leaf; a
    // labelled container is a group in a dialog that has no label as well.
    let mut page = open(
        r#"
view = function(u)
    local jobs = pencere.div():id("jobs"):role("group"):label("Background jobs"):col()
        :child(pencere.text("Pull redis"))
        :child(pencere.text("abc: Pull complete"))
        :child(pencere.text("Background jobs"))
    local note = pencere.div():id("note"):role("dialog"):label("Heads up"):col()
        :child(pencere.text("Heads up"):role("heading", 2))
        :child(pencere.text("The disk is nearly full."))
        :child(pencere.div():id("inner"):role("group"):label("Details"):col()
            :child(pencere.text("Heads up"))
            :child(pencere.text("Free: 1 GB")))
    local bare = pencere.div():id("bare"):role("dialog"):col()
        :child(pencere.div():id("ok"):press("ok"):label("OK"):p(4):child(pencere.text("OK")))
        :child(pencere.div():id("opts"):role("group"):label("Options"):col()
            :child(pencere.text("Free: 2 GB")))
    local branch = pencere.div():id("branch"):role("dialog"):label("Delete branch: feature-x"):col()
        :child(pencere.div():id("which"):role("group"):label("Branch"):col()
            :child(pencere.text("feature-x")))
    local plain = pencere.div():id("plain"):role("group"):col()
        :child(pencere.text("Unnamed"))
        :child(pencere.text("group"))
    local list = pencere.div():id("list"):role("listbox"):label("Commands"):col()
        :child(pencere.div():id("one"):role("option"):child(pencere.text("Stop")))
        :child(pencere.div():id("two"):role("option"):child(pencere.text("Start")))
    local row = pencere.div():id("row"):role("row"):label("Row one"):col()
        :child(pencere.text("cell a"))
        :child(pencere.text("cell b"))
    return pencere.div():col():gap(8):child(jobs):child(note):child(bare):child(branch):child(plain):child(list):child(row)
end
"#,
    )?;
    golden("group-labelled-no-control", &mut page);
    assert_eq!(
        page.audit()
            .into_iter()
            .filter(|finding| finding.flaw != Flaw::NoId)
            .count(),
        0,
        "{}",
        crate::audit::report(&page.audit())
    );
    Ok(())
}

// --- Where the parts of a component stand: what is aligned in a style sheet is aligned here -----------

/// Where the line of words `text` is drawn: its top-left corner, and as wide and as tall as a line of
/// that many characters is where text is measured with no fonts (7 across a character, a line 16
/// high).
fn words_at(page: &Headless, text: &str) -> pencere_view::Rect {
    page.list()
        .items
        .iter()
        .find_map(|item| match item {
            pencere_view::Paint::Text(run) if run.text == text => {
                #[allow(clippy::cast_precision_loss)]
                let width = text.chars().count() as f32 * 7.0;
                Some(pencere_view::Rect::new(
                    run.origin.x,
                    run.origin.y,
                    width,
                    16.0,
                ))
            }
            _ => None,
        })
        .unwrap_or_else(|| panic!("no words {text:?} drawn: {:?}", page.words()))
}

fn bounds_of(page: &Headless, name: &str) -> pencere_view::Rect {
    page.bounds(name)
        .unwrap_or_else(|| panic!("nothing named {name} is laid out"))
}

fn middle(rect: pencere_view::Rect) -> (f32, f32) {
    (rect.x + rect.w / 2.0, rect.y + rect.h / 2.0)
}

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn the_replace_row_of_a_find_bar_stands_under_the_find_row_and_its_buttons_start_where_the_count_does()
-> Result<(), Error> {
    let page = open(
        r#"
S.find = { query = "foo", replacement = "", replacing = true }
view = function(u)
    return pencere.div():col():gap(8)
        :child(u:find_bar("find", { editor = "doc", state = S.find }))
        :child(pencere.editor("doc", {}):w_full():h(60))
end
"#,
    )?;
    let (find, replace) = (
        bounds_of(&page, "find/query"),
        bounds_of(&page, "find/replace"),
    );
    // The fields are one column: the same left edge and the same right edge, one above the other.
    assert_eq!(find.x, replace.x, "{find:?} {replace:?}");
    assert_eq!(find.right(), replace.right(), "{find:?} {replace:?}");
    assert!(replace.y > find.bottom());
    // The replace buttons start in the column where the count and the arrows of the first row start,
    // by the field, and not at the end of the row (a box is laid out on whole pixels: half a point).
    let (count, one, all, close) = (
        bounds_of(&page, "find/count"),
        bounds_of(&page, "find/replace_one"),
        bounds_of(&page, "find/replace_all"),
        bounds_of(&page, "find/close"),
    );
    assert!((one.x - count.x).abs() <= 0.5, "{one:?} {count:?}");
    assert!(
        all.x > one.right() && all.right() < close.right(),
        "{all:?} {close:?}"
    );
    assert_eq!(find.w, replace.w);
    assert!(
        (one.x - replace.right() - 6.0).abs() <= 0.5,
        "{one:?} {replace:?}"
    );
    // The toggle of the replace row is the first column: the fields start after it, with a gap.
    let toggle = bounds_of(&page, "find/replacing");
    assert!(find.x > toggle.right() && find.x - toggle.right() <= 8.0);
    Ok(())
}

/// Where the words of the field named `name` start, as laid out.
fn field_words_at(page: &Headless, name: &str) -> f32 {
    page.outline()
        .fields
        .iter()
        .find(|field| field.id == pencere_view::Id::named(name))
        .unwrap_or_else(|| panic!("no field {name}"))
        .text
        .x
}

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn the_replace_field_of_a_find_bar_has_its_words_under_those_of_the_find_field_whatever_stands_before_them()
-> Result<(), Error> {
    let mut page = open(
        r#"
S.find = { query = "foo", replacement = "bar", replacing = false }
S.lead = 24
view = function(u)
    return pencere.div():col():gap(8)
        :child(u:find_bar("find", { source = "page", state = S.find, compact = S.compact,
            lead = S.lead and pencere.div():w(S.lead):h(16):bg("accent") or nil }))
        :child(u:button("wider", { title = "Wider" }))
        :child(u:button("none", { title = "None" }))
end
on_action = function(act)
    if act.from == "wider" then
        S.lead = 60
    elseif act.from == "none" then
        S.lead = nil
    end
end
"#,
    )?;
    let under = |page: &Headless, what: &str| {
        let (find, replace) = (
            field_words_at(page, "find/query/field"),
            field_words_at(page, "find/replace/field"),
        );
        assert!((find - replace).abs() <= 0.5, "{what}: {find} {replace}");
        find
    };
    page.advance(0.3)?;
    assert!(page.bounds("find/replace").is_none());
    let narrow = field_words_at(&page, "find/query/field");
    // A lead that gets wider while the replace row is shut moves the find field's words, and the replace
    // field, opened after, has its words under them.
    page.click("wider")?;
    page.advance(0.3)?;
    page.click("find/replacing")?;
    let wide = under(&page, "a lead that is wider, the replace row opened after");
    assert!((wide - narrow - 36.0).abs() <= 0.5, "{narrow} {wide}");
    // With none, the words of both start where a field's do.
    page.click("none")?;
    page.advance(0.3)?;
    let bare = under(&page, "no lead");
    assert!(bare < narrow, "{bare} {narrow}");
    Ok(())
}

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn a_compact_find_bar_keeps_the_lead_it_is_given_and_has_no_replace_field_to_line_up()
-> Result<(), Error> {
    let mut page = open(
        r#"
S.find = { query = "foo", replacement = "bar", replacing = true }
view = function(u)
    return u:find_bar("find", { source = "page", state = S.find, compact = true, lead = pencere.text("LEAD") })
end
"#,
    )?;
    page.advance(0.3)?;
    assert!(said(&page, "LEAD"), "{:?}", page.words());
    assert!(page.bounds("find/replace").is_none());
    Ok(())
}

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn the_number_of_a_row_of_a_grid_is_in_the_middle_of_it_and_a_column_that_ends_at_the_end_ends_there()
-> Result<(), Error> {
    let page = open(
        r#"
S.state = { cursor = nil, widths = {}, sort = nil }
view = function(u)
    local columns = {
        { key = "name", title = "name" },
        { key = "qty", title = "quantity", type = "int", align = "end" },
    }
    return pencere.div():size_full():child(u:grid("g", { columns = columns, count = 3, state = S.state,
        numbers = true,
        cell = function(row, column)
            if column.key == "name" then return "item" .. row end
            return ({ "7", "14", "300" })[row]
        end }))
end
"#,
    )?;
    // The head and the rows put the number in the middle of their height, as their cells' words are.
    let hash = words_at(&page, "#");
    assert_eq!(middle(hash).1, middle(words_at(&page, "name")).1);
    for (number, cell) in [("1", "item1"), ("2", "item2"), ("3", "item3")] {
        assert_eq!(
            middle(words_at(&page, number)).1,
            middle(words_at(&page, cell)).1,
            "row {number}"
        );
        // And at its right, whatever is on its left: all the same right edge as the head's.
        assert_eq!(words_at(&page, number).right(), hash.right());
    }
    // The values of a column that ends at the end end together, and so do the words of its head.
    let (seven, fourteen, three_hundred) = (
        words_at(&page, "7"),
        words_at(&page, "14"),
        words_at(&page, "300"),
    );
    assert_eq!(seven.right(), fourteen.right());
    assert_eq!(seven.right(), three_hundred.right());
    assert_eq!(
        words_at(&page, "quantity").right(),
        words_at(&page, "int").right()
    );
    Ok(())
}

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn the_row_chosen_in_a_list_is_inside_its_inset_with_round_corners_and_with_no_inset_it_is_as_wide_as_the_list()
-> Result<(), Error> {
    let page = open(
        r#"
S.items = { { key = "a", title = "alpha" }, { key = "b", title = "beta" } }
view = function(u)
    return pencere.div():row():gap(8):size_full()
        :child(pencere.div():w(160):h(120):child(u:list("plain", { items = S.items, state = { cursor = "a" }, inset = 4 })))
        :child(pencere.div():w(160):h(120):child(u:list("round", { items = S.items, state = { cursor = "a" }, inset = 4, radius = 3 })))
        :child(pencere.div():w(160):h(120):child(u:list("flat", { items = S.items, state = { cursor = "a" } })))
end
"#,
    )?;
    let ground = |name: &str| {
        let row = bounds_of(&page, name);
        let quad = page.list().items.iter().find_map(|item| match item {
            pencere_view::Paint::Quad(quad) if quad.rect == row && quad.fill.is_some() => {
                Some(quad)
            }
            _ => None,
        });
        (
            row,
            quad.unwrap_or_else(|| panic!("no ground of {name}")).radii,
        )
    };
    // A list with an inset keeps the ground of its rows inside it on every side, with the corners of the
    // theme's chip (4) unless the page says another.
    for (name, radius) in [("plain", 4.0), ("round", 3.0)] {
        let list = bounds_of(&page, name);
        let (row, radii) = ground(&format!("{name}/row/a"));
        assert_eq!(row.x, list.x + 4.0, "{name}");
        assert_eq!(row.right(), list.right() - 4.0, "{name}");
        assert_eq!(row.y, list.y + 4.0, "{name}");
        assert_eq!(radii, [radius; 4], "{name}");
    }
    // A list with none is as wide as it is and its rows are square.
    let list = bounds_of(&page, "flat");
    let (row, radii) = ground("flat/row/a");
    assert_eq!((row.x, row.w, row.y), (list.x, list.w, list.y));
    assert_eq!(radii, [0.0; 4]);
    Ok(())
}

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn a_list_row_with_nothing_said_of_it_draws_its_icon_title_and_detail() -> Result<(), Error> {
    let page = open(
        r#"
S.items = { { key = "a", title = "button", detail = "(id, props)", icon = "dot" } }
view = function(u)
    return pencere.div():w(300):h(60):child(u:list("l", { items = S.items, state = { cursor = "a" } }))
end
"#,
    )?;
    let (title, detail) = (words_at(&page, "button"), words_at(&page, "(id, props)"));
    assert!(detail.x > title.right(), "{title:?} {detail:?}");
    // The icon is before the title, in the row's padding.
    let row = bounds_of(&page, "l/row/a");
    assert!(title.x >= row.x + 8.0 + 15.0, "{title:?} {row:?}");
    Ok(())
}

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn the_edge_of_a_split_is_a_line_the_panes_touch_with_its_grip_laid_over_it() -> Result<(), Error> {
    let page = open(SPLIT)?;
    let first = bounds_of(&page, "first");
    let second = bounds_of(&page, "second");
    let handle = bounds_of(&page, "side/handle");
    // Between the panes there is one point, the line, and no room beside it: the ground of the pane
    // touches it, and so does the other's.
    assert_eq!(second.x, first.right() + 1.0);
    // The grip is as wide as a finger and stands on the line, over both panes, taking no room.
    assert_eq!(handle.w, 7.0);
    assert_eq!(middle(handle).0, first.right() + 0.5);
    assert_eq!(handle.y, first.y);
    assert_eq!(handle.h, first.h);
    // The same when the sized pane is the last.
    let at_end = open(&format!("S.edge = \"end\"\n{SPLIT}"))?;
    let (first, second, handle) = (
        bounds_of(&at_end, "first"),
        bounds_of(&at_end, "second"),
        bounds_of(&at_end, "side/handle"),
    );
    // (The pane that is sized is the second, at the end: the line is on its near side.)
    assert_eq!(second.x, first.right() + 1.0);
    assert_eq!(middle(handle).0, second.x - 0.5);
    // And the grip takes a press at either side of the line: the first of its seven points is one.
    let mut page = at_end;
    page.drag_between(
        pencere_view::Point::new(handle.x + 0.5, 200.0),
        pencere_view::Point::new(handle.x - 19.5, 200.0),
    )?;
    assert_eq!(bounds_of(&page, "second").w, 260.0);
    Ok(())
}

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn a_vertical_rule_in_a_row_is_as_tall_as_the_row() -> Result<(), Error> {
    let page = open(
        r#"
view = function(u)
    return pencere.div():row():items_center():gap(10):h(24)
        :child(pencere.text("main"))
        :child(u:rule("y"):id("down"))
        :child(pencere.text("3 changed"))
end
"#,
    )?;
    let rule = bounds_of(&page, "down");
    assert_eq!((rule.w, rule.h), (1.0, 24.0));
    Ok(())
}

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn the_middle_of_a_status_bar_is_the_middle_of_the_bar_whatever_stands_at_its_sides()
-> Result<(), Error> {
    let page = open(
        r#"
view = function(u)
    return u:status("status", {
        start = { { key = "branch", words = "main", press = true } },
        center = { { key = "saved", words = "Saved", press = true } },
        finish = {
            { key = "pos", words = "Ln 12, Col 4", press = true },
            { key = "lang", words = "Lua", press = true },
        },
    })
end
"#,
    )?;
    let bar = bounds_of(&page, "status");
    let saved = bounds_of(&page, "status/item/saved");
    // (A box is laid out on whole pixels: half a point is the least the middle can be off.)
    assert!(
        (middle(saved).0 - middle(bar).0).abs() <= 0.5,
        "{bar:?} {saved:?}"
    );
    // The first group is at the start and the last at the end of the bar (inside its padding of 4).
    let (branch, lang) = (
        bounds_of(&page, "status/item/branch"),
        bounds_of(&page, "status/item/lang"),
    );
    assert_eq!(branch.x, bar.x + 4.0);
    assert_eq!(lang.right(), bar.right() - 4.0);
    // Each is as tall as the bar, as the items of a bar are.
    assert_eq!(saved.h, bar.h);
    Ok(())
}

/// The first two lines of the guides of a level of a tree go through the middle of the arrow of the
/// node above: the guide of level k is a point wide in the middle of the arrow cell that starts there.
#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn a_guide_of_a_tree_goes_through_the_middle_of_the_arrow_of_the_node_above() -> Result<(), Error> {
    let page = open(
        r#"
S.kids = {
    src = { "src/a.lua", "src/lib" },
    ["src/lib"] = { "src/lib/x.lua" },
}
S.state = { expanded = { src = true, ["src/lib"] = true }, cursor = nil }
view = function(u)
    return pencere.div():size_full()
        :child(u:tree("files", { roots = { "src" }, state = S.state, height = 24,
            children = function(key) return S.kids[key] end,
            item = function(key) return { title = string.match(key, "[^/]+$") } end }))
end
"#,
    )?;
    let row = bounds_of(&page, "files/list/row/src/lib/x.lua");
    // What the row's own padding leaves, from where its levels start.
    let start = row.x + 8.0;
    let mut guides: Vec<f32> = page
        .list()
        .items
        .iter()
        .filter_map(|item| match item {
            pencere_view::Paint::Quad(quad)
                if quad.rect.w == 1.0 && quad.rect.y == row.y && quad.rect.h == row.h =>
            {
                Some(quad.rect.x + 0.5)
            }
            _ => None,
        })
        .collect();
    guides.sort_by(f32::total_cmp);
    // A node of depth 2 has two guides: through the arrows (16 across, the middle 8 in) of the nodes of
    // depths 0 and 1, which stand a level (12) apart. (A box is laid out on whole pixels: at a scale of 1
    // the point's line is half a point past the middle at the most.)
    assert_eq!(guides.len(), 2, "{guides:?}");
    for (guide, middle) in guides.iter().zip([start + 8.0, start + 12.0 + 8.0]) {
        assert!((guide - middle).abs() <= 0.5, "{guides:?} from {start}");
    }
    Ok(())
}

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn a_button_with_an_icon_has_as_much_of_its_padding_seen_on_the_left_as_on_the_right()
-> Result<(), Error> {
    let page = open(
        r#"
view = function(u)
    return pencere.div():row():gap(8)
        :child(u:button("with", { title = "Revert", icon = "chevron_left" }))
        :child(u:button("without", { title = "Revert" }))
end
"#,
    )?;
    let (with, without) = (bounds_of(&page, "with"), bounds_of(&page, "without"));
    // The icon (15), the gap (6) and the glyph's empty left side (5.25 of 16 of 15) are what the icon
    // adds: a chevron draws from a third of its box in, and the button's padding takes that off, so
    // that what is seen of it on the left is the padding the right has.
    let added = with.w - without.w;
    let expected = 15.0 + 6.0 - 5.25 * 15.0 / 16.0;
    // (A width is whole pixels.)
    assert!((added - expected).abs() <= 0.5, "{added} {expected}");
    Ok(())
}

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn the_rows_of_a_palette_and_a_picker_start_their_words_where_the_words_of_the_field_start()
-> Result<(), Error> {
    let field_text = |page: &Headless, name: &str| {
        page.outline()
            .fields
            .iter()
            .find(|field| field.id == pencere_view::Id::named(name))
            .unwrap_or_else(|| panic!("no field {name}"))
            .text
            .x
    };
    let mut palette = open(
        r#"
S.items = { { key = "save", title = "Save File" }, { key = "close", title = "Close Tab" } }
S.state = { query = "", cursor = nil }
view = function(u)
    return u:palette("palette", { items = S.items, state = S.state, label = "Command palette", hint = "Type a command" })
end
"#,
    )?;
    palette.advance(0.3)?;
    assert_eq!(
        words_at(&palette, "Save File").x,
        field_text(&palette, "palette/input/field")
    );
    let mut picker = open(
        r#"
S.items = { { key = "bug", title = "Bug" }, { key = "api", title = "API" } }
S.state = { query = "" }
view = function(u)
    return pencere.div():p(20):gap(8)
        :child(u:button("labels", { title = "Labels" }))
        :child(u:picker("picker", { anchor = "labels", items = S.items, state = S.state, label = "Labels", hint = "Change labels" }))
end
"#,
    )?;
    picker.advance(0.3)?;
    assert_eq!(
        words_at(&picker, "Bug").x,
        field_text(&picker, "picker/input/field")
    );
    Ok(())
}

// --- A box that scrolls, without its bar -----------------------------------------------------------

/// The soft edge, left, above, right, below, of the first words drawn inside the element named `name`.
fn fade_in(page: &Headless, name: &str) -> Option<[f32; 4]> {
    let room = page.bounds(name).expect("a box");
    page.list()
        .items
        .iter()
        .find_map(|item| match item {
            Paint::Text(run) if room.contains(run.origin.x, run.origin.y + 1.0) => {
                Some(run.clip.fade.map(|fade| fade.widths))
            }
            _ => None,
        })
        .expect("words in the box")
}

/// How many knobs of a bar are drawn in the element named `name`.
fn knobs_in(page: &Headless, name: &str) -> usize {
    let room = page.bounds(name).expect("a box");
    page.list()
        .items
        .iter()
        .filter(|item| {
            matches!(item, Paint::Quad(quad)
                if quad.rect.w.min(quad.rect.h) <= 9.0
                    && quad.rect.w.max(quad.rect.h) > 12.0
                    && inside(quad.rect, room)
                    && quad.fill.is_some_and(|fill| fill.alpha > 0.3 && fill.alpha < 0.5))
        })
        .count()
}

const MANY_TABS: &str = r#"
view = function(u)
    local items = {}
    for n = 1, 12 do items[n] = { key = "t" .. n, title = "tab number " .. n } end
    return pencere.div():w(400):child(u:tabs("tabs", { items = items, active = S.active or "t1", scrollbar = S.scrollbar, fade = S.fade }))
        :child(pencere.text("has " .. tostring(pencere.has("ui.tabs.scrollbar")) .. tostring(pencere.has("ui.tabs.fade"))))
end
"#;

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn a_strip_of_tabs_has_no_bar_thins_out_where_it_goes_on_and_a_wheel_turns_it_across()
-> Result<(), Error> {
    let mut page = open(MANY_TABS)?;
    assert!(said(&page, "has truetrue"));
    let across = |page: &Headless| {
        page.scroll_extent("tabs/strip")
            .map(|extent| extent.offset.x)
            .expect("the strip scrolls")
    };
    let extent = page.scroll_extent("tabs/strip").expect("the strip scrolls");
    assert!(extent.content.w > extent.view.w, "{extent:?}");
    assert_eq!(fade_in(&page, "tabs/strip"), Some([0.0, 0.0, 22.0, 0.0]));
    // The wheel turned down, as a mouse's is, goes across; and a strip that has no bar shows none.
    page.wheel("tabs/strip", 0.0, 120.0)?;
    assert_eq!(across(&page), 120.0);
    assert_eq!(fade_in(&page, "tabs/strip"), Some([22.0, 0.0, 22.0, 0.0]));
    assert_eq!(knobs_in(&page, "tabs/strip"), 0);
    page.wheel("tabs/strip", 0.0, 5000.0)?;
    assert_eq!(fade_in(&page, "tabs/strip"), Some([22.0, 0.0, 0.0, 0.0]));
    // Back, and by the fingers of a trackpad, which the strip leaves where it is.
    page.wheel("tabs/strip", 0.0, -5000.0)?;
    assert_eq!(across(&page), 0.0);
    let room = page.bounds("tabs/strip").expect("the strip");
    let at = pencere_view::Point::new(room.x + room.w / 2.0, room.y + room.h / 2.0);
    page.trackpad_at(at, 0.0, 0.0, pencere_view::Phase::Begin)?;
    page.trackpad_at(at, 0.0, 60.0, pencere_view::Phase::Move)?;
    assert_eq!(
        across(&page),
        0.0,
        "a trackpad's fingers going down are not the strip's"
    );
    // The words that are the page's.
    let why = failing(
        r#"
view = function(u)
    return u:tabs("tabs", { items = {}, scrollbar = "thin" })
end
"#,
    );
    assert!(why.contains("\"auto\" or \"none\""), "{why}");
    Ok(())
}

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn a_strip_of_tabs_takes_the_system_s_bar_and_a_fade_of_its_own_if_it_is_told() -> Result<(), Error>
{
    let mut page = open(&format!("S.scrollbar, S.fade = \"auto\", 40\n{MANY_TABS}"))?;
    assert!(said(&page, "has truetrue"));
    assert_eq!(fade_in(&page, "tabs/strip"), Some([0.0, 0.0, 40.0, 0.0]));
    page.wheel("tabs/strip", 100.0, 0.0)?;
    assert_eq!(knobs_in(&page, "tabs/strip"), 1, "the system's bar");
    let page = open(&format!("S.fade = 0\n{MANY_TABS}"))?;
    assert_eq!(fade_in(&page, "tabs/strip"), None, "0 is none");
    Ok(())
}

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn a_list_and_a_grid_say_their_bar_is_none_where_the_page_says_so() -> Result<(), Error> {
    let mut page = open(
        r#"
view = function(u)
    local items = {}
    for n = 1, 60 do items[n] = { key = "r" .. n, title = "row number " .. n } end
    local function cell(row, column) return "r" .. row end
    return pencere.div():row():gap(8):h(200)
        :child(pencere.div():w(180):h_full():child(u:list("plain", { items = items })))
        :child(pencere.div():w(180):h_full():child(u:list("none", { items = items, scrollbar = "none" })))
        :child(pencere.div():w(220):h_full():child(u:grid("grid", { columns = { { key = "a", title = "a" } }, count = 80, cell = cell, scrollbar = "none" })))
        :child(pencere.div():w(220):h_full():child(u:grid("sys", { columns = { { key = "a", title = "a" } }, count = 80, cell = cell })))
end
"#,
    )?;
    for name in ["plain", "none", "grid", "sys"] {
        page.wheel(name, 0.0, 80.0)?;
    }
    assert!(knobs_in(&page, "plain") >= 1, "the list's own bar");
    assert!(knobs_in(&page, "sys") >= 1, "the grid's own bar");
    assert_eq!(knobs_in(&page, "none"), 0);
    assert_eq!(knobs_in(&page, "grid"), 0);
    let offset = page.scroll_extent("none").expect("it scrolls").offset.y;
    assert!(offset > 0.0, "the list with no bar scrolled: {offset}");
    let offset = page
        .scroll_extent("grid/body")
        .expect("it scrolls")
        .offset
        .y;
    assert!(offset > 0.0, "the grid with no bar scrolled: {offset}");
    let why = failing(
        r#"
view = function(u)
    return u:list("l", { items = {}, scrollbar = "thin" })
end
"#,
    );
    assert!(why.contains("\"auto\" or \"none\""), "{why}");
    Ok(())
}

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn a_turn_of_the_wheel_a_strip_of_tabs_cannot_make_is_left_to_the_page() -> Result<(), Error> {
    let mut page = Headless::script(
        r#"
local ui = require("@pencere/ui")
local u = ui.new()
local said = "none"
local items = {}
for n = 1, 12 do items[n] = { key = "t" .. n, title = "tab number " .. n } end
local few = { { key = "a", title = "One" }, { key = "b", title = "Two" } }
return {
    render = function(size, now, reduce_motion)
        u:begin(size, now, reduce_motion)
        local root = pencere.div():size_full():col()
            :child(pencere.div():w(400):child(u:tabs("long", { items = items, active = "t1" })))
            :child(pencere.div():w(400):child(u:tabs("short", { items = few, active = "a" })))
            :child(pencere.text(said):id("said"))
        return u:finish(root)
    end,
    settle = function()
        return u:settle()
    end,
    handle = function(event)
        local reply, _, taken = u:handle(event)
        if event.type == "wheel" then
            said = "taken " .. tostring(taken)
            reply = true
        end
        return reply
    end,
}
"#,
    )
    .size(800.0, 300.0)
    .open()?;
    // A turn the strip can make is the strip's (taken); one at its end, one over a strip that fits, and
    // one that is the page's own (the strip's scrolling is not told as a wheel).
    page.wheel("long/strip", 0.0, 100.0)?;
    assert!(page.says("taken true"), "{:?}", page.words());
    page.wheel("long/strip", 0.0, 9000.0)?;
    page.wheel("long/strip", 0.0, 100.0)?;
    assert!(page.says("taken false"), "at the end: {:?}", page.words());
    page.wheel("long/strip", 0.0, -100.0)?;
    assert!(page.says("taken true"), "and back: {:?}", page.words());
    page.wheel("short/strip", 0.0, 100.0)?;
    assert!(page.says("taken false"), "it fits: {:?}", page.words());
    Ok(())
}

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn the_tab_in_front_is_brought_into_view_clear_of_the_edge_that_thins_out() -> Result<(), Error> {
    let room = |page: &Headless| {
        let strip = page.bounds("tabs/strip").expect("the strip");
        let tab = page.bounds("tabs/tab/t6").expect("the tab");
        (tab.x - strip.x, strip.right() - tab.right())
    };
    // The way in from the right: the tab stands a fade in from the edge, and is whole.
    let mut page = open(&format!("S.active = \"t6\"\n{MANY_TABS}"))?;
    page.advance(0.5)?;
    let (left, right) = room(&page);
    assert!(
        left >= 21.5 && right >= 21.5,
        "clear of both ends: {left} {right}"
    );
    // The fade the page says is the room the tab is given, and none is as it was: at the edge.
    let mut page = open(&format!("S.active, S.fade = \"t6\", 40\n{MANY_TABS}"))?;
    page.advance(0.5)?;
    let (_, right) = room(&page);
    assert!((right - 40.0).abs() < 0.5, "a fade of 40: {right}");
    let mut page = open(&format!("S.active, S.fade = \"t6\", 0\n{MANY_TABS}"))?;
    page.advance(0.5)?;
    let (_, right) = room(&page);
    assert!(
        right.abs() < 0.5,
        "no fade: at the edge, as it was: {right}"
    );
    Ok(())
}

// --- The family of lists ------------------------------------------------------------------------------

/// A list with a heading at each end and a row that is turned off: what the keys and the pointer do to
/// each of the three.
const KEYED_LIST: &str = r#"
S.items = {
    { key = "head", title = "Group", selectable = false },
    { key = "a", title = "Alpha" },
    { key = "off", title = "Beta", enabled = false },
    { key = "c", title = "Gamma" },
    { key = "tail", title = "More", selectable = false },
}
S.state = { cursor = nil, marks = {} }
view = function(u)
    return pencere.div():size_full():gap(4)
        :child(u:list("results", { items = S.items, state = S.state, height = 24, multi = true, key_map = S.map }))
end
"#;

fn lines_that_start(page: &Headless, start: &str) -> usize {
    log(page)
        .iter()
        .filter(|line| line.starts_with(start))
        .count()
}

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn a_row_that_is_turned_off_holds_the_cursor_and_is_neither_opened_nor_marked() -> Result<(), Error>
{
    let mut page = open(KEYED_LIST)?;
    page.press("tab")?;
    page.press("down")?;
    page.press("down")?;
    assert_eq!(
        log(&page),
        [
            "results select how=key key=a",
            "results select how=key key=off"
        ],
        "the cursor goes to the row that is turned off"
    );
    page.press("enter")?;
    page.press("space")?;
    page.double_click("results/row/off")?;
    let off = page.bounds("results/row/off").expect("the row");
    let (x, y) = middle(off);
    page.click_holding(
        pencere_view::Point::new(x, y),
        Mods {
            control: true,
            ..Mods::default()
        },
    )?;
    assert_eq!(
        lines_that_start(&page, "results open"),
        0,
        "{:?}",
        log(&page)
    );
    assert_eq!(
        lines_that_start(&page, "results mark"),
        0,
        "{:?}",
        log(&page)
    );
    assert!(
        accessible(&page, "results/row/off").state.selected,
        "the pointer chose it"
    );
    // The rows next to it do both.
    page.press("down")?;
    page.press("enter")?;
    assert_eq!(
        log(&page).last().map(String::as_str),
        Some("results open how=key key=c with=enter")
    );
    page.press("space")?;
    assert_eq!(
        lines_that_start(&page, "results mark"),
        1,
        "{:?}",
        log(&page)
    );
    Ok(())
}

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn a_heading_is_passed_by_every_key_and_chosen_by_no_press() -> Result<(), Error> {
    let mut page = open(KEYED_LIST)?;
    page.press("tab")?;
    page.press("up")?;
    assert_eq!(
        log(&page),
        ["results select how=key key=c"],
        "the last row is a heading: the cursor goes to the one before it"
    );
    page.press("down")?;
    assert_eq!(
        log(&page).len(),
        1,
        "no row past the last that can be chosen"
    );
    page.press("home")?;
    assert_eq!(
        log(&page).last().map(String::as_str),
        Some("results select how=key key=a"),
        "the first row is a heading"
    );
    page.press("up")?;
    assert_eq!(log(&page).len(), 2, "nor one before the first");
    page.press("end")?;
    assert_eq!(
        log(&page).last().map(String::as_str),
        Some("results select how=key key=c")
    );
    page.click("results/row/head")?;
    page.click("results/row/tail")?;
    page.double_click("results/row/tail")?;
    assert_eq!(log(&page).len(), 3, "a press on a heading says nothing");
    for name in ["results/row/head", "results/row/tail"] {
        let heading = accessible(&page, name);
        assert_eq!(heading.role, AccessibleRole::Group, "{name}");
        assert!(!heading.state.selected, "{name}");
    }
    Ok(())
}

/// A key that makes an accent (⇧3 on a Turkish keyboard, the caret) is no key of a list's: not the list's
/// `3`, which the page named in its `key_map`, and not the page's, which reads `event.key` itself.
#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn a_dead_press_is_no_key_of_a_list_whatever_its_key_map_names() -> Result<(), Error> {
    let mut page =
        open(&KEYED_LIST.replace("S.state =", "S.map = { [\"3\"] = \"down\" }\nS.state ="))?;
    page.press("tab")?;
    page.press("3")?;
    assert_eq!(log(&page), ["results select how=key key=a"]);
    // ⇧3 on a Turkish keyboard: the key the list is told is the key `dead`, and it goes nowhere.
    let shift = Mods {
        shift: true,
        ..Mods::default()
    };
    page.key(Press::new(Key::Dead('3'), shift).with_base('3'))?;
    assert_eq!(
        log(&page),
        ["results select how=key key=a"],
        "the cursor stays where it is"
    );
    // The key that does type a 3 moves it again.
    page.press("3")?;
    assert_eq!(log(&page).len(), 2, "{:?}", log(&page));
    Ok(())
}

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn the_key_that_opens_a_row_is_said_and_only_the_page_gives_the_space_bar_to_open()
-> Result<(), Error> {
    let mut page = open(&KEYED_LIST.replace(
        "S.state =",
        "S.map = { space = \"open\", [\"ctrl+o\"] = \"open\", [\"ctrl+n\"] = \"down\", [\"ctrl+p\"] = \"up\" }\nS.state =",
    ))?;
    page.press("tab")?;
    page.press("ctrl+n")?;
    assert_eq!(log(&page), ["results select how=key key=a"]);
    page.press("enter")?;
    page.press("space")?;
    page.press("ctrl+o")?;
    assert_eq!(
        log(&page)[1..],
        [
            "results open how=key key=a with=enter",
            "results open how=key key=a with=space",
            "results open how=key key=a with=ctrl+o"
        ],
        "the page knows which key opened it, and the space bar opens where the page says so"
    );
    page.press("ctrl+p")?;
    page.press("ctrl+x")?;
    assert_eq!(
        log(&page).len(),
        4,
        "a heading is before it, and ctrl+x is no key of the list's"
    );
    page.press("ctrl+n")?;
    assert_eq!(
        log(&page).last().map(String::as_str),
        Some("results select how=key key=off")
    );
    // Where the page says nothing the space bar marks, as it did.
    let mut page = open(KEYED_LIST)?;
    page.press("tab")?;
    page.press("down")?;
    page.press("space")?;
    assert_eq!(lines_that_start(&page, "results open"), 0);
    assert_eq!(lines_that_start(&page, "results mark"), 1);
    Ok(())
}

/// A tree whose `src/lib` is turned off.
const TREE_OFF: &str = r#"
S.kids = {
    src = { "src/a.lua", "src/lib" },
    ["src/lib"] = { "src/lib/x.lua" },
}
S.state = { expanded = {}, cursor = nil }
view = function(u)
    return pencere.div():size_full()
        :child(u:tree("files", { roots = { "src" }, state = S.state, height = 24,
            children = function(key) return S.kids[key] end,
            item = function(key)
                return { title = string.match(key, "[^/]+$"), enabled = key ~= "src/lib" and true or false }
            end }))
end
"#;

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn a_press_on_the_folder_that_is_chosen_opens_or_closes_it_and_one_that_is_off_stays_as_it_is()
-> Result<(), Error> {
    let mut page = open(TREE_OFF)?;
    page.click("files/list/row/src")?;
    assert!(page.says("a.lua"));
    page.click("files/list/row/src")?;
    assert!(
        !page.says("a.lua"),
        "a press on the folder that is chosen closes it"
    );
    page.click("files/list/row/src")?;
    assert!(page.says("a.lua"), "and opens it");
    assert_eq!(
        log(&page),
        [
            "files expand key=src open=true",
            "files expand key=src open=false",
            "files expand key=src open=true"
        ]
    );
    page.click("files/list/row/src/lib")?;
    assert!(
        page.bounds("files/chevron/src/lib").is_none(),
        "a folder that is turned off has no arrow to press"
    );
    page.press("right")?;
    page.press("enter")?;
    assert!(
        !page.says("x.lua"),
        "a folder that is turned off is not opened"
    );
    assert_eq!(
        lines_that_start(&page, "files expand"),
        3,
        "{:?}",
        log(&page)
    );
    Ok(())
}

/// The items every one of the five lists is given: a heading, a row that is the page's "current", a
/// tip on each, and a carry on the first. `seen` is the page's own row.
const FAMILY_ITEMS: &str = r#"
S.items = {
    { key = "head", title = "Group", selectable = false },
    { key = "a", title = "Alpha", tip = "tip Alpha", carry = { text = "carry Alpha" } },
    { key = "b", title = "Beta", tip = "tip Beta" },
    { key = "c", title = "Gamma", tip = "tip Gamma" },
}
S.state = { cursor = "a", marks = {}, query = "", expanded = {} }
local MAP = { ["ctrl+n"] = "down", ["ctrl+p"] = "up" }
local function seen(item, index, look)
    return pencere.text("R " .. item.title .. (look.current and " current" or "") .. (look.selected and " chosen" or ""))
end
"#;

/// One of the five: what it is called, the page that draws it with what the family takes (`seen` for its
/// rows, "b" as the current, the keys of `MAP`), the name of its rows, and what a person does to give it
/// the keyboard.
struct Listed {
    name: &'static str,
    view: String,
    rows: &'static str,
    give_keys: fn(&mut Headless) -> Result<(), Error>,
}

fn family() -> Vec<Listed> {
    fn tab(page: &mut Headless) -> Result<(), Error> {
        page.press("tab").map(drop)
    }
    fn nothing(page: &mut Headless) -> Result<(), Error> {
        page.advance(0.3)
    }
    fn editor(page: &mut Headless) -> Result<(), Error> {
        page.focus_editor("doc")?;
        page.advance(0.3)
    }
    let own = "row = seen, current = \"b\", key_map = MAP";
    vec![
        Listed {
            name: "list",
            view: format!(
                r#"view = function(u)
    return pencere.div():size_full():child(u:list("w", {{ items = S.items, state = S.state, height = 24, {own} }}))
end"#
            ),
            rows: "w/row",
            give_keys: tab,
        },
        Listed {
            name: "tree",
            view: format!(
                r#"view = function(u)
    local by = {{}}
    for _, item in S.items do by[item.key] = item end
    return pencere.div():size_full():child(u:tree("w", {{ roots = {{ "head", "a", "b", "c" }}, state = S.state, height = 24,
        children = function() return nil end, item = function(key) return by[key] end, {own} }}))
end"#
            ),
            rows: "w/list/row",
            give_keys: tab,
        },
        Listed {
            name: "palette",
            view: format!(
                r#"view = function(u)
    return pencere.div():size_full():child(u:palette("w", {{ items = S.items, state = S.state, label = "Items", {own} }}))
end"#
            ),
            rows: "w/list/row",
            give_keys: nothing,
        },
        Listed {
            name: "picker",
            view: format!(
                r#"view = function(u)
    return pencere.div():size_full():p(20):child(u:button("anchor", {{ title = "Anchor" }}))
        :child(u:picker("w", {{ anchor = "anchor", items = S.items, state = S.state, label = "Items", {own} }}))
end"#
            ),
            rows: "w/list/row",
            give_keys: nothing,
        },
        Listed {
            name: "completions",
            view: format!(
                r#"view = function(u)
    return pencere.div():size_full():gap(6):child(pencere.editor("doc", {{}}):label("Notes"):w_full():h(120))
        :child(u:completions("w", {{ editor = "doc", items = S.items, state = S.state, {own} }}))
end"#
            ),
            rows: "w/list/row",
            give_keys: editor,
        },
    ]
}

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn each_of_the_five_lists_takes_the_row_the_current_the_keys_the_tip_the_carry_and_the_heading()
-> Result<(), Error> {
    use pencere_view::Point;
    for Listed {
        name,
        view,
        rows,
        give_keys,
    } in family()
    {
        let mut page = open(&format!("{FAMILY_ITEMS}{view}"))?;
        give_keys(&mut page)?;
        // The page's row is what is drawn, with what the list knows of the row.
        assert!(said(&page, "R Alpha chosen"), "{name}: {:?}", page.words());
        assert!(said(&page, "R Beta current"), "{name}: {:?}", page.words());
        assert!(
            said(&page, "R Gamma") && !said(&page, "R Gamma chosen"),
            "{name}: {:?}",
            page.words()
        );
        // The page's keys, with a modifier, move the cursor; a heading is passed by.
        page.press("ctrl+n")?;
        assert!(
            said(&page, "R Beta current chosen"),
            "{name}: {:?}",
            page.words()
        );
        page.press("ctrl+n")?;
        assert!(said(&page, "R Gamma chosen"), "{name}: {:?}", page.words());
        page.press("ctrl+p")?;
        page.press("ctrl+p")?;
        page.press("ctrl+p")?;
        assert!(
            said(&page, "R Alpha chosen") && !said(&page, "R Group chosen"),
            "{name}: {:?}",
            page.words()
        );
        let heading = accessible(&page, &format!("{rows}/head"));
        assert_eq!(heading.role, AccessibleRole::Group, "{name}");
        assert_eq!(
            page.audit(),
            [],
            "{name}: {}",
            crate::audit::report(&page.audit())
        );
        // The tip and the carry of an item are its row's.
        let tips: Vec<&str> = page
            .outline()
            .tips
            .iter()
            .map(|tip| tip.words.as_str())
            .collect();
        assert!(
            tips.iter().any(|tip| tip.contains("tip Beta")),
            "{name}: {tips:?}"
        );
        page.drag_out(&format!("{rows}/a"), Point::new(5000.0, 400.0))?;
        let [carry] = page.carries() else {
            panic!("{name}: one drag out of the view: {:?}", page.carries());
        };
        assert_eq!(
            carry.carry,
            pencere_view::Carry::text("carry Alpha"),
            "{name}"
        );
    }
    Ok(())
}

/// The library's lists that stand on `u:list`: a list made of a list says so here, and a fifth that
/// does is one this test does not know until it is in `family()`.
#[test]
fn the_lists_that_stand_on_the_list_are_those_the_family_test_knows() {
    let mut made = 0;
    for file in [
        "lists",
        "structure",
        "controls",
        "grid",
        "layers",
        "basic",
        "commands",
        "find",
        "editor_menu",
    ] {
        let path = format!("@pencere/ui/{file}.luau");
        let source = pencere_sandbox::library::source(&path)
            .unwrap_or_else(|| panic!("{path} is a module of the library"));
        made += source
            .lines()
            .filter(|line| !line.trim_start().starts_with("--") && line.contains("u:list("))
            .count();
    }
    assert_eq!(
        made,
        family().len() - 1,
        "a component of the library that makes a list of `u:list` takes what the list's contract says: \
         add it to `family()`, which the contract test above goes through"
    );
}

/// A page that writes down the keys (and the commands) the library did not take, to be read with [`left`]:
/// what the library leaves to the page is what the page does with, as moving the keyboard on from the
/// first row of a list to the field above it.
const LEFT_KEYS: &str = r#"
S.left = {}
on_event = function(event, _, taken)
    if (event.type == "key" or event.type == "command") and not taken then
        table.insert(S.left, tostring(event.key or event.id))
        return true
    end
end
finish = function(_, root)
    root:child(pencere.text(table.concat(S.left, ",")):id("left"))
end
"#;

/// The keys the library left to the page, as the page wrote them down ([`LEFT_KEYS`]).
fn left(page: &Headless) -> String {
    page.words_in("left").join("")
}

/// A key that is the list's to use but moves its cursor nowhere (up from the first row, down from the
/// last) is not the list's: it goes on to the page, which moves the keyboard to the field above. The
/// tree, which has a list inside, does as the list does; a palette, a picker and completions have a
/// field or an editor above their list, and keep what their list does not use: the keys are theirs
/// (the completions' are commands while they are there) and the caret of the editor stays.
#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn a_list_and_a_tree_leave_to_the_page_the_key_that_moves_their_cursor_nowhere_and_the_rest_keep_it()
-> Result<(), Error> {
    let mut cases: Vec<(&str, Headless, bool)> = Vec::new();
    for Listed {
        name,
        view,
        give_keys,
        ..
    } in family()
    {
        let mut page = open(&format!("{FAMILY_ITEMS}{LEFT_KEYS}{view}"))?;
        give_keys(&mut page)?;
        cases.push((name, page, matches!(name, "list" | "tree")));
    }
    // A picker with no field of its own: its list has the keyboard, and a key the list leaves goes up to
    // the picker, which keeps it.
    let mut bare = open(&format!(
        "{FAMILY_ITEMS}{LEFT_KEYS}{}",
        family()
            .into_iter()
            .find(|listed| listed.name == "picker")
            .expect("the picker")
            .view
            .replace("label = \"Items\"", "label = \"Items\", search = false")
    ))?;
    bare.advance(0.3)?;
    assert!(bare.bounds("w/input").is_none(), "no field of its own");
    if keys_at(&bare) != "keys at w/list in page" {
        bare.press("tab")?;
    }
    assert_eq!(keys_at(&bare), "keys at w/list in page");
    cases.push(("picker with no field", bare, false));
    for (name, mut page, leaves) in cases {
        let editing = page.editor("doc").is_some();
        if editing {
            page.insert_text("one\ntwo")?;
        }
        let caret = format!("{:?}", page.editor("doc").map(|buffer| buffer.selection()));
        assert!(said(&page, "R Alpha chosen"), "{name}: {:?}", page.words());
        // Up from the first row that is not a heading.
        page.press("up")?;
        assert!(said(&page, "R Alpha chosen"), "{name}: {:?}", page.words());
        assert_eq!(left(&page), if leaves { "up" } else { "" }, "{name}");
        // Keys that move the cursor are the list's.
        page.press("down")?;
        page.press("down")?;
        assert!(said(&page, "R Gamma chosen"), "{name}: {:?}", page.words());
        assert_eq!(left(&page), if leaves { "up" } else { "" }, "{name}");
        // Down from the last row.
        page.press("down")?;
        assert!(said(&page, "R Gamma chosen"), "{name}: {:?}", page.words());
        assert_eq!(left(&page), if leaves { "up,down" } else { "" }, "{name}");
        assert_eq!(
            format!("{:?}", page.editor("doc").map(|buffer| buffer.selection())),
            caret,
            "{name}: the editor's caret stays where it was"
        );
        // A picker with no field has the keys of home and end for its list as well.
        if name == "picker with no field" {
            for key in ["end", "home", "home"] {
                page.press(key)?;
            }
            assert!(said(&page, "R Alpha chosen"), "{name}: {:?}", page.words());
            assert_eq!(left(&page), "", "{name}");
        }
    }
    Ok(())
}

/// What a list uses no key of: it is the page's whether the key is one of the list's own or one the page
/// mapped to it (`k`), and whether the list has rows to move on or not.
#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn a_list_leaves_to_the_page_each_key_that_goes_nowhere_and_keeps_each_that_goes()
-> Result<(), Error> {
    let page_of_rows = |rows: &str, count: &str, cursor: &str| {
        format!(
            r#"{LEFT_KEYS}
S.items = {{ {rows} }}
S.state = {{ cursor = "{cursor}", marks = {{}} }}
view = function(u)
    return pencere.div():size_full():gap(4)
        :child(u:button("before", {{ title = "Before" }}))
        :child(u:list("l", {{ items = S.items, state = S.state, height = 24, key_map = {{ k = "up" }}, count = {count} }}))
end
"#
        )
    };
    let rows = r#"{ key = "head", title = "Group", selectable = false },
    { key = "a", title = "Alpha" }, { key = "b", title = "Beta" }, { key = "c", title = "Gamma" }"#;
    let mut page = open(&page_of_rows(rows, "nil", "a"))?;
    page.press("tab")?;
    page.press("tab")?;
    assert_eq!(keys_at(&page), "keys at l in page");
    for key in ["up", "home", "page_up", "k"] {
        page.press(key)?;
    }
    assert_eq!(left(&page), "up,home,page_up,k");
    assert!(log(&page).is_empty(), "{:?}", log(&page));
    // The cursor goes to the last row by `end`, and no further by what goes down.
    page.press("end")?;
    assert_eq!(log(&page), ["l select how=key key=c"]);
    for key in ["down", "end", "page_down"] {
        page.press(key)?;
    }
    assert_eq!(left(&page), "up,home,page_up,k,down,end,page_down");
    // A key that goes somewhere is the list's: it is not left, and says where it went.
    page.press("k")?;
    page.press("page_up")?;
    assert_eq!(
        log(&page),
        [
            "l select how=key key=c",
            "l select how=key key=b",
            "l select how=key key=a"
        ]
    );
    assert_eq!(left(&page), "up,home,page_up,k,down,end,page_down");
    // A list with no rows has no cursor to move: every key is the page's.
    let mut empty = open(&page_of_rows("", "nil", "a"))?;
    empty.press("tab")?;
    empty.press("tab")?;
    empty.press("down")?;
    empty.press("up")?;
    assert_eq!(left(&empty), "down,up");
    // A list whose rows are not all read is not at its end where the rows read end: the cursor cannot go
    // to a row the page has not read, and the key stays the list's.
    let mut lazy = open(&page_of_rows(rows, "1000", "a"))?;
    lazy.press("tab")?;
    lazy.press("tab")?;
    lazy.press("end")?;
    for _ in 0..3 {
        lazy.press("down")?;
    }
    assert_eq!(left(&lazy), "");
    assert_eq!(
        log(&lazy),
        ["l select how=key key=b", "l select how=key key=c"]
    );
    // A key that shows again the row the cursor is on, which had been scrolled out of view, did something
    // for the list: it is the list's, and the page does not have it as well.
    let many = (1..=200)
        .map(|n| format!(r#"{{ key = "k{n}", title = "Item {n}" }}"#))
        .collect::<Vec<_>>()
        .join(", ");
    let mut scrolled = open(&page_of_rows(&many, "nil", "k1"))?;
    scrolled.press("tab")?;
    scrolled.press("tab")?;
    scrolled.scroll_to("l", 2000.0)?;
    assert!(scrolled.bounds("l/row/k1").is_none());
    scrolled.press("up")?;
    scrolled.settle()?;
    assert!(
        scrolled.bounds("l/row/k1").is_some(),
        "the row is shown again"
    );
    assert_eq!(left(&scrolled), "");
    scrolled.press("up")?;
    assert_eq!(left(&scrolled), "up", "and at once more, it is the end");
    Ok(())
}

/// What a page says of the field of a component that has one: an element before the words, one after,
/// what the field is for, and the size of its words.
const FIELD_OPTIONS: &str = r#"lead = pencere.text("LEAD"), trail = { pencere.text("TRAIL"):id("trail") }, description = "What it is for.", text_size = 20"#;

/// A component of the library with a field of text of its own: the page that draws it with
/// [`FIELD_OPTIONS`] (a dialog's are in its `input`), the name of the field that takes all four, and the
/// names of its other fields, which take the size of the words.
struct Fielded {
    name: &'static str,
    view: String,
    field: &'static str,
    others: &'static [&'static str],
}

fn fielded() -> Vec<Fielded> {
    let items = r#"S.items = { { key = "a", title = "Alpha" } }
S.state = { query = "" }
"#;
    vec![
        Fielded {
            name: "palette",
            view: format!(
                r#"{items}view = function(u)
    return pencere.div():size_full():child(u:palette("w", {{ items = S.items, state = S.state, label = "Items", {FIELD_OPTIONS} }}))
end"#
            ),
            field: "w/input/field",
            others: &[],
        },
        Fielded {
            name: "picker",
            view: format!(
                r#"{items}view = function(u)
    return pencere.div():size_full():p(20):child(u:button("anchor", {{ title = "Anchor" }}))
        :child(u:picker("w", {{ anchor = "anchor", items = S.items, state = S.state, label = "Items", {FIELD_OPTIONS} }}))
end"#
            ),
            field: "w/input/field",
            others: &[],
        },
        Fielded {
            name: "dialog",
            view: format!(
                r#"view = function(u)
    return pencere.div():size_full():child(u:dialog("w", {{ title = "Name it", input = {{ label = "Name", {FIELD_OPTIONS} }},
        actions = {{ {{ key = "ok", title = "OK" }} }} }}))
end"#
            ),
            field: "w/input/field",
            others: &[],
        },
        Fielded {
            name: "find_bar",
            view: format!(
                r#"S.find = {{ query = "", replacement = "", replacing = true }}
view = function(u)
    return pencere.div():size_full():child(u:find_bar("w", {{ editor = "doc", state = S.find, {FIELD_OPTIONS} }}))
        :child(pencere.editor("doc", {{}}):label("Notes"):w_full():h(80))
end"#
            ),
            field: "w/query/field",
            others: &["w/replace/field"],
        },
    ]
}

/// A component with a field of its own, in either density, with a button as tall as a control in the
/// field's `trail`: the field's box is as tall as a control, as it is without the button.
#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn the_fields_of_the_library_stay_as_tall_as_a_control_with_a_button_in_their_trail()
-> Result<(), Error> {
    let button = r#"trail = { u:icon_button("clear", { icon = "close", label = "Clear" }) }"#;
    for (density, control) in [("regular", 26.0), ("compact", 22.0)] {
        for Fielded { name, view, .. } in fielded() {
            // The same page as `fielded()` has, with a button for the options it gives and without them.
            let with = view.replace(FIELD_OPTIONS, button).replace(
                "view = function(u)",
                &format!("options = {{ density = \"{density}\" }}\nview = function(u)"),
            );
            let without = with.replace(button, "");
            let mut heights = Vec::new();
            for view in [&without, &with] {
                let mut page = open(view)?;
                page.advance(0.3)?;
                let id = match name {
                    "find_bar" => "w/query",
                    _ => "w/input",
                };
                heights.push(bounds_of(&page, id).h);
            }
            assert_eq!(heights[0], control, "{density}: {name} without the button");
            assert_eq!(heights[1], control, "{density}: {name} with the button");
        }
    }
    Ok(())
}

/// A component with a field of its own hands the field what its page says of it. A component of the
/// library that has one the test does not know is one that has to say so here: its page gives the
/// field's `lead`, `trail`, `description` and `text_size`, and the field has them.
#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn a_component_with_a_field_gives_the_field_the_slots_and_options_the_page_says_of_it()
-> Result<(), Error> {
    for Fielded {
        name,
        view,
        field,
        others,
    } in fielded()
    {
        let mut page = open(&view)?;
        page.advance(0.3)?;
        assert!(said(&page, "LEAD"), "{name}: {:?}", page.words());
        assert!(said(&page, "TRAIL"), "{name}: {:?}", page.words());
        assert_eq!(
            accessible(&page, field).detail.description.as_deref(),
            Some("What it is for."),
            "{name}"
        );
        for field in std::iter::once(&field).chain(others) {
            let size = page
                .outline()
                .fields
                .iter()
                .find(|item| item.id == pencere_view::Id::named(field))
                .unwrap_or_else(|| panic!("{name}: no field {field}"))
                .font
                .size;
            assert_eq!(size, 20.0, "{name}: the size of the words of {field}");
        }
        assert_eq!(
            page.audit(),
            [],
            "{name}: {}",
            crate::audit::report(&page.audit())
        );
    }
    // The bar's own toggles stay in the field, and the page's `trail` stands after them.
    let mut bar = open(
        &fielded()
            .into_iter()
            .find(|fielded| fielded.name == "find_bar")
            .expect("the bar")
            .view,
    )?;
    bar.advance(0.3)?;
    let regex = bar.bounds("w/regex").expect("the bar's toggles stay");
    let trail = bar.bounds("trail").expect("the page's trail");
    assert!(trail.x >= regex.x + regex.w, "{trail:?} after {regex:?}");
    Ok(())
}

/// The library's components that have a field of text of their own: `u:input` is made in the modules of
/// the library (every one of `@pencere/ui`) as many times as the fields `fielded()` knows, so that a component that has one and is not
/// in it fails here, as one that is not a list made of `u:list` does in the test of the lists.
#[test]
fn the_components_that_have_a_field_are_those_the_field_test_knows() {
    let made: usize = pencere_sandbox::library::MODULES
        .iter()
        .filter(|(path, _)| path.starts_with("@pencere/ui/"))
        .flat_map(|(_, source)| source.lines())
        .filter(|line| !line.trim_start().starts_with("--"))
        .map(|line| line.matches("u:input(").count())
        .sum();
    assert_eq!(
        made,
        fielded()
            .iter()
            .map(|fielded| 1 + fielded.others.len())
            .sum::<usize>(),
        "a component of the library with a field of its own hands the field the page's `lead`, `trail`, \
         `description` and `text_size`: add it to `fielded()`, which the test above goes through"
    );
}

/// What the source of the tree says of a long one: its rows in view are built as it is scrolled, and
/// `item` is asked of every row it has, built or not.
#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn a_long_tree_builds_the_rows_in_view_and_asks_for_the_item_of_every_row_it_has()
-> Result<(), Error> {
    let page = open(
        r#"
S.roots = {}
for index = 1, 300 do
    table.insert(S.roots, "n" .. index)
end
S.state = { expanded = {} }
view = function(u)
    S.asked = 0
    return pencere.div():size_full():child(u:tree("w", { roots = S.roots, state = S.state, height = 24,
        children = function() return nil end,
        item = function(key)
            S.asked += 1
            return { title = key }
        end }))
end
finish = function(_, root)
    root:child(pencere.text("asked " .. S.asked):id("asked"))
end
"#,
    )?;
    assert_eq!(page.words_in("asked"), ["asked 300"]);
    assert!(page.bounds("w/list/row/n1").is_some());
    assert!(
        page.bounds("w/list/row/n250").is_none(),
        "only the rows near what is in view are built"
    );
    Ok(())
}

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn a_palette_and_a_picker_in_a_short_pane_stay_inside_it_and_show_the_rows_that_fit()
-> Result<(), Error> {
    const HEIGHT: f32 = 220.0;
    let items = "for index = 1, 30 do table.insert(S.items, { key = \"i\" .. index, title = \"Entry number \" .. index }) end\n";
    let short = |body: String| -> Result<Headless, Error> {
        Headless::script(page_of(&body)).size(800.0, HEIGHT).open()
    };
    let mut palette = short(PALETTE.replace(
        "S.state = { query = \"\", cursor = nil }",
        &format!("{items}S.state = {{ query = \"\", cursor = nil }}"),
    ))?;
    palette.click("open")?;
    palette.step()?;
    palette.advance(0.3)?;
    let mut picker = short(format!(
        "MULTI = false\nSEARCH = true\n{}",
        PICKER.replace("S.state =", &format!("{items}S.state ="))
    ))?;
    picker.click("labels")?;
    picker.step()?;
    picker.advance(0.3)?;
    for (name, page, card, list, first) in [
        (
            "palette",
            &palette,
            "palette/card",
            "palette/list",
            "palette/list/row/save",
        ),
        (
            "picker",
            &picker,
            "picker",
            "picker/list",
            "picker/list/row/bug",
        ),
    ] {
        let card = page.bounds(card).expect("the card");
        assert!(
            card.y >= 0.0 && card.y + card.h <= HEIGHT + 0.5,
            "{name}: the card stands in the pane: {card:?}"
        );
        let list = page.bounds(list).expect("the list");
        assert!(
            list.y >= card.y && list.y + list.h <= card.y + card.h + 0.5,
            "{name}: the list is in the card: {list:?} {card:?}"
        );
        let first = page.bounds(first).expect("the first row is shown");
        assert!(
            first.y >= list.y && first.y + first.h <= list.y + list.h + 0.5,
            "{name}: the first row is in the list: {first:?} {list:?}"
        );
    }
    Ok(())
}

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn the_row_of_a_tree_is_given_the_item_with_its_key_and_the_level_and_whether_it_is_open()
-> Result<(), Error> {
    let mut page = open(&TREE.replace(
        "key_map =",
        "row = function(item, index, look) return pencere.text(item.key .. \" level \" .. look.level .. \" open \" .. tostring(look.expanded) .. \" as \" .. item.title) end,\n            key_map =",
    ))?;
    assert!(
        said(&page, "src level 1 open false as src"),
        "{:?}",
        page.words()
    );
    page.click("files/list/row/src")?;
    assert!(
        said(&page, "src level 1 open true as src")
            && said(&page, "src/lib level 2 open false as lib")
            && said(&page, "src/a.lua level 2 open nil as a.lua"),
        "{:?}",
        page.words()
    );
    Ok(())
}

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn a_key_map_that_names_a_key_that_is_not_one_is_a_mistake_of_the_page() {
    let why = failing(
        r#"
view = function(u)
    return u:list("l", { items = {}, key_map = { ["ctrl+"] = "down" } })
end
"#,
    );
    assert!(why.contains("key_map") && why.contains("ctrl+"), "{why}");
}

// --- A long list as wide as its widest row ---------------------------------------------------------------

/// A box of 200 × 100 points (`PAD` points of padding on its sides) with a thousand rows of 20, row 3
/// as wide as 420 points and the others 120; each is named `r` and its number.
const WIDE_ROWS: &str = r#"
local ROWS = pencere.Rows.even(1000, 20)
local function row(index)
    local width = index == 3 and 420 or 120
    return pencere.div():id("r" .. index):row():h(20):no_shrink():child(pencere.div():w(width):h(20):no_shrink())
end
view = function(u)
    return pencere.div():col():id("L"):w(S.w or 200):h(100):px(PAD):min_h(0):scroll()
        :list(ROWS, row, WIDTH)
end
"#;

fn wide_rows(pad: u32, width: &str) -> String {
    WIDE_ROWS
        .replace("PAD", &pad.to_string())
        .replace("WIDTH", width)
}

fn content_width_of(page: &Headless, name: &str) -> f32 {
    page.scroll_extent(name).expect("it scrolls").content.w
}

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn a_long_list_is_as_wide_as_its_widest_row_and_no_narrower_once_the_row_is_not_made()
-> Result<(), Error> {
    let mut page = open(&wide_rows(0, "{ content_width = 'widest' }"))?;
    assert_eq!(
        content_width_of(&page, "L"),
        420.0,
        "row 3 is made, as wide as it is"
    );
    page.scroll_to("L", 10_000.0)?;
    assert!(page.bounds("r3").is_none(), "row 3 is not made now");
    assert_eq!(
        content_width_of(&page, "L"),
        420.0,
        "and the content is as wide as it was"
    );
    // The rows are one box, and every row's ground goes as far as the content does.
    let made = page.bounds("r500").expect("a row in view");
    assert_eq!(made.w, 420.0);
    // A list that is not asked for it is as wide as its box, and a row is as wide as it is.
    let page = open(&wide_rows(0, "nil"))?;
    assert_eq!(content_width_of(&page, "L"), 200.0);
    let page = open(&wide_rows(0, "{ content_width = 'view' }"))?;
    assert_eq!(content_width_of(&page, "L"), 200.0);
    Ok(())
}

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn the_width_a_long_list_keeps_does_not_grow_with_its_builds_in_a_box_that_has_padding()
-> Result<(), Error> {
    let mut page = open(&wide_rows(10, "{ content_width = 'widest' }"))?;
    page.scroll_to("L", 10_000.0)?;
    let first = content_width_of(&page, "L");
    assert_eq!(first, 440.0, "the row and the padding of the box");
    for step in 0..14 {
        let at = if step % 2 == 0 {
            0.0
        } else {
            10_000.0 + 40.0 * step as f32
        };
        page.scroll_to("L", at)?;
        assert_eq!(content_width_of(&page, "L"), first, "build {step}");
    }
    Ok(())
}

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn a_long_list_whose_rows_fit_its_box_says_nothing_of_the_box_and_goes_as_wide_as_the_box_does()
-> Result<(), Error> {
    // The box is the page's width, which the rows fit (row 3 is the one that does not).
    let body = wide_rows(0, "{ content_width = 'widest' }").replace(":w(S.w or 200)", ":w_full()");
    let mut page = open(&body)?;
    page.scroll_to("L", 10_000.0)?;
    let view = page.scroll_extent("L").expect("it scrolls").view.w;
    assert_eq!(content_width_of(&page, "L"), view);
    // The pane is narrowed past row 3's width and widened again: the box was never wider than its
    // rows were, so it is as wide as the pane is.
    page.scroll_to("L", 0.0)?;
    page.resize(300.0, 500.0)?;
    assert!(content_width_of(&page, "L") >= 420.0);
    page.scroll_to("L", 10_000.0)?;
    page.resize(800.0, 500.0)?;
    let view = page.scroll_extent("L").expect("it scrolls").view.w;
    assert_eq!(content_width_of(&page, "L"), view.max(420.0));
    let again = open(&wide_rows(0, "nil").replace(":w(S.w or 200)", ":w_full()"))?;
    let mut again = again;
    again.resize(300.0, 500.0)?;
    again.resize(800.0, 500.0)?;
    let view = again.scroll_extent("L").expect("it scrolls").view.w;
    assert_eq!(
        content_width_of(&again, "L"),
        view,
        "a list that is not asked is the box's"
    );
    Ok(())
}

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn a_long_list_is_told_when_its_width_is_not_one() {
    let why = failing(&wide_rows(0, "{ content_width = 'wide' }"));
    assert!(why.contains("content_width"), "{why}");
    let why = failing(&wide_rows(0, "'widest'"));
    assert!(why.contains("table of options"), "{why}");
}

/// A list and a tree of the library, each in a box of 200 × 100 points, whose rows say a long name.
const WIDE_LIBRARY: &str = r#"
local NAME = "a name that is a good deal wider than the box that holds it, as long names are"
S.items = {}
for index = 1, 400 do
    table.insert(S.items, { key = "k" .. index, title = index == 3 and NAME or ("Row " .. index) })
end
S.state = { cursor = "k2", marks = {} }
S.tree = { expanded = { a = true }, cursor = "b" }
local nodes = { a = { "b", "long" }, b = nil, long = nil }
local titles = { a = "Folder", b = "b.txt", long = NAME }
view = function(u)
    local box = pencere.div():col():w(200):h(100)
    if S.tree_page then
        return box:child(u:tree("w", {
            roots = { "a" },
            children = function(key) return nodes[key] end,
            item = function(key) return { title = titles[key] } end,
            state = S.tree,
            height = 24,
            content_width = WIDTH,
        }))
    end
    return box:child(u:list("w", { items = S.items, state = S.state, height = 24, content_width = WIDTH }))
end
"#;

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn a_list_and_a_tree_of_the_library_are_as_wide_as_their_widest_row_when_they_say_so()
-> Result<(), Error> {
    for tree in [false, true] {
        let setup = if tree { "S.tree_page = true\n" } else { "" };
        let name = if tree { "tree" } else { "list" };
        let page = open(&format!(
            "{setup}{}",
            WIDE_LIBRARY.replace("WIDTH", "'widest'")
        ))?;
        let list = page
            .scroll_extent("w/list")
            .or_else(|| page.scroll_extent("w"));
        let extent = list.expect("it scrolls");
        assert!(extent.content.w > extent.view.w, "{name}: {extent:?}");
        let page = open(&format!("{setup}{}", WIDE_LIBRARY.replace("WIDTH", "nil")))?;
        let extent = page
            .scroll_extent("w/list")
            .or_else(|| page.scroll_extent("w"))
            .expect("it scrolls");
        assert_eq!(
            extent.content.w, extent.view.w,
            "{name}: a row is as wide as the list"
        );
    }
    Ok(())
}

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn a_list_of_the_library_that_goes_across_keeps_the_ground_of_its_rows_as_wide_as_the_content()
-> Result<(), Error> {
    let mut page = open(&WIDE_LIBRARY.replace("WIDTH", "'widest'"))?;
    let content = content_width_of(&page, "w");
    let cursor = page.bounds("w/row/k2").expect("the row chosen");
    assert_eq!(
        cursor.w, content,
        "the row chosen goes as far as the content does"
    );
    page.scroll_to("w", 4000.0)?;
    assert!(
        page.bounds("w/row/k3").is_none(),
        "the long name is not made now"
    );
    assert_eq!(
        content_width_of(&page, "w"),
        content,
        "and the content is as wide as it was"
    );
    let shown = page.bounds("w/row/k170").expect("a row in view");
    assert_eq!(shown.w, content);
    assert_eq!(page.audit(), [], "{}", crate::audit::report(&page.audit()));
    Ok(())
}

// --- A tree with no arrows, its levels, and the palette's own search -------------------------------------

const TREE_SHAPE: &str = r#"
local nodes = { a = { "b" } }
local titles = { a = "Folder", b = "b.txt" }
S.tree = { expanded = { a = true }, cursor = "b" }
view = function(u)
    return pencere.div():w(300):h(120):child(u:tree("w", {
        roots = { "a" },
        children = function(key) return nodes[key] end,
        item = function(key) return { title = titles[key] } end,
        state = S.tree,
        height = 24,
        OPTIONS
    }))
end
"#;

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn a_tree_has_an_arrow_for_a_folder_and_a_level_goes_in_by_the_indent_unless_it_is_told_otherwise()
-> Result<(), Error> {
    let level = |page: &Headless| words_at(page, "b.txt").x - words_at(page, "Folder").x;
    let page = open(&TREE_SHAPE.replace("OPTIONS", ""))?;
    assert!(
        page.bounds("w/chevron/a").is_some(),
        "an arrow for the folder"
    );
    assert_eq!(level(&page), 12.0, "a level goes in by 12 points");
    let arrow_start = words_at(&page, "Folder").x;
    let mut page = open(&TREE_SHAPE.replace("OPTIONS", "arrows = false, indent = 16,"))?;
    assert!(page.bounds("w/chevron/a").is_none(), "no arrow");
    assert_eq!(level(&page), 16.0, "a level goes in by the indent");
    assert!(
        words_at(&page, "Folder").x < arrow_start,
        "the words start where the arrow was"
    );
    assert_eq!(page.audit(), [], "{}", crate::audit::report(&page.audit()));
    // A press on the folder opens and shuts it as it did, and so does a key.
    page.click("w/list/row/a")?;
    assert!(
        log(&page)
            .iter()
            .any(|line| line.starts_with("w/list expand") || line.contains("expand")),
        "{:?}",
        log(&page)
    );
    let why = failing(&TREE_SHAPE.replace("OPTIONS", "arrows = 1,"));
    assert!(why.contains("arrows"), "{why}");
    let why = failing(&TREE_SHAPE.replace("OPTIONS", "indent = -2,"));
    assert!(why.contains("indent"), "{why}");
    // A tree with no indent is one level over another, with its guide at the edge of the cell.
    open(&TREE_SHAPE.replace("OPTIONS", "indent = 0,"))?;
    Ok(())
}

const PALETTE_SEARCH: &str = r#"
S.items = { { key = "save", title = "Save File" }, { key = "close", title = "Close Tab" } }
S.state = { query = "", cursor = nil }
view = function(u)
    return u:palette("palette", {
        items = S.items, state = S.state, label = "Command palette",
        filter = function(query, items)
            if query == "" then return {} end
            return { { item = items[1], positions = { 1, 3 } }, items[2] }
        end,
        row = function(item, index, look)
            return pencere.text(item.title .. ":" .. table.concat(look.positions or {}, ","))
        end,
        OPTIONS
    })
end
"#;

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn a_palettes_filter_says_where_the_query_is_in_the_items_it_gives_and_the_page_says_it_is_still_searching()
-> Result<(), Error> {
    let mut page = open(&PALETTE_SEARCH.replace("OPTIONS", ""))?;
    page.advance(0.3)?;
    assert!(said(&page, "No results"), "{:?}", page.words());
    page.type_text("s")?;
    assert!(said(&page, "Save File:1,3"), "{:?}", page.words());
    assert!(
        said(&page, "Close Tab:"),
        "an item with no places: {:?}",
        page.words()
    );
    assert_eq!(page.audit(), [], "{}", crate::audit::report(&page.audit()));
    // Still searching, with nothing yet: it says so in place of "No results".
    let mut page = open(&PALETTE_SEARCH.replace("OPTIONS", "searching = true,"))?;
    page.advance(0.3)?;
    assert!(said(&page, "Searching"), "{:?}", page.words());
    assert!(!said(&page, "No results"));
    let mut page = open(&PALETTE_SEARCH.replace("OPTIONS", "searching = 'Looking in the files',"))?;
    page.advance(0.3)?;
    assert!(said(&page, "Looking in the files"), "{:?}", page.words());
    let mut page = open(&PALETTE_SEARCH.replace("OPTIONS", "searching = false,"))?;
    page.advance(0.3)?;
    assert!(said(&page, "No results"), "{:?}", page.words());
    let why = failing(&PALETTE_SEARCH.replace("OPTIONS", "searching = 3,"));
    assert!(why.contains("searching"), "{why}");
    Ok(())
}

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn the_width_a_long_list_keeps_is_in_its_own_points_in_a_box_that_zooms() -> Result<(), Error> {
    let body = wide_rows(0, "{ content_width = 'widest' }")
        .replace(
            "return pencere.div():col():id(\"L\")",
            "return pencere.div():id(\"Z\"):w(300):h(150):scroll():zoom({ max = 3 }):child(pencere.div():col():id(\"L\")",
        )
        .replace(
            ":list(ROWS, row, { content_width = 'widest' })",
            ":list(ROWS, row, { content_width = 'widest' }))",
        );
    let mut page = open(&body)?;
    page.pinch("Z", 0.5)?;
    let zoom = page.zoom_of("Z")?;
    let first = content_width_of(&page, "L");
    assert!((first - 420.0 * zoom).abs() < 1.0, "{first} at {zoom}");
    for step in 0..8 {
        let at = if step % 2 == 0 { 10_000.0 } else { 0.0 };
        page.scroll_to("L", at)?;
        assert_eq!(content_width_of(&page, "L"), first, "build {step}");
    }
    Ok(())
}

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn a_rows_place_in_a_list_counts_the_rows_that_are_one_and_not_the_headings() -> Result<(), Error> {
    let page = open(KEYED_LIST)?;
    let place = |name: &str| {
        let row = accessible(&page, name);
        (row.state.posinset, row.state.setsize)
    };
    // Three rows (a, the one that is off, c) and two headings around them.
    assert_eq!(place("results/row/a"), (Some(1), Some(3)));
    assert_eq!(place("results/row/c"), (Some(3), Some(3)));
    Ok(())
}

const COMPLETE: &str = r#"
S.items = {
    { key = "a", title = "Alpha" },
    { key = "off", title = "Beta", enabled = false },
}
S.state = { cursor = "off", marks = {} }
view = function(u)
    return pencere.div():size_full():gap(6):child(pencere.editor("doc", {}):label("Notes"):w_full():h(120))
        :child(u:completions("w", { editor = "doc", items = S.items, state = S.state, KEYS }))
end
"#;

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn completions_do_not_pick_a_row_that_is_off_and_take_only_shortcuts_for_their_own_keys()
-> Result<(), Error> {
    let mut page = open(&COMPLETE.replace("KEYS", ""))?;
    page.focus_editor("doc")?;
    page.advance(0.3)?;
    page.press("enter")?;
    page.press("tab")?;
    page.click("w/list/row/off")?;
    assert_eq!(lines_that_start(&page, "w pick"), 0, "{:?}", log(&page));
    page.click("w/list/row/a")?;
    assert_eq!(lines_that_start(&page, "w pick"), 1, "{:?}", log(&page));
    // The editor has the keys that type: a key with no modifier is not for the card.
    let why = failing(&COMPLETE.replace("KEYS", "key_map = { j = \"down\" },"));
    assert!(why.contains("key_map") && why.contains("j"), "{why}");
    open(&COMPLETE.replace("KEYS", "key_map = { [\"ctrl+n\"] = \"down\" },"))?;
    Ok(())
}

const TREE_WITH_HEADINGS: &str = r#"
local nodes = { top = { "head", "leaf" }, head = { "inner" } }
local items = {
    top = { title = "Top" },
    head = { title = "Group", selectable = false },
    inner = { title = "Inner" },
    leaf = { title = "Leaf" },
}
S.tree = { expanded = { top = true, head = true }, cursor = "top" }
view = function(u)
    return pencere.div():w(300):h(160):gap(4)
        :child(pencere.text("at " .. tostring(S.tree.cursor)))
        :child(u:tree("w", {
            roots = { "top" },
            children = function(key) return nodes[key] end,
            item = function(key) return items[key] end,
            state = S.tree,
            height = 24,
        }))
end
"#;

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn the_arrows_of_a_tree_go_past_a_heading_and_never_stop_on_one() -> Result<(), Error> {
    let mut page = open(TREE_WITH_HEADINGS)?;
    page.press("tab")?;
    assert!(said(&page, "at top"), "{:?}", page.words());
    // The first thing in the folder is a heading: the right arrow does not put the cursor on it.
    page.press("right")?;
    assert!(said(&page, "at top"), "{:?}", page.words());
    // From a row in a heading, the left arrow does not go out to the heading either.
    page.click("w/list/row/inner")?;
    assert!(said(&page, "at inner"), "{:?}", page.words());
    page.press("left")?;
    assert!(said(&page, "at inner"), "{:?}", page.words());
    Ok(())
}

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn a_list_whose_rows_are_read_as_they_are_shown_counts_its_places_as_they_are() -> Result<(), Error>
{
    // The rows not read yet may be headings: the places are the rows' own, of all the list says it has.
    let page = open(
        &KEYED_LIST
            .replace("S.state =", "S.count = 50\nS.state =")
            .replace("key_map = S.map }", "key_map = S.map, count = S.count }"),
    )?;
    let row = accessible(&page, "results/row/a");
    assert_eq!((row.state.posinset, row.state.setsize), (Some(2), Some(50)));
    Ok(())
}

// --- Components and their slots -------------------------------------------------------------------------

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn enter_in_a_dialog_is_the_primary_actions_whatever_button_has_the_keyboard_and_space_does_the_button()
-> Result<(), Error> {
    let mut page = open(DIALOG)?;
    page.click("open")?;
    page.step()?;
    page.advance(0.5)?;
    assert_eq!(keys_at(&page), "keys at unsaved/action/save in page");
    // Tab goes to the other button (a `danger` one), and enter still does the primary action: a
    // danger action is not done by enter.
    page.press("tab")?;
    assert_eq!(keys_at(&page), "keys at unsaved/action/drop in page");
    page.press("enter")?;
    assert_eq!(
        log(&page).last().map(String::as_str),
        Some("unsaved answer key=save"),
        "{:?}",
        log(&page)
    );
    // The space bar does the button that has the keyboard, the `danger` one too.
    page.click("open")?;
    page.step()?;
    page.advance(0.5)?;
    page.press("tab")?;
    page.press("space")?;
    assert_eq!(
        log(&page).last().map(String::as_str),
        Some("unsaved answer key=drop"),
        "{:?}",
        log(&page)
    );
    // In the card, off every button, enter is the primary action's.
    page.click("open")?;
    page.step()?;
    page.advance(0.5)?;
    page.click("unsaved/card")?;
    page.press("enter")?;
    assert_eq!(
        log(&page).last().map(String::as_str),
        Some("unsaved answer key=save"),
        "{:?}",
        log(&page)
    );
    Ok(())
}

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn a_danger_primary_action_is_not_done_by_enter_and_is_by_a_click_or_the_space_bar()
-> Result<(), Error> {
    let danger = DIALOG.replace(
        r#"{ key = "save", title = "Save", primary = true }"#,
        r#"{ key = "save", title = "Delete", primary = true, danger = true }"#,
    );
    let mut page = open(&danger)?;
    page.click("open")?;
    page.step()?;
    page.advance(0.5)?;
    page.press("enter")?;
    assert_eq!(
        log(&page),
        ["open press"],
        "enter does not do a danger action"
    );
    assert!(page.says("Delete"), "the dialog is still there");
    page.press("space")?;
    assert_eq!(
        log(&page).last().map(String::as_str),
        Some("unsaved answer key=save"),
        "the button that has the keyboard, by the space bar: {:?}",
        log(&page)
    );
    page.click("open")?;
    page.step()?;
    page.click("unsaved/action/save")?;
    assert_eq!(
        log(&page).last().map(String::as_str),
        Some("unsaved answer key=save")
    );
    Ok(())
}

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn no_key_answers_a_dialog_in_its_guard_and_a_click_does_and_the_guard_is_the_pages_to_set()
-> Result<(), Error> {
    let mut page = open(DIALOG)?;
    page.click("open")?;
    page.step()?;
    // The question has just come: what the person pressed for what was there before it is no answer.
    page.press("enter")?;
    page.press("space")?;
    assert_eq!(log(&page), ["open press"], "{:?}", log(&page));
    assert!(page.says("Don't Save"), "the dialog stays");
    page.advance(0.3)?;
    page.press("enter")?;
    assert_eq!(log(&page), ["open press"], "still within the guard");
    page.advance(0.2)?;
    page.press("enter")?;
    assert_eq!(
        log(&page).last().map(String::as_str),
        Some("unsaved answer key=save"),
        "{:?}",
        log(&page)
    );
    // A click is the person's own aim at a button, and is no part of the guard.
    page.click("open")?;
    page.step()?;
    page.click("unsaved/action/drop")?;
    assert_eq!(
        log(&page).last().map(String::as_str),
        Some("unsaved answer key=drop")
    );
    // The page says another guard: none, and a longer one.
    let none = DIALOG.replace(
        "title = \"Save changes to a.lua?\",",
        "title = \"Save changes to a.lua?\", guard = 0,",
    );
    let mut page = open(&none)?;
    page.click("open")?;
    page.step()?;
    page.press("enter")?;
    assert_eq!(
        log(&page).last().map(String::as_str),
        Some("unsaved answer key=save"),
        "no guard: {:?}",
        log(&page)
    );
    let long = DIALOG.replace(
        "title = \"Save changes to a.lua?\",",
        "title = \"Save changes to a.lua?\", guard = 2,",
    );
    let mut page = open(&long)?;
    page.click("open")?;
    page.step()?;
    page.advance(1.0)?;
    page.press("enter")?;
    assert_eq!(
        log(&page),
        ["open press"],
        "a guard of two seconds is not over at one"
    );
    page.advance(1.5)?;
    page.press("enter")?;
    assert_eq!(
        log(&page).last().map(String::as_str),
        Some("unsaved answer key=save")
    );
    Ok(())
}

const TWO_EDITORS: &str = r#"
S.find = { query = "foo", replacement = "" }
S.other = { query = "foo", replacement = "" }
view = function(u)
    return pencere.div():size_full():gap(0)
        :child(u:button("ask", { title = "Ask" }))
        :child(u:find_bar("find", { editor = "one", state = S.find, compact = true }))
        :child(u:find_bar("other", { editor = "two", state = S.other, compact = true }))
        :child(pencere.editor("one", {}):w_full():h(80):id("one"))
        :child(pencere.editor("two", {}):w_full():h(80):id("two"))
end
on_action = function(act, u)
    if act.from == "ask" then
        pencere.tell_editor("two", { command = "find", pattern = "foo" })
        return false
    end
end
"#;

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn a_find_bar_counts_what_its_own_editor_found_and_not_what_another_beside_it_did()
-> Result<(), Error> {
    let mut page = open(TWO_EDITORS)?;
    page.focus_editor("one")?;
    page.insert_text("foo bar foo\n")?;
    page.focus_editor("two")?;
    page.insert_text("foo foo foo foo foo foo foo\n")?;
    page.click("find/query/field")?;
    page.type_text("foo")?;
    page.advance(0.3)?;
    assert_eq!(page.words_in("find/count"), ["1 / 2"]);
    // The other editor is asked to find, and says so: its count is not the bar's.
    page.click("ask")?;
    page.advance(0.3)?;
    assert_eq!(page.words_in("find/count"), ["1 / 2"]);
    assert_eq!(page.words_in("other/count"), ["1 / 7"]);
    assert!(
        log(&page)
            .iter()
            .any(|line| line.starts_with("other found count=7")),
        "the other bar heard its editor: {:?}",
        log(&page)
    );
    assert!(
        log(&page)
            .iter()
            .all(|line| !line.starts_with("find found count=7")),
        "{:?}",
        log(&page)
    );
    Ok(())
}

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn the_edge_of_a_split_beside_an_editor_is_held_by_a_press_on_it_and_the_editor_does_not_take_it()
-> Result<(), Error> {
    use pencere_view::Point;
    let mut page = open(&SPLIT.replace(
        r#"pencere.div():id("second"):size_full():child(pencere.text("Main"))"#,
        r#"pencere.div():id("second"):size_full():child(pencere.editor("doc", {}):size_full())"#,
    ))?;
    page.focus_editor("doc")?;
    page.insert_text("some text in the editor\n")?;
    let before = page.bounds("first").expect("pane").w;
    for across in [0.5, 2.5, 3.5, 5.0, 6.5] {
        let grip = page.bounds("side/handle").expect("the edge");
        let (x, y) = (grip.x + across, grip.y + 10.0);
        page.drag_between(Point::new(x, y), Point::new(x + 10.0, y))?;
        assert_ne!(
            page.bounds("first").expect("pane").w,
            before,
            "a press {across} points into the grip holds the edge"
        );
        let grip = page.bounds("side/handle").expect("the edge");
        page.drag_between(
            Point::new(grip.x + across, y),
            Point::new(grip.x + across - 10.0, y),
        )?;
        assert_eq!(
            page.bounds("first").expect("pane").w,
            before,
            "{across}: back where it was"
        );
    }
    Ok(())
}

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn a_tab_with_unsaved_changes_says_so_to_a_screen_reader() -> Result<(), Error> {
    let page = open(TABS)?;
    assert_eq!(
        accessible(&page, "tabs/tab/b.lua").words,
        "b.lua, not saved"
    );
    assert_eq!(accessible(&page, "tabs/tab/a.lua").words, "a.lua");
    Ok(())
}

const DRAWER: &str = r#"
S.side = { size = 240, drawer = false }
S.drawer = false
view = function(u)
    S.side.drawer = S.drawer
    return pencere.div():size_full():gap(0)
        :child(u:button("toggle", { title = "Toggle" }))
        :child(u:button("behind", { title = "Behind" }))
        :child(pencere.div():grow(1):min_h(0):child(
            u:split("side", { state = S.side, min = 160, max = 400, narrow_below = 1000, label = "Sidebar",
                first = pencere.div():id("first"):size_full():child(u:button("inside", { title = "Inside" })):child(u:button("inside2", { title = "Inside two" })),
                second = pencere.div():id("second"):size_full():child(pencere.text("Main")):child(u:button("main", { title = "In the page" })) })))
end
on_action = function(act)
    if act.from == "toggle" then
        S.drawer = not S.drawer
    elseif act.from == "side" and act.kind == "drawer" then
        S.drawer = act.open
    end
end
"#;

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn a_drawer_is_a_modal_dialog_that_has_a_name_keeps_the_keyboard_and_gives_it_back()
-> Result<(), Error> {
    let mut page = open(DRAWER)?;
    page.click("toggle")?;
    page.advance(0.3)?;
    // A dialog with the split's name, the page behind it not read.
    let card = accessible(&page, "side/card");
    assert_eq!(card.role, AccessibleRole::Dialog);
    assert_eq!(card.words, "Sidebar");
    assert_eq!(page.audit(), [], "{}", crate::audit::report(&page.audit()));
    // The keyboard went into it and stays in it: not into the page of the split that is behind it (which
    // has a button of its own), forward or back.
    assert_eq!(keys_at(&page), "keys at inside in page");
    for key in [
        "tab",
        "tab",
        "tab",
        "tab",
        "shift+tab",
        "shift+tab",
        "shift+tab",
    ] {
        page.press(key)?;
        let at = keys_at(&page);
        assert!(
            at == "keys at inside in page" || at == "keys at inside2 in page",
            "{key} stays in the drawer: {at}"
        );
    }
    // Escape gives it up and the keyboard goes back where it was.
    page.press("escape")?;
    assert_eq!(
        log(&page).last().map(String::as_str),
        Some("side drawer open=false")
    );
    page.advance(0.3)?;
    assert_eq!(keys_at(&page), "keys at toggle in page");
    Ok(())
}

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn a_toast_goes_as_it_comes_and_the_ones_that_stay_slide_into_the_room_it_leaves()
-> Result<(), Error> {
    let mut page = open(
        r#"
S.items = {}
view = function(u)
    return pencere.div():gap(8)
        :child(u:button("say", { title = "Say" }))
        :child(u:toasts("toasts", { items = S.items }))
end
on_action = function(act)
    if act.from == "say" then
        ui.toast(S.items, "First one", "info", 0)
        ui.toast(S.items, "Second one", "info", 0)
    elseif act.kind == "close" then
        for index, item in S.items do
            if item.key == act.key then
                table.remove(S.items, index)
                break
            end
        end
    end
end
"#,
    )?;
    page.click("say")?;
    page.advance(0.5)?;
    let first = words_at(&page, "First one");
    // The one below goes: the one above is still drawn, going, and is not where it was at once.
    page.click("toasts/close/2")?;
    page.advance(0.05)?;
    assert!(
        page.says("Second one"),
        "the toast that is closed is drawn while it goes: {:?}",
        page.words()
    );
    let moving = words_at(&page, "First one");
    page.advance(0.5)?;
    assert!(!page.says("Second one"));
    let settled = words_at(&page, "First one");
    assert!(settled.y > first.y, "{first:?} {settled:?}");
    assert!(
        moving.y > first.y && moving.y < settled.y,
        "it slides into the room: {first:?} {moving:?} {settled:?}"
    );
    Ok(())
}

const HEADED: &str = r#"
S.items = {
    { key = "gf", title = "Files", selectable = false },
    { key = "a", title = "gamma delta" },
    { key = "b", title = "beta" },
    { key = "gr", title = "Recent", selectable = false },
    { key = "c", title = "delta" },
    { key = "gs", title = "Settings", selectable = false },
    { key = "d", title = "epsilon" },
}
S.state = { query = "", cursor = nil, field = { value = "" } }
"#;

fn gap_of(page: &Headless, first: &str, then: &str) -> bool {
    bounds_of(page, first).y < bounds_of(page, then).y
}

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn headings_are_not_searched_and_stand_at_the_head_of_the_group_that_has_a_match()
-> Result<(), Error> {
    let palette = format!(
        r#"{HEADED}
view = function(u)
    return u:palette("w", {{ items = S.items, state = S.state, label = "Items" }})
end"#
    );
    let picker = format!(
        r#"{HEADED}
view = function(u)
    return pencere.div():size_full():p(20):child(u:button("anchor", {{ title = "Anchor" }}))
        :child(u:picker("w", {{ anchor = "anchor", items = S.items, state = S.state, label = "Items" }}))
end"#
    );
    for (name, source) in [("palette", palette), ("picker", picker)] {
        let mut page = open(&source)?;
        page.advance(0.3)?;
        // With no query the list is as it is, headings and all.
        for key in ["gf", "gr", "gs", "a", "d"] {
            assert!(
                page.bounds(&format!("w/list/row/{key}")).is_some(),
                "{name}: {key}"
            );
        }
        // "files" is the title of a heading and of nothing else: nothing is found.
        page.type_text("files")?;
        page.advance(0.3)?;
        for key in ["gf", "gr", "gs", "a", "b", "c", "d"] {
            assert!(
                page.bounds(&format!("w/list/row/{key}")).is_none(),
                "{name}: {key} is not found by what a heading says"
            );
        }
        page.fill("w/input/field", "")?;
        // "delta" is in two groups, and the group of the better match stands first, its heading at its head.
        page.fill("w/input/field", "delta")?;
        page.advance(0.3)?;
        for key in ["gf", "gr", "a", "c"] {
            assert!(
                page.bounds(&format!("w/list/row/{key}")).is_some(),
                "{name}: {key}"
            );
        }
        for key in ["b", "d", "gs"] {
            assert!(
                page.bounds(&format!("w/list/row/{key}")).is_none(),
                "{name}: {key} has no match, its heading does not stand without one"
            );
        }
        assert!(
            gap_of(&page, "w/list/row/gr", "w/list/row/c")
                && gap_of(&page, "w/list/row/c", "w/list/row/gf")
                && gap_of(&page, "w/list/row/gf", "w/list/row/a"),
            "{name}: the better group first, each under its heading"
        );
        assert_eq!(
            accessible(&page, "w/list/row/gr").role,
            AccessibleRole::Group,
            "{name}"
        );
    }
    Ok(())
}

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn a_tree_has_the_pad_the_inset_and_the_radius_of_the_list_it_stands_on() -> Result<(), Error> {
    let page = open(
        r#"
S.items = { { key = "a", title = "alpha" }, { key = "b", title = "beta" } }
local by = {}
for _, item in S.items do by[item.key] = item end
local function tree(u, id, options)
    options.roots = { "a", "b" }
    options.children = function() return nil end
    options.item = function(key) return by[key] end
    options.state = { expanded = {}, cursor = "a" }
    return pencere.div():w(200):h(120):child(u:tree(id, options))
end
view = function(u)
    return pencere.div():row():gap(8):size_full()
        :child(tree(u, "plain", {}))
        :child(tree(u, "set", { pad = 20, inset = 6, radius = 5 }))
end
"#,
    )?;
    let ground = |name: &str| {
        let row = bounds_of(&page, name);
        let quad = page.list().items.iter().find_map(|item| match item {
            pencere_view::Paint::Quad(quad) if quad.rect == row && quad.fill.is_some() => {
                Some(quad)
            }
            _ => None,
        });
        (
            row,
            quad.unwrap_or_else(|| panic!("no ground of {name}")).radii,
        )
    };
    let (list, (row, radii)) = (bounds_of(&page, "set"), ground("set/list/row/a"));
    assert_eq!((row.x, row.y), (list.x + 6.0, list.y + 6.0));
    assert_eq!(radii, [5.0; 4]);
    let (plain, (flat, square)) = (bounds_of(&page, "plain"), ground("plain/list/row/a"));
    assert_eq!((flat.x, flat.w), (plain.x, plain.w));
    assert_eq!(square, [0.0; 4]);
    // The words of a row stand a pad in from its ground: twenty points where the default is eight.
    let words: Vec<f32> = page
        .list()
        .items
        .iter()
        .filter_map(|item| match item {
            pencere_view::Paint::Text(run) if run.text == "alpha" => Some(run.origin.x),
            _ => None,
        })
        .collect();
    assert_eq!(words.len(), 2, "{words:?}");
    let (default_pad, set_pad) = (words[0] - flat.x, words[1] - row.x);
    assert!(
        ((set_pad - default_pad) - 12.0).abs() < 0.5,
        "{default_pad} {set_pad}"
    );
    Ok(())
}

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn where_a_component_takes_words_it_takes_an_element_the_empty_and_the_footer_of_a_palette_and_the_empty_of_a_picker()
-> Result<(), Error> {
    let mut page = open(
        r#"
S.items = { { key = "a", title = "alpha" } }
S.state = { query = "zzz", cursor = nil }
S.picked = { query = "zzz" }
view = function(u)
    return pencere.div():size_full():p(20):child(u:button("anchor", { title = "Anchor" }))
        :child(u:palette("pal", { items = S.items, state = S.state, label = "Items",
            empty = pencere.div():id("nothing"):child(pencere.text("Nothing here")),
            footer = pencere.div():id("foot"):child(pencere.text("Footer of the page")) }))
end
"#,
    )?;
    page.advance(0.3)?;
    assert!(page.bounds("nothing").is_some(), "{:?}", page.words());
    assert!(page.bounds("foot").is_some(), "{:?}", page.words());
    assert!(page.says("Nothing here") && page.says("Footer of the page"));
    assert_eq!(page.audit(), [], "{}", crate::audit::report(&page.audit()));
    drop(page);
    let mut picker = open(
        r#"
S.state = { query = "zzz" }
view = function(u)
    return pencere.div():size_full():p(20):child(u:button("anchor", { title = "Anchor" }))
        :child(u:picker("pick", { anchor = "anchor", items = { { key = "a", title = "alpha" } }, state = S.state,
            label = "Items", empty = pencere.div():id("nothing"):child(pencere.text("Nothing at all")) }))
end
"#,
    )?;
    picker.advance(0.3)?;
    assert!(picker.says("Nothing at all"), "{:?}", picker.words());
    Ok(())
}

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn a_tab_has_a_trail_after_its_title_and_an_icon_that_is_an_element_in_its_own_colour()
-> Result<(), Error> {
    let mut page = open(
        r##"
S.tabs = {
    { key = "a.lua", title = "a.lua", icon = pencere.div():id("mark-a"):size(10, 10):bg("#d9a441"),
      trail = pencere.div():id("lock-a"):size(8, 8):bg("red") },
    { key = "b.lua", title = "b.lua", dirty = true },
}
view = function(u)
    return u:tabs("tabs", { items = S.tabs, active = "b.lua" })
end
"##,
    )?;
    let (mark, title, lock) = (
        bounds_of(&page, "mark-a"),
        words_at(&page, "a.lua"),
        bounds_of(&page, "lock-a"),
    );
    assert!(mark.right() <= title.x + 0.5, "the icon before the title");
    assert!(
        lock.x >= title.x + 1.0,
        "the trail after the title: {title:?} {lock:?}"
    );
    let tab = bounds_of(&page, "tabs/tab/a.lua");
    assert!(lock.right() <= tab.right(), "{tab:?} {lock:?}");
    assert_eq!(page.audit(), [], "{}", crate::audit::report(&page.audit()));
    Ok(())
}

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn the_trail_of_a_tab_may_be_the_name_of_an_icon() -> Result<(), Error> {
    let page = open(
        r#"
S.tabs = {
    { key = "a.lua", title = "a.lua" },
    { key = "b.lua", title = "b.lua", trail = "chevron_right" },
}
view = function(u)
    return u:tabs("tabs", { items = S.tabs, active = "a.lua" })
end
"#,
    )?;
    let (plain, trailed) = (
        bounds_of(&page, "tabs/tab/a.lua"),
        bounds_of(&page, "tabs/tab/b.lua"),
    );
    assert!(
        trailed.w >= plain.w + 8.0,
        "the icon is in the tab after its title: {plain:?} {trailed:?}"
    );
    Ok(())
}

/// The forms of a colour a component's `tone` takes besides a role of the theme (`colours.md`).
#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn a_tone_is_any_colour_the_kit_takes_and_not_only_a_name_of_the_theme() -> Result<(), Error> {
    for tone in [
        "\"#d9a441\"",
        "\"#d9a44180\"",
        "{ light = \"#a06800\", dark = \"#e0b050\" }",
        "pencere.mix(\"accent\", \"foreground\", 0.3)",
        "\"raised2\"",
        "\"warning\"",
    ] {
        let source = format!(
            r#"
local TONE = {tone}
S.items = {{}}
ui.toast(S.items, "Words", TONE, 0)
S.tabs = {{ {{ key = "a", title = "a.lua", tone = TONE }}, {{ key = "b", title = "b.lua" }} }}
view = function(u)
    local by = {{ a = {{ title = "alpha", tone = TONE, icon = "dot" }} }}
    return pencere.div():size_full():gap(4)
        :child(u:tabs("tabs", {{ items = S.tabs, active = "b" }}))
        :child(u:badge("12", {{ tone = TONE }}))
        :child(u:banner("note", {{ tone = TONE, words = "A banner", icon = "info" }}))
        :child(u:input("field", {{ label = "Field", tone = TONE }}))
        :child(u:status("status", {{ start = {{ {{ key = "x", words = "main", tone = TONE }} }} }}))
        :child(pencere.div():h(60):child(u:tree("tree", {{ roots = {{ "a" }}, children = function() return nil end,
            item = function(key) return by[key] end, state = {{ expanded = {{}} }} }})))
        :child(u:toasts("toasts", {{ items = S.items }}))
end
"#
        );
        let mut page = open(&source).inspect_err(|_| eprintln!("tone {tone}"))?;
        page.advance(0.3)?;
        assert!(page.says("Words") && page.says("A banner"), "{tone}");
        assert_eq!(
            page.audit(),
            [],
            "{tone}: {}",
            crate::audit::report(&page.audit())
        );
    }
    Ok(())
}

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn the_tip_and_the_keys_of_a_button_are_the_tip_of_the_segment_and_the_dialog_action_that_has_them()
-> Result<(), Error> {
    let page = open(
        r#"
view = function(u)
    return pencere.div():gap(8)
        :child(u:segments("view", { items = { { key = "a", title = "List", tip = "Show a list", keys = "cmd+1" }, { key = "b", title = "Grid" } }, value = "a", label = "View" }))
        :child(u:dialog("ask", { title = "Save?", actions = {
            { key = "drop", title = "Don't Save", tip = "Throw the changes away" },
            { key = "save", title = "Save", primary = true } } }))
end
"#,
    )?;
    let tips: Vec<&str> = page
        .outline()
        .tips
        .iter()
        .map(|tip| tip.words.as_str())
        .collect();
    assert!(
        tips.iter()
            .any(|tip| tip.contains("Show a list") && tip.contains("⌘1")),
        "{tips:?}"
    );
    assert!(
        tips.iter()
            .any(|tip| tip.contains("Throw the changes away")),
        "{tips:?}"
    );
    Ok(())
}

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn headings_are_not_searched_in_a_list_too_long_to_be_searched_at_once_either() -> Result<(), Error>
{
    let mut page = open(&format!(
        r#"{HEADED}
for index = 1, 3100 do
    table.insert(S.items, {{ key = "f" .. index, title = "filler " .. index }})
end
view = function(u)
    return u:palette("w", {{ items = S.items, state = S.state, label = "Items" }})
end"#
    ))?;
    page.advance(0.3)?;
    page.type_text("files")?;
    page.advance(1.0)?;
    assert!(page.bounds("w/list/row/gf").is_none(), "{:?}", page.words());
    page.fill("w/input/field", "delta")?;
    page.advance(1.0)?;
    for key in ["gr", "c", "gf", "a"] {
        assert!(page.bounds(&format!("w/list/row/{key}")).is_some(), "{key}");
    }
    for key in ["gs", "b", "d"] {
        assert!(page.bounds(&format!("w/list/row/{key}")).is_none(), "{key}");
    }
    assert!(
        gap_of(&page, "w/list/row/gr", "w/list/row/c")
            && gap_of(&page, "w/list/row/c", "w/list/row/gf")
            && gap_of(&page, "w/list/row/gf", "w/list/row/a")
    );
    Ok(())
}

// --- A find bar of the page, a dialog's keys and description, toasts' inset, a drawer's width, a spinner
// and a bar of progress ---------------------------------------------------------------------------------

const FIND_PAGE: &str = r#"
S.find = { query = "", replacement = "" }
S.found = { count = 12, current = 3 }
S.options = { "case" }
S.seen = ""
local function held(act)
    local mods = act.mods or {}
    local names = {}
    for _, name in { "shift", "command", "alt", "control" } do
        if mods[name] then
            table.insert(names, name)
        end
    end
    return table.concat(names, "+")
end
view = function(u)
    return pencere.div():size_full():gap(8)
        :child(u:find_bar("find", { source = "page", state = S.find, found = S.found, invalid = S.invalid, options = S.options }))
        :child(pencere.text("seen " .. S.seen):id("seen"))
end
on_action = function(act)
    if act.from == "find" then
        S.seen = S.seen .. act.kind .. "[" .. held(act) .. "] "
    end
end
"#;

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn a_find_bar_of_the_page_says_what_the_page_found_and_tells_the_page_what_it_is_asked()
-> Result<(), Error> {
    let mut page = open(FIND_PAGE)?;
    page.click("find/query/field")?;
    page.type_text("foo")?;
    page.advance(0.3)?;
    // What the page found is the page's to say.
    assert_eq!(page.words_in("find/count"), ["3 / 12"]);
    // It has the toggles it was given and no more, and no editor is asked of anything.
    assert!(page.bounds("find/case").is_some());
    assert!(page.bounds("find/word").is_none() && page.bounds("find/regex").is_none());
    // A search is asked of the page as the query changes, a letter at a time.
    assert_eq!(log(&page).len(), 3);
    assert_eq!(
        log(&page).last().map(String::as_str),
        Some("find search case=false query=foo regex=false word=false")
    );
    page.click("find/case")?;
    assert_eq!(
        log(&page).last().map(String::as_str),
        Some("find search case=true query=foo regex=false word=false")
    );
    // Enter, with what is held, goes to the page.
    page.click("find/query/field")?;
    page.press("enter")?;
    page.press("shift+enter")?;
    page.press("alt+enter")?;
    page.click("find/next")?;
    page.click("find/previous")?;
    assert_eq!(
        page.words_in("seen"),
        [
            "seen search[] search[] search[] search[] next[] previous[shift] select_all[alt] next[] previous[] "
        ]
    );
    Ok(())
}

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn a_find_bar_of_the_page_replaces_by_asking_the_page_and_closes_by_telling_it() -> Result<(), Error>
{
    let mut page = open(&FIND_PAGE.replace(
        "S.options = { \"case\" }",
        "S.options = nil\nS.find.replacing = true",
    ))?;
    assert!(page.bounds("find/word").is_some() && page.bounds("find/regex").is_some());
    page.click("find/replace/field")?;
    page.type_text("bar")?;
    page.press("enter")?;
    page.press("cmd+enter")?;
    page.click("find/replace_one")?;
    page.click("find/replace_all")?;
    assert_eq!(
        page.words_in("seen"),
        ["seen replace[] replace[command] replace[] replace_all[] "]
    );
    assert_eq!(
        log(&page)[log(&page).len() - 2..],
        ["find replace text=bar", "find replace_all text=bar"]
    );
    page.click("find/query/field")?;
    page.press("escape")?;
    assert_eq!(log(&page).last().map(String::as_str), Some("find close"));
    Ok(())
}

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn a_find_bar_of_the_page_says_that_a_pattern_is_none_and_checks_what_it_is_given()
-> Result<(), Error> {
    let mut page = open(&FIND_PAGE.replace("S.found =", "S.invalid = true\nS.found ="))?;
    page.click("find/query/field")?;
    page.type_text("(")?;
    assert_eq!(page.words_in("find/count"), ["Invalid pattern"]);
    for (changed, said, why_part) in [
        (
            "source = \"page\"",
            "source = \"web\"",
            "source is \"editor\" or \"page\", not web",
        ),
        (
            "source = \"page\"",
            "source = \"editor\"",
            "a find bar searches an editor",
        ),
        (
            "options = S.options",
            "options = { \"fuzzy\" }",
            "the options of a search are \"case\"",
        ),
        (
            "options = S.options",
            "options = \"case\"",
            "the options of a search are a list",
        ),
    ] {
        let why = failing(&FIND_PAGE.replace(changed, said));
        assert!(why.contains(why_part), "{said}: {why}");
    }
    Ok(())
}

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn alt_and_enter_in_the_find_bar_of_an_editor_select_every_match() -> Result<(), Error> {
    let mut page = opened_find(FIND)?;
    page.click("find/query/field")?;
    page.press("alt+enter")?;
    page.advance(0.3)?;
    // Five matches are selected: what is typed in the editor replaces each.
    page.focus_editor("doc")?;
    page.insert_text("X")?;
    assert_eq!(
        page.editor_text("doc").unwrap(),
        "X bar X\nX baz XX\n",
        "{:?}",
        page.editor_text("doc")
    );
    Ok(())
}

const DIALOG_KEYS: &str = r#"
S.named = false
view = function(u)
    return pencere.div():gap(8):child(u:dialog("ask", {
        title = "Save changes to a.lua?",
        input = S.named and { value = "a.lua", label = "File name", description = "The name it is saved under." } or nil,
        actions = {
            { key = "drop", title = "Don't Save", danger = true, keys = "d" },
            { key = "save", title = "Save", primary = true, keys = "cmd+s" },
        } }))
end
"#;

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn an_action_of_a_dialog_is_done_by_its_keys_and_says_them_in_its_tip() -> Result<(), Error> {
    let mut page = open(DIALOG_KEYS)?;
    page.advance(0.5)?;
    page.press("d")?;
    page.press("cmd+s")?;
    assert_eq!(log(&page), ["ask answer key=drop", "ask answer key=save"]);
    assert!(
        page.outline()
            .tips
            .iter()
            .any(|tip| tip.words.contains("Save") && tip.words.contains("⌘S")),
        "{:?}",
        page.outline().tips
    );
    Ok(())
}

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn a_letter_that_is_the_keys_of_an_action_is_typing_where_a_field_of_the_dialog_has_the_keyboard()
-> Result<(), Error> {
    let mut page = open(&DIALOG_KEYS.replace("S.named = false", "S.named = true"))?;
    page.advance(0.5)?;
    assert_eq!(
        page.focus(),
        Focus::Field(pencere_view::Id::named("ask/input/field"))
    );
    // Pressed or typed, it is a letter of the name.
    page.press("d")?;
    page.type_text("d")?;
    assert!(log(&page).is_empty(), "{:?}", log(&page));
    assert_eq!(page.field("ask/input/field"), Some("a.luadd"));
    // A key with a modifier is not typing.
    page.press("cmd+s")?;
    assert_eq!(log(&page), ["ask answer key=save value=a.luadd"]);
    // The words under the field are read as its description.
    assert!(said(&page, "The name it is saved under."));
    assert_eq!(
        accessible(&page, "ask/input/field")
            .detail
            .description
            .as_deref(),
        Some("The name it is saved under.")
    );
    // Read, and not shown as a tooltip as well: the pointer is told of nothing.
    assert!(
        page.outline()
            .tips
            .iter()
            .all(|tip| !tip.words.contains("The name it is saved under.")),
        "{:?}",
        page.outline().tips
    );
    // What is not words is refused where it is written.
    assert!(
        failing(
            r#"
view = function(u)
    return pencere.div():description(5)
end
"#
        )
        .contains("description takes the words")
    );
    Ok(())
}

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn toasts_with_an_inset_stand_that_far_over_the_foot_of_the_page() -> Result<(), Error> {
    let foot = |inset: &str| -> Result<f32, Error> {
        let page = open(&format!(
            r#"
view = function(u)
    local items = {{}}
    ui.toast(items, "Saved", "ok", 0)
    return pencere.div():size_full():child(u:toasts("toasts", {{ items = items{inset} }}))
end
"#
        ))?;
        Ok(bounds_of(&page, "toasts").bottom())
    };
    assert_eq!(foot("")? - foot(", inset = 30")?, 30.0);
    for bad in ["-5", "0/0", "math.huge", "\"low\""] {
        let why = failing(&format!(
            r#"
view = function(u)
    return u:toasts("toasts", {{ items = {{}}, inset = {bad} }})
end
"#
        ));
        assert!(why.contains("the inset of toasts"), "{bad}: {why}");
    }
    Ok(())
}

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn a_drawer_is_no_wider_than_the_width_it_is_given() -> Result<(), Error> {
    let card = |width: &str| -> Result<f32, Error> {
        let mut page = open(
            &SPLIT
                .replace("S.drawer = false", "S.drawer = false\nS.narrow = 1000")
                .replace(
                    "narrow_below = S.narrow,",
                    &format!("narrow_below = S.narrow, drawer_width = {width},"),
                ),
        )?;
        page.click("toggle")?;
        page.advance(0.3)?;
        Ok(bounds_of(&page, "side/card").w)
    };
    assert_eq!(card("nil")?, 240.0);
    assert_eq!(card("150")?, 150.0);
    // Wider than the pane is sized gives no more than the pane.
    assert_eq!(card("900")?, 240.0);
    Ok(())
}

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn a_spinner_goes_round_and_stands_still_where_motion_is_reduced() -> Result<(), Error> {
    let source = page_of(
        r#"
view = function(u)
    return pencere.div():child(u:spinner(20, "info"))
end
"#,
    );
    let top = |page: &Headless| {
        page.list().items.iter().find_map(|item| match item {
            // The turn is in the path's transform, not in its points.
            Paint::Figure(figure) => match figure.paths[0].segments[0] {
                pencere_view::Segment::Move(at) => Some(figure.paths[0].transform.apply(at)),
                _ => None,
            },
            _ => None,
        })
    };
    let mut page = Headless::script(&source).open()?;
    let start = top(&page).expect("a figure");
    page.advance(0.25)?;
    let turned = top(&page).expect("a figure");
    assert!(
        (start.x - turned.x).abs() > 1.0 || (start.y - turned.y).abs() > 1.0,
        "{start:?} {turned:?}"
    );
    let mut still = Headless::script(&source).reduce_motion(true).open()?;
    let at = top(&still).expect("a figure");
    still.advance(0.25)?;
    assert_eq!(top(&still), Some(at));
    assert_eq!(top(&still), Some(start));
    Ok(())
}

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn a_progress_in_a_row_takes_what_its_neighbours_leave_and_pushes_none_of_them_out()
-> Result<(), Error> {
    let page = open(
        r#"
view = function(u)
    return pencere.div():id("row"):w(300):row():items_center():gap(8)
        :child(pencere.text("notes.md"):id("name"):no_shrink())
        :child(u:progress(0.4, { label = "Uploading" }))
        :child(pencere.text("40%"):id("percent"):no_shrink())
end
"#,
    )?;
    let (row, percent) = (bounds_of(&page, "row"), words_at(&page, "40%"));
    assert!(
        percent.right() <= row.right() + 0.5,
        "the words at the end are in the row: {row:?} {percent:?}"
    );
    Ok(())
}

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn a_progress_is_a_bar_that_is_done_as_far_as_it_says_and_is_read_in_percent() -> Result<(), Error>
{
    let page = open(
        r#"
view = function(u)
    return pencere.div():w(200):child(u:progress(0.4, { tone = "ok", label = "Uploading" }))
end
"#,
    )?;
    let bar = page
        .outline()
        .accessible
        .iter()
        .find(|item| item.role == AccessibleRole::Progress)
        .expect("a progress")
        .clone();
    assert_eq!(bar.words, "Uploading");
    assert_eq!(bar.state.value.as_deref(), Some("40%"));
    let widths: Vec<f32> = page
        .list()
        .items
        .iter()
        .filter_map(|item| match item {
            Paint::Quad(quad) if quad.fill.is_some() => Some(quad.rect.w),
            _ => None,
        })
        .collect();
    assert!(
        widths.contains(&200.0) && widths.contains(&80.0),
        "{widths:?}"
    );
    // Past its ends it is cut to them; a number that is none is refused.
    let over = open(
        r#"
view = function(u)
    return pencere.div():w(200):child(u:progress(7))
end
"#,
    )?;
    assert_eq!(
        over.outline()
            .accessible
            .iter()
            .find(|item| item.role == AccessibleRole::Progress)
            .and_then(|item| item.state.value.clone())
            .as_deref(),
        Some("100%")
    );
    assert!(
        failing(
            r#"
view = function(u)
    return u:progress("most")
end
"#
        )
        .contains("progress")
    );
    assert!(
        failing(
            r#"
view = function(u)
    return u:progress(0.5, { h = -4 })
end
"#
        )
        .contains("height")
    );
    Ok(())
}

// --- Lists that mark a range, drag their rows and take a drop; trees that do; tiles ---------------------------

fn shift() -> Mods {
    Mods {
        shift: true,
        ..Mods::default()
    }
}

fn control() -> Mods {
    Mods {
        control: true,
        ..Mods::default()
    }
}

fn alt() -> Mods {
    Mods {
        alt: true,
        ..Mods::default()
    }
}

/// The middle of the element named `name`, as a point of the page.
fn point_of(page: &Headless, name: &str) -> pencere_view::Point {
    let (x, y) = middle(page.bounds(name).unwrap_or_else(|| panic!("no {name}")));
    pencere_view::Point::new(x, y)
}

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn a_list_with_multi_marks_the_rows_from_the_anchor_to_a_row_pressed_with_shift()
-> Result<(), Error> {
    let mut page = open(LIST)?;
    page.click("results/row/k2")?;
    let k5 = point_of(&page, "results/row/k5");
    page.click_holding(k5, shift())?;
    assert_eq!(
        log(&page).last().map(String::as_str),
        Some("results mark how=range key=k5"),
        "{:?}",
        log(&page)
    );
    assert!(page.says("4 marked"), "k2 to k5 are marked");
    assert!(accessible(&page, "results/row/k5").state.selected);
    // A range is from the anchor still: another row with shift marks from k2 again, and only those.
    let k3 = point_of(&page, "results/row/k3");
    page.click_holding(k3, shift())?;
    assert!(page.says("2 marked"), "k2 and k3 only");
    // A press with no modifier moves the anchor with the cursor.
    page.click("results/row/k8")?;
    let k9 = point_of(&page, "results/row/k9");
    page.click_holding(k9, shift())?;
    assert!(page.says("2 marked"), "k8 and k9");
    // Control marks one row alone and takes the anchor to it.
    let k12 = point_of(&page, "results/row/k12");
    page.click_holding(k12, control())?;
    let k13 = point_of(&page, "results/row/k13");
    page.click_holding(k13, shift())?;
    assert!(
        page.says("2 marked"),
        "k12 and k13: the range replaces the marks, k8 and k9 among them"
    );
    Ok(())
}

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn a_list_with_multi_extends_the_range_with_shift_and_the_arrow_keys() -> Result<(), Error> {
    let mut page = open(LIST)?;
    page.click("results/row/k10")?;
    page.press("shift+down")?;
    page.press("shift+down")?;
    assert_eq!(
        log(&page).last().map(String::as_str),
        Some("results mark how=range key=k12")
    );
    assert!(page.says("3 marked"), "k10 to k12");
    page.press("shift+up")?;
    assert!(
        page.says("2 marked"),
        "the range gives the row back as it shrinks"
    );
    // An arrow with no shift takes the anchor to the cursor and leaves the marks.
    page.press("down")?;
    assert_eq!(
        log(&page).last().map(String::as_str),
        Some("results select how=key key=k12")
    );
    assert!(page.says("2 marked"));
    page.press("shift+down")?;
    assert!(page.says("2 marked"), "k12 and k13: the anchor was k12");
    Ok(())
}

/// What the elements of `page` named `<list>/<key>` say of being chosen: the keys of those said to be
/// selected, and `!` after one that says it is not marked.
fn chosen_of(page: &Headless, list: &str, keys: &[&str]) -> String {
    let said = |key: &&str| {
        let item = accessible(page, &format!("{list}/{key}"));
        let not_marked = item.detail.description.as_deref() == Some("not marked");
        assert!(
            item.state.selected || !not_marked,
            "{key} is not marked and is not the one the cursor is on"
        );
        item.state
            .selected
            .then(|| format!("{key}{}", if not_marked { "!" } else { "" }))
    };
    keys.iter().filter_map(said).collect::<Vec<_>>().join(" ")
}

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn a_row_that_is_marked_is_read_as_selected_and_the_cursor_says_where_it_is_on_one_that_is_not()
-> Result<(), Error> {
    let keys = ["k1", "k2", "k3", "k4", "k5", "k6"];
    let mut page = open(LIST)?;
    page.click("results/row/k2")?;
    assert_eq!(
        chosen_of(&page, "results/row", &keys),
        "k2",
        "nothing is marked: the cursor alone, and it has nothing to say of marks"
    );
    page.press("shift+down")?;
    page.press("shift+down")?;
    assert_eq!(chosen_of(&page, "results/row", &keys), "k2 k3 k4");
    let reading = page.reading().text();
    for title in ["Item 2", "Item 3", "Item 4"] {
        let line = reading
            .lines()
            .find(|line| line.contains(&format!("\"{title}\"")))
            .unwrap_or_else(|| panic!("{title} is read: {reading}"));
        assert!(line.contains("[selected"), "{line}");
    }
    // An arrow with no shift goes on and leaves the marks: the cursor is on a row that is not one of them.
    page.press("down")?;
    assert_eq!(chosen_of(&page, "results/row", &keys), "k2 k3 k4 k5!");
    page.press("space")?;
    assert_eq!(chosen_of(&page, "results/row", &keys), "k2 k3 k4 k5");
    Ok(())
}

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn a_tile_and_a_node_that_are_marked_are_read_as_selected_too() -> Result<(), Error> {
    let mut tiles = open(TILES)?;
    tiles.click("pics/tile/t1")?;
    tiles.press("shift+right")?;
    let keys = ["t1", "t2", "t3", "t4"];
    assert_eq!(chosen_of(&tiles, "pics/tile", &keys), "t1 t2");
    tiles.press("right")?;
    assert_eq!(chosen_of(&tiles, "pics/tile", &keys), "t1 t2 t3!");

    let mut tree = open(&TREE.replace("height = 24,", "height = 24, multi = true,"))?;
    tree.click("files/list/row/src")?;
    tree.press("down")?;
    tree.press("shift+down")?;
    let keys = ["src", "src/a.lua", "src/lib", "src/z.lua"];
    assert_eq!(
        chosen_of(&tree, "files/list/row", &keys),
        "src/a.lua src/lib"
    );
    tree.press("down")?;
    assert_eq!(
        chosen_of(&tree, "files/list/row", &keys),
        "src/a.lua src/lib src/z.lua!"
    );
    Ok(())
}

const DRAG_LIST: &str = r#"
S.items = {
    { key = "dir", title = "Folder", folder = true },
    { key = "other", title = "Other folder", folder = true },
    { key = "a", title = "Alpha" },
    { key = "b", title = "Beta" },
    { key = "c", title = "Gamma" },
    { key = "d", title = "Delta" },
}
S.state = { cursor = nil, marks = {} }
S.said = "nothing moved"
view = function(u)
    return pencere.div():size_full():gap(4)
        :child(u:list("results", { items = S.items, state = S.state, height = 24, multi = true, drag = true,
            drop = function(item) return item.folder == true end,
            row = function(item, _, look)
                return pencere.text(item.title .. (look.dropping and " [drop here]" or ""))
            end }))
        :child(pencere.text(S.said))
end
on_action = function(act)
    if act.kind == "move" then
        S.said = "moved " .. table.concat(act.keys, ",") .. " to " .. act.target .. (act.copy and " copy" or " plain")
    end
end
"#;

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn a_list_with_drag_chooses_a_row_that_is_pressed_and_moves_it_onto_a_row_that_takes_a_drop()
-> Result<(), Error> {
    let mut page = open(DRAG_LIST)?;
    page.click("results/row/a")?;
    assert_eq!(log(&page), ["results select how=pointer key=a"]);
    assert!(accessible(&page, "results/row/a").state.selected);
    page.drag("results/row/a", "results/row/dir")?;
    assert!(page.says("moved a to dir plain"), "{:?}", page.words());
    assert_eq!(
        log(&page).last().map(String::as_str),
        Some("results move copy=false target=dir")
    );
    // A row that takes no drop is no target, and a folder dropped on itself is none either.
    let before = log(&page).len();
    page.drag("results/row/b", "results/row/c")?;
    page.drag("results/row/dir", "results/row/dir")?;
    assert_eq!(
        log(&page)[before..]
            .iter()
            .filter(|line| line.starts_with("results move"))
            .count(),
        0,
        "{:?}",
        log(&page)
    );
    Ok(())
}

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn a_row_that_is_marked_takes_the_rows_marked_along_when_it_is_dragged() -> Result<(), Error> {
    let mut page = open(DRAG_LIST)?;
    let b = point_of(&page, "results/row/b");
    page.click_holding(b, control())?;
    let a = point_of(&page, "results/row/a");
    page.click_holding(a, control())?;
    assert!(page.says("nothing moved"));
    page.drag("results/row/a", "results/row/dir")?;
    assert!(page.says("moved a,b to dir plain"), "{:?}", page.words());
    // A row that is not marked goes alone.
    page.drag("results/row/d", "results/row/other")?;
    assert!(page.says("moved d to other plain"), "{:?}", page.words());
    // And a folder that is marked with the row dragged is no target of it.
    let dir = point_of(&page, "results/row/dir");
    page.click_holding(dir, control())?;
    let before = lines_that_start(&page, "results move");
    page.drag("results/row/a", "results/row/dir")?;
    assert_eq!(
        lines_that_start(&page, "results move"),
        before,
        "{:?}",
        log(&page)
    );
    Ok(())
}

/// The person drags the element named `from` to the one named `to` with `mods` held as the pointer goes and comes
/// up (the button goes down with none, as it does when a hand takes hold of a row first), and gives the drag up
/// with the escape key before it comes up where `give_up`.
fn drag_holding(
    page: &mut Headless,
    from: &str,
    to: &str,
    mods: Mods,
    give_up: bool,
) -> Result<(), Error> {
    use pencere_view::{Button, Input, Point};
    let (start, end) = (point_of(page, from), point_of(page, to));
    page.pointer(Input::Press {
        at: start,
        button: Button::Left,
        mods: Mods::default(),
        count: 1,
    })?;
    for step in 1..=8u8 {
        let part = f32::from(step) / 8.0;
        page.pointer(Input::Move {
            at: Point::new(
                start.x + (end.x - start.x) * part,
                start.y + (end.y - start.y) * part,
            ),
            mods,
        })?;
    }
    if give_up {
        page.press("escape")?;
    }
    page.pointer(Input::Release {
        at: end,
        button: Button::Left,
        mods,
    })
}

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn the_row_a_drag_is_over_is_drawn_as_the_target_while_it_goes_and_a_row_that_takes_nothing_is_not()
-> Result<(), Error> {
    use pencere_view::{Button, Input, Point};
    let mut page = open(DRAG_LIST)?;
    let start = point_of(&page, "results/row/d");
    let folder = point_of(&page, "results/row/other");
    let plain = point_of(&page, "results/row/b");
    page.pointer(Input::Press {
        at: start,
        button: Button::Left,
        mods: Mods::default(),
        count: 1,
    })?;
    for (to, drawn) in [(folder, true), (plain, false)] {
        for step in 1..=8u8 {
            let part = f32::from(step) / 8.0;
            page.pointer(Input::Move {
                at: Point::new(
                    start.x + (to.x - start.x) * part,
                    start.y + (to.y - start.y) * part,
                ),
                mods: Mods::default(),
            })?;
        }
        assert_eq!(
            page.says("Other folder [drop here]"),
            drawn,
            "{:?}",
            page.words()
        );
    }
    page.pointer(Input::Release {
        at: plain,
        button: Button::Left,
        mods: Mods::default(),
    })?;
    assert!(!page.says("[drop here]"), "{:?}", page.words());
    Ok(())
}

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn a_row_dropped_with_alt_held_is_a_copy_and_escape_gives_the_drag_up() -> Result<(), Error> {
    let mut page = open(DRAG_LIST)?;
    drag_holding(&mut page, "results/row/c", "results/row/dir", alt(), false)?;
    assert!(page.says("moved c to dir copy"), "{:?}", page.words());
    // Escape while the row is on its way: nothing is put down.
    drag_holding(
        &mut page,
        "results/row/d",
        "results/row/other",
        Mods::default(),
        true,
    )?;
    assert!(
        page.says("moved c to dir copy"),
        "nothing moved after escape"
    );
    assert_eq!(
        lines_that_start(&page, "results move"),
        1,
        "{:?}",
        log(&page)
    );
    Ok(())
}

// --- What a drag of rows shows: the card, the faint rows, the pointer, the scroll, and where it may be put down -----

/// How much of the element named `name` shows in the last frame (its own opacity and its boxes').
fn opacity_of(page: &mut Headless, name: &str) -> f32 {
    page.inspect(true);
    let id = pencere_view::Id::named(name);
    page.inspection()
        .expect("an inspection")
        .items
        .iter()
        .find(|item| item.element.id == Some(id))
        .unwrap_or_else(|| panic!("no {name}"))
        .element
        .opacity
}

/// A list of rows that are dragged, a list at the side that only takes what is dragged onto it, and an element of the
/// page that takes it; what came of a drop is said in words.
const DRAG_PAGE: &str = r#"
S.items = {
    { key = "dir", title = "Folder", folder = true },
    { key = "other", title = "Other folder", folder = true },
    { key = "a", title = "Alpha" },
    { key = "b", title = "Beta" },
    { key = "c", title = "Gamma" },
    { key = "d", title = "Delta" },
}
S.state = { cursor = nil, marks = {} }
S.places = {
    { key = "home", title = "Home", place = true },
    { key = "docs", title = "Documents", place = true },
}
S.side = { cursor = nil, marks = {} }
S.said = "nothing moved"
view = function(u)
    local dragging = u:dragging()
    return pencere.div():size_full():row():gap(8)
        :child(pencere.div():w(180):h_full():col()
            :child(u:list("places", { items = S.places, state = S.side, height = 24, container_name = "Places",
                drop = function(item) return item.place == true end,
                row = function(item, _, look)
                    return pencere.text(item.title .. (look.dropping and " [drop here]" or ""))
                end })))
        :child(pencere.div():grow(1):h_full():col():gap(4)
            :child(u:list("results", { items = S.items, state = S.state, height = 24, multi = true, drag = true,
                drop = function(item) return item.folder == true end }))
            :child(pencere.text(S.said)))
        :child(pencere.div():w(100):h(40):drop_target("bin")
            :child(pencere.text(dragging and dragging.target == "bin" and "bin [hot]" or "bin")))
end
on_action = function(act)
    if act.kind == "move" then
        S.said = "moved " .. table.concat(act.keys, ",") .. " to " .. tostring(act.target)
            .. (act.into and (" into " .. act.into.list .. ":" .. act.into.key) or "")
            .. (act.copy and " copy" or " plain")
    end
end
"#;

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn rows_that_are_dragged_go_with_a_card_at_the_pointer_that_names_them_and_it_is_gone_when_they_are_put_down()
-> Result<(), Error> {
    let mut page = open(DRAG_PAGE)?;
    assert!(page.bounds("drag-card").is_none(), "no card before a drag");
    let start = point_of(&page, "results/row/c");
    let at = point_of(&page, "results/row/b");
    page.hold_drag_between(start, at)?;
    let card = page.bounds("drag-card").expect("the card of the drag");
    assert!(
        (card.x - (at.x + 14.0)).abs() < 0.5
            && (card.y - (at.y + 14.0)).abs() < 0.5
            && (card.h - 30.0).abs() < 0.5,
        "14 points right of the pointer and 14 below it, 30 high: {card:?} for {at:?}"
    );
    assert!(card.w >= 96.0 && card.w <= 320.0, "{card:?}");
    assert_eq!(page.words_in("drag-card"), ["Gamma"]);
    // It goes with the pointer.
    let further = point_of(&page, "results/row/d");
    page.move_to(further)?;
    let card = page.bounds("drag-card").expect("the card of the drag");
    assert!(
        (card.x - (further.x + 14.0)).abs() < 0.5 && (card.y - (further.y + 14.0)).abs() < 0.5,
        "{card:?} for {further:?}"
    );
    page.let_go()?;
    assert!(page.bounds("drag-card").is_none(), "{:?}", page.words());
    // Two rows marked: the card counts them, whichever of them is held.
    let b = point_of(&page, "results/row/b");
    page.click_holding(b, control())?;
    let a = point_of(&page, "results/row/a");
    page.click_holding(a, control())?;
    page.hold_drag("results/row/a", "results/row/d")?;
    assert_eq!(page.words_in("drag-card"), ["2 items"]);
    // The escape key gives the drag up, and the card goes with it: nothing is moved.
    page.press("escape")?;
    assert!(page.bounds("drag-card").is_none(), "{:?}", page.words());
    page.let_go()?;
    assert!(page.says("nothing moved"), "{:?}", page.words());
    assert_eq!(lines_that_start(&page, "results move"), 0);
    Ok(())
}

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn the_rows_that_are_dragged_are_faint_where_they_were_while_it_goes_and_whole_after()
-> Result<(), Error> {
    let mut page = open(DRAG_PAGE)?;
    let b = point_of(&page, "results/row/b");
    page.click_holding(b, control())?;
    let a = point_of(&page, "results/row/a");
    page.click_holding(a, control())?;
    assert_eq!(opacity_of(&mut page, "results/row/a"), 1.0);
    page.hold_drag("results/row/a", "results/row/d")?;
    // The rows marked go together; a row that is not among them stays as it is.
    assert!(opacity_of(&mut page, "results/row/a") < 0.5);
    assert!(opacity_of(&mut page, "results/row/b") < 0.5);
    assert_eq!(opacity_of(&mut page, "results/row/c"), 1.0);
    page.let_go()?;
    for name in ["a", "b", "c"] {
        assert_eq!(
            opacity_of(&mut page, &format!("results/row/{name}")),
            1.0,
            "{name} after the drop"
        );
    }
    // Given up with escape they are whole again too.
    page.hold_drag("results/row/c", "results/row/dir")?;
    assert!(opacity_of(&mut page, "results/row/c") < 0.5);
    page.press("escape")?;
    assert_eq!(opacity_of(&mut page, "results/row/c"), 1.0);
    page.let_go()?;
    Ok(())
}

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn alt_held_puts_the_mark_of_a_copy_on_the_card_and_the_drop_is_a_copy() -> Result<(), Error> {
    let mut page = open(DRAG_PAGE)?;
    page.hold_drag("results/row/c", "results/row/dir")?;
    assert!(page.bounds("drag-card").is_some());
    assert!(
        page.bounds("drag-card/copy").is_none(),
        "no mark while alt is up"
    );
    // Alt goes down with the pointer still: the card says so at once.
    page.hold(alt())?;
    assert!(
        page.bounds("drag-card/copy").is_some(),
        "{:?}",
        page.words()
    );
    assert_eq!(page.words_in("drag-card/copy"), ["+"]);
    // And up again.
    page.release()?;
    assert!(page.bounds("drag-card/copy").is_none());
    page.hold(alt())?;
    page.let_go()?;
    assert!(page.says("moved c to dir copy"), "{:?}", page.words());
    assert_eq!(
        log(&page).last().map(String::as_str),
        Some("results move copy=true target=dir")
    );
    Ok(())
}

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn the_pointer_is_grabbing_over_what_takes_a_drag_and_not_allowed_where_nothing_does()
-> Result<(), Error> {
    use pencere_view::Cursor;
    let mut page = open(DRAG_PAGE)?;
    // Over a row that takes nothing.
    page.hold_drag("results/row/c", "results/row/b")?;
    assert_eq!(page.cursor(), Some(Cursor::NotAllowed));
    // Over a folder of the list, a row of the other list, and what the page made a target.
    for target in ["results/row/dir", "places/row/docs", "bin"] {
        let at = point_of(&page, target);
        page.move_to(at)?;
        assert_eq!(page.cursor(), Some(Cursor::Grabbing), "over {target}");
    }
    // Over the gap between them, where nothing is.
    page.move_to(pencere_view::Point::new(5.0, 495.0))?;
    assert_eq!(page.cursor(), Some(Cursor::NotAllowed));
    // Given up: the pointer is the page's again, as the host is told at the next move (a key's reply carries no shape).
    page.press("escape")?;
    page.move_to(pencere_view::Point::new(6.0, 495.0))?;
    assert_eq!(page.cursor(), Some(Cursor::Arrow));
    page.let_go()?;
    // Put down on a folder, the drag is over and the shape with it, and so where nothing took it.
    page.hold_drag("results/row/c", "results/row/dir")?;
    assert_eq!(page.cursor(), Some(Cursor::Grabbing));
    page.let_go()?;
    assert!(page.says("moved c to dir plain"), "{:?}", page.words());
    assert_ne!(page.cursor(), Some(Cursor::Grabbing));
    assert_ne!(page.cursor(), Some(Cursor::NotAllowed));
    page.hold_drag("results/row/a", "results/row/b")?;
    assert_eq!(page.cursor(), Some(Cursor::NotAllowed));
    page.let_go()?;
    assert_ne!(page.cursor(), Some(Cursor::NotAllowed));
    Ok(())
}

const DRAG_LONG: &str = r#"
S.items = {}
for index = 1, 200 do
    table.insert(S.items, { key = "k" .. index, title = "Item " .. index })
end
S.state = { cursor = nil, marks = {} }
view = function(u)
    return pencere.div():size_full():gap(4)
        :child(u:list("results", { items = S.items, state = S.state, height = 24, drag = true }))
end
"#;

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn a_list_goes_by_itself_while_a_drag_is_held_at_its_bottom_edge_and_stops_where_it_is_not()
-> Result<(), Error> {
    use pencere_view::Point;
    let mut page = open(DRAG_LONG)?;
    let offset = |page: &Headless| {
        page.scroll_extent("results")
            .expect("a list that scrolls")
            .offset
            .y
    };
    assert_eq!(offset(&page), 0.0);
    let list = page.bounds("results").expect("the list");
    let start = point_of(&page, "results/row/k2");
    let edge = Point::new(start.x, list.y + list.h - 4.0);
    page.hold_drag_between(start, edge)?;
    page.advance(0.5)?;
    let down = offset(&page);
    assert!(down > 100.0, "the list went down by itself: {down}");
    // It goes on as the time goes while the pointer stays, and not by itself where it does not.
    page.advance(0.5)?;
    assert!(
        offset(&page) > down + 100.0,
        "{} after {down}",
        offset(&page)
    );
    let middle = Point::new(start.x, list.y + list.h / 2.0);
    page.move_to(middle)?;
    let held = offset(&page);
    page.advance(0.5)?;
    assert_eq!(offset(&page), held, "away from the edge it stays");
    // At the top edge it goes back up.
    page.move_to(Point::new(start.x, list.y + 4.0))?;
    page.advance(0.5)?;
    assert!(
        offset(&page) < held - 100.0,
        "{} from {held}",
        offset(&page)
    );
    // Where the pointer has left the page (the system took the drag) the list stays where it is.
    page.move_to(Point::new(start.x, list.y + list.h - 4.0))?;
    page.advance(0.2)?;
    page.pointer(pencere_view::Input::Leave)?;
    let left = offset(&page);
    page.advance(0.5)?;
    assert_eq!(
        offset(&page),
        left,
        "a pointer that left the page does not scroll the list"
    );
    page.let_go()?;
    // And a list that no drag is held in does not go by itself.
    let at_rest = offset(&page);
    page.advance(0.5)?;
    assert_eq!(offset(&page), at_rest);
    Ok(())
}

const DRAG_TABS: &str = r#"
S.items = {
    { key = "a", title = "Alpha" },
    { key = "b", title = "A name of a row that is much too long to fit on a card that is cut where the page ends and not past it" },
}
S.state = { cursor = nil, marks = {} }
S.said = "nothing moved"
view = function(u)
    return pencere.div():size_full():col():gap(8)
        :child(u:tabs("tabs", { items = { { key = "x", title = "One" }, { key = "y", title = "Two" } }, active = "x", reorder = true }))
        :child(u:list("results", { items = S.items, state = S.state, height = 24, drag = true }))
        :child(pencere.text(S.said))
end
on_action = function(act)
    if act.kind == "move" then
        S.said = "moved " .. table.concat(act.keys, ",") .. " to " .. tostring(act.target)
    end
end
"#;

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn a_part_of_another_component_that_is_no_row_takes_nothing_of_a_list_and_a_long_card_is_cut_where_the_page_ends()
-> Result<(), Error> {
    use pencere_view::Cursor;
    let mut page = open(DRAG_TABS)?;
    // The reorder tabs are drop targets of their own, and not the page's: the drag is not allowed over one.
    page.hold_drag("results/row/a", "tabs/tab/y")?;
    assert_eq!(page.cursor(), Some(Cursor::NotAllowed));
    page.let_go()?;
    assert!(page.says("nothing moved"), "{:?}", page.words());
    // A card that is long keeps to the room right of the pointer: where the page ends the words fade.
    let list = page.bounds("results").expect("the list");
    let start = point_of(&page, "results/row/b");
    page.hold_drag_between(
        start,
        pencere_view::Point::new(list.x + list.w - 120.0, start.y + 40.0),
    )?;
    let card = page.bounds("drag-card").expect("the card");
    assert!(
        card.x + card.w <= list.x + list.w + 8.5,
        "the card stays in the page: {card:?} of {list:?}"
    );
    page.let_go()?;
    Ok(())
}

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn rows_put_down_on_a_row_of_another_list_are_a_move_into_it_and_on_what_the_page_took_they_are_a_move_to_its_name()
-> Result<(), Error> {
    let mut page = open(DRAG_PAGE)?;
    // The other list draws the row as the target while the drag is over it, though it drags nothing itself.
    page.hold_drag("results/row/a", "places/row/docs")?;
    assert!(page.says("Documents [drop here]"), "{:?}", page.words());
    assert!(!page.says("Home [drop here]"));
    page.let_go()?;
    assert!(
        page.says("moved a to docs into places:docs plain"),
        "{:?}",
        page.words()
    );
    assert_eq!(
        log(&page).last().map(String::as_str),
        Some("results move copy=false target=docs")
    );
    assert!(!page.says("[drop here]"), "{:?}", page.words());
    // Two marked ones go together, in the list's order.
    let b = point_of(&page, "results/row/b");
    page.click_holding(b, control())?;
    let c = point_of(&page, "results/row/c");
    page.click_holding(c, control())?;
    page.hold_drag("results/row/c", "places/row/home")?;
    page.hold(alt())?;
    page.let_go()?;
    assert!(
        page.says("moved b,c to home into places:home copy"),
        "{:?}",
        page.words()
    );
    // An element of the page that is no row: the target is its name, and the page draws it as the target.
    page.hold_drag("results/row/d", "bin")?;
    assert!(page.says("bin [hot]"), "{:?}", page.words());
    page.let_go()?;
    assert!(page.says("moved d to bin plain"), "{:?}", page.words());
    assert!(page.says("bin") && !page.says("bin [hot]"));
    // Let go over nothing, nothing is moved; and a row of the list that takes nothing is none.
    let before = lines_that_start(&page, "results move");
    page.hold_drag("results/row/a", "results/row/b")?;
    page.let_go()?;
    assert_eq!(
        lines_that_start(&page, "results move"),
        before,
        "{:?}",
        log(&page)
    );
    Ok(())
}

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn a_row_that_carries_is_the_systems_drag_once_it_leaves_the_view_and_the_kits_card_and_faint_rows_go()
-> Result<(), Error> {
    use pencere_view::Point;
    let mut page = open(TILES)?;
    let start = point_of(&page, "pics/tile/t5");
    // Inside the view the kit shows the drag.
    page.hold_drag_between(start, point_of(&page, "pics/tile/t9"))?;
    assert!(page.bounds("drag-card").is_some());
    assert!(opacity_of(&mut page, "pics/tile/t5") < 0.5);
    // Past the edge of the view the system's card is the drag, and the kit's is not left under it; the tile stays faint
    // while the system carries it, and whole when that is over.
    page.move_to(Point::new(5000.0, 400.0))?;
    assert!(page.bounds("drag-card").is_none(), "{:?}", page.words());
    assert!(opacity_of(&mut page, "pics/tile/t5") < 0.5);
    assert_eq!(page.carries().len(), 1, "{:?}", page.carries());
    page.finish_carry(false)?;
    assert!(page.bounds("drag-card").is_none());
    assert_eq!(opacity_of(&mut page, "pics/tile/t5"), 1.0);
    Ok(())
}

/// The colours of the icon and of the words of the one node of a tree that says `fields` besides its title and icon.
fn node_colours(fields: &str) -> Result<(String, String), Error> {
    let page = open(&format!(
        r#"
local by = {{ a = {{ title = "alpha", icon = "dot", {fields} }} }}
view = function(u)
    return pencere.div():h(80):child(u:tree("tree", {{ roots = {{ "a" }}, children = function() return nil end,
        item = function(key) return by[key] end, state = {{ expanded = {{}} }} }}))
end
"#
    ))?;
    let (mut icon, mut words) = (None, None);
    for item in &page.list().items {
        match item {
            Paint::Figure(figure) if icon.is_none() => {
                icon = Some(format!("{:?}", figure.paths[0].fill));
            }
            Paint::Text(run) if run.text == "alpha" => words = Some(format!("{:?}", run.color)),
            _ => {}
        }
    }
    Ok((icon.expect("the icon"), words.expect("the words")))
}

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn a_tree_node_with_an_icon_tone_has_its_icon_in_the_colour_and_its_words_in_their_own()
-> Result<(), Error> {
    let (plain_icon, plain_words) = node_colours("")?;
    let (toned_icon, toned_words) = node_colours(r##"tone = "#d9a441""##)?;
    let (kind_icon, kind_words) = node_colours(r##"icon_tone = "#d9a441""##)?;
    assert_ne!(plain_icon, toned_icon, "a tone colours the icon");
    assert_ne!(plain_words, toned_words, "and the words");
    assert_eq!(
        kind_icon, toned_icon,
        "an icon tone colours the icon the same"
    );
    assert_eq!(kind_words, plain_words, "and leaves the words their own");
    Ok(())
}

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn a_tree_and_tiles_have_the_card_and_the_faint_rows_a_list_has_and_a_list_that_drags_nothing_is_as_it_was()
-> Result<(), Error> {
    let mut page = open(TREE_DRAG)?;
    page.hold_drag("files/list/row/src/a.lua", "files/list/row/src/lib")?;
    assert_eq!(page.words_in("drag-card"), ["a.lua"], "{:?}", page.words());
    assert!(opacity_of(&mut page, "files/list/row/src/a.lua") < 0.5);
    page.let_go()?;
    assert!(page.bounds("drag-card").is_none());
    let mut page = open(TILES)?;
    page.hold_drag("pics/tile/t9", "pics/tile/t1")?;
    assert_eq!(page.words_in("drag-card"), ["Tile 9"], "{:?}", page.words());
    assert!(opacity_of(&mut page, "pics/tile/t9") < 0.5);
    page.let_go()?;
    assert!(page.bounds("drag-card").is_none());
    // A list with no `drag` draws no card for a press and a move on a row.
    let mut page = open(LIST)?;
    let start = point_of(&page, "results/row/k2");
    let to = point_of(&page, "results/row/k5");
    page.hold_drag_between(start, to)?;
    assert!(page.bounds("drag-card").is_none());
    page.let_go()?;
    Ok(())
}

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn a_list_gives_the_row_that_files_dragged_in_are_over_and_draws_it_as_a_row_dragged_in_the_view()
-> Result<(), Error> {
    let mut page = open(
        &DRAG_LIST
            .replace(
                "on_action = function(act)",
                r#"on_event = function(event, u)
    if event.type == "files_over" then
        S.state.target = u:row_at("results", { x = event.x, y = event.y })
        S.seen = "over " .. tostring(S.state.target)
        return true
    elseif event.type == "files_left" then
        S.state.target = nil
        return true
    end
end
on_action = function(act)"#,
            )
            .replace(
                ":child(pencere.text(S.said))",
                ":child(pencere.text(S.said)):child(pencere.text(S.seen or \"none\"))",
            ),
    )?;
    page.drag_files_over("results/row/dir", 2)?;
    assert!(page.says("over dir"), "{:?}", page.words());
    // The row is drawn as the row a drag in the view is over: the ground of what is chosen.
    assert!(page.says("Folder [drop here]"), "{:?}", page.words());
    page.drag_files_over("results/row/a", 2)?;
    assert!(
        page.says("over nil"),
        "a row that takes no drop is no row: {:?}",
        page.words()
    );
    assert!(!page.says("[drop here]"), "{:?}", page.words());
    page.drag_files_over("results/row/other", 1)?;
    assert!(
        page.says("over other") && page.says("Other folder [drop here]"),
        "{:?}",
        page.words()
    );
    page.drag_files_away()?;
    assert!(!page.says("[drop here]"), "{:?}", page.words());
    Ok(())
}

const TREE_DRAG: &str = r#"
S.kids = {
    src = { "src/a.lua", "src/b.lua", "src/lib" },
    ["src/lib"] = { "src/lib/x.lua" },
}
S.state = { expanded = { src = true }, cursor = nil, marks = {} }
S.said = "nothing moved"
view = function(u)
    return pencere.div():size_full()
        :child(u:tree("files", { roots = { "src" }, state = S.state, height = 24, multi = true, drag = true,
            drop = function(item) return item.folder == true end,
            children = function(key) return S.kids[key] end,
            item = function(key) return { title = string.match(key, "[^/]+$"), folder = key == "src/lib" or key == "src" } end }))
        :child(pencere.text(S.said))
end
on_action = function(act)
    if act.kind == "move" then
        S.said = "moved " .. table.concat(act.keys, ",") .. " to " .. act.target .. (act.copy and " copy" or " plain")
    elseif act.kind == "mark" then
        S.said = #act.marked .. " marked"
    end
end
"#;

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn a_tree_with_multi_marks_a_range_and_drags_what_is_marked_onto_a_folder() -> Result<(), Error> {
    let mut page = open(TREE_DRAG)?;
    page.click("files/list/row/src/a.lua")?;
    let b = point_of(&page, "files/list/row/src/b.lua");
    page.click_holding(b, shift())?;
    assert_eq!(
        log(&page).last().map(String::as_str),
        Some("files mark how=range key=src/b.lua"),
        "{:?}",
        log(&page)
    );
    assert!(page.says("2 marked"));
    page.drag("files/list/row/src/a.lua", "files/list/row/src/lib")?;
    assert!(
        page.says("moved src/a.lua,src/b.lua to src/lib plain"),
        "{:?}",
        page.words()
    );
    // A row that takes no drop (a file) is no target.
    let before = lines_that_start(&page, "files move");
    page.drag("files/list/row/src/a.lua", "files/list/row/src/b.lua")?;
    assert_eq!(lines_that_start(&page, "files move"), before);
    Ok(())
}

const TILES: &str = r#"
S.items = {}
for index = 1, 400 do
    table.insert(S.items, { key = "t" .. index, title = "Tile " .. index, folder = index == 1,
        carry = index == 5 and { text = "tile five" } or nil })
end
S.state = { cursor = nil, marks = {} }
S.said = "nothing moved"
view = function(u)
    return pencere.div():size_full():p(8)
        :child(u:tiles("pics", { items = S.items, state = S.state, multi = true, drag = true,
            drop = function(item) return item.folder == true end }))
        :child(pencere.text(S.said))
end
on_action = function(act)
    if act.kind == "move" then
        S.said = "moved " .. table.concat(act.keys, ",") .. " to " .. act.target .. (act.copy and " copy" or " plain")
    elseif act.kind == "mark" then
        S.said = #act.marked .. " marked"
    end
end
"#;

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn tiles_stand_in_as_many_lines_as_the_width_holds_and_build_only_the_lines_in_view()
-> Result<(), Error> {
    let mut page = open(TILES)?;
    let first = page.bounds("pics/tile/t1").expect("the first tile");
    assert_eq!(
        page.bounds("pics/tile/t7").expect("t7").y,
        first.y,
        "seven in a line at 800"
    );
    assert!(page.bounds("pics/tile/t8").expect("t8").y > first.y);
    assert!(
        page.bounds("pics/tile/t400").is_none(),
        "only the lines in view are built"
    );
    assert_eq!(accessible(&page, "pics/tile/t1").role, AccessibleRole::Cell);
    page.resize(400.0, 500.0)?;
    let first = page.bounds("pics/tile/t1").expect("the first tile");
    assert_eq!(
        page.bounds("pics/tile/t3").expect("t3").y,
        first.y,
        "three in a line at 400"
    );
    assert!(
        page.bounds("pics/tile/t4").expect("t4").y > first.y,
        "the fourth is on the next line"
    );
    Ok(())
}

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn tiles_go_by_the_arrow_keys_a_line_down_and_a_tile_across_and_mark_a_range_with_shift()
-> Result<(), Error> {
    let mut page = open(TILES)?;
    page.click("pics/tile/t1")?;
    page.press("down")?;
    assert_eq!(
        log(&page).last().map(String::as_str),
        Some("pics select how=key key=t8"),
        "a line below, at seven in a line"
    );
    page.press("right")?;
    assert_eq!(
        log(&page).last().map(String::as_str),
        Some("pics select how=key key=t9")
    );
    page.press("up")?;
    assert_eq!(
        log(&page).last().map(String::as_str),
        Some("pics select how=key key=t2")
    );
    page.press("shift+right")?;
    page.press("shift+right")?;
    assert_eq!(
        log(&page).last().map(String::as_str),
        Some("pics mark how=range key=t4")
    );
    assert!(page.says("3 marked"), "t2 to t4");
    page.press("end")?;
    page.settle()?;
    assert!(
        page.bounds("pics/tile/t400").is_some(),
        "the last tile is brought into view"
    );
    page.press("home")?;
    page.settle()?;
    assert!(page.bounds("pics/tile/t1").is_some());
    Ok(())
}

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn a_tile_opens_asks_for_a_menu_moves_onto_a_folder_and_carries_as_a_row_does() -> Result<(), Error>
{
    use pencere_view::Point;
    let mut page = open(TILES)?;
    page.double_click("pics/tile/t2")?;
    assert!(
        log(&page).contains(&"pics open how=pointer key=t2".to_string()),
        "{:?}",
        log(&page)
    );
    page.right_click("pics/tile/t3")?;
    assert_eq!(
        log(&page).last().map(String::as_str),
        Some("pics context key=t3")
    );
    page.drag("pics/tile/t9", "pics/tile/t1")?;
    assert!(page.says("moved t9 to t1 plain"), "{:?}", page.words());
    // A tile that is not a folder takes nothing.
    page.drag("pics/tile/t9", "pics/tile/t10")?;
    assert_eq!(lines_that_start(&page, "pics move"), 1);
    // And a tile that carries is handed to the system's drag where it leaves the view.
    page.drag_out("pics/tile/t5", Point::new(5000.0, 400.0))?;
    let [carry] = page.carries() else {
        panic!("one drag out of the view: {:?}", page.carries());
    };
    assert_eq!(carry.carry, pencere_view::Carry::text("tile five"));
    Ok(())
}

/// A page whose `source` hears `files_over` and writes the row (the list's, the tree's or the tiles') the files are
/// over to `state.target`, and says which it was.
fn with_files_over(source: &str, component: &str, id: &str) -> String {
    source
        .replace(
            "on_action = function(act)",
            &format!(
                r#"on_event = function(event, u)
    if event.type == "files_over" then
        S.state.target = u:row_at("{id}", {{ x = event.x, y = event.y }})
        S.seen = "over " .. tostring(S.state.target)
        return true
    elseif event.type == "files_left" then
        S.state.target = nil
        S.seen = "left"
        return true
    end
end
on_action = function(act)"#
            ),
        )
        .replace(
            ":child(pencere.text(S.said))",
            &format!(":child(pencere.text(S.said)):child(pencere.text(S.seen or \"{component}\"))"),
        )
}

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn files_dragged_in_over_a_tree_and_over_tiles_give_the_row_that_takes_a_drop() -> Result<(), Error>
{
    let mut tree = open(&with_files_over(TREE_DRAG, "tree", "files"))?;
    tree.drag_files_over("files/list/row/src/lib", 2)?;
    assert!(tree.says("over src/lib"), "{:?}", tree.words());
    // A row that takes no drop is no row: a file.
    tree.drag_files_over("files/list/row/src/b.lua", 2)?;
    assert!(tree.says("over nil"), "{:?}", tree.words());
    tree.drag_files_away()?;
    assert!(tree.says("left"), "{:?}", tree.words());

    let mut tiles = open(&with_files_over(TILES, "tiles", "pics"))?;
    tiles.drag_files_over("pics/tile/t1", 1)?;
    assert!(tiles.says("over t1"), "{:?}", tiles.words());
    tiles.drag_files_over("pics/tile/t2", 1)?;
    assert!(tiles.says("over nil"), "{:?}", tiles.words());
    tiles.drag_files_away()?;
    assert!(tiles.says("left"), "{:?}", tiles.words());
    Ok(())
}

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn a_page_asks_whether_the_kit_has_the_range_the_drag_the_tree_that_marks_and_the_tiles()
-> Result<(), Error> {
    let page = open(
        r#"
view = function(u)
    local words = ""
    for _, name in { "ui.list.range", "ui.list.drag", "ui.tree.multi", "ui.tiles", "ui.tiles.nope" } do
        words = words .. (pencere.has(name) and "t" or "f")
    end
    return pencere.text("has=" .. words)
end
"#,
    )?;
    assert!(page.says("has=ttttf"), "{:?}", page.words());
    Ok(())
}

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn a_wrong_drag_drop_or_tile_size_is_a_mistake_of_the_page() {
    assert!(
        failing(
            r#"
view = function(u)
    return u:list("results", { items = {}, drag = "yes" })
end
"#
        )
        .contains("drag")
    );
    assert!(
        failing(
            r#"
view = function(u)
    return u:tiles("pics", { items = {}, tile_width = 0 })
end
"#
        )
        .contains("tile"),
    );
    assert!(
        failing(
            r#"
view = function(u)
    return u:tree("files", { roots = {}, children = function() end, drop = true })
end
"#
        )
        .contains("drop")
    );
}

// --- What moves ---------------------------------------------------------------------------------------

/// The boxes of the page that are going out: drawn, and answering nothing.
fn going(page: &mut Headless) -> usize {
    page.inspect(true);
    page.inspection()
        .expect("an inspection")
        .items
        .iter()
        .filter(|item| item.element.exiting)
        .count()
}

/// The alpha of the ground the page draws in the box of the element named `name`.
fn ground_of(page: &Headless, name: &str) -> f32 {
    let at = bounds_of(page, name);
    page.list()
        .items
        .iter()
        .find_map(|item| match item {
            Paint::Quad(quad)
                if (quad.rect.x - at.x).abs() < 0.5
                    && (quad.rect.y - at.y).abs() < 0.5
                    && (quad.rect.w - at.w).abs() < 0.5 =>
            {
                quad.fill.map(|fill| fill.alpha)
            }
            _ => None,
        })
        .unwrap_or(0.0)
}

fn a_dialog_page(options: &str) -> String {
    DIALOG.replace(
        "title = \"Save changes to a.lua?\",",
        &format!("title = \"Save changes to a.lua?\", {options}"),
    )
}

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn a_dialog_goes_out_as_it_comes_in_over_the_themes_moves_and_the_card_sinks() -> Result<(), Error>
{
    let mut page = open(&a_dialog_page(""))?;
    page.click("open")?;
    page.advance(0.6)?;
    let card = bounds_of(&page, "unsaved/card");
    assert_eq!(going(&mut page), 0);
    page.press("enter")?;
    page.step()?;
    assert!(!page.says("Don't Save") || going(&mut page) > 0);
    assert!(
        page.bounds("unsaved/card").is_none(),
        "the page does not draw it: it is going"
    );
    assert!(
        going(&mut page) >= 2,
        "the scrim and the card are drawn while they go: {}",
        going(&mut page)
    );
    page.advance(0.12)?;
    assert!(going(&mut page) >= 2, "half the theme's 0.24 seconds on");
    page.inspect(true);
    let inspection = page.inspection().expect("an inspection");
    let ghosts: Vec<_> = inspection
        .items
        .iter()
        .filter(|item| item.element.exiting)
        .collect();
    let sunk = ghosts
        .iter()
        .filter(|item| {
            (item.element.rect.w - card.w).abs() < 0.5 && (item.element.rect.h - card.h).abs() < 0.5
        })
        .map(|item| item.element.rect.y)
        .next()
        .expect("the card, drawn as large as it was");
    assert!(sunk > card.y, "it sinks as it goes: {sunk} from {}", card.y);
    assert!(
        ghosts
            .iter()
            .all(|item| item.element.opacity < 1.0 && item.element.id.is_none())
    );
    page.advance(0.4)?;
    assert_eq!(going(&mut page), 0, "and it is gone after its seconds");
    Ok(())
}

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn a_dialog_goes_at_once_where_its_motion_is_false_and_over_its_own_seconds_where_it_says()
-> Result<(), Error> {
    let mut page = open(&a_dialog_page("motion = false,"))?;
    page.click("open")?;
    page.advance(0.6)?;
    page.press("enter")?;
    page.step()?;
    assert_eq!(going(&mut page), 0, "motion = false: at once");
    assert!(!page.says("Don't Save"));
    let mut page = open(&a_dialog_page("motion = { seconds = 1, rise = 0 },"))?;
    page.click("open")?;
    page.advance(1.5)?;
    page.press("enter")?;
    page.step()?;
    page.advance(0.8)?;
    assert!(going(&mut page) >= 2, "the page's own seconds: still going");
    page.advance(0.4)?;
    assert_eq!(going(&mut page), 0);
    // A motion that is not one is the page's mistake.
    let why = failing(
        &a_dialog_page("motion = { seconds = 'long' },")
            .replace("S.asking = false", "S.asking = true"),
    );
    assert!(why.contains("motion"), "{why}");
    Ok(())
}

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn a_dialog_goes_at_once_where_motion_is_reduced() -> Result<(), Error> {
    let mut page = Headless::script(page_of(&a_dialog_page("")))
        .size(800.0, 500.0)
        .reduce_motion(true)
        .open()?;
    page.click("open")?;
    page.advance(0.6)?;
    page.press("enter")?;
    page.step()?;
    assert_eq!(going(&mut page), 0);
    Ok(())
}

/// A list of files with buttons that add and remove one, its motion as `OPTIONS` says.
const FILES: &str = r#"
S.items = { { key = "a", title = "Alpha" }, { key = "b", title = "Beta" }, { key = "c", title = "Gamma" } }
S.count = 0
view = function(u)
    return pencere.div():h(300):w(300):gap(4)
        :child(u:button("add", { title = "Add" }))
        :child(u:button("drop", { title = "Drop" }))
        :child(u:list("files", { items = S.items, OPTIONS }))
end
on_action = function(act)
    if act.from == "add" then
        S.count += 1
        table.insert(S.items, 1, { key = "n" .. S.count, title = "New " .. S.count })
    elseif act.from == "drop" then
        table.remove(S.items, 1)
    end
end
"#;

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn a_list_that_moves_has_a_row_added_come_in_and_the_others_slide_and_one_taken_go_out()
-> Result<(), Error> {
    let mut page = open(&FILES.replace("OPTIONS", "motion = true,"))?;
    page.advance(0.6)?;
    let at_rest = bounds_of(&page, "files/row/a");
    assert_eq!(
        going(&mut page),
        0,
        "the page as it first is drawn does not move"
    );
    page.click("add")?;
    page.step()?;
    assert!(
        opacity_of(&mut page, "files/row/n1") < 1.0,
        "the row added comes in"
    );
    assert!(
        bounds_of(&page, "files/row/a").y < at_rest.y + 8.0,
        "the others are where they were, to slide: {:?} {:?}",
        bounds_of(&page, "files/row/a"),
        at_rest
    );
    page.advance(0.12)?;
    let sliding = bounds_of(&page, "files/row/a").y;
    assert!(
        sliding > at_rest.y && sliding < at_rest.y + at_rest.h,
        "{sliding} {at_rest:?}"
    );
    page.advance(0.6)?;
    assert_eq!(opacity_of(&mut page, "files/row/n1"), 1.0);
    let moved = bounds_of(&page, "files/row/a");
    assert!(
        (moved.y - (at_rest.y + at_rest.h)).abs() < 0.5,
        "{moved:?} from {at_rest:?}"
    );
    // One taken goes out where it was, fainter, while the rest come up.
    page.click("drop")?;
    page.step()?;
    assert!(page.bounds("files/row/n1").is_none());
    assert!(going(&mut page) >= 1, "the row that went is drawn");
    page.advance(0.12)?;
    assert!(going(&mut page) >= 1);
    page.advance(0.6)?;
    assert_eq!(going(&mut page), 0);
    assert!((bounds_of(&page, "files/row/a").y - at_rest.y).abs() < 0.5);
    assert_eq!(page.audit(), [], "{}", crate::audit::report(&page.audit()));
    Ok(())
}

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn a_list_has_its_rows_there_at_once_where_it_does_not_say_motion() -> Result<(), Error> {
    let mut page = open(&FILES.replace("OPTIONS", ""))?;
    page.advance(0.6)?;
    let at_rest = bounds_of(&page, "files/row/a");
    page.click("add")?;
    page.step()?;
    assert_eq!(opacity_of(&mut page, "files/row/n1"), 1.0);
    assert!((bounds_of(&page, "files/row/a").y - (at_rest.y + at_rest.h)).abs() < 0.5);
    page.hover("files/row/b")?;
    page.step()?;
    assert!(
        ground_of(&page, "files/row/b") >= 0.05 - 1.0e-4,
        "the ground is there at once"
    );
    page.click("drop")?;
    page.step()?;
    assert_eq!(going(&mut page), 0);
    let mut page = open(&FILES.replace("OPTIONS", "motion = false,"))?;
    page.advance(0.6)?;
    page.click("add")?;
    page.step()?;
    assert_eq!(opacity_of(&mut page, "files/row/n1"), 1.0);
    Ok(())
}

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn the_ground_of_a_row_follows_the_pointer_and_the_page_can_take_each_part_of_the_motion_off()
-> Result<(), Error> {
    let mut page = open(&FILES.replace("OPTIONS", "motion = true,"))?;
    page.advance(0.6)?;
    page.hover("files/row/b")?;
    page.step()?;
    let first = ground_of(&page, "files/row/b");
    page.advance(0.1)?;
    let between = ground_of(&page, "files/row/b");
    page.advance(0.6)?;
    let rest = ground_of(&page, "files/row/b");
    assert!(rest > 0.0, "{rest}");
    assert!(
        first < between && between < rest,
        "{first} < {between} < {rest}"
    );
    // Without `color` the ground is there at once; without `place` the others do not slide; without
    // `enter` or `exit` a row is there and gone at once.
    let mut page = open(&FILES.replace(
        "OPTIONS",
        "motion = { color = false, place = false, enter = false, exit = false },",
    ))?;
    page.advance(0.6)?;
    let at_rest = bounds_of(&page, "files/row/a");
    page.hover("files/row/b")?;
    page.step()?;
    assert!(ground_of(&page, "files/row/b") >= 0.05 - 1.0e-4);
    page.click("add")?;
    page.step()?;
    assert_eq!(opacity_of(&mut page, "files/row/n1"), 1.0);
    assert!((bounds_of(&page, "files/row/a").y - (at_rest.y + at_rest.h)).abs() < 0.5);
    page.click("drop")?;
    page.step()?;
    assert_eq!(going(&mut page), 0);
    // A motion that is not one is the page's mistake.
    let why = failing(&FILES.replace("OPTIONS", "motion = { seconds = 'long' },"));
    assert!(why.contains("motion"), "{why}");
    let why = failing(&FILES.replace("OPTIONS", "motion = { speed = 1 },"));
    assert!(why.contains("speed"), "{why}");
    Ok(())
}

const PROGRESS: &str = r#"
S.value = 0.2
view = function(u)
    return pencere.div():w(200):gap(4)
        :child(u:button("go", { title = "Go" }))
        :child(u:progress(S.value, { OPTIONS }))
end
on_action = function(act)
    if act.from == "go" then
        S.value = 0.8
    end
end
"#;

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn a_progress_that_says_motion_has_its_fill_follow_its_value_and_one_that_does_not_jumps()
-> Result<(), Error> {
    let mut page = open(&PROGRESS.replace("OPTIONS", "id = 'up', motion = true"))?;
    page.advance(0.6)?;
    assert!((bounds_of(&page, "up/fill").w - 40.0).abs() < 0.5);
    page.click("go")?;
    page.step()?;
    let first = bounds_of(&page, "up/fill").w;
    assert!(
        (40.0..80.0).contains(&first),
        "it starts where it was: {first}"
    );
    page.advance(0.1)?;
    let between = bounds_of(&page, "up/fill").w;
    assert!(between > 40.5 && between < 159.5, "{between}");
    page.advance(0.6)?;
    assert!((bounds_of(&page, "up/fill").w - 160.0).abs() < 0.5);
    // Without motion it is at its value at once, as it was.
    let mut page = open(&PROGRESS.replace("OPTIONS", ""))?;
    page.advance(0.6)?;
    page.click("go")?;
    page.step()?;
    let accessible = page
        .outline()
        .accessible
        .iter()
        .find(|item| item.role == AccessibleRole::Progress)
        .expect("a progress")
        .state
        .value
        .clone();
    assert_eq!(accessible.as_deref(), Some("80%"));
    // It goes over the page's own seconds, and a progress that moves is named.
    let mut page = open(&PROGRESS.replace("OPTIONS", "id = 'up', motion = { seconds = 2 }"))?;
    page.advance(0.6)?;
    page.click("go")?;
    page.step()?;
    page.advance(1.0)?;
    assert!(bounds_of(&page, "up/fill").w < 159.0, "still on its way");
    let why = failing(&PROGRESS.replace("OPTIONS", "motion = true"));
    assert!(why.contains("named"), "{why}");
    Ok(())
}

/// A list of one row whose title does not fit, in a theme that says how far the names fade.
const LONG_NAME: &str = r#"
options = { theme = { THEME } }
view = function(u)
    return pencere.div():w(200):h(100):child(u:list("files", { items = {
        { key = "a", title = "A name much longer than the room that it has in a list of files" } } }))
end
"#;

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn a_name_that_does_not_fit_a_row_thins_out_over_the_themes_fade_and_has_no_ellipsis()
-> Result<(), Error> {
    let fade_of = |theme: &str| -> Result<(f32, String), Error> {
        let page = open(&LONG_NAME.replace("THEME", theme))?;
        let run = page
            .list()
            .items
            .iter()
            .find_map(|item| match item {
                Paint::Text(run) if run.text.starts_with("A name") => Some(run.clone()),
                _ => None,
            })
            .expect("the name is drawn");
        let fade = run.clip.fade.expect("it thins out at its end");
        Ok((fade.widths[2], run.text))
    };
    let (own, words) = fade_of("")?;
    assert!(!words.contains('…'), "{words}");
    assert!(
        own > 0.0 && (own - 22.0).abs() > 0.5,
        "the kit's own, two letters' widths: {own}"
    );
    assert_eq!(fade_of("fade = 22")?.0, 22.0);
    assert_eq!(fade_of("fade = 40")?.0, 40.0);
    Ok(())
}

/// A list of three hundred files, built as the person scrolls, with a button to drop the first.
const LONG_FILES: &str = r#"
S.items = {}
for i = 1, 300 do
    S.items[i] = { key = "k" .. i, title = "File " .. i }
end
view = function(u)
    return pencere.div():h(300):w(300):gap(4)
        :child(u:button("drop", { title = "Drop" }))
        :child(u:list("files", { items = S.items, motion = true }))
end
on_action = function(act)
    if act.from == "drop" then
        table.remove(S.items, 1)
    end
end
"#;

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn a_long_list_that_moves_has_a_row_taken_go_out_and_the_rest_slide_and_scrolling_moves_nothing()
-> Result<(), Error> {
    let mut page = open(LONG_FILES)?;
    page.advance(0.6)?;
    assert!(
        page.bounds("files/row/k300").is_none(),
        "only the rows near the view are built"
    );
    let second = bounds_of(&page, "files/row/k2");
    page.click("drop")?;
    page.step()?;
    assert!(going(&mut page) >= 1, "the row taken goes out where it was");
    assert!(
        bounds_of(&page, "files/row/k2").y > second.y - second.h,
        "the next slides up from where it was"
    );
    page.advance(0.6)?;
    assert_eq!(going(&mut page), 0);
    assert!((bounds_of(&page, "files/row/k2").y - (second.y - second.h)).abs() < 0.5);
    // Scrolled a long way, the rows that come into view and the rows that went are not moved, in the
    // frames the page is built again for it either.
    page.scroll_to("files", 2000.0)?;
    page.step()?;
    assert!(
        page.bounds("files/row/k90").is_some() && page.bounds("files/row/k2").is_none(),
        "it is scrolled far"
    );
    for _ in 0..12 {
        page.step()?;
        assert_eq!(going(&mut page), 0, "nothing goes out for scrolling");
        let faint: Vec<String> = (1..=300)
            .filter_map(|n| {
                let name = format!("files/row/k{n}");
                page.bounds(&name)?;
                (opacity_of(&mut page, &name) < 1.0).then_some(name)
            })
            .collect();
        assert!(
            faint.is_empty(),
            "nothing comes in for scrolling: {faint:?}"
        );
    }
    Ok(())
}

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn a_dialog_that_goes_is_not_read_to_a_screen_reader_nor_kept_from_the_keyboard()
-> Result<(), Error> {
    let mut page = open(DIALOG)?;
    page.click("open")?;
    page.advance(0.6)?;
    assert!(page.reading().text().contains("alertdialog"));
    page.press("enter")?;
    page.step()?;
    assert!(going(&mut page) >= 2, "it is drawn while it goes");
    let text = page.reading().text();
    assert!(
        !text.contains("dialog") && !text.contains("Don't Save"),
        "a screen reader is not told of what is going: {text}"
    );
    assert_eq!(
        keys_at(&page),
        "keys at open in page",
        "the keyboard is back"
    );
    Ok(())
}

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn a_dialog_opened_again_while_the_last_goes_is_the_one_there_is() -> Result<(), Error> {
    let mut page = open(DIALOG)?;
    page.click("open")?;
    page.advance(0.6)?;
    page.press("enter")?;
    page.step()?;
    page.advance(0.05)?;
    assert!(going(&mut page) >= 2, "the last is still going");
    page.click("open")?;
    page.step()?;
    assert!(
        page.bounds("unsaved/card").is_some(),
        "the new card is on the page"
    );
    let text = page.reading().text();
    assert_eq!(
        text.matches("alertdialog").count(),
        1,
        "one dialog is read: {text}"
    );
    assert_eq!(keys_at(&page), "keys at unsaved/action/save in page");
    assert_eq!(
        going(&mut page),
        0,
        "the one that went is not drawn beside the new: one scrim and one card"
    );
    page.advance(0.6)?;
    assert_eq!(going(&mut page), 0, "nothing of the first is left");
    assert_eq!(opacity_of(&mut page, "unsaved/card"), 1.0);
    assert!(page.says("Don't Save"), "the new one stays");
    page.press("enter")?;
    page.step()?;
    assert_eq!(
        log(&page),
        [
            "open press",
            "unsaved answer key=save",
            "open press",
            "unsaved answer key=save"
        ]
    );
    Ok(())
}

/// A list of forty files the page reads six of when it is asked to: the rest are placeholders.
const LAZY_FILES: &str = r#"
S.items = {}
S.count = 10
S.shown = true
view = function(u)
    local root = pencere.div():h(300):w(300):gap(4)
        :child(u:button("read", { title = "Read" }))
        :child(u:button("hide", { title = "Hide" }))
    if S.shown then
        root:child(u:list("files", { count = S.count, items = S.items, motion = true }))
    end
    return root
end
on_action = function(act)
    if act.from == "read" then
        -- The page reads six, and knows how many there are now.
        for i = 1, 6 do
            S.items[i] = { key = "k" .. i, title = "File " .. i }
        end
        S.count = 40
        S.shown = true
    elseif act.from == "hide" then
        S.shown = false
    end
end
"#;

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn a_row_that_takes_the_place_of_one_not_read_yet_is_there_and_does_not_come_in()
-> Result<(), Error> {
    let mut page = open(LAZY_FILES)?;
    page.advance(0.6)?;
    assert!(
        page.bounds("files/row/k1").is_none(),
        "nothing is read yet: placeholders"
    );
    page.click("read")?;
    page.step()?;
    for n in 1..=3 {
        let name = format!("files/row/k{n}");
        assert!(page.bounds(&name).is_some(), "{name} is read");
        assert_eq!(
            opacity_of(&mut page, &name),
            1.0,
            "{name} was there as a placeholder: it is not new"
        );
    }
    assert_eq!(going(&mut page), 0);
    // Drawn again a little later, in the time a second render may be drawn in, it is still there.
    page.advance(0.1)?;
    assert_eq!(opacity_of(&mut page, "files/row/k1"), 1.0);
    Ok(())
}

/// A modal with a list in it whose rows go out over half a second, longer than the modal does.
const MODAL_LIST: &str = r#"
S.asking = false
S.items = { { key = "a", title = "A" }, { key = "b", title = "B" }, { key = "c", title = "C" } }
view = function(u)
    local root = pencere.div():child(u:button("open", { title = "Open" }))
    if S.asking then
        root:child(u:modal("m", { label = "Files" },
            pencere.div():w(240):h(120):child(u:list("files", { items = S.items, motion = { seconds = 0.5 } }))))
    end
    return root
end
on_action = function(act)
    if act.from == "open" then
        S.asking = true
    elseif act.from == "m" and act.kind == "dismiss" then
        S.asking = false
    end
end
"#;

// What the library draws holds a row's going in the card's, so this holds on the old code too: it guards what
// the person sees (the view's tests have the box that goes with a row directly in it, which did not).
#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn a_modal_with_a_list_that_moves_has_nothing_left_going_once_it_has_gone() -> Result<(), Error> {
    let mut page = open(MODAL_LIST)?;
    page.click("open")?;
    page.advance(0.8)?;
    assert!(page.bounds("files/row/a").is_some());
    page.press("escape")?;
    page.step()?;
    assert!(going(&mut page) > 0, "the modal goes");
    page.advance(0.3)?;
    assert_eq!(
        going(&mut page),
        0,
        "the rows have no half second of their own once the modal has gone"
    );
    Ok(())
}

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn a_lazy_list_shown_again_with_rows_where_it_had_placeholders_long_before_has_them_come_in()
-> Result<(), Error> {
    let mut page = open(LAZY_FILES)?;
    page.advance(0.6)?;
    page.click("hide")?;
    for _ in 0..6 {
        page.step()?;
    }
    page.click("read")?;
    page.step()?;
    assert!(
        opacity_of(&mut page, "files/row/k1") < 1.0,
        "the placeholders were not drawn just before: these rows are new"
    );
    Ok(())
}

/// Two folders with a row of the same name (`readme`) in both, a button that goes into the other and one that
/// takes the first row of the one it is in, the list's motion as `OPTIONS` says.
const FOLDERS: &str = r#"
S.folders = {
    a = { { key = "readme", title = "README.md" }, { key = "a1", title = "Alpha" }, { key = "a2", title = "Beta" } },
    b = { { key = "b1", title = "Gamma" }, { key = "b2", title = "Delta" }, { key = "readme", title = "README.md" } },
}
S.at = "a"
view = function(u)
    return pencere.div():h(300):w(300):gap(4)
        :child(u:button("go", { title = "Go" }))
        :child(u:button("drop", { title = "Drop" }))
        :child(u:list("files", { items = S.folders[S.at], OPTIONS }))
end
on_action = function(act)
    if act.from == "go" then
        S.at = S.at == "a" and "b" or "a"
    elseif act.from == "drop" then
        table.remove(S.folders[S.at], 1)
    end
end
"#;

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn a_list_that_goes_into_another_folder_has_its_rows_at_once_where_the_page_says_the_set()
-> Result<(), Error> {
    let mut page = open(&FOLDERS.replace("OPTIONS", "motion = { set = S.at },"))?;
    page.advance(0.6)?;
    page.click("go")?;
    page.step()?;
    assert_eq!(going(&mut page), 0, "no row of the old folder is drawn");
    assert!(
        page.bounds("files/row/a1").is_none() && !page.says("Alpha"),
        "the rows of the old folder are gone"
    );
    assert_eq!(
        opacity_of(&mut page, "files/row/b1"),
        1.0,
        "a row of the new folder is not fading in"
    );
    let readme = bounds_of(&page, "files/row/readme");
    let gamma = bounds_of(&page, "files/row/b1");
    assert!(
        readme.y > gamma.y,
        "README.md is the last row of the new folder"
    );
    page.advance(0.12)?;
    assert_eq!(going(&mut page), 0);
    assert_eq!(
        bounds_of(&page, "files/row/readme"),
        readme,
        "the row of the same name does not slide from where it was"
    );
    page.advance(0.6)?;
    assert_eq!(bounds_of(&page, "files/row/readme"), readme);
    assert_eq!(opacity_of(&mut page, "files/row/b2"), 1.0);
    // A change within the folder moves as a list's does: the row taken goes out and the others come up.
    page.click("drop")?;
    page.step()?;
    assert!(
        going(&mut page) >= 1,
        "a row taken from the new folder goes out"
    );
    page.advance(0.6)?;
    assert_eq!(going(&mut page), 0);
    // Back to the first: at once again.
    page.click("go")?;
    page.step()?;
    assert_eq!(going(&mut page), 0);
    assert_eq!(opacity_of(&mut page, "files/row/a2"), 1.0);
    assert_eq!(page.audit(), [], "{}", crate::audit::report(&page.audit()));
    Ok(())
}

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn a_list_that_says_no_set_has_the_rows_of_another_folder_cross_and_slide_as_rows_do()
-> Result<(), Error> {
    let mut page = open(&FOLDERS.replace("OPTIONS", "motion = true,"))?;
    page.advance(0.6)?;
    let was = bounds_of(&page, "files/row/readme");
    page.click("go")?;
    page.step()?;
    assert!(
        going(&mut page) >= 1,
        "the rows of the old folder go out where they were"
    );
    assert!(
        opacity_of(&mut page, "files/row/b1") < 1.0,
        "and those of the new come in"
    );
    let start = bounds_of(&page, "files/row/readme").y;
    assert!(
        start < was.y + 8.0,
        "the row of the same name starts where it was: {start} from {}",
        was.y
    );
    page.advance(0.6)?;
    assert!(
        bounds_of(&page, "files/row/readme").y > start + was.h,
        "and slides to its place in the new folder"
    );
    Ok(())
}

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn a_set_is_a_string_or_a_number_and_a_motion_with_one_is_a_motion() -> Result<(), Error> {
    for bad in [
        "motion = { set = true },",
        "motion = { set = {} },",
        "motion = { set = 0 / 0 },",
    ] {
        let why = failing(&FOLDERS.replace("OPTIONS", bad));
        assert!(why.contains("set"), "{bad}: {why}");
    }
    // A number is a set as a word is: another number is another set, and the same is the same.
    let mut page = open(&FOLDERS.replace("OPTIONS", "motion = { set = S.at == 'a' and 1 or 2 },"))?;
    page.advance(0.6)?;
    page.click("go")?;
    page.step()?;
    assert_eq!(going(&mut page), 0, "another number is another set");
    let mut page = open(&FOLDERS.replace("OPTIONS", "motion = { set = 7 },"))?;
    page.advance(0.6)?;
    page.click("go")?;
    page.step()?;
    assert!(
        going(&mut page) >= 1,
        "the same number is a change within the set, and it moves"
    );
    Ok(())
}

/// A tree of a folder that a button opens and shuts, its motion as `OPTIONS` says.
const MOVING_TREE: &str = r#"
S.kids = { src = { "src/a.lua", "src/b.lua" } }
S.state = { expanded = {}, cursor = nil }
view = function(u)
    return pencere.div():h(300):w(300):gap(4)
        :child(u:button("fold", { title = "Fold" }))
        :child(u:tree("files", { roots = { "src", "doc" }, state = S.state, height = 24, OPTIONS
            children = function(key) return S.kids[key] end,
            item = function(key) return { title = string.match(key, "[^/]+$") } end }))
end
on_action = function(act)
    if act.from == "fold" then
        S.state.expanded.src = not S.state.expanded.src
    end
end
"#;

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn a_tree_that_moves_has_what_opens_come_in_and_the_rows_under_it_slide_and_what_shuts_go_out()
-> Result<(), Error> {
    let mut page = open(&MOVING_TREE.replace("OPTIONS", "motion = true,"))?;
    page.advance(0.6)?;
    let doc = bounds_of(&page, "files/list/row/doc");
    page.click("fold")?;
    page.step()?;
    assert!(
        opacity_of(&mut page, "files/list/row/src/a.lua") < 1.0,
        "a node that opens comes in"
    );
    assert!(
        bounds_of(&page, "files/list/row/doc").y < doc.y + 2.0 * doc.h,
        "the row under it slides down"
    );
    page.advance(0.12)?;
    let sliding = bounds_of(&page, "files/list/row/doc").y;
    assert!(
        sliding > doc.y && sliding < doc.y + 2.0 * doc.h,
        "{sliding} {doc:?}"
    );
    page.advance(0.6)?;
    assert_eq!(opacity_of(&mut page, "files/list/row/src/a.lua"), 1.0);
    assert!((bounds_of(&page, "files/list/row/doc").y - (doc.y + 2.0 * doc.h)).abs() < 0.5);
    page.click("fold")?;
    page.step()?;
    assert!(
        going(&mut page) >= 2,
        "the nodes that shut go out where they were"
    );
    page.advance(0.6)?;
    assert_eq!(going(&mut page), 0);
    assert!((bounds_of(&page, "files/list/row/doc").y - doc.y).abs() < 0.5);
    // The ground of the row under the pointer follows it, as a list's does.
    page.hover("files/list/row/doc")?;
    page.step()?;
    let first = ground_of(&page, "files/list/row/doc");
    page.advance(0.6)?;
    assert!(first < ground_of(&page, "files/list/row/doc"));
    Ok(())
}

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn a_tree_with_no_motion_is_as_it_was_and_one_that_says_a_motion_that_is_not_one_fails()
-> Result<(), Error> {
    let mut page = open(&MOVING_TREE.replace("OPTIONS", ""))?;
    page.advance(0.6)?;
    page.click("fold")?;
    page.step()?;
    assert_eq!(opacity_of(&mut page, "files/list/row/src/a.lua"), 1.0);
    page.click("fold")?;
    page.step()?;
    assert_eq!(going(&mut page), 0);
    let why = failing(&MOVING_TREE.replace("OPTIONS", "motion = { seconds = 'long' },"));
    assert!(why.contains("tree") || why.contains("seconds"), "{why}");
    Ok(())
}

/// Tiles a button adds one to, takes the first from and widens the room of, their motion as `OPTIONS` says.
const MOVING_TILES: &str = r#"
S.items = {}
for index = 1, 6 do
    table.insert(S.items, { key = "t" .. index, title = "Tile " .. index })
end
S.count = 6
S.wide = true
S.state = { cursor = nil, marks = {} }
view = function(u)
    return pencere.div():size_full():gap(4)
        :child(u:button("add", { title = "Add" }))
        :child(u:button("drop", { title = "Drop" }))
        :child(u:button("narrow", { title = "Narrow" }))
        :child(pencere.div():w(S.wide and 700 or 300):h(400):child(u:tiles("pics", { items = S.items, state = S.state, OPTIONS })))
end
on_action = function(act)
    if act.from == "add" then
        S.count += 1
        table.insert(S.items, 1, { key = "n" .. S.count, title = "New " .. S.count })
    elseif act.from == "drop" then
        table.remove(S.items, 1)
    elseif act.from == "narrow" then
        S.wide = not S.wide
    end
end
"#;

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn tiles_that_move_have_one_added_come_in_the_others_slide_and_one_taken_go_out()
-> Result<(), Error> {
    let mut page = open(&MOVING_TILES.replace("OPTIONS", "motion = true,"))?;
    page.advance(0.6)?;
    let second = bounds_of(&page, "pics/tile/t1");
    page.click("add")?;
    page.step()?;
    assert!(
        opacity_of(&mut page, "pics/tile/n7") < 1.0,
        "the tile added comes in"
    );
    assert!(
        bounds_of(&page, "pics/tile/t1").x < second.x + (second.w + 8.0) / 2.0,
        "the others are where they were, to slide"
    );
    page.advance(0.12)?;
    let sliding = bounds_of(&page, "pics/tile/t1").x;
    assert!(
        sliding > second.x && sliding < second.x + second.w + 8.0,
        "{sliding} {second:?}"
    );
    page.advance(0.6)?;
    assert_eq!(opacity_of(&mut page, "pics/tile/n7"), 1.0);
    assert!(bounds_of(&page, "pics/tile/t1").x > second.x + second.w);
    page.click("drop")?;
    page.step()?;
    assert!(going(&mut page) >= 1, "the tile taken goes out");
    page.advance(0.6)?;
    assert_eq!(going(&mut page), 0);
    assert!((bounds_of(&page, "pics/tile/t1").x - second.x).abs() < 0.5);
    // A tile under the pointer has its ground follow it.
    page.hover("pics/tile/t2")?;
    page.step()?;
    let first = ground_of(&page, "pics/tile/t2");
    page.advance(0.6)?;
    assert!(first < ground_of(&page, "pics/tile/t2"));
    Ok(())
}

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn tiles_that_wrap_to_another_number_in_a_line_are_where_they_wrap_to_at_once() -> Result<(), Error>
{
    let mut page = open(&MOVING_TILES.replace("OPTIONS", "motion = true,"))?;
    page.advance(0.6)?;
    let before = bounds_of(&page, "pics/tile/t6");
    page.click("narrow")?;
    for _ in 0..3 {
        page.step()?;
    }
    let wrapped = bounds_of(&page, "pics/tile/t6");
    assert!(
        wrapped.y > before.y,
        "the sixth tile is on a line of its own now: {wrapped:?} {before:?}"
    );
    assert_eq!(going(&mut page), 0, "none goes out for the wrapping");
    page.advance(0.3)?;
    assert_eq!(
        bounds_of(&page, "pics/tile/t6"),
        wrapped,
        "and none slides to where it wraps"
    );
    assert_eq!(opacity_of(&mut page, "pics/tile/t6"), 1.0);
    Ok(())
}

/// A popover a button opens, its motion as `OPTIONS` says.
const MOVING_POPOVER: &str = r#"
S.open = false
view = function(u)
    local root = pencere.div():gap(8):p(20)
        :child(u:button("anchor", { title = "Anchor" }))
    if S.open then
        root:child(u:popover("card", { anchor = "anchor", side = "below", OPTIONS }, pencere.div():p(8):child(pencere.text("Hello"))))
    end
    return root
end
on_action = function(act)
    if act.from == "anchor" then
        S.open = not S.open
    elseif act.from == "card" and act.kind == "dismiss" then
        S.open = false
    end
end
"#;

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn a_popover_goes_out_fading_over_the_themes_seconds_and_is_there_no_more_after_them()
-> Result<(), Error> {
    let mut page = open(&MOVING_POPOVER.replace("OPTIONS", ""))?;
    page.click("anchor")?;
    page.advance(0.3)?;
    assert!(page.says("Hello"));
    assert_eq!(opacity_of(&mut page, "card"), 1.0);
    page.press("escape")?;
    page.step()?;
    assert!(going(&mut page) >= 1, "the card is drawn while it goes");
    page.advance(0.12)?;
    assert!(
        going(&mut page) >= 1,
        "it goes over 0.24 seconds, not the 0.12 it comes in over"
    );
    page.advance(0.2)?;
    assert_eq!(going(&mut page), 0);
    assert!(!page.says("Hello"));
    assert!(page.bounds("card").is_none());
    Ok(())
}

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn a_popover_goes_at_once_where_its_motion_is_false_and_over_its_own_seconds_where_it_says()
-> Result<(), Error> {
    let mut page = open(&MOVING_POPOVER.replace("OPTIONS", "motion = false,"))?;
    page.click("anchor")?;
    page.advance(0.3)?;
    page.press("escape")?;
    page.step()?;
    assert_eq!(going(&mut page), 0);
    assert!(!page.says("Hello"));
    let mut page = open(&MOVING_POPOVER.replace("OPTIONS", "motion = { seconds = 0.6 },"))?;
    page.click("anchor")?;
    page.advance(0.7)?;
    page.press("escape")?;
    page.advance(0.4)?;
    assert!(going(&mut page) >= 1, "0.6 seconds are not over in 0.4");
    page.advance(0.4)?;
    assert_eq!(going(&mut page), 0);
    let why = failing(
        &MOVING_POPOVER
            .replace("OPTIONS", "motion = { rise = 'far' },")
            .replace("S.open = false", "S.open = true"),
    );
    assert!(why.contains("motion"), "{why}");
    Ok(())
}

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn a_page_asks_whether_the_kit_has_a_set_a_tree_that_moves_and_a_popover_that_goes_out()
-> Result<(), Error> {
    let page = open(
        r#"
view = function(u)
    local words = {}
    for _, name in { "motion.set", "ui.list.motion_set", "ui.tree.motion", "ui.tiles.motion", "ui.popover.exit" } do
        table.insert(words, name .. "=" .. tostring(pencere.has(name)))
    end
    return pencere.text(table.concat(words, " "))
end
"#,
    )?;
    assert!(
        page.says("motion.set=true ui.list.motion_set=true ui.tree.motion=true ui.tiles.motion=true ui.popover.exit=true"),
        "{:?}",
        page.words()
    );
    Ok(())
}

/// A popover a button opens by one of two buttons, then closes: it is asked for again by the other.
const TWO_ANCHORS: &str = r#"
S.at = nil
view = function(u)
    local root = pencere.div():row():gap(120):p(20)
        :child(u:button("one", { title = "One" }))
        :child(u:button("two", { title = "Two" }))
        :child(u:button("shut", { title = "Shut" }))
    if S.at ~= nil then
        root:child(u:popover("tip", { anchor = S.at, side = "below" }, pencere.div():p(8):child(pencere.text("Hello"))))
    end
    return root
end
on_action = function(act)
    if act.from == "one" or act.from == "two" then
        S.at = act.from
    elseif act.from == "shut" then
        S.at = nil
    end
end
"#;

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn a_popover_asked_for_by_another_element_in_its_going_comes_in_there_and_the_one_that_went_is_not_drawn()
-> Result<(), Error> {
    let mut page = open(TWO_ANCHORS)?;
    page.click("one")?;
    page.advance(0.4)?;
    page.click("shut")?;
    page.advance(0.08)?;
    assert!(going(&mut page) >= 1, "it goes");
    page.click("two")?;
    page.step()?;
    assert_eq!(
        going(&mut page),
        0,
        "the one that went is not drawn beside it"
    );
    let (card, anchor) = (bounds_of(&page, "tip"), bounds_of(&page, "two"));
    assert!(
        (card.x - anchor.x).abs() < 1.0,
        "it is by the second, not on its way from the first: {card:?} {anchor:?}"
    );
    assert!(
        opacity_of(&mut page, "tip") < 0.6,
        "it comes in as a new one"
    );
    page.advance(0.5)?;
    assert_eq!(opacity_of(&mut page, "tip"), 1.0);
    Ok(())
}

#[test]
#[ignore = "heavy: compiles the interpreter and drives a page; make check-heavy"]
fn a_popover_by_an_editor_goes_at_once_unless_the_page_says_a_motion() -> Result<(), Error> {
    let mut page = card_page(r#"{ "escape" }"#)?;
    page.dwell("code", 12.0, 12.0)?;
    page.advance(0.3)?;
    assert!(page.says("About alpha"));
    page.press("escape")?;
    page.step()?;
    assert_eq!(
        going(&mut page),
        0,
        "the text it stands by is not where the card was: it is gone"
    );
    assert!(!page.says("About alpha"));
    Ok(())
}
