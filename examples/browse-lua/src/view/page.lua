-- The view of browse-lua: the folder the program lists, a name to search for, and what the person does to
-- a name (open it, rename it, trash it, look at the first of it). It is the least a page can be: everything
-- that happens to a file happens in the program, and what goes wrong comes back as a failure with a code.

local b = pencere
local ui = b.Ui.new()

local SEARCH, RENAME = "search", "rename"

-- The folder shown: { dir =, up =, entries = }.
local listing = nil
-- The name chosen in it, and what the program showed of it.
local selected, preview = nil, nil
-- What a search found; nil when there is none going.
local found = nil
local note = ""
local focused = nil
local renaming = ""
local watching = nil
local searching = 0
-- The number the program gave the last name put in the trash, for `undo`.
local trashed = nil

local function say(err)
	if err.code == "exists" then
		return "That name is taken."
	end
	return err.message or err.code or "It failed."
end

local function join(dir, name)
	return (dir == "/" and "" or dir) .. "/" .. name
end

local function show(dir)
	b.call("list", { dir = dir }, function(result, err)
		if err then
			note = say(err)
		else
			listing = result
			if watching then
				b.cancel(watching)
			end
			-- The folder is listed again when something in it changes.
			watching = b.subscribe("changes", { dir = result.dir }, function()
				show(result.dir)
				return true
			end)
		end
		return true
	end)
end

local function choose(entry)
	selected, preview, renaming = entry, nil, entry.name
	if entry.kind == "file" then
		b.call("preview", { path = join(listing.dir, entry.name) }, function(result, err)
			preview = err and say(err) or (result.binary and "Not text." or result.text)
			return true
		end)
	end
end

local function rename()
	if not (selected and renaming ~= "" and renaming ~= selected.name) then
		return
	end
	b.call("rename", { dir = listing.dir, from = selected.name, to = renaming }, function(_, err)
		note = err and say(err) or ("Renamed to " .. renaming)
		selected = nil
		show(listing.dir)
		return true
	end)
end

local function trash()
	if selected then
		local name = selected.name
		b.call("trash", { path = join(listing.dir, name) }, function(result, err)
			trashed = result and result.id or nil
			note = err and say(err) or ("Moved " .. name .. " to the trash")
			selected = nil
			show(listing.dir)
			return true
		end)
	end
end

local function undo()
	if trashed then
		b.call("untrash", { id = trashed }, function(_, err)
			note = err and say(err) or "Put it back"
			trashed = nil
			show(listing.dir)
			return true
		end)
	end
end

local function search(query)
	searching += 1
	local mine = searching
	if query == "" then
		found = nil
		return
	end
	b.call("search", { dir = listing.dir, query = query }, function(result, err)
		-- An answer to a query that is not the last is not what the person asked for.
		if mine == searching then
			found = err and {} or result.found
			note = err and say(err) or (#result.found .. " found")
		end
		return true
	end)
end

local function row(entry)
	local id = "row " .. entry.name
	local item = b.div():id(id):press(id):row():gap(12):px(12):py(4):rounded(6)
		:bg((selected and selected.name == entry.name) and "raised2" or (ui.hover == id and "raised1" or nil))
	return item
		:child(b.div():grow(1):child(b.text(entry.name .. (entry.kind == "dir" and "/" or "")):truncate()))
		:child(b.div():w(150):child(b.text(entry.modified):color("dim")))
		:child(b.div():w(50):child(b.text(entry.mode):color("dim")))
		:child(b.div():w(90):child(b.text(entry.owner):color("dim")))
end

b.call("start", nil, function(result, err)
	if err then
		note = say(err)
	else
		show(result.root)
	end
	return true
end)

return {
	render = function()
		local page = b.div():size_full():p(16):gap(8)
			:child(b.div():row():items_center():gap(8)
				:child(b.div():id("up"):press("up"):px(10):py(5):rounded(6):bg(ui.hover == "up" and "raised3" or "raised2")
					:child(b.text("Up")))
				:child(b.text(listing and listing.dir or ""):weight(600):truncate())
				:child(b.div():text_field(SEARCH):w(180):h(22):px(8):rounded(6):bg("raised1")
					:child(b.text("Search")))
				:child(b.div():id("trash"):press("trash"):px(10):py(5):rounded(6):bg(ui.hover == "trash" and "raised3" or "raised2")
					:child(b.text("Trash")))
				:child(b.div():id("undo"):press("undo"):px(10):py(5):rounded(6):bg(ui.hover == "undo" and "raised3" or "raised2")
					:child(b.text("Undo"))))
		for _, entry in ipairs(found or (listing and listing.entries) or {}) do
			page:child(found and b.text(entry.path or entry.name) or row(entry))
		end
		if selected then
			page:child(b.div():row():items_center():gap(8)
				:child(b.text("Rename"):color("dim"))
				:child(b.div():text_field(RENAME):w(240):h(22):px(8):rounded(6):bg("raised1")))
			if preview then
				page:child(b.text(preview):color("dim"))
			end
		end
		return page:child(b.text(note):color("dim"))
	end,

	handle = function(event)
		if event.type == "move" then
			return ui:point(b.layout, event)
		elseif event.type == "leave" then
			return ui:point(b.layout, nil)
		elseif event.type == "press" then
			ui:press(b.layout, event)
		elseif event.type == "release" then
			local released = ui:release(b.layout, event)
			if released == "up" and listing and listing.up then
				show(listing.up)
			elseif released == "trash" then
				trash()
			elseif released == "undo" then
				undo()
			elseif released and string.sub(released, 1, 4) == "row " and listing then
				local name = string.sub(released, 5)
				for _, entry in ipairs(listing.entries) do
					if entry.name == name then
						if entry.kind == "dir" then
							selected, found = nil, nil
							show(join(listing.dir, name))
						else
							choose(entry)
						end
						pencere.fill(RENAME, name)
						return false
					end
				end
			end
		elseif event.type == "focus" then
			focused = event.field
		elseif event.type == "text" and event.field == SEARCH then
			search(event.text)
			return true
		elseif event.type == "text" and event.field == RENAME then
			renaming = event.text
		elseif event.type == "key" and event.key == "enter" and focused == RENAME then
			rename()
			return true
		end
	end,
}
