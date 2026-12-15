-- @pencere/ui, the looks: the tokens every component is drawn with. Each is named for what it is
-- on the page (a surface, the ground of what is chosen, the ring of what has the keyboard) and is
-- said as a role of the theme (`raised1`, `selection`, `accent`, …) or a mix of roles, never as a
-- value: a component follows the theme the pane wears, light or dark, and the host keeps its words
-- readable on the grounds it names.
--
-- A page changes any of them: `ui.new({ theme = { chosen = "raised3", size = { row = 28 } } })`.
-- The sizes are points of the page, which the host draws as large as the terminal's own text is to
-- the kit's (12.5 points): they grow and shrink with the terminal's font. Two densities set them.

local alpha = pencere.alpha

local theme = {}

-- The sizes of each density, points: a row of a list, a bar (tabs, a sidebar's head), the status
-- bar, a control (a button, a field), the room inside a control, the gap between what is in a row,
-- and an icon.
local DENSITIES = {
	regular = { row = 24, bar = 36, status = 24, control = 26, pad = 10, gap = 6, icon = 15 },
	compact = { row = 22, bar = 30, status = 22, control = 22, pad = 8, gap = 4, icon = 13 },
}

-- The tokens that are tables of their own, which a page changes a member at a time; every other
-- token is one colour (and a colour made by `pencere.alpha` or `pencere.mix` is a table too).
local GROUPS = { size = true, text = true, radius = true, tones = true, elevation = true, moves = true }

local function defaults(density)
	return {
		density = density,
		size = table.clone(DENSITIES[density]),
		-- Text smaller than the page's own (which is the terminal's): a status bar, a badge.
		text = { small = 11.5, tiny = 10.5 },
		radius = { control = 6, card = 10, chip = 4 },
		-- How long a change of colour takes, seconds: the host moves it (`motion`).
		motion = 0.12,
		-- How a coming in, a going out and a slide go (the host moves them, and none moves where motion is
		-- reduced): `seconds` they take, `ease` ("out", "linear", "in-out" or "spring") and `rise`, how
		-- far a card stands off where it comes to rest while it comes and goes, points (0: it only
		-- fades). A modal, a dialog and a palette, a list that moves (`motion`) and a bar of progress
		-- that does are moved by it; a page says it otherwise for one of them with its own `motion`.
		moves = { seconds = 0.24, ease = "out", rise = 8 },
		-- How far in from the end of its box the words of a name that is cut are whole, points: 0 is the
		-- kit's own, two of the letters' widths.
		fade = 0,

		-- Grounds.
		surface = "raised1", -- a bar, a side panel
		popup = "raised2", -- a palette, a dialog, a menu's card
		chip = "raised3", -- a badge, a key cap
		line = "border", -- rules and the edges of cards
		control = alpha("foreground", 0.06), -- a button at rest
		control_hover = alpha("foreground", 0.1),
		control_press = alpha("foreground", 0.14),
		field = alpha("foreground", 0.05), -- the ground of a field of text
		hover = alpha("foreground", 0.05), -- a row the pointer is over
		press = alpha("foreground", 0.1),
		-- What is chosen, while its list has the keyboard and while it has not: the editor's own
		-- `colors.selection` and `colors.selection_blurred`.
		chosen = "selection",
		chosen_blurred = alpha("selection", 0.5),
		on = alpha("accent", 0.22), -- a toggle that is on
		match = alpha("warning", 0.3), -- what a search found: the editor's `colors.found`
		scrim = alpha("shadow", 0.25), -- the ground behind a dialog

		-- Words.
		ink = "foreground",
		ink_dim = "dim",
		ink_quiet = "quiet",

		-- The ring of what has the keyboard, drawn when the keyboard brought it there.
		ring = alpha("accent", 0.8),
		-- How thick it is, and how far it stands from what it rings (points): it is an outline, which
		-- takes no room. Inside a box that cuts what is outside it, it is drawn inside (`look.ring`).
		ring_width = 2,
		ring_gap = 1,
		-- Nothing: the colour a ring that is not drawn has, so that it fades in and out.
		clear = alpha("background", 0),
		-- The shadow a card casts.
		elevation = { dx = 0, dy = 18, blur = 48, color = alpha("shadow", 0.5) },

		-- What a tone of a badge, a banner, a toast is: a role of the theme.
		tones = { info = "accent", ok = "success", warn = "warning", bad = "error", quiet = "dim" },
	}
end

-- The tokens of `density` ("regular" or "compact"), with what `changes` says in place of them. An
-- error at the caller's `level` for a density or a token there is none of.
function theme.make(changes, density, level)
	density = density or "regular"
	if DENSITIES[density] == nil then
		error('a density is "regular" or "compact", not ' .. tostring(density), level + 1)
	end
	local tokens = defaults(density)
	if changes == nil then
		return tokens
	end
	if type(changes) ~= "table" then
		error("a theme is a table of tokens, not " .. type(changes), level + 1)
	end
	for name, value in changes do
		local mine = tokens[name]
		if mine == nil or name == "density" then
			error("a theme has no token " .. tostring(name), level + 1)
		end
		if GROUPS[name] then
			if type(value) ~= "table" then
				error("the theme's " .. name .. " is a table, not " .. type(value), level + 1)
			end
			for member, given in value do
				if name ~= "tones" and mine[member] == nil then
					error("the theme's " .. name .. " has no " .. tostring(member), level + 1)
				end
				mine[member] = given
			end
		else
			tokens[name] = value
		end
	end
	for _, name in { "seconds", "ease", "rise" } do
		local problem = theme.moves_problem(name, tokens.moves[name])
		if problem ~= nil then
			error("the theme's moves: " .. problem, level + 1)
		end
	end
	if type(tokens.fade) ~= "number" or not (tokens.fade >= 0) or tokens.fade == math.huge then
		error("the theme's fade is a number of points, none or more, not " .. tostring(tokens.fade), level + 1)
	end
	return tokens
end

local EASES = { out = true, linear = true, ["in-out"] = true, spring = true }

-- Why `value` is not what a motion's `name` (`seconds`, `ease` or `rise`) is, or nil where it is.
function theme.moves_problem(name, value)
	if name == "seconds" then
		if type(value) ~= "number" or not (value >= 0) or value == math.huge then
			return "the seconds of a motion are a number, none or more, not " .. tostring(value)
		end
	elseif name == "rise" then
		if type(value) ~= "number" or value ~= value or math.abs(value) == math.huge then
			return "the rise of a motion is a number of points, not " .. tostring(value)
		end
	elseif name == "ease" then
		if EASES[value] ~= true then
			return 'the ease of a motion is "out", "linear", "in-out" or "spring", not ' .. tostring(value)
		end
	end
	return nil
end

-- How a thing that comes, goes and slides moves: the theme's `moves`, and what `over` says in place
-- of any of it (`motion = true` for the theme's own, or a table with `seconds`, `ease` or `rise`).
-- An error at the caller's `level` for what is not one.
function theme.moves(tokens, over, level)
	local moves = tokens.moves
	if over == nil or over == true then
		return moves
	end
	if type(over) ~= "table" then
		error("a motion is true or a table of how it goes (seconds, ease, rise), not " .. tostring(over), (level or 1) + 1)
	end
	local merged = table.clone(moves)
	for name, value in over do
		if moves[name] == nil then
			error("a motion has no " .. tostring(name) .. ": it is seconds, ease or rise", (level or 1) + 1)
		end
		merged[name] = value
	end
	for _, name in { "seconds", "ease", "rise" } do
		local problem = theme.moves_problem(name, merged[name])
		if problem ~= nil then
			error(problem, (level or 1) + 1)
		end
	end
	return merged
end

-- The role a tone names (`"warn"` is `"warning"`), or the role itself where it is one.
function theme.tone(tokens, tone)
	return tokens.tones[tone] or tone
end

return theme
