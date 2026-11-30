-- @pencere/ui, the find bar: the search and replace of an editor, as a bar over it.
--
--   u:find_bar("find", { editor = "doc", state = S.find, read_only = doc.read_only })
--       -- close, found { count, current }
--   u:find_bar("find", { source = "page", state = S.find, found = S.found, options = { "case" } })
--       -- search { query, case, word, regex }, next, previous, replace, replace_all, select_all, close
--
-- The bar drives the editor with the editor's own asks (`find`, `find_next`, `find_previous`,
-- `replace`, `replace_all`, `select_found`, `stop_finding`: `kit/spec/editor-marks.md`) and hears what
-- it found (`found`, `editor_refused`): it keeps no search of its own.

local core = require("./core")

local layout = pencere.layout

local find = {}

-- The options of a search that the bar has a toggle for, and the order they are drawn in.
local OPTIONS = {
	case = { glyph = "Aa", label = "Match case", keys = "alt+mod+c" },
	word = { glyph = "W", label = "Whole word", keys = "alt+mod+w" },
	regex = { glyph = ".*", label = "Regular expression", keys = "alt+mod+r" },
}
local ORDER = { "case", "word", "regex" }

-- The options the bar has toggles for: those `props.options` names, or all of them.
local function options_of(props)
	if props.options == nil then
		return ORDER
	end
	local named = {}
	for _, name in props.options do
		named[name] = true
	end
	local list = {}
	for _, name in ORDER do
		if named[name] then
			table.insert(list, name)
		end
	end
	return list
end

-- The ask that begins (or changes) the search for what the bar says: an option the bar has no toggle
-- for is off.
local function search_of(state, props)
	local on = {}
	for _, name in options_of(props) do
		on[name] = state[name] == true
	end
	return {
		command = "find",
		pattern = state.query,
		regex = on.regex == true,
		case = on.case == true,
		word = on.word == true,
	}
end

-- What the bar says of what was found: "3 / 12", "No results", "Invalid pattern", and "10 000+" where the
-- editor stopped counting. `found` is `{ count, current, more }`.
local function count_words(state, found, invalid)
	if state.query == "" then
		return ""
	elseif invalid then
		return "Invalid pattern"
	elseif found.count == nil then
		return ""
	elseif found.count == 0 then
		return "No results"
	end
	local total = tostring(found.count) .. (found.more and "+" or "")
	if found.current then
		return found.current .. " / " .. total
	end
	return total .. " found"
end

-- Puts what the bar says in the proxies of its fields, which the fields' own components keep.
local function sync(state)
	state.fields = state.fields or { query = { value = "" }, replace = { value = "" } }
	state.fields.query.value = state.query
	state.fields.replace.value = state.replacement
end

-- The find bar of the editor `editor`: a field for what to look for with the options of a search (match
-- case, whole word, regular expression: `state.case`, `word`, `regex`), the count of what is found,
-- the buttons that go to the next and the one before, and, with `state.replacing`, a field for what
-- to put in place and the buttons that replace one or all (not for a `read_only` editor). `state` is
-- the page's `{ query, replacement, case, word, regex, replacing }`: put what is selected in
-- `state.query` before opening the bar, and `u:focus(id)` to send the keyboard into it. The editor is
-- asked to find as the query and the options change, enter goes to the next (shift enter, the one
-- before; alt enter selects every match) and escape closes the bar (and the editor stops finding). A bar
-- for another editor than the one it had asks the new one to find, and the old to stop. `compact` leaves
-- the replace row and its button out.
--
-- With `source = "page"` the search is not an editor's (a web page's, a PDF's) and the bar asks nothing
-- of an editor: what it asks is told to the page as actions, `search { query, case, word, regex }` as the
-- query or an option changes, `next` and `previous` (with the `mods` that were held where enter did it),
-- `replace { text, mods }`, `replace_all { text }`, `select_all` and `close`. The page says what it
-- found, as the editor does: `found = { count, current, more }`, and `invalid` for a pattern that is none.
-- `options` is a list of "case", "word" and "regex": the options the search has, as many toggles as it
-- names (all three unless it says). The bar asks the page nothing until the person types or toggles: a
-- page that opens it with a query in it does that search itself, and a bar keeps its source. The find
-- field takes what `u:input` says of its own: `lead` (an element before the words: the replace field is
-- given as much room before its words, so that the words of the two fields stand one under the other),
-- `trail` (elements after the toggles) and `description`; `text_size` is the size of the words of both fields.
local Bar = core.component("find_bar", {
	state = function()
		return {
			query = "",
			replacement = "",
			case = false,
			word = false,
			regex = false,
			replacing = false,
		}
	end,
	check = function(props)
		if props.source ~= nil and props.source ~= "page" and props.source ~= "editor" then
			return 'a find bar\'s source is "editor" or "page", not ' .. tostring(props.source)
		end
		if props.source ~= "page" and type(props.editor) ~= "string" then
			return "a find bar searches an editor: find_bar(id, { editor = <the editor's name> }), or the page's own: find_bar(id, { source = \"page\" })"
		end
		if props.options ~= nil and type(props.options) ~= "table" then
			return 'the options of a search are a list: options = { "case", "word" }, not ' .. type(props.options)
		end
		for _, name in props.options or {} do
			if OPTIONS[name] == nil then
				return 'the options of a search are "case", "word" and "regex", not ' .. tostring(name)
			end
		end
		return nil
	end,
	view = function(u, id, props, state)
		local t = u.theme
		local of_page = props.source == "page"
		sync(state)
		-- The bar was made, or made for another editor: the editor is asked, at the next frame.
		if not of_page and state.editor ~= props.editor then
			local old = state.editor
			state.editor = props.editor
			state.count, state.current, state.invalid = nil, nil, false
			pencere.time.after(0, function()
				local asks = {}
				if old ~= nil then
					asks[old] = { command = "stop_finding" }
				end
				if state.query ~= "" then
					asks[props.editor] = search_of(state, props)
				end
				return next(asks) ~= nil and { editor = asks } or nil
			end)
		end
		local found, invalid = state, state.invalid
		if of_page then
			found, invalid = props.found or {}, props.invalid == true
		end
		local toggles = {}
		for _, name in options_of(props) do
			local option = OPTIONS[name]
			table.insert(toggles, u:toggle(u:part(id, name), { on = state[name], glyph = option.glyph, label = option.label, keys = option.keys }))
		end
		-- The page's `trail` stands after the toggles.
		for _, element in props.trail or {} do
			table.insert(toggles, element)
		end
		local options = core.field_options(props, {
			state = state.fields.query,
			hint = "Find",
			label = "Find",
			escape = true,
			tone = invalid and "bad" or nil,
			select = true,
		})
		options.trail = toggles
		-- What stands before the words of the find field is measured (`settle`), so that the replace field
		-- has as much room before its own words.
		if props.lead ~= nil then
			options.lead = pencere.div():id(u:name(id, "lead")):row():items_center():no_shrink():child(props.lead)
		end
		local query = u:input(u:part(id, "query"), options)
		-- The bar's rows are one grid, so that what is in one stands over what is in the other: the toggle
		-- of the replace row in the first column, the fields in the second (as wide as the bar lets them
		-- be) and the buttons in the third, which start where the count and the arrows of the first row do:
		-- the replace buttons are by the field they belong to, not at the end of the row. A compact bar has
		-- no toggle and no column for it.
		local compact = props.compact
		local grid = pencere.div()
			:grid(compact and { pencere.fr(1), "auto" } or { "auto", pencere.fr(1), "auto" })
			:gap(6)
			:items_center()
			:px(t.size.pad)
			:py(6)
		local function field(element)
			return pencere.div():min_w(120):child(element)
		end
		local function buttons()
			return pencere.div():row():items_center():gap(6)
		end
		if not compact then
			grid:child(u:icon_button(u:part(id, "replacing"), {
				icon = state.replacing and "chevron_down" or "chevron_right",
				label = "Toggle replace",
				on = state.replacing,
				size = t.size.control - 4,
			}))
		end
		grid:child(field(query))
		grid:child(
			buttons()
				:child(
					pencere.div():id(u:part(id, "count")):min_w(78):no_shrink():child(
						pencere.text(count_words(state, found, invalid)):role("status"):text_size(t.text.small):color(invalid and "error" or t.ink_dim)
					)
				)
				:child(u:icon_button(u:part(id, "previous"), { icon = "chevron_up", label = "Previous match", keys = "shift+enter", size = t.size.control - 4 }))
				:child(u:icon_button(u:part(id, "next"), { icon = "chevron_down", label = "Next match", keys = "enter", size = t.size.control - 4 }))
				:child(u:icon_button(u:part(id, "close"), { icon = "close", label = "Close find", keys = "escape", size = t.size.control - 4 }))
		)
		if state.replacing and not compact then
			grid:child(pencere.div())
			grid:child(field(u:input(u:part(id, "replace"), {
				state = state.fields.replace,
				hint = "Replace",
				label = "Replace with",
				escape = true,
				text_size = props.text_size,
				lead = state.lead_width ~= nil and pencere.div():w(state.lead_width):no_shrink() or nil,
			})))
			grid:child(
				buttons()
					:child(u:button(u:part(id, "replace_one"), { title = "Replace", disabled = props.read_only }))
					:child(u:button(u:part(id, "replace_all"), { title = "All", disabled = props.read_only }))
			)
		end
		local bar = pencere.div():bg(t.surface):child(grid)
		return bar:child(u:rule("x"))
	end,
	action = function(u, id, props, state, act)
		local part = u:part_of(act.from)
		if part == nil or part.mount ~= id then
			return nil
		end
		local of_page = props.source == "page"
		local editor = props.editor
		-- What the bar asks: of the editor, its own ask; of the page, an action of the bar's (`extra` is
		-- what the action says besides its kind).
		local function ask(command, kind, extra)
			if of_page then
				local action = extra or {}
				action.kind = kind
				return true, action
			end
			return { editor = { [editor] = command } }
		end
		local function again()
			state.invalid, state.count, state.current = false, nil, nil
			local search = search_of(state, props)
			if of_page then
				return ask(nil, "search", { query = state.query, case = search.case, word = search.word, regex = search.regex })
			end
			if state.query == "" then
				state.count = 0
				return ask({ command = "stop_finding" })
			end
			return ask(search)
		end
		local function close()
			if of_page then
				return true, { kind = "close" }
			end
			return pencere.merge(ask({ command = "stop_finding" }), true), { kind = "close" }
		end
		local name = part.part
		if name == "query" or name == "replace" then
			if act.kind == "change" then
				if name == "query" then
					state.query = act.text
					return again()
				end
				state.replacement = act.text
				return true
			elseif act.kind == "submit" then
				local mods = act.mods or {}
				if name == "replace" then
					return ask({ command = "replace", text = state.replacement }, "replace", { text = state.replacement, mods = mods })
				elseif mods.alt then
					return ask({ command = "select_found" }, "select_all", { mods = mods })
				elseif mods.shift then
					return ask({ command = "find_previous" }, "previous", { mods = mods })
				end
				return ask({ command = "find_next" }, "next", { mods = mods })
			elseif act.kind == "escape" then
				return close()
			end
		elseif OPTIONS[name] ~= nil then
			if act.kind == "toggle" then
				state[name] = act.on
				return again()
			end
		elseif name == "next" and act.kind == "press" then
			return ask({ command = "find_next" }, "next")
		elseif name == "previous" and act.kind == "press" then
			return ask({ command = "find_previous" }, "previous")
		elseif name == "close" and act.kind == "press" then
			return close()
		elseif name == "replacing" and act.kind == "press" then
			state.replacing = not state.replacing
			return true
		elseif name == "replace_one" and act.kind == "press" then
			return ask({ command = "replace", text = state.replacement }, "replace", { text = state.replacement })
		elseif name == "replace_all" and act.kind == "press" then
			return ask({ command = "replace_all", text = state.replacement }, "replace_all", { text = state.replacement })
		end
		return nil
	end,
	-- The bar was laid out: how wide what stands before the words of the find field is, as laid out (kept
	-- while the replace row is shut too, so that it opens right). Where that is not what the replace field
	-- was given, and it is shown, the bar is drawn again.
	settle = function(u, id, props, state)
		local width = nil
		if props.lead ~= nil and not props.compact then
			local box = layout.bounds(u:name(id, "lead"))
			width = box ~= nil and box.w or state.lead_width
		end
		local seen = state.lead_width
		if width == seen or (width ~= nil and seen ~= nil and math.abs(width - seen) <= 0.5) then
			return false
		end
		state.lead_width = width
		return state.replacing == true
	end,
	editor = function(u, id, props, state, event)
		if event.type == "found" then
			state.count, state.current, state.more = event.count, event.current, event.more
			-- What the editor refused (a pattern that is none) stays refused until the query changes.
			if event.count > 0 then
				state.invalid = false
			end
			return true, { kind = "found", count = event.count, current = event.current }
		elseif event.type == "editor_refused" and event.reason == "bad-pattern" then
			state.invalid = true
			state.count, state.current = nil, nil
			return true
		end
		return nil
	end,
})
find.find_bar = Bar

return find
