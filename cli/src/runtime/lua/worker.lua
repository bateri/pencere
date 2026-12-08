-- The part of a worker that is written in Lua: the interpreter of a worker loads the app's module, and each
-- call that is handed to it runs here as a task of its own, so that while one waits the others run.
--
-- Called by the prelude of a worker with what it has of the runner. Gives `main` (the task the worker's loop
-- starts with), `call` (what a call runs as) and `cancel` (what a call that is given up is ended with).
local internal = ...
local native = internal.native
local hooks = native.in_worker

-- What the app's module gave, a table of functions by name.
local exports = nil

-- Where each call that is running is, by its number: the state of its task.
local running = {}

-- A failure as the fields that cross to the app: its code and its words, and what it has more.
local function fields_of(err)
	err = internal.translated(err)
	if type(err) == "table" then
		return {
			code = err.code,
			message = err.message,
			path = err.path,
			errno = err.errno,
			at = err.at,
			kind = err.kind,
		}
	end
	return { code = "internal", message = tostring(err) }
end

local function main()
	local ok, loaded = pcall(require, hooks.module())
	if not ok then
		local failure = fields_of(loaded)
		-- `require` says in words that the app has no such module.
		if failure.code == "internal" and string.find(failure.message, "no module ", 1, true) then
			failure.code = "not-found"
		end
		hooks.ready(false, failure)
		internal.suspend(function() end)
		return
	end
	if type(loaded) ~= "table" then
		hooks.ready(false, {
			code = "invalid",
			message = "worker: the module `" .. hooks.module() .. "` gives " .. type(loaded) .. ", and not a table of functions",
		})
		internal.suspend(function() end)
		return
	end
	exports = loaded
	hooks.ready(true)
	-- It is there until the loop that runs it is ended from outside.
	internal.suspend(function() end)
end

-- Runs one call, as a task, and tells how it ended. A call that was given up on is raised `cancelled`, at the
-- wait it is in or, where it computes, by the interpreter's own hook.
local function call(id, name, params, job)
	local state = internal.state()
	local outer, err = pcall(function()
		running[id] = state
		hooks.enter(id, state)
		local ok, result = pcall(function()
			local fn = exports[name]
			if type(fn) ~= "function" then
				error(internal.failure("not-found", "worker: the module has no function `" .. tostring(name) .. "`"), 0)
			end
			return fn(params, job)
		end)
		-- The function is over, whatever it did with the end asked of it: what is done now is the worker's, and the
		-- hook of the interpreter, which raises in a call that goes on, does not cut it. (Shielded before any call.)
		state.shield = state.shield + 1
		running[id] = nil
		hooks.leave(id)
		if ok then
			hooks.finish(id, true, result)
		else
			hooks.finish(id, false, fields_of(result))
		end
	end)
	if not outer then
		state.shield = state.shield + 1
		running[id] = nil
		hooks.finish(id, false, fields_of(err))
	end
end

local function cancel(id)
	local state = running[id]
	if state then
		internal.cancel(state)
	end
end

return { main = main, call = call, cancel = cancel }
