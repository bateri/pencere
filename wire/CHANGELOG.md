# Changelog

All notable changes to the `pencere-wire` crate are recorded here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/) and the crate follows
[semantic versioning](https://semver.org/).

## [Unreleased]

### Added

- **`text::is_hostile`**: the characters that a name a program wrote may not hold where a terminal draws it.
- **`FEATURE_FOLDER_READ`, `List`, `Listed`, `Open`, `Forget` and `Finish::left`**: the messages `list` and `listed`, `open-file` and `opened-file` and `forget` of a folder the person gave, with the rules of a page (at most 512 KiB, `end`, a `size` that may be left out, what was left out with the last), and `finish`'s `left` (at most 1000 paths with the word that says why).
- **`here` and `lend`**: the features, `welcome`'s `here { token }`, the program's `Here { seen, stage }` and `Lend { handle, path, mark }` with their rules, and `lent` (specification §4.11 and §8.13).
- **`tree`, `Make`, `Finish` and `FEATURE_FOLDER_WRITE`**: the `make` and `finish` messages with their `made` and `finished` answers, the rule of the path and target of an entry, and the feature `folder-write` a host offers when it takes folders.
- **`carry::file_name`, `is_carriable_name`, `is_carriable_type`, `MAX_FILES`, `MAX_NAME`**: the rule of the files a drag out of a view carries for another application to take as files: a name is one line of at most 255 bytes, and the host writes the file under one part of it: what follows the last `/` or `\`, with no control or unseen character, no space at either end and no dot or space at its start (`.zshrc` is `zshrc`).

## [0.5.0] - 2026-12-08

### Added

- **`kept`**: what a page leaves with its program for when it starts again (`pencere.kept`, `pencere.keep`).
- **What a host hands a running program to take (specification §10.9)**: `take`, with `Take` (an address, a file with the line and column to show, a folder), `Kind` and the limits, written as the `take` message and read back checked; `OpenBody::takes` reads `takes` of an `open`.
- **`messages::numbered`**: the name of a message's one member and its `id`, read without what the
  member holds, for one that carries the messages and does not read them.
- **The proof of a host's own route (specification §4.10)**: `probe` and `Probed`, the payloads of the
  `probe` a host sends and the `probed` that answers it, and `FEATURE_PROBE`.
- **`carry`**: the rule of what a view may hand to its host's system drag (`is_carriable`, `is_carriable_url`,
  `MAX_CARRY`): one line, no control characters (nor the separators of lines, the byte order mark, or the
  controls of the direction of text), at most 64 KiB, and an address only of the kind a `link` may be. The one copy, as `link`'s.

## [0.4.1] - 2026-11-05

Released with the other crates; no change of its own.

## [0.4.0] - 2026-11-03

### Added

- The host's folder on the program's machine (specification §8.11): the feature `FEATURE_STAGE`
  and `message::StageDir` (the `stage` of a `welcome`, which checks that a path is absolute and a
  token 32 hex digits), the program's messages `Stage`, `Fetch` and `Unstage`, and the host's answers
  `transfer_pipe`, `transfer_sent`, `transfer_saved` and `transfer_failed` for `staged` and `fetched`.
  The kinds are JSON and the control keys are the same.
- `bundle::media_type_of`: the media type a file of a bundle is given by its extension where its
  program says none (a script of a page of the kit is `LUA_MEDIA_TYPE`). It was the program
  library's; it is here so that a host that reads a view's files from a directory (a test's) gives
  them the type the program would.
- `link`: which links a view may ask its host to open (`is_openable`, `MAX_LINK`; specification
  §9.7, §9.8), a web page's `link` message or the link of a kit view's reply. The rule was the host
  crate's; it is here so that the kit's sandbox and the host hold both kinds of view to one copy.
- The messages of files beside a bundle (specification §8.8 to §8.10): the control keys `h`, `o`,
  `end` and `e` (`frame::FileParams`, `Message::handle`, `offset`, `end`, `error_code`), the
  payloads `message::Attach`, `Detach` and `Read`, and the host's answers `need_refusing` (a `need`
  with `refused`) and `wrote`. `bundle::Receiving::from_sizes` waits for files that are not a
  manifest's, and `give_up` lets go of those that did not come.

### Changed

- **`message::welcome_offer` takes `Features`** (the names, and the `stage` that goes with the
  feature of that name) where it took the list of names.
- `frame::Outgoing` has `file`, the keys of the messages of files; `FileParams::NONE` for any
  other message. `bundle::Received::Failed` says how the file failed (`Mismatch`).

### Removed

- `bundle::WASM_MEDIA_TYPE`: the `wasm` kind of view is gone (specification §5.5), so no entry has
  that type. `media_type_of` still gives a `.wasm` file the type `application/wasm`, for a page that
  carries a WebAssembly module of its own.

## [0.3.1] - 2026-10-26

### Fixed

- 0.3.0 never reached crates.io: it was tagged and drafted, and the release workflow then skipped
  its publishing. This is the same code, released.

## [0.3.0] - 2026-10-26

Released with the other crates; no change of its own.

## [0.2.0] - 2026-10-25

### Added

- The crate itself, and its first release: the part of the host crate that reads and writes bytes
  and does not decide what to do with them moves here, so that a program and a terminal share one
  copy of the wire. It holds `frame`, `json`, `base64`, the payloads of `message`, the manifest,
  digests and the verification of files of `bundle`, and the six view messages of a program and its
  view (`messages`), which a program and the module of its view in the terminal's sandbox both use.
  `bundle::Manifest::missing` and `is_held` take a closure that says whether a digest is held, for
  the store (the host crate's `Store`) stays the terminal's. The pencere crates are released
  together at one version, which began at 0.2.0: there is no 0.1.0 of this one.
- A message is read as the specification says. `Message::parse` refuses an `id` above 2^53 - 1
  (`Refused::NoId`), reads a number whose value is a whole number (`1.0`, `1e3`) as an `id`, and
  refuses a text nested 128 levels deep or more; `json::from_object` reads nothing that deep.
  `json::MAX_DEPTH` and `json::too_deep` give the nesting at which no receiver takes a JSON text
  (specification §4.5), and `messages::MAX_ID` and `Message::has_usable_id` the range of an `id`: 1
  to 2^53 - 1 (§9.2). `message::welcome_offer` takes the `opens` of the `welcome` (§5.2).
