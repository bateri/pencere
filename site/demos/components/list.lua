--@ size 480 260
--@ crop demo
local page = require("../_page")

local rows = { { key = "head", title = "Results", selectable = false } }
for index = 1, 400 do
	local long = index == 4 and ", a name that goes on past the edge of the list and scrolls across" or ""
	table.insert(rows, { key = "r" .. index, title = "Result " .. index .. long })
end
local state = { cursor = "r3", marks = {} }

return page(function(u)
	return pencere.div():h(200):border(1, "border"):rounded(6):clip():child(
		u:list("results", { items = rows, state = state, height = 24, inset = 4, content_width = "widest" }))
end, { width = 400 })
