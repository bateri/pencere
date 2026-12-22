-- @pencere/ui, the controls: a field of text, a choice of one among a few, the tabs of a page.
--
--   u:input("query", { state = Q, hint = "Search", label = "Search in files" })   -- change { text }, submit { text, mods }
--   u:segments("view", { items = { { key = "list", title = "List" }, ... }, value = S.view })   -- select { key }
--   u:tabs("tabs", { items = tabs, active = S.active, reorder = true })
--       -- select { key }, close { key }, move { key, before }, context { key, at }

local core = require("./core")
local theme = require("./theme")
local look = require("./look")

local layout = pencere.layout
local alpha = pencere.alpha

local controls = {}

-- Whether a key event is enter or the space bar with no modifier.
local function presses(event)
	local mods = event.mods or {}
	if mods.command or mods.control or mods.alt or mods.shift then
		return false
	end
	return event.key == "enter" or event.key == " "
end

-- --- A field of text ---------------------------------------------------------------------------------

local KINDS = { line = true, secret = true, lines = true }

-- A field of text, the host's own (it is edited as the system's fields are) in a box of the theme.
-- `state.value` is what it holds: the page keeps the table and the field is made to hold what it says
-- whenever it says another thing (`u:field_text`); what the person types is put in it. `label` says
-- what it is to a screen reader (it is needed), `hint` what the field says while it is empty, `kind`
-- is "line" (the default), "secret" or "lines", `tone` ("bad", a role of the theme or any colour the kit takes) colours its edge, `lead` and `trail`
-- are elements before and after the text (an icon, the options of a search): a button as tall as a control in
-- them leaves the field as tall as a control (it stands over the border at the top and the bottom), and a thing
-- taller makes the field as tall as itself. With `select`, what is
-- put in the field is selected in it, as a palette opened again has its query. `escape` makes
-- escape in it an action of its own (`{ kind = "escape" }`), where it would close the layer it is in.
-- `rows` (a field of "lines"; a page asks `pencere.has("ui.input.rows")`) is how many lines the field
-- is as tall as, as the host's own line is tall. `text_size` (a page asks `pencere.has("ui.input.text_size")`)
-- is the size of its text, points: the host sets the field's words, and its hint, in the text of the box
-- the field is in, and this says the size where the page's box does not.
-- `description` is what the field is for, more than its label says: a screen reader reads it after the
-- label (it is the field's `description`, and shows no tooltip).
-- The field's own name is `u:name(id, "field")`; `u:focus(id)` puts the keyboard in it.
controls.input = core.component("input", {
	state = function()
		return { value = "" }
	end,
	check = function(props)
		if type(props.label) ~= "string" then
			return "a field says what it is in words: input(id, { label = })"
		end
		if props.kind ~= nil and not KINDS[props.kind] then
			return 'an input\'s kind is "line", "secret" or "lines", not ' .. tostring(props.kind)
		end
		if props.description ~= nil and type(props.description) ~= "string" then
			return "an input's description is words, not " .. type(props.description)
		end
		if props.rows ~= nil and props.kind ~= "lines" then
			return 'only an input of kind "lines" has rows: input(id, { kind = "lines", rows = 3 })'
		end
		if props.text_size ~= nil and (type(props.text_size) ~= "number" or not (props.text_size > 0)) then
			return "an input's text_size is a number of points above nothing: input(id, { text_size = 14 })"
		end
		return nil
	end,
	view = function(u, id, props, state)
		local t = u.theme
		local name = u:field(u:part(id, "field"))
		if type(state.value) ~= "string" then
			state.value = tostring(state.value or "")
		end
		u:field_text(name, state.value, props.select)
		local ringed = u:keyboard() == name
		-- What the border says is the tone of the field; the keyboard's ring is a ring around the box.
		local edge = props.tone and theme.tone(t, props.tone) or t.line
		local kind = props.kind or "line"
		local rows = props.rows ~= nil and { rows = props.rows } or nil
		local field = pencere.div():text_field(name, kind, rows):focusable():label(props.label):grow(1):min_w(0)
		if props.description ~= nil then
			field:description(props.description)
		end
		-- The host sets the field's words (the hint inside it too) in the text of the box the field is in:
		-- the size is said on the field, where the page gave one.
		if props.text_size ~= nil then
			field:text_size(props.text_size)
		end
		if props.hint ~= nil then
			field:child(pencere.text(props.hint):color(t.ink_quiet))
		end
		-- A field of lines with nothing beside its text is the box itself: the ground, the border and the
		-- padding are the field element's own, so that the host scrolls the text in the padding. The
		-- element that carries the component's name is a plain one around it, as tall as it is.
		if kind == "lines" and props.lead == nil and props.trail == nil then
			if rows == nil then
				field:min_h(t.size.control)
			end
			field
				:px(7)
				:py(4)
				:rounded(t.radius.control)
				:bg(t.field)
				:border(1, edge)
				:motion({ seconds = t.motion, color = true })
			look.ring(field, t, ringed)
			return pencere.div():col():child(field)
		end
		if rows == nil then
			-- As tall as a control, and for a text that says its size, as tall as a line of it comes to at the
			-- least (a line of the host's field is about 1.3 of the size; the host puts its line in the middle).
			local least = t.size.control - 4
			if props.text_size ~= nil then
				least = math.max(least, math.ceil(props.text_size * 1.4))
			end
			field:min_h(least)
		end
		local box = pencere.div()
			:row()
			:items_center()
			:gap(6)
			:min_h(t.size.control)
			:px(7)
			:rounded(t.radius.control)
			:bg(t.field)
			:border(1, edge)
			:motion({ seconds = t.motion, color = true })
		-- The border takes room inside the box, which a slot as tall as a control (a button) would stand that
		-- much too tall in: a slot stands over the border at the top and the bottom, a point each, as it did
		-- where a border took no room. So the box is as tall as it is without the slot, where the slot is no
		-- taller than a control, and where it is taller, as tall as the slot.
		-- (Only an element is given the margin: what is not one is refused where the page is made, as it was.)
		local function slot(element)
			if type(element) == "table" and type(element.my) == "function" then
				element:my(-1)
			end
			return element
		end
		if props.lead ~= nil then
			box:child(slot(props.lead))
		end
		box:child(field)
		for _, element in props.trail or {} do
			box:child(slot(element))
		end
		look.ring(box, t, ringed)
		return box
	end,
	text = function(_, _, _, state, _, _, event)
		state.value = event.text
		return true, { kind = "change", text = event.text }
	end,
	key = function(_, _, props, state, event, part)
		if part ~= "field" then
			return nil
		end
		if event.key == "enter" and (props.kind or "line") ~= "lines" then
			return true, { kind = "submit", text = state.value, mods = event.mods }
		elseif event.key == "escape" and props.escape then
			return true, { kind = "escape" }
		end
		return nil
	end,
})

-- --- A choice of one among a few ----------------------------------------------------------------------

-- A few words side by side, one of them chosen (`value`, a key of `items`): `{ kind = "select", key }`
-- by the pointer, or by the arrow keys, home and end while the chosen one has the keyboard (only the
-- chosen one is in the order of the tab key, as a group of radio buttons is). A screen reader hears
-- radio buttons. An item is `{ key, title, icon, tip, keys }`: its `tip` and the `keys` that do the same
-- are said as a button's are.
controls.segments = core.component("segments", {
	check = function(props)
		if type(props.items) ~= "table" then
			return "segments are a choice among items: segments(id, { items = { { key =, title = } }, value = })"
		end
		return nil
	end,
	view = function(u, id, props)
		local t = u.theme
		local row = pencere.div()
			:row()
			:items_center()
			:gap(2)
			:p(2)
			:no_shrink()
			:rounded(t.radius.control + 2)
			:bg(t.control)
		local chosen = props.value
		if chosen == nil and props.items[1] then
			chosen = props.items[1].key
		end
		for place, item in props.items do
			local part = u:part(id, "item", item.key)
			local on = item.key == props.value
			local over = u:hovered(part)
			local segment = pencere.div()
				:press(part)
				:role("radio")
				:checked(on)
				:position(place, #props.items)
				:label(item.title or tostring(item.key))
				:row()
				:items_center()
				:justify_center()
				:gap(4)
				:h(t.size.control - 6)
				:px(10)
				:rounded(t.radius.control)
				:bg(on and t.chip or over and t.hover or nil)
				:color(on and t.ink or t.ink_dim)
				:motion({ seconds = t.motion, color = true })
			-- Inside the segment: the track holds it with two points around it, and what it is in is as
			-- large as its segments are.
			look.ring(segment, t, u:focus_visible(part), true)
			if item.key == chosen then
				segment:focusable()
			end
			if item.icon ~= nil then
				segment:child(look.icon(item.icon, t.size.icon - 2, on and t.ink or t.ink_dim))
			end
			if item.title ~= nil then
				segment:child(pencere.text(item.title):weight(on and 600 or 500))
			end
			u:tip(segment, item.tip or (item.keys and (item.title or tostring(item.key))), item.keys)
			row:child(segment)
		end
		return row
	end,
	click = function(u, id, props, _, part, key)
		if part ~= "item" then
			return nil
		end
		-- The keyboard goes where the pointer chose, so that the arrow keys go on from there.
		local frame = u:focus(u:name(id, "item", key))
		if key == props.value then
			return frame
		end
		return frame, { kind = "select", key = key }
	end,
	key = function(u, id, props, _, event, part, key)
		if part ~= "item" then
			return nil
		end
		local mods = event.mods or {}
		if mods.command or mods.control or mods.alt then
			return nil
		end
		local at = nil
		for index, item in props.items do
			if item.key == key then
				at = index
			end
		end
		if at == nil then
			return nil
		end
		local to = at
		if event.key == "right" or event.key == "down" then
			to = math.min(at + 1, #props.items)
		elseif event.key == "left" or event.key == "up" then
			to = math.max(at - 1, 1)
		elseif event.key == "home" then
			to = 1
		elseif event.key == "end" then
			to = #props.items
		elseif presses(event) then
			return true, { kind = "select", key = key }
		else
			return nil
		end
		if to == at then
			return false
		end
		local item = props.items[to]
		return u:focus(u:name(id, "item", item.key)), { kind = "select", key = item.key }
	end,
})

-- --- The tabs of a page -----------------------------------------------------------------------------------

local TAB_WIDTH = 200

-- Tabs in a strip that scrolls across: `items` are `{ key, title, hint, icon, trail, dirty, closable, tone,
-- tip, carry }`, `active` the key of the one in front. `icon` and `trail` are elements or what an icon is
-- (a `trail` stands after the title and the hint: a lock, a mark), `tone` any colour the kit takes. A tab with a `carry` (the table of
-- `Element:carry`: `{ text =, url = }` or `{ path = }`) is handed to the host's system drag when the
-- pointer takes it out of the view, as any element that carries is (with `reorder` it is the page's
-- own drag while the pointer is in the view). The pointer chooses one as it goes down on it
-- (`select`), closes one with its cross or the middle button (`close`), asks for its menu with the
-- right button (`context { key, at }`); with `reorder`, a tab dragged onto another is put in front of
-- it (`move { key, before }`: `before` is the key of the tab it goes in front of, nil for the end).
-- A tab with unsaved changes (`dirty`) shows a dot where its cross is until the pointer is over it, and a
-- screen reader says ", not saved" after its title.
-- The tab in front is scrolled into view once the page has been laid out, a `fade` clear of the edge it comes
-- to. The arrow keys, home and end on a tab move to another and choose it. The strip has no scroll bar
-- (`scrollbar = "auto"` gives it the system's), and what is in it thins out `fade` points (22; 0 for none) in
-- from each end that has more tabs past it. A wheel turned down over it, with no trackpad, scrolls it across.
controls.tabs = core.component("tabs", {
	state = function()
		return {}
	end,
	check = function(props)
		if type(props.items) ~= "table" then
			return "tabs are items: tabs(id, { items = { { key =, title = } }, active = })"
		end
		if props.fade ~= nil and (type(props.fade) ~= "number" or props.fade ~= props.fade or props.fade < 0 or props.fade == math.huge) then
			return "the fade of tabs is a number of points, 0 or more: tabs(id, { fade = 22 })"
		end
		return core.scrollbar_check(props, "tabs")
	end,
	view = function(u, id, props, state)
		local t = u.theme
		local strip = pencere.div():id(u:part(id, "strip")):row():scroll():scrollbar_width(props.scrollbar or "none"):scroll_fade(props.fade or 22):grow(1):min_w(0):h(t.size.bar):role("tablist"):fallback_name("Tabs")
		local dragging = props.reorder and u.pointer:dragging() or nil
		local active = props.active
		for place, item in props.items do
			local part = u:part(id, "tab", item.key)
			local on = item.key == active
			local over = u:within(part)
			local tone = item.tone and theme.tone(t, item.tone) or nil
			local ink = on and (tone or t.ink) or (tone or t.ink_dim)
			local tab = pencere.div()
				:press(part)
				:role("tab")
				:selected(on)
				:position(place, #props.items)
				:label(item.dirty and (item.title .. ", not saved") or item.title)
				:row()
				:items_center()
				:gap(6)
				:h_full()
				:px(10)
				:no_shrink()
				:bg(on and t.chip or over and t.hover or nil)
				:color(ink)
				:motion({ seconds = t.motion, color = true })
			-- Inside the tab: the strip that holds it scrolls, and cuts what is outside.
			look.ring(tab, t, u:focus_visible(part), true)
			if on then
				tab:focusable()
			end
			if props.reorder then
				tab:draggable(part):drop_target(part)
			end
			if item.carry ~= nil then
				tab:carry(item.carry)
			end
			if dragging and dragging.target == part then
				tab:outline(1, t.ring, -1)
			end
			if item.icon ~= nil then
				tab:child(look.icon(item.icon, t.size.icon - 1, ink))
			end
			tab:child(pencere.text(item.title):truncate("fade", look.fade(t)):max_w(TAB_WIDTH):weight(on and 600 or 400))
			if item.hint ~= nil then
				tab:child(pencere.text(item.hint):text_size(t.text.small):color(t.ink_quiet):truncate("fade", look.fade(t)):max_w(TAB_WIDTH))
			end
			if item.trail ~= nil then
				tab:child(look.icon(item.trail, t.size.icon - 1, ink))
			end
			if item.closable ~= false and props.closable ~= false then
				local close = pencere.div():size(16, 16):no_shrink():items_center():justify_center()
				if item.dirty and not over then
					close:child(look.glyph("dot", 12, t.ink_dim))
				elseif over or on then
					close:child(u:icon_button(u:part(id, "close", item.key), {
						icon = "close",
						label = "Close " .. item.title,
						size = 16,
					}))
				end
				tab:child(close)
			end
			u:tip(tab, item.tip)
			strip:child(tab)
		end
		return pencere.div():row():items_center():h(t.size.bar):bg(t.surface):child(strip):child(u:rule("y"))
	end,
	press = function(u, id, props, _, part, key, event)
		if part ~= "tab" then
			return nil
		end
		if event.button == "middle" then
			return true, { kind = "close", key = key }
		elseif event.button == "right" then
			return true, { kind = "context", key = key, at = { x = event.x, y = event.y } }
		elseif event.button == "left" then
			local frame = u:focus(u:name(id, "tab", key))
			if key == props.active then
				return frame
			end
			return frame, { kind = "select", key = key }
		end
		return false
	end,
	action = function(u, id, _, _, act)
		local part = u:part_of(act.from)
		if part == nil or part.mount ~= id or part.part ~= "close" or act.kind ~= "press" then
			return nil
		end
		return true, { kind = "close", key = part.key }
	end,
	key = function(u, id, props, _, event, part, key)
		if part ~= "tab" then
			return nil
		end
		local mods = event.mods or {}
		if mods.command or mods.control or mods.alt then
			return nil
		end
		local at = nil
		for index, item in props.items do
			if item.key == key then
				at = index
			end
		end
		if at == nil then
			return nil
		end
		local to = at
		if event.key == "right" then
			to = math.min(at + 1, #props.items)
		elseif event.key == "left" then
			to = math.max(at - 1, 1)
		elseif event.key == "home" then
			to = 1
		elseif event.key == "end" then
			to = #props.items
		elseif presses(event) then
			return false
		else
			return nil
		end
		if to == at then
			return false
		end
		local item = props.items[to]
		return u:focus(u:name(id, "tab", item.key)), { kind = "select", key = item.key }
	end,
	drop = function(u, id, props, _, dropped)
		local source, target = u:part_of(dropped.source), dropped.target and u:part_of(dropped.target)
		if source == nil or target == nil or target.mount ~= id or source.part ~= "tab" or target.part ~= "tab" then
			return false
		end
		local from, to = nil, nil
		for index, item in props.items do
			if item.key == source.key then
				from = index
			end
			if item.key == target.key then
				to = index
			end
		end
		if from == nil or to == nil then
			return false
		end
		-- Dropped on a tab to the right, it goes after it: in front of the one that follows.
		local before = props.items[to]
		if to > from then
			before = props.items[to + 1]
		end
		return true, { kind = "move", key = source.key, before = before and before.key or nil }
	end,
	-- A mouse's wheel turned down, which the strip does not take (it scrolls across only): across, where
	-- the strip can go that way; a turn it cannot make, and one with a modifier held, is the page's.
	wheel = function(u, id, _, _, event)
		local mods = event.mods or {}
		if event.precise or event.dy == 0 or (event.dx or 0) ~= 0 or mods.command or mods.control or mods.alt then
			return nil
		end
		local strip = u:name(id, "strip")
		local extent = layout.scroll_extent(strip)
		if extent == nil then
			return nil
		end
		local _, across = layout.scroll_offset(strip)
		across = across or 0
		local to = math.clamp(across + event.dy, 0, extent.max_offset_x)
		if to == across then
			return nil
		end
		layout.scroll_to(strip, { x = to })
		return true
	end,
	cursor = function()
		return nil
	end,
	settle = function(u, id, props, state)
		local active = props.active
		if active == nil or state.revealed == active then
			return false
		end
		local strip = u:name(id, "strip")
		local tab_box, strip_box = layout.bounds(u:name(id, "tab", active)), layout.bounds(strip)
		if tab_box == nil or strip_box == nil then
			return false
		end
		state.revealed = active
		local _, offset = layout.scroll_offset(strip)
		offset = offset or 0
		-- It stands a fade in from the edge it comes to, out from under the soft edge (as a style sheet's
		-- `scroll-padding` does); where the strip ends, it is the end.
		local margin = props.fade or 22
		local left = tab_box.x - strip_box.x + offset
		local right = left + tab_box.w
		if left - margin < offset then
			layout.scroll_to(strip, { x = left - margin })
		elseif right + margin > offset + strip_box.w then
			layout.scroll_to(strip, { x = right + margin - strip_box.w })
		end
		return false
	end,
})

return controls
