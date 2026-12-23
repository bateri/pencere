-- The page API, part 5: what a page asks of the application.
--
-- A page asks by calling a function, from wherever in it the wish comes up:
--
--   pencere.open("https://example.com/")          -- what the person chose for addresses opens it
--   pencere.open({ file = path, line = 12 })      -- and for files (`line`, `column`: from 1)
--   pencere.open({ folder = path })
--   pencere.open(target, { outside = true })      -- the system's own application for it instead
--   pencere.copy("text")                          -- or { text =, files =, id =, cut = }
--   pencere.redraw()                              -- a frame: what `true`, returned, says, from anywhere
--   pencere.close()                               -- the page is done
--   pencere.focus("name")                         -- the keyboard into a field or an editor; nil: the page's
--   pencere.fill("field", "text")                 -- or { text =, select = { from =, to = } | true }
--   pencere.cursor("pointer")                     -- the pointer's shape, said at each input of the pointer
--   pencere.menu({ at = { x =, y = }, entries = { { title = "Copy" }, "-" } })
--   pencere.pick_files({ multiple = true })       -- the Open panel: they come as `files`
--   pencere.save_file("name.txt")                 -- the Save panel, or { name =, type = }: `saving`
--   pencere.paste_files({ move = true })          -- what the person last copied: `files`
--   pencere.text_size(2)                          -- points larger than the host's own text
--   pencere.haptic("tick")                        -- false: the end of the one playing
--   pencere.sound("success")                      -- false: the end of every one
--   pencere.tell_editor("name", { load = text })  -- an ask of an editor, or a list of them
--   pencere.tell_browser("name", { go = url })    -- of a browser
--
-- None of them gives anything back, and none is done as it is called: what a page asks while the
-- application waits for it (`handle`, `message`, `room`, a timer, the functions given to a call or a
-- subscription) is put together here and goes out as one when it is done, in the order it was asked. Of what
-- says one thing (the keyboard, the pasteboard, a menu, a panel, what to open, the size of the text, the
-- pointer's shape, the vibration) the last that was asked stands; the asks of an editor or a browser, the
-- texts of the fields and the sounds all go.
--
-- What is asked where the application waits for no answer (`render`, `settle`, the script's start) goes out
-- with the next answer, for which the kit asks to be woken. What only the person may ask for (a menu, a panel,
-- something to open, the pasteboard) is an error there, and is passed over by the host in an answer to what is
-- not theirs (a timer, a message of the program). So is a frame asked for there: a page drawn for having been
-- drawn would never rest.
--
-- What `handle` and the others return is only whether a frame is worth drawing: `true`, or `false` or
-- nothing. A frame is drawn where either says so.

local internal = ...

local refuse = internal.refuse
local merge = internal.merge

-- What was asked and has not gone out, as the one table the bridge reads; nil for nothing.
local pending = nil

-- The application waits for an answer: what is asked now goes out in it.
local answering = false

local function ask(what)
	pending = merge(pending, what)
	internal.time.owe()
end

-- What only the person may have asked for is asked in an answer: kept from a render for later, it would go out
-- with whatever the person did next, as if they had asked for it.
local function in_answer(fname)
	if not answering then
		refuse("pencere." .. fname .. " is called in answer to something (handle, message, a timer), not as the page is drawn")
	end
end

local function ask_for_person(fname, what)
	in_answer(fname)
	ask(what)
end

local asks = {}
internal.asks = asks

-- The application called and waits for an answer.
function asks.begin()
	answering = true
end

-- What was asked since the last time, taken: the application's calls put it in their answer, which is over.
function asks.take()
	local out = pending
	pending = nil
	answering = false
	return out
end

-- Whether something waits to go out.
function asks.waiting()
	return pending ~= nil
end

-- What a function of the page returned, as the frame it asks for. A table is what a page returned to ask for
-- things before there were functions for it: it says which one to call.
local INSTEAD = {
	link = "pencere.open(url)",
	copy = "pencere.copy(text)",
	close = "pencere.close()",
	keyboard = "pencere.focus(name)",
	fill = "pencere.fill(field, text)",
	cursor = "pencere.cursor(shape)",
	menu = "pencere.menu(menu)",
	pick = "pencere.pick_files()",
	save = "pencere.save_file(name)",
	paste = "pencere.paste_files()",
	text_size = "pencere.text_size(points)",
	haptic = "pencere.haptic(pattern)",
	sound = "pencere.sound(sound)",
	editor = "pencere.tell_editor(name, ask)",
	browser = "pencere.tell_browser(name, ask)",
	wake = "pencere.time.after(seconds, fn) or pencere.time.wake(seconds)",
}

function asks.frame(returned)
	if returned == nil or type(returned) == "boolean" then
		return returned
	end
	-- What a function of the page returned: no line of the script is on the stack to name.
	if type(returned) == "table" then
		for name, instead in next, INSTEAD do
			if returned[name] ~= nil then
				error("a handler returns true, false or nothing: ask with " .. instead .. ", not by returning " .. name, 0)
			end
		end
	end
	error("a handler returns true (draw a frame), false or nothing, not a " .. type(returned), 0)
end

-- --- What to open ---------------------------------------------------------------------------------

local KINDS = { "url", "file", "folder" }

local function whole(value)
	return type(value) == "number" and value >= 1 and value % 1 == 0
end

-- Opens an address, a file or a folder of the program's machine: in what the person chose for it in the
-- terminal's settings, or, with `outside`, in the application the system has for it (an address in the
-- person's own browser; a file on the program's machine, by the program's library, which opens none where the
-- person is on another). For what the person did it is opened at once; an address the page asks for of itself
-- is asked about first, and a file is passed over. The page is not told what came of it. A terminal may open no
-- file (`pencere.has("open.file")`): the page then has its program do it.
function pencere.open(target, options)
	if type(target) == "string" then
		target = { url = target }
	elseif type(target) ~= "table" then
		refuse("pencere.open takes an address, or { file = path }, { folder = path }, not a " .. type(target))
	end
	if options ~= nil and type(options) ~= "table" then
		refuse("pencere.open takes options that are a table, { outside = true }, not a " .. type(options))
	end
	local kind = nil
	for _, name in KINDS do
		local value = target[name]
		if value ~= nil then
			if kind ~= nil then
				refuse("pencere.open opens one thing: a url, a file or a folder")
			elseif type(value) ~= "string" then
				refuse("pencere.open takes a " .. name .. " that is a string, not a " .. type(value))
			end
			kind = name
		end
	end
	if kind == nil then
		refuse("pencere.open takes an address, or { file = path }, { folder = path }")
	end
	if target.line ~= nil or target.column ~= nil then
		if kind ~= "file" then
			refuse("pencere.open takes a line only with a file")
		elseif not whole(target.line) or (target.column ~= nil and not whole(target.column)) then
			refuse("pencere.open takes a line, and a column with it, that are whole numbers from 1")
		end
	end
	local outside = options ~= nil and options.outside == true
	if outside and kind ~= "url" then
		-- The system's application for a file is on the program's machine, not on the terminal's: the
		-- program's library starts it.
		in_answer("open")
		internal.tell("pencere.open", { [kind] = target[kind] })
		return
	end
	ask_for_person("open", {
		open = {
			[kind] = target[kind],
			line = target.line,
			column = target.column,
			outside = outside,
		},
	})
end

-- --- The rest --------------------------------------------------------------------------------------

function pencere.copy(what)
	if type(what) ~= "string" and type(what) ~= "table" then
		refuse("pencere.copy takes words, or { text =, files =, id =, cut = }, not a " .. type(what))
	end
	ask_for_person("copy", { copy = what })
end

-- Copies what the person has selected of the page's words (`pencere.selection`): as `pencere.copy`,
-- in answer to what the person did; where nothing is selected, nothing is put on the pasteboard.
function pencere.copy_selection()
	local words = pencere.selection()
	-- Past what a page may copy at once, only cmd+c copies it: a selection is as long as the
	-- person makes it, and it does not end the page.
	if words ~= nil and #words <= 1024 * 1024 then
		pencere.copy(words)
	end
end

-- Nothing of the page's words is selected any more.
function pencere.clear_selection()
	ask({ clear_selection = true })
end

-- A frame is worth drawing: for what changes the page and is not what returns to the kit (a toast shown from
-- wherever something went wrong).
function pencere.redraw()
	in_answer("redraw")
	ask({ redraw = true })
end

function pencere.close()
	ask({ close = true })
end

-- The keyboard into the field or the editor named `name`; nil gives it back to the page. The page is drawn
-- again: what has the keyboard is shown to have it.
function pencere.focus(name)
	ask({ redraw = true, keyboard = if name == nil then "page" else { field = name } })
end

function pencere.fill(field, what)
	if field == nil then
		refuse("pencere.fill takes the field's name, then what it is to hold")
	elseif type(what) ~= "string" and type(what) ~= "table" then
		refuse("pencere.fill takes a text, or { text =, select = }, not a " .. type(what))
	end
	ask({ fill = { [field] = what } })
end

function pencere.cursor(shape)
	if type(shape) ~= "string" then
		refuse('pencere.cursor takes the name of a shape, "pointer", not a ' .. type(shape))
	end
	ask({ cursor = shape })
end

function pencere.menu(menu)
	if type(menu) ~= "table" or type(menu.entries) ~= "table" then
		refuse('pencere.menu takes { at = { x =, y = }, entries = { { title = "Copy" }, "-" } }')
	end
	ask_for_person("menu", { menu = menu })
end

function pencere.pick_files(options)
	ask_for_person("pick_files", { pick = options or true })
end

function pencere.save_file(what)
	if type(what) ~= "string" and type(what) ~= "table" then
		refuse("pencere.save_file takes the name to propose, or { name =, type = }, not a " .. type(what))
	end
	ask_for_person("save_file", { save = what })
end

function pencere.paste_files(options)
	ask_for_person("paste_files", { paste = options or true })
end

function pencere.text_size(points)
	if type(points) ~= "number" then
		refuse("pencere.text_size takes a number of points, not a " .. type(points))
	end
	ask({ text_size = points })
end

function pencere.haptic(what)
	if what == nil then
		refuse('pencere.haptic takes a pattern ("tick"), or false for the end of the one playing')
	end
	ask({ haptic = what })
end

function pencere.sound(what)
	if what == nil then
		refuse('pencere.sound takes a sound ("success"), or false for the end of every one')
	end
	ask({ sound = what })
end

local function named(fname, noun, name, what)
	if name == nil or type(what) ~= "table" then
		refuse("pencere." .. fname .. " takes the " .. noun .. "'s name, then what is asked of it, a table")
	end
end

function pencere.tell_editor(name, what)
	named("tell_editor", "editor", name, what)
	ask({ editor = { [name] = what } })
end

function pencere.tell_browser(name, what)
	named("tell_browser", "browser", name, what)
	ask({ browser = { [name] = what } })
end
