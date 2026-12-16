-- The view of library-motion-lua: how the components of the kit's library (`@pencere/ui`) move. The page
-- builds itself as it is now, each time, and says nothing of the frames in between: the host moves what
-- the library says moves, and a person who has asked for less motion sees every change as a jump.
--
-- * a list of files that moves its rows (`motion = true`): a row added fades in and the others slide to
--   their place, a row taken fades out where it was, and the ground of a row follows the pointer;
-- * a bar of progress whose fill follows its value (`id` and `motion`);
-- * a dialog that fades in and out as the theme's `moves` say (a modal and a palette do too);
-- * a list that goes into another folder (`motion = { set = folder }`): the rows of the other folder are
--   there at once, none fading out or in and the one of the same name not sliding, while a row added or
--   dropped within a folder moves as above;
-- * a tree and tiles that move as a list does (`motion = true`), and a popover that goes out as it comes in;
-- * names that do not fit their room, which thin out over the theme's `fade` and end in no "…".
--
-- Each is the library's default way to go; the theme's `moves` and `fade` below are what a page
-- says to change them for all at once.

local ui = require("@pencere/ui")

local u = ui.new({ theme = { fade = 22 } })

local FILES = { "notes.md", "plan.lua", "a-name-much-longer-than-the-room-a-row-of-a-list-has.txt", "todo.txt" }

local FOLDERS = {
	work = {
		{ key = "readme", title = "README.md" },
		{ key = "w1", title = "report.txt" },
		{ key = "w2", title = "budget.txt" },
	},
	home = {
		{ key = "h1", title = "photos" },
		{ key = "h2", title = "music" },
		{ key = "readme", title = "README.md" },
	},
}
local KIDS = { src = { "src/main.lua", "src/lib.lua" } }

local S = {
	folder = "work",
	opened = false,
	cards = 4,
	pop = false,
	tree = { expanded = {}, cursor = nil },
	tiles = { cursor = nil, marks = {} },
	files = {},
	made = 0,
	progress = 0.1,
	asking = false,
	last = "nothing yet",
}
for index, name in FILES do
	S.files[index] = { key = "f" .. index, title = name }
end

local function section(title, ...)
	local box = pencere.div():col():gap(6):child(pencere.text(title):color("dim"):text_size(12))
	for _, child in { ... } do
		box:child(child)
	end
	return box
end

local function act(action)
	S.last = action.from .. " " .. action.kind
	if action.from == "add" then
		S.made += 1
		table.insert(S.files, 1, { key = "n" .. S.made, title = "new file " .. S.made .. ".txt" })
	elseif action.from == "drop" and #S.files > 0 then
		table.remove(S.files, 1)
	elseif action.from == "more" then
		S.progress = math.min(S.progress + 0.3, 1)
	elseif action.from == "less" then
		S.progress = math.max(S.progress - 0.3, 0)
	elseif action.from == "go" then
		S.folder = S.folder == "work" and "home" or "work"
	elseif action.from == "fold" then
		S.tree.expanded.src = not S.tree.expanded.src
	elseif action.from == "card" then
		S.cards += 1
	elseif action.from == "pop" then
		S.pop = not S.pop
	elseif action.from == "tip" and action.kind == "dismiss" then
		S.pop = false
	elseif action.from == "ask" then
		S.asking = true
	elseif action.from == "question" and action.kind == "answer" then
		S.asking = false
	end
	return true
end

return {
	render = function(size, now, reduce_motion)
		u:begin(size, now, reduce_motion)
		local files = section(
			"A LIST THAT MOVES ITS ROWS",
			pencere.div():row():gap(8)
				:child(u:button("add", { title = "Add a file" }))
				:child(u:button("drop", { title = "Drop the first" })),
			pencere.div():h(150):w(300):border(1, "border"):rounded(8):clip():child(
				u:list("files", { items = S.files, motion = true, inset = 4 })
			)
		)
		local bar = section(
			"A BAR THAT FOLLOWS ITS VALUE",
			pencere.div():row():gap(8)
				:child(u:button("less", { title = "Less" }))
				:child(u:button("more", { title = "More" })),
			pencere.div():w(300):child(u:progress(S.progress, { id = "bar", motion = true, label = "Copying" }))
		)
		local dialog = section("A DIALOG THAT GOES AS IT COMES", u:button("ask", { title = "Ask" }))
		local folders = section(
			"ANOTHER FOLDER, AT ONCE",
			u:button("go", { title = "Go into the " .. (S.folder == "work" and "home" or "work") .. " folder" }),
			pencere.div():h(100):w(300):border(1, "border"):rounded(8):clip():child(
				u:list("folder", { items = FOLDERS[S.folder], motion = { set = S.folder }, inset = 4 })
			)
		)
		local tiles = {}
		for index = 1, S.cards do
			tiles[index] = { key = "c" .. index, title = "Card " .. index }
		end
		local things = section(
			"A TREE, TILES AND A POPOVER THAT MOVE",
			pencere.div():row():gap(8)
				:child(u:button("fold", { title = "Open or shut src" }))
				:child(u:button("card", { title = "Add a card" }))
				:child(u:button("pop", { title = "Popover" })),
			pencere.div():h(80):w(300):border(1, "border"):rounded(8):clip():child(
				u:tree("tree", {
					roots = { "src", "doc" },
					state = S.tree,
					motion = true,
					height = 24,
					children = function(key)
						return KIDS[key]
					end,
					item = function(key)
						return { title = string.match(key, "[^/]+$") }
					end,
				})
			),
			pencere.div():h(110):w(300):border(1, "border"):rounded(8):clip():child(
				u:tiles("tiles", { items = tiles, state = S.tiles, motion = true, tile_width = 64, tile_height = 40 })
			)
		)
		local left = pencere.div():col():gap(18):child(files):child(bar):child(dialog)
		local right = pencere.div():col():gap(18):child(folders):child(things)
		local root = pencere.div()
			:size_full()
			:bg("background")
			:color("foreground")
			:p(16)
			:gap(18)
			:child(pencere.text("How the library moves"):text_size(16):weight(700))
			:child(pencere.div():row():gap(24):child(left):child(right))
			:child(pencere.text("Last: " .. S.last):id("last"):color("dim"))
		if S.pop then
			root:child(u:popover("tip", { anchor = "pop", side = "below" }, pencere.div():p(8):child(pencere.text("A popover that goes out as it comes in."))))
		end
		if S.asking then
			root:child(u:dialog("question", {
				title = "Keep these files?",
				message = "It goes out as it came in.",
				actions = { { key = "drop", title = "Drop", danger = true }, { key = "keep", title = "Keep", primary = true } },
			}))
		end
		return u:finish(root)
	end,
	settle = function()
		return u:settle()
	end,
	handle = function(event)
		local reply, actions = u:handle(event)
		for _, action in actions do
			reply = pencere.merge(reply, act(action))
		end
		return reply
	end,
}
