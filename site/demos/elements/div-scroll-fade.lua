--@ size 520 90
--@ crop demo
local page = require("../_page")

-- A strip of tabs scrolled to its middle, with the content thinning out at both of its ends, where there is more of it past them.
local asked = false

local TITLES = { "main.lua", "notes.md", "todo.txt", "layout.md", "elements.md", "theme.lua", "tabs.lua" }

return page(function()
	if not asked then
		asked = true
		pencere.layout.scroll_to("strip", { x = 150 })
	end
	local strip = pencere.div():id("strip"):row():w(360):h(32):scroll():scrollbar_width("none"):scroll_fade(40):rounded(6):border(1, "border")
	for _, title in TITLES do
		strip:child(pencere.div():row():items_center():px(14):h_full():no_shrink():bg("accent"):color("background"):child(pencere.text(title)))
	end
	return strip
end)
