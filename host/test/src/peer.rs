//! The program of a page under test, of whichever kind: a table of calls the test answers, the
//! app's own program in this process, or a program on a pty.

use std::ops::{Deref, DerefMut};
use std::time::{Duration, Instant};

use pencere_drive::headless::{Calls, InProcess, Peer};
use pencere_fake_host::program::Program;

use crate::program::Time;
use crate::stand_in::Answers;

/// The three programs a test's page may speak to, as one.
pub enum Any {
    /// Stand-in handlers the test wrote, and calls it answers itself.
    Calls(Box<Calls>),
    /// The app's own program, in this process.
    InProcess(Box<Pumped>),
    /// A program on a pty, of any language.
    Program(Box<Program>),
}

impl Any {
    /// Whether the program keeps its own time: what the page says of it is waited for.
    pub fn waits(&self) -> bool {
        !matches!(self, Self::Calls(_))
    }

    pub fn calls(&mut self) -> Option<&mut Calls> {
        match self {
            Self::Calls(calls) => Some(calls.as_mut()),
            _ => None,
        }
    }

    /// Whether the program is one on a pty, whose files the terminal's session handles and a test
    /// does not play.
    pub fn on_pty(&self) -> bool {
        matches!(self, Self::Program(_))
    }

    /// The title the pane has: what the program on a pty set, what a program in this process was
    /// told to set, or what the page said to stand-in handlers.
    pub fn title(&self) -> Option<String> {
        match self {
            Self::Calls(calls) => calls.title().map(str::to_owned),
            Self::InProcess(program) => program.program.title(),
            Self::Program(program) => program.words().title().map(str::to_owned),
        }
    }

    /// What is said to be done for `id`: `{ state, percent, text }`.
    pub fn status(&self, id: &str) -> Option<serde_json::Value> {
        match self {
            Self::Calls(calls) => calls.status(id).cloned(),
            Self::InProcess(program) => program.program.status(id),
            Self::Program(program) => {
                let report = program.words().status(id)?;
                let mut said = serde_json::Map::new();
                said.insert("state".to_owned(), report.state.as_str().into());
                if let Some(percent) = report.percent {
                    said.insert("percent".to_owned(), percent.into());
                }
                if let Some(text) = &report.text {
                    said.insert("text".to_owned(), text.as_str().into());
                }
                Some(said.into())
            }
        }
    }

    pub fn in_process(&mut self) -> Option<&mut InProcess> {
        match self {
            Self::InProcess(program) => Some(&mut program.program),
            _ => None,
        }
    }
}

/// The app's own program, and the questions of the programs it starts that the test answers where
/// it looks at it.
pub struct Pumped {
    pub program: InProcess,
    pub answers: Option<Answers>,
    /// The program's time, which goes on while the test waits for it.
    time: Option<Time>,
    /// What the program said while the test waited in slices, and was not yet asked for.
    stash: Vec<String>,
}

/// How long the test waits for the program before it answers the programs it started again.
const SLICE: Duration = Duration::from_millis(5);

impl Pumped {
    pub fn new(program: InProcess, answers: Option<Answers>, time: Time) -> Self {
        Self {
            program,
            answers,
            time: Some(time),
            stash: Vec::new(),
        }
    }

    fn pump(&self) {
        if let Some(answers) = &self.answers {
            answers.pump();
        }
    }

    /// Says whether the page waits for an answer of the program: the program's loop takes its clock on
    /// then, and only then (see `Clock::answering`).
    fn page_waits(&self, waits: bool) {
        if let Some(time) = &self.time {
            time.page_waits(waits);
        }
    }

    /// Waits for the program to say something or end its view, answering the programs it starts
    /// meanwhile: a program that waits for the test's answer does not say anything till it has it.
    /// While the program owes the page an answer, its clock is taken on to what the answer waits
    /// for, if that is nothing but its timers: a handler that sleeps or has a timeout is answered in
    /// a test's time, not in a minute's.
    fn wait_pumping(&mut self, within: Duration) {
        let deadline = Instant::now() + within;
        loop {
            self.pump();
            if !self.stash.is_empty() || self.program.closed().is_some() {
                break;
            }
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                break;
            }
            let owed = self.program.busy();
            self.page_waits(owed);
            self.program.wait(left.min(SLICE));
            let said = self.program.said();
            self.stash.extend(said);
        }
        self.page_waits(false);
    }
}

impl Deref for Pumped {
    type Target = InProcess;
    fn deref(&self) -> &InProcess {
        &self.program
    }
}

impl DerefMut for Pumped {
    fn deref_mut(&mut self) -> &mut InProcess {
        &mut self.program
    }
}

impl Peer for Any {
    fn opened(&mut self) {
        match self {
            Self::Calls(peer) => peer.opened(),
            Self::InProcess(peer) => peer.opened(),
            Self::Program(peer) => peer.opened(),
        }
    }

    fn heard(&mut self, message: &str) {
        match self {
            Self::Calls(peer) => peer.heard(message),
            Self::InProcess(peer) => peer.heard(message),
            Self::Program(peer) => peer.heard(message),
        }
    }

    fn said(&mut self) -> Vec<String> {
        match self {
            Self::Calls(peer) => peer.said(),
            Self::InProcess(peer) => {
                peer.pump();
                let said = peer.program.said();
                peer.stash.extend(said);
                std::mem::take(&mut peer.stash)
            }
            Self::Program(peer) => peer.said(),
        }
    }

    fn busy(&mut self) -> bool {
        match self {
            Self::Calls(peer) => peer.busy(),
            Self::InProcess(peer) => {
                peer.pump();
                !peer.stash.is_empty() || peer.program.busy()
            }
            Self::Program(peer) => peer.busy(),
        }
    }

    fn wait(&mut self, within: Duration) {
        match self {
            Self::Calls(peer) => peer.wait(within),
            Self::InProcess(peer) => peer.wait_pumping(within),
            Self::Program(peer) => peer.wait(within),
        }
    }

    fn closed(&mut self) -> Option<String> {
        match self {
            Self::Calls(peer) => peer.closed(),
            Self::InProcess(peer) => {
                peer.pump();
                peer.program.closed()
            }
            Self::Program(peer) => peer.closed(),
        }
    }
    fn place(&mut self, handle: &str, target: std::path::PathBuf) {
        match self {
            Self::Calls(peer) => peer.place(handle, target),
            Self::InProcess(peer) => peer.place(handle, target),
            Self::Program(peer) => peer.place(handle, target),
        }
    }

    fn place_folder(&mut self, handle: &str, target: std::path::PathBuf) {
        match self {
            Self::Calls(peer) => peer.place_folder(handle, target),
            Self::InProcess(peer) => peer.place_folder(handle, target),
            Self::Program(peer) => peer.place_folder(handle, target),
        }
    }

    fn give_folder(&mut self, handle: &str, dir: std::path::PathBuf) {
        match self {
            Self::Calls(peer) => peer.give_folder(handle, dir),
            Self::InProcess(peer) => peer.give_folder(handle, dir),
            Self::Program(peer) => peer.give_folder(handle, dir),
        }
    }

    fn displace(&mut self, handle: &str) {
        match self {
            Self::Calls(peer) => peer.displace(handle),
            Self::InProcess(peer) => peer.displace(handle),
            Self::Program(peer) => peer.displace(handle),
        }
    }
}
