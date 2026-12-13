//! `@pencere/keys` of the kit's library, run by the interpreter: keys written as words read as a
//! command reads them, written as a Mac and as any other platform writes them, a key event matched
//! against them as the host matches a command's, and the errors it raises for what its caller gave
//! it. Heavy: the interpreter is compiled and run (`make check-heavy`).

use std::sync::Arc;
use std::time::Duration;

use pencere_view::KeyConvention;

use crate::luau_tests::{failed, first, open_script_for, words};
use crate::{ModuleLimits, Program};

/// A host whose keyboard is the one a test says, and that is never made to wait for the page.
struct Keyed(KeyConvention);

impl Program for Keyed {
    fn may_say(&self, _bytes: usize) -> bool {
        true
    }

    fn taken(&self, _bytes: usize) {}

    fn keyboard(&self) -> KeyConvention {
        self.0
    }
}

/// What a page shows that runs `checks`, Lua with `keys` and `check(what, got, want)` at hand
/// (lists compared by what they hold, a table of modifiers by the four of them): "ok", or each check
/// that came out otherwise. The host's keyboard is a Mac's.
fn checked(checks: &str) -> Vec<String> {
    checked_on(KeyConvention::Mac, checks)
}

/// As `checked`, on a host whose keyboard is `keyboard`'s.
fn checked_on(keyboard: KeyConvention, checks: &str) -> Vec<String> {
    let script = format!(
        r#"
local keys = require("@pencere/keys")
local failures = {{}}
local function show(value)
    if type(value) ~= "table" then
        return tostring(value)
    end
    if value.shift ~= nil or value.command ~= nil then
        local held = {{}}
        for _, name in ipairs({{ "control", "alt", "shift", "command" }}) do
            if value[name] then
                held[#held + 1] = name
            end
        end
        return "mods(" .. table.concat(held, " ") .. ")"
    end
    local parts = {{}}
    for k, item in ipairs(value) do
        parts[k] = show(item)
    end
    if value.key ~= nil then
        parts[#parts + 1] = "key=" .. show(value.key) .. " " .. show(value.mods)
    end
    return "{{" .. table.concat(parts, ", ") .. "}}"
end
local function check(what, got, want)
    if show(got) ~= show(want) then
        failures[#failures + 1] = what .. ": " .. show(got) .. ", not " .. show(want)
    end
end
local function mods(...)
    local out = {{ shift = false, control = false, alt = false, command = false }}
    for _, name in ipairs({{ ... }}) do
        out[name] = true
    end
    return out
end
local function key(name, ...)
    return {{ type = "key", key = name, mods = mods(...) }}
end
-- A key as a host tells it: what it typed, and what it types alone.
local function key_of(name, base, ...)
    return {{ type = "key", key = name, base = base, mods = mods(...) }}
end
{checks}
return {{ render = function()
    local root = pencere.div()
    if #failures == 0 then
        root:child(pencere.text("ok"))
    end
    for _, failure in ipairs(failures) do
        root:child(pencere.text(failure))
    end
    return root
end }}
"#
    );
    let mut page = open_script_for(&script, ModuleLimits::default(), Arc::new(Keyed(keyboard)));
    page.module.render(crate::test_support::SIZE, 0.0, false);
    let update = page.until(Duration::from_secs(20), |u| {
        u.frame.is_some() || u.closed.is_some()
    });
    if let Some(closed) = &update.closed {
        panic!("the page closed: {closed:?}");
    }
    words(&update.frame.expect("a page").root)
}

#[test]
#[ignore = "heavy: compiles the interpreter and drives it for seconds; make check-heavy"]
fn keys_are_read_as_a_command_reads_them_and_named_as_a_key_event_names_them() {
    let shown = checked(
        r#"
        check("letter", keys.parse("cmd+shift+k"), { key = "k", mods = mods("shift", "command") })
        check("in small form", keys.parse("CMD+Shift+K"), { key = "k", mods = mods("shift", "command") })
        check("the modifiers", keys.parse("alt+ctrl+cmd+x"), { key = "x", mods = mods("alt", "control", "command") })
        check("page up", keys.parse("ctrl+page_up"), { key = "page_up", mods = mods("control") })
        check("page down", keys.parse("Page_Down"), { key = "page_down", mods = mods() })
        check("delete", keys.parse("alt+delete"), { key = "delete", mods = mods("alt") })
        check("enter", keys.parse("cmd+enter"), { key = "enter", mods = mods("command") })
        check("escape", keys.parse("Escape"), { key = "escape", mods = mods() })
        check("space", keys.parse("ctrl+space"), { key = " ", mods = mods("control") })
        check("function", keys.parse("F12"), { key = "f12", mods = mods() })
        check("a mark", keys.parse("cmd+/"), { key = "/", mods = mods("command") })
        check("outside ASCII", keys.parse("alt+ş"), { key = "ş", mods = mods("alt") })
        -- What is not keys is nil and why, for a page that reads a person's settings.
        check("no key", keys.parse("cmd+"), nil)
        check("why no key", select(2, keys.parse("cmd+")), '"cmd+" says no key after its modifiers')
        check("no such key", select(2, keys.parse("cmd+launch")), '"launch" is not a key: one character, '
            .. "or up, down, left, right, page_up, page_down, home, end, enter, escape, tab, backspace, "
            .. "delete, space or f1 to f20")
        check("no such modifier", select(2, keys.parse("hyper+k")), '"hyper" is not a modifier (cmd, ctrl, alt, shift or mod)')
        -- The kit reads the names of its specification and no others: not a second name for a modifier or a key.
        for _, other in { "option+x", "opt+x", "control+x", "command+x", "super+x", "meta+x" } do
            check(other, keys.parse(other), nil)
        end
        for _, other in { "esc", "return", "pageup", "ctrl+pagedown", "del" } do
            check(other, keys.parse(other), nil)
        end
        check("f21", keys.parse("f21"), nil)
        "#,
    );
    assert_eq!(shown, ["ok"]);
}

#[test]
#[ignore = "heavy: compiles the interpreter and drives it for seconds; make check-heavy"]
fn the_platform_of_the_labels_is_the_keyboard_the_host_says_until_the_page_says_another() {
    for (keyboard, platform, label) in [
        (KeyConvention::Mac, "mac", "⇧⌘K"),
        (KeyConvention::Windows, "windows", "Shift+Win+K"),
        (KeyConvention::Linux, "linux", "Shift+Super+K"),
    ] {
        let shown = checked_on(
            keyboard,
            &format!(
                r#"
        check("platform", keys.platform(), "{platform}")
        check("label", keys.label("cmd+shift+k"), "{label}")
        -- `mod` is the host's main modifier: the command key on a Mac, control elsewhere.
        check("mod", keys.label("mod+s"), "{}")
        keys.set_platform("other")
        check("the page's", {{ keys.platform(), keys.label("cmd+k") }}, {{ "other", "Super+K" }})
        keys.set_platform("{platform}")
        check("said again", keys.platform(), "{platform}")
        "#,
                if platform == "mac" { "⌘S" } else { "Ctrl+S" }
            ),
        );
        assert_eq!(shown, ["ok"], "{platform}");
    }
}

#[test]
#[ignore = "heavy: compiles the interpreter and drives it for seconds; make check-heavy"]
fn a_mac_writes_the_modifiers_in_apples_order_and_the_keys_as_words_unless_it_is_asked_for_glyphs()
{
    let shown = checked(
        r#"
        check("platform", keys.platform(), "mac")
        check("order", keys.label("cmd+shift+k"), "⇧⌘K")
        check("either order", keys.label("shift+cmd+k"), "⇧⌘K")
        check("all four", keys.label("cmd+shift+alt+ctrl+a"), "⌃⌥⇧⌘A")
        check("caps", keys.caps("cmd+shift+k"), { "⇧", "⌘", "K" })
        -- The arrows are arrows; the keys that are no characters are words, as the page's own text
        -- writes them, unless the page asks for their glyphs.
        local shown = {
            ["cmd+enter"] = "⌘Enter", ["alt+backspace"] = "⌥Backspace", delete = "Delete", escape = "Esc",
            tab = "Tab", ["shift+tab"] = "⇧Tab", ["cmd+space"] = "⌘Space", up = "↑", down = "↓", left = "←",
            right = "→", page_up = "PageUp", page_down = "PageDown", home = "Home", ["end"] = "End",
            f5 = "F5", ["cmd+f12"] = "⌘F12", ["cmd+/"] = "⌘/", ["cmd+,"] = "⌘,", ["ctrl+1"] = "⌃1",
            ["cmd+ş"] = "⌘Ş", ["cmd+ö"] = "⌘Ö", ["alt+ж"] = "⌥Ж", ["cmd+K"] = "⌘K",
        }
        for words, label in pairs(shown) do
            check(words, keys.label(words), label)
        end
        local glyphs = {
            ["cmd+enter"] = "⌘↩", ["alt+backspace"] = "⌥⌫", delete = "⌦", escape = "⎋", tab = "⇥",
            ["shift+tab"] = "⇧⇥", ["cmd+space"] = "⌘␣", up = "↑", down = "↓", left = "←", right = "→",
            page_up = "⇞", page_down = "⇟", home = "↖", ["end"] = "↘", f5 = "F5", ["cmd+f12"] = "⌘F12",
        }
        for words, label in pairs(glyphs) do
            check(words .. " as glyphs", keys.label(words, { symbols = true }), label)
        end
        check("caps as glyphs", keys.caps("cmd+enter", { symbols = true }), { "⌘", "↩" })
        check("caps as words", keys.caps("cmd+enter"), { "⌘", "Enter" })
        -- A page that would have them everywhere says so once; a call may still say another.
        keys.set_symbols(true)
        check("set", { keys.symbols(), keys.label("cmd+enter") }, { true, "⌘↩" })
        check("one call", keys.label("cmd+enter", { symbols = false }), "⌘Enter")
        keys.set_symbols(false)
        check("back", keys.label("cmd+enter"), "⌘Enter")
        -- What keys.parse made is taken as the words are.
        check("parsed", keys.label(keys.parse("ctrl+alt+delete")), "⌃⌥Delete")
        "#,
    );
    assert_eq!(shown, ["ok"]);
}

#[test]
#[ignore = "heavy: compiles the interpreter and drives it for seconds; make check-heavy"]
fn elsewhere_the_keys_are_named_and_joined_and_the_command_key_is_super() {
    let shown = checked(
        r#"
        local other = { platform = "other" }
        check("order", keys.label("cmd+shift+k", other), "Shift+Super+K")
        check("all four", keys.label("cmd+shift+alt+ctrl+a", other), "Ctrl+Alt+Shift+Super+A")
        check("caps", keys.caps("ctrl+shift+k", other), { "Ctrl", "Shift", "K" })
        local names = {
            ["ctrl+enter"] = "Ctrl+Enter", ["alt+backspace"] = "Alt+Backspace", delete = "Delete",
            escape = "Esc", tab = "Tab", ["ctrl+space"] = "Ctrl+Space", up = "Up", down = "Down",
            left = "Left", right = "Right", ["ctrl+page_up"] = "Ctrl+PageUp", page_down = "PageDown",
            home = "Home", ["end"] = "End", f5 = "F5", ["ctrl+/"] = "Ctrl+/", ["ctrl+ş"] = "Ctrl+Ş",
        }
        for words, label in pairs(names) do
            check(words, keys.label(words, other), label)
        end
        -- A page that knows its platform says so once; a call may still say another.
        keys.set_platform("other")
        check("set", { keys.platform(), keys.label("cmd+k") }, { "other", "Super+K" })
        check("one call", keys.label("cmd+k", { platform = "mac" }), "⌘K")
        keys.set_platform("mac")
        check("back", keys.label("cmd+k"), "⌘K")
        "#,
    );
    assert_eq!(shown, ["ok"]);
}

#[test]
#[ignore = "heavy: compiles the interpreter and drives it for seconds; make check-heavy"]
fn a_key_event_is_the_shortcut_with_the_same_modifiers_and_the_key_in_either_case() {
    let shown = checked(
        r#"
        check("same", keys.matches(key("k", "command"), "cmd+k"), true)
        check("a capital", keys.matches(key("K", "command", "shift"), "cmd+shift+k"), true)
        check("either case", keys.matches(key("K", "command"), "cmd+k"), true)
        check("a modifier more", keys.matches(key("k", "command", "shift"), "cmd+k"), false)
        check("a modifier fewer", keys.matches(key("k"), "cmd+k"), false)
        check("a sign typed with shift", keys.matches(key("?", "shift"), "?"), true)
        check("a sign typed without", keys.matches(key("/"), "/"), true)
        check("a Turkish slash", keys.matches(key("/", "shift"), "/"), true)
        check("a sign with another modifier", keys.matches(key("/", "command", "shift"), "/"), false)
        check("a letter with shift more", keys.matches(key("k", "shift"), "k"), false)
        check("a space with shift more", keys.matches(key(" ", "shift"), "space"), false)
        check("another key", keys.matches(key("j", "command"), "cmd+k"), false)
        check("named", keys.matches(key("enter", "command"), "cmd+enter"), true)
        check("page down", keys.matches(key("page_down", "control"), "ctrl+page_down"), true)
        check("space", keys.matches(key(" "), "space"), true)
        check("function", keys.matches(key("f5"), "F5"), true)
        check("outside ASCII", keys.matches(key("Ş", "shift"), "shift+ş"), true)
        check("dotted I", keys.matches(key("İ", "shift"), "shift+i"), true)
        check("a name is no letter", keys.matches(key("Enter"), "enter"), false)
        check("key up", keys.matches({ type = "key_up", key = "k", mods = mods("command") }, "cmd+k"), true)
        check("no type", keys.matches({ key = "k", mods = { command = true } }, "cmd+k"), true)
        check("not a key", keys.matches({ type = "text", field = "f", text = "k" }, "k"), false)
        check("parsed", keys.matches(key("k", "alt"), keys.parse("alt+k")), true)
        "#,
    );
    assert_eq!(shown, ["ok"]);
}

#[test]
#[ignore = "heavy: compiles the interpreter and drives it for seconds; make check-heavy"]
fn a_key_is_read_by_what_it_typed_or_by_what_it_types_alone_as_the_keys_ask() {
    let shown = checked(
        r#"
        -- The key right of 0 on a Turkish keyboard (`*`, and `?` with shift), the key of `/` on a US one.
        check("help on a Turkish keyboard", keys.matches(key_of("?", "*", "command", "shift"), "cmd+?"), true)
        check("help on a US keyboard", keys.matches(key_of("?", "/", "command", "shift"), "cmd+?"), true)
        check("not another key", keys.matches(key_of("/", "7", "command", "shift"), "cmd+?"), false)
        check("a slash on a Turkish keyboard", keys.matches(key_of("/", "7", "shift"), "/"), true)
        check("a plus with command", keys.matches(key_of("+", "4", "command", "shift"), "cmd++"), true)
        -- Keys that name shift are the key of the character alone.
        check("a dot with shift, typed >", keys.matches(key_of(">", ".", "command", "shift"), "cmd+shift+."), true)
        check("a dot with shift, typed :", keys.matches(key_of(":", ".", "command", "shift"), "cmd+shift+."), true)
        check("a dot without shift", keys.matches(key_of(".", ".", "command"), "cmd+shift+."), false)
        check("a key whose base is not it", keys.matches(key_of("=", "0", "command", "shift"), "cmd+shift+="), false)
        check("no base is the typed", keys.matches(key("/", "command", "shift"), "cmd+shift+/"), true)
        -- Option is held as the words say, and is not applied to the character.
        check("option and a letter", keys.matches(key_of("c", "c", "command", "alt"), "cmd+alt+c"), true)
        check("option more", keys.matches(key_of("?", "/", "command", "shift", "alt"), "cmd+?"), false)
        -- A press with neither command nor control is text: what option typed is its key.
        check("a bracket on a Turkish keyboard", keys.matches(key_of("[", "8", "alt"), "["), true)
        check("a bracket on a US keyboard", keys.matches(key_of("[", "["), "["), true)
        check("a brace, option and shift", keys.matches(key_of("{", "7", "alt"), "{"), true)
        check("option and a slash on a US keyboard", keys.matches(key_of("÷", "/", "alt"), "/"), false)
        check("option and a letter", keys.matches(key_of("k", "k", "alt"), "k"), false)
        -- A press with command or control is a command: option is a modifier.
        check("command and option is not the bare sign", keys.matches(key_of("[", "8", "command", "alt"), "cmd+["), false)
        check("control and option is not the bare sign", keys.matches(key_of("[", "8", "control", "alt"), "ctrl+["), false)
        -- Keys that name alt are the key alone, with alt.
        check("alt and 8 on a Turkish keyboard", keys.matches(key_of("[", "8", "alt"), "alt+8"), true)
        check("alt and 8 on a US keyboard", keys.matches(key_of("•", "8", "alt"), "alt+8"), true)
        check("alt and 8 alone", keys.matches(key_of("8", "8"), "alt+8"), false)
        check("alt, shift and 8 is not alt and 8", keys.matches(key_of("°", "8", "alt", "shift"), "alt+8"), false)
        check("alt and an arrow", keys.matches(key("up", "alt"), "alt+up"), true)
        check("an arrow with alt more", keys.matches(key("up", "alt"), "up"), false)
        "#,
    );
    assert_eq!(shown, ["ok"]);
}

#[test]
#[ignore = "heavy: compiles the interpreter and drives it for seconds; make check-heavy"]
fn a_dead_press_is_no_shortcut_for_any_keys() {
    let shown = checked(
        r#"
        -- A key that types nothing with the modifiers held (⌥E on a US keyboard, ⇧3 and ⌥, on a Turkish
        -- one) is told with `dead`, as the key named `dead`: the system makes an accent of it with the next key.
        local function dead_of(base, ...)
            local event = key_of("dead", base, ...)
            event.dead = true
            return event
        end
        check("a dead key is no bare digit", keys.matches(dead_of("3", "shift"), "3"), false)
        check("a dead key is no bare comma", keys.matches(dead_of(",", "alt"), ","), false)
        check("a dead key is no key naming alt", keys.matches(dead_of("e", "alt"), "alt+e"), false)
        check("a dead key is no key naming shift", keys.matches(dead_of("3", "shift"), "shift+3"), false)
        check("a key typed is", keys.matches(key_of("3", "3"), "3"), true)
        "#,
    );
    assert_eq!(shown, ["ok"]);
}

#[test]
#[ignore = "heavy: compiles the interpreter and drives it for seconds; make check-heavy"]
fn keys_given_wrong_are_an_error_at_the_callers_line() {
    let cases = [
        (
            r#"keys.label("cmd+launch")"#,
            "\"launch\" is not a key: one character, or up, down, left, right, page_up, page_down, \
             home, end, enter, escape, tab, backspace, delete, space or f1 to f20",
        ),
        (
            r#"keys.caps("hyper+k")"#,
            r#""hyper" is not a modifier (cmd, ctrl, alt, shift or mod)"#,
        ),
        (
            r#"keys.label(5)"#,
            r#"keys.label takes keys written as words ("cmd+k") or what keys.parse made of them, not a number"#,
        ),
        (
            r#"keys.parse(nil)"#,
            r#"keys.parse takes keys written as words ("cmd+k"), not a nil"#,
        ),
        (
            r#"keys.set_platform("beos")"#,
            r#"a platform is "mac", "windows", "linux" or "other", not beos"#,
        ),
        (
            r#"keys.caps("cmd+k", { platform = "dos" })"#,
            r#"a platform is "mac", "windows", "linux" or "other", not dos"#,
        ),
        (
            r#"keys.label("cmd+k", { os = "mac" })"#,
            "keys.label has no option os (platform, symbols)",
        ),
        (
            r#"keys.matches(nil, "cmd+k")"#,
            "keys.matches takes a key event, then keys, not a nil",
        ),
        (
            r#"keys.matches({ type = "key", key = "k", mods = {} }, "cmd+")"#,
            r#""cmd+" says no key after its modifiers"#,
        ),
    ];
    for (call, why) in cases {
        let script = format!("local keys = require('@pencere/keys')\n{call}\nreturn {{}}");
        let said = failed(&first(&script, ModuleLimits::default()));
        assert_eq!(said, format!("script.lua:2: {why}"), "{call}");
    }
}
