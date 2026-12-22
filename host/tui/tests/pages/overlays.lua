-- A page for the tests of what a screen shows over a page: a menu, the panels, a link, and an
-- editor. Every one is asked for by a key (F1 a menu, F2 a link the page opens by itself a moment
-- later, F4 the Open panel, F5 the Save panel, F6 a link the key opens, F8 and F9 links that are not for
-- a browser) and what the person did with it is written on the page.

local b = pencere

local note = "ready"
local given = "nothing"

local function entries()
	return {
		{ title = "Open file", keys = "ctrl+o", tag = "open" },
		{ title = "Not now", enabled = false },
		"-",
		{ title = "Copy name", tag = "copy" },
		{ title = "Leave it", tag = "leave" },
	}
end

return {
	render = function()
		return b.div():size_full():p(8):gap(8)
			:child(b.text("Overlays"):weight(600))
			:child(b.text("note: " .. note))
			:child(b.text("given: " .. given))
			:child(b.editor("doc", { hint = "type here" }):w_full():h(72))
	end,

	handle = function(event)
		if event.type == "key" then
			if event.key == "f1" then
				pencere.menu({ at = { x = 80, y = 54 }, entries = entries() })
				return false
			elseif event.key == "f2" then
				-- From a timer: nobody pressed anything for it.
				pencere.time.after(0, function() pencere.open("https://example.org/pencere?x=1") end)
				return false
			elseif event.key == "f6" then
				pencere.open("https://example.org/pencere?x=1")
				return false
			elseif event.key == "f3" then
				-- A page's own word on a key: not the person's, so not for the pasteboard.
				pencere.copy("the page's own word")
				return false
			elseif event.key == "f4" then
				pencere.pick_files({ multiple = false })
				return false
			elseif event.key == "f5" then
				pencere.save_file({ name = "out.txt" })
				return false
			elseif event.key == "f8" then
				-- Addresses the host does not open: not `http` or `https`.
				pencere.open("javascript:alert(1)")
				return false
			elseif event.key == "f9" then
				pencere.open("file:///etc/passwd")
				return false
			end
		elseif event.type == "menu" then
			note = "picked " .. event.entry.title
			if event.entry.tag == "copy" then
				pencere.copy("from the menu")
				return true
			elseif event.entry.tag == "open" then
				pencere.pick_files()
				return true
			end
			return true
		elseif event.type == "files" then
			local file = event.files[1]
			given = file and (file.name .. " " .. file.size .. " " .. (file.path and "path" or "no path"))
				or "turned away"
			return true
		elseif event.type == "saving" then
			given = event.handle and ("saving " .. event.name) or "turned away"
			return true
		end
	end,
}
