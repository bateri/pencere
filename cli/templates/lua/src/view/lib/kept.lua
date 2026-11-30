-- What the page keeps for when it starts again. The terminal may start the page anew while the
-- program runs on (it was updated, or the pane moved to another computer), and a page begins with
-- nothing. The program's library holds one value of the page for that, as long as the program runs:
--
--   kept.read(function(was, failed) ... end)   what the page left, once, when it opens
--   kept.keep(value [, quiet])                 leaves a value, as soon as it differs from the last
--
-- `was` is the value, or nil when nothing was left; `failed` is true when the page failed and the
-- program showed it again, where `was` may be what made it fail: the page puts back what it can
-- trust. `keep` sends nothing before the answer to `read` has come, so that a page that is still
-- empty cannot write over what it was left. Call `keep` with the page's whole state after every
-- event; it sends only when the state changed. With `quiet` (seconds) it sends once the value has
-- stood still for that long, for what changes with every key (the text of an editor).
--
-- A program whose library does not know the pair answers an error, and the helper then says nothing
-- for as long as the page lives.

local kept = {}

local asked = false -- the answer to `read` has come, and the page may leave a value
local silent = false -- the program has no such call
local last = nil -- the text of the value the program holds, as far as the page knows
local waiting = nil -- { text =, value = } of a value that waits to stand still
local timer = nil

local function text_of(value)
	if value == nil then
		return "null"
	end
	return pencere.json.encode(value)
end

-- A value that is nil is kept as JSON null: a table with no `value` is no call.
local function params_of(value)
	if value == nil then
		return pencere.json.decode('{"value":null}')
	end
	return { value = value }
end

local function send(text, value)
	last = text
	pencere.call("pencere.keep", params_of(value), function(_, err)
		if err and err.code == "not-found" then
			silent = true
		end
	end)
end

local function stop_waiting()
	waiting = nil
	if timer then
		timer:cancel()
		timer = nil
	end
end

function kept.read(done)
	pencere.call("pencere.kept", nil, function(result, err)
		if err or type(result) ~= "table" then
			silent = true
			return done(nil, false)
		end
		asked = true
		last = text_of(result.value)
		return done(result.value, result.failed == true)
	end)
end

function kept.keep(value, quiet)
	if not asked or silent then
		return
	end
	local text = text_of(value)
	if quiet and quiet > 0 then
		if waiting and waiting.text == text then
			return
		end
		stop_waiting()
		if text == last then
			return
		end
		waiting = { text = text, value = value }
		timer = pencere.time.after(quiet, function()
			local now = waiting
			timer = nil
			waiting = nil
			if now and not silent then
				send(now.text, now.value)
			end
		end)
		return
	end
	stop_waiting()
	if text ~= last then
		send(text, value)
	end
end

return kept
