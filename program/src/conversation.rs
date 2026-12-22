//! `Conversation`: the program's handlers, served in the same process as the view, with no
//! terminal in between.
//!
//! `serve` carries the six messages over a terminal's stream; a conversation hands them to whoever
//! holds it — a host that runs the page in the same process, or the program's own tests — and
//! takes them back. Everything between is `serve`'s, by the same code: each call on a thread of
//! its own or of its lane, the subscriptions and their cleanups, the limit of a message, a panic as
//! the `internal` error of its call, the answers of a view that is gone dropped, and the pace of
//! the reader: what the handlers say waits for it, and a handler that pushes faster than it is read
//! waits as it would for a terminal.
//!
//! ```
//! use pencere::{Conversation, Options, Said};
//! use serde_json::json;
//! use std::time::Duration;
//!
//! let mut conversation = Conversation::new(
//!     Options::new().call("add", |params, _call| {
//!         Ok(json!(params["a"].as_i64().unwrap_or(0) + params["b"].as_i64().unwrap_or(0)))
//!     }),
//! );
//! conversation.send(r#"{"call":{"id":1,"method":"add","params":{"a":2,"b":3}}}"#);
//! let Some(Said::Message(answer)) = conversation.receive(Duration::from_secs(5)) else {
//!     panic!("an answer");
//! };
//! assert_eq!(answer, r#"{"response":{"id":1,"result":5}}"#);
//! ```

use std::collections::VecDeque;
use std::fmt;
use std::io;
use std::process::{Command, ExitStatus};
use std::sync::mpsc::{Receiver, SyncSender, sync_channel};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use crate::control::{self, Bound, OnReturn, Request};
use crate::exchange::{Exchange, Toward, WORK_ROOM, WRITE_ROOM};
use crate::files::{FileError, name_of};
use crate::handlers::{Outbox, Work};
use crate::host::{self, Host};
use crate::status::Spoken;
use crate::{CloseResult, HandOffResult, Options, ReopenResult, Status, Take, View};

/// What the program says to the view in a [`Conversation`], in the order it says it.
#[derive(Debug)]
#[non_exhaustive]
pub enum Said {
    /// A message of the six toward the view — a `response`, a `push` or a `progress` (§9.2) — as
    /// the JSON text a terminal would be given: ASCII, any other character as an escape
    /// (`\u00e9`).
    Message(String),
    /// The program closed its view ([`crate::ViewControl::close`], which was told `Closed`):
    /// what the view had asked is over, and nothing more is heard or said.
    Closed,
    /// The program showed another view in its place ([`crate::ViewControl::reopen`], which was
    /// told `Reopened`): what the old view had asked is over, and what is sent from here on is
    /// the new view's. The kinds of view it brings, when it brings others.
    Reopened(Option<Vec<View>>),
    /// The program lent the terminal to a command ([`crate::ViewControl::hand_off`]), which a
    /// conversation does not run: what the view had asked is over, nothing is heard until the
    /// [`Lent`] says how the command ended (or is dropped), and what is sent from then on is the
    /// view's shown again. A reopening the program asks for meanwhile is that view, as it is for
    /// `serve`: when it brings other kinds of view, they are said ([`Said::Reopened`]) as the view
    /// comes back.
    HandedOff(Lent),
    /// The program attached files to the view (§8.8, [`crate::ViewControl::attach`]), which the
    /// program waits to hear held. Said in the order the program said it, so a file is held before
    /// the message that names it is heard.
    Attached(Attached),
    /// The program let go of the attached files of these names (`sha256:` and the digest): the
    /// holder forgets them.
    Detached(Vec<String>),
    /// The program asks for a piece of a file the person gave the view (§8.9,
    /// [`crate::ViewControl::read`]), which it waits to be given.
    Read(Reading),
    /// The program writes a piece of a file to a place the person chose in the Save panel (§8.10,
    /// [`crate::ViewControl::write`]), and waits to hear it was written. The pieces of a handle come
    /// in order.
    Write(Writing),
    /// The program makes an entry of the folder the person let go on (§8.12,
    /// [`crate::ViewControl::make`]), and waits to hear it was made. The entries of a folder come in
    /// the order the program makes them.
    Make(Making),
    /// The program ends the folder, or gives up a place in it (§8.12, [`crate::ViewControl::finish`]),
    /// and waits to hear what came of it.
    Finish(Finishing),
    /// The program asks for the next page of the entries of a folder the person gave (§8.14,
    /// [`crate::ViewControl::list_folder`]), and waits to be given it.
    List(Listing),
    /// The program opens a file of a folder the person gave (§8.14,
    /// [`crate::ViewControl::open_in_folder`]), and waits to be given its handle.
    OpenFile(OpeningFile),
    /// The program let go of this handle of a file or a folder the person gave (§8.14,
    /// [`crate::ViewControl::forget`]), and of what it opened of it: the holder lets go of them.
    Forgot(String),
}

/// A piece of a file the person gave, which the program asks for in a [`Conversation`] by the file's
/// handle: the holder of the files reads it and says it with [`Reading::bytes`], or says why it
/// cannot with [`Reading::refused`] (`handle`, `range`, `busy`, `gone`, `io`: §8.9). Dropped without
/// either, the program is told that no view holds files ([`FileError::Unsupported`]). The program
/// asks for at most [`crate::MAX_PIECE`] bytes; fewer than it asked for is the end of the file.
#[derive(Debug)]
pub struct Reading {
    handle: String,
    offset: u64,
    length: u64,
    reply: Option<SyncSender<Result<Vec<u8>, FileError>>>,
}

impl Reading {
    /// The handle of the file, which the holder made when the person gave it.
    #[must_use]
    pub fn handle(&self) -> &str {
        &self.handle
    }

    /// Where in the file the piece starts.
    #[must_use]
    pub fn offset(&self) -> u64 {
        self.offset
    }

    /// How many bytes at most, and not 0: the holder says `range` of a 0 or one over
    /// [`crate::MAX_PIECE`].
    #[must_use]
    pub fn length(&self) -> u64 {
        self.length
    }

    /// Says the piece: the program has it.
    pub fn bytes(mut self, bytes: Vec<u8>) {
        self.answer(Ok(bytes));
    }

    /// Says why there is no piece, by the code (§8.9).
    pub fn refused(mut self, code: &str) {
        self.answer(Err(FileError::Refused(code.to_owned())));
    }

    fn answer(&mut self, result: Result<Vec<u8>, FileError>) {
        if let Some(reply) = self.reply.take() {
            let _ = reply.send(result);
        }
    }
}

impl Drop for Reading {
    fn drop(&mut self) {
        self.answer(Err(FileError::Unsupported));
    }
}

/// A piece of a file the program writes to the place the person chose in the Save panel, by its
/// handle: the holder writes it and says so with [`Writing::written`], or says why it cannot with
/// [`Writing::refused`] (`handle`, `order`, `size`, `space`, `io`: §8.10). The last piece has
/// [`Writing::end`]; the holder gives the file the person's name then, and the program waits for
/// that. Dropped without either, the program is told that no view holds files
/// ([`FileError::Unsupported`]).
#[derive(Debug)]
pub struct Writing {
    handle: String,
    offset: u64,
    bytes: Vec<u8>,
    end: bool,
    reply: Option<SyncSender<Result<(), FileError>>>,
}

impl Writing {
    /// The handle of the place, which the holder made when the person chose it.
    #[must_use]
    pub fn handle(&self) -> &str {
        &self.handle
    }

    /// Where in the file the piece goes: where the one before it ended.
    #[must_use]
    pub fn offset(&self) -> u64 {
        self.offset
    }

    /// The piece: at most [`crate::MAX_PIECE`] bytes (the holder says `size` of more).
    #[must_use]
    pub fn bytes(&self) -> &[u8] {
        &self.bytes
    }

    /// The piece is the file's last.
    #[must_use]
    pub fn end(&self) -> bool {
        self.end
    }

    /// Says the piece is written (and, for the last, that the file has the person's name).
    pub fn written(mut self) {
        self.answer(Ok(()));
    }

    /// Says why the piece is not written, by the code (§8.10).
    pub fn refused(mut self, code: &str) {
        self.answer(Err(FileError::Refused(code.to_owned())));
    }

    fn answer(&mut self, result: Result<(), FileError>) {
        if let Some(reply) = self.reply.take() {
            let _ = reply.send(result);
        }
    }
}

impl Drop for Writing {
    fn drop(&mut self) {
        self.answer(Err(FileError::Unsupported));
    }
}

/// What an entry of a folder is ([`Making::kind`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum EntryKind {
    /// A file: the holder says the handle of the place of its bytes ([`Making::made_file`]).
    File,
    /// A folder, empty or not.
    Folder,
    /// A link, to the [`Making::target`] as it is.
    Link,
}

/// An entry of a folder the program makes in a [`Conversation`], by the folder's handle and the
/// path inside it (§8.12): the holder makes it and says so with [`Making::made`], or with
/// [`Making::made_file`] and the handle of the place for the bytes where it is a file, or says why
/// it cannot with [`Making::refused`] (`handle`, `path`, `kind`, `link`, `exists`, `busy`, `space`,
/// `io`). The path is the program's word and the holder holds it to the rule of the specification
/// before it makes anything of it. Dropped without either, the program is told that no view holds
/// files ([`FileError::Unsupported`]).
#[derive(Debug)]
pub struct Making {
    folder: String,
    path: String,
    kind: EntryKind,
    target: Option<String>,
    reply: Option<SyncSender<Result<Option<String>, FileError>>>,
}

impl Making {
    /// The handle of the folder's place, which the holder made when the person let go.
    #[must_use]
    pub fn folder(&self) -> &str {
        &self.folder
    }

    /// Where in the folder the entry is: parts joined with `/`, as the program said it.
    #[must_use]
    pub fn path(&self) -> &str {
        &self.path
    }

    /// What the entry is.
    #[must_use]
    pub fn kind(&self) -> EntryKind {
        self.kind
    }

    /// What a link points at, as the program said it (none for the others).
    #[must_use]
    pub fn target(&self) -> Option<&str> {
        self.target.as_deref()
    }

    /// Says a folder or a link is made.
    pub fn made(mut self) {
        self.answer(Ok(None));
    }

    /// Says a file is made, and the program writes its bytes by `handle` as to any place to write.
    pub fn made_file(mut self, handle: &str) {
        self.answer(Ok(Some(handle.to_owned())));
    }

    /// Says why nothing is made, by the code (§8.12).
    pub fn refused(mut self, code: &str) {
        self.answer(Err(FileError::Refused(code.to_owned())));
    }

    fn answer(&mut self, result: Result<Option<String>, FileError>) {
        if let Some(reply) = self.reply.take() {
            let _ = reply.send(result);
        }
    }
}

impl Drop for Making {
    fn drop(&mut self) {
        self.answer(Err(FileError::Unsupported));
    }
}

/// The end of a folder the program writes in a [`Conversation`], or a place it gives up (§8.12): the
/// holder gives the folder its name and says so with [`Finishing::done`], or says why it did not
/// with [`Finishing::refused`] (`handle`, `busy`, `space`, `io`, `cancelled`). With
/// [`Finishing::cancel`] it is the place of the handle that is given up, a folder's or one of its
/// files'. Dropped without either, the program is told that no view holds files
/// ([`FileError::Unsupported`]).
#[derive(Debug)]
pub struct Finishing {
    handle: String,
    cancel: bool,
    left: Vec<(String, String)>,
    reply: Option<SyncSender<Result<(), FileError>>>,
}

impl Finishing {
    /// What of the folder the program could not send, each by its path and the word that says why
    /// (`unreadable`, `special`, `name` or a code of the terminal's): for a holder that tells whoever
    /// takes the folder (§8.12).
    #[must_use]
    pub fn left_out(&self) -> &[(String, String)] {
        &self.left
    }

    /// The handle of the folder's place, or of the place of one of its files.
    #[must_use]
    pub fn handle(&self) -> &str {
        &self.handle
    }

    /// The program gives the place up: nothing of it is kept.
    #[must_use]
    pub fn cancel(&self) -> bool {
        self.cancel
    }

    /// Says the folder has its name.
    pub fn done(mut self) {
        self.answer(Ok(()));
    }

    /// Says why the folder did not get its name, or that a place was given up (`cancelled`), by the
    /// code (§8.12).
    pub fn refused(mut self, code: &str) {
        self.answer(Err(FileError::Refused(code.to_owned())));
    }

    fn answer(&mut self, result: Result<(), FileError>) {
        if let Some(reply) = self.reply.take() {
            let _ = reply.send(result);
        }
    }
}

impl Drop for Finishing {
    fn drop(&mut self) {
        self.answer(Err(FileError::Unsupported));
    }
}

/// A page of the entries of a folder the person gave, which the program asks for in a
/// [`Conversation`] (§8.14): the holder says it with [`Listing::page`], or says why there is none
/// with [`Listing::refused`] (`handle`, `busy`, `gone`, `io`). Dropped without either, the program is
/// told that no view holds files ([`FileError::Unsupported`]).
#[derive(Debug)]
pub struct Listing {
    folder: String,
    reply: Option<SyncSender<Result<crate::payload::Page, FileError>>>,
}

impl Listing {
    /// The handle of the folder, which the holder made when the person gave it.
    #[must_use]
    pub fn folder(&self) -> &str {
        &self.folder
    }

    /// Says the next entries: each a path, what it is, the bytes of a file where they are known and a
    /// link's target; `end` when there are no more, and `left_out`, with the last page, what the
    /// folder has that did not come, each by its path and the word that says why.
    pub fn page(
        mut self,
        entries: &[(&str, EntryKind, Option<u64>, Option<&str>)],
        end: bool,
        left_out: &[(&str, &str)],
    ) {
        let entries = entries
            .iter()
            .map(|(path, kind, size, target)| pencere_wire::message::Listed {
                path: (*path).to_owned(),
                kind: match kind {
                    EntryKind::File => "file",
                    EntryKind::Link => "link",
                    _ => "folder",
                }
                .to_owned(),
                size: *size,
                target: target.map(str::to_owned),
            })
            .collect();
        let left = left_out
            .iter()
            .map(|(path, reason)| pencere_wire::message::Left {
                path: (*path).to_owned(),
                reason: (*reason).to_owned(),
            })
            .collect();
        self.answer(Ok(crate::payload::Page { entries, end, left }));
    }

    /// Says why there is no page, by the code (§8.14).
    pub fn refused(mut self, code: &str) {
        self.answer(Err(FileError::Refused(code.to_owned())));
    }

    fn answer(&mut self, result: Result<crate::payload::Page, FileError>) {
        if let Some(reply) = self.reply.take() {
            let _ = reply.send(result);
        }
    }
}

impl Drop for Listing {
    fn drop(&mut self) {
        self.answer(Err(FileError::Unsupported));
    }
}

/// A file of a folder the person gave, which the program opens in a [`Conversation`] by the folder's
/// handle and the path inside it (§8.14): the holder says the handle the file is read by with
/// [`OpeningFile::opened`], or why it cannot with [`OpeningFile::refused`] (`handle`, `path`, `link`,
/// `kind`, `gone`, `busy`, `io`). Dropped without either, the program is told that no view holds
/// files ([`FileError::Unsupported`]).
#[derive(Debug)]
pub struct OpeningFile {
    folder: String,
    path: String,
    reply: Option<SyncSender<crate::control::OpenedFile>>,
}

impl OpeningFile {
    /// The handle of the folder.
    #[must_use]
    pub fn folder(&self) -> &str {
        &self.folder
    }

    /// Where in the folder the file is: parts joined with `/`, as the program said it. The holder
    /// holds it to the rule of the specification before it opens anything.
    #[must_use]
    pub fn path(&self) -> &str {
        &self.path
    }

    /// Says the file is open: the program reads it by `handle`, and `size` is its length where the
    /// holder knows it.
    pub fn opened(mut self, handle: &str, size: Option<u64>) {
        self.answer(Ok((handle.to_owned(), size)));
    }

    /// Says why the file is not open, by the code (§8.14).
    pub fn refused(mut self, code: &str) {
        self.answer(Err(FileError::Refused(code.to_owned())));
    }

    fn answer(&mut self, result: crate::control::OpenedFile) {
        if let Some(reply) = self.reply.take() {
            let _ = reply.send(result);
        }
    }
}

impl Drop for OpeningFile {
    fn drop(&mut self) {
        self.answer(Err(FileError::Unsupported));
    }
}

/// The files the program attached to the view in a [`Conversation`], each by the name the view draws
/// it by (`sha256:` and its digest), and the way to say whether they are held. A conversation holds
/// no files: whoever draws the page does, as a terminal does; and says so, within the limits
/// of §8.8 ([`crate::MAX_ATTACHED_FILES`], [`crate::MAX_ATTACHED_FILE`] and
/// [`crate::MAX_ATTACHED_TOTAL`]), with [`Attached::held`], or [`Attached::refused`] with the
/// code (`limit`). Dropped without either, the program is told that no view holds files
/// ([`FileError::Unsupported`]).
#[derive(Debug)]
pub struct Attached {
    files: Vec<(String, Arc<[u8]>)>,
    reply: Option<SyncSender<Result<(), FileError>>>,
}

impl Attached {
    /// The files: the name of each and its bytes.
    #[must_use]
    pub fn files(&self) -> &[(String, Arc<[u8]>)] {
        &self.files
    }

    /// Says the files are held: the program's attach returns, and the view may draw them.
    pub fn held(mut self) {
        self.answer(Ok(()));
    }

    /// Says the files are not held, by the code of the refusal (`limit` when they are more than
    /// the view may have).
    pub fn refused(mut self, code: &str) {
        self.answer(Err(FileError::Refused(code.to_owned())));
    }

    fn answer(&mut self, result: Result<(), FileError>) {
        if let Some(reply) = self.reply.take() {
            let _ = reply.send(result);
        }
    }
}

impl Drop for Attached {
    fn drop(&mut self) {
        self.answer(Err(FileError::Unsupported));
    }
}

/// The terminal a program lent to a command in a [`Conversation`], where no command runs: the
/// command, and the way to say how it ended. Dropped without [`Lent::returned`], the program's
/// hand-off is told the command could not be started (`ErrorKind::Unsupported`).
#[derive(Debug)]
pub struct Lent {
    command: Box<Command>,
    /// How the command ended, for the conversation to tell the program.
    loan: Loan,
    told: bool,
}

/// How a command a conversation did not run ended, once the holder of its [`Lent`] has said.
type Loan = Arc<Mutex<Option<io::Result<ExitStatus>>>>;

impl Lent {
    /// The command the program asked to run.
    #[must_use]
    pub fn command(&self) -> &Command {
        &self.command
    }

    /// Says the command ended with `status`: the program's hand-off is told so, as when a
    /// terminal takes the open of the view shown again, and the view is heard again.
    pub fn returned(mut self, status: ExitStatus) {
        self.finish(Ok(status));
    }

    /// The command, for the holder that runs it ([`crate::Tty::lend`]); what is left is a command
    /// that does nothing, which [`Lent::command`] would then show.
    pub(crate) fn take_command(&mut self) -> Command {
        std::mem::replace(&mut *self.command, Command::new("true"))
    }

    /// Says how the command ended, or why it could not be run.
    pub(crate) fn ended(mut self, status: io::Result<ExitStatus>) {
        self.finish(status);
    }

    fn finish(&mut self, status: io::Result<ExitStatus>) {
        if !self.told {
            self.told = true;
            *self.loan.lock().unwrap_or_else(PoisonError::into_inner) = Some(status);
        }
    }
}

impl Drop for Lent {
    fn drop(&mut self) {
        self.finish(Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "a conversation runs no command",
        )));
    }
}

/// A program's handlers served in the same process as its view: [`Conversation::send`] gives them
/// what the view says, and [`Conversation::receive`] what the program says back. Made from the
/// same [`Options`] as `serve` — its calls, lanes, topics and control; its views, terminal,
/// fallback and times are a terminal's and are not used — and served by the same code.
///
/// What the handlers say waits until it is received: a conversation is driven by its reader, and
/// the requests of the program's [`crate::ViewControl`] are answered as they are received, as
/// [`Said::Closed`], [`Said::Reopened`] and [`Said::HandedOff`]. Dropping it ends what the view
/// had asked: calls are cancelled and subscriptions end.
pub struct Conversation {
    options: Options,
    exchange: Exchange,
    work: Receiver<Work>,
    /// What the program has said and was not received yet.
    said: VecDeque<Said>,
    /// The bytes of the messages among it.
    waiting: usize,
    /// The view is up: the program has not closed it.
    open: bool,
    /// The hand-off under way, while there is one.
    lent: Option<Lending>,
    /// The program's control is the conversation's until the view is closed, as it is `serve`'s
    /// until `serve` ends.
    bound: Option<Bound>,
    /// The host the terminal's `welcome` named last (§5.2).
    host: Option<Host>,
    /// What the program and its page say of themselves (§7.3).
    spoken: Spoken,
}

impl fmt::Debug for Conversation {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Conversation")
            .field("options", &self.options)
            .field("open", &self.open)
            .field("waiting", &self.said.len())
            .finish_non_exhaustive()
    }
}

/// A hand-off under way in a conversation: the program waits for the holder of the [`Lent`].
struct Lending {
    loan: Loan,
    reply: SyncSender<HandOffResult>,
    /// The reopenings asked meanwhile, answered as the view comes back.
    reopens: Vec<SyncSender<ReopenResult>>,
    /// The kinds of view the last of them brings.
    views: Option<Vec<View>>,
    /// What the program does with how the command ended, before the view is up again.
    then: Option<OnReturn>,
}

/// The conversation's queue, toward the view: a message of the six goes only while a view is up.
struct Queue<'q> {
    said: &'q mut VecDeque<Said>,
    waiting: &'q mut usize,
    up: bool,
}

impl Toward for Queue<'_> {
    fn tell(&mut self, payload: &str) -> bool {
        if !self.up {
            return false;
        }
        *self.waiting += payload.len();
        self.said.push_back(Said::Message(payload.to_owned()));
        true
    }
}

impl Conversation {
    /// A conversation with the handlers of `options`, and a view that is up.
    #[must_use]
    pub fn new(options: Options) -> Self {
        Self::with_pipe(options, None)
    }

    /// A conversation as [`Conversation::new`] makes it, whose handlers use `waker` when they have
    /// something to be received: a reader that waits on what the waker wakes (a [`crate::Tty`]'s
    /// wait) is told, and need not look for it.
    #[must_use]
    pub fn waking(options: Options, waker: &crate::Waker) -> Self {
        Self::with_pipe(options, Some(Arc::clone(&waker.0)))
    }

    fn with_pipe(options: Options, pipe: Option<Arc<crate::terminal::Pipe>>) -> Self {
        let (sender, work) = sync_channel(WORK_ROOM);
        let outbox = Outbox::new(sender, pipe);
        let spoken = options
            .control
            .as_ref()
            .map(|control| control.spoken.clone())
            .unwrap_or_default();
        let bound = options
            .control
            .as_ref()
            .map(|control| control.bind(outbox.clone()));
        Self {
            exchange: Exchange::new(outbox, spoken.clone()),
            spoken,
            options,
            work,
            said: VecDeque::new(),
            waiting: 0,
            open: true,
            lent: None,
            bound,
            host: None,
        }
    }

    /// The title the program's terminal would have been told (`OSC 2`, specification §7.3), by
    /// [`crate::ViewControl::title`] or the page's `pencere.title`; none where neither said one.
    /// A conversation has no terminal: whoever stands for one reads what it would be told.
    #[must_use]
    pub fn title(&self) -> Option<String> {
        self.spoken
            .read(|words| words.title(self.options.program.as_deref()))
    }

    /// What the program's terminal would hold for the work `id` (empty: the program's own), as
    /// [`crate::ViewControl::status`] or the page's `pencere.status` said it last.
    #[must_use]
    pub fn status(&self, id: &str) -> Option<Status> {
        self.spoken.read(|words| words.status(id))
    }

    /// The terminal's `welcome` names `host` (specification §5.2, §10.7; `None`: it names none):
    /// the program is told as `serve` tells it, by [`Options::on_host`] when it is another host
    /// than the one the last `welcome` named, and its [`crate::ViewControl`] has it. Whoever plays
    /// the terminal says it before the view is used, and again for a restart that names another.
    pub fn welcome(&mut self, host: Option<Host>) {
        // A view that was closed has let go of its control, which tells nothing more.
        if self.options.control.is_some() && self.bound.is_none() {
            return;
        }
        host::tell(&self.options, &mut self.host, host);
    }

    /// The view says `message`: the JSON text of a `call`, a `subscribe` or a `cancel` (§9.2),
    /// read as `serve` reads what a view sends. Whether it was one the program heard: what is not
    /// one of the three, is over the size or the depth of a message, or comes while there is no
    /// view (it was closed, or the terminal is lent) is left.
    pub fn send(&mut self, message: &str) -> bool {
        self.settle_lent();
        if !self.up() {
            return false;
        }
        let mut queue = Queue {
            said: &mut self.said,
            waiting: &mut self.waiting,
            up: true,
        };
        self.exchange.on_message(&self.options, message, &mut queue)
    }

    /// The terminal hands the program `take` (specification §10.9), as it would write a `take`:
    /// pushed to the view's subscriptions of [`TAKE_TOPIC`](crate::TAKE_TOPIC). Whether the program
    /// heard it: one of a kind it did not say it takes ([`Options::takes`]), one the wire would not
    /// carry ([`Take::is_valid`]), and one that comes while there is no view (it was closed, or the
    /// terminal is lent), is left.
    pub fn hand_over(&mut self, take: &Take) -> bool {
        self.settle_lent();
        if !self.up() || !take.is_valid() || !self.options.takes.contains(&take.kind()) {
            return false;
        }
        let mut queue = Queue {
            said: &mut self.said,
            waiting: &mut self.waiting,
            up: true,
        };
        self.exchange.on_take(take, &mut queue);
        true
    }

    /// The terminal starts the view again while the program runs on (specification §10.7), which the
    /// program did not ask for: the view that was up is over, with what it had asked (its calls are
    /// cancelled, its subscriptions end, and what the handlers still say of them is told to no one),
    /// and the next view is the program's to show anew, which asks for what the page left
    /// (`pencere.kept`, §9.2): that stays. Whether there was a view up to start again: not when the
    /// program closed it or lent the terminal.
    pub fn restart(&mut self) -> bool {
        self.start_again(false)
    }

    /// The page failed and the program shows it again from the start (specification §9.8): the view
    /// that was up is over as [`Conversation::restart`] has it, and the `pencere.kept` of the next
    /// view says `failed`, and no view after that.
    pub fn restart_after_failure(&mut self) -> bool {
        self.start_again(true)
    }

    fn start_again(&mut self, after_failure: bool) -> bool {
        self.settle_lent();
        // What the program asked of its view since the last look is first: a closing, a lending or a
        // showing anew is done before the terminal starts anything again, with no regard for how
        // much the reader has kept up with (that is for what the handlers push). The channel holds no
        // more than [`WORK_ROOM`], so this ends where a handler that pushes without end would not.
        for _ in 0..WORK_ROOM {
            let Ok(work) = self.work.try_recv() else {
                break;
            };
            self.on_work(work);
        }
        if !self.up() {
            return false;
        }
        // What the program said to the view that is gone is not the next one's, which numbers its
        // requests from 1 again, and has no files and no showing anew of the old one's. A file that
        // was to be held, read or written is told no view holds files, as a view that is over does.
        self.said.retain(|said| {
            !matches!(
                said,
                Said::Message(_)
                    | Said::Reopened(_)
                    | Said::Attached(_)
                    | Said::Read(_)
                    | Said::Write(_)
            )
        });
        self.waiting = 0;
        self.exchange.end_view();
        if after_failure {
            self.exchange.shown_again_after_failure();
        }
        true
    }

    /// What the program says next, if it has said something; does not wait.
    pub fn try_receive(&mut self) -> Option<Said> {
        self.next(None)
    }

    /// What the program says next, waiting up to `within` for it to say something.
    pub fn receive(&mut self, within: Duration) -> Option<Said> {
        self.next(Some(Instant::now() + within))
    }

    /// A view is up: the program has not closed it, and has not lent the terminal, or the
    /// command it lent it to has ended.
    fn up(&self) -> bool {
        self.open && self.lent.is_none()
    }

    /// A hand-off whose `Lent` has said how the command ended is over: the program is told, and the
    /// view is up again (with the kinds a reopening brought meanwhile, said as it comes back).
    fn settle_lent(&mut self) {
        let ended = self.lent.as_ref().and_then(|lending| {
            lending
                .loan
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .take()
        });
        let Some(status) = ended else {
            return;
        };
        let Some(lending) = self.lent.take() else {
            return;
        };
        // Before the view is up again: what the view says next finds what the program kept.
        control::tell_then(lending.then, &status);
        for reopen in lending.reopens {
            let _ = reopen.send(ReopenResult::Reopened);
        }
        if lending.views.is_some() {
            self.said.push_back(Said::Reopened(lending.views));
        }
        let _ = lending.reply.send(HandOffResult::Returned(status));
    }

    fn next(&mut self, until: Option<Instant>) -> Option<Said> {
        loop {
            self.settle_lent();
            self.take_work();
            if let Some(said) = self.said.pop_front() {
                if let Said::Message(text) = &said {
                    self.waiting = self.waiting.saturating_sub(text.len());
                }
                return Some(said);
            }
            let left = until?.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return None;
            }
            match self.work.recv_timeout(left) {
                Ok(work) => self.on_work(work),
                Err(_) => return None,
            }
        }
    }

    /// Takes what the handlers handed over, as long as the reader is keeping up.
    fn take_work(&mut self) {
        while self.waiting < WRITE_ROOM {
            let Ok(work) = self.work.try_recv() else {
                return;
            };
            self.on_work(work);
        }
    }

    fn on_work(&mut self, work: Work) {
        match work {
            Work::Control(request) => self.on_control(request),
            // No command runs in a conversation.
            Work::Returned(_) => {}
            // Nothing is written to a terminal: what stands is read ([`Conversation::title`]).
            Work::Said => self.spoken.listen(),
            work => {
                let up = self.up();
                let mut queue = Queue {
                    said: &mut self.said,
                    waiting: &mut self.waiting,
                    up,
                };
                self.exchange.on_work(work, &mut queue);
            }
        }
    }

    /// The program asks to close its view, to show another, or to lend the terminal: done at
    /// once, as by a terminal that lists `dismiss` and answers at once, and said.
    fn on_control(&mut self, request: Request) {
        self.settle_lent();
        match request {
            // While the terminal is lent, a reopening is the view that comes back.
            Request::Reopen { views, reply } if self.open && self.lent.is_some() => {
                if let Some(lending) = &mut self.lent {
                    if views.is_some() {
                        lending.views = views;
                    }
                    lending.reopens.push(reply);
                }
            }
            Request::Reopen { reply, .. } if !self.up() => {
                let _ = reply.send(ReopenResult::Unavailable);
            }
            // The files go to whoever draws the page, in the order the program said them: it holds
            // them or does not. A view that is not up has none.
            Request::Attach { files, reply } if self.up() => {
                let files = files
                    .into_iter()
                    .map(|(digest, bytes)| (name_of(&digest), bytes))
                    .collect();
                self.said.push_back(Said::Attached(Attached {
                    files,
                    reply: Some(reply),
                }));
            }
            // The person's files are the holder's too: it made the handles, and reads and writes
            // what they name. A view that is not up has none.
            Request::Read {
                handle,
                offset,
                length,
                reply,
            } if self.up() => {
                self.said.push_back(Said::Read(Reading {
                    handle,
                    offset,
                    length,
                    reply: Some(reply),
                }));
            }
            Request::Write {
                handle,
                offset,
                bytes,
                end,
                reply,
            } if self.up() => {
                self.said.push_back(Said::Write(Writing {
                    handle,
                    offset,
                    bytes,
                    end,
                    reply: Some(reply),
                }));
            }
            Request::Make {
                folder,
                path,
                kind,
                target,
                reply,
            } if self.up() => {
                self.said.push_back(Said::Make(Making {
                    folder,
                    path,
                    kind: match kind {
                        "file" => EntryKind::File,
                        "link" => EntryKind::Link,
                        _ => EntryKind::Folder,
                    },
                    target,
                    reply: Some(reply),
                }));
            }
            Request::Finish {
                handle,
                cancel,
                left,
                reply,
            } if self.up() => {
                self.said.push_back(Said::Finish(Finishing {
                    handle,
                    cancel,
                    left: left
                        .into_iter()
                        .map(|left| (left.path, left.reason))
                        .collect(),
                    reply: Some(reply),
                }));
            }
            Request::List { folder, reply } if self.up() => {
                self.said.push_back(Said::List(Listing {
                    folder,
                    reply: Some(reply),
                }));
            }
            Request::OpenFile {
                folder,
                path,
                reply,
            } if self.up() => {
                self.said.push_back(Said::OpenFile(OpeningFile {
                    folder,
                    path,
                    reply: Some(reply),
                }));
            }
            Request::Forget { handle } if self.up() => {
                self.said.push_back(Said::Forgot(handle));
            }
            Request::Forget { .. } => {}
            Request::List { reply, .. } => {
                let _ = reply.send(Err(FileError::Unsupported));
            }
            Request::OpenFile { reply, .. } => {
                let _ = reply.send(Err(FileError::Unsupported));
            }
            // With no view up the program has no files to read or write.
            Request::Attach { reply, .. } | Request::Write { reply, .. } => {
                let _ = reply.send(Err(FileError::Unsupported));
            }
            Request::Make { reply, .. } => {
                let _ = reply.send(Err(FileError::Unsupported));
            }
            Request::Finish { reply, .. } => {
                let _ = reply.send(Err(FileError::Unsupported));
            }
            Request::Lend { reply, .. } => {
                let _ = reply.send(Err(FileError::Unsupported));
            }
            Request::Read { reply, .. } => {
                let _ = reply.send(Err(FileError::Unsupported));
            }
            Request::StageOffer { reply } => {
                let _ = reply.send(Err(FileError::Unsupported));
            }
            // Nothing is asked of a folder that nobody offered.
            Request::Stage { .. } | Request::Fetch { .. } | Request::Unstage { .. } => {}
            Request::Detach { digests } => {
                if self.open && !digests.is_empty() {
                    let names = digests.iter().map(name_of).collect();
                    self.said.push_back(Said::Detached(names));
                }
            }
            Request::Reopen { views, reply } => {
                self.exchange.end_view();
                let _ = reply.send(ReopenResult::Reopened);
                self.said.push_back(Said::Reopened(views));
            }
            Request::Close { reply } if !self.up() => {
                let _ = reply.send(CloseResult::Unavailable);
            }
            Request::Close { reply } => {
                self.exchange.end_view();
                self.open = false;
                self.bound = None;
                let _ = reply.send(CloseResult::Closed);
                self.said.push_back(Said::Closed);
            }
            Request::HandOff { reply, .. } if !self.up() => {
                let _ = reply.send(if self.open {
                    HandOffResult::Busy
                } else {
                    HandOffResult::Unavailable
                });
            }
            Request::HandOff {
                command,
                reply,
                then,
            } => {
                self.exchange.end_view();
                let loan: Loan = Arc::new(Mutex::new(None));
                self.lent = Some(Lending {
                    loan: Arc::clone(&loan),
                    reply,
                    reopens: Vec::new(),
                    views: None,
                    then,
                });
                self.said.push_back(Said::HandedOff(Lent {
                    command: Box::new(command),
                    loan,
                    told: false,
                }));
            }
        }
    }
}
