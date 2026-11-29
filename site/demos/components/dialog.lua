--@ size 560 260
--@ bleed
local page = require("../_page")

return page(function()
	return pencere.text("notes.md"):color("dim")
end, {
	finish = function(u, root)
		root:child(u:dialog("rename", {
			title = "Rename notes.md",
			input = { value = "notes.md", label = "New name", description = "A name that is taken by another file is refused.", select = true },
			actions = { { key = "cancel", title = "Cancel" }, { key = "rename", title = "Rename", primary = true, keys = "cmd+r" } },
		}))
	end,
})
