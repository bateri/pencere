-- The calls of the browser, as the page makes them, on trees the tests make: nothing here touches a
-- file of the person's.

local pencere = require("pencere")
local test = require("pencere.test")
local expect = test.expect
local browse = require("browse")
local fs, path, task = pencere.fs, pencere.path, pencere.task

-- A tree: a.txt, b.txt, "file10", "file9", sub/c.txt, sub/deep/d.txt.
local function tree()
	local root = fs.realpath(test.temp_dir())
	fs.write(path.join(root, "a.txt"), "alpha")
	fs.write(path.join(root, "b.txt"), "bravo")
	fs.write(path.join(root, "file10"), "")
	fs.write(path.join(root, "file9"), "")
	fs.mkdir(path.join(root, "sub/deep"), { parents = true })
	fs.write(path.join(root, "sub/c.txt"), "charlie")
	fs.write(path.join(root, "sub/deep/d.txt"), "delta")
	return root, browse.new(root)
end

-- What the page is given with a call: whether it was given up, and what it was told of how far it is.
local function call()
	local given = { cancelled = false, told = {} }
	function given:progress(done, total, note)
		self.told[#self.told + 1] = { done = done, total = total, note = note }
	end
	function given:on_cancel() end
	return given
end

local function failed(fn, ...)
	local ok, err = pcall(fn, ...)
	expect(ok):to_be(false)
	return err
end

local function names(listing)
	local out = {}
	for _, entry in ipairs(listing.entries) do
		out[#out + 1] = entry.name
	end
	return out
end

test("a folder is listed with its folders first, the rest as a person orders them, and nothing outside the root", function()
	local root, app = tree()
	local listing = app.calls.list.run({ dir = root }, call())
	expect(names(listing)):to_equal({ "sub", "a.txt", "b.txt", "file9", "file10" })
	expect(listing.up):to_be(nil)
	local first = listing.entries[2]
	expect(first.kind):to_be("file")
	expect(first.size):to_be(5)
	expect(first.mode):to_match("^0[0-7][0-7][0-7]$")
	expect(first.modified):to_match("^%d%d%d%d%-%d%d%-%d%dT")
	expect(first.owner ~= nil):to_be(true)
	expect(app.calls.list.run({ dir = path.join(root, "sub") }, call()).up):to_be(root)
	expect(failed(app.calls.list.run, { dir = path.dirname(root) }, call()).code):to_be("denied")
	expect(failed(app.calls.list.run, { dir = path.join(root, "nothing") }, call()).code):to_be("not-found")
end)

test("a name that is taken is exists, and both files stay as they were", function()
	local root, app = tree()
	app.calls.rename.run({ dir = root, from = "a.txt", to = "z.txt" }, call())
	expect(fs.exists(path.join(root, "z.txt"))):to_be(true)
	expect(fs.exists(path.join(root, "a.txt"))):to_be(false)
	expect(failed(app.calls.rename.run, { dir = root, from = "z.txt", to = "b.txt" }, call()).code):to_be("exists")
	expect(fs.read(path.join(root, "z.txt"))):to_be("alpha")
	expect(fs.read(path.join(root, "b.txt"))):to_be("bravo")
	expect(failed(app.calls.rename.run, { dir = root, from = "z.txt", to = "sub/z.txt" }, call()).code):to_be("invalid")
end)

test("a copy tells how far it is, and one that is given up leaves no part", function()
	local root, app = tree()
	local made = call()
	local done = app.calls.copy.run({ from = path.join(root, "sub"), to = path.join(root, "sub2") }, made)
	expect(done.files):to_be(2)
	expect(fs.read(path.join(root, "sub2/deep/d.txt"))):to_be("delta")
	expect(#made.told > 0):to_be(true)
	-- Files big enough to be written in pieces, and a call that is given up as soon as it is told of the first.
	local big = path.join(root, "big")
	fs.mkdir(big)
	for index = 1, 4 do
		fs.write(path.join(big, "f" .. index), string.rep("x", 3 * 1024 * 1024))
	end
	local given_up = call()
	function given_up:progress()
		self.cancelled = true
	end
	local err = failed(app.calls.copy.run, { from = big, to = path.join(root, "big2") }, given_up)
	expect(err.code):to_be("stopped")
	local walked = fs.walk(root, { stat = false })
	for _, entry in ipairs(walked.entries) do
		expect(fs.is_part(entry.name)):to_be(false)
	end
	-- A move is a rename on one disk: what was at `from` is at `to`.
	app.calls.move.run({ from = path.join(root, "sub2"), to = path.join(root, "moved") }, call())
	expect(fs.exists(path.join(root, "sub2"))):to_be(false)
	expect(fs.read(path.join(root, "moved/c.txt"))):to_be("charlie")
end)

test("what is trashed comes back, and what was never trashed here is not found", function()
	local root, app = tree()
	local gone = path.join(root, "b.txt")
	local id = app.calls.trash.run({ path = gone }, call()).id
	expect(fs.exists(gone)):to_be(false)
	app.calls.untrash.run({ id = id }, call())
	expect(fs.read(gone)):to_be("bravo")
	expect(failed(app.calls.untrash.run, { id = id }, call()).code):to_be("not-found")
end)

test("the first of a file is its text, and a file that is not text says so", function()
	local root, app = tree()
	local shown = app.calls.preview.run({ path = path.join(root, "a.txt") }, call())
	expect(shown.text):to_be("alpha")
	expect(shown.binary):to_be(false)
	expect(shown.truncated):to_be(false)
	fs.write(path.join(root, "image.bin"), "\0\255\254\0" .. string.rep("\1", 5000))
	local binary = app.calls.preview.run({ path = path.join(root, "image.bin") }, call())
	expect(binary.binary):to_be(true)
	expect(binary.text):to_be(nil)
	expect(binary.truncated):to_be(true)
	expect(failed(app.calls.preview.run, { path = path.join(root, "sub") }, call()).code):to_be("invalid")
end)

test("a folder is added up with all that is in it", function()
	local root, app = tree()
	local total = app.calls.size.run({ path = path.join(root, "sub") }, call())
	expect(total.bytes):to_be(#"charlie" + #"delta")
	expect(total.files):to_be(2)
	expect(total.dirs):to_be(1)
end)

test("a search finds names below a folder, and a new query ends the walk of the one before it", function()
	local root, app = tree()
	local result = app.calls.search.run({ dir = root, query = "D" }, call())
	local found = {}
	for _, entry in ipairs(result.found) do
		found[#found + 1] = entry.name
	end
	table.sort(found)
	expect(found):to_equal({ "d.txt", "deep" })
	expect(result.complete):to_be(true)
	-- The first walk is waiting for its names when the second query comes; its answer is what it had.
	local first = task.spawn(app.calls.search.run, { dir = root, query = "txt" }, call())
	local second = task.spawn(app.calls.search.run, { dir = root, query = "file" }, call())
	local ended = first:wait()
	expect(ended.complete):to_be(false)
	expect(#ended.found):to_be(0)
	local latest = second:wait()
	expect(latest.complete):to_be(true)
	expect(#latest.found):to_be(2)
end)

test("a folder that changes is told to the page that watches it", function()
	local root, app = tree()
	local told, got = pencere.task.event(), nil
	local subscription = { cancelled = false }
	function subscription:push(value)
		got = value
		told:fire()
		return true
	end
	function subscription:on_end(cleanup)
		self.ended = cleanup
	end
	app.topics.changes.run({ dir = root }, subscription)
	fs.write(path.join(root, "new.txt"), "new")
	-- The system may have told of it while the file was being written.
	if not got then
		expect(told:wait(10)):to_be(true)
	end
	expect(got.changes >= 1):to_be(true)
	subscription.ended()
end)

test("the program starts no other program and reads no words of a failure", function()
	local dir = path.join(fs.cwd(), "src/program")
	for _, entry in ipairs(fs.list(dir)) do
		local source = fs.read(path.join(dir, entry.name))
		for _, word in ipairs({ "process%.", "os%.execute", "io%.popen", "%.message", "tostring%(err" }) do
			expect(string.find(source, word)):to_be(nil)
		end
	end
end)
