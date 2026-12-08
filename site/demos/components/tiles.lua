--@ size 480 300
--@ crop demo
local page = require("../_page")

local names = { "notes.md", "build.lua", "photos", "todo.txt", "logo.svg", "archive.zip", "src", "readme", "report.pdf", "main.lua", "tests", "data.json" }
local items = {}
for _, name in names do
	table.insert(items, { key = name, title = name, folder = name == "photos" or name == "src" or name == "tests" })
end
local state = { cursor = "logo.svg", marks = { ["notes.md"] = true, ["build.lua"] = true } }

return page(function(u)
	return pencere.div():h(240):border(1, "border"):rounded(6):clip():child(
		u:tiles("files", {
			items = items,
			state = state,
			multi = true,
			tile_width = 88,
			tile_height = 80,
			-- A tile is what the page makes of it: a square of a colour that says folder or file, and the name.
			tile = function(item)
				local tone = item.folder and pencere.alpha("accent", 0.5) or "raised3"
				return pencere.div():w_full():h_full():items_center():justify_center():gap(6):p(6)
					:child(pencere.div():size(34, 34):rounded(8):bg(tone))
					:child(pencere.text(item.title):text_size(12):truncate():w_full():align("center"))
			end,
		}))
end, { width = 400 })
