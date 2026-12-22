//! What a name a program wrote may hold where a terminal draws it, or is told it (specification
//! §7.3): the one rule of the host that cleans an `open`'s names and of the library that writes a
//! title and a status.

/// Whether `c` is a format character (Unicode general category Cf): a character
/// that is no mark on the screen but does something to what is next to it, or to
/// nothing at all. The ranges are Unicode 16's, written out because the standard
/// library has no general categories and the crate takes no data table for one.
fn is_format(c: char) -> bool {
    matches!(
        c as u32,
        0x00AD
            | 0x0600..=0x0605
            | 0x061C
            | 0x06DD
            | 0x070F
            | 0x0890..=0x0891
            | 0x08E2
            | 0x180E
            | 0x200B..=0x200F
            | 0x202A..=0x202E
            | 0x2060..=0x2064
            | 0x2066..=0x206F
            | 0xFEFF
            | 0xFFF9..=0xFFFB
            | 0x110BD
            | 0x110CD
            | 0x13430..=0x1343F
            | 0x1BCA0..=0x1BCA3
            | 0x1D173..=0x1D17A
            | 0xE0001
            | 0xE0020..=0xE007F
    )
}

/// Whether `c` stays out of a name the terminal draws: control characters, which
/// let a program type into the terminal or end a line, the line and paragraph
/// separators, and the format characters, which let it show text other than what
/// it wrote (the bidirectional embeddings, overrides and isolates) or make two
/// names that differ look like one (the zero-width space, the word joiner, the
/// byte order mark, the Arabic letter mark, the soft hyphen, the tag characters).
///
/// Four format characters stay, because text needs them:
///
/// - the zero-width joiner U+200D, which makes an emoji sequence one emoji (a
///   person at a laptop) and shapes several scripts, and the zero-width non-joiner
///   U+200C, which Persian, Kurdish and others write inside words;
/// - the left-to-right and right-to-left marks U+200E and U+200F, which a name
///   or title in a right-to-left script needs for the punctuation beside it to
///   land where its author put it. They only settle how neutral characters at the
///   edge of a run are placed, and, unlike the embeddings and overrides, cannot
///   make characters read in another order or hide them.
///
/// These four are as invisible as what is left out, so a program can still give
/// two tools names that differ and look alike: a name is for people to read, and
/// tells two programs apart no better than the program's say-so does. What this
/// closes is the rest of the invisible characters, which have no use in a name.
/// The three flags of England, Scotland and Wales are written with tag characters
/// and lose them, and show as a black flag.
#[must_use]
pub fn is_hostile(c: char) -> bool {
    c.is_control()
        || matches!(c, '\u{2028}' | '\u{2029}')
        || (is_format(c) && !matches!(c, '\u{200c}'..='\u{200f}'))
}
