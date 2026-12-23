-- `require("pencere.test")`: the API of a test file, written in Lua over the few natives of the
-- runner of tests (`native`). Tests register themselves; the loop at the end (`run`) runs them.
--
-- A test opens a page (`test.open`), does what a person does to it (`press`, `click`, `type`), and
-- looks at what it shows or says (`expect`). The page is found as a person finds it, by its words
-- and its role (`get_by_text`, `get_by_role`), and what is looked for is looked for again until it
-- is there when the page has a program of its own that keeps its own time.

local native = ...

local M = {}

-- Fails the test at the line of the test file that made the failing call: the first caller that is
-- not this module.
local function fail(message)
	local level = 2
	while true do
		local source = debug.info(level, "s")
		if source == nil then
			error(message, 0)
		end
		if source ~= "pencere.test" then
			error(message, level)
		end
		level += 1
	end
end

-- ---- values, as a failure shows them --------------------------------------------------------

local function sorted_keys(t)
	local keys = {}
	for key in pairs(t) do
		table.insert(keys, key)
	end
	table.sort(keys, function(a, b)
		local ta, tb = type(a), type(b)
		if ta ~= tb then
			return ta < tb
		end
		if ta == "number" or ta == "string" then
			return a < b
		end
		return tostring(a) < tostring(b)
	end)
	return keys
end

local function inspect(value, depth, seen)
	depth = depth or 0
	local kind = type(value)
	if kind == "string" then
		return string.format("%q", value)
	elseif kind ~= "table" then
		return tostring(value)
	end
	seen = seen or {}
	if seen[value] or depth > 6 then
		return "{...}"
	end
	seen[value] = true
	local count = 0
	for _ in pairs(value) do
		count += 1
	end
	if count == 0 then
		seen[value] = nil
		return "{}"
	end
	local parts = {}
	local list = #value == count
	for _, key in ipairs(sorted_keys(value)) do
		local shown = inspect(value[key], depth + 1, seen)
		if list then
			table.insert(parts, shown)
		elseif type(key) == "string" and string.match(key, "^[%a_][%w_]*$") then
			table.insert(parts, key .. " = " .. shown)
		else
			table.insert(parts, "[" .. inspect(key, depth + 1, seen) .. "] = " .. shown)
		end
	end
	seen[value] = nil
	local one = "{ " .. table.concat(parts, ", ") .. " }"
	if #one <= 100 or depth > 0 then
		return one
	end
	return "{\n  " .. table.concat(parts, ",\n  ") .. ",\n}"
end

-- Where two values differ, in words: the path to the first difference.
local function difference(a, b, path)
	path = path or "value"
	if rawequal(a, b) then
		return nil
	end
	if type(a) ~= type(b) then
		return string.format("%s is %s, expected %s", path, inspect(a), inspect(b))
	end
	if type(a) ~= "table" then
		return string.format("%s is %s, expected %s", path, inspect(a), inspect(b))
	end
	for _, key in ipairs(sorted_keys(b)) do
		if a[key] == nil then
			return string.format("%s has no %s, expected %s", path, inspect(key), inspect(b[key]))
		end
	end
	for _, key in ipairs(sorted_keys(a)) do
		if b[key] == nil then
			return string.format("%s has %s = %s, which is not expected", path, inspect(key), inspect(a[key]))
		end
		local found = difference(a[key], b[key], path .. "[" .. inspect(key) .. "]")
		if found then
			return found
		end
	end
	return nil
end

local function deep_equal(a, b)
	return difference(a, b) == nil
end

-- ---- registering tests ----------------------------------------------------------------------

local tests = {}
local suites = { { name = nil, before = {}, after = {} } }
local defaults = {}

local function position(level)
	local source, line = debug.info(level + 1, "sl")
	return source, line
end

local function register(name, a, b, mode)
	if type(name) ~= "string" then
		fail("a test is named by a string: test(name, fn)")
	end
	local options, fn = {}, a
	if type(a) == "table" then
		options, fn = a, b
	end
	if type(fn) ~= "function" then
		fail("a test is a function: test(name, fn)")
	end
	local _, line = position(3)
	local names, chain = {}, {}
	for _, suite in ipairs(suites) do
		if suite.name then
			table.insert(names, suite.name)
		end
		table.insert(chain, suite)
	end
	table.insert(names, name)
	table.insert(tests, {
		name = table.concat(names, " › "),
		fn = fn,
		line = line,
		timeout = options.timeout,
		mode = mode,
		chain = chain,
	})
end

local function hook(list)
	return function(fn)
		if type(fn) ~= "function" then
			fail("a hook is a function")
		end
		table.insert(suites[#suites][list], fn)
	end
end

-- ## Writing tests

-- test.before_each(fn): runs fn before each test of the group it is written in, and of the groups
-- inside it, the outermost group's first.
M.before_each = hook("before")
-- test.after_each(fn): runs fn after each test of its group, the innermost group's first, whether the
-- test passed or failed; a failure of fn fails a test that had passed.
M.after_each = hook("after")

-- test.describe(name, fn): a group of the tests fn registers: each is named "name › its name", and
-- takes the group's before_each and after_each.
function M.describe(name, fn)
	if type(name) ~= "string" or type(fn) ~= "function" then
		fail("a group is test.describe(name, fn)")
	end
	table.insert(suites, { name = name, before = {}, after = {} })
	local ok, err = pcall(fn)
	table.remove(suites)
	if not ok then
		error(err, 0)
	end
end

-- test.only(name, fn), test.only(name, options, fn): a test that runs, with the others written so,
-- in place of every test of the file; a run refuses it when CI is set, so that a gate looks at
-- every test.
function M.only(name, a, b)
	register(name, a, b, "only")
end

-- test.skip(name, fn), test.skip(name, options, fn): a test that is listed as skipped and not run.
function M.skip(name, a, b)
	register(name, a, b, "skip")
end

-- test.defaults(options): the options every test.open of this file starts from; an open's own
-- options are put over them.
function M.defaults(options)
	for key, value in pairs(options) do
		defaults[key] = value
	end
end

-- test.temp_dir(): the path of a new, empty folder, removed when the test ends.
function M.temp_dir()
	return native.temp_dir()
end

-- ---- a page's description, as a failure shows it --------------------------------------------

local function describe_page(page)
	local snapshot = page.raw:snapshot()
	local lines = {}
	local things = {}
	for _, item in ipairs(snapshot.accessible) do
		if item.role ~= "text" then
			local role = item.role == "heading" and ("heading " .. tostring(item.level)) or item.role
			table.insert(things, string.format("  %s %q", role, item.name))
		end
	end
	if #things > 0 then
		table.insert(lines, "the page has:")
		for index, thing in ipairs(things) do
			if index > 20 then
				table.insert(lines, string.format("  … and %d more", #things - 20))
				break
			end
			table.insert(lines, thing)
		end
	end
	local words = page.raw:words()
	if #words > 0 then
		local shown = {}
		for index, word in ipairs(words) do
			if index > 30 then
				table.insert(shown, "…")
				break
			end
			table.insert(shown, string.format("%q", word))
		end
		table.insert(lines, "the page says: " .. table.concat(shown, " "))
	else
		table.insert(lines, "the page says nothing")
	end
	return table.concat(lines, "\n")
end

-- ---- locators -------------------------------------------------------------------------------

local ROLES = {
	button = "button",
	field = "field",
	textbox = "field",
	editor = "editor",
	browser = "browser",
	text = "text",
	link = "link",
	checkbox = "checkbox",
	switch = "switch",
	radio = "radio",
	tab = "tab",
	menuitem = "menuitem",
	heading = "heading",
	image = "image",
	progress = "progress",
	progressbar = "progress",
	slider = "slider",
	none = "none",
	dialog = "dialog",
	alertdialog = "alertdialog",
	group = "group",
	list = "list",
	listitem = "listitem",
	listbox = "listbox",
	option = "option",
	table = "table",
	row = "row",
	cell = "cell",
	columnheader = "columnheader",
	tree = "tree",
	treeitem = "treeitem",
	tablist = "tablist",
	status = "status",
	alert = "alert",
}

local function lower(text)
	return string.lower(text or "")
end

-- Whether `words` is what `wanted` asks for: the whole of it with `exact`, else a part of it, in
-- either case.
local function matches(words, wanted, exact)
	if wanted == nil then
		return true
	end
	if exact then
		return words == wanted
	end
	return string.find(lower(words), lower(wanted), 1, true) ~= nil
end

local function inside(inner, outer)
	local x, y = inner.x + 1, inner.y + 1
	return x >= outer.x and y >= outer.y and x < outer.x + outer.w and y < outer.y + outer.h
end

local Locator = {}
Locator.__index = Locator

local function locator(page, kind, args, scope)
	return setmetatable({ page = page, kind = kind, args = args, scope = scope, pick = nil }, Locator)
end

local function describe_locator(loc)
	local args = loc.args
	local text
	if loc.kind == "text" then
		text = string.format("text %q", args.words)
	elseif loc.kind == "role" then
		text = "role " .. args.role
		if args.name then
			text ..= string.format(" named %q", args.name)
		end
	elseif loc.kind == "field" then
		text = string.format("%s %q", args.label and "label" or "field", args.words)
	else
		text = string.format("id %q", args.id)
	end
	if loc.scope then
		text ..= " in (" .. describe_locator(loc.scope) .. ")"
	end
	if loc.pick then
		text ..= " (" .. tostring(loc.pick) .. ")"
	end
	return text
end

-- Everything on the page the locator names, as the page is now: { x, y, w, h, words, role, state }.
local function resolve(loc)
	local snapshot = loc.page.raw:snapshot()
	local found = {}
	local args = loc.args
	if loc.kind == "text" then
		for _, run in ipairs(snapshot.runs) do
			if matches(run.text, args.words, args.exact) then
				table.insert(found, { x = run.x, y = run.y, w = run.w, h = run.h, words = run.text, role = "text", reachable = true })
			end
		end
	elseif loc.kind == "role" then
		for _, item in ipairs(snapshot.accessible) do
			local state = item.state
			if
				item.role == args.role
				and matches(item.name, args.name, args.exact)
				and (args.level == nil or item.level == args.level)
				and (args.checked == nil or state.checked == args.checked)
				and (args.selected == nil or state.selected == args.selected)
				and (args.disabled == nil or state.disabled == args.disabled)
				and (args.expanded == nil or state.expanded == args.expanded)
			then
				table.insert(found, item)
			end
		end
		-- A field found by its role is the field of the page the same element names.
		for _, item in ipairs(found) do
			if item.role == "field" and item.key ~= nil then
				for _, field in ipairs(snapshot.fields) do
					if field.key == item.key then
						item.field = field
						break
					end
				end
			end
		end
	elseif loc.kind == "field" then
		for _, field in ipairs(snapshot.fields) do
			if matches(field.label, args.words, args.exact) or (not args.label and matches(field.hint, args.words, args.exact)) then
				table.insert(found, { x = field.x, y = field.y, w = field.w, h = field.h, words = field.label or field.hint or "", role = "field", field = field, reachable = true })
			end
		end
	else
		local rect = loc.page.raw:bounds(args.id)
		if rect then
			local item = { x = rect.x, y = rect.y, w = rect.w, h = rect.h, words = args.id, role = "id", id = args.id, reachable = loc.page.raw:reaches(args.id) }
			-- What the page reads of the element the name is of (what it holds or shows), and the kind of
			-- field it is, if it is one.
			local key = loc.page.raw:key_named(args.id)
			for _, record in ipairs(snapshot.accessible) do
				if record.key == key then
					item.state = record.state
					break
				end
			end
			for _, field in ipairs(snapshot.fields) do
				if field.key == key then
					item.field_kind = field.kind
					break
				end
			end
			table.insert(found, item)
		end
	end
	if loc.scope then
		local within = resolve(loc.scope)
		local first = within[1]
		if #within > 1 then
			fail("a locator's scope names " .. #within .. " things; it must name one")
		end
		local kept = {}
		for _, item in ipairs(found) do
			if first and inside(item, first) then
				table.insert(kept, item)
			end
		end
		found = kept
	end
	if loc.pick == "first" then
		found = { found[1] }
	elseif loc.pick == "last" then
		found = { found[#found] }
	elseif type(loc.pick) == "number" then
		found = { found[loc.pick] }
	end
	return found
end

local function where(item)
	return string.format("at %d,%d (%d × %d)", item.x, item.y, item.w, item.h)
end

-- The one thing the locator names, or the failure that says what is on the page instead.
local function the_one(loc, what)
	local found = resolve(loc)
	if #found == 0 then
		fail(string.format("%s: nothing on the page matches %s\n%s", what, describe_locator(loc), describe_page(loc.page)))
	end
	if #found > 1 then
		local lines = {}
		for index, item in ipairs(found) do
			table.insert(lines, string.format("  %d: %s %q %s", index, item.role, item.words, where(item)))
		end
		fail(string.format(
			"%s: %d things on the page match %s (pick one with :nth(i), :first() or :last(), or say more)\n%s",
			what,
			#found,
			describe_locator(loc),
			table.concat(lines, "\n")
		))
	end
	return found[1]
end

local function point_of(item)
	if item.role == "text" and item.id == nil and item.h and item.h > 0 then
		return item.x + 1, item.y + item.h / 2
	end
	return item.x + item.w / 2, item.y + item.h / 2
end

-- The one thing the locator names and the point of it a press goes to. What is found by id is
-- pressed by its name and has no point (the page's own calls take the name, and say whether it is
-- reached), unless `at_middle` says that it is the point that is wanted: then it is held to being
-- reached here, as the rest are.
local function reach(loc, what, at_middle)
	local item = the_one(loc, what)
	if item.role == "id" and not at_middle then
		return item, nil, nil
	end
	if not item.reachable then
		fail(string.format(
			"%s: %s is on the page, but a press at its middle does not reach it (it is covered or scrolled away)",
			what,
			describe_locator(loc)
		))
	end
	local x, y = point_of(item)
	return item, x, y
end

local function by_point(name, raw_at, raw_id)
	Locator[name] = function(self, ...)
		local item, x, y = reach(self, name)
		if item.role == "id" then
			return self.page.raw[raw_id](self.page.raw, item.id, ...)
		end
		return self.page.raw[raw_at](self.page.raw, x, y, ...)
	end
end

-- ## Finding things

-- locator:get_by_text(words[, { exact = }]): the runs of words the last frame drew inside this
-- one's box (their start, 1 point in) that have `words`, a part in either case (`exact`: the whole,
-- as written). Used while this names two or more things, it fails the test; none, it finds nothing.
function Locator:get_by_text(words, options)
	return locator(self.page, "text", { words = words, exact = options and options.exact }, self)
end

-- locator:get_by_role(role[, options]): what a screen reader is told is a `role` inside this one's
-- box (top-left, 1 point in), narrowed by `options`: `name` (a part, either case; `exact`: whole),
-- `level`, `checked`, `selected`, `disabled`, `expanded`. An unknown role fails the test at once.
function Locator:get_by_role(role, options)
	return M.__role(self.page, role, options, self)
end

-- locator:get_by_field(words[, { exact = }]): the host's fields inside this one's box (top-left
-- corner, 1 point in) whose label or hint has `words`, a part in either case (`exact`: the whole,
-- as written). Used while this names two or more things, it fails the test; none, it finds nothing.
function Locator:get_by_field(words, options)
	return locator(self.page, "field", { words = words, exact = options and options.exact }, self)
end

-- locator:get_by_label(words[, { exact = }]): the host's fields inside this one's box (top-left
-- corner, 1 point in) whose label has `words`, a part in either case (`exact`: the whole, as
-- written). Used while this names two or more things, it fails the test; none, it finds nothing.
function Locator:get_by_label(words, options)
	return locator(self.page, "field", { words = words, exact = options and options.exact, label = true }, self)
end

-- locator:get_by_id(id): the element the page names `id`, where its top-left corner (1 point in) is
-- inside this one's box, as of the last frame. Used while this names two or more things, it fails
-- the test; while this names none, it finds nothing.
function Locator:get_by_id(id)
	return locator(self.page, "id", { id = id }, self)
end

-- ## Narrowing and reading what is found

-- locator:count(): how many things it names on the page as it is now, 0 where none. It fails only
-- where its scope (the locator it was found inside) names two or more things.
function Locator:count()
	return #resolve(self)
end

-- locator:exists(): whether it names anything on the page as it is now (`count() > 0`), at once,
-- with no wait. It fails only where its scope (the locator it was found inside) names two or more.
function Locator:exists()
	return #resolve(self) > 0
end

-- locator:all(): a list of locators, one for each thing it names now, in the page's order (its
-- `:nth(1)`, `:nth(2)` …), each looking again when it is used. One that was picked (`nth`, `first`
-- or `last`) names one thing, so it is the one in its own list, and an empty list where it names
-- nothing. It fails only where its scope (the locator it was found inside) names two or more things.
function Locator:all()
	if self.pick ~= nil then
		return #resolve(self) > 0 and { self } or {}
	end
	local all = {}
	for index = 1, #resolve(self) do
		table.insert(all, self:nth(index))
	end
	return all
end

-- locator:nth(index): a locator of the `index`th (from 1) of what this one names, in the page's
-- order, naming nothing where there are fewer. It takes the place of an earlier nth, first or last,
-- and looks again each time it is used.
function Locator:nth(index)
	local copy = locator(self.page, self.kind, self.args, self.scope)
	copy.pick = index
	return copy
end

-- locator:first(): a locator of the first of what this one names, in the page's order, naming
-- nothing where this names nothing. It takes the place of an earlier nth, first or last, and looks
-- again each time it is used.
function Locator:first()
	local copy = locator(self.page, self.kind, self.args, self.scope)
	copy.pick = "first"
	return copy
end

-- locator:last(): a locator of the last of what this one names, in the page's order, naming
-- nothing where this names nothing. It takes the place of an earlier nth, first or last, and looks
-- again each time it is used.
function Locator:last()
	local copy = locator(self.page, self.kind, self.args, self.scope)
	copy.pick = "last"
	return copy
end

-- locator:words(): the words of the one thing it names: the run of text, what a screen reader calls
-- it, a field's label (else its hint), or, found by id, the id itself. None or two fail the test.
function Locator:words()
	return the_one(self, "words").words
end

-- locator:bounds(): `{ x =, y =, w =, h = }`, the box of the one thing it names in the last frame,
-- in the host's points (words found as text: the line they stand on, from its top and as tall as the
-- measure of the text says it is); none or two things fail the test.
function Locator:bounds()
	local item = the_one(self, "bounds")
	return { x = item.x, y = item.y, w = item.w, h = item.h }
end

-- locator:tints(): the colours the images inside the one thing it names are drawn in, in the order they are drawn: the
-- name of a role of the theme ("warning", "info", "foreground") or "#rrggbb", and "none" for a picture that is no
-- shape. None or two things fail the test.
function Locator:tints()
	local item = the_one(self, "tints")
	local out = {}
	for _, image in ipairs(self.page.raw:snapshot().images) do
		if
			image.x >= item.x - 0.5
			and image.y >= item.y - 0.5
			and image.x + image.w <= item.x + item.w + 0.5
			and image.y + image.h <= item.y + item.h + 0.5
		then
			out[#out + 1] = image.tint or "none"
		end
	end
	return out
end

-- locator:grounds(): what the words inside the one thing it names are read against, nearest first: the fills under
-- them, named as `tints` names colours (a share of a role's as "accent@0.18"); {} where the words have none, or the
-- thing has no words. None or two things fail the test.
function Locator:grounds()
	local item = the_one(self, "grounds")
	for _, run in ipairs(self.page.raw:snapshot().runs) do
		if run.x >= item.x - 0.5 and run.y >= item.y - 0.5 and run.x < item.x + item.w and run.y < item.y + item.h then
			return run.grounds
		end
	end
	return {}
end

-- locator:fade(): how far in from the end of its room the first words in the one thing it names are drawn whole
-- before they thin out, in points: the 22 a name that is cut and may thin out (`truncate("fade", 22)`, or the
-- theme's `fade`) is whole to, as the page is laid out. It is the soft edge at the end of the words' clip, so
-- that words inside a box that fades at its end (`scroll_fade`) say that box's. 0 where there is none, and
-- where the thing has no words. Name the words themselves (`get_by_text`) where a thing holds more than one
-- line. None or two things fail the test. A test asks `locator.fade ~= nil` first where an older host may
-- not have it.
function Locator:fade()
	local item = the_one(self, "fade")
	for _, run in ipairs(self.page.raw:snapshot().runs) do
		if run.x >= item.x - 0.5 and run.y >= item.y - 0.5 and run.x < item.x + item.w and run.y < item.y + item.h then
			return run.fade or 0
		end
	end
	return 0
end

-- locator:state(): what a screen reader is told of the one thing it names, `{ checked =, mixed =,
-- selected =, expanded =, disabled =, value = }`; `{}` for words found as text, fields found by
-- words or label, and an id it is not told of. None or two things fail the test.
function Locator:state()
	local item = the_one(self, "state")
	return item.state or {}
end

-- Locators inside this one's rectangle.
-- ## Doing things to what is found

by_point("click", "click_at", "click_id")
-- locator:double_click(): the person clicks the thing twice, as a double click, at its middle
-- (words found as text: 1 point in from their start, half way down). None or two things, or one
-- found by id or role that a press there does not reach, fail the test.
by_point("double_click", "double_click_at", "double_click_id")
-- locator:right_click(): the person clicks the thing with the right button at its middle (words
-- found as text: 1 point in from their start, half way down). None or two things, or one found by
-- id or role that a press there does not reach, fail the test.
by_point("right_click", "right_click_at", "right_click_id")
-- locator:hover(): the pointer moves to the thing's middle (words found as text: 1 point in from
-- their start, half way down), with page:hold()'s modifiers. None or two things, or one found by
-- id or role that a press there does not reach, fail the test.
by_point("hover", "move_to", "hover_id")

-- locator:click({ x =, y = }): the point is that far from the top-left corner of the thing.
local plain_click = Locator.click
function Locator:click(options)
	if options and (options.x or options.y) then
		local item = the_one(self, "click")
		return self.page.raw:click_at(item.x + (options.x or 0), item.y + (options.y or 0))
	end
	return plain_click(self)
end

-- The browser the locator names by its id (`page:get_by_id("web")`).
local function browser_of(loc, what)
	if loc.kind ~= "id" then
		fail(what .. ": a browser is named by its id: page:get_by_id(\"web\")")
	end
	if not loc.page.raw:has_browser(loc.args.id) then
		fail(string.format("%s: nothing on the page is a browser named %q", what, loc.args.id))
	end
	return loc.args.id
end

-- ## A browser on the page

-- locator:navigations(): what the page asked of this browser, oldest first, each { go = "https://…" },
-- { zoom = 1.5 } (held to 0.25 to 5) or { command = name }: "back", "forward", "reload" (`cache = false`
-- where it asked for a load from where it is), "stop", "find" (`pattern`, `case`), "find_next",
-- "find_previous", "stop_finding", "devtools", "clear_cache", "clear_site_data" or "proceed". An
-- address a browser does not go to, and an ask the
-- kit does not know, are not among them (the page was told it was refused).
function Locator:navigations()
	return self.page.raw:browser_asks(browser_of(self, "navigations"))
end

-- locator:say({ status =, message =, url =, title =, loading =, back =, forward =, error = { url =,
-- code =, message =, certificate = }, found =, zoom = }): the engine of this browser says what it is and does; a state with no `status` is ready,
-- and one with no `zoom` is at the page's size. The page is told it as it is by a host that shows
-- browsers.
function Locator:say(state)
	return self.page.raw:browser_state(browser_of(self, "say"), state or {})
end

-- locator:open_window(url, background): a link of this browser opens a new window, told to a page
-- whose browser has `windows = "page"`; `background` is that the person asked for it behind the page
-- (a click with the command key).
function Locator:open_window(url, background)
	return self.page.raw:browser_window(browser_of(self, "open_window"), url, background == true)
end

-- locator:unused_key(keys): this browser, and the web page in it, had no use for keys it was given
-- (`page:browser_keys()`): the page gets them as keys of its own.
function Locator:unused_key(keys)
	return self.page.raw:browser_unused(browser_of(self, "unused_key"), keys)
end

-- ## Doing things to what is found

-- locator:wheel(dx, dy): the wheel turns over the thing's middle (as locator:hover finds it) by
-- `dx`, `dy` points, 0 where not given (positive moves the content left and up): a box there
-- scrolls, else the page is told. None or two, or one by id or role out of reach, fail the test.
function Locator:wheel(dx, dy)
	local item, x, y = reach(self, "wheel")
	if item.role == "id" then
		return self.page.raw:wheel_id(item.id, dx or 0, dy or 0)
	end
	return self.page.raw:wheel_at(x, y, dx or 0, dy or 0)
end

-- locator:pinch(by): the fingers of a trackpad come to the thing, make it `1 + by` times as large
-- and leave. smart_magnify(): a double tap with two fingers. rotate(degrees): the fingers turn by
-- that much, counter-clockwise positive. force(stage, pressure): the force of a press (stage 0, 1
-- or 2, pressure 0 to 1). click_extra(button): a button of the mouse beyond the third (4 is the
-- first, "back"). The modifiers are those of page:hold(). A double tap that zooms a box goes
-- over a moment, as a scroll that is animated does: page:idle() moves the clock through it.
by_point("pinch", "pinch_at", "pinch_id")
-- locator:smart_magnify(): a double tap with two fingers over the thing's middle (as locator:hover
-- finds it). A box that zooms changes its zoom over a moment, which page:idle() moves the clock
-- through. None or two things, or one by id or role a press does not reach, fail the test.
by_point("smart_magnify", "smart_magnify_at", "smart_magnify_id")
-- locator:rotate(degrees): the fingers of a trackpad come over the thing's middle (as locator:hover
-- finds it), turn by `degrees` (counter-clockwise positive) and leave, with page:hold()'s
-- modifiers. None or two things, or one by id or role a press does not reach, fail the test.
by_point("rotate", "rotate_at", "rotate_id")
-- locator:force(stage, pressure): the force of a press on a trackpad over the thing's middle (as
-- locator:hover finds it): `stage` 0, 1 or 2 (others held to that and cut to a whole), `pressure`
-- 0 to 1. None or two things, or one by id or role a press does not reach, fail the test.
by_point("force", "force_at", "force_id")
-- locator:click_extra(button): the person clicks the thing's middle (as locator:hover finds it)
-- with mouse button `button`, a whole number from 4 (the first past the third, "back") to 255.
-- Another number, none or two things, or one by id or role a press does not reach, fail the test.
by_point("click_extra", "click_extra_at", "click_extra_id")

-- locator:zoom_of(): how many times the size the page gave it the content of the box (found by its
-- id) is shown at: 1 where it does not zoom, and what a pinch, the wheel with the command key or a
-- double tap with two fingers made of it where it does (`:zoom()`).
function Locator:zoom_of()
	local item = the_one(self, "zoom_of")
	if item.role ~= "id" then
		fail("zoom_of: a box that zooms is found by its id (get_by_id)")
	end
	return self.page.raw:zoom_of(item.id)
end

-- locator:drag_out(x, y): the person drags the element (found by its id) out of the view, to the
-- point x, y of the page's view: pressed at its middle and moved there. An element that carries
-- something (`:carry`) is then handed to the system once the pointer has moved far enough, and the
-- page hears no more of the pointer until `page:finish_carry(done)` ends the system's drag;
-- `page:carries()` lists what was handed over: `{ text = | path =, url =, files =, lends =, x =, y =, rect = }`.
function Locator:drag_out(x, y)
	local item = the_one(self, "drag_out")
	if item.role ~= "id" then
		fail("drag_out: the thing dragged out is found by its id (get_by_id)")
	end
	return self.page.raw:drag_out_id(item.id, x, y)
end

-- locator:scroll_to(y): the wheel over its middle scrolls the box (found by its id) down to `y`,
-- the page's points from the top of its content, as far as it goes. Not by id, no such box, one
-- that does not scroll, or one a press at its middle does not reach, fails the test.
function Locator:scroll_to(y)
	local item = the_one(self, "scroll_to")
	if item.role ~= "id" then
		fail("scroll_to: a scrolling box is found by its id (get_by_id)")
	end
	return self.page.raw:scroll_to(item.id, y)
end

-- locator:drop_files(paths): files are dropped on the middle of the element (found by its id): the
-- page is told their `paths`, a list of strings, and nothing more of them. Not by id, no such
-- element, or one a press at its middle does not reach, fails the test.
function Locator:drop_files(paths)
	local item = the_one(self, "drop_files")
	if item.role ~= "id" then
		fail("drop_files: the thing files are dropped on is found by its id (get_by_id)")
	end
	return self.page.raw:drop_files(item.id, paths)
end

-- locator:drop_link(url): the person drops the address `url` on the middle of the element (found by
-- its id): the page's `link_dropped` event, with the text as given (it is not checked). Not by id,
-- no such element, or one a press at its middle does not reach, fails the test.
function Locator:drop_link(url)
	local item = the_one(self, "drop_link")
	if item.role ~= "id" then
		fail("drop_link: the thing an address is dropped on is found by its id (get_by_id)")
	end
	return self.page.raw:drop_link(item.id, url)
end

-- locator:give_files(files[, { source = }]): the person gives the page `files`, each `{ name =,
-- data = }` (strings), on the element's middle (found by its id), by `source` "drop" (default) or
-- "paste"; gives back the handles made, in order. Not by id, out of reach or another source fails.
function Locator:give_files(files, options)
	local item = the_one(self, "give_files")
	if item.role ~= "id" then
		fail("give_files: the thing files are given on is found by its id (get_by_id)")
	end
	return self.page.raw:give_files(item.id, files, options and options.source)
end

-- locator:give_folder(dir[, { source = }]): the person gives the page the folder at `dir`, a directory
-- of this machine (§8.14), on the element's middle (found by its id), by `source` "drop" (default) or
-- "paste"; gives back the handle made. The app's program lists it a page at a time and opens its files
-- by that handle (`files.receive_folder`). Not by id, out of reach, another source or a `dir` that is
-- no directory fails.
function Locator:give_folder(dir, options)
	local item = the_one(self, "give_folder")
	if item.role ~= "id" then
		fail("give_folder: the thing a folder is given on is found by its id (get_by_id)")
	end
	return self.page.raw:give_folder(item.id, dir, options and options.source)
end

-- locator:give_pane_files(files[, { move = }]): another pane of the application lent files (§8.13),
-- given on the element's middle (found by its id): each `{ name =, size =, path =, mark =, token =,
-- handle = }`, with a `path`, a `mark` and a `token` where the other pane's program lent it and this
-- one's is on its machine, and with the handle alone where it is not. `move` as the person moves
-- them. The page is told `files` with `source` "pane".
function Locator:give_pane_files(files, options)
	local item = the_one(self, "give_pane_files")
	if item.role ~= "id" then
		fail("give_pane_files: the thing files are given on is found by its id (get_by_id)")
	end
	return self.page.raw:give_pane_files(item.id, files, options and options.move)
end

-- locator:drag_files_over([count]): `count` files (1 if not given) dragged from outside the page
-- are over the middle of the element (found by its id); page:drag_files_away() takes them off.
-- Not by id, no such element, or one a press at its middle does not reach, fails the test.
function Locator:drag_files_over(count)
	local item = the_one(self, "drag_files_over")
	if item.role ~= "id" then
		fail("drag_files_over: the thing files are dragged over is found by its id (get_by_id)")
	end
	return self.page.raw:drag_files_over(item.id, count or 1)
end

-- locator:drag_to(other): the person drags from this thing's middle to that of the locator `other`
-- (words found as text: 1 point in from their start), the button held. None or two things for
-- either fail the test, as does either one, found by role or by id, that a press at its middle does
-- not reach (it is covered or scrolled away, or it is an editor's caret, which a press does not
-- reach).
function Locator:drag_to(other)
	local from, x1, y1 = reach(self, "drag_to", true)
	local to, x2, y2 = reach(other, "drag_to", true)
	if from.role == "id" and to.role == "id" then
		return self.page.raw:drag_ids(from.id, to.id)
	end
	return self.page.raw:drag_between(x1, y1, x2, y2)
end

-- locator:hold_drag_to(other): as `drag_to`, the person drags from this thing's middle to that of `other`, but does
-- not let go: the page is as it is while a hand holds the drag. `page:move_to(x, y)` goes on with it,
-- `page:let_go()` puts it down where the pointer is and `page:press("escape")` gives it up.
function Locator:hold_drag_to(other)
	local from, x1, y1 = reach(self, "hold_drag_to", true)
	local to, x2, y2 = reach(other, "hold_drag_to", true)
	if from.role == "id" and to.role == "id" then
		return self.page.raw:hold_drag_ids(from.id, to.id)
	end
	return self.page.raw:hold_drag_between(x1, y1, x2, y2)
end

-- locator:opacity(): how much of the one thing it names shows, 1 where it is whole and less where it or a box
-- around it is faint (a row that is dragged is), as the element at the middle of it has it in the last frame.
-- None or two things fail the test.
function Locator:opacity()
	local item = the_one(self, "opacity")
	local x, y = point_of(item)
	local seen = self.page.raw:inspect_at(x, y)
	return seen and seen.opacity or 1
end

-- locator:fill(text): the field it names holds `text` in place of what it held and has the
-- keyboard; the page is told it as when a person types it. None or two things, or one that is not a
-- field (by id: no host field of that name), fail the test; it need not be in reach.
function Locator:fill(text)
	local item = the_one(self, "fill")
	-- A thing found by the page's name for it is filled by that name; a field found by its words or
	-- its role, by the key the page's snapshot gave it.
	if item.id ~= nil then
		return self.page.raw:fill_id(item.id, text)
	end
	local key = item.field and item.field.key
	if key == nil then
		fail("fill: " .. describe_locator(self) .. " is not a field of the page")
	end
	return self.page.raw:fill_key(key, text)
end

function M.__role(page, role, options, scope)
	local canonical = ROLES[role]
	if not canonical then
		fail("there is no role " .. tostring(role) .. " (the roles are button, field, editor, browser, text, link, checkbox, switch, radio, tab, menuitem, heading, image, progress, slider, none, dialog, alertdialog, group, list, listitem, listbox, option, table, row, cell, columnheader, tree, treeitem, tablist, status, alert)")
	end
	options = options or {}
	return locator(page, "role", {
		role = canonical,
		name = options.name,
		exact = options.exact,
		level = options.level,
		checked = options.checked,
		selected = options.selected,
		disabled = options.disabled,
		expanded = options.expanded,
	}, scope)
end

-- ---- the page --------------------------------------------------------------------------------

local Page = {}
Page.__index = Page

-- What a page does, passed on to the page of the runner as it is, one function a line under its
-- description.
for _, name in ipairs({
	-- ## Time and the view
	-- page:advance(seconds): moves the host's clock `seconds` on, drawing every frame the page wants on
	-- the way (sixty a second while it moves, its wakes, the caret's blink) and one at the end. Seconds
	-- that are negative or not finite fail the test.
	"advance",
	-- page:step(): moves the clock to the next time the page asked for (a wake, a time to be drawn, the
	-- next frame of what moves; a frame, 1/60 s, on at the soonest) and draws that frame; whether there
	-- was one (false: the clock stays). The caret's blink and the scroll bars are not one.
	"step",
	-- page:idle(): moves the clock on, drawing a frame at each time the page asks for, until it asks
	-- for nothing more; how many frames that took. The caret's blink, the scroll bars and what spins
	-- without end do not keep it; a page that still asks after 10000 frames fails the test.
	"idle",
	-- page:now(): the time on the host's clock, seconds: 0 when the page opened unless test.open's `at`
	-- said another, and moved only by the test.
	"now",
	-- page:asks_at(): the earliest time, seconds on the host's clock, the page asked to be woken or
	-- drawn at; nil when it asked for none. The caret's blink and the scroll bars are not counted.
	"asks_at",
	-- page:hide(seconds): the view is out of sight for `seconds` of the host's clock: no frame is
	-- drawn, the page is woken when it asked, a second after the last wake at the soonest, and what it
	-- says is done. Seconds that are negative or not finite fail the test.
	"hide",
	-- page:resize(w, h): the view is `w` by `h` points from now on.
	"resize",
	-- page:zoom(z): the page is drawn `z` times as large as its own points from now on.
	"zoom",
	-- page:set_active(on): whether the keyboard is in the page, in the person's window: the page draws
	-- a caret only while it is.
	"set_active",
	-- page:set_terminal_look(look): the terminal draws its cursor and selection as `look` says from
	-- now on, a table as test.open's `terminal_look` (`caret`, `selection`); what it leaves out is
	-- unsaid. The page is told only if it changed. A word none of the choices fails the test.
	"set_terminal_look",
	-- page:refresh(): the page is asked for itself again now, as a host asks a view shown anew: it
	-- shows what changed in it with no reply that asked for a frame (a count a timer keeps).
	"refresh",
	-- page:settle(): drives the page, the clock standing, until it has nothing more to say, as every
	-- page method does before it returns. The page ended, its view closed or the page not coming to
	-- rest fails the test, here and in each of them.
	"settle",

	-- ## Keys and the pasteboard
	-- page:press(keys[, { layout = name }]): the person presses the keys `keys` say, as a page writes a
	-- command's ("cmd+f", "f5", "page_down", "escape", "a"; "mod+s" for the system's main modifier), on a
	-- US keyboard, or on the layout `layout` names ("us", "turkish-q"): the key of it that makes them, as
	-- the host tells it (what it typed, and what it types alone), so that "cmd+?" on "turkish-q" is cmd and
	-- shift with the key right of 0, and a bare "[" is option and 8 there (a press with neither cmd nor ctrl
	-- is text: it types what option made of the key). Keys that are none, keys the layout has no key for
	-- ("cmd+[" on "turkish-q": with cmd held option is a modifier, and "[" is typed with option only), or an
	-- open menu (escape closes it), fail the test.
	"press",
	-- page:insert(text): `text` given in one piece to the field or editor that has the keyboard, as an
	-- input method commits it; no key is pressed. Neither having the keyboard fails the test.
	"insert",
	-- page:paste(text): `text` put on the host's pasteboard and cmd+v pressed; an open menu fails the
	-- test.
	"paste",
	-- page:compose(text, start, length[, replace]): an input method composes `text` in the editor that
	-- has the keyboard (none fails the test), the part of it selected `start` (from 0) and `length`
	-- long, in UTF-16; `replace` is { start, length } of the document, else what it composed before.
	"compose",
	-- page:unmark(): the input method is done: what it composed stays, as typed. With no editor having
	-- the keyboard it does nothing.
	"unmark",
	-- page:pasteboard(): what is on the host's pasteboard, a string: what was copied or cut in the
	-- page, or what the test pasted; nil when nothing was.
	"pasteboard",

	-- ## The pointer
	-- page:click_at(x, y): the person clicks at `x`, `y`, the host's points: the left button pressed
	-- and let go there with no modifiers (any held are let go). Nothing has to be there.
	"click_at",
	-- page:double_click_at(x, y): the person double-clicks at `x`, `y`, the host's points: two presses
	-- and releases of the left button there, the second counted as the second click, no modifiers held.
	"double_click_at",
	-- page:right_click_at(x, y): the person clicks at `x`, `y`, the host's points, with the right
	-- button, no modifiers held.
	"right_click_at",
	-- page:selection(): the words of the page the person has selected, as cmd+c copies them, or nil where
	-- none are. `drag_between`, `double_click_at` and `click_holding("shift", ...)` select them.
	"selection",
	-- page:move_to(x, y): the pointer moves to `x`, `y`, the host's points, with the modifiers held.
	"move_to",
	-- page:leave(): the pointer leaves the page.
	"leave",
	-- page:drag_between(x1, y1, x2, y2): the person drags from `x1`, `y1` to `x2`, `y2`, the host's
	-- points: the left button pressed at the first, moved to the second in eight steps, let go there.
	"drag_between",
	-- page:hold_drag_between(x1, y1, x2, y2): the person takes hold at `x1`, `y1`, the host's points, and moves
	-- to `x2`, `y2` in eight steps, and does not let go: the page is as it is while a hand holds a drag (the card
	-- that goes with the pointer, the rows that are dragged faint, the pointer's shape). `page:move_to(x, y)` goes
	-- on, `page:let_go()` puts it down where the pointer is, `page:press("escape")` gives it up; `page:hold("alt")`
	-- once it is held is alt held while it goes (the press lets go of the modifiers held before it).
	"hold_drag_between",
	-- page:let_go(): the person lets go of the left button where the pointer is (a drag held by
	-- `hold_drag_between` or `locator:hold_drag_to` is put down there; the modifiers held stay).
	"let_go",
	-- page:wheel_at(x, y, dx, dy): the wheel turns over `x`, `y`, the host's points, by `dx` and `dy`
	-- points, positive moving the content left and up: the box under it scrolls, else the page is told.
	"wheel_at",
	-- page:trackpad_at(x, y, dx, dy, phase): the fingers of a trackpad move over `x`, `y`, the host's
	-- points, by `dx` and `dy` points as page:wheel_at turns. `phase` is "begin", "move", "end" or
	-- "coast"; another word fails the test.
	"trackpad_at",
	-- page:magnify_at(x, y, by, phase): one event of a pinch over `x`, `y`, the host's points: the
	-- content `1 + by` times as large as at the last. `phase` is "begin", "move" or "end"; another
	-- word fails the test.
	"magnify_at",
	-- page:swipe(dx, dy): a swipe of three fingers, one step: only the sign of `dx` and `dy` counts
	-- (-1, 0 or 1).
	"swipe",
	-- page:dwell(name, x, y): the pointer moves to `x`, `y` points from the top-left corner of the
	-- element named `name` and rests: the clock moves on until an editor there tells the page of the
	-- rest, if one does. No element of that name fails the test.
	"dwell",
	-- page:hold(mods): the person holds the modifiers `mods` down, no others ("cmd+shift", "" for none;
	-- cmd, ctrl, alt, shift). Moves, wheels and gestures after it have them; page:release(), a key or a
	-- click lets them go. A word that is no modifier fails the test.
	"hold",
	-- page:release(): the person lets every modifier go.
	"release",
	-- page:click_holding(x, y, mods): the person clicks at `x`, `y`, the host's points, with the
	-- modifiers `mods` held ("cmd+shift", as page:hold takes them); they are still held after it. A
	-- word that is no modifier fails the test.
	"click_holding",
	-- page:scroll_to(name, y): the box named `name` scrolled to `y` of the page's points down, by the
	-- wheel over its middle. No such box, one that does not scroll, or one a click at its middle does
	-- not reach, fails the test.
	"scroll_to",

	-- ## Fields, focus and editors
	-- page:focus(): where the keyboard is, { kind = "page" | "field" | "editor" | "browser" }; it does
	-- not say which field, editor or browser.
	"focus",
	-- page:field(name): what the host's field named `name` holds, as the person typed it or the page
	-- filled it; nil both where nothing was written in it and where there is no such field.
	"field",
	-- page:focus_editor(name): the keyboard goes into the editor named `name` some way other than a
	-- click (the tab key, a screen reader), its caret where it was; no such editor fails the test.
	"focus_editor",
	-- page:select(name, a, b): the person selects from `a` to `b` (bytes of the text, from 1) of the
	-- editor named `name`, which takes the keyboard; no such editor, or a place under 1, not whole or
	-- inside a character, fails the test.
	"select",
	-- page:caret_to(name, at): the caret of the editor named `name` goes to `at` (bytes of its text,
	-- from 1) and the editor takes the keyboard; no such editor, or a place under 1, not whole or
	-- inside a character, fails the test.
	"caret_to",
	-- page:edit(name[, text]): the editor with the keyboard does the command `name` ("undo",
	-- "select_all", "fold" …); "insert", "find", "replace" and "replace_all" take `text`. An unknown
	-- command, a missing `text`, or no editor with the keyboard fails the test.
	"edit",
	-- page:editor(name): the document of the editor named `name`, { text =, version =, selections =
	-- { { anchor =, head = }, ... } }, places in bytes of the text from 1 and `version` a count of its
	-- changes from 0; nil where there is no such editor.
	"editor",
	-- page:editor_text(name): the text of the editor named `name`; nil where there is no such editor.
	"editor_text",
	-- page:click_gutter(editor, column, line[, button]): the person presses the cell of column `column`
	-- at line `line` (from 0) of the editor named `editor` at its middle and lets go, button "left"
	-- (the default), "right" or "middle". No such column, a line not in view, or another button fails.
	"click_gutter",
	-- page:hover_gutter(editor, column, line): the pointer moves to the middle of the cell of column
	-- `column` at line `line` (from 0) of the editor named `editor`; no such column, or a line not in
	-- view, fails the test.
	"hover_gutter",
	-- page:gutter_cell(editor, column, line): the box { x, y, w, h } (host's points, last frame) of the
	-- cell of column `column` at line `line` (from 0) of the editor named `editor`; nil where the
	-- editor has no such column or the line is not in view.
	"gutter_cell",
	-- page:zone(editor, zone): the box { x, y, w, h } (host's points, last frame) of the gap the editor
	-- named `editor` keeps open for the zone named `zone`; nil where there is none.
	"zone",
	-- page:anchor_rect(editor, name): the box { x, y, w, h } (host's points, last frame) of the range
	-- the page named `name` in the editor named `editor`; nil where there is no such range or it is not
	-- on a line that shows.
	"anchor_rect",

	-- ## Commands and menus
	-- page:command(name): the person asks for the page's command named `name` from the host's list of
	-- what the page can be told now; one it does not list, or lists as of no use, fails the test.
	"command",
	-- page:command_on(target, name): a screen reader or agent asks for the action `name` the element
	-- named `target` lists; no such element in what is read, no such action, or one of no use now,
	-- fails the test.
	"command_on",
	-- page:reveal(target[, index]): `target` is to be shown, as a screen reader's move to it or an
	-- agent's request says: the element named so, or with `index` (from 1) that row of the list, table
	-- or tree of that name.
	"reveal",
	-- page:menu(): the menu the page asked for while it is open, { x =, y =, entries = } (host's
	-- points); an entry is { title =, keys = (words as `page:press` takes them, the kit's way of
	-- writing them: control, alt, shift, command, then the key, "ctrl+shift+k"; nil where it has
	-- none), enabled = }, { title =, enabled =, paste = } or { separator = true }. nil where no menu
	-- is open.
	"menu",
	-- page:pick(entry): the person picks an entry of the open menu by its number (from 1, separators
	-- counted) or its title; no menu open, no entry there, or a separator or one of no use, fails.
	"pick",

	-- ## Files, links and drags
	-- page:drop_files(name, paths): files are dropped on the middle of the element named `name`, the
	-- page told their `paths` (a list of strings); an element there is not, or one a press there does
	-- not reach, fails the test.
	"drop_files",
	-- page:drop_link(name, url): the person drops the address `url` on the middle of the element named
	-- `name` (the page's `link_dropped`); an element there is not, or one a press there does not
	-- reach, fails the test.
	"drop_link",
	-- page:give_files(name, given[, source]): the person gives the page files, { { name =, data = } },
	-- on the middle of the element named `name`, `source` "drop" (the default) or "paste"; gives the
	-- handles made, in order. No such element, one not reached, or another source fails the test.
	"give_files",
	-- page:give_folder(name, dir[, source]): the person gives the page the folder at `dir` (a directory
	-- of this machine), on the middle of the element named `name`, `source` "drop" (the default) or
	-- "paste"; gives the handle made. The program lists it and opens its files by that handle.
	"give_folder",
	-- page:drag_files_over(name, count): `count` files are dragged from outside over the middle of the
	-- element named `name` (`count` is needed: only the locator's form defaults to 1); an element there
	-- is not, or one a press there does not reach, fails the test.
	"drag_files_over",
	-- page:drag_files_away(): the files dragged over the page go away from it without being dropped.
	"drag_files_away",
	-- page:panel(): the panel the page asked for, while it is up: { kind = "paste", move = }, { kind = "pick", multiple = } or
	-- { kind = "save", name =, type = }; nil where none is up.
	"panel",
	-- page:choose_files(given): the person chooses files { { name =, data = }, ... } in the Open panel
	-- that is up (an empty list turns it away); gives the handles made, in order. No Open panel up
	-- fails the test.
	"choose_files",
	-- page:choose_place([name]): the person chooses a place named `name` in the Save panel that is up
	-- (nil turns it away); gives its handle, or nil. No Save panel up fails the test.
	"choose_place",
	-- page:attach(data): the app's program attaches the bytes `data` (a string) to the page; gives the
	-- name the page draws them by, "sha256:" and their digest. The page is not told.
	"attach",
	-- page:carries(): every drag out of the view handed to the system, oldest first, each { text = |
	-- path =, url =, files =, x =, y =, rect = }: what it carries, the files it says it is for an
	-- application that takes files ({ { name =, size =, type = }, ... }, as the page said them; a
	-- folder is { name =, size = 0, folder = true }), where
	-- the pointer was (host's points) and the box { x, y, w, h } of the element.
	"carries",
	-- page:finish_carry([done]): the system's drag out of the view ends, `done` (true where left out)
	-- where something took what it carried; the page is told and hears the pointer again.
	"finish_carry",
	-- page:deliver(index, directory[, carry]): the application a drag out of the view was let go on
	-- (Finder, Mail) asks for the `index`th file (from 1) of what the drag said it is (of `carries()`'s
	-- `carry`th, from 1; the last by default), as it does once the drag is over (after
	-- `finish_carry`), for each file and in any order. The host makes a place for it in `directory`
	-- under the name the page said cut to one part of a path (and another, `name 2.ext`, where a file of
	-- that name is there, or is the place of another file of the drag: the host replaces none), and the
	-- page is told `delivering` with its handle and that name. Asked for again, the file has the new
	-- place and the first is taken back. A program on a pty is not played the files: it fails the test.
	-- Gives { handle =, name =, path =, folder = }: where the file will be, which the program's
	-- `files.send(handle, from)` writes to (the bytes are written beside it and the file has its name
	-- once the last has been). For a folder the page said (`folder = true`) it is where the folder will
	-- be: the program writes its tree by the handle (`files.send_folder(handle, from)`), it is built
	-- beside `path` where nobody looks, and has its name there when the program says it is whole, never
	-- in place of what is there. The page is told `delivering` with the entry the drag carried at that
	-- number (`entry`). nil where nothing is left of the name to name a file by: the page is told that
	-- file will not be written. No such drag or file fails the test.
	"deliver",
	-- page:give_up_delivery(index[, carry]): the person gives that file up in the application that
	-- asked for it: the host takes its place back and throws away what was written there (a piece the
	-- program sends after that is refused with `handle`), and the page is told `delivering` with no
	-- handle.
	"give_up_delivery",
	-- page:copies(): every put of files on the pasteboard the page made by the person's act (cmd+c, cmd+x),
	-- oldest first, each { files =, cut = }: the files as the page said them, as `carries()` says a drag's
	-- ({ { name =, size =, type = }, ... }, a folder { name =, size = 0, folder = true }), and whether they
	-- were cut. What a page copies without being asked by the person is not put there.
	"copies",
	-- page:lend_copy(index[, copy]): as `lend`, for the `copy`th (from 1, the last by default) of `copies()`:
	-- the page is told `lending` with a handle, which this gives. No such copy or file fails the test.
	"lend_copy",
	-- page:lend(index[, carry]): a pane of the application the drag out of the view was let go on asks
	-- where the `index`th file (from 1) of what the drag said (of `carries()`'s `carry`th, from 1; the
	-- last by default) is: the page is told `lending` with a handle, which this gives. The drag has to
	-- have said `lends = true`; no such drag or file fails the test.
	"lend",
	-- page:opened(): what the page asked to open (`pencere.open`), in order, each one the sandbox let
	-- through: `url`, `file` (with its `line` and `column`) or `folder`, `outside`, and `person` (it asked
	-- in answer to something the person did, so a terminal opens it with no question).
	"opened",

	-- ## The program
	-- page:tell(message): the program says `message` (one JSON object, as text) to the page, whatever
	-- the program is; it is kept in `page:received()` and the page is settled. A page that has ended,
	-- or whose view is over, fails the test.
	"tell",
	-- page:push(topic, value): the stand-in program pushes `value` to every live subscription of
	-- `topic`, and the page is settled; gives how many there were. A page whose program is not a
	-- stand-in (`calls`) fails the test.
	"push",
	-- page:answer(method, value): the stand-in program answers the oldest waiting call of `method` with
	-- the result `value`, and the page is settled; true if a call was waiting, else false. A page whose
	-- program is not a stand-in (`calls`) fails the test.
	"answer",
	-- page:fail(method, code[, message]): the stand-in program answers the oldest waiting call of
	-- `method` with the failure { code, message } (message "" if not given), and the page is settled;
	-- true if a call was waiting. A page whose program is not a stand-in (`calls`) fails the test.
	"fail",
	-- page:sent(): every message the page said to its program, in order, each its JSON text: its calls
	-- (the `pencere.log` ones of `print` too), subscriptions and cancels.
	"sent",
	-- page:received(): every message said to the page, in order, each its JSON text: what its program
	-- said and what the test told it (`page:tell`).
	"received",
	-- page:lent(): the command the app's own program lent the terminal to (`pencere.handoff`), as
	-- { program, args }, until `page:give_back()`; nil where none has it, and for any other program.
	"lent",
	-- page:give_back([code]): the command the app's own program lent the terminal to ended with exit
	-- code `code` (0 if not given): the program is told, and shows its view again to `page:reopen()`.
	-- True if a command had the terminal; false if none did, and for any other program.
	"give_back",
	-- page:log(): all the app's own Lua program wrote to its log so far, one string: its `print`, its
	-- errors and the page's lines behind "view: "; "" where the program is a stand-in or runs on a pty.
	"log",
	-- page:ended(): nil while the page runs; once it has ended, why, as a string (its script failed,
	-- timed out, ran out of memory, could not be loaded). Driving the page after that fails the test.
	"ended",
	-- page:closed(): true once the page has asked to be closed, else false; looked at once, with no
	-- waiting (`expect(page):to_be_closed()` may wait).
	"closed",
	-- page:diagnostics(): the sentences for the page's author, in order, as strings: an image that
	-- could not be shown, a sound or haptic name the kit does not have, a sound file that could not be
	-- decoded.
	"diagnostics",

	-- ## Reading the page
	-- page:says(words): true if one run of text drawn in the last frame has `words` in it, as written
	-- (case counts), else false; looked at once, with no waiting (`expect(page):to_say` may wait).
	"says",
	-- page:words(): the runs of text drawn in the last frame, in the order they are drawn (the lines of
	-- an editor in view among them), as a list of strings.
	"words",
	-- page:words_in(name): the texts of the element named `name` and of all in it, in the order of the
	-- page's tree, drawn or not (an editor's text is not among them); {} where no element has the name.
	"words_in",
	-- page:tree_words(): every text of the page as its script last made it, in the order of its tree,
	-- drawn or not (scrolled away, cut off), as a list of strings.
	"tree_words",
	-- page:bounds(name): where the element named `name` is, in the host's points, as of the last frame:
	-- { x, y, w, h }, or nil where no element of that name was laid out.
	"bounds",
	-- page:spills(): the boxes of the last frame that stand past the inside of the box they are in,
	-- each { box, inside (each { x, y, w, h }), left, above, right, below (how far past), words,
	-- around }, in the host's points; {} where the sizes come out as written.
	"spills",
	-- page:outline(): { fields, tips, commands } of the last frame: each field { x, y, w, h, kind,
	-- hint, label, index, key, text }, each tooltip { x, y, w, h, words }, each command { title,
	-- enabled }.
	"outline",
	-- page:cursor(): the pointer's shape the page last asked for, a lowercase word: "arrow", "pointer",
	-- "text", "resizehorizontal", "resizevertical", "notallowed", "grab", "grabbing" or "crosshair";
	-- nil before it asked.
	"cursor",
	-- page:text_size(): how many points larger than the host's own text the page last asked to be
	-- drawn, a whole number: 0 as large (and before it asked), below 0 smaller.
	"text_size",
	-- page:haptics(): the vibrations the page asked for, in order: each the list of its events
	-- { at, seconds, intensity, intensity_end, sharpness, sharpness_end }, or false for an ask to stop.
	"haptics",
	-- page:sounds(): the sounds the page asked for, in order: each { name (the kit's) or file, volume,
	-- pitch, and once decoded seconds, frames, rate, channels, peak }, or false for an ask to end all.
	"sounds",
	-- page:has_browser(name): true if a browser named `name` is on the page as of its last frame, else
	-- false.
	"has_browser",
	-- page:browsers(): the browsers on the page as of its last frame, each { x, y, w, h, profile,
	-- windows = "here" | "page", keys, hidden, id }: `keys` those the page keeps for itself ("cmd+l"),
	-- `id` its id as text, not its name.
	"browsers",
	-- page:browser_asks([name]): what the page asked of the browser `name`, oldest first: { go = url },
	-- { zoom = n } or { command = "back" ... }, as `locator:navigations()` lists them; with no name, of
	-- every browser, each with `browser` (its id as text, not its name). A name of no browser gives {}.
	"browser_asks",
	-- page:browser_keys(): the keys the browser with the keyboard was given, of every browser, oldest
	-- first, each written as `press` takes it ("cmd+t"); a key the page keeps for itself is not one.
	"browser_keys",
	-- page:browser_state(name, state): the engine of the browser `name` tells the page `state` (the
	-- table of `locator:say`, each key optional), and the page is settled. A name of no browser on the
	-- page fails the test.
	"browser_state",
	-- page:browser_window(name, url[, background]): the page is told a link of the browser `name` opens
	-- a new window at `url` (behind the page where `background` is true), and is settled. A name of no
	-- browser fails the test.
	"browser_window",
	-- page:browser_unused(name, keys): the browser `name` and its web page had no use for `keys`
	-- (written as `press` takes them): the page gets them as keys of its own and is settled. A name of
	-- no browser, or `keys` that are no keys, fails the test.
	"browser_unused",
	-- page:reading(): the page's reading as text (kit/spec/reading.md): what an agent reads of it, an
	-- element a line with a name to point at, a secret field's value left out. The page is not settled.
	"reading",
	-- page:audit(): the flaws of the page's reading in the order of its lines, a string each, such as
	-- `line 4: hcjzws nameless: button ""` (flaw nameless, twice, no id, misfit, behind or covered; "-"
	-- for no id); {} where the page is read well. It does not settle the page first.
	"audit",
	-- page:measure([on]): from now on the cost of the frames is measured (`page:inspect().frames`), or
	-- no more where `on` is false; off to begin with. Gives nothing.
	"measure",
	-- page:inspect(): the page of the last frame element by element, { size = { w, h }, elements, items
	-- (each as `inspect_at` gives it), frames = { { elements, renders, layouts, layout_ms, paint_ms,
	-- script = { { kind, ms } } } } }; nil before the first frame. It turns the measuring on.
	"inspect",
	-- page:inspect_text(): `page:inspect()` as text for a reader, an element a line indented by its
	-- depth and the costs on lines of their own; nil before the first frame. It turns the measuring on.
	"inspect_text",
	-- page:inspect_at(x, y): the topmost element that shows at x, y (the host's points), named or not,
	-- as { path, name, shape, field, rect, clip, padding, border, scroll, hidden, overlay, exiting,
	-- parent, placing, said }, or nil where none shows. It leaves the measuring as it was.
	"inspect_at",
}) do
	Page[name] = function(self, ...)
		return self.raw[name](self.raw, ...)
	end
end

-- ## Keys and the pasteboard

-- page:type(text): characters, one key each.
Page["type"] = function(self, text)
	return self.raw:type_text(text)
end

-- ## The pointer

-- page:click_id(name): the person clicks the middle of the element named `name`; an element there is
-- not, or one a click there does not reach, fails the test.
function Page:click_id(id)
	return self.raw:click_id(id)
end

-- ## The program

-- page:calls([method]): the calls the page made to its program, in order (only those of `method`
-- when given), each { id, method, params, answered, cancelled }; not its prints (`page:logged()`),
-- nor what it says for its terminal (`page:title()`, `page:status()`), what it leaves with the
-- program's library for when it starts again (`pencere.keep`) and asks for (`pencere.kept`), unless
-- `method` is one of those.
function Page:calls(method)
	local all = self.raw:calls(method)
	if method == nil then
		return all
	end
	local some = {}
	for _, call in ipairs(all) do
		if call.method == method then
			table.insert(some, call)
		end
	end
	return some
end

-- page:logged(): what the page printed (`print`, `warn`), in order, as { level = "info" | "warn", text = },
-- as the page said it to its program, whichever program that is. A line is not one of `page:calls()`.
function Page:logged()
	return self.raw:logged()
end

-- page:title(): the title the pane has, or nil. With the app's program it is the title the program
-- writes to its terminal (`{program} · {title}`); with stand-in calls, what the page said.
function Page:title()
	return self.raw:title()
end

-- page:status([id]): what is said to be done for `id` (none for the program itself), as
-- { state =, percent =, text = }, or nil.
function Page:status(id)
	return self.raw:status(id)
end

-- page:last_call([method]): the last of `page:calls(method)`, { id, method, params, answered,
-- cancelled }, or nil where the page made none.
function Page:last_call(method)
	local some = self:calls(method)
	return some[#some]
end

-- page:subscriptions([topic]): the topics the page subscribed to, in order (only `topic`'s when
-- given), each { id, topic, params, live }; `live` is false once the page cancelled it.
function Page:subscriptions(topic)
	local all = self.raw:subscriptions()
	if topic == nil then
		return all
	end
	local some = {}
	for _, subscription in ipairs(all) do
		if subscription.topic == topic then
			table.insert(some, subscription)
		end
	end
	return some
end

-- ## Finding things

-- page:get_by_text(words[, options]): a locator of the runs of text drawn on the page that have
-- `words` in them, in either case, or are `words` with `{ exact = true }`. It looks when used; an
-- act on it fails where it finds none, or more than one.
function Page:get_by_text(words, options)
	return locator(self, "text", { words = words, exact = options and options.exact })
end

-- page:get_by_role(role[, options]): a locator of what is read with role `role` ("button", "field",
-- "link" …), narrowed by `name` (matched as get_by_text's words), `exact`, `level`, `checked`,
-- `selected`, `disabled`, `expanded`. An unknown role fails here; an act on none or several fails.
function Page:get_by_role(role, options)
	return M.__role(self, role, options, nil)
end

-- page:get_by_field(words[, options]): a locator of the fields whose label or hint has `words` in
-- it, in either case, or is `words` with `{ exact = true }`. It looks when used; an act on it fails
-- where it finds none, or more than one.
function Page:get_by_field(words, options)
	return locator(self, "field", { words = words, exact = options and options.exact })
end

-- page:get_by_label(words[, options]): a locator of the fields whose label (not hint) has `words`
-- in it, in either case, or is `words` with `{ exact = true }`. It looks when used; an act on it
-- fails where it finds none, or more than one.
function Page:get_by_label(words, options)
	return locator(self, "field", { words = words, exact = options and options.exact, label = true })
end

-- page:get_by_id(id): a locator of the element the page names `id`, found where it has a box in the
-- last frame. It looks when used; an act on it fails where there is no such element.
function Page:get_by_id(id)
	return locator(self, "id", { id = id })
end

-- ## Time and the view

-- page:wait_for(fn[, options]): calls `fn` until it gives true, between looks moving the clock a
-- frame and giving the program up to 20 ms; at most `options.within` seconds of the machine's time
-- (test.open's `within`, 5 unless said), then fails the test. A view that is over does not end it.
function Page:wait_for(fn, options)
	local within = options and options.within or self.within
	local deadline = native.clock() + within
	local over = nil
	while not fn() do
		if native.clock() > deadline then
			fail(string.format(
				"the page did not come to what was waited for within %gs%s\n%s",
				within,
				over and ("; its view is over: " .. over) or "",
				describe_page(self)
			))
		end
		over = self.raw:wait()
	end
end

-- page:reopen(): the page is put away and opened again with the same options and its program, still
-- running, as a terminal opens a view again for its program. A program on a pty (`command`, a Cargo
-- package) fails the test: open the page again with test.open.
function Page:reopen()
	return self.raw:reopen()
end

-- page:restart(): the terminal starts the page again while its program runs on (it was updated, or
-- the pane moved to another computer): the page is put away and opened anew with the same options
-- and the same program, which keeps what the page left with it (`pencere.keep`) and gives it back
-- when the new page asks; a stand-in (`calls`) keeps it as a program's library does. A program on a
-- pty fails the test.
function Page:restart()
	return self.raw:restart()
end

-- page:restart_after_failure(): as page:restart(), for a page that failed and is shown again by its
-- program: the `pencere.kept` of the new page says `failed`, and the next restart's does not.
function Page:restart_after_failure()
	return self.raw:restart_after_failure()
end

-- ## Reading the page

-- page:shot([name][, { theme = }]): a PNG of the last frame (each character a box, the fields with
-- what they hold), dark unless `theme` is "light", at .pencere/test/<file>/<test>/<name>.png
-- (`--artifacts`; name "shot" if not given); gives its path. Not made or saved, it fails the test.
function Page:shot(name, options)
	return self.raw:shot(name or "shot", options and options.theme or "dark")
end

-- page:waits(): true where the page's program keeps its own time (the app's own, or one on a pty),
-- false for a stand-in (`calls`); where true, what is expected is looked for again until `within`.
function Page:waits()
	return self.raw:waits()
end

-- ---- opening ---------------------------------------------------------------------------------

-- What a native raises comes with the library's label and where in Rust it was: the test is told
-- the words, and the line of the test that made the call.
local function plain(message)
	message = string.gsub(tostring(message), "^runtime error: ", "")
	message = string.gsub(message, "\nstack traceback:.*$", "")
	return message
end

local function guarded(raw)
	return setmetatable({}, {
		__index = function(_, name)
			local method = raw[name]
			if type(method) ~= "function" then
				return method
			end
			return function(_, ...)
				local results = table.pack(pcall(method, raw, ...))
				if results[1] then
					return table.unpack(results, 2, results.n)
				end
				fail(plain(results[2]))
			end
		end,
	})
end

-- ## Opening a page

-- test.open(options): the app's page opened under a host with no screen, and the page to do things
-- to. `options` say the page's program (`calls`, a stand-in of handlers, or the app's own: the
-- command's README, "Testing an app") and how the page is shown (`size`, `scale`, `terminal_look`,
-- `reduce_motion`, `host` …; `opens_files = false` is a terminal that opens addresses and no file, as
-- `pencere.has("open.file")` says to the page). A handler of `calls` that raises a table `{ code =, message = }`
-- answers its call with that failure. The app's own program is run with the variables of `env` and
-- nothing of the test process's, and reads the time the test moves (`page:advance`), from `now`
-- (seconds since 1970, the machine's by default); while the page waits for the program to answer a
-- call, the program's time goes on to the next of its timers for as long as nothing but timers could
-- bring the answer, so that a handler that sleeps or has a timeout is answered in a test's time, and a
-- timer the answer does not wait for does not fall due on the way. An answer takes it on by ten minutes
-- at most (a wait that nothing ends does not run it away), and from there it goes on with the machine's.
-- While the handler waits for a program the app started, a transfer, a read of the standard input or
-- work on a thread (a file, the network) the time stands and that is waited for as long as it takes (a
-- `task.timeout` around it does not fall due: give the work its own limit, which is the machine's time);
-- while it waits for nothing but a worker the time goes on with the machine's, so that what the worker
-- waits for is waited for, and the app's own timers fall due as the machine's do (a worker waited for
-- beside a program or a transfer stands, as they do). What ends a wait that is too long is the test's
-- own time. A sleep that was taken on leaves the program's time ahead of
-- the page's: `page:advance` moves it again once the page's time has caught up. `programs` answers for
-- the programs it starts, as in `test.run`. What the program does with the page's files
-- (`files.receive`, `files.send`) is not played here: it fails with "no view that has files runs",
-- and a `calls` handler stands in for it; but for the places `page:deliver` makes for the files of a
-- drag out of the view, where `files.send` writes the file.
function M.open(options)
	options = options or {}
	local merged = {}
	for key, value in pairs(defaults) do
		merged[key] = value
	end
	for key, value in pairs(options) do
		merged[key] = value
	end
	-- The stand-in program's handlers say how they ended, so that a failure of one is the call's
	-- answer and not the test's: `error({ code = "not-found", message = "…" })`.
	if merged.calls then
		local wrapped = {}
		for method, handler in pairs(merged.calls) do
			wrapped[method] = function(params)
				if type(handler) ~= "function" then
					return true, handler
				end
				local ok, result = pcall(handler, params)
				if ok then
					return true, result
				end
				if type(result) == "table" then
					return false, result
				end
				return false, { code = "internal", message = tostring(result) }
			end
		end
		merged.calls = wrapped
	end
	local ok, raw = pcall(native.open, merged)
	if not ok then
		fail(plain(raw))
	end
	return setmetatable({ raw = guarded(raw), within = merged.within or 5 }, Page)
end

-- test.run(options): the app's program run to its end, as a subcommand is from a shell, with no
-- view (a `serve` runs its `fallback`), and what it left: `{ code, stdout, stderr }`. `options` say
-- what it is run with: `args`, `stdin` (a text it reads to the end), `env` (its variables, and
-- nothing of the test process's), `cwd`, and `now` (the time its clock begins at, seconds since
-- 1970, the machine's by default). `programs = { name = function(argv, input) … end }` answers for
-- the programs it starts: the function gives `{ stdout =, stderr =, code = }` (a text is what it
-- says on its standard output; a program the table does not name is started as it is). The
-- program's clock is the test's: where it has nothing to wait for but its timers, they fall due at
-- once and the clock stands where they were (`time.sleep(60)` returns, and `time.now()` is 60 seconds
-- on). A program that does not end within `options.within` seconds (30 by default) is ended and the
-- test fails.
function M.run(options)
	local ok, result = pcall(native.run, options or {})
	if not ok then
		fail(plain(result))
	end
	return result
end

-- ---- expect ----------------------------------------------------------------------------------

local Expect = {}
Expect.__index = Expect

local function kind_of(subject)
	if type(subject) == "table" then
		local meta = getmetatable(subject)
		if meta == Page then
			return "page"
		elseif meta == Locator then
			return "locator"
		end
	end
	return "value"
end


-- Checks `check()` (→ ok, detail) against what was expected: once for a page whose program is not
-- waited for, else again until it comes out as wanted or the time is over.
local function eventually(self, check)
	local want = not self.negated
	local page = self.subject
	if kind_of(page) == "locator" then
		page = page.page
	end
	if kind_of(page) ~= "page" or not page:waits() then
		local ok, detail = check()
		return ok == want, detail
	end
	local deadline = native.clock() + page.within
	while true do
		local ok, detail = check()
		if ok == want then
			return true, detail
		end
		if native.clock() > deadline then
			return false, detail
		end
		page.raw:tick()
	end
end

local function expectation(self, ok, detail, expected)
	if not ok then
		local message = expected
		if self.negated then
			message = "expected not: " .. expected
		end
		fail(message .. (detail and ("\n" .. detail) or ""))
	end
	return self
end

-- ## Expectations

-- test.expect(subject): the subject (a value, the page or a locator) held to what the matchers below
-- say; `.never` turns each of them round.
function M.expect(subject)
	local object = setmetatable({ subject = subject, negated = false }, Expect)
	object.never = setmetatable({ subject = subject, negated = true }, Expect)
	return object
end

local function value_check(self, truth, expected, detail)
	local ok = truth
	if self.negated then
		ok = not truth
	end
	return expectation(self, ok, detail, expected)
end

local function need_value(self, matcher)
	if kind_of(self.subject) ~= "value" then
		fail(matcher .. " compares a value; a page or a locator is looked at with to_say, to_exist …")
	end
end

-- expect(value):to_be(expected): the value is `expected` itself (`rawequal`), so two tables with
-- the same contents are not the same. Looked at once; a failure says the value received.
function Expect:to_be(expected)
	need_value(self, "to_be")
	local detail
	if not self.negated then
		detail = "received " .. inspect(self.subject)
	end
	return value_check(self, rawequal(self.subject, expected), "expected " .. inspect(self.subject) .. " to be " .. inspect(expected), detail)
end

-- expect(value):to_equal(expected): the value equals `expected`, a table key by key at every depth
-- and anything else as by `to_be`. Looked at once; a failure says the path to the first difference
-- (`value["b"][2] is 3, expected 4`) and both values.
function Expect:to_equal(expected)
	need_value(self, "to_equal")
	local found = difference(self.subject, expected)
	return value_check(self, found == nil, "expected values to be equal", found and ("difference: " .. found .. "\nreceived " .. inspect(self.subject) .. "\nexpected " .. inspect(expected)))
end

-- expect(value):to_be_truthy(): the value is neither nil nor false (0 and "" pass). Looked at once.
function Expect:to_be_truthy()
	need_value(self, "to_be_truthy")
	return value_check(self, self.subject and true or false, "expected " .. inspect(self.subject) .. " to be truthy")
end

-- expect(value):to_be_nil(): the value is nil (`false` is not). Looked at once.
function Expect:to_be_nil()
	need_value(self, "to_be_nil")
	return value_check(self, self.subject == nil, "expected " .. inspect(self.subject) .. " to be nil")
end

-- expect(value):to_contain(item): the string has `item` in it as plain text, case kept, or the list
-- has an element that does (a string) or that equals `item` by `to_equal`. Looked at once; another
-- kind of value fails, under `.never` too.
function Expect:to_contain(item)
	need_value(self, "to_contain")
	local subject = self.subject
	local has = false
	if type(subject) == "string" then
		has = string.find(subject, item, 1, true) ~= nil
	elseif type(subject) == "table" then
		for _, element in ipairs(subject) do
			if type(element) == "string" and type(item) == "string" then
				if string.find(element, item, 1, true) then
					has = true
					break
				end
			elseif deep_equal(element, item) then
				has = true
				break
			end
		end
	else
		fail("to_contain looks in a string or a list, not " .. inspect(subject))
	end
	return value_check(self, has, "expected " .. inspect(subject) .. " to contain " .. inspect(item))
end

-- expect(value):to_match(pattern): `tostring` of the value has a match of Lua's `pattern` anywhere
-- in it (`^` and `$` anchor it). Looked at once.
function Expect:to_match(pattern)
	need_value(self, "to_match")
	local text = tostring(self.subject)
	return value_check(self, string.find(text, pattern) ~= nil, "expected " .. inspect(self.subject) .. " to match the pattern " .. inspect(pattern))
end

-- expect(value):to_have_length(length): `#` of the string (its bytes) or of the list is `length`.
-- Looked at once; another kind of value fails, under `.never` too.
function Expect:to_have_length(length)
	need_value(self, "to_have_length")
	local subject = self.subject
	local actual = type(subject) == "string" and #subject or (type(subject) == "table" and #subject or nil)
	if actual == nil then
		fail("to_have_length measures a string or a list, not " .. inspect(subject))
	end
	return value_check(self, actual == length, string.format("expected a length of %d, received %d", length, actual or -1))
end

-- expect(value):to_be_close_to(number, digits): the value is a number within 0.5 * 10^-digits of
-- `number` (`digits` is 2 if not given). Looked at once; under `.never` a value that is no number
-- passes.
function Expect:to_be_close_to(number, digits)
	need_value(self, "to_be_close_to")
	digits = digits or 2
	local tolerance = 0.5 * 10 ^ -digits
	local ok = type(self.subject) == "number" and math.abs(self.subject - number) < tolerance
	return value_check(self, ok, string.format("expected %s to be within %g of %s", inspect(self.subject), tolerance, inspect(number)))
end

-- expect(value):to_throw(words): the function, called once with no arguments, raises an error, and
-- `tostring` of it has `words` in it as plain text if they are given. Looked at once; a value that
-- is no function fails, under `.never` too; a failure says what it returned or threw.
function Expect:to_throw(words)
	need_value(self, "to_throw")
	if type(self.subject) ~= "function" then
		fail("to_throw takes a function to call, not " .. inspect(self.subject))
	end
	local ok, err = pcall(self.subject)
	local threw = not ok
	if threw and words ~= nil then
		threw = string.find(tostring(err), words, 1, true) ~= nil
	end
	local expected = "expected the function to throw"
	if words ~= nil then
		expected ..= " " .. inspect(words)
	end
	return value_check(self, threw, expected, ok and "it returned" or ("it threw " .. inspect(err)))
end

-- ---- what is expected of a page ----------------------------------------------------------------

-- ## Expectations of the page

local function need_page(self, matcher)
	if kind_of(self.subject) ~= "page" then
		fail(matcher .. " looks at a page: expect(page)")
	end
	return self.subject
end

local function says(page, words, across)
	if across then
		local joined = table.concat(page.raw:words(), " ")
		return string.find(joined, words, 1, true) ~= nil
	end
	return page.raw:says(words)
end

-- expect(page):to_say(words, options): a run drawn in the last frame has `words` in it, plain, case
-- kept; `{ across = true }` joins runs with spaces. Of a locator, a thing found has them (one of
-- `get_by_id`, in its name). Looked at again for `within` seconds if the page has its own program.
function Expect:to_say(words, options)
	local kind = kind_of(self.subject)
	if kind == "locator" then
		local loc = self.subject
		local ok, detail = eventually(self, function()
			local found = resolve(loc)
			for _, item in ipairs(found) do
				if string.find(item.words, words, 1, true) then
					return true
				end
			end
			return false, #found == 0 and ("nothing matches " .. describe_locator(loc) .. "\n" .. describe_page(loc.page)) or nil
		end)
		return expectation(self, ok, ok and nil or detail, string.format("expected %s to say %q", describe_locator(loc), words))
	end
	local page = need_page(self, "to_say")
	local across = options and options.across
	local ok, detail = eventually(self, function()
		if says(page, words, across) then
			return true
		end
		return false, describe_page(page)
	end)
	return expectation(self, ok, (not ok) and detail or nil, string.format("expected the page to say %q", words))
end

-- expect(page):to_have_called(method, params): the page has sent a call of `method`, if `params`
-- are given one with params equal by `to_equal` (`print` is no call). Looked at again for `within`
-- seconds if the page has its own program; `.never` passes at the first look that finds none.
function Expect:to_have_called(method, params)
	local page = need_page(self, "to_have_called")
	local ok, detail = eventually(self, function()
		local made = page:calls(method)
		if #made == 0 then
			return false, "the page called: " .. (#page:calls() == 0 and "nothing" or (function()
				local names = {}
				for _, call in ipairs(page:calls()) do
					table.insert(names, call.method)
				end
				return table.concat(names, ", ")
			end)())
		end
		if params == nil then
			return true
		end
		for _, call in ipairs(made) do
			if deep_equal(call.params, params) then
				return true
			end
		end
		return false, "its calls had these params: " .. inspect((function()
			local all = {}
			for _, call in ipairs(made) do
				table.insert(all, call.params)
			end
			return all
		end)()) .. "\nexpected " .. inspect(params)
	end)
	return expectation(self, ok, (not ok) and detail or nil, string.format("expected the page to have called %q", method))
end

-- expect(page):to_have_subscribed(topic): the page has subscribed to `topic`, even if it has
-- cancelled it since. Looked at again for `within` seconds if the page has its own program; a
-- failure says no more.
function Expect:to_have_subscribed(topic)
	local page = need_page(self, "to_have_subscribed")
	local ok = eventually(self, function()
		return #page:subscriptions(topic) > 0
	end)
	return expectation(self, ok, nil, string.format("expected the page to have subscribed to %q", topic))
end

-- expect(page):to_have_opened(what): the page has asked to open `what`, an address exactly as written or
-- a table with some of what `page:opened()` says of it ({ file = path, line = 12 }, { url = url, outside =
-- true }), and the sandbox let it through. Looked at again for `within` seconds if the page has its own
-- program; a failure lists what it opened.
function Expect:to_have_opened(what)
	local page = need_page(self, "to_have_opened")
	local wanted = if type(what) == "table" then what else { url = what }
	local ok, detail = eventually(self, function()
		for _, opened in ipairs(page.raw:opened()) do
			local same = true
			for name, value in pairs(wanted) do
				same = same and opened[name] == value
			end
			if same then
				return true
			end
		end
		return false, "the page opened these: " .. inspect(page.raw:opened())
	end)
	return expectation(self, ok, (not ok) and detail or nil, "expected the page to have opened " .. inspect(what))
end

-- expect(page):to_have_focus(name): the keyboard is in the field, editor or browser named `name`,
-- or, for "page", in none of them. Looked at again for `within` seconds if the page has its own
-- program; a failure says only the kind of thing the keyboard is in.
function Expect:to_have_focus(id)
	local page = need_page(self, "to_have_focus")
	local ok, detail = eventually(self, function()
		return page.raw:has_focus(id), "the keyboard is at " .. inspect(page.raw:focus())
	end)
	return expectation(self, ok, (not ok) and detail or nil, string.format("expected the keyboard to be at %s", inspect(id)))
end

-- expect(page):to_be_closed(): the page has asked to be closed. Looked at again for `within`
-- seconds if the page has its own program; a failure says no more.
function Expect:to_be_closed()
	local page = need_page(self, "to_be_closed")
	local ok = eventually(self, function()
		return page.raw:closed()
	end)
	return expectation(self, ok, nil, "expected the page to have asked to be closed")
end

-- ---- what is expected of a locator --------------------------------------------------------------

-- ## Expectations of a locator

local function need_locator(self, matcher)
	if kind_of(self.subject) ~= "locator" then
		fail(matcher .. " looks at a thing of the page: expect(page:get_by_…())")
	end
	return self.subject
end

-- `one` says that a locator which finds nothing, or more than one, fails under `never` as well: the
-- expectation is of what a thing is, and a wrong locator is not a thing that is otherwise.
local function on_locator(self, matcher, expected, test, one)
	local loc = need_locator(self, matcher)
	local ok, detail = eventually(self, function()
		local found = resolve(loc)
		if #found == 0 then
			local why = "nothing on the page matches " .. describe_locator(loc) .. "\n" .. describe_page(loc.page)
			if one and self.negated then
				fail(matcher .. ": " .. why)
			end
			return false, why
		end
		if #found > 1 then
			local why = tostring(#found) .. " things match " .. describe_locator(loc)
			if one and self.negated then
				fail(matcher .. ": " .. why)
			end
			return false, why
		end
		return test(found[1])
	end)
	return expectation(self, ok, (not ok) and detail or nil, string.format(expected, describe_locator(loc)))
end

-- expect(locator):to_exist(): the locator finds one thing or more on the page as it is now. Looked
-- at again for `within` seconds if the page has its own program; a failure says what the page has
-- and says.
function Expect:to_exist()
	local loc = need_locator(self, "to_exist")
	local ok, detail = eventually(self, function()
		return #resolve(loc) > 0, describe_page(loc.page)
	end)
	return expectation(self, ok, (not ok) and detail or nil, "expected " .. describe_locator(loc) .. " to exist")
end

-- expect(locator):to_have_count(count): the locator finds exactly `count` things. Looked at again
-- for `within` seconds if the page has its own program; a failure says how many it found.
function Expect:to_have_count(count)
	local loc = need_locator(self, "to_have_count")
	local ok, detail = eventually(self, function()
		local actual = #resolve(loc)
		return actual == count, "found " .. actual
	end)
	return expectation(self, ok, (not ok) and detail or nil, string.format("expected %s to match %d things", describe_locator(loc), count))
end

-- expect(locator):to_be_checked(): the one thing found is checked, as a screen reader is told (a
-- mixed checkbox is not). Looked at again for `within` seconds if the page has its own program;
-- under `.never`, none or several found passes.
function Expect:to_be_checked()
	return on_locator(self, "to_be_checked", "expected %s to be checked", function(item)
		return item.state ~= nil and item.state.checked == true
	end)
end

-- expect(locator):to_be_selected(): the one thing found is selected (the tab in front, the row
-- picked), as a screen reader is told. Looked at again for `within` seconds if the page has its own
-- program; under `.never`, none or several found passes.
function Expect:to_be_selected()
	return on_locator(self, "to_be_selected", "expected %s to be selected", function(item)
		return item.state ~= nil and item.state.selected == true
	end)
end

-- expect(locator):to_be_disabled(): the one thing found is disabled, as a screen reader is told;
-- what `get_by_text`, `get_by_field` or `get_by_label` finds never is. Looked at again for `within`
-- seconds if the page has its own program; under `.never`, none or several found passes.
function Expect:to_be_disabled()
	return on_locator(self, "to_be_disabled", "expected %s to be disabled", function(item)
		return item.state ~= nil and item.state.disabled == true
	end)
end

-- What a thing holds, as Playwright's `toHaveValue` reads it: the text of a field (what the person
-- typed or the page filled it with; a field not written in holds ""), else the value the thing shows
-- (a progress, a slider), else nil.
local function value_of(loc, item)
	if item.field ~= nil then
		return item.field.text
	end
	if item.role == "id" then
		local text = loc.page.raw:field_text(item.id)
		if text ~= nil then
			return text
		end
	end
	return item.state and item.state.value
end

-- expect(locator):to_have_value(value): the one thing found holds `value` (`==`): a field's text
-- ("" if not written in), else what a progress or slider shows ("40%"); waits as `to_exist` does.
-- Finding none or several, or a thing with no value, fails under `.never` too.
function Expect:to_have_value(value)
	local loc = need_locator(self, "to_have_value")
	-- The value is no part of the format.
	local said = inspect(value):gsub("%%", "%%%%")
	return on_locator(self, "to_have_value", "expected %s to have the value " .. said, function(item)
		local actual = value_of(loc, item)
		if actual == nil then
			-- Under `never` a thing that holds no value would otherwise pass for not holding this one.
			if self.negated then
				fail("to_have_value: " .. describe_locator(loc) .. " has no value (a field, a progress and a slider have)")
			end
			return false, "it has no value"
		end
		-- The test may compare a secret field's text, but the report of it says no more than the page's
		-- reading does.
		local secret = (item.field and item.field.kind or item.field_kind) == "secret"
		return actual == value, "its value is " .. (secret and "a secret" or inspect(actual))
	end, true)
end

-- expect(locator):to_be_reachable(): a press at the middle of the one thing found reaches it, not
-- what covers it; one of `get_by_text`, `get_by_field`, `get_by_label` or with no name always is.
-- Waits as `to_exist` does; under `.never`, none or several found passes.
function Expect:to_be_reachable()
	return on_locator(self, "to_be_reachable", "expected %s to be reachable by a press", function(item)
		return item.reachable == true
	end)
end

-- What is asked of a page, a locator or an expectation is said with a colon, `expect(x):to_equal(y)`.
-- Said with a dot, `expect(x).to_equal(y)`, the method is given `y` as the thing it is called on, looks
-- at nothing and passes, or fails somewhere else with no word of the dot. So each method says what the
-- mistake is and fails, whatever its line is: one wrap over all of a class, which a method added later
-- is in. `shape` is how the call is written, with the method's name in it.
local function colon_only(class, shape)
	local names = {}
	for name, method in pairs(class) do
		if type(method) == "function" then
			table.insert(names, name)
		end
	end
	for _, name in ipairs(names) do
		local method = class[name]
		class[name] = function(self, ...)
			if getmetatable(self) ~= class then
				fail(string.format("%s is called with a dot: write %s, with a colon", name, string.format(shape, name)))
			end
			return method(self, ...)
		end
	end
end

colon_only(Expect, "expect(x):%s(y)")
colon_only(Locator, "locator:%s(...)")
colon_only(Page, "page:%s(...)")

-- ---- running the tests of the file --------------------------------------------------------------

local function failure_of(err)
	local message = err
	if type(err) == "table" then
		message = err.message or inspect(err)
	end
	message = tostring(message)
	-- What a native or the interpreter raised comes with the library's label.
	return (string.gsub(message, "^runtime error: ", ""))
end

function M.__run()
	local config = native.config()
	local only = false
	for _, t in ipairs(tests) do
		if t.mode == "only" then
			only = true
			break
		end
	end
	if only and config.ci then
		native.file_failed("test.only is not allowed when CI is set: it would make a gate pass by looking at one test")
		return
	end
	local selected = {}
	local names = {}
	for _, t in ipairs(tests) do
		local wanted = true
		if config.grep and not string.find(t.name, config.grep, 1, true) then
			wanted = false
		end
		if config.line and t.line ~= config.line then
			wanted = false
		end
		if only and t.mode ~= "only" then
			wanted = false
		end
		if wanted then
			table.insert(selected, t)
			table.insert(names, t.name)
		end
	end
	native.plan(names)
	for _, t in ipairs(selected) do
		if t.mode == "skip" then
			native.skipped(t.name, t.line)
		else
			native.begin(t.name, t.line, t.timeout)
			local ok, err = xpcall(function()
				for _, suite in ipairs(t.chain) do
					for _, before in ipairs(suite.before) do
						before()
					end
				end
				t.fn()
			end, function(e)
				return { message = failure_of(e), trace = debug.traceback("", 2) }
			end)
			for index = #t.chain, 1, -1 do
				for _, after in ipairs(t.chain[index].after) do
					local fine, problem = xpcall(after, function(e)
						return { message = failure_of(e), trace = debug.traceback("", 2) }
					end)
					if not fine and ok then
						ok, err = false, problem
					end
				end
			end
			if ok then
				native.finished(true)
			else
				native.finished(false, err.message, err.trace)
			end
		end
	end
	if #tests == 0 then
		native.file_failed("no test is registered in this file (test(name, fn))")
	end
end

-- ## Writing tests

-- test(name, fn), test(name, { timeout = seconds }, fn): registers a test. The tests of a file run
-- once it has loaded, in the order they are written; a test that runs past its timeout (the run's,
-- 30 seconds unless `--timeout` says) is cut off and fails.
setmetatable(M, {
	__call = function(_, name, a, b)
		register(name, a, b, nil)
	end,
})

return M
