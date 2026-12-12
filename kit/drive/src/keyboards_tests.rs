//! The keys the kit's pages bind, held to the keyboards: the rule that reads a shortcut
//! ([`Shortcut::matches`]) on the layouts of a Mac, key by key.

use pencere_view::{Key, KeyConvention, Mods, Press, Shortcut};

use crate::keyboards::{self, Layout, Why};

/// The shortcuts of the pens and of the kit's own editor that hold a digit, a sign or another
/// character that is not on the same key on every keyboard: the keys as a page writes them, then
/// whether a person could press them on a Turkish-QWERTY-PC keyboard and on a US one **before** (when
/// a host told the page the character with every modifier applied: ⌘ and ⌥ changed what a key said,
/// which is what its own readings of real key events showed) and **now**, by the layouts' own tables.
/// The rows of `cmd+[`, `cmd+]`, `cmd+alt+[` and `cmd+alt+]` are the editor's keys that were chosen
/// again ([`EDITOR_KEYS_GONE`]): they stay as the cases of the rule they showed, and are no key of any
/// page of the kit now.
const ROWS: &[(&str, bool, bool, bool, bool)] = &[
    ("+", true, true, true, true),
    ("-", true, true, true, true),
    (".", true, true, true, true),
    ("/", true, true, true, true),
    ("0", true, true, true, true),
    ("1", true, true, true, true),
    ("2", true, true, true, true),
    ("3", true, true, true, true),
    ("4", true, true, true, true),
    ("5", true, true, true, true),
    ("6", true, true, true, true),
    ("7", true, true, true, true),
    ("8", true, true, true, true),
    ("9", true, true, true, true),
    (":", true, true, true, true),
    ("<", true, true, true, true),
    ("=", true, true, true, true),
    (">", true, true, true, true),
    ("?", true, true, true, true),
    ("[", false, true, true, true),
    ("]", false, true, true, true),
    ("alt+1", false, false, true, true),
    ("cmd+.", true, true, true, true),
    ("cmd+/", false, true, true, true),
    ("cmd+1", true, true, true, true),
    ("cmd+?", false, false, true, true),
    ("cmd+[", false, true, false, true),
    ("cmd+]", false, true, false, true),
    ("cmd+alt+[", true, false, false, true),
    ("cmd+alt+]", true, false, false, true),
    ("ctrl+/", true, true, true, true),
    ("ctrl+1", true, true, true, true),
    ("ctrl+2", true, true, true, true),
    ("ctrl+3", true, true, true, true),
    ("ctrl+4", true, true, true, true),
    ("ctrl+5", true, true, true, true),
    ("ctrl+6", true, true, true, true),
    ("ctrl+7", true, true, true, true),
    ("ctrl+8", true, true, true, true),
    ("ctrl+9", true, true, true, true),
    ("ctrl+_", false, true, true, true),
    ("ctrl+alt+[", false, false, false, true),
    ("ctrl+alt+]", false, true, false, true),
    ("mod++", false, false, true, true),
    ("mod+,", true, true, true, true),
    ("mod+-", true, true, true, true),
    ("mod+/", false, true, true, true),
    ("mod+0", true, true, true, true),
    ("mod+=", false, true, true, true),
    ("mod+?", false, false, true, true),
    ("mod+alt+[", true, false, false, true),
    ("mod+alt+]", true, false, false, true),
    ("mod+shift++", false, false, false, false),
    ("mod+shift+/", false, true, false, true),
    ("mod+shift+=", false, true, false, true),
    ("mod+shift+[", false, true, false, true),
    ("mod+shift+]", false, true, false, true),
    ("mod+{", false, false, false, true),
    ("mod+}", false, false, false, true),
];

/// What no longer works on a Turkish keyboard: a sign that the keys said with ⌥ (`cmd+alt+[` was
/// pressed with ⌥8 there). ⌥ is never applied to the character now, and no key types `[` without it.
const NEEDS_ALT: &[&str] = &["cmd+alt+[", "cmd+alt+]", "mod+alt+[", "mod+alt+]"];

fn mac(words: &str) -> Shortcut {
    Shortcut::parse_for(words, KeyConvention::Mac).expect(words)
}

fn turkish() -> &'static Layout {
    Layout::named("turkish-q").expect("the Turkish layout")
}

fn us() -> &'static Layout {
    Layout::named("us").expect("the US layout")
}

fn held(words: &str) -> Mods {
    words
        .split('+')
        .fold(Mods::default(), |mods, word| match word {
            "shift" => Mods {
                shift: true,
                ..mods
            },
            "cmd" => Mods {
                command: true,
                ..mods
            },
            "alt" => Mods { alt: true, ..mods },
            "ctrl" => Mods {
                control: true,
                ..mods
            },
            _ => mods,
        })
}

/// The key of a layout that types `c` with nothing held, pressed with `mods`: what a host tells.
fn pressed(layout: &Layout, c: char, mods: &str) -> Press {
    let cap = layout
        .caps()
        .iter()
        .find(|cap| cap.plain == Some(c))
        .expect("a key that types the character alone");
    layout.press_of(cap, held(mods)).expect("a press")
}

#[test]
fn the_layouts_are_what_the_machine_types() {
    // The key right of 0 on a Turkish keyboard types `*`, and `?` with shift; the key of `/` on a US
    // one types `?` with shift. Read as AppKit reads a key event with ⌘ and shift held.
    let press = pressed(turkish(), '*', "cmd+shift");
    assert_eq!(press.key, Key::Character('?'));
    assert_eq!(press.base, Some('*'));
    let press = pressed(us(), '/', "cmd+shift");
    assert_eq!(press.key, Key::Character('?'));
    assert_eq!(press.base, Some('/'));
    // `[` is ⌥8 on a Turkish keyboard: no key types it with nothing held, or with shift.
    assert!(
        turkish()
            .caps()
            .iter()
            .all(|cap| cap.plain != Some('[') && cap.shift != Some('['))
    );
    assert!(
        turkish()
            .caps()
            .iter()
            .any(|cap| cap.alt == Some('[') && cap.plain == Some('8'))
    );
}

#[test]
fn every_chord_of_the_pens_and_the_editor_is_what_it_was_or_needs_option() {
    for (words, was_turkish, was_us, turkish_now, us_now) in ROWS {
        let shortcut = mac(words);
        for (layout, was, now) in [
            (turkish(), *was_turkish, *turkish_now),
            (us(), *was_us, *us_now),
        ] {
            let pressable = !layout.presses_for(&shortcut).is_empty();
            assert_eq!(pressable, now, "{words} on {}", layout.title());
            if was && !now {
                assert!(
                    layout.name() == "turkish-q" && NEEDS_ALT.contains(words),
                    "{words} worked on {} and does not now",
                    layout.title()
                );
            }
        }
    }
}

#[test]
fn a_shortcut_that_asks_for_the_sign_shift_makes_is_pressed_with_shift_on_every_layout() {
    // The help key of lspen, browserpen and textpen: ⌘ and shift and the key that types `?`.
    let help = mac("cmd+?");
    assert!(help.matches(pressed(turkish(), '*', "cmd+shift")));
    assert!(help.matches(pressed(us(), '/', "cmd+shift")));
    // Not the key of `/` with ⌘ alone: that is the key of `/`.
    assert!(!help.matches(pressed(us(), '/', "cmd")));
    // `mod++` and `mod+=` on both.
    for words in ["mod++", "mod+="] {
        for layout in [turkish(), us()] {
            assert!(
                !layout.presses_for(&mac(words)).is_empty(),
                "{words} on {}",
                layout.title()
            );
        }
    }
    // Bare `?`, `/` and `:`.
    for words in ["?", "/", ":"] {
        for layout in [turkish(), us()] {
            assert!(
                !layout.presses_for(&mac(words)).is_empty(),
                "{words} on {}",
                layout.title()
            );
        }
    }
}

#[test]
fn a_shortcut_that_names_shift_is_the_key_of_the_character_alone() {
    // ⌘⇧. is the key of `.` on both, though shift makes it `>` on one and `:` on the other.
    let shortcut = mac("cmd+shift+.");
    assert!(shortcut.matches(pressed(us(), '.', "cmd+shift")));
    assert!(shortcut.matches(pressed(turkish(), '.', "cmd+shift")));
    assert!(!shortcut.matches(pressed(us(), '.', "cmd")));
    // And `=` shifted is `+` on a US keyboard but the key of `0` is `=` with shift on a Turkish one:
    // the keys that name shift with `=` are one key on one layout only.
    let named = mac("mod+shift+=");
    assert!(us().press_for(&named).is_some());
    assert!(turkish().press_for(&named).is_none());
}

#[test]
fn option_is_held_as_the_keys_say_and_never_applied() {
    // ⌘⌥C on a Turkish keyboard is the key of `c` with ⌘ and ⌥, though ⌥ makes `ç` of it.
    let shortcut = mac("cmd+alt+c");
    assert!(shortcut.matches(pressed(turkish(), 'c', "cmd+alt")));
    assert!(shortcut.matches(pressed(us(), 'c', "cmd+alt")));
    assert!(!shortcut.matches(pressed(us(), 'c', "cmd")));
    // A sign that only ⌥ types is no key's where ⌘ or ⌃ is held: ⌥ is a modifier there.
    assert!(turkish().press_for(&mac("cmd+[")).is_none());
    assert!(turkish().press_for(&mac("ctrl+[")).is_none());
    assert!(us().press_for(&mac("cmd+[")).is_some());
}

#[test]
fn a_bare_sign_only_option_types_is_the_press_that_types_it() {
    // `[` is ⌥8 on a Turkish keyboard and the key of `[` on a US one: the bare `[` is both, and the
    // press is text, so what it typed is what ⌥ made of the key.
    let bracket = mac("[");
    let press = turkish().press_for(&bracket).expect("⌥8");
    assert_eq!(press.key, Key::Character('['));
    assert_eq!(press.base, Some('8'));
    assert!(press.mods.alt && !press.mods.shift && !press.mods.command);
    let press = us().press_for(&bracket).expect("[");
    assert_eq!((press.key, press.base), (Key::Character('['), Some('[')));
    assert!(!press.mods.alt);
    // `{` is ⌥7 and `]` ⌥9 there.
    assert!(turkish().press_for(&mac("{")).is_some());
    assert!(turkish().press_for(&mac("]")).is_some());
    // `÷` is what ⌥/ types on a US keyboard: ⌥/ is not a bare `/`, and a `/` is no ⌥ of it.
    let divide = us()
        .caps()
        .iter()
        .find(|cap| cap.plain == Some('/'))
        .expect("the key of /");
    let press = us().press_of(divide, held("alt")).expect("⌥/");
    assert_eq!(press.key, Key::Character('÷'));
    assert!(!mac("/").matches(press));
    assert!(mac("alt+/").matches(press));
    // The text a press types is what every held modifier made, and a command's is shift only.
    let eight = turkish()
        .caps()
        .iter()
        .find(|cap| cap.plain == Some('8'))
        .expect("the key of 8");
    let text = turkish().press_of(eight, held("alt+shift")).expect("⇧⌥8");
    assert_eq!(text.key, Key::Character('°'));
    let command = turkish().press_of(eight, held("cmd+alt")).expect("⌘⌥8");
    assert_eq!(command.key, Key::Character('8'));
    let command = turkish()
        .press_of(eight, held("cmd+alt+shift"))
        .expect("⌘⌥⇧8");
    assert_eq!(command.key, Key::Character('('));
}

#[test]
fn keys_that_name_option_are_the_key_alone_with_option_on_every_layout() {
    let shortcut = mac("alt+8");
    for layout in [turkish(), us()] {
        let press = layout.press_for(&shortcut).expect("⌥8");
        assert_eq!(press.base, Some('8'));
        assert!(press.mods.alt);
    }
    // What ⌥8 types is `[` on a Turkish keyboard and `•` on a US one.
    assert_eq!(
        turkish().press_for(&shortcut).map(|press| press.key),
        Some(Key::Character('['))
    );
    assert_eq!(
        us().press_for(&shortcut).map(|press| press.key),
        Some(Key::Character('•'))
    );
    // And not the bare 8, nor `[`'s key with another modifier.
    assert!(!shortcut.matches(pressed(us(), '8', "")));
    assert!(!shortcut.matches(pressed(turkish(), '8', "alt+shift")));
}

#[test]
fn a_key_that_types_nothing_is_a_dead_press_and_no_shortcut_reads_it() {
    // ⌥E is a dead key on a US keyboard, ⌥, types nothing on a Turkish one, and so does ⇧3 there (the
    // accent that waits for the next key): the press is the system's to make an accent of, and no
    // shortcut reads it, bare or naming ⌥ or ⇧. So `alt+e` and `alt+,` are no keys a page can bind there.
    for (layout, words) in [
        (us(), "alt+e"),
        (turkish(), "alt+,"),
        (turkish(), "shift+3"),
    ] {
        let shortcut = mac(words);
        assert!(layout.press_for(&shortcut).is_none(), "{words}");
        let found = problems(words);
        assert!(
            found
                .iter()
                .any(|problem| problem.why == Why::DeadKey && problem.layouts == [layout.title()]),
            "{words}: {found:?}"
        );
    }
    let dead = pressed(us(), 'e', "alt");
    assert_eq!((dead.key, dead.base), (Key::Dead('e'), Some('e')));
    assert!(!mac("e").matches(dead));
    assert!(!mac("alt+e").matches(dead));
    let comma = pressed(turkish(), ',', "alt");
    assert!(!mac(",").matches(comma));
    assert!(!mac("alt+,").matches(comma));
    let caret = pressed(turkish(), '3', "shift");
    assert_eq!(caret.key, Key::Dead('3'));
    assert!(!mac("3").matches(caret));
    assert!(!mac("shift+3").matches(caret));
    // A dead press is no collision of the key that is its character.
    let found = keyboards::same_presses(&[mac(","), mac("alt+,")]);
    assert!(found.is_empty(), "{found:?}");
    // And the plain press of the bare key stays the first.
    assert_eq!(
        turkish().press_for(&mac(",")).map(|press| press.mods.alt),
        Some(false)
    );
}

#[test]
fn two_keys_one_press_satisfies_are_found_on_the_layout_they_are_the_same_on() {
    let both =
        |words: &[&str]| keyboards::same_presses(&words.iter().map(|w| mac(w)).collect::<Vec<_>>());
    // The bare `[` and `alt+8`: the same press, ⌥8, on a Turkish keyboard.
    let found = both(&["[", "alt+8"]);
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!(found[0].layouts, ["Turkish-QWERTY-PC"]);
    assert_eq!(
        found[0].why,
        Why::SamePress {
            with: "alt+8".to_owned(),
            typed_with: "⌥8".to_owned()
        }
    );
    let text = found[0].to_string();
    assert!(
        text.contains("Turkish-QWERTY-PC") && text.contains("⌥8"),
        "{text}"
    );
    // `cmd+?` and `cmd+shift+/`: the same press on a US keyboard.
    let found = both(&["cmd+?", "cmd+shift+/"]);
    assert!(
        found.iter().any(|problem| problem.layouts == ["US"]),
        "{found:?}"
    );
    // Keys that are different presses on every layout are no problem: a letter and its shift, a
    // sign and the one shift makes of it, one key with two modifiers.
    for words in [
        ["cmd+z", "cmd+shift+z"],
        ["cmd+/", "cmd+?"],
        ["cmd+k", "cmd+alt+k"],
        ["up", "alt+up"],
        ["1", "shift+1"],
    ] {
        assert!(both(&words).is_empty(), "{words:?}: {:?}", both(&words));
    }
    // The same keys written twice are not two keys.
    assert!(both(&["cmd+k", "cmd+k"]).is_empty());
}

fn problems(words: &str) -> Vec<keyboards::Problem> {
    keyboards::check(&mac(words))
}

#[test]
fn a_key_every_layout_has_and_bateri_leaves_is_fine() {
    for words in [
        // A bare sign that a keyboard types with ⌥ is a key there, as text.
        "[",
        "]",
        "{",
        "}",
        "alt+8",
        "cmd+?",
        "mod+=",
        "mod++",
        "cmd+shift+.",
        "cmd+alt+c",
        "ctrl+1",
        "cmd+/",
        "cmd+shift+z",
        "?",
        "/",
        ":",
        "f5",
        "cmd+enter",
    ] {
        let found = problems(words);
        if words == "cmd+enter" {
            // ⌘↩ is a menu item bateri has only while a card asks: it is not in the list.
            assert!(found.is_empty(), "{found:?}");
        } else {
            assert!(found.is_empty(), "{words}: {found:?}");
        }
    }
}

#[test]
fn the_sign_with_command_or_control_fails_where_the_bare_sign_does_not() {
    for words in ["cmd+[", "ctrl+[", "cmd+{", "ctrl+]"] {
        let found = problems(words);
        assert!(
            found
                .iter()
                .any(|problem| problem.layouts == ["Turkish-QWERTY-PC"]
                    && matches!(problem.why, Why::NeedsAlt { .. })),
            "{words}: {found:?}"
        );
    }
    for words in ["[", "]", "{", "}"] {
        assert!(problems(words).is_empty(), "{words}");
    }
}

#[test]
fn a_sign_a_layout_types_with_option_only_fails_with_the_layout_and_the_reason() {
    let found = problems("cmd+[");
    let on_turkish = found
        .iter()
        .find(|problem| matches!(problem.why, Why::NeedsAlt { .. }))
        .expect("a Turkish keyboard has no key for it");
    assert_eq!(on_turkish.layouts, ["Turkish-QWERTY-PC"]);
    assert_eq!(
        on_turkish.why,
        Why::NeedsAlt {
            typed_with: "⌥8".to_owned()
        }
    );
    let text = on_turkish.to_string();
    assert!(
        text.contains("Turkish-QWERTY-PC") && text.contains("⌥8"),
        "{text}"
    );
}

#[test]
fn keys_that_name_shift_with_a_sign_shift_makes_fail_where_that_is_so() {
    let found = problems("mod+shift+=");
    assert!(
        found
            .iter()
            .any(|problem| problem.layouts == ["Turkish-QWERTY-PC"]
                && problem.why
                    == Why::ShiftMakesIt {
                        typed_with: "⇧0".to_owned()
                    }),
        "{found:?}"
    );
    // `mod+shift++` has no key anywhere: `+` is shift and another key everywhere.
    let found = problems("mod+shift++");
    let layouts: usize = found.iter().map(|problem| problem.layouts.len()).sum();
    assert_eq!(layouts, 2, "{found:?}");
}

#[test]
fn option_with_a_sign_changes_the_sign_on_a_layout() {
    let found = problems("cmd+alt+[");
    assert!(
        found
            .iter()
            .any(|problem| matches!(problem.why, Why::AltChangesSign { made: '“' })),
        "{found:?}"
    );
    // ⌥ with a letter or a digit is no sign.
    assert!(problems("cmd+alt+c").is_empty());
    assert!(problems("cmd+alt+1").is_empty());
}

#[test]
fn a_key_bateri_keeps_from_a_page_fails() {
    for (words, command) in [
        ("mod+shift+d", "split_down"),
        ("ctrl+tab", "show_next_tab"),
        ("ctrl+shift+tab", "show_previous_tab"),
        ("mod+,", "settings"),
        ("ctrl+space", "input_source"),
        ("cmd+alt+up", "select_split"),
        ("cmd+d", "split_right"),
        ("cmd+1", "select_tab"),
    ] {
        let found = problems(words);
        assert!(
            found
                .iter()
                .any(|problem| problem.why == Why::Kept { command }),
            "{words}: {found:?}"
        );
    }
    // The keys of a menu item that is enabled only while a card asks or an upload goes are the
    // page's.
    for words in ["cmd+enter", "cmd+escape", "cmd+."] {
        assert!(problems(words).is_empty(), "{words}");
    }
    // The content commands are the view's while a page is shown.
    for words in ["cmd+c", "cmd+f", "cmd+k"] {
        assert!(problems(words).is_empty(), "{words}");
    }
}

#[test]
fn the_kept_list_has_the_keys_of_the_table() {
    assert!(keyboards::kept().len() > 60);
    assert!(
        keyboards::kept()
            .iter()
            .any(|(keys, _)| keyboards::written(keys) == "cmd+shift+d")
    );
}

/// The editor's own keys are held to the check as the keys of every page are, with nothing left
/// out: each is a key on both layouts, none is a key bateri keeps, and no two are one press.
#[test]
fn the_editors_own_keys_pass_the_check_with_nothing_left_out() {
    let own = pencere_editor::own_keys();
    assert!(own.len() > 30, "{}", own.len());
    for keys in &own {
        let found = keyboards::check(keys);
        assert!(found.is_empty(), "{}: {found:?}", keyboards::written(keys));
    }
    let found = keyboards::same_presses(&own);
    assert!(found.is_empty(), "{found:?}");
    // Toggle comment is checked, and is fine.
    assert!(keyboards::check(&mac("cmd+/")).is_empty());
    assert!(own.iter().any(|keys| keyboards::written(keys) == "cmd+/"));
}

/// The keys the editor had that a person could not press on every keyboard or that bateri keeps,
/// changed on purpose (the editor's rows of `ROWS`): `cmd+]` and `cmd+[` are no keys now
/// (indent and outdent are Tab and ⇧Tab), `cmd+alt+[` and `cmd+alt+]` (fold and unfold) are `ctrl+-`
/// and `ctrl++` or `ctrl+=`, `cmd+d` (select next) is `ctrl+g`, and `cmd+alt+up` and
/// `cmd+alt+down` (a caret above and below) are `ctrl+shift+up` and `ctrl+shift+down`.
const EDITOR_KEYS_GONE: &[&str] = &[
    "cmd+]",
    "cmd+[",
    "cmd+alt+[",
    "cmd+alt+]",
    "cmd+d",
    "cmd+alt+up",
    "cmd+alt+down",
];

/// What the editor has instead.
const EDITOR_KEYS_CHOSEN: &[&str] = &[
    "ctrl+-",
    "ctrl++",
    "ctrl+=",
    "ctrl+g",
    "ctrl+shift+up",
    "ctrl+shift+down",
];

#[test]
fn the_editors_old_keys_are_gone_and_the_ones_chosen_for_them_are_keys_on_both_layouts() {
    let own: Vec<String> = pencere_editor::own_keys()
        .iter()
        .map(keyboards::written)
        .collect();
    let has = |words: &str| own.contains(&keyboards::written(&mac(words)));
    for old in EDITOR_KEYS_GONE {
        assert!(!has(old), "{old} is still a key of the editor");
    }
    for new in EDITOR_KEYS_CHOSEN {
        assert!(has(new), "{new} is no key of the editor");
        for layout in [turkish(), us()] {
            assert!(
                !layout.presses_for(&mac(new)).is_empty(),
                "{new} on {}",
                layout.title()
            );
        }
    }
}

#[test]
fn the_editors_new_keys_are_the_keys_a_person_presses_on_each_layout() {
    let fold = mac("ctrl+-");
    let unfold = mac("ctrl++");
    let unfold_alone = mac("ctrl+=");
    // ⌃- is the key of `-` on both: right of the key of `.` on a Turkish keyboard, right of 0 on a US one.
    assert!(fold.matches(pressed(turkish(), '-', "ctrl")));
    assert!(fold.matches(pressed(us(), '-', "ctrl")));
    // ⌃+ is ⌃⇧4 on a Turkish keyboard and ⌃⇧= on a US one.
    let press = pressed(turkish(), '4', "ctrl+shift");
    assert_eq!((press.key, press.base), (Key::Character('+'), Some('4')));
    assert!(unfold.matches(press));
    let press = pressed(us(), '=', "ctrl+shift");
    assert_eq!((press.key, press.base), (Key::Character('+'), Some('=')));
    assert!(unfold.matches(press));
    // ⌃= is ⌃⇧0 on a Turkish keyboard and ⌃= on a US one.
    let press = pressed(turkish(), '0', "ctrl+shift");
    assert_eq!((press.key, press.base), (Key::Character('='), Some('0')));
    assert!(unfold_alone.matches(press));
    let press = pressed(us(), '=', "ctrl");
    assert_eq!((press.key, press.base), (Key::Character('='), Some('=')));
    assert!(unfold_alone.matches(press));
    // The two are not one key: ⌃+ is not ⌃= on a layout that types `+` and `=` apart.
    assert!(!unfold.matches(pressed(us(), '=', "ctrl")));
    assert!(!unfold_alone.matches(pressed(us(), '=', "ctrl+shift")));
    assert!(!unfold_alone.matches(pressed(turkish(), '4', "ctrl+shift")));
    assert!(!unfold.matches(pressed(turkish(), '0', "ctrl+shift")));
    // Neither is ⌃ with the key of `-`, nor ⌃ without what they type.
    assert!(!fold.matches(pressed(us(), '=', "ctrl")));
    // ⌃G is the key of `g` on both.
    let select = mac("ctrl+g");
    assert!(select.matches(pressed(turkish(), 'g', "ctrl")));
    assert!(select.matches(pressed(us(), 'g', "ctrl")));
    assert!(!select.matches(pressed(us(), 'g', "cmd")));
    // ⌃⇧ with an arrow is the arrow with both, on every layout.
    for (words, key) in [("ctrl+shift+up", Key::Up), ("ctrl+shift+down", Key::Down)] {
        let keys = mac(words);
        for layout in [turkish(), us()] {
            let press = layout.press_for(&keys).expect(words);
            assert_eq!(press.key, key);
            assert!(
                press.mods.control && press.mods.shift && !press.mods.alt && !press.mods.command
            );
        }
    }
    // The old chords of the editor are another press: ⌥⌘ with an arrow is not ⌃⇧ with it.
    assert!(!mac("ctrl+shift+up").matches(Press::new(Key::Up, held("cmd+alt"))));
    assert!(!mac("ctrl+shift+up").matches(Press::new(Key::Up, held("ctrl"))));
}

#[test]
fn the_files_of_the_layouts_and_of_the_kept_keys_are_read_to_every_line() {
    fn lines(text: &str) -> usize {
        text.lines()
            .filter(|line| !line.starts_with('#') && !line.trim().is_empty())
            .count()
    }
    // Every key code of the main block, 0 to 50, in each of them.
    assert_eq!(us().caps().len(), lines(include_str!("keyboards/us.txt")));
    assert_eq!(
        turkish().caps().len(),
        lines(include_str!("keyboards/turkish-q.txt"))
    );
    assert_eq!(us().caps().len(), 51);
    assert_eq!(turkish().caps().len(), 51);
    assert_eq!(
        keyboards::kept().len(),
        lines(include_str!("keyboards/kept.txt"))
    );
    // The groups' family starts at 0, the tabs' at 1.
    let kept = include_str!("keyboards/kept.txt");
    assert!(
        kept.lines().any(|line| line.starts_with("cmd+ctrl+0 ")),
        "{kept}"
    );
    assert!(
        !kept.lines().any(|line| line.starts_with("cmd+0 ")),
        "{kept}"
    );
}
