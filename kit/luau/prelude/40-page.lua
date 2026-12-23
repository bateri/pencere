-- The page API, part 7: the page itself and its program.
--
-- A script returns the page, a table of the functions the application calls:
--
--   render(size, now, reduce_motion) -> element[, animating[, wake_at]]
--       The page for a viewport `size` ({ w =, h = } points) at time `now` (seconds on the
--       application's clock). `reduce_motion` is the person's setting. `animating` true asks
--       for the next frame at once; a page at rest costs no frames. `wake_at`, a time on the
--       same clock (`now + 5`: in five seconds), asks a page at rest to be rendered again once
--       then, if nothing does before: what a page needs to show that what it waits for has not
--       come (a reading that stopped).
--   settle() -> boolean            (optional)
--       The page was laid out: bring what depends on the layout back within it. True when
--       something changed and the page should be rendered again. (A timer set here is asked for
--       by the kit, which has the page rendered again for it.)
--   handle(event) -> frame         (optional)
--       The person did something. `event` is { type = "move" | "leave" | "press" | "release" |
--       "extra_press" | "extra_release" | "wheel" | "magnify" | "smart_magnify" | "rotate" |
--       "swipe" | "pressure" | "scrolled" | "key" | "key_up" | "mods" | "text" | "focus" | "menu" |
--       "command" | "files" | "files_over" | "files_left" | "link_dropped" | "carried" | "saving" | "delivering" | "lending" |
--       "terminal_look",
--       ... } in the page's points: move/press/release/wheel/files/link_dropped have x and y (press and
--       release a button, "left", "right" or "middle"; press its `count`, 2 for the second of a
--       double click; move, press, release, wheel, key, key_up and mods have mods = { shift =,
--       control =, alt =, command = }; wheel dx and dy, the points the content would move left and
--       up by, for a wheel no box the host scrolls took, its `phase` ("wheel": a wheel that turns
--       in steps, or "begin", "move", "end", "coast": the part of a trackpad's gesture) and
--       `precise` (a trackpad's points, not a wheel's steps); a button beyond the third is never a
--       "press": it is "extra_press" or "extra_release", with x, y, `button` (4 is the first
--       of them, a mouse's "back", 5 "forward") and mods; magnify (a pinch, no box that zooms
--       took) has x, y, `by` (the content is to be `1 + by` times as large as at the gesture's
--       last event), `phase` ("begin", "move", "end") and mods; smart_magnify (a double tap with two
--       fingers) has x and y; rotate x, y, `degrees` (since the gesture's last event, counter-
--       clockwise positive), `phase` and mods; swipe (three fingers, one step) `dx` and `dy`
--       (-1, 0 or 1); pressure (the force of a press) x, y, `stage` (0, 1 or 2) and `pressure`
--       (0 to 1); scrolled the `boxes` the host scrolled or zoomed, each
--       { id =, x =, y =, zoom = }, for a page that builds only what is in view; carried the `id`
--       of the element whose `:carry` the system dragged out of the view and `done`, whether it
--       was let go where something took it: its `Ui`s have let go of what they held), key and
--       key_up have `key` ("up", "down", "left", "right", "page_up", "page_down", "home", "end",
--       "enter", "escape", "tab", "backspace", "delete", "f1" to "f20", or the character the key
--       typed: with every modifier held for a press with neither command nor control, which is text,
--       and with shift only for one that has either, which is a command), and for a character key
--       `base`, the one it types alone; text
--       has the `field` (its name) and the `text` it holds, focus the `field` the person clicked
--       into (nil: the keyboard is the page's again), menu has the `index` (from 1) picked of
--       the menu shown and the `entry` of it, the table the page wrote for that line (the menu
--       shown is not always the one the page asked for last: the application shows one at a time
--       and does not show one asked for while another is up; a pick of a menu that is no longer
--       known is not told), command the `id` of the command asked for (its keys are
--       not told as a key). "files": the person gave the page files — `source` "drop" (on the
--       page, at x and y), "paste" (at the caret), "pick" (in the Open panel the page asked for;
--       none when the person turned it away) or "pane" (from another pane of the application: a drag
--       or a paste of what a page of its own copied; `move` says whether they are to be moved) — and
--       `files` lists them, each { handle =, name =,
--       size =, type =, path =, mark =, token =, kind = "file" | "folder" } (`mark` and `token` only
--       of a file another pane lent, with its `path`: the page passes the three on to its program,
--       which asks `files.is_lent`): the page draws one as
--       `pencere.image("file:" .. handle)` and passes the handle on to its program, which reads
--       the file by it; a folder has one only where the host reads folders (its program receives the
--       folder by it); `path` only where the host knows the program reads
--       the same files as the person, and `paths` the paths there are. The name is the person's
--       and the type the host's guess: words, never a path. "files_over" (x, y and the `count` of
--       files dragged over the page from outside it) and "files_left" (they went without being
--       dropped) are for showing where they would go. "link_dropped": the person dropped an address
--       on the page (x, y and its `url`, an http or https link); the page opens it or ignores it.
--       "saving": the person chose a place in the Save panel the page asked for, its `handle` (passed on to the program, which writes the
--       file by it) and the `name` given; neither when the person turned the panel away.
--       "delivering": an application the person let a drag out of the view go on (Finder, Mail) asks
--       for one of the `files` the element named `carry` said it carries (`:carry({ files = ... })`),
--       the `index`th (from 1), after "carried" and for each in any order: the `handle` of a place
--       the host made to write it to (passed on to the program, which writes the file by it as it
--       does for "saving") and the `name` the host gives the file (the page's, cut to one part of a
--       path); neither where that file will not be written (the person gave it up, or the host could
--       not make a place), which the page tells its program, which is writing it. `entry` is what
--       the drag carried at that place, as the page said it when the drag began (`{ name =, size =,
--       type =, folder = }`; a folder is `folder = true` with size 0 and no type): the application
--       asks by number, and a page whose list has moved since says the file it means by `entry`,
--       not by the number (`pencere.has("element.carry_folders")`). `drag` is which drag of the
--       element it is, the host's count (the page keeps what it carried by it, not by the element),
--       and `pane` is true where the asker is a pane of this application, which shows the transfer
--       itself. "lending": a pane of the application asks where the `index`th (from 1) of the files
--       the element `carry` carried (with `lends = true`) is, on this program's machine: `entry`,
--       `drag` as for "delivering", and `handle`, which the page passes on to its program
--       (`files.lend(handle, path)`).
--       A browser (`pencere.browser`) tells "browser", the `browser` and all of what it is, at each
--       change: the `url` it is at and the `title` of its page, whether it is `loading`, whether there
--       is a page to go `back` or `forward` to, its `status` ("ready", "starting", "crashed",
--       "no_route" or "unsupported"; a set that is open, and a word a page does not know is a browser
--       that is not ready), a `message` (a sentence for the person, in every status but "ready") and,
--       for a load that failed, the `error` ({ url =, code =, message = }) until the next load begins,
--       `found` ({ count =, current = } while a search is on, `current` from 1 or nil for none, else
--       nil) and its `zoom` (1 is the page's size);
--       "browser_refused", the `browser` and the `reason` ("scheme": an address a browser does not
--       go to; "address": one it is not given; "ask": one the kit does not know; "pattern": a find
--       that is not a search's, longer than 1024 bytes or with a control character) it did not do
--       what the page asked; and, for a browser whose `windows` is "page", "browser_window", the
--       `browser`, the `url` a link opens and `background` (the person asked for it behind this page).
--       An editor (`pencere.editor`) tells: "editor_ready", the `editor` and its `version`, once the
--       host has made it (its text is posted: a page loads a document into it then); move, press
--       and release over it have a `place` ({ editor =, at =, inside = (the place was in a selection, or at a caret, before a press moved the caret), version = }, the place of its document under the
--       pointer); "edit" has the `editor`, the `version` it came to, its `origin` ("person",
--       "compose", "page", "undo", "redo", "load"), the `tag` of a change the page asked with one,
--       and its `changes` ({ { from =, to =, insert = }, ... }, in the places of the version
--       before, in order); "selection" the `editor`, the `version`, its `ranges`
--       ({ { anchor =, head = }, ... }), which is `main` (from 1) and whether an input method is
--       `composing`; "viewport" the `editor` and the `first` and `last` of its lines in view;
--       "editor_refused" the `editor` and the `reason` ("stale-version", "out-of-document", "mid-character", …) it
--       did not do what the page asked; "found", while it searches (after every "find" asked
--       for, and whenever these change; a `count` of 0 when the search stops), the `editor`, the
--       `version` searched, the `count` of matches (at most 10 000), which of them the main
--       selection is exactly on, `current` (from 1, as a find widget shows it; nil for none), and
--       `more` (the search stopped before the end: there may be more); "gutter", in a column of its
--       gutter that hears the pointer, the `editor`, the `column`, the `line` (from 1), the `kind`
--       ("press", "enter", "leave"), the `button`, `count` and modifiers of a press, the `marker`
--       under the pointer (`{ id =, layer =, from =, to = }`; nil where the cell is empty: the page
--       may put one there) and the `cell` ({ x =, y =, w =, h = }, the page's points); "hover", in an
--       editor with `events = { "hover" }`, when the pointer has rested `hover.delay` (0.3) seconds
--       over a word (`kind = "dwell"`: the `editor`, the place `at` under it, the word's `from`
--       and `to`, its `line`, the `hits` ({ { layer =, id =, from =, to = }, ... }: the styles with
--       an `id` that hold `at`), the `word`'s box ({ x =, y =, w =, h = }, the page's points),
--       the modifiers held and the `version` the places are of) and when it goes from a word it was
--       told of (`kind = "leave"`, at once, the same fields; over a widget with a name `over` is "widget" and
--       `id` its, or its part's); "target", in an editor with `events = {
--       "target" }`, the `editor`, `kind` ("enter", "leave": the pointer came to a word with the
--       modifiers of a press that is the page's held, at most once in `links.delay`, or went from
--       it; "press": that press), `source` ("word", "link": a held look with an `id`, whose range it
--       is, or "widget": a hint with a name, pressed with any modifiers), the place `at`, the range `from` and `to`, the link's `id`, the `word`'s box, the modifiers,
--       the `button` and `count` of a press and the `version`; "keymap_pending", the `editor` and the
--       `keys` of a chord waited on so far (none: not any more). Places are bytes of the text, counted
--       from 1 as a string's are (the end of the text is one past its last byte); lines are
--       counted from 1.
--       "wake" has the `now` it was woken at (seconds on `render`'s clock): the time the page asked
--       to be woken at (`pencere.time.wake`) has come. Told only to a page that asked, after the
--       timers that were due ran.
--   message(message) -> frame      (optional)
--       The program said something that is not an answer to a call the page made or a push of a
--       subscription it made (those go to the functions given to `pencere.call` and
--       `pencere.subscribe`): a response or a push to a number the page did not ask with, or
--       anything else. `message` is the decoded JSON.
--   room() -> frame                (optional)
--       The program has read enough: what `pencere.send` answered false to may be sent again.
--
-- What `handle`, `message` and `room` return, as the functions given to a call, a subscription and a
-- timer do, is only whether a frame is worth drawing: `true`, or `false` or nothing. What the page wants
-- of the application it asks for by calling a function, there or in what they call (`24-ask.lua` has the
-- list, and when what is asked goes out):
--   pencere.open(target, options)   an address, a file or a folder to open
--   pencere.copy(what)       words, or { text =, files = { { name =, size =, type =, folder = }, ... }, id = "name",
--     cut = true } (files for the pasteboard by name, `pencere.has("copy.files")`)
--   pencere.close()          the page is done
--   pencere.cursor(shape)    "arrow" | "pointer" | "text" | "resize_horizontal" | "resize_vertical" |
--     "not_allowed" | "grab" | "grabbing" | "crosshair": the pointer's shape until its next input
--   pencere.focus(name)      the keyboard into that field or editor; nil: the page's
--   pencere.fill(field, what)   the text for that field, or { text =, select = { from =, to = } (bytes from
--     1) or true (all of it) }
--   pencere.menu(menu)       { at = { x =, y = }, entries = { { title =, keys = "ctrl+w", enabled = }, "-" (a line),
--     { enabled =, paste = editor } (a line the application performs itself: the
--     pasteboard's text pasted in that editor as its paste key would, honouring a read-only editor
--     and several carets; the page is told the pick as any and never reads the pasteboard, nor can
--     it ask an editor to paste; it has no keys: no key picks it), ... } } (a line's table is told back
--     with its pick, as `entry`, with whatever else the page put in it)
--   pencere.pick_files(options), pencere.save_file(what), pencere.paste_files(options)   the Open panel (nothing,
--     or { multiple = true }), the Save panel (a name, or { name =, type = }) and the files last copied, which
--     come as `files` (nothing, or { move = true }); one panel an answer
--   pencere.tell_browser(name, ask)   an ask, or a list of them (at most 64 an answer), each
--     { go = "https://..." }, { zoom = size } (0.25 to 5), { command = "back" | "forward" | "stop" |
--     "find_next" | "find_previous" | "stop_finding" | "devtools" | "clear_cache" |
--     "clear_site_data" | "proceed" }, { command = "reload", cache =
--     false (load it again from where it is) }, or { command = "find", pattern = "text", case =
--     false (either case) } (an empty pattern ends the search)
--   pencere.tell_editor(name, ask)    an ask, or a list of them
--   pencere.text_size(points), pencere.haptic(what), pencere.sound(what)   below
-- A panel and a menu are shown only in answer to something the person did (a press or its
-- release, a key, a pick in a menu, a command): asked for in answer to anything else (a message of
-- the program, a wake, the pointer moving), they are passed over.
-- The pasteboard (`pencere.copy`) is the person's to write on a press, a pick, a command and the keys of a
-- copy and a cut (cmd+c, cmd+x): a host that keeps programs from it writes only then.
-- An ask of an editor is one of:
--   { load = "text", more = true }             a piece of the document (the first in place of all)
--   { change = { { from =, to =, insert = }, ... }, base = version, history = false, tag = "disk" }
--     (`history` false: not undone, and what can be undone is carried over it; `tag` is told back
--     in the `edit` of it)
--   { select = { { anchor =, head = }, ... }, version =, main = (from 1) }
--   { reveal = place, version =, align = "nearest" | "start" | "center" | "end" }   scrolled into view
--   { command = "undo" }, { command = "move", movement = "word_left", extend = true },
--   { command = "insert", text = "x" }, { command = "find", pattern =, regex =, case =, word = }
--     (`word`: only a whole word, no letter or digit of any script or `_` beside it; the search
--     goes on as the document changes), "find_next", "find_previous", "stop_finding",
--     { command = "replace", text = }, { command = "replace_all", text = } (the main selection's
--     match, or every match, replaced; a regular expression's `text` takes what its groups hold:
--     "$1", "${1}", "$name", "${name}", "$$" a "$"), "select_found" (every match),
--     "select_occurrences" (every place of the main selection's text, or of the caret's word),
--     "toggle_comment" (the lines' line comment, else their block comment), "toggle_block_comment"
--     (each range in the block comment, or out of it; a caret's range its line's text), "fold_all",
--     "delete_lines", "select_line", "duplicate_lines_up", "join_lines", "insert_blank_line",
--     "split_line", "transpose_chars", "delete_to_line_start", "delete_to_line_end", "copy", "cut"
--     (what is selected put on the application's pasteboard, as the keys do, a caret's line when
--     nothing is selected; "cut" takes it out too. There is no command that pastes)
--   { decorate = "layer", version =, from =, to =, decorations = { d, ... } }, each `d`
--     { from =, to =, color =, background =, weight =, italic =, strike =,
--       underline = colour | { wavy = colour }, id = "name", held = "cmd", over = true,
--       cursor = "pointer" } (the `id` is told in the `hits` of a "hover" over it and in a "target"
--       press on it; `held` is the modifiers while which alone it is drawn, `mod` the host's main
--       one: a link that shows while ⌘ is held; `over` while the pointer is over its range; `cursor`
--       the pointer's shape there, the hand where it is `held`), or { from =, to =, line = colour },
--     { from =, to =, gutter = colour, column = "marks", shape = "dot" | "bar" | "above" | "below"
--       | "image", image = "assets/x.svg", id =, label =, cursor =, hover = colour, pressed = colour }
--     (a marker in a column of the gutter: a dot by the first line, a bar along every line of the
--     range, a triangle on the edge above or below its first line (where lines were taken away:
--     `from == to` is fine), a tinted picture of the bundle; `label` is what a screen reader says
--     of it and what the host says while the pointer rests on it), { from =, to =, ruler = colour,
--     lane = "full" | "left" | "center" | "right" } (a mark on the overview ruler),
--     { from =, to =, widget = "words" | { "words", { "more", color =, id = } }, side = "before" |
--     "after" | "end", group =, id =, label =, cursor =, anchor =, color =, background =, pad_left =,
--     pad_right =, margin_left =, margin_right = } (text that is not the document's, where the range is: an inlay hint "before" the
--     range's start or "after" its end, or after its line's end; at most 8 parts of 200
--     characters, 32 to a line), { from =, to =, anchor = "name" } (the range has a name an overlay can stand beside,
--     `pencere.range_of(editor, name)`), { from =, to =, zone = "name", height = points | rows = n, side = "below" | "above" } (a gap kept open after the line the range
--     starts on, for the page's element that is `:zone("name")` of the editor; `rows` is its height in the editor's rows
--     (1 to 200), whatever their height comes to, in the place of `height`), { from =, to =,
--     fold = true }
-- `pencere.open` opens in the application what the person chose for it: "https://...", { file = path, line =,
-- column = } or { folder = path } (absolute paths of the program's machine; `pencere.has("open.file")` says
-- whether this host opens them). Asked for in answer to what the person did (as a menu is), it is opened at
-- once; an address asked for in answer to anything else is asked about first, and a file or a folder is
-- passed over. Only an `http` or `https` address of printable ASCII without spaces, at most 8192 bytes, is
-- opened: the host drops any other, and never tells the page what came of it. With { outside = true } an address
-- goes to the person's own browser, and a file or a folder to the application the program's system has
-- for it, which the program's library starts (`pencere.open`, a reserved method), and does not where the
-- person is on another machine. (It is not the `link` of a span, which only names a part of a text the
-- pointer answers by: a page whose span says `:link("docs")` calls `pencere.open(url)` when that part is pressed.)
-- `text_size` asks the host to draw this view that many points larger than its own text (0: as
-- large; below 0: smaller; a whole number): the host holds it within what it can draw, leaves its
-- own text as it was, and does not tell the page what came of it. It may be asked in any answer, the
-- person's act or not (a page says it when it opens, from what it kept). It is not the
-- `text_size` of an element (a size in points of that element's text).
-- `haptic` asks the trackpad to vibrate, for a view has one vibration at a time and a new one takes the
-- place of the one playing: a ready pattern by its name (`pencere.haptic("tick")`; `pencere.has("haptic.tick")`
-- says whether a host's kit has it), `{ name =, intensity = }` (0 to 1: how strong its strongest moment is,
-- as a share of the strongest the device gives, the rest of it keeping its proportion; as the kit made it
-- where not said), a pattern of the page's own, `{ events = { { at =, seconds =, intensity =,
-- intensity_end =, sharpness =, sharpness_end = } } }` (a tap where `seconds` is 0 or not said,
-- otherwise held, its strength and its sharpness going from where they begin to where they end; `at`,
-- `seconds` 0 to 60 and over by 60, `intensity` and `sharpness` 0 to 1: 0.3 and 0.5 where not said, the
-- `_end` of each the one it begins at; an `intensity` is a share of the strongest the device gives, 1
-- being all of it), or `false` for the end of what is playing. The host plays it only while a finger is on
-- the glass of a device that vibrates and the view is the one the person is working in, and the page is
-- not told what came of it. It may be asked in any answer, the person's act or not; a name the kit has no
-- pattern for is told to the page's author, and the rest of what was asked goes through.
-- `sound` plays a sound, over what is playing (a view plays up to eight at once, and the ninth
-- silences the one that has played longest): one of the kit's own by its name (`pencere.sound("success")`;
-- `pencere.has("sound.success")` says whether a host's kit has it), `{ name =, volume =, pitch = }`
-- (`volume` 0 to 1, 1 where not said; `pitch` 0.5 to 2, how much faster it plays, so an octave higher at 2:
-- 1 where not said), `{ file = "sounds/ding.wav", volume =, pitch = }` (a WAV or an Ogg Vorbis file of the
-- bundle, or `sha256:` and a digest, or `file:` and a handle: `pencere.has("sound.wav")`,
-- `pencere.has("sound.ogg")`), a list of these in the order they are to start (at most 64), or `false` for the end of every
-- sound the view plays. A `false` among a list ends what was said before it. A file that is
-- not decoded yet plays when it is, and is dropped, with the author told, if it is not within a
-- second. The host plays them as the system's volume and silence say, and the page is not told what
-- came of it. They may be asked in any answer, the person's act or not; a name the kit has no sound for, a file
-- that is not there or is no sound is told to the page's author, and the rest of what was asked goes through.
--
-- What the page says to its program is JSON objects, messages of a view and its program:
-- `pencere.call` asks the program to do something and answers once, `pencere.subscribe` asks to hear
-- a topic as it changes, `pencere.cancel` gives either up. The program may not have read what it was
-- told before: what is said waits its turn and goes when the program can take it (`pencere.send`,
-- the raw word, says whether it took the message, and the page keeps what it was not).
--
-- `print(...)` and `warn(...)` are the page's two other functions that say something to its program,
-- and are globals like `require` (the script, the scripts it requires and the kit's library have
-- them): each is a `pencere.call` of the reserved method `pencere.log`, with `{ text =, level = }`,
-- that the program's library answers by writing the line to the program's log. The arguments are
-- each made text as `tostring` does and joined with tabs; a line longer than 8192 bytes is cut
-- (not inside a character) and ends with how much more there was. At most 64 lines are out (waiting
-- to be said, or said and not answered) at once: a line printed while 64 are is dropped, and the
-- next one that can be said is said after one line that tells how many were. A program that
-- answers that it has no `pencere.log` (`not-found`) is not told another line, for as long as the
-- page lives.

local internal = ...

local host = internal.host
local json = pencere.json
local time = internal.time
local merge = internal.merge
local asks = internal.asks
local lists = internal.lists
local refuse = internal.refuse

-- A call may say this many messages; the application closes a page that says more.
local PER_CALL = 8

local page = nil
-- The page has been rendered: it has been laid out only after that.
local rendered = false
-- What is waiting to be said, in order: `head` is the next, `tail` the last. Counted, not
-- measured with `#`: the queue is emptied from the front, and the length of a table with holes is
-- any of its borders.
local queue, head, tail = {}, 1, 0
-- The program had no room for the next message: nothing is said until it has (`room`).
local full = false
-- The program has said something.
local heard = false
local next_id = 1
-- What is asked and not yet over, by the number the page gave it.
local asked = {}
-- The lines of `print` and `warn` that are waiting in the queue, by their place in it (the number
-- they were asked by): they are the one kind of message that is let go of when the program has said
-- it has nowhere to write them.
local queue_logs = {}
-- The program answered that it has no `pencere.log`: `print` and `warn` say nothing more.
local logs_off = false

-- Says `message` (a table) to the program now. True when the program took it; false when it
-- has not the room (nothing was sent: keep it, `room` says when to try again).
function pencere.send(message)
	return host.send(json.encode(message))
end

-- Whether the program has said something: a page nobody opened has no one to talk to.
function pencere.heard()
	return heard
end

local function enqueue(message)
	tail += 1
	queue[tail] = json.encode(message)
end

-- Says what is waiting, as far as the program has the room and a call may say. True when there
-- is more that only a later call will say.
local function flush()
	local said = 0
	while head <= tail do
		local log = queue_logs[head]
		if log and logs_off then
			-- Not said: the program answered that it has no log, after the line was put in the queue.
			asked[log] = nil
			queue_logs[head] = nil
			queue[head] = nil
			head += 1
			continue
		end
		if full then
			return false
		end
		if said >= PER_CALL then
			return true
		end
		if host.send(queue[head]) then
			queue_logs[head] = nil
			queue[head] = nil
			head += 1
			said += 1
		else
			full = true
			return false
		end
	end
	queue, head, tail = {}, 1, 0
	return false
end

-- `reply`, asking for the next frame as well: there is more to say than one call may, and a
-- render says it on (and asks for the frame after it while there is more still).
local function with_frame(reply)
	return merge(reply, true)
end

-- Refuses what a request is not, at the line of the script that made it: the name of what is asked
-- is a string, the params nothing or a table (they are the object of the message), and what hears
-- the answer nothing or a function. A request of the wrong shape would otherwise fail later, in the
-- host, with no line to name, or be answered to nobody.
local function check_request(fname, noun, name, params, hearers)
	if type(name) ~= "string" then
		refuse("pencere." .. fname .. " takes the " .. noun .. " to ask for, a string, not a " .. type(name))
	end
	if params ~= nil and type(params) ~= "table" then
		refuse("pencere." .. fname .. " takes params that are nil or a table, not a " .. type(params))
	end
	for _, hearer in hearers do
		if hearer[2] ~= nil and type(hearer[2]) ~= "function" then
			refuse("pencere." .. fname .. " takes " .. hearer[1] .. " that is nil or a function, not a " .. type(hearer[2]))
		end
	end
end

-- Asks the program to do `method` (with `params`, a table) and answer once: `done(result, err)`
-- is called with the result, or with nil and { code =, message = }. `progress(report)` is called
-- with { done =, total =, note = } while a call that takes a while goes on. The number of the call.
function pencere.call(method, params, done, progress)
	check_request("call", "method", method, params, { { "done", done }, { "progress", progress } })
	local id = next_id
	next_id += 1
	asked[id] = { kind = "call", done = done, progress = progress }
	enqueue({ call = { id = id, method = method, params = params } })
	return id
end

-- Asks to hear `topic` as it changes: `on_value(value)` is called for each value the program
-- pushes. If the program refuses the subscription, or ends it with an error, `on_error(err)` is
-- called once ({ code =, message = }, as a call's) and no value follows; without an `on_error` the
-- subscription ends without a word. The number of the subscription.
function pencere.subscribe(topic, params, on_value, on_error)
	check_request("subscribe", "topic", topic, params, { { "on_value", on_value }, { "on_error", on_error } })
	local id = next_id
	next_id += 1
	asked[id] = { kind = "subscribe", on_value = on_value, on_error = on_error }
	enqueue({ subscribe = { id = id, topic = topic, params = params } })
	return id
end

-- Gives up a call that is still out, or a subscription. What the program says of it after this is
-- not told to the page.
function pencere.cancel(id)
	if type(id) ~= "number" or id < 1 or id % 1 ~= 0 then
		refuse(
			"pencere.cancel takes the number a call or a subscription was given, not "
				.. (type(id) == "number" and tostring(id) or "a " .. type(id))
		)
	end
	asked[id] = nil
	enqueue({ cancel = { id = id } })
end

-- --- title and status ----------------------------------------------------------------------------

local STATES = { idle = true, working = true, blocked = true, done = true, error = true }

-- The reserved methods the program answered that it does not have: it is told no more of them.
local untold = {}

-- A call of a reserved method that the program's library answers itself: the page has no use for
-- the answer, and is not told it.
local function tell(method, params)
	if untold[method] then
		return
	end
	local id = next_id
	next_id += 1
	asked[id] = {
		kind = "call",
		done = function(_, err)
			if type(err) == "table" and err.code == "not-found" then
				untold[method] = true
			end
		end,
	}
	enqueue({ call = { id = id, method = method, params = params } })
end

internal.tell = tell

-- Names what the view shows, for the terminal to title its pane with beside the program's name
-- (`pencere.title`); nil asks the program's name back.
function pencere.title(title)
	if title ~= nil and type(title) ~= "string" then
		refuse("pencere.title takes a string or nil, not a " .. type(title))
	end
	tell("pencere.title", if title == nil then nil else { title = title })
end

-- Says what the page is doing, for the terminal to show while the person looks elsewhere
-- (`pencere.status`): `{ state =, percent =, text =, id = }`, and nil takes back what the page said.
function pencere.status(status)
	if status ~= nil then
		if type(status) ~= "table" then
			refuse("pencere.status takes a table or nil, not a " .. type(status))
		end
		if not STATES[status.state] then
			refuse('pencere.status takes a state that is "idle", "working", "blocked", "done" or "error"')
		end
		if status.percent ~= nil and type(status.percent) ~= "number" then
			refuse("pencere.status takes a percent that is a number, not a " .. type(status.percent))
		end
		for _, name in { "text", "id" } do
			if status[name] ~= nil and type(status[name]) ~= "string" then
				refuse("pencere.status takes " .. name .. " that is a string, not a " .. type(status[name]))
			end
		end
	end
	tell("pencere.status", status)
end

-- --- print and warn ------------------------------------------------------------------------------

-- A line is cut at this many bytes.
local LOG_LINE = 8192
-- This many lines may be out at once: waiting in the queue, or said and not answered. What the page
-- remembers of its lines (the entries of `asked`, the queue) is held to it.
local LOG_OUT = 64
local logs_out = 0
-- How many lines were let go of for want of room, and are not yet told.
local logs_dropped = 0
-- How many of the lines still waiting are said when a call has failed (`entry.last_words`): the last ones.
local LOG_LAST = 16

-- The answer to a line: it is no longer out; and a program that has no log is not told more.
local function logged(_, err)
	logs_out -= 1
	if type(err) == "table" and err.code == "not-found" then
		logs_off = true
	end
end

-- Puts a line in the queue as a call of `pencere.log`, marked as the prelude's own: its answer
-- is for `logged` and never for the page's `message`.
local function say_log(level, text)
	local id = next_id
	next_id += 1
	asked[id] = { kind = "call", log = true, done = logged }
	logs_out += 1
	enqueue({ call = { id = id, method = "pencere.log", params = { text = text, level = level } } })
	queue_logs[tail] = id
end

-- The arguments as one line: each as `tostring` makes it, joined with tabs. A line too long is cut
-- before the character it would end in the middle of (a byte of 0x80 to 0xBF continues the
-- character before it), and says how much was left out.
local function log_line(...)
	local given = table.pack(...)
	local parts = table.create(given.n)
	for index = 1, given.n do
		parts[index] = tostring(given[index])
	end
	local text = table.concat(parts, "\t")
	local length = #text
	if length <= LOG_LINE then
		return text
	end
	local at = LOG_LINE
	for _ = 1, 3 do
		local byte = string.byte(text, at + 1)
		if byte < 0x80 or byte >= 0xC0 then
			break
		end
		at -= 1
	end
	return string.sub(text, 1, at) .. "… (" .. (length - at) .. " more bytes)"
end

local function log(level, ...)
	if logs_off then
		return
	end
	-- Made first: what the arguments say as text may fail, and a line that fails is not counted.
	local text = log_line(...)
	local told = logs_dropped > 0
	if logs_out + (told and 2 or 1) > LOG_OUT then
		logs_dropped += 1
		return
	end
	if told then
		say_log("warn", logs_dropped .. " lines of print were dropped")
		logs_dropped = 0
	end
	say_log(level, text)
end

-- The page's `print` and `warn` say to the program's log, as the program's own would: in the
-- global table of the prelude, so that the script, the scripts it requires and the library have
-- them, each in the table of globals it has of its own over this one.
function print(...)
	log("info", ...)
end

function warn(...)
	log("warn", ...)
end

-- --- The menus the page asked for ---------------------------------------------------------------

-- The application shows one menu at a time: one a reply asks for while another is up is not shown,
-- and the page is not told. A pick comes back as the index of the menu the person saw, which is not
-- always the menu the page asked for last, so the page must not read it against its latest. Each menu
-- that goes out in a reply is given a number, and the entries it asked for are kept by it, the last
-- MENUS_KEPT menus; the application hands the number back with the pick, and the page is told the
-- pick with the entry of that menu (`event.entry`), the table it wrote with its fields and its
-- functions. A pick of a number not kept, of a menu already picked from, or of a line that is no
-- entry is not told the page.
local MENUS_KEPT = 16
local menus = {}
local menus_asked = 0

-- The reply as it goes to the host, its menu (if it asks for one) with its number. The page's own
-- tables are not changed: the reply and the menu are copies, and so is the list of entries kept.
local function numbered(reply)
	if type(reply) ~= "table" or type(reply.menu) ~= "table" then
		return reply
	end
	menus_asked = menus_asked + 1
	local entries = reply.menu.entries
	local kept = {}
	if type(entries) == "table" then
		table.move(entries, 1, #entries, 1, kept)
	end
	menus[(menus_asked - 1) % MENUS_KEPT + 1] = { serial = menus_asked, entries = kept }
	local menu = table.clone(reply.menu)
	menu.serial = menus_asked
	local out = table.clone(reply)
	out.menu = menu
	return out
end

-- The pick `event` (`serial` and `index` as the application gave them) as the page is told it: with
-- the `entry` of the menu it was a pick of, and without the number. False where there is no such
-- entry: a menu is picked from once.
local function picked(event)
	local serial = event.serial
	event.serial = nil
	if type(serial) ~= "number" then
		return false
	end
	local at = (serial - 1) % MENUS_KEPT + 1
	local menu = menus[at]
	if not menu or menu.serial ~= serial then
		return false
	end
	local entry = menu.entries[event.index]
	if type(entry) ~= "table" then
		return false
	end
	menus[at] = false
	event.entry = entry
	return true
end

-- The end of a call of the application's: what the page's reply comes to (`time.finish`), with the
-- number of its menu.
local function finish(reply)
	return numbered(time.finish(reply))
end

-- --- What the application calls ----------------------------------------------------------------

-- The functions below are the application's entry points, called by the interpreter's bridge,
-- which takes them from `internal.entry` when the prelude has run. They are not in `pencere`: a
-- script that could call them could answer for the program, or start another page.
local entry = {}
internal.entry = entry

function entry.start(returned)
	if type(returned) ~= "table" or type(returned.render) ~= "function" then
		error("the script must return a page: a table with a render function", 0)
	end
	page = returned
end

function entry.render(width, height, now, reduce_motion)
	time.given(now)
	lists.begin(height)
	local root, animating, wake_at = page.render({ w = width, h = height }, now, reduce_motion)
	lists.finish(root)
	-- What render handed back is wrong in these three: no line of the script is on the stack to
	-- name (the application called, and the script's function has returned), so they say their
	-- words as they are.
	if type(root) ~= "table" then
		error("render must return an element, not a " .. type(root), 0)
	end
	if wake_at ~= nil and type(wake_at) ~= "number" then
		error("render's third value, when to render again, must be a time (a number), not a " .. type(wake_at), 0)
	end
	rendered = true
	local more = flush()
	-- A timer set as the page was drawn (or as the script started) has no reply to be asked in.
	return root, (animating or more) and true or false, wake_at, time.asked()
end

function entry.settle()
	-- Before the first page there is no layout to settle to: the application asks once as the
	-- script starts, and that is a call that only starts it.
	if not rendered then
		return false
	end
	-- A long list whose window the rows made no longer fill is built again, whatever the page says.
	local long = lists.settle()
	local settled = page.settle and page.settle() or false
	-- A timer set as the page settled has no reply to be asked in: the page is rendered again, and
	-- its frame asks.
	local timed = time.owed()
	-- What the page asked of its program as it settled goes out now: nothing else may be said to it
	-- for a long while. More than one call may say is said on by the page that is rendered again.
	local more = flush()
	return (long or settled or timed or more) and true or false
end

function entry.handle(event)
	asks.begin()
	local reply = nil
	local long = false
	if event.type == "menu" and not picked(event) then
		return finish(nil)
	end
	if event.type == "copy_selection" then
		-- The person's own copy, where words of it are of rows that are not on the page: the
		-- page is not told of it.
		local words = internal.selected(event.pieces)
		-- A selection past what a copy may be is left uncopied rather than end the page.
		if words ~= nil and #words <= 16 * 1024 * 1024 then
			pencere.copy(words)
		end
		return finish(nil)
	end
	if event.type == "wake" then
		-- The timers that are due, then the page where it asked to be told.
		reply = time.woken(event.now, page.handle)
	else
		if event.type == "scrolled" then
			internal.heard(event.boxes)
			long = lists.scrolled(event.boxes)
		elseif event.type == "carried" then
			long = internal.carried()
		elseif event.type == "press_taken" then
			-- The drag became a selection of the page's words: the page is told the pointer left
			-- it, with no release to come, and what was held is let go.
			long = internal.carried()
			event = { type = "leave", taken = true }
		end
		if page.handle then
			reply = asks.frame(page.handle(event))
		end
	end
	-- A long list scrolled near the end of the rows made is built again, whatever the page says.
	if flush() or long then
		reply = with_frame(reply)
	end
	return finish(reply)
end

-- A message of the program: the answer to what the page asked is for the one who asked, the rest
-- for the page.
function entry.message(text)
	asks.begin()
	heard = true
	local message = json.decode(text)
	if type(message) ~= "table" then
		return finish(nil)
	end
	local reply = nil
	local taken = false
	-- What the page asked is found by the number it gave and by what it asked: an answer is for a
	-- call, a push for a subscription.
	local body = message.push or message.response or message.progress
	local number = type(body) == "table" and type(body.id) == "number" and body.id or nil
	local request = number and asked[number]
	if message.push then
		if request and request.kind == "subscribe" then
			taken = true
			if request.on_value then
				reply = asks.frame(request.on_value(body.value))
			end
		end
	elseif message.response then
		if request and request.kind == "call" then
			taken = true
			asked[number] = nil
			if request.done then
				reply = asks.frame(request.done(body.result, body.error))
			end
		elseif request and request.kind == "subscribe" and body.error ~= nil then
			-- The program ended the subscription with an error: it is over, and told once.
			taken = true
			asked[number] = nil
			if request.on_error then
				reply = asks.frame(request.on_error(body.error))
			end
		end
	elseif message.progress then
		if request and request.kind == "call" then
			taken = true
			if request.progress then
				reply = asks.frame(request.progress(body))
			end
		end
	end
	-- What is left with a number the kit gave out is not the page's: it comes after the page gave a
	-- request up, or after a subscription ended, or it is what the protocol does not have (a push to
	-- a call, a value in the answer to a subscribe). `message` has the numbers the kit did not give,
	-- which a page that numbers its own messages (`pencere.send`) takes from beyond these.
	if not taken and number and number >= 1 and number % 1 == 0 and number < next_id then
		taken = true
	end
	if not taken and page.message then
		reply = asks.frame(page.message(message))
	end
	if flush() then
		reply = with_frame(reply)
	end
	return finish(reply)
end

-- The bridge calls this when a call of the page has failed, before the page is closed: the lines of
-- `print` and `warn` that waited for the end of the call are said now, the last LOG_LAST of them (the
-- ones nearest the failure), so that a page that printed and then failed is not a page that said
-- nothing. Nothing else that waits is said: what the page asked of its program in a call that failed
-- is not asked.
function entry.last_words()
	if logs_off then
		return
	end
	local lines = {}
	for at = head, tail do
		if queue_logs[at] then
			table.insert(lines, queue[at])
		end
	end
	for index = math.max(1, #lines - LOG_LAST + 1), #lines do
		if not host.send(lines[index]) then
			return
		end
	end
end

function entry.room()
	asks.begin()
	full = false
	flush()
	local reply = nil
	if page.room then
		reply = asks.frame(page.room())
	end
	if flush() then
		reply = with_frame(reply)
	end
	return finish(reply)
end

-- --- What the script is given is not changed under it --------------------------------------------

-- Every table the prelude made public (`pencere.json`, `pencere.layout`, `pencere.time`, the
-- classes of the elements, of the timers and of the rest, with the metatables they and their
-- members have) is frozen now that all of it is made: one page, or one module of the library,
-- cannot change what another is given. The tables the page makes with them are the page's own.
local function lock(value, seen)
	if type(value) ~= "table" or seen[value] then
		return
	end
	seen[value] = true
	for _, member in value do
		lock(member, seen)
	end
	lock(getmetatable(value), seen)
	table.freeze(value)
end

local seen = {}
lock(pencere, seen)
for _, class in internal.classes do
	lock(class, seen)
end
