-- library-motion-lua: the program of the page of how the library's components move (src/view/page.lua,
-- which `serve` shows because it is told no other). It has nothing to say to its page: every component
-- is the page's.
--
--   library-motion-lua          the view
--   library-motion-lua --text   says what it is, whatever the terminal is

local pencere = require("pencere")

local text = false
for _, argument in ipairs(pencere.args) do
	if argument == "--text" then
		text = true
	else
		print("library-motion-lua: no option " .. argument)
		pencere.exit(64)
	end
end

local function say_what_it_is()
	pencere.io.write("library-motion-lua: how the components of the kit's library move, in a terminal that hosts pencere views\n")
end

if text then
	say_what_it_is()
	pencere.exit(0)
end

local outcome = pencere.serve {
	title = "Components",
	fallback = say_what_it_is,
}

pencere.exit(outcome.status)
