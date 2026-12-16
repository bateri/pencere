-- @pencere/ui, the structure of a page: a tree, an edge that is dragged to size what is beside it, a
-- bar that says where things stand.
--
--   u:tree("files", { roots = { "src" }, children = list_of, item = describe, state = T })
--       -- select { key }, open { key, how }, expand { key, open }, context { key, at }
--   u:split("side", { state = { size = 240 }, min = 160, max = 520, first = side, second = main })
--       -- resize { size, final }, drawer { open }
--   u:status("status", { start = { { key = "branch", words = "main" } }, finish = { … } })   -- press { key }

local core = require("./core")
local lists = require("./lists")
local look = require("./look")
local theme = require("./theme")

local layout = pencere.layout
local alpha = pencere.alpha

local structure = {}

-- --- A tree ---------------------------------------------------------------------------------------------

-- The width of the cell each level of depth takes, points.
local INDENT = 12

-- The width and the height of the cell of a node's arrow, points.
local ARROW = 16

-- The rows of the tree as they stand now: `{ key, depth, parent, open }` for each node that is shown,
-- `open` being nil for a leaf (a node `children` says nothing of), true or false for one that has
-- children.
local function flatten(props, state)
	local rows, parent_of = {}, {}
	local function visit(key, depth, parent)
		local kids = props.children(key)
		local open = nil
		if kids ~= nil then
			open = state.expanded[key] == true
		end
		parent_of[key] = parent
		table.insert(rows, { key = key, depth = depth, parent = parent, open = open })
		if open then
			for _, child in kids do
				visit(child, depth + 1, key)
			end
		end
	end
	for _, root in props.roots do
		visit(root, 0, nil)
	end
	return rows, parent_of
end

-- The colour of the words of a node, and of its icon: the node's `tone` in both, `icon_tone` for the icon alone.
local function ink_of(t, shown)
	return shown.tone and theme.tone(t, shown.tone) or t.ink
end

local function icon_ink_of(t, shown)
	return shown.icon_tone and theme.tone(t, shown.icon_tone) or ink_of(t, shown)
end

-- A tree of what has children (files, symbols, a schema): `roots` are the keys of its top level,
-- `children(key)` the keys under one (nil for what has none; an empty list for a node whose children
-- the page has not read yet, which it reads when it hears `expand`), `item(key)` what to show of it:
-- `{ title, icon, tone, icon_tone, badge, hint }` and what a list's item has (`enabled`, `selectable`, `tip`, `carry`): `tone` colours the
-- icon and the words, and `icon_tone` the icon alone (the words keep the colour of their own: the icon says what kind the node is). `state` is `{ expanded, cursor }`: a set of the keys open and the
-- key chosen, the page's, so that what is open outlives the tree being drawn. A long tree builds the rows in
-- view as it is scrolled, as a list does; but at each frame it goes through every row it has (the top level,
-- and what is under each folder that is open), built or not, and asks `children` and `item` of each, for the
-- list reads an item's `selectable` and `enabled` where the cursor moves and places are counted.
--
-- The pointer chooses a row (`select`) and opens a folder with a press on it, on the one that is chosen already too, or on its arrow
-- (`expand { key, open }`), and opens what has no children with a second press (`open { key, how }`); the
-- right button asks for a menu (`context { key, at }`). With the keyboard (`key_map` maps others, as a list's):
-- the arrow keys, home, end and page up and down move (and where they move nowhere they are the page's, as a
-- list's), right opens a folder and goes into it, left
-- closes it and goes out of it, enter opens a file or toggles a folder. A folder that is `enabled = false` is neither
-- opened nor closed. `guides` (the default) draws a line down each level of depth.
-- `multi`, `drag` and `drop(item)` (the item as `item(key)` said it, with its `key`) are a list's, and the actions
-- `mark` and `move` its own; a drag has the card a list's has, of the node's icon and title.
-- `row(item, index, look)` makes what is in a row as a list's does, in place of the arrow, the guides and
-- the words the tree draws (`item` is what `item(key)` said, with its `key`; `look` has `level` and
-- `expanded` too), and `current` is the key of the item that is the page's current.
-- `arrows = false` leaves the arrow's cell out (a tree that says what is open by the icon of the item, which
-- the page chooses by what it keeps in `state.expanded`: a folder that is open and one that is shut), and
-- `indent` is how far in each level is, in points (12). `scrollbar` is `"auto"` (the system's) or `"none"`:
-- a tree with no bar. `content_width` is `"view"` (the
-- default: a row is as wide as the tree is, and the name is cut) or `"widest"`: a row is as wide as it is, and
-- the tree goes across to the end of the widest row it has built, as a list's does. `pad`, `inset` and `radius` are
-- those of the list it stands on (the room at the sides of a row's words, around the rows, and the corners of a row's ground).
-- `motion` is a list's (`true`, or a table of `seconds`, `ease`, `rise`, `color`, `place`, `enter`, `exit` and `set`): a node
-- that opens comes in, one that shuts goes out and the rows under slide, and the ground of a row follows the pointer.
local Tree = core.component("tree", {
	state = function()
		return { expanded = {}, cursor = nil, marks = {} }
	end,
	check = function(props)
		if type(props.roots) ~= "table" or type(props.children) ~= "function" then
			return "a tree has roots and a way to their children: tree(id, { roots = { key }, children = function(key) … end, item = … })"
		end
		if props.arrows ~= nil and type(props.arrows) ~= "boolean" then
			return "a tree's arrows is true or false: tree(id, { arrows = false })"
		end
		if props.indent ~= nil and (type(props.indent) ~= "number" or props.indent < 0) then
			return "a tree's indent is the points each level of depth goes in (a number, none or more)"
		end
		if props.multi ~= nil and type(props.multi) ~= "boolean" then
			return "a tree's multi is true or false: tree(id, { multi = true })"
		end
		if props.drag ~= nil and type(props.drag) ~= "boolean" then
			return "a tree's drag is true or false: tree(id, { drag = true, drop = function(item) return item.folder end })"
		end
		if props.drop ~= nil and type(props.drop) ~= "function" then
			return "a tree's drop is a function (item) that says whether a row takes what is dragged onto it"
		end
		return core.scrollbar_check(props, "a tree")
			or lists.content_width_check(props, "a tree")
			or lists.motion_check(props, "a tree")
	end,
	view = function(u, id, props, state)
		local t = u.theme
		state.expanded = state.expanded or {}
		local flat = flatten(props, state)
		local at = {}
		for index, row in flat do
			at[row.key] = row
			row.index = index
			local shown = props.item and props.item(row.key) or { title = tostring(row.key) }
			row.shown = shown
			row.label = shown.title or tostring(row.key)
			row.expanded = row.open
			row.level = row.depth + 1
			row.enabled, row.selectable, row.tip, row.carry = shown.enabled, shown.selectable, shown.tip, shown.carry
			if props.row ~= nil then
				-- What the page's row is given of the item: the item, and its key where it does not say it.
				row.item = table.clone(shown)
				row.item.key = row.item.key or row.key
			end
		end
		state.flat = flat
		local guides = props.guides ~= false
		local arrows = props.arrows ~= false
		local indent = props.indent or INDENT
		-- The guide of a level goes through the middle of what the node above starts with: its arrow, or
		-- its icon where the tree has no arrows.
		local lead = arrows and ARROW or (t.size.icon - 1)
		local guide_at = math.max(math.min(lead / 2 - 0.5, indent - 1), 0)
		return pencere.div():grow(1):min_h(0):child(u:list(u:part(id, "list"), {
			items = flat,
			state = state,
			height = props.height,
			key_map = props.key_map,
			role = "treeitem",
			container_role = "tree",
			container_name = "Tree",
			scrollbar = props.scrollbar,
			content_width = props.content_width,
			motion = props.motion,
			multi = props.multi,
			drag = props.drag,
			drop = props.drop ~= nil and function(row)
				local item = table.clone(row.shown)
				item.key = item.key or row.key
				return props.drop(item)
			end or nil,
			card = function(row)
				local shown = row.shown
				return {
					icon = shown.icon ~= nil and look.icon(shown.icon, 15, icon_ink_of(t, shown)) or nil,
					title = row.label,
				}
			end,
			current = props.current,
			pad = props.pad,
			inset = props.inset,
			radius = props.radius,
			positions = false,
			row = function(row, index, look_of)
				if props.row ~= nil then
					return props.row(row.item, index, look_of)
				elseif row.selectable == false then
					return lists.heading_words(t, { key = row.key, title = row.label })
				end
				local shown = row.shown
				local line = pencere.div():row():items_center():w_full():h_full()
				for _ = 1, row.depth do
					-- (an arrow is a cell of ARROW points, and a level a cell of `indent`, from the same edge).
					line:child(
						pencere.div():w(indent):h_full():no_shrink():row():pl(guide_at):child(
							guides and pencere.div():w(1):h_full():bg(alpha(t.line, 0.6)) or pencere.div()
						)
					)
				end
				if arrows then
					local chevron = pencere.div():size(ARROW, ARROW):no_shrink():items_center():justify_center()
					if row.open ~= nil then
						if row.enabled ~= false then
							chevron:press(u:part(id, "chevron", row.key))
								:role("button")
								:label((row.open and "Collapse " or "Expand ") .. row.label)
						end
						chevron:child(look.glyph(row.open and "chevron_down" or "chevron_right", 12, t.ink_dim))
					end
					line:child(chevron)
				end
				local ink = ink_of(t, shown)
				if shown.icon ~= nil then
					line:child(pencere.div():mr(6):no_shrink():child(look.icon(shown.icon, t.size.icon - 1, icon_ink_of(t, shown))))
				end
				line:child(pencere.text(row.label):color(ink):truncate("fade", look.fade(t)):grow(1):min_w(0))
				if shown.hint ~= nil then
					line:child(pencere.text(shown.hint):text_size(t.text.small):color(t.ink_quiet):no_shrink():ml(6))
				end
				if shown.badge ~= nil then
					line:child(pencere.div():ml(6):no_shrink():child(u:badge(shown.badge, { tone = shown.badge_tone })))
				end
				return line
			end,
		}))
	end,
	click = function(u, id, props, state, part, key)
		if part ~= "chevron" then
			return nil
		end
		local open = not (state.expanded[key] == true)
		state.expanded[key] = open or nil
		return true, { kind = "expand", key = key, open = open }
	end,
	key = function(u, id, props, state, event)
		local name = lists.key_name(props, event)
		local flat = state.flat or {}
		local at = nil
		for index, row in flat do
			if row.key == state.cursor then
				at = index
			end
		end
		if at == nil or (name ~= "left" and name ~= "right") then
			return nil
		end
		local row = flat[at]
		local list = u.mounts[u:name(id, "list")]
		if name == "right" then
			if row.open == false and row.enabled ~= false then
				state.expanded[row.key] = true
				return true, { kind = "expand", key = row.key, open = true }
			elseif row.open and flat[at + 1] and flat[at + 1].parent == row.key and flat[at + 1].selectable ~= false then
				state.cursor = flat[at + 1].key
				return true, { kind = "select", key = state.cursor, how = "key" }
			end
			return false
		end
		if row.open and row.enabled ~= false then
			state.expanded[row.key] = nil
			return true, { kind = "expand", key = row.key, open = false }
		elseif row.parent ~= nil then
			-- Out to the folder this one is in, unless that is a heading, where the cursor does not stop.
			for _, above in flat do
				if above.key == row.parent and above.selectable ~= false then
					state.cursor = row.parent
					return true, { kind = "select", key = row.parent, how = "key" }
				end
			end
		end
		return false
	end,
	action = function(u, id, props, state, act)
		local part = u:part_of(act.from)
		if part == nil or part.mount ~= id or part.part ~= "list" then
			return nil
		end
		local row = nil
		for _, candidate in state.flat or {} do
			if candidate.key == act.key then
				row = candidate
			end
		end
		if act.kind == "select" then
			if act.how == "pointer" and row ~= nil and row.open ~= nil and row.enabled ~= false then
				-- A press on a folder opens or closes it, the one that is chosen already as well.
				local open = not (state.expanded[row.key] == true)
				state.expanded[row.key] = open or nil
				return true, { kind = "expand", key = row.key, open = open }
			end
			return true, { kind = "select", key = act.key, how = act.how }
		elseif act.kind == "open" then
			if row ~= nil and row.open ~= nil and act.how == "key" then
				local open = not (state.expanded[row.key] == true)
				state.expanded[row.key] = open or nil
				return true, { kind = "expand", key = row.key, open = open }
			elseif row ~= nil and row.open ~= nil then
				return true
			end
			return true, { kind = "open", key = act.key, how = act.how, with = act.with }
		elseif act.kind == "context" then
			return true, { kind = "context", key = act.key, at = act.at }
		elseif act.kind == "mark" then
			return true, { kind = "mark", marked = act.marked, key = act.key, how = act.how }
		elseif act.kind == "move" then
			return true, { kind = "move", keys = act.keys, target = act.target, copy = act.copy, into = act.into }
		end
		return true
	end,
})
structure.tree = Tree

-- --- An edge that sizes ----------------------------------------------------------------------------------

local GRIP = 7
local STEP = 16

-- Two panes side by side and an edge between them that the person drags to size one: `first` and
-- `second` are elements; `side` ("start", the default, or "end") is the one that has the width,
-- `state.size` points (240 unless `default` says), between `min` and `max`. It says `resize { size, final }`:
-- `final = false` as the edge goes, `final = true` when it is let go after it went, and for each step of
-- the arrow keys (the page keeps the size where it keeps its settings, when `final`); a press on the edge
-- that does not move it says nothing; a press within three points of the line holds the edge on either side of
-- it, whichever pane is the sized one. The arrow keys on the edge size it by sixteen points, as a window splitter does. Under
-- `narrow_below` points of page the sized pane leaves the row: `second` has all of it, and the sized
-- pane comes over it with a scrim behind it while `state.drawer` is true (the page opens it, the scrim
-- and escape say `drawer { open = false }`). The drawer is as wide as the pane is, and no wider than
-- `drawer_width` points (nor than the page less forty): a pane sized wide for a page that has the room is
-- not the sheet that comes over a narrow one. The drawer is a modal dialog named by `label`: the keyboard
-- goes into it and stays there, the page behind it is not read, and the keyboard goes back where it was
-- when it closes. As the pointer takes the edge to `min` or `max` the reply
-- carries a vibration, once as it gets there (not while it stays, nor from the keys): `haptic` is a
-- ready pattern's name or a pattern of the page's own ("tick" where it says nothing), `false` for none.
local Split = core.component("split", {
	state = function(props)
		return { size = props.default or 240, drawer = false }
	end,
	check = function(props)
		if props.first == nil or props.second == nil then
			return "a split has two panes: split(id, { first =, second =, label = })"
		end
		if type(props.label) ~= "string" then
			return "the edge of a split says what it sizes in words: split(id, { label = \"Sidebar width\" })"
		end
		if props.drawer_width ~= nil and (type(props.drawer_width) ~= "number" or not (props.drawer_width > 0)) then
			return "a split's drawer_width is a number of points above nothing: split(id, { drawer_width = 320 })"
		end
		return core.haptic_check(props.haptic, "a split")
	end,
	view = function(u, id, props, state)
		local t = u.theme
		local min, max = props.min or 120, props.max or 640
		state.size = math.min(math.max(state.size or 240, min), max)
		local at_start = props.side ~= "end"
		local sized = at_start and props.first or props.second
		local other = at_start and props.second or props.first
		local narrow = props.narrow_below ~= nil and u.size.w < props.narrow_below
		local root = pencere.div():id(id):row():size_full():min_h(0):min_w(0)
		if narrow then
			root:child(other)
			if state.drawer then
				-- A modal dialog, as a sheet is: the keyboard goes into it and stays (not into the page of the
				-- split that is behind it), and the page behind it is not read.
				u:layer(id, { within = u:name(id, "drawer") })
				local card = pencere.div()
					:id(u:part(id, "card"))
					:role("dialog")
					:label(props.label)
					:command(core.DISMISS, "Close")
					:h_full()
					:w(math.min(state.size, props.drawer_width or math.huge, u.size.w - 40))
					:no_shrink()
					:bg(t.surface)
					:border(1, t.line)
					:shadow(0, 0, 24, alpha("shadow", 0.4))
					:motion({ seconds = 0.16, enter = { opacity = 0, dx = at_start and -16 or 16, seconds = 0.16 } })
					:child(sized)
				local drawer = pencere.div():id(u:name(id, "drawer")):overlay():inset(0, 0, 0, 0):row():layer(true)
				if not at_start then
					drawer:justify_end()
				end
				local scrim = pencere.div():absolute():inset(0, 0, 0, 0):press(u:part(id, "scrim")):role("none"):bg(t.scrim)
				drawer:child(scrim):child(card)
				root:child(drawer)
			end
			return root
		end
		local pane = pencere.div():w(state.size):h_full():no_shrink():min_h(0):clip():child(sized)
		local held = u.capture ~= nil and u.capture.mount == id
		local over = u:hovered(u:name(id, "handle")) or u:hovered(u:name(id, "grip")) or held
		-- What is between the panes is a line of a point and no more: the panes touch it. The edge that is
		-- pressed is a box of GRIP points laid over the line (in it, by the side of both panes, taking no
		-- room), as the edge of a column of a grid is; it is in the line, so that a screen reader and the
		-- keyboard find it between the panes.
		local line = pencere.div():w(1):h_full():no_shrink():bg(t.line)
		local handle = pencere.div()
			:press(u:part(id, "handle"))
			:focusable()
			:role("slider")
			:label(props.label)
			:value(string.format("%d pt", state.size))
			:absolute()
			:inset(0, -(GRIP - 1) / 2, 0, nil)
			:w(GRIP)
			:row()
			:items_center()
			:justify_center()
		if over then
			handle:child(pencere.div():w(2):h_full():bg(t.ring):motion({ seconds = t.motion, color = true }))
		end
		if u:focus_visible(u:name(id, "handle")) then
			handle:bg(alpha("accent", 0.2))
		end
		line:child(handle)
		-- The grip is in the line, between the panes, where a screen reader and the keyboard find it; the
		-- pane after the line is drawn over the part of it that lies on that pane. A box that is there
		-- for the pointer alone, last in that pane so that nothing is over it, holds that part (the rest
		-- of the grip is in front of the pane before the line, and of the line): a press within the grip's
		-- reach of the line holds the edge, whichever of the panes is the sized one, and does not go to what
		-- the pane has there. It is read by no one and is not on the keyboard's way.
		local strip = pencere.div()
			:absolute()
			:inset(0, nil, 0, 0)
			:w((GRIP - 1) / 2)
			:role("none")
			:press(u:part(id, "grip"))
		local rest = pencere.div():grow(1):min_w(0):h_full():min_h(0):child(other)
		if at_start then
			rest:child(strip)
			root:child(pane):child(line):child(rest)
		else
			pane:child(strip)
			root:child(rest):child(line):child(pane)
		end
		return root
	end,
	press = function(u, id, props, state, part, _, event)
		if (part == "handle" or part == "grip") and event.button == "left" then
			state.origin = state.size
			state.moved = nil
			-- An edge pressed at a limit has not reached it by being dragged: no vibration for the push.
			state.limited = state.size <= (props.min or 120) or state.size >= (props.max or 640)
			-- The box that is there for the pointer alone is not what the keyboard goes to: the edge is.
			return part == "grip" and u:focus(u:name(id, "handle")) or false, nil, true
		elseif part == "handle" or part == "grip" then
			return false
		end
		return nil
	end,
	drag = function(u, id, props, state, part, _, at)
		if (part ~= "handle" and part ~= "grip") or state.origin == nil then
			return nil
		end
		local min, max = props.min or 120, props.max or 640
		local wanted = state.origin + (props.side == "end" and -at.dx or at.dx)
		local size = math.min(math.max(wanted, min), max)
		local touch
		state.limited, touch = core.limit_touch(state.limited, wanted <= min or wanted >= max, props.haptic)
		if size == state.size then
			return touch or false
		end
		state.size = size
		state.moved = true
		return touch and pencere.merge(touch, true) or true, { kind = "resize", size = size, final = false }
	end,
	release = function(u, id, props, state, part)
		if (part ~= "handle" and part ~= "grip") or state.origin == nil then
			return nil
		end
		state.origin = nil
		state.limited = nil
		if not state.moved then
			return false
		end
		state.moved = nil
		return true, { kind = "resize", size = state.size, final = true }
	end,
	cursor = function(_, _, _, _, part)
		if part == "handle" or part == "grip" then
			return "resize_horizontal"
		end
		return nil
	end,
	click = function(_, _, _, state, part)
		if part == "scrim" then
			state.drawer = false
			return true, { kind = "drawer", open = false }
		end
		return nil
	end,
	dismiss = function(_, _, _, state)
		state.drawer = false
		return true, { kind = "drawer", open = false }
	end,
	key = function(u, id, props, state, event, part)
		if part ~= "handle" then
			return nil
		end
		local mods = event.mods or {}
		if mods.command or mods.control or mods.alt then
			return nil
		end
		local grow = (event.key == "right") == (props.side ~= "end")
		if event.key ~= "left" and event.key ~= "right" then
			return nil
		end
		local size = math.min(math.max(state.size + (grow and STEP or -STEP), props.min or 120), props.max or 640)
		if size == state.size then
			return false
		end
		state.size = size
		return true, { kind = "resize", size = size, final = true }
	end,
})
structure.split = Split

-- --- A status bar -------------------------------------------------------------------------------------------

-- How wide an item is guessed to be before the bar has seen it, points: the words as a guess, an icon,
-- and the room around. An item that says its `width` is that wide; a word of a terminal's cells is a
-- column, which is more than a word of a font is.
local function guess_of(item)
	if item.width ~= nil then
		return item.width
	end
	local letter = look.in_cells() and 8 or 6.6
	local width = 16
	if item.icon ~= nil then
		width += 18
	end
	if type(item.words) == "string" then
		width += utf8.len(item.words) * letter
	elseif type(item.words) == "number" then
		width += #tostring(item.words) * letter
	else
		width += 60
	end
	return width
end

-- What an item that `shrink`s counts for where the bar decides what goes: the least it is cut to.
local SHRINK_LEAST = 56

-- The order the items are looked at in, for those of one priority: the last of `finish` goes first.
local ORDER = { "finish", "center", "start" }

-- How wide an item is to the bar: what it says, else what the bar measured of it when it last drew it
-- (also when its words have changed since: the bar sees how much, once it has drawn them), else the guess.
local function width_of(state, item)
	local width = item.width or state.seen[item.key] or guess_of(item)
	if item.shrink then
		width = math.min(width, SHRINK_LEAST)
	end
	return width
end

-- The groups of items of `props`, by the name of the side.
local function sides_of(props)
	return { start = props.start or {}, center = props.center or {}, finish = props.finish or {} }
end

-- The items that have no room in `room` points: those of the least priority go first, and with each
-- the items of its group.
local function dropped_of(state, props, room)
	local sides = sides_of(props)
	local total = 24
	for _, name in ORDER do
		for _, item in sides[name] do
			total += width_of(state, item)
		end
	end
	local dropped = {}
	local function drop(item)
		if not dropped[item] then
			dropped[item] = true
			total -= width_of(state, item)
		end
	end
	while total > room do
		local worst, worst_priority = nil, math.huge
		for _, name in ORDER do
			local group = sides[name]
			for index = #group, 1, -1 do
				local item = group[index]
				local priority = item.priority or 5
				if not dropped[item] and priority < worst_priority then
					worst, worst_priority = item, priority
				end
			end
		end
		if worst == nil then
			break
		end
		drop(worst)
		if worst.group ~= nil then
			for _, name in ORDER do
				for _, item in sides[name] do
					if item.group == worst.group then
						drop(item)
					end
				end
			end
		end
	end
	return dropped
end

-- A bar of what stands where: `start` (before), `center` and `finish` (after) are lists of items `{ key,
-- words, icon, tip, keys, priority, press, tone, width, shrink, group }`. An item with `press` answers the
-- pointer (`press { key }`) and is a button to a screen reader. Where the page is too narrow for all of
-- them, the items of the least `priority` (5 unless said; the higher stays) go first, and then, among
-- those, the last of `finish`, then `center`, then `start`; the items that say the same `group` go
-- together, whichever of them is the first to. An item that `shrink`s (its words are a text) is cut
-- short at its end, where the words thin out, before it is let go, and says its words in its tip where it
-- says none. How wide an item is, the bar guesses from its words' length until it has drawn it: it
-- measures what it drew, and is drawn again where that is not what it guessed (an item whose words are an
-- element says its `width`, points, for the guess to be right). An item the bar lets go before it ever
-- drew it stays as guessed: only what is drawn is measured.
local Status = core.component("status", {
	state = function()
		return { seen = {}, dropped = {} }
	end,
	check = function(props)
		for _, group in { props.start or {}, props.center or {}, props.finish or {} } do
			for _, item in group do
				if item.key == nil then
					return "an item of a status bar has a key: { key = \"branch\", words = \"main\" }"
				end
			end
		end
		return nil
	end,
	view = function(u, id, props, state)
		local t = u.theme
		local sides = sides_of(props)
		local dropped = dropped_of(state, props, state.room or u.size.w)
		state.dropped = dropped
		local function item_of(item)
			local tone = item.tone and theme.tone(t, item.tone) or t.ink_dim
			local name = u:name(id, "item", item.key)
			local cell = pencere.div():id(name):row():items_center():gap(5):h_full():px(8):color(tone):text_size(t.text.small)
			if item.shrink then
				cell:min_w(0)
			else
				cell:no_shrink()
			end
			if item.icon ~= nil then
				cell:child(look.icon(item.icon, t.size.icon - 3, tone))
			end
			local words = item.words
			if type(words) == "string" or type(words) == "number" then
				words = pencere.text(words)
				if item.shrink then
					words:truncate("fade", look.fade(t)):min_w(0)
				end
			end
			cell:child(words)
			if item.press then
				local part = u:part(id, "item", item.key)
				cell:press(part):role("button"):label(tostring(type(item.words) == "string" and item.words or item.key))
				if u:hovered(part) then
					cell:bg(t.hover)
				end
				cell:motion({ seconds = t.motion, color = true })
			end
			u:tip(cell, item.tip or (item.shrink and type(item.words) == "string" and item.words or nil), item.keys)
			return cell
		end
		local function group_of(name)
			local row = pencere.div():row():items_center():h_full()
			for _, item in sides[name] do
				if not dropped[item] then
					row:child(item_of(item))
					-- A group with an item that shrinks may be narrower than its items are; one with none is as wide
					-- as they are, as it was.
					if item.shrink then
						row:min_w(0)
					end
				end
			end
			return row
		end
		-- Three columns, the middle as wide as its group and the other two sharing what is left: the
		-- middle group is in the middle of the bar where there is room for it (a wide group at a side
		-- pushes it, as `1fr auto 1fr` does in a style sheet), and the last stands at the end.
		return pencere.div()
			:grid({ pencere.fr(1), "auto", pencere.fr(1) })
			:grid_rows({ pencere.fr(1) })
			:items_center()
			:h(t.size.status)
			:w_full()
			:bg(t.surface)
			:px(4)
			:child(group_of("start"))
			:child(group_of("center"))
			:child(group_of("finish"):justify_end())
	end,
	click = function(_, _, _, _, part, key)
		if part ~= "item" then
			return nil
		end
		return true, { kind = "press", key = key }
	end,
	-- The bar was laid out: how wide it is and how wide what it drew is, as laid out. Where that changes
	-- what goes, it is drawn again.
	settle = function(u, id, props, state)
		local changed = false
		local box = layout.bounds(id)
		if box ~= nil and (state.room == nil or math.abs(state.room - box.w) > 0.5) then
			state.room = box.w
			changed = true
		end
		local sides = sides_of(props)
		local live = {}
		for _, name in ORDER do
			for _, item in sides[name] do
				live[item.key] = true
				local words = item.words
				if not state.dropped[item] and not item.shrink and item.width == nil and (type(words) == "string" or type(words) == "number") then
					local cell = layout.bounds(u:name(id, "item", item.key))
					local seen = state.seen[item.key]
					if cell ~= nil and (seen == nil or math.abs(seen - cell.w) > 0.5) then
						state.seen[item.key] = cell.w
						changed = true
					end
				end
			end
		end
		-- What was measured of an item that is no more (its key changes with what it says, a file's name) goes.
		for key in state.seen do
			if not live[key] then
				state.seen[key] = nil
			end
		end
		if not changed then
			return false
		end
		local now = dropped_of(state, props, state.room or u.size.w)
		for item in now do
			if not state.dropped[item] then
				state.dropped = now
				return true
			end
		end
		for item in state.dropped do
			if not now[item] then
				state.dropped = now
				return true
			end
		end
		return false
	end,
})
structure.status = Status

return structure
