# Changelog

All notable changes to the `pencere` crate are recorded here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/) and the crate follows
[semantic versioning](https://semver.org/).

## [Unreleased]

### Changed

- **Breaking: views are of `lua` 0.2.** A page asks its terminal by calling functions (`pencere.copy(text)`), not by returning a table: the changes are in the changelog of `pencere-sandbox`.

### Added

- **A page opens a file outside the terminal.** The library answers `pencere.open(target, { outside = true })` for a file or a folder by starting the system's application for it (specification §9.2). Over ssh it starts nothing.
- **`ViewControl::resume_with` and `do_not_resume`**: a terminal that brings programs back after a restart (`OSC 7577`) is told how while the view is up, with the command that started the program unless it names another. The first `serve` takes `OSC7577_TOKEN` out of the environment.
- **`ViewControl::title` and `status`, `Status` and `StatusState`**: the program names what its view shows and says what it is doing, written to the terminal between the frames and taken back on the way out. A page says the same with `pencere.title` and `pencere.status`; `Conversation::title` and `status` read them in a test.
- **`ViewControl::receive_folder`, `list_folder`, `open_in_folder` and `forget`, `FolderPage`, `FolderEntry`, `FolderProgress`, `FolderReceived`, `Said::List`, `Said::OpenFile`, `Said::Forgot` and `Finishing::left_out`**: the program receives the folder the person gave (specification §8.14): it asks the terminal for the entries a page at a time and opens each file by a handle of its own, builds the tree in a hidden folder beside the place it is to have (never beneath a link it made, a path that is not inside the folder refused), and names it in one step; where the page was handed a path and the program has shown it reads the same files, the tree is copied from there instead. A folder is walked from the terminal once (the second `receive_folder` of a handle is refused `handle`: the terminal's listing goes on from where it was), and a name that is taken in the tree or too long to hold beside its part is left out, not written over. `send_folder` tells the terminal what it left out with the last `finish` (`left`).
- **`here`, `ViewControl::lend_file` and `is_lent`**: the program makes the pipe that shows the programs of one machine to each other, says what it found (`here`), says where a file the terminal asked for is (`lend`, with a mark of what is there) and proves, before it moves what another view lent, that the lender is on its machine and what is at the path is what was lent (§4.11 and §8.13). `PENCERE_HERE_DIR` names another folder, which makes another machine.
- **`ViewControl::send_folder`, `make` and `finish`** write a folder into the place of a folder the terminal made, and say what was left out (`FolderSent`, `LeftOut`); `Conversation` hears them as `Said::Make` and `Said::Finish`.

## [0.5.0] - 2026-12-08

### Added

- **`Call::on_cancel`, `Subscription::close` and `Subscription::would_fit`.** A handler hears of a call the view gives up without polling for it, ends a subscription from the program's side (the view is told with the error it is given, as by a topic that cannot be served), and asks whether a value is small enough to be pushed.
- **`Conversation::restart` and `restart_after_failure`.** The terminal starts the view again, or the program shows it again after the page failed. What the page left stays.
- **A page can leave a value with the program for when it starts again.** The library answers `pencere.kept` and `pencere.keep` itself and holds the value for as long as its `serve` runs. A page shown again after it failed is told so.
- **`ask_host`**: asks the controlling terminal which terminal it is and shows nothing, the handshake alone: the `hello` and the fence, the `welcome` read, the terminal given back, no `open` sent. `pencere host` is made of it.
- **`Conversation::welcome`**: plays the terminal's `welcome` naming a host to a program served in the same process, so that `Options::on_host` and `ViewControl::host` are as `serve` makes them.
- **`Host` and `Options::on_host`: which terminal the program runs in (specification §5.2).** The
  terminal names itself in its `welcome`, and `on_host` is called with its `name` and `version` when it
  is first known and when a restart `welcome` names another one; `ViewControl::host()` has the last, and
  `None` when the terminal named none. The name is the product's, for words and for work only that
  terminal does; what a terminal can do is still found in its features.
- **`Options::takes`** (specification §10.9): what the program takes while it runs, an address, a file, a folder. The `open` says so, and the view subscribes to the topic `pencere.take` (`TAKE_TOPIC`): each `Take` the terminal hands the program is pushed to it at once, and up to eight that came before it subscribed are its first values. `Conversation::hand_over` plays the terminal in a test.
- **A program answers the proof of a terminal's own route (specification §4.10).** Asked with a
  `probe`, it opens a listener on `127.0.0.1` that gives the terminal's token to one connection.
- **`Options::screen` may draw the view as pictures.** A screen that returns an error of the kind
  `io::ErrorKind::Unsupported` says the terminal cannot show it: nothing is said, and the fallback
  runs as if the program carried no screen.
- **A conversation passes on the files the program attaches (`Said::Attached`, `Said::Detached`).**
  Whoever draws the page holds them and says so with `Attached::held`, or refuses them with a code
  (`limit`); the program's `attach` waits for that, and a reader that holds no files leaves the answer
  as it was, `FileError::Unsupported`. The limits are `MAX_ATTACHED_FILES`, `MAX_ATTACHED_FILE` and
  `MAX_ATTACHED_TOTAL`.
- **A conversation passes on the reads and writes of the files the person chose
  (`Said::Read`, `Said::Write`).** Whoever holds the files answers them; one nobody answers is
  `FileError::Unsupported`.
- **`Tty::lend`: the terminal lent to a command from a screen the program draws itself.** Given the
  program's `Lent` (what `Said::HandedOff` carries) and the bytes that switch the screen's modes on, it
  writes the modes back, leaves the alternate screen, gives the terminal back as it was found, runs
  the command as its foreground job and waits for it, takes the terminal again and enters the screen
  again. The program's hand-off is told how the command ended, or why it could not be run.
- **A program may draw its own view where no terminal hosts it: `Options::screen`.** It is given the
  program's options (without the fallback and the screen) and the terminal as a `Tty`, taken for a
  screen the program draws on itself, and returns how the view closed. `serve` runs it where the
  views are not hosted (every reason for the fallback but that there is no terminal, or that a signal
  ended the wait) and returns its `Closed`; where it fails the terminal is given back and the
  fallback runs as before. `PENCERE_TUI` (`SCREEN_VARIABLE`) is `1` to draw it with no terminal
  asked first, `0` never, and anything else (or none) where none hosts the view. A program with no
  `Options::screen` is served as before.
- **`Tty`, the terminal taken for such a screen:** its size (`TIOCGWINSZ`, and `SIGWINCH` through
  `take_resize`), the alternate screen with the modes the screen asks to switch on and the ones that
  put them back (written when the terminal is given back, at the end, on a signal or in a panic), a wait
  on the terminal, a `Waker` and signals, and writes that end where a signal does. The line
  discipline's own keys are off (flow control, suspend, quit, the next character taken literally), so
  that ⌃S, ⌃Z, ⌃\ and ⌃V are keys; ⌃C is the interrupt still (`ISIG` is on).
- **`Conversation::waking`:** a conversation whose handlers use a `Waker` when they have something to
  be received, so that a reader that waits on the terminal need not look for it.
- **`View::kind`, `View::versions`, `View::bundle(version)` and `Bundle::get(path)`:** what a host
  that shows the view itself reads of a view and its files. `Options::views` lists the views.
- **`in_multiplexer()` says whether the program runs inside tmux or screen.** Where it does and draws
  its own screen, the program does not offer itself to a host that is not there: the offer would be the
  pane's title.
- **A `TMUX` or `STY` that another program left behind does not keep the program from asking for a
  host.** `in_multiplexer()` is true by the terminal's name (`TERM`) or `TERM_PROGRAM=tmux`; where only
  `TMUX` or `STY` is set, the program asks the terminal what it is (`CSI > c`) before it offers itself,
  and tmux and screen answer for themselves.

### Fixed

- **A view that failed twice with the computer asleep between is shown again.** The minute in which a second failure ends `serve` is counted by the time of day, which goes on while the computer sleeps; it was counted by a clock that stops then, so two failures a quarter of an hour apart with the lid closed were a second failure in the same minute.

## [0.4.1] - 2026-11-05

Released with the other crates; no change of its own.

## [0.4.0] - 2026-11-03

### Changed

- **The kinds are `0.1`.** `Kind::Web` is offered at `0.1` (`WEB_VERSION`), and a Lua app's page at
  `lua` `0.1`. While the specification is a draft the versions of `lua` and `web` are `0.x`: a
  change an existing view can notice moves the minor number (`0.2` after `0.1`), an addition does
  not, and a host opens one version. A program whose version the host does not open is not opened,
  and says so in a sentence that names both sides. The sentence a program says then ends with
  `update the older of the two`. **Breaking:** a view has files beside its bundle by its kind
  (`lua`), not by a version number.

- **A view that fails is shown again, not the end of `serve`.** The terminal's `closed`
  with `reason` `error` and `code` `view` (a page that trapped, went over a limit or made an error)
  no longer ends the program: `serve` forgets the view and asks for it again, silently and with the
  terminal still the program's, so that the page starts from the beginning and asks the program for
  where it was. It does so once in `Options::retry_window` (a minute by default); a second failure
  inside it, and a terminal that does not answer, refuses the view or opens none of the program's
  kinds, end `serve` as before, with the failure the view fell with (`EndedBy::Error`). An error
  with another `code`, and a failure while a reopening, a closing or a hand-off is under way, are as
  they were. A Lua app, which runs on this library, gets it with no change.

- **`pencere::serve` offers a Lua app at `lua` `0.1` alone.** The kit has one version of the page
  API while the specification is a draft.

### Added

- **What a page prints reaches the program's log.** A Lua page's `print` and `warn` are the call
  `pencere.log` (specification §9.2), which the library answers itself: `Options::log` takes each
  line with its `LogLevel` and its text, and with no sink the lines are left out and the page is
  answered all the same. The text is the page's and read as untrusted: each control character in it
  but a tab and a line break reaches the sink written as `\xNN` (`\x1b` for `ESC`). `serve` and a
  `Conversation` serve the call alike, with the `RESERVED_PREFIX` (`pencere.`) of the names that are
  the protocol's.
- `serve` refuses a program that gives a method or a topic a name that begins with `pencere.`
  (`Error::Options`): the names are the protocol's (specification §9.2), and a `Conversation` never
  asks a handler for one.
- `Options::retry_window`: how long a view that fell is left alone before it is shown again.
- An app's page of the kit (`pencere::app!`, `App::views`) is offered at `lua` 0.1,
  as the `pencere` command's Lua apps are: a Rust program's page can draw a picture the program
  attached (`sha256:`) and a file the person gave (`file:`).
- `ViewControl::receive_from` receives a file the person gave by copying it from the path the
  terminal handed the view, when the view passes the path on with the size: a terminal hands a path
  only where the program reads the same files as the person, and then not a byte of the file crosses
  the terminal. Through the terminal a local file came in pieces of base64, a few megabytes a second;
  a copy is as fast as the disk. A path that is not absolute or cannot be read, and a file that is no
  longer that size, are received by the handle as `receive` does.

- **The host's folder** (specification §8.11). A terminal that lists `stage` in its `welcome` keeps a
  folder on the program's machine, and `ViewControl::receive`, `receive_from` and `send` use it with
  no change of signature: the bytes of the file cross through a pipe in it, not as base64 through the
  terminal's stream and the tty. The program proves the folder is the terminal's before it uses it
  (an absolute path; a directory of its own user that the group and others cannot use; a `marker`
  file, opened without following a link, that holds exactly the token of the `welcome`'s `stage`) and that a pipe is
  a FIFO of its own user, and goes on with messages whenever the way does not work: a terminal that
  is busy, a pipe that stays silent for three seconds, bytes that stop for eight. After a `route` it
  goes on from where the file stands. A part that was begun is continued by `read`s from where it
  ends. A terminal that offers a folder the program cannot prove is not on the program's machine,
  and the path it handed `receive_from` is not used either.
- A file the person gave is copied from its path by a copy-on-write clone where the file system makes
  one (APFS, Btrfs, XFS with reflinks), and not a byte is written; the copy has the rights a new
  file of the program's own user has, not the rights of the file it was cloned from.

### Fixed

- The answer to a call of a view that has been replaced (`ViewControl::reopen`, a terminal that
  asks for the view again) is no longer written as the answer to the new view's call of the same
  id: a view numbers its calls from 1, so the late answer of a handler that did not stop when its
  view ended went to whichever call of the next view had its number. Progress, pushes and the start
  of a subscription are told apart from the next view's the same way.

### Changed

- A Lua app's page is offered as `lua` `0.1`, the version of the kit's page API it is written
  against.

### Added

- **Files beside the view's bundle** (specification §8.8 to §8.10), for a view opened at `lua` `0.1`.
  `ViewControl::attach` (and `attach_file`) adds a file for the view to
  draw and returns the name it draws it by (`sha256:` and the digest of the bytes sent), once the
  terminal holds it; a file attached already, or still in the terminal's store, does not cross
  again. `ViewControl::receive` reads a file the person gave the view, by the handle the view passed
  on, into a place of the program's, two pieces of 1 MiB at a time, through a part
  (`.<name>.pencere-part`) that is given its name at the end and deleted when the view ends, the
  program is asked to end or the receiving is given up; `ViewControl::send` writes a file to the
  place the person chose in the Save panel. Below them `read`, `write` and `detach`; `safe_name`
  makes the name the person gave a name the program may put in a path, and every refusal is a
  `FileError` with the terminal's code. The example `files` shows the four.
- **How a lent command ended, before the view is shown again.** `ViewControl::hand_off_then(command,
then)` lends the terminal as `hand_off` does and gives `then` how the command ended (or why it
  could not start) once it has, on the library's thread, before the view is asked for again: what it
  keeps is there for the first call of the view that comes back, which `HandOff::wait` on a thread
  of its own could not promise. The same in a `Conversation` (when the `Lent` says) and with no view
  up (before `wait` returns).
- **Requests answered later, in the order the view made them.** `Options::call_deferred(method,
handler)` and `Options::topic_deferred(topic, handler)` give a program with a loop of its own (an
  interpreter, an event loop) each call and subscription on the thread that reads the view, in
  order, with an `Answer` it sends from any thread when it can (`Answer<()>` says whether a
  subscription started); none waits for another's answer. An answer given before the handler returns
  is sent as it returns; one dropped, or a handler that panics, fails its request with `internal` (or the error `Answer::unanswered` says, as `unavailable` for a loop that may end with requests owed).
- **A conversation in the same process.** `Conversation::new(options)` serves a program's handlers
  with no terminal: `send` gives them a message of the view as JSON text, `receive` and
  `try_receive` take what the program says (`Said::Message`, and the requests of its `ViewControl`
  as `Said::Closed`, `Said::Reopened` and `Said::HandedOff`, whose `Lent` says how the command
  that was not run ended). The threads, the lanes, the subscriptions, the limit of a message, a
  panic as `internal` and the pace of the reader are `serve`'s, by the same code: what the view and
  the handlers say to each other is one part of the library, which `serve` carries over the
  terminal and a conversation hands to its holder.

- **Calls in order.** `Options::call_in(lane, method, handler)` answers `method` in a lane: the
  calls of one lane run one at a time, in the order the view sent them, on the lane's thread, while
  other lanes and the calls of `Options::call` go on. A call cancelled before its turn does not run
  and is not answered; a handler that panics is an `internal` error of its call and the lane goes
  on. A lane lasts as long as `serve`: a call of a view shown again waits for a handler of the view
  before it that is still running. A lane holds up to 256 calls; more are told `busy`. The limit of
  64 calls answered at once is now that of the free calls alone: the calls of the lanes are counted
  in their lanes.

- **Lending the terminal to a command.** `ViewControl::hand_off(command)` closes the view, gives the
  terminal back, runs the command as the terminal's foreground job (its own process group, the
  tty's foreground, a stopped one continued), and when it ends takes the terminal back and shows
  the view again, `serve` going on with the same options. It returns a `HandOff`, whose `wait`
  gives a `HandOffResult`: how the command ended once the view is back, or why the view did not
  come back (and `serve` ends with that). What was on its way to the view goes out before the view
  closes, the answer of the handler that asked for the hand-off among it. A hangup while the
  command has the terminal is passed on to it and ends `serve` once the command has ended; a
  reopening asked meanwhile is the view that comes back. With no `serve` running the command runs
  in the foreground all the same, and a `serve` started meanwhile is told `Error::Busy`. A command
  that stops for reaching for a terminal it does not have the foreground of (the view's terminal is
  not the program's controlling one) is ended as on a hangup rather than continued for ever.

- **An app's files, carried and reloaded.** `pencere::build::app()`, called from `build.rs`,
  carries `src/view/` and `src/assets/` into the binary; `pencere::app!()` is them, an `App`, and
  `Options::app` offers its views by the rules of a Lua app (the page of the kit, then the web
  page). `App::dir` reads them from a directory instead. Under `pencere dev`, which sets
  `PENCERE_DEV_APP`, the app is read from the project and the view is shown again whenever one of
  its files changes, without ending the program.

### Removed

- **The `wasm` kind of view.** `Kind::Wasm` is gone: a program shows a page or a Lua script.

## [0.3.1] - 2026-10-26

### Fixed

- 0.3.0 never reached crates.io: it was tagged and drafted, and the release workflow then skipped
  its publishing. This is the same code, released.

## [0.3.0] - 2026-10-26

### Fixed

- A program whose terminal goes away (an ssh connection that drops) is no longer ended by the
  hangup's `SIGHUP` after its view is over. The program learns of the hangup from the tty, `serve`
  returns, and the kernel's signal for the same hangup came a moment later to the default action
  that the terminal's handlers had been put back to, so the program died before what it does after
  its view (a draft of what was not saved). Once the terminal has hung up, `SIGHUP` stays ignored:
  the program knows from `serve` that its terminal went away.

## [0.2.0] - 2026-10-25

### Added

- The crate itself, as the program's side of pencere: everything a Rust program does to show a
  view in the pane it runs in, with no async runtime (see Changed for the name). `serve(Options)` takes the kinds of view the program
  offers (`View`, `Bundle`), the handlers of the view's calls and subscriptions, and a fallback for a
  terminal that shows no view, and returns how it ended (`Outcome`).
  - The handshake with the fence `CSI c` and its two-second answer window, the late answer read and
    discarded.
  - The modes of the tty (non-canonical, echo off, signals on, the input never waited for), the
    alternate screen, and the way out on every path: `bye`, the wait for the terminal's `closed`,
    the unread input thrown away, the modes given back, and the same for a panic and for `exit`.
  - `SIGINT`, `SIGTERM`, `SIGHUP` and `SIGQUIT` end the view; `SIGTSTP` gives the terminal back,
    stops the program, and takes the terminal again when it is continued.
  - Writes by one thread, a few bytes at a time, so that a terminal that does not read cannot keep
    the program from leaving.
  - Calls run on threads of their own, with `Call::progress` and `Call::is_cancelled`; a
    subscription is fed from any thread with `Subscription::push`, which waits while the terminal is
    behind.
  - `Terminal::controlling` for a filter in a pipeline.
  - `ViewControl`, for a program that goes on after its view or shows another in its place
    (specification §10.8): `reopen` closes the view with a `dismiss` and opens one again (with
    the same files, or with other kinds of view), and `close` ends `serve` with `EndedBy::Program`.
    It is given to `Options::control` and called from another thread; the answers say when the
    terminal does not list `dismiss` (`Unsupported`), when there is no view to close
    (`Unavailable`), and when the new view could not be shown (`NoView`, with
    `NoViewReason::Timeout` for a terminal that did not answer in time). `Options::reopen_timeout`
    bounds the terminal's answers (ten seconds). A `close` answers once the terminal has been
    given back, so the program may print or run a shell as soon as it has the answer.
  - `Call` can be cloned, so that a handler can hand the call to the thread that answers it.
  - The 1 MiB limit of a view's message is counted before the wire escapes the text, in both
    directions, as the host and the TypeScript SDK count it: a message of non-ASCII text that is
    under the limit as the view said it is read and written, however long its escaped form is.
- **A terminal that opens a kind of the program's in other versions is told in words.** `NoView::message` of `NoViewReason::NoCommonView` carries the sentence that names both sides (`this program is written for wasm 2.0; this terminal opens wasm 1.0`), and `serve` prints it to standard error as `pencere: …` before the fallback runs (specification §5.2, §5.3).
- A `welcome` is read by what it lists, and a message of the view with an `id` above 2^53 - 1, or
  nested 128 levels deep or more, is ignored; an `id` written `1.0` or `1e3` is read as the whole
  number it is, and what the terminal writes nested that deep is not read either.
- A file with the extension `.luau` is `text/x-lua` in a bundle, as `.lua` is: the scripts a Lua
  view requires, by Luau's rules, are those of its bundle that are of that type.

### Changed

- **Breaking, for a user of `pencere` 0.1.0: the name `pencere` is the program library's now.**
  That version was the host library, which is the crate `pencere-host` (released with this one)
  and is what a terminal asks for. This crate starts at 0.2.0 so that its versions follow the last
  one published under the name.
