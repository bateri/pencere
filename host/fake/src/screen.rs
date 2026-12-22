//! What a terminal's parser notices in a program's output besides the frames
//! of this protocol: what the host needs in step with the stream.
//!
//! * `CSI c` (primary device attributes) is a question the terminal answers,
//!   and the answer must come after what the stream before it made the host
//!   write (the `welcome` goes before the reply, specification §5.2);
//! * `CSI ? 1049 h` and `l` switch the alternate screen, which an `open` must
//!   be made from (specification §6.5);
//! * what the program says of itself (specification §7.3): `OSC 2`, the title,
//!   saved with `CSI 22;2t` and given back with `CSI 23;2t`, and `OSC 7501`, its
//!   status.
//!
//! Frames are APC strings of printable ASCII between `ESC _` and `ESC \`, so
//! nothing inside one can look like a CSI or an OSC sequence.

const ESC: u8 = 0x1b;
const BEL: u8 = 0x07;

/// What the scanner found at the byte it was just given.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Seen {
    /// `CSI c` or `CSI 0 c`: a reply is due.
    Query,
    /// `CSI ? 1049 h` (true) or `l` (false).
    Alternate(bool),
    /// What the program says of itself.
    Told(Told),
}

/// What a program says of itself to its terminal.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Told {
    /// `CSI 22;2t`: the title is saved.
    TitleSaved,
    /// `CSI 23;2t`: the saved title is given back.
    TitleGivenBack,
    /// `OSC 2`: the title of the pane.
    Title(String),
    /// `OSC 7501`: a report of the program's status, as it wrote it.
    Status(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum State {
    Ground,
    Escape,
    Csi,
    Osc,
    /// An `ESC` inside an `OSC`: its terminator, or the start of another sequence.
    OscEscape,
}

#[derive(Debug)]
pub struct Screen {
    state: State,
    parameters: Vec<u8>,
    command: Vec<u8>,
}

/// Longer than any sequence this reads, so a stream of parameter bytes that
/// never ends cannot make the scanner grow.
const MAX_PARAMETERS: usize = 32;

/// Longer than any `OSC` this reads (a title, a report of the status).
const MAX_COMMAND: usize = 1024;

impl Screen {
    pub fn new() -> Self {
        Self {
            state: State::Ground,
            parameters: Vec::new(),
            command: Vec::new(),
        }
    }

    pub fn advance(&mut self, byte: u8) -> Option<Seen> {
        match self.state {
            State::Ground => {
                if byte == ESC {
                    self.state = State::Escape;
                }
                None
            }
            State::Escape => {
                self.state = match byte {
                    b'[' => {
                        self.parameters.clear();
                        State::Csi
                    }
                    b']' => {
                        self.command.clear();
                        State::Osc
                    }
                    ESC => State::Escape,
                    _ => State::Ground,
                };
                None
            }
            State::Osc => match byte {
                BEL => {
                    self.state = State::Ground;
                    self.commanded()
                }
                ESC => {
                    self.state = State::OscEscape;
                    None
                }
                _ => {
                    // One byte past the limit says the command was too long to be one of these.
                    if self.command.len() <= MAX_COMMAND {
                        self.command.push(byte);
                    }
                    None
                }
            },
            State::OscEscape => {
                if byte == b'\\' {
                    self.state = State::Ground;
                    return self.commanded();
                }
                self.state = State::Escape;
                self.advance(byte)
            }
            State::Csi => match byte {
                // Parameter and intermediate bytes.
                0x20..=0x3f => {
                    if self.parameters.len() < MAX_PARAMETERS {
                        self.parameters.push(byte);
                    }
                    None
                }
                0x40..=0x7e => {
                    self.state = State::Ground;
                    self.finished(byte)
                }
                ESC => {
                    self.state = State::Escape;
                    None
                }
                _ => {
                    self.state = State::Ground;
                    None
                }
            },
        }
    }

    fn finished(&self, last: u8) -> Option<Seen> {
        let parameters = self.parameters.as_slice();
        match last {
            b'c' if parameters.is_empty() || parameters == b"0" => Some(Seen::Query),
            b'h' | b'l' if parameters.first() == Some(&b'?') => parameters
                .get(1..)?
                .split(|&b| b == b';')
                .any(|parameter| parameter == b"1049")
                .then_some(Seen::Alternate(last == b'h')),
            b't' if parameters == b"22;2" => Some(Seen::Told(Told::TitleSaved)),
            b't' if parameters == b"23;2" => Some(Seen::Told(Told::TitleGivenBack)),
            _ => None,
        }
    }

    fn commanded(&self) -> Option<Seen> {
        if self.command.len() > MAX_COMMAND {
            return None;
        }
        let command = String::from_utf8_lossy(&self.command);
        let (number, text) = command.split_once(';')?;
        match number {
            "2" => Some(Seen::Told(Told::Title(text.to_owned()))),
            "7501" => Some(Seen::Told(Told::Status(text.to_owned()))),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn seen(bytes: &[u8]) -> Vec<Seen> {
        let mut screen = Screen::new();
        bytes.iter().filter_map(|&b| screen.advance(b)).collect()
    }

    #[test]
    fn the_device_attributes_query_is_found_with_or_without_a_zero() {
        assert_eq!(seen(b"\x1b[c"), [Seen::Query]);
        assert_eq!(seen(b"\x1b[0c"), [Seen::Query]);
        assert_eq!(seen(b"\x1b[>c"), []);
        assert_eq!(seen(b"\x1b[1c"), []);
    }

    #[test]
    fn the_alternate_screen_is_found_among_other_modes() {
        assert_eq!(seen(b"\x1b[?1049h"), [Seen::Alternate(true)]);
        assert_eq!(seen(b"\x1b[?1049l"), [Seen::Alternate(false)]);
        assert_eq!(seen(b"\x1b[?25;1049h"), [Seen::Alternate(true)]);
        assert_eq!(seen(b"\x1b[?25h\x1b[?47h\x1b[1049h"), []);
    }

    #[test]
    fn a_frame_hides_nothing_and_shows_nothing() {
        let both = b"\x1b_pencere;hello;id=1;{}\x1b\\\x1b[c\x1b[?1049h";
        assert_eq!(seen(both), [Seen::Query, Seen::Alternate(true)]);
    }

    #[test]
    fn a_sequence_cut_anywhere_is_still_found() {
        let text = b"x\x1b[?1049hy\x1b[cz";
        let mut screen = Screen::new();
        let found: Vec<Seen> = text.iter().filter_map(|&b| screen.advance(b)).collect();
        assert_eq!(found, [Seen::Alternate(true), Seen::Query]);
    }

    #[test]
    fn what_the_program_says_of_itself_is_read_with_either_terminator() {
        let said = seen(b"\x1b[22;2t\x1b]2;a \xc2\xb7 b\x1b\\\x1b]7501;state=idle\x07\x1b[23;2t");
        assert_eq!(
            said,
            [
                Seen::Told(Told::TitleSaved),
                Seen::Told(Told::Title("a \u{b7} b".into())),
                Seen::Told(Told::Status("state=idle".into())),
                Seen::Told(Told::TitleGivenBack),
            ]
        );
        assert_eq!(seen(b"\x1b]0;a\x07\x1b]2;cut\x1b[c"), [Seen::Query]);
    }

    #[test]
    fn a_sequence_that_never_ends_costs_nothing() {
        let mut screen = Screen::new();
        screen.advance(ESC);
        screen.advance(b'[');
        for _ in 0..10_000 {
            assert_eq!(screen.advance(b'1'), None);
        }
        assert!(screen.parameters.len() <= MAX_PARAMETERS);
        assert_eq!(screen.advance(b'c'), None);
    }
}
