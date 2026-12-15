-- The page of library-motion-lua, tested the way a person uses it: under the host with no screen, whose
-- clock the test moves (`page:advance`), looking at where things are on the way.

local test = require("pencere.test")
local expect = test.expect

local function open()
	return test.open({ size = { 700, 820 } })
end

test("a file added comes in while the others slide, and settles", function()
	local page = open()
	page:advance(0.5)
	local first = page:get_by_id("files/row/f1"):bounds().y
	page:get_by_id("add"):click()
	page:advance(0.05)
	local sliding = page:get_by_id("files/row/f1"):bounds().y
	expect(sliding > first and sliding < first + 24):to_be(true)
	page:idle()
	expect(page:get_by_id("files/row/f1"):bounds().y):to_be(first + 24)
end)

test("a bar follows its value", function()
	local page = open()
	page:advance(0.5)
	local before = page:get_by_id("bar/fill"):bounds().w
	page:get_by_id("more"):click()
	page:advance(0.08)
	local between = page:get_by_id("bar/fill"):bounds().w
	page:idle()
	local after = page:get_by_id("bar/fill"):bounds().w
	expect(before < between and between < after):to_be(true)
end)

test("a dialog answered is drawn while it goes and then it is gone", function()
	local page = open()
	page:get_by_id("ask"):click()
	page:advance(0.6)
	expect(page:get_by_text("Keep these files?"):count()):to_be(1)
	page:get_by_id("question/action/keep"):click()
	page:advance(0.08)
	expect(page:get_by_text("Keep these files?"):count()):to_be(1)
	page:idle()
	expect(page:get_by_text("Keep these files?"):count()):to_be(0)
end)
