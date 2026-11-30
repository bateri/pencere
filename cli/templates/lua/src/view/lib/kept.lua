-- What the page keeps for when it starts again. The terminal may start the page anew while the
-- program runs on (it was updated, or the pane moved to another computer), and a page begins with
-- nothing. The program's library holds one value of the page for that, as long as the program runs:
--
--   kept.read(function(was, failed) ... end)   what the page left, once, when it opens
--   kept.keep(value [, quiet])                 leaves a value, as soon as it differs from the last
--
-- `was` is the value, or nil when nothing was left; `failed` is true when the page failed and the
-- program showed it again, where `was` may be what made it fail: the page puts back what it can
-- trust. Call `keep` with the page's whole state after every event; it sends only when the state
-- changed. With `quiet` (seconds) it sends once the value has stood still for that long, for what
-- changes with every key (the text of an editor).
--
-- `keep` sends nothing before the answer to `read` has come, so that a page that is still empty
-- cannot write over what it was left, and it does not hold the value back for later: what the page
-- changes in that time is not left. What the answer means for a change made meanwhile is the page's
-- to decide: either it shows nothing a person can change until the answer has come, or it lets what
-- the answer brings win over what changed in the meantime.
--
-- A value the program refuses (one too long for an answer, `message-too-long`) is not the one the
-- program holds, which stays what it was, and the same value is not sent again; a different one is.
-- A program whose library does not know the pair answers `not-found`, and the helper then says
-- nothing for as long as the page lives.

local kept = {}

local asked = false -- the answer to `read` has come, and the page may leave a value
local silent = false -- the program has no such call
local last = nil -- the text of the value the program holds, as far as its answers say
local sent = nil -- the text last sent, answered or not: what a value is compared with
local refused = nil -- the text the program refused, which is not sent again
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

-- Whether the program holds the value, or has it on its way, or has refused it.
local function unchanged(text)
	return text == sent or text == refused
end

local function send(text, value)
	sent = text
	refused = nil
	pencere.call("pencere.keep", params_of(value), function(_, err)
		if not err then
			last = text
			return
		end
		if err.code == "not-found" then
			silent = true
		else
			refused = text
		end
		-- What the program holds is still what it held, unless a later value is on its way.
		if sent == text then
			sent = last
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
		sent = last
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
		if unchanged(text) then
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
	if not unchanged(text) then
		send(text, value)
	end
end

return kept
