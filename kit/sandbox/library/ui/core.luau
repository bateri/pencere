-- @pencere/ui, the context: what every component is drawn in and told through.
--
-- A page is built afresh for every frame, and so is each component in it: a component is a
-- function the page calls in `render` (`u:button(id, props)`), which returns an element. What it
-- shows is what the page gives it each time (`props`); what the hand did to it (the pointer over
-- it, a button held on it, the keyboard on it) is kept by name in the context, as `pencere.Ui` keeps
-- it; and what a person would miss if it were lost (the row chosen, the folders open, a width) is a
-- table the page may own and pass in (`props.state`), which the component changes in place as the
-- person uses it. A component the page does not give that table keeps it in the context by its name,
-- for as long as it is drawn: one that a render does not draw is forgotten, as a long list is.
--
-- What came of the person's doing is said in `handle`, never in `render`: `u:handle(event)` gives the
-- event to the component it is for and returns whether to draw a frame, the actions that came of it (`{ from =
-- id, kind = "press" }`: what the page does something about) and whether a component took it.
--
--   local u = ui.new()
--   render = function(size, now, reduce_motion)
--       u:begin(size, now, reduce_motion)
--       return u:finish(pencere.div():child(u:button("save", { title = "Save" })))
--   end,
--   handle = function(event)
--       local frame, actions, taken = u:handle(event)
--       for _, act in actions do ... end
--       return frame
--   end,

local theme = require("./theme")
local keys = require("@pencere/keys")

local layout = pencere.layout

-- What two handlers return as one: whether a frame is worth drawing (`true`), whether one took the event
-- (`false`), or neither (nil).
local function either(first, second)
	if first == true or second == true then
		return true
	elseif first == nil then
		return second
	end
	return first
end

local core = {}

-- The command a layer's card lists for giving it up (`layers.shell`): done on the card, as escape does it.
core.DISMISS = "ui.dismiss"

local Ctx = {}
Ctx.__index = Ctx
core.Ctx = Ctx

-- --- Making one -----------------------------------------------------------------------------------

-- A context for a page: `options.theme` changes tokens of the theme (`theme.luau`),
-- `options.density` is "regular" (the default) or "compact", and `options.pointer` is a
-- `pencere.Ui` the page keeps already (a new one where it gives none).
function core.new(options)
	if options ~= nil and type(options) ~= "table" then
		error("ui.new takes a table of options, not " .. type(options), 2)
	end
	options = options or {}
	if options.pointer ~= nil and getmetatable(options.pointer) ~= pencere.Ui then
		error("ui.new's pointer is a pencere.Ui", 2)
	end
	return setmetatable({
		theme = theme.make(options.theme, options.density, 2),
		pointer = options.pointer or pencere.Ui.new(),
		size = { w = 0, h = 0 },
		now = 0,
		reduce_motion = false,
		-- The components of the last render, by name, and the names of their parts; what the next
		-- event is told through. Made again by each render.
		mounts = {},
		parts = {},
		-- The fields and editors the keyboard goes into as text, by name (`u:field`).
		fields = {},
		-- The layers (dialogs, palettes) of the last render, in order (the last is in front), and
		-- by name; where the keyboard was before each opened.
		layers = {},
		open = {},
		saved = {},
		top = nil,
		top_box = nil,
		front = nil,
		-- What a component keeps by its name where the page gives it no table: { name =, state =,
		-- seen = }.
		memory = {},
		-- What the host holds in each field a component drew, as far as the context knows it: the text
		-- the person made or the page filled in it last.
		held = {},
		-- The commands of the last render (`ui.commands`), by id; and those components ask to be written
		-- on the page's outermost box, for `finish` to write.
		commands = {},
		queued = {},
		-- Where the keyboard is: "page", or the name of a field or an editor that has it.
		holder = "page",
		-- The last of what the person did was a key: the ring of what has the keyboard is drawn.
		keyed = false,
		-- A part a button went down on that follows the pointer until it comes up: { mount =, name =,
		-- key =, from = }.
		capture = nil,
		-- The pointer's shape the context last asked for.
		cursor = nil,
		-- The modifiers held as the last event told them (`{ shift =, control =, alt =, command = }`), and
		-- the pointer's last place: where a drag goes on (a card with the copy's mark while alt is held) and
		-- is pointed again at the rows it is over when they move under a pointer that does not.
		mods = {},
		at = nil,
		-- The card of the drag the render drew (`Ctx:drag_card`), and what the press that began the drag held:
		-- `{ source, mount, part, key, list }`, the part of a component it is (`Ctx:drag_of`).
		card = nil,
		held_drag = nil,
		-- The ids around the element the pointer is over and the one the keyboard is on, as the page
		-- was last laid out: sets, read by `within` and `focus_within`.
		hover_path = {},
		focus_path = {},
		-- What the render asks of the frames: one now, or one at a time.
		animating = false,
		wake = nil,
		building = false,
		stack = {},
	}, Ctx)
end

-- --- Components -----------------------------------------------------------------------------------

-- A component: `spec.view(u, id, props, state) -> Element` draws it. The other members of `spec`
-- are optional:
--
--   state(props) -> table     what it keeps that a person would miss, as it starts
--   check(props) -> words     why the props are wrong (raised at the line of the page that drew it)
--   click(u, id, props, state, part, key, event)      a left click on it or a part of it
--   press(u, id, props, state, part, key, event)      any button went down on it. A third value, true, says
--                                                     the part is one that is held and dragged: `drag`
--                                                     and `release` come to the component until it is up
--   drag(u, id, props, state, part, key, at)          the pointer moved with the button held that
--                                                     went down on it (`press` took it): at.x, at.y,
--                                                     at.dx, at.dy from where it went down
--   release(u, id, props, state, part, key, at)       that button came up
--   drop(u, id, props, state, dropped, event)         what was dragged off it was put down (`event`: the release, with the
--                                                     modifiers held as it came up)
--   key(u, id, props, state, event, part, key)        a key, while the keyboard is on it or in it
--   text(u, id, props, state, part, key, event)       a field of it changed
--   command(u, id, props, state, part, key, event)    a command it wrote was asked for
--   scrolled(u, id, props, state, part, key, box)     a box of it was scrolled
--   wheel(u, id, props, state, event, part, key)      a wheel no box that scrolls took (`dx`, `dy` of what is left)
--                                                     turned over it or a part of it
--   editor(u, id, props, state, event)                an event of the editor `props.editor`
--   away(u, id, props, state, event, hit)             a button went down outside it, or into a field outside
--                                                     it (`hit`: the field), and a popover closes
--   wake(u, id, props, state, event)                  a time it asked to be woken at (`pencere.time.wake`) has come
--   dismiss(u, id, props, state)                      escape came to it as the layer in front: what it says
--                                                     of that (`{ kind = "dismiss" }` where it says nothing)
--   action(u, id, props, state, action)               an action of a component inside it
--   hover(u, id, props, state, part, key)             the pointer came over it or a part of it
--   cursor(u, id, props, state, part, key)            the pointer's shape over it
--   settle(u, id, props, state) -> boolean            the page was laid out
--   dragging(u, id, props, state, drag) -> shape      the pointer's shape while what is dragged is a part of it
--                                                     (`drag`: `{ source, at, target }`, as `Ui:dragging` says)
--
-- A handler answers `frame, action`: whether a frame is worth drawing (`false` for "taken, no frame") and the
-- action that came of it, or nil for "not mine", and the event goes on to the component around it.
-- An action is `{ kind = ..., ... }`; `from` is the component's name unless it says another.
function core.component(name, spec)
	if type(name) ~= "string" then
		error("a component takes a name, then what the component is", 2)
	end
	if type(spec) ~= "table" or type(spec.view) ~= "function" then
		error("a component has a view: component(name, { view = function(u, id, props, state) ... end })", 2)
	end
	return function(u, id, props)
		if getmetatable(u) ~= Ctx then
			error("a component is drawn in a context: u:" .. name .. "(id, props)", 2)
		end
		if type(id) ~= "string" then
			error("a " .. name .. " is named by a string, not " .. type(id), 2)
		end
		if props ~= nil and type(props) ~= "table" then
			error("a " .. name .. "'s props are a table, not " .. type(props), 2)
		end
		props = props or {}
		if spec.check then
			local wrong = spec.check(props)
			if wrong then
				error(wrong, 2)
			end
		end
		if not u.building then
			error("a component is drawn in render, between u:begin and u:finish", 2)
		end
		if u.mounts[id] then
			error("two components on the page are named " .. id, 2)
		end
		return u:_mount(name, spec, id, props)
	end
end

-- The time (on the clock of `render`) a thing named `key` was first drawn in the run of renders it
-- has been drawn in without a gap: what a component that waits before it answers (a dialog's guard)
-- counts from. A render that does not draw it forgets it, so the next time it is drawn is a new first.
function Ctx:first_drawn(key)
	local name = "\0drawn\0" .. key
	local kept = self.memory[name]
	if kept == nil then
		kept = { name = "drawn", at = self.now }
		self.memory[name] = kept
	end
	kept.seen = true
	return kept.at
end

-- When `first_drawn` said the thing named `key` was first drawn, or nil where it is not on the page.
function Ctx:drawn_at(key)
	local kept = self.memory["\0drawn\0" .. key]
	return kept and kept.at
end

function Ctx:_mount(name, spec, id, props)
	local state = props.state
	if spec.state then
		if state == nil then
			local kept = self.memory[id]
			if kept == nil or kept.name ~= name then
				kept = { name = name, state = spec.state(props) }
				self.memory[id] = kept
			end
			kept.seen = true
			state = kept.state
		else
			-- The page's table, with what it does not say yet as the component starts it.
			for key, value in spec.state(props) do
				if state[key] == nil then
					state[key] = value
				end
			end
		end
	end
	local mount = {
		id = id,
		name = name,
		spec = spec,
		props = props,
		state = state,
		-- The component whose view drew this one, if one did.
		parent = self.stack[#self.stack],
	}
	self.mounts[id] = mount
	table.insert(self.stack, id)
	local element = spec.view(self, id, props, state)
	table.remove(self.stack)
	if getmetatable(element) ~= pencere.Element then
		error("the view of " .. name .. " " .. id .. " gave no element", 0)
	end
	-- The component's element carries its name, so that the elements inside it find it around them
	-- (`pencere.layout.path_of`).
	if element.meta.id == nil then
		element:id(id)
	elseif element.meta.id ~= id then
		error("the element of " .. name .. " " .. id .. " is named " .. tostring(element.meta.id), 0)
	end
	return element
end

-- The name of the part `part` of the component `id` (with `key`, one of many: a row, a tab): what
-- the component names an element inside it by, and how what is done to that element finds the
-- component. Parts are `id/part` and `id/part/key`.
function Ctx:part(id, part, key)
	local name
	if key == nil then
		name = id .. "/" .. part
	else
		name = id .. "/" .. part .. "/" .. tostring(key)
	end
	self.parts[name] = { mount = id, part = part, key = key }
	return name
end

-- The name `u:part(id, part, key)` gives, with nothing made of it (a component that is asked after
-- the render, in `settle`, names its parts as it did in `view`).
function Ctx:name(id, part, key)
	if key == nil then
		return id .. "/" .. part
	end
	return id .. "/" .. part .. "/" .. tostring(key)
end

-- What the part named `name` is: { mount = the component's name, part =, key = }, or nil.
function Ctx:part_of(name)
	return self.parts[name]
end

-- The component whose element or part is named `name`, with the part and its key (nil for the
-- component's own element).
function Ctx:_owner(name)
	if name == nil then
		return nil
	end
	local mount = self.mounts[name]
	if mount then
		return mount, nil, nil
	end
	local part = self.parts[name]
	if part then
		mount = self.mounts[part.mount]
		if mount then
			return mount, part.part, part.key
		end
	end
	return nil
end

-- The component around `mount`: the one whose view drew it, else the nearest around its element.
function Ctx:_parent(mount)
	if mount.parent then
		return self.mounts[mount.parent]
	end
	local path = layout.path_of(mount.id)
	for index = 2, #path do
		local around = self.mounts[path[index]]
		if around then
			return around
		end
	end
	return nil
end

-- --- What a component reads as it draws ------------------------------------------------------------

-- The ids around `name` as the page was last laid out (it among them), as a set.
local function around(name)
	local set = {}
	if name ~= nil then
		for _, id in layout.path_of(name) do
			set[id] = true
		end
	end
	return set
end

-- The pointer is over the element `id` (one that answers it).
function Ctx:hovered(id)
	return self.pointer.hover == id
end

-- The pointer is over `id` or over something inside it: a tab, or its button that closes it.
function Ctx:within(id)
	return self.pointer.hover == id or self.hover_path[id] == true
end

-- The pointer is over `id` or what is in it, whether or not any of it answers the pointer (a card
-- that is only read): as the page was last laid out, at the place the pointer last was.
function Ctx:over(id)
	local at = self.at
	if at == nil then
		return false
	end
	for _, name in layout.ids_at(at) do
		if name == id then
			return true
		end
	end
	return false
end

-- A button went down on `id` and is held there.
function Ctx:pressed(id)
	return self.pointer.pressed == id and self.pointer.hover == id
end

-- The keyboard is on `id`: what the page marks `focused()`, so that its commands can be done.
function Ctx:focused(id)
	return self:target() == id
end

-- The keyboard is on `id` or on something inside it.
function Ctx:focus_within(id)
	return self:target() == id or self.focus_path[id] == true
end

-- The keyboard is on `id`, and a key brought it there: its ring is drawn.
function Ctx:focus_visible(id)
	return self.keyed and self:target() == id
end

-- Where the keyboard is: "page", or the name of the field or editor that has it.
function Ctx:keyboard()
	return self.holder
end

-- What a key goes to: the field or editor that has the keyboard, else the element it is on.
function Ctx:target()
	if self.holder ~= "page" then
		return self.holder
	end
	return self.pointer.focus
end

-- The name of the layer in front that holds the keyboard (a dialog, a palette), or nil (`u:modal()`
-- with no name is this; with one it draws a modal, `layers.luau`).
function Ctx:front_modal()
	return self.top
end

-- The element `id` is a field or an editor: the keyboard goes into it as text, and `u:focus` sends it
-- there (`keyboard = { field = id }`). A component says so of its fields as it draws them; a page
-- says it of its own that the context moves the keyboard to.
function Ctx:field(id)
	self.fields[id] = true
	return id
end

-- The text the page wants in the field `name`, which the context sees to: where the host is not known
-- to hold it, it is filled at the next wake (`select`: what is selected in it, as `pencere.fill`
-- takes it). A field is empty when it is made, and a person's typing is told back
-- (`text`), so the page that keeps the text in a table need only say it every render.
function Ctx:field_text(name, wanted, select)
	if wanted == nil or self.held[name] == wanted then
		return
	end
	if self.held[name] == nil and wanted == "" then
		self.held[name] = wanted
		return
	end
	self.held[name] = wanted
	pencere.time.after(0, function()
		if self.held[name] ~= wanted then
			return nil
		end
		pencere.fill(name, { text = wanted, select = select })
		return nil
	end)
end

-- `element` says `words` while the pointer rests on it, with the keys that do the same as the
-- platform writes them (`@pencere/keys`). Nothing, for no words.
function Ctx:tip(element, words, shortcut)
	if words ~= nil then
		element:tip(words, shortcut and keys.label(shortcut) or nil)
	end
	return element
end

-- A command a component of the page asks for while it is drawn, written on the page's outermost box
-- (the box `finish` is given) so that it is done whatever has the keyboard: the keys of a list of
-- completions, which the editor under it would take. `id` is a part's name (`u:part`), and the
-- command comes back to the component as `command`.
function Ctx:root_command(id, title, shortcut)
	table.insert(self.queued, { id = id, title = title, keys = shortcut })
end

-- The render wants a frame at once (something moves), or one at the time `at` at the latest.
function Ctx:animate()
	self.animating = true
end

function Ctx:wake_at(at)
	if self.wake == nil or at < self.wake then
		self.wake = at
	end
end

-- What is dragged now where it is a part of a component: `{ source, mount, part, key, list }` (the name of the element
-- dragged, the component and the part of it that is, and whether it is rows of a list that go), nil where nothing is
-- dragged or what is has no component. Said as the button went down, so that a component asks it as it is drawn, before the
-- parts of this render are made.
function Ctx:drag_of()
	local dragging = self.pointer:dragging()
	local held = self.held_drag
	if dragging ~= nil and held ~= nil and held.source == dragging.source then
		return held
	end
	return nil
end

-- What is dragged now, once the pointer has moved far enough for it to be a drag: `{ source, from, at, target }` (the
-- name of the element dragged, where the button went down, where the pointer is, and the element that takes a drop
-- where it is: a row of a list, or what the page made a `drop_target`), nil where nothing is.
function Ctx:dragging()
	return self.pointer:dragging()
end

-- The card that goes with the pointer while rows are dragged (`card`, an overlay a component made): written on the
-- page's outermost box by `finish`, so that it is over everything and the rows it stands over are not what holds it.
-- One drag is one card.
function Ctx:drag_card(card)
	self.card = card
end

-- The layer `id` (a dialog, a palette) is drawn in this render, in front of those drawn before it:
-- while it is in front, the keyboard steps among what is inside it alone, and escape closes it.
-- When it opens the keyboard goes into it (to `options.initial`, else the first thing in it that
-- takes it), and when it closes back to where it was. A layer that is not `modal` (a popover) leaves
-- the keyboard where it is and the page open to it; escape still closes it. `options.within` is the
-- name of the box the keyboard stays in, for a layer that is a part of what `id` is (a drawer, in a
-- split that holds the page as well): without it the keyboard stays in `id`.
function Ctx:layer(id, options)
	options = options or {}
	table.insert(self.layers, { id = id, within = options.within, initial = options.initial, modal = options.modal ~= false })
end

-- --- Moving the keyboard ---------------------------------------------------------------------------

-- How many frames what the keyboard is sent to (a layer that opened, a bar the page just made) is
-- waited for to be laid out, before the keyboard is left where it is.
local ENTER_TRIES = 4


-- Whether `id` is inside the layer `layer`, as the page was last laid out.
local function inside(id, layer)
	for _, around_id in layout.path_of(id) do
		if around_id == layer then
			return true
		end
	end
	return false
end

-- Keeps where the keyboard was sent: the open layers `id` is in (none for what is not laid out yet), for the
-- layer that closes, which gives the keyboard back only where it is its own (`finish`).
function Ctx:_sent(id)
	self.sends = (self.sends or 0) + 1
	local layers = {}
	for name, layer in self.open do
		if inside(id, layer.within or name) then
			layers[name] = true
		end
	end
	self.sent = layers
end

-- Puts the keyboard on `id`: into it, where it is a field or an editor (`u:field`), else on it as
-- the page's. True: the page is to be drawn with it there.
function Ctx:focus(id, tries)
	if id ~= nil and not self.fields[id] and self.fields[id .. "/field"] then
		-- A component that is a field (an input) is named by its own name.
		id = id .. "/field"
	end
	if id == nil then
		self.sent = nil
		self.pointer.focus = nil
		self.holder = "page"
		pencere.focus(nil)
		return true
	end
	self:_sent(id)
	if not self.fields[id] and layout.bounds(id) == nil and (tries or 0) < ENTER_TRIES then
		-- Nothing of that name is laid out yet (an answer that opens a find bar and sends the keyboard
		-- into it): the keyboard goes there at the next frame, when the page has it.
		pencere.time.after(0, function()
			return self:focus(id, (tries or 0) + 1)
		end)
		return true
	end
	self.pointer:focus_on(id)
	if self.fields[id] then
		self.holder = id
		pencere.focus(id)
		return true
	end
	self.holder = "page"
	pencere.focus(nil)
	return true
end

-- What takes the keyboard, in the order of the page: inside the layer in front where there is one.
function Ctx:_order()
	local order = layout.focus_order()
	local top = self.top_box
	if top == nil then
		return order
	end
	local held = {}
	for _, id in order do
		if inside(id, top) then
			table.insert(held, id)
		end
	end
	return held
end

-- Moves the keyboard to the next that takes it (the one before, `back`), round from the last to
-- the first. True, or nil where nothing takes it.
function Ctx:_step(back)
	local order = self:_order()
	local count = #order
	if count == 0 then
		return nil
	end
	local now = self:target()
	local at = nil
	for index, id in order do
		if id == now then
			at = index
			break
		end
	end
	local next_at
	if at == nil then
		next_at = back and count or 1
	elseif back then
		next_at = (at - 2) % count + 1
	else
		next_at = at % count + 1
	end
	return self:focus(order[next_at])
end


-- A layer opened: the keyboard into it. The layout it is looked for in may still be the one before
-- it was drawn (a wake can come before the frame that drew it is laid out): then it is looked for
-- again at the next wake.
function Ctx:_enter(id, tries)
	local layer = self.open[id]
	if layer == nil then
		return nil
	end
	if layout.bounds(id) == nil then
		tries = (tries or 0) + 1
		if tries < ENTER_TRIES then
			pencere.time.after(0, function()
				return self:_enter(id, tries)
			end)
		end
		return nil
	end
	local initial = layer.initial
	if initial == nil then
		for _, candidate in self:_order() do
			if inside(candidate, layer.within or id) then
				initial = candidate
				break
			end
		end
	end
	if initial == nil then
		-- Nothing in it takes the keyboard in the layout there is (a layer that is in a box the page had
		-- before, as a drawer is, may not be laid out yet): it is looked for again at the next wake.
		tries = (tries or 0) + 1
		if tries < ENTER_TRIES then
			pencere.time.after(0, function()
				return self:_enter(id, tries)
			end)
		end
		return nil
	end
	return self:focus(initial)
end

-- A layer closed: the keyboard back where it was before it opened, unless it was sent somewhere since
-- (`sends`: how often it had been as the layer closed; `saved` is nil where the page had sent it by then). A frame
-- either way: the page wrote its commands before the layer was known to be gone (`finish`), as if they were behind it.
function Ctx:_leave(saved, sends)
	if saved ~= nil and self.sends == sends then
		self.pointer.focus = saved.focus
		self.holder = saved.keyboard
		pencere.focus(if saved.keyboard ~= "page" then saved.keyboard else nil)
	end
	return true
end

-- --- The render -------------------------------------------------------------------------------------

-- A render begins: `size`, `now` and `reduce_motion` as the page was given them.
function Ctx:begin(size, now, reduce_motion)
	self.size, self.now, self.reduce_motion = size, now, reduce_motion and true or false
	self.renders = (self.renders or 0) + 1
	self.mounts, self.parts, self.fields, self.layers, self.stack = {}, {}, {}, {}, {}
	self.card = nil
	self.commands = {}
	self.queued = {}
	self.animating, self.wake = false, nil
	for _, kept in self.memory do
		kept.seen = false
	end
	self.hover_path = around(self.pointer.hover)
	self.focus_path = around(self:target())
	self.building = true
end

-- The render made `root`: what a component no longer drawn kept is forgotten, and a layer that came
-- or went moves the keyboard. `root`, whether the page wants the next frame at once, and the time
-- of one it wants later: what `render` returns.
function Ctx:finish(root)
	self.building = false
	for _, command in self.queued do
		root:command(command.id, command.title, command.keys, true)
	end
	if self.card ~= nil then
		-- The card of a drag is the last thing on the page and over all of it (an overlay).
		root:child(self.card)
	end
	for id, kept in self.memory do
		if not kept.seen then
			self.memory[id] = nil
		end
	end
	for name in self.held do
		if not self.fields[name] then
			self.held[name] = nil
		end
	end
	local opened = {}
	local last_modal = nil
	for _, layer in self.layers do
		if layer.modal then
			opened[layer.id] = layer
			last_modal = layer
		end
	end
	-- The layers that closed give the keyboard back to where it was before the first of them, unless the page
	-- sent it out of them itself.
	local back, elsewhere = nil, self.sent ~= nil
	for id in self.open do
		if opened[id] == nil then
			local saved = self.saved[id]
			self.saved[id] = nil
			if back == nil or saved.at < back.at then
				back = saved
			end
			if self.sent ~= nil and self.sent[id] then
				elsewhere = false
			end
		end
	end
	-- A render asks for nothing: the keyboard is moved by the kit's timer, at the next wake (the
	-- frame after this one).
	if back ~= nil then
		local saved, sends = if elsewhere then nil else back, self.sends
		pencere.time.after(0, function()
			return self:_leave(saved, sends)
		end)
	end
	if back == nil or elsewhere then
		back = { focus = self.pointer.focus, keyboard = self.holder }
	end
	for id in opened do
		if self.open[id] == nil then
			self.saved[id] = { focus = back.focus, keyboard = back.keyboard, at = self.renders }
			self.sent = nil
			pencere.time.after(0, function()
				return self:_enter(id)
			end)
		end
	end
	self.open = opened
	self.top = last_modal and last_modal.id or nil
	self.top_box = last_modal and (last_modal.within or last_modal.id) or nil
	local last = self.layers[#self.layers]
	self.front = last and last.id or nil
	return root, self.animating, self.wake
end

-- The page was laid out: what a component brings back within the layout (a tab scrolled into
-- view). Whether something changed, and the page is to be drawn again.
function Ctx:settle()
	local again = false
	-- What a drag is over is what the page was laid out with: rows that scrolled under a pointer that did not move are
	-- not the ones it was over.
	if self.at ~= nil and self.pointer:dragging() ~= nil and self.pointer:point(layout, self.at) then
		again = true
	end
	for _, mount in self.mounts do
		if mount.spec.settle and mount.spec.settle(self, mount.id, mount.props, mount.state) then
			again = true
		end
	end
	return again
end

-- --- Events ----------------------------------------------------------------------------------------

-- What one event came to: whether to draw, the actions for the page, whether a component took it.
local function outcome()
	return { frame = nil, actions = {}, taken = false }
end

local function call(u, mount, handler, ...)
	local fn = mount.spec[handler]
	if fn == nil then
		return nil
	end
	return fn(u, mount.id, mount.props, mount.state, ...)
end

-- The layer `mount` gives up (a layer's own "Close"): what its `dismiss` says, or the dismissal itself where it says
-- none; the event is taken.
function Ctx:_give_up(out, mount)
	out.taken = true
	out.frame = either(out.frame, true)
	if mount.spec.dismiss then
		local frame, action = call(self, mount, "dismiss")
		out.frame = either(out.frame, frame)
		self:_emit(out, mount, action)
	else
		self:_emit(out, mount, { kind = "dismiss" })
	end
end

-- `action` came of `mount`: each component around it may take it and say another of its own
-- (`action`); what none takes is the page's.
function Ctx:_emit(out, mount, action)
	if action == nil then
		return
	end
	if type(action) ~= "table" or type(action.kind) ~= "string" then
		error("an action of " .. mount.name .. " " .. mount.id .. " is a table with a kind", 0)
	end
	action.from = action.from or mount.id
	local at = mount
	while true do
		local parent = self:_parent(at)
		if parent == nil then
			break
		end
		local frame, instead = call(self, parent, "action", action)
		if frame ~= nil then
			out.frame = either(out.frame, frame)
			if instead == nil then
				return
			end
			instead.from = instead.from or parent.id
			action = instead
		end
		at = parent
	end
	table.insert(out.actions, action)
end

-- Gives `mount` what `handler` is told, and what it does not take to the components around it.
-- Whether one took it.
function Ctx:_bubble(out, mount, handler, ...)
	local at = mount
	while at do
		local frame, action = call(self, at, handler, ...)
		if frame ~= nil then
			out.frame = either(out.frame, frame)
			out.taken = true
			self:_emit(out, at, action)
			return true
		end
		at = self:_parent(at)
	end
	return false
end

-- Tells the owner of `name` (its own element or a part) what `handler` is told. Whether it took it.
function Ctx:_tell(out, name, handler, ...)
	local mount, part, key = self:_owner(name)
	if mount == nil then
		return false
	end
	local frame, action = call(self, mount, handler, part, key, ...)
	if frame == nil then
		return false
	end
	out.frame = either(out.frame, frame)
	out.taken = true
	self:_emit(out, mount, action)
	return true
end

-- The pointer's shape over what it is over now, as the component that owns it says.
function Ctx:_cursor()
	-- Rows that are dragged say what the pointer is while they go, wherever it is: over what takes them or not.
	local drag = self.pointer:dragging()
	if drag ~= nil then
		local source = self:_owner(drag.source)
		if source ~= nil and source.spec.dragging ~= nil then
			local shape = call(self, source, "dragging", drag)
			if shape ~= nil then
				return shape
			end
		end
	end
	local capture = self.capture
	if capture then
		local mount = self.mounts[capture.mount]
		return mount and call(self, mount, "cursor", capture.part, capture.key) or nil
	end
	local mount, part, key = self:_owner(self.pointer.hover)
	if mount then
		return call(self, mount, "cursor", part, key)
	end
	return nil
end

-- An answer to the pointer that says no shape is the arrow, and none is kept from the last: the shape
-- a component asks for is said at each input of the pointer over it, not only when it changes. Where
-- none asks, nothing is said: the shape is the page's, whether it asked before the library had the
-- input or asks after. `self.cursor` is the shape a component asks for now, nil where none.
function Ctx:_pointer_shape(out)
	self.cursor = self:_cursor()
	if self.cursor ~= nil then
		pencere.cursor(self.cursor)
	end
end

-- The inputs of the pointer besides a move, a leave, a press and a release (which say the shape
-- where they are handled): their answer is the pointer's too.
local OTHER_POINTER_INPUTS = {
	wheel = true,
	extra_press = true,
	extra_release = true,
	magnify = true,
	smart_magnify = true,
	rotate = true,
	swipe = true,
	pressure = true,
}

local EDITOR_EVENTS = {
	edit = true,
	selection = true,
	viewport = true,
	editor_refused = true,
	found = true,
	editor_ready = true,
	gutter = true,
	hover = true,
	target = true,
	keymap_pending = true,
}

-- Where a component takes words it takes an element too: `value` is words (a string or a number), set in
-- `color`, or an element the page made, as it made it.
function core.words_or_element(value, color)
	if getmetatable(value) == pencere.Element then
		return value
	end
	return pencere.text(value):color(color)
end

-- Why `value` is neither words nor an element (what `core.words_or_element` takes), or nil: `what` names it.
function core.words_check(value, what)
	if value ~= nil and type(value) ~= "string" and type(value) ~= "number" and getmetatable(value) ~= pencere.Element then
		return what .. " is words or an element, not " .. type(value)
	end
	return nil
end

-- What a component with a field of text of its own hands to the field (`u:input`) of what the page said of
-- it: the field's own `lead`, `trail`, `description` and `text_size`, taken from `from` and put in `into`
-- (what the component asks of the field besides), which it returns.
function core.field_options(from, into)
	into.lead = from.lead
	into.trail = from.trail
	into.description = from.description
	into.text_size = from.text_size
	return into
end

-- Why the `scrollbar` of a component that holds a box that scrolls is none of the two words (`"auto"` and
-- `"none"`, as `Element:scrollbar_width` takes them), or nil.
function core.scrollbar_check(props, what)
	if props.scrollbar ~= nil and props.scrollbar ~= "auto" and props.scrollbar ~= "none" then
		return what .. ' says its scrollbar is "auto" or "none", not ' .. tostring(props.scrollbar)
	end
	return nil
end

-- Gives the event to the component it is for: whether to draw a frame, the actions that came of it for the page,
-- and whether a component took it (an event no component took is the page's to do something with).
function Ctx:handle(event)
	local out = outcome()
	local kind = event.type
	if event.mods ~= nil then
		self.mods = event.mods
	end
	if kind == "mods" then
		-- A modifier went down or up with no other key: a drag that shows what it does with alt held shows it.
		if self.pointer:dragging() ~= nil then
			out.frame = either(out.frame, true)
		end
	elseif kind == "move" or kind == "leave" then
		local at = kind == "move" and { x = event.x, y = event.y } or nil
		self.at = at
		if self.pointer:point(layout, at) then
			out.frame = either(out.frame, true)
			local mount, part, key = self:_owner(self.pointer.hover)
			if mount then
				local frame, action = call(self, mount, "hover", part, key)
				if frame ~= nil then
					out.frame = either(out.frame, frame)
					self:_emit(out, mount, action)
				end
			end
		end
		local capture = self.capture
		-- The press became a selection of the page's words: its release will not come.
		if capture and event.taken then
			self.capture = nil
			out.frame = either(out.frame, true)
		elseif capture and at then
			local mount = self.mounts[capture.mount]
			if mount then
				local frame, action = call(self, mount, "drag", capture.part, capture.key, {
					x = at.x,
					y = at.y,
					dx = at.x - capture.from.x,
					dy = at.y - capture.from.y,
				})
				out.frame = either(out.frame, frame)
				out.taken = true
				self:_emit(out, mount, action)
			end
		end
		self:_pointer_shape(out)
	elseif kind == "press" then
		self.keyed = false
		if event.place then
			self.holder = event.place.editor
		elseif event.button == "left" and self.holder ~= "page" then
			-- A press outside every editor and field takes the keyboard back to the page.
			self.holder = "page"
		end
		local at = { x = event.x, y = event.y }
		local hit = self.pointer:press(layout, at)
		out.frame = either(out.frame, true)
		self.held_drag = nil
		local held = self.pointer.drag
		if held ~= nil then
			local owner, part, key = self:_owner(held.source)
			if owner ~= nil then
				self.held_drag = { source = held.source, mount = owner.id, part = part, key = key, list = owner.spec.dragging ~= nil }
			end
		end
		-- A component that a press outside it closes (a popover) is told of it.
		for _, away in self.mounts do
			if away.spec.away and not (hit ~= nil and inside(hit, away.id)) then
				local frame, action = call(self, away, "away", event, hit)
				if frame ~= nil then
					out.frame = either(out.frame, frame)
					self:_emit(out, away, action)
				end
			end
		end
		local mount, part, key = self:_owner(hit)
		if mount then
			local frame, action, grip = call(self, mount, "press", part, key, event)
			if frame ~= nil then
				out.frame = either(out.frame, frame)
				out.taken = true
				self:_emit(out, mount, action)
				if event.button == "left" and grip and mount.spec.drag then
					self.capture = { mount = mount.id, part = part, key = key, from = at }
				end
			end
		end
		self:_pointer_shape(out)
	elseif kind == "release" then
		local at = { x = event.x, y = event.y }
		local capture = self.capture
		self.capture = nil
		if capture then
			local mount = self.mounts[capture.mount]
			if mount then
				local frame, action = call(self, mount, "release", capture.part, capture.key, {
					x = at.x,
					y = at.y,
					dx = at.x - capture.from.x,
					dy = at.y - capture.from.y,
				})
				out.frame = either(out.frame, frame)
				out.taken = true
				self:_emit(out, mount, action)
			end
		end
		local clicked = self.pointer:release(layout, at)
		out.frame = either(out.frame, true)
		local dropped = self.pointer:take_drop()
		if dropped then
			local mount = self:_owner(dropped.source)
			if mount then
				local frame, action = call(self, mount, "drop", dropped, event)
				if frame ~= nil then
					out.frame = either(out.frame, frame)
					out.taken = true
					self:_emit(out, mount, action)
				end
			end
		elseif clicked ~= nil and event.button == "left" and not capture then
			self:_tell(out, clicked, "click", event)
		end
		self:_pointer_shape(out)
	elseif kind == "key" then
		self.keyed = true
		if event.key == "escape" and self.pointer:cancel_drag() then
			out.taken = true
			out.frame = either(out.frame, true)
			return out.frame, out.actions, out.taken
		end
		local mount, part, key = self:_owner(self:target())
		if mount == nil and self.top then
			mount = self.mounts[self.top]
		end
		local taken = false
		if mount then
			local frame, action = call(self, mount, "key", event, part, key)
			if frame ~= nil then
				out.frame = either(out.frame, frame)
				out.taken = true
				self:_emit(out, mount, action)
				taken = true
			else
				local parent = self:_parent(mount)
				taken = parent ~= nil and self:_bubble(out, parent, "key", event)
			end
		end
		if not taken then
			local mods = event.mods or {}
			local plain = not (mods.command or mods.control or mods.alt)
			if event.key == "tab" and plain then
				local frame = self:_step(mods.shift)
				if frame then
					out.frame = either(out.frame, frame)
					out.taken = true
				end
			elseif event.key == "escape" and self.front and self.mounts[self.front] then
				local front = self.mounts[self.front]
				out.taken = true
				out.frame = either(out.frame, true)
				if front.spec.dismiss then
					local frame, action = call(self, front, "dismiss")
					out.frame = either(out.frame, frame)
					self:_emit(out, front, action)
				else
					self:_emit(out, front, { kind = "dismiss" })
				end
			end
		end
	elseif kind == "wake" then
		for _, mount in self.mounts do
			if mount.spec.wake then
				local frame, action = call(self, mount, "wake", event)
				if frame ~= nil then
					out.frame = either(out.frame, frame)
					self:_emit(out, mount, action)
				end
			end
		end
	elseif kind == "text" then
		self.held[event.field] = event.text
		self:_tell(out, event.field, "text", event)
	elseif kind == "focus" then
		-- The person clicked into a field, or the keyboard went back to the page of itself.
		self.keyed = false
		if event.field ~= nil then
			self.holder = event.field
			self.pointer.focus = event.field
			-- A click into a field is a press the host keeps (the page hears no `press`): a component that
			-- a press outside it closes is told of it too, where the field is not inside it.
			for _, away in self.mounts do
				if away.spec.away and not inside(event.field, away.id) then
					local frame, action = call(self, away, "away", event, event.field)
					if frame ~= nil then
						out.frame = either(out.frame, frame)
						self:_emit(out, away, action)
					end
				end
			end
		else
			self.holder = "page"
		end
		out.frame = either(out.frame, true)
	elseif kind == "command" and event.target ~= nil then
		-- A command done on one element (the row an agent or a screen reader chose "Delete" of): the page
		-- is told the command and which element it is done on, and the part of a component the element is
		-- (`key`, a row's), so that it does it to that one and not to what the page has chosen.
		local mount, _, key = self:_owner(event.target)
		if event.id == core.DISMISS and mount ~= nil then
			-- A layer's own "Close": given up as escape gives it up, and only the modal layer in front is (a
			-- reference that is old does not give up one that is behind another, and the page is not told it
			-- was done).
			if mount.id == self.top then
				self:_give_up(out, mount)
			end
		else
			out.taken = true
			out.frame = either(out.frame, true)
			table.insert(out.actions, { from = "commands", kind = "command", id = event.id, target = event.target, key = key })
		end
	elseif kind == "command" and event.id == core.DISMISS then
		-- A layer's "Close" done with no element named (the commands list it with the keyboard in the card, and
		-- `bateri view commands` shows it there): the layer in front is given up, as escape gives it up.
		local top = self.top and self.mounts[self.top] or nil
		if top ~= nil then
			self:_give_up(out, top)
		end
	elseif kind == "command" then
		if not self:_tell(out, event.id, "command", event) and self.commands[event.id] then
			out.taken = true
			out.frame = either(out.frame, true)
			table.insert(out.actions, { from = "commands", kind = "command", id = event.id })
		end
	elseif kind == "reveal" then
		-- Something is to be shown (a screen reader moved to a row that is not built, an agent asked to see
		-- it): the component that is the target, or that the target is a part of, scrolls it into view and
		-- moves its cursor there (`reveal`), and the page is told what came of it.
		local mount, part, key = self:_owner(event.target)
		if mount then
			local frame, action = call(self, mount, "reveal", part, key, event)
			if frame ~= nil then
				out.taken = true
				out.frame = either(out.frame, frame)
				self:_emit(out, mount, action)
			end
		end
	elseif kind == "menu" then
		-- The line picked is the one of the menu the person was shown, which the page may have asked for
		-- others since: it says which menu it is of and what its pick is (`Ctx:menu`).
		local made = event.entry and event.entry.ui
		if made ~= nil and made.key ~= nil then
			out.taken = true
			out.frame = either(out.frame, true)
			table.insert(out.actions, { from = made.menu, kind = "menu", entry = made.key, editor = made.editor })
		end
	elseif kind == "scrolled" then
		for _, box in event.boxes do
			local mount, part, key = self:_owner(box.id)
			if mount then
				local frame, action = call(self, mount, "scrolled", part, key, box)
				out.frame = either(out.frame, frame)
				self:_emit(out, mount, action)
			end
		end
	elseif EDITOR_EVENTS[kind] then
		for _, mount in self.mounts do
			if mount.props.editor == event.editor and mount.spec.editor then
				local frame, action = call(self, mount, "editor", event)
				if frame ~= nil then
					out.frame = either(out.frame, frame)
					out.taken = true
					self:_emit(out, mount, action)
				end
			end
		end
	elseif kind == "wheel" then
		-- What no box that scrolls took is the page's, and the component under the pointer may make it its own
		-- (a strip of tabs turns a wheel down into one across): the one nearest it that does, as an event
		-- bubbles in a browser.
		for _, name in layout.ids_at({ x = event.x, y = event.y }) do
			local mount, part, key = self:_owner(name)
			if mount then
				local frame, action = call(self, mount, "wheel", event, part, key)
				if frame ~= nil then
					out.frame = either(out.frame, frame)
					out.taken = true
					self:_emit(out, mount, action)
					break
				end
			end
		end
		self:_pointer_shape(out)
	elseif OTHER_POINTER_INPUTS[kind] then
		self:_pointer_shape(out)
	end
	return out.frame, out.actions, out.taken
end

-- What an edge that the pointer drags says as it reaches a limit of its size (`at_limit`: the pointer asks
-- for the limit or for what is past it): the vibration `haptic` names (a ready pattern's name or a pattern; a
-- "tick" where the component's page says nothing, none where it says `false`), the once it gets there, and
-- none while it stays or goes on past the limit; it vibrates again as it leaves and reaches the limit again.
-- `held` is what the last move of the drag returned (nil at its first); it returns the new one.
function core.limit_touch(held, at_limit, haptic)
	if at_limit and not held and haptic ~= false then
		pencere.haptic(haptic or "tick")
	end
	return at_limit
end

-- Why the `haptic` of `what` (a component, in words) is none of the vibrations, or nil.
function core.haptic_check(haptic, what)
	if haptic == nil or haptic == false or type(haptic) == "string" or type(haptic) == "table" then
		return nil
	end
	return what .. "'s haptic is a ready pattern's name, a pattern of the page's own or false, not " .. tostring(haptic)
end

return core
