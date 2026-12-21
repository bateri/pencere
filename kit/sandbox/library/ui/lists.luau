-- @pencere/ui, the lists: rows the person goes through with the keys and the pointer, a palette that
-- finds one among many, the completions that stand by a caret.
--
--   u:list("results", { items = rows, state = L, row = function(item, index, look) … end })
--       -- select { key }, open { key, how }, context { key, at }, mark { marked }, need { first, last }
--   u:palette("palette", { items = cmds:items(), state = P, label = "Command palette" })
--       -- pick { item }, query { text }, back, dismiss
--   u:picker("labels", { anchor = "labels-chip", items = labels, multi = true, state = P, label = "Labels" })
--       -- toggle { item, on } (pick { item } of one), query { text }, dismiss
--   u:completions("complete", { editor = "doc", items = found, state = C })        -- pick { item }, dismiss

local core = require("./core")
local theme = require("./theme")
local fuzzy = require("@pencere/fuzzy")
local keys = require("@pencere/keys")
local layers = require("./layers")
local glyphs = require("./look")

local layout = pencere.layout
local alpha = pencere.alpha

local lists = {}

-- --- The arithmetic of a list ----------------------------------------------------------------------------

local function key_of(props, item)
	if props.key ~= nil then
		return props.key(item)
	end
	return item.key
end

-- The place of the item with `key`, nil where none has it.
local function index_of(props, count, key)
	if key == nil then
		return nil
	end
	local items = props.items
	for index = 1, count do
		local item = items[index]
		if item ~= nil and key_of(props, item) == key then
			return index
		end
	end
	return nil
end

-- The headings among a list's items (`selectable = false`), for a row's place in the list to count only the
-- rows that are one: `{ before[index], total }`, or none where the list has no heading. Read once for the
-- items a render gave, and not at all for a list whose rows are read as they are shown (`count`: the page
-- has not read the rows that are not shown, so that it is not known how many of them are headings).
local heading_counts = setmetatable({}, { __mode = "k" })
local function headings_of(props)
	if props.count ~= nil then
		return nil
	end
	local kept = heading_counts[props]
	if kept == nil then
		local before, total = {}, 0
		for index, item in props.items do
			if item.selectable == false then
				total += 1
			end
			before[index] = total
		end
		kept = { counts = total > 0 and { before = before, total = total } or false }
		heading_counts[props] = kept
	end
	return kept.counts or nil
end

local function count_of(props)
	return props.count or #props.items
end

-- Whether the cursor may be on `item`: a heading (`selectable = false`) is no row the cursor stops on, the
-- keys go past it and a press on it chooses nothing. A row the page has not read yet is one.
local function selectable(item)
	return item == nil or item.selectable ~= false
end

-- Whether `item` may be opened or marked: one that is `enabled = false` holds the cursor, as a listbox's
-- option that is turned off can be reached and cannot be chosen, and is neither.
local function enabled(item)
	return item == nil or item.enabled ~= false
end

-- The key of the first of `items` that the cursor may be on (each has a `key`), nil where none is.
local function first_selectable(items)
	for _, item in items do
		if selectable(item) then
			return item.key
		end
	end
	return nil
end
lists.first_selectable = first_selectable

-- --- What is marked, marked in a range, and dragged ---------------------------------------------------------

-- The keys marked, in the order of the rows the page has read (and those of rows it has not, after them).
local function marked_in_order(props, state)
	local marked, seen = {}, {}
	for index = 1, count_of(props) do
		local item = props.items[index]
		if item ~= nil then
			local key = key_of(props, item)
			if state.marks[key] then
				table.insert(marked, key)
				seen[key] = true
			end
		end
	end
	for key in state.marks do
		if not seen[key] then
			table.insert(marked, key)
		end
	end
	return marked
end

-- Marks the rows from the anchor (the row the cursor was on when the range began: `state.anchor`, or the
-- cursor where there is none) to the place `to`, and only those, as a shift held with a press or a key does:
-- a heading and a row that is `enabled = false` are not marked.
local function mark_range(props, state, to)
	local count = count_of(props)
	local from = index_of(props, count, state.anchor) or index_of(props, count, state.cursor) or to
	if state.anchor == nil or index_of(props, count, state.anchor) == nil then
		local first = props.items[from]
		state.anchor = first ~= nil and key_of(props, first) or nil
	end
	for key in state.marks do
		state.marks[key] = nil
	end
	for index = math.min(from, to), math.max(from, to) do
		local item = props.items[index]
		if item ~= nil and selectable(item) and enabled(item) then
			state.marks[key_of(props, item)] = true
		end
	end
end

-- What a row (or a tile) says of being chosen to a screen reader and in the page's reading: it is `selected`
-- where it is marked and where the cursor is on it, as it is drawn. A command is done to the rows marked where
-- there are any, so the row the cursor is on says that it is not one of them.
local function say_chosen(element, props, state, chosen, marked)
	element:selected(chosen or marked)
	if chosen and not marked and props.multi and next(state.marks) ~= nil then
		element:description("not marked")
	end
	return element
end

-- The keys that a drag of the row `key` takes: the rows marked where it is one of them, and itself otherwise.
local function dragged_keys(props, state, key)
	if props.multi and state.marks[key] then
		return marked_in_order(props, state)
	end
	return { key }
end

-- What came of a row put down on another, as `move { keys, target, copy }`: `copy` where the alt key was held as
-- it came up; false (taken, nothing done) where the row it came down on takes no drop, or is one of those dragged.
local function move_action(props, state, source, target, event)
	local count = count_of(props)
	local at = index_of(props, count, target)
	local item = at and props.items[at]
	if item == nil or props.drop == nil or not enabled(item) or not selectable(item) or not props.drop(item) then
		return false
	end
	local keys = dragged_keys(props, state, source)
	for _, key in keys do
		if key == target then
			return false
		end
	end
	local mods = event and event.mods or {}
	return true, { kind = "move", keys = keys, target = target, copy = mods.alt == true }
end

-- The name a page knows the list `mount` by: its own, or the tree's that it is the list of.
local function page_name(u, mount)
	local made = u.mounts[mount]
	local holder = made ~= nil and made.parent ~= nil and u.mounts[made.parent] or nil
	if holder ~= nil and holder.name == "tree" then
		return holder.id
	end
	return mount
end

-- Whether what is under a drag takes the rows dragged: a row of a list, or an element the page made a target (a part of
-- another component that is no row, a tab, takes nothing of a list's).
local function takes_drop(u, name)
	if name == nil then
		return false
	end
	local part = u:part_of(name)
	return part == nil or part.part == "row" or part.part == "tile"
end

-- What came of a row of the list `id` (`part_name`: "row" or "tile") put down on `dropped.target`, whatever it is: a row
-- of its own is `move_action`'s; a row of another list is `move { keys, target = its key, into = { list, key }, copy }`,
-- and anything else on the page that takes a drop is `move { keys, target = its name, copy }`, which the page marked and
-- draws. Nil where what was dragged is not a row of this list; false (taken, nothing done) where it came down on nothing
-- that takes it.
local function dropped_on(u, id, props, state, dropped, event, part_name)
	local source = u:part_of(dropped.source)
	if not props.drag or source == nil or source.mount ~= id or source.part ~= part_name then
		return nil
	end
	if dropped.target == nil then
		return false
	end
	local target = u:part_of(dropped.target)
	if target ~= nil and target.mount == id then
		if target.part ~= part_name then
			return false
		end
		return move_action(props, state, source.key, target.key, event)
	end
	-- A part of another component that is no row (a tab, a button) is not the page's to take a drop: only a name the page
	-- made (`drop_target(name)`) is `target`.
	if not takes_drop(u, dropped.target) then
		return false
	end
	local mods = event and event.mods or {}
	local action = { kind = "move", keys = dragged_keys(props, state, source.key), target = dropped.target, copy = mods.alt == true }
	if target ~= nil then
		action.target = target.key
		action.into = { list = page_name(u, target.mount), key = target.key }
	end
	return true, action
end

-- What a press on the row `key` (or the tile) does where it chooses, marks, opens or asks for a menu: the
-- reply and the action. The shift key held marks the rows from the anchor to it (`multi`); command or control
-- marks or unmarks it alone; either way the anchor is the row.
local function press_on(props, state, key, event)
	local mods = event.mods or {}
	local at = index_of(props, count_of(props), key)
	local item = at and props.items[at]
	if event.button == "right" then
		state.cursor = key
		return true, { kind = "context", key = key, at = { x = event.x, y = event.y } }
	elseif event.button ~= "left" then
		return false
	end
	if (mods.command or mods.control) and props.multi and enabled(item) then
		state.marks[key] = (not state.marks[key]) or nil
		state.anchor = key
		local marked = {}
		for marked_key in state.marks do
			table.insert(marked, marked_key)
		end
		return true, { kind = "mark", marked = marked }
	end
	if mods.shift and props.multi and at ~= nil and enabled(item) and selectable(item) then
		mark_range(props, state, at)
		state.cursor = key
		return true, { kind = "mark", marked = marked_in_order(props, state), key = key, how = "range" }
	end
	state.cursor = key
	state.anchor = key
	if event.count == 2 and enabled(item) then
		return true, { kind = "open", key = key, how = "pointer" }
	end
	-- The press is the choice, on the row chosen already too (where the cursor follows the pointer,
	-- the row is chosen before the press comes, and a palette would pick only at a second press
	-- otherwise).
	return true, { kind = "select", key = key, how = "pointer" }
end

-- What a key that moved the cursor is, where `multi` and the
-- shift key are held: the rows from the anchor to the cursor marked, as `mark { marked, key, how = "range" }`;
-- and where no shift is held the anchor goes with the cursor.
local function range_after(props, state, event, was)
	if not props.multi or state.cursor == nil then
		return nil
	end
	local mods = event.mods or {}
	if not mods.shift then
		state.anchor = state.cursor
		return nil
	end
	state.anchor = state.anchor or was
	local to = index_of(props, count_of(props), state.cursor)
	if to == nil then
		return nil
	end
	mark_range(props, state, to)
	return { kind = "mark", marked = marked_in_order(props, state), key = state.cursor, how = "range" }
end

-- The parts of a list's `motion` that say whether a row does one thing or not.
local ROW_MOVES = { color = true, place = true, enter = true, exit = true }

-- The mistake of a list's `motion`, in words, or nil: `false` (the default) or `true` (the theme's `moves`),
-- or a table of `seconds`, `ease` and `rise` and, each true or false, `color`, `place`, `enter` and `exit`,
-- and `set`, the string or the number that says which set the rows are of.
local function motion_check(props, what)
	local motion = props.motion
	if motion == nil or type(motion) == "boolean" then
		return nil
	end
	local say = " (" .. what .. "'s motion is false, true or a table: { seconds =, ease =, rise =, color =, place =, enter =, exit =, set = })"
	if type(motion) ~= "table" then
		return "a motion is not " .. type(motion) .. say
	end
	for name, value in motion do
		if ROW_MOVES[name] then
			if type(value) ~= "boolean" then
				return "the " .. name .. " of a motion is true or false, not " .. type(value) .. say
			end
		elseif name == "set" then
			if (type(value) ~= "string" and type(value) ~= "number") or value ~= value then
				return "the set of a motion is a string or a number (the folder the rows are of), not " .. tostring(value) .. say
			end
		elseif name == "seconds" or name == "rise" or name == "ease" then
			local problem = theme.moves_problem(name, value)
			if problem ~= nil then
				return problem .. say
			end
		else
			return "a motion has no " .. tostring(name) .. say
		end
	end
	return nil
end

-- How long, seconds, the row that took the place of a placeholder is one that was there, and how many renders
-- after the placeholder was drawn that row may be drawn in.
local UNREAD_FOR = 0.5
local UNREAD_RENDERS = 2

-- How a row of a list that moves does it (`motion`), as the `motion` of an element, or nil where the list does
-- not: the theme's `moves` for how long and how, and a row that comes fades in from above by half the
-- `rise`, one that goes fades out below by as much, the others slide to their place, and the ground of a
-- row (what is chosen, marked or under the pointer) follows the change as the row does. `settled` is a row
-- that takes the place of one the page had not read yet: it does not come in, it was there.
local function row_motion(t, props, settled)
	local motion = props.motion
	if motion == nil or motion == false then
		return nil
	end
	local parts = { color = true, place = true, enter = true, exit = true }
	local over = nil
	if motion ~= true then
		over = {}
		for name, value in motion do
			if ROW_MOVES[name] then
				parts[name] = value
			elseif name ~= "set" then
				over[name] = value
			end
		end
	end
	local moves = theme.moves(t, over, 3)
	local made = { seconds = moves.seconds, ease = moves.ease, color = parts.color, place = parts.place }
	if parts.enter and not settled then
		made.enter = { opacity = 0, dy = -moves.rise / 2, seconds = moves.seconds }
	end
	if parts.exit then
		made.exit = { opacity = 0, dy = moves.rise / 2, seconds = moves.seconds }
	end
	return made
end

-- The word that says which set the rows of a list (or a tree, or tiles) are of, from `motion.set` and what else
-- changes what the rows are laid out as (`extra`: the number of tiles in a line), or nil where the list does not
-- move its rows. The host compares it from frame to frame: where it is another than at the last frame the rows
-- are placed at once, nothing coming in, going out, sliding or following a colour.
local function set_of(props, extra)
	local motion = props.motion
	if motion == nil or motion == false then
		return nil
	end
	local set = type(motion) == "table" and motion.set ~= nil and tostring(motion.set) or nil
	if extra == nil then
		return set
	end
	return (set or "") .. "#" .. tostring(extra)
end
lists.motion_check = motion_check

-- The mistake of a page's `drag` and `drop`, in words, or nil.
local function drag_check(props, what)
	if props.drag ~= nil and type(props.drag) ~= "boolean" then
		return what .. "'s drag is true or false: " .. what .. "(id, { drag = true, drop = function(item) return item.folder end })"
	end
	if props.drop ~= nil and type(props.drop) ~= "function" then
		return what .. "'s drop is a function (item) that says whether a row takes what is dragged onto it"
	end
	if props.card ~= nil and type(props.card) ~= "function" then
		return what .. "'s card is a function (item) that says what the card of a drag shows of an item: { icon =, title = }"
	end
	return nil
end

-- What the pointer drags where it is a drag of rows of lists (a list, tiles, a tree) that has `drag` or `drop`: the set of
-- the keys dragged and the keys in the list's order, nil where the rows are not this list's, and the drag itself (`Ui:dragging`),
-- nil where nothing is dragged (a drag of the page's own element is drawn on the rows that take it, as a list's is).
local function dragged_of(u, id, props, state, part_name)
	local dragging = (props.drag or props.drop) and u.pointer:dragging() or nil
	if dragging == nil then
		return nil, nil, nil
	end
	local from = u:drag_of()
	if from == nil or not from.list or not props.drag or from.mount ~= id or from.part ~= part_name then
		return nil, dragging, nil
	end
	local keys = dragged_keys(props, state, from.key)
	local set = {}
	for _, key in keys do
		set[key] = true
	end
	return set, dragging, keys
end

-- --- What goes with a drag ------------------------------------------------------------------------------------

-- The card that goes with the pointer: bateri's own (the card the system's drag shows past the edge of the view), 30
-- high and 12 in, 96 to 320 wide, standing 14 right of the pointer and 14 below it; the end of a line that does not
-- fit fades. The rows dragged are faint where they were.
local CARD_HEIGHT, CARD_PAD, CARD_NARROWEST, CARD_WIDEST, CARD_CORNER, CARD_OFFSET, CARD_ICON = 30, 12, 96, 320, 9, 14, 15
local CARRIED = 0.45

-- What the card says of the rows `keys` of the list: the icon and the words of the first (the page's `card(item)`, else
-- the item's `icon` and `title`), or the count where there are many.
local function card_of(props, keys)
	local at = index_of(props, count_of(props), keys[1])
	local item = at ~= nil and props.items[at] or nil
	local shown = nil
	if item ~= nil then
		shown = props.card ~= nil and props.card(item) or { icon = item.icon, title = item.title or item.label }
	end
	shown = shown or {}
	local words = #keys > 1 and (#keys .. " items") or shown.title or tostring(keys[1])
	return shown.icon, words
end

-- Whether the pointer is over the page: a drag that has gone past its edge, or that the system took as it left (the page is
-- told the pointer left), has no card of the page's.
local function over_page(u, at)
	return u.at ~= nil and at.x >= 0 and at.y >= 0 and at.x <= u.size.w and at.y <= u.size.h
end

-- The card of the drag of the rows `keys`, `copy` where alt is held: an overlay over the page, which the context writes
-- as the last thing on it.
local function drag_card(u, props, keys, at, copy)
	local t = u.theme
	local icon, words = card_of(props, keys)
	local card = pencere.div()
		:id("drag-card")
		:overlay()
		:row()
		:items_center()
		:gap(8)
		:h(CARD_HEIGHT)
		:min_w(CARD_NARROWEST)
		:max_w(CARD_WIDEST)
		:px(CARD_PAD)
		:bg(alpha(t.popup, 0.97))
		:rounded(CARD_CORNER)
		:border(1, t.line)
		:shadow(t.elevation.dx, t.elevation.dy, t.elevation.blur, t.elevation.color)
	if icon ~= nil then
		local mark = getmetatable(icon) == pencere.Element and icon or glyphs.icon(icon, CARD_ICON, t.ink)
		if #keys > 1 then
			-- Many are a stack: a rim behind the first one's.
			mark = pencere.div():size(CARD_ICON, CARD_ICON):no_shrink():child(
				pencere.div():absolute():inset(-2, -3, 2, 3):border(1, alpha(t.ink, 0.3)):rounded(3)
			):child(mark)
		else
			mark = pencere.div():no_shrink():child(mark)
		end
		card:child(mark)
	end
	card:child(pencere.text(words):id("drag-card/words"):family("system"):text_size(12):color(t.ink):truncate("fade", glyphs.fade(t)):grow(1):min_w(0))
	if copy then
		-- Alt makes it a copy: the plus the system's drag has.
		card:child(
			pencere.div()
				:id("drag-card/copy")
				:size(16, 16)
				:no_shrink()
				:rounded(8)
				:bg("success")
				:items_center()
				:justify_center()
				:child(pencere.text("+"):family("system"):text_size(13):weight(700):color("background"))
		)
	end
	-- Right and below the pointer, and on the other side of it where the page has no room that way: never under it, where
	-- it would be what the pointer is over.
	local left, right, top, bottom = nil, nil, nil, nil
	if at.x + CARD_OFFSET + CARD_NARROWEST > u.size.w then
		right = u.size.w - at.x + CARD_OFFSET
		card:max_w(math.min(CARD_WIDEST, at.x - CARD_OFFSET))
	else
		left = at.x + CARD_OFFSET
		-- A long name fades where the page ends, not past it.
		card:max_w(math.min(CARD_WIDEST, u.size.w - left))
	end
	if at.y + CARD_OFFSET + CARD_HEIGHT > u.size.h then
		bottom = u.size.h - at.y + CARD_OFFSET
	else
		top = at.y + CARD_OFFSET
	end
	return card:inset(top, right, bottom, left)
end

-- How near the edge of its box the pointer makes a list go by itself, points, and how fast at the edge, points a second.
local EDGE_BAND, EDGE_SPEED = 36, 480

-- How fast (points a second, up negative) the list `id` is to scroll for a drag at `at`: the nearer the edge of its
-- box, the faster, to the fastest at the edge; nothing where the pointer is not across the list and inside it.
local function edge_speed(id, at)
	local box = layout.bounds(id)
	if box == nil or at.x < box.x or at.x > box.x + box.w then
		return 0
	end
	local above, below = at.y - box.y, box.y + box.h - at.y
	if above < 0 or below < 0 then
		return 0
	elseif above <= below and above < EDGE_BAND then
		return -EDGE_SPEED * math.min((EDGE_BAND - above) / EDGE_BAND, 1)
	elseif below < above and below < EDGE_BAND then
		return EDGE_SPEED * math.min((EDGE_BAND - below) / EDGE_BAND, 1)
	end
	return 0
end

-- How fast the list `id` goes by itself for the drag that is held: only where rows of a list are dragged and the pointer
-- is over the page (the system's drag has it once it left), at an edge of the list, and where the list can go that way.
-- The render asks for frames for as long as it is not nothing: the list goes by as the time does and not as the pointer moves.
local function edge_pace(u, id, props)
	local dragging = (props.drag or props.drop) and u.pointer:dragging() or nil
	if dragging == nil or not over_page(u, dragging.at) then
		return 0
	end
	local from = u:drag_of()
	if from == nil or not from.list then
		return 0
	end
	local speed = edge_speed(id, dragging.at)
	local extent = speed ~= 0 and layout.scroll_extent(id) or nil
	if extent == nil then
		return 0
	end
	local offset = layout.scroll_offset(id)
	if (speed < 0 and offset <= 0.5) or (speed > 0 and offset >= extent.max_offset - 0.5) then
		return 0
	end
	return speed
end

-- The list `id` goes by itself while the pointer holds rows of a list at its edge: by the time since it last did (`state.edge_at`
-- is when), so that it is the clock that moves it. Whether it is going.
local function edge_scroll(u, id, props, state)
	local speed = edge_pace(u, id, props)
	if speed == 0 then
		state.edge_at = nil
		return false
	end
	local was = state.edge_at
	state.edge_at = u.now
	if was ~= nil and u.now > was then
		local offset = (layout.scroll_offset(id))
		layout.scroll_to(id, { y = offset + speed * math.min(u.now - was, 0.05) })
	end
	return true
end

-- The key of the row of the list, tree or tiles `id` that the files being dragged in from outside the view are
-- over at `at` (`{ x, y }`, a point of the page): the row of the list that takes a drop (`drop(item)` says so), nil
-- where there is none. A page that hears `files_over` writes it to the `target` of the list's `state`, and the list
-- draws that row as it draws one a row dragged in the view is over; a page that hears `files` takes the row the files
-- came down on from it just so.
function lists.row_at(u, id, at)
	local name = layout.drop_target(at)
	local part = name ~= nil and u:part_of(name) or nil
	if part == nil or (part.part ~= "row" and part.part ~= "tile") then
		return nil
	end
	if part.mount == id or part.mount == u:name(id, "list") then
		return part.key
	end
	return nil
end

-- What a key event is to a list, by the page's `key_map` (`{ j = "down", space = "open", ["ctrl+n"] =
-- "down" }`: a key's name or keys written as a shortcut is, and what it does): the name the key goes by
-- (a move: "up", "down", "home", "end", "page_up" or "page_down"; "open", "enter" or the key's own name where nothing maps it), and the
-- key as the page wrote it, which `open` says it was opened with. nil where the list does not take it:
-- a key held with command, control or alt is the page's unless it is a shortcut of the `key_map`.
local function key_name(props, event)
	local map = props.key_map
	if map ~= nil then
		for words, name in map do
			if string.find(words, "+", 2, true) ~= nil and keys.matches(event, words) then
				return name, words
			end
		end
	end
	local mods = event.mods or {}
	if mods.command or mods.control or mods.alt then
		return nil
	end
	local words = event.key == " " and "space" or event.key
	local name = map ~= nil and (map[event.key] or (event.key == " " and map.space or nil)) or nil
	if name ~= nil then
		return name, words
	end
	return event.key, words
end
lists.key_name = key_name

-- Why `props.content_width` is not a width a list has: it is "view" or "widest", or nothing.
function lists.content_width_check(props, what)
	local width = props.content_width
	if width ~= nil and width ~= "view" and width ~= "widest" then
		return what .. "'s content_width is \"view\" or \"widest\", not " .. tostring(width)
	end
	return nil
end

-- The rows of a list as the page draws them: all of one height, with `inset` points around them.
local function rows_of(u, props)
	local height = props.height or u.theme.size.row
	local inset = props.inset or 0
	return pencere.Rows.even(count_of(props), height):padded(inset, inset), height
end

-- The corners of the ground of a row in a card whose rows are `inset` points inside its border: the
-- card's less its border (a point, the one `layers.shell` draws) and the inset, so that the two curves
-- are concentric; none where the rows touch the card's edge.
local function concentric(t, inset)
	if inset <= 0 then
		return nil
	end
	return math.max(t.radius.card - 1 - inset, 0)
end

-- How far the words of a field stand from the edge of its box: its border (1) and its padding (7), as
-- `controls.luau` gives them.
local FIELD_TEXT = 8

-- The padding of a row so that its words stand where those of the field above it do: the padding round the
-- field (`around`) and the field's own take what the inset of the rows has not.
local function aligned_pad(around, inset)
	return math.max(around + FIELD_TEXT - inset, 0)
end

-- What a row that is a heading says where the page's `row` does not: its title, quiet and small.
local function heading_words(t, item)
	return pencere.text(item.title or tostring(item.key)):text_size(t.text.small):color(t.ink_quiet):truncate("fade", glyphs.fade(t)):grow(1):min_w(0)
end
lists.heading_words = heading_words

-- Why the `icon` of an item is none (`look.check`), or nil: the rows the library draws put it before the title.
local function icons_check(items)
	for index, item in ipairs(items) do
		if type(item) == "table" and item.icon ~= nil then
			local why = glyphs.check(item.icon)
			if why ~= nil then
				return "item " .. index .. ": " .. why
			end
		end
	end
	return nil
end

-- Scrolls the list `id` to show row `index`.
local function reveal(u, id, props, index)
	local rows = rows_of(u, props)
	local extent = layout.scroll_extent(id)
	if extent == nil then
		return
	end
	local offset = layout.scroll_offset(id)
	local to = rows:reveal(index, offset, extent.view)
	if to ~= offset then
		layout.scroll_to(id, { y = to })
		return true
	end
	return false
end

local MOVES = { up = true, down = true, home = true, ["end"] = true, page_up = true, page_down = true }

-- The place from `to` on, going the way `step` says (1 or -1), that the cursor may be on: round the ends
-- of the list where `wrap`, nil where there is none.
local function onward(props, count, to, step, wrap)
	local at = to
	for _ = 1, count do
		if selectable(props.items[at]) then
			return at
		end
		at = at + step
		if wrap then
			at = (at - 1) % count + 1
		elseif at < 1 or at > count then
			return nil
		end
	end
	return nil
end

-- Moves the cursor of the list in `mount` as `name` says ("up", "down", "home", "end", "page_up",
-- "page_down"), scrolls it into view and says what came of it: the reply and the `select` action; false where
-- there was nothing to do (the cursor is where the key would take it, and in view); nil where it could not go on
-- yet (the row is one the page has not read) or only showed the row it was on again.
local function move(u, mount, name)
	local props, state, id = mount.props, mount.state, mount.id
	local count = count_of(props)
	if count == 0 then
		return false
	end
	local at = index_of(props, count, state.cursor)
	local rows, height = rows_of(u, props)
	local extent = layout.scroll_extent(id)
	local page = math.max(math.floor((extent and extent.view or 0) / height) - 1, 1)
	local to
	if name == "down" then
		to = at and at + 1 or 1
	elseif name == "up" then
		to = at and at - 1 or count
	elseif name == "home" then
		to = 1
	elseif name == "end" then
		to = count
	elseif name == "page_down" then
		to = at and at + page or 1
	else
		to = at and at - page or count
	end
	local wrap = props.wrap and (name == "down" or name == "up")
	if wrap then
		to = (to - 1) % count + 1
	end
	to = math.min(math.max(to, 1), count)
	-- A heading is passed by: on to the next row that the cursor may be on, and back where there is none.
	local step = (name == "up" or name == "page_up" or name == "end") and -1 or 1
	to = onward(props, count, to, step, wrap) or (not wrap and onward(props, count, to, -step, false)) or nil
	if to == nil then
		return false
	end
	local item = props.items[to]
	if item == nil then
		return nil
	end
	local key = key_of(props, item)
	local shown = reveal(u, id, props, to)
	if key == state.cursor then
		if shown then
			return nil
		end
		return false
	end
	state.cursor = key
	return true, { kind = "select", key = key, how = "key" }
end
lists.move = move

-- --- A list -----------------------------------------------------------------------------------------------------

-- A long list of rows, built as the person scrolls (`pencere.Rows`: every row of one `height`, the
-- theme's `row` by default, and `inset` points around them: above the first and below the last and on
-- each side of every row's ground, which has round corners (`radius`, the theme's `chip` by default)
-- where there is an inset; a list with none is as wide as it is and its rows are square). `items` are the rows' data, each with a
-- stable `key` (or `props.key(item)` says it); `row(item, index, look)` makes what is in a row, where
-- `look` is `{ selected, hovered, marked, focused, current, index, level, expanded }` (the list draws the ground of the row, the
-- host-friendly role and the pointer's answers, in the theme's grounds for a row that is chosen, has the
-- keyboard or is under the pointer (`chosen`, `hover`), which a page's `row` does not change; `current` is whether the row is the page's `current`,
-- the key of the item it calls the one it has open, which is not the one the cursor is on; `level` and
-- `expanded` are the item's, where it has them), and with no `row` a row says the item's `icon` (a
-- glyph's name), `title`, `detail` and `hint`. An item's `tip` is what its row says while the pointer
-- rests on it and its `carry` what a drag of it out of the view hands to the system, as a tab's. An item
-- with `selectable = false` is a heading: the cursor and the keys go past it, a press on it chooses
-- nothing, and a screen reader hears a group named for it. One with `enabled = false` is dim and holds the cursor,
-- and is neither opened nor marked. `state.cursor` is the key of the row chosen and `state.marks` a set of the keys marked
-- (with `multi`): both are the page's where it gives `state`.
--
-- The pointer chooses a row as it goes down on it (`select`, on the row chosen already too), a second press opens it (`open`) and
-- the right button asks for its menu (`context { key, at }`); the command or control key held marks or
-- unmarks it, and the shift key marks the rows from the anchor (the row last pressed, marked or gone to with
-- no shift) to it and only those (`mark { marked, key, how = "range" }`), as shift with an arrow key does.
-- With `drag` a row can be dragged within the view (a press still chooses it): `drop(item)` says whether a row takes
-- what is dragged onto it, which is drawn as `look.dropping` says, and a drag let go over such a row is `move { keys,
-- target, copy }` (the keys of the rows marked where the row is one of them, its own otherwise; `copy` where alt was
-- held); escape gives the drag up. Files dragged in from outside are over the row `u:row_at(id, at)` gives, which the
-- page writes to `state.target` for the list to draw it so. A list that has the keyboard goes with the arrow keys, page up and down, home and end
-- (`props.key_map` maps others: `{ j = "down", k = "up" }`, and keys held with a modifier, written as a
-- shortcut: `{ ["ctrl+n"] = "down", ["ctrl+p"] = "up" }`; a key held with command, control or alt that it
-- does not map is the page's), opens with enter (`open { how = "key", with = "enter" }`: `with` is
-- the key that opened it, as the page wrote it in `key_map` where it mapped it to `"open"`, so that
-- the page tells opening from opening and going on: `{ space = "open" }` gives the space bar this) and marks with the space bar,
-- which opens nothing unless the page says so. A key that would move the cursor and has nowhere to move it (up from
-- the first row, down from the last, any key of a list with no rows) is not the list's: the page has it, and may move
-- the keyboard on. A row not read yet (`count`) is not an end, and the key stays the list's.
-- `focusable = false` leaves the keyboard where it is (a palette's field). `active` says it has the keyboard when it has not (the palette's field has it), and
-- `hover_selects` has the cursor follow the pointer. Rows the page has not read yet (`count` past
-- the rows of `items`, which hold a place with nil) say `need { first, last }` as they come into view.
-- A row that is marked is said to be selected, as the one the cursor is on is; where others are marked and that
-- one is not, it says so ("not marked").
-- An item's `checked` (true or false) is said to a screen reader of a row whose `role` is a checkbox.
-- `scrollbar` is `"auto"` (the system's) or `"none"`: a list with no bar. `content_width` is `"view"` (the
-- default: a row is as wide as the list is, and what is wider is cut where the row cuts it) or `"widest"`: a
-- row is as wide as it is, the list goes across to the end of the widest row it has made (and is no narrower
-- as rows come and go), and the ground of every row goes as far as the list does.
-- `motion` is `false` (the default: a row is there at once and its ground is as it is), `true` or a table:
-- a row added comes in (it fades in, from above by half the theme's `moves.rise`), a row taken goes out (it
-- fades, below, and is drawn while it goes) and the others slide to their place, and the ground of a row
-- that is chosen, marked or under the pointer follows. It is the theme's `moves` (0.24 seconds, out), or
-- the page's own `{ seconds =, ease =, rise = }` (the one `seconds` is the slide's and the ground's too),
-- and `color`, `place`, `enter` and `exit` say `false` for a part that is not wanted. What scrolling brings
-- into view or takes out of it, and the first time the page is drawn, do not move; nor does a row past the
-- end of the view. `set` (a string or a number: the path of the folder the rows are of) says which set the
-- rows are of: where it is another than at the last frame the rows are placed at once, nothing coming in,
-- going out, sliding or following a colour (a row of the same name in both stays where it is now), and a change
-- within one set moves as it does.
local List = core.component("list", {
	state = function()
		return { cursor = nil, marks = {} }
	end,
	check = function(props)
		if type(props.items) ~= "table" then
			return "a list is made of items: list(id, { items = { { key =, title = } } })"
		end
		if props.row ~= nil and type(props.row) ~= "function" then
			return "a list's row is a function (item, index, look) that makes what is in the row"
		end
		local bad = core.scrollbar_check(props, "a list")
		if bad then
			return bad
		end
		bad = lists.content_width_check(props, "a list")
		if bad then
			return bad
		end
		bad = drag_check(props, "a list") or motion_check(props, "a list")
		if bad then
			return bad
		end
		if props.key_map ~= nil then
			if type(props.key_map) ~= "table" then
				return "a list's key_map is a table of keys and what they do: { j = \"down\", [\"ctrl+n\"] = \"down\" }"
			end
			for words in props.key_map do
				if type(words) ~= "string" then
					return "a list's key_map names its keys in words: { j = \"down\", [\"ctrl+n\"] = \"down\" }"
				end
				if string.find(words, "+", 2, true) ~= nil then
					local parsed, why = keys.parse(words)
					if parsed == nil then
						return "a list's key_map has keys that are not keys: " .. words .. " (" .. tostring(why) .. ")"
					end
				end
			end
		end
		if props.row == nil then
			return icons_check(props.items)
		end
		return nil
	end,
	view = function(u, id, props, state)
		local t = u.theme
		local rows, height = rows_of(u, props)
		local has_keys = props.active or u:focus_within(id)
		state.marks = state.marks or {}
		local dragged, dragging, drag_keys = dragged_of(u, id, props, state, "row")
		if drag_keys ~= nil and over_page(u, dragging.at) then
			u:drag_card(drag_card(u, props, drag_keys, dragging.at, u.mods.alt == true))
		end
		if edge_pace(u, id, props) ~= 0 then
			u:animate()
		end
		local box = pencere.div():id(id):grow(1):min_h(0):scroll():scrollbar_width(props.scrollbar or "auto"):role(props.container_role or "listbox"):fallback_name(props.container_name or "List")
		if props.focusable ~= false then
			box:focusable()
		end
		local moves = row_motion(t, props)
		-- Which set the rows are of: where the page says another (a list that goes into another folder) they are
		-- placed at once, and what was kept of the placeholders of the last set (by the index of a row) is of it.
		local set = set_of(props)
		if state.set ~= set then
			-- (From none to one is the first set: what the placeholders of the page as it was say is still so.)
			if state.set ~= nil and set ~= nil then
				state.unread, state.arrivals = nil, nil
			end
			state.set = set
		end
		if moves ~= nil and set ~= nil then
			box:motion({ set = set })
		end
		-- The places where a placeholder was drawn, by the render it was drawn in (what is drawn is the last
		-- render the host takes up, which may be one after it), and the time the row that took its place was
		-- first drawn after it, for as long as more than one render may be drawn of it (half a second): a row
		-- read in a placeholder's place was there, and does not come in as one that is new.
		local unread, arrivals = state.unread, state.arrivals
		if moves ~= nil and unread == nil then
			unread, arrivals = {}, {}
			state.unread, state.arrivals = unread, arrivals
		end
		local settled, now, renders = nil, u.now, u.renders
		return box:list(rows, function(index)
			local item = props.items[index]
			local arrived = false
			if unread ~= nil then
				local at = arrivals[index]
				if item == nil then
					unread[index], arrivals[index] = renders, nil
				elseif at ~= nil then
					if now - at > UNREAD_FOR then
						arrivals[index] = nil
					else
						arrived = true
					end
				elseif unread[index] ~= nil then
					if renders - unread[index] <= UNREAD_RENDERS then
						arrivals[index] = now
						arrived = true
					end
					unread[index] = nil
				end
			end
			if item == nil then
				-- A row the page has not read yet.
				return pencere.div():h(height):px(8):items_center():child(
					pencere.div():h(8):w_pct(40):rounded(4):bg(alpha("foreground", 0.08))
				)
			end
			local key = key_of(props, item)
			local part = u:part(id, "row", key)
			local heading = item.selectable == false
			local selected = not heading and key == state.cursor
			local over = not heading and u:hovered(part)
			-- A row that takes what is dropped on it (`drop`), unless it is one of those dragged; and whether what is
			-- dragged (in the view, or in from outside it: `state.target`) is over it now.
			local takes = not heading and props.drop ~= nil and enabled(item) and not (dragged ~= nil and dragged[key]) and props.drop(item) == true
			local look = {
				selected = selected,
				hovered = over,
				marked = state.marks[key] == true,
				focused = has_keys,
				current = props.current ~= nil and key == props.current,
				index = index,
				level = item.level,
				expanded = item.expanded,
				dropping = takes and ((dragging ~= nil and dragging.target == part) or state.target == key),
				dragged = dragged ~= nil and dragged[key] == true,
			}
			local content
			if props.row ~= nil then
				content = props.row(item, index, look)
			elseif heading then
				content = heading_words(t, item)
			else
				content = pencere.div():row():items_center():gap(8):w_full()
				if item.icon ~= nil then
					content:child(glyphs.icon(item.icon, t.size.icon - 2, t.ink))
				end
				content:child(pencere.text(item.title or tostring(key)):truncate("fade", glyphs.fade(t)):grow(1):min_w(0))
				if item.detail ~= nil then
					content:child(pencere.text(item.detail):text_size(t.text.small):color(t.ink_quiet):no_shrink())
				end
				if item.hint ~= nil then
					content:child(pencere.text(item.hint):text_size(t.text.small):color(t.ink_quiet):no_shrink())
				end
			end
			local ground = nil
			if look.dropping then
				ground = t.chosen
			elseif selected then
				ground = has_keys and t.chosen or t.chosen_blurred
			elseif look.marked then
				ground = t.on
			elseif over then
				ground = t.hover
			end
			local row = pencere.div()
				:label(item.label or item.title or tostring(key))
				:h(height)
				:no_shrink()
				:px(props.pad or 8)
				:row()
				:items_center()
				:bg(ground)
				:child(content)
			if heading then
				-- A heading answers no press: a screen reader hears it as a group of the name it has.
				row:id(part):role("group")
			else
				row:press(part):role(props.role or "option")
				say_chosen(row, props, state, selected, look.marked)
				if props.drag and enabled(item) then
					row:draggable(part)
				end
				if takes then
					row:drop_target(part)
				end
				if look.dropping then
					row:outline(1, t.ring, -1)
				end
			end
			-- The ground of a row stands inside the inset on its sides too, as the rows do above and below,
			-- and its corners are round (the theme's `chip`'s unless `radius` says): a row chosen is a
			-- pill in the list, and in a card with round corners it stays inside them. A list with no
			-- inset is as wide as it is and its rows are square, as those of a tree or a sidebar are.
			local inset = props.inset or 0
			if inset > 0 then
				row:ml(inset):mr(inset)
			end
			local radius = props.radius
			if radius == nil and inset > 0 then
				radius = t.radius.chip
			end
			if radius ~= nil then
				row:rounded(radius)
			end
			if not heading and props.positions ~= false then
				local heads = headings_of(props)
				if heads ~= nil then
					row:position(index - (heads.before[index] or heads.total), count_of(props) - heads.total)
				else
					row:position(index, count_of(props))
				end
			end
			if item.level ~= nil then
				row:level(item.level)
			end
			if item.expanded ~= nil then
				row:expanded(item.expanded)
			end
			if item.checked ~= nil then
				row:checked(item.checked)
			end
			if item.enabled == false then
				row:opacity(0.5)
			end
			if look.dragged then
				row:opacity(CARRIED)
			end
			if item.carry ~= nil then
				row:carry(item.carry)
			end
			u:tip(row, item.tip)
			if moves ~= nil then
				if arrived then
					settled = settled or row_motion(t, props, true)
					row:motion(settled)
				else
					row:motion(moves)
				end
			end
			return row
		end, { content_width = props.content_width })
	end,
	press = function(u, id, props, state, part, key, event)
		if part ~= "row" then
			return nil
		end
		return press_on(props, state, key, event)
	end,
	drop = function(u, id, props, state, dropped, event)
		return dropped_on(u, id, props, state, dropped, event, "row")
	end,
	dragging = function(u, _, props, _, drag)
		if not props.drag then
			return nil
		end
		return takes_drop(u, drag.target) and "grabbing" or "not_allowed"
	end,
	reveal = function(u, id, props, state, part, key, event)
		-- The row `index` (from 1) of this list, as the whole list numbers them: scrolled into view, so
		-- that a page that reads only what is in view reads it, and the cursor moved there.
		local index = event.index
		if part == "row" then
			-- The row itself is the target (a screen reader's move to it): its place is looked for.
			index = index_of(props, count_of(props), key)
		elseif part ~= nil then
			return nil
		end
		if index == nil or index < 1 or index > count_of(props) then
			return nil
		end
		reveal(u, id, props, index)
		local item = props.items[index]
		if item == nil or not selectable(item) then
			return true
		end
		state.cursor = key_of(props, item)
		state.anchor = state.cursor
		return true, { kind = "select", key = state.cursor, how = "reveal" }
	end,
	hover = function(u, id, props, state, part, key)
		if part == "row" and props.hover_selects and state.cursor ~= key then
			-- The row is under the pointer, so it is in view: it is not scrolled to. Scrolling to a row
			-- the edge cuts would bring the next row under the pointer, choose it and scroll again, and
			-- the list would run away from a hand that only rests on it.
			state.cursor = key
			state.revealed = key
			return true
		end
		return nil
	end,
	key = function(u, id, props, state, event, part)
		local name, with = key_name(props, event)
		if name == nil then
			return nil
		end
		if MOVES[name] then
			local was = state.cursor
			local moved, action = move(u, u.mounts[id], name)
			-- Left to the page: a key that is no use to the list is not its. What the list did without moving
			-- the cursor (it showed the row again, or the row is one not read yet) is the list's.
			if moved == false then
				return nil
			end
			if moved then
				return true, range_after(props, state, event, was) or action
			end
			return false, action
		end
		local count = count_of(props)
		local at = index_of(props, count, state.cursor)
		if (name == "enter" or name == "open") and at then
			if not enabled(props.items[at]) then
				return false
			end
			return true, { kind = "open", key = state.cursor, how = "key", with = with }
		elseif name == " " and props.multi and at then
			if not enabled(props.items[at]) then
				return false
			end
			state.marks[state.cursor] = (not state.marks[state.cursor]) or nil
			state.anchor = state.cursor
			local marked = {}
			for marked_key in state.marks do
				table.insert(marked, marked_key)
			end
			return true, { kind = "mark", marked = marked }
		end
		return nil
	end,
	scrolled = function(u, id, props, state, _, _, box)
		if props.count == nil then
			return nil
		end
		local first, last = pencere.list_window(id)
		if first == nil then
			return nil
		end
		local from, to = nil, nil
		for index = first, last do
			if props.items[index] == nil then
				from = from or index
				to = index
			end
		end
		if from == nil or (state.asked_from == from and state.asked_to == to) then
			return nil
		end
		state.asked_from, state.asked_to = from, to
		return true, { kind = "need", first = from, last = to }
	end,
	settle = function(u, id, props, state)
		edge_scroll(u, id, props, state)
		if state.cursor == nil or state.revealed == state.cursor then
			return false
		end
		local at = index_of(props, count_of(props), state.cursor)
		if at == nil then
			return false
		end
		if layout.scroll_extent(id) == nil then
			return false
		end
		state.revealed = state.cursor
		reveal(u, id, props, at)
		return false
	end,
})
lists.list = List

-- --- Tiles ------------------------------------------------------------------------------------------------------

-- The room of a tile and around it, points, where the page does not say: the tile's width and height, the gap
-- between tiles and between lines of them, and the room at the sides of the lines.
local TILE_WIDTH, TILE_HEIGHT, TILE_GAP, TILE_PAD = 96, 96, 8, 8

local function tile_room(props)
	return props.tile_width or TILE_WIDTH, props.tile_height or TILE_HEIGHT, props.gap or TILE_GAP, props.pad or TILE_PAD
end

-- How many tiles stand in a line in a view `view_w` points wide: as many as fit, one at the least.
local function columns_of(props, view_w)
	local width, _, gap, pad = tile_room(props)
	return math.max(math.floor((view_w - 2 * pad + gap) / (width + gap)), 1)
end

-- The lines of tiles as the page draws them, all of one height (a tile and the gap under it), and that height.
local function lines_of(props, columns)
	local _, height, gap, pad = tile_room(props)
	local lines = math.ceil(count_of(props) / columns)
	return pencere.Rows.even(lines, height + gap):padded(pad, math.max(pad - gap, 0)), height + gap
end

-- Scrolls the tiles `id` to show the line of the tile at `index`.
local function reveal_tile(u, id, props, state, index)
	local extent = layout.scroll_extent(id)
	if extent == nil then
		return false
	end
	local columns = state.columns or 1
	local lines = lines_of(props, columns)
	local offset = layout.scroll_offset(id)
	local to = lines:reveal((index - 1) // columns + 1, offset, extent.view)
	if to ~= offset then
		layout.scroll_to(id, { y = to })
		return true
	end
	return false
end

-- Where the key `name` takes the cursor from the tile `at` (nil: it is on none) among `count` tiles in lines of
-- `columns`, a page of `page` lines: the place, or `at` where it goes nowhere.
local function tile_to(name, at, count, columns, page)
	if at == nil then
		return (name == "left" or name == "up" or name == "end" or name == "page_up") and count or 1
	end
	local to = at
	if name == "left" then
		to = at - 1
	elseif name == "right" then
		to = at + 1
	elseif name == "up" or name == "page_up" then
		to = at - columns * (name == "up" and 1 or page)
		if to < 1 then
			to = (at - 1) % columns + 1
		end
	elseif name == "down" or name == "page_down" then
		to = at + columns * (name == "down" and 1 or page)
		-- Into a last line that is short: to its last tile.
		if to > count and (at - 1) // columns < (count - 1) // columns then
			to = count
		end
	elseif name == "home" then
		to = 1
	elseif name == "end" then
		to = count
	end
	return math.min(math.max(to, 1), count)
end

local TILE_MOVES = { left = true, right = true, up = true, down = true, home = true, ["end"] = true, page_up = true, page_down = true }

-- What a tile says where the page has no `tile`: the item's `icon`, and its `title` under it.
local function tile_words(t, item)
	local box = pencere.div():w_full():h_full():items_center():justify_center():gap(6):p(6)
	if item.icon ~= nil then
		box:child(glyphs.icon(item.icon, 32, t.ink))
	end
	box:child(pencere.text(item.title or tostring(item.key)):text_size(t.text.small):align("center"):truncate("fade", glyphs.fade(t)):w_full())
	return box
end

-- Tiles that wrap to the width of the view, a line of them a row of what `pencere.Rows` builds as the person
-- scrolls: the items of a list (`items`, `key`, `state { cursor, marks, anchor, target }`, `multi`, `drag`, `drop`,
-- `carry`, `tip`, `enabled`, and the actions `select`, `open`, `context`, `mark` and `move`, all as a list's), each
-- tile `tile_width` by `tile_height` points (96 by 96) with `gap` points between (8) and `pad` at the sides (8):
-- the number of tiles in a line is what the width of the view holds. `tile(item, index, look)` makes what is in a
-- tile, where `look` is a list's; with none it is the item's `icon` over its `title`. The keys go by the tiles as they
-- stand: left and right to the one before and after, up and down to the one a line above and below, page up and down
-- by the lines in view, home and end to the first and the last, and shift with them marks the tiles between the anchor
-- and the cursor (`multi`). Every item is given (no `count`: the tiles are not read as they come into view).
-- `motion` is a list's (`true`, or a table of `seconds`, `ease`, `rise`, `color`, `place`, `enter`, `exit` and `set`): a
-- tile added fades in, one taken fades out and the others slide to their place, and the ground of a tile that is
-- chosen, marked or under the pointer follows; tiles that wrap to another number in a line are placed there at
-- once, as the tiles of another `set` are.
local Tiles = core.component("tiles", {
	state = function()
		return { cursor = nil, marks = {} }
	end,
	check = function(props)
		if type(props.items) ~= "table" then
			return "tiles are made of items: tiles(id, { items = { { key =, title = } } })"
		end
		if props.tile ~= nil and type(props.tile) ~= "function" then
			return "the tile of tiles is a function (item, index, look) that makes what is in the tile"
		end
		for _, name in { "tile_width", "tile_height", "gap", "pad" } do
			local value = props[name]
			if value ~= nil and (type(value) ~= "number" or value ~= value or value < 0 or value == math.huge) then
				return "the " .. name .. " of tiles is a number of points, 0 or more: tiles(id, { " .. name .. " = 96 })"
			end
		end
		if (props.tile_width ~= nil and props.tile_width < 1) or (props.tile_height ~= nil and props.tile_height < 1) then
			return "a tile is at least a point wide and high: tiles(id, { tile_width = 96, tile_height = 96 })"
		end
		return core.scrollbar_check(props, "tiles")
			or drag_check(props, "tiles")
			or motion_check(props, "tiles")
			or (props.tile == nil and icons_check(props.items))
			or nil
	end,
	view = function(u, id, props, state)
		local t = u.theme
		local width, height, gap, pad = tile_room(props)
		local columns = columns_of(props, state.view_w or u.size.w)
		state.columns = columns
		state.marks = state.marks or {}
		local lines, line = lines_of(props, columns)
		local has_keys = props.active or u:focus_within(id)
		local dragged, dragging, drag_keys = dragged_of(u, id, props, state, "tile")
		if drag_keys ~= nil and over_page(u, dragging.at) then
			u:drag_card(drag_card(u, props, drag_keys, dragging.at, u.mods.alt == true))
		end
		if edge_pace(u, id, props) ~= 0 then
			u:animate()
		end
		local count = count_of(props)
		local lines_count = math.ceil(count / columns)
		local box = pencere.div():id(id):grow(1):min_h(0):scroll():scrollbar_width(props.scrollbar or "auto"):role("table"):fallback_name(props.container_name or "Tiles"):table_size(lines_count, columns)
		if props.focusable ~= false then
			box:focusable()
		end
		local moves = row_motion(t, props)
		if moves ~= nil then
			-- The tiles that wrap to another number in a line are placed there at once, as a set of another folder is.
			box:motion({ set = set_of(props, columns) })
		end
		return box:list(lines, function(index)
			local first = (index - 1) * columns + 1
			local made = pencere.div():row():h(line):no_shrink():px(pad):gap(gap):role("row"):cell_at(index, nil)
			for place = first, math.min(first + columns - 1, count) do
				local item = props.items[place]
				if item ~= nil then
					local key = key_of(props, item)
					local part = u:part(id, "tile", key)
					local selected = key == state.cursor
					local takes = props.drop ~= nil and enabled(item) and not (dragged ~= nil and dragged[key]) and props.drop(item) == true
					local look = {
						selected = selected,
						hovered = u:hovered(part),
						marked = state.marks[key] == true,
						focused = has_keys,
						index = place,
						dropping = takes and ((dragging ~= nil and dragging.target == part) or state.target == key),
						dragged = dragged ~= nil and dragged[key] == true,
					}
					local ground = nil
					if look.dropping then
						ground = t.chosen
					elseif selected then
						ground = has_keys and t.chosen or t.chosen_blurred
					elseif look.marked then
						ground = t.on
					elseif look.hovered then
						ground = t.hover
					end
					local tile = pencere.div()
						:label(item.label or item.title or tostring(key))
						:w(width)
						:h(height)
						:no_shrink()
						:bg(ground)
						:rounded(props.radius or t.radius.control)
						:child(props.tile ~= nil and props.tile(item, place, look) or tile_words(t, item))
						:press(part)
						:role("cell")
						:cell_at(nil, place - first + 1)
					say_chosen(tile, props, state, selected, look.marked)
					if moves ~= nil then
						tile:motion(moves)
					end
					if props.drag and enabled(item) then
						tile:draggable(part)
					end
					if takes then
						tile:drop_target(part)
					end
					if look.dropping then
						tile:outline(1, t.ring, -1)
					end
					if item.enabled == false then
						tile:opacity(0.5)
					end
					if look.dragged then
						tile:opacity(CARRIED)
					end
					if item.carry ~= nil then
						tile:carry(item.carry)
					end
					u:tip(tile, item.tip)
					made:child(tile)
				end
			end
			return made
		end)
	end,
	press = function(u, id, props, state, part, key, event)
		if part ~= "tile" then
			return nil
		end
		return press_on(props, state, key, event)
	end,
	drop = function(u, id, props, state, dropped, event)
		return dropped_on(u, id, props, state, dropped, event, "tile")
	end,
	dragging = function(u, _, props, _, drag)
		if not props.drag then
			return nil
		end
		return takes_drop(u, drag.target) and "grabbing" or "not_allowed"
	end,
	reveal = function(u, id, props, state, part, key, event)
		local index = event.index
		if part == "tile" then
			index = index_of(props, count_of(props), key)
		elseif part ~= nil then
			return nil
		end
		if index == nil or index < 1 or index > count_of(props) then
			return nil
		end
		reveal_tile(u, id, props, state, index)
		state.cursor = key_of(props, props.items[index])
		state.anchor = state.cursor
		return true, { kind = "select", key = state.cursor, how = "reveal" }
	end,
	key = function(u, id, props, state, event)
		local name, with = key_name(props, event)
		if name == nil then
			return nil
		end
		local count = count_of(props)
		local at = index_of(props, count, state.cursor)
		if TILE_MOVES[name] then
			if count == 0 then
				return nil
			end
			local extent = layout.scroll_extent(id)
			local _, line = lines_of(props, state.columns or 1)
			local page = math.max(math.floor((extent and extent.view or 0) / line) - 1, 1)
			local to = tile_to(name, at, count, state.columns or 1, page)
			if to == at then
				-- Where it goes nowhere the key is the page's.
				return nil
			end
			local was = state.cursor
			state.cursor = key_of(props, props.items[to])
			reveal_tile(u, id, props, state, to)
			return true, range_after(props, state, event, was) or { kind = "select", key = state.cursor, how = "key" }
		elseif (name == "enter" or name == "open") and at then
			if not enabled(props.items[at]) then
				return false
			end
			return true, { kind = "open", key = state.cursor, how = "key", with = with }
		elseif name == " " and props.multi and at then
			if not enabled(props.items[at]) then
				return false
			end
			state.marks[state.cursor] = (not state.marks[state.cursor]) or nil
			state.anchor = state.cursor
			local marked = {}
			for marked_key in state.marks do
				table.insert(marked, marked_key)
			end
			return true, { kind = "mark", marked = marked }
		end
		return nil
	end,
	settle = function(u, id, props, state)
		local extent = layout.scroll_extent(id)
		if extent == nil then
			return false
		end
		edge_scroll(u, id, props, state)
		local again = false
		if extent.view_w ~= nil and extent.view_w ~= state.view_w then
			-- The tiles stand in as many lines as the view holds: a view of another width draws them again.
			again = columns_of(props, extent.view_w) ~= (state.columns or 1)
			state.view_w = extent.view_w
		end
		if state.cursor ~= nil and state.revealed ~= state.cursor then
			local at = index_of(props, count_of(props), state.cursor)
			if at ~= nil then
				state.revealed = state.cursor
				reveal_tile(u, id, props, state, at)
			end
		end
		return again
	end,
})
lists.tiles = Tiles

-- --- A palette -------------------------------------------------------------------------------------------------------

-- Past this many items a search is made a step at a time, as the person types, and not at once.
local ALL_AT_ONCE = 3000

-- The row of the list that a palette or a picker stands on, for `item` of the page's: what the list reads
-- of an item (its `selectable`, `tip` and `carry`), and the item itself as `source`.
local function list_row(item, positions)
	return {
		key = item.key,
		label = item.title,
		source = item,
		positions = positions,
		selectable = item.selectable,
		tip = item.tip,
		carry = item.carry,
	}
end

-- What a search goes through: the items that are no headings (`selectable = false`: a heading is a
-- title over the items that follow it, no result of its own), and the heading each of them stands
-- under. Kept for as long as the items are the same.
local function pool_of(state, items, identity)
	local kept = state.pool
	if kept ~= nil and kept.identity == identity then
		return kept
	end
	local pool = { identity = identity, headings = false, heading_of = {} }
	local searchable, heading = {}, nil
	for _, item in items do
		if item.selectable == false then
			heading = item
			pool.headings = true
		else
			table.insert(searchable, item)
			pool.heading_of[item] = heading
		end
	end
	pool.items = pool.headings and searchable or items
	state.pool = pool
	return pool
end

-- The rows of what a search found (`matches`, best first: `{ item, positions }`). Where the items have
-- headings, the matches of a group stand under its heading, and the groups come in the order of their
-- best match: the best match is the first row of what is found, and a heading with none under it is not
-- there.
local function arranged(pool, matches)
	local rows = {}
	if not pool.headings then
		for _, match in matches do
			table.insert(rows, list_row(match.item, match.positions))
		end
		return rows
	end
	local order, groups = {}, {}
	for _, match in matches do
		local heading = pool.heading_of[match.item] or false
		local group = groups[heading]
		if group == nil then
			group = {}
			groups[heading] = group
			table.insert(order, heading)
		end
		table.insert(group, match)
	end
	for _, heading in order do
		if heading then
			table.insert(rows, list_row(heading))
		end
		for _, match in groups[heading] do
			table.insert(rows, list_row(match.item, match.positions))
		end
	end
	return rows
end

-- The items of the palette that its query is in, best first: `{ key, source = item, positions }`.
-- Kept for as long as the query and the items stay as they are.
local function found(u, id, props, state)
	local query = state.query or ""
	local identity = props.version or props.items
	local kept = state.found
	if kept ~= nil and kept.query == query and kept.identity == identity then
		return kept.rows
	end
	local rows = {}
	local items = props.items
	if type(props.filter) == "function" then
		-- The page says an item, or `{ item, positions }` (what `fuzzy.filter` says of a match) where it
		-- knows where the query is in its title.
		for _, entry in props.filter(query, items) do
			if entry.key == nil and type(entry.item) == "table" then
				table.insert(rows, list_row(entry.item, entry.positions))
			else
				table.insert(rows, list_row(entry))
			end
		end
	elseif query == "" then
		for index = 1, math.min(#items, props.limit or 200) do
			local item = items[index]
			table.insert(rows, list_row(item))
		end
	elseif #items <= ALL_AT_ONCE then
		local pool = pool_of(state, items, identity)
		rows = arranged(pool, fuzzy.filter(query, pool.items, { text = "title", limit = props.limit or 200 }))
	else
		if kept ~= nil and kept.search ~= nil then
			kept.search:cancel()
		end
		local pool = pool_of(state, items, identity)
		local search = fuzzy.search(query, pool.items, { text = "title", limit = props.limit or 200 })
		local entry = { query = query, identity = identity, rows = rows, search = search }
		state.found = entry
		local function collect()
			table.clear(rows)
			for _, row in arranged(pool, search:results()) do
				table.insert(rows, row)
			end
			return true
		end
		pencere.time.after(0, function()
			return search:run(collect)
		end)
		entry.collect = collect
		return rows
	end
	state.found = { query = query, identity = identity, rows = rows }
	return rows
end

-- A palette: a field and under it the items that its query is in (fuzzily: `@pencere/fuzzy`; with
-- `filter`, a function (query, items) → items, the page's own way: its modes, its prefixes, where each
-- item may be `{ item, positions }` for the places the query is in its title, which are drawn
-- as they are where it is fuzzy), the best first, the first one chosen. `items` are `{ key, title, hint, keys, enabled, icon, selectable, tip, carry }`
-- (commands, files …; a list's items, a heading among them: its `selectable = false`, which a query does not search: with one it
-- stands over the matches of its group, the group with the best match first, and not at all over none): pass the same table while they are the same (or `version`), or the search is made again
-- at every frame. Over a few thousand items the search goes on a step to a frame while the person
-- types. `state` is `{ query, cursor }`: the page keeps it (a palette opened again has its query
-- selected, so that typing replaces it) and puts the query in it to make one open on a word. The
-- field has the keyboard: the arrow keys and page up and down move the cursor, enter picks
-- (`pick { item }`), a click on a row picks it, escape and a click outside it give up (`dismiss`),
-- and backspace in the empty field is `back` (the page leaves a mode). Each change of the query is
-- `query { text }`. `footer` is the keys it says at its foot: `{ { keys = "enter", title = "Run" } }`, or an element
-- of the page's own in the place of them. `empty` is words or an element.
-- `rows` is how many rows it shows at the most (8), `height` how tall a row is (32) and `inset` the
-- points around the rows (4). On the cells of a terminal (`pencere.draws().cells`) a row is the theme's
-- row, which is one, and there is no inset, unless the page says: a row of 32 points is two rows of
-- cells, and four points are none.
-- `motion` is a modal's (`{ seconds =, ease =, rise = }` or `false`: the card comes and goes as the theme's `moves` say).
-- `width` is how wide the card is (560 points). `searching` says the page is still finding what it will
-- give (`true`, or the words that say so): a palette with no rows says "Searching" or those words, in place
-- of the "No results" (or `empty`) that it says of a search that is done, and the page gives its results as
-- it finds them (another `version` of its items, or another `filter`). `scrollbar` is `"auto"` (the system's) or `"none"`: a palette with no bar. `row(item, index, look)`
-- makes what is in a row as a list's does (`item` is the page's, `look.positions` where the query is in
-- its title: `fuzzy.spans` draws them), `current` is the key of the item that is the page's current and
-- `key_map` the keys of its own, written as a list's: `{ ["ctrl+n"] = "down", ["ctrl+p"] = "up" }`. Its
-- field takes what `u:input` says of its own: `lead` (an element before the words, a mode's chip),
-- `trail` (elements after them), `description` and `text_size`. The rows keep to where the words of a
-- field with no `lead` start; a `lead` moves the words of the field and not the rows.
local Palette = core.component("palette", {
	state = function()
		return { query = "", cursor = nil, field = { value = "" } }
	end,
	check = function(props)
		if type(props.items) ~= "table" then
			return "a palette finds one of items: palette(id, { items = { { key =, title = } } })"
		end
		if type(props.label) ~= "string" then
			return "a palette says what it is in words: palette(id, { label = \"Command palette\" })"
		end
		if props.searching ~= nil and type(props.searching) ~= "boolean" and type(props.searching) ~= "string" then
			return "a palette's searching is true or false, or the words it says while the page finds: palette(id, { searching = true })"
		end
		return core.words_check(props.empty, "a palette's empty")
			or core.scrollbar_check(props, "a palette")
			or layers.motion_check(props, "a palette")
			or icons_check(props.items)
	end,
	view = function(u, id, props, state)
		local t = u.theme
		state.field = state.field or { value = state.query or "" }
		state.field.value = state.query or ""
		local rows = found(u, id, props, state)
		-- The cursor is on a row that is there: the first, where it is on none.
		local at = nil
		for index, row in rows do
			if row.key == state.cursor then
				at = index
			end
		end
		if at == nil then
			state.cursor = first_selectable(rows)
		end
		local select_first = not state.opened
		state.opened = true
		local body = pencere.div():gap(0)
		body:child(
			pencere.div():p(8):child(u:input(u:part(id, "input"), core.field_options(props, {
				state = state.field,
				hint = props.hint,
				label = props.label,
				select = select_first,
			})))
		)
		local cells = glyphs.in_cells()
		-- A rule is a row of its own on the cells of a terminal: the padding of the field and the ground of
		-- the footer part what they are over without one.
		if not cells then
			body:child(u:rule("x"))
		end
		local row_height = props.height or (cells and t.size.row or 32)
		local inset = props.inset or (cells and 0 or 4)
		local list_height = math.min(math.max(#rows, 1), props.rows or 8) * row_height + 2 * inset
		if #rows == 0 then
			local words = props.empty or "No results"
			if props.searching == true then
				words = "Searching"
			elseif type(props.searching) == "string" then
				words = props.searching
			end
			body:child(
				pencere.div():h(props.height or (cells and t.size.row or 40)):items_center():justify_center():child(
					core.words_or_element(words, t.ink_quiet)
				)
			)
		else
			-- A list as tall as its rows is as many rows of cells as it has (a few points of each are
			-- no row, and ten of them are two); one that has more than it shows is cut at the points
			-- that stand for them.
			local function sized(list)
				if cells then
					return list:max_h(list_height):grow(0)
				end
				return list:h(list_height):grow(0)
			end
			body:child(sized(u:list(u:part(id, "list"), {
				items = rows,
				state = state,
				active = true,
				focusable = false,
				hover_selects = true,
				height = row_height,
				inset = inset,
				radius = concentric(t, inset),
				pad = cells and 10 or aligned_pad(8, inset),
				label = props.label,
				scrollbar = props.scrollbar,
				current = props.current,
				key_map = props.key_map,
				row = function(item, index, look)
					local source = item.source
					look.positions = item.positions
					if props.row ~= nil then
						return props.row(source, index, look)
					elseif source.selectable == false then
						return heading_words(t, source)
					end
					local title = pencere.text(source.title):truncate("fade", glyphs.fade(t)):grow(1):min_w(0)
					if item.positions ~= nil then
						title = pencere.rich(fuzzy.spans(source.title, item.positions, { color = "accent", weight = 700 }))
							:truncate("fade", glyphs.fade(t))
							:grow(1)
							:min_w(0)
					end
					local row = pencere.div():row():items_center():gap(10):w_full():child(title)
					if source.hint ~= nil then
						row:child(pencere.text(source.hint):text_size(t.text.small):color(t.ink_quiet):no_shrink())
					end
					if source.keys ~= nil then
						local first = type(source.keys) == "table" and source.keys[1] or source.keys
						row:child(u:kbd(first, { quiet = true }))
					end
					if source.enabled == false then
						row:opacity(0.5)
					end
					return row
				end,
			})))
		end
		if props.footer ~= nil then
			local foot = pencere.div():row():items_center():gap(14):px(12):py(6):bg(alpha("foreground", 0.03))
			if getmetatable(props.footer) == pencere.Element then
				foot:child(props.footer)
			else
				for _, hint in props.footer do
					foot:child(
						pencere.div():row():items_center():gap(6)
							:child(u:kbd(hint.keys))
							:child(pencere.text(hint.title):text_size(t.text.small):color(t.ink_dim))
					)
				end
			end
			if not cells then
				body:child(u:rule("x"))
			end
			body:child(foot)
		end
		return layers.shell(u, id, {
			width = props.width or 560,
			label = props.label,
			initial = u:name(u:part(id, "input"), "field"),
			motion = props.motion,
		}, body)
	end,
	click = function(u, id, _, _, part, _, event)
		return layers.shell_click(u, id, part, {}, { kind = "dismiss" }, event)
	end,
	dismiss = function()
		return true, { kind = "dismiss" }
	end,
	key = function(u, id, props, state, event)
		local name = key_name(props, event)
		local list = u.mounts[u:name(id, "list")]
		if name == "enter" or name == "open" then
			for _, row in state.found and state.found.rows or {} do
				if row.key == state.cursor then
					if row.source.enabled == false then
						return false
					end
					return true, { kind = "pick", item = row.source }
				end
			end
			return false
		elseif MOVES[name] and name ~= "home" and name ~= "end" then
			if list == nil then
				return false
			end
			local reply = move(u, list, name)
			return reply or false
		elseif event.key == "backspace" and (state.query or "") == "" then
			return true, { kind = "back" }
		end
		return nil
	end,
	action = function(u, id, props, state, act)
		local part = u:part_of(act.from)
		if part == nil or part.mount ~= id then
			return nil
		end
		if part.part == "input" then
			if act.kind == "change" then
				state.query = act.text
				return true, { kind = "query", text = act.text }
			elseif act.kind == "submit" then
				-- Enter in the field picks what the cursor is on.
				for _, row in state.found and state.found.rows or {} do
					if row.key == state.cursor then
						if row.source.enabled == false then
							return false
						end
						return true, { kind = "pick", item = row.source }
					end
				end
				return false
			end
		elseif part.part == "list" then
			if act.kind == "select" and act.how == "pointer" or act.kind == "open" then
				for _, row in state.found and state.found.rows or {} do
					if row.key == act.key and row.source.enabled ~= false then
						return true, { kind = "pick", item = row.source }
					end
				end
				return true
			end
			return true
		end
		return nil
	end,
})
lists.palette = Palette

-- --- A picker ------------------------------------------------------------------------------------------------------

-- The sides of its anchor a picker stands on.
local SIDES = { above = true, below = true, left = true, right = true }

-- The row of a picker's list the cursor is on, of the rows `found` gave (nil where it is on none).
local function at_cursor(state)
	for _, row in state.found and state.found.rows or {} do
		if row.key == state.cursor then
			return row
		end
	end
	return nil
end

-- What choosing the item of `row` says: a pick of one (`pick { item }`), or with `multi` the item turned
-- on or off (`toggle { item, on }`, `on` what it is to become). False for an item that is off.
local function choose(props, row)
	if row == nil or row.source.enabled == false then
		return false
	end
	if props.multi then
		return true, { kind = "toggle", item = row.source, on = row.source.on ~= true }
	end
	return true, { kind = "pick", item = row.source }
end

-- The box before a row of a picker that chooses several: checked where the item is on. On the cells of
-- a terminal, the check alone (a cell), or a cell of nothing.
local function check_box(t, on, size)
	if glyphs.in_cells() then
		return on and glyphs.glyph("check", size, "accent") or pencere.text(" "):no_shrink()
	end
	local box = pencere.div()
		:w(size)
		:h(size)
		:no_shrink()
		:items_center()
		:justify_center()
		:rounded(t.radius.chip)
		:motion({ seconds = t.motion, color = true })
	if on then
		return box:bg("accent"):border(1, "accent"):child(glyphs.glyph("check", size - 2, "background"))
	end
	return box:border(1, alpha("foreground", 0.3))
end

-- How tall a card may be that stands by the element `anchor`, on `side`, `gap` points from it: the room
-- above it or below it, whichever has more (it goes where it has the room), or the page less its edges
-- where it stands beside it or the anchor is not laid out yet.
local function room_by(u, anchor, side, gap)
	local page = math.max(u.size.h - 2 * 8, 120)
	local at = layout.bounds(anchor)
	if at == nil or side == "left" or side == "right" then
		return page
	end
	local below = u.size.h - (at.y + at.h) - gap - 8
	local above = at.y - gap - 8
	return math.max(math.min(math.max(below, above), page), 120)
end

-- A picker: a card that stands by the control that opened it (`anchor`, the name of an element), with
-- a field that narrows its `items` as the person types (fuzzily, or by `filter` as a palette's) and the
-- items under it, to choose one, or several with `multi`. `items` are `{ key, title, hint, icon, on,
-- enabled }`: `on` is what is chosen now, which the page holds and says at every render, and `icon` an
-- element the page made (a colour's dot), a path of its bundle or a glyph's name. One: a click or enter
-- on a row says `pick { item }` and the page stops drawing the card, and the item that is on has a check
-- at its end. With `multi`, each row has a box, checked where the item is on, and a click or enter
-- says `toggle { item, on }` (`on`: what it is to become) and the card stays, the field and the cursor
-- as they were, so that the person chooses the next; enter selects what was typed, for a new word to
-- replace it. Escape and a press outside the card that is not on its anchor say `dismiss`; the
-- anchor's own press is the page's (it opens and closes the card). The keyboard goes into the field as
-- the card opens and back where it was as it closes; the arrow keys and page up and down move the
-- cursor (the first row as it opens), and the pointer moves it with it. Each change of what is typed
-- is `query { text }`. `search = false` leaves the field out: the list has the keyboard, and the space
-- bar chooses as enter does. `state` is `{ query, cursor }` (the page's, to open one on a word);
-- `label` says what it is in words, `hint` what the empty field says, `empty` (words or an element) what it says when nothing
-- is found ("No results"). `side` ("below"), `gap` (4) and `align` place it as a popover; `width`
-- (280), `rows` (how many rows it shows at the most, 8), `height` (how tall a row is: the theme's row
-- and 4) and `inset` (the points around the rows, 4; none on the cells of a terminal) size it.
-- `scrollbar` is `"auto"` (the system's) or `"none"`: a picker with no bar. Its items, `row`, `current`
-- and `key_map`, and its field's `lead`, `trail`, `description` and `text_size` (a picker with `search = false`
-- has no field), are those of a palette's.
local Picker = core.component("picker", {
	state = function()
		return { query = "", cursor = nil, field = { value = "" } }
	end,
	check = function(props)
		if type(props.anchor) ~= "string" then
			return "a picker stands by the element that opened it: picker(id, { anchor = <its name>, items = })"
		end
		if type(props.items) ~= "table" then
			return "a picker chooses among items: picker(id, { anchor =, items = { { key =, title =, on = } } })"
		end
		if type(props.label) ~= "string" then
			return "a picker says what it is in words: picker(id, { label = \"Labels\" })"
		end
		if props.side ~= nil and not SIDES[props.side] then
			return 'a picker\'s side is "above", "below", "left" or "right", not ' .. tostring(props.side)
		end
		return core.words_check(props.empty, "a picker's empty")
			or core.scrollbar_check(props, "a picker")
			or icons_check(props.items)
	end,
	view = function(u, id, props, state)
		local t = u.theme
		local search = props.search ~= false
		state.field = state.field or { value = state.query or "" }
		state.field.value = state.query or ""
		local rows = found(u, id, props, state)
		if at_cursor(state) == nil then
			state.cursor = first_selectable(rows)
		end
		local cells = glyphs.in_cells()
		local field = u:name(u:part(id, "input"), "field")
		local list = u:part(id, "list")
		u:layer(id, { initial = search and field or list })
		local body = pencere.div():gap(0)
		if search then
			body:child(pencere.div():p(6):child(u:input(u:part(id, "input"), core.field_options(props, {
				state = state.field,
				hint = props.hint,
				label = props.label,
			}))))
			if not cells then
				body:child(u:rule("x"))
			end
		end
		local row_height = props.height or (cells and t.size.row or t.size.row + 4)
		local inset = props.inset or (cells and 0 or 4)
		local list_height = math.min(math.max(#rows, 1), props.rows or 8) * row_height + 2 * inset
		local box = t.size.icon - 1
		if #rows == 0 then
			body:child(
				pencere.div():h(row_height + 2 * inset):items_center():justify_center():child(
					core.words_or_element(props.empty or "No results", t.ink_quiet)
				)
			)
		else
			-- The rows a screen reader hears as boxes that are checked or not, where several are chosen.
			local shown = {}
			for index, row in rows do
				shown[index] = list_row(row.source, row.positions)
				if props.multi then
					shown[index].checked = row.source.on == true
				end
			end
			local made = u:list(list, {
				items = shown,
				state = state,
				active = true,
				focusable = not search,
				hover_selects = true,
				height = row_height,
				inset = inset,
				radius = concentric(t, inset),
				pad = (cells or not search) and 8 or aligned_pad(6, inset),
				role = props.multi and "checkbox" or nil,
				label = props.label,
				scrollbar = props.scrollbar,
				current = props.current,
				key_map = props.key_map,
				row = function(item, index, look)
					local source = item.source
					look.positions = item.positions
					if props.row ~= nil then
						return props.row(source, index, look)
					elseif source.selectable == false then
						return heading_words(t, source)
					end
					local ink = source.enabled == false and t.ink_quiet or t.ink
					local row = pencere.div():row():items_center():gap(8):w_full()
					if props.multi then
						row:child(check_box(t, source.on == true, box))
					end
					if source.icon ~= nil then
						row:child(glyphs.icon(source.icon, t.size.icon - 2, ink))
					end
					local title = pencere.text(source.title):color(ink):truncate("fade", glyphs.fade(t)):grow(1):min_w(0)
					if item.positions ~= nil then
						title = pencere.rich(fuzzy.spans(source.title, item.positions, { color = "accent", weight = 700 }))
							:truncate("fade", glyphs.fade(t))
							:grow(1)
							:min_w(0)
					end
					row:child(title)
					if source.hint ~= nil then
						row:child(pencere.text(source.hint):text_size(t.text.small):color(t.ink_quiet):no_shrink())
					end
					if not props.multi then
						-- The place of the check is kept on every row, so that the words do not move.
						local mark = pencere.div():w(box):no_shrink()
						if source.on == true then
							mark:child(glyphs.glyph("check", box, "accent"))
						end
						row:child(mark)
					end
					return row
				end,
			})
			if cells then
				made:max_h(list_height):grow(0)
			else
				made:h(list_height):grow(0)
			end
			body:child(made)
		end
		-- No taller than the room it has: what is in it that scrolls has what the rest leaves.
		body:min_h(0)
		local card = pencere.div()
			:anchor(props.anchor, props.side or "below", { gap = props.gap or 4, align = props.align })
			:id(id)
			:layer(false)
			:w(math.min(props.width or 280, math.max(u.size.w - 2 * 8, 120)))
			:max_h(room_by(u, props.anchor, props.side or "below", props.gap or 4))
			:bg(t.popup)
			:rounded(t.radius.card)
			:border(1, t.line)
			:shadow(0, 8, 24, alpha("shadow", 0.4))
			:motion({ seconds = 0.12, enter = { opacity = 0, seconds = 0.12 } })
			:child(body)
		return card
	end,
	away = function(_, _, props, _, _, hit)
		if layers.on_anchor(hit, props.anchor) then
			return nil
		end
		return true, { kind = "dismiss" }
	end,
	dismiss = function()
		return true, { kind = "dismiss" }
	end,
	key = function(u, id, props, state, event)
		local name = key_name(props, event)
		if name == "enter" or name == "open" or (name == " " and props.search == false) then
			return choose(props, at_cursor(state))
		elseif MOVES[name] and (props.search == false or (name ~= "home" and name ~= "end")) then
			local list = u.mounts[u:name(id, "list")]
			if list == nil then
				return false
			end
			local reply = move(u, list, name)
			return reply or false
		end
		return nil
	end,
	action = function(u, id, props, state, act)
		local part = u:part_of(act.from)
		if part == nil or part.mount ~= id then
			return nil
		end
		if part.part == "input" then
			if act.kind == "change" then
				state.query = act.text
				return true, { kind = "query", text = act.text }
			elseif act.kind == "submit" then
				local reply, chosen = choose(props, at_cursor(state))
				if chosen ~= nil and props.multi and (state.query or "") ~= "" then
					-- What was typed is selected, so that the next word replaces it.
					local name = u:name(u:part(id, "input"), "field")
					reply = { redraw = true, fill = { [name] = { text = state.query, select = true } } }
				end
				return reply, chosen
			end
		elseif part.part == "list" then
			if act.kind == "select" and act.how == "pointer" or act.kind == "open" then
				-- A press on a row leaves the keyboard in the field, for the person to type the next.
				local reply = props.search ~= false and u:focus(u:name(u:part(id, "input"), "field")) or true
				for _, row in state.found and state.found.rows or {} do
					if row.key == act.key then
						local _, chosen = choose(props, row)
						return reply, chosen or nil
					end
				end
				return reply
			end
			return true
		end
		return nil
	end,
})
lists.picker = Picker

-- --- Completions ----------------------------------------------------------------------------------------------------------

-- The completions of an editor: `items` (`{ key, title, hint, detail, icon }`) in a card under the caret of
-- the editor `editor` (above it where there is no room below), drawn while the page gives items and
-- stops when it gives none. The editor keeps the keyboard; its keys are asked for as commands while the
-- card is there: up and down move the cursor, enter and tab `pick { item }` it, escape `dismiss`es.
-- The page says what to complete with (it reads the editor's text at the caret) and what picking does.
-- `state` is `{ cursor }`.
-- `scrollbar` is `"auto"` (the system's) or `"none"`: the card with no bar. `row`, `current` and the
-- headings are a list's; `key_map` (a list's, written as shortcuts, for the editor has the keys that
-- type) says which keys move the cursor and which accept: `{ ["ctrl+n"] = "down", ["ctrl+p"] = "up" }`.
local Completions = core.component("completions", {
	state = function()
		return { cursor = nil, marks = {} }
	end,
	check = function(props)
		if type(props.editor) ~= "string" then
			return "completions are for an editor: completions(id, { editor = <its name>, items = })"
		end
		if type(props.items) ~= "table" then
			return "completions are items: completions(id, { editor =, items = { { key =, title = } } })"
		end
		if props.key_map ~= nil then
			if type(props.key_map) ~= "table" then
				return "completions' key_map is a table of shortcuts and what they do: { [\"ctrl+n\"] = \"down\" }"
			end
			for words in props.key_map do
				local parsed = type(words) == "string" and string.find(words, "+", 2, true) ~= nil and keys.parse(words)
				if not parsed then
					return "completions' key_map names shortcuts held with a modifier, as { [\"ctrl+n\"] = \"down\" }: the editor has the keys that type, not " .. tostring(words)
				end
			end
		end
		return core.scrollbar_check(props, "completions") or icons_check(props.items)
	end,
	view = function(u, id, props, state)
		local t = u.theme
		if #props.items == 0 then
			return pencere.div():hidden()
		end
		u:layer(id, { modal = false })
		local at = nil
		for index, item in props.items do
			if item.key == state.cursor then
				at = index
			end
		end
		if at == nil then
			state.cursor = first_selectable(props.items)
		end
		local height = props.height or t.size.row
		local shown = math.min(#props.items, props.rows or 8)
		u:root_command(u:part(id, "next"), "Next completion", "down")
		u:root_command(u:part(id, "previous"), "Previous completion", "up")
		u:root_command(u:part(id, "pick"), "Accept completion", "enter")
		u:root_command(u:part(id, "tab"), "Accept completion", "tab")
		u:root_command(u:part(id, "dismiss"), "Close completions", "escape")
		for words, name in props.key_map or {} do
			if name == "down" or name == "up" or name == "page_down" or name == "page_up" then
				u:root_command(u:part(id, "move", words), "Move in completions", words)
			elseif name == "enter" or name == "open" then
				u:root_command(u:part(id, "pick", words), "Accept completion", words)
			end
		end
		local card = pencere.div()
			:anchor(pencere.caret_of(props.editor), "below", { gap = 4 })
			:id(id)
			:layer(false)
			:w(props.width or 320)
			:bg(t.popup)
			:rounded(t.radius.card)
			:border(1, t.line)
			:shadow(0, 8, 24, alpha("shadow", 0.4))
			:child(u:list(u:part(id, "list"), {
				items = props.items,
				state = state,
				active = true,
				focusable = false,
				hover_selects = true,
				height = height,
				inset = 3,
				radius = concentric(t, 3),
				row = props.row,
				current = props.current,
				scrollbar = props.scrollbar,
			}):h(shown * height + 6):grow(0))
		return card
	end,
	command = function(u, id, props, state, part, key)
		local list = u.mounts[u:name(id, "list")]
		if part == "dismiss" then
			return true, { kind = "dismiss" }
		elseif part == "next" or part == "previous" or part == "move" then
			if list == nil then
				return false
			end
			local reply = move(u, list, part == "move" and props.key_map[key] or part == "next" and "down" or "up")
			return reply or false
		elseif part == "pick" or part == "tab" then
			for _, item in props.items do
				if item.key == state.cursor and item.enabled ~= false then
					return true, { kind = "pick", item = item }
				end
			end
			return false
		end
		return nil
	end,
	action = function(u, id, props, state, act)
		local part = u:part_of(act.from)
		if part == nil or part.mount ~= id or part.part ~= "list" then
			return nil
		end
		if act.kind == "select" and act.how == "pointer" or act.kind == "open" then
			for _, item in props.items do
				if item.key == act.key and item.enabled ~= false then
					return true, { kind = "pick", item = item }
				end
			end
		end
		return true
	end,
	away = function(_, _, props)
		if #props.items == 0 then
			return nil
		end
		return true, { kind = "dismiss" }
	end,
})
lists.completions = Completions

return lists
