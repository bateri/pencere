--@ size 640 340
--@ crop demo
local page = require("../_page")

-- Two pages of a PDF, each a picture of its own with `page(n)`, and a PNG that fills its box
-- (`fit("cover")`).
local function named(picture, name)
	return pencere.div():gap(8)
		:child(picture:border(1, "border"):rounded(4))
		:child(pencere.text(name):text_size(11):color("dim"))
end

local report = "elements/assets/report.pdf"
local picture = "elements/assets/picture.png"

return page(function()
	return pencere.div():row():gap(16):items_start()
		:child(named(pencere.image(report):page(1):w(150):h(212), "report.pdf, page 1"))
		:child(named(pencere.image(report):page(2):w(150):h(212), "page 2"))
		:child(named(pencere.image(picture):w(240):h(180):fit("cover"), "picture.png"))
end)
