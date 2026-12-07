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

/// How much faster than the machine's the program's time goes while the page waits for it.
const FAST: f64 = 100.0;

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

    /// Waits for the program to say something or end its view, answering the programs it starts
    /// meanwhile: a program that waits for the test's answer does not say anything till it has it.
    /// While the program owes the page an answer, its time goes on at [`FAST`] times the
    /// machine's: a handler that sleeps or has a timeout is answered in a test's time, not in a
    /// minute's.
    fn wait_pumping(&mut self, within: Duration) {
        let deadline = Instant::now() + within;
        loop {
            self.pump();
            if !self.stash.is_empty() || self.program.closed().is_some() {
                return;
            }
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return;
            }
            let slice = left.min(SLICE);
            let began = Instant::now();
            self.program.wait(slice);
            if let (Some(time), true) = (&self.time, self.program.busy()) {
                time.forward(began.elapsed().as_secs_f64() * FAST);
            }
            let said = self.program.said();
            self.stash.extend(said);
        }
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
}
