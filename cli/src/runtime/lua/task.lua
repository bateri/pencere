-- Tasks: `pencere.task`. Everything an app runs is a task (a coroutine), and a task that waits is
-- suspended while the loop goes on; this is what lets an app start more of them, wait for them,
-- end them, and keep an end from cutting what must be finished.
--
-- The chunk is given what the prelude has of the runner (`internal`) and returns the module.
--
-- A task is cancelled by `t:cancel()`: `{ code = "cancelled" }` is raised at the wait it is in, and
-- at every wait after, until it ends (so a `pcall` that tolerates a failure cannot swallow it).
-- What it waited for is let go of with it. `task.shield` runs what must not be cut.

local internal = ...
local native, suspend, shield = internal.native, internal.suspend, internal.shield
local failure, limit = internal.failure, internal.limit
local check_options = internal.check_options

local task = {}

-- What is known of each task made by `task.spawn`: how it ended, and who is told when it does.
local info = setmetatable({}, { __mode = "k" })

local function is_task(value)
	return type(value) == "table" and info[value] ~= nil
end

-- `fn` is called, with nothing, when the task has ended: at once where it has.
local function on_end(t, fn)
	local i = info[t]
	if i.outcome then
		fn()
	else
		i.listeners[#i.listeners + 1] = fn
	end
end

local function off_end(t, fn)
	local list = info[t].listeners
	for index, listener in ipairs(list) do
		if listener == fn then
			table.remove(list, index)
			return
		end
	end
end

-- Waits until the task has ended, whatever it ended with.
local function ended(t)
	if info[t].outcome then
		return
	end
	local mine
	suspend(function(done)
		mine = done
		on_end(t, done)
	end, function()
		off_end(t, mine)
	end)
end

-- `owned`: whoever starts it waits for it, and tells of its failure.
local function make(fn, owned, ...)
	local t = { done = false }
	local i = { listeners = {} }
	info[t] = i

	local function finish(ok, ...)
		i.outcome = table.pack(...)
		i.outcome.ok = ok
		t.done = true
		local list = i.listeners
		i.listeners = {}
		for _, listener in ipairs(list) do
			listener()
		end
	end

	t.wait = function(_, ...)
		limit("task:wait", 0, ...)
		if not i.outcome then
			local mine
			suspend(function(done)
				mine = done
				on_end(t, done)
			end, function()
				off_end(t, mine)
			end)
		end
		local outcome = i.outcome
		if outcome.ok then
			return table.unpack(outcome, 1, outcome.n)
		end
		-- What it raised, as it raised it.
		error(outcome[1], 0)
	end

	t.cancel = function(_, options, ...)
		limit("task:cancel", 1, options, ...)
		if options ~= nil then
			if type(options) ~= "table" then
				error("task:cancel takes a table of options: { wait = true }", 2)
			end
			check_options("task.cancel", options)
		end
		if i.outcome then
			return
		end
		if i.state then
			internal.cancel(i.state)
		end
		-- A task that cancels itself has nothing to wait for.
		if options and options.wait == true and not i.outcome and i.state ~= internal.state() then
			ended(t)
		end
	end

	internal.spawn(fn, {
		-- The task's own failure is told in the log if nobody is waiting for it, whatever it is
		-- unless it is a cancel.
		reports = true,
		begin = function(state)
			i.state = state
		end,
		done = function(...)
			finish(true, ...)
		end,
		fail = function(err, trace)
			if not owned and #i.listeners == 0 then
				if trace then
					native.report(trace)
				elseif type(err) == "table" and err.code ~= "cancelled" then
					native.report(tostring(err.code) .. (err.message and (": " .. tostring(err.message)) or ""))
				end
			end
			finish(false, err)
		end,
	}, ...)
	return t
end

function task.spawn(fn, ...)
	if type(fn) ~= "function" then
		error("task.spawn takes a function", 2)
	end
	return make(fn, false, ...)
end

function task.shield(fn, ...)
	if type(fn) ~= "function" then
		error("task.shield takes a function", 2)
	end
	return shield(fn, ...)
end

function task.cancelled(...)
	limit("task.cancelled", 0, ...)
	return internal.cancelled()
end

-- ---- groups ------------------------------------------------------------------------------------

-- A list of functions and tasks: what the group runs, and the tasks of a group that it made.
local function check_list(name, list)
	if type(list) ~= "table" then
		error(name .. " takes a list of functions or tasks", 3)
	end
	for _, item in ipairs(list) do
		if type(item) ~= "function" and not is_task(item) then
			error(name .. " takes a list of functions or tasks", 3)
		end
	end
end

local function check_limit(name, options)
	if options == nil then
		return math.huge
	end
	if type(options) ~= "table" then
		error(name .. " takes a table of options: { limit = 4 }", 3)
	end
	check_options(name, options, 4)
	local most = options.limit
	if most == nil then
		return math.huge
	end
	if type(most) ~= "number" or most < 1 or most % 1 ~= 0 then
		error(name .. ": limit is a whole number of 1 or more", 3)
	end
	return most
end

-- Starts what the list holds, `most` at a time, and waits for it. `settle` waits for all of them;
-- otherwise the first failure ends the wait, cancels the rest, and is raised. Cancelling the waiter
-- cancels what the group made (a function of the list becomes a task of the group's) and leaves the
-- tasks handed in.
local function gather(list, most, settle)
	local count = #list
	local entries = {}
	local running, finished, failed = 0, 0, nil
	local wake = nil

	local function notify()
		if wake then
			local waiting = wake
			wake = nil
			waiting()
		end
	end

	local function begin(index)
		local item = list[index]
		local entry = {}
		entries[index] = entry
		if is_task(item) then
			entry.task = item
		else
			entry.task = make(item, true)
			entry.owned = true
		end
		running = running + 1
		on_end(entry.task, function()
			entry.finished = true
			running = running - 1
			finished = finished + 1
			local outcome = info[entry.task].outcome
			if not outcome.ok and not failed then
				failed = outcome
			end
			notify()
		end)
	end

	-- Cancels what has not ended, and waits for it to have.
	local function cancel_rest(only_owned)
		local pending = {}
		for index = 1, count do
			local entry = entries[index]
			if entry and not entry.finished and (entry.owned or not only_owned) then
				pending[#pending + 1] = entry.task
			end
		end
		for _, t in ipairs(pending) do
			t:cancel()
		end
		for _, t in ipairs(pending) do
			ended(t)
		end
	end

	local next_index = 1
	while true do
		while next_index <= count and running < most and not (failed and not settle) do
			begin(next_index)
			next_index = next_index + 1
		end
		if finished == count or (failed and not settle) then
			break
		end
		suspend(function(done)
			wake = done
		end, function()
			wake = nil
			cancel_rest(true)
		end)
	end
	if failed and not settle then
		shield(cancel_rest, false)
		error(failed[1], 0)
	end
	return entries
end

function task.all(list, options, ...)
	limit("task.all", 1, options, ...)
	check_list("task.all", list)
	local most = check_limit("task.all", options)
	local entries = gather(list, most, false)
	local results = {}
	for index = 1, #list do
		results[index] = info[entries[index].task].outcome[1]
	end
	return results
end

function task.settle(list, options, ...)
	limit("task.settle", 1, options, ...)
	check_list("task.settle", list)
	local most = check_limit("task.settle", options)
	local entries = gather(list, most, true)
	local results = {}
	for index = 1, #list do
		local outcome = info[entries[index].task].outcome
		local result = { outcome.ok }
		for position = 1, outcome.n do
			result[position + 1] = outcome[position]
		end
		results[index] = result
	end
	return results
end

function task.race(list, ...)
	limit("task.race", 0, ...)
	check_list("task.race", list)
	if #list == 0 then
		error("task.race takes at least one function or task", 2)
	end
	local entries = {}
	local winner, wake = nil, nil
	local function cancel_rest(only_owned)
		local pending = {}
		for index, entry in ipairs(entries) do
			if index ~= winner and not info[entry.task].outcome and (entry.owned or not only_owned) then
				pending[#pending + 1] = entry.task
			end
		end
		for _, t in ipairs(pending) do
			t:cancel()
		end
		for _, t in ipairs(pending) do
			ended(t)
		end
	end
	for index, item in ipairs(list) do
		if winner then
			break
		end
		local entry = {}
		entries[index] = entry
		if is_task(item) then
			entry.task = item
		else
			entry.task = make(item, true)
			entry.owned = true
		end
		on_end(entry.task, function()
			if not winner then
				winner = index
				if wake then
					local waiting = wake
					wake = nil
					waiting()
				end
			end
		end)
	end
	if not winner then
		suspend(function(done)
			wake = done
		end, function()
			wake = nil
			cancel_rest(true)
		end)
	end
	shield(cancel_rest, false)
	local outcome = info[entries[winner].task].outcome
	if not outcome.ok then
		error(outcome[1], 0)
	end
	return winner, table.unpack(outcome, 1, outcome.n)
end

function task.timeout(seconds, fn, ...)
	if type(seconds) ~= "number" then
		error("task.timeout takes the seconds and a function", 2)
	end
	if type(fn) ~= "function" then
		error("task.timeout takes the seconds and a function", 2)
	end
	-- The seconds are looked at before the function begins: seconds that cannot be waited for are the caller's
	-- mistake, and the function is not left running for it with no one to wait for it. (A timer made and let go.)
	internal.guarded(native.after, "task.timeout", nil, 3)(seconds, function() end):cancel()
	local t = make(fn, true, ...)
	local i = info[t]
	local timer
	suspend(function(done)
		on_end(t, done)
		if not i.outcome then
			timer = internal.guarded(native.after, "task.timeout")(seconds, done)
		end
	end, function()
		if timer then
			timer:cancel()
		end
		t:cancel()
		ended(t)
	end)
	if timer then
		timer:cancel()
	end
	if not i.outcome then
		shield(function()
			t:cancel()
			ended(t)
		end)
		error(failure("timeout", "task.timeout: it took more than " .. tostring(seconds) .. " seconds"), 0)
	end
	local outcome = i.outcome
	if not outcome.ok then
		error(outcome[1], 0)
	end
	return table.unpack(outcome, 1, outcome.n)
end

-- ---- what a task waits on -------------------------------------------------------------------------

function task.event(...)
	limit("task.event", 0, ...)
	local waiters = {}
	local event = {}

	event.fire = function(_, ...)
		local list = waiters
		waiters = {}
		for _, wake in ipairs(list) do
			wake(true, ...)
		end
	end

	event.wait = function(_, seconds, ...)
		limit("event:wait", 1, seconds, ...)
		if seconds ~= nil and type(seconds) ~= "number" then
			error("event:wait takes the seconds to wait, or nothing", 2)
		end
		local mine, timer
		local function leave()
			for index, wake in ipairs(waiters) do
				if wake == mine then
					table.remove(waiters, index)
					break
				end
			end
			if timer then
				timer:cancel()
			end
		end
		local result = table.pack(suspend(function(done)
			mine = done
			waiters[#waiters + 1] = done
			if seconds then
				timer = internal.guarded(native.after, "event:wait")(seconds, function()
					leave()
					done(false)
				end)
			end
		end, leave))
		if timer then
			timer:cancel()
		end
		return table.unpack(result, 1, result.n)
	end

	return event
end

function task.queue(options, ...)
	limit("task.queue", 1, options, ...)
	local most = 1
	if options ~= nil then
		if type(options) ~= "table" then
			error("task.queue takes a table of options: { concurrency = 1 }", 2)
		end
		check_options("task.queue", options)
		if options.concurrency ~= nil then
			most = options.concurrency
			if type(most) ~= "number" or most < 1 or most % 1 ~= 0 then
				error("task.queue: concurrency is a whole number of 1 or more", 2)
			end
		end
	end
	local running, line = 0, {}
	local queue = {}

	queue.run = function(_, fn, ...)
		if type(fn) ~= "function" then
			error("queue:run takes a function", 2)
		end
		if running < most then
			running = running + 1
		else
			local mine
			-- Where it is told its turn has come, the place is its own already.
			suspend(function(done)
				mine = done
				line[#line + 1] = done
			end, function()
				for index, wake in ipairs(line) do
					if wake == mine then
						table.remove(line, index)
						break
					end
				end
			end)
		end
		local results = table.pack(pcall(fn, ...))
		local next_in_line = table.remove(line, 1)
		if next_in_line then
			next_in_line()
		else
			running = running - 1
		end
		if not results[1] then
			error(results[2], 0)
		end
		return table.unpack(results, 2, results.n)
	end

	-- How many wait their turn, and how many have it.
	queue.size = function(_, ...)
		limit("queue:size", 0, ...)
		return #line, running
	end

	return queue
end

function task.backoff(options, ...)
	limit("task.backoff", 1, options, ...)
	local first, longest, factor = 1, 30, 2
	if options ~= nil then
		if type(options) ~= "table" then
			error("task.backoff takes a table of options: { first = 1, longest = 30, factor = 2 }", 2)
		end
		check_options("task.backoff", options)
		first, longest, factor = options.first or first, options.longest or longest, options.factor or factor
		for _, value in ipairs({ first, longest, factor }) do
			if type(value) ~= "number" or value <= 0 then
				error("task.backoff: first, longest and factor are numbers above 0", 2)
			end
		end
	end
	local delay = first
	local backoff = {}

	-- Waits what this time is, and the next is longer, by the factor, up to the longest.
	backoff.wait = function(_, ...)
		limit("backoff:wait", 0, ...)
		local now = delay
		delay = math.min(delay * factor, longest)
		internal.sleep(now)
	end

	backoff.reset = function(_, ...)
		limit("backoff:reset", 0, ...)
		delay = first
	end

	return backoff
end

return task
