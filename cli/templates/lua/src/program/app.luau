-- {{name}}: the program. It runs in the terminal pane and shows the view of src/view/ there:
-- `serve` told no view shows what that directory has, here page.lua. Pictures are src/assets/,
-- whose files the page and `icon =` name as "assets/…". `pencere dev` runs it and runs it again
-- when a file changes; `pencere build` makes one file of it, dist/{{name}}.

local pencere = require("@pencere")
local time = pencere.time

local outcome = pencere.serve {
	title = "{{name}}",

	-- What the view asks for, once: a function that answers, or raises `{ code =, message = }`.
	calls = {
		hello = function(params)
			return { message = "Hello, " .. (params.name or "world") .. "!" }
		end,
	},

	-- What the view listens to as it changes: the function starts feeding `sub`, and says how to stop.
	topics = {
		clock = function(_, sub)
			local timer = time.every(1, function()
				sub:push({ now = time.now() })
			end)
			sub:on_end(function()
				timer:cancel()
			end)
			sub:push({ now = time.now() })
		end,
	},

	-- Where the page cannot be shown at all (no terminal, or the app was built with
	-- `pencere build --no-terminal`): say it in text.
	fallback = function()
		pencere.io.write("{{name}}: this terminal shows no views, so here is the text.\nHello, world!\n")
	end,
}

-- After the view: ⌃C ends the app with the status a shell gives it.
pencere.exit(outcome.status)
