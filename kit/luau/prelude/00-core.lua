-- The page API a script is written against, part 1: what the host gives (kept out of the
-- script's reach once it is wrapped) and the small things the rest is made of.
--
-- A script is Luau. What it can use besides the language is the base functions, `string`,
-- `table`, `math` and `utf8`, `print` and `warn` (which are not the base library's: they say to
-- the program's log, `40-page.lua`), `require` (the other scripts of its bundle, and the kit's
-- library: `require("@pencere/syntax")`), and `pencere`, the table this prelude fills:
--
--   elements   pencere.div(), pencere.text(), pencere.rich({ pencere.span(...), ... }),
--              pencere.spark(), pencere.image(), pencere.canvas({ pencere.path()..., ... }),
--              pencere.spacer()
--   colours    a role of the theme ("accent", "red", "bright-red", "selection", "raised2", ...), a
--              value ("#rrggbb", "#rrggbbaa", or { light = "#...", dark = "#..." } for a dark
--              theme), any of them taken part of the way toward another:
--              pencere.mix("dim", "foreground", 0.5), and any of those with an opacity:
--              pencere.alpha("accent", 0.5)
--   pages      the script returns { render = ..., handle = ..., settle = ..., message = ..., room = ... }
--   memory     pencere.Ui, pencere.Fades, pencere.Rows, pencere.Built (what a page remembers
--              between frames)
--   lists      box:list(rows, make), pencere.list_window(id) (a long list in a box the host
--              scrolls: only the rows near what is in view are made)
--   time       pencere.time.after, pencere.time.every, pencere.time.now (timers, run when the host
--              wakes the page), pencere.time.wake (a wake `handle` is told of)
--   asks       pencere.open, pencere.copy, pencere.focus, pencere.menu, ... (`24-ask.lua`: what a page
--              asks of the application; what `handle` returns is only whether to draw a frame)
--   layout     pencere.layout (what is where on the page as it was last laid out)
--   program    pencere.send, pencere.call, pencere.subscribe, pencere.cancel, pencere.json
--              (and `print`, `warn`, globals: a line for the program's log)
--
-- Lengths are points. An element is a plain table; the builders are methods that return it.

-- What the parts of the prelude share among themselves and the script cannot reach: the bridge
-- gives this table to each part as its one argument. `internal.host` is the application's own
-- functions, which the prelude wraps (`pencere.layout`, `pencere.send`); the rest is what a part
-- fills for the parts after it. Nothing of it is a field of `pencere` or of anything the script is
-- given, so a page, and a module of the library, can neither read nor change it.
local internal = ...

-- The version of the page API, a string (`kit/spec/versions.md`).
pencere.version = "0.2"

-- A number as the engine holds it, in single precision. The engine measures and draws in
-- single precision, and a page that adds up highlights or sizes in doubles can come to a
-- value that is not the engine's (a level of 1e-17 where the engine has 0). The prelude's alone:
-- a page that wants it writes it (`string.pack("<f", …)`).
function internal.f32(value)
	return (string.unpack("<f", string.pack("<f", value)))
end

-- The host's functions, given a shape of Lua's below (`pencere.layout`, `pencere.send`). The
-- table of the raw ones is the prelude's alone.
local host = internal.host

-- An error of the script's making: `message` at the line of the script that called the page API
-- (or of the module of the kit's library that did), and not at a line of the prelude that was only
-- passing its word on. The place is found on the stack, the first function that is not the
-- prelude's, so that it is right however many helpers lie between the script and the refusal.
-- Used where the cause is what the script gave; what the prelude finds wrong in what it was handed
-- back (the page's render, a reply) has no line of the script to name and says its words as they
-- are.
local where = host.where
local function refuse(message)
	error(where() .. message, 0)
end
internal.refuse = refuse

-- The classes whose objects the script is handed and that `pencere` does not hold, so that the
-- prelude can freeze them with the rest when it is all made (`40-page.lua`).
internal.classes = {}

-- How the host's system makes and writes its keyboard shortcuts: "mac" (⌘ the main modifier, the
-- keys written as signs, ⌘⇧K), "windows" (Ctrl the main one, the keys written as words,
-- Ctrl+Shift+K) or "linux" (as Windows, the logo key Super). What a page shows of a shortcut, and
-- which modifier it means by `mod` (`pencere.keys`), follow it.
local convention = nil
function pencere.keyboard()
	-- The same every time it is asked: asked once.
	if convention == nil then
		convention = host.keyboard()
	end
	return convention
end

-- How the host's terminal draws its cursor and its selection, as the person has set them, in the words
-- and units of an editor's options: `{ caret = { shape =, width =, radius =, glow =, blink =,
-- blink_interval =, unfocused =, motion = }, selection = { radius = } }`, with only the fields the host
-- says (it says a field only where it has such a setting, and a field that is nil is the kit's own
-- default for an editor). A host with no such settings says none: `{}`. Read
-- as it is asked, so it is what the person has set now; the page's `handle` is told
-- `{ type = "terminal_look" }` when it changes. The host applies none of it to the page's editors: the
-- page decides what its editors take (`@pencere/terminal`'s `terminal.editor` takes it all, where the
-- page says nothing).
function pencere.terminal_look()
	return host.terminal_look()
end

-- What the host draws that not every host does, as a table of names that are true: `shadow` where it
-- draws a box's soft shadow (a caret's `glow`); `cells` where the page is drawn in the character cells
-- of a terminal (a small mark is best a character, a line thinner than a cell is not a line); and
-- `coarse_images` where a picture is drawn in too few pixels to read a small one by (an icon is best
-- said in characters). `{}` where it draws only what every host does. The same every time it is asked.
local draws = nil
function pencere.draws()
	if draws == nil then
		-- Frozen: every page that asks is given this very table.
		draws = table.freeze(host.draws())
	end
	return draws
end

-- A colour with an opacity. Everywhere a colour is taken, a role's name, a "#rrggbb" value and a
-- { light =, dark = } table do too; `colour` is any of the three, or one `pencere.mix` made (whose
-- opacity this multiplies).
function pencere.alpha(colour, alpha)
	if type(colour) == "table" and colour.toward ~= nil then
		return { colour[1], (colour[2] or 1) * alpha, toward = colour.toward, amount = colour.amount }
	end
	return { colour, alpha }
end

-- `colour` taken `amount` of the way toward `toward` (0: as it is, 1: `toward`), channel by
-- channel in sRGB: a ground a highlight comes in on, `dim` words that brighten to `foreground`.
-- Both are a role's name, a value or a { light =, dark = } table; the result takes an opacity
-- (`pencere.alpha`) like any colour.
function pencere.mix(colour, toward, amount)
	if type(amount) ~= "number" then
		refuse("pencere.mix takes a colour, the colour it goes toward and how far, 0 to 1")
	end
	return { colour, 1, toward = toward, amount = amount }
end

-- The ground raised by `steps` levels ("raised1" is a card on the pane).
function pencere.raised(steps)
	return "raised" .. steps
end

-- A grid track: points are a number, the rest are these.
function pencere.fr(share)
	return { fr = share }
end

function pencere.range(least, share)
	return { min = least, fr = share }
end

-- What the host answers about the page as it laid it out last (which may be a frame behind
-- the tree handed out since). Points are `{ x =, y = }`.
local layout = {}
pencere.layout = layout

-- The two numbers of a point; the host names a number that is not one.
local function point(at)
	if type(at) ~= "table" then
		refuse("a point is { x =, y = }, two numbers, not a " .. type(at))
	end
	return at.x, at.y
end

function layout.hit(at)
	return host.hit(point(at))
end

function layout.ids_at(at)
	return host.ids_at(point(at))
end

function layout.bounds(id)
	return host.bounds(id)
end

-- How far the scrolling box named `id` reaches: { content =, view = } down and { content_w =,
-- view_w = } across, with how far each way it can be scrolled, `max_offset` and `max_offset_x`,
-- and how far it is scrolled, `offset` and `offset_x`, as it was laid out, and `zoom`: how many
-- times the size the page gave it the content is shown at (1 for a box that does not zoom). For an
-- editor, `row`: how tall one of its rows is, points, as it is laid out now (nil until it has been).
function layout.scroll_extent(id)
	local extent = host.scroll_extent(id)
	if extent then
		extent.max_offset = math.max(extent.content - extent.view, 0)
		extent.max_offset_x = math.max(extent.content_w - extent.view_w, 0)
	end
	return extent
end

-- How far each box is scrolled, the host's word: what the page was last told of it (a `scrolled`
-- event) or asked for it since. By the box's name: { x =, y = }.
local offsets = {}
-- How far down the page asked a box to go and the host has not yet said it went, as asked: the
-- end of a box that grows in the same frame is further than the layout the ask was held to.
local asked = {}

-- How far the box named `id` is scrolled: down, then across, points. The host scrolls a box (an
-- element with a name and `:scroll()`) with the wheel, the trackpad and its bars, as its system
-- does; the page is told (`scrolled`) and builds what came into view.
function layout.scroll_offset(id)
	local known = offsets[id]
	if known then
		return known.y, known.x
	end
	local extent = host.scroll_extent(id)
	if extent then
		return extent.offset, extent.offset_x
	end
	return 0, 0
end

-- Asks the host to scroll the box named `id`: `to` is { y =, x =, animate = } (a way not given
-- stays where it is; past the end is the end; `animate` glides there, unless the person asked for
-- less motion). Done before the next frame is laid out; a box not on the page yet is there when
-- it comes.
function layout.scroll_to(id, to)
	if type(to) ~= "table" then
		refuse("scroll_to takes { y =, x =, animate = }, not a " .. type(to))
	end
	local x, y = to.x, to.y
	local known = offsets[id] or { x = 0, y = 0 }
	local extent = host.scroll_extent(id)
	local clamp = function(value, reach)
		value = math.max(value, 0)
		return reach and math.min(value, reach) or value
	end
	offsets[id] = {
		x = x and clamp(x, extent and math.max(extent.content_w - extent.view_w, 0)) or known.x,
		y = y and clamp(y, extent and math.max(extent.content - extent.view, 0)) or known.y,
	}
	if y then
		asked[id] = math.max(y, 0)
	end
	host.scroll_to(id, x, y, to.animate and true or false)
end

-- How large the host shows each box that zooms, its word (a `scrolled` event, or what the page asked
-- of it since), by the box's name.
local zooms = {}

-- How many times the size the page gave it the content of the box named `id` is shown at: 1 for
-- a box that does not zoom. A person zooms it by a pinch, the command key with the wheel or a
-- double tap with two fingers (`:zoom()`); the page is told (`scrolled`, with `zoom`). Until the
-- host says, it is what the page asked of it last (`zoom_to`); the host always says, with the scale
-- it holds, which is within the range of the box (and 1 for a box that does not zoom).
function layout.zoom_of(id)
	local known = zooms[id]
	if known then
		return known
	end
	local extent = host.scroll_extent(id)
	return extent and extent.zoom or 1
end

-- Asks the host to show the content of the box named `id` at `scale` times the size the page gave
-- it (within what `:zoom()` allows): `to` is { at = { x =, y = }, animate = }; `at` is the point of
-- the page (as `layout.bounds` says its places) that stays where it is, the middle of the box where
-- none is given; `animate` glides there, unless the person asked for less motion.
function layout.zoom_to(id, scale, to)
	if type(scale) ~= "number" or scale ~= scale or scale <= 0 or scale == math.huge then
		refuse("zoom_to takes a scale above 0, not " .. tostring(scale))
	end
	if to ~= nil and type(to) ~= "table" then
		refuse("zoom_to takes { at = { x =, y = }, animate = }, not a " .. type(to))
	end
	to = to or {}
	local at = to.at
	if at ~= nil and (type(at) ~= "table" or type(at.x) ~= "number" or type(at.y) ~= "number") then
		refuse("zoom_to's at is { x =, y = }")
	end
	zooms[id] = scale
	host.zoom_to(id, scale, at and at.x, at and at.y, to.animate and true or false)
end

-- The prelude's: the host scrolled these boxes ({ { id =, x =, y =, zoom = }, ... }).
function internal.heard(boxes)
	for _, scrolled in ipairs(boxes) do
		offsets[scrolled.id] = { x = scrolled.x, y = scrolled.y }
		zooms[scrolled.id] = scrolled.zoom
		asked[scrolled.id] = nil
	end
end

-- The prelude's: how far down the page asked the box named `id` to go, as it asked, while the host
-- has not said where it went since (nil when it has).
function internal.asked(id)
	return asked[id]
end

function layout.focus_order()
	return host.focus_order()
end

function layout.path_of(id)
	return host.path_of(id)
end

-- The element under `at` that can be picked up and moved, and the one what is dragged can be put
-- down on: the topmost of each.
function layout.drag_source(at)
	return host.drag_source(point(at))
end

function layout.drop_target(at)
	return host.drop_target(point(at))
end

-- --- The text of the page's editors -----------------------------------------------------------
--
-- What the host posted of each editor's document (`pencere.editor`), read at once: the text is of
-- the version the last `edit` event said (`layout.editor_version`). A place is a byte of the text,
-- counted from 1 as a Luau string counts: the place of the first byte is 1 and the end of the text is
-- `layout.editor_length(editor) + 1`; a range is from one place to another, the end not in it, so
-- that `string.sub(text, from, to - 1)` is what it holds and `string.find`'s `i, j` is
-- `i, j + 1`. A place is where a character starts: one inside a character is an error at the
-- script's line. Lines are counted from 1. A large document is read in pieces: one read answers
-- with at most 1 MiB.

-- The version of the editor's text that is read; nil for an editor the page has not.
function layout.editor_version(editor)
	return host.editor_version(editor)
end

-- How many bytes it has, and how many lines.
function layout.editor_length(editor)
	return host.editor_length(editor)
end

function layout.editor_lines(editor)
	return host.editor_lines(editor)
end

-- The bytes `from` to `to` (the end not in it); nil for a range it has not.
function layout.editor_text(editor, from, to)
	return host.editor_text(editor, from, to)
end

-- Where line `line` starts (a place), and the line the place `at` is on.
function layout.line_start(editor, line)
	return host.line_start(editor, line)
end

function layout.line_of(editor, at)
	return host.line_of(editor, at)
end

-- The word at the place `at` (or the run of marks, or of spaces) as a double click takes it:
-- `{ from =, to = }` (the end not in it); nil for an editor or a place it has not. The rule is the
-- editor's own, so that a page that asks of a word at the caret (Show Hover, Go to Definition) asks
-- of the same one the pointer rests on.
function layout.word_at(editor, at)
	return host.word_at(editor, at)
end

-- What the keys of an editor do: the editor's own keys, `{ keys = "ctrl+g", does = "select_next" }`
-- (what the `keymap` option takes: a command's word, "copy", "cut", "tab", "escape",
-- "delete_to_line_start", "delete_to_line_end", or a command's table; and "paste" for the person's
-- own paste key, which only the editor can have: a page reads it, and writes it back as it reads it
-- (`cmd+v`), which changes nothing; no other key is a paste), as the
-- page's `keymap` changed them: a key it says is what it says, one it says is false is gone, and a
-- chord it adds is added. For a page that shows a key where it says what a command does.
internal.keymaps = {}
local function go(movement, extend)
	-- Frozen: every page that reads the keys is given these very tables.
	return table.freeze({ command = "move", movement = movement, extend = extend or false })
end
local DEFAULT_KEYS = {
	{ "left", go("left") }, { "shift+left", go("left", true) }, { "alt+left", go("word_left") },
	{ "alt+shift+left", go("word_left", true) }, { "cmd+left", go("line_start") },
	{ "cmd+shift+left", go("line_start", true) }, { "right", go("right") },
	{ "shift+right", go("right", true) }, { "alt+right", go("word_right") },
	{ "alt+shift+right", go("word_right", true) }, { "cmd+right", go("line_end") },
	{ "cmd+shift+right", go("line_end", true) }, { "up", go("up") }, { "shift+up", go("up", true) },
	{ "cmd+up", go("document_start") }, { "down", go("down") }, { "shift+down", go("down", true) },
	{ "cmd+down", go("document_end") }, { "alt+up", "move_lines_up" }, { "alt+down", "move_lines_down" },
	{ "alt+shift+up", "duplicate_lines" }, { "alt+shift+down", "duplicate_lines" },
	{ "ctrl+shift+up", "add_caret_above" }, { "ctrl+shift+down", "add_caret_below" },
	{ "page_up", go("page_up") }, { "page_down", go("page_down") }, { "home", go("line_start") },
	{ "end", go("line_end") }, { "cmd+home", go("document_start") }, { "cmd+end", go("document_end") },
	{ "backspace", "delete_backward" }, { "alt+backspace", "delete_word_backward" },
	{ "cmd+backspace", "delete_to_line_start" }, { "delete", "delete_forward" },
	{ "alt+delete", "delete_word_forward" }, { "enter", "newline" }, { "tab", "tab" },
	{ "shift+tab", "outdent" }, { "escape", "escape" }, { "cmd+z", "undo" }, { "cmd+shift+z", "redo" },
	{ "cmd+a", "select_all" }, { "ctrl+g", "select_next" }, { "cmd+/", "toggle_comment" },
	{ "ctrl+-", "fold" }, { "ctrl++", "unfold" }, { "ctrl+=", "unfold" },
	{ "cmd+g", "find_next" }, { "cmd+shift+g", "find_previous" }, { "cmd+c", "copy" },
	{ "cmd+x", "cut" }, { "cmd+v", "paste" }, { "ctrl+a", go("line_start") },
	{ "ctrl+e", go("line_end") }, { "ctrl+k", "delete_to_line_end" },
}

-- Where Ctrl is the main modifier (Windows, Linux) the keys a terminal can send do what they do with
-- ⌘ on a Mac: Ctrl+A selects all, Ctrl+Z and Ctrl+Y undo and redo, Ctrl with ← → goes by words and
-- with Home End to the document's ends. Not Ctrl+C or Ctrl+X (the terminal's own, or the
-- interrupt), nor ⇧ with a letter (a terminal that cannot tell ⌃⇧Z from ⌃Z sends the same key for
-- both); the rest are as on a Mac, where ⌘ is the logo key (Super) a terminal may report. These come
-- first, so that a menu that shows the first key of a command shows Ctrl+Z, not Super+Z.
local OTHER_KEYS = {
	{ "ctrl+left", go("word_left") }, { "ctrl+shift+left", go("word_left", true) },
	{ "ctrl+right", go("word_right") }, { "ctrl+shift+right", go("word_right", true) },
	{ "ctrl+home", go("document_start") }, { "ctrl+shift+home", go("document_start", true) },
	{ "ctrl+end", go("document_end") }, { "ctrl+shift+end", go("document_end", true) },
	{ "ctrl+a", "select_all" }, { "ctrl+z", "undo" }, { "ctrl+y", "redo" },
}
for _, entry in DEFAULT_KEYS do
	if entry[1] ~= "ctrl+a" then
		table.insert(OTHER_KEYS, entry)
	end
end

-- The keys of an editor and what they do, as `{ { keys =, does = }, ... }`; `does` is nil where the
-- page took the key from the editor.
function layout.keymap(editor)
	local changed = internal.keymaps[editor] or {}
	local out, seen = {}, {}
	local function resolved(words)
		return (string.gsub(string.lower(words), "mod", host.keyboard() == "mac" and "cmd" or "ctrl"))
	end
	-- In the order of the keys, so that what is read back is the same every time.
	local names = {}
	for words in changed do
		table.insert(names, words)
	end
	table.sort(names)
	for _, words in names do
		local written = resolved(words)
		seen[written] = true
		table.insert(out, { keys = written, does = changed[words] or nil })
	end
	for _, entry in (host.keyboard() == "mac" and DEFAULT_KEYS or OTHER_KEYS) do
		if not seen[entry[1]] then
			table.insert(out, { keys = entry[1], does = entry[2] })
		end
	end
	return out
end

-- The caret of the editor named `editor`: what an overlay stands beside
-- (`:anchor(pencere.caret_of("sql"), "below")`, a popup of completions) and what
-- `layout.bounds` says the box of. A name of the editor's own, which no name of the page's is.
function pencere.caret_of(editor)
	return { caret = editor }
end

-- The range the page named `name` in the editor named `editor` (a decoration
-- `{ from =, to =, anchor = name }`): what an overlay stands beside as it does by the caret
-- (`:anchor(pencere.range_of("sql", "hover"), "below")`) and what `layout.bounds` says the box of,
-- from the start of the range across its first row and down its last. An overlay whose range is
-- not in the room, or is gone, is not shown. A name is an editor's alone.
function pencere.range_of(editor, name)
	if type(name) ~= "string" then
		refuse("range_of takes the editor's name and the range's: range_of(editor, name)")
	end
	return { anchor = editor, name = name }
end
