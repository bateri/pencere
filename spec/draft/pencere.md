# pencere

**A program's view in its terminal pane** — specification draft

|                  |            |
| ---------------- | ---------- |
| Status           | Draft      |
| Protocol version | 1          |
| Draft of         | 2026-10-24 |

## 1. Introduction

A program running in a terminal pane — on the person's machine, or on a server reached over plain
ssh with no GPU — can show a view of its own in that pane, the way a full-screen program takes the
screen and gives it back when it ends. The program does not draw the view. It hands the terminal
the files of the view, the terminal runs and draws them, and while the view is up the program and
the view talk to each other in six small messages (Section 9.2).

There are two families of views, and every kind of view speaks the same six messages:

- views the terminal draws itself, in its own font and theme, with the pencere kit: a Lua script
  (`lua`), run in a sandbox of the terminal's;
- a web page (`web`): HTML and JavaScript in a sandboxed web view of the terminal's, which reaches
  nothing the person did not allow.

This document defines:

- how messages travel between a program and the terminal that hosts it, inside the terminal's own
  byte stream (Section 4);
- how a program finds out the terminal can host a view, and which kinds of view, in which versions
  of their interface, the two share (Section 5);
- who may open a view (Section 6) and where it appears and how it is named (Section 7);
- how the files of a view are loaded once and kept by content, and the files beside them: what a
  program attaches to its view, what the person gives the view and where the person saves what
  the program gives (Section 8);
- the six messages a program and its view exchange, and the bridge between a web page and its host
  (Section 9);
- when a view starts and ends (Section 10);
- what the terminal tells a view about itself (Section 11), and what a web page may reach (Section 12);
- what happens when there is no host (Section 13).

Non-goals: letting a program choose where its view appears (a view always takes the pane of the
program that asked; a person who wants it elsewhere splits the pane first and starts the program
there); reaching a host through a terminal multiplexer that does not forward the stream untouched
(such a program sees no host and falls back, Section 5.3); the interface of the kit that a `lua`
view is written against, which has a document of its own ([`kit/SPEC.md`](../../kit/SPEC.md)); the internals of
any platform's web view.

## 2. Conventions and terms

The key words "MUST", "MUST NOT", "REQUIRED", "SHALL", "SHALL NOT", "SHOULD",
"SHOULD NOT", "RECOMMENDED", "NOT RECOMMENDED", "MAY" and "OPTIONAL" are to be
interpreted as described in BCP 14 (RFC 2119, RFC 8174) when, and only when,
they appear in all capitals. Grammar is ABNF (RFC 5234); JSON is RFC 8259.

| Term         | Meaning                                                                                                                             |
| ------------ | ----------------------------------------------------------------------------------------------------------------------------------- |
| Host         | A terminal emulator that implements this document: it owns panes, the views and their sandboxes, and the bundle store.              |
| Program      | A process running on a pane's tty that wants to show a view.                                                                        |
| Pane         | A terminal pane: one tty and the screen it draws.                                                                                   |
| View         | What a program shows in its pane: a script or a web page (Section 3).                                                               |
| Kind         | The sort of a view: a name from a closed table, with a version of its interface (Section 5.5).                                      |
| Kit          | What a `lua` view is written against: the Lua page API, the global `pencere`.                                                       |
| Page         | A view of the kind `web`.                                                                                                           |
| Person       | The human looking at the pane. The view runs on the person's machine; the program may run on another.                               |
| `to-host`    | The direction program → host: bytes the program writes to its tty.                                                                  |
| `to-program` | The direction host → program: bytes the host writes to the input side of the pane's tty.                                            |
| Frame        | One APC string in this protocol (Section 4.1).                                                                                      |
| Message      | A kind, control parameters and a payload, carried by one or more frames (Section 4.4).                                              |
| Chunk        | One frame of a message.                                                                                                             |
| View message | One of the six JSON objects a program and its view exchange (Section 9.2), carried in the payload of a `msg`.                       |
| Token        | A single-use secret the host gives a program so that it can open a view (Section 6.1).                                              |
| Bundle       | The files of a view, listed with their SHA-256 digests (Section 8).                                                                 |
| Handle       | A secret the host makes when the person gives a view a file or a place to save in; the program reads or writes by it (Section 8.9). |

Examples of frames are written with `<ESC>` for the byte 0x1B, one frame per
line. The lines of a block are concatenated with nothing between them, so a
block is the exact stream. The repository's `fixtures/` directory holds the same
bytes as files; every example here names its file in the block's heading and a
tool checks that they match.

## 3. The two families of views

A **kit view** — kind `lua` — is drawn by the terminal itself. Its program hands the terminal a Lua
script; the terminal runs it in a sandbox that gives it nothing it was not handed, and draws what
it asks to draw in the terminal's font and theme. What the script may ask of the terminal is the
interface of the pencere kit: the page API of the global `pencere`. The kit has a
document of its own, [`kit/SPEC.md`](../../kit/SPEC.md) in this repository, and sources that are normative with it
(Section 9.8); this one names them and the version of the kit that a kind carries (Section 5.5).

A **web view** — kind `web` — is a web page that the terminal shows in a web view of its own, in a
sandbox with no network, no files and no navigation of its own unless the person allows some
(Section 12). It reaches the terminal only through the bridge of Section 9.4.

The two families are opened the same way (Section 6), arrive as a bundle (Section 8), are sized and
named the same way (Section 7), start and end the same way (Section 10), and talk to their program in
the same six messages (Section 9.2), which the terminal carries between the two and does not read.
What differs is who draws the view and, for a page, the few messages it exchanges with the host
itself (Section 9.4).

A host MAY open one family and not the other: its `welcome` says which (Section 5.2).

**In brief.** Nine kinds of frame (Section 4.5) carry a conversation, and six messages (Section 9.2)
are what a program and its view say to each other while the view runs:

1. The program asks whether there is a host: `hello` and `CSI c` (Section 5.1). The host answers
   with `welcome`: a token and the kinds of view it opens (Section 5.2). Nothing at all, or the answer to
   `CSI c`, means no host (Section 5.3).
2. The program asks for a view: `open`, with the token, the kind and the version, and the manifest of
   the bundle (Section 6). The host checks it and refuses with `closed` (Section 6.4), or answers with
   `need`, the digests of the files it lacks (Section 8.3).
3. The program sends the files, one `file` each (Section 8.4). When the bundle is whole, and the person
   has been asked if the page asked to reach more than its own bundle (Section 12.2), the host starts
   the view.
4. While the view runs, the view starts every exchange (`call`, `subscribe`, `cancel`) and the
   program answers (`response`, `push`, `progress`), in `msg` frames the host carries and does not
   read (Section 9). A page also has a few messages of the host's own (Section 9.4).
5. The view ends: the program says `bye` or `dismiss` (Sections 10.3 and 10.8), the person closes
   it (Section 10.5), the view asks to close (Section 10.6) or fails (Section 9.8), or the host
   restarts it (Section 10.7). The host tells the program with `closed`, unless the host is restarting or
   the program is the one that ended; a program that said `bye` is still answered with one
   (Sections 10.2 and 10.3).

## 4. Transport

Messages travel in the terminal's own stream: from the program in its output, to
the program in its input. There is no port and no second channel. Two things a host may
carry another way: the bytes of a file, through a folder of its own on the program's machine
(Section 8.11), and one token, which a host's own route to that machine carries to a listener of
the program's to prove where the route ends (Section 4.10). The program learns of either only from
the messages.

### 4.1 Frames

A frame is an APC string (ECMA-48) whose body begins with `pencere;`:

```abnf
frame   = ESC "_" "pencere;" kind ";" [ control ] ";" payload ESC "\"
ESC     = %x1B
kind    = 1*16( %x61-7A / "-" )
control = param *( "," param )
param   = key "=" value
key     = 1*8( %x61-7A )
value   = 1*64( ALPHA / DIGIT / "-" / "_" / "." )
payload = *( %x20-7E )
```

The string terminator is `ESC \` and nothing else. The single byte 0x9C is not
a terminator in this protocol and does not occur in a frame (Section 4.2).
`kind`, `control` and `payload` are separated by the first two `;` after the
prefix; a payload may contain `;`.

A program writes other sequences to its terminal between two frames, the title and the status of
Section 7.3 among them, and never inside one: a frame that is begun is written to its end before
anything else is.

```frame fixtures/to-host/hello.frame
<ESC>_pencere;hello;id=1;{"versions":[1],"views":[{"kind":"web","versions":["0.1"]}]}<ESC>\
```

### 4.2 Character set

Every byte of a frame between `ESC _` and `ESC \` is printable ASCII,
0x20 to 0x7E. A frame therefore contains no ESC, no C0 control, no DEL and no
byte of 0x80 or above. This is the rule that makes the protocol safe in both
directions:

- no byte in a frame can be taken for the end of the string by any parser, in
  7-bit or 8-bit mode (0x9C is also a UTF-8 continuation byte);
- no byte in a frame is one a tty's line discipline treats specially by default:
  not CR or LF (a shell would run a line), not ETX, FS or SUB (signals), not
  DEL or the erase, kill and word-erase characters (editing), not XON or XOFF —
  all of them are C0 controls or DEL;
- a terminal that does not support this protocol, or a pipe or log it passes
  through, sees one inert APC string and skips it like any other.

JSON payloads (Section 4.5) are written to satisfy it by escaping; base64
payloads satisfy it by construction.

### 4.3 Control parameters

| Key    | Value                                                  | Meaning                                                            |
| ------ | ------------------------------------------------------ | ------------------------------------------------------------------ |
| `id`   | decimal, 1 to 4294967295, no leading zero              | The message this chunk belongs to. REQUIRED.                       |
| `seq`  | decimal, 0 to 4294967295, no leading zero (except `0`) | The chunk's index in its message. Absent means 0.                  |
| `more` | `0` or `1`                                             | `1`: another chunk of this message follows. Absent means 0.        |
| `re`   | an `id`                                                | The message of the other side that this one answers (Section 4.5). |
| `d`    | 64 lowercase hex digits                                | A file's SHA-256 digest (`file` messages only, Section 8.4).       |
| `h`    | 32 lowercase hex digits                                | A handle (`write` messages only, Section 8.10).                    |
| `o`    | decimal, 0 to 2^53 - 1, no leading zero (except `0`)   | Where in the file the bytes go (`write` messages only).            |
| `end`  | `0` or `1`                                             | `1`: these are the file's last bytes (`write` messages only).      |
| `e`    | 1 to 32 of `a-z` and `-`                               | Why a `data` carries no bytes (`data` messages only, Section 8.9). |

A key may appear once; twice is malformed. A receiver MUST ignore keys it does
not know, and MUST NOT treat a value outside the table's range as anything but
malformed. A sender MUST write the keys in the order `id`, `seq`, `more`,
`re`, `d`, `h`, `o`, `end`, `e`, MUST omit `seq`, `more` and `end` when they are 0, and MUST NOT
write any other key in this version, nor a key on a kind the table does not give it to. Receivers accept
any order and the explicit defaults. (The order exists so that two writers
produce the same bytes; the fixtures depend on it.)

### 4.4 Messages and chunks

A message is a kind, the parameters of its first chunk and a payload. A payload
too long for one frame is split into chunks, each a frame.

1. A sender sends the chunks of a message contiguously and in order, with no
   other frame of this protocol between them, numbering them from `seq` 0.
2. The parameters that belong to a message (`re`, `d`, `h`, `o`, `end`, `e`) appear on its
   first chunk only. Later chunks carry `id`, `seq` and `more`; a receiver ignores
   anything else on them.
3. A message ends with the first chunk whose `more` is not 1. Its payload is
   the payloads of its chunks concatenated in order, and nothing is parsed
   before that.
4. A chunk with `seq` 0 starts a message. If another message is open, it is
   dropped (error `abandoned`) and the new one starts.
5. A chunk with `seq` greater than 0 continues the open message and MUST have
   its `id`, its kind and `seq` equal to the open message's, one higher than
   the previous chunk's. Otherwise the open message, if any, is dropped and
   the chunk is ignored (error `chunk-order`).
6. When the payload so far exceeds the message limit (Section 4.6) the message
   is dropped (error `message-too-long`).
7. `file`, `write` and `data` payloads are base64 split on four-character groups: every
   chunk but the last has a payload length that is a multiple of 4, so a receiver may
   decode as it goes.
8. A sender numbers its messages from 1 and counts up; it does not reuse an
   `id` for the next message. Receivers compare ids for equality only.

A sender SHOULD fill every chunk but the last up to the frame limit, counting
the frame as written: `ESC _ pencere;`, kind, `;`, control, `;`, payload,
`ESC \`. A receiver MUST accept any split.

```frame fixtures/to-host/msg-chunked.frame
<ESC>_pencere;msg;id=5,more=1;{"response":{"id":2,"result":{"containers":[{"id":"c1","nam<ESC>\
<ESC>_pencere;msg;id=5,seq=1,more=1;e":"web","state":"running"},{"id":"c2","name":"db","state":<ESC>\
<ESC>_pencere;msg;id=5,seq=2;"running"},{"id":"c3","name":"cache","state":"exited"}]}}}<ESC>\
```

### 4.5 Message kinds

| Kind          | Direction    | Payload                                         | First-chunk parameters                            | Section  |
| ------------- | ------------ | ----------------------------------------------- | ------------------------------------------------- | -------- |
| `hello`       | `to-host`    | JSON `Hello`                                    | none                                              | 5        |
| `welcome`     | `to-program` | JSON `Welcome`                                  | `re`: the hello answered; none when unsolicited   | 5, 10.7  |
| `open`        | `to-host`    | JSON `Open`                                     | none                                              | 6        |
| `need`        | `to-program` | JSON `Need`                                     | `re`: the open or the attach answered             | 8.3, 8.8 |
| `file`        | `to-host`    | base64 (RFC 4648 § 4, with padding) of one file | `d`: its digest                                   | 8.4, 8.8 |
| `attach`      | `to-host`    | JSON `Attach`                                   | none (answered by a `need`)                       | 8.8      |
| `detach`      | `to-host`    | JSON `Detach`                                   | none                                              | 8.8      |
| `read`        | `to-host`    | JSON `Read`                                     | none (answered by a `data`)                       | 8.9      |
| `data`        | `to-program` | base64 of bytes of a file the person gave       | `re`: the read answered; `e` when there are none  | 8.9      |
| `write`       | `to-host`    | base64 of bytes for a place to save in          | `h`: the handle; `o`: the offset; `end`           | 8.10     |
| `wrote`       | `to-program` | JSON `Wrote`                                    | `re`: the write answered                          | 8.10     |
| `stage`       | `to-host`    | JSON `Stage`                                    | none (answered by two `staged`)                   | 8.11     |
| `staged`      | `to-program` | JSON `Staged`                                   | `re`: the stage answered                          | 8.11     |
| `fetch`       | `to-host`    | JSON `Fetch`                                    | none (answered by two `fetched`)                  | 8.11     |
| `fetched`     | `to-program` | JSON `Fetched`                                  | `re`: the fetch answered                          | 8.11     |
| `unstage`     | `to-host`    | JSON `Unstage`                                  | none (answered by a `staged` or a `fetched`)      | 8.11     |
| `make`        | `to-host`    | JSON `Make`                                     | none (answered by a `made`)                       | 8.12     |
| `made`        | `to-program` | JSON `Made`                                     | `re`: the make answered                           | 8.12     |
| `finish`      | `to-host`    | JSON `Finish`                                   | none (answered by a `finished`)                   | 8.12     |
| `finished`    | `to-program` | JSON `Finished`                                 | `re`: the finish answered                         | 8.12     |
| `probe`       | `to-program` | JSON `Probe`                                    | none (answered by a `probed`)                     | 4.10     |
| `probed`      | `to-host`    | JSON `Probed`                                   | `re`: the probe answered                          | 4.10     |
| `here`        | `to-host`    | JSON `Here`                                     | none                                              | 4.11     |
| `lend`        | `to-host`    | JSON `Lend`                                     | none (answered by a `lent`)                       | 8.13     |
| `lent`        | `to-program` | JSON `Lent`                                     | `re`: the lend answered                           | 8.13     |
| `list`        | `to-host`    | JSON `List`                                     | none (answered by a `listed`)                     | 8.14     |
| `listed`      | `to-program` | JSON `Listed`                                   | `re`: the list answered                           | 8.14     |
| `open-file`   | `to-host`    | JSON `OpenFile`                                 | none (answered by an `opened-file`)               | 8.14     |
| `opened-file` | `to-program` | JSON `OpenedFile`                               | `re`: the open-file answered                      | 8.14     |
| `forget`      | `to-host`    | JSON `Forget`                                   | none                                              | 8.14     |
| `msg`         | both         | one JSON object: a view message (9.2)           | none                                              | 9        |
| `closed`      | `to-program` | JSON `Closed`                                   | `re`: the open, dismiss or bye it answers, if any | 6.4, 10  |
| `bye`         | `to-host`    | JSON `Bye`                                      | none (answered by a `closed`, 10.3)               | 10.3     |
| `dismiss`     | `to-host`    | JSON `Dismiss`                                  | none                                              | 10.8     |
| `take`        | `to-program` | JSON `Take`                                     | none                                              | 10.9     |

The JSON types are in Appendix A. A sender MUST NOT send a kind in a direction
the table does not list. A receiver MUST ignore a message of a kind it does not
know; decoders deliver every well-formed message whatever its kind and leave this
to the receiver. A message of a known kind that arrives in the other direction,
or whose payload is not valid JSON where the kind has JSON, is ignored too.

**JSON text.** A JSON payload is one line of compact JSON (no whitespace outside
strings) in which every character the rule of Section 4.2 forbids is escaped. The one exception is
a message of a view that the host passes on to the program as it came: it keeps the spaces
between its tokens, and loses only the tab, line feed and carriage return (Section 9.3).
A sender writes: `"` as `\"` and `\` as `\\`; U+0008, U+0009, U+000A, U+000C and
U+000D as `\b`, `\t`, `\n`, `\f` and `\r`; every other code point below U+0020,
U+007F and every code point from U+0080 up as `\uXXXX` with lowercase hex
digits, a surrogate pair from U+10000 up; everything else as itself. For the
types of Appendix A the members are written in the order given there. A JSON
encoder that only escapes non-ASCII text still writes DEL raw: escape it
yourself. Receivers parse any valid JSON, with one limit: a text whose arrays and objects
nest **128 levels deep or more**, the outermost counting as the first, is not accepted, and a
sender MUST NOT write one. A receiver drops it as it drops a text that is not JSON, so that no
two receivers need build a tree to agree on what a message is (Section 9.3).

```frame fixtures/to-program/welcome.frame
<ESC>_pencere;welcome;id=1,re=1;{"version":1,"token":"q7Vh2sB0xJm9kLw4TzN1cA","host":{"name":"pencere-test","version":"0.0.0"},"features":["dismiss"],"views":[{"kind":"web","versions":["0.1"]}]}<ESC>\
```

### 4.6 Limits

| Limit                                 | `to-host`           | `to-program`      |
| ------------------------------------- | ------------------- | ----------------- |
| A frame, `ESC _` and `ESC \` included | 4096 bytes          | 511 bytes         |
| A message's payload                   | 16 MiB (16 777 216) | 6 MiB (6 291 456) |

A receiver MUST drop a frame or a message over its direction's limit (errors
`too-long` and `message-too-long`). A sender MAY always send smaller frames.

The two directions differ because the second one passes through the tty's input
queue, which is small and which a program that is not reading does not drain.
511 is derived, not chosen, from the operating limits of that queue on the two
systems examined; the derivation is Appendix B. 4096 is the size kitty's graphics
protocol allows for the payload of a chunk; here it bounds the whole frame. The
message limits are protocol constants, not measurements: they bound what a
receiver has to buffer.

The limit toward the program is not 1 MiB because a message of a view has that size
(Section 9.3) and no more, but six times it: the host writes a view's message in the form of
Section 4.5, where a character that a frame cannot carry becomes an escape of six bytes (a DEL
is `\u007f`), and a message that is within the view's limit must always be writable. The escapes
are the transport's, and they are split into frames like the rest of the message.

Bundle limits are in Section 8.2.

```frame fixtures/to-program/limit-frame.frame
<ESC>_pencere;msg;id=7;{"pad":"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"}<ESC>\
```

### 4.7 Receiving

A receiver reads a stream of bytes and finds frames in it. A host that obtains
APC bodies from its terminal parser, rather than raw bytes, follows the same
rules from step 2 on for each body; the parser has done step 1 and the
termination in step 4, and bytes it consumed or discarded (many parsers ignore
C0 controls inside a string) are invisible to the host, which is why senders MUST
NOT rely on any of them.

1. Scan for `ESC _`. Every other byte is noise — terminal output, typed
   characters, the terminal's answer to `CSI c`, other protocols' APC strings
   (`ESC _` followed by anything but `pencere;`) — and is skipped without
   error.
2. After `ESC _`, collect body bytes. Once they differ from the prefix
   `pencere;`, the string is not this protocol's; return to step 1. A string that
   ends before the prefix is complete, however it ends, is not this protocol's
   either: it is skipped without error, and steps 3 and 4 apply only to a string
   whose prefix is complete.
3. A byte below 0x20 other than ESC, or above 0x7E, ends the frame (error
   `malformed`); resume scanning after it.
4. ESC followed by `\` ends the frame. ESC followed by `_` ends it as `malformed`
   and starts a new frame. In any other case the frame ends as `malformed` and
   scanning resumes at the byte after that ESC.
5. A frame longer than the limit ends as `too-long` the moment it exceeds it;
   resume scanning after the current byte (the rest of the frame is noise).
6. A completed frame is parsed with the grammar and Section 4.3. A frame that
   does not parse is dropped (error `malformed`). A frame that does is a chunk
   and goes to Section 4.4.

A frame or message that is dropped has no other effect than ending an open
message. Receivers MAY report the error names — `malformed`, `too-long`,
`chunk-order`, `abandoned`, `message-too-long` — for diagnostics; the
fixtures use them. A stream that ends inside a frame produces nothing.

Delivery is not guaranteed and is not acknowledged. The tty may flush its input
queue (on a signal character unless `NOFLSH` is set, Appendix B), a stream may
be cut, a process may die. Whatever depends on a message therefore has its own
bounded wait (Sections 5.3, 8.4, 10), and a message that does not arrive is
never retried silently by this protocol.

```frame fixtures/invalid/to-host/bad-chunk-order.frame
<ESC>_pencere;msg;id=4,more=1;{"call":{"id":1,<ESC>\
<ESC>_pencere;msg;id=4,seq=2;"method":"list"}}<ESC>\
```

The example is refused with `chunk-order`: chunk 1 is missing, so chunk 2 does not
continue the open message, which is dropped.

### 4.8 Writing to the program

The host writes into the input side of the pane's tty, which accepts a limited
number of bytes while the program does not read (Appendix B).

- A host MUST write without blocking its own event loop, MUST expect a write
  to take fewer bytes than it was given, and MUST keep the rest and write it as
  the tty accepts it. Nothing — a keystroke, another frame — may be written
  between the first and the last byte of a frame; a keystroke that arrives
  meanwhile waits. The one exception is a signal character (below).
- A signal character flushes the tty's input (Appendix B, fact 4), so what is written after it
  is read by whatever reads the tty next, and what is written before it and not yet read is gone.
  A host that writes one (⌃C, ⌃\ or ⌃Z) for the program of a view MUST therefore put it **first**:
  it drops everything of the view's it has not written yet, including the rest of a
  frame it has begun, and writes nothing of the view's after it. It does not wait for the
  frame that was under way, and it does not write the character behind frames that are waiting.
  The three characters are the program's whatever the view is (Section 11.3).
- Once the host knows the program has ended (Section 10.3) it MUST NOT begin a frame, because
  whatever reads the tty next would receive it as typed input, until a `hello` shows that a program
  is reading again. The one exception is the single `closed` that answers a `bye` it believes
  (Section 10.3). A frame already begun is finished, as the first item asks and as Section 9.3
  says: the rest of a frame left in the input would reach whatever reads next as a frame that
  never ends. A view that has closed is not the end of the program: the host still writes the
  `closed` that tells the program (Sections 10.5, 10.6 and 10.8) and answers a later `hello`.
- A host MUST NOT hold more than 16 MiB (16 777 216 bytes) of what a view says waiting to be
  written to the program (the messages of the view that it passes on, Section 9.3; its own frames
  are few and small and are not counted). A program that does not read leaves everything the tty
  does not take in the host, and a view can say a good deal. The host asks before it holds a
  message: if that message would take the words of the view that wait past the bound, it does not
  hold it, it drops the words of the view that it has not begun to write, as it does for a signal
  character, and it closes the view with `closed`, `reason` `error`, `code` `view` (Section 9.8). (A host that
  draws the view itself holds a well-behaved view back well before the limit: the kit's
  `program.send` answers `full` and `page.room` tells the view when it may send again, so that
  such a view slows down and is not closed.) The `data` that answers a `read` (Section 8.9) is
  what the view brings the program and is held the same way: it counts toward the bound, and a
  signal character drops it as it drops the view's words; it is the one message of the host's own
  that is. A **program author** should know that a host
  MAY stop reading the pane's output while its view is behind: a program that writes a great deal
  of output while its view says a great deal may find its own writes waiting until the program
  reads what the view said.

### 4.9 Terminal modes

Before it sends `hello`, a program MUST put its tty into non-canonical mode
(`ICANON` off), switch `ECHO` off and leave `ISIG` on, and it MUST restore the
modes it changed when it stops using the terminal, on every exit path it can
run code on.

- Without non-canonical mode a reply is not read: a canonical tty delivers
  input only up to a line terminator, which a frame never contains, and
  discards input over its queue limit (Appendix B).
- With `ECHO` on the tty would write every reply back onto the screen.
- `ISIG` stays on so that ⌃C reaches the program as SIGINT (Section 10.4).

### 4.10 Proving where the host's own route ends

A host may have a way of its own to the machine the program runs on (a tunnel it keeps, the connection of
a remote shell) that carries bytes for something it shows the person other than the messages of this
document. It is the second thing that may travel another way than the stream (Section 4, with the folder
of Section 8.11), and it is bound the same way: what is asked of the program and what it answers are
messages, and the program learns of the route from the messages alone. What crosses on the route itself is
one token, once.

A route says nothing of where it ends. A remote shell inside a remote shell, a container with a network of
its own, a home directory two machines share, and a shell opened by hand in a pane of the person's own
machine all have a `localhost` that is not the program's. A host therefore does not take a route for the
program's machine because of what it knows of the pane: it uses a route for traffic only once the route
has shown that it reaches the **loopback of the program's machine** (the loopback interface, `127.0.0.1`,
of the network the program is in). The proof is a `probe` and what the program does with it.

**Asking: `probe`.** The host sends the program a `probe` with a `token` of its own: 32 lowercase hex
digits of the host's randomness, new for each `probe` and not any other token of this document. It says in
`ttl` how many seconds the listener may stay up, a whole number from 1 to 30. A host sends a `probe` only
when the `features` of its `welcome` list `probe` (Section 5.2), only while the program has a view open
(Section 10.2), and one at a time. A program with no view open ignores a `probe`.

**The listener.** A program that gets a `probe` opens a TCP listener on `127.0.0.1` of its own machine, at
a port the system chooses, and no other address: not a wildcard, not `::1`, not the address of an
interface. It answers with a `probed` whose `re` is the id of the `probe` and whose `port` is the port of
the listener. The listener accepts one connection. When it has accepted it, the program closes the
listener, and then writes the `token` on the connection, as the 32 bytes of its digits and nothing else,
reads nothing, and closes the connection. A connection that comes after that finds no listener. If no
connection comes within `ttl` seconds of the answer, or the view ends, or the program ends or gives the
terminal back (Section 10.3), the program closes the listener. A program has at most one listener, and
opens another only when it is asked again.

```frame fixtures/to-program/probe.frame
<ESC>_pencere;probe;id=3;{"token":"3f9c2a7be1d84056a9c4e7b1d2f80a65","ttl":10}<ESC>\
```

```frame fixtures/to-host/probed.frame
<ESC>_pencere;probed;id=7,re=3;{"port":43211}<ESC>\
```

**Reading it back.** The host connects, by the route it is trying, to that port of the loopback of the
program's machine, and reads the `token` back. If the bytes it reads are the `token` it sent, the route
reaches the loopback of the program's machine, in the network the program is in: only that program, or one
that read the host's input, knows the `token`, and a listener that is somewhere else does not. If it cannot
connect, or reads something else, or the connection ends before 32 bytes have come, the route has not shown
that it does: the host has no route, and does not try another for the same traffic, whatever else it knows.
A host waits a bounded time for the `probed`, and a program that does not answer, because it
does not know the kind or because it has no sandbox that lets it listen, is a route that was not shown. The
host believes the first `probed` whose `re` is the id of the `probe` it sent, and no other. It does not
keep the proof for a different route, or for a pane that has taken another program, and asks again when
either changes.

**The answer when there is no listener.** The `probed` of a program that cannot open the listener has a
`code` and no `port`:

- `busy`: a listener of the program's is up already;
- `io`: the program could not open a listener on `127.0.0.1`;
- `invalid`: the `token` is not 32 lowercase hex digits, or `ttl` is not from 1 to 30.

```frame fixtures/to-host/probed-error.frame
<ESC>_pencere;probed;id=7,re=3;{"code":"busy"}<ESC>\
```

### 4.11 Telling which programs share a machine

A terminal that hosts many views runs their programs wherever the person put them: on the person's
machine, in a remote shell, in a container, in a remote shell inside one. Whether two programs run on the
**same machine** (and so read the same files, and one can name a file to the other by its path) is
not for the host to guess from what it knows of the panes, as Section 4.10 says of its own route: a
shell inside a shell, a container with its own file system and a home directory two machines share all
make the guess wrong. The programs show it, to each other, and tell the host what they found.

A host that does this lists `here` in the `features` of its `welcome` and puts a `token` of its own in the
member `here` of it (Section 5.2): 32 lowercase hex digits, from the host's randomness, and new for every
`welcome` it writes, a restart (Section 5.4) included. The token is what the program is known by to the
other programs of the machine for as long as the program runs on that `welcome`.

**The folder.** A program that was offered a `here` makes, in the folder `/tmp/pencere-here-<euid>` of the machine it
runs on (`<euid>` the number of the user it runs as), a named pipe (FIFO) that is called by the token, and
keeps it open for reading, reading nothing, until it ends; then it removes it. The folder is made by the first program
that needs it, with the mode `0700` and for its owner alone; a program that finds the folder is not a
directory it owns, or is a link, or has a mode that lets another user in, proves nothing, and says nothing
of what it did not find. A program never follows a link in the folder (it opens each name with
`O_NOFOLLOW`) and never writes into a pipe.

**Looking.** The program then lists the folder and tries to open each other pipe in it for writing without
blocking (`O_WRONLY|O_NONBLOCK`) when the pipe is a pipe that its owner made. An open that succeeds shows
that a program of the **same user on the same kernel** is reading that pipe; an open that fails with `ENXIO`
shows that none is (the pipe is left by a program that is gone, or by a program in another machine
that shares the folder). The program closes it at once and writes nothing. A pipe that nobody reads and that
is more than a minute old is removed by the program that finds it.

**Saying: `here`.** The program says what it found in a `here`: the `seen` tokens, a list of at most 64 of them
(each 32 lowercase hex digits), and `stage`, whether the proof of Section 8.11 held for the `stage` of the
`welcome` (`false` where the `welcome` had none). It sends one `here` for each `welcome`
that offered the feature, as soon as it has looked, and never writes to the pipes of the others. The host
ignores a `here` that is not well formed and one that comes when it offered none.

```frame fixtures/to-host/here.frame
<ESC>_pencere;here;id=4;{"seen":["3f9c2a7be1d84056a9c4e7b1d2f80a65","0b5d7c1e9a3f4682d0e1c7a95b3f8d24"],"stage":true}<ESC>\
```

**What the host makes of it.** Two views are **on the same machine** when the `seen` of one holds the token of
the other's current `welcome`. (The one that started later sees the one before; programs that started at
the same time, each having written its pipe before it looked, are seen by at least one of the two.) The
host gives no weight to what a program says it saw of a token it never issued, and takes the token of a
`welcome` that is over, or of a program that has ended, for nobody's. What the host decides on it is a **hint** for what it shows the
person (the pointer of a drag that moves rather than copies) and for whom it asks for a path
(Section 8.13): the program that acts on a path checks it again itself (Section 8.13), and a program
that did not say `here` is on no machine but its own.

## 5. Capability query and versions

### 5.1 The query

A program that wants to know whether its terminal can host a view writes a
`hello` frame, then `CSI c` (primary device attributes, `ESC [ c`), then reads
its input. The fence is what tells "no host" from "no answer yet".

A `hello` has two members, and both are required: `versions`, the protocol versions the
program speaks (Section 5.4), and `views`, the kinds of view it can show (Section 5.5), in the
order it prefers them. Each entry of `views` has a `kind`, the name of a kind, and `versions`, the
versions of that kind's interface that the program speaks, in the order it prefers them. The two
`versions` are different things with one name: the first is a list of integers and names the
version of this document (the wire), the second is a list of strings and names the version of a
kind's interface (Section 5.5); the names are not to be changed, and a reader keeps them apart by
where they stand.

A host ignores a `hello` that lacks either member, whose `versions` is not a list of integers,
whose `views` is empty, or whose `views` is not a list of objects with a string `kind` and a
`versions` that is a list of strings, as it ignores a message it cannot read. A `versions` that is
an empty list is a list: the program speaks no version that the host does, and the host answers
with `supported` (Section 5.2). A kind that is listed twice counts once, at its first place.

```frame fixtures/to-host/hello-fence.frame
<ESC>_pencere;hello;id=1;{"versions":[1],"views":[{"kind":"web","versions":["0.1"]}]}<ESC>\
<ESC>[c
```

A program that can show two kinds, one of them in two versions:

```frame fixtures/to-host/hello-views.frame
<ESC>_pencere;hello;id=1;{"versions":[1],"views":[{"kind":"lua","versions":["0.5","0.4"]},{"kind":"web","versions":["0.1"]}]}<ESC>\
```

### 5.2 The answer

A terminal that supports this document reads the frames in its output in
stream order, so it handles `hello` before it handles the `CSI c` that follows.
It answers by writing a `welcome` frame into the pane's input **before** it
writes the reply to that `CSI c`. A host MAY decline to answer (Section 6.2); the
program then sees only the reply to `CSI c`.

The host chooses the greatest protocol version both support. If there is one, it issues a
token (Section 6.1) and answers with `version`, `token`, `host`, `features`, `views` and, when
there is something to say in it, `opens`, and `re` set to the hello's id. If there is none (the
`versions` of the `hello` is empty, or names none the host speaks), it answers with `supported`
and `host` only.

`features` lists the optional parts of this document the host supports: `dismiss`
(Section 10.8), `stage` (Section 8.11), `probe` (Section 4.10), `folder-write` (Section 8.12), `here`
(Section 4.11), `lend` (Section 8.13) and `folder-read` (Section 8.14). A program uses only what is
listed and ignores a name it does not know. (Every view arrives as a bundle, Section 8, so that is no feature.) A host
that lists `stage` says where its folder on the program's machine is in `stage`, a member next to
`features` with the `dir` of the folder and the `token` its `marker` file holds; a `stage` without
the feature, or the feature without a `stage` that is well formed, is no offer. A host that lists
`here` says its `token` in `here`, a member next to `features`: 32 lowercase hex digits, new for each
`welcome` (Section 4.11); a `here` without the feature, or the feature without a `here` that is well formed,
is no offer either. The feature `lend` is a host that asks programs for the paths of what the person carried
from a view to another (Section 8.13), and has no member of its own; so is `folder-read`, a host that
lets a program read a folder the person gave (Section 8.14).

```frame fixtures/to-program/welcome-folder-write.frame
<ESC>_pencere;welcome;id=1,re=1;{"version":1,"token":"q7Vh2sB0xJm9kLw4TzN1cA","host":{"name":"pencere-test","version":"0.0.0"},"features":["dismiss","folder-write"],"views":[{"kind":"lua","versions":["0.1"]}]}<ESC>\
```

```frame fixtures/to-program/welcome-folder-read.frame
<ESC>_pencere;welcome;id=1,re=1;{"version":1,"token":"q7Vh2sB0xJm9kLw4TzN1cA","host":{"name":"pencere-test","version":"0.0.0"},"features":["dismiss","folder-read"],"views":[{"kind":"lua","versions":["0.1"]}]}<ESC>\
```

```frame fixtures/to-program/welcome-here.frame
<ESC>_pencere;welcome;id=1,re=1;{"version":1,"token":"q7Vh2sB0xJm9kLw4TzN1cA","host":{"name":"pencere-test","version":"0.0.0"},"features":["dismiss","here","lend"],"here":{"token":"8c1e4f7a29b05d36e1a8c4f09b2d7e53"},"views":[{"kind":"lua","versions":["0.1"]}]}<ESC>\
```

```frame fixtures/to-program/welcome-stage.frame
<ESC>_pencere;welcome;id=1,re=1;{"version":1,"token":"q7Vh2sB0xJm9kLw4TzN1cA","host":{"name":"pencere-test","version":"0.0.0"},"features":["dismiss","stage"],"stage":{"dir":"/home/alice/.pencere/stage/6d0f9f1c","token":"3f9c2a7be1d84056a9c4e7b1d2f80a65"},"views":[{"kind":"lua","versions":["0.1"]}]}<ESC>\
```

`host` says which terminal answered, as two strings: `name` and `version`. `name` is the stable name
of the host's product, in lower case, and it is the same on every channel and in every build of that
product: a development build of a terminal answers with the terminal's name, not one of its own. A
program compares it with the names it knows by equality, whole. `version` is the host's own text:
this document promises it no form and no order, and a program compares it only for equality, to see
that it is the one it saw before; it MUST NOT parse it or put two of them in order. A host sends the
name of its own product and no other, and has no member that says it is compatible with another host:
a program that has not met the name reads it as it reads any other, and MUST NOT refuse, leave out or
limit anything because of it. A reader skips a member of `host` it does not know. A `host` that is
not an object with a `name` and a `version` that are strings is read as if it were absent, and the
rest of the message stands: a program that does not know which terminal it is in goes on, and a
missing `host` is never the reason to ask the person to update the terminal.

What a host can do is found in `features` and, for what the kit draws, in the kit's `pencere.has`,
not in its name; the name is for words (a report, a hint), and for work that only that terminal does.
Such work is no message of this document: a program that wants it runs the terminal's own command
and looks that the command is there, because the name says which terminal answered and not what is
installed on the machine the program runs on. A host that adds parts of its own names them in
`features` and in the kit's `pencere.has` with its own name and a dot first (`name.part`); the names
of this document never begin with the name of a host.

`views` lists what the host will open: the kinds of the `hello` and, for each, the versions of its
interface that the program and the host both speak. For each entry of the `hello`'s `views`, in
order, the answer has an entry with the same `kind` and `versions` cut down to the versions the host
also offers, in the order the program listed them; an entry whose kind the host will not open, or
that shares no version with the host, is left out. The host only eliminates: it never reorders, and
never adds a kind or a version the program did not list. A name that is not in the table of Section
5.5 is a kind the host will not open. `views` is present in every `welcome` that carries a token,
and it is empty when the program and the host share no kind at a version: the host answers all the
same, with a protocol version and a token, so that the program knows at once that there is a host and
nothing it can show, and does not wait.

`opens` says why the host left a kind out when it was only for want of a version in common. For each
entry of the `hello`'s `views`, in order, whose kind the host opens but at none of the versions the
program listed, it has an entry with that `kind` and **the versions the host does open of it**, in the
host's own order. It is left out when there is no such kind (the examples below have none), and it
never names a kind the host will not open. It is for people and for the program's diagnostics: it
changes nothing about which kinds the program may open (`views` alone does that), and a program that
finds nothing to open in `views` but a kind in `opens` SHOULD say so in words that name both sides
(Section 5.3). A restart `welcome` (Section 10.7) lists every version the host speaks in `views`, so it
has no `opens`. The answer of a host that opens web pages at `0.1` and the kit's interface at `0.1`
to a program that listed `lua` at `0.2` and `web` at `0.1`:

```frame fixtures/to-program/welcome-opens.frame
<ESC>_pencere;welcome;id=1,re=1;{"version":1,"token":"q7Vh2sB0xJm9kLw4TzN1cA","host":{"name":"pencere-test","version":"0.0.0"},"features":["dismiss"],"views":[{"kind":"web","versions":["0.1"]}],"opens":[{"kind":"lua","versions":["0.1"]}]}<ESC>\
```

```frame fixtures/session/handshake/02-out.frame
<ESC>_pencere;welcome;id=1,re=1;{"version":1,"token":"q7Vh2sB0xJm9kLw4TzN1cA","host":{"name":"pencere-test","version":"0.0.0"},"features":["dismiss"],"views":[{"kind":"web","versions":["0.1"]}]}<ESC>\
```

```frame fixtures/to-program/welcome-versions.frame
<ESC>_pencere;welcome;id=1,re=1;{"version":1,"token":"q7Vh2sB0xJm9kLw4TzN1cA","host":{"name":"pencere-test","version":"0.0.0"},"features":["dismiss"],"views":[{"kind":"lua","versions":["0.5","0.4"]},{"kind":"web","versions":["0.1"]}]}<ESC>\
```

The host in this example opens `lua` at `0.4` and `0.5` and `web` at `0.1` (made-up versions, so that
the example shows several at once; a host of this draft opens one version of a kind, Section 5.4); the program's `hello`
(`session/several-versions`) listed `lua` at `0.6`, `0.5` and `0.4`, and `web`. The version
`0.6` is left out because the host does not speak it, and the two
versions of `lua` that remain are in the program's order, not the host's.

```frame fixtures/to-program/welcome-unsupported.frame
<ESC>_pencere;welcome;id=1,re=1;{"supported":[1],"host":{"name":"pencere-test","version":"0.0.0"}}<ESC>\
```

```frame fixtures/to-program/welcome-no-views.frame
<ESC>_pencere;welcome;id=1,re=1;{"version":1,"token":"q7Vh2sB0xJm9kLw4TzN1cA","host":{"name":"pencere-test","version":"0.0.0"},"features":["dismiss"],"views":[]}<ESC>\
```

### 5.3 What the program concludes

| What the program reads first                                              | Conclusion                                                                                                                                                                                                                                                                                                                                                                                                |
| ------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| A `welcome` with `version` and `token`, `re` equal to its last hello's id | There is a host. If `views` has a kind, go on with Section 6 and open the first it can show, at the first version listed for it. If `views` is empty, there is a host and nothing to open: fall back at once, as with no host (Section 13); do not wait and do not send `open`. If `views` is empty and `opens` names a kind the program listed, say in words which versions would have served, as below. |
| The terminal's answer to `CSI c` (`ESC [ ? … c`)                          | There is no host. A `welcome` that arrives later MUST be ignored.                                                                                                                                                                                                                                                                                                                                         |
| A `welcome` with `supported` and no `version`                             | There is a host that shares no version with this program. Treat as no host.                                                                                                                                                                                                                                                                                                                               |
| Nothing                                                                   | After a time, no host. The time SHOULD be 2 seconds; a program MAY wait longer on a slow link.                                                                                                                                                                                                                                                                                                            |

2 seconds is a precedent, not a measurement (Appendix D). A program that
concludes "no host" MUST NOT send further frames of this protocol (Section 13).
One that concluded by timeout SHOULD discard a late answer to `CSI c`
(`ESC [ ? … c`) for as long as it still reads the tty, so that it does not reach
a shell as typed text.

A program that falls back because `views` is empty, and finds in `opens` a kind it listed, SHOULD
say what would have served before its fallback runs, in a sentence that names the kind and the
versions of both sides and tells the person to update the older of the two, for instance `this program
is written for lua 0.2; this terminal opens lua 0.1; update the older of the two`; the libraries of
this repository print it on the program's standard error as `pencere: <sentence>`. A program that finds nothing in `opens` says nothing of the kind: the host
does not open what it lists, or there is no host.

A `welcome` is only believed when the program has sent a `hello` and
the `welcome` answers it; an unsolicited `welcome` is handled by Section 10.7 or ignored.

```frame fixtures/to-program/noise.frame
<ESC>_pencere;welcome;id=1,re=1;{"version":1,"token":"q7Vh2sB0xJm9kLw4TzN1cA","host":{"name":"pencere-test","version":"0.0.0"},"features":["dismiss"],"views":[{"kind":"web","versions":["0.1"]}]}<ESC>\
<ESC>[?62;4cls<CR>
```

(The example is a `welcome` followed by the terminal's answer to `CSI c` and a
typed `ls` with its carriage return; a decoder delivers the one `welcome`.)

### 5.4 Versions

A protocol version is a positive integer. `hello` lists the versions the program speaks.
This document defines version 1. An implementation of version N MUST also
implement version N−1 (when N is greater than 1) and a program SHOULD list both,
so that a program built against one release and a host built against the next
or the previous still meet. A published version's fixtures never change; a
change of the wire is a new version with new fixtures.

The versions of a kind (Section 5.5) are another thing and do not move with this one: they are the
versions of the interface a view of that kind is written against.

The versions of the kinds `lua` and `web` (Section 5.5) follow one rule while this document is a
draft and another from its first general release on. The number of `lua` is that of the page API
of the global `pencere`, and the libraries the host brings with it (`@pencere/*`, [`kit/spec/library.md`](../../kit/spec/library.md)) are a
part of that API and follow the same rule.

**While this document is a draft,** the versions of `lua` and `web` are `0.x`.

- A change that an existing view can notice moves the minor number: `0.2` after `0.1`. A function
  that means something else, a member or a message that is renamed or dropped, and a behaviour
  that is not what it was are such changes.
- An addition does not move it: a new function, a new element, a new colour role, a new optional
  member of a message. A script or a page that uses something a later version added asks first
  whether it exists (`if pencere.x then`).
- A host opens one version of a kind, the one it has, and an `open` of any other is refused as
  `unsupported` (Section 6.4). A program whose version the host does not open is not opened: the
  host names the version it does open in `opens` (Section 5.2) and the program says so in a
  sentence (Section 5.3).

**From the first general release of this document on,** a version is `1.0` at first, a host may open
several versions of a kind, and the numbers move by these rules:

- A change that no existing view can notice is a new **minor** version, `1.1` after `1.0`: a new
  function, a new element, a new colour role. A minor version only adds.
- A host opens every published minor version of a major (Section 5.5), and the newest major
  together with the one before. A host that has stopped opening a version refuses an `open` for
  it as `unsupported` (Section 6.4).
- A new **major** version, `2.0` after `1.1`, comes only when a function of the page API has to mean
  something else and a new name cannot do it. A new element or a new role is an addition for a
  script, not a reason for a major version.
- Every change is one of two sorts: one that applies to every view (a fix of security, of a limit
  or of a bug), or one that applies only to a view opened at the version that carries it (a
  behaviour). The `CHANGELOG` of the package that carries the change says which.
- A new kind of event reaches only a view opened at the version that adds it.
- A script that uses something a later version added asks first whether it exists
  (`if pencere.x then`).

A program whose `hello` listed a version the host does not open finds out from `opens` (Section
5.2), and its library says so in words that name both sides (Section 5.3).

A program MAY send `hello` again at any time; each answered `hello` gets a new
token (Section 6.1).

### 5.5 Kinds of view and their versions

What a view is made of is the program's to say and the host's to accept: it is not inferred
from the files of a bundle. A **kind** of view is named by a string in a closed table that this
document defines, and each kind has **versions**, which name the interface a view of that kind is
written against:

| Name  | The view                                                                                                         | What its version names                                                                          |
| ----- | ---------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------- |
| `lua` | A script in the Lua language that the host runs, with an interpreter of its own, in a sandbox, and draws itself. | The Lua page API of the kit, the global `pencere` (`pencere.version` is the version, a string). |
| `web` | A web page, shown in a web view of the host's.                                                                   | The bridge of Section 9.4 between the page and its host: now `0.1`.                             |

A version is a string of two numbers, `major.minor`, such as `0.5`:

```abnf
version = number "." number
number  = "0" / ( %x31-39 *8DIGIT )
```

Versions are compared for equality and for nothing else; the order of a list is the preference of
whoever wrote it. What a version means is the interface's. For the kit, `lua` `0.2` is the page API
whose `pencere.version` is the string `"0.2"`; the rule that moves the numbers is in Section 5.4.
The examples in this document use made-up versions (`0.4`, `0.5`, `0.6`) so that they show several
at once, which a host of this draft does not open. For `web`, a change to a message of Section 9.4
that an existing page can notice moves the minor number, and an optional member added to a message
does not. While this document is a draft a host opens one version of a kind; from its first general
release on it MAY open several, and the program chooses among those both speak (Section 5.2).

A host does not compare versions for "newer" or "older"; it **lists every version it accepts**. From
the first general release on, a host that speaks `M.n` of a kind and accepts the earlier minor versions of the same major, as
every host of the kit should (a minor version only adds, Section 5.4), lists each of them (`M.0`
up to `M.n`) and opens each; a program written against `M.k` and not `M.n` is then opened under
`M.k`, the version it was written for. No rule makes `1.2` stand in for `1.0`: if `1.0` is not
listed, it is not opened.

The table grows with this document; a name in `hello.views` that a host does not know is a kind it
does not open, and it leaves it out of its `welcome`. A kind for which no version is shared is a kind
the host cannot open for this program, and it leaves it out as well (Section 5.2). The program names
the kind and the version again in its `open` (Section 6.3), and an `open` of a kind, or of a version
of it, that the `welcome` of its token did not list is refused as `unsupported` (Section 6.4).

The kind `lua` is the **kit view**, the view the host draws itself (Section 9.8). It
has a script for an entry and no document. The kind `web` is a page and has an HTML
document for an entry; it is the one kind that reaches the host with messages of its own (Section 9.4).

The kind `lua` has **files beside the bundle** (Sections 8.8 to 8.10): a host that opens it
speaks `attach`, `detach`, `read` and `write`, and a program learns that it may send them from the
kind it opened, not from a feature of the `welcome` and not from a version. A page has none, and the
host answers those messages as Sections 8.8 to 8.10 say it does when no view runs. The host's folder (Section 8.11) is
a feature, not a version: whether a host can reach the program's machine does not depend on the
interface of a view. A program uses it for the files of the views that have files.

## 6. Opening a view

### 6.1 The token

A token is 16 bytes from a cryptographically secure random generator, written as
base64url without padding (RFC 4648 § 5), 22 characters. A host keeps at most one
outstanding token per pane.

- A token is spent by the first `open` that carries it, whatever the outcome of
  that `open`. A token that opened a view stays that view's identity for as long as the
  view is opening or open: the program's `bye` (Section 10.3) is believed only
  when it carries it, and no `open` can spend it again.
- A token is replaced when the host issues another for the same pane (another
  answered `hello`, or Section 10.7). The replaced token is no longer valid.
- A token ends when the pane's program ends, and a host MAY end it sooner. It does
  not end with a view: a token issued while a view was opening or open is
  still good when the view is gone (Section 10.2).
- An `open` with a token that does not match has no effect on the outstanding one.

A program that merely writes to the stream — a file shown with `cat`, a
program in the background — can send `hello` but cannot read the answer, so it
cannot open a view (Section 14).

```frame fixtures/session/token-single-use/05-in.frame
<ESC>_pencere;open;id=3;{"token":"q7Vh2sB0xJm9kLw4TzN1cA","view":"web","version":"0.1","program":"containers","title":"Containers","access":{"connect":["https://api.example.com"],"permissions":["clipboardWrite"]},"bundle":{"entry":"index.html","files":[{"path":"index.html","sha256":"aeba6c19a632d2153a9e336a88b385d438c474a996d5be1408f6cd2ca6898e54","size":132,"type":"text/html"},{"path":"app.js","sha256":"bcc81d22a717681517bc99bbad72438377e02c19583fae67522475fd8b3ca62c","size":67,"type":"text/javascript"},{"path":"style.css","sha256":"72735d03f2b7e5a9ddb8ebe1c5fde2da88aa74292ba7ac608490a94f0ebbac0e","size":61,"type":"text/css"}]}}<ESC>\
```

The session in the fixtures `session/token-single-use` shows this `open` refused:
the token was spent by the first.

### 6.2 Hardening the answer to a hello

The answer is written into the pane's input, where whatever reads the tty
next takes it for typed characters (Section 14). A host SHOULD therefore answer
only when what it can observe fits a program that is waiting for it. The same
holds for the refusal of an `open` whose token is not the outstanding one
(Section 6.4): a stream anyone can write to can send that as easily as a
`hello`, so where a `hello` would go unanswered such an `open` is ignored.

- **Shell integration.** While the shell reports that a prompt is being edited
  (OSC 133 between the end of the prompt and the start of the command), a host
  ignores frames of this protocol.
- **Foreground process group.** On a pane whose tty the host owns locally, a
  host answers only while the tty's foreground process group is not the shell's
  own, that is, while a command is running.
- **Terminal modes.** On the same panes, a host answers only if the tty is
  non-canonical with echo off, the state Section 4.9 requires of a program
  before it sends `hello`; a command that merely prints a file leaves the tty as
  the shell set it.

A pane whose program runs on another machine offers none of the last two to
inspect, and a host skips them there. These checks narrow what a hostile stream
can provoke; the token is what stops it opening a view.

### 6.3 The open request

A program that received a `welcome` with a token writes an `open` message,
having switched to the alternate screen (Section 6.5). Its members, in this order:

- `token`: the token from the `welcome`. REQUIRED;
- `view`: the kind of view (Section 5.5), one of the `views` of the `welcome` that issued the
  token. REQUIRED. The host does not work it out from the bundle;
- `version`: the version of that kind's interface that the view is written against, a string, one
  of the versions the `welcome` listed for the kind. REQUIRED;
- `program`: what the program calls itself, and `title`: what it calls the view. OPTIONAL strings,
  for every kind. They are text the program wrote, so the host cuts them and leaves out control
  characters and bidirectional overrides before it draws them in its own interface
  (Sections 7.3 and 12.4);
- `icons`: OPTIONAL, a list of icons for the program (Section 7.3);
- `takes`: OPTIONAL, a list of the kinds of thing the program takes while it runs: `url`, `file` and `folder`
  (Section 10.9);
- `access`: OPTIONAL, for a `web` view: the origins and the browser capabilities the page asks to
  reach, which the person is asked about (Section 12.2). It is not read for a `lua` view,
  which reaches nothing that the host does not hand it;
- `bundle`: the bundle of Section 8, REQUIRED for every kind. The `type` of its entry has to be that
  of the kind: `text/html` for `web`, `text/x-lua` for `lua`.

`access` has up to five members, each a list of strings that may be left out: `connect`, the origins
the page may send network requests to; `resources`, those it may load scripts, styles, images, fonts
and media from; `frames`, those it may nest as frames; `base`, those a `<base>` element may name; and
`permissions`, the browser capabilities it asks for, from the closed list `camera`, `microphone`,
`geolocation` and `clipboardWrite`. An origin is `scheme://host[:port]` with a scheme of `http`,
`https`, `ws` or `wss`, a host that is a DNS name (labels of letters, digits and `-`, up to 63
characters each, 253 in all), an IPv4 address or an IPv6 address in brackets, and a port from 1 to
65535 when there is one; the scheme and the host are read in lower case. The host may be a
**wildcard**, `*.` followed by a name of at least two labels (`*.example.com`, not `*.com`): it
stands for the subdomains of the name, at any depth, and not for the name itself, which is listed
on its own when the page needs it. The question to the person shows a wildcard as it was written
(Section 12.2). A member of another name is ignored, so that a program written against a later
version of this specification can say more than an earlier host knows.

The person is asked about every origin that is listed (Section 12.2), so the lists are bounded to
what a person can read: at most 32 entries in each list of origins and 64 in all of them. The entries are
counted as they are written, whether or not they are origins, and a host MAY enforce lower bounds. An
`open` whose `access` goes over a bound is refused with `limit` (Section 6.4).

```frame fixtures/to-host/open-web.frame
<ESC>_pencere;open;id=2;{"token":"q7Vh2sB0xJm9kLw4TzN1cA","view":"web","version":"0.1","program":"containers","title":"Containers","access":{"connect":["https://api.example.com"],"permissions":["clipboardWrite"]},"bundle":{"entry":"index.html","files":[{"path":"index.html","sha256":"aeba6c19a632d2153a9e336a88b385d438c474a996d5be1408f6cd2ca6898e54","size":132,"type":"text/html"},{"path":"app.js","sha256":"bcc81d22a717681517bc99bbad72438377e02c19583fae67522475fd8b3ca62c","size":67,"type":"text/javascript"},{"path":"style.css","sha256":"72735d03f2b7e5a9ddb8ebe1c5fde2da88aa74292ba7ac608490a94f0ebbac0e","size":61,"type":"text/css"}]}}<ESC>\
```

The `open` of a view the host draws itself is the same without `access`:

```frame fixtures/to-host/open-lua.frame
<ESC>_pencere;open;id=2;{"token":"q7Vh2sB0xJm9kLw4TzN1cA","view":"lua","version":"0.5","program":"demopen","title":"Containers","bundle":{"entry":"view.lua","files":[{"path":"view.lua","sha256":"1232d8379de77e154ca533689af2e42629dd7574bda5a0a390799849f07607c3","size":10,"type":"text/x-lua"}]}}<ESC>\
```

### 6.4 Host checks and refusal

The host checks an `open` in this order and stops at the first that fails; it
answers a failure with a `closed` message whose `re` is the open's id,
`reason` is `refused` and `code` is:

| `code`        | When                                                                                                                                                                                                                                                                                                                                                          |
| ------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `token`       | The payload has no string `token`, or it is not the outstanding token. Checked before anything else in the payload.                                                                                                                                                                                                                                           |
| `busy`        | A view is already opening or open in this pane.                                                                                                                                                                                                                                                                                                               |
| `screen`      | The pane is not on the alternate screen (Section 6.5). A host SHOULD refuse so.                                                                                                                                                                                                                                                                               |
| `manifest`    | The payload or the bundle manifest is malformed (Sections 6.3 and 8.2): no `view`, no `version`, no bundle, an `access` that is not of the shape of Section 6.3, or an entry whose type is not that of the `view`. A `view` that is not in the table of Section 5.5 has no type to compare, so that check is skipped and the `open` goes on to `unsupported`. |
| `limit`       | A limit of Section 8.2 is exceeded, or the `access` lists more origins than Section 6.3 allows.                                                                                                                                                                                                                                                               |
| `unsupported` | The host does not support what was asked: a `view`, or a `version` of it, that the `welcome` of the token did not list (or a kind that is not in the table of Section 5.5).                                                                                                                                                                                   |
| `policy`      | The host's own policy, or the person's, refuses.                                                                                                                                                                                                                                                                                                              |

Everything that makes an `open` malformed comes before every limit: an `open` that is both, an entry of the
wrong type and a file over the size, say, or an `access` that goes over its bound and has an entry that is
not a string further on, is refused with `manifest`.

A refusal MUST NOT disturb a view that is already opening or open. A receiver
treats a code it does not know as a refusal without a reason.

```frame fixtures/to-program/closed-refused.frame
<ESC>_pencere;closed;id=2,re=2;{"reason":"refused","code":"token"}<ESC>\
```

### 6.5 Alternate screen

A program MUST switch to the alternate screen (`CSI ? 1049 h`) before it sends
`open`, and MUST switch back (`CSI ? 1049 l`) when it has finished with the view and
before it exits. The primary screen is left as it was, which is what makes the
pane come back when the program ends. The same rule gives the host a cheap check:
a request from a program that is not on the alternate screen is suspect, and a
host that can observe the screen SHOULD refuse it with `screen`; a program that skips the
rule is refused by such hosts, and is at fault where the host does not check.

A host that sees that the pane is not on the alternate screen refuses the `open` (its token is
spent, as for any refusal), and the program that switches to the alternate screen asks again with a
new `hello`. The `open` of the session `screen-refused`, and the answer to it:

```frame fixtures/session/screen-refused/05-in.frame
<ESC>_pencere;open;id=2;{"token":"q7Vh2sB0xJm9kLw4TzN1cA","view":"web","version":"0.1","bundle":{"entry":"index.html","files":[{"path":"index.html","sha256":"83b177a33228866c079d766c12c4b743f8ec7576ea9558264617992720d123ea","size":66,"type":"text/html"}]}}<ESC>\
```

```frame fixtures/session/screen-refused/06-out.frame
<ESC>_pencere;closed;id=2,re=2;{"reason":"refused","code":"screen"}<ESC>\
```

While a view is shown it covers the pane. The program's output goes on drawing
the alternate screen underneath, and when the view closes that screen is what
the person sees, as after any full-screen program.

## 7. The pane

### 7.1 Placement

A view takes the whole content area of the pane of the program that asked, and
the protocol has no field for another place. A pane shows one view at a time.

### 7.2 Size and focus

The view's container is the content area of the pane: the host draws no border, no padding and no
title around a view inside it. The view is told this size, and told again when the pane is resized
(Section 11.1 says how, for each family). What a page or a script asks for in the way of another
size changes nothing: the container is the pane, and its size is the person's.

The keyboard is the view's, except for what Section 11.3 reserves.

### 7.3 Names and icons

A host names a view in its own chrome (a tab, the header of a pane, a list of panes), never
inside the view's container (Section 7.2). What it draws there comes from the program, from its
`open` and from what it writes to its terminal while the view is up, and from no message of the view,
so a program names itself to a terminal in the same way whatever the kind of its view:

- `program` is what the program calls itself, and `title` what it calls the view. The program wrote
  them, so a host draws them as text, without control characters, bidirectional overrides or
  invisible format characters, cut to a length of its choosing;
- `icons` is a list of icons for the program. An icon has a `src`, a `data:` URI with base64 data
  (RFC 2397), and may have a `mimeType`, a list of `sizes` (`WxH`, as HTML has them) and a `theme`,
  `light` or `dark`, the background it was drawn for. A member of another shape makes the icon
  unusable.

A program's icon and its metadata are untrusted, and a terminal host treats them so by fetching
nothing:

- A host MUST NOT fetch an icon. It uses only an icon whose `src` is a `data:` URI with
  base64 data. The host draws on the person's machine, where a view has no
  network unless the person allows it (Section 12.2), and a program at the other end of an
  ssh connection has no origin an icon could be checked against: fetching an icon would tell
  whoever serves it who opened the program, from where and when.
- A host uses an icon only when its bytes are, by their own first bytes, an image of a type
  it allows, and MUST NOT draw an SVG icon in a way that runs what it contains. A `mimeType`,
  or a media type in the `data:` URI, that names another type than the bytes makes the icon
  unusable: the media type is advisory, and a mismatch is a reason to reject.
- A host bounds an icon's bytes, its dimensions and its frames before it decodes the image.
- A host MUST NOT draw a program's icon in a question it asks the person in its own name
  (Section 12.2), where the picture could pass for the terminal's own or another
  application's.
- An icon the host does not use, and an `icons` member that is not a list of icons, are no
  reason to refuse the view.

The reference host (`host/rust` in this document's repository) takes PNG, JPEG and WebP, at
most 64 KiB, at most 512 pixels a side and only a still image, and at most four icons of the
first sixteen entries of a list.

**While its view is up a program names what the view shows, and says what it is doing, with two
sequences a terminal reads from any program.** Neither is a message of this protocol, and a terminal
that knows nothing of views reads them too:

- `OSC 2 ; text ST` (`ESC ] 2 ;`, the text, `ESC \`), the terminal's title. A host that names a view
  takes a title the program wrote **after** its `open` in place of `open`'s `title`; one written
  before it is whatever was there, a shell's command line among it, so a host tells the two apart by
  their order and not by their words. The libraries of this repository write `{program} · {title}`,
  and `{title}` alone where the program has no name, so that a terminal that shows only its title
  reads both; a host that draws `program` beside the title MAY leave the name, and what separates it
  from the rest, out of the start of the title.
- `OSC 7501 ; pairs ST`, the program status: `key=value` pairs joined by `:`, with `state` (`idle`,
  `working`, `blocked`, `done`, `error`, or `clear`, which takes the record of the `id` and those
  below it, and with no `id` all of them), and OPTIONAL `id` (names of letters, digits and `_ . + -`
  joined by `/`, at most 128 bytes), `progress` (0 to 100), `app` (the program's name, of the same
  characters, at most 32 bytes) and `title` (base64 of what the program calls the work, at most 192
  bytes).

A program writes them after its `open`, between two frames (Section 4.1): what it was asked to say
before is held, and the last of it written then. It writes a title and a status without control
characters, bidirectional embeddings, overrides and isolates, or other invisible format characters
than the joiners and the direction marks, and cuts a text to the limits above rather than leave the
report out. On its way out of the terminal it takes back what would go on saying it is there, on
every way out, a signal and a crash among them: it saves the terminal's title before the first it
writes (`CSI 22 ; 2 t`) and gives it back (`CSI 23 ; 2 t`), and clears each record that is `idle`,
`working` or `blocked` (one with a result below it is set `idle` instead, so that the result is not
taken with it); `done` and `error` stay, as the protocol has them. It does the same when it gives the
terminal up for a while (it is stopped, or lends the terminal to a command, Section 10.8), and says
again what is under way when it has a view again, as after a restart (Section 10.7). A program with
no view writes neither on behalf of this protocol: the terminal is the program's own. A page says its
title and status to its program, which writes them (`pencere.title` and `pencere.status`,
Section 9.2).

```frame fixtures/to-host/open-icons.frame
<ESC>_pencere;open;id=2;{"token":"q7Vh2sB0xJm9kLw4TzN1cA","view":"lua","version":"0.5","program":"demopen","title":"Containers","icons":[{"src":"data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR4nGP4z8DwHwAFAAH/q842iQAAAABJRU5ErkJggg==","mimeType":"image/png","sizes":["1x1"],"theme":"dark"}],"bundle":{"entry":"view.lua","files":[{"path":"view.lua","sha256":"1232d8379de77e154ca533689af2e42629dd7574bda5a0a390799849f07607c3","size":10,"type":"text/x-lua"}]}}<ESC>\
```

## 8. Bundles

A view arrives as a bundle: its files, listed with their digests, so that they cross the stream
once and are kept by content. Every kind of view has one.

### 8.1 Every view is a bundle

Every kind of view arrives as a bundle, so there is nothing to ask a host about it: a host that opens
a kind takes the bundle of that kind, and a program sends the manifest to any host that offered the
kind (Section 5.2). The `welcome` lists no feature for it.

### 8.2 The manifest

`open.bundle` has an `entry` (a path) and a list of `files`.
Each file has:

- `path`: relative, `/`-separated, 1 to 255 bytes, every segment one or more of
  `A–Z a–z 0–9 . _ ~ -` and not `.` or `..`; no two files share a path;
- `sha256`: the SHA-256 of the file's bytes, 64 lowercase hex digits;
- `size`: the length of the file in bytes;
- `type`: a media type `type/subtype`, lowercase, without parameters.

`entry` MUST be the path of a file. A path is the only way a view names a file; a host MUST
serve nothing that is not in the manifest.

Limits: 1024 files, 8 MiB (8 388 608 bytes) per file, 64 MiB (67 108 864 bytes)
for the sum of the sizes. These are constants of the protocol, like the message
limits; a host MAY enforce lower ones and then refuses with `limit`.

```frame fixtures/to-host/open-web.frame
<ESC>_pencere;open;id=2;{"token":"q7Vh2sB0xJm9kLw4TzN1cA","view":"web","version":"0.1","program":"containers","title":"Containers","access":{"connect":["https://api.example.com"],"permissions":["clipboardWrite"]},"bundle":{"entry":"index.html","files":[{"path":"index.html","sha256":"aeba6c19a632d2153a9e336a88b385d438c474a996d5be1408f6cd2ca6898e54","size":132,"type":"text/html"},{"path":"app.js","sha256":"bcc81d22a717681517bc99bbad72438377e02c19583fae67522475fd8b3ca62c","size":67,"type":"text/javascript"},{"path":"style.css","sha256":"72735d03f2b7e5a9ddb8ebe1c5fde2da88aa74292ba7ac608490a94f0ebbac0e","size":61,"type":"text/css"}]}}<ESC>\
```

### 8.3 What is missing

For an `open` it accepts, the host answers with a `need`
message whose `re` is the open's id and whose `missing` lists the digests it
does not hold, each once, in the order of their first appearance in `files`.
An empty list means everything is held. Then, without waiting, it starts the
view if nothing is missing (after it has asked the person, when the page asked for something to reach,
Section 12.2), or waits for the files.

```frame fixtures/to-program/need.frame
<ESC>_pencere;need;id=2,re=2;{"missing":["bcc81d22a717681517bc99bbad72438377e02c19583fae67522475fd8b3ca62c"]}<ESC>\
```

The list is as long as it is, so it may take several frames; twelve digests
need three at the 511-byte limit.

```frame fixtures/to-program/need-chunked.frame
<ESC>_pencere;need;id=2,more=1,re=2;{"missing":["d77f315c50d2294575894c81c0f319f2fc5928091b67f83bfff5a42c0b0d5e69","9f125d7a3308611eeeb07efceb88ac5c2be7c6865b156b3d123730261ac07d83","c8dd55bfb6b8f0193384bf8b190e14ce95254c62472d92ba8d4d18e24d9cb6a4","cea4fd8970ce6553945d6dcd8fe396893bf804ef164d6e599c327551b7777e40","b30f1aa1bbd21a1b1f1531a9f6c7db8e1619dd137947971bb95f5873a70dc004","ebd056c5483307f0ccb7d2e865b5beac35051d944e009758d30589f73eadad9f","ee6fe9dd74004625e1422ec6cd1d51962ac91793a1c6f1a18ecec2eea69566<ESC>\
<ESC>_pencere;need;id=2,seq=1;3d","65b79f2d5f4b4171e5960c15b2e10d9c110bd0db8b1515ea2bf480e82d41ca9b","1dfe9f6793a7374e8c5f1fa8330f91bb25e947743d5582cb6634c00286415d6a","ca948819b7563459b90d06a8ed44b3a585985f5f786f2ea3769cb5c5ee01aab2","2562874827ca26abe15817c7ee429218cb10f861fe2fe631cc3a08ba2799fc48","ce7bdd9b27c5daf751e64a5649b2fb80332bfc19a6bf81546fefaa7c6fc6ba54"]}<ESC>\
```

### 8.4 The files

The program sends one `file` message for each digest in `missing`, in that order
if it can. The payload is the file's bytes in base64 and the first chunk carries
`d`, the digest.

```frame fixtures/to-host/file-chunked.frame
<ESC>_pencere;file;id=3,more=1,d=bcc81d22a717681517bc99bbad72438377e02c19583fae67522475fd8b3ca62c;ZG9jdW1lbnQuZ2V0RWxlbWVudEJ5SWQoImFwcCIpLnRleHRDb250ZW50ID0g<ESC>\
<ESC>_pencere;file;id=3,seq=1;ImhlbGxvIGZyb20gcGVuY2VyZSI7Cg==<ESC>\
```

The host verifies each file before it keeps it: the decoded length does not exceed the `size` the
manifest gave for that digest (the greatest of them, when several files of the manifest have the same
digest and give different sizes) and the SHA-256 of the bytes equals `d`. The `size` is a bound that
spares the host from decoding more than was announced; the digest decides what the file is, so a file
shorter than its `size` whose digest matches is the file. A file it did not ask for, or one it
already has verified for this open, is ignored and not stored. A file that fails verification ends
the open with `closed` `reason` `error`, `code` `bundle`. The host SHOULD end an open whose files do
not arrive in a time of its choosing with `error`, `timeout`, and an open that waits in vain for the
person's answer to the question of Section 12.2 in the same way.

```frame fixtures/to-program/closed-error.frame
<ESC>_pencere;closed;id=5,re=2;{"reason":"error","code":"bundle"}<ESC>\
```

### 8.5 The store

The store is content-addressed: a file is kept under its verified digest and under
nothing else, so two files with the same bytes are one, and a file cannot be kept
under a digest it does not have. How much a host keeps and for how long is its own
policy. A host MAY drop any entry at any time, and a program MUST therefore be
able to send every file of its manifest at any open.

### 8.6 Serving

When all missing files have been verified, the host starts the view from the store. A **page**
is served: the entry as the document and the other files at their paths, each with the
`Content-Type` of its `type`. The page's origin is unique to this instance of the
view; it is never the host's and never shared with another view, and `'self'` in
the content security policy means that origin. No path outside the manifest
answers. A kit view is not served and has no origin: the host reads its entry, and the pictures
it names, out of the store (Section 9.8).

### 8.7 The entry

The entry of a bundle is the view's own file, and its media type is that of the kind
(Section 6.3): an HTML document for a page, a script for `lua`. The host does
not decide the kind from the entry, and it does not guess. A page may have other files, which it names
by their paths; the other kind has the entry only, unless the kit says otherwise, which it does
for the images and the scripts of the kind the host draws itself (Section 9.8).

### 8.8 Attached files

A program may add files to the view that runs, beside its bundle, for the view to draw: the pictures
of a project, of a document, of a preview. They are kept by content as the files of a bundle are, so a
file that the host still holds crosses the stream once, whichever view or open it is for.

The program sends an `attach`: the files, each by its digest (`sha256`) and its length in bytes
(`size`). The host answers every `attach` with a `need` whose `re` is the attach's id:

- `missing` lists, in the order of the `attach`, the digests it does not hold, which the program sends
  as `file` messages (Section 8.4);
- `refused` lists the digests it will not attach, each with a `code`; it is left out when it is empty.

A file that is attached already is in neither list. When `missing` is not empty, the host answers the
`attach` a second time once the last of its files has come: with a `need` whose `missing` is empty and
whose `refused` lists the files that came and were not what they said. The view is not told: it learns
the names of the files from its program (Section 9.2), as `sha256:` and the digest, and draws them by
those names (Section 9.8). A program that waits for the last answer before it says the name knows that
the view will find the file.

```frame fixtures/to-host/attach.frame
<ESC>_pencere;attach;id=7;{"files":[{"sha256":"e7f0893138aeb54e20f94006b6522ba8331876b1dd2313f77d6c1861cd7b8472","size":520},{"sha256":"b94d27b9934d3e08a52e52d7da7dabfac484efe37a5380ee9088f7ace2efcde9","size":11}]}<ESC>\
```

```frame fixtures/to-program/need-refused.frame
<ESC>_pencere;need;id=3,re=7;{"missing":["b94d27b9934d3e08a52e52d7da7dabfac484efe37a5380ee9088f7ace2efcde9"],"refused":[{"sha256":"e7f0893138aeb54e20f94006b6522ba8331876b1dd2313f77d6c1861cd7b8472","code":"limit"}]}<ESC>\
```

The codes of `refused`:

- `limit`: the file is over 8 MiB (8 388 608 bytes, the bound of a file of a bundle, Section 8.2), or
  attaching it would take the files attached to the view past 1024 or past 64 MiB together. The
  view's bundle is not counted. A host MAY hold a view to less.
- `view`: no view runs, or the view that runs has no files beside its bundle (Section 5.5). Every
  digest of the `attach` is refused so.
- `size` and `digest`: the file came, and it is longer than its size, its base64 is not well formed, or
  its SHA-256 is not its digest. A host verifies an attached file as it verifies the file of a bundle
  (Section 8.4), and a file that fails is refused, not fatal: the view goes on.

The host keeps the bytes of every file attached to the view for as long as the view runs, whatever its
store keeps (Section 8.5), and counts them against the bounds of `limit`. A view names a digest that its
program attached to it, and nothing else: a digest the host holds for another view, or for the bundle,
is no file of this one, so that a view cannot find out what the person has seen elsewhere. The program
sends a `detach` with digests it attached, and the host lets go of them: the view forgets what it drew
of them, and they no longer count. A file is attached to one view, and when the view ends, whatever
ends it, its files are no longer attached; a program that opens a view again attaches them again, and a
host that still holds one does not ask for it.

```frame fixtures/to-host/detach.frame
<ESC>_pencere;detach;id=9;{"files":["e7f0893138aeb54e20f94006b6522ba8331876b1dd2313f77d6c1861cd7b8472"]}<ESC>\
```

A `file` that comes while the view runs and that no `attach` waits for is ignored.

### 8.9 Files the person gives

The person may give the view that runs a file of the person's machine: by dropping it on the view, by
pasting it, or by choosing it in an Open panel that the view asked for (Section 9.8). Nothing else
gives the view a file. The host makes each file a **handle**: 128 bits of the terminal's randomness,
written as 32 lowercase hex digits, that is the file's for as long as the view runs. A kit view is
handed the handle with the file's name, its size and a media type, and the program is handed none of
them: the view passes on what it wants the program to have, in its own messages (Section 9.2). The
name is the person's and the type is the host's guess; a program reads neither as anything but
words, and never joins a name to a path of its own as it came. A host MAY also hand the view the
file's path, and only when it knows that the program reads the same file system as the person (a
program on the person's machine, with no remote shell between). A program that was offered a
folder (Section 8.11) and finds that the folder is not where it runs does not read the path
either: the host was wrong about where the program is. A file that came from another view of the
terminal, which the first view's program lent (Section 8.13), has a path in the same way and a `mark`
and a token with it, and the program that takes it acts on the path only by the proof of that section.

A **folder** the person gives (by dropping or pasting it; an Open panel gives files) is a handle in the same
way where the host lists `folder-read` (Section 8.14): a kit view is handed it with the folder's name
and no size, and the program lists what is in it and opens the files it wants by that handle, never
by a path. A host that does not list it hands the view no handle for a folder, and the program has
none to read.

The program reads the file by its handle, a piece at a time: it sends a `read` with the handle, an
`offset` and a `length` of at most 1 MiB (1 048 576 bytes). The host answers each `read` with one
`data` whose `re` is the read's id: the bytes, in base64, as many as were asked for unless the file
ends first. Fewer bytes than were asked for is the end of the file.

```frame fixtures/to-host/read.frame
<ESC>_pencere;read;id=4;{"handle":"664de63fcac3e6e61bd577ba1ea4b4be","offset":0,"length":1048576}<ESC>\
```

```frame fixtures/to-program/data.frame
<ESC>_pencere;data;id=4,re=4;aGVsbG8gd29ybGQ=<ESC>\
```

A `data` that carries no bytes says why in its `e`, with an empty payload:

- `handle`: the handle is not one of the view that runs (a view that ended has none, and a handle is no
  longer anything after the view is opened again, Section 10.7);
- `range`: the `length` is 0 or over 1 MiB, or the `offset` is past the end of the file;
- `busy`: two `read`s of the program are out already; one more is answered so, and the program asks
  again when one of the two has been answered;
- `gone`: the file is not what it was when the person gave it (its size, or the time it changed), or
  it can no longer be read;
- `io`: reading it failed otherwise.

```frame fixtures/to-program/data-error.frame
<ESC>_pencere;data;id=4,re=4,e=gone;<ESC>\
```

A piece is 1 MiB at most so that a `data`, whose chunks go out with nothing between them (Section 4.4),
does not hold up for long what the view says to the program behind it. A `data` is held and dropped as
what the view says is (Section 4.8): a signal character drops a `data` that was waiting, and a `read` may
be sent again for the same bytes. The host reads only the file of the handle, and only what was asked
for; it never reads a path that a view or a program wrote (but for the relative path inside a folder
the person gave, which it reads only to find the entry or to refuse it, Section 8.14), and on the
program's machine it touches nothing but its own folder (Section 8.11).

### 8.10 Saving

A view may ask for the Save panel, with a name it proposes for the file (Section 9.8). When the person
chooses a place, the host makes it a handle, as it does for a file the person gives (Section 8.9), and
hands the view the handle and the name the person chose; the view passes the handle to its program.

The Save panel is not the only way a place comes to be. A view that says an element carries files
(Section 9.8) and is dragged out of the view by the person, who lets it go on another application
that takes files (Finder, a mail program), is asked by that application for each file, one at a
time and possibly after the drag has ended. The host then makes a place of the handle, as for the
Save panel, with no panel up (any number of them may be out at a time, and the Save panel's one
panel is not in their way), and hands the view the handle and the name of the file; the view passes
them to its program as it does for a place the person chose. The person saw no panel to correct a name
in, and the name is the view's words, so the host gives the file one part of them and no more (Section
12.3): what follows the last `/` or `\`, without control characters, line and paragraph separators
(U+2028, U+2029), the byte order mark (U+FEFF) and controls of the direction of text (U+202A to U+202E,
U+2066 to U+2069), without spaces at either end and without dots or spaces at its start, and at most
255 bytes, cut between characters. A name that begins with a dot is one a shell or a program reads on
its own and the Finder hides (`.zshrc`, `.bash_profile`), so the host drops the dots and the file is
`zshrc`; a name that is only dots, or nothing, has nothing left. Where nothing is left, the host
makes no place and tells the view that file will not be written. The host never replaces a file that
is at the place where it writes the file: it gives the file the first name that is free, the name it
has and then `name 2.ext`, `name 3.ext` and so on (the number goes before the extension, if the name
has one, and the name is cut so that the whole is one a disk takes), the same rule wherever a host
gives a name (a folder, Section 8.12, has it too). Where it finds no free name it will try, it
writes none, and the program is answered `io` at the last write. A place is made only for the view that
carried the file: the host takes note of which view it is when the drag begins, and where that view
has ended by the time an application asks (the program's next view, or another program's, now runs in
the pane) it makes no place and the application's promise of the file fails, for what runs now is not
the view that was asked and must not write its file. The same is told as for a name with nothing
left of a file the person gave up, or one the host gave up waiting for: the host throws away what it
wrote, and the writes the program sends after that are answered with the code `handle`; the place
stays given up, and a `fetch` of it that is under way is answered `cancelled` however it ends. The
writes that follow are those below.

The program sends the bytes in `write` messages, each with the handle (`h`), the offset of its first
byte (`o`) and at most 1 MiB, in base64; the last has `end`, and may have no bytes. The writes of a
handle come in order and leave no gap: each `o` is where the one before ended.

```frame fixtures/to-host/write.frame
<ESC>_pencere;write;id=5,h=664de63fcac3e6e61bd577ba1ea4b4be,o=0;aGVsbG8g<ESC>\
```

```frame fixtures/to-host/write-end.frame
<ESC>_pencere;write;id=6,h=664de63fcac3e6e61bd577ba1ea4b4be,o=6,end=1;d29ybGQ=<ESC>\
```

The host writes the bytes to a file of its own beside the place the person chose, named so that a
person recognises it (`.` and the name, then `.pencere-part`), and gives it the person's name when the
write with `end` has been written. It makes that file anew and does not write through a link that is
where it goes. It answers once, with a `wrote` whose `re` is the id of that write;
or, if something goes wrong first, at once, with a `wrote` that has a `code` and whose `re` is the id of
the write that failed, and it throws away what it wrote. The writes for that handle that come after the
failure are ignored. When the view ends before the write with `end`, the host throws away what it wrote.

```frame fixtures/to-program/wrote.frame
<ESC>_pencere;wrote;id=5,re=6;{}<ESC>\
```

```frame fixtures/to-program/wrote-error.frame
<ESC>_pencere;wrote;id=5,re=6;{"code":"order"}<ESC>\
```

The codes of `wrote`:

- `handle`: the handle is not a place to save in of the view that runs, or its file has had its
  last write already;
- `order`: a write's `o` is not where the one before ended, or its base64 is not well formed;
- `size`: a write carries more than 1 MiB;
- `space`: the place has no room;
- `io`: writing failed otherwise.

A process that is killed outright, or a machine that stops, may leave the host's file beside the place
the person chose: that is the price of never leaving a half-written file under the person's name, and
the file's name says what it is. The host writes only to the place of the handle; it never writes a path
that a view or a program wrote, and on the program's machine it touches nothing but its own folder
(Section 8.11).

### 8.11 The host's folder

The bytes of a file cross as `data` and `write` messages (Sections 8.9 and 8.10): base64, a piece of 1 MiB
at a time, through the terminal's stream and, at the program, through the tty. When the program runs on
another machine, behind a remote shell, that stream is the slow way: every piece waits for the terminal,
for the tty's input queue and for the program to read it. A host that has a way of its own to the
program's machine MAY keep a **folder** there, and let the bytes of a file cross through a pipe in it.
Nothing but the bytes goes that way: what the program asks and what it is told stay messages, and a
program learns that the folder is there, and which pipe to open, from the messages alone (Section 4). The
program does not ask where it runs, and uses the one mechanism wherever it is.

**The folder.** It is the host's own: a directory on the program's machine under the account's home
directory, one for each instance of the host, with no permission for the group and for others (mode
`0700`). A file in it called `marker` holds the `token` of the `stage` in the `welcome` (Section 5.2), 32 lowercase
hex digits of the host's randomness, not the token the views are opened with. The host makes the folder, its `marker` and the pipes this section
names, removes them, and reads and writes nothing else on the program's machine. How it reaches the machine is its own
business, and this document does not say.

**What the program checks.** A `stage` in a `welcome` is an offer, and a path alone proves nothing: a
remote shell inside a remote shell, or a container, may show another folder, of another account, at the
same path. The program uses the offer only if all of this holds, and checks it again for every `welcome`:

- `dir` is an absolute path;
- `dir`, opened without following a link, is a directory that belongs to the effective user of the
  program, and the group and others cannot use it;
- `marker` in it, opened without following a link, is a regular file whose content is exactly `token`.

When anything fails the program uses messages, as it did before. The same care goes for a pipe: the
program joins `dir` and the name it was told, which must be 32 lowercase hex digits, opens the result
without following a link, and reads or writes only when it is a pipe (a FIFO) that belongs to its own
user. The host names its pipes from its randomness, so that no name that a person or a program wrote
is ever part of a command of the host.

**Taking a file: `stage`.** For the file of a handle (Section 8.9) the program sends a `stage`, with the
`handle` and the `offset` it wants the bytes to start at. The host answers it twice, as it answers an
`attach` (Section 8.8):

- first, once the pipe is there, with a `staged` whose `re` is the id of the `stage` and whose `pipe` is
  the name of the pipe in the folder;
- then, when it has ended, with another `staged` that says how: `sent`, the offset of the end of the file
  (the length of the file as the host read it), or a `code`.

```frame fixtures/to-host/stage.frame
<ESC>_pencere;stage;id=4;{"handle":"664de63fcac3e6e61bd577ba1ea4b4be","offset":0}<ESC>\
```

```frame fixtures/to-program/staged-pipe.frame
<ESC>_pencere;staged;id=3,re=4;{"pipe":"0b5d7c1e9a3f4682d0e1c7a95b3f8d24"}<ESC>\
```

```frame fixtures/to-program/staged-sent.frame
<ESC>_pencere;staged;id=4,re=4;{"sent":11}<ESC>\
```

The program opens the pipe for reading and reads to its end. It writes what it reads to a file of its own
beside the place where it keeps the file, as it does for a file that comes in `data` (a name made anew,
never written through a link), with the rights its own user has, and it counts the progress itself:
the host does not tell it how far the file has gone. The file is complete when the program has read to
the end of the pipe and its part, the bytes of earlier tries included, is `sent` bytes long; if it is
not, the file did not come, whatever the host said. The pipe is the host's, and the program does not
remove it.

**Sending a file: `fetch`.** For a place the person chose (Section 8.10) the program sends a `fetch`, with
the `handle`, the `size` of the whole file and the `offset` at which the bytes it sends start. The host
answers it twice, with a `fetched`: the `pipe` first, then `saved`, the length of the file it has saved,
or a `code`. The program opens the pipe for writing, writes its file from `offset` to its end, and closes
the pipe. The host writes what it reads to a file of its own beside the place the person chose, as it
does for the `write`s of Section 8.10 (the same name, made anew, not written through a link), and when
`size` bytes are in it, gives it the person's name and answers `saved`. A pipe that ends before `size`
bytes have come, or from which more would come, is `size`. The file is read once and in order, and is
no more seekable than the `write`s of a handle are.

```frame fixtures/to-host/fetch.frame
<ESC>_pencere;fetch;id=5;{"handle":"664de63fcac3e6e61bd577ba1ea4b4be","size":11,"offset":0}<ESC>\
```

```frame fixtures/to-program/fetched-pipe.frame
<ESC>_pencere;fetched;id=5,re=5;{"pipe":"0b5d7c1e9a3f4682d0e1c7a95b3f8d24"}<ESC>\
```

```frame fixtures/to-program/fetched-saved.frame
<ESC>_pencere;fetched;id=6,re=5;{"saved":11}<ESC>\
```

**The codes** of `staged` and `fetched` are the same set. An answer that carries one is the last
answer to its message: there is no `pipe` before it if the host could not begin.

- `handle`: the handle is not one of the view that runs; for a `stage`, it is not a file the person gave;
  for a `fetch`, it is not a place to save in, or its file has had its last bytes, or has failed, or a
  `fetch` of it is out. A view that has no files (Section 5.5), and no view at all, has no handle;
- `busy`: two transfers of the view are out already (a `stage` and a `fetch`, or two of one), and one
  more is answered so: the program asks again when one of the two has been answered;
- `gone`: the file is not what it was when the person gave it (its size, or the time it changed), or it
  can no longer be read;
- `size`: for a `stage`, the `offset` is past the end of the file. For a `fetch`, the `offset` is not
  where the file stands (the first, 0, or after a `route` the `at`; a `fetch` is in order and leaves no
  gap, as a `write` is), or it is past the `size`, or the bytes that came are not as many as the `size`;
- `space`: the place the person chose has no room;
- `route`: the way of the host to the program's machine has gone, for the time being (a lost
  connection, a remote shell that was restarted). The host closes and removes its pipe, and keeps what it
  has written;
- `io`: reading or writing failed otherwise;
- `cancelled`: the program took the transfer back with an `unstage`.

```frame fixtures/to-program/staged-error.frame
<ESC>_pencere;staged;id=4,re=4;{"code":"gone"}<ESC>\
```

**Going on after a `route`.** The way back to the program's machine may come again, and the file need
not start over. For a `stage` the program knows how long its part is: it sends a new `stage` whose
`offset` is that length, and the host reads the file from there. For a `fetch` it is the host that knows
what it holds, so a `fetched` with the code `route` also has `at`, the length of the file the host has
written: the program sends a new `fetch` whose `offset` is `at`, and the bytes after it. A program that
does not want to go on, or is not sure of its part, starts again at 0.

```frame fixtures/to-program/fetched-route.frame
<ESC>_pencere;fetched;id=6,re=5;{"code":"route","at":4}<ESC>\
```

**A pipe that stays silent.** The host's way to the program's machine may be one that does not carry
the pipe (a home directory that the two machines share over a network is the usual case): the program
opens it and no byte ever comes, and neither side learns why. The program therefore waits a bounded time
(Section 4.7) for the first byte after it was told the `pipe`. When none comes it takes the transfer
back with an `unstage` and goes on with messages (`read` and `write`, Sections 8.9 and 8.10). The same
bound holds the host: a program that is told a `pipe` and never opens it is waited for a bounded time,
and then answered `io`.

**Taking one back: `unstage`.** The program sends an `unstage` with the `id` of the `stage` or the
`fetch` it takes back, and is answered, as if it had gone wrong, with the last answer of that message:
`cancelled`. The host closes the pipe and removes it, and throws away what a `fetch` had written of its
place, which is then as it was before the `fetch`: the program may send the file in `write`s
(Section 8.10), or fetch it again, from its start. An `unstage` for a transfer that is not out is
ignored.

```frame fixtures/to-host/unstage.frame
<ESC>_pencere;unstage;id=6;{"id":4}<ESC>\
```

**How many, and how it ends.** A view has at most two transfers out at once, `stage`s and `fetch`es
together; a third is `busy`. While a `fetch` of a place is out, a `write` to it is answered `handle`
(Section 8.10). A transfer ends with its view, whatever ends the view (Section 10.2): the host closes its
pipes and removes them, and throws away the part of a `fetch`. A program that ends, or gives the
terminal back (Section 10.3), with a transfer out closes the pipe it has open and throws away its part of
a `stage`. A process that is killed outright may leave a part or a pipe behind, and the name of each says
what it is.

A host that lists `stage` answers a `stage`, a `fetch` and an `unstage` as this section says. One that does
not list it ignores them (Section 4.5): they are no kinds it knows.

### 8.12 A folder to write

An application that takes files may take a **folder** as well: the person drags a folder out of a view
and lets it go on the Finder, on a file manager, on a mail program. A view says that an element carries
a folder in the list of the files it carries (Section 9.8: a name, and no size and no type, as a
folder has neither), and the application asks the host for it as it asks for a file (Section 8.10). The
host makes a place of it, the **place of a folder**, as it makes the place of a file: a handle, which
the host hands the view with the name it gives the folder, and the view passes it to its program. The
name is held to the rule of a file's (Section 8.10), the dots at its start dropped as well: it is
the only name in the folder that nobody saw. The program then says what is in the folder, entry by
entry, and the host builds it.

A host that does this lists `folder-write` in the `features` of its `welcome` (Section 5.2). A
program sends a `make` or a `finish` only to a host that lists it, and a host that does not list it
ignores them (Section 4.5).

**An entry: `make`.** For the handle of a folder's place the program sends a `make`, with the
`handle`, the `path` of the entry inside the folder, its `kind`, and for a link its `target`:

- `file`: a file. The host answers with the handle of a place for it, and the program writes its bytes
  to that handle as for any place to write (Sections 8.10 and 8.11): in `write`s, or through the
  host's folder with a `fetch`. A file of no bytes is a `write` with `end` and no bytes;
- `folder`: a folder, empty or not. The program says one for every folder, the empty ones
  included, and says it before the entries inside it, as it finds them; it need not, and a host makes
  the folders on the way to an entry that are not there yet;
- `link`: a link that points at `target`. The host makes it with the target as it is.

```frame fixtures/to-host/make-file.frame
<ESC>_pencere;make;id=7;{"handle":"664de63fcac3e6e61bd577ba1ea4b4be","path":"src/main.rs","kind":"file"}<ESC>\
```

```frame fixtures/to-host/make-folder.frame
<ESC>_pencere;make;id=8;{"handle":"664de63fcac3e6e61bd577ba1ea4b4be","path":"src/assets","kind":"folder"}<ESC>\
```

```frame fixtures/to-host/make-link.frame
<ESC>_pencere;make;id=9;{"handle":"664de63fcac3e6e61bd577ba1ea4b4be","path":"src/current","kind":"link","target":"main.rs"}<ESC>\
```

The `path` is relative, and the host holds it to one rule and **refuses a path that breaks it, never
cleans it**: a host that rewrote a part would put a file under a name the program does not know and
no later message could name it. A path is parts joined with `/`; it neither starts nor ends with a `/`
and has no part that is empty, `.` or `..`; each part is at most 255 bytes and has no `/`, no `\`, no
control character (a NUL among them), none of the characters of Section 8.10 that make a name look
other than it is (U+2028, U+2029, U+FEFF, U+202A to U+202E, U+2066 to U+2069); the whole is at most 1024
bytes, which is no promise that the host's system takes it joined to where the folder is (macOS's
`PATH_MAX` is 1024 as well): the host makes every entry **relative to the folder it holds open**, one
part at a time (`mkdirat`, `openat`, `symlinkat`, never a joined absolute path), as it must to not
follow a link (below). A part that begins with a dot (`.git`, `.gitignore`) is a name like any other here. A `target` is
at least one byte and at most 4096, with no NUL; it is any other text, a path that is not there or
one outside the folder included. A `kind` that is not one of the three, a link without a `target`
and a handle that is not the place of a folder are refused.

The answer is a `made` whose `re` is the id of the `make`: for a file, the `handle` of the place of its
bytes; for a folder and a link, nothing; or a `code`, and then nothing was made.

```frame fixtures/to-program/made-file.frame
<ESC>_pencere;made;id=3,re=7;{"handle":"1e7e71436c138fc55bd1870bac4e1a32"}<ESC>\
```

```frame fixtures/to-program/made.frame
<ESC>_pencere;made;id=4,re=8;{}<ESC>\
```

```frame fixtures/to-program/made-error.frame
<ESC>_pencere;made;id=5,re=9;{"code":"path"}<ESC>\
```

The codes of `made`:

- `handle`: the handle is not the place of a folder of the view that runs, or the folder is no longer
  one that entries are made in (it was finished, it failed, or it was given up). A view that has no
  files (Section 5.5), and no view at all, has no handle;
- `path`: the path is not one the host accepts, or a link has no `target` it accepts;
- `kind`: the `kind` is not one of the three, or the host cannot make an entry of that kind (a link,
  on a disk that has none);
- `link`: a part of the path, before the last, is a link the program made, or one the host finds
  there: nothing is made beneath a link;
- `exists`: something that is not a folder is at a part of the path that has to be one, or at the
  path of a `folder`;
- `busy`: eight places for files of the folder are open (a place is open from its `made` to its last
  `write`, or to the end of its `fetch`), or sixty-four `make`s of the view have not been answered
  yet, and the program asks again when one has ended or been answered;
- `space`: the folder has no room. The folder is stopped, as below. A host may answer `space` while room is left, to keep the disk it
  writes to usable;
- `io`: making it failed otherwise.

**Links.** The host never reads a link's target, never resolves it and never follows it: not when it
makes one, and not when it makes anything else. A link is an entry like another: a folder that has links in
it is written with them as links, as the person's own file manager copies it. The path of a `make` or a `write` that goes **through a link** is never written, whatever
the link points at: the host makes and opens every part of a path without following a link, and what
is a link is what it finds on the disk, not only what it has seen the program make (on a disk that does
not tell `Link` from `link`, the path `link/x` goes through a link made as `Link`, and is refused as
one). A link that landed under another name than the program said (`name 2`, below) is the link
nothing is made beneath, by the name it landed under. This is a MUST: a program is not trusted with
where the host writes (Section 12.3).

**The bytes of a file.** The place of a file is a place to write like any other (Sections 8.10 and
8.11) and its handle is the host's alone, with these differences. The file is made no part until its
first bytes, and has its name in the folder when the write with `end` has been written. The name is
**chosen then**, not when the entry was made: nothing in the folder is replaced, and a file or a link
whose name is taken by another entry (one that came meanwhile, a name that differs only in case, on a
disk that does not tell them apart, included) is given the next free name by the rule of Section
8.10, and a `folder` whose name is a folder's already is that folder. A link is named when it is
made, by the same rule. **The part of a file is never inside the tree the program builds**: the
program says the path of every entry, links among them, and a part in the tree would be a path it
could make a link of (its name guessed from the handle, which the program has been told) and have the
host write to anything the person may write to. The host keeps the parts where no path of the program
reaches, creates each exclusively and without following a link (`O_CREAT`, `O_EXCL` and
`O_NOFOLLOW`), and writes it by the descriptor it holds. This is a MUST (Section 12.3). Whatever ends
the place ends only that file: a file the program could not read is given up with a `finish` that has
`cancel` (below), and is missing from the folder; the rest of it lands. A place that is over (written
to its end, failed or given up) is forgotten once nothing of it is out, and what the program sends for
it is answered `handle`, as for any handle the host does not know. A place that is not ended when the
folder is finished is given up: a `fetch` of it that is still out is taken back, where the last
`write` of a file that is out is waited for, because the host has the bytes of a `write` and is on
its way to the disk with them, and a `fetch` goes on as long as the program's bytes do.

**The end: `finish`.** The program sends a `finish` with the `handle` of the folder's place when it has
said every entry and sent every file. The host waits for the writes that are out, gives up the places
of files that were not ended (their parts are thrown away and the files are not in the folder), gives
the folder its name, and answers with a `finished` whose `re` is the id of the `finish`, with no `code`
when the folder has its name, or with one when it did not get it. The folder has its name **in one
step and never in place of what is there**: the name the host chose when it made the place, or, where
that is taken (when it is given, not only when the place was made), the next free one by the rule of
Section 8.10 (`name 2`). The host gives the name by a rename that fails where anything is
(`renamex_np` with `RENAME_EXCL` on macOS, `renameat2` with `RENAME_NOREPLACE` on Linux), not by
looking and then renaming, which would replace an empty folder made between the two, and tries the
next name when it fails. Until then the folder is built where the person does not see it, and
whatever stops it leaves nothing.

```frame fixtures/to-host/finish.frame
<ESC>_pencere;finish;id=10;{"handle":"664de63fcac3e6e61bd577ba1ea4b4be"}<ESC>\
```

```frame fixtures/to-program/finished.frame
<ESC>_pencere;finished;id=6,re=10;{}<ESC>\
```

```frame fixtures/to-program/finished-error.frame
<ESC>_pencere;finished;id=6,re=10;{"code":"space"}<ESC>\
```

A `finish` with `cancel` set to `true` gives up what its `handle` names: for the place of a folder, the
folder (everything built is thrown away); for the place of one of its files, that file, which is then
missing from the folder and holds no more of the places open. It is answered, as an `unstage` is, as
if it had gone wrong: with the last answer, the code `cancelled`. A `cancel` for a place that is
already over is answered `handle`.

```frame fixtures/to-host/finish-cancel.frame
<ESC>_pencere;finish;id=11;{"handle":"1e7e71436c138fc55bd1870bac4e1a32","cancel":true}<ESC>\
```

The codes of `finished`:

- `handle`: the handle is not the place of a folder of the view that runs, or it is one that has been
  finished already; for a `cancel`, it is not a folder, nor a place for a file of one that is not over;
- `busy`: a `make` of the folder has not been answered yet, and the program asks again when it has
  been;
- `space`: the folder has no room, or the host failed to give it its name for want of it;
- `io`: giving the folder its name failed otherwise;
- `cancelled`: the folder or the place was given up, by the program's `cancel`, or by the person
  (below).

**What stops a folder.** The person gives it up in the application's own progress, the view ends
(Section 10.2), the disk has no room (`space`, at a `make` or at a write of one of its files), or the
host cannot give it its name: the host gives up the places of its files, throws away everything it
built, and the folder is not there. From then on the program's `make` and `write` for it are answered
`handle`, and its `finish` is answered with the code of what stopped it (`space`, `io`; `cancelled`
for the person's giving it up). The person's giving the folder up after the host has begun to give
it its name does not tell the program it was cancelled before the host knows: the host may have named
the folder before it heard, so the `finish` is answered by what came of the name (no `code`, the
folder is there; `cancelled` or the code of what failed, it is not). Nothing of a folder that is not whole stays under the person's
name: a process that is killed outright may leave the folder it was building, beside the place the
person let the drag go on and with a name that says what it is (as the part of a file does,
Section 8.10), and nothing else.

**What is left out.** A program that cannot read an entry (it is not allowed to, the entry went away,
it changed while the program read it, a name that this section does not take) does not make it, or
gives its place up with `cancel`, and says so to the person in its own words: the host does not
know it was ever there. The rest of the folder is made and lands. A host that tells whoever takes
the folder what the program left out reads the `left` of the `finish` (at most 1000 entries, each
a `path` by the rule above and a `reason` of one word: `unreadable`, `special`, `name`, or a code of
the program's) and passes it on; one that does not has no use for it, and the person's own words in the
application are the program's. A `left` that is not a list is none, an entry that is not a path and a
word is dropped, and nothing of it is a reason to refuse the `finish`.

```frame fixtures/to-host/finish-left.frame
<ESC>_pencere;finish;id=12;{"handle":"664de63fcac3e6e61bd577ba1ea4b4be","left":[{"path":"secret","reason":"unreadable"}]}<ESC>\
```

**Quiet.** A host that gives up on a place that stays silent (Section 8.10) counts the time of a
folder from the last byte that came for any place of it, or the last `make`: a folder whose program
is busy making entries is not a silent one. When it gives up, it gives up the folder.

### 8.13 The path of what was carried to another view

The person may drag a file or a folder out of one view of the terminal and let it go on another view of
the same terminal (Section 9.8: a view says what an element carries, and a view that takes files is given
them as it is given what the person drops on it, Section 8.9). Both views are the terminal's, and the
bytes of the file are, as ever, for the program that wants them to read by a handle (Sections 8.9 and
8.11): the host makes the file a handle for the view the person let it go on, and reads it from the
**program of the first view**, as the person's act, where the first view carried it. That is what a
program on another machine gets.

A program that runs on the machine of the first, when the person moves the file, has no use for the bytes:
it takes the file where it is. A host that asks the first program for the path of the file lists `lend` in
the `features` of its `welcome` (Section 5.2), with `here` (Section 4.11), and the program sends a `lend`.

**Asking.** The host asks for the path of one of the files an element carried by a handle of its own,
which it hands the view that carried it (the view's event `lending`, with the handle, the file's place in
what the element said and the number of the drag, [`kit/spec`](../../kit/spec/events.md)); the view
passes the handle to its program, which answers with a `lend`: the `handle`, the `path` of the file or
folder on the program's machine (absolute, at most 4095 bytes, with no control character) and a `mark`,
words of at most 128 printable ASCII characters that say what is at the path now and that only the
program reads again. The host does not read the `mark` or the path; it hands them, with the token of
the program's current `welcome` (Section 4.11), to the view that takes the file. A handle may be lent once, and is
nothing after that, or after the host stopped waiting (the drag is over, the other view has ended).

```frame fixtures/to-host/lend.frame
<ESC>_pencere;lend;id=8;{"handle":"664de63fcac3e6e61bd577ba1ea4b4be","path":"/Users/alice/Documents/report.pdf","mark":"16777232:8123456:f"}<ESC>\
```

**Answering: `lent`.** The host answers a `lend` with a `lent` (`re` the lend), and an empty object when
it took the path. A `lend` it does not take is answered with a `code`: `invalid` where the words are not the
ones a `lend` has, and `handle` where the handle is not one the host asked a path of (it has been lent, was
forgotten, or never was). A `lend` of a host that did not list `lend` is ignored.

```frame fixtures/to-program/lent.frame
<ESC>_pencere;lent;id=9,re=8;{}<ESC>\
```

```frame fixtures/to-program/lent-refused.frame
<ESC>_pencere;lent;id=10,re=8;{"code":"handle"}<ESC>\
```

**What the program that takes the file checks.** The path is the first program's words and the move deletes
what is at it, so the program that is to act on it proves what the host cannot. It acts on a path only
when (1) it was given the token of the program that lent it (the view's event carries it with the path),
(2) **it opens that program's pipe itself** (Section 4.11: the same user, on the same kernel, where the pipe
is read), and (3) what is at the path now has the mark it was lent with (the `mark` the first program made
by the rule it chose; the program that made it reads it again from the same words, so that a file
put in its place, or the path seen from another mount namespace, differs). A program that finds any of these
false reads the file by its handle (Section 8.9), as a program on another machine does. The `mark` is
only as good as the program that wrote it: a lent path is a path of the same user's own machine, and
moves nothing the user could not move.

**What the host reads.** Nothing of a lend: it takes the program's words and gives them on, and never
reads the path a program or a view wrote (Section 12.3; the one path it reads is the relative path inside a
folder the person gave, Section 8.14). A program that does not list `lend` is asked for none.

### 8.14 A folder to read

The person may give the view a **folder**, as the person gives it a file (Section 8.9): by dropping it on
the view or pasting it. A host that lets the program read it lists `folder-read` in the `features` of its
`welcome` (Section 5.2) and makes the folder a **handle**, as it makes a file's: 128 bits of the terminal's
randomness, 32 lowercase hex digits, the folder's for as long as the view runs. A kit view is handed it with
the folder's name, and the view passes it on to its program in its own messages (Section 9.2). What is in
the folder is sent to nobody: the program asks for it a page at a time, and reads the files it wants a
piece at a time, so that a folder of a hundred thousand files costs what the program asks for and no more.
A program sends a `list`, an `open-file` or a `forget` only to a host that lists the feature, and a host
that does not list it ignores them (Section 4.5).

**Listing: `list`.** The program sends a `list` with the `handle` of the folder, and the host answers with a
`listed` whose `re` is the list's id: the next page of the folder's entries, in `entries`, each with the
`path` of the entry inside the folder, its `kind` (`file`, `folder` or `link`), for a file its `size` in
bytes where the host knows it, and for a link its `target`. The last page has `end` set to `true`.

```frame fixtures/to-host/list.frame
<ESC>_pencere;list;id=3;{"handle":"664de63fcac3e6e61bd577ba1ea4b4be"}<ESC>\
```

```frame fixtures/to-program/listed.frame
<ESC>_pencere;listed;id=3,re=3;{"entries":[{"path":"src","kind":"folder"},{"path":"src/main.rs","kind":"file","size":12},{"path":"src/current","kind":"link","target":"main.rs"}]}<ESC>\
```

- A page is at most 512 KiB of payload; a page that is not the last has at least one entry. A `list` that
  comes after the page that said `end` is answered with no entries and `end` again.
- The order is the order the host walked the folder in, depth first: a folder is listed before what is in
  it, so that a program that makes the tree as it reads it always has the folder it is making an entry in.
  The same entry is listed once.
- Every `path` is a path by the rule of Section 8.12 (parts joined with `/`, none empty, `.` or `..`, at most
  1024 bytes in all), and every `target` is a target by the same section's rule (1 to 4096 bytes, no
  NUL): what the host cannot say by the rule is not listed, and is left out (below), said by its `path`
  where the path is one by the rule; an entry whose own path breaks it cannot be said.
- A link is a link: the host lists it with the target the link has, and follows it nowhere. A program that
  makes the tree makes the link as the link it is (Section 8.12), and never reads a file through it.
- `size` is the length of the file when the host listed it. A host that does not know it (the folder is
  still being written by another program) leaves it out, and the program reads the file to its end.
- One `list` of a folder is out at a time: another is answered `busy`, and the program asks again when the
  first has been answered.

The last page also says what the folder has that did not come, in `left` (at most 1000 entries): each a
`path` and a `reason` of one word, `unreadable` (the host may not read it, it went away or it changed while
it was walked; a folder it cannot list is one entry, not the entries in it), `special` (a socket, a pipe, a
device) or `name` (the rule of Section 8.12 refuses its name or its link's target). A program tells the
person what it did not get, in its own words, as it does for what it could not send (Section 8.12).

```frame fixtures/to-program/listed-end.frame
<ESC>_pencere;listed;id=4,re=4;{"entries":[{"path":"README.md","kind":"file","size":7}],"end":true,"left":[{"path":"secret","reason":"unreadable"}]}<ESC>\
```

A `listed` that carries no page says why in its `code`:

- `handle`: the handle is not the one of a folder of the view that runs (it was forgotten, or the view ended
  and began anew);
- `busy`: a `list` of the folder is out already;
- `gone`: the folder is not what it was when the person gave it (it was removed, or replaced by another);
- `io`: listing it failed otherwise.

```frame fixtures/to-program/listed-error.frame
<ESC>_pencere;listed;id=5,re=5;{"code":"gone"}<ESC>\
```

**Opening a file: `open-file`.** The program sends an `open-file` with the `handle` of the folder and the
`path` of the file inside it, and the host answers with an `opened-file` whose `re` is the open's id: the
`handle` the program reads the file by, as it reads any file the person gave (Section 8.9: a `read` and a
`data`), and its `size` where the host knows it. A `read` of a file that has no `size` ends where a `data`
carries fewer bytes than were asked for.

```frame fixtures/to-host/open-file.frame
<ESC>_pencere;open-file;id=6;{"handle":"664de63fcac3e6e61bd577ba1ea4b4be","path":"src/main.rs"}<ESC>\
```

```frame fixtures/to-program/opened-file.frame
<ESC>_pencere;opened-file;id=6,re=6;{"handle":"1e7e71436c138fc55bd1870bac4e1a32","size":12}<ESC>\
```

The `path` is held to the rule of Section 8.12, and the host **refuses a path that breaks it, never cleans it**
(`path`). It finds the file relative to the folder it holds open, one part at a time, and never
follows a link: a link in the path, or at its end, is `link`; an entry that is not a file is `kind`; one that
is not there, or is not what the host listed, is `gone`. The codes of an `opened-file` that opened nothing are
`handle` (as for a `listed`), `path`, `link`, `kind`, `gone`, `busy` (more files of the folder are open than
the host allows, at least 8, or more `open-file`s of the view are out than it allows, at least 32; the program
reads one and lets it go, and asks again) and `io`.

```frame fixtures/to-program/opened-file-error.frame
<ESC>_pencere;opened-file;id=7,re=7;{"code":"link"}<ESC>\
```

**Letting go: `forget`.** The program sends a `forget` with a handle of a file or a folder the person gave, or
of a file it opened of a folder. It is not answered. The host lets go of what it holds for it: for a folder,
the folder and every file the program opened of it; and a `list`, an `open-file` or a `read` for what it let
go of is answered `handle` from then on, and one that was out is answered so at once, not left waiting
(a `stage` of a file it let go of that is out is taken back, as the program may take it back itself, and is
answered `cancelled`). A program forgets a file when it has read it and a folder when it has what it wants of it, so that a
host that keeps a folder open or a file of it does not keep it for as long as the view runs; the host lets go
of all of them when the view ends (Section 10.2), and a handle is nothing in a view that is opened again
(Section 10.7). A `forget` of a handle the host does not hold, and one that is not a handle, is ignored.

```frame fixtures/to-host/forget.frame
<ESC>_pencere;forget;id=8;{"handle":"664de63fcac3e6e61bd577ba1ea4b4be"}<ESC>\
```

**What the host reads.** The host reads one thing of a program's words here, the relative `path` of an
`open-file`, and reads it to find the entry or to refuse it (Section 12.3): never as a path of its own, never
beyond the folder the person gave, never through a link. Where it reads the folder is the host's alone (it
holds the folder open from when the person gave it, and a folder that moves or goes is `gone`), and what
the host reads of the person's machine is what the person gave and no more.

**What the program does.** A program that makes the folder on its own disk makes it as a host makes one it
is given (Section 8.12): it holds every path to the same rule, makes each entry beneath a folder of its own
without following a link it made, builds the tree where the person does not see it (a hidden folder beside
the place the folder is to have), and gives it its name in one step when it is whole, never in place of
what is there; whatever stops it leaves nothing. Where the view was handed the folder's path (Section 8.9: only
where the program reads the same files as the person) and the program has proved that it does, it may copy the
tree from there and no byte of it need cross the terminal.

## 9. Messages and the bridge of a page

### 9.1 Roles

The **program** is the process on the pane's tty. The **view** is what the host runs or shows in
the pane. The **host** carries what the two say to each other and, for a page, a few things it says
to the host itself. A view asks and a program answers: the view starts every exchange, and the
program never speaks first. The six messages are the same for every kind of view. Sections 9.4 to
9.7 are about pages, which also have a bridge to the host, and Section 9.8 is about the views the
host draws itself.

### 9.2 The six messages

Every kind of view and its program talk with six messages. Each is a JSON object with one member,
named for what it is, whose value is an object:

| Member      | From the | Meaning                                                      |
| ----------- | -------- | ------------------------------------------------------------ |
| `call`      | view     | Asks the program to do something and to answer once.         |
| `response`  | program  | The answer to a `call`: a `result`, or an `error`.           |
| `subscribe` | view     | Asks to hear a `topic` as it changes, until it is cancelled. |
| `push`      | program  | A value of a subscription.                                   |
| `cancel`    | view     | Gives up a `call` that is still out, or ends a subscription. |
| `progress`  | program  | How far a `call` that takes a while has got.                 |

The members of each, in the order a writer writes them (Appendix A):

- `call`: `id`, `method`, and OPTIONAL `params`;
- `response`: `id`, and either `result` or `error`. A `result` is never `null`: a call with nothing
  to say answers `{}`. An `error` has a `code`, a short name a view can act on, and a `message` in
  words for the person, OPTIONAL;
- `subscribe`: `id`, `topic`, and OPTIONAL `params`;
- `push`: `id` and `value`;
- `cancel`: `id`;
- `progress`: `id`, `done`, and OPTIONAL `total` and `note`.

An `id` belongs to the side that asked. It is a JSON number whose value is a whole number from 1 to
2^53 - 1 (9 007 199 254 740 991), the greatest integer a JSON number holds in the language a page is
written in, so that the same number means the same to every end: `1`, `1.0` and `1e3` are ids, `0`,
`1.5`, `"1"` and `9007199254740992` are not, and a message with an `id` that is not one is ignored. A
sender writes the whole number in its plain form. The
view numbers its `call`s and `subscribe`s, from 1 and upward, and two requests of a view that are out
at the same time do not share one: a receiver keeps the first and ignores a `call` or `subscribe`
whose `id` is one of a request that is still out. The `response`, `push`, `progress` and `cancel` that
go with a request carry its number.

A `response` with a `result` ends its `call`, and it is never the answer to a `subscribe`. A
`response` with an `error` ends the request whose `id` it carries, a `call` or a `subscribe`: a program
that cannot serve a `subscribe` (it has no such topic, or the handler failed) answers it so, and the
subscription is over. Otherwise a subscription lasts until a `cancel` ends it. A `cancel` of a request
that is already over, or that the program does not know, changes nothing. A program that is sent a
`cancel` for a `call` it has not answered MAY stop the work and need not answer, and the view ignores
an answer that comes after its `cancel`.

The `code` of an `error` is the program's to choose and a view acts on the ones it knows. The libraries
of this repository use `not-found` (the program has no method or topic of that name), `busy` (too many
calls are being answered at once), `internal` (the handler failed, or its result cannot be written as
JSON), `message-too-long` (the answer is over the size of a message, Section 9.3), and `bad-params`
and `not-read`, with which `pencere.keep` refuses a value (below), and a view SHOULD read any other
code as the plain failure.

A method or a topic whose name begins with `pencere.` is reserved for this specification and the
kit. A program MUST NOT give a method or a topic of its own such a name, so that a name defined later
cannot collide with one a program already serves. This version defines six methods, `pencere.log`,
`pencere.kept`, `pencere.keep`, `pencere.title`, `pencere.status` and `pencere.open`, and a topic,
`pencere.take` (Section 10.9), and a later version MAY define more.

**`pencere.log`** is a `call` of the view that asks the program to write a line where it keeps what
is for the person who writes the program and not for the person who uses it: its log. Its `params`
are an object with a `text`, a string, and a `level`, OPTIONAL, which is `"info"` or `"warn"`; a
program reads any other `level` as `"info"`. A program that serves it writes the line and answers
`{}`, and one that does not answers `not-found`, as it does for any name it has none of; a view that
is told `not-found` SHOULD send no more of them. A program that shows a view of the kind `lua` SHOULD
serve it, since the `print` of a page ([`kit/spec/program.md`](../../kit/spec/program.md#print-and-warn)) is this call: a page has no
terminal of its own, and the one under it is the program's. The `text` is what the view says, and is
read as untrusted like everything it says: a program that writes it where a terminal may read it
writes each control character in it, but a tab and a line break, as a visible escape (`\x1b` for
`ESC`), so that a view cannot act on the terminal through its log. A program MAY cut a line or leave
one out, and a call whose `params` have no `text` that is a string leaves one out; it answers `{}` all
the same.

```frame fixtures/to-program/msg-call-log.frame
<ESC>_pencere;msg;id=3;{"call":{"id":5,"method":"pencere.log","params":{"level":"warn","text":"no row for id 7"}}}<ESC>\
```

**`pencere.kept`** and **`pencere.keep`** are calls of the view for a page that starts again while its
program runs on: the terminal restarted and shows the view anew (Section 10.7), or the page failed and
its program shows it again from the start (Section 9.8). Such a page begins with nothing, and the
terminal keeps neither its state nor the text of its fields. With the two a page leaves its program one
JSON value of its own to hold, and asks for it when it opens. The program holds the value for as long as
it runs, in memory, and does not read it: it is the page's, and a page that has several things to leave
makes them members of one object. A program that shows a view of the kind `lua` SHOULD serve them, and
one that does not answers `not-found`, as it does for any name it has none of; a view that is told
`not-found` SHOULD send no more of them.

`pencere.kept` has no `params`, or an object whose members are ignored. A program that serves it
answers an object, `{"value": …}`: the value the page left last with `pencere.keep`, or `null` when it
has left none. Asking is what lets a view leave a value (below). When the view is the one the program
shows again after the page failed (Section 9.8), the answer to each of its `pencere.kept` has one more
member, `failed`, `true`, and the answer to the views after it has none. The program does not know whether
what it holds had to do with the failure: what is put back is the page's to choose.

```frame fixtures/to-program/msg-call-kept.frame
<ESC>_pencere;msg;id=3;{"call":{"id":1,"method":"pencere.kept"}}<ESC>\
```

```frame fixtures/to-host/msg-kept.frame
<ESC>_pencere;msg;id=4;{"response":{"id":1,"result":{"value":{"fold":[3,9],"tab":2}}}}<ESC>\
```

```frame fixtures/to-host/msg-kept-failed.frame
<ESC>_pencere;msg;id=4;{"response":{"id":1,"result":{"failed":true,"value":{"fold":[3,9],"tab":2}}}}<ESC>\
```

`pencere.keep` has `params`, an object with a member `value`, which is any JSON value, `null`
included. It replaces what the program holds with the `value` and answers `{}`. Another member of the
`params` is ignored. A program that serves it refuses the call, and what it holds stays as it was, in
three cases:

- the `params` are not an object with a `value`: the error `bad-params`;
- the view has not asked for what was kept (`pencere.kept`) since it began: the error `not-read`, so
  that a page that starts with nothing, and has not asked, cannot write over what it has not been
  given back;
- the answer to a `pencere.kept` that carried the `value` and `failed` would be over the size of a
  message (Section 9.3), whatever its `id`: the error `message-too-long`.

```frame fixtures/to-program/msg-call-keep.frame
<ESC>_pencere;msg;id=3;{"call":{"id":2,"method":"pencere.keep","params":{"value":{"fold":[3,9],"tab":2}}}}<ESC>\
```

```frame fixtures/to-host/msg-keep-done.frame
<ESC>_pencere;msg;id=4;{"response":{"id":2,"result":{}}}<ESC>\
```

What the program holds is the program's own and not the view's: it stays when a view ends, and the next
view has to ask for it before it may leave a value. It is held for as long as the program runs, through a
restart (Section 10.7), the terminal handing the shell back and taking it again, and the program showing
its view again; it is not written anywhere, and it ends with the program.

**`pencere.title`** and **`pencere.status`** are calls of the view that ask the program to say, to
its terminal, what the view shows and what is being done (Section 7.3): a page has no terminal of its
own, and what it knows (the tab that is chosen, the question that is open) only it can tell. A program
that serves them answers `{}`, and one that does not answers `not-found`; a view that is told
`not-found` SHOULD send no more of them. A program that shows a view of the kind `lua` SHOULD serve
them.

The `params` of `pencere.title` are an object with a `title`, a string. No `params`, and a `title`
that is absent or `null`, ask the program's own name back; a `title` of another type leaves the title
as it is. The last title said stands, the program's own or the page's.

```frame fixtures/to-program/msg-call-title.frame
<ESC>_pencere;msg;id=3;{"call":{"id":3,"method":"pencere.title","params":{"title":"photos"}}}<ESC>\
```

The `params` of `pencere.status` are an object with a `state`, one of `idle`, `working`, `blocked`,
`done` and `error`, and OPTIONAL `percent` (a number, taken to the nearest whole one and held to 0 to
100), `text` (a string, what the work is called) and `id` (a string, which work it is, none for the
program's own). No `params`, and a `state` that is absent or `null`, take back what the view said; a
`state` of another value leaves it as it is, and a member of another type is left out. For one `id`
the last to speak stands, the program or the view. What a view said is `working` or `blocked` goes
with the view: when it is over (closed, or shown again from the start) the program takes it back, and
what the program had said of the same `id` stands again.

```frame fixtures/to-program/msg-call-status.frame
<ESC>_pencere;msg;id=3;{"call":{"id":4,"method":"pencere.status","params":{"state":"working","percent":42,"text":"Copying photos"}}}<ESC>\
```

**`pencere.open`** is a call of the view that asks the program to open a file or a folder in the
application the program's own machine has for it, outside the terminal. The program does it and not the
host, because the host would have to start an application on the person's machine for a program that may
be on another. Its `params` are an object with one of `file` and `folder`, an absolute path. A program
that serves it starts the application and answers `{}`, which says that it was started and not what came
of it. It refuses the call, and starts nothing, in three cases:

- the `params` are not as above: the error `invalid`;
- there is nothing at the path: the error `gone` (and not `not-found`, which says that the program
  has no such method);
- the program cannot open it: the error `unsupported`. It is so where the machine has no such
  application, and where the person is on another machine than the program (it runs in a session over
  ssh), where what it starts would be on a screen they are not at.

A program that shows a view of the kind `lua` SHOULD serve it.

```frame fixtures/to-program/msg-call-open.frame
<ESC>_pencere;msg;id=3;{"call":{"id":6,"method":"pencere.open","params":{"file":"/home/alice/report.pdf"}}}<ESC>\
```

The program and the view each read what the other says as untrusted: an object that is not one of
these, or lacks a member, has one of the wrong kind, has an `id` of 0, or is a `response` with both
a `result` and an `error` or with neither, is ignored. An unknown member is ignored too.

```frame fixtures/to-program/msg-call.frame
<ESC>_pencere;msg;id=3;{"call":{"id":1,"method":"list","params":{"all":true}}}<ESC>\
```

```frame fixtures/to-host/msg-response.frame
<ESC>_pencere;msg;id=4;{"response":{"id":1,"result":{"containers":[{"id":"c1","name":"web","state":"running"}]}}}<ESC>\
```

```frame fixtures/to-program/msg-subscribe.frame
<ESC>_pencere;msg;id=3;{"subscribe":{"id":2,"topic":"stats","params":{"name":"web"}}}<ESC>\
```

```frame fixtures/to-host/msg-push.frame
<ESC>_pencere;msg;id=4;{"push":{"id":3,"value":{"id":"c1","state":"exited"}}}<ESC>\
```

```frame fixtures/to-host/msg-progress.frame
<ESC>_pencere;msg;id=4;{"progress":{"id":4,"done":4,"total":10,"note":"layer 4 of 10"}}<ESC>\
```

```frame fixtures/to-program/msg-cancel.frame
<ESC>_pencere;msg;id=4;{"cancel":{"id":2}}<ESC>\
```

A longer one is split into chunks like any message (Section 4.4), and its non-ASCII text is written as
escapes (Section 4.5):

```frame fixtures/to-program/msg-chunked.frame
<ESC>_pencere;msg;id=4,more=1;{"call":{"id":4,"method":"stop","params":{"id":"c3","reason":"Arr\u00eat demand\u00e9 depuis la vue. Arr\u00eat demand\u00e9 depuis la vue. Arr\u00eat demand\u00e9 depuis la vue. Arr\u00eat demand\u00e9 depuis la vue. Arr\u00eat demand\u00e9 depuis la vue. Arr\u00eat demand\u00e9 depuis la vue. Arr\u00eat demand\u00e9 depuis la vue. Arr\u00eat demand\u00e9 depuis la vue. Arr\u00eat demand\u00e9 depuis la vue. Arr\u00eat demand\u00e9 depuis la vue. Arr\u00eat demand\u00e9 depuis <ESC>\
<ESC>_pencere;msg;id=4,seq=1,more=1;la vue. Arr\u00eat demand\u00e9 depuis la vue. Arr\u00eat demand\u00e9 depuis la vue. Arr\u00eat demand\u00e9 depuis la vue. Arr\u00eat demand\u00e9 depuis la vue. Arr\u00eat demand\u00e9 depuis la vue. Arr\u00eat demand\u00e9 depuis la vue. Arr\u00eat demand\u00e9 depuis la vue. Arr\u00eat demand\u00e9 depuis la vue. Arr\u00eat demand\u00e9 depuis la vue. Arr\u00eat demand\u00e9 depuis la vue. Arr\u00eat demand\u00e9 depuis la vue. Arr\u00eat demand\u00e9 depuis la vue. A<ESC>\
<ESC>_pencere;msg;id=4,seq=2;rr\u00eat demand\u00e9 depuis la vue. Arr\u00eat demand\u00e9 depuis la vue. Arr\u00eat demand\u00e9 depuis la vue. Arr\u00eat demand\u00e9 depuis la vue. Arr\u00eat demand\u00e9 depuis la vue. Arr\u00eat demand\u00e9 depuis la vue."}}}<ESC>\
```

### 9.3 Carrying them

A message of the six is one JSON object in the payload of a `msg`, and the host does not read what
it means: it hands the program's messages to the view and the view's to the program, whole and in
order. What the objects mean is between the program and the view. The host does this only while the
view is open: a program's `msg` while no view runs is dropped (Section 10.1). **Once the view has
closed the host writes nothing the view says**, whatever ended it (the program's `bye` or `dismiss`,
the person, the view's own failure, the end of the program), because whatever reads the tty next
would take it for typed input (Section 4.8). The same holds from the moment the host writes a signal
character for the program: what the view had said and the host had not yet written is dropped, not
written after it. A program therefore does not expect a message of the view after the `closed` that
ends its view, or after its own `bye` or `dismiss`, and it must expect to lose the messages that were
waiting when the person pressed ⌃C. A frame is never cut for any other end, the end of the program
among them (Section 4.8): the one under way is written whole, and what waits behind it is dropped.

**What the host reads.** Two things in the objects, in both directions, and nothing else:

- that the payload is one complete JSON object: a `msg` that is not one is dropped, as any message
  the receiver cannot read is (Section 4.5), and
  so is a text that begins with `{` and goes on as something else;
- for a page, the name of the member, to tell the host's own messages (Section 9.4) from the six: in
  the page's direction to handle `context`, `close` and `link`, in the program's to drop a message
  that is named like one of them, because the page must be able to tell the host's `context` from the
  program's words. A view that the host draws itself has no messages of the host's own, and for it the
  host reads only the first.

It reads no value and builds no tree of a message, however large.

**Order.** A page's messages reach the program in the order the page sent them, each whole. A `close`
is acted on at its place in that order: the `closed` with `reason` `view` (Section 10.6) is written
after every message the page sent before the `close`, and none that it sent after is written. A page
that wants the program to know why it closes says so in a message before it, a `call` say; `close` has
no reason.

**Size.** A message is at most 1 MiB (1 048 576 bytes), counted on its JSON text before the escapes of
Section 4.5, in either direction: what the page posted, or the payload the program wrote with each
escape counted as the UTF-8 bytes of the character it stands for (`\u00e9` counts 2, a surrogate pair
4, `\u007f` 1; a program has to write ASCII, and is not held to less than a page that need not). The escapes the host adds when it writes a page's message into the
program's input are not counted, and the limit toward the program leaves room for them
(Section 4.6): a message within the limit is always written. The
host writes the message otherwise as it came, except that it leaves out the tab, line feed and
carriage return that JSON allows between tokens, because a frame has no byte for them; a space is
kept, and the program parses any valid JSON. A program's message over the limit is dropped. A
message of the view over it, a page's or a script's, is one nobody could answer, and a view that
waited for the answer would wait for ever, so the host does what it does to a view that goes over
any limit it is held to: it ends the view and tells the program `closed` with `reason` `error` and
`code` `view` (Section 9.8), and the message is not written.

A page that writes its message over several lines:

```message fixtures/bridge/call-pretty.json
{"call": {
  "id": 1,
  "method": "list"
}}
```

is written to the program with the line feeds gone and the spaces that indented it kept:

```frame fixtures/to-program/msg-pretty.frame
<ESC>_pencere;msg;id=3;{"call": {  "id": 1,  "method": "list"}}<ESC>\
```

Text that a frame cannot carry becomes escapes (Section 4.5): a call whose text is the word `café`,
a DEL and a grinning face, written by the page as it is, reaches the program as

```frame fixtures/to-program/msg-escapes.frame
<ESC>_pencere;msg;id=3;{"call":{"id":1,"method":"say","params":{"text":"caf\u00e9 \u007f \ud83d\ude00"}}}<ESC>\
```

**Depth.** A message whose arrays and objects nest 128 levels deep or more, the outermost counting as
the first, is no message in either direction (Section 4.5): the host drops it, as it drops a text that
is not a complete JSON object. It is the depth at which the common JSON parsers stop, so that every end
agrees on what a message is without building a tree. A sender MUST NOT write one.

### 9.4 The bridge of a page

A page cannot reach the host except through the web platform's message channel, and the host's end
of that channel is the page's bridge. Sections 9.4 to 9.7 are what the kind `web` means, and its version,
**`0.1`**, is the version of the interface a page is written against (Section 5.5). The kit views
have their own section, 9.8.

The page sends a message to the host with `postMessage` to the window that embeds it, and receives
the host's with a `message` event on its own window; the `data` of each is a JSON object with one
member. A host whose web view has another way of embedding a page gives the page the same two things.
The host takes a message only from its page, and never builds anything from it but JSON.

The members:

| Member                         | Direction                          | Section |
| ------------------------------ | ---------------------------------- | ------- |
| `call`, `subscribe`, `cancel`  | page → host, passed to the program | 9.2     |
| `response`, `push`, `progress` | program → host, passed to the page | 9.2     |
| `context`                      | host → page; page → host, to ask   | 9.5     |
| `close`                        | page → host                        | 9.6     |
| `link`                         | page → host                        | 9.7     |

`context`, `close` and `link` are the host's own messages, and their names are reserved to the host:

- A message of the page that is an object with exactly one member, named `context`, `close` or
  `link`, is the host's to handle and is not passed to the program. An object counts as having one
  member when the page's own parser would find one: a name written twice (`{"close":{},"close":1}`) is
  one member, the last of them being its value, and a name written with escapes (`"clos\u0065"`) is
  the name it stands for. Any other object, with whatever members, is passed to the program as a
  `msg` (Section 9.3), where it is the program's business to ignore what it does not know: an
  object with a host name and another member (`{"context":{},"x":1}`) is such an object, and reaches
  the program. What is not an object is dropped. A page SDK sends the host's own messages as the
  only member of an object, so that nothing it sends is mistaken for the program's.
- A message of the program whose payload is an object with exactly one member, named `context`,
  `close` or `link`, is dropped: the page must be able to tell the host's `context` from the
  program's words.

(Informative: a host that handles a message of its own the page sent counts it as read, and one it
cannot make sense of as ignored; the counts are for diagnostics and nothing depends on them.)

```message fixtures/bridge/call.json
{"call":{"id":1,"method":"list"}}
```

```message fixtures/bridge/two-members.json
{"close":{},"call":{"id":1,"method":"list"}}
```

The first is passed to the program; the second has two members, so it is nobody's message of the host's
and is passed as well.

### 9.5 `context`

`context` is what the host tells the page about the terminal (Section 11): the object has these members,
in this order.

- `mode`: `dark` or `light`, as Section 11.2 defines it;
- `colors`: the roles of the terminal's theme, each a colour as `#rrggbb` in sRGB: `background`,
  `foreground`, `dim`, `accent`, `cursor`, `border`, `success`, `error`, `warning` and `info`, then
  `selection`, and `ansi`, the sixteen colours of its palette as an array of such strings
  (Section 11.2);
- `font`: the terminal's monospace font as a CSS `font-family` list. Left out when the host does not
  know it;
- `size`: `width` and `height`, the content area of the pane in CSS pixels;
- `locale`: the person's language and region (BCP 47) and `timeZone`: the person's time zone (IANA).
  Each is left out when the host does not know it. They are the person's, not the program's;
- `reduceMotion`: whether the person asked the system for less motion;
- `access`: what the person allowed of what the page asked for (Section 12.2), in the shape of the
  `access` of the `open`; left out when nothing was allowed.

The host sends `context` once the page has loaded, and again whenever any member changes: the pane is
resized, the theme changes, the person changes language, time zone or the setting for motion. A page that
starts listening only after it has loaded asks for it again by sending `{"context":{}}`, and the host
answers with the current one.

```message fixtures/bridge/context.json
{"context":{"mode":"dark","colors":{"background":"#0d1117","foreground":"#c9d1d9","dim":"#8b949e","accent":"#58a6ff","cursor":"#79c0ff","border":"#30363d","success":"#3fb950","error":"#f85149","warning":"#d29922","info":"#58a6ff","selection":"#1f3d5c","ansi":["#484f58","#ff7b72","#3fb950","#d29922","#58a6ff","#bc8cff","#39c5cf","#b1bac4","#6e7681","#ffa198","#56d364","#e3b341","#79c0ff","#d2a8ff","#56d4dd","#f0f6fc"]},"font":"Menlo, monospace","size":{"width":800,"height":600},"locale":"en-US","timeZone":"Europe/Istanbul","reduceMotion":false,"access":{"connect":["https://api.example.com"]}}}
```

```message fixtures/bridge/context-request.json
{"context":{}}
```

A host that knows only the background and the foreground of its theme sends the other roles, the
selection and the palette made up (Section 11.2) and leaves out the members it does not know:

```message fixtures/bridge/context-defaults.json
{"context":{"mode":"light","colors":{"background":"#ffffff","foreground":"#1f2328","dim":"#6a6c70","accent":"#58a6ff","cursor":"#58a6ff","border":"#d2d3d4","success":"#3fb950","error":"#f85149","warning":"#d29922","info":"#58a6ff","selection":"#c7e1ff","ansi":["#000000","#cd0000","#00cd00","#cdcd00","#0000ee","#cd00cd","#00cdcd","#e5e5e5","#7f7f7f","#ff0000","#00ff00","#ffff00","#5c5cff","#ff00ff","#00ffff","#ffffff"]},"size":{"width":640,"height":480},"reduceMotion":true}}
```

### 9.6 `close`

`{"close":{}}`: the page asks to be closed. The host runs Section 10.2 with reason `view` and tells
the program with `closed` `reason` `view` (Section 10.6). It is a request, like the person's: the
program is told and decides what it does. A `close` while no view is open changes nothing.

```message fixtures/bridge/close.json
{"close":{}}
```

### 9.7 `link`

`{"link":{"url":"…"}}`: the page asks the host to open a link in the person's browser. The only way out of a page
is through here (Section 12.3): the host MUST accept only a URL that begins with `http://` or
`https://` (the scheme in either letter case), whose every byte is printable ASCII without the space
(0x21 to 0x7E) and that is at most 8192 bytes long, drops any other, SHOULD ask the person, and opens
an accepted one in the person's
default browser on the person's machine, never on the machine the program runs on. The host does not
answer the page: whether the person agreed is not the page's to learn. A host MAY bound how many
questions about links are open at once and drop the rest.

```message fixtures/bridge/link.json
{"link":{"url":"https://example.com/docs"}}
```

```message fixtures/bridge/link-not-http.json
{"link":{"url":"file:///etc/passwd"}}
```

The first is put to the person; the second is dropped.

### 9.8 Kit views

This section is to the kind `lua` what Sections 9.4 to 9.7 are to `web`: what the kind means,
and what the host does for it. A kit view has no bridge of the host's own; it talks to its program in the
six messages (Section 9.2) and nothing else. What it asks of the host itself (to be closed, text for the
pasteboard, something to open, to be woken at a time, a size for its text, what its elements carry
when the person drags one out of the view, and the names of the files they are for an application
that takes files) is not among those messages: it is in what the view
answers the host, by the rule of the kit, and never reaches the program. A view of the kind `lua`
(Section 5.5) is one the host draws itself, in the terminal's font and theme, without a web view.

The entry of its bundle, whose media type is `text/x-lua`, is the text of
a script in the Lua language (Luau). The host runs it in a sandbox of its own, with an
interpreter that is itself a WebAssembly component of the kit (the program never hands the host
anything but the script); what the script is given and may ask of the host is
the page API of the global `pencere`, and it is not part of this document:
[`kit/SPEC.md`](../../kit/SPEC.md) in this repository describes the page API (the
elements, the colour strings, the functions), and the prelude it is written in (`kit/luau/prelude`)
is normative with it. The language is **Luau at the release the kit pins**
(`0.740` for `lua` `0.2`, `kit/luau/pins`) with the library the interpreter exposes: a script
that uses syntax a later Luau added is not a `lua` `0.2` script, and such syntax arrives with a
new version of `lua` that raises Luau (Section 5.4). A host MUST run the kit's own interpreter
component (`kit/sandbox/luau/luau.wasm`) rather than another Luau, so that a script means one thing
on every host. The script is source text: a host does not load compiled code from a program.
The entry is the script, and it MAY `require` the other files of its bundle whose media type is
`text/x-lua`, by the rules of Luau for requiring by string, relative to the entry's path in the
bundle ([`kit/spec/program.md`](../../kit/spec/program.md#the-other-scripts-of-the-bundle)): `require` reaches nothing outside the bundle, so a path that
leaves its root, an absolute path, an alias, a file of another media type and a file the bundle does
not have are errors of the script, and no file of the host is read. The text of the scripts a view
loads, the entry's included, is held to the same limit as the entry alone (the table below).

What this view may ask of the host, and what the host does with it, is the rule of the kit: the
page API of [`kit/SPEC.md`](../../kit/SPEC.md) and the sandbox floors below. The
versions of the kit are those of Section 5.4. (This repository also carries an implementation of the
kit that a terminal may use under the same licence: a page engine that lays out the elements and
makes the draw list, a sandbox that runs the interpreter and hands out pages, and the
interpreter for the scripts. It is one way of keeping the rule and not a part of it: a host that
implements the same rules in its own way, with the interpreter of the kit, shows the same
views.)

A host that shows kit views offers `lua` in the `views` of its `welcome`
(Section 5.2), when the program listed it at a version the host speaks. A program sends such an
`open` only to a host that offered the kind and the version; a host that did not refuses one with
`unsupported` (Section 6.4). A bundle whose entry is not of the kind's type, sent with that kind, is
refused with `manifest`.

Such a view has no `access`: it reaches nothing that the host does not hand it, so there are no
domains to ask the person about (Section 12.2), and an `access` in its `open` is not read. A network
capability, if one is added, is an extension of the kit.

A script of several files lists each of them in its bundle, with the entry as `entry`; the files other
than the entry are the ones the entry may `require`, and they are of the type `text/x-lua` like it
(a file of another type is not a script, whatever it is called):

```frame fixtures/to-host/open-lua-modules.frame
<ESC>_pencere;open;id=2;{"token":"q7Vh2sB0xJm9kLw4TzN1cA","view":"lua","version":"0.5","program":"demopen","title":"Containers","bundle":{"entry":"view.lua","files":[{"path":"view.lua","sha256":"73903e55851bb02507f4f680d5981271ab01bd93e8b95645b558f04220f27ba1","size":91,"type":"text/x-lua"},{"path":"parts/init.luau","sha256":"24a9fedcc8d580f117627acce70ca45ce8505cb199190d3af6f421fd9c4ca8d8","size":32,"type":"text/x-lua"},{"path":"screens/logs.lua","sha256":"52e2cfadfa1fcb40e4323d436653d2acfb47c2528a5cd6672770c46ec4311e12","size":82,"type":"text/x-lua"}]}}<ESC>\
```

The host asks for the files as for any bundle (Sections 8.3 and 8.4) and starts the view when it
holds them. It MAY refuse an entry over a size of its own choosing with `limit` (Section 8.2), so
a program must be ready for that.

**What a host gives a view at least.** A view is held to limits (Section 12.4), and a program that
stays within these opens on every host, so a host MUST give a view at least the following, and MAY
give it more:

| Limit                                                                               | At least               |
| ----------------------------------------------------------------------------------- | ---------------------- |
| Memory of the module (and its tables)                                               | 64 MiB                 |
| One call (a frame, a settle, an event) before it is cut off                         | 250 ms                 |
| The start of the module (its first code to run)                                     | 2 s                    |
| The scripts of a view together (the entry and what it requires)                     | 4 MiB                  |
| Elements in one frame                                                               | 20 000                 |
| Depth of the tree of one frame (the root is 1)                                      | 128                    |
| Bytes of one line of text, of a title, of text for the pasteboard                   | 64 KiB                 |
| Bytes a frame says apart from its elements' fixed fields (words, paths…)            | 4 MiB                  |
| Tracks of a grid's columns or rows                                                  | 64                     |
| Values of a sparkline, steps of a path of a canvas                                  | 4096                   |
| Parts of a text of many looks, paths of a canvas, commands of an element            | 1024                   |
| Entries of a menu                                                                   | 256                    |
| Messages to the program that one call may send                                      | 32                     |
| Bytes of one message to the program                                                 | 1 MiB (Section 9.3)    |
| Pictures: the sides, the file, the decoded pixels, the paths named                  | as listed under Images |
| The document of one editor of the view (bytes of UTF-8)                             | 16 MiB                 |
| The documents of all the view's editors together                                    | 64 MiB                 |
| Text one answer hands the view's editors, and text one read of an editor gives back | 1 MiB                  |
| Decorations one answer sends the view's editors                                     | 20 000                 |
| Layers of decorations of one editor, and decorations of all its layers              | 16, and 200 000        |
| Names of ranges of one editor's text                                                | 64                     |
| Versions back a change or a decoration of an editor may be made against             | 1 024                  |

A view that goes over a limit it is held to is closed as one that fails (below). The limits of an
editor are of two sorts: an answer that hands the editors more text or decorations than it may is not an
answer, and the view fails; a change, a load or decorations that would take a document or an editor
past what it may hold, or that are made against a version older than the last 1 024, are refused by
the editor, which tells the view why and does none of it ([`kit/spec/editor-marks.md`](../../kit/spec/editor-marks.md#marks-zones-and-widgets)).

**Editors.** A kit view may hold editors of text ([`kit/spec/editor.md`](../../kit/spec/editor.md)): rooms
in which the host puts an editor of its own, which keeps the document, its carets and selections,
undoing and what the system's input method composes, lays out and draws the lines, and scrolls them
as it scrolls a box. The view is told what changed, by version, where the carets are and the lines in
view, and reads the text from a copy the host posts it before it tells it of the version; it asks for
changes against the version it saw (the host's editor carries them over what the person typed since),
for selections, and for the colours, marks and folds of its language, by layers. The language is the
view's or its program's: the host's editor knows none, and does only what the view's options say of
how it is written (how it comments, the rules of its indent, folding by the indent: [`kit/spec/editor.md`](../../kit/spec/editor.md#an-editor-and-its-language)). Places in a document are bytes of its UTF-8 text, counted from 1 ([`kit/spec/counting.md`](../../kit/spec/counting.md)).

**Browsers.** A kit view may hold browsers ([`kit/spec/browser.md`](../../kit/spec/browser.md)): rooms in which the host puts
a web browser of its own, which loads the pages and draws them, keeps their history, and takes the
person's pointer and keys as a browser does, and gives the view the keys that the browser and the page
in it have no use for. The browser and the pages in it are the host's: the view is told where the
browser is and what it is doing (its address, its title, whether it loads, its status, what a search
finds, how large the page is shown), and asks it to go to an address, back, forward, to reload and to
stop, to find text in the page, to show it larger or smaller, and to open the host's tools for
looking into it, and nothing else; it is given no part of what is loaded, and a page in the browser has no bridge to the view or to its
program (Section 9.4 is a page of the kind `web`'s, and this is not one). A browser lives as long as
an element of its name is on the view, hidden or not, and its history goes when it leaves. A host that
shows no browser (a terminal that draws in cells, one that has no engine) says so to the view as a
status and draws a placeholder in the room; a view never waits for a state no host will give. What a
browser may load, and what it keeps, is in Section 12.5.

**Colours.** A page of the kit says a colour in one of two ways. The way to prefer is a **role**
of the theme, which follows the theme the terminal wears: the nine roles of its theme
(`background`, `foreground`, `dim`, `accent`, `cursor`, `success`, `error`, `info`, `warning`),
`selection`, the sixteen colours of the palette by xterm's names (`black`, `red`, `green`,
`yellow`, `blue`, `magenta`, `cyan`, `white` and the same eight prefixed `bright-`), and the
surfaces the kit derives from them (a ground raised by some steps, quieter text, a hairline, the
colour of a shadow). The other way is a **value**, for a colour that no role says: `#rrggbb` or
`#rrggbbaa` in sRGB, with, if the page wants one, a second value for a dark theme. The host decides
which of the two a pane wears (it is `dark` as in Section 11.2) and takes that one; the kit never
does. Either way a colour has an opacity of its own on top, `0` to `1`, which is **multiplied** with
the alpha of a value: `#80808080` with an opacity of `0.5` is drawn at a quarter of full opacity. The
surfaces derived from the roles (`raised`, `quiet` and `shadow`) are the host's to compute, and `border`
is a role like the rest, with the default of Section 11.2; the kit document gives a recommended formula
for each of the derived ones, which makes the same page look alike on every host that follows it.

A view tells the host what the page said, not what it came to. For each line of text it also
names the **grounds** under it: the fills of the box the line is in and of the boxes that hold it,
nearest first, up to and including the first that is opaque; the page's background (`background`)
is under the last of them when it is not. A host that keeps text readable (a terminal with a
setting for the lowest contrast of text) resolves the grounds in its theme, lays them over each
other, and holds the colour of the line to its contrast with the result. That is a rule of the
host, not of the page: it applies to a line whether its colour is a role or a value, and only to
lines of text; lines, fills, borders and the values of a chart are drawn as the page said them.
What is held is the colour of the line, its own opacity included. The opacity of the element the
line is in and of the boxes that hold it (an element made fainter, one fading as it comes or goes)
is laid over what the colour comes to: a line fades with its box all the way, as the box's fill
does, and a page can make words fainter than the floor.

**Images.** A view of the kit shows pictures. An element of its page names a file of the view's own
bundle by the path the manifest gives it (`icons/stop.svg`), and the host draws that file in the
element's box. It is the one thing of its bundle besides its entry that such a view reaches, and the
view does not reach it: the view's code has no file system and is handed no bytes, the host reads the
file out of the bundle it holds and decodes it. There is no network, so an image is a file of the
bundle and nothing else, and a path the manifest does not name is an image that is not there. A view
that has files beside its bundle (Section 5.5) also names a file its program attached to it, as
`sha256:` and the digest (Section 8.8), and a file the person gave it, as `file:` and the handle
(Section 8.9). A manifest path has no `:`, so the three never meet; the host finds such a name only
among the view's own attached files and handles, and a name that is none of them is an image that is
not there.

- _Formats._ PNG, JPEG, SVG and PDF, told from the bytes and not from the name or the `type` of the
  file (a PDF begins with `%PDF-`). An SVG draws its shapes: no text in it is drawn and no font is
  loaded for it, and an `<image>` inside it is never loaded, whether it names a path, a URL or carries
  its data. A PDF is drawn as a picture of one of its pages: nothing is run (no script, no form, no
  link is followed), no file outside it and no network is read, and no font of the machine is looked
  for: the fonts it does not carry are the host's own substitutes, the same wherever it is shown, and
  the paper is white. A PDF that is encrypted, or has no page, or is not one that can be read, is an
  image that cannot be read. Nothing else is read (not GIF or WebP, not a compressed SVG), and a PNG
  that is an animation shows its first picture.
- _Page._ The element says which page of the file it shows (`page`, from 1; `1` where it does not
  say). A file that has no pages, as a PNG has none, is its only page, `1`. A page the file does not
  have leaves the box empty, and the diagnostic says how many pages it has. Every page is a picture of
  its own, with its own size, that is drawn when an element asks for it.
- _Limits._ No image is wider or taller than 4096 pixels (a PNG or a JPEG; an SVG or a page is drawn
  at most that size in one piece, and a large one in parts, each at most that size, so that its
  whole may come to more: a host draws what is seen of it, with a margin, and not the rest), a file
  is at most 8 MiB as any file of a bundle is (Section 8.2), and the decoded pixels of a
  view, 4 bytes a pixel, are at most 64 MiB at a time; a view names at most 1024 different paths, as
  many as a bundle has files (a PDF is one path, however many pages it has and shows), and a PDF has
  at most 20000 pages. A host MAY hold a view to less, and every host that
  uses the kit holds it to these. The pixels held are those of the pictures the host shows, and of
  a large SVG or page only of the part of it that is seen (and a margin): a picture that is all
  outside the box that clips it (scrolled out of view) holds none once its room is needed, and its
  pixels are let go of for room without waiting. An SVG or a page of a PDF that has no room at the size it is shown at, while other
  pictures hold the room, is not left empty: it is drawn smaller, as large as there is room for,
  and shown at its size until there is room for that, which the host draws with nothing more done
  by the person. An image that is past a limit, or that cannot be read, leaves its
  box empty and gives the person who wrote the view a diagnostic with the reason; the view is not
  closed for it and nothing is written to the screen the program shares with the shell. A path
  beyond the 1024th that a view names is such an image: its box is empty and the diagnostic says
  that the view names more paths than it may.
- _Size._ The element's size is the style's. A side the style does not say follows the picture's
  proportions, and an element that says neither is the picture's own size in pixels, one point to a
  pixel (for an SVG the width and height it says; for a page of a PDF the size of the page in
  points, its crop box turned as its `/Rotate` says, and at most 16384 on the long side). The sizes
  are known only once the files are
  decoded, which is not on the thread that draws: the page is laid out first as it is, with the
  room of the pictures that are not known as the style gives it, and once more when they are. A page
  at rest asks for nothing and so is drawn no more often than before.
- _Sharp pictures._ A page is written in points. A host draws a picture at the pixels it comes to,
  and a PNG or a JPEG has the pixels it has: to be sharp on a display with two pixels to the point it
  is given a size in points and sent with twice the pixels (a 24-point icon is a 48-pixel file).
  An SVG or a page of a PDF needs nothing of the kind: it is drawn at the size it comes to on the
  display, and drawn again when that changes; a large one is drawn where it is seen, so that a page
  zoomed far past 4096 pixels is as sharp as one that is not, and while the part that is seen is
  being drawn the pixels that are there stand in (the whole page at a small size, if nothing
  else), so that the box is not empty.
- _Fit._ `contain`, the default, draws all of the picture as large as the box lets it be with its
  proportions kept, in the middle of the box. `cover` fills the box with the proportions kept, and
  what does not fit is cut off evenly on both sides.
- _Tint._ A picture may be given a colour (a role or a value, as for any colour above): it is then a
  shape, and every pixel of it is that colour, with the opacity the picture has at that pixel. It is
  how an icon of one colour follows the theme. A tint is not a line of text, and the rule for the
  readability of text does not apply to it. A picture may also be given an opacity of its own, `0`
  to `1`.

A view of the kit with a picture beside its entry. The manifest lists the
picture like any file, and the view names it by its path (`icons/stop.svg`); the picture is sent when the
host asks for it, like the rest:

```frame fixtures/to-host/open-lua-image.frame
<ESC>_pencere;open;id=2;{"token":"q7Vh2sB0xJm9kLw4TzN1cA","view":"lua","version":"0.5","program":"demopen","title":"Containers","bundle":{"entry":"view.lua","files":[{"path":"view.lua","sha256":"1232d8379de77e154ca533689af2e42629dd7574bda5a0a390799849f07607c3","size":10,"type":"text/x-lua"},{"path":"icons/stop.svg","sha256":"2b965986578b523e5024f97f2cf9a3b1d4fc74ca149eeef172dfc74c0c84f4af","size":112,"type":"image/svg+xml"}]}}<ESC>\
```

```frame fixtures/to-host/file-image.frame
<ESC>_pencere;file;id=3,d=2b965986578b523e5024f97f2cf9a3b1d4fc74ca149eeef172dfc74c0c84f4af;PHN2ZyB4bWxucz0iaHR0cDovL3d3dy53My5vcmcvMjAwMC9zdmciIHdpZHRoPSIyNCIgaGVpZ2h0PSIyNCI+PHJlY3Qgd2lkdGg9IjI0IiBoZWlnaHQ9IjI0IiBmaWxsPSIjODg4Ii8+PC9zdmc+Cg==<ESC>\
```

**Opening.** A kit view asks the host to open something in what it answers the host
([`kit/spec/asks.md`](../../kit/spec/asks.md#opening-an-address-a-file-or-a-folder)), not in a message: an address, or a file (and,
OPTIONAL, a line and a column in it) or a folder of the program's machine. The host MUST accept only an
address that Section 9.7 accepts of a page's `link` (`http://` or `https://`, printable ASCII without
the space, at most 8192 bytes) and a path that a `take` may carry (Section 10.9: absolute, at most 4096
bytes, no control character), and drops any other.

What it does with the rest turns on whether the person asked for it, that is, whether the view asked
in its answer to something the person did in it: a press or its release, a key, a pick in a menu, a
command.

- **The person did.** The host opens it, without a question, in what the person chose for it in the
  terminal.
- **The person did not** (a message of the program, a timer, the pointer moving). An address is what a
  page's `link` is: the host SHOULD ask the person first, and MAY bound how many questions are open at
  once and drop the rest. A file or a folder MUST be dropped, so that a program cannot start an
  application by itself.

An address is opened on the person's machine, never on the machine the program runs on. A path is one
of the program's machine, and a host MUST NOT take it for one of the person's where the two are not the
same machine. The view MAY ask that an address go to the person's own browser, whatever they chose for
addresses in the terminal. It does not ask the host to open a file or a folder outside the terminal: it
asks its program (`pencere.open`, Section 9.2). A host MAY open no files and no folders, and tells the
view so before it runs (`pencere.has("open.file")`, [`kit/spec/accessibility.md`](../../kit/spec/accessibility.md#asking-whether-the-kit-has-what-a-page-needs)).

What the host drops is not a failure of the view: the view is not closed for it, and it is not told, as
it is not told what the person answered or what came of what was opened. The 8192 bytes are a part of
the rule and not a limit of the table above. (Informative: the addresses of the fixtures of a page's
`link`, `fixtures/bridge/link*.json`, come to the same outcome as an address a kit view asks to open of
itself.)

**Ending.** Section 10.2 runs as for any view: the view is not told and not waited for, it is stopped.
A view that fails (a script makes an error, goes over a limit the host holds it to, a message of the view
among them (Section 9.3), or hands the host something it cannot use) is closed as if the person had
closed it, except that the program is told `closed` with `reason` `error` and `code` `view`, and
with `message`: the words the view failed with, which for a script is its error and the line it is
on. They are text the view wrote, so the host cuts them and leaves out control characters and
bidirectional overrides, as it does for `program` and `title`, but it allows them more room for
being an explanation. A program that wants its person to see them prints them once the terminal is
its own again; the host does not write to the screen the program shares with the shell. A host
that has nothing to say leaves `message` out. A host MAY end a page that fails in the same way (its
web view's process ends, say) with the same `reason` and `code`. A program may show the view again
from the start, as it does for any view after the first (Section 10.2), instead of ending with it; the
page starts with nothing then, and what it left its program (`pencere.kept`, Section 9.2) is the one thing
it can ask for, with `failed` to tell it that it is the view shown again after it failed.

```frame fixtures/to-program/closed-error-view.frame
<ESC>_pencere;closed;id=5,re=2;{"reason":"error","code":"view","message":"script:12: attempt to index nil with 'x'"}<ESC>\
```

In every other way the lifecycle is that of Section 10: the program's `bye` and `dismiss`, the
person closing the view and a restart (Section 10.7) end the view in the same way, and ⌃C goes to
the program (Section 11.3).

## 10. Lifecycle

### 10.1 States

A pane is idle, or offered (a token is outstanding), or opening (an open
accepted, files pending or the person being asked), or open (the view running). Closing a view is
instant: nothing is waited for (Section 10.2). A `hello` at any time gets its answer and a new token
without affecting a view that is opening or open; an `open` while one is opening or open is `busy`.
A `msg` of the program in any state but open is dropped, and so is what a page or a script says
before it runs or after it has closed (Section 9.3).

### 10.2 Closing

Whatever ends a view, the host:

1. tears the view down and stops serving its bundle. The view is not told and not waited for: it is
   stopped, and what it had in flight is lost with it;
2. if the program is still there and the cause was neither the program's own end nor a restart
   (Section 10.7), writes `closed` into its input (Sections 10.5, 10.6 and 10.8);
3. forgets the view's token: the one that opened it (Section 6.1), and no other.

A `hello` that arrives after the view is gone is answered at once (Section 10.1). It shows that a
program is reading the tty. The token it gets is not the view's, so step 3 does not forget it. And
the end of a view, whatever the cause, is not the end of the program (Section 4.8).

**The `re` of a `closed`.** A `closed` carries `re` when it answers something that is outstanding.
One that answers a `dismiss` or a `bye` has the id of that message. Any other `closed` that ends a
view that has not yet run (it is still opening: refused, its files wrong or late, the person's
refusal, a failure, the person closing it) answers the `open` and has that `open`'s id as `re`. One
that ends a view that is running (the person closing it, the page's `close`, a failure of the view)
answers nothing and has no `re`. A program library therefore takes a `closed` with `re` equal to its `open`
as the end of an opening view, and one without `re` as the end of the view that runs, and ignores a
`closed` whose `re` is another message's.

### 10.3 The program ends

A host learns that the program ended from either of two sources and acts on
whichever comes first:

- the program's `bye` message, `reason` `exit`, `signal` or `error`, carrying the
  `token` the view was opened with; a program library SHOULD send it on a normal exit and
  from its SIGINT and SIGTERM handlers; it is best effort. A host ignores a `bye` that has
  no `token`, or another token than the one that opened the view that is opening or open,
  and a `bye` that arrives when no view is: whoever can write the stream can send
  one, only the program that read its token can send this one (Section 14), and a program
  that opened no view has no `bye` to send, the host's own observation (below) covers it;
- the host's own observation where it has one: the tty's foreground process group changed, or the
  stream ended.

Either way the host closes the view as Section 10.2 says. For the host's own observation its step 2
does not apply, because the program is gone; for a `bye` the host believes, the answer below takes the
place of step 2.

**A mark in the stream is not an observation.** Shell integration reports that a command finished
in the stream itself (OSC 133 `D`), and whoever can write the stream can write that mark: a file
shown with `cat` and a line of a log can hold one, so can the program on another machine, which writes
the very stream the shell does (Section 14), and a view must not close because the text of a program
that is not the one the person started says so. The mark closes a view only against an observation of
the host's own, and a host that has none takes it for nothing. Where the tty is the host's own and
local, the observation is the foreground process group: the mark counts when the group is the
shell's again, and not while a command still holds the tty. Where the program runs on another
machine, which has no process group to look at, the host has no observation and the mark closes no
view: such a program ends its view with its `bye`, with the transport ending, or with the person
(below). A mark that fails the check, or has nothing to be checked against, is ignored, as a `bye`
without its token is, and is no error. A host MAY read a mark as a hint of what the person's next act
means (a host that closes the view on the person's interrupt once the mark has been seen), never as
the end of the view by itself. Every host MUST let the person close a view regardless (below).

A program that is killed with SIGKILL, or crashes, sends nothing, so a host that
has no observation would leave the view open for ever; every host MUST let the
person close a view regardless. After the program has ended the host does not
write frames (Section 4.8).

```frame fixtures/to-host/bye.frame
<ESC>_pencere;bye;id=6;{"token":"q7Vh2sB0xJm9kLw4TzN1cA","reason":"signal"}<ESC>\
```

**The answer to a `bye`.** A program that says `bye` is still reading, and the host cannot know
when the program has read the last frame the host wrote. A frame the host wrote before it learned
of the `bye` and the program did not read stays in the tty's queue (up to 1022 bytes on macOS,
Appendix B), and the program's exit leaves it to whatever reads the tty next: a shell, which
takes it for typed input. So the host answers a `bye` it believes with a `closed` whose `re` is
the `bye`'s id and whose `reason` is `program` (the shape of the answer to a `dismiss`, Section
10.8). It is the last thing the host writes for the view and the only frame it writes for a
program that has said it ended; every frame it wrote before comes ahead of it in the queue.

A program library that sent `bye` SHOULD therefore **read, and throw away, its input until that
`closed` comes**, for a time it chooses (500 ms is RECOMMENDED), then discard what is left of its
unread input (`tcflush` with `TCIFLUSH`), restore the terminal and exit. Reading up to the
`closed` empties the queue; the flush covers a host that never answers. A `closed` that has no `re`
ends the wait as well: if the person closed the view as the `bye` went out, the host has no view
left that the `bye` could end, ignores it (above), and answers nothing; the `closed` it wrote for the
person is the last frame, and the wait is over when it has been read. A host's answer that comes
after the program stopped reading is the one frame this document cannot keep from a shell, which
is why the wait is long enough to make that rare and short enough for a person not to see it.

```frame fixtures/to-program/closed-program.frame
<ESC>_pencere;closed;id=5,re=6;{"reason":"program"}<ESC>\
```

### 10.4 Interrupt

⌃C goes to the program, and so do ⌃\ and ⌃Z (Section 11.3). With `ISIG` on, the tty turns
the characters into SIGINT, SIGQUIT and SIGTSTP for the foreground process group. A program library that opened a view SHOULD
handle SIGINT by sending `bye` with reason `signal`, waiting for its answer and throwing away what
it has not read (Section 10.3), restoring the terminal (Section 4.9), leaving the alternate screen
(Section 6.5) and exiting. The host writes the character ahead of anything of the view's
that is waiting, and writes none of it afterwards (Section 4.8): the interrupt does not queue behind
the messages of a view that is saying a lot.

A program that goes on after the signal keeps its view on the screen but hears nothing more from
it: the host cannot tell what the program wrote before it took the signal from what it writes
after, so it does not start writing the view's words again. A program that wants its view
to talk to it again ends it (`dismiss`, Section 10.8) and opens a new one.

SIGTSTP (⌃Z) stops the program, and a stopped program cannot take the view's words or answer them.
A program library that has a view up SHOULD therefore handle SIGTSTP: it ends the view (`dismiss`,
or `bye` to a host that lists no `dismiss`, and waits for the answer as it does for SIGINT),
throws away what it has not read, gives the terminal back (the tty's modes, the alternate screen)
and stops. When it is continued it takes the terminal again, sends a new `hello` and opens its view
anew (Section 10.8). SIGQUIT is the program's as for any program: a program that does not handle it
ends, and the host learns of that as of any end (Section 10.3).

### 10.5 The person closes the view

A host MAY offer the person a way to close a view that the program has not ended
(a shortcut or a control of its own). It runs Section 10.2 with reason `user` and
tells the program with `closed` `reason` `user`. A program library ends its use
of the view then, which the call that opened it observes.

```frame fixtures/to-program/closed-user.frame
<ESC>_pencere;closed;id=5;{"reason":"user"}<ESC>\
```

### 10.6 The view asks to close

A page that wants to be closed sends `close` (Section 9.6); the host then runs Section 10.2 and tells
the program with `closed` `reason` `view`, after every message the page sent before the `close`
(Section 9.3). A kit view has no message of the host's own: a view that
wants the program to end sends it a `call`, and the program ends and Section 10.3 follows, or
`dismiss`es the view (Section 10.8).

### 10.7 Restart

Messages are not part of the screen. Nothing that restores a screen — a
reconnection of the stream behind the pane, the hand-over of a pane from one host
process to another — brings them back, and a host that comes up after such a
break knows of a running view only from its own record.

A host in that position MAY restart the view: it writes an unsolicited `welcome`
(no `re`, `restart` `true`, a new token, and in `views` every kind the host will open, with every version of it
the host speaks, in the host's own order, since no `hello` asks) into the pane's input. A program that has
a view open, or believes it has, treats it as a request to start again: it forgets
what it knew of its view, and sends `open` with the new token, which runs Sections 6 to 8 again with the bundle
served from the store and the view starting afresh: it asks its program again for what it shows, as at any first start, and for what it left its program (`pencere.kept`, Section 9.2), since the terminal kept nothing of the view. A program with no view open
ignores it. The restart `welcome` has a `host` as every `welcome` has, and it MAY be another host
than the one that answered the `hello`: the terminal was updated, or the pane was taken up by another
computer. The host of a program is the one of the last `welcome` it acted on, and a program that tells
its own code which terminal it is in tells it again when that changes (Section 5.2). A host SHOULD restart only for a pane where its own record says a view was
open, SHOULD apply the checks of Section 6.2, and gives up if no `open` arrives
in a time of its choosing.

```frame fixtures/to-program/welcome-restart.frame
<ESC>_pencere;welcome;id=2;{"version":1,"token":"Zk3mP8rD5uYb1Xe6HqS0vg","host":{"name":"pencere-test","version":"0.0.0"},"features":["dismiss"],"views":[{"kind":"web","versions":["0.1"]}],"restart":true}<ESC>\
```

A running view that the host restarts is torn down at once and without a `closed` (Section 10.2, step
2); the host offers the new token, and the program opens again with it. The session `restart` shows the
offer and what becomes of the token the view had, which is no more:

```frame fixtures/session/restart/06-out.frame
<ESC>_pencere;welcome;id=3;{"version":1,"token":"Zk3mP8rD5uYb1Xe6HqS0vg","host":{"name":"pencere-test","version":"0.0.0"},"features":["dismiss"],"views":[{"kind":"web","versions":["0.1"]}],"restart":true}<ESC>\
```

```frame fixtures/session/restart/07-in.frame
<ESC>_pencere;open;id=3;{"token":"q7Vh2sB0xJm9kLw4TzN1cA","view":"web","version":"0.1","bundle":{"entry":"index.html","files":[{"path":"index.html","sha256":"83b177a33228866c079d766c12c4b743f8ec7576ea9558264617992720d123ea","size":66,"type":"text/html"}]}}<ESC>\
```

```frame fixtures/session/restart/08-out.frame
<ESC>_pencere;closed;id=4,re=3;{"reason":"refused","code":"token"}<ESC>\
```

and of the `open` with the new token:

```frame fixtures/session/restart/09-in.frame
<ESC>_pencere;open;id=4;{"token":"Zk3mP8rD5uYb1Xe6HqS0vg","view":"web","version":"0.1","bundle":{"entry":"index.html","files":[{"path":"index.html","sha256":"83b177a33228866c079d766c12c4b743f8ec7576ea9558264617992720d123ea","size":66,"type":"text/html"}]}}<ESC>\
```

```frame fixtures/session/restart/10-out.frame
<ESC>_pencere;need;id=5,re=4;{"missing":[]}<ESC>\
```

### 10.8 The program closes its view

A program that is done with its view but not with the terminal — it has a text
interface to show for a while, or it is a tool whose author reloads the view as the
files change — sends `dismiss` and goes on running. A host that supports it lists
`dismiss` in the `features` of its `welcome` (Section 5.2), and a program sends
`dismiss` only to a host that did: any other host ignores a kind it does not know
(Section 4.5) and the view would stay. `dismiss` carries the token the view was opened
with, as `bye` does (Section 10.3):

```frame fixtures/to-host/dismiss.frame
<ESC>_pencere;dismiss;id=6;{"token":"q7Vh2sB0xJm9kLw4TzN1cA"}<ESC>\
```

A host believes it under the same rule as a `bye`: only with that token, and only while
a view is opening or open. A `dismiss` that has no token, another token, or arrives when
no view is opening or open is ignored (Section 14). Otherwise the host runs
Section 10.2 with reason `program` and writes `closed` with `reason` `program` and `re` the
id of the `dismiss`. A view that is still opening is given up.

```frame fixtures/to-program/closed-program.frame
<ESC>_pencere;closed;id=5,re=6;{"reason":"program"}<ESC>\
```

The pane is idle then, with the alternate screen as the program left it. A program that
wants a view again sends `hello` and,
with the token it gets, `open` (Sections 5 and 6) as for any first view, with the same
bundle or another. The host's store (Section 8.5) holds what it verified before, so
`need` lists only what is not there. A program SHOULD read the `closed` before it
sends `hello`, so that the `closed` of the view that ended is not taken for a word about the next.

A program that lends the terminal to another program for a while (a shell the person asked
for, an editor on a file) closes its view this way first. It writes what it has for the view
before the `dismiss`, the answer to the call that asked for the shell among it, since a `msg` it
writes after is dropped (Section 10.1). When the `closed` has come it gives the terminal back
as it does at its end (Sections 4.9 and 6.5), and the other program has it, the foreground of the
tty with it, as a shell gives it to a command. When that program ends, the program takes the
terminal again and asks for a view as above. Between the two the pane is idle, and what is typed
and written there is the other program's, as for any program; to the host it is the end of one
view and, later, the first open of another.

### 10.9 Something for the program to take

A program that runs for a terminal can be given something to open without being started again: an
address the person opened in the terminal, a file, a folder. The program says that it takes such
things, and which, in `takes` of its `open` (Section 6.3): a list of `url`, `file` and `folder`, the
words of `opens` of an app ([apps](apps.md) Section 4.7). A value written twice counts once and a host
ignores one it does not know. The program says it in each `open`, and a program that says nothing
takes nothing.

```frame fixtures/to-host/open-takes.frame
<ESC>_pencere;open;id=2;{"token":"q7Vh2sB0xJm9kLw4TzN1cA","view":"lua","version":"0.5","program":"browserpen","title":"Browser","takes":["url"],"bundle":{"entry":"view.lua","files":[{"path":"view.lua","sha256":"1232d8379de77e154ca533689af2e42629dd7574bda5a0a390799849f07607c3","size":10,"type":"text/x-lua"}]}}<ESC>\
```

A host that has something for the program of a view that runs, of a kind that program said it
takes, writes a `take`. Its payload is an object with one of:

- `url`: an address, as a link a view may ask to open is (Section 9.7);
- `file`: the absolute path of a file, as the program's machine writes it, and, OPTIONAL, `line` and
  `column`, whole numbers from 1 that name a place in it (a `column` only with a `line`);
- `folder`: the absolute path of a folder.

A path has at most 4096 bytes and no control character. A member of another name is ignored.

```frame fixtures/to-program/take-url.frame
<ESC>_pencere;take;id=3;{"url":"http://localhost:3000/"}<ESC>\
```

```frame fixtures/to-program/take-file.frame
<ESC>_pencere;take;id=4;{"file":"/home/alice/notes.txt","line":12,"column":3}<ESC>\
```

```frame fixtures/to-program/take-folder.frame
<ESC>_pencere;take;id=5;{"folder":"/home/alice/src"}<ESC>\
```

A host MUST NOT write a `take` while no view runs, of a kind the program of that view did not say it
takes, or that is not as above; a program ignores a `take` that is any of those (Section 4.5). It is
not answered: the host does not know what the program made of it, and the person sees that in the
program's view. What a host does for something the person gives where no program takes it (it
starts one, Section 4.7 of [apps](apps.md), or opens the address in the person's own browser) is its
own.

A view hears of it through the program, and at once. A program that said it takes anything serves a
topic of the reserved names (Section 9.2), `pencere.take`: a view subscribes to it, and each `take`
the program reads is pushed to every such subscription as its `value`, the object of the payload.
A `take` that comes while no view has subscribed is kept, up to eight of them, and pushed to the first
subscription: a page subscribes some moments after its program has read the `open` of its view, and
what the person gave in them is not lost. A subscription of a view whose program said it takes
nothing fails `not-found`, as one to any topic the program does not have. The libraries of this
repository do this for a program; one that writes the protocol itself tells its view in the same way
or in one of its own.

## 11. Terminal context

### 11.1 Host context

A page is told what the host knows of the person's machine, not the program's, in its `context`
(Section 9.5): the size of the pane (Section 7.2), the theme and the font, `locale` and `timeZone`,
which are the person's, and whether the person asked for less motion. The name and version of the
host (Section 5.2) are told to the program, not to the page: a page that wants them asks its program
with a `call`.

A kit view is told less, and by the kit's own interface: each time it is asked to draw, the size of
the pane (in points), the time and whether the person asked for less motion (`kit/wit/view.wit`,
`render`). It is **not** told the person's language or time zone, the font or the `mode` of the
theme, and it has no `context` message: it names a colour as a role of the theme, which the host
resolves in the theme the pane wears (Section 9.8), and the host draws its text in the terminal's
font. Where the two families have the same thing they have the same name: the roles of Section 11.2.

### 11.2 Theme

`mode` is `dark` when the pane's default background is darker than its default
foreground (by relative luminance), `light` otherwise. The host gives the view the roles of the
terminal's theme, as `#rrggbb` in sRGB:

| Role         | The terminal's                                                                                                                                                                                                                  |
| ------------ | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `background` | default background                                                                                                                                                                                                              |
| `foreground` | default foreground                                                                                                                                                                                                              |
| `dim`        | the dimmed foreground the terminal uses; made up as a third of the way from the foreground to the background                                                                                                                    |
| `accent`     | the accent colour; made up as `info`                                                                                                                                                                                            |
| `cursor`     | the cursor's colour; made up as `accent`                                                                                                                                                                                        |
| `border`     | the colour of rules and borders; made up as a fifth of the way from the background to the foreground                                                                                                                            |
| `success`    | the success colour; made up as `#3fb950`                                                                                                                                                                                        |
| `error`      | the error colour; made up as `#f85149`                                                                                                                                                                                          |
| `warning`    | the warning colour; made up as `#d29922`                                                                                                                                                                                        |
| `info`       | the information colour; made up as `#58a6ff`                                                                                                                                                                                    |
| `selection`  | the background of what the person selected; made up as a third of the way from the background to the accent                                                                                                                     |
| `ansi`       | the theme's sixteen palette colours, in the order black, red, green, yellow, blue, magenta, cyan, white, then the same eight bright (xterm's names, the order of the palette's numbers 0 to 15); made up as xterm's own palette |

A host sends all of them, whatever it knows of its theme: a role it does not have is made up as the table
says, a colour between two others rounded to the nearest value of each channel (halves away from
zero), and a palette is all sixteen or the made-up one. The made-up palette is `#000000`, `#cd0000`,
`#00cd00`, `#cdcd00`, `#0000ee`, `#cd00cd`, `#00cdcd`, `#e5e5e5`, `#7f7f7f`, `#ff0000`, `#00ff00`,
`#ffff00`, `#5c5cff`, `#ff00ff`, `#00ffff` and `#ffffff`. A page that wants the steps between them — a
surface a little lighter than the background — makes them itself. The roles are plain colours: a
terminal theme has one mode.

These are the roles of both families, under the same names: a kit view says `border`, `cursor`,
`selection` and the sixteen colours of `ansi` (by xterm's names) as a page reads them in its
`context`. The kit has three more, which are derived from the others and which a page makes for itself
(`raised`, `quiet`, `shadow`): [`kit/spec/colours.md`](../../kit/spec/colours.md#the-derived-tones-recommended) says how they are derived.

### 11.3 Keyboard

The keyboard divides three ways:

- **The host's own shortcuts stay with the host.** The host does not deliver them
  to the view, and it does not tell the view which they are.
- **The tty's signal characters go to the program:** INTR (⌃C), QUIT (⌃\) and SUSP (⌃Z), as the
  bytes the tty is set to take for them (0x03, 0x1C and 0x1A unless the program changed them),
  written ahead of anything the view has said (Sections 4.8 and 10.4). The kernel makes of them the
  signals the program has a handler for, whatever the view is showing.
- **Every other key is the view's,** ⌘F included.

## 12. Sandbox and network consent

The view runs on the person's machine, so what it can reach is the person's
business and not the program's.

### 12.1 Content security policy

The host builds the policy of a page from what the person allowed. Without any `access` in the
`open`, or when the person allows nothing, the policy is the restrictive one:

```
default-src 'none'; script-src 'self' 'unsafe-inline'; style-src 'self' 'unsafe-inline';
connect-src 'self'; img-src 'self' data:; font-src 'self'; media-src 'self' data:;
frame-src 'none'; object-src 'none'; base-uri 'self'; form-action 'none';
```

(one line), where `'self'` is the page's own origin (Section 8.6). The host MUST deliver the policy
as the `Content-Security-Policy` header of the response to every file it serves for the page, the
entry included: a `<meta>` element in the page is the page's own writing and does not stand for it.
`form-action` has no fallback in `default-src`, so it is written out: a form would otherwise submit
the page to any address. A page can always read its own
bundle, with `fetch` and `XMLHttpRequest` as well as with elements, whatever the person allowed;
that is why `connect-src` and `font-src` have `'self'`, and it reaches no network. What the person
allows of each list of the `access` is added to the directive it is for, and the policy is that one
with those origins and nothing else changed: `connect` to `connect-src`, `resources` to `script-src`,
`style-src`, `img-src`, `font-src` and `media-src`, `frames` to `frame-src` (in place of `'none'`) and
`base` to `base-uri` (in place of `'self'`). A page never gets a domain the person did not approve,
whatever it asked.

### 12.2 Network

By default a page reaches nothing outside its own bundle (Section 8.6) and the host's own bridge to its
program. Where the `access` of
the `open` names origins (any of `connect`, `resources`, `frames`, `base`) or asks for a
browser capability in `permissions`, the host MUST ask the person before the page can use them, MUST NOT
allow what the person did not approve, and tells the page what it allowed in the `access` of its
`context` (Section 9.5). A view of the other kinds has no `access` to ask about.

The question names the origins and the capabilities, says where the program runs (this machine, or the
host name of the other one) and names the program as it called itself. A host SHOULD say when an origin is a
loopback or private address and MAY refuse such names. An origin that is not of the form Section
6.3 gives is not allowed, and the page is not told why. How long an answer is remembered is the
host's policy; it SHOULD NOT carry from one program to another. A host SHOULD end an open that waits
for the answer for longer than a time of its choosing with `closed`, `reason` `error`, `code`
`timeout` (Section 8.4), as it does for files that do not arrive.

**What the engine opens beside the policy.** The policy of Section 12.1 governs what a page loads and
sends; a web engine also reaches the network in ways a policy does not name: a peer connection that
a script opens (WebRTC), which sends to addresses the page chooses, loopback and private ones
included, and accepts what comes back; the connections the engine opens ahead of a request, as a
hint or a speculation (preconnect, prefetch); and the lookups of names it makes ahead of one (DNS
prefetching). A host MUST close these channels for every page, **whatever the person allowed**:
allowing an origin allows requests to it, and none of them. It closes them in the engine, by the
engine's own setting wherever it has one, and not by a script that takes the interface from the page
(another frame of the page can give it back), and it delivers with every file it serves a header
that says the names are not to be looked up ahead (`X-DNS-Prefetch-Control: off`). A host that
cannot close one of them in its engine MUST NOT open a web view.

### 12.3 Files and navigation

The view has no access to files of its own (a kit view reaches only the files the person gives it, by
their handles, Section 8.9) and does not navigate to another document: after the load of its
entry, the host MUST cancel every top-level navigation of the web view to another document, whatever
starts it (a link the page follows, a change of `location`, a form, a script that opens a window). A
navigation that only changes the fragment (`#…`) of the same document is not one to another document
and is allowed, and the loading of a frame that the policy lets the page nest (Section 12.1) is not a
top-level navigation. `form-action 'none'` in the
policy (Section 12.1) says the same of forms to the web view itself. The `link` message of the
page is the only way out; what the host accepts and what it does with it is in Section 9.7. A view the
host draws itself has no document to leave, and its only ways out are what it asks to open, an address
held to the same rule (Section 9.8), and the person's own drag.

A kit view can say of an element what it **carries** (`carry`, a text or a path, an address, and the
names of files),
and the host starts the system's drag of it only when the person presses on the element and moves
the pointer, the host's act of the person's own and never the page's: a copy that goes by a hand
instead of a key, and the same class of act as the text it puts on the pasteboard. What is carried is one line of
at most 64 KiB with no line break, no control character, no separator of lines or paragraphs (U+2028,
U+2029), no byte order mark (U+FEFF) and no control of the direction of text (U+202A to U+202E, U+2066
to U+2069) (a
terminal that takes it as text cannot be made to run a line the person did not see, nor the person
to read other words than the ones it inserts); its address is one the host opens for a `link`
(Section 9.7) and no other; the host checks both again where it takes them from the view, and drops
what fails without telling the page. The host shows the person the text it will insert and not a
label the page chose, never reads a path (to the host it is text, quoted for the shell where a
terminal takes it as a dropped file would be), and a terminal pane takes only a carry of the host's
own, never text another application drops on it.

What a view says of the files an element carries is names, sizes and media types and never a path
(a path of the program's machine is words the host cannot know the meaning of: Section 8.9; the
one thing that carries a path is the program's own `lend`, Section 8.13, which the host hands on without reading it), at most
64, each name one line of at most 255 bytes by the rule above, and of a folder its name alone. An
application that takes files asks the host for each of them when the person lets the drag go on it,
and the host makes it a place to write to (Section 8.10), which is where the person let it go as the
Save panel's is where the person chose: the person's own act. For a folder the place is the folder
itself and what is in it is under it (Section 8.12): the host shows the person the name of the folder
and nothing of what is in it, and everything the program says is inside it is shut in that folder. A
program says where each entry goes by a path inside the folder, and the host reads it only to refuse
it: it is never a path of the host's own to read, never one that leaves the folder or goes through a
link, and the host writes nothing of it that the program did not send, nor anywhere a path of the
program can name: the parts the bytes of its files are written to are kept apart from the tree it
builds, and made without following a link. The host reads nothing of the view's or the program's to make it, it
writes the bytes the program sends and no others, and a file the view named stays where it was (a drag
out is a copy). What the Save panel lets the person see and correct, the host holds instead: the
name is one part of the view's words (Section 8.10: the part after the last `/` or `\`, the
characters of the rule above taken out, no dot or space at its start), and the host shows the person
the names it will write, not the page's label. The host never replaces a file that is where it writes
one, and the place it makes is the carrying view's alone: asked for after that view has ended, it
makes none and the application's promise fails. A terminal pane, and a carry that says no files, are as above; another
application is handed the files and never the words of a carry that says them.

A file moves between the person's machine and a program only by the person's own act: a drop, a paste,
a choice in an Open or a Save panel, a drag out of the view let go on another application. A view asks for a panel only in what it answers something the
person did (Section 9.8), and one panel is open at a time. The host reads and writes only the files of
the handles it made (and of a folder the person gave, the files the program names by a relative path inside it,
which the host finds without leaving the folder or following a link, Section 8.14), never a path that a view
or a program wrote, and on the program's machine only its own folder (Section 8.11); a handle is nothing once its view has ended. A **page** is given files the web platform's way (a drop, an `<input type="file">`), which is
the person's act too, and reaches their bytes in its own script, which may pass them on to its program
in its messages; the messages of Sections 8.8 to 8.10 are not a page's.

### 12.4 Origin, limits, indication

A page's origin is unique to it (Section 8.6); a view the host draws itself has none. A host SHOULD bound the
CPU and memory of a view and
SHOULD keep an indication outside the view's area that a view is shown and
where its program runs, because a view that covers the pane could imitate the
terminal.

### 12.5 Browsers of a kit view

A browser (Section 9.8) shows pages of the web, which the view did not write and the program may
not control, on the person's machine. The rules below are the host's, and none of them is the
view's to change.

**No question is asked.** The person who opened the program has accepted it, and what a browser
loads comes from the machine the program runs on, so the program reaches nothing it did not
reach before: the question of Section 12.2 (`access` and `permissions` of a view of the kind `web`) is
not asked of a browser of a kit view, and it has no `access`.

**The network is the program's.** Every request a browser makes, and every connection a page opens,
goes out by a route that reaches the machine the program runs on and from there, not from the person's
machine, so that `localhost` in a page is the program's `localhost`. A browser does not guess the
route: where the host has none that it has shown reaches the program's own loopback, the browser's
status says so (`no_route`) and it loads nothing. The engine's own channels are closed as Section 12.2
closes them for a web view (a peer connection, a connection opened ahead of a request, a lookup of a
name ahead of one) and so is every request of the engine's own that no page made (updates, the time,
components): none of it leaves by any route.

**Addresses.** A browser goes only to `http`, `https`, `about:blank` and `data:` addresses. The view's
ask to go to another is not given to it ([`kit/spec/browser.md`](../../kit/spec/browser.md)), and the host does not leave the
set where the page goes elsewhere of itself: a redirect, a link, a script that sets `location` or
opens a window. A `file:` address is the person's files, and the machine the program runs on may not
be the person's.

**Nothing opens of itself.** What a page does that leaves the browser's room is the person's to allow
and the host's to do: a link that opens a new window opens in the same browser unless the view said it
opens them itself, and then the host opens none; a file chosen for the page is chosen by the person in
a panel of the host's; a page's request for a permission (the camera, the microphone, the position,
notifications, the pasteboard) is refused, since the person was not asked of them. The host's tools for
looking into the page open, in a window of the host's, only when the view asks or the person does; the
view is given nothing of what they show.

**A certificate the browser does not trust** fails the load, and the view is told so with the reason
([`kit/spec/browser.md`](../../kit/spec/browser.md)). Only the view can ask to go on, and the host does it: the certificate is
accepted for that site for as long as the host runs, written nowhere and told to no other computer.
The host cannot tell whether the person pressed anything, so a view asks only on the person's action
(a button they press), never of itself, and a page that offers it names the site and the reason; the
host does not go on by itself.

**Downloads are asked.** A file a page offers is saved only after the person has been asked, naming
the file and its size, and then where the system puts the person's downloads and with the system's
mark of a file that came from the internet. A host does not save what a page sends without asking:
a browser that anything on the program's machine can make load a page would write the person's
files.

**What is kept.** What the sites of a browser keep (cookies, storage, the cache) is kept under a
key of three parts: the machine the program runs on, the name the program gave itself (Section 6.3),
and the profile's name that the view gave. A browser with no profile keeps nothing: it is gone
with the browser. What is kept under one key is not given to a browser of another, and is never
given to the program: nothing of it passes through the protocol of this document.

The **home** of a profile is the machine the program runs on, in a place of the host's own there
and not of the program's. Each computer that shows the program keeps a working copy of the profile
and brings its cookies and storage (not the cache, which stays where it is made) up to date with
the home as the page is used, by a way of the host's own that does not go through the program, so
that a person who shows the same program from two computers finds the same sessions in both.
A host holds a page's first address back until what the home keeps is in the profile: a computer
that has not shown the program before would otherwise show it signed out, and the page's own
sign-out would reach the home. The wait is short and bounded; a home that does not answer in it
is left to catch up while the browser works with the copy the computer has. A working copy that is empty deletes nothing at the home: what a computer lacks is not taken
for what the person deleted, and the copy takes from the home and gives it nothing.

The boundary is the machine, no finer: the sessions of two servers, and of two programs, do not
mix by mistake, and what the person's own browser keeps is not reachable; but a process on the
machine the program runs on that the host lets drive its panes reaches the browsers of that
machine's panes as it reaches their screens, and a program that says another program's name opens
that program's profile. The session a person signs in to in a browser is open to that machine, and
where the machine is the home a copy of it lies there, in the account the host connected as: a
process of that account can read the files. The working copy on a computer that shows the program is open the same way: a process of the person's account on that computer can read its files. A host lets the person choose, for each machine, to keep
no profiles there; the profiles of that machine then stay on the computer they were made on, and a
copy that was at the home is removed.

**The cage.** The engine runs a page in a sandbox of its own (a process with no more of the
system than the engine's own sandbox leaves it), apart from the host and from the engine's other
pages. A host whose engine cannot run its pages in one does not open a browser: its status is
`unsupported`.

## 13. Fallback

- **stdin or stdout is not a tty**, and the program is not a filter (below). The program is started
  by something that is not a terminal — a script, another program — and has no pane to show a view
  in: it sends no frame of this protocol, and goes on as a program with no view.
- **A tty, and no host.** Section 5.3. The program sends no further frame and
  continues as a program with no view: it offers its own text interface, or says
  what it needs and exits. It leaves the terminal as it found it.
- **A host, and no kind of view in common.** A `welcome` whose `views` is empty
  (Section 5.2). The program falls back at once, with no wait, and sends no `open`.
- **The host refused or ended the open.** `closed` before the view ran gets the same
  treatment.

_Non-normative._ The "own text interface" of the second case may be the program's own view drawn as
pictures in the terminal it was started in. That is not a view in the sense of this specification:
no frame is sent and no host takes part. The libraries of this repository's implementation do it
for the `lua` view a program carries (the page a host that draws `lua` views would draw), with the
program's handlers in the same process, in a terminal that speaks the Kitty graphics protocol; the
program's own text interface (its `fallback`) runs only where that cannot be done.

**A program in a pipeline.** A filter, a program whose stdin and stdout carry a
pipeline's data (`… | tool --select | mail`), speaks this protocol on its controlling
terminal (`/dev/tty`) and not on stdin and stdout: it puts that tty in the modes of
Section 4.9, takes the alternate screen and writes its frames there, reads the host's
replies there, and keeps stdin and stdout for the data. A program MUST decide this
explicitly, with an option or a flag of its own, and MUST NOT infer it from stdin and
stdout: a pipeline and a program started by another program look alike from inside,
both with pipes for stdin and stdout, and a program that took one for the other would
write frames into a terminal another program is using, whose host would answer into that
program's input. One with no controlling terminal, or whose terminal has no host, has no
view and goes on as the second case above says.

The host sees nothing different: the tty is the pane's, and so are its modes. Every
process of the pipeline shares that tty, so one that reads it while the view is open
(a command that asks for a password) can read the host's replies, the token among them.
Such a pipeline is the person's own to arrange.

## 14. Security considerations

**A stream anyone can write.** The program's output may contain frames the person
never intended: a file shown with `cat`, a web page's text, the output of a
program that is not the one the person started. Such a stream can send `hello`.
It cannot read the answer — the answer goes to the tty's input — so it cannot
present a token, and an `open` without one is refused. A program that can read
the pane's input (a process of the same user on the same tty) could take the token,
but it can equally read the keystrokes; this document does not defend against it.

**The answer is typed input.** Whatever reads the tty next receives the answer as
typed characters: the shell, `cat` waiting on stdin, an editor. Frames are one
printable-ASCII line (Section 4.2), so they contain no line terminator, no
signal character and no editing character, and cannot run a command or end a
program by themselves. A line editor may still interpret the characters it is
given, so text from a stale frame can appear at a prompt. The hardening in
Section 6.2 and the rule that a host writes nothing after the program ended (Section 4.8)
limit how often that happens.

**Replay and race.** A token is single use and one per pane; a replaced or spent token
is worthless. An open that fails because of a wrong token leaves the outstanding token
alone, so a hostile stream cannot use up the token of the program that is running.

**Ending a view.** `bye` needs no answer, so a stream anyone can write could send it; it
carries the token that opened the view, which that stream cannot read, and a `bye` without
it or with another is ignored (Section 10.3). `dismiss` carries the same token and is held
to the same rule (Section 10.8). The mark shell integration writes when a command finished (OSC 133
`D`) is as writable as a `bye` without its token, and a sign seen in the stream closes no view
by itself: only the host's own observation does (Section 10.3), and where it has none, the view ends
with the program's `bye`, with the transport or with the person. A stream that cannot open a view
cannot close the view of the program that is running either. The token is the view's identity while it
lives, not a secret that outlasts it: a host forgets it when the view has closed.

**Bundles.** A file is kept only under the digest it was verified to have, and only if
it was asked for, so a stream cannot fill the store with files nobody asked for or put a file
under a digest it does not match. Paths are a closed grammar and the host serves only
what the manifest lists, so the manifest cannot name a path outside the bundle. Limits
bound what a manifest can cost.

**The view.** A view is untrusted code from a program the person may not control. A page runs in
the sandbox of Section 12, without network unless the person allows it, without files,
without navigation, in an origin of its own; it reaches the host only through the bridge of
Section 9.4, whose messages the host reads by their names and nothing else. A view can still say anything
on its own surface; the host's indication (Section 12.4) is how the person tells the terminal from a view.

**Icons.** A program's icon is drawn in the terminal's chrome by the terminal's own image
decoder. A host fetches none, so an icon cannot reveal who opened a program; it takes only
images whose bytes it has checked and bounded; and it draws none in a question it asks in its
own name (Section 7.3).

**A view the host draws itself, and the messages.** The script is untrusted code from a program the
person may not control, and what it is given is the host's to decide (Section 9.8): the host runs
it in a sandbox that gives it nothing it was not handed, and bounds its memory and time
(Section 12.4). The messages between it and its program are a stream anyone can write to while the
view is open — the rule of the first paragraph applies, since a process that can write the pane's
output can send a `msg` — so a view treats what its program says as untrusted, and a program what
its view says. What the view says is never written to the program once the view is over. Its only way
out is what it asks the host to open, an address held to the rule of a page's `link` (Section 9.7) or a
path of the program's machine, and only the person's own act opens either without a question (Section
9.8). The words
a failed view's `closed` carries (`message`) are the view's own and are printed by the program, not
by the host: a program that prints them treats them as it treats any text from another party.

**A browser in a view.** A view that holds a browser can have the person's machine load any page of
the web, and the program, which may be on another machine, can ask it to: the harm is bounded by
Section 12.5. The pages come from the program's machine, not the person's, by a route the host has
shown reaches it; a `file:` address, and any other kind than the four of Section 12.5, is never given
to the engine; the engine runs a page in a cage and opens nothing of itself; what a page keeps is the
person's, kept apart from every other machine's and never given to the program; a page has no bridge
to the view or the program, and the view has no part of what is loaded. What the protocol cannot
stop is what the web does: a page the program asked for can show the person a form and take what is
typed in it, so a view that opens a browser is as trusted as a program that opens a web page for the
person.

**The proof of a route.** A host believes its own route reaches the program's loopback only when the
token it sent in a `probe` comes back from the port the program named (Section 4.10). It reads the
`probed` that answers its `probe`, once. A process that can write the program's output can name another
port, and one on the program's machine can connect first and take the one connection: the proof fails
in both, and the host has no route. Only a process that read the host's input learns the token, which
names one `probe` and is spent when the listener has accepted; this document does not defend against that
process (the first paragraph of this section).

**Resource use.** Frame, message and bundle limits (Sections 4.6, 8.2) bound what a
receiver buffers, and the limit on what waits for a program that does not read (Section 4.8) bounds
what a view can make the host keep; hosts SHOULD also limit how often one pane may ask (answers to
`hello`, `open`).

## 15. Conformance

A **host** conforms if it does everything this document asks of a host with MUST and
MUST NOT, in Sections 4 to 12; a **program library** conforms if it does everything it asks
of a program. SHOULD is for what an implementation has a reason to skip.

There are two levels. **Core** is Sections 4 to 9, 10 without 10.7 and 10.8, 11, 12 and 13. **Full**
adds restart (Section 10.7) and the program closing its view (Section 10.8). A host below Full does not
list `dismiss` in its `features`; a program below Full does not send a `dismiss` and ignores an
unsolicited `welcome`. Each kind of view is optional: a host offers in its `views` the kinds it shows,
the pages (`web`) among them or not, the views it draws itself (Section 9.8) among them or not, and a
program sends an `open` only of a kind, and at a version, that the host offered.

The fixtures of this repository are the conformance suite:

- every `decode` entry of `fixtures/manifest.json` is fed, as a stream in the entry's
  direction and split at every byte boundary, to a receiver, which delivers exactly the
  entry's messages and reports exactly its errors. A receiver that reads raw bytes (a program
  library) takes every entry. A receiver that is handed APC bodies by a terminal parser (a host)
  takes the entries whose scope is `body`, fed with the body of each frame in the file; the
  entries of scope `stream` exercise the framing such a parser has already done;
- every entry marked `canonical` is what a writer produces when asked to send the entry's
  messages;
- every `bridge` entry is fed to a host that shows pages, and it does what the entry's `outcome` says;
  a host that writes a `context` writes the entry of `host-to-page` byte for byte when it is
  configured as the entry's `config` says;
- every `session` entry is a conversation with a host configured as the entry's `config` says
  (its name and version, the tokens it issues in order, the digests its store already holds, the
  kinds it opens): the bytes the host emits after each `in` step, or after each `event` step
  (something on the terminal's side: the person closing the view, a wait running out, a restart, a
  page's message), are the next `out` step's file, or nothing when the step is `null`; an `out` step
  may also name the other actions the host takes (`acted`) and what it tells the view (`to-view`).

Two implementations that pass them agree on the wire.

## Appendix A. Payload types

Members are written in the order shown (Section 4.5), except that `supported` of a
`Welcome`, when it is present, is written before `host` (§5.2 and the fixtures show it
so). Unknown members are ignored.

```ts
// An entry of `views` in a Hello and in a Welcome (Sections 5.1, 5.2).
interface ViewOffer {
  kind: string; // a name of Section 5.5
  versions: string[]; // "major.minor" (Section 5.5), in the order of whoever wrote the list
}

interface Hello {
  versions: number[]; // protocol versions: positive integers
  views: ViewOffer[]; // the kinds the program can show, in its order of preference; not empty
}

interface Welcome {
  version?: number; // present with token, absent with supported
  token?: string;
  host: { name: string; version: string }; // the terminal's own product and version text (Section 5.2)
  features?: string[]; // "dismiss" (Section 10.8), "stage" (Section 8.11), "probe" (Section 4.10), "folder-write" (Section 8.12), "here" (Section 4.11), "lend" (Section 8.13), "folder-read" (Section 8.14)
  stage?: { dir: string; token: string }; // with "stage" in features: the host's folder and what its marker file holds (Section 8.11)
  here?: { token: string }; // with "here" in features: 32 lowercase hex digits, new for every welcome (Section 4.11)
  views?: ViewOffer[]; // with token (always present then): the program's list cut down to what the host opens, in the program's order; may be empty (Section 5.2)
  opens?: ViewOffer[]; // the kinds of the program's list that the host opens at none of its versions, with the versions it does open (Section 5.2); left out when none
  restart?: boolean; // true on an unsolicited welcome
  supported?: number[]; // present when no protocol version is shared
}

interface Open {
  token: string;
  view: string; // one of the welcome's kinds (Section 6.3)
  version: string; // one of the welcome's versions of that kind
  program?: string; // what the program calls itself (Sections 6.3, 7.3)
  title?: string; // what the program calls the view
  icons?: Icon[]; // (Section 7.3)
  takes?: ("url" | "file" | "folder")[]; // what the program takes while it runs; left out when none (Section 10.9)
  access?: Access; // "web" only (Section 12.2)
  bundle: Bundle; // the entry has the media type of the kind (Section 6.3)
}

interface Take {
  // Exactly one of url, file and folder (Section 10.9).
  url?: string; // an address a view may ask to open (Section 9.7)
  file?: string; // the absolute path of a file, at most 4096 bytes
  line?: number; // with file: a position in it, from 1
  column?: number; // with line: from 1
  folder?: string; // the absolute path of a folder, at most 4096 bytes
}

interface Icon {
  src: string; // a data: URI with base64 data
  mimeType?: string;
  sizes?: string[]; // "48x48"
  theme?: "light" | "dark";
}

interface Access {
  connect?: string[]; // origins: scheme://host[:port] with http, https, ws or wss
  resources?: string[];
  frames?: string[];
  base?: string[];
  permissions?: ("camera" | "microphone" | "geolocation" | "clipboardWrite")[];
}

interface Bundle {
  entry: string;
  files: { path: string; sha256: string; size: number; type: string }[];
}

interface Need {
  missing: string[]; // sha256 digests
  refused?: { sha256: string; code: string }[]; // an attach's only (Section 8.8); left out when empty
}

interface Attach {
  files: { sha256: string; size: number }[]; // Section 8.8
}

interface Detach {
  files: string[]; // sha256 digests the program attached
}

interface Read {
  handle: string; // 32 lowercase hex digits (Section 8.9)
  offset: number; // 0 to 2^53 - 1
  length: number; // 1 to 1048576
}

interface Wrote {
  code?: string; // absent when the file was written (Section 8.10)
}

interface Stage {
  handle: string; // 32 lowercase hex digits (Section 8.9)
  offset: number; // 0 to 2^53 - 1: where in the file the bytes start (Section 8.11)
}

interface Fetch {
  handle: string; // 32 lowercase hex digits (Section 8.10)
  size: number; // the length of the whole file
  offset: number; // where in the file the bytes sent start
}

interface Unstage {
  id: number; // the id of the stage or the fetch taken back (Section 8.11)
}

interface Make {
  handle: string; // 32 lowercase hex digits: the place of a folder (Section 8.12)
  path: string; // parts joined with "/", at most 1024 bytes: where in the folder
  kind: "file" | "folder" | "link";
  target?: string; // with a link: what it points at, 1 to 4096 bytes
}

// A made has one of handle (for a file), code, or neither (Section 8.12).
interface Made {
  handle?: string; // 32 lowercase hex digits: the place of the file's bytes
  code?: string; // why nothing was made
}

interface Finish {
  handle: string; // 32 lowercase hex digits: the place of a folder, or of a file of one (Section 8.12)
  cancel?: boolean; // true: give it up
  left?: Left[]; // at most 1000: what of the folder the program could not send (Section 8.12)
}

interface Left {
  path: string; // parts joined with "/": where in the folder (Sections 8.12, 8.14)
  reason: string; // one word: "unreadable", "special", "name", or a code
}

interface Finished {
  code?: string; // absent when the folder has its name (Section 8.12)
}

interface List {
  handle: string; // 32 lowercase hex digits: a folder the person gave (Section 8.14)
}

// A listed has one of entries and code (Section 8.14).
interface Listed {
  entries?: Entry[]; // at most 512 KiB of payload
  end?: boolean; // true: the last page
  left?: Left[]; // at most 1000, with the last page: what did not come
  code?: string; // why there is no page: "handle", "busy", "gone", "io"
}

interface Entry {
  path: string; // parts joined with "/", at most 1024 bytes
  kind: "file" | "folder" | "link";
  size?: number; // of a file, where the host knows it
  target?: string; // of a link: what it points at, 1 to 4096 bytes
}

interface OpenFile {
  handle: string; // 32 lowercase hex digits: the folder
  path: string; // parts joined with "/", at most 1024 bytes: the file inside it
}

// An opened-file has one of handle and code (Section 8.14).
interface OpenedFile {
  handle?: string; // 32 lowercase hex digits: read the file by it (Section 8.9)
  size?: number; // its length, where the host knows it
  code?: string; // why it is not open: "handle", "path", "link", "kind", "gone", "busy", "io"
}

interface Forget {
  handle: string; // 32 lowercase hex digits: a folder or a file the person gave, or a file opened of a folder
}

interface Probe {
  token: string; // 32 lowercase hex digits: what the listener writes to its one connection (Section 4.10)
  ttl: number; // 1 to 30: the seconds the listener stays up
}

interface Here {
  seen: string[]; // at most 64 tokens, each 32 lowercase hex digits: the pipes of other programs found open (Section 4.11)
  stage: boolean; // the proof of Section 8.11 held for the welcome's stage
}

interface Lend {
  handle: string; // 32 lowercase hex digits: the handle the host asked a path of (Section 8.13)
  path: string; // absolute, at most 4095 bytes, no control character
  mark: string; // 1 to 128 printable ASCII characters, read only by the program
}

// A lent has a code only when the host took no path: "invalid" or "handle" (Section 8.13).
interface Lent {
  code?: string;
}

// A probed has one of port and code (Section 4.10).
interface Probed {
  port?: number; // 1 to 65535: the port of the listener on 127.0.0.1
  code?: string; // why not
}

// A staged has one of pipe, sent and code; a fetched, one of pipe, saved and code (Section 8.11).
interface Staged {
  pipe?: string; // 32 lowercase hex digits: the name of the pipe in the host's folder
  sent?: number; // the file went through the pipe and ended at this offset
  code?: string; // why not
}

interface Fetched {
  pipe?: string;
  saved?: number; // the file is saved, and this long
  code?: string;
  at?: number; // with code "route": the length of the file the host holds
}

interface Closed {
  reason: "refused" | "error" | "user" | "view" | "program";
  code?: string;
  message?: string; // for people; never parsed. A failed view says why (Section 9.8)
}

interface Bye {
  token: string; // the token the view was opened with (Section 10.3)
  reason?: "exit" | "signal" | "error";
}

interface Dismiss {
  token: string; // the token the view was opened with (Section 10.8)
}
```

The payload of a `msg` is one of the six messages (Section 9.2):

```ts
type ViewMessage =
  | { call: { id: number; method: string; params?: unknown } }
  | {
      response:
        { id: number; result: unknown } | { id: number; error: { code: string; message?: string } };
    }
  | { subscribe: { id: number; topic: string; params?: unknown } }
  | { push: { id: number; value: unknown } }
  | { cancel: { id: number } }
  | { progress: { id: number; done: number; total?: number; note?: string } };
```

The messages of the bridge of a page that are the host's own (Sections 9.4 to 9.7), which are not
carried in a frame:

```ts
interface Context {
  mode: "dark" | "light";
  colors: {
    background: string; // "#rrggbb"
    foreground: string;
    dim: string;
    accent: string;
    cursor: string;
    border: string;
    success: string;
    error: string;
    warning: string;
    info: string;
    selection: string; // the background of what the person selected (Section 11.2)
    ansi: string[]; // the palette's sixteen colours, as "#rrggbb", in the order of Section 11.2
  };
  font?: string; // a CSS font-family list
  size: { width: number; height: number }; // CSS pixels
  locale?: string; // BCP 47
  timeZone?: string; // IANA
  reduceMotion: boolean;
  access?: Access; // what the person allowed
}

type HostToPage = { context: Context };
type PageToHost =
  | { context: {} } // asks for the context again
  | { close: {} }
  | { link: { url: string } };
```

Codes of `Need.refused`: `limit`, `view`, `size`, `digest` (Section 8.8). Codes of the `e` of a `data`:
`handle`, `range`, `busy`, `gone`, `io` (Section 8.9). Codes of `Wrote`: `handle`, `order`, `size`,
`space`, `io` (Section 8.10). Codes of `Staged` and `Fetched`: `handle`, `busy`, `gone`, `size`, `space`,
`route`, `io`, `cancelled` (Section 8.11). Codes of `Probed`: `busy`, `io`, `invalid` (Section 4.10).

Codes of `Closed`: for `refused`, those of Section 6.4; for `error`, `bundle` (Section 8.4), `view`
(Section 9.8) and `timeout` (Sections 8.4 and 12.2). A receiver treats a code it does not know as the
plain reason. (The codes of the `error` of a `response`, Section 9.2, are another thing.)

## Appendix B. The tty's input queue

The host's frames reach the program through the input queue of the pane's tty. What that
queue does with them decides Sections 4.6, 4.8 and 4.9. These are the facts, with where each
comes from. Sources were read as fetched on 2026-10-21: the apple-oss-distributions/xnu
repository at `main` and the torvalds/linux repository at `master`; the machine measured is
macOS 26.4.1 on a kernel built from xnu-12377.101.15.

**1. macOS, non-canonical mode.** The pty master's write stops at `TTYHOG - 2`
bytes outstanding (`bsd/kern/tty_dev.c`, `ptcwrite`; `TTYHOG` is 1024 in `bsd/sys/tty.h`): the
call blocks, or with `O_NONBLOCK` takes fewer bytes or fails with `EWOULDBLOCK`. That is flow
control, not loss. Measured: with the slave in raw mode and unread, the master accepts 1022
bytes, whether written one byte at a time or in 4096-byte writes, and a single write of 1023 to
8192 bytes is accepted for 1022. From it: a host writes without blocking and keeps the rest
(Section 4.8).

**2. macOS, canonical mode.** `ttyinput` discards a character when `MAX_INPUT` bytes
are queued (`bsd/kern/tty.c`; `MAX_INPUT` is 1024 in `bsd/sys/syslimits.h`) and the line is
delivered to a reader only when a terminator arrives. Measured, slave canonical and unread, then
a line terminator written: lines of 255, 511 and 1023 bytes were delivered with their
terminator (256, 512 and 1024 bytes); lines of 2047, 4095 and 8191 bytes delivered nothing, though
the master accepted every byte. A reply that arrives while the slave is canonical — a program
that did not set the modes, or one that exited with a shell reading — vanishes above the limit and
is never delivered without a terminator, which a frame does not have. From it: the modes of
Section 4.9, and a small frame limit in this direction.

**3. Linux.** The line discipline's read buffer is `N_TTY_BUF_SIZE` = 4096 and the room left for
input is that minus the bytes outstanding minus one (`drivers/tty/n_tty.c`, `n_tty_receive_buf_common`);
what does not fit waits in the pty's flip buffers, limited to `TTYB_DEFAULT_MEM_LIMIT` = 640 KiB
(`drivers/tty/tty_buffer.c`; `pty_write_room` in `drivers/tty/pty.c`). In canonical mode with no line
pending, characters are let through without limit "so that erase characters will be handled" and the
excess is lost (`n_tty.c`). Not measured here; this is from the source.

**4. Signal characters flush.** With `ISIG` on, a signal character (ETX, FS, SUB) flushes the tty's
queues unless `NOFLSH` is set (`n_tty.c`, `isig`; `bsd/kern/tty.c`, `ttyinput`). Frames in
flight when the person presses ⌃C are lost, which Section 4.7 expects.

**The POSIX floor.** `_POSIX_MAX_INPUT` and `_POSIX_MAX_CANON` are 255, the least a system must
provide, and Linux still advertises `MAX_INPUT` as 255 (`include/uapi/linux/limits.h`) although the
queue it operates is 4095. This document does not bind to 255: on the systems examined the queue is
four times that or more, and a frame limit of 255 would leave about 230 payload bytes for no gain on
any system measured. A sender may send smaller frames (Section 4.6), so an implementation for a
system with a smaller queue lowers its own frame size without leaving the protocol; its receivers
still accept up to the limit.

**Derivation of 511.** The binding limit is the smallest operating one: macOS discards at 1024
queued bytes in canonical mode and accepts 1022 in non-canonical mode. Two frames of 511 bytes are
1022 bytes, exactly what the master accepts in non-canonical mode, and with a line terminator they
are 1023, below the 1024 at which canonical mode discards. So in the smallest queue examined two
whole frames are never refused or discarded for size, and a single frame can never be larger than
the queue.

## Appendix C. An example exchange

A program starts in a terminal that supports this document. It shows a web page. The host's store holds
`index.html` and `style.css` of the program's bundle already, and lacks `app.js`. Frames are as in the
fixtures; ids number each side's messages, and the exchange is shortened, so the numbers of the
messages left out are skipped.

1. The program puts the tty in non-canonical mode, writes `hello` and the fence:

```frame fixtures/to-host/hello-fence.frame
<ESC>_pencere;hello;id=1;{"versions":[1],"views":[{"kind":"web","versions":["0.1"]}]}<ESC>\
<ESC>[c
```

2. The host answers before it answers `CSI c`:

```frame fixtures/to-program/welcome.frame
<ESC>_pencere;welcome;id=1,re=1;{"version":1,"token":"q7Vh2sB0xJm9kLw4TzN1cA","host":{"name":"pencere-test","version":"0.0.0"},"features":["dismiss"],"views":[{"kind":"web","versions":["0.1"]}]}<ESC>\
```

3. The program switches to the alternate screen and opens its view with the token, the kind and its
   version, its names, what the page asks to reach, and the manifest:

```frame fixtures/to-host/open-web.frame
<ESC>_pencere;open;id=2;{"token":"q7Vh2sB0xJm9kLw4TzN1cA","view":"web","version":"0.1","program":"containers","title":"Containers","access":{"connect":["https://api.example.com"],"permissions":["clipboardWrite"]},"bundle":{"entry":"index.html","files":[{"path":"index.html","sha256":"aeba6c19a632d2153a9e336a88b385d438c474a996d5be1408f6cd2ca6898e54","size":132,"type":"text/html"},{"path":"app.js","sha256":"bcc81d22a717681517bc99bbad72438377e02c19583fae67522475fd8b3ca62c","size":67,"type":"text/javascript"},{"path":"style.css","sha256":"72735d03f2b7e5a9ddb8ebe1c5fde2da88aa74292ba7ac608490a94f0ebbac0e","size":61,"type":"text/css"}]}}<ESC>\
```

4. The host names what it lacks:

```frame fixtures/to-program/need.frame
<ESC>_pencere;need;id=2,re=2;{"missing":["bcc81d22a717681517bc99bbad72438377e02c19583fae67522475fd8b3ca62c"]}<ESC>\
```

5. The program sends `app.js`:

```frame fixtures/to-host/file-chunked.frame
<ESC>_pencere;file;id=3,more=1,d=bcc81d22a717681517bc99bbad72438377e02c19583fae67522475fd8b3ca62c;ZG9jdW1lbnQuZ2V0RWxlbWVudEJ5SWQoImFwcCIpLnRleHRDb250ZW50ID0g<ESC>\
<ESC>_pencere;file;id=3,seq=1;ImhlbGxvIGZyb20gcGVuY2VyZSI7Cg==<ESC>\
```

6. With the file here, the host asks the person about the origin and the capability the page asked for.
   It starts the page, and when the page has loaded sends it the terminal's context, with the
   origin the person allowed:

```message fixtures/bridge/context.json
{"context":{"mode":"dark","colors":{"background":"#0d1117","foreground":"#c9d1d9","dim":"#8b949e","accent":"#58a6ff","cursor":"#79c0ff","border":"#30363d","success":"#3fb950","error":"#f85149","warning":"#d29922","info":"#58a6ff","selection":"#1f3d5c","ansi":["#484f58","#ff7b72","#3fb950","#d29922","#58a6ff","#bc8cff","#39c5cf","#b1bac4","#6e7681","#ffa198","#56d364","#e3b341","#79c0ff","#d2a8ff","#56d4dd","#f0f6fc"]},"font":"Menlo, monospace","size":{"width":800,"height":600},"locale":"en-US","timeZone":"Europe/Istanbul","reduceMotion":false,"access":{"connect":["https://api.example.com"]}}}
```

7. The page calls the program; the host passes the call on as a `msg`, unread:

```frame fixtures/to-program/msg-call.frame
<ESC>_pencere;msg;id=3;{"call":{"id":1,"method":"list","params":{"all":true}}}<ESC>\
```

8. The program answers; the host passes the answer to the page:

```frame fixtures/to-host/msg-response.frame
<ESC>_pencere;msg;id=4;{"response":{"id":1,"result":{"containers":[{"id":"c1","name":"web","state":"running"}]}}}<ESC>\
```

9. When the person presses ⌃C the program writes `bye`, waits for the host's `closed`, restores the
   terminal and leaves the alternate screen; the host tears the page down:

```frame fixtures/to-host/bye.frame
<ESC>_pencere;bye;id=6;{"token":"q7Vh2sB0xJm9kLw4TzN1cA","reason":"signal"}<ESC>\
```

```frame fixtures/to-program/closed-program.frame
<ESC>_pencere;closed;id=5,re=6;{"reason":"program"}<ESC>\
```

## Appendix D. References

Normative:

- BCP 14: RFC 2119 and RFC 8174.
- RFC 4648, base64 and base64url. RFC 5234, ABNF. RFC 8259, JSON. RFC 2397, the `data:` URL
  scheme.

Informative:

- ECMA-48, Control Functions for Coded Character Sets: APC, ST, CSI.
- The kitty graphics protocol, whose APC framing, `m=` chunking and 4096-byte payload chunks this
  protocol follows in spirit: <https://sw.kovidgoyal.net/kitty/graphics-protocol/>
- The 2 second bound of Section 5.3 is the one the terminal mode of gpuix uses for its
  kitty-graphics probe and `CSI c` fence (`packages/gpui-terminal/src/kitty.rs`,
  `PROBE_TIMEOUT` and `FENCE_TIMEOUT`).
- Kernel sources of Appendix B: `bsd/kern/tty_dev.c`, `bsd/kern/tty.c`, `bsd/sys/tty.h` and
  `bsd/sys/syslimits.h` in <https://github.com/apple-oss-distributions/xnu>; `drivers/tty/n_tty.c`,
  `drivers/tty/pty.c`, `drivers/tty/tty_buffer.c` and `include/uapi/linux/limits.h` in
  <https://github.com/torvalds/linux>.
