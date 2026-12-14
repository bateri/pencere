//! What ties two views of one terminal (specifications §4.11 and §8.13): whether the programs of
//! two views run on one machine, and the path a program lends of what the person carried from its
//! view to another.
//!
//! The session writes the token of `here` into its `welcome` and reads what the program says it
//! found; deciding that two programs share a machine is the terminal's, with both sessions in hand
//! ([`Session::here_token`], [`Session::here_said`]), and so is passing the path to the view the
//! person carried to. The session asks a program for a path with nothing on the wire but a `lent`
//! to the `lend` ([`Session::grant_lend`], [`Action::Lent`]): the handle it asks for is its own, one
//! use, and what the program says of any other handle is refused. None of it does I/O.

use super::files::{Handle, Saving, Use, hex};
use super::{Action, Phase, Session, ViewId};
use crate::bundle::Store;
use crate::frame::Message;
use crate::message;
use crate::token::Entropy;

use super::files::FileGrant;

/// The most handles of `grant_lend` that wait for the program's `lend` at once: a drag carries at
/// most 64 files (§12.3) and the terminal does not ask for more at a time than a few drags have.
pub const MAX_OPEN_LENDS: usize = 256;

/// The token of the `welcome` that is current, and what the program said of it (§4.11).
#[derive(Debug, Clone)]
pub(super) struct Here {
    token: String,
    said: Option<message::Here>,
}

impl Here {
    pub(super) fn new(entropy: &mut impl Entropy) -> Self {
        Self {
            token: hex(&entropy.token_bytes()),
            said: None,
        }
    }

    pub(super) fn token(&self) -> &str {
        &self.token
    }
}

impl<S: Store, E: Entropy> Session<S, E> {
    /// Sets whether the host tells programs apart by machine with a `here` (§4.11), which it does
    /// not unless told: one that does lists `here` in the `features` of its `welcome`s from now
    /// on, with a token of its own in each.
    pub fn offer_here(&mut self, offer: bool) {
        self.here_offered = offer;
        if !offer {
            self.here = None;
        }
    }

    /// Sets whether the host asks a program for the path of what the person carried from its view
    /// (`lend`, §8.13), which it does not unless told.
    pub fn offer_lend(&mut self, offer: bool) {
        self.lend_offered = offer;
    }

    /// The token the latest `welcome` gave the program for its `here`: another program that found
    /// a pipe of this name is on this program's machine, as its account sees it (§4.11). `None`
    /// when the host does not offer `here`, when no `welcome` has been written, and once the
    /// program has ended: a token is nobody's after that.
    pub fn here_token(&self) -> Option<&str> {
        if self.ended {
            return None;
        }
        self.here.as_ref().map(Here::token)
    }

    /// What the program said in its `here` of the `welcome` that is current: the tokens it found a
    /// pipe of, and whether the folder of §8.11 held up for it. `None` until it has said it.
    pub fn here_said(&self) -> Option<&message::Here> {
        if self.ended {
            return None;
        }
        self.here.as_ref().and_then(|here| here.said.as_ref())
    }

    /// The program's `here`: no answer is written. One that is not well formed, or that comes when
    /// the host offers no `here`, is ignored; the latest well formed one stands.
    pub(super) fn on_here(&mut self, message: &Message) {
        let said = crate::json::from_object::<message::Here>(&message.payload)
            .and_then(message::Here::valid);
        match (&mut self.here, said) {
            (Some(here), Some(said)) => here.said = Some(said),
            _ => self.ignored(),
        }
    }

    /// The person carried a file or folder of this view to another and the terminal wants the path
    /// of it, if the program's machine is the other's: the session makes a handle of it, which the
    /// terminal hands the view in the `lending` event, and by which the program answers with its
    /// `lend`. `view` is [`Session::view_id`] as it was when the drag began, as for
    /// [`Session::grant_dropped`]. `None` when the host does not offer `lend`, when no view that
    /// has files runs it, or when too many are waiting ([`MAX_OPEN_LENDS`]).
    pub fn grant_lend(&mut self, view: ViewId) -> Option<String> {
        if !self.lend_offered || self.view_id() != Some(view) {
            return None;
        }
        let handle = hex(&self.entropy.token_bytes());
        let files = self.files_mut()?;
        let waiting = files
            .handles
            .values()
            .filter(|h| h.usage == Use::Lend)
            .count();
        if waiting >= MAX_OPEN_LENDS {
            return None;
        }
        files.handles.insert(
            handle.clone(),
            Handle {
                usage: Use::Lend,
                saving: Saving::Open {
                    next: 0,
                    written: false,
                },
                parent: None,
                out: 0,
            },
        );
        Some(handle)
    }

    /// The terminal stopped waiting for the `lend` of a handle [`Session::grant_lend`] made (the
    /// drag was over, the other view ended): the handle is nothing, and a `lend` that comes for it
    /// is refused. A handle that was lent already is gone.
    pub fn forget_lend(&mut self, handle: &str) {
        if let Some(files) = self.files_mut()
            && files
                .handles
                .get(handle)
                .is_some_and(|h| h.usage == Use::Lend)
        {
            files.handles.remove(handle);
        }
    }

    /// The person carried a file from another view of the terminal to this one, and the program
    /// of this view reads it by its handle like a file the person gave (§8.9): as
    /// [`Session::grant_file`], but the reads and the pipes of the handle are asked of the terminal
    /// as a carried file's ([`Action::ReadFile::carried`]).
    pub fn grant_carried(&mut self, grant: &FileGrant) -> Option<String> {
        let handle = self.grant_file(grant)?;
        if let Some(handle) = self.files_mut().and_then(|f| f.handles.get_mut(&handle)) {
            handle.usage = Use::Read {
                size: grant.size,
                carried: true,
            };
        }
        Some(handle)
    }

    /// Whether `handle` is a file carried from another view ([`Session::grant_carried`]).
    pub(super) fn carried(&self, handle: &str) -> bool {
        self.files()
            .and_then(|files| files.handles.get(handle))
            .is_some_and(|h| matches!(h.usage, Use::Read { carried: true, .. }))
    }

    /// The program's `lend`: the path and the mark of what the handle stands for. The handle is
    /// used up, whatever the answer; the answer is a `lent`, with a `code` when it is a no: `invalid`
    /// (the words are not the ones a `lend` has) or `handle` (the handle is not one the session asked
    /// a path of, or has been lent or forgotten).
    pub(super) fn on_lend(&mut self, message: &Message) {
        if !self.lend_offered {
            self.ignored();
            return;
        }
        let Some(lend) = crate::json::from_object::<message::Lend>(&message.payload) else {
            self.ignored();
            return;
        };
        let asked = matches!(self.phase, Phase::Live(_))
            && self
                .files()
                .and_then(|files| files.handles.get(&lend.handle))
                .is_some_and(|h| h.usage == Use::Lend);
        if !lend.valid() {
            self.send("lent", Some(message.id), &message::lent(Some("invalid")));
            return;
        }
        if !asked {
            self.send("lent", Some(message.id), &message::lent(Some("handle")));
            return;
        }
        if let Some(files) = self.files_mut() {
            files.handles.remove(&lend.handle);
        }
        self.actions.push(Action::Lent {
            handle: lend.handle,
            path: lend.path,
            mark: lend.mark,
        });
        self.send("lent", Some(message.id), &message::lent(None));
    }
}
