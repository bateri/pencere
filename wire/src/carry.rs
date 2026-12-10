//! What a view may hand to its host's system drag (specification §9.8, §12.3): the text or the path
//! of something the person drags out of the view, an address that goes with it, and the names of
//! files for an application that takes files. It leaves the view by the person's own act, as a
//! `copy` does, and is held to a rule of its own: one line, no control characters, at most 64 KiB
//! (a file's name at most 255 bytes, and at most 64 files), and an address only of the kind a
//! `link` may be. This is the rule's one copy: the sandbox refuses a page that breaks it and a host
//! does not hand on what does, and a host that writes a file of a name a page said gives it the
//! name [`file_name`] makes of it.

use crate::link;

/// The most bytes the text or the path of a drag may have: what a reply's `copy` may have of a text
/// at the least a host gives a page (64 KiB).
pub const MAX_CARRY: usize = 64 << 10;

/// Whether `words` may be the text or the path of a drag out of a view: not empty, at most
/// [`MAX_CARRY`] bytes, all of it on one line. A line break, a control character (the C0 ones, the
/// delete character and the C1 ones, a tab among them), the separators of lines and paragraphs and
/// the controls of the direction of text are not allowed, so that what a terminal pane is handed can never be a second command.
pub fn is_carriable(words: &str) -> bool {
    !words.is_empty()
        && words.len() <= MAX_CARRY
        && !words.chars().any(|c| c.is_control() || is_unseen(c))
}

/// A character that is no control of the line and yet makes words look other than they are, or
/// breaks them where no key does: the separators of lines and paragraphs, the byte order mark, and
/// the embeddings, overrides and isolates of the direction of text (U+202A to U+202E, U+2066 to
/// U+2069).
pub(crate) fn is_unseen(c: char) -> bool {
    matches!(c, '\u{2028}' | '\u{2029}' | '\u{feff}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
}

/// Whether `url` may go with a drag: an address a view may ask its host to open ([`link::is_openable`]).
pub fn is_carriable_url(url: &str) -> bool {
    link::is_openable(url)
}

/// The most files one drag may carry out of a view for another application to take as files.
pub const MAX_FILES: usize = 64;

/// The most bytes the name of one of them may have: what a file's name may be on the disks a host
/// writes to.
pub const MAX_NAME: usize = 255;

/// Whether `name` may be the name of a file a drag carries: a name is words the host shows the
/// person and, cut to one part of a path ([`file_name`]), gives the file it writes, so it is held
/// to the rule of a carried text (one line, no control character) and to [`MAX_NAME`] bytes. A name
/// is never a path the host reads (Section 12.3).
pub fn is_carriable_name(name: &str) -> bool {
    name.len() <= MAX_NAME && is_carriable(name)
}

/// Whether `media_type` may be the type a drag says of a file it carries: the same line as a name.
pub fn is_carriable_type(media_type: &str) -> bool {
    is_carriable_name(media_type)
}

/// What a host calls the file it writes of a carried file `name`: one part of a path, whatever the
/// page said. The page chose the words and the person never sees them before the drop, so the host
/// keeps what follows the last `/` or `\` of it, takes out the control characters and the unseen
/// ones (as [`is_carriable`] does), the spaces at its ends and the dots and spaces at its start
/// (a file whose name starts with a dot is one a shell or a program reads by itself, `.zshrc`, and
/// one the Finder hides, so the file is `zshrc`), and cuts it to [`MAX_NAME`] bytes between
/// characters. `None` where nothing is left, or what is left is `.` or `..`: such a file is not
/// written (Section 12.3).
pub fn file_name(name: &str) -> Option<String> {
    let last = name.rsplit(['/', '\\']).next().unwrap_or_default();
    let clean: String = last
        .chars()
        .filter(|c| !c.is_control() && !is_unseen(*c))
        .collect();
    let clean = clean.trim_start_matches(|c: char| c == '.' || c.is_whitespace());
    let clean = clean.trim_end();
    if clean.is_empty() {
        return None;
    }
    let mut end = clean.len().min(MAX_NAME);
    while !clean.is_char_boundary(end) {
        end -= 1;
    }
    let cut = clean.get(..end)?.trim_end();
    (!cut.is_empty()).then(|| cut.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_line_of_any_script_is_carried() {
        for good in [
            "/Users/ayşe/Belgeler/rapor.pdf",
            "a b",
            "echo 'hi'",
            "日本語",
            "😀",
            "👨\u{200d}👩\u{200d}👧",
            "right to left: \u{05e9}\u{05dc}\u{05d5}\u{05dd}",
            "with trailing space ",
        ] {
            assert!(is_carriable(good), "{good:?}");
        }
    }

    #[test]
    fn nothing_that_ends_a_line_or_moves_a_terminal_is_carried() {
        for bad in [
            "",
            "a\nb",
            "a\r\nb",
            "a\rb",
            "tab\there",
            "nul\0",
            "esc\u{1b}[31m",
            "bell\u{7}",
            "delete\u{7f}",
            "next line\u{85}",
            "c1\u{9b}31m",
            "line\u{2028}separator",
            "paragraph\u{2029}separator",
            "\u{feff}",
            "\n",
            "\u{202e}gnp.exe",
            "a\u{202a}b",
            "a\u{202d}b",
            "a\u{2066}b",
            "a\u{2069}b",
        ] {
            assert!(!is_carriable(bad), "{bad:?}");
        }
    }

    #[test]
    fn a_carried_text_is_at_most_64_kib() {
        assert!(is_carriable(&"a".repeat(MAX_CARRY)));
        assert!(!is_carriable(&"a".repeat(MAX_CARRY + 1)));
        // Bytes, not characters.
        assert!(!is_carriable(&"é".repeat(MAX_CARRY / 2 + 1)));
    }

    #[test]
    fn the_name_of_a_carried_file_is_one_line_of_at_most_255_bytes() {
        assert!(is_carriable_name("report.pdf"));
        assert!(is_carriable_name("日本語.txt"));
        assert!(is_carriable_name(&"a".repeat(MAX_NAME)));
        assert!(!is_carriable_name(&"a".repeat(MAX_NAME + 1)));
        // Bytes, not characters.
        assert!(!is_carriable_name(&"é".repeat(MAX_NAME / 2 + 1)));
        for bad in [
            "",
            "a\nb",
            "tab\there",
            "nul\0",
            "\u{202e}gnp.exe",
            "line\u{2028}x",
        ] {
            assert!(!is_carriable_name(bad), "{bad:?}");
        }
    }

    #[test]
    fn a_host_writes_a_carried_file_under_one_part_of_its_name() {
        assert_eq!(file_name("report.pdf").as_deref(), Some("report.pdf"));
        assert_eq!(file_name("a/../b.txt").as_deref(), Some("b.txt"));
        assert_eq!(file_name("/etc/passwd").as_deref(), Some("passwd"));
        assert_eq!(file_name("..\\..\\x.txt").as_deref(), Some("x.txt"));
        assert_eq!(file_name("a\nb\u{7}.txt").as_deref(), Some("ab.txt"));
        assert_eq!(file_name("  spaced name  ").as_deref(), Some("spaced name"));
        for none in ["", ".", "..", "a/", "a/..", "a/.", "/", "\u{202e}", "\n"] {
            assert_eq!(file_name(none), None, "{none:?}");
        }
        // A name that starts with a dot is a file a shell or a program reads on its own and the
        // Finder hides (`.zshrc`, `.bash_profile`, `.gitconfig`): the dots are not kept, and a
        // name that is only dots is no name.
        assert_eq!(file_name(".zshrc").as_deref(), Some("zshrc"));
        assert_eq!(file_name("..bash_profile").as_deref(), Some("bash_profile"));
        assert_eq!(file_name("a/.gitconfig").as_deref(), Some("gitconfig"));
        assert_eq!(file_name(" . .ssh").as_deref(), Some("ssh"));
        assert_eq!(file_name("a.b.").as_deref(), Some("a.b."));
        for none in ["...", ". .", "x/.. ", ".\u{202e}."] {
            assert_eq!(file_name(none), None, "{none:?}");
        }
        // Cut to 255 bytes between characters.
        let long = "é".repeat(200);
        let cut = file_name(&long).unwrap();
        assert!(
            cut.len() <= MAX_NAME && cut.chars().all(|c| c == 'é'),
            "{}",
            cut.len()
        );
        assert_eq!(file_name(&"a".repeat(300)).unwrap().len(), MAX_NAME);
    }

    #[test]
    fn an_address_that_goes_with_a_drag_is_one_a_link_may_be() {
        assert!(is_carriable_url("https://example.com/a?b=c"));
        assert!(!is_carriable_url("file:///etc/passwd"));
        assert!(!is_carriable_url("javascript:alert(1)"));
        assert!(!is_carriable_url("https://example.com/\n"));
        assert!(!is_carriable_url(""));
    }
}
