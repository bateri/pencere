//! What a program says of the tree it writes into a folder the host made a place of
//! (specification §8.12): the kind of an entry, the path it has inside the folder and the target
//! of a link. This is the rule's one copy, which a host holds a program to and which a program
//! holds the names it finds on its own disk to.
//!
//! A path is **refused, never cleaned**: a host that rewrote a part would put a file under a name
//! the program does not know, and no later message of the program could name it.

use crate::carry;

/// The most bytes a path inside the folder may have, the slashes counted. It is a limit of the
/// wire, not a promise that a system takes the path joined to where the folder is (`PATH_MAX` is
/// 1024 on macOS too): a host makes every entry relative to the folder it holds open, one part at
/// a time.
pub const MAX_PATH: usize = 1024;

/// The most bytes one part of a path may have: a name on the disks a host writes to.
pub const MAX_PART: usize = carry::MAX_NAME;

/// The most bytes the target of a link may have.
pub const MAX_TARGET: usize = 4096;

/// What an entry of a folder is (`kind` of a `make`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Kind {
    /// A file, whose bytes the program sends by the handle the host gives for it.
    File,
    /// A folder, empty or not.
    Folder,
    /// A link, which the host makes with the target the program says and never reads.
    Link,
}

impl Kind {
    /// The name the wire gives it.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::File => "file",
            Self::Folder => "folder",
            Self::Link => "link",
        }
    }

    /// The kind of that name; `None` for a name this version does not know.
    #[must_use]
    pub fn of(name: &str) -> Option<Self> {
        match name {
            "file" => Some(Self::File),
            "folder" => Some(Self::Folder),
            "link" => Some(Self::Link),
            _ => None,
        }
    }
}

/// Whether `part` may be one part of a path inside the folder: at least one byte and at most
/// [`MAX_PART`], not `.` or `..`, and none of a control character, a `/`, a `\` and what makes a
/// name look other than it is (the separators of lines, the byte order mark, the controls of the
/// direction of text: [`carry::is_carriable_name`] holds a name to the same). A dot at the start is
/// a name like any other here (`.git`, `.gitignore`): it is only the folder's own name that loses
/// its dots, where the person did not choose it ([`carry::file_name`]).
#[must_use]
pub fn is_part(part: &str) -> bool {
    !part.is_empty()
        && part.len() <= MAX_PART
        && part != "."
        && part != ".."
        && !part
            .chars()
            .any(|c| c == '/' || c == '\\' || c.is_control() || carry::is_unseen(c))
}

/// The parts of `path`, in order, if it is a path inside the folder: relative (no part is empty, so
/// it neither starts nor ends with a `/` and has no `//`), at most [`MAX_PATH`] bytes, each part
/// one [`is_part`] takes. `None` for any other: nothing is made of it.
#[must_use]
pub fn parts(path: &str) -> Option<Vec<&str>> {
    if path.is_empty() || path.len() > MAX_PATH {
        return None;
    }
    let parts: Vec<&str> = path.split('/').collect();
    parts.iter().all(|part| is_part(part)).then_some(parts)
}

/// Whether `target` may be the target of a link a host makes: at least one byte, at most
/// [`MAX_TARGET`], and no NUL. It is any other text (a link may point at a path that is not there,
/// or outside the folder): the host never reads it, never resolves it and never follows it.
#[must_use]
pub fn is_target(target: &str) -> bool {
    !target.is_empty() && target.len() <= MAX_TARGET && !target.contains('\0')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_path_is_parts_that_are_names() {
        assert_eq!(parts("a").as_deref(), Some(&["a"][..]));
        assert_eq!(
            parts("src/.git/config").as_deref(),
            Some(&["src", ".git", "config"][..])
        );
        assert_eq!(parts(".gitignore").as_deref(), Some(&[".gitignore"][..]));
        assert_eq!(
            parts("日本語/é.txt").as_deref(),
            Some(&["日本語", "é.txt"][..])
        );
        // A space or a dot at either end is a name.
        assert_eq!(parts("a /b. ").as_deref(), Some(&["a ", "b. "][..]));
    }

    #[test]
    fn a_path_that_is_not_one_is_refused_and_never_cleaned() {
        for bad in [
            "",
            "/",
            "/a",
            "a/",
            "a//b",
            ".",
            "..",
            "a/./b",
            "a/../b",
            "../a",
            "a\\b",
            "a\0b",
            "a\nb",
            "a\tb",
            "a\u{7f}b",
            "a\u{85}b",
            "a\u{2028}b",
            "a\u{feff}b",
            "a\u{202e}b",
            "a\u{2066}b",
        ] {
            assert_eq!(parts(bad), None, "{bad:?}");
        }
    }

    #[test]
    fn a_part_has_at_most_255_bytes_and_a_path_at_most_1024() {
        assert!(parts(&"a".repeat(MAX_PART)).is_some());
        assert!(parts(&"a".repeat(MAX_PART + 1)).is_none());
        // Bytes, not characters.
        assert!(parts(&"é".repeat(MAX_PART / 2 + 1)).is_none());
        let long = |parts: usize| vec!["a".repeat(100); parts].join("/");
        assert_eq!(long(10).len(), 1009);
        assert!(parts(&long(10)).is_some());
        assert!(parts(&long(11)).is_none());
        assert!(parts("a/".repeat(MAX_PATH / 2 - 1).trim_end_matches('/')).is_some());
        assert!(parts(&format!("{}a", "a/".repeat(MAX_PATH / 2))).is_none());
    }

    #[test]
    fn a_link_target_is_any_text_without_a_nul() {
        for good in ["a", "../x", "/etc/passwd", "a b", "dangling", "\n", "é"] {
            assert!(is_target(good), "{good:?}");
        }
        for bad in ["", "a\0b"] {
            assert!(!is_target(bad), "{bad:?}");
        }
        assert!(is_target(&"a".repeat(MAX_TARGET)));
        assert!(!is_target(&"a".repeat(MAX_TARGET + 1)));
    }

    #[test]
    fn the_kinds_have_the_names_the_wire_gives_them() {
        for kind in [Kind::File, Kind::Folder, Kind::Link] {
            assert_eq!(Kind::of(kind.name()), Some(kind));
        }
        assert_eq!(Kind::of("pipe"), None);
        assert_eq!(Kind::of("File"), None);
    }
}
