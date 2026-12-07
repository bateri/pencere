-- browse-lua: a small file browser. The program lists folders (with their dates, modes and owners, and
-- told when one changes), renames, copies and moves with progress, puts into the trash and takes back, shows
-- the first of a file, searches by name and adds up a folder, all below a root it is given:
--
--   browse-lua [--root DIR]    the folders the page may reach are DIR's (by default the home folder)

local pencere = require("pencere")
local browse = require("browse")

local read = pencere.args.parse({
	options = { root = { short = "r", takes = "value", help = "the folder the page may not leave" } },
})
local root = read.options.root or pencere.os.home() or pencere.fs.cwd()
local app = browse.new(root)

pencere.serve({
	title = "Browse",
	calls = {
		start = function()
			return { root = app.root }
		end,
		list = app.calls.list,
		rename = app.calls.rename,
		copy = app.calls.copy,
		move = app.calls.move,
		trash = app.calls.trash,
		untrash = app.calls.untrash,
		preview = app.calls.preview,
		size = app.calls.size,
		search = app.calls.search,
	},
	topics = { changes = app.topics.changes },
	fallback = function()
		pencere.io.write("browse-lua: this terminal shows no views\n")
	end,
})
