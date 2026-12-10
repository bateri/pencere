//! The keyboards a page's keys are held to: what each key types, and whether the keys a page binds
//! can be pressed on every one of them.
//!
//! A shortcut is read by one rule ([`Shortcut::matches`]): ⌘ and ⌃ are held as the keys say, keys
//! that name neither shift nor ⌥ are what the key typed, keys that name them are what it types
//! alone. So a key a person presses is **two characters**, which the layout gives
//! ([`Layout::press_of`]: what it typed is the character with every modifier applied for a press
//! that is text, with shift only for one that is a command), and the keys a page writes are pressable
//! on a layout only where some key makes them so ([`Layout::presses_for`]). A host with no keyboard
//! presses a key by finding it there (`Headless::press_on`), and [`check`] says, for the keys a page
//! binds, which are not pressable on a layout, which change a sign with ⌥, which are keys the host
//! keeps and which are the same press as others of the page ([`same_presses`]).
//!
//! The layouts are the macOS ones, written by `tools/layouts.swift` (US, and Turkish-QWERTY-PC where
//! the signs are on other keys and the digits need shift for them) and kept in this crate, so that
//! no gate needs a Mac's layouts. The keys bateri keeps are `keyboards/kept.txt`, written by
//! `tools/kept-keys.mjs` from bateri's table of shortcuts.

use std::fmt;
use std::sync::LazyLock;

use pencere_view::{Key, Laid, Mods, Press, Shortcut};

/// What one physical key types: its code (macOS's numbering of the keys of the main block) and the
/// character with nothing held, with shift, with ⌥ and with ⌥ and shift. `None`: it types none (a
/// dead key, a key that is no character).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Cap {
    pub code: u8,
    pub plain: Option<char>,
    pub shift: Option<char>,
    pub alt: Option<char>,
    pub alt_shift: Option<char>,
}

/// A keyboard layout: what each of its keys types.
#[derive(Clone, Debug)]
pub struct Layout {
    name: &'static str,
    title: &'static str,
    caps: Vec<Cap>,
}

/// The keys of a layout's file, a line each (the tests hold both files to every line read).
fn read(name: &'static str, title: &'static str, text: &str) -> Layout {
    let caps = text
        .lines()
        .filter(|line| !line.starts_with('#') && !line.trim().is_empty())
        .filter_map(|line| {
            let mut words = line.split_whitespace();
            let code = words.next().and_then(|code| code.parse().ok())?;
            let mut next = || {
                words
                    .next()
                    .and_then(|hex| u32::from_str_radix(hex, 16).ok())
                    .and_then(char::from_u32)
            };
            Some(Cap {
                code,
                plain: next(),
                shift: next(),
                alt: next(),
                alt_shift: next(),
            })
        })
        .collect();
    Layout { name, title, caps }
}

static US: LazyLock<Layout> = LazyLock::new(|| read("us", "US", include_str!("keyboards/us.txt")));

static TURKISH_Q: LazyLock<Layout> = LazyLock::new(|| {
    read(
        "turkish-q",
        "Turkish-QWERTY-PC",
        include_str!("keyboards/turkish-q.txt"),
    )
});

/// The keys bateri keeps from a page by default, with the command each does there.
static KEPT: LazyLock<Vec<(Shortcut, &'static str)>> = LazyLock::new(|| {
    include_str!("keyboards/kept.txt")
        .lines()
        .filter(|line| !line.starts_with('#') && !line.trim().is_empty())
        .filter_map(|line| {
            let (words, command) = line.split_once(' ')?;
            Some((Shortcut::parse(words)?, command))
        })
        .collect()
});

/// The keys bateri keeps from a page by default: a warning list, not a promise (a person can change
/// each of them, and another host keeps others), with the command each is bateri's for.
pub fn kept() -> &'static [(Shortcut, &'static str)] {
    &KEPT
}

impl Layout {
    /// Every layout there is: `"us"` and `"turkish-q"`.
    pub fn all() -> [&'static Layout; 2] {
        [Self::us(), &TURKISH_Q]
    }

    /// The layout with this name (`"us"`, `"turkish-q"`).
    pub fn named(name: &str) -> Option<&'static Layout> {
        Self::all().into_iter().find(|layout| layout.name == name)
    }

    /// The US layout: the one a test host presses on where it is told none.
    pub fn us() -> &'static Layout {
        &US
    }

    /// What a test calls it.
    pub fn name(&self) -> &'static str {
        self.name
    }

    /// What a person calls it.
    pub fn title(&self) -> &'static str {
        self.title
    }

    /// Its keys.
    pub fn caps(&self) -> &[Cap] {
        &self.caps
    }

    /// The key `cap` pressed with `held`, as a host tells it: what it typed and what it types
    /// alone. A press with ⌘ or ⌃ held is a command and typed the character with shift as `held`
    /// has it and no other modifier applied; a press with neither is text and typed the character
    /// with every modifier held applied (`[` for ⌥8 on a Turkish keyboard). `None` for a key that
    /// types nothing so (⌥E on a US keyboard is a dead key, and some keys type nothing with ⌥): see
    /// [`Layout::presses_for`].
    pub fn press_of(&self, cap: &Cap, held: Mods) -> Option<Press> {
        let typed = if held.command || held.control {
            if held.shift { cap.shift } else { cap.plain }
        } else {
            match (held.shift, held.alt) {
                (false, false) => cap.plain,
                (true, false) => cap.shift,
                (false, true) => cap.alt,
                (true, true) => cap.alt_shift,
            }
        }?;
        let base = cap.plain?;
        Some(Press::new(Key::Character(typed), held).with_base(base))
    }

    /// The key `cap` pressed with `held` where it types no character with them (a dead key): the
    /// press as what it types alone, which is how the keys that name shift or ⌥ read it. No bare
    /// key reads it, as the key typed nothing.
    fn press_of_nothing(&self, cap: &Cap, held: Mods) -> Option<Press> {
        let base = cap.plain?;
        Some(Press::new(Key::Character(base), held).with_base(base))
    }

    /// Every way to press `shortcut` on this layout, the ones that hold shift and ⌥ as the keys say
    /// first (the others where the rule lets a modifier that typed the character go unsaid). A key
    /// that is no character is pressed the same on every one. Keys that name shift or ⌥ are also
    /// pressed on a key that types no character with them (`alt+e` on a US keyboard, where ⌥E is a
    /// dead key), told as what it types alone.
    pub fn presses_for(&self, shortcut: &Shortcut) -> Vec<Press> {
        self.presses_made(shortcut, true)
    }

    /// The ways to press `shortcut` that type a character: [`Layout::presses_for`] without the
    /// presses of keys that type none.
    fn presses_typed(&self, shortcut: &Shortcut) -> Vec<Press> {
        self.presses_made(shortcut, false)
    }

    fn presses_made(&self, shortcut: &Shortcut, nothing_too: bool) -> Vec<Press> {
        if !matches!(shortcut.key, Key::Character(_)) {
            return vec![Press::new(shortcut.key, shortcut.mods)];
        }
        let named = shortcut.mods.shift || shortcut.mods.alt;
        let command = shortcut.mods.command || shortcut.mods.control;
        let mut presses = Vec::new();
        for alt in [shortcut.mods.alt, !shortcut.mods.alt] {
            for shift in [shortcut.mods.shift, !shortcut.mods.shift] {
                let held = Mods {
                    shift,
                    alt,
                    ..shortcut.mods
                };
                for cap in &self.caps {
                    let press = self.press_of(cap, held).or_else(|| {
                        (nothing_too && named && !command)
                            .then(|| self.press_of_nothing(cap, held))
                            .flatten()
                    });
                    if let Some(press) = press
                        && shortcut.matches(press)
                        && !presses.contains(&press)
                    {
                        presses.push(press);
                    }
                }
            }
        }
        presses
    }

    /// The press a person makes for `shortcut` on this layout, if some key makes it.
    pub fn press_for(&self, shortcut: &Shortcut) -> Option<Press> {
        self.presses_for(shortcut).into_iter().next()
    }

    /// How a keyboard types `c`, as a person says it (`⌥8`, `⇧0`): the first way it has, the
    /// plainest first. The key is named by what it types alone.
    fn typed_with(&self, c: char) -> Option<(Level, String)> {
        for level in [Level::Plain, Level::Shift, Level::Alt, Level::AltShift] {
            for cap in &self.caps {
                let types = match level {
                    Level::Plain => cap.plain,
                    Level::Shift => cap.shift,
                    Level::Alt => cap.alt,
                    Level::AltShift => cap.alt_shift,
                };
                if types == Some(c)
                    && let Some(alone) = cap.plain
                {
                    let held = match level {
                        Level::Plain => "",
                        Level::Shift => "⇧",
                        Level::Alt => "⌥",
                        Level::AltShift => "⇧⌥",
                    };
                    return Some((level, format!("{held}{}", alone.to_uppercase())));
                }
            }
        }
        None
    }

    /// What the key that types `c` alone types with ⌥.
    fn with_alt(&self, c: char) -> Option<char> {
        self.caps
            .iter()
            .find(|cap| cap.plain == Some(c))
            .and_then(|cap| cap.alt)
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Level {
    Plain,
    Shift,
    Alt,
    AltShift,
}

/// Why keys a page binds are not as good on a layout as on another.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Why {
    /// The keys name ⌘, ⌃ or ⌥, and no key types the character alone, while some key types it with ⌥
    /// (`typed_with`): with ⌘ or ⌃ held ⌥ is a modifier and not what typed the character, and keys
    /// that name ⌥ are the character of the key alone. (The bare character is a key that types it
    /// with ⌥, as text.)
    NeedsAlt { typed_with: String },
    /// The keys name shift, and the character is the one shift makes of a key (`typed_with`): keys
    /// that name shift are the character of the key alone.
    ShiftMakesIt { typed_with: String },
    /// No key types the character.
    NoKey,
    /// The keys name ⌥ with a sign, and ⌥ makes another character of the key's sign here: which
    /// character ⌥ makes depends on the layout.
    AltChangesSign { made: char },
    /// The keys are one bateri keeps from a page, for `command`.
    Kept { command: &'static str },
    /// Another of the page's keys (`with`) is the same press on the layout (`typed_with`): a key
    /// does two things.
    SamePress { with: String, typed_with: String },
}

/// Keys a page binds that a layout does not let a person press as they are written, or press the
/// same on every layout.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Problem {
    /// The keys, as a page writes them.
    pub keys: String,
    /// The layouts it is so on, by what a person calls them.
    pub layouts: Vec<&'static str>,
    pub why: Why,
}

impl fmt::Display for Problem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let on = self.layouts.join(" and ");
        let keys = &self.keys;
        match &self.why {
            Why::NeedsAlt { typed_with } => write!(
                f,
                "`{keys}` cannot be pressed on {on}: that character is typed with {typed_with} there, and with ⌘ or ⌃ held ⌥ is a modifier, not what types the character (bind a key that is a key on every layout)"
            ),
            Why::ShiftMakesIt { typed_with } => write!(
                f,
                "`{keys}` cannot be pressed on {on}: that character is typed with {typed_with} there, and keys that name shift are the character of the key alone (without `shift+` they are the key that types it, shift or not)"
            ),
            Why::NoKey => write!(
                f,
                "`{keys}` cannot be pressed on {on}: no key types that character there"
            ),
            Why::AltChangesSign { made } => write!(
                f,
                "`{keys}` names ⌥ with a sign, and ⌥ makes `{made}` of the key's sign on {on}: it is another key on another layout (bind a letter or a digit with ⌥)"
            ),
            Why::Kept { command } => write!(
                f,
                "`{keys}` is a key bateri keeps from a page (its {command}): a page that binds it does not get it (bind another key)"
            ),
            Why::SamePress { with, typed_with } => write!(
                f,
                "`{keys}` and `{with}` are the same press on {on} ({typed_with}): one key does two things there (bind other keys)"
            ),
        }
    }
}

/// The keys as a person writes them: modifiers in the order of the menu (`cmd`, `ctrl`, `alt`,
/// `shift`), then the key.
pub fn written(shortcut: &Shortcut) -> String {
    let mut out = String::new();
    for (held, word) in [
        (shortcut.mods.command, "cmd+"),
        (shortcut.mods.control, "ctrl+"),
        (shortcut.mods.alt, "alt+"),
        (shortcut.mods.shift, "shift+"),
    ] {
        if held {
            out.push_str(word);
        }
    }
    out.push_str(&Shortcut::new(shortcut.key, Mods::default()).words());
    out
}

fn is_sign(c: char) -> bool {
    !c.is_alphanumeric() && !c.is_whitespace()
}

/// What is wrong with the keys `shortcut` on the layouts there are, one [`Problem`] for each way
/// that is so on some of them; none where it is a key on all of them and is no key bateri keeps.
pub fn check(shortcut: &Shortcut) -> Vec<Problem> {
    let mut found: Vec<Problem> = Vec::new();
    for layout in Layout::all() {
        let mut add = |why: Why| {
            let keys = written(shortcut);
            if let Some(same) = found
                .iter_mut()
                .find(|problem| problem.keys == keys && problem.why == why)
            {
                same.layouts.push(layout.title);
            } else {
                found.push(Problem {
                    keys,
                    layouts: vec![layout.title],
                    why,
                });
            }
        };
        let presses = layout.presses_for(shortcut);
        let (Some(first), Key::Character(c)) = (presses.first(), shortcut.key) else {
            if let Key::Character(c) = shortcut.key {
                add(
                    match layout.typed_with(c.to_lowercase().next().unwrap_or(c)) {
                        Some((Level::Shift, typed_with)) if shortcut.mods.shift => {
                            Why::ShiftMakesIt { typed_with }
                        }
                        Some((Level::Alt | Level::AltShift, typed_with)) => {
                            Why::NeedsAlt { typed_with }
                        }
                        _ => Why::NoKey,
                    },
                );
            } else {
                // A key that is no character is pressed on any layout: only bateri's list is asked.
                if let Some(command) = kept_by(&presses) {
                    add(Why::Kept { command });
                }
            }
            continue;
        };
        if shortcut.mods.alt
            && is_sign(c)
            && let Some(alone) = first.base_char()
            && let Some(made) = layout.with_alt(alone)
            && made != c
        {
            add(Why::AltChangesSign { made });
        }
        if let Some(command) = kept_by(&presses) {
            add(Why::Kept { command });
        }
    }
    found
}

/// A press as a person says it: the modifiers held and the key by what it types alone (`⌥8`).
fn said(press: Press) -> String {
    let mut out = String::new();
    for (held, glyph) in [
        (press.mods.control, "⌃"),
        (press.mods.alt, "⌥"),
        (press.mods.shift, "⇧"),
        (press.mods.command, "⌘"),
    ] {
        if held {
            out.push_str(glyph);
        }
    }
    match press.base_char() {
        Some(base) => out.extend(base.to_uppercase()),
        None => out.push_str(&Shortcut::new(press.key, Mods::default()).words()),
    }
    out
}

/// The keys that are the same press as another's of `keys` on a layout: two keys a page binds that
/// one key a person presses satisfies (a bare `[` and `alt+8` on a Turkish keyboard, where the key
/// of 8 types `[` with ⌥), one [`Problem`] for each way that is so on some layouts.
pub fn same_presses(keys: &[Shortcut]) -> Vec<Problem> {
    let mut found: Vec<Problem> = Vec::new();
    for layout in Layout::all() {
        for (at, one) in keys.iter().enumerate() {
            let presses = layout.presses_typed(one);
            for other in keys.iter().skip(at + 1) {
                let (keys_one, keys_other) = (written(one), written(other));
                if keys_one == keys_other {
                    continue;
                }
                let Some(press) = presses.iter().find(|press| other.matches(**press)) else {
                    continue;
                };
                let why = Why::SamePress {
                    with: keys_other,
                    typed_with: said(*press),
                };
                if let Some(same) = found
                    .iter_mut()
                    .find(|problem| problem.keys == keys_one && problem.why == why)
                {
                    same.layouts.push(layout.title);
                } else {
                    found.push(Problem {
                        keys: keys_one,
                        layouts: vec![layout.title],
                        why,
                    });
                }
            }
        }
    }
    found
}

fn kept_by(presses: &[Press]) -> Option<&'static str> {
    presses.iter().find_map(|press| {
        KEPT.iter()
            .find(|(keys, _)| keys.matches(*press))
            .map(|(_, command)| *command)
    })
}

/// Where a key a page binds is bound.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Source {
    /// A command of the page, by its title.
    Command(String),
    /// The `keymap` of one of the page's editors.
    Keymap,
    /// An editor's own keys: the page binds them by having an editor that has the keyboard's keys.
    EditorOwn,
}

impl fmt::Display for Source {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Command(title) => write!(f, "the command {title:?}"),
            Self::Keymap => write!(f, "the keymap of an editor"),
            Self::EditorOwn => write!(f, "the kit editor's own keys"),
        }
    }
}

/// The keys of the kit's editor that are known not to be pressable as they are on every layout,
/// to be chosen again: the editor's `cmd+[` and `cmd+]` (outdent and indent: ⌥ on a Turkish
/// keyboard, and bateri's own select split), `cmd+alt+[` and `cmd+alt+]` (fold and unfold), `cmd+d`
/// (select next: bateri's split right) and `cmd+alt+up` and `cmd+alt+down` (add a caret above and
/// below: bateri's select split). They are not held against a page that has an editor, as the
/// editor's own keys; a page that binds the same keys itself is held to them.
pub const EDITOR_KEYS_TO_CHOOSE_AGAIN: &[&str] = &[
    "cmd+[",
    "cmd+]",
    "cmd+alt+[",
    "cmd+alt+]",
    "cmd+d",
    "alt+cmd+up",
    "alt+cmd+down",
];

/// Every key a page binds, and where: the keys of its commands (every one, enabled or not, wherever
/// the keyboard is), the keys of its editors' keymaps, and the editor's own keys where the page has
/// an editor that keeps them.
pub fn bound(laid: &Laid) -> Vec<(Shortcut, Source)> {
    let mut bound: Vec<(Shortcut, Source)> = Vec::new();
    for command in laid.every_command() {
        for keys in &command.keys {
            bound.push((*keys, Source::Command(command.title.clone())));
        }
    }
    let editors = laid.editors();
    for editor in &editors {
        for binding in &editor.options.keymap {
            if let [keys] = binding.keys.as_slice() {
                bound.push((*keys, Source::Keymap));
            }
        }
    }
    if editors
        .iter()
        .any(|editor| editor.options.keys == pencere_view::edit::Keys::Editor)
    {
        for keys in pencere_editor::own_keys() {
            bound.push((keys, Source::EditorOwn));
        }
    }
    bound
}

/// What is wrong with the keys a page binds ([`bound`]), each with where it is bound: the keys the
/// check holds a page to are the ones no layout fails ([`check`]). The editor's own keys that are to
/// be chosen again ([`EDITOR_KEYS_TO_CHOOSE_AGAIN`]) are left out.
pub fn audit(laid: &Laid) -> Vec<(Problem, Source)> {
    let mut found: Vec<(Problem, Source)> = Vec::new();
    let mut held_to: Vec<(Shortcut, Source)> = Vec::new();
    for (keys, source) in bound(laid) {
        if source == Source::EditorOwn
            && EDITOR_KEYS_TO_CHOOSE_AGAIN
                .iter()
                .filter_map(|words| Shortcut::parse(words))
                .any(|chosen| same_keys(&chosen, &keys))
        {
            continue;
        }
        for problem in check(&keys) {
            if !found.iter().any(|(seen, _)| *seen == problem) {
                found.push((problem, source.clone()));
            }
        }
        held_to.push((keys, source));
    }
    let keys: Vec<Shortcut> = held_to.iter().map(|(keys, _)| *keys).collect();
    for problem in same_presses(&keys) {
        let source = held_to
            .iter()
            .find(|(keys, _)| written(keys) == problem.keys)
            .map_or(Source::Keymap, |(_, source)| source.clone());
        found.push((problem, source));
    }
    found
}

fn same_keys(a: &Shortcut, b: &Shortcut) -> bool {
    a.mods == b.mods && a.matches(Press::new(b.key, b.mods))
}
