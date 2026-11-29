--@ size 480 100
--@ crop demo
local page = require("../_page")
-- A ring that goes round for as long as something is waited for, in a tone of the theme.

return page(function(u)
	return pencere.div():row():items_center():gap(18)
		:child(u:spinner())
		:child(u:spinner(24, "info"))
		:child(u:spinner(32, "ok"))
		:child(u:spinner(24, "warn"))
		:child(pencere.div():row():items_center():gap(8)
			:child(u:spinner(16, "accent"))
			:child(pencere.text("Asking the server"):color("dim")))
end)
