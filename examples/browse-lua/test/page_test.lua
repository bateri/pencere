-- The page of the browser, with the program of the app behind it: a name that is taken comes to the page
-- as `exists`, and the file stays where it was.

local pencere = require("pencere")
local test = require("pencere.test")
local expect = test.expect
local fs, path = pencere.fs, pencere.path

test("a folder is shown, opened, and a name that is taken is told", function()
	local root = fs.realpath(test.temp_dir())
	fs.write(path.join(root, "a.txt"), "alpha")
	fs.write(path.join(root, "b.txt"), "bravo")
	fs.mkdir(path.join(root, "sub"))
	fs.write(path.join(root, "sub/c.txt"), "charlie")
	local page = test.open({ args = { "--root", root }, size = { 800, 500 } })
	expect(page):to_say("a.txt")
	page:get_by_id("row sub"):click()
	expect(page):to_say("c.txt")
	page:get_by_id("up"):click()
	page:get_by_id("row a.txt"):click()
	expect(page):to_say("alpha")
	page:get_by_id("rename"):fill("b.txt")
	page:press("enter")
	expect(page):to_say("That name is taken.")
	expect(fs.read(path.join(root, "a.txt"))):to_be("alpha")
	expect(fs.read(path.join(root, "b.txt"))):to_be("bravo")
	page:shot("taken")
end)

test("a name put in the trash is gone, and the undo puts it back", function()
	local root = fs.realpath(test.temp_dir())
	-- The program has a home of its own: the trash is its `.Trash`, not the person's.
	local home = fs.realpath(test.temp_dir())
	fs.write(path.join(root, "a.txt"), "alpha")
	local page = test.open({ args = { "--root", root }, env = { HOME = home }, size = { 800, 500 } })
	page:get_by_id("row a.txt"):click()
	page:get_by_id("trash"):click()
	expect(page):to_say("Moved a.txt to the trash")
	expect(fs.exists(path.join(root, "a.txt"))):to_be(false)
	page:get_by_id("undo"):click()
	expect(page):to_say("Put it back")
	expect(fs.read(path.join(root, "a.txt"))):to_be("alpha")
end)
