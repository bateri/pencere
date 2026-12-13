-- @pencere/keys: the keys of a shortcut, as a page writes them and as a person reads them.
--
-- A page writes keys as it writes a command's (`"cmd+shift+k"`, `"alt+backspace"`, `"f5"`: the
-- modifiers and a key joined by `+`, read by `pencere.keys`). This module says them as the
-- platform writes them, for a button's tip, a menu, a list of commands, the help of a page, and
-- tells whether a key the page is told of is them:
--
--   local keys = require("@pencere/keys")
--   keys.label("cmd+shift+k")             -- "⇧⌘K"
--   keys.label("cmd+enter")               -- "⌘Enter"
--   keys.label("cmd+enter", { symbols = true })   -- "⌘↩"
--   keys.label("ctrl+alt+delete", { platform = "other" })   -- "Ctrl+Alt+Delete"
--   keys.caps("cmd+enter")                -- { "⌘", "Enter" }: one for each key cap drawn
--   keys.matches(event, "cmd+k")          -- whether a key event is that shortcut
--
-- The platform: the host's keyboard convention, as `pencere.keyboard()` says it ("mac", "windows" or
-- "linux"), unless the page says another for one label (`options.platform`) or for all
-- (`keys.set_platform("other")`); where the page API has no `pencere.keyboard` it is "mac". A Mac
-- writes the modifiers in the order Apple's guidelines give (⌃⌥⇧⌘, then the key, with nothing
-- between), and the arrows as arrows; the other keys that are not characters it writes as words
-- (Enter, Space, Esc, Tab, Backspace, Delete, Home, End, PageUp, PageDown), as the page's own text
-- does, unless the page says it would have their glyphs (↩ ⎋ ⇥ ⌫ ⌦ ␣ ⇞ ⇟ ↖ ↘:
-- `options.symbols`, or `keys.set_symbols(true)` for all). On any other platform a label is the names of the keys joined by `+`, in the order
-- Ctrl, Alt, Shift, then the logo key: Win on Windows, Super on Linux and for "other" (a platform a
-- page does not name).
--
-- `cmd` is the command key (`mods.command`): a host matches it as it is, never as control: off a
-- Mac it is the key with the system's logo, which the label calls "Super". A page whose shortcuts
-- are control's off a Mac writes `ctrl` there.
--
-- A letter is written as a capital, and a character is the same key in either case (shift says
-- which), as the host matches a command's keys (`keys.matches`): by Unicode's simple mapping for ASCII, Latin-1,
-- Latin Extended-A, Greek and Cyrillic; a character of another script is compared as it is.
--
-- It is written on the page API alone: `pencere.keys` reads the words.

local keys = {}

-- How each platform writes the modifiers, in its order, and the keys that are not characters.
local MODIFIERS = {
	mac = { { "control", "⌃" }, { "alt", "⌥" }, { "shift", "⇧" }, { "command", "⌘" } },
	windows = { { "control", "Ctrl" }, { "alt", "Alt" }, { "shift", "Shift" }, { "command", "Win" } },
	linux = { { "control", "Ctrl" }, { "alt", "Alt" }, { "shift", "Shift" }, { "command", "Super" } },
	other = { { "control", "Ctrl" }, { "alt", "Alt" }, { "shift", "Shift" }, { "command", "Super" } },
}
local KEYS = {
	-- What a Mac writes whatever the page says: the arrows.
	mac = {
		up = "↑",
		down = "↓",
		left = "←",
		right = "→",
	},
	-- The glyphs of the keys a Mac writes as words unless the page asks for them.
	glyphs = {
		page_up = "⇞",
		page_down = "⇟",
		home = "↖",
		["end"] = "↘",
		enter = "↩",
		escape = "⎋",
		tab = "⇥",
		backspace = "⌫",
		delete = "⌦",
		[" "] = "␣",
	},
	words = {
		up = "Up",
		down = "Down",
		left = "Left",
		right = "Right",
		page_up = "PageUp",
		page_down = "PageDown",
		home = "Home",
		["end"] = "End",
		enter = "Enter",
		escape = "Esc",
		tab = "Tab",
		backspace = "Backspace",
		delete = "Delete",
		[" "] = "Space",
	},
}
local MODIFIER_NAMES = { "shift", "control", "alt", "command" }

-- The words of the keys, and on a Mac the arrows as they are (and the other keys as glyphs where
-- the page asks for them).
local CACHE = {}
local function keys_of_platform(name, symbols)
	local kind = name == "mac" and (symbols and "mac-glyphs" or "mac") or "words"
	local found = CACHE[kind]
	if found == nil then
		found = {}
		for key, word in pairs(KEYS.words) do
			found[key] = word
		end
		if name == "mac" then
			for key, arrow in pairs(KEYS.mac) do
				found[key] = arrow
			end
			if symbols then
				for key, glyph in pairs(KEYS.glyphs) do
					found[key] = glyph
				end
			end
		end
		CACHE[kind] = found
	end
	return found
end

-- The platform the labels are for, unless a call says another: the page's (`keys.set_platform`), or
-- the host's, read when first asked (the page API may have none to ask).
local platform = nil
local function platform_default()
	if platform == nil then
		local asked = type(pencere.keyboard) == "function" and pencere.keyboard() or nil
		return MODIFIERS[asked] and asked or "mac"
	end
	return platform
end
local PLATFORMS = 'a platform is "mac", "windows", "linux" or "other", not '
-- Whether a Mac writes Enter, Esc and the other keys that are not characters as glyphs: no, unless
-- the page says so (`keys.set_symbols`, or `options.symbols` for one call).
local symbols = false

-- --- Letters ---------------------------------------------------------------------------------

-- A letter in the other case: SMALL[capital] is its small letter, CAPITAL[small] its capital.
local SMALL, CAPITAL = {}, {}
local function pair(capital, small)
	SMALL[capital] = small
	if CAPITAL[small] == nil then
		CAPITAL[small] = capital
	end
end
local function shifted(from, to, by)
	for code = from, to do
		pair(code, code + by)
	end
end
-- Letters that come in pairs, a capital and its small letter after it.
local function pairs_from(from, to)
	for code = from, to - 1, 2 do
		pair(code, code + 1)
	end
end
shifted(0x41, 0x5A, 32)
shifted(0xC0, 0xD6, 32)
shifted(0xD8, 0xDE, 32)
pairs_from(0x100, 0x12F)
-- İ is i, and ı a small letter whose capital is I (which is i's).
pair(0x130, 0x69)
CAPITAL[0x131] = 0x49
pairs_from(0x132, 0x137)
pairs_from(0x139, 0x148)
pairs_from(0x14A, 0x177)
pair(0x178, 0xFF)
pairs_from(0x179, 0x17E)
shifted(0x391, 0x3A1, 32)
shifted(0x3A3, 0x3AB, 32)
shifted(0x400, 0x40F, 80)
shifted(0x410, 0x42F, 32)

-- One character in small letters, or as a capital; any other text as it is.
local function cased(character, table_of)
	if utf8.len(character) ~= 1 then
		return character
	end
	local code = utf8.codepoint(character)
	local other = table_of[code]
	return other and utf8.char(other) or character
end

-- --- Words -------------------------------------------------------------------------------------

-- `words` read as keys: { key =, mods = }, the key as a key event names it; or nil and why.
local function read(words)
	local ok, parsed = pcall(pencere.keys, words)
	if not ok then
		return nil, tostring(parsed)
	end
	local key = parsed.key
	local length = utf8.len(key)
	if length == 0 then
		return nil, '"' .. words .. '" says no key after its modifiers'
	elseif length == 1 then
		-- A letter is the key of its small form, whichever way it was written: `"cmd+K"` is `"cmd+k"`.
		-- (A key that is not a character `pencere.keys` has named and checked.)
		parsed.key = cased(key, SMALL)
	end
	return parsed
end

-- Keys a function of this module was given: words, or what `keys.parse` made of some. An error at
-- the caller's line (`level`) for what is neither.
local function keys_of(given, name, level)
	local kind = type(given)
	if kind == "string" then
		local parsed, why = read(given)
		if parsed == nil then
			error(why, level + 1)
		end
		return parsed
	elseif kind == "table" and type(given.key) == "string" and type(given.mods) == "table" then
		return given
	end
	error(name .. ' takes keys written as words ("cmd+k") or what keys.parse made of them, not a ' .. kind, level + 1)
end

local function options_of(options, name, level)
	if options == nil then
		return platform_default(), symbols
	end
	if type(options) ~= "table" then
		error(name .. " takes options as a table ({ platform =, symbols = }), not a " .. type(options), level + 1)
	end
	for key in next, options do
		if key ~= "platform" and key ~= "symbols" then
			error(name .. " has no option " .. tostring(key) .. " (platform, symbols)", level + 1)
		end
	end
	local chosen = options.platform
	if chosen == nil then
		chosen = platform_default()
	elseif not MODIFIERS[chosen] then
		error(PLATFORMS .. tostring(chosen), level + 1)
	end
	local glyphs = options.symbols
	if glyphs == nil then
		glyphs = symbols
	elseif type(glyphs) ~= "boolean" then
		error(name .. " takes symbols as true or false, not a " .. type(glyphs), level + 1)
	end
	return chosen, glyphs
end

-- Keys written as words, `"cmd+shift+k"`, read: `{ key =, mods = { shift =, control =, alt =,
-- command = } }`, the key named as a key event names it (`"k"`, `"enter"`, `"page_up"`, `"f5"`,
-- `" "` for the space bar), a letter always in its small form (`"CMD+Shift+K"` is the key `"k"`); or
-- nil and why where the words are not keys (a shortcut a person typed in a setting). It is
-- `pencere.keys` (which checks the key's name), with the letter in its small form.
function keys.parse(words)
	if type(words) ~= "string" then
		error('keys.parse takes keys written as words ("cmd+k"), not a ' .. type(words), 2)
	end
	return read(words)
end

-- The keys as the platform writes them, one for each key cap: `{ "⇧", "⌘", "K" }` on a Mac,
-- `{ "Ctrl", "Shift", "K" }` elsewhere. `words` are keys written as words or what `keys.parse`
-- made of them; `options.platform` is "mac", "windows", "linux" or "other" (`keys.platform()` where
-- it says none); `options.symbols` is whether a Mac writes ↩ ⎋ ⇥ ⌫ ⌦ ␣ ⇞ ⇟ ↖ ↘ for Enter, Esc,
-- Tab, Backspace, Delete, Space, PageUp, PageDown, Home and End (false where it says none, unless
-- `keys.set_symbols(true)`).
function keys.caps(words, options)
	local parsed = keys_of(words, "keys.caps", 2)
	local chosen, glyphs = options_of(options, "keys.caps", 2)
	local caps = {}
	for _, modifier in ipairs(MODIFIERS[chosen]) do
		if parsed.mods[modifier[1]] then
			caps[#caps + 1] = modifier[2]
		end
	end
	local key = parsed.key
	local cap = keys_of_platform(chosen, glyphs)[key]
	if cap == nil then
		if string.match(key, "^f%d%d?$") then
			cap = string.upper(key)
		else
			cap = cased(key, CAPITAL)
		end
	end
	caps[#caps + 1] = cap
	return caps
end

-- The keys as the platform writes them: `"⇧⌘K"`, `"⌘↩"`, `"⌥⌫"` on a Mac, `"Ctrl+Shift+K"`
-- elsewhere (options as `keys.caps`).
function keys.label(words, options)
	local parsed = keys_of(words, "keys.label", 2)
	local chosen, glyphs = options_of(options, "keys.label", 2)
	return table.concat(keys.caps(parsed, { platform = chosen, symbols = glyphs }), chosen == "mac" and "" or "+")
end

-- Whether the key event `event` (`{ type = "key", key =, base =, mods = }`, or a `key_up`) is the
-- shortcut `words`: the rule the host reads a command's keys by. Command and control are held or
-- not as the words say, always. A press with either held is a command, and its `key` is the
-- character with shift as it is held and no other modifier; a press with neither is text, and its
-- `key` is the character with every modifier held applied (`[` for the option key and 8 on a Turkish
-- keyboard). The character is read by what the words ask for: keys that name neither shift nor alt
-- are the character the key typed (`event.key`, in either case; a character that has no case is the
-- key whether shift typed it or not, and, in a press that is text, whether alt did), keys that name
-- shift or alt are the character the key types alone (`event.base`) with exactly the modifiers they
-- name (`cmd+shift+.` is the key of `.`, whatever shift makes of it, and `alt+8` the key of 8 with
-- alt held). A key that is no character is those keys, with shift and alt as the words say. An
-- event of another type is not, and nor is a dead press (`event.dead`, whose key is the name `dead`: ⌥E on
-- a US keyboard, ⇧3 on a Turkish one), which no keys read.
function keys.matches(event, words)
	local parsed = keys_of(words, "keys.matches", 2)
	if type(event) ~= "table" then
		error("keys.matches takes a key event, then keys, not a " .. type(event), 2)
	end
	local kind = event.type
	if kind ~= nil and kind ~= "key" and kind ~= "key_up" then
		return false
	end
	-- A key that types no character with the modifiers held is read by no keys.
	if event.dead == true then
		return false
	end
	local mods = event.mods
	if type(mods) ~= "table" then
		mods = {}
	end
	local key = event.key
	if type(key) ~= "string" then
		return false
	end
	for _, name in ipairs({ "control", "command" }) do
		if (mods[name] == true) ~= (parsed.mods[name] == true) then
			return false
		end
	end
	local shift = mods.shift == true
	local alt = mods.alt == true
	local names_shift = parsed.mods.shift == true
	local names_alt = parsed.mods.alt == true
	if utf8.len(key) ~= 1 or utf8.len(parsed.key) ~= 1 then
		-- A key that is no character (an arrow, enter, f5), on either side.
		return key == parsed.key and shift == names_shift and alt == names_alt
	end
	if names_shift or names_alt then
		local base = event.base
		if type(base) ~= "string" then
			base = key
		end
		return shift == names_shift and alt == names_alt and cased(base, SMALL) == cased(parsed.key, SMALL)
	end
	if cased(key, SMALL) ~= cased(parsed.key, SMALL) then
		return false
	end
	-- A character with no case is typed with shift on one keyboard and without it on another (`?` on
	-- every one, `/` on a Turkish one), and with alt on a third (`[` on a Turkish one): the shift
	-- that typed it is not one of its modifiers, nor the alt, in a press that is text.
	local caseless = key ~= " " and cased(key, SMALL) == key and cased(key, CAPITAL) == key
	local text = mods.command ~= true and mods.control ~= true
	return (not shift or caseless) and (not alt or (text and caseless))
end

-- The platform the labels are for: what the page said (`keys.set_platform`), else the host's
-- keyboard convention (`pencere.keyboard()`: "mac", "windows" or "linux"), else "mac".
function keys.platform()
	return platform_default()
end

-- Says the platform the labels are for, "mac", "windows", "linux" or "other": a page that knows
-- better than its host, or has a setting for it.
function keys.set_platform(name)
	if not MODIFIERS[name] then
		error(PLATFORMS .. tostring(name), 2)
	end
	platform = name
end

-- Says whether a Mac writes the keys that are not characters (Enter, Esc, Tab, Backspace, Delete,
-- Space, PageUp, PageDown, Home, End) as glyphs, for the whole page: false until a page says so.
function keys.set_symbols(on)
	if type(on) ~= "boolean" then
		error("keys.set_symbols takes true or false, not a " .. type(on), 2)
	end
	symbols = on
end

-- Whether a Mac writes those keys as glyphs.
function keys.symbols()
	return symbols
end

return keys
