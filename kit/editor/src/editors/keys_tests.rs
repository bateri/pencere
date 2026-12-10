//! The tables of the editor's own keys are shortcuts a page writes, every one of them.

use pencere_view::Shortcut;

use super::{CONTROL_KEYS, KEYS, NAMED_OWN, own_keys};

#[test]
fn every_own_key_of_the_editor_is_a_key_that_parses() {
    for words in CONTROL_KEYS
        .iter()
        .chain(KEYS)
        .map(|(words, _)| words)
        .chain(NAMED_OWN)
    {
        assert!(Shortcut::parse(words).is_some(), "{words}");
    }
}

#[test]
fn the_keys_a_check_reads_are_the_keys_the_editor_does_something_with() {
    assert_eq!(own_keys().len(), KEYS.len() + NAMED_OWN.len());
}
