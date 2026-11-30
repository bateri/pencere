--@ size 480 220
--@ crop demo
local page = require("../_page")

local query = { value = "" }
local name = { value = "release-notes.md" }
local larger = { value = "Larger words, 15 points" }
local filter = { value = "needle" }
local tags = { value = "" }

return page(function(u)
	return pencere.div():gap(10)
		:child(u:input("query", { state = query, hint = "Search in files", label = "Search in files" }))
		:child(u:input("name", { state = name, label = "File name" }))
		:child(u:input("larger", { state = larger, label = "Larger words", text_size = 15 }))
		:child(u:input("filter", { state = filter, hint = "Filter", label = "Filter",
			trail = { u:icon_button("filter-clear", { icon = "close", label = "Clear the filter" }) } }))
		:child(u:input("tags", { state = tags, hint = "Filter", label = "Tags",
			trail = { u:kbd("/", { quiet = true }) } }))
end, { width = 360 })
