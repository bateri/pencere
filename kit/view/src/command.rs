//! What a page can be told to do, by name: its commands ([`Command`]), each with a title and the
//! keys that do it, which the host lists where a person looks for what can be done (its command
//! palette, its menus) and does when those keys are pressed.
//!
//! A command belongs to an element ([`crate::Element::command`]) and can be done while the keyboard
//! is on that element or on one inside it ([`crate::Element::focused`]); the commands of the
//! page's outermost box can be done whatever has the keyboard. Where two say the same keys, the
//! one nearer the keyboard is the one done — the way a menu of a list and a menu of the window
//! share a key and the list's wins while it is in front. A command may have more than one set of
//! keys (VS Code's keybindings: ⌃⇟ and ⌃⌥→ both go to the next tab); the first is the one a list
//! shows.

use crate::{Id, Key, Mods, Press};

/// Keys that do a command: one key with the modifiers held down with it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Shortcut {
    pub key: Key,
    pub mods: Mods,
}

impl Shortcut {
    pub const fn new(key: Key, mods: Mods) -> Self {
        Self { key, mods }
    }

    /// The keys written as a person writes them: modifiers and a key joined by `+`, in any case —
    /// `"cmd+k"`, `"ctrl+shift+p"`, `"alt+enter"`, `"f5"`, `"escape"`. The modifiers are `cmd`
    /// (or `command`), `ctrl` (or `control`), `alt` (or `option`) and `shift`; the key is one
    /// character, or the name of a key the page reads (`up`, `page_down`, `enter`, `tab`,
    /// `backspace`, `f1`…). The key `+` is written as itself (`"cmd++"`). `None` for words that
    /// are not keys.
    pub fn parse(words: &str) -> Option<Self> {
        let mut mods = Mods::default();
        // A `+` at the end is the key, not the mark between the modifiers and it.
        let (words, plus) = match words.trim_end().strip_suffix('+') {
            Some(before) if before.is_empty() || before.ends_with('+') => {
                (before.strip_suffix('+').unwrap_or(before), true)
            }
            _ => (words, false),
        };
        let mut parts: Vec<&str> = if words.trim().is_empty() && plus {
            Vec::new()
        } else {
            words.split('+').map(str::trim).collect()
        };
        if plus {
            parts.push("+");
        }
        let (key, held) = parts.split_last()?;
        for part in held {
            match part.to_ascii_lowercase().as_str() {
                "cmd" => mods.command = true,
                "ctrl" => mods.control = true,
                "alt" => mods.alt = true,
                "shift" => mods.shift = true,
                _ => return None,
            }
        }
        Some(Self {
            key: Key::named(key)?,
            mods,
        })
    }

    /// The keys written as a page writes them (`"ctrl+alt+shift+cmd+k"`, `"cmd+space"`): what
    /// [`Shortcut::parse`] reads back.
    pub fn words(&self) -> String {
        let mut out = String::new();
        for (held, word) in [
            (self.mods.control, "ctrl+"),
            (self.mods.alt, "alt+"),
            (self.mods.shift, "shift+"),
            (self.mods.command, "cmd+"),
        ] {
            if held {
                out.push_str(word);
            }
        }
        out.push_str(&match self.key {
            Key::Up => "up".into(),
            Key::Down => "down".into(),
            Key::Left => "left".into(),
            Key::Right => "right".into(),
            Key::PageUp => "page_up".into(),
            Key::PageDown => "page_down".into(),
            Key::Home => "home".into(),
            Key::End => "end".into(),
            Key::Enter => "enter".into(),
            Key::Escape => "escape".into(),
            Key::Tab => "tab".into(),
            Key::Backspace => "backspace".into(),
            Key::Delete => "delete".into(),
            Key::Function(n) => format!("f{n}"),
            Key::Character(' ') => "space".into(),
            Key::Character(c) | Key::Dead(c) => c.to_string(),
        });
        out
    }

    /// Whether a key pressed is this one: the one rule every key of a page is read by, the commands',
    /// the editor's and a page's own.
    ///
    /// The host tells two characters of a key ([`Press`]: what it typed, what it types alone), and
    /// what it typed depends on what the press is. **With ⌘ or ⌃ held the press is a command**: ⌥ is
    /// one of its modifiers, and the key typed the character with shift as it is held and no other
    /// modifier applied. **With neither held the press is text**: the key typed what it types with
    /// everything held (`[` for ⌥8 on a Turkish keyboard, `?` for ⇧/ on a US one), as a field or an
    /// editor takes it. The keys are read against these:
    ///
    /// - ⌘ and ⌃ are held or not as the keys say, always.
    /// - Keys that name neither shift nor ⌥ are the character the key **typed**, in either case
    ///   (shift says which). A character that has no case (`?`, `/`, a digit, a sign) is typed with
    ///   a modifier on one keyboard and without it on another (`?` on every one, `/` on a Turkish
    ///   one, `[` on a Turkish one with ⌥): the shift that typed it is not one of its modifiers, nor
    ///   the ⌥ of a press that is text. A press that is a command holds ⌥ as a modifier: `cmd+[` is
    ///   not ⌘⌥8.
    /// - Keys that name shift or ⌥ are the character the key types **alone**, with exactly the
    ///   modifiers they name: `cmd+shift+.` is the key that types `.`, whatever shift makes of it
    ///   (`>`, `:`), and `alt+8` is the key of `8` with ⌥ on every keyboard, whatever ⌥ makes of it.
    /// - Keys that are no character are those keys, with shift and ⌥ as they say.
    pub fn matches(&self, press: Press) -> bool {
        let (wants, held) = (self.mods, press.mods);
        if wants.command != held.command || wants.control != held.control {
            return false;
        }
        match (self.key, press.key) {
            (Key::Character(own), Key::Character(typed)) => {
                if wants.shift || wants.alt {
                    held.shift == wants.shift
                        && held.alt == wants.alt
                        && press.base_char().is_some_and(|base| same_char(own, base))
                } else {
                    let text = !held.command && !held.control;
                    same_char(own, typed)
                        && (!held.shift || caseless(typed))
                        && (!held.alt || (text && caseless(typed)))
                }
            }
            (own, key) => own == key && wants.shift == held.shift && wants.alt == held.alt,
        }
    }
}

/// Whether `c` is a character that has no case and is no space: a digit, a sign, a mark.
fn caseless(c: char) -> bool {
    !c.is_whitespace() && c.to_lowercase().eq(c.to_uppercase())
}

fn same_char(a: char, b: char) -> bool {
    a.to_lowercase().eq(b.to_lowercase())
}
impl Key {
    /// The key a word names: one character, or the name of a key (`"up"`, `"page_down"`,
    /// `"enter"`, `"escape"`, `"tab"`, `"backspace"`, `"delete"`, `"home"`, `"end"`, `"space"`,
    /// `"f1"` to `"f20"`), in any case. `None` for a word that is none.
    pub fn named(word: &str) -> Option<Self> {
        let mut chars = word.chars();
        if let (Some(only), None) = (chars.next(), chars.next()) {
            return Some(Key::Character(only));
        }
        let lower = word.to_ascii_lowercase();
        Some(match lower.as_str() {
            "up" => Key::Up,
            "down" => Key::Down,
            "left" => Key::Left,
            "right" => Key::Right,
            "page_up" | "pageup" => Key::PageUp,
            "page_down" | "pagedown" => Key::PageDown,
            "home" => Key::Home,
            "end" => Key::End,
            "enter" | "return" => Key::Enter,
            "escape" | "esc" => Key::Escape,
            "tab" => Key::Tab,
            "backspace" => Key::Backspace,
            "delete" | "del" => Key::Delete,
            "space" => Key::Character(' '),
            other => {
                let number: u8 = other.strip_prefix('f')?.parse().ok()?;
                if !(1..=20).contains(&number) {
                    return None;
                }
                Key::Function(number)
            }
        })
    }
}

/// Something a page can be told to do: what it is called (`id`, which the page is told back), what
/// a person reads in a list of them (`title`), the keys that do it (as many as it has, the first
/// the one a list shows), and whether it can be done now.
#[derive(Clone, Debug, PartialEq)]
pub struct Command {
    pub id: Id,
    pub title: String,
    pub keys: Vec<Shortcut>,
    pub enabled: bool,
}

impl Command {
    /// A command that can be done now and has no keys.
    pub fn new(id: Id, title: impl Into<String>) -> Self {
        Self {
            id,
            title: title.into(),
            keys: Vec::new(),
            enabled: true,
        }
    }

    /// Keys that do it, after those it has: the first it is given are the ones a list shows.
    #[must_use]
    pub fn keys(mut self, keys: Shortcut) -> Self {
        if !self.keys.contains(&keys) {
            self.keys.push(keys);
        }
        self
    }

    /// Whether a key pressed is one of its keys ([`Shortcut::matches`]).
    pub fn done_by(&self, press: Press) -> bool {
        self.keys.iter().any(|keys| keys.matches(press))
    }

    /// Whether it can be done now: one that cannot is listed, greyed, and its keys do nothing.
    #[must_use]
    pub fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_are_read_as_a_person_writes_them() {
        let k = Shortcut::parse("Cmd+Shift+K").unwrap();
        assert_eq!(k.key, Key::Character('K'));
        assert!(k.mods.command && k.mods.shift && !k.mods.control && !k.mods.alt);
        assert_eq!(Shortcut::parse("f5").unwrap().key, Key::Function(5));
        assert_eq!(
            Shortcut::parse("ctrl+page_down").unwrap().key,
            Key::PageDown
        );
        assert_eq!(Shortcut::parse("escape").unwrap().mods, Mods::default());
        assert_eq!(Shortcut::parse("space").unwrap().key, Key::Character(' '));
        assert_eq!(Shortcut::parse("hyper+k"), None);
        for other in ["command", "super", "meta", "control", "option", "opt"] {
            assert_eq!(Shortcut::parse(&format!("{other}+k")), None, "{other}");
        }
        assert_eq!(Shortcut::parse("f21"), None);
        assert_eq!(Shortcut::parse("nothing"), None);
        assert_eq!(Shortcut::parse(""), None);
        assert_eq!(Shortcut::parse("+").unwrap().key, Key::Character('+'));
        let plus = Shortcut::parse("cmd++").unwrap();
        assert_eq!(plus.key, Key::Character('+'));
        assert!(plus.mods.command && !plus.mods.shift);
        assert_eq!(Shortcut::parse("cmd+"), None);
    }

    #[test]
    fn a_command_is_done_by_each_of_its_keys_and_lists_the_first() {
        let next = Command::new(Id::new(1), "Next Tab")
            .keys(Shortcut::parse("ctrl+page_down").unwrap())
            .keys(Shortcut::parse("ctrl+alt+right").unwrap())
            .keys(Shortcut::parse("ctrl+page_down").unwrap());
        assert_eq!(next.keys.len(), 2);
        assert_eq!(next.keys[0].key, Key::PageDown);
        let ctrl = Mods {
            control: true,
            ..Mods::default()
        };
        let ctrl_alt = Mods { alt: true, ..ctrl };
        assert!(next.done_by(Press::new(Key::PageDown, ctrl)));
        assert!(next.done_by(Press::new(Key::Right, ctrl_alt)));
        assert!(!next.done_by(Press::new(Key::Right, ctrl)));
    }

    #[test]
    fn a_character_is_the_same_key_in_either_case() {
        let k = Shortcut::parse("cmd+shift+k").unwrap();
        let held = Mods {
            command: true,
            shift: true,
            ..Mods::default()
        };
        assert!(k.matches(Press::new(Key::Character('K'), held)));
        assert!(!k.matches(Press::new(Key::Character('K'), Mods::default())));
        assert!(!k.matches(Press::new(Key::Character('j'), held)));
    }

    #[test]
    fn a_character_without_a_case_is_its_key_whether_shift_typed_it_or_not() {
        let shift = Mods {
            shift: true,
            ..Mods::default()
        };
        let command_shift = Mods {
            command: true,
            ..shift
        };
        // `?` is shift and `/` on a US keyboard; `/` is shift and 7 on a Turkish one.
        assert!(
            Shortcut::parse("?")
                .unwrap()
                .matches(Press::new(Key::Character('?'), shift))
        );
        assert!(
            Shortcut::parse("/")
                .unwrap()
                .matches(Press::new(Key::Character('/'), shift))
        );
        assert!(
            Shortcut::parse("/")
                .unwrap()
                .matches(Press::new(Key::Character('/'), Mods::default()))
        );
        // Another modifier still counts, and keys that name shift still want it.
        assert!(
            !Shortcut::parse("/")
                .unwrap()
                .matches(Press::new(Key::Character('/'), command_shift))
        );
        assert!(
            !Shortcut::parse("shift+1")
                .unwrap()
                .matches(Press::new(Key::Character('1'), Mods::default()))
        );
        // A letter is not caseless, and a space is no character to type with shift.
        assert!(
            !Shortcut::parse("k")
                .unwrap()
                .matches(Press::new(Key::Character('k'), shift))
        );
        assert!(
            !Shortcut::parse("space")
                .unwrap()
                .matches(Press::new(Key::Character(' '), shift))
        );
    }

    /// A press of the key that types `typed` with shift held as `held` has it and `base` alone.
    fn press(typed: char, base: char, held: &str) -> Press {
        let mods = held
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
            });
        Press::new(Key::Character(typed), mods).with_base(base)
    }

    fn keys(words: &str) -> Shortcut {
        Shortcut::parse(words).unwrap()
    }

    #[test]
    fn keys_that_do_not_name_shift_are_what_the_key_typed() {
        // The key right of 0 on a Turkish keyboard types `?` with shift; on a US one it is the key
        // of `/`. Both are `cmd+?` for a person who holds command and shift on the key.
        assert!(keys("cmd+?").matches(press('?', '*', "cmd+shift")));
        assert!(keys("cmd+?").matches(press('?', '/', "cmd+shift")));
        // A Turkish keyboard types `/` with shift and 7; a US one with no shift.
        assert!(keys("/").matches(press('/', '7', "shift")));
        assert!(keys("/").matches(press('/', '/', "")));
        assert!(keys("cmd+/").matches(press('/', '7', "cmd+shift")));
        assert!(keys("cmd++").matches(press('+', '4', "cmd+shift")));
        assert!(keys("cmd+=").matches(press('=', '0', "cmd+shift")));
        // What another key types is not it, and a modifier that is held and not named is not free.
        assert!(!keys("cmd+?").matches(press('/', '7', "cmd+shift")));
        assert!(!keys("cmd+?").matches(press('?', '/', "cmd+shift+alt")));
        assert!(!keys("/").matches(press('/', '/', "ctrl")));
    }

    #[test]
    fn keys_that_name_shift_are_what_the_key_types_alone() {
        // `cmd+shift+.` is the key of `.`, whatever shift makes of it: `>` here, `:` there.
        assert!(keys("cmd+shift+.").matches(press('>', '.', "cmd+shift")));
        assert!(keys("cmd+shift+.").matches(press(':', '.', "cmd+shift")));
        assert!(!keys("cmd+shift+.").matches(press('.', '.', "cmd")));
        assert!(!keys("cmd+shift+.").matches(press('>', '.', "cmd")));
        // Which key a sign is on a keyboard is the keyboard's: `=` is on the key of `0` on a Turkish
        // one, so shift with it is `0` there, and no key types `+` alone.
        assert!(!keys("cmd+shift+=").matches(press('=', '0', "cmd+shift")));
        assert!(keys("cmd+shift+=").matches(press('+', '=', "cmd+shift")));
        assert!(!keys("cmd+shift++").matches(press('+', '=', "cmd+shift")));
        // A letter is its key alone, shift or no shift, and shift is held where the keys say.
        assert!(keys("cmd+shift+k").matches(press('K', 'k', "cmd+shift")));
        assert!(!keys("cmd+k").matches(press('K', 'k', "cmd+shift")));
    }

    #[test]
    fn a_press_with_no_command_and_no_control_is_text_and_what_option_typed_is_its_key() {
        // ⌥8 on a Turkish keyboard types `[`: the bare `[` is that press, and the plain `[` of a US
        // keyboard is it too.
        assert!(keys("[").matches(press('[', '8', "alt")));
        assert!(keys("[").matches(press('[', '[', "")));
        assert!(keys("]").matches(press(']', '9', "alt")));
        assert!(keys("{").matches(press('{', '8', "alt+shift")));
        // ⌥/ on a US keyboard types `÷`, which is not `/`; and a letter ⌥ typed is no caseless sign.
        assert!(!keys("/").matches(press('÷', '/', "alt")));
        assert!(!keys("k").matches(press('k', 'k', "alt")));
        assert!(!keys("k").matches(press('K', 'k', "alt+shift")));
        // A press that is a command holds ⌥ as a modifier: `cmd+[` is not ⌘⌥8, and `ctrl+[` not ⌃⌥8.
        assert!(!keys("cmd+[").matches(press('[', '8', "cmd+alt")));
        assert!(!keys("ctrl+[").matches(press('[', '8', "ctrl+alt")));
        assert!(!keys("cmd+/").matches(press('/', '/', "cmd+alt")));
        // Keys that name ⌥ are the key alone with ⌥, whatever ⌥ made of it: `alt+8` is ⌥8 on both.
        assert!(keys("alt+8").matches(press('[', '8', "alt")));
        assert!(!keys("alt+8").matches(press('¡', '1', "alt")));
        assert!(keys("alt+8").matches(press('•', '8', "alt")));
        assert!(!keys("alt+8").matches(press('8', '8', "")));
        assert!(!keys("alt+8").matches(press('{', '8', "alt+shift")));
        assert!(keys("alt+shift+8").matches(press('{', '8', "alt+shift")));
        assert!(keys("cmd+alt+c").matches(press('c', 'c', "cmd+alt")));
        assert!(!keys("cmd+c").matches(press('c', 'c', "cmd+alt")));
        // ⌥ and a key that is no character is that key with ⌥.
        assert!(keys("alt+up").matches(Press::new(
            Key::Up,
            Mods {
                alt: true,
                ..Mods::default()
            }
        )));
        assert!(!keys("up").matches(Press::new(
            Key::Up,
            Mods {
                alt: true,
                ..Mods::default()
            }
        )));
    }

    #[test]
    fn a_dead_press_is_read_by_no_keys() {
        // ⇧3 on a Turkish keyboard, ⌥E on a US one and ⌥ and the comma on a Turkish one type nothing
        // and make an accent with the next key: no keys read the press, bare or naming ⇧ or ⌥.
        let shift = Mods {
            shift: true,
            ..Mods::default()
        };
        let alt = Mods {
            alt: true,
            ..Mods::default()
        };
        for (words, dead) in [
            ("3", Press::new(Key::Dead('3'), shift).with_base('3')),
            ("shift+3", Press::new(Key::Dead('3'), shift).with_base('3')),
            ("e", Press::new(Key::Dead('e'), alt).with_base('e')),
            ("alt+e", Press::new(Key::Dead('e'), alt).with_base('e')),
            (",", Press::new(Key::Dead(','), alt).with_base(',')),
            ("alt+,", Press::new(Key::Dead(','), alt).with_base(',')),
        ] {
            assert!(!keys(words).matches(dead), "{words}");
        }
        // The press of the key that does type is read as it was.
        assert!(keys("alt+8").matches(press('[', '8', "alt")));
    }

    #[test]
    fn a_host_that_tells_one_character_is_read_as_if_both_were_it() {
        let held = Mods {
            command: true,
            shift: true,
            ..Mods::default()
        };
        assert!(keys("cmd+shift+k").matches(Press::new(Key::Character('K'), held)));
        assert!(keys("cmd+shift+/").matches(Press::new(Key::Character('/'), held)));
        assert!(keys("cmd+?").matches(Press::new(Key::Character('?'), held)));
    }

    #[test]
    fn keys_that_are_no_character_are_those_keys() {
        let shift = Mods {
            shift: true,
            ..Mods::default()
        };
        assert!(keys("shift+tab").matches(Press::new(Key::Tab, shift)));
        assert!(!keys("tab").matches(Press::new(Key::Tab, shift)));
        assert!(keys("cmd+enter").matches(Press::new(
            Key::Enter,
            Mods {
                command: true,
                ..Mods::default()
            }
        )));
    }
}
