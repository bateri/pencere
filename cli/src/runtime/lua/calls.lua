-- What `serve` does with `calls` and `topics` before the runner has them: an entry is a function, or
-- a table that says more (`params` a schema checked before the handler runs, `cancel`, `lane`), and
-- what the handler is given of the call or the subscription is a table of methods that are guarded
-- as the library's are.
--
-- The chunk is given what the prelude has of the runner (`internal`) and returns `prepare`.

local internal = ...
local task, suspend, limit, check_options = internal.task, internal.suspend, internal.limit, internal.check_options
local handle, translated, normalize, verify = internal.handle, internal.translated, internal.normalize, internal.verify

-- The level of the app's call of `serve`, from `entry_of`.
local APP = 4

local function entry_of(kind, name, entry)
	if type(entry) == "function" then
		return { run = entry }
	end
	local where = "serve: " .. kind .. "." .. tostring(name)
	if type(entry) ~= "table" or type(entry.run) ~= "function" then
		error(where .. " is a function, or a table with `run`, a function", APP)
	end
	check_options(kind == "calls" and "serve.call" or "serve.topic", entry, APP + 1)
	if entry.cancel ~= nil and type(entry.cancel) ~= "boolean" then
		error(where .. ": cancel is true or false", APP)
	end
	if entry.lane ~= nil and type(entry.lane) ~= "string" then
		error(where .. ": lane is a name", APP)
	end
	if entry.params ~= nil then
		entry = setmetatable({ checked = normalize(entry.params, where .. ": params") }, { __index = entry })
	end
	return entry
end

-- A handle the runner gives, with the fields it reads from the raw one when they are asked for.
local function with_fields(object, raw, fields)
	return setmetatable(object, {
		__index = function(_, key)
			if fields[key] then
				return raw[key]
			end
			return nil
		end,
	})
end

-- What a handler is given of a call: its method, whether the view gave it up, how far it has got,
-- and what to do when the view does.
local function call_object(raw)
	local object = handle(raw, "call", { { "progress", 3 }, { "on_cancel", 1 } })
	return with_fields(object, raw, { method = true, cancelled = true })
end

-- What a topic's handler is given of the subscription: it can be pushed to, without holding the app
-- while the terminal catches up, and ended.
local function subscription_object(raw)
	local object = handle(raw, "subscription", { { "on_end", 1 } })
	-- What is waiting to go (`latest`), and whether something is on its way.
	local waiting, has_waiting, on_its_way = nil, false, false
	local push = internal.guarded(raw.push, "subscription:push")

	local function pump()
		on_its_way = true
		local value = waiting
		waiting, has_waiting = nil, false
		local ok, err = pcall(push, raw, value, function()
			if has_waiting and not raw.cancelled then
				pump()
			else
				on_its_way = false
			end
		end)
		if not ok then
			-- It was not begun (a value too large for a message): nothing is on its way, and the pushes after it go.
			on_its_way = false
			error(err, 0)
		end
	end

	object.push = function(_, value, options, ...)
		limit("subscription:push", 2, value, options, ...)
		if options ~= nil then
			if type(options) ~= "table" then
				error("subscription:push takes a table of options: { latest = true }", 2)
			end
			check_options("subscription.push", options)
		end
		if raw.cancelled then
			return false
		end
		if options and options.latest then
			-- Does not wait: replaces what is still waiting to go.
			waiting, has_waiting = value, true
			if not on_its_way then
				local ok, err = pcall(pump)
				if not ok then
					on_its_way, has_waiting = false, false
					error(translated(err, "subscription:push"), 2)
				end
			end
			return true
		end
		local sent, failure = suspend(function(done)
			local ok, err = pcall(push, raw, value, done)
			if not ok then
				done(nil, err)
			end
		end)
		if failure then
			error(translated(failure, "subscription:push"), 2)
		end
		return sent == true
	end

	local close = internal.guarded(raw.close, "subscription:close")
	object.close = function(_, failure, ...)
		limit("subscription:close", 1, failure, ...)
		if failure ~= nil and (type(failure) ~= "table" or type(failure.code) ~= "string") then
			error("subscription:close takes a failure, `{ code =, message = }`, or nothing", 2)
		end
		close(raw, failure and failure.code or "ended", failure and failure.message)
	end
	return with_fields(object, raw, { topic = true, cancelled = true })
end

local function prepare(options)
	if type(options.calls) ~= "table" and type(options.topics) ~= "table" then
		return options
	end
	local prepared = {}
	for key, value in pairs(options) do
		prepared[key] = value
	end
	-- Calls of one lane run one after another, in the order the view made them.
	local lanes = {}
	if type(options.calls) == "table" then
		prepared.calls = {}
		for name, entry in pairs(options.calls) do
			entry = entry_of("calls", name, entry)
			prepared.calls[name] = function(params, raw, with_nulls)
				local call = call_object(raw)
				-- What the handler asks to be done after the answer has gone.
				internal.state().after = {}
				if entry.cancel then
					-- The view giving the call up is the handler's task being cancelled.
					local state = internal.state()
					raw:on_cancel(function()
						internal.cancel(state)
					end)
				end
				local function run()
					if entry.checked then
						params = verify(entry.checked, with_nulls())
					end
					return entry.run(params, call)
				end
				if entry.lane then
					local lane = lanes[entry.lane]
					if not lane then
						lane = task.queue()
						lanes[entry.lane] = lane
					end
					return lane:run(run)
				end
				return run()
			end
		end
	end
	if type(options.topics) == "table" then
		prepared.topics = {}
		for name, entry in pairs(options.topics) do
			entry = entry_of("topics", name, entry)
			prepared.topics[name] = function(params, raw, with_nulls)
				local subscription = subscription_object(raw)
				-- The handler is a task, and the subscription ending cancels it.
				local state = internal.state()
				raw:on_end(function()
					internal.cancel(state)
				end)
				if entry.checked then
					params = verify(entry.checked, with_nulls())
				end
				return entry.run(params, subscription)
			end
		end
	end
	return prepared
end

return prepare
