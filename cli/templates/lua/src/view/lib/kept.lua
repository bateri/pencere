-- What the page keeps for when it starts again. The terminal may start the page anew while the
-- program runs on (it was updated, or the pane moved to another computer), and a page begins with
-- nothing. The program's library holds one value of the page for that, as long as the program runs:
-- the two calls `pencere.kept` and `pencere.keep`, which the library answers itself. This file is the
-- page's side of them, on the page API alone (`pencere.call`, `pencere.time`, `pencere.json`). It is
-- part of the project: read it, and change it where the page needs it otherwise.
--
--   local kept = require("./lib/kept")
--   kept.read(function(was, failed)
--       if type(was) == "table" then
--           draft = was.draft
--       end
--       return true
--   end)
--   kept.keep({ draft = draft })
--
-- `kept.read(done)` asks once, when the page opens (a second call is an error): `done(was, failed)`
-- is called with the value the page left, or nil when it left none, and `failed` is true when the
-- page failed and the program showed it again, where `was` may be what made it fail: the page puts
-- back what it can trust. `kept.keep(value [, quiet])` leaves a value: call it with the page's whole
-- state after every event, and it sends only when the state differs from the last one. With `quiet`
-- (seconds) it sends once the value has stood still for that long, for what changes with every key
-- (the text of an editor). What is sent is the value as `keep` was given it (its JSON text, which is
-- what the values are compared by), and not the table the page may change in place afterwards.
--
-- `keep` sends nothing before the answer to `read` has come, so that a page that is still empty
-- cannot write over what it was left, and it does not hold the value back for later: what the page
-- changes in that time is not left. What the answer means for a change made meanwhile is the page's
-- to decide: either it shows nothing a person can change until the answer has come, or it lets what
-- the answer brings win over what changed in the meantime.
--
-- What the program answers with an error is one of three things:
--   `not-found`         the program's library has no such call: this file says nothing for as long
--                       as the page lives, and `read` ends with nothing left;
--   `message-too-long`  the program refuses the value (it does not fit an answer), and `bad-params`
--                       when its params carry no value: the value the program holds stays what it
--                       was, and the value is not sent again for as long as it is the one the page
--                       has. A different value is sent; if the page then comes back to the value
--                       that was refused, it is tried once more;
--   any other code      is taken for a failure of the moment (`not-read` too, which a page that
--                       leaves nothing before it has read does not come to). A value is sent again
--                       here, `RESENDS` times at most and `RESEND_AFTER` seconds apart, and let go of
--                       when a different one has come in the meantime. When the tries are over it is
--                       let go of, and not refused: the next `keep` of the same value tries again.
--                       `read` asks again `REASKS` times at most and `REASK_AFTER` seconds apart,
--                       then ends with nothing left and this file says nothing for as long as the
--                       page lives: a page that was not told what it left does not write over it.
-- A value whose text is over `MOST` bytes is not sent and is taken for refused.

local kept = {}

-- How many times a value is sent again after the program could not take it, and how long after
-- each try, seconds.
local RESENDS = 3
local RESEND_AFTER = 1
-- How many times `read` asks again, and how long after each try, seconds. The page waits for its
-- answer as it opens, so this stays short.
local REASKS = 3
local REASK_AFTER = 0.25
-- The most bytes the text of a value may have. A call that says more than a page may say at once (1
-- MiB, the whole call counted, the words of the call too) is not refused: it ends the page. A call
-- under that is refused by the program only in the few dozen bytes between what a call and what its
-- answer (`pencere.kept`) can carry. So a value is held to a million bytes of text: the call is
-- under a hundred bytes more than that, far from the limit of a page, and a value over the million
-- is taken for refused without asking.
local MOST = 1000000

local read_asked = false -- `read` has been called
local asked = false -- the answer to `read` has come, and the page may leave a value
local silent = false -- the program has no such call, or the page was not told what it left
local held = nil -- the text of the value the program holds, as far as its answers say
local held_call = 0 -- the number of the call that left it (0 for the value `read` brought)
local calls = 0 -- the number of the last call made
local sent = nil -- the text the program holds or will hold when the calls on their way are answered
local want = nil -- the text of the value the page gave `keep` last, whether it was sent or not
local refused = nil -- the text the program refused or that is over `MOST`, which is not sent again
local waiting = nil -- { text = } of a value that waits to stand still
local timer = nil
local again = nil -- { text =, timer = } of a value that is sent again after a try that failed

local function text_of(value)
	if value == nil then
		return "null"
	end
	return pencere.json.encode(value)
end

-- The params that leave a value. `given` is the value itself, where it is sent as `keep` is called:
-- the text was written from it a moment ago, so they are the same, and a long value is not read
-- from its text again. Where it is sent later (it stood still, or it is sent again) the value is read
-- from the text, which is the value as it was given and not as the page has changed it since. A
-- value that is nil is kept as JSON null: a table with no `value` is no call.
local function params_of(text, given)
	local value = given
	if value == nil then
		value = pencere.json.decode(text)
	end
	if value == nil then
		return pencere.json.decode('{"value":null}')
	end
	return { value = value }
end

-- Whether the program holds the value, or has it on its way, or has refused it, or is to be sent it
-- again.
local function unchanged(text)
	return text == sent or text == refused or (again ~= nil and text == again.text)
end

local function stop_waiting()
	waiting = nil
	if timer then
		timer:cancel()
		timer = nil
	end
end

local function stop_again()
	if again then
		if again.timer then
			again.timer:cancel()
		end
		again = nil
	end
end

-- `left` is how many times the value may be sent again if the program cannot take it, and `given`
-- the value itself where it is sent as `keep` is called.
local function send(text, left, given)
	stop_again()
	calls = calls + 1
	local number = calls
	sent = text
	refused = nil
	pencere.call("pencere.keep", params_of(text, given), function(_, err)
		if not err then
			-- The program answers in the order it was asked: the last call it took is what it holds.
			if number > held_call then
				held = text
				held_call = number
			end
			return
		end
		local moment = false
		if err.code == "not-found" then
			silent = true
			stop_waiting()
			stop_again()
		elseif err.code == "message-too-long" or err.code == "bad-params" then
			refused = text
		else
			moment = true
		end
		-- A later call has been made: what the program holds is what that one comes to, and this
		-- answer is of no account.
		if number ~= calls then
			return
		end
		-- What the program holds is still what it held.
		sent = held
		-- A failure of the moment is sent again if the value is still the page's: a different one, sent
		-- or waiting, or one that is not sent at all, is the one that counts now, and this is let go of.
		if moment and want == text and left > 0 then
			again = { text = text }
			again.timer = pencere.time.after(RESEND_AFTER, function()
				again = nil
				if not silent then
					send(text, left - 1)
				end
			end)
		end
	end)
end

function kept.read(done)
	if read_asked then
		error("kept.read asks once, when the page opens, and it has asked", 2)
	end
	read_asked = true
	local function ask(left)
		pencere.call("pencere.kept", nil, function(result, err)
			if err == nil and type(result) == "table" then
				asked = true
				held = text_of(result.value)
				sent = held
				return done(result.value, result.failed == true)
			end
			-- A failure of the moment is asked again, a few times.
			if err ~= nil and err.code ~= "not-found" and left > 0 then
				pencere.time.after(REASK_AFTER, function()
					ask(left - 1)
				end)
				return
			end
			-- No such call, no answer or none that is a table, or the tries are over: the page is not
			-- told what it left, and it leaves nothing over it.
			silent = true
			return done(nil, false)
		end)
	end
	ask(REASKS)
end

function kept.keep(value, quiet)
	if not asked or silent then
		return
	end
	local text = text_of(value)
	want = text
	if again and again.text ~= text then
		stop_again()
	end
	if #text > MOST then
		stop_waiting()
		refused = text
		return
	end
	if quiet and quiet > 0 then
		if waiting and waiting.text == text then
			return
		end
		stop_waiting()
		if unchanged(text) then
			return
		end
		waiting = { text = text }
		timer = pencere.time.after(quiet, function()
			local now = waiting
			timer = nil
			waiting = nil
			if now and not silent then
				send(now.text, RESENDS)
			end
		end)
		return
	end
	stop_waiting()
	if not unchanged(text) then
		send(text, RESENDS, value)
	end
end

return kept
