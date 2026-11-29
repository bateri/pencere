--@ size 560 100
--@ crop demo
local page = require("../_page")

-- A strip with more tabs than it has room for has no scroll bar, and thins out at each end that has more tabs past it.
local asked = false

return page(function(u)
	if not asked then
		asked = true
		pencere.layout.scroll_to("tabs/strip", { x = 110 })
	end
	return u:tabs("tabs", {
		items = {
			{ key = "main.lua", title = "main.lua" },
			{ key = "notes.md", title = "notes.md", dirty = true },
			{ key = "todo.txt", title = "todo.txt" },
			{ key = "layout.md", title = "layout.md" },
			{ key = "elements.md", title = "elements.md" },
			{ key = "theme.lua", title = "theme.lua" },
			{ key = "tabs.lua", title = "tabs.lua" },
		},
		active = "layout.md",
		reorder = true,
	})
end, { width = 480 })
