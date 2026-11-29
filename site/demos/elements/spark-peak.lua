--@ size 520 220
--@ crop demo
local page = require("../_page")

-- The same use of a processor, between 20% and 35%: with the top at its largest and a little room
-- above it, the line rises to the top; with `peak(100)` it stands where a share does. A line of 12
-- values comes in from the right.
local cpu = {}
for index = 1, 30 do
	table.insert(cpu, 27 + 5 * math.sin(index / 3) + 3 * math.sin(index / 1.3))
end
local recent = { table.unpack(cpu, 19, 30) }

local function row(label, spark)
	return pencere.div():row():items_center():gap(16)
		:child(pencere.text(label):text_size(11):color("dim"):w(110))
		:child(spark:w(260):h(36))
end

return page(function()
	return pencere.div():gap(14)
		:child(row("no peak", pencere.spark(cpu, "blue")))
		:child(row("peak(100)", pencere.spark(cpu, "blue"):peak(100)))
		:child(row("12 values", pencere.spark(recent, "blue"):peak(100)))
end)
