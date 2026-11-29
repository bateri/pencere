--@ size 480 140
--@ crop demo
local page = require("../_page")
-- A bar of how far something has come, in a tone of the theme, that a screen reader reads in percent.

return page(function(u)
	return pencere.div():col():gap(16)
		:child(u:progress(0.4))
		:child(u:progress(0.75, { tone = "ok", label = "Uploading notes.md" }))
		:child(u:progress(1, { tone = "warn", h = 6 }))
end, { width = 380 })
