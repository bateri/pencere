-- The part of the runtime that is written in Lua: tasks, and the calls that wait for something
-- without holding the loop (`serve`, `time.sleep`, `process.run`).
--
-- Everything the app runs is a task: a coroutine. The app itself, each call of the view, each
-- callback of a timer or a process. A call that waits (`process.run`) suspends the task and
-- the loop goes on with the others; what it waits for resumes it.
--
-- The chunk is given `native`, the functions the runner made in Rust, and returns the module that
-- `require("pencere")` is, and the function that starts the app.

local native = ...

local module = {}

-- ---- tasks --------------------------------------------------------------------------------

-- How each task ends, by coroutine: { done = function(...), fail = function(error, trace) }. A
-- task whose handlers have `reports` tells the log of its failure itself, if nobody waits for it.
local tasks = setmetatable({}, { __mode = "k" })
-- What each task is, by coroutine: { cancelled = false, shield = 0, interrupt = function() }. A
-- cancelled task has `{ code = "cancelled" }` raised at the wait it is in and at every wait after.
local states = setmetatable({}, { __mode = "k" })
-- The tasks that have not ended.
local live = {}
-- Called when a task ends, by whoever waits for that (the end of the app).
local deaths = nil
-- Set once the app is over and what is pending is being ended.
local ending = false
-- What a wait that was cancelled is resumed with.
local CANCELLED = {}

local failure_of

local function raise_cancelled()
	error(failure_of("cancelled", "cancelled"), 0)
end

local function resume(co, ...)
	local results = table.pack(coroutine.resume(co, ...))
	-- A task that has yielded (or ended) is no longer getting ready to wait (`suspend`): what held it from
	-- being cut meanwhile is let go of, and an end that was asked of it meanwhile is given to the wait it is in.
	local state = states[co]
	if state and state.armed then
		state.shield = state.shield - state.armed
		state.armed = nil
		if state.cancelled and state.shield == 0 and state.interrupt and coroutine.status(co) == "suspended" then
			state.interrupt()
			return
		end
	end
	if coroutine.status(co) ~= "dead" then
		return
	end
	local handlers = tasks[co]
	tasks[co] = nil
	live[co] = nil
	if results[1] then
		if handlers and handlers.done then
			handlers.done(table.unpack(results, 2, results.n))
		end
	else
		local result = results[2]
		local trace = type(result) ~= "table" and debug.traceback(co, tostring(result)) or nil
		if handlers and handlers.reports then
			-- The handler tells the log, if nobody is waiting for the task.
		elseif trace then
			native.report(trace)
		elseif not (handlers and handlers.fail) and result.code ~= "cancelled" then
			-- Nobody is waiting for this task: an answer that nobody takes is told in the log, with the
			-- code and the words it has.
			native.report(tostring(result.code) .. (result.message and (": " .. tostring(result.message)) or ""))
		end
		if handlers and handlers.fail then
			handlers.fail(result, trace)
		end
	end
	-- What the task asked to be done once its answer has gone (`close_view` in a call of the view).
	local after = state and state.after
	if after then
		state.after = nil
		for _, run in ipairs(after) do
			local ok, err = pcall(run)
			if not ok then
				native.report(tostring(err))
			end
		end
	end
	if deaths then
		local wake = deaths
		deaths = nil
		wake()
	end
end

-- Runs `fn(...)` as a task. Called by the runner, for everything it starts. Gives the coroutine and
-- what is known of it.
local function task(fn, handlers, ...)
	local co = coroutine.create(fn)
	tasks[co] = handlers
	-- A task that begins while the app is being ended is cancelled before it waits for anything.
	local state = { cancelled = ending, shield = 0 }
	states[co] = state
	live[co] = state
	if handlers and handlers.begin then
		handlers.begin(state)
	end
	resume(co, ...)
	return co, state
end

-- Cancels a task: it is raised `cancelled` at the wait it is in, if it is waiting and not shielded,
-- and at the next wait otherwise.
local function cancel(state)
	state.cancelled = true
	if state.shield == 0 and state.interrupt then
		state.interrupt()
	end
end

-- Runs `fn(...)` with no wait raising `cancelled`; if the task was cancelled meanwhile, it is
-- raised when this returns.
local function shield(fn, ...)
	local state = states[coroutine.running()]
	if not state then
		return fn(...)
	end
	state.shield = state.shield + 1
	local results = table.pack(pcall(fn, ...))
	state.shield = state.shield - 1
	if not results[1] then
		error(results[2], 0)
	end
	if state.cancelled and state.shield == 0 then
		raise_cancelled()
	end
	return table.unpack(results, 2, results.n)
end

-- Suspends the task that calls this until the function it is given (`done`) is called, from
-- wherever; returns what `done` was called with. `register` is called at once.
--
-- If the task is cancelled while it waits, `release(settled)` is called, in the task and shielded,
-- and then `cancelled` is raised. `release` lets go of what the wait was for: a timer is stopped, a
-- program is asked to end, and `settled()` waits until `done` has been called, for what must be
-- finished before the task goes on (a part of a file removed, the program gone). Without a `release`
-- the wait is left, and what `done` is called with later is dropped.
local function suspend(register, release)
	if not coroutine.isyieldable() then
		error("this waits for something, so it runs in the app, in a call of the view or in a callback", 3)
	end
	local co = coroutine.running()
	local state = states[co]
	if state and state.cancelled and state.shield == 0 then
		raise_cancelled()
	end
	local waiting, finished, interrupted = false, false, false
	local early, after = nil, nil
	-- From making the wait until the task has yielded, it is not cut: the interrupt hook of a worker raises at
	-- any call, the one that yields included, and what was made would be left with no `release`. An end that
	-- is asked for meanwhile reaches the wait when the task has yielded (`resume`).
	if state then
		state.shield = state.shield + 1
		state.armed = (state.armed or 0) + 1
	end
	local function unarm()
		if state and state.armed then
			state.shield = state.shield - 1
			state.armed = state.armed > 1 and state.armed - 1 or nil
		end
	end
	local made, why = pcall(register, function(...)
		if finished then
			return
		end
		finished = true
		if waiting then
			waiting = false
			if state then
				state.interrupt = nil
			end
			resume(co, ...)
		elseif interrupted then
			if after then
				local wake = after
				after = nil
				wake()
			end
		else
			early = table.pack(...)
		end
	end)
	if not made then
		unarm()
		error(why, 0)
	end
	if early then
		unarm()
		return table.unpack(early, 1, early.n)
	end
	waiting = true
	if state then
		state.interrupt = function()
			if not waiting then
				return
			end
			waiting = false
			interrupted = true
			state.interrupt = nil
			-- It is let go of what it waited for with nothing cutting that, the interrupt hook of a worker
			-- included: shielded from here until the release has run.
			state.shield = state.shield + 1
			resume(co, CANCELLED)
		end
	end
	local result = table.pack(coroutine.yield())
	if interrupted then
		if release then
			local ok, err = pcall(release, function()
				if not finished then
					suspend(function(wake)
						after = wake
					end)
				end
			end)
			if not ok then
				native.report("a wait that was cancelled could not be let go of: " .. tostring(err))
			end
		end
		state.shield = state.shield - 1
		raise_cancelled()
	end
	return table.unpack(result, 1, result.n)
end

-- The app is over (its script ended, or it said `exit`): what is pending is cancelled, the app waits
-- for that to end (parts removed, programs gone), and then `final` ends it.
local function end_app(final)
	if ending then
		return
	end
	task(function()
		-- (Set here, and not before the task is made, which would be born cancelled.)
		ending = true
		local me = coroutine.running()
		while true do
			local pending = {}
			for co, state in pairs(live) do
				if co ~= me then
					pending[#pending + 1] = state
				end
			end
			if #pending == 0 then
				break
			end
			for _, state in ipairs(pending) do
				cancel(state)
			end
			local remaining = 0
			for co in pairs(live) do
				if co ~= me then
					remaining = remaining + 1
				end
			end
			if remaining == 0 then
				break
			end
			suspend(function(done)
				deaths = done
			end)
		end
		final()
	end)
end

native.set_task(task)

-- ---- words --------------------------------------------------------------------------------

local function say(...)
	local count = select("#", ...)
	local parts = table.create and table.create(count) or {}
	for index = 1, count do
		parts[index] = tostring((select(index, ...)))
	end
	native.print(table.concat(parts, "\t"))
end

_G.print = say
_G.warn = function(...)
	say("warning:", ...)
end

-- ---- modules ------------------------------------------------------------------------------

local loaded = {}

-- `require("pencere")` is this module, and so is `require("@pencere")` (the name an editor resolves by
-- an alias); any other name is a script of the app: "lib/util" or "lib.util" is lib/util.lua or
-- lib/util.luau (or lib/util/init.lua, lib/util/init.luau).
local function require_module(name)
	if name == "pencere" or name == "@pencere" then
		return module
	end
	if type(name) ~= "string" then
		error("require takes the name of a module", 2)
	end
	-- A name the one who runs the app reserved (the runner of an app's tests has one) is found
	-- before the app's own files, which cannot take it.
	local reserved = native.modules[name]
	if reserved ~= nil then
		return reserved
	end
	local path = string.gsub(name, "%.", "/")
	if loaded[path] ~= nil then
		return loaded[path]
	end
	local found, source
	for _, candidate in ipairs({ path .. ".lua", path .. ".luau", path .. "/init.lua", path .. "/init.luau" }) do
		source = native.app_read(candidate)
		if source ~= nil then
			found = candidate
			break
		end
	end
	if source == nil then
		error("no module " .. name .. " in the app (looked for " .. path .. ".lua, " .. path .. ".luau, " .. path .. "/init.lua and " .. path .. "/init.luau)", 2)
	end
	loaded[path] = false
	local chunk = native.load(source, found)
	local value = chunk(name)
	if value == nil then
		value = true
	end
	loaded[path] = value
	return value
end

_G.require = require_module

-- ---- the module ---------------------------------------------------------------------------

-- ---- failures ------------------------------------------------------------------------------

-- What goes wrong on the machine is a table, `{ code =, message =, path =?, errno =?, at =? }`,
-- whose `tostring` is the message; an app's own failure is made with `pencere.failure`.
local failure_meta = {
	__tostring = function(failure)
		return failure.message
	end,
}

function failure_of(code, message, fields)
	local failure = { code = code, message = message }
	if fields then
		for key, value in pairs(fields) do
			if failure[key] == nil then
				failure[key] = value
			end
		end
	end
	return setmetatable(failure, failure_meta)
end

function module.failure(code, message, fields, ...)
	if type(code) ~= "string" or code == "" or type(message) ~= "string" or (fields ~= nil and type(fields) ~= "table") or select("#", ...) > 0 then
		error("failure takes a code, a message and, if it has more, a table of fields", 2)
	end
	return failure_of(code, message, fields)
end

-- Rust cannot raise a table through the interpreter: a failure of the machine leaves the runner as
-- a text that carries its parts, after this mark, and is made a table here.
local FAILURE_MARK = "\1failure\1"

local function unhex(hex)
	return (string.gsub(hex, "%x%x", function(pair)
		return string.char(tonumber(pair, 16))
	end))
end

-- What the app is to read of an error that came out of the runner.
local function translated(err, name)
	if type(err) == "table" then
		return err
	end
	-- The library adds its own traceback after the words, and the app has its own.
	local text = (string.gsub(tostring(err), "\nstack traceback:.*$", ""))
	local from = string.find(text, FAILURE_MARK, 1, true)
	if from then
		local code, errno, at, hex, has, kind, message = string.match(
			text,
			"^([^\1]*)\1([^\1]*)\1([^\1]*)\1([^\1]*)\1([^\1]*)\1([^\1]*)\1(.*)$",
			from + #FAILURE_MARK
		)
		return failure_of(code, message, {
			errno = tonumber(errno),
			at = tonumber(at),
			path = has == "1" and unhex(hex) or nil,
			kind = kind ~= "" and kind or nil,
		})
	end
	text = (string.gsub(text, "^runtime error: ", ""))
	-- A wrong kind of argument is told by the interpreter without the name of the function.
	if name and string.find(text, "^bad argument") then
		text = name .. ": " .. text
	end
	return text
end

-- An argument too many is a mistake of the one who calls.
local function too_many(name, max, level)
	error(name .. ": takes at most " .. max .. " argument" .. (max == 1 and "" or "s"), level + 1)
end

local function limit(name, max, ...)
	if select("#", ...) > max then
		too_many(name, max, 3)
	end
end

-- The functions of the module are wrapped so that the app reads the failure as a table or the
-- words of its mistake, and the place it called from.
local function guarded(fn, name, max, level)
	level = level or 2
	return function(...)
		if max and select("#", ...) > max then
			too_many(name, max, level)
		end
		local results = table.pack(pcall(fn, ...))
		if not results[1] then
			error(translated(results[2], name), level)
		end
		return table.unpack(results, 2, results.n)
	end
end

-- Fails, where the function was called from, when the options have a key the function does not read.
local function check_options(name, options, level)
	local ok, err = pcall(native.check_options, name, options)
	if not ok then
		error(translated(err, name), level or 3)
	end
end

-- How many arguments each function of the runner takes.
local ARITY = {
	["fs.cwd"] = 0, ["fs.is_part"] = 1, ["fs.watch"] = 3,
	["path.dirname"] = 1, ["path.basename"] = 1, ["path.extension"] = 1, ["path.absolute"] = 1,
	["env.get"] = 1, ["env.all"] = 0,
	["json.encode"] = 2, ["json.decode"] = 2, ["json.object"] = 0, ["json.lines"] = 2, ["json.keys"] = 1,
	["hash.sha256"] = 1, ["hash.sha512"] = 1, ["hash.hmac"] = 3,
	["base64.encode"] = 2, ["base64.decode"] = 2, ["hex.encode"] = 1, ["hex.decode"] = 1,
	["random.bytes"] = 1, ["random.hex"] = 1, ["random.uuid"] = 0,
	["url.encode"] = 2, ["url.decode"] = 1, ["url.query"] = 1, ["url.parse"] = 1,
	["path.stem"] = 1, ["path.normalize"] = 1, ["path.relative"] = 2, ["path.is_absolute"] = 1,
	["path.expand"] = 1, ["path.match"] = 2,
	["os.uid"] = 0, ["os.gid"] = 0, ["os.user"] = 1, ["os.cores"] = 0, ["os.page_size"] = 0, ["os.clock_ticks"] = 0,
	["io.size"] = 0, ["io.write"] = 1, ["io.ewrite"] = 1,
	["os.home"] = 0, ["os.tmpdir"] = 0, ["os.hostname"] = 0, ["os.username"] = 0,
	["io.is_terminal"] = 1,
	["text.compare"] = 3, ["text.valid"] = 1, ["text.lossy"] = 1, ["text.lower"] = 1, ["text.upper"] = 1,
		["text.trim"] = 1, ["text.lines"] = 1, ["text.width"] = 1, ["text.sort_key"] = 1, ["text.units"] = 3, ["text.index"] = 3,
	["text.wire_size"] = 1, ["text.wire_fit"] = 3, ["text.to_wire"] = 1, ["text.from_wire"] = 1,
	["regex.new"] = 2, ["regex.escape"] = 1,
	["app.list"] = 1, ["app.exists"] = 1, ["time.after"] = 2, ["time.every"] = 2,
	["process.spawn"] = 1, ["close_view"] = 0, ["host"] = 0, ["handoff"] = 1, ["files.detach"] = 1,
	["title"] = 1, ["status"] = 1,
	["files.safe_name"] = 1,
}

local function guard(functions, prefix)
	local wrapped = {}
	for name, value in pairs(functions) do
		local full = prefix .. "." .. name
		wrapped[name] = type(value) == "function" and guarded(value, full, ARITY[full]) or value
	end
	return wrapped
end

-- A handle the runner gives, whose methods are the runner's: the app gets a table of methods that
-- are guarded as the functions are, so that nothing of the interpreter's own errors comes out. (A
-- method of the list takes no argument, or the number its entry says: `{ "find", 2 }`.)
local function handle(raw, name, methods)
	local object = {}
	for _, method in ipairs(methods) do
		-- A method is its name, or its name and how many arguments it takes (none by default).
		local method_name, most = method, 0
		if type(method) == "table" then
			method_name, most = method[1], method[2]
		end
		local full = name .. ":" .. method_name
		-- One frame more between the app and `guarded`: the mistake is told at the app's line.
			local call = guarded(raw[method_name], full, nil, 3)
		object[method_name] = function(_, ...)
			limit(full, most, ...)
			return call(raw, ...)
		end
	end
	return object
end

-- The functions of `fs` that read or change the disk wait: the task that asked is held, and the app goes
-- on. Each has `(path, options)` as it is told in the reference; a job that is given up on (the task
-- was cancelled, or the wait timed out) is left and what it says after is dropped.
local FS_WAITS = {
	read = 2, write = 3, append = 2, create = 2, rename = 3, writable = 1, access = 2, list = 2, stat = 1,
	lstat = 1, exists = 1, same = 2, mkdir = 2, remove = 2, readlink = 1, symlink = 3, link = 3,
	realpath = 1, chmod = 2, touch = 2, temp_dir = 1, temp_file = 1, space = 1, copy = 3, move = 3, walk = 2,
	lock = 1, trash = 1, untrash = 1,
}

-- A function that waits: `start(done, ...)` begins the work and gives its number; the task is held until it
-- is over, and given up on (what it says after is dropped) where the task is cancelled or the wait times out.
local function waiting(full, most, start, level)
	level = level or 2
	return function(...)
		local count = select("#", ...)
		if count > most then
			too_many(full, most, level)
		end
		local args = { ... }
		local id, started, raised = nil, true, nil
		local result, failure = suspend(function(done)
			started, raised = pcall(function()
				id = start(done, table.unpack(args, 1, count))
			end)
			if not started then
				done()
			end
		end, function()
			if id then
				native.work_cancel(id)
			end
		end)
		if not started then
			error(translated(raised, full), level)
		end
		if failure then
			error(translated(failure, full), level)
		end
		return result
	end
end

module.fs = {}
for name, start in pairs(native.fs) do
	local full = "fs." .. name
	local most = FS_WAITS[name]
	if most then
		module.fs[name] = waiting(full, most, start)
	elseif name ~= "open" then
		module.fs[name] = guarded(start, full, ARITY[full])
	end
end

-- fs.open gives a file whose calls wait, one after the other; fs.lock a lock that `:release()` lets go.
do
	local open = guarded(native.fs.open, "fs.open", 3)
	local FILE_CALLS = {
		{ "read", 1 }, { "read_line", 0 }, { "write", 1 }, { "seek", 2 }, { "truncate", 1 }, { "sync", 0 },
		{ "stat", 0 }, { "close", 0 },
	}
	module.fs.open = function(...)
		local raw = open(...)
		waiting("fs.open", 0, function(done)
			return raw:opening(done)
		end)()
		local file = {}
		for _, call in ipairs(FILE_CALLS) do
			local method, most = call[1], call[2]
			local full = "file:" .. method
			local run = waiting(full, most, function(done, ...)
				return raw[method](raw, done, ...)
			end, 3)
			file[method] = function(_, ...)
				return run(...)
			end
		end
		return file
	end
	local lock = module.fs.lock
	module.fs.lock = function(...)
		return handle(lock(...), "lock", { "release" })
	end
end
-- fs.watch gives a table with `:stop()` and `:active()`; the system tells, nothing is polled.
do
	local watch = guarded(native.watch, "fs.watch", 3)
	module.fs.watch = function(...)
		return handle(watch(...), "watch", { "stop", "active" })
	end
end
module.path = guard(native.path, "path")
module.env = guard(native.env, "env")
module.json = guard(native.json, "json")
-- hash.file waits (the file is read off the loop); hash.new gives a digest with `:update` and `:hex`.
module.hash = {}
for name, fn in pairs(native.hash) do
	local full = "hash." .. name
	if name == "file" then
		module.hash.file = waiting(full, 2, fn)
	elseif name == "new" then
		local make = guarded(fn, full, 1)
		module.hash.new = function(...)
			return handle(make(...), "hasher", { { "update", 1 }, "hex" })
		end
	else
		module.hash[name] = guarded(fn, full, ARITY[full])
	end
end
-- image.info and image.thumbnail wait (the file is read and decoded off the loop). pdf.open gives a
-- document: `pages` (the size of each), `:text(page, options)` which waits, and `:close()`.
module.image = {
	info = waiting("image.info", 1, native.image.info),
	thumbnail = waiting("image.thumbnail", 2, native.image.thumbnail),
}
do
	local open = guarded(native.pdf.open, "pdf.open", 1, 3)
	module.pdf = {
		open = function(...)
			local raw = open(...)
			local pages = waiting("pdf.open", 0, function(done)
				return raw:opening(done)
			end, 3)()
			local doc = handle(raw, "doc", { "close" })
			doc.pages = pages
			local text = waiting("doc:text", 2, function(done, ...)
				return raw:text(done, ...)
			end, 3)
			doc.text = function(_, ...)
				return text(...)
			end
			return doc
		end,
	}
end
-- sqlite.open waits (the file is opened off the loop) and gives a database: `run`, `exec` and `close` wait,
-- one after the other in the order they were asked, and `interrupt` ends the statement that is running.
do
	local open = guarded(native.sqlite.open, "sqlite.open", 2, 3)
	module.sqlite = {
		version = native.sqlite.version,
		null = native.sqlite.null,
		blob = guarded(native.sqlite.blob, "sqlite.blob", 1),
		open = function(...)
			local raw = open(...)
			waiting("sqlite.open", 0, function(done)
				return raw:opening(done)
			end, 3)()
			local db = handle(raw, "db", { "interrupt" })
			for method, most in pairs({ run = 3, exec = 1, close = 0 }) do
				local call = waiting("db:" .. method, most, function(done, ...)
					return raw[method](raw, done, ...)
				end, 3)
				db[method] = function(_, ...)
					return call(...)
				end
			end
			return db
		end,
	}
end
-- sys: the readings that are a handful of calls are made at once; the lists that read a great many files
-- (the processes, the disks, the mounts, the sockets) wait. sys.process is quick for who a process is and waits
-- for its detail (the environment and the descriptors have no bound).
do
	local detail = waiting("sys.process", 2, native.sys.process_detail, 3)
	local short = guarded(native.sys.process, "sys.process", 2, 3)
	module.sys = {
		info = guarded(native.sys.info, "sys.info", 0),
		cpu = guarded(native.sys.cpu, "sys.cpu", 0),
		memory = guarded(native.sys.memory, "sys.memory", 0),
		load = guarded(native.sys.load, "sys.load", 0),
		network = guarded(native.sys.network, "sys.network", 0),
		disks = waiting("sys.disks", 0, native.sys.disks),
		volumes = waiting("sys.volumes", 0, native.sys.volumes),
		processes = waiting("sys.processes", 1, native.sys.processes),
		listening = waiting("sys.listening", 1, native.sys.listening),
		process = function(pid, options)
			if type(options) == "table" and options.detail == true then
				return detail(pid, options)
			end
			return short(pid, options)
		end,
	}
end
-- http.request and net.reachable wait: the connection is made, and the body read, off the loop.
module.http = { request = waiting("http.request", 1, native.net.request) }
module.net = { reachable = waiting("net.reachable", 3, native.net.reachable) }
-- ws.connect waits (the connection and the handshake are made off the loop) and gives a socket: `receive` and
-- `close` wait, `send` and `ping` hand a message over at once; `socket.protocol` is what the server chose and
-- `socket.closed` is how the connection ended, once it has.
do
	local connect = guarded(native.ws.connect, "ws.connect", 2, 3)
	module.ws = {
		connect = function(...)
			local raw = connect(...)
			waiting("ws.connect", 0, function(done)
				return raw:opening(done)
			end, 3)()
			local socket = handle(raw, "socket", { { "send", 1 }, "ping" })
			local receive = waiting("socket:receive", 1, function(done, ...)
				return raw:receiving(done, ...)
			end, 3)
			socket.receive = function(_, ...)
				return receive(...)
			end
			local close = waiting("socket:close", 2, function(done, ...)
				return raw:closing(done, ...)
			end, 3)
			socket.close = function(_, ...)
				return close(...)
			end
			return setmetatable(socket, {
				__index = function(_, key)
					if key == "protocol" then
						return raw:protocol()
					elseif key == "closed" then
						return raw:closed_state()
					end
					return nil
				end,
			})
		end,
	}
end
module.base64 = guard(native.base64, "base64")
module.hex = guard(native.hex, "hex")
module.random = guard(native.random, "random")
module.url = guard(native.url, "url")
module.gzip = {
	encode = waiting("gzip.encode", 1, native.gzip.encode),
	decode = waiting("gzip.decode", 2, native.gzip.decode),
}
module.os = guard(native.os, "os")

-- io.read and io.read_line wait for the input (the task is held, and the app goes on with other work); the
-- reading is undone where the task is cancelled, and the terminal shows what is typed again.
module.io = {}
for name, fn in pairs(native.io) do
	if name ~= "want" and name ~= "unwant" then
		module.io[name] = guarded(fn, "io." .. name, ARITY["io." .. name])
	end
end
local function wait_for_input(full, kind, count, prompt, secret)
	local started, raised = true, nil
	local value = suspend(function(done)
		started, raised = pcall(native.io.want, done, kind, count, prompt, secret)
		if not started then
			done()
		end
	end, function()
		native.io.unwant()
	end)
	if not started then
		error(translated(raised, full), 3)
	end
	return value
end
-- io.read([n]) -> up to n bytes (what has come, at least one byte) or nil at the end of the input.
module.io.read = function(count, ...)
	limit("io.read", 1, ...)
	return wait_for_input("io.read", "bytes", count)
end
-- io.read_line([prompt[, { secret = false }]]) -> the line without its end, or nil at the end of the input.
module.io.read_line = function(prompt, options, ...)
	limit("io.read_line", 2, ...)
	local secret = false
	if options ~= nil then
		if type(options) ~= "table" then
			error("io.read_line: the second argument is a table of options", 2)
		end
		check_options("io.read_line", options, 3)
		secret = options.secret == true
	end
	return wait_for_input("io.read_line", "line", nil, prompt, secret)
end

-- io.read_stdin gives a reading with `:stop()`, `:active()` and `:wait()`; `wait` suspends until the input
-- has ended or the reading was stopped.
do
	local start = guarded(native.read_stdin)
	module.io.read_stdin = function(on_data, on_end, ...)
		limit("io.read_stdin", 2, ...)
		if type(on_data) ~= "function" then
			error("io.read_stdin takes a function that is given each piece of the input", 2)
		end
		local over, waiting = false, {}
		local function ended()
			over = true
			local list = waiting
			waiting = {}
			for _, done in ipairs(list) do
				done()
			end
		end
		local reading = start(on_data, function()
			if on_end then
				on_end()
			end
			ended()
		end)
		return {
			stop = function()
				local was = reading:stop()
				ended()
				return was
			end,
			active = function()
				return reading:active()
			end,
			wait = function()
				if over then
					return
				end
				local mine
				suspend(function(done)
					mine = done
					waiting[#waiting + 1] = done
				end, function()
					for index, done in ipairs(waiting) do
						if done == mine then
							table.remove(waiting, index)
							break
						end
					end
				end)
			end,
		}
	end
end
module.text = guard(native.text, "text")
module.regex = guard(native.regex, "regex")
do
	local new = module.regex.new
	module.regex.new = function(...)
		return handle(new(...), "pattern", {
			{ "find", 2 }, { "match", 2 }, { "matches", 2 }, { "lines", 2 }, { "replace", 3 }, { "split", 2 },
		})
	end
end
module.args = native.args

-- args.parse{ usage =, options = { name = { short =, takes = "flag" | "value", help = } }, commands = { name = spec } }
-- reads the arguments of the app by the spec: `--name`, `--name=value`, `--name value`, `-n`, `-nvalue`, several
-- short flags together (`-ab`), `--` to end the options. The first word that is a command of the spec chooses
-- it, and the words after it are read by its spec as well as the spec before (an option of the one before may
-- come after the command). A line that is wrong tells why and the usage on the standard error and ends the
-- app with the status 2; `-h` and `--help` print the usage and end it with 0, unless the spec has an option of
-- that name.
do
	local function usage_of(chain, specs)
		local spec = specs[#specs]
		if type(spec.usage) == "string" then
			return spec.usage
		end
		local lines = { "Usage: " .. module.name .. (#chain > 0 and (" " .. table.concat(chain, " ")) or "")
			.. (spec.commands and " <command>" or "") .. " [options] [arguments]", "" }
		if spec.commands then
			lines[#lines + 1] = "Commands:"
			local names = {}
			for name in pairs(spec.commands) do
				names[#names + 1] = name
			end
			table.sort(names)
			for _, name in ipairs(names) do
				local help = spec.commands[name].help
				lines[#lines + 1] = "  " .. name .. (help and ("  " .. help) or "")
			end
			lines[#lines + 1] = ""
		end
		local names = {}
		for _, one in ipairs(specs) do
			for name in pairs(one.options or {}) do
				names[#names + 1] = name
			end
		end
		table.sort(names)
		if #names > 0 then
			lines[#lines + 1] = "Options:"
			for _, name in ipairs(names) do
				local def
				for _, one in ipairs(specs) do
					def = def or (one.options or {})[name]
				end
				local left = "  " .. (def.short and ("-" .. def.short .. ", ") or "    ") .. "--" .. name
					.. (def.takes == "value" and " <value>" or "")
				lines[#lines + 1] = left .. (def.help and ("  " .. def.help) or "")
			end
		end
		return table.concat(lines, "\n")
	end

	module.args.parse = function(spec, ...)
		limit("args.parse", 1, ...)
		if type(spec) ~= "table" then
			error("args.parse takes a table: { options =, commands =, usage = }", 2)
		end
		local line = { table.unpack(native.args) }
		local specs, chain = { spec }, {}
		local options, positionals = {}, {}
		local function find(name, long)
			for index = #specs, 1, -1 do
				for key, def in pairs(specs[index].options or {}) do
					if (long and key == name) or (not long and def.short == name) then
						return key, def
					end
				end
			end
		end
		local function fail(message)
			module.io.ewrite(module.name .. ": " .. message .. "\n\n" .. usage_of(chain, specs) .. "\n")
			module.exit(2)
		end
		local function help()
			module.io.write(usage_of(chain, specs) .. "\n")
			module.exit(0)
		end
		local at, bare = 1, false
		while at <= #line do
			local word = line[at]
			at += 1
			if bare or word == "-" or string.sub(word, 1, 1) ~= "-" then
				local current = specs[#specs]
				if not bare and current.commands and #positionals == 0 then
					local chosen = current.commands[word]
					if chosen == nil then
						fail("unknown command " .. word)
					end
					specs[#specs + 1] = chosen
					chain[#chain + 1] = word
				else
					positionals[#positionals + 1] = word
				end
			elseif word == "--" then
				bare = true
			elseif string.sub(word, 1, 2) == "--" then
				local name, value = string.match(word, "^%-%-([^=]+)=(.*)$")
				name = name or string.sub(word, 3)
				local key, def = find(name, true)
				if def == nil then
					if name == "help" then
						help()
					end
					fail("unknown option --" .. name)
				end
				if def.takes == "value" then
					if value == nil then
						value = line[at]
						at += 1
					end
					if value == nil then
						fail("--" .. name .. " needs a value")
					end
					options[key] = value
				else
					if value ~= nil then
						fail("--" .. name .. " takes no value")
					end
					options[key] = true
				end
			else
				local letters, index = string.sub(word, 2), 1
				while index <= #letters do
					local letter = string.sub(letters, index, index)
					local key, def = find(letter, false)
					if def == nil then
						if letter == "h" then
							help()
						end
						fail("unknown option -" .. letter)
					end
					if def.takes == "value" then
						local value = string.sub(letters, index + 1)
						if value == "" then
							value = line[at]
							at += 1
						end
						if value == nil then
							fail("-" .. letter .. " needs a value")
						end
						options[key] = value
						break
					end
					options[key] = true
					index += 1
				end
			end
		end
		return {
			options = options,
			positionals = positionals,
			command = #chain > 0 and table.concat(chain, " ") or nil,
		}
	end
end
module.name = native.name

-- app.read gives a file the app came with, by its path in the packed app.
local read_packed = guarded(native.app_read, "app.read")
module.app = {
	read = function(path, ...)
		limit("app.read", 1, ...)
		local source = read_packed(path)
		if source == nil then
			error(failure_of("not-found", "app.read: " .. tostring(path) .. ": not in the app", { path = path }), 2)
		end
		return source
	end,
	exists = guarded(native.app_has, "app.exists", 1),
	list = guarded(native.app_list, "app.list", 1),
	-- The release the app was made for, nil where it was not made for one.
	version = native.app_version(),
	command = guarded(native.app_command, "app.command", 0),
	-- Where the app keeps what it keeps for the person; the folder is made where `make` says so.
	dir = function(kind, options, ...)
		limit("app.dir", 2, ...)
		local make = false
		if options ~= nil then
			if type(options) ~= "table" then
				error("app.dir: the second argument is a table of options", 2)
			end
			check_options("app.dir", options, 3)
			make = options.make == true
		end
		local path = guarded(native.app_dir, "app.dir", 1)(kind)
		if path ~= nil and make then
			module.fs.mkdir(path, { parents = true, mode = tonumber("700", 8) })
		end
		return path
	end,
}

module.time = {
	now = native.now,
	monotonic = native.monotonic,
	after = function(...)
		local timer = guarded(native.after, "time.after", 2)(...)
		return handle(timer, "timer", { "cancel", "stop", "active", { "reset", 1 } })
	end,
	every = function(...)
		local timer = guarded(native.every, "time.every", 2)(...)
		return handle(timer, "timer", { "cancel", "stop", "active", { "reset", 1 } })
	end,
	parse = guarded(native.parse, "time.parse", 1),
	iso = guarded(native.iso, "time.iso", 2),
	offset = guarded(native.offset, "time.offset", 1),
	-- Waits, and the app goes on with other things meanwhile.
	sleep = function(seconds, ...)
		limit("time.sleep", 1, ...)
		local timer
		suspend(function(done)
			timer = guarded(native.after, "time.sleep")(seconds, done)
		end, function()
			timer:cancel()
		end)
	end,
}

local spawn_raw = guarded(native.spawn, "process.spawn", 1)

-- A program the app starts. What it adds to the native: `timeout` (the program and what it started are
-- ended by force when it is up), `child:wait`, and the calls that wait (`write`, `close`, `read`). Where the
-- output is a pipe it is given to a handler that holds each piece until `child:read` has taken it, so that
-- a program that says more than the app reads waits to say it.
local function spawn(options, ...)
	limit("process.spawn", 1, ...)
	if type(options) ~= "table" then
		error("process.spawn takes a table: { argv = {...}, ... }", 2)
	end
	local timeout = options.timeout
	if timeout ~= nil and (type(timeout) ~= "number" or timeout ~= timeout or timeout < 0) then
		error("process.spawn: `timeout` is a number of seconds, not less than 0", 2)
	end
	local spec = {}
	for key, value in pairs(options) do
		if key ~= "timeout" then
			spec[key] = value
		end
	end
	local state = { exited = false, timed_out = false, waiting = {} }
	local pipe = nil
	if spec.stdout == "pipe" then
		pipe = {}
		spec.on_stdout = function(piece)
			pipe.buffer = piece
			local waiting_reader = pipe.waiting
			pipe.waiting = nil
			if waiting_reader then
				waiting_reader()
			end
			-- Held until the reader has taken it all (it may have, already, if it ran at once).
			if pipe.buffer ~= nil then
				suspend(function(done)
					pipe.release = done
				end)
			end
		end
	end
	local user_exit = spec.on_exit
	local timer = nil
	spec.on_exit = function(code, signal, overflowed)
		state.exited = true
		state.code, state.signal = code, signal
		if timer then
			timer:cancel()
		end
		if pipe and pipe.waiting then
			local waiting_reader = pipe.waiting
			pipe.waiting = nil
			waiting_reader()
		end
		local waiters = state.waiting
		state.waiting = {}
		for _, waiter in ipairs(waiters) do
			waiter()
		end
		if user_exit then
			user_exit(code, signal, overflowed, state.timed_out)
		end
	end
	local child = spawn_raw(spec)
	if timeout then
		timer = guarded(native.after, "process.spawn")(timeout, function()
			state.timed_out = true
			child:kill("KILL")
		end)
	end
	local object = handle(child, "child", { { "kill", 1 }, "alive" })
	object.pid = child.pid
	local function calls(name, most, start)
		local call = waiting("child:" .. name, most, start, 3)
		object[name] = function(_, ...)
			return call(...)
		end
	end
	calls("write", 1, function(done, data)
		return child:write(done, data)
	end)
	calls("close", 0, function(done)
		return child:close(done)
	end)
	object.wait = function(_, ...)
		limit("child:wait", 0, ...)
		while not state.exited do
			suspend(function(done)
				state.waiting[#state.waiting + 1] = done
			end)
		end
		return { code = state.code, signal = state.signal }
	end
	object.read = function(_, n, ...)
		limit("child:read", 1, ...)
		if not pipe then
			error('child:read: the program was not started with `stdout = "pipe"`', 2)
		end
		if n ~= nil and (type(n) ~= "number" or n ~= n or n < 1) then
			error("child:read: the argument is a number of bytes, 1 or more", 2)
		end
		while true do
			local piece = pipe.buffer
			if piece then
				if n and #piece > n then
					pipe.buffer = string.sub(piece, n + 1)
					return string.sub(piece, 1, n)
				end
				pipe.buffer = nil
				local release = pipe.release
				pipe.release = nil
				if release then
					release()
				end
				return piece
			end
			if state.exited then
				return nil
			end
			suspend(function(done)
				pipe.waiting = done
			end)
		end
	end
	return object
end

-- The text of what a program said: made valid, and with one final line end taken off (what `echo` adds);
-- with `raw` it is exactly what was written.
local function said(parts, raw)
	local whole = table.concat(parts)
	if raw then
		return whole
	end
	whole = (module.text.lossy(whole))
	if string.sub(whole, -2) == "\r\n" then
		return string.sub(whole, 1, -3)
	end
	if string.sub(whole, -1) == "\n" then
		return string.sub(whole, 1, -2)
	end
	return whole
end

module.process = {
	spawn = spawn,
	-- run waits for the program (not for what it left running): it is `spawn`ed with its output gathered
	-- whole, and `timeout` ends it (and what it started) with KILL.
	run = function(options, ...)
		limit("process.run", 1, ...)
		if type(options) ~= "table" then
			error("process.run takes a table: { argv = {...} } or the argv itself", 2)
		end
		check_options("process.run", options)
		local spec = {}
		for key, value in pairs(options) do
			if type(key) == "string" then
				spec[key] = value
			end
		end
		if spec.argv == nil then
			spec.argv = options
		end
		if spec.stdout == "pipe" or spec.stderr == "pipe" then
			error("process.run waits for the program to end: its output is read by `process.spawn` with `stdout = \"pipe\"`", 2)
		end
		local out, err = {}, {}
		-- The output is gathered in pieces as it comes; the handlers of the app are given lines.
		local function gather(into, forward)
			local rest = ""
			local function handler(piece)
				into[#into + 1] = piece
				if not forward then
					return
				end
				if options.raw then
					forward(piece)
					return
				end
				rest = rest .. piece
				local from = 1
				while true do
					local at = string.find(rest, "\n", from, true)
					if not at then
						break
					end
					forward(string.sub(rest, from, at - 1))
					from = at + 1
				end
				rest = string.sub(rest, from)
			end
			local function flush()
				if forward and not options.raw and rest ~= "" then
					local last = rest
					rest = ""
					forward(last)
				end
			end
			return handler, flush
		end
		local flush_out, flush_err = function() end, function() end
		if spec.stdout == nil or spec.stdout == "lines" or spec.stdout == "raw" then
			spec.stdout = "raw"
			spec.on_stdout, flush_out = gather(out, options.on_stdout)
		end
		if spec.stderr == nil or spec.stderr == "lines" or spec.stderr == "raw" then
			spec.stderr = "raw"
			spec.on_stderr, flush_err = gather(err, options.on_stderr)
		end
		local child, overflowed, timed_out = nil, false, false
		local code, signal = suspend(function(done)
			spec.on_exit = function(code, signal, over, timed)
				overflowed = over == true
				timed_out = timed == true
				flush_out()
				flush_err()
				if options.on_exit then
					options.on_exit(code, signal)
				end
				done(code, signal)
			end
			local started, made = pcall(spawn, spec)
			if not started then
				error(made, 0)
			end
			child = made
		end, function(settled)
			-- Cancelled: the program is asked to end, and made to a moment later.
			if child then
				child:kill("TERM")
				local kill = native.after(0.4, function()
					child:kill("KILL")
				end)
				settled()
				kill:cancel()
			end
		end)
		return {
			code = code,
			signal = signal,
			timed_out = timed_out,
			overflowed = overflowed,
			ok = code == 0 and not overflowed,
			stdout = said(out, options.raw),
			stderr = said(err, options.raw),
		}
	end,
	which = guarded(native.process.which, "process.which", 1),
	-- The words of a command line for a shell, each quoted if it needs it.
	quote = function(argv, ...)
		limit("process.quote", 1, ...)
		if type(argv) ~= "table" then
			error("process.quote takes a list of strings", 2)
		end
		local words = {}
		for index, word in ipairs(argv) do
			if type(word) ~= "string" then
				error("process.quote: item " .. index .. " is not a string", 2)
			end
			if word ~= "" and string.find(word, "^[%w_@%%+=:,./-]+$") then
				words[#words + 1] = word
			else
				words[#words + 1] = "'" .. (string.gsub(word, "'", "'\\''")) .. "'"
			end
		end
		return table.concat(words, " ")
	end,
	pid = native.process.pid,
	exe = native.process.exe,
	signal = function(pid, signal, options, ...)
		limit("process.signal", 3, ...)
		if options ~= nil then
			if type(options) ~= "table" then
				error("process.signal: the third argument is a table: { started = seconds }", 2)
			end
			check_options("process.signal", options)
		end
		return guarded(native.process.signal, "process.signal")(pid, signal, options and options.started)
	end,
	priority = guarded(native.process.priority, "process.priority", 2),
	-- A function that is called when the app is sent the signal ("term", "hup" or "int"): the first one is the
	-- app's to answer, a second of the same kind ends the app at once.
	on_signal = function(name, fn, ...)
		limit("process.on_signal", 2, ...)
		if type(fn) ~= "function" then
			error("process.on_signal: the second argument is the function to call", 2)
		end
		local id = guarded(native.process.on_signal, "process.on_signal")(name, fn)
		return handle({
			stop = function()
				return native.process.signal_off(id)
			end,
			active = function()
				return native.process.signal_on(id)
			end,
		}, "signal", { "stop", "active" })
	end,
}

-- What `serve` makes of its `calls` and `topics` (set below, with the parts written in Lua).
local prepare_serve

-- serve shows the view and waits until it is over. Where the page cannot be drawn in the terminal the app was
-- started in, `fallback(outcome)` runs once the terminal is the shell's again.
function module.serve(options, ...)
	limit("serve", 1, ...)
	if type(options) ~= "table" then
		error("serve takes a table: { calls = {...}, topics = {...} }", 2)
	end
	options = prepare_serve(options)
	-- What is wrong with the options is told where `serve` was called, not where it waits.
	local started, raised = true, nil
	local outcome, failure = suspend(function(done)
		started, raised = pcall(native.serve, options, done)
		if not started then
			done()
		end
	end, function(settled)
		-- Cancelled: the view is closed, and what it says is waited for.
		native.close_view()
		settled()
	end)
	if not started then
		error(translated(raised, "serve"), 2)
	end
	if failure then
		error("serve: " .. tostring(failure), 2)
	end
	-- What the person must read, now that the terminal is theirs again.
	local failed = outcome.ended == "error" or outcome.reason == "failed" or outcome.reason == "refused"
	if failed and outcome.message then
		native.eprint(string.format("%s: the view ended: %s%s", module.name, outcome.code and (outcome.code .. ": ") or "", outcome.message))
	end
	if not outcome.shown and outcome.reason ~= "interrupted" and options.fallback then
		options.fallback(outcome)
	end
	return outcome
end

-- close_view ends the view from the app's side; `serve` then returns. Asked in a call of the view it
-- is done once the call's answer has gone, so that the answer reaches the page.
do
	local close = guarded(native.close_view, "close_view", 0)
	module.close_view = function(...)
		limit("close_view", 0, ...)
		local state = states[coroutine.running()]
		if state and state.after then
			state.after[#state.after + 1] = native.close_view
			return native.serving()
		end
		return close()
	end
end

-- host is the terminal the app runs in, as it named itself in the handshake; nil where it named none.
module.host = guarded(native.host, "host", 0)

-- title and status are what the app says of itself to the terminal: the name of what its view shows
-- and what it is doing. Said before `serve`, they are written when a view is shown.
module.title = guarded(native.title, "title", 1)
module.status = guarded(native.status, "status", 1)

-- handoff gives the terminal to a program and takes it back when it ends.
-- It waits, in the task that asked, without holding the loop.
function module.handoff(spec, ...)
	limit("handoff", 1, ...)
	local started, raised = true, nil
	local result, failure = suspend(function(done)
		started, raised = pcall(native.handoff, spec, done)
		if not started then
			done()
		end
	end)
	if not started then
		error(translated(raised, "handoff"), 2)
	end
	if failure then
		error(translated(failure, "handoff"), 2)
	end
	return result
end

-- ---- files beside the view's bundle ------------------------------------------------------------

-- Waits for a file being moved with the view, and the app goes on with other things meanwhile; a
-- failure is raised as `{ code =, message = }`, which a call of the view answers the view with.
local function moved(name, start, release)
	local started, raised = true, nil
	local result, failure = suspend(function(done)
		started, raised = pcall(start, done)
		if not started then
			done()
		end
	end, release)
	if not started then
		error(translated(raised, name), 3)
	end
	if failure then
		error(failure_of(failure.code, failure.message), 0)
	end
	return result
end

-- files: what a view of `lua` (a terminal that has files beside the bundle) moves with its app. Each
-- waits, and fails as `{ code =, message = }`: the terminal's code, `ended` when the view ended first,
-- `io` when a file of this machine could not be read or written.
module.files = {
	attach = function(path, ...)
		limit("files.attach", 1, ...)
		return moved("files.attach", function(done)
			native.file_attach("path", path, done)
		end)
	end,
	attach_data = function(bytes, ...)
		limit("files.attach_data", 1, ...)
		return moved("files.attach_data", function(done)
			native.file_attach("data", bytes, done)
		end)
	end,
	detach = guarded(native.file_detach, "files.detach", 1),
	receive = function(handle, to, options, ...)
		limit("files.receive", 3, ...)
		if options ~= nil then
			check_options("files.receive", options)
		end
		-- Cancelling gives the file up at the next piece, as a `progress` answering `false` does.
		local told, given_up = options and options.progress, false
		local function progress(bytes)
			if given_up then
				return false
			end
			if told then
				return told(bytes)
			end
		end
		return moved("files.receive", function(done)
			native.file_receive(handle, to, progress, options and options.path, options and options.size, options and options.replace, done)
		end, function(settled)
			given_up = true
			settled()
		end)
	end,
	-- Receives the folder the person gave (a `handle` of a `files` event entry that is a folder,
	-- a handle the entry has where the terminal reads folders) into `to`, which it is given the name of when it is whole.
	receive_folder = function(handle, to, options, ...)
		limit("files.receive_folder", 3, ...)
		if options ~= nil then
			check_options("files.receive_folder", options)
		end
		-- Cancelling gives the folder up at the next entry, as a `progress` answering `false` does.
		local told, given_up = options and options.progress, false
		local function progress(far)
			if given_up then
				return false
			end
			if told then
				return told(far)
			end
		end
		return moved("files.receive_folder", function(done)
			native.file_receive_folder(handle, to, progress, options and options.path, done)
		end, function(settled)
			given_up = true
			settled()
		end)
	end,
	-- Lets go of a handle of a file or a folder the person gave, and of what was opened of it.
	forget = guarded(native.file_forget, "files.forget", 1),
	send = function(handle, from, options, ...)
		limit("files.send", 3, ...)
		if options ~= nil then
			check_options("files.send", options)
		end
		return moved("files.send", function(done)
			native.file_send(handle, from, options and options.progress, done)
		end)
	end,
	send_folder = function(handle, from, options, ...)
		limit("files.send_folder", 3, ...)
		if options ~= nil then
			check_options("files.send_folder", options)
		end
		-- Cancelling gives the folder up at the next entry, as a `progress` answering `false` does.
		local told, given_up = options and options.progress, false
		local function progress(bytes)
			if given_up then
				return false
			end
			if told then
				return told(bytes)
			end
		end
		return moved("files.send_folder", function(done)
			native.file_send_folder(handle, from, progress, done)
		end, function(settled)
			given_up = true
			settled()
		end)
	end,
	-- Says where, on this machine, the file or folder of a handle the terminal asked a path of is:
	-- the path is `path`, which must be one of this machine's (absolute, not the app's directory).
	lend = function(handle, path, ...)
		limit("files.lend", 2, ...)
		return moved("files.lend", function(done)
			native.file_lend(handle, path, done)
		end)
	end,
	-- Whether the path is what the program whose `here` token this is lent (`mark`): that program
	-- reads its pipe on this machine, by this account, and what is at the path is what it was.
	is_lent = guarded(native.file_is_lent, "files.is_lent", 3),
	send_data = function(handle, bytes, ...)
		limit("files.send_data", 2, ...)
		return moved("files.send_data", function(done)
			native.file_send_data(handle, bytes, done)
		end)
	end,
	safe_name = guarded(native.file_safe_name, "files.safe_name", 1),
}

-- Ends the app, with this status (0 unless told), once what is pending has been ended.
function module.exit(code, ...)
	limit("exit", 1, ...)
	if code ~= nil and (type(code) ~= "number" or code % 1 ~= 0 or code < 0 or code > 255) then
		error(failure_of("invalid", "exit: the status is a whole number from 0 to 255"), 2)
	end
	native.set_status(code or 0)
	end_app(native.finish)
	-- Nothing after this runs: this task waits, and is cancelled with the others.
	suspend(function() end)
end

-- ---- the parts written in Lua ---------------------------------------------------------------

-- What they are given of the runner.
local internal = {
	native = native,
	suspend = suspend,
	shield = shield,
	cancel = cancel,
	spawn = task,
	cancelled = function()
		local state = states[coroutine.running()]
		return state ~= nil and state.cancelled
	end,
	state = function()
		return states[coroutine.running()]
	end,
	guarded = guarded,
	failure = failure_of,
	limit = limit,
	check_options = check_options,
	sleep = module.time.sleep,
}

module.task = native.load(native.embedded.task, "task.lua")(internal)
internal.task = module.task
internal.null = module.json.null
internal.regex_new = module.regex.new
internal.handle = handle
internal.translated = translated
module.schema, internal.normalize, internal.verify = native.load(native.embedded.schema, "schema.lua")(internal)
prepare_serve = native.load(native.embedded.calls, "calls.lua")(internal)

-- worker.start loads the app's module in `count` interpreters, each on a thread of its own, and waits until
-- they have loaded it; the worker's `call` waits for the answer, and `stop` ends the threads.
do
	local start = guarded(native.worker.start, "worker.start", 2, 3)
	module.worker = {
		start = function(...)
			local raw = start(...)
			waiting("worker.start", 0, function(done)
				return raw:opening(done)
			end, 3)()
			local worker = handle(raw, "worker", { "stop" })
			local call = waiting("worker:call", 3, function(done, name, params, options)
				local progress = nil
				if options ~= nil then
					if type(options) ~= "table" then
						error("worker:call: the third argument is a table of options", 0)
					end
					native.check_options("worker.call", options)
					progress = options.progress
				end
				return raw:calling(done, name, params, progress)
			end, 3)
			worker.call = function(_, ...)
				return call(...)
			end
			return worker
		end,
	}
end

-- A worker has the library but for what only the app has: its view, its files, the terminal it is in, its
-- signals and its standard input.
if native.in_worker then
	module.serve, module.files, module.handoff, module.close_view, module.host = nil, nil, nil, nil, nil
	module.title, module.status = nil, nil
	module.io.read, module.io.read_line, module.io.read_stdin = nil, nil, nil
	-- A signal comes to the app: the one place that is told of it.
	module.process.on_signal = nil
	native.in_worker.install(native.load(native.embedded.worker, "worker.lua")(internal))
end

-- ---- the start ----------------------------------------------------------------------------

-- Runs the app's script.
-- The module and its tables are frozen: a test replaces a part of the machine through the test
-- runner, and not by writing into the library.
for _, part in pairs(module) do
	if type(part) == "table" then
		table.freeze(part)
	end
end
table.freeze(module)

return function(main)
	task(main, {
		done = function()
			end_app(native.finish)
		end,
		fail = function(err)
			if ending then
				-- It was cancelled with the others: the app is over already, and ends as it said.
				return
			end
			if type(err) == "table" then
				err = tostring(err.code) .. (err.message and (": " .. tostring(err.message)) or "")
			end
			native.fail(tostring(err))
			end_app(native.finish)
		end,
	})
end
