--@ size 560 240
--@ bleed
local ui = require("@pencere/ui")
local page = require("../_page")

local items = {}
ui.toast(items, "Saved notes.md", "ok", 0)
ui.toast(items, "3 files changed on disk", "info", 0)

return page(function()
	return pencere.text("The page under the toasts"):color("dim")
end, {
	finish = function(u, root)
		root:child(pencere.div():overlay():inset(nil, 0, 0, 0):child(u:status("status", {
			start = { { key = "branch", words = "main", icon = "dot" } },
			finish = { { key = "pos", words = "Ln 12, Col 4" } },
		})))
		root:child(u:toasts("toasts", { items = items, inset = 24 }))
	end,
})
