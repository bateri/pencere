//! The editor's keys as the page changed them (`keymap`), and the chords among them: a key that
//! starts a chord is waited on (the page is told, so that a status line can say `⌘K …`), the next
//! key finishes it or, where it is no key of it, ends it and does nothing; Escape and the time
//! `chord_timeout` end it too.

use pencere_view::edit::{KeyAction, Keybinding};
use pencere_view::{Id, Key, Mods, Press, Shortcut};

use super::{Action, EditorEvent, Editors};

/// A chord begun: where, the keys so far and the time it is waited on until.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Chord {
    pub(super) editor: Id,
    keys: Vec<Press>,
    until: f64,
}

/// What the page's keys say of a key.
pub(super) enum Said {
    /// Not the page's to say: the editor's own keys.
    Own,
    /// A key of a chord: done, wait for the next.
    Waiting,
    /// The key ends a chord that was begun, and is nothing: done.
    Ended,
    /// The page says this (`None`: nothing of the editor's).
    Does(Option<Action>),
}

impl From<&KeyAction> for Action {
    fn from(action: &KeyAction) -> Self {
        match action {
            KeyAction::Command(command) => Action::Command(command.clone()),
            KeyAction::Tab => Action::Tab,
            KeyAction::Copy => Action::Copy,
            KeyAction::Cut => Action::Cut,
            KeyAction::Escape => Action::Escape,
            KeyAction::DeleteToLineStart => Action::DeleteToLineStart,
            KeyAction::DeleteToLineEnd => Action::DeleteToLineEnd,
        }
    }
}

impl Editors {
    /// What the page's keys say of the key pressed in the editor named `id`, at `now`.
    pub(super) fn keymap_says(&mut self, id: Id, press: Press, now: f64) -> Said {
        let (key, mods) = (press.key, press.mods);
        let step = press;
        let held = match self.chord.take() {
            Some(chord) if chord.editor == id && now < chord.until => Some(chord),
            Some(chord) => {
                // Another editor's, or one whose time was up: the page is told it is not waited on.
                self.events.push(EditorEvent::KeymapPending {
                    editor: chord.editor,
                    keys: Vec::new(),
                });
                None
            }
            None => None,
        };
        let Some(editor) = self.editors.get(&id) else {
            return Said::Own;
        };
        let options = &editor.view.options;
        let mut keys = held
            .as_ref()
            .map_or_else(Vec::new, |chord| chord.keys.clone());
        keys.push(step);
        let is = |binding: &Keybinding, upto: usize| {
            binding.keys.len() >= upto
                && binding
                    .keys
                    .iter()
                    .zip(&keys)
                    .all(|(wanted, pressed)| wanted.matches(*pressed))
        };
        // Escape ends a chord that waits.
        if held.is_some() && key == Key::Escape && mods == Mods::default() {
            self.events.push(EditorEvent::KeymapPending {
                editor: id,
                keys: Vec::new(),
            });
            return Said::Ended;
        }
        let whole = options
            .keymap
            .iter()
            .rev()
            .find(|binding| binding.keys.len() == keys.len() && is(binding, keys.len()));
        if let Some(binding) = whole {
            let action = binding.action.as_ref().map(Action::from);
            if held.is_some() {
                self.events.push(EditorEvent::KeymapPending {
                    editor: id,
                    keys: Vec::new(),
                });
            }
            return Said::Does(action);
        }
        let begins = options
            .keymap
            .iter()
            .any(|binding| binding.keys.len() > keys.len() && is(binding, keys.len()));
        if begins {
            let until = now + f64::from(options.chord_timeout);
            self.events.push(EditorEvent::KeymapPending {
                editor: id,
                keys: keys
                    .iter()
                    .map(|press| Shortcut::new(press.key, press.mods).words())
                    .collect(),
            });
            self.chord = Some(Chord {
                editor: id,
                keys,
                until,
            });
            return Said::Waiting;
        }
        if held.is_some() {
            self.events.push(EditorEvent::KeymapPending {
                editor: id,
                keys: Vec::new(),
            });
            return Said::Ended;
        }
        Said::Own
    }

    /// The time a chord that waits is given up at.
    pub(super) fn chord_due(&self) -> Option<f64> {
        self.chord.as_ref().map(|chord| chord.until)
    }

    /// The frame at `now`: a chord whose time has come is given up.
    pub(super) fn tick_chord(&mut self, now: f64) {
        if let Some(chord) = self.chord.take_if(|chord| now >= chord.until) {
            self.events.push(EditorEvent::KeymapPending {
                editor: chord.editor,
                keys: Vec::new(),
            });
        }
    }
}
