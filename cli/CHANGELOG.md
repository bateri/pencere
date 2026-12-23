# Changelog

All notable changes to the `pencere` command are recorded here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/) and the command follows
[semantic versioning](https://semver.org/).

## [Unreleased]

### Added

- **`pencere test` fails for a long list whose `words` are not what its rows draw.**
- **`page:selection()`** in a test is the words the person has selected on the page.
- **`pencere.open`** opens an address, a file at a line or a folder in what the person chose for it in the terminal, or in the system's own application with `{ outside = true }`. A test plays a terminal that opens no file with `test.open({ opens_files = false })`.
- **An app comes back after a restart** in a terminal that brings programs back (`OSC 7577`): the terminal is told the command line that started the app while its view is up. An app has no call of its own to name another or to decline.
- **`pencere.title` and `pencere.status`**: the app names what its view shows and says what it is doing, and the terminal shows both while the person looks elsewhere. A test reads them with `page:title()` and `page:status(id)`.
- **A test reads how far a cut text fades**: `locator:fade()` is how far in from the end of its room the words of a thing are whole before they thin out, in points (the 22 of `truncate("fade", 22)`), and 0 for words that do not.
- **`files.receive_folder(handle, to)` and `files.forget(handle)`**: a program builds the folder the person gave under the name `to` (in a hidden folder beside it, entry by entry, named when whole; a link as a link, never followed; what could not be read or made in `left_out`), copying it from `path` where it can show that it reads the person's files, and lets go of the handles of what it was given. A `progress` is told how far the folder has come. A test gives the page a real folder with `page:give_folder(name, dir)`, and the in-process program lists and reads it.
- **`files.lend(handle, path)` and `files.is_lent(path, mark, token)`**: a program says where a file a pane asked for is, and proves that what another view lent is on its machine before it moves it. `page:give_pane_files(files[, { move = }])`, `page:lend(index[, carry])` and `page:panel()` of a paste play the other pane and the pasteboard in a test.
- **A test lists what the page copied and plays a pane that asks where a copied file is**: `page:copies()` gives each put of files on the pasteboard by the person's act (`{ files =, cut = }`, oldest first), and `page:lend_copy(index[, copy])` is the pane that asks, as `page:lend` is for a drag.
- **`files.send_folder(handle, from)`** writes a folder to the place of a folder an application asked for: files, empty folders and links, with what could not be sent listed in `left_out`. A test plays the application with `page:deliver`, which gives `folder = true` for a folder.
- **`page:press(keys, { layout = "turkish-q" })`** presses the key of a layout that makes the keys (`"us"` is the default), and tells the page what the key typed and what it types alone.
- **A test fails for keys a page binds that are not keys on every keyboard**: keys that US or Turkish QWERTY PC has no key for (`cmd+[`), a sign written with ⌥, keys bateri keeps from a page, keys that are a dead key on a layout (`alt+e` on a US keyboard), and two keys one press satisfies, with the keys, the layout and why.
- **A test plays the application that takes the files of a drag out of the view**: `page:carries()` lists the `files` an element says, `page:deliver(index, directory)` has the host make a place for one and tell the page, and the program's `files.send` writes there; `page:give_up_delivery(index)` takes it back. A program on a pty is not played the files, and `deliver` says so; an index that is not a number is the test's mistake, not a crash.
- **A test holds a drag as a person does**: `locator:hold_drag_to(other)` and `page:hold_drag_between(x1, y1, x2, y2)` take hold and move and do not let go, `page:let_go()` puts it down, and `locator:opacity()`, `locator:tints()` and `locator:grounds()` read how much of a thing shows, the colours of the images in it and the fills its words stand on.

### Removed

- **No file for an Intel Mac.** A release has the command for Macs with Apple silicon and for Linux; `pencere build --target` and `pencere dist` name no Intel Mac target, and `install.sh` says so on an Intel Mac. `sys.cpu()` no longer reads a core's frequency on a Mac.

### Fixed

- **`lib/kept.lua` of a new project is surer.** A page that could not read what it was left asks again and leaves nothing over it, a value the program could not take is sent again, and one over a million bytes is not sent. A project made before has its own copy of the file.

### Changed

- **Breaking: a page asks by calling a function, not by what it returns.** `return { copy = text }` is `pencere.copy(text)`, `return { link = url }` is `pencere.open(url)`, and a handler returns `true` to draw a frame. A page that still returns a table fails with the name of the function to call.
- **Breaking: a test reads what a page opened with `page:opened()` and `expect(page):to_have_opened(what)`**, in place of `page:links()` and `to_have_link`: an address, a file or a folder.
- **A test presses on a US keyboard**: `page:press("cmd+shift+c")` tells the page `C` (a host does, as ⇧ is held with ⌘) and `page:press("?")` holds ⇧, as the keys do there. A page that read `event.key` with ⌘ and ⇧ held reads it upper case now.

## [0.5.0] - 2026-12-08

### Changed

- **A failure of the machine is a table with a code.** `fs.read` of nothing raises `{ code = "not-found", message =, path = }` (`tostring` is the message), as `process.spawn`, `json.decode` (with `at`) and `regex.new` do; every function that raises one is told in the reference. An app's own is made with `pencere.failure(code, message[, fields])`.
- **An option a function does not know, and an argument too many, are an error** that names the key or the function and the line: `serve{ titel = "x" }`. The module and its tables are frozen.
- **`time.sleep`, `process.run`, `serve` and `files.receive` can be cancelled**: a program a cancelled task was running is sent `TERM` and then `KILL`, a view is closed, a file being received is given up and its part removed. `exit` ends the app after what is pending has ended, as returning from the script does. A pattern from `regex.new` is a table of methods (`pattern:find`).
- **`time.parse`, `time.iso` and `time.offset`, and `timer:reset`**: `time.parse` reads RFC 3339 and ISO 8601 (the compact and date-only forms, `T` or a space, `Z` or an offset, even `2026-10-25 13:57:05 +0300 +03` as `docker ps` writes it); `time.iso` writes it back, in UTC or in the machine's zone, with up to nine digits of a second. `timer:reset([seconds])` makes a timer wait again.
- **`json` keeps what a program needs of a file**: `json.decode(text, { null, ordered, comments })` (a `null` in a list is always `json.null`; `ordered` remembers the order of an object's members, which `json.encode` and the new `json.keys` keep; `comments` reads `//` and `/* */`), `json.encode(value, { indent, sort })` and `json.lines(text)` for one value to a line.
- **`text` and `regex` do what a search box needs**: `text.lower`, `upper`, `trim`, `lines`, `width` and `sort_key`, `text.valid` says how much of a text is valid, and a pattern has `:match` (with its groups), `:matches`, `:lines`, `:replace` and `:split`, and the flags `multi_line` and `dot_all`.
- **`process` has what a program that starts programs needs**: `stdin`, `stdout` and `stderr` modes (`"pipe"`, `"raw"`, `"lines"`, `"discard"`, `"inherit"`, and `stderr = "stdout"`), `clear_env` and `unset`, `timeout` and `overflow = "cut"` for `process.spawn` too, and a child with `write`, `close`, `read` and `wait` (a program that says more than the app reads waits to say it). Any number of programs may run at once. `process.which`, `process.quote`, `process.pid`, `process.exe`, `process.signal` (with `started`, so a number taken again by another program is not signalled), `process.priority` and `process.on_signal` (a second signal of the kind ends the app at once; one that ended a served view calls the function too) are new.
- **`fs` copies, moves, walks, opens, locks and trashes**: `fs.copy` and `fs.move` (a part beside the place, links as links, modes and times kept, `progress`, `inside` for a folder into itself, a move across file systems copies and then removes and stopped halfway leaves the source whole), `fs.walk` (`depth`, `ignore`, `hidden`, `follow`, batches to `on_entries`, folders it cannot read in `skipped`), `fs.open` (a file whose `read`, `read_line`, `write`, `seek`, `truncate`, `sync`, `stat` and `close` wait), `fs.lock` (an advisory lock, `release`), and `fs.trash` and `fs.untrash` (the freedesktop trash on Linux, `~/.Trash` and `.Trashes` on a Mac).
- **`fs.watch` tells of what the system dropped** as `{ kind = "lost" }`, and on Linux it no longer holds the changes of a tree that never goes quiet.
- **Every function of `fs` that touches the disk waits**: it runs on a thread of its own, so a path that does not answer (a FIFO nobody writes to, a disk that hangs) holds the one task that asked and not the app, and `task.timeout` and cancelling leave it. A write that is cancelled before it is whole leaves the old file and no part.
- **`json.encode(value, true)` is `json.encode(value, { indent = true })`**, and a pattern's, a handle's and a timer's wrong call is told at the app's line, not the library's.
- **`process.run` waits for the program, not for what it left running** (`sh -c 'sleep 2 & echo started'` returns when the shell does), gives what the program wrote exactly (text made valid, one final line end taken off, none cut at a line's length), and says `not-found` or `denied` where the program cannot be started (a missing `cwd` names the folder). A wrong option is told before anything starts.
- **`fs.rename` raises `exists` where the name is taken** unless it is given `replace = true`; before, it replaced it. `fs.write` writes under a part beside the place and renames it at the end, keeping the mode of what it replaces (`atomic = false` writes in place and keeps the inode). A link is listed as `kind = "link"` (`kind_at` says what it points at) and an entry has no `link` field; `fs.remove` takes a link and not what it points at; `fs.mkdir` of a name that is there is a failure only with `exclusive`.
- **`sub:push` waits without holding the app**: while the terminal is behind, only the task that pushed waits, and the pushes of a subscription go in order. A topic's handler is a task that is cancelled when the subscription ends.
- **`handoff` waits without holding the loop**, and gives `{ code, signal, view, reason }` (`view`: whether the view is shown again). It raises `unsupported` or `busy` where nothing ran. `close_view` asked in a call of the view is done after that call's answer has gone.
- **A file is not received over one that is there**: `files.receive` raises `exists` unless `replace = true`; before, it replaced it.
- **The lines a program says are given to `on_stdout` and `on_stderr` one at a time, in order**, each as a task of its own; while one is being handled the program's output is not read, so a program that says more than the app takes in waits in its pipe and does not fill the app's memory.
- **`fs.remove(path, { recursive = true })`** in place of `fs.remove(path, true)`.
- **`hash`, `base64`, `hex`, `random`, `gzip` and `url`**: `hash.sha512`, `hash.hmac`, `hash.new` (a digest of pieces) and `hash.file` (read off the loop); `base64.encode` and `decode` (the URL alphabet, with or without padding), `hex.encode` and `decode`, `random.bytes`, `hex` and `uuid`, `gzip.encode` and `decode` (from bytes or from a file, with a limit on what it makes), and `url.parse`, `encode`, `decode` and `query`.
- **`path`, `os` and `app` say more of where the app is**: `path.stem`, `normalize`, `relative`, `is_absolute`, `expand` and `match`; `os.uid`, `gid`, `user`, `cores`, `page_size` and `clock_ticks`; `app.dir("config" | "data" | "cache" | "state", { make })` (the folder the XDG variable names, else the usual one under the home folder), `app.version` (what `pencere dist` was given) and `app.command()`.
- **`args.parse{ options, commands, usage }`** reads the arguments of the app by a spec (long and short options, `--name=value`, `--`, commands) and answers a wrong line with the usage on the standard error and the status 2.
- **`io.read_line` and `io.read` wait on the loop**: the task that asked is held and the app goes on with other work; `io.read_line(prompt, { secret = true })` keeps what is typed from the screen, `io.read(n)` gives what has come, and `io.size()` the rows and columns of the terminal. The prompt goes to the standard error.
- **`print` goes to the standard error** where the app has no log, so it is not in what a filter writes to the next program of its pipeline.
- **Paths, names, the environment and the arguments are bytes**: `fs.list` lists a name that is not text and `fs.read` reads it by that name. `text.to_wire` and `text.from_wire` carry such bytes through text.
- **A timer, a watch and a child are tables**, and a timer and a watch have `:stop()` and `:active()` (`:cancel()` stays on a timer); `os.hostname()` and `os.username()` give nil where the system has none.
- **`pencere dist` gives the program it asks what the release needs 30 seconds to say hello**, where it gave 5. The time starts when the program is started, and a Mac checks a program it has not seen before (one built a moment ago) when it is first started, which takes seconds on a busy machine: a program that says hello at once was taken for one that never would.
- **`page:idle()` returns on a page that spins.** Before, a spinner made the test fail as `Restless`.
- **`pencere dist --files` takes the program without a terminal too**: a directory may have
  `<name>-no-terminal-<version>-<target>` beside `<name>-<version>-<target>`; `SHA256SUMS` names both
  and `app.json` names the one without a terminal for a target that has it (the only file otherwise);
  that file is the one `dist` starts to ask what the release needs.
- **The README of a project `pencere new` makes is shorter**: it names the commands and links the command's README for what each does.

### Added

- **`pencere.worker`**: `worker.start(module, { count })` loads a module of the app in an interpreter of its own, on a thread of its own (`count` of them, so that many calls run at once); `w:call(name, params, { progress })` runs one of its functions with `(params, job)` and waits for the answer, so a call that computes does not hold the app, and what the module holds stays between calls. Values cross as copies (a text is bytes; a function or a handle is refused). A call that is given up ends where it runs, at a wait or, for one that computes, at its next call or turn of a loop, and the worker goes on; `job:progress(value)` and `job.cancelled` tell the app how far it is and whether it was given up. The worker has the library but for `serve`, `files`, `handoff`, `close_view`, `host`, `process.on_signal` and the reading of the standard input.
- **`pencere.ws`**: `ws.connect(url, { headers, protocols, timeout, ca_file })` opens a web socket (`ws://` and `wss://`); `socket:send` hands a text or `{ binary = bytes }` over, `socket:receive([seconds])` waits for the next message and gives `nil` when the connection has ended (`socket.closed` says how), and `socket:ping()` and `socket:close([code[, reason]])` do what they say. One task may send while another waits, and a connection with nothing to say does not wake the app. A send after the end raises the new code `closed`.
- **`pencere.http` and `pencere.net`**: `http.request{ url, method, headers, body | body_file, timeout, redirects, max_body, into, on_chunk, unix, ca_file }` gives `{ status, headers, body }`; a status is data, never a failure, and what fails is the connection (`no-host`, `refused`, `tls`, `timeout`, `too-large`). A body can go to a file (whole, or not at all) or be handed over piece by piece; `unix` reaches a server on a socket of the file system. `https` is checked against the machine's own certificates or a PEM file (`ca_file`); a machine that has none says so, and says to give `ca_file`. `net.reachable(host, port)` tells whether a door is open. The runner grows by about 1.4 MB.
- **`pencere.sys`**: what the machine is doing, as numbers that only add up: `sys.info`, `cpu`, `memory`, `load`, `network`, `disks`, `volumes`, `processes`, `process` and `listening`. Every call is a snapshot and a rate is the difference of two of them, so any number of tasks can read at any interval. A field the system does not give is `nil`; the long lists wait while the app goes on. On Linux the numbers are read from `/proc` and `/sys`, on macOS from the kernel's own calls and the I/O registry; no library sits between.
- **`pencere.sqlite`**: `sqlite.open(path)` (or `":memory:"`) gives a database with `run(sql, params, { max_rows, kinds })`, `exec(sql)`, `interrupt()` and `close()`. SQLite is compiled in, so every machine has the same version and no library is needed. `NULL` is `sqlite.null`, a blob is `sqlite.blob(bytes)`, and a whole number a Lua number cannot hold comes back as its digits. What two tasks ask of one database runs in order, and a statement is ended where the task that waits for it is given up. A failure is `{ code = "database", kind, at }`, and every failure may now have a `kind`. The runner grows by about 1.7 MB.
- **`pencere.image` and `pencere.pdf`**: `image.info` tells what a picture is (PNG, JPEG, SVG or PDF: format, size, pages), `image.thumbnail` makes a PNG of it that fits a box (a page of a PDF with `page`) and that a view can show, whatever the file was (up to 64 MiB and 16384 pixels a side), and `pdf.open` gives a document with the size of each page and `doc:text(page)`, the lines of a page with where each letter begins. Both kinds of runner have them, so the runner without a terminal grows by about 5 MB.
- **`pencere.task`**: `spawn`, `all`, `settle`, `race`, `timeout`, `shield`, `cancelled`, `event`, `queue` and `backoff`. A task that is cancelled has `cancelled` raised at the wait it is in and at every wait after, and what it waited for is let go of with it; when the script returns, what is pending is cancelled and waited for before the app ends.
- **`pencere.schema`** and the entries of `calls` and `topics` as tables: `calls = { find = { params = schema.object{ … }, cancel = true, lane = "disk", run = function(params, call) … end } }`. A call whose params are not as the schema says is answered `bad-params`, with where it is wrong (`ids.1`) and never what was there; `cancel = true` cancels the handler's task when the view gives the call up; the calls of one `lane` run one after another. `call:on_cancel(fn)` tells a handler of a call the view gives up.
- **`sub:push(value, { latest = true })` and `sub:close(failure)`**: `latest` does not wait and replaces a value still waiting to go; `close` ends the subscription from the app's side, and the view is told with the failure. A value the terminal does not take in one message raises `too-large`.
- **`fs` has what a file manager needs from the disk**: `lstat`, `access`, `same`, `readlink`, `symlink`, `link`, `realpath`, `chmod`, `touch`, `temp_dir`, `temp_file`, `space` and `is_part`; options for `read` (`offset`, `length`), `write` (`atomic`, `follow`, `mode`, `sync`), `create` (`mode`), `list` (`stat`, `follow`, `hidden`), `mkdir` (`mode`, `parents`, `exclusive`), `remove` (`progress`), `rename`, `symlink` and `link` (`replace`). A stat has `allocated`, `created`, `accessed`, `mode`, `uid`, `gid`, `owner`, `group`, `links`, `inode`, `device` and `hidden`, and a listing gives it for each name (and `target` and `kind_at` for a link).
- **`files.send_data(handle, bytes)`** writes bytes to the place the person chose in the Save panel, and **`files.receive(handle, to, { replace = true })`** replaces what is at `to`.
- **`test.run({ args, stdin, env })` in `pencere test`**: runs the app's program to its end with no view, as from a shell, and gives `{ code, stdout, stderr }`; `programs = { docker = function(argv, input) … end }` answers for the programs the program starts, and the program's clock is the test's (`now`, `page:advance`; `time.sleep(60)` returns in a test). The program of a test starts with the variables the test gives it and none of the process's.
- **`require("@pencere")` and a program in `app.luau`**: a project made by `pencere new` starts with both, `src/program/.luaurc` that names the reference `@pencere`, and `.pencere/types/program.luau` for an editor that runs luau-lsp; `pencere types` writes the file, and `pencere dev` writes it again when it starts. `require("pencere")` and `app.lua` work as they did.
- **A reference of the library, `types/program.luau`**: every function, option, handle and failure code of `require("pencere")` as Luau types with the words for each; the tests check that it says what the runner gives.
- **`page:restart()` and `page:restart_after_failure()` in `pencere test`.** The terminal starts the page again while its program runs on: the page opens anew and gets back what it left with its program.
- **The Lua templates have `lib/kept.lua`.** The page leaves its state with the program and takes it back when the terminal starts the page again. Apps run by the Lua runner get the pair from the library.
- **`pencere host`**: says which terminal this is, `<name> <version>` as the terminal's pencere host named itself, and nothing is shown in the pane; where there is no pencere host in the terminal it says so on the standard error and ends with the status 1 (2 where the question itself failed). It asks the terminal of the person, so `$(pencere host)` finds it.
- **`pencere.host()` and `serve{ on_host }`**: the terminal the app runs in, `{ name, version }` (specification §5.2), read when it is needed and told when it is first known and when a terminal that starts the view again is another one. `nil` where the terminal named none.
- **`test.open({ host = { name =, version = } })` in `pencere test`**: plays another terminal to the app's program; without it the program is told `pencere-test`, a name no program treats as its own, so that a program that shuts something off for a name it does not know fails its own test.
- **`pencere sounds DIR`** writes the kit's own sounds (the twenty a page asks for by name) into DIR as WAV files, to be listened to.
- **`page:sounds()` in `pencere test`**: what the page asked of its sounds, in order: a table for each (`name` or `file`, the `volume` and `pitch` it said, and the `seconds`, `frames`, `rate`, `channels` and `peak` of the samples the host was given), or `false` where it ended every sound.
- **`page:haptics()` in `pencere test`**: what the page asked the trackpad to do, in order: the events of each pattern, or `false` where it ended one.
- **`pencere test` can look inside a page**: `page:inspect()` gives every element, named or not, with
  its place in the tree, box, style and what a screen reader says of it, and what the frames cost;
  `page:inspect_text()` gives the same as text an agent can read, `page:inspect_at(x, y)` the element
  under a point, and `page:measure(on)` turns the frame timing on or off.
- **`dist --opens url`**: the release says it takes an address (`file`, `folder` and `url`, several with commas).
- **`takes` of `serve`** (specification §10.9): what the app takes while it runs, `"url"`, `"file"` and `"folder"`; the view subscribes to the topic `pencere.take` and is pushed each thing the terminal hands the app. A page of the kit is told `link_dropped` when an address is dropped on it, and `pencere test` plays it with `drop_link`.
- **`pencere test` knows the asks of a browser that empty its cache or a site's data and go on past a
  certificate** (`clear_cache`, `clear_site_data`, `proceed` in `locator:navigations()`), and `error.certificate`
  in the state a test says (`locator:say`).
- **`page:command_on(target, command)` and `page:reveal(target, index)`** in `pencere test`: a command done on an
  element that lists it as an action, and something to be shown; `"mixed"` is in a locator's `state`; the new roles
  are found by `get_by_role`.
- **`pencere test` reads the page as an agent does**: `page:reading()` is the reading's text, to set
  against a golden file, and `page:audit()` the flaws of it (a control with no name, the same words twice, a
  control with no id, one that answers the pointer and says it only shows), empty where the page is
  read well.
- **`pencere test` knows a browser**: the role `browser`, `page:browsers()`, and for a browser's
  locator `get_by_id(name)` the `navigations()` the page asked for (a `go`, a `zoom`, or a command:
  `find`, `find_next`, `reload` with or without its cache, `devtools`, …), `say(state)` to tell the
  page what its engine would (a search's `found`, the `zoom`), `open_window(url, background)` and
  `unused_key(keys)` for a key the browser had no use for; `test.open({ browsers = false })` is a host
  that shows none.
- **`get_by_label` in `pencere test`** finds a field by its label alone, where `get_by_field` takes its hint too.

- **`pencere test` drives a drag out of the view and reads the text size**: `locator:drag_out(x, y)`
  presses on an element (found by its id) and moves to a point of the view; an element that says
  what it carries (`:carry`) is handed to the system, and `page:carries()` lists what was handed over
  (`{ text = | path =, url =, x =, y =, rect = }`) until `page:finish_carry(done)` ends the system's
  drag (the page is told `carried`). `page:text_size()` is how many points larger than the host's text
  the page last asked to be drawn.
- **`pencere test` drives the zoom of a box**: `locator:zoom_of()` says how many times the size the
  page gave it the content of a box that zooms is shown at (`pinch`, `smart_magnify` and `wheel`
  with `page:hold("cmd")` over such a box change it; a double tap goes over a moment, which
  `page:idle()` moves the clock through).
- **`pencere test` drives a trackpad's fingers and a mouse's side buttons**: a locator has `pinch(by)`,
  `smart_magnify()`, `rotate(degrees)`, `force(stage, pressure)` and `click_extra(button)`, a page has
  `magnify_at(x, y, by, phase)`, `swipe(dx, dy)` and `trackpad_at(x, y, dx, dy, phase)`, and what is
  held with `page:hold("cmd")` is what a gesture carries. A page is told the fingers of a trackpad
  and the buttons of a mouse beyond the third with their own events (`magnify`, `smart_magnify`,
  `rotate`, `swipe`, `pressure`, `extra_press`, `extra_release`), and `move`, `release` and `wheel`
  carry the modifiers (`kit/spec/events.md`).
- **A built app opens in a terminal that speaks Kitty graphics.** The command links `pencere-tui` (the new
  feature `terminal`, on by default): an app started in a terminal that hosts no views but speaks that
  protocol draws its `lua` page there as pictures, with the app's own handlers in the same process, and
  runs its `fallback` where that cannot be done (no terminal, no Kitty graphics, no page of the kit). The interpreter is the
  one the build compiled (no code generator is in the file) and the PDF reader is in.
  `serve { tui = false }` keeps an app from it, `PENCERE_TUI=0` or `1` does so for a person.
- **`pencere build --no-terminal`** makes the other kind of app: the file is smaller, links none of
  the kit, and runs `fallback`, as apps did (`--terminal` is the kind that has the screen). A command
  is of one kind (`--no-default-features` builds the one without the terminal), copies itself for
  its own kind, and makes that kind unless told the other; the other kind is
  `pencere-no-terminal-<version>-<target>` of a release that carries it, or the file `--runner`
  names (`make runner TARGET=<target> KIND=no-terminal` in a checkout builds one). A Cargo package
  refuses the flag. The executables of a release are built with the new `dist` profile (fat LTO, one
  code generation unit, no symbols).

- **`page:spills()` in `pencere test`**: what on the page stands past the inside of the box it is in,
  a list of tables, each with `box`, `inside`, `left`, `above`, `right`, `below` (points), `words`
  and `around` (the first words in the box and in the one it is in). Empty on a page whose sizes come out as
  they were written: a test that resizes its page and asks finds a part a column or a row out.

- **`pencere key` and `pencere dist`**, the release step of an app (specification `apps.md`).
  `pencere key` makes the key a release is signed with, once, and prints its public half.
  `pencere dist VERSION` writes `SHA256SUMS`, an `app.json` and its signature beside the
  executable of every target, which it makes (a Lua app) or takes from `--files DIR` (a Rust
  program, built on each target's own machine); what the release needs is asked of the program
  itself, started on a pty of its own, and the earlier releases the file lists come from the one
  released before. Nothing is uploaded. The command now links `pencere-host`, for its `apps`
  module alone.
- **`pencere dist --opens file,folder`** says in `app.json` that the program takes the path of a
  file, of a folder or of both as its last argument, so that a terminal can offer it for the paths
  a person opens. Without the flag the member is not written and `app.json` is the file it was.

### Fixed

- **`test.open` in `pencere test` answers a call that waits for time.** While the page waits, the app's clock goes on to its next timer, so a handler that sleeps or has a `task.timeout` is answered in the test's time; a handler that waits for a worker is answered too.
- **A time too far off is an error, not a crash.** `time.after(1e19, f)` and `time.every` raise a failure where the clock cannot say the moment.
- **An app that waits for nothing but a file for the view goes on.** `files.attach` and the other `files.*` transfers hold the app until they are answered.
- **`io.read_line` followed by `io.read_stdin` loses nothing.** What a line was read past is the first thing the reading is given.
- **`regex` takes every Unicode class in both runners.** `\p{Greek}` works in the runner without a terminal too.
- **A variable or an argument that is not text no longer stops the runner,** and a failure with an answer that nobody waits for (a timer's `error({ code = "x" })`) is told in the log.
- **A field found by its label or role can be filled** in `pencere test`, not only one found by its id.
- **`to_have_value` reads a field's text**, as Playwright's `toHaveValue` does.
- **Calling an expectation with a dot fails** and says to use a colon: `expect(x):to_equal(y)`. So does a page's or a locator's.
- **`pencere dist` works on a Linux machine with the GNU library**: it asks the app what it needs by
  starting the app's Linux file for the machine's architecture, which runs there too, instead of
  stopping with "there is no file for x86_64-unknown-linux-gnu".
- **`page:menu()` gives an entry's `keys` as words** (`ctrl+shift+k`, as `page:press` takes them),
  not as Rust prints them.
- **`locator:all()` of a locator that was picked** with `nth`, `first` or `last` is that one, not
  the first of what the locator names.
- **`get_by_text` finds words in points at any `scale`**: the box of the words, and a press on them,
  no longer drift where `scale` is not 1.
- **`locator:drag_to` fails where either end is not reached by a press at its middle**, found by id
  as well as by role.
- **`pencere dev` leaves with 0 on a ⌃C pressed the moment it says it waits for a change**, not with the status of an interrupted process.
- **`pencere dev` shows the view or runs the app again once for a save**, not twice when the save was caught half done; it reacts a quarter of a second later than before.

## [0.4.0] - 2026-11-03

### Changed

- **The kinds are `0.1`.** A Lua app is shown at `lua` `0.1`, `pencere.version` is the string
  `"0.1"`, and a terminal that opens `lua` at another version is told so on standard error before
  the app's fallback runs: `pencere: this program is written for lua 0.1; this terminal opens lua
0.2; update the older of the two`. While the specification is a draft the versions of `lua` and
  `web` are `0.x`: a change an existing view can notice moves the minor number (`0.2` after `0.1`),
  an addition does not, and a host opens one version. A program whose version the host does not open
  is not opened, and says so in a sentence that names both sides.

- **`pencere test` counts places as a script does**: `page:select`, `page:caret_to` and the
  `anchor` and `head` of `page:editor(name).selections` are bytes of the text from 1, as
  `layout.editor_text` and an editor's events say them.

- **A page that fails is shown again, and the app goes on.** `pencere.serve` shows a
  page that made an error, trapped or went over a limit once more from the start, silently, once in
  a minute (the page asks the app for where it was); `ended = "error"` now means that was given up
  on, because the failure came twice inside the minute or the terminal did not bring the view back.

- **A Lua app is shown at `lua` `0.1` alone.** The kit has one version of the page API while the
  specification is a draft. A terminal that opens another finds no version in common.

### Added

- **What a page prints is in the app's log.** A page's `print` and `warn` are written where the
  app's own `print` goes (the terminal, `--log FILE`, `.pencere/log` under `pencere dev`), behind
  `view: ` (and `view: warning: ` for `warn`) so that the two are told apart. A failure of
  `pencere test` shows them with what the program printed. A control character in a line is written
  as `\xNN`.
- `pencere.serve` refuses a `calls` or `topics` name that begins with `pencere.`: the names are the
  protocol's.
- `pencere.files.receive` takes the `path` and the `size` the page was handed with a file, in its
  options: where the page passes them on, the file is copied from there rather than read through
  the terminal, which on the person's machine is as fast as the disk. The `files-lua` example's page
  passes them on.

### Fixed

- **`pencere upgrade` works in a folder only the person can enter.** It downloaded the release and
  its sums into `pencere-upgrade-<pid>` in the temporary directory, made if it was not there, so that
  a folder (or a link) another user had put there beforehand was written to and read back from. The
  folder is now made by `mkdtemp`: a name made up by the system, never one that can be made beforehand,
  new, with the mode `0700`; the temporary directory itself is made first when `TMPDIR` names a folder
  that is not there.

- **`pencere dev` on a Cargo package leaves what its tools keep alone.** It read every file of the
  project four times a second, and a directory it did not know by name, such as a `.cache` holding a
  checkout and its build, was read with the rest: a quarter of a core for as long as the pane was
  open. What is hidden, and `target` and `node_modules` at any depth, are now left out, so a save
  there no longer builds and runs the program again either.

- `pencere dev` is left with ⌃C, as it says, and ends with 0: while the program runs, while Cargo
  builds it and while a change is waited for. It ended with the program's 130, or was killed by the
  signal while it waited, so `make dev` reported an error on every leaving.
- The calls and the subscriptions of a view start in the order the view made them. Each came in on a
  thread of its own and raced the others to the app's loop, so that two edits the view sent one
  after the other could be begun the other way round; they are now handed to the loop as the view
  sends them (the program library's deferred handlers), and none waits for another's answer.
- `page:wait_for` in `pencere test` goes on waiting when the page's view is over (the program closed
  it, showed another, lent the terminal), as what it waits for may be what the program does next:
  a program goes on after its `serve` on its own time, and the wait raised the view's end before
  the program had written what the test looked for. If the condition never comes the failure says
  the view is over.

### Changed

- The runner shows the views of the kit's page API at `lua` `0.1`.
- `pencere.handoff` is the `pencere` library's hand-off: the same `serve` shows the view again
  instead of a new one being started, the app's loop is no longer the one that waits for the view
  to give the terminal back, and a hangup while the program has the terminal is passed on to it
  and ends `serve` once it has ended. A change to the view's files under `pencere dev` while the
  program has the terminal is the view that comes back.

### Added

- **Files with the view** (`pencere.files`, a terminal that opens `lua` 0.1): `attach` and
  `attach_data` give the view a file to draw and return its name, `detach` lets it go, `receive`
  takes a file the person gave the page by its handle (through a `.pencere-part` that is deleted when
  it is not finished), `send` writes a file to the place the person chose in the Save panel, and
  `safe_name` makes the person's name one a path can take. Each waits without holding the loop; a
  failure is `{ code =, message = }`. Apps offer `lua` 0.1. `pencere test` plays the
  person's files: `give_files`, `drag_files_over`, `drag_files_away`, `panel`, `choose_files`,
  `choose_place`, and `test.open{ attach = { bytes } }`. The example `files-lua` shows them.

- `pencere test` says how the host draws its terminal's cursor and selection (`terminal_look`, `draws`
  of `test.open`; `page:set_terminal_look(table)` changes it, and the page is told).

- `pencere test` can `dwell(id, x, y)` (the pointer rests over a word of an editor that hears of it,
  as long as it takes to be told), `hold("cmd")`, `release()` and `click_holding(x, y, "cmd")` (the modifiers a person holds) and say where a range the page named is (`anchor_rect(editor, name)`).
- **`PENCERE_CALL_MS` for `pencere test`.** The time, in milliseconds, a call of the page may take
  in a test: the floor's 250 ms (the least a host gives a page) unless it is set. The limit is the wall
  clock's, and a test of what a page shows and does should not fail for how quick a busy runner is;
  a value that is not a whole number above zero is not read.
- **`pencere test`.** Runs the tests of an app, written in Lua (`test/**/*_test.lua`,
  `require("pencere.test")`), against the page of the app under a host with no screen: its page
  engine, editors and interpreter, with a clock the test moves. The page's program is a stand-in
  made of calls the test answers, the app's own program (Lua, in the test's process, in an
  environment of its own; a Cargo package, built once and run on a pty) or any program on a pty.
  Things are found by their words and their role, the test looks with `expect`, and a failure says
  what the page showed and keeps its picture, its words and its messages. The files run on worker
  processes (`--jobs`), a test is cut off at its timeout, and the report is pretty, TAP or JUnit.
  The runner of tests, `pencere-test`, is a program of its own and a second file of the release:
  the command runs the one beside it, or the release's of the same version (checked against its
  `SHA256SUMS`, kept in the cache), or the one `PENCERE_TEST` names. `pencere new` makes the first
  test (Lua and Rust projects; TypeScript with `--page lua`), and a simple-form app does not pack
  `test/` (a program module of that form cannot live in a directory of that name).
- **`pencere new --lang ts --page lua`.** A TypeScript project whose view is a page of the kit,
  the Lua project's page, with its first test.
- **`pencere upgrade`.** Replaces the command with the newest release of it, as `install.sh` would
  install it: the release's file for this machine, checked against the release's `SHA256SUMS`, put
  in the place of the running file in one rename. `--check` only says whether there is a newer one,
  `--version X.Y.Z` takes that one (an older one too). A command Cargo installed is left to Cargo,
  with the line that replaces it.

- **`pencere dev` and `pencere build` for a program in Rust.** In a Cargo package, `pencere dev`
  builds the program with Cargo and runs it in the pane: a change to the page or a picture shows
  the view again without ending it (the `pencere` library reads them from the project), and a
  change to anything else builds and runs it again; the program's standard error goes to the log.
  `pencere build` builds it with `cargo build --release` (`--target` passed on, with what to install
  when the toolchain lacks it) and copies it to `dist/<name>`.
- `pencere new --lang rust` makes a project whose build script carries `src/view/` and
  `src/assets/` into the program (`pencere::app!()`), so the page can be split into files as a Lua
  app's is. It needs the `pencere` crate that has `App`: the release that ships this command sets
  the version of the crate in the template to it.

## [0.2.2] - 2026-10-26

### Fixed

- 0.2.1 was never published: the release workflow stopped before it, because the crates it is
  released after were not published. This is the same command, built with the crates 0.3.1.

## [0.2.1] - 2026-10-26

### Fixed

- An app whose terminal goes away (an ssh connection that drops) is no longer killed by the
  hangup's `SIGHUP` after its view is over, before the code after `pencere.serve` has run: the
  signal that came a moment after the tty failed found its default action. Once the terminal has
  hung up, `SIGHUP` stays ignored (the `pencere` crate's fix, which the runner is built with).
- `pencere new --lang rust` makes a project on the `pencere` crate 0.3, which has the same fix.

## [0.2.0] - 2026-10-25

### Added

- **The `pencere` command, released for the first time.** It makes apps for
  [pencere](https://github.com/bateri/pencere): programs that show a view in the pane of the
  terminal they run in. An app is a Lua program and a page; `pencere build` makes one executable of
  it, which runs on any machine of its kind with nothing installed, and the same executable, with
  no app inside it, is `pencere`.
  - `pencere new <name> [--lang lua|ts|rust] [--page lua|web]` starts a project: Lua with a page of
    the kit or with a web page (HTML and JavaScript, no npm and no build step), TypeScript or Rust.
    Every project has one layout: the program in `src/program/`, the page in `src/view/` and the
    pictures in `src/assets/`; builds go to `dist/`, and nothing generated is under `src/`.
  - `pencere dev` runs the app in this pane and runs it again when a script changes; when the page
    or a picture changes, the view is closed and shown again without ending the program.
  - `pencere build` makes `dist/<name>`, one file. `--target` makes it for another machine (Apple
    silicon and Intel Macs, Linux on arm64 and x86_64, static, so on any distribution) without the
    toolchain of that machine; a Mac's executable is signed ad hoc. `--web DIR` packs a page from
    the directory a tool built it into (a React page, say), `--name` names the executable and the
    app in its own messages, `-o` says where it goes.
  - A built app runs by itself, and `app --log FILE` sends what it prints, and its errors, to a
    file, since the terminal is under the view while it is up.
- **A page of the kit can be several files.** The page, `src/view/page.lua`, may `require` the
  other `.lua` and `.luau` files of `src/view/` by Luau's own rules (`require("./screens/logs")`,
  `require("../parts/table")`, a directory with an `init.luau`), and nothing outside the view: the
  scripts go into the view's bundle with the paths the page writes them by, typed as scripts, in
  `pencere dev` and in a built app alike. `pencere dev` shows the view again when one of them
  changes, and `pencere build` refuses one that does not compile.
- **How to get it.** One line installs the newest release in `~/.local/bin`
  (`curl -fsSL https://raw.githubusercontent.com/bateri/pencere/main/cli/install.sh | sh`: see the
  README), after checking the file against the `SHA256SUMS` of its release. Each release carries
  the four executables, named `pencere-<version>-<target>`, with their sums; they are built by the
  release workflow, which attests where each was built (`gh attestation verify`).
  `cargo install --git https://github.com/bateri/pencere pencere-cli --locked` builds it from the
  source.
- **What an app can do**, with `require("pencere")` and nothing else to install: `serve` shows the
  view (a page of the kit, a web page with an `access` for what it may reach, or both in the order
  the app prefers) and answers its calls and feeds its topics; `process.spawn` and `process.run`
  start programs; `handoff` gives the terminal to a program, such as the person's shell, and shows
  the view again when it ends; `fs` (with `watch`, which polls nothing), `json`, `hash.sha256`,
  `text`, `regex`, `time`, `os`, `env`, `args`, `path`, `io.write`, `io.read_line` and `exit`.
  There is one thread and one loop for the terminal, the timers and the pipes of the programs an
  app starts; `process.run`, `time.sleep` and `serve` wait without holding it.
- For an app that is a filter in a pipeline, such as a picker: `serve{ filter = true }` shows the
  view on the controlling terminal whatever the standard streams are, so that stdin and stdout stay
  the pipeline's; `io.read_stdin(on_data[, on_end])` reads standard input as it arrives, a piece at
  a time and exactly as written, without holding the app (`:stop()`, `:active()`, `:wait()`);
  `io.is_terminal("stdin" | "stdout" | "stderr")`; `close_view()` ends the view from the app's
  side, so that what was chosen is written with the pane given back; and `process.spawn`/`run`
  with `session = true` start a program with no controlling terminal, for a command that must not
  reach the pane.
- For an app that edits files, such as an editor: `fs.create` (a new file, where nothing is: it
  does not truncate a file or write through a link), `fs.rename`, `fs.writable`, `link` in
  `fs.list`; `process.run` with `raw` (output that is not text, exactly as written) and
  `max_output`; `json.null`; `os.hostname` and `os.username`; `text` (names in the order people
  read them, and a text counted in UTF-16 units); `serve{ icons }` (an icon for each background and
  size).

### Changed

- **`cli-v0.1.0` was not this command.** That release was the TypeScript `@pencere/cli`, which
  this replaces: a TypeScript program shows its view with `@pencere/sdk` now, and
  `pencere new --lang ts` starts one. The command's first release is 0.2.0.

### Security

- A program that `process.spawn` or `process.run` starts runs in a group of its own, and `kill`, a
  `timeout`, `max_output` and the end of the app signal the whole group, so a shell's pipeline does
  not outlive its shell. `max_output` counts the bytes as they are read, line ends included, and
  keeps nothing past the limit. An app that shows nothing and is ended by ⌃C or a hangup asks the
  programs it started to end first, and `on_exit` is told whether the program was ended for saying
  too much.
- `regex` uses an engine that does not backtrack, so a pattern a person typed or a page sent cannot
  hold the app. Back-references and look-ahead or look-behind are refused ("this pattern uses a
  back-reference, which search does not support"); `whole_word` is checked in code around the
  match.
- `pencere build` refuses a Mac runner without the room in its header for the app's section, and a
  Mac's runner is linked with that room, so an app cannot be written over its first functions.
