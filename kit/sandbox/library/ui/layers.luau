-- @pencere/ui, the layers: what is drawn over the page. A modal with its scrim and its card, a dialog
-- that asks something, toasts, the menu of the host's own, and a card that stands by an element.
--
--   u:modal("sheet", { width = 560, label = "Settings" }, body)       -- dismiss
--   u:dialog("unsaved", { title = "Save changes to a.lua?", message = "…",
--       actions = { { key = "save", title = "Save", primary = true }, { key = "drop", title = "Don't save", danger = true } } })
--       -- answer { key, value }; key is nil where the person gave it up (escape, a click on the scrim)
--   u:toasts("toasts", { items = S.toasts })                          -- close { key }
--   u:menu("tab-menu", { { key = "close", title = "Close", keys = "cmd+w" }, "-", ... }, { near = "tab/…" })  -- a reply
--   u:popover("hint", { anchor = "save", side = "below" }, body)      -- dismiss

local core = require("./core")
local theme = require("./theme")
local keys = require("@pencere/keys")

local layout = pencere.layout
local alpha = pencere.alpha

local layers = {}

-- The room around a card from the edge of the page, points.
local EDGE = 16
-- Seconds a dialog is on the page before a key answers it (`guard` of the dialog says another).
local DIALOG_GUARD = 0.4

-- --- The shell of a modal ------------------------------------------------------------------------------

-- The element every modal is: an overlay over the whole page with a scrim that answers the pointer
-- (`<id>/scrim`), and a card in it that answers it too, so that a click on the card is not one on the
-- scrim (`<id>/card`). `options`: `width`, `top` (how far the card stands from the page's top: by
-- default it is centred in the upper third), `label`, `initial` (where the keyboard goes when it
-- opens), `dismiss` (false: the layer is not given up, and its card lists no way out). The layer is `id`'s: while it is in front the keyboard steps among what is in it. The card is
-- no taller than the page has under its top, less the page's edge: what is in it that scrolls has
-- what the rest leaves, so that a page need not work out how tall its list may be (a sum of the
-- card's parts in points is not their sum on the cells of a terminal). The scrim fades in and out and
-- the card fades and sinks as it comes and goes, as the theme's `moves` say (0.24 seconds, 8 points, out):
-- `motion` says another for this layer (`{ seconds =, ease =, rise = }`), `false` that it comes and goes
-- at once. The layer is drawn while it goes, and takes neither the pointer nor the keyboard.
function layers.shell(u, id, options, body)
	local t = u.theme
	local moves = nil
	if options.motion ~= false then
		moves = theme.moves(t, options.motion, 2)
	end
	u:layer(id, { initial = options.initial })
	local width = math.min(options.width or 480, math.max(u.size.w - 2 * EDGE, 120))
	local top = options.top or math.max(math.min(u.size.h * 0.18, 140), EDGE)
	-- What is in the card may be shorter than it would be on its own, so that the part of it that
	-- scrolls is the part that gives way where the card is as tall as the page lets it be.
	if body ~= nil and body.style.min_height == nil then
		body:min_h(0)
	end
	local card = pencere.div()
		:id(u:part(id, "card"))
		:w(width)
		:max_h(math.max(u.size.h - top - EDGE, 120))
		:no_shrink()
		:bg(t.popup)
		:rounded(t.radius.card)
		:border(1, t.line)
		:shadow(t.elevation.dx, t.elevation.dy, t.elevation.blur, t.elevation.color)
		:child(body)
	if moves ~= nil then
		card:motion({
			seconds = moves.seconds,
			ease = moves.ease,
			enter = { opacity = 0, dy = -moves.rise, seconds = moves.seconds },
			exit = { opacity = 0, dy = moves.rise, seconds = moves.seconds },
		})
	end
	-- With a label the card is the dialog (`options.role`, "dialog" by default): a screen reader says its name and
	-- what is in it under it, and the words in it that the name says are not said again. The scrim answers the
	-- pointer to give up and is no control to a person who reads by ear (`none`): it is not read, and a person
	-- gives up with escape.
	if options.label ~= nil then
		card:role(options.role or "dialog"):label(options.label)
		-- The way out, said where it is read: the dialog lists "Close", which a person who cannot press
		-- escape (a screen reader's actions, `bateri view command REF Close`) does as escape does, so that a
		-- layer is left by what is read of it and not by a key that is guessed. It has no key of its own:
		-- escape stays a key of the page (a field in the card that has the keyboard takes it first).
		if options.dismiss ~= false then
			card:command(core.DISMISS, "Close")
		end
	end
	local scrim = pencere.div():absolute():inset(0, 0, 0, 0):press(u:part(id, "scrim")):role("none"):bg(t.scrim)
	if moves ~= nil then
		scrim:motion({
			seconds = moves.seconds,
			ease = moves.ease,
			enter = { opacity = 0, seconds = moves.seconds },
			exit = { opacity = 0, seconds = moves.seconds },
		})
	end
	return pencere.div():overlay():inset(0, 0, 0, 0):items_center():pt(top):id(id):layer(true):child(scrim):child(card)
end

-- Why the `motion` of a layer is none (`layers.shell`), or nil.
function layers.motion_check(props, what)
	local motion = props.motion
	if motion == nil or motion == false or motion == true then
		return nil
	end
	if type(motion) ~= "table" then
		return what .. "'s motion is false, true or a table of how it goes: { seconds =, ease =, rise = }"
	end
	for name, value in motion do
		if name ~= "seconds" and name ~= "ease" and name ~= "rise" then
			return what .. "'s motion says seconds, ease and rise, not " .. tostring(name)
		end
		local problem = theme.moves_problem(name, value)
		if problem ~= nil then
			return what .. "'s motion: " .. problem
		end
	end
	return nil
end

-- What a click does on a shell: a click on the scrim gives up (unless `dismiss` is false), but not one that
-- is on the card, which no element of the page answers: the card is no element that answers the pointer
-- (a screen reader would not hear what is inside one that does), so the scrim hears it, and the card's
-- place says it is not its own.
local function shell_click(u, id, part, props, answer, event)
	if part ~= "scrim" and part ~= "card" then
		return nil
	end
	local card = layout.bounds(u:name(id, "card"))
	if card ~= nil and event ~= nil and event.x >= card.x and event.x < card.x + card.w and event.y >= card.y and event.y < card.y + card.h then
		return false
	end
	if props.dismiss == false then
		return false
	end
	return true, answer
end
layers.shell_click = shell_click

-- A modal: `body` in a card over a scrim. The page keeps whether it is open, by drawing it or not;
-- escape and a click on the scrim say `{ kind = "dismiss" }` (not with `dismiss = false`), and the
-- page stops drawing it. The keyboard goes into it when it opens and back where it was when it closes.
-- It comes and goes over the theme's `moves` (see `layers.shell`), or over its own `motion`.
local Modal = core.component("modal", {
	check = function(props)
		return layers.motion_check(props, "a modal")
	end,
	view = function(u, id, props)
		return layers.shell(u, id, props, props.body)
	end,
	click = function(u, id, props, _, part, _, event)
		return shell_click(u, id, part, props, { kind = "dismiss" }, event)
	end,
	dismiss = function(_, _, props)
		if props.dismiss == false then
			return false
		end
		return true, { kind = "dismiss" }
	end,
})

-- The modal `id` with `props` (above) and `body` its content. With nothing given, the name of the
-- modal that holds the keyboard now (the last drawn), or nil.
function core.Ctx:modal(id, props, body)
	if id == nil then
		return self:front_modal()
	end
	props = table.clone(props or {})
	props.body = body
	return Modal(self, id, props)
end

-- --- A dialog ---------------------------------------------------------------------------------------------

-- The action Enter does: the one the page says is `primary`, the first where none is.
local function primary_of(props)
	for _, act in props.actions do
		if act.primary then
			return act
		end
	end
	return props.actions[1]
end

-- Whether a key may not answer the dialog yet: it has not been on the page for its guard, by the
-- time the page was last given (a render, or the wake the dialog asked for at the end of its guard).
local function guarded(u, id, props)
	local at = u:drawn_at(id)
	return at ~= nil and pencere.time.now() < at + (props.guard or DIALOG_GUARD)
end

-- A question the page asks and the person answers: `title`, `message`, an `input` (`{ value, hint,
-- label, description }`: the answer is typed; `description` is said under the field, and read as its
-- description only (the words under it are for the eye, a screen reader does not come to them again); `lead`, `trail` and `text_size` are the field's own, as `u:input` says them) and `actions`
-- (`{ key, title, primary, danger, tip, keys }`, the last drawn last). Enter does the `primary` action (the
-- first, where none is) from wherever the keyboard is in the dialog, whatever button has it, and the space
-- bar does the button that has it (as the system's dialogs do: return is the default button). A
-- `danger` action is never done by enter: where it is the primary one, enter does nothing. Escape and a
-- click on the scrim give up. The `keys` of an action (`"d"`, `"cmd+d"`) do
-- it from wherever the keyboard is in the dialog, and are said in its tip (a letter alone is typed, and
-- not an answer, where a field has the keyboard). No key answers in the first `guard` seconds the dialog
-- is on the page (0.4 unless the page says: `guard = 0` for none): a key the person pressed for what
-- was there before, or the typing that was on its way when the question came, is not their answer;
-- a click is. The answer is `{ kind = "answer", key = <the action's>, value = <the text> }`, with no `key` for
-- giving up: the page that keeps what it asks of the person stops drawing the dialog on any answer. It
-- comes and goes over the theme's `moves`, or over its own `motion` (`{ seconds =, ease =, rise = }`, or `false`).
local Dialog = core.component("dialog", {
	state = function(props)
		return { value = props.input and props.input.value or "" }
	end,
	check = function(props)
		if type(props.title) ~= "string" then
			return "a dialog asks something: dialog(id, { title =, actions = { { key =, title = } } })"
		end
		if type(props.actions) ~= "table" or #props.actions == 0 then
			return "a dialog has actions to answer it with"
		end
		for _, act in props.actions do
			if act.keys ~= nil and type(act.keys) ~= "string" then
				return "the keys of an action of a dialog are written as words (\"d\", \"cmd+d\"), not " .. type(act.keys)
			end
		end
		if props.guard ~= nil and (type(props.guard) ~= "number" or not (props.guard >= 0 and props.guard < math.huge)) then
			return "the guard of a dialog is a number of seconds, none or more, not " .. tostring(props.guard)
		end
		return layers.motion_check(props, "a dialog")
	end,
	view = function(u, id, props, state)
		local t = u.theme
		local primary = primary_of(props)
		-- What a key may not answer yet: the dialog has not been on the page for its guard.
		local ends = u:first_drawn(id) + (props.guard or DIALOG_GUARD)
		if u.now < ends then
			u:wake_at(ends)
		end
		local function quiet()
			return pencere.time.now() < ends
		end
		local body = pencere.div():p(20):gap(12)
		body:child(pencere.text(props.title):text_size(14):weight(600):wrap())
		if props.message ~= nil then
			body:child(pencere.text(props.message):color(t.ink_dim):wrap())
		end
		local initial = u:part(id, "action", primary.key)
		if props.input ~= nil then
			local field = u:input(u:part(id, "input"), core.field_options(props.input, {
				label = props.input.label or props.title,
				hint = props.input.hint,
				kind = props.input.kind,
				state = state,
				select = props.input.select,
			}))
			body:child(field)
			if props.input.description ~= nil then
				-- Shown for the eye: the field says it already (as its description), so that a screen reader and an
				-- agent are told it once, with the field, and not again as words of the dialog.
				body:child(pencere.text(props.input.description):color(t.ink_dim):text_size(t.text.small):wrap():role("none"))
			end
			initial = u:name(u:part(id, "input"), "field")
		end
		local row = pencere.div():row():justify_end():gap(8):pt(4)
		for _, act in props.actions do
			row:child(u:button(u:part(id, "action", act.key), {
				title = act.title,
				tip = act.tip,
				keys = act.keys,
				tone = act.danger and "danger" or act == primary and "primary" or nil,
				enter = false,
				quiet = quiet,
			}))
		end
		body:child(row)
		local danger = false
		for _, act in props.actions do
			danger = danger or act.danger == true
		end
		return layers.shell(u, id, {
			width = props.width or 420,
			label = props.title,
			role = danger and "alertdialog" or "dialog",
			initial = initial,
			motion = props.motion,
		}, body)
	end,
	click = function(u, id, _, _, part, _, event)
		return shell_click(u, id, part, {}, { kind = "answer" }, event)
	end,
	dismiss = function()
		return true, { kind = "answer" }
	end,
	key = function(u, id, props, state, event)
		local mods = event.mods or {}
		-- The keys an action says answer from anywhere in the dialog (a letter alone does not come here
		-- from a field that has the keyboard: the host types it there). None answers while the dialog
		-- is guarded: it is taken, and nothing is answered.
		for _, act in props.actions do
			if act.keys ~= nil and keys.matches(event, act.keys) then
				if guarded(u, id, props) then
					return true
				end
				return true, { kind = "answer", key = act.key, value = props.input and state.value or nil }
			end
		end
		if event.key ~= "enter" then
			return nil
		end
		if mods.command or mods.control or mods.alt or mods.shift then
			return nil
		end
		-- Enter is the primary action's from wherever the keyboard is, and a `danger` one is not done by it.
		local primary = primary_of(props)
		if primary.danger or guarded(u, id, props) then
			return true
		end
		return true, { kind = "answer", key = primary.key, value = props.input and state.value or nil }
	end,
	action = function(u, id, props, state, act)
		local part = u:part_of(act.from)
		if part == nil then
			return nil
		end
		if part.mount == id and part.part == "action" and act.kind == "press" then
			return true, { kind = "answer", key = part.key, value = props.input and state.value or nil }
		elseif act.kind == "change" then
			-- The text typed in the dialog's field is its own: the page is told of the answer.
			return true
		elseif act.kind == "submit" then
			-- Enter in the field is Enter of the dialog: the primary action's, unless it is a `danger` one, and
			-- not while the dialog is guarded.
			local primary = primary_of(props)
			if primary.danger or guarded(u, id, props) then
				return true
			end
			return true, { kind = "answer", key = primary.key, value = state.value }
		end
		return nil
	end,
})

-- --- Toasts -------------------------------------------------------------------------------------------------

local MAX_TOASTS = 4
local next_key = 0

-- A toast to add to the page's `items`: `words`, a tone ("info" by default), and how long it stays,
-- seconds (4 by default; 0 for one that stays until it is closed). The item.
function layers.toast(items, words, tone, seconds)
	next_key += 1
	seconds = seconds or 4
	local item = {
		key = next_key,
		words = words,
		tone = tone or "info",
		at = seconds > 0 and pencere.time.now() + seconds or nil,
	}
	table.insert(items, item)
	return item
end

-- The items that have not run out by `now`: the page's list of toasts, kept short.
function layers.toasts_prune(items, now)
	for index = #items, 1, -1 do
		local at = items[index].at
		if at ~= nil and at <= now then
			table.remove(items, index)
		end
	end
end

-- The toasts of the page, in a stack at the foot of the page's right edge, the newest below: `items`
-- are `{ key, words, tone, at }` (`ui.toast`). One that has run out by the time of the render is not
-- drawn, and the page is drawn again when the next does. At most four are shown. Closed with its
-- cross: `{ kind = "close", key }`. A toast goes as it comes (it fades and drops), and the others slide into
-- the room it leaves. `tone` is a role of the theme, `"info"`, `"ok"`, `"warn"`, `"bad"`, or any colour the kit takes.
-- `inset` (points, none unless said) lifts the stack from the foot of the page, to stand over a bar
-- that is there.
local Toasts = core.component("toasts", {
	check = function(props)
		if type(props.items) ~= "table" then
			return "toasts are items: toasts(id, { items = })"
		end
		if props.inset ~= nil and (type(props.inset) ~= "number" or not (props.inset >= 0 and props.inset < math.huge)) then
			return "the inset of toasts is a number of points, none or more, not " .. tostring(props.inset)
		end
		return nil
	end,
	view = function(u, id, props)
		local t = u.theme
		local stack = pencere.div():overlay():inset(nil, EDGE, EDGE + (props.inset or 0), nil):items_end():gap(8):w(360):id(id):layer(false):motion({ seconds = 0.14, place = true })
		local shown = {}
		for _, item in props.items do
			if item.at == nil or item.at > u.now then
				table.insert(shown, item)
				if item.at ~= nil then
					u:wake_at(item.at)
				end
			end
		end
		for index = math.max(#shown - MAX_TOASTS + 1, 1), #shown do
			local item = shown[index]
			local tone = theme.tone(t, item.tone or "info")
			local close = u:icon_button(u:part(id, "close", item.key), {
				icon = "close",
				label = "Dismiss",
				size = 20,
			})
			stack:child(
				pencere.div()
					:row()
					:items_center()
					:gap(10)
					:w_full()
					:py(7)
					:pl(11)
					:pr(7)
					:bg(t.popup)
					:rounded(t.radius.card)
					:border(1, alpha(tone, 0.5))
					:shadow(0, 6, 18, alpha("shadow", 0.35))
					:motion({
						seconds = 0.14,
						enter = { opacity = 0, dy = 8, seconds = 0.14 },
						exit = { opacity = 0, dy = 8, seconds = 0.14 },
					})
					:id(u:part(id, "toast", item.key))
					:role((item.tone == "bad" or item.tone == "warn") and "alert" or "status")
					:child(pencere.div():size(3, 14):no_shrink():rounded(2):bg(tone))
					:child(pencere.div():grow(1):min_w(0):child(pencere.text(item.words):wrap()))
					:child(close)
			)
		end
		return stack
	end,
	action = function(u, id, _, _, act)
		local part = u:part_of(act.from)
		if part == nil or part.mount ~= id or act.kind ~= "press" then
			return nil
		end
		return true, { kind = "close", key = part.key }
	end,
})

-- --- A menu of the host's ---------------------------------------------------------------------------------------

-- The host's menu, at the element `options.near` (below its left edge), or at `options.at` (`{ x, y }`)
-- where `near` is not laid out (not drawn, or not yet): the reply that asks for it, to be returned from
-- `handle`, or nil where there is no place to open it at (`near` alone, and not laid out). `entries` are
-- `{ key, title, keys, enabled }` and `"-"` for a rule. What the person picks comes back as
-- `{ from = id, kind = "menu", entry = key }`, with
-- `editor = options.editor` where the menu is of an editor (`u:editor_menu`): the pick is of the menu the person
-- was shown, which may not be the last the page asked for, so what it is of is told with the pick and not kept.
function core.Ctx:menu(id, entries, options)
	options = options or {}
	local at = nil
	if options.near ~= nil then
		local box = layout.bounds(options.near)
		if box ~= nil then
			at = { x = box.x, y = box.y + box.h }
		end
	end
	at = at or options.at
	if at == nil then
		if options.near == nil then
			error("a menu is at an element (near =) or a place (at = { x =, y = })", 2)
		end
		-- The element it was to open by is not on the page: there is no place for it.
		return nil
	end
	-- Each line carries what a pick of it is, for the host to hand back with the pick (`event.entry`): the
	-- menu shown is not always the one asked for last.
	local asked = {}
	for index, entry in entries do
		if entry == "-" then
			asked[index] = "-"
		else
			asked[index] = {
				title = entry.title,
				keys = entry.keys,
				enabled = entry.enabled,
				paste = entry.paste,
				ui = { menu = id, key = entry.key, editor = options.editor },
			}
		end
	end
	return { redraw = true, menu = { at = at, entries = asked } }
end

-- --- A card by an element ----------------------------------------------------------------------------------------

local SIDES = { above = true, below = true, left = true, right = true }

-- Whether `hit` (what a press went down on, or the field a click went into) is the element `anchor` or
-- inside it: a press on its own control is the page's, which opens and closes the card.
function layers.on_anchor(hit, anchor)
	if hit == nil or type(anchor) ~= "string" then
		return false
	end
	if hit == anchor then
		return true
	end
	for _, around in layout.path_of(hit) do
		if around == anchor then
			return true
		end
	end
	return false
end

-- What closes a popover: escape, a press outside it, and, of one that stands by an editor's text,
-- the text changing under it, the caret moving, the editor scrolling, and the pointer leaving the
-- word it rested on (after `hide_delay`, unless it went onto the card, or came to rest on another
-- word, meanwhile).
local DISMISSALS = { escape = true, away = true, edit = true, caret = true, scroll = true, leave = true }
local EDITOR_DISMISSALS = { "escape", "away", "edit", "caret", "scroll", "leave" }
local ELEMENT_DISMISSALS = { "escape", "away" }
-- How long a popover takes to come in where the page does not say, seconds.
local POPOVER_IN = 0.12
-- How long the pointer may be off the word before the card goes, seconds (VS Code's
-- `editor.hover.hidingDelay` and Zed's `hover_popover_hiding_delay`).
local HIDE_DELAY = 0.3
-- Which way each key scrolls the body of a card that has the focus: a line (this many points) or a
-- page of it (nine tenths of it).
local SCROLLS = { up = -1, down = 1, page_up = -1, page_down = 1 }
local LINE = 40
-- And the part of a page the page keys scroll.
local PAGE = 0.9

-- The editor an anchor stands by: the name `pencere.caret_of` or `pencere.range_of` was given, nil
-- of an element's name.
local function editor_of(anchor)
	if type(anchor) == "table" then
		return anchor.caret or anchor.anchor
	end
	return nil
end

-- What closes this popover, as a set.
local function dismissals(props)
	local list = props.dismiss or (editor_of(props.anchor) ~= nil and EDITOR_DISMISSALS or ELEMENT_DISMISSALS)
	local set = {}
	for _, word in list do
		set[word] = true
	end
	return set
end

-- `body` in a card that stands beside an element (`anchor`: its name), the caret of an editor
-- (`pencere.caret_of(editor)`) or a range of its text (`pencere.range_of(editor, name)`), on `side`
-- of it ("below" by default) `gap` points away. It leaves the page as it is, the keyboard where it is,
-- and says `{ kind = "dismiss" }` at what `dismiss` lists ("escape", "away" (a press outside it, not
-- on its anchor), and of an editor's: "edit", "caret", "scroll", "leave"; all of them where it stands
-- by an editor, the first two by an element). `hide_delay` (0.3) is how long the pointer may be off the
-- word it rested on before "leave" does: it may come onto the card, or rest on another word, within
-- it, and does not close again where the pointer was on the card when it ended: the card then goes at
-- what else `dismiss` lists. `focus = true` is the card whose body the keys ↑ ↓ ⇞ ⇟ scroll (commands of the page, while it is
-- open) and Escape closes, with the keyboard staying in the editor.
-- `scrollbar` is `"auto"` (the system's) or `"none"`: the card's body with no bar.
-- `motion` is a modal's (`{ seconds =, ease =, rise = }`, or `false` for a card that is there and gone at
-- once): the card comes in over 0.12 seconds (the `seconds` the page says, and an ease out unless it says
-- another) and goes out as a dialog's card does, faint and sunk by the theme's `rise`, over the theme's
-- `moves.seconds`, and is drawn while it goes. A card by an editor goes at once unless the page says a `motion`.
local Popover = core.component("popover", {
	check = function(props)
		local anchor = props.anchor
		if type(anchor) ~= "string" and editor_of(anchor) == nil then
			return "a popover stands by an element, the caret or a range of an editor: popover(id, { anchor = <name of an element>, pencere.caret_of(editor) or pencere.range_of(editor, name) }, body)"
		end
		if props.side ~= nil and not SIDES[props.side] then
			return 'a popover\'s side is "above", "below", "left" or "right", not ' .. tostring(props.side)
		end
		if props.dismiss ~= nil then
			if type(props.dismiss) ~= "table" then
				return 'a popover\'s dismiss is a list of "escape", "away", "edit", "caret", "scroll" and "leave"'
			end
			for _, word in props.dismiss do
				if not DISMISSALS[word] then
					return 'a popover is dismissed by "escape", "away", "edit", "caret", "scroll" or "leave", not '
						.. tostring(word)
				end
			end
		end
		if props.hide_delay ~= nil and (type(props.hide_delay) ~= "number" or props.hide_delay < 0) then
			return "a popover's hide_delay is a number of seconds"
		end
		return core.scrollbar_check(props, "a popover") or layers.motion_check(props, "a popover")
	end,
	state = function()
		-- When the pointer left the word the card is for, while the card waits to go.
		return { leaving = nil }
	end,
	view = function(u, id, props)
		local t = u.theme
		u:layer(id, { modal = false })
		local body = props.body
		if props.focus then
			local scroller = u:part(id, "body")
			body = pencere.div():id(scroller):scroll():scrollbar_width(props.scrollbar or "auto"):max_h(props.max_height or 320):child(body)
			u:root_command(u:part(id, "up"), "Scroll Up", "up")
			u:root_command(u:part(id, "down"), "Scroll Down", "down")
			u:root_command(u:part(id, "page_up"), "Scroll Page Up", "page_up")
			u:root_command(u:part(id, "page_down"), "Scroll Page Down", "page_down")
		end
		local card = pencere.div()
			:anchor(props.anchor, props.side or "below", { gap = props.gap or 4, align = props.align })
			:id(id)
			:layer(false)
			:bg(t.popup)
			:rounded(t.radius.card)
			:border(1, t.line)
			:shadow(0, 8, 24, alpha("shadow", 0.4))
			:child(body)
		if props.motion ~= false then
			-- It comes in over the 0.12 seconds it always did (or the `seconds` the page says) and goes out as a dialog's
			-- card does: faint, and sunk by the theme's `rise`, over the theme's `moves.seconds` (the page's `motion`
			-- says others), drawn while it goes and pressed by nothing. A card by an editor's caret or a range of its
			-- text goes at once unless the page says a `motion`: the text it stands by scrolls and changes, and a card
			-- that stayed where the text was would stay off it.
			local moves = theme.moves(t, props.motion, 2)
			local given = type(props.motion) == "table" and props.motion or {}
			local coming = given.seconds or POPOVER_IN
			local motion = {
				seconds = coming,
				ease = given.ease or "out",
				enter = { opacity = 0, seconds = coming },
			}
			if props.motion ~= nil or props.editor == nil then
				motion.exit = { opacity = 0, dy = moves.rise, seconds = moves.seconds }
			end
			card:motion(motion)
		end
		if props.width ~= nil then
			card:w(props.width)
		end
		return card
	end,
	away = function(_, _, props, _, _, hit)
		if not dismissals(props).away or layers.on_anchor(hit, props.anchor) then
			return nil
		end
		return true, { kind = "dismiss" }
	end,
	dismiss = function(_, _, props)
		if dismissals(props).escape then
			return true, { kind = "dismiss" }
		end
		return false
	end,
	editor = function(_, _, props, state, event)
		local set = dismissals(props)
		local kind = event.type
		if (kind == "edit" and set.edit) or (kind == "selection" and set.caret) or (kind == "viewport" and set.scroll) then
			return true, { kind = "dismiss" }
		elseif kind == "hover" and set.leave then
			if event.kind == "leave" then
				state.leaving = pencere.time.now()
				return { wake = state.leaving + (props.hide_delay or HIDE_DELAY) }
			end
			-- Another word was rested on: the card is the page's to move to it.
			state.leaving = nil
		end
		return nil
	end,
	wake = function(u, id, props, state, event)
		local leaving = state.leaving
		if leaving == nil or event.now < leaving + (props.hide_delay or HIDE_DELAY) - 1e-6 then
			return nil
		end
		state.leaving = nil
		if u:over(id) then
			return false
		end
		return true, { kind = "dismiss" }
	end,
	-- The keys of a card that has the focus scroll its body.
	command = function(u, id, props, _, part)
		local body = u:name(id, "body")
		local extent = layout.scroll_extent(body)
		if extent == nil or SCROLLS[part] == nil then
			return nil
		end
		local height = extent.view or 0
		local step = SCROLLS[part] * (string.sub(part, 1, 4) == "page" and height * (props.page or PAGE) or (props.step or LINE))
		local top = layout.scroll_offset(body) or 0
		layout.scroll_to(body, { y = math.max(math.min(top + step, (extent.content or 0) - height), 0) })
		return true
	end,
})

function core.Ctx:popover(id, props, body)
	props = table.clone(props or {})
	props.body = body
	props.editor = editor_of(props.anchor)
	return Popover(self, id, props)
end

layers.dialog = Dialog
layers.toasts = Toasts

return layers
