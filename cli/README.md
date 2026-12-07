# pencere

The command that makes apps for [pencere](https://github.com/bateri/pencere): programs that show a
view in the pane of the terminal they run in. An app is a Lua program and a page, and `pencere
build` makes one executable of it that runs anywhere its kind of machine does.

## Install

The `pencere` command makes, runs and packs an app. It installs with one line, on macOS and Linux:

```sh
curl -fsSL https://raw.githubusercontent.com/bateri/pencere/main/cli/install.sh | sh
```

It puts the newest release of the command in `~/.local/bin` (no `sudo`) after checking the file
against the `SHA256SUMS` of that release, and tells you if the directory is not on your `PATH`.
`PENCERE_INSTALL=<dir>` installs elsewhere and `PENCERE_VERSION=<x.y.z>` a release other than the
newest. The files are those of the releases `cli-v<version>` of the repository
([releases](https://github.com/bateri/pencere/releases)), one for each of macOS and Linux on arm64
and x86_64, named `pencere-<version>-<target>`.

With Rust, `cargo install --git https://github.com/bateri/pencere pencere-cli --locked` builds it
from the source (the program is called `pencere`).

`pencere upgrade` replaces the command with the newest release later (`--check` only looks), checked
the same way; one that Cargo installed is replaced by Cargo (`cargo install … --force`).

A file downloaded with a browser is quarantined by macOS, which will not run it:
`xattr -d com.apple.quarantine <file>` lifts that. A file `curl` fetches, which is what the line
above does, is not.

## Use

```sh
pencere new hello          # a project: src/program/, src/view/, src/assets/
cd hello
pencere dev                # run it in this pane; a change to a file under src/ runs it again
pencere build              # dist/hello, one file
pencere build --target x86_64-unknown-linux-musl     # the same app for a Linux machine
pencere build --no-terminal                          # the smaller kind, see "Building an app"
pencere test               # its tests: the page under a host with no screen (see Testing an app)
```

`pencere new` makes the project in another language, or with another view:

```sh
pencere new hello --lang ts      # the program in TypeScript (--lang rust: in Rust)
pencere new hello --page web     # a web page for the view (a program in TypeScript has one unless --page lua)
```

The same two commands work on a program written in Rust (`pencere new hello --lang rust`, a Cargo
package): `pencere dev` builds it with Cargo and runs it in the pane, shows the view again without
ending the program when the page or a picture changes, and builds and runs it again when anything
else does (outside what its tools keep: what is hidden, `target`, `node_modules`, and the `dist` at
the top); `pencere build` builds it with `cargo build --release` and copies it to `dist/`. The page
is the same page of the kit, in `src/view/`, carried into the program by its build script.

## Building an app

A Lua app is built into one file that needs nothing else where it runs. `pencere build` takes a copy
of the `pencere` command itself (for another kind of machine, the same command made for it: below),
which carries the Lua interpreter, and writes the app's files into
it as a section of the executable: `src/program/`, `src/view/` and `src/assets/`, as they are packed
([Where things go](#where-things-go)). What comes out is `dist/<name>`, and whoever runs it needs
neither pencere nor Lua. A Mac's file is signed ad hoc, in the process; a Linux one is static. The
file is as large as the command, which it is, with what draws the page where a terminal does not
host it; `--no-terminal` makes the smaller kind (below). A program in Rust is built by cargo
instead ([Use](#use)), and none of this is done to it.

- **Two kinds of app.** The command comes with the terminal in it or without it, and the app is a
  copy of the command that built it. With it (the default), an app started in a terminal that hosts
  no views but speaks the Kitty graphics protocol draws its `lua` page there itself (see "In
  other terminals"). The runner carries the interpreter
  the build compiled (no code generator) and the PDF reader. `serve { tui = false }` keeps an app
  from this, and `PENCERE_TUI=0` or `1` does the same or forces it for a person. Without it
  (`pencere build --no-terminal`) the file is smaller and links none of the kit: the app runs
  `fallback`, as a terminal that hosts no views gets from a program that has nothing of its own.
  A command is of one kind (a command built with `--no-default-features` is the one without) and
  copies itself for its own kind, which is what it makes unless `--terminal` or `--no-terminal`
  says the other: the other kind is `pencere-no-terminal-<version>-<target>` of the release, when the
  release carries it, or the file `--runner FILE` names (in a checkout,
  `make runner TARGET=<target> KIND=no-terminal` builds it). The kinds are not for a Cargo package
  (`--no-terminal` is refused for one): that program has the terminal's screen or not by what it
  depends on.
- **Another target without its toolchain.** `--target` fetches the same version's runner of that
  target from the release (`curl`, checked against the release's `SHA256SUMS`, kept in the cache),
  and `--runner FILE` uses one you have. A pencere that is not released, a commit of it, has no
  runners to fetch: `make runner TARGET=<target>` in a checkout of it builds one into
  `target/runners/` (Docker for Linux, a Mac for macOS).

## Releasing an app

A terminal that follows an app on its person's behalf ([`spec/draft/apps.md`](../spec/draft/apps.md)) needs two files beside
the executable of each target: `app.json`, which names the release and the file and digest of every
target, and `app.json.sig`, the author's signature over it. Two commands make them:

```sh
pencere key                # once: makes the signing key, or prints the public half of the one there is
pencere dist 0.2.0         # dist/: a file per target, SHA256SUMS, app.json and app.json.sig
```

`pencere key` writes the secret half to `~/.config/pencere/signing.key` (readable by you alone,
never inside a project, never over a key that is there) and prints the public half, which is what
`app.json` names in `key`. **Keep a copy of the secret half somewhere safe**: whoever has it can
release as you, and when it is lost the people who follow your app are asked again before they
follow a release signed with another key. `--key FILE` or `PENCERE_SIGNING_KEY` name another file.

`pencere dist VERSION` makes the executable of every target as `pencere build` does (a Lua app), or
takes the ones you have made: `--files DIR` names a directory that has `<name>-<version>-<target>`
for each target, which is how a Rust program is released, since each target is built on its own
machine. A target may have a second file, `<name>-no-terminal-<version>-<target>`, the program
built without a terminal in it (smaller, for a terminal that draws the page itself): `SHA256SUMS`
names both, and `app.json` names the one without a terminal for the target, the only one otherwise.
The files, `SHA256SUMS`, `app.json` and `app.json.sig` are written to `dist/` (to `DIR`,
with `--files`). What the release needs, the protocol versions and the kinds of view, is not typed:
`dist` starts the file of this machine's target (the one `app.json` names for it: the one without a
terminal where there is one) on a pty of its own, in an empty folder with a home of its own, reads
the `hello` the program sends as it starts and ends it. `--describe-args` gives a program that needs
arguments to start the ones it needs, and `--describe-with FILE` names another program to ask when
this machine's target has no file.

`--opens file,folder,url` says in `app.json` that the program takes the path of a file, the path of
a folder, an `http` or `https` address, or several of them, as its last argument, with `+LINE` before
a file's path when a line is meant, so that a terminal can offer the program for what a person opens. Without it the member is not written
and the release is the same file as before.

The files are expected at `https://github.com/<owner>/<repo>/releases/download/v<version>/` of the
repository's `origin` (`--tag` changes the tag, `--base` the whole address). The earlier releases
that `app.json` lists are made from the `app.json` the repository released before (its
`releases/latest/download/app.json`, or `--previous ADDRESS-OR-FILE`; `--previous none` for a first
release); one signed with another key stops the command. `dist` does not upload anything:
attach all of its files to the release.

## Where things go

```
hello/
  src/
    program/    the program: app.lua, and the modules it requires
    view/       the page: page.lua (a page of the kit) or index.html and its scripts (a web page)
    assets/     the pictures and icons the app ships
  README.md  .gitignore
  dist/         what is built; nothing generated is under src/
```

Every path an app writes is a path of the packed app, which is the shape the three directories
make once the app is built (and the shape `pencere dev` reads them in):

| in the project           | in the app           | the app names it                                                        |
| ------------------------ | -------------------- | ----------------------------------------------------------------------- |
| `src/program/app.lua`    | `app.lua`            | the script that starts the app                                          |
| `src/program/api/x.lua`  | `api/x.lua`          | `require("api.x")`                                                      |
| `src/view/page.lua`      | `view/page.lua`      | nothing: `serve` shows what `view/` has                                 |
| `src/view/screens/x.lua` | `view/screens/x.lua` | `require("./screens/x")`, in the page                                   |
| `src/view/index.html`    | `view/index.html`    | nothing: the same                                                       |
| `src/assets/icon.png`    | `assets/icon.png`    | `icon = "assets/icon.png"`, `b.image("assets/icon.png")`, `app.read(…)` |

A program does not name its view: `serve{}` shows what `view/` has, a page of the kit if there is a
`page.lua` and a web page if there is an `index.html` (both: the page of the kit to a terminal that
draws views itself, the web page to the others). `view/` and `assets/` are the page's and the
pictures' at the top of the app, so a directory of `src/program/` cannot be called either.

A page of the kit can be split into files. `page.lua` is the script; it may `require` the other
`.lua` and `.luau` files of `src/view/`, by Luau's rules for requiring by string, with paths
relative to the file that asks: `require("./screens/logs")` is `src/view/screens/logs.lua` (or
`logs.luau`, or `logs/init.luau`), and `require("../parts/table")` goes up a directory. The view
reaches nothing outside its own files: a path out of `view/`, an absolute path or a file that is not
a script is an error in the page, with the path in it. Each file runs once. (That is the page's
`require`; the program's own, `require("api.files")`, loads the modules of `src/program/`.)

A page that a tool builds (a React page, say) is packed from where it is built, and not from
`src/view/`: `pencere build --web dist/view`. The name of the app, which is the executable's and
the one the app's own messages carry, is that of the directory unless `--name` says another.

`pencere build <dir>` takes a directory that is not laid out so, the simple form: an `app.lua`
with the modules, a `page.lua` or a `web/` directory, and `assets/`, as they lie in the directory,
and `serve` finds them there. It is what to write for an app of a script and a page.

## An app

An app is two parts in two places. The program (`src/program/`) runs where the app was started, on
this machine or on the server reached with ssh, with the rights of whoever started it ([What it is,
and is not](#what-it-is-and-is-not)): it reads files, runs commands and keeps what the app knows. The
page (`src/view/`) runs in the terminal, on the machine of the person looking at it, in a sandbox: it
draws and answers keys at once, and reaches nothing but its program. The page asks with
`pencere.call` and listens with `pencere.subscribe`; the program answers with the `calls` and
`topics` of `serve`. So a page that needs a file or a command asks its program for it.

`pencere new` starts an app like the first one of [the repository's README](https://github.com/bateri/pencere/blob/main/README.md#a-first-app-in-three-languages),
in Lua: the program is `src/program/app.lua` and the page it shows `src/view/page.lua`.

`require("pencere")` is all an app has:

|                                                                                                                           |                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                |
| ------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `serve{ page, web, views, assets, access, title, program, icon, icons, takes, filter, calls, topics, on_host, fallback }` | shows the view and waits until it is over; returns how it ended (`shown`, `ended` or `reason`, `status`). `takes` (`{ "url", "file", "folder" }`) says what the app takes while it runs: the view subscribes to the topic `pencere.take` and is pushed each thing the terminal hands the app, `{ url = }`, `{ file =, line =, column = }` or `{ folder = }`. `calls` answer with a value or `error({ code =, message = })`; they get `call:progress(done, total, note)` and `call.cancelled`. `topics` get `sub:push(value)`, `sub:on_end(fn)`, `sub.cancelled`. `filter = true` is for a program in a pipeline: the view is shown on the controlling terminal and not on stdin and stdout, which stay the data's. What the view is: see below |
| `process.spawn{ argv, cwd, env, input, raw, session, max_output, on_stdout, on_stderr, on_exit }`                         | starts a program (no shell reads `argv`) in a group of its own (with `session = true`, in a session of its own, which has no controlling terminal: it cannot open `/dev/tty`), so that what is sent to it reaches everything it started; its output comes a line at a time; `max_output` (bytes, line ends included) ends a program that says more, and `on_exit(code, signal, overflowed)` says it did; `child:kill(signal)`, `child.pid`                                                                                                                                                                                                                                                                                                     |
| `process.run{ argv, timeout, raw, max_output }`                                                                           | waits for it and gives `{ code, signal, ok, timed_out, overflowed, stdout, stderr }`; the app's other work goes on meanwhile. `timeout` and `max_output` end the program and whatever it started (a shell's pipeline too). `raw` is for output that is not text (a list ended by NUL): it comes exactly as written                                                                                                                                                                                                                                                                                                                                                                                                                             |
| `host()`                                                                                                                  | the terminal the app runs in, as it named itself: `{ name, version }`, or `nil` where it named none and while no view is served. `serve{ on_host = fn }` calls `fn(host)` when it is first known and each time a terminal that starts the view again is another one. See below                                                                                                                                                                                                                                                                                                                                                                                                                                                                 |
| `handoff{ argv }`                                                                                                         | gives the terminal to a program and takes it back when it ends; see below                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                      |
| `close_view()`                                                                                                            | ends the view the app is showing, from the app's side, as the app's end does; `serve` then returns (`ended` is `"program"`). See below                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                         |
| `fs`                                                                                                                      | `read(path)` gives the bytes; `write(path, data)`, `append(path, data)`; `create(path)` makes an empty file only where nothing is (never truncates, never writes through a link); `rename(from, to)`; `list(dir)` gives `{ name, kind, size, link }` for each entry, by name; `stat(path)` gives `{ kind, size, modified }` (seconds), nil where nothing is; `exists(path)`, `writable(path)`; `mkdir(path)` with the directories above it; `remove(path[, { recursive }])`; `cwd()`; and `watch(dir, fn)`. A `kind` is `"file"`, `"dir"` or `"other"`, a relative path is from `cwd()`, and a failure is a table (see below) that names the path; a name is the bytes it is, text or not                                                      |
| `json`                                                                                                                    | `encode`, `decode`, `object()` (an empty table that is sent as `{}`), `null` (sent as `null`)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                  |
| `hash.sha256(data)`                                                                                                       | 64 hex digits                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                  |
| `text`                                                                                                                    | `compare(a, b[, tie])` (the order names are listed in: `file9` before `file10`, `a` beside `A`), `units`, `index`, `wire_size`, `wire_fit` (a text counted in UTF-16 units, as a page counts it; `wire_size` is the size the protocol counts a message by, the text's UTF-8 before any escape; they read the bytes they are given, a run of bytes that is not UTF-8 is one character, and each asks for no more of the text than it needs), `valid`, `lossy`                                                                                                                                                                                                                                                                                   |
| `regex.new(pattern, { ignore_case, whole_word })`                                                                         | a pattern a person typed: `:find(text[, init])` gives `first, last` as `string.find` does (a negative `init` counts from the end); groups, `\|`, repeats, `\d \w \s \b`, `\p{L}`, `(?i)`; no back-references and no look-ahead or look-behind (the pattern is refused with the words for it), so no pattern can hold the app; `whole_word` means no letter, digit or `_` beside the match; `regex.escape(text)`; a pattern that is not one raises                                                                                                                                                                                                                                                                                              |
| `time`                                                                                                                    | `now`, `monotonic`, `after`, `every` (timers with `:cancel()`), `sleep`                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                        |
| `os`, `env`, `args`, `path`, `app`                                                                                        | `os.home()`, `os.tmpdir()`, `os.hostname()`, `os.username()`, `os.platform`, `os.arch`; the environment (read); the arguments; path functions; the files the app came with                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                     |
| `io.write(text)`, `io.ewrite(text)`, `io.read_line(prompt)`                                                               | the terminal's own text, for the interface an app shows where there is no view (`print` goes to the log when there is one)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                     |
| `io.read_stdin(on_data[, on_end])`, `io.is_terminal(stream)`                                                              | standard input as it arrives (see below), and whether `"stdin"`, `"stdout"` or `"stderr"` is a terminal                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                        |
| `exit(code)`                                                                                                              | ends the app                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                   |

What goes wrong on the machine is raised as a table `{ code, message, path, errno, at }` (`path` and `errno` where
they apply, `at` the byte of a text that could not be read), whose `tostring` is the message. The `code` is one of
`not-found`, `exists`, `denied`, `not-a-directory`, `is-a-directory`, `not-empty`, `cross-device`, `space`, `busy`,
`io`, `broken-pipe`, `timeout`, `invalid`, `unsupported` (and the view's: `ended`, `bad-params`, `internal`, and the
terminal's own for `files`). `pencere.failure(code, message[, fields])` makes an app's own failure; a call of the view
that raises one answers the view with its `code`. A mistake of the one who calls (an option a function does not read,
an argument too many, a wrong kind of argument) is an error in words that name the function and the line. A text that
is not UTF-8 cannot go to the page or to `json.encode`: `text.to_wire(bytes)` makes it text and `text.from_wire(text)`
makes the bytes of it again. The module and its tables cannot be written to.

## The view: a page of the kit, a web page, or both

```lua
pencere.serve { calls = ... }                              -- what src/view/ has: page.lua, index.html, or both
pencere.serve { page = "view/page.lua", calls = ... }      -- only this script of the kit's page API
pencere.serve { web = "view", calls = ... }                -- only this directory of HTML, JavaScript and CSS (index.html is the entry)
pencere.serve {                                            -- either: the terminal takes the first it can show
  views = {
    { kind = "lua" },                                      -- view/page.lua
    { kind = "web", access = { connect = { "https://api.example.com" } } },  -- view/
  },
  calls = ...,
}
```

`page`, `web` and a view's `dir` are paths of the packed app (the table above); a view's `page` and
`dir` default to the `view/page.lua` and `view/` the app has.

A terminal that draws views itself shows the page of the kit in its own font and theme; one that has
a web view shows the web page; one that has neither gets the page of the kit drawn by the app itself,
as pictures in the terminal it was started in, where that speaks the Kitty graphics protocol (see "In
other terminals"), and only where that cannot
be done (no terminal at all, no page of the kit, `tui = false`, an app of the other kind) is
`fallback` run. A web page may reach the
network only where `access` says (`connect`, `resources`, `frames`, `base` as lists of origins, and
`permissions` such as `"camera"`), and the person is asked first. `pencere new <name> --page web`
makes a Lua program with a web page: `src/program/app.lua`, `src/view/index.html`,
`src/view/app.js` and `src/view/pencere-page.js`, which is the SDK's bridge between a page and its
program, one file with no dependencies (it is the SDK's, taken when the command is built, not
written by hand). There is no npm and no build step. `pencere dev` shows the page again when a file
under `src/view/` changes, and `pencere build` packs the directory into the executable. A page
that is built by a tool is run and packed from its build directory: `pencere dev --web dist/view`,
`pencere build --web dist/view`.

## In other terminals

A terminal that hosts pencere draws an app's view itself, in its own font and theme. Most terminals
do not host it yet, and an app is started in them all the same: what the person sees depends on what
their terminal can do, and the app is the same file in every one of them.

What each terminal can do:

| Terminal                                  | pencere | Kitty graphics |
| ----------------------------------------- | :-----: | :------------: |
| [bateri](https://bateri.dev)              |    ✓    |       ✓        |
| [kitty](https://sw.kovidgoyal.net/kitty/) |         |       ✓        |
| [Ghostty](https://ghostty.org)            |         |       ✓        |
| Rex                                       |         |       ✓        |
| tmux, screen                              |         |                |

Where the terminal hosts pencere, it draws the view itself: a `lua` view or a web page. Where it only
speaks the Kitty graphics protocol, the app draws its `lua` view itself and sends it as pictures, if it
is of the kind that has the terminal (which `pencere build` makes unless told otherwise) or a Rust
program that serves with `pencere-tui`. In tmux or screen, and in a terminal that does neither, the app
runs its `fallback`, which prints text. A terminal that is not listed shows the view drawn by the app where it
speaks that protocol.

So an app can be released today, and the same file shows its view as terminals come to host pencere.

### What changes over Kitty graphics

It is the same page, with its handlers and its program, the mouse, the keyboard and the colours of
the terminal's theme. What a terminal that hosts pencere does for a page, the app does here, and the
person notices it where this table says:

| On the page                          | Works   | Over Kitty graphics                                                                                                                                          |
| ------------------------------------ | ------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| The words                            | in part | In the faces installed on the machine the app runs on (over ssh, the server), or in the ones the app carries (JetBrains Mono and Inter) where it finds none. |
| Pictures and PDFs                    | yes     | Drawn as in a terminal that hosts pencere.                                                                                                                   |
| Canvas                               | yes     | Drawn as in a terminal that hosts pencere.                                                                                                                   |
| Motion                               | no      | A change is drawn where it comes to rest, as under Reduce Motion: every frame that moved would be a picture to send.                                         |
| The editor                           | yes     | Typing, a selection and a paste; `Ctrl+Shift+C` copies the selection.                                                                                        |
| Keys                                 | in part | A terminal has no ⌘ key: a ⌘ shortcut with a letter is `Ctrl+Shift` and the letter, and `Ctrl+C` ends the app.                                               |
| Commands                             | in part | Their keys work, and no list of them is shown.                                                                                                               |
| A menu                               | in part | A framed list over the page.                                                                                                                                 |
| A link                               | in part | Shown on the bottom row; `Enter` opens it in the person's browser, and over ssh it is put on their pasteboard instead.                                       |
| Opening and saving a file            | in part | The panel that chooses a file is one line for its path (`Tab` completes it).                                                                                 |
| A file dropped or pasted on the page | no      | The terminal gives the page no file: the person opens one in the panel.                                                                                      |
| Carrying out of the view             | no      | Nothing is dragged out of the window.                                                                                                                        |
| A browser                            | no      | Its room says "This terminal cannot show a browser."                                                                                                         |
| A view that is a web page            | no      | Not drawn.                                                                                                                                                   |
| Sounds                               | no      | Not played.                                                                                                                                                  |
| Vibration of the trackpad            | no      | None.                                                                                                                                                        |
| The screen reader                    | no      | Not told what the page is.                                                                                                                                   |

Every key that changes the page goes to the app, and the pictures of what changed come back: so over a
distance it waits for the round trip, as terminal text does, where a terminal that hosts the view
answers the key itself ([the measurements](https://pencere.dev/performance#other-terminals)).

### Who chooses

The app can keep from it: `serve { tui = false }` runs the `fallback` wherever the terminal hosts no
view, and `pencere build --no-terminal` makes the smaller kind of app, which never draws its view
itself (see "Building an app"). The person can too: `PENCERE_TUI=0` keeps the app from drawing
it, `PENCERE_TUI=1` has it drawn without asking the terminal, even in one that hosts views, and
`PENCERE_TUI_THEME=light` gives the colours of a light terminal that does not say its own.

### Seeing it

Run `pencere dev` in kitty: the app draws its view there itself, as the file `pencere build` makes
will. In a terminal that hosts pencere, `PENCERE_TUI=1 ./dist/<name>` has the app draw it the same way.

### In Rust and TypeScript

A program in Rust draws its `lua` view itself, over the Kitty graphics protocol, with
`pencere_tui::serve` in place of
`pencere::serve` ([`pencere-tui`](../host/tui/README.md)). A program in TypeScript has no such screen:
where the terminal hosts no view, it runs its `fallback`.

## Files that change

`fs.watch(directory, function(changes) … end)` calls the function with the files that changed under
the directory (and below it; `{ recursive = false }` for the directory alone): `{ path, kind, dir }`
each, `kind` being `created`, `modified`, `removed`, `renamed` or `other`. The system tells (FSEvents
on a Mac, inotify on Linux); nothing is polled, and an app whose files do not change is not woken.
`watch:stop()` stops it.

## Files with the view

A page of the kit can show files and take them, and its bytes never pass through it (the protocol,
Sections 8.8 to 8.10; a terminal that opens `lua`). The page gets handles; the program, with
`pencere.files`, moves the bytes:

- **Showing a file.** `files.attach(path)` (or `files.attach_data(bytes)`) reads it once, gives it to
  the view and returns the name the page draws it by: `pencere.image(name)` on the page. A file the
  view has, or the terminal still holds, is not sent again; `files.detach(name)` lets it go. A view
  shown again needs its files again.
- **Taking a file.** The person drops a file on the page, pastes one, or chooses it in the Open
  panel the page asks for (a reply's `pick = true` to a press, a key, a menu pick or a command); the
  page is told `{ type = "files", source =, files = { { handle =, name =, size =, type = }, ... } }`,
  draws an image by `"file:" .. handle`, and passes the handle to its program, which calls
  `files.receive(handle, path, { progress = function(bytes) end })`. The file is written beside
  `path` as `.<name>.pencere-part` and renamed at the end; a `progress` that returns `false` gives it
  up, and a part that is not finished is deleted, ⌃C and a closed view included. The name is the
  person's: `files.safe_name(name)` keeps its last part, with nothing a path could be made of.
- **Giving a file.** The page asks for the Save panel (`save = { name =, type = }`), is told `saving`
  with the handle of the place the person chose, and passes it on; `files.send(handle, path)` writes
  the file there.

Each waits without holding the loop, and runs once the view is up (in a call of the view, or after
it). A failure is raised as `{ code =, message = }` (the terminal's `limit`, `gone`, `order`, …;
`unsupported` before the terminal took the view's open), which a call of the view answers the view
with. `examples/files-lua` does all three; a test plays the person with `give_files`,
`drag_files_over`, `panel`, `choose_files` and `choose_place`, and the program's files with
`test.open{ attach = { bytes } }`.

## A filter in a pipeline

A program that sits in the middle of a pipeline (`… | tool | …`) has the data on stdin and writes it
on stdout, and shows its view on the controlling terminal: `serve{ filter = true }`. A program must
decide this itself, with a flag or a mode of its own, and not guess it from whether its streams are
terminals (a pipeline and a program started by another program look alike from inside).

```lua
local pencere = require("pencere")
local chunks, done = {}, false
pencere.io.read_stdin(function(bytes)           -- as it arrives: pieces of up to 64 KiB, exactly as written
  chunks[#chunks + 1] = bytes                   -- the view is up and answering while the data comes
end, function() done = true end)                -- the input has ended
local keep
pencere.serve { filter = true, calls = {        -- the view on the controlling terminal
  rows = function() return { size = #chunks, done = done } end,
  choose = function()                           -- the person has chosen
    keep = true
    pencere.time.after(0, pencere.close_view)   -- after this call's answer has gone
  end,
} }
if keep then pencere.io.write(table.concat(chunks)) end   -- the pipeline's data goes on only now
pencere.exit(keep and 0 or 1)
```

`io.read_stdin` reads one piece in a turn of the loop, so the app's calls, timers and processes are not
held back by a slow writer or starved by a fast one. The function is called for each piece in order and
should not wait. `reading:wait()` waits for the end of the input, for a program that shows no view;
`reading:stop()` ends the reading early and tells the writer the pipe has no reader, as `head` does.
`pencere.close_view()` ends the view when the program has what it came for: the terminal takes it
down and gives the pane back, the `serve` that showed it returns, and the program writes its result
to stdout with the pane its own again. Ask for it after the answer of the call that decided it has
gone (`time.after(0, pencere.close_view)`), or the page loses its answer with the view.
`io.write` writes to stdout exactly what it is given and waits until it is taken, so a full pipe slows
the program down; a program whose reader has gone is told by the error of `io.write`. The runner reads `--log FILE` and
`--` before the app's own arguments; everything else on the command line is the app's.

## Which terminal this is

The terminal names itself when it answers the program's first question, and `pencere.host()` gives it:
`{ name, version }`, where `name` is the product's, in lower case (`"bateri"`), the same on every
channel, to be compared as it is, and `version` is the terminal's own text, to be compared for
equality and no more. `serve{ on_host = function(host) … end }` is called when the terminal is first
known and again when a terminal that starts the view again is another one (it was updated; another
computer took the pane up); it is called on the app's own loop once the terminal is known, when the view
may be open already, so write what it says to the log, not to the terminal. `host()` is `nil` where the
terminal named none, where no pencere terminal answered (the runner draws the view itself), and while no
view is served, and none of that stops anything.

What a terminal can do is not asked of its name (a page asks the kit's `pencere.has`), and work only
one terminal does is not a message of pencere: run the terminal's own command, and look that it is
there, because the name says which terminal answered and not what is installed where the app runs.
The page is not told; it asks the program with a `call` of its own.

```lua
local pencere = require("pencere")

local function beside(command)
	-- `bateri split -- COMMAND` runs COMMAND in a pane beside this one.
	local host = pencere.host()
	if host and host.name == "bateri" then
		return pencere.process.run({ argv = { "bateri", "split", "--", command } }).ok
	end
	return false
end
```

`pencere host` says it from a shell: `<name> <version>` on the standard output, nothing shown in the
pane, and where there is no pencere host in the terminal, a sentence on the standard error and the
status 1 (2 where the question itself failed, 130 for ⌃C). It asks the terminal of the person, so `$(pencere host)` works too.

## Giving the terminal to a program

`pencere.handoff { "zsh", "-l" }` closes the view, gives the terminal to the program as a shell
gives it to a command (the screen the person had, the program in the foreground), and when the
program ends takes the terminal back and shows the view again: the same `serve`, from the files as
they are then. It gives `{ code, signal }`. It needs a terminal that can close a view at the program's
request; an editor that opens the person's shell in its pane is the use. The loop waits while the
program runs.

Everything an app runs is a coroutine on one thread: a call of the view, a timer, a process's
output. A function that waits (`process.run`, `time.sleep`, `serve`) suspends only its own, so a
slow `docker stop` does not freeze the stats that are coming in. The calls and the subscriptions of
the view start in the order the view made them, and none waits for another's answer: an `edit`
the view sent after another is begun after it. Other `.lua` files
of `src/program/` are modules (`require("api.files")` is `src/program/api/files.lua`), and the
files of `assets/` go to the page of the kit with it.

`print` and the errors of a built app go to the terminal, which is under the view while it is up:
run it with `--log FILE` to read them in a file. `pencere dev` does that by itself (`.pencere/log`).
What the page prints (`print` and `warn` in a script of `view/`) comes to the same place, behind `view: `
(`view: warning: ` for `warn`), so that one file tells the program's words from the page's.

## Testing an app

```sh
pencere test                      # every test/**/*_test.lua of the app
pencere test test/page_test.lua:12 --grep clock --reporter tap --junit report.xml
```

A test is Lua that opens the page of the app under a host with no screen — the page engine, its
editors and the kit's interpreter, laid out and scrolled as a terminal does, with a clock the test
moves — and does to it what a person does, looking at what it shows. It needs no browser, no
terminal and no Node. `pencere test` runs the app's tests with `pencere-test`, a program of its own
(it hosts the view under no terminal and links the kit with its code generator, which the command
copied into every app does not): the one beside this command, or
this version's release file (fetched once, checked against `SHA256SUMS`, kept), or the one
`PENCERE_TEST` names. `pencere new` makes a project with its first test.

```lua
local test = require("pencere.test")
local expect = test.expect

test("the button shows what the program answers", function()
	local page = test.open({
		calls = { hello = function(params) return { message = "Hello, " .. params.name .. "!" } end },
	})
	expect(page):to_say("Press the button.")
	page:get_by_role("button", { name = "Greet" }):click()
	expect(page):to_say("Hello, pencere!")
	expect(page):to_have_called("hello", { name = "pencere" })
end)
```

- **The program of the page** is a stand-in made of the calls the test answers (`calls = { m = fn }`;
  a call with no handler waits for `page:answer(m, result)`, and `page:push(topic, value)` speaks to
  what the page listens to), or the app's own: a Lua program runs in the test's process, in its
  own environment (`env`, `cwd`, `args`; the test's process is never touched), a Cargo package is
  built once and run on a pty, and any other (`command = { "deno", "run", "-A", "src/program/main.ts" }`)
  is run on a pty as a terminal runs it. A page with a program of its own is looked at again until it
  shows what is expected (`within`, 5 seconds); with a stand-in, what is expected is there or not. The
  program is told it runs in a terminal named `pencere-test`, which no program treats as its own, so
  that one that shuts something off for a name it does not know fails its own test;
  `test.open({ host = { name = "bateri", version = "0.9.1" } })` plays another terminal, for the branch
  that looks at the name.
- **What the page prints** (`print`, `warn`) is `page:logged()`: the lines in order, each `{ level =, text = }`, as
  the page said them to its program, whichever program that is; they are not among `page:calls()`. A
  program of the app's own writes them to its log behind `view: `, which `page:log()` reads.
- **The terminal starting again**: `page:restart()` plays a terminal that starts the page again while
  its program runs on (it was updated, or the pane moved to another computer). The page is opened
  anew with the same options and the same program, and what the page left with its program
  (`pencere.keep`) is given back when the new page asks. `page:restart_after_failure()` plays the
  program showing the page again after it failed: the `pencere.kept` of the new page says `failed`.
  A stand-in (`calls`) holds what the page leaves as a program's library does, and gives it back the
  same way; neither `pencere.kept` nor `pencere.keep` is among `page:calls()` unless asked for by name
  (`page:calls("pencere.keep")`). A program on a pty fails the test, as `page:reopen()` does.
- **Finding things** as a person does, not by the page's own names: `get_by_text`, `get_by_role`
  (button, field, editor, link, checkbox, heading …), `get_by_field` (a field by its label or its
  hint), `get_by_label` (by its label alone), and `get_by_id` for what the page names. A locator looks again when it is used, wants exactly one match, and says what is on the
  page when there is none; `:nth(i)`, `:first()`, `:last()` and `locator:get_by_…` narrow it. Words,
  labels and names match as a part, in either case (`get_by_text("save")` finds "Save changes", and a
  role's `name = "Item 1"` finds "Item 10" too); `{ exact = true }` wants the whole of them, as
  written (`get_by_role("checkbox", { name = "Item 1", exact = true })`).
- **Doing**: `click`, `double_click`, `right_click`, `hover`, `drag_to`, `wheel`, `fill`, and `press("cmd+f")`,
  `type`, `paste`, `compose` for the keyboard; `advance`, `step`, `idle` for the clock, which
  only the test moves (the page's; the program's is the machine's); `idle` goes on until nothing moves that
  comes to an end, and does not wait for what spins. `fill(text)` writes into the field a locator
  finds, however it finds it, and the page is told it as when a person types it; a locator that finds
  no field, or two, is refused with what it found.
- **Looking**: `expect(page):to_say`, `to_have_called`, `to_have_subscribed`, `to_have_link`,
  `to_have_focus`; `expect(locator):to_exist`, `to_have_count`, `to_be_checked`, `to_have_value` …;
  `expect(value):to_equal` (with the difference), `to_contain`, `to_match`, `to_throw`. `.never` turns
  any of them round. `to_have_value` is a field's text (`""` where nothing was written) or the value
  a progress or a slider shows; a thing with neither fails. A test reads a secret field's text, and
  the reading and a failure's report keep it hidden.
- **A call with a dot** fails the test at its line: expectations, locators and the page are called
  with a colon, `expect(x):to_equal(y)` and `page:says("done")`.
- **Structure**: `test.describe`, `before_each`, `after_each`, `test.skip`, `test.only` (refused when
  `CI` is set), `{ timeout = }`, `test.temp_dir()`, and a test file's helpers in `test/`, found before
  the program's own modules.
- **A failure** says where, what the page said, and keeps the page: a picture
  (`.pencere/test/<file>/<test>/page-1.png`, each character a box, the same on every machine), its
  words, its messages and what the program printed. `GITHUB_ACTIONS` makes it an annotation; `--junit`
  writes a report the CI systems read, with the pictures attached.
- **A test that never ends** is cut off at its timeout (30 seconds, `--timeout`), and a file whose
  process dies costs that file; the files run on `--jobs` workers.

An app of the simple form (its files packed as they lie) does not pack `test/`, so a program module
of that form cannot live in a directory of that name.

### Every function

Every function a test can call, with what it takes and what it gives back, is in
[the test API](https://pencere.dev/kit/test-api), made from the comment above each where it is
defined (`host/test/src/api.lua`).

### How the page is read, and how it is built

- **`page:reading()`** is the page's [reading](../kit/spec/reading.md): what an agent reads of it, an
  element a line with a name to point at. A test keeps it in a file and sets the reading against it,
  so that a change of what is read shows as the change of that file.
- **`page:audit()`** is [what is wrong with the page](../kit/spec/reading.md#what-is-wrong-with-a-page),
  a line each, and empty where the page is read well: `expect(page:audit()):to_equal({})`.
- **How the page is built** is `page:inspect()`: every element of the page as its last frame left it,
  the ones with no name too, as a table (`size`, `elements`, `items`, `frames`). An item has its place
  in the tree the page wrote (`path`, the child's number at each step from 1 as Lua counts; none for an
  element that is going out), the `name` a reading gives it (`page:reading()`), its `shape`, `rect` and
  `clip` in the host's points, `padding`, `scroll`, the `placing` the page wrote (margin, flex and grid, sizes),
  `hidden`, `overlay`, `exiting`, its `parent` (a place in `items`) and what a screen reader says for it
  (`said`). `page:inspect_text()` is the same as the text an agent reads, indented by depth, and
  `page:inspect_at(x, y)` the topmost element that shows at a point, named or not (it does not turn
  the measuring on). `frames` is what the
  last frames that did something cost: `elements`, `renders` (pages the script made), `layouts`, `layout_ms`,
  `paint_ms` and each call into the script (`script = { { kind =, ms = } }`). Costs are measured from the
  first `page:inspect()` or `page:measure(true)` on, and cost nothing before; they are real time on the
  machine, to set one run against another, not a number to hold the page to. The value of a secret field is in
  none of it.

## With an agent

An agent can write an app, run it and check its work from the command line, as a person does:

- **What it reads first.** The kit is new, and a model knows nothing of it until it reads it:
  [pencere.dev/llms.txt](https://pencere.dev/llms.txt) lists every page of this documentation, each
  as Markdown.
- **How it checks its work.** `pencere test` opens the page with no screen and does to it what a
  person does, and a failure leaves the page's picture, its words and what the program printed in
  `.pencere/test/` ([Testing an app](#testing-an-app)).
- **What it sees of a page.** The page's [reading](../kit/spec/reading.md): an element a line, with a
  name to point at, and the audit of what is wrong with it.
- **The app as it runs.** A terminal can let an agent read the view of a running app and use it; in
  [bateri](https://bateri.dev) that is `bateri view`.

To start one, paste this into an agent and write after it what the app is to do:

```text
Build a pencere app for me. pencere is new and you have not seen it: read
https://pencere.dev/llms.txt first, then the pages it lists as you need them,
and do not guess its API. Start with `pencere new`, write tests for what the
app should do, and run `pencere test` until they pass. If `pencere` is not
installed, stop and tell me how to install it. When the tests pass, tell me
the command that runs the app, and what you looked for in the pages and did
not find.

The app I want:
```

## What it is, and is not

- **An app is a program.** It runs with the rights of whoever starts it, as any program does:
  it reads and writes files, starts programs, and sees the environment. Nothing in it is
  sandboxed; the _view_ is (it reaches nothing but its program). There is no network client in the
  standard library — a program that wants the network runs `curl`, and the person can see which.
- **Other languages need nothing of this to run.** The protocol is bytes; the TypeScript SDK
  (`@pencere/sdk`, `deno compile`) and the Rust library (`pencere`) are the same program in other
  words, and `pencere new --lang ts|rust` starts one. For a Rust program `dev` and `build` are a
  convenience over Cargo, which does the compiling: the runner is not in it.

The specification is [here](https://github.com/bateri/pencere/blob/main/spec/draft/pencere.md).
Apache-2.0.
