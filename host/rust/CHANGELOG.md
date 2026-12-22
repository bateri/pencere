# Changelog

All notable changes to the `pencere-host` crate (published as `pencere` until its first release
under this name) are recorded here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/) and the crate follows
[semantic versioning](https://semver.org/).

## [Unreleased]

### Changed

- **Breaking: what a kit view asks to open is one call.** `Session::module_open(target, outside, by_person)` takes the place of `module_link`, for an address, a file or a folder. What the person asked for is an `Action::Open`, opened with no question; an address the page asked for of itself is an `Action::OpenLink`, which now has `outside`.
- **Source-breaking for an embedder that matches these field by field**: `Action::FinishFolder` has the field `left`, and `Action::ReadFile` and `Action::StageFile` the field `carried`. Add the field or `..`.
- **A terminal is told when it refuses an `open`.** An `open` that carries the token the terminal gave and is refused before a view runs (`screen`, `manifest`, `limit`, `unsupported`, `policy`) is an `Action::Ended` too: `Ended::Failed` with the refusal's code and `ran` false, as an open that ends for its files already was. A terminal that offered a restart learns from it that the program will not open its view again. An `open` with another token, and one that finds a view under way, tell the terminal nothing, as before.

### Added

- **`Session::offer_folder_read`, `grant_folder`, `folder_listed`, `folder_opened`, `Action::ListFolder`, `OpenInFolder`, `LetGo` and `FinishFolder::left`**: the terminal lets the program read the folder the person gave (specification §8.14): the session rules a `list`, an `open-file` and a `forget` (paths by the rule of §8.12, how many are out at once, the size of a page), the embedder lists and opens in the folder and answers, and `finish.left` reaches it with the last `finish` of a folder the program sent. A `forget` answers what is out for what it lets go of, a `read` (`data` with `handle`) and a `stage` (taken back, told `cancelled`) as well as a `list` and an `open-file`. What the rule refuses of a page (a kind it does not know, a link's target it does not take) is left out and said with the last page, a page that is not the last and has no entry left is an `io`, and an `open-file` that is out for a folder let go of is let go of with it (`Action::LetGo` names the file the embedder was asked to open). `finish.left` is held to the paths of the rule and to reasons of one word before it reaches the embedder. The feature `folder-read` is told in `welcome` only where the terminal offers it.
- **`Session::offer_here`, `here_token`, `here_said`, `offer_lend`, `grant_lend`, `forget_lend`, `grant_carried` and `Action::Lent`**: the terminal tells the programs of its views apart by machine (the proof is the programs', §4.11), asks a program for the path of what the person carried (`lend` and `lent`, §8.13) and reads a file carried from another view by its handle (`Action::ReadFile::carried` and `Action::StageFile::carried`).
- **`Session::grant_dropped_folder`** makes the place of a folder an application asked for of a drag out of the view; the program writes its tree into it (`Action::MakeEntry`, `FinishFolder`, `AbortFolder`, answered by `entry_made` and `folder_finished`), each file a place like any other. `entry_made` says the name a link landed under, `MAX_PENDING_MAKES` bounds the `make`s unanswered, and `held` counts what the session keeps of a view's files. `offer_folder_write` offers the feature `folder-write`.
- **`pencere_host::carry`** is the rule of what a view may carry out of it (`file_name` among it) as the host that shows the names of the files of a drag reads it.
- **`Session::view_id`, `ViewId`, `Session::grant_dropped` and `abandon_save`**: a place to write one file an application asked for of a drag out of the view (its name cut to one part of a path, any number at a time, no panel), made only for the view that carried it (the host takes `view_id` when the drag begins and gives it back: a promise of a view that has ended gets none), and the taking back of one the person gave up, which stays given up whatever the fetch under way comes to.

## [0.5.0] - 2026-12-08

### Added

- **`Action::Ended`**: every end of a view, and of an open, comes with one, after the actions of that
  end: why (`Ended`: the program ended, the person, the page or the program closed it, a restart, a
  failure with its code and words, or a program that did not open its view again after a restart)
  and whether it had started (`Ending`, a sentence as `Display`). Nothing is asked of the terminal,
  which may write it in its log: an end the program is not told leaves a trace too.
- **`apps::Opens::Url`**: an app says in `opens` that it takes an `http` or `https` address (specification `apps.md` 4.7).
- **`Session::hand_over` and `Session::takes`** (specification §10.9): the host hands the program of the view that runs an address, a file or a folder as a `take`, only of a kind the program said it takes in its `open` (`takes`, also in `ViewStart::takes`). `take` is re-exported.
- **A host can prove where its own route to the program's machine ends (specification §4.10)**:
  `Session::offer_probe`, `Session::probe` and the actions `ProbeConnect` and `ProbeFailed` ask the
  program for a listener on its loopback and say where to connect and what to read back.
- **The `apps` module** (specification `apps.md`): reads the `app.json` and the `app.json.sig` that
  release an app, checks the shape of the first and the Ed25519 signature of the second over the
  bytes as published, and chooses, among a release and the earlier releases it lists, the newest
  one a host can open (`Manifest::select`: the greatest version number whose protocol versions and
  views the host's handshake would accept, whatever the order or the dates). It does no I/O and
  trusts no key: the terminal compares `Manifest::key` with the keys it believes. The crate now
  depends on `ed25519-dalek`.
- **`Manifest::opens`**: the kinds of path an app says it takes when it is started with one (`file`,
  `folder`), read from the optional `opens` member of `app.json` (specification `apps.md` 4.7). A
  file without the member takes neither; a value this version does not know is not in the list and a
  value written twice is in it once. `Manifest` has a field more, so a struct literal of it needs
  `opens`.

## [0.4.1] - 2026-11-05

Released with the other crates; no change of its own.

## [0.4.0] - 2026-11-03

### Added

- **The host's folder on the program's machine** (specification §8.11): the bytes of a file may cross
  through a pipe in a folder the terminal keeps there, instead of in `data` and `write` messages.
  `Session::offer_stage` says where the folder is and the token of its `marker` file, and lists
  `stage` in the `features` of the `welcome`s (`StageDir`). The program's `stage` and `fetch` are
  `Action::StageFile` and `Action::FetchFile` (the session names the pipe, from the terminal's
  randomness), answered by `Session::pipe_ready` and then `Session::staged` or `Session::fetched`
  (`StageError`, `FetchError`); `unstage` and the end of the view are `Action::Unstage`, with
  `Action::AbortWrite` for the place a `fetch` had begun to write. At most `MAX_OPEN_TRANSFERS` (2)
  are out at once, and the third is `busy`.
- **Files beside the bundle** (specification §8.8 to §8.10), for a view opened at `lua` `0.1`
  (`has_files`). A program's `attach` adds files to its view, verified as
  the files of a bundle are and held to 8 MiB a file and 1024 files or 64 MiB a view; it is
  answered with a `need` that lists what is missing and what is `refused`, and once more when the
  last of them has come. `Session::attached` gives the bytes behind a `sha256:` name
  (`attached_digest`), and `detach` lets them go (`Action::ForgetFiles`). `grant_file` and
  `grant_save` make a handle of a file the person gave or of the place the person chose to save in;
  the program's `read` is `Action::ReadFile`, answered with `file_read`, and its `write`s are
  `Action::WriteFile`, answered with `file_written`, with `Action::AbortWrite` for a save that is
  not finished, also when the view ends. `module_pick` and `module_save` ask for the Open and the
  Save panel (`Action::Pick`, `Action::Save`, one at a time, `panel_closed`). The `data` that
  answers a read is an `Action::WriteView`, held and dropped with what the view says.
- `Session::attached_files` gives an `AttachedFiles`, a clone-able, thread-safe table of the files
  the view that runs has attached, with `get` by the `sha256:` name as `Session::attached` has it.
  A terminal that reads a picture on another thread than the one that feeds the session no longer
  has to copy what it was told about: a file is in the table once the session holds it, and gone with its
  `detach` and when the view ends, by whatever path.
- `Session::offer_dismiss(false)` makes a host that does not close a view at the program's request:
  `dismiss` is left out of the `features` of its `welcome`s, and a `dismiss` that comes all the same
  is ignored. (The stand-in terminal's `--no-dismiss`.)
- **`Session::module_link`** (specification §9.8): a view the terminal draws itself asks to open a
  link in the `link` of its reply, not in a message, and the terminal hands it here. It is held to
  the rule of a page's `link` (§9.7) and put to the person the same way (`Action::OpenLink`,
  answered with `link_decision`, as many questions open at once as for a page); any other link, or
  one with no such view open, is dropped and counted as ignored. The view is never answered.

### Changed

- **The kinds are `0.1`.** `WEB_BRIDGE_VERSION` is `"0.1"`. While the specification is a draft the
  versions of `lua` and `web` are `0.x`: a change an existing view can notice moves the minor number
  (`0.2` after `0.1`), an addition does not, and a host opens one version. A program whose version
  the host does not open is not opened, and says so in a sentence that names both sides.
  **Breaking:** `has_files` takes the kind alone (`has_files(ViewKind::Lua)`): a `lua` view has
  files beside its bundle at any version, a page has none.

- `sandbox::is_openable_link` is `pencere_wire::link::is_openable`, the one copy of the rule the
  kit's sandbox holds a kit view's links to as well.

### Removed

- **The `wasm` kind of view.** `ViewKind::Wasm` is gone, `bundle::WASM_MEDIA_TYPE` with it, and a
  `hello` that lists `wasm` finds the kind unknown, as it does any name that is not in the table
  (specification §5.5). `has_files` is true for `lua` only. The kit has one kind of
  view of its own, a Lua script.

## [0.3.1] - 2026-10-26

### Fixed

- 0.3.0 never reached crates.io: it was tagged and drafted, and the release workflow then skipped
  its publishing. This is the same code, released.

## [0.3.0] - 2026-10-26

Released with the other crates; no change of its own.

## [0.2.0] - 2026-10-25

### Added

- **`opens` in the `welcome`** (specification §5.2): a kind the program listed that the host opens, but at none of the versions the program speaks, is named with the versions the host does open, so that the program can say which would have served. `message::welcome_offer` takes it.
- **`Action::WriteView`, `Session::backlog` and `session::MAX_BACKLOG`** (§4.8). What a view says reaches the terminal as `Action::WriteView` (a terminal writes it as `Action::Write`, which stays the host's own words). Before it holds one, the terminal asks `backlog(waiting)` with the bytes of `WriteView` that wait for the tty, that one included; it answers `false` for more than 16 MiB, closes the view with `error` `view`, and the terminal holds nothing of the view's words. **A terminal that matches `Action` must handle the new variant**: an arm that ignores what it does not know drops the view's words.
- **`cursor` in a web page's `context.colors`**, after `accent` (made up as the accent): `Theme::cursor` and `Roles::cursor` (§9.5, §11.2).
- **`selection` and `ansi` in a web page's `context.colors`.** `theme::Theme` gains `selection`
  (made up as a third of the way from the background to the accent) and `ansi`, the sixteen colours
  of the palette (made up as xterm's: `theme::XTERM_ANSI`); `Roles` carries both. The page is told
  them after `info`, the palette as an array of sixteen `#rrggbb` strings (specification §9.5,
  §11.2).

### Changed

- **Breaking: `Config::bundle` is gone and the `welcome` no longer lists `bundle` in `features`.** Every view arrives as a bundle, so there was nothing to ask; `features` is `["dismiss"]`.
- **A message nested 128 levels deep or more is dropped** in either direction (§4.5, §9.3), as is one that is not a complete JSON object; a `hello`, `open`, `bye` or `dismiss` that deep is not read either.
- **The default policy of a page has `form-action 'none'`** (§12.1): a form could otherwise submit the page to any address.
- **Breaking: the crate is `pencere-host`** (the library is `pencere_host`), and this is its first
  release under that name, at the version the pencere crates share. The name `pencere` is the
  program library's, the one a program's author adds to a project; nobody used the crate that was
  published under it (0.1.0, below).
- **The wire moved out to `pencere-wire`**, so that a program and a terminal share one copy of it:
  `frame`, `json`, `base64`, `message` and the manifest, digests and verification of files of
  `bundle`. They are re-exported, so `pencere_host::frame` is still where a terminal finds them. What
  stays here is what a terminal decides: `session`, `sandbox`, `theme`, `icon`, `token` and the
  `bundle::Store` it keeps files in. `Manifest::missing` and `Manifest::is_held` take a closure that
  says whether a digest is held, instead of a store; `Manifest::check`, `RawBundle`, `RawFile`,
  `message::probe_token`, `message::OpenBody` and `json::Object` are public, for the crate the
  session lives in is no longer the one that defines them.

- **Breaking: one protocol, with no MCP in it.** Every kind of view speaks the same six view
  messages (specification §9), and the host only carries them; a `web` page additionally exchanges
  the bridge messages `context`, `close` and `link` with the host (§9.4 to §9.7). The wire of the
  draft changed in place, and there is no support for the previous draft.
  - **Gone:** the MCP client toward the program and the MCP Apps host toward the view (`jsonrpc`,
    `session::mcp`, `session::view`, `ToolCall`, `ViewSource`, `UiMeta`, `Theme::variables`,
    `Action::ViewLog`, `Config::logging`), the `tool` of an `open`, `bundle.meta`, `serverInfo` and
    `resources/read`: a view is always a bundle. So is the teardown round trip (`State::Closing`,
    `Session::requests_timed_out`): closing a view is instant for every kind of view
    (specification §10.2).
  - **Kinds with versions.** `hello.views` and `welcome.views` list the kinds of view with the
    versions of their interface (`message::ViewOffer`; `Config::views` is a `Vec<Offer>`, `web` at
    `WEB_BRIDGE_VERSION` by default). The `welcome` lists the kinds the host opens, at the
    versions both speak, in the program's order. `open` names the `view` and its `version`, the
    `program` and `title`, `icons` and, for a page, the `access` it asks to reach
    (`sandbox::Access`: connect, resources, frames, base, permissions); the answer to the person
    and the content security policy are built from it as before. The host only eliminates: with no
    kind in common it still answers, with `views: []`, so that the program does not wait, and a
    `hello` that lists no kind is not answered. An `open` without a `view`, a `version` or a
    bundle, or whose entry is not of the kind's type (`text/html` for `web`, `application/wasm` for
    `wasm`, `text/x-lua` for `lua`), is refused with `manifest`; one of a kind or a version the
    `welcome` did not offer, with `unsupported`; and a `wasm` or `lua` entry over
    `Config::native_entry_limit`, with `limit`. The `welcome` of a restart (specification §10.7)
    offers every kind the host opens, in the order of `Config::views`.
  - **The page.** `ViewStart` carries the page's first `context` message, which the terminal
    delivers when the page has loaded; `Session::set_locale` and `Session::set_reduce_motion` join
    `set_size` and `set_theme` in what a later `context` tells it. A page's `{"context":{}}` is
    answered with the current one.
  - `Config::wasm_entry_limit` is `native_entry_limit`: it holds the entry of a `lua` view too.
  - A believed `bye` is answered (specification §10.3): the host writes a `closed` with `re` set to
    the `bye`'s id and `reason` `program`, the last frame it writes for the view and the only one
    it writes for a program that has said it ended. A program that reads up to it has read
    everything the host wrote before, so nothing the host had in flight when it learned of the
    `bye` is left in the tty's queue for whatever reads the tty next.
- **An `access` is bounded and read without a tree** (specification §6.3). A list of origins has
  at most `sandbox::MAX_ORIGINS_PER_LIST` (32) entries and the lists at most `MAX_ORIGINS` (64)
  between them, counted as written whether or not an entry is an origin; an `open` over a bound is
  refused with `limit`, which `Access::from_json` (new; `Access::from_value` stays) reports as
  `AccessError::Limit`. `AccessError` is an enum now (`Malformed`, `Limit`), where it was a unit
  struct. The text is read one entry at a time, a member the crate does not know is ignored, and
  a fault of shape anywhere in it is `Malformed` even when the bound was gone over first.
  `Csp`, `Grant::allow_domain` and `Grant::within` keep their origins in a set beside the list, so
  they are linear in the number of origins.
- **An `open` that is malformed and too big is refused as malformed** (§6.4 puts `manifest` before
  `limit`): the entry's type, the shape of the `access` and the shape of the manifest are all
  checked before the bundle's limits, the native entry limit and the bound of the `access`.
- **`DEFAULT_POLICY` lets a page read its own bundle.** `connect-src` and `font-src` have `'self'`
  (a page's `fetch('./data.json')` works without being allowed anything), and the policy names
  `frame-src 'none'`, `object-src 'none'` and `base-uri 'self'`, so that what a person allows adds
  those origins to it and changes nothing else (§12.1). The network is as closed as it was.
- **View messages.** The 1 MiB limit (`session::MAX_VIEW_MESSAGE`) is counted on the text before
  the escapes of the wire, not on the escaped form, in both directions (a page's text as posted, a
  program's payload with each escape counted as the character it stands for,
  `json::unescaped_len`), and the message limit toward the program is now 6 MiB (`Direction::ToProgram`, specification §4.6) so that a message within 1 MiB is always
  written, whatever its escapes make of its size; `Diagnostics::unwritable` no longer counts it.
  A page's message (`view_message`) or a component's (`module_message`) over the limit ends the
  view as a failure of the view (`closed` with `reason` `error`, `code` `view`), where it was
  dropped and the page waited for ever; the program's own message over the limit is still dropped.
  JSON whitespace between tokens is accepted and left out when the message is written
  (`json::to_frame`). A `msg` toward a view the terminal draws itself, and that view's own messages,
  have to be complete JSON objects, not text that only begins with `{`: both directions use the
  reader that tells a page's `context`, `close` and `link` apart. A page's messages and its
  `close` reach the program in the order the page sent them (§9.3), as they did, now pinned by a
  test.
- `Session::offer_restart` builds the `welcome` of a restart with `offer_for`, so that a restart
  and a `hello` that listed every kind are offered the same.

### Added

- Views the terminal draws itself (specification §8.8): the kinds `wasm` (the entry of the bundle
  is a component) and `lua` (the entry is the text of a script, `text/x-lua`, run in the sandbox
  components run in). `ViewKind::Wasm`, `ViewKind::Lua` and `ViewKind::is_native`, with
  `ViewKind::name` and `ViewKind::from_name` as the table of names; `Offer` in `Config::views`
  makes the host offer and take them. Such a view starts as soon as its files are held, with no
  document and no web view. The program's messages reach the terminal as `Action::ToView`, unread
  (a JSON object, and only while the view is open); `Session::module_message` writes the view's
  message to the program, and writes nothing once the view is over, however it ended, so a late
  message cannot reach the tty as typed input. `Session::view_failed` closes a view that failed
  and tells the program `closed` with `reason` `error`, `code` `view` and `message`, the words the
  view failed with (for a script its error and the line it is on); the session cuts them to
  `MAX_FAILURE_CHARS` and leaves out control characters and bidirectional overrides, as it does
  for the names a program gives.
- `ViewStart::kind` and `ViewStart::version`, `bundle::WASM_MEDIA_TYPE`, `bundle::LUA_MEDIA_TYPE`
  and `Manifest::entry_file`. `ViewStart` and `Config` are not `#[non_exhaustive]`, so a terminal
  that builds one itself adds the fields.

## [0.1.0] - 2026-10-21

### Added

- The host side of version 1 of the wire (draft), without I/O: frames read from APC bodies or
  raw bytes and written within the limits, the session state machine (single-use token, `open`
  checks and refusals, bundles and their store, the MCP client toward the program and the MCP
  Apps host toward the view, closing and restart), the sandbox and network consent, and the
  terminal's theme as MCP Apps styling.
- `dismiss` (specification §10.8): the program closes its view and keeps running. The host lists
  `dismiss` in the `features` of its `welcome`, believes the message only with the token that
  opened the view, tears the view down as for any other end and writes `closed` `reason` `program`
  with `re` set to the `dismiss`. Closing a view forgets the view's token and nothing else: a token
  issued meanwhile, by a `hello` answered while the view was closing, stays good (§10.2).
- `ViewStart::title` and `ViewStart::program`: what the program calls the tool the view shows (the
  tool's MCP `title`, else `annotations.title`) and what it calls itself (`serverInfo.title`, else
  `serverInfo.name`), so a terminal can label the view in words people use rather than the tool's
  name and the process's. Both are text the program wrote, so the session cuts them to
  `MAX_LABEL_CHARS` (100) characters and leaves out control characters, line and paragraph
  separators and bidirectional overrides: a terminal can draw them as they are. A title or a name
  that is not a string is no title, and does not stop the view from opening. `ViewStart` is not
  `#[non_exhaustive]`, so a terminal that builds one itself adds the two fields.
- `Consent::tool`, `Consent::title` and `Consent::program`: which tool the question to the person is
  about, and the words `ViewStart::title` and `ViewStart::program` carry for it, from the same
  place and cleaned the same way. A terminal that remembers an answer for "the same tool, the same
  domains" keys it by `tool` and no longer reads the `open` for the name itself, which would be a
  second copy of the crate's rules. `tool` is the name the `open` asked for, cut and cleaned like
  the others (`ViewStart::tool` stays the name the view calls), and is `None` when nothing is left
  of it: the question is still asked and there is nothing to remember it by. The three are known
  when the person is asked, since the question comes after `tools/list`. `Consent` is not
  `#[non_exhaustive]`, so a terminal that builds one itself adds the three fields;
  `UiMeta::consent` leaves them `None`, because the metadata does not know the tool.
- `Consent::id` and `Action::WithdrawConsent`: the session numbers each question it asks the person,
  and takes the number back with the answer, so that an answer to a question that is no longer the
  one being asked cannot settle the question of another view. A program that dismisses or ends its
  view, a person who closes it, or a wait that runs out while the question is on the screen ends the
  open, and the session says so with `WithdrawConsent(id)`, ahead of the `closed` it writes: the
  terminal takes the question off the screen. An answer that is already on its way is ignored
  (`Diagnostics::ignored`), which is the whole of what a program opening a view again at once could
  otherwise have used. The number is the session's own, not the `open`'s id, which is the program's
  to choose. `UiMeta::consent` leaves it `0`: it is the session that numbers a question.
- `ViewStart::tool_label`: the name of the tool as a terminal may draw it when the tool has no
  `title`, cut and cleaned as `title` and `Consent::tool` are. `ViewStart::tool` is the name the view
  calls, as the program wrote it, and is not for drawing; a terminal that fell back to it drew text
  the program chose, control characters and bidirectional overrides among it.
- What the program announces reaches the view (specification §9.6): its
  `notifications/tools/list_changed`, `resources/list_changed` and `prompts/list_changed`, when
  it declared `listChanged` for that list in its `initialize` result, and its
  `notifications/progress` for a request the view made with a `progressToken`. Before the view
  hears that the tools changed, the session reads `tools/list` again, so the view can call a tool
  it has just heard of; one reading is out at a time. A view that has not initialized hears
  nothing. The view's `ui/initialize` answer says `listChanged: true` under `serverTools` and
  `serverResources` for what the program announces.
- `ViewStart::tool_icons` and `ViewStart::program_icons`, and the `icon` module (specification
  §7.3): the icons the program gives for the tool (its MCP `icons` in `tools/list`) and for itself
  (`serverInfo.icons`), so a terminal can draw them beside `title` and `program`. Only a base64
  `data:` URI is read; an `https:` icon is never fetched, since fetching it would tell whoever
  serves it who opened the program. The bytes are the program's and a terminal decodes them in its
  own process, so an icon is kept only when its first bytes say PNG, JPEG or WebP (a `mimeType`
  or media type naming another type rejects it), it is at most `MAX_ICON_BYTES` (64 KiB) and
  `MAX_ICON_SIDE` (512) pixels a side by its header, and it is a still image; at most `MAX_ICONS`
  (4) of the first `MAX_ICON_ENTRIES` (16) entries. Each `Icon` carries its format, size, MCP
  `theme` and bytes, and `icon::pick` chooses one for the terminal's background and the size it
  draws at. `Consent` has no icons: a question the terminal asks in its own name must not carry a
  picture the program chose. An icon the session does not take does not stop the view. `ViewStart`
  is not `#[non_exhaustive]`, so a terminal that builds one itself adds the two fields.
- The view lists what the program has and gives up what it asked (§9.4): `resources/list`,
  `resources/templates/list` and `prompts/list` are forwarded like `tools/call`, and the view's
  `notifications/cancelled` reaches the program under the id the session gave the request, whose
  late answer is then dropped.

### Changed

- A view's `tools/list` is forwarded to the program, as the draft of MCP Apps and its reference
  host do; it was refused as a message of the host's own. A view needs it to act on the news
  that the tools changed.
- `Session::consent` takes the question's id: `consent(consent.id, grant)`. An answer for a question
  that is not the one being asked changes nothing. `Consent` and `ViewStart` are not
  `#[non_exhaustive]`, so a terminal that builds either itself adds the new field.
- The names the session passes on (`ViewStart::title`, `program` and `tool_label`, `Consent::tool`,
  `title` and `program`) also lose the invisible format characters (Unicode category Cf): the
  zero-width space, the word joiner, the byte order mark, the soft hyphen, the Arabic letter mark and
  the tag characters, which let a name look like another one. The zero-width joiner and non-joiner,
  which emoji sequences and several scripts are written with, and the left-to-right and right-to-left
  marks, which right-to-left names need for the punctuation beside them, stay. The three flags that
  are written with tag characters (England, Scotland, Wales) show as a black flag.
