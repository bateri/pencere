-- The page API, part 3: what a page remembers between frames.
--
-- A page is built afresh for every frame, so what the pointer is over, where the keyboard is and
-- how far a highlight has faded are not in the elements: they are kept by name (the element's id)
-- in these, and the page reads them when it builds. How far a box is scrolled is kept by the host
-- (`pencere.layout.scroll_offset`).

local internal = ...

local layout = pencere.layout
local f32 = internal.f32
local refuse = internal.refuse
local where = internal.host.where

-- --- Highlights that come and go ---------------------------------------------------------------

-- The cubic Bézier curve of a style sheet's `cubic-bezier(x1, y1, x2, y2)` at `x`.
local function bezier(x1, y1, x2, y2, x)
	local function curve(a, b, s)
		local u = 1 - s
		return 3 * u * u * s * a + 3 * u * s * s * b + s * s * s
	end
	local low, high = 0, 1
	for _ = 1, 24 do
		local middle = (low + high) / 2
		if curve(x1, x2, middle) < x then
			low = middle
		else
			high = middle
		end
	end
	return curve(y1, y2, (low + high) / 2)
end

-- How far a move is at `t` of its time (0 to 1), along `ease`: "linear", "out" (fast at first,
-- settling: what most changes are), "in-out" or "spring" (quick, long in coming to rest). The
-- same curves the host moves an element's `motion` along.
function pencere.ease(t, ease)
	t = math.clamp(t, 0, 1)
	if ease == "linear" then
		return t
	elseif ease == "out" or ease == nil then
		return bezier(0.2, 0, 0, 1, t)
	elseif ease == "in-out" then
		return bezier(0.4, 0, 0.2, 1, t)
	elseif ease == "spring" then
		if t >= 1 then
			return 1
		end
		return 1 - (1 + 10 * t) * math.exp(-10 * t)
	end
	refuse('an ease is "out", "linear", "in-out" or "spring", not ' .. tostring(ease))
end

-- A highlight takes this long to come to full strength or to go, seconds. The levels are single
-- precision, as the engine's own are: a highlight that comes up and goes in equal steps comes
-- to exactly 0 and is forgotten, where doubles would leave a level of 1e-17 that is drawn.
local FADE_SECONDS = f32(0.12)
-- The longest step one frame may take: a frame after a long sleep moves the highlights a little,
-- not to their end, so the change is seen.
local STEP_MAX = 0.05

local Fades = {}
Fades.__index = Fades
pencere.Fades = Fades
Fades.SECONDS = FADE_SECONDS

function Fades.new()
	return setmetatable({ levels = {}, last = nil }, Fades)
end

-- Sets where `id`'s level goes (0 to 1), over `seconds` from one end to the other (a highlight's
-- 0.12 when nil). A level not known yet starts at 0 and comes up.
function Fades:to(id, target, seconds)
	target = math.clamp(target, 0, 1)
	seconds = seconds and f32(math.max(seconds, 0.001)) or FADE_SECONDS
	local fade = self.levels[id]
	if fade then
		fade.target, fade.seconds = target, seconds
	elseif target > 0 then
		self.levels[id] = { level = 0, target = target, seconds = seconds }
	end
end

-- Sets where `id`'s level goes and puts it there at once.
function Fades:snap(id, level)
	level = math.clamp(level, 0, 1)
	if level > 0 then
		self.levels[id] = { level = level, target = level, seconds = FADE_SECONDS }
	else
		self.levels[id] = nil
	end
end

-- `id`'s level now, 0 for one that is not known; along the curve `ease` where one is given
-- (`pencere.ease`): "out" comes up fast and settles.
function Fades:level(id, ease)
	local fade = self.levels[id]
	local level = fade and fade.level or 0
	if ease then
		return pencere.ease(level, ease)
	end
	return level
end

-- Whether anything is on the way to its target.
function Fades:moving()
	for _, fade in pairs(self.levels) do
		if fade.level ~= fade.target then
			return true
		end
	end
	return false
end

-- Takes the step to `now` (seconds on the application's clock). Reduce Motion puts every level
-- at its target. True while anything is still moving afterwards: the page asks for another frame.
function Fades:advance(now, reduce_motion)
	local levels = self.levels
	if not self:moving() then
		self.last = nil
		for id, fade in pairs(levels) do
			if not (fade.level > 0) then
				levels[id] = nil
			end
		end
		return false
	end
	local dt = 0
	if self.last then
		dt = math.clamp(now - self.last, 0, STEP_MAX)
	end
	for _, fade in pairs(levels) do
		local step = reduce_motion and 1 or f32(f32(dt) / (fade.seconds or FADE_SECONDS))
		if fade.level < fade.target then
			fade.level = math.min(f32(fade.level + step), fade.target)
		elseif fade.level > fade.target then
			fade.level = math.max(f32(fade.level - step), fade.target)
		end
	end
	local moving = self:moving()
	-- A level that came to rest at 0 is not kept.
	for id, fade in pairs(levels) do
		if not (fade.level > 0 or fade.target > 0) then
			levels[id] = nil
		end
	end
	self.last = moving and now or nil
	if reduce_motion then
		return false
	end
	return moving
end

-- --- A long list's arithmetic ------------------------------------------------------------------

-- Where each row of a list stands, which rows a window of it shows and how far to scroll to
-- see one. Rows are counted from 1. A page that shows a long list builds only the rows in view
-- and keeps the rest of the list's length with a spacer above and one below; which rows to build
-- as the list scrolls, and when to build them again, is `pencere.Built`'s.
local Rows = {}
Rows.__index = Rows
pencere.Rows = Rows

-- A list whose rows are `heights` high (a list of numbers).
function Rows.new(heights)
	local tops = { 0 }
	local sum = 0
	for index, height in ipairs(heights) do
		sum += math.max(height, 0)
		tops[index + 1] = sum
	end
	return Rows.from_tops(tops)
end

-- A list whose rows start where `tops` says: `tops[i]` is where row i starts, from 0, and the last
-- is where the last row ends. The table is the list's, not a copy: a page that keeps the sums of a
-- list that grows gives them as they are, and nothing is summed again.
function Rows.from_tops(tops)
	return setmetatable({ tops = tops, count = math.max(#tops - 1, 0), lead = 0, trail = 0 }, Rows)
end

-- A list of `count` rows each `height` high: as long as any list, as small as none.
function Rows.even(count, height)
	return setmetatable({ step = math.max(height, 0), count = math.max(count, 0), lead = 0, trail = 0 }, Rows)
end

-- The same list with `lead` points of room before the first row and `trail` after the last.
function Rows:padded(lead, trail)
	self.lead, self.trail = lead, trail
	return self
end

function Rows:len()
	return self.count
end

function Rows:is_empty()
	return self.count == 0
end

-- The length of the whole list, with the room around the rows.
function Rows:total()
	return self:top(self.count + 1) + self.trail
end

-- Where row `index` starts (the list's length for a row past the end).
function Rows:top(index)
	index = math.min(index, self.count + 1)
	if self.step then
		return self.lead + (index - 1) * self.step
	end
	return self.lead + (self.tops[index] or 0)
end

function Rows:height(index)
	return self:top(index + 1) - self:top(index)
end

-- How many of the rows' tops (the end of the last one among them) are before `y`, or not past it
-- where `inclusive`.
local function count_before(rows, y, inclusive)
	local low, high = 1, rows.count + 2
	while low < high do
		local middle = (low + high) // 2
		local top = rows:top(middle)
		if top < y or (inclusive and top == y) then
			low = middle + 1
		else
			high = middle
		end
	end
	return low - 1
end

-- The row at `y` from the list's start (the last row for a point past the end).
function Rows:at(y)
	if self:is_empty() then
		return nil
	end
	local after = count_before(self, y, true)
	return math.min(math.max(after, 1), self:len())
end

-- The rows that touch the window `offset .. offset + view`, `overscan` points more at each end:
-- the first and the last (the last is before the first when there are none).
function Rows:window(offset, view, overscan)
	if self:is_empty() or view <= 0 then
		return 1, 0
	end
	local from = math.max(offset - overscan, 0)
	local to = offset + view + overscan
	if from >= self:total() then
		return self:len() + 1, self:len()
	end
	local first = self:at(from)
	local last = math.min(count_before(self, to, false), self:len())
	return first, math.max(last, first - 1)
end

-- The offset that shows all of row `index` in a window of `view` points that is at `offset`
-- now: `offset` itself when the row is in view, the nearest edge otherwise. The first row is
-- shown from the start of the list and the last to its end, room around them and all.
function Rows:reveal(index, offset, view)
	local top = index == 1 and 0 or self:top(index)
	local bottom = index >= self:len() and self:total() or self:top(index + 1)
	if top < offset then
		return top
	elseif bottom > offset + view then
		return math.min(math.max(bottom - view, 0), top)
	end
	return offset
end

-- How much of a list is built beyond what is in view, in views: more the way it goes than behind
-- it, for the host scrolls what is built at once and the page builds what comes into view only a
-- frame or two later. How near the end of what is built, the way the list goes, what is in view
-- comes before the page is built again, in views: as much as comes into view while the page
-- builds, at the most a person scrolls.
local AHEAD, BEHIND, NEAR = 2, 0.5, 1
-- How much shorter than the window its rows were built for a list's window is before the list is
-- built again for it. A list is first built before its box is laid out, for a window as tall as the
-- page, and the rows made for that would be made again at every build of the page.
local SHORTER = 0.75

-- Which rows of a long list a page built, and which way the list goes: kept between frames (one
-- for each list), so that the page builds two views of rows ahead of what is in view and half a
-- view behind it, and is built again only when what is in view comes within a view of the end of
-- what was built, the way the list goes: not at every turn of the wheel, and never short of what
-- scrolling brings into view while it keeps up. `built:span` is the rows to build; `built:stale`,
-- in a `scrolled` event, whether the list's new place means building again. A page that builds its
-- list with `:list` has all of this done for it.
local Built = {}
Built.__index = Built
pencere.Built = Built

function Built.new()
	-- `first`, `last` and `count`: the rows built last, and how many the list had then. `view`:
	-- how tall the window was that they were built for. `up` and `seen`: whether the list last
	-- went up, and where it was then: the way is changed only by a move, so that the build a move
	-- asked for, at the same place, finds the way it went.
	return setmetatable({ first = nil, last = nil, count = nil, view = 0, up = false, seen = 0 }, Built)
end

local function went(built, offset)
	if offset ~= built.seen then
		built.up = offset < built.seen
		built.seen = offset
	end
end

-- Whether, with the list `rows` at `offset` in a window of `view` points, the page is to be built
-- again: what is in view is past what was built, or near its end the way the list goes, or the
-- list is not as long as it was, or its window is a good deal shorter than the one its rows were
-- built for.
function Built:stale(rows, offset, view)
	went(self, offset)
	if self.count == nil or self.count ~= rows:len() or view < self.view * SHORTER then
		return true
	end
	local top, bottom = rows:top(self.first), rows:top(self.last + 1)
	local more_above, more_below = self.first > 1, self.last < rows:len()
	if (more_above and offset < top) or (more_below and offset + view > bottom) then
		return true
	end
	local near = view * NEAR
	if self.up then
		return more_above and offset - near < top
	end
	return more_below and offset + view + near > bottom
end

-- The rows to build (the first and the last) with the list `rows` at `offset` in a window of
-- `view` points: those built last while they still hold what is in view with room, else a new
-- span around it, longer the way the list goes (and all of it the other way at an end of the list).
function Built:span(rows, offset, view)
	if not self:stale(rows, offset, view) then
		return self.first, self.last
	end
	-- Before anything is built there is no way the list goes yet: as much is built both ways.
	local before, after = AHEAD, AHEAD
	if self.count ~= nil then
		before, after = self.up and AHEAD or BEHIND, self.up and BEHIND or AHEAD
	end
	-- What would be built past an end of the list is built at the other instead: a list at its end
	-- can only go back.
	local start, finish = rows:top(1), rows:total()
	local from, to = offset - view * before, offset + view * (1 + after)
	if from < start then
		to += start - from
		from = start
	end
	if to > finish then
		from = math.max(from - (to - finish), start)
		to = finish
	end
	local first, last = rows:window(from, to - from, 0)
	self.first, self.last, self.count, self.view = first, last, rows:len(), view
	return first, last
end

-- --- A long list in a box the host scrolls -----------------------------------------------------

-- The most bytes of words a row says to the host: its limit on one text.
local WORDS_HELD = 64 * 1024

-- What is kept of each long list a page builds with `:list`, by the box's name: its `Built`, the
-- rows as they stood (`rows`), the window it was built for (`view`), the rows made (`first`,
-- `last`), its box, and whether this render built it (`seen`). For a list whose content is as wide
-- as its widest row: `content`, the name of the box that holds the rows, and `widest`, how wide the
-- widest row was that the layout has shown. A list the page stops building is forgotten.
local lists = {}
-- How tall the page is: the window of a list that has not been laid out yet.
local page_h = 0

local function list_spacer(height)
	return pencere.div():h(math.max(height, 0)):no_shrink()
end

-- How far down the list named `id`, of `rows` in a window `view` tall, is to be built: as the host
-- has it, or as the page asked since, held to the end of these rows. (Past the end is the end of
-- the rows given, not of the box as it was last laid out: a log that grew by more than the rows
-- made ahead is asked for at its new end and built there.)
local function list_offset(id, rows, view)
	local offset = internal.asked(id) or (layout.scroll_offset(id))
	return math.max(math.min(offset, rows:total() - view), 0)
end

-- Where the row of `list` keyed `key` is (from 0): where it was, `row`, then around it, as rows
-- put in before it move it; nil where the list has it no more.
local function row_keyed(list, key, row)
	local count = list.rows:len()
	for away = 0, count do
		for _, at in ipairs({ row - away, row + away }) do
			if at >= 0 and at < count and tostring(list.key(at + 1)) == key then
				return at
			end
		end
	end
	return nil
end

-- Fills the box with a long list: `rows` (a `pencere.Rows`) is where its rows stand, and `make(i)`
-- makes row i. Only the rows near what is in view are made, more of them the way the list goes
-- (`pencere.Built`), and the rest of the list's length is a spacer above them and one below. The box
-- has a name (`:id`, before `:list`), scrolls (`:scroll()`), is a column, and has no padding above
-- and no gap between its children: room above the rows is `rows:padded(lead, trail)`.
--
-- A third argument says what else the list is. `{ key = function(i) ... end, words = function(i) ...
-- end }` is for a list whose words can be selected (`:selectable()`), which needs both: `key` gives
-- row i a key of its own (a string or a number) that it keeps as rows are put before it, and `words`
-- the words row i draws, as they are copied (`pencere test` holds them against what is drawn). A
-- row that is not on the page is copied from `words`.
--
-- It also says how wide the content is: `{ content_width = "widest" }` makes it as wide as
-- the widest row the list has made (and no narrower as rows come and go), so that a row is not cut
-- and the box scrolls across to the end of it; the rows stand in a box of their own that is the
-- list's only child. `"view"` (the default) is as wide as the box.
--
-- The host scrolls the rows made at once; the page is drawn again only when what is in view comes
-- near the end of what was made (a `scrolled` event asks for the frame whatever `handle` answers),
-- when the box was laid out taller than the rows made can fill, and when it was laid out a good
-- deal shorter than the window they were made for (the page's, before the box is laid out).
--
--   pencere.div():id("log"):grow(1):min_h(0):scroll()
--       :list(pencere.Rows.even(#lines, 18), function(i) return line(lines[i]) end)
function pencere.Element:list(rows, make, options)
	if getmetatable(rows) ~= Rows then
		refuse("list takes the rows of the list (a pencere.Rows), then a function that makes row i")
	end
	if type(make) ~= "function" then
		refuse("list takes the rows of the list, then a function that makes row i, not a " .. type(make))
	end
	local id = self.meta.id
	if id == nil then
		refuse("a long list is a box with a name: give it one (:id) before :list")
	end
	if self.style.zoom then
		-- Its rows stand where the page's own points put them, and a box that zooms is scrolled
		-- and measured in the points of what it shows.
		refuse("a long list does not zoom: the box that zooms holds it (or builds its pages itself)")
	end
	-- (`:zoom` after `:list` is refused the same way.)
	if options ~= nil and type(options) ~= "table" then
		refuse("the third thing a long list takes is a table of options ({ content_width = \"widest\" }), not a " .. type(options))
	end
	local width = options ~= nil and options.content_width or "view"
	if width ~= "view" and width ~= "widest" then
		refuse('the content_width of a long list is "view" or "widest", not ' .. tostring(width))
	end
	local key, words
	if options ~= nil then
		key, words = options.key, options.words
	end
	if (key ~= nil and type(key) ~= "function") or (words ~= nil and type(words) ~= "function") then
		refuse("the key and words of a long list are functions of a row's number")
	end
	if (key == nil) ~= (words == nil) then
		refuse("a long list takes key and words together: a row's key and the words it draws")
	end
	self.listed = true
	local list = lists[id]
	if list == nil then
		list = { built = Built.new(), widest = 0 }
		lists[id] = list
	end
	-- Said again with another width, what is remembered of the rows' widths is forgotten.
	if (width == "widest") ~= (list.content ~= nil) then
		list.widest = 0
	end
	-- (The name has a character no page writes in one, so that it is no element's of the page's.)
	list.content = width == "widest" and (tostring(id) .. "\1content") or nil
	local extent = layout.scroll_extent(id)
	local view = extent and extent.view or page_h
	local first, last = list.built:span(rows, list_offset(id, rows, view), view)
	list.rows, list.view, list.first, list.last, list.box, list.seen = rows, view, first, last, self, true
	list.key, list.words = key, words
	if words ~= nil then
		self.meta.list = true
	end
	-- Where the page made it, for the mistakes found once the tree is made (`internal.lists.finish`).
	list.place = where()
	-- A spacer is as wide as the widest row was, so that the content is no narrower once the row is
	-- not made.
	local function spacer(height)
		local made = list_spacer(height)
		if list.widest > 0 then
			made:min_w(list.widest)
		end
		return made
	end
	local into = self
	if list.content ~= nil then
		-- The rows' box is as wide as its widest row and no narrower than the list's box: it stands
		-- at the start of the list's box, not stretched to it, and so is as wide as the rows want to be.
		into = pencere.div():id(list.content):col():no_shrink()
		into.style.min_width = { percent = 100 }
		self:items_start():child(into)
	end
	into:child(spacer(rows:top(first)))
	-- Where the ends of the selection are, said for those not built: all bits of the index for one
	-- that is gone.
	if words ~= nil then
		for _, stored in ipairs(internal.host.selection_ends()) do
			if stored.list == id then
				local at = row_keyed(list, stored.key, stored.row)
				if at == nil or at + 1 < first or at + 1 > last then
					local mark = pencere.div():h(0):no_shrink()
					mark.meta.row = { index = at or 0xffffffff, key = stored.key }
					into:child(mark)
				end
			end
		end
	end
	for index = first, last do
		local made = make(index)
		if words ~= nil and type(made) == "table" and made.meta ~= nil then
			-- What the row says as words, for `pencere test` to hold to what it draws: not of a
			-- row that says it cannot be held so (`words_unheld`), nor past the most a row says.
			local said = not made.meta.words_unheld and tostring(words(index)) or nil
			if said ~= nil and #said > WORDS_HELD then
				said = nil
			end
			made.meta.row = { index = index - 1, key = tostring(key(index)), words = said }
		end
		into:child(made)
	end
	into:child(spacer(rows:total() - rows:top(last + 1)))
	return self
end

-- The first and the last row the list named `id` made in the last render (the last is before the
-- first when it made none), and how tall its window is (as it was laid out, or the page before it
-- was): what a page asks its program for a window at a time, and how far a page of rows goes. Nil
-- for a box that is not a long list.
function pencere.list_window(id)
	local list = lists[id]
	if list == nil then
		return nil
	end
	return list.first, list.last, list.view
end

-- --- What is selected ----------------------------------------------------------------------------

-- The words of the rows of the long list a piece of the selection is of, from its row `first` to
-- its row `last` (from 0; the list's last where none), each cut where the selection begins or ends
-- in it; nil where a row that is an end of the selection is not in the list any more.
local function rows_of(piece)
	local list = lists[piece.list]
	if list == nil or list.words == nil then
		return nil
	end
	local count = list.rows:len()
	local first, last = piece.first, piece.last or count - 1
	if piece.starts then
		first = row_keyed(list, piece.starts.key, first)
	end
	if piece.ends then
		last = row_keyed(list, piece.ends.key, last)
	end
	if first == nil or last == nil then
		return nil
	end
	local words = {}
	for row = first, math.min(last, count - 1) do
		local said = tostring(list.words(row + 1))
		local from, to = 1, #said
		if piece.ends and row == last then
			to = math.min(piece.ends.at, to)
		end
		if piece.starts and row == first then
			from = piece.starts.at + 1
		end
		-- A row with no words of the selection puts nothing between those of the rows around
		-- it, as on the page.
		local taken = string.sub(said, from, to)
		if taken ~= "" then
			words[#words + 1] = taken
		end
	end
	return table.concat(words, piece.joined)
end

-- The words `pieces` of a selection come to, as cmd+c copies them; nil where there are none, or
-- where a row that is an end of it is gone, and nothing is selected any more.
function internal.selected(pieces)
	local out = {}
	for _, piece in ipairs(pieces) do
		local words = piece.words
		if piece.list ~= nil then
			words = rows_of(piece)
			if words == nil then
				pencere.clear_selection()
				return nil
			end
		end
		if words ~= "" then
			if #out > 0 then
				out[#out + 1] = piece.between
			end
			out[#out + 1] = words
		end
	end
	if #out == 0 then
		return nil
	end
	return table.concat(out)
end

-- What the person has selected of the page's words (`:selectable()`), as cmd+c copies it, or nil
-- where nothing is: the words on the page, and the rows of its long lists that are not, as the
-- lists say them (`words`). A page that shows its own menu offers it here: cmd+c needs no call.
function pencere.selection()
	return internal.selected(internal.host.selection())
end

-- What the page's part of the prelude asks of the long lists (`40-page.lua`).
internal.lists = {}
local list_hooks = internal.lists

-- A render of a page `height` tall begins.
function list_hooks.begin(height)
	page_h = height
	for _, list in pairs(lists) do
		list.seen = false
	end
end

-- A long list whose words can be selected says its rows' keys and words: found under `element`,
-- where `on` says whether the words of the box around can be selected. Not under an element that
-- says its lists need not (`lists_unsaid`: what a page draws inside a library's document, which
-- it did not ask to be selected): their rows that are not made are left out of a copy.
local function lacking_words(boxes, element, on)
	-- What is not an element is refused, in words of its own, as the tree is read.
	if type(element) ~= "table" or element.meta == nil or element.meta.lists_unsaid then
		return nil
	end
	if element.meta.selectable ~= nil then
		on = element.meta.selectable
	end
	local id = boxes[element]
	if id ~= nil and on then
		return id
	end
	for _, child in ipairs(element.kids) do
		local found = lacking_words(boxes, child, on)
		if found ~= nil then
			return found
		end
	end
	return nil
end

-- The render made its tree, `root`: a list it did not build is forgotten, and a box that cannot
-- hold a long list is said to be one.
function list_hooks.finish(root)
	local boxes, lacking = {}, false
	for id, list in pairs(lists) do
		if list.seen and list.words == nil and internal.selecting then
			boxes[list.box], lacking = id, true
		end
	end
	if lacking and type(root) == "table" and root.kids ~= nil then
		local id = lacking_words(boxes, root, false)
		if id ~= nil then
			error(
				lists[id].place
					.. "the long list "
					.. tostring(id)
					.. " can be selected: give it key and words (or selectable(false))",
				0
			)
		end
	end
	for id, list in pairs(lists) do
		if not list.seen then
			lists[id] = nil
		else
			local style = list.box.style
			local name = tostring(id)
			if style.overflow ~= "scroll" then
				error(list.place .. "the long list " .. name .. " is in a box that does not scroll: :scroll() it", 0)
			end
			if style.display == "grid" or style.direction == "row" then
				error(list.place .. "the long list " .. name .. " is in a box that is not a column: its rows stand one under another", 0)
			end
			if style.padding and (style.padding[1] or 0) ~= 0 then
				error(
					list.place
						.. "the long list "
						.. name
						.. " has padding above its rows: the room above them is rows:padded(lead, trail)",
					0
				)
			end
			if (style.gap_y or 0) ~= 0 then
				error(list.place .. "the long list " .. name .. " has a gap between its rows: a row's height is all of its room", 0)
			end
		end
	end
end

-- The host scrolled `boxes` ({ { id =, x =, y = }, ... }): whether a long list among them is to be
-- built again at its new place.
function list_hooks.scrolled(boxes)
	local again = false
	for _, box in ipairs(boxes) do
		local list = lists[box.id]
		if list then
			local extent = layout.scroll_extent(box.id)
			if extent then
				list.view = extent.view
			end
			again = list.built:stale(list.rows, box.y, list.view) or again
		end
	end
	return again
end

-- The page was laid out: whether a long list's window is now one the rows made do not fill, or one
-- a good deal shorter than the one they were made for.
function list_hooks.settle()
	local again = false
	for id, list in pairs(lists) do
		local extent = layout.scroll_extent(id)
		if extent then
			-- The rows are as wide as the widest of them where the box scrolls across: that width is
			-- the box of the rows' own, which no row is wider than. Where the box does not, the rows
			-- fit it, and what the box is says nothing of them.
			if list.content ~= nil and extent.content_w > extent.view_w + 0.5 then
				local at = layout.bounds(list.content)
				if at then
					-- In the points of the list: a box above it that zooms lays it out larger.
					local zoom = 1
					local path = layout.path_of(id)
					for index = 2, #path do
						local above = layout.scroll_extent(path[index])
						zoom = zoom * (above and above.zoom or 1)
					end
					list.widest = math.max(list.widest, at.w / zoom)
				end
			end
			list.view = extent.view
			again = list.built:stale(list.rows, list_offset(id, list.rows, extent.view), extent.view) or again
		end
	end
	return again
end

-- --- What the pointer and the keyboard are on ----------------------------------------------------

-- How far the pointer moves with a button held on something that can be dragged before it is
-- dragged, points: less is a click with an unsteady hand.
pencere.DRAG_START = 4

-- The remembered state of a page: what the pointer is over and has pressed, what is being
-- dragged, where the keyboard is. (How far a box is scrolled is the host's: `pencere.layout`.)
-- Every method that takes the pointer answers whether anything it keeps *changed* (a pointer moving inside the row it was already over
-- changes nothing, and no frame is drawn for it). `laid` is `pencere.layout`.
local Ui = {}
Ui.__index = Ui
pencere.Ui = Ui

-- Every `Ui` the page made that is still kept: the system's drag out of the view ends what the
-- pointer held in all of them (`internal.carried`).
local uis = setmetatable({}, { __mode = "k" })

function Ui.new()
	local ui = setmetatable({
		-- The pressable element the pointer is over, the one a button is held on, and the
		-- element the keyboard is on.
		hover = nil,
		pressed = nil,
		focus = nil,
		-- What a button went down on that can be dragged: { source =, from =, at =, target =,
		-- moving = }; and what was dragged and let go and is not yet taken.
		drag = nil,
		dropped = nil,
		-- The highlights coming and going.
		fades = Fades.new(),
	}, Ui)
	uis[ui] = true
	return ui
end

-- The pointer is at `at` (nil: it left the page). Whether the element it is over changed, or —
-- while something is dragged — whether the drag moved.
function Ui:point(laid, at)
	local changed = false
	local drag = self.drag
	if drag and at then
		local dx, dy = at.x - drag.from.x, at.y - drag.from.y
		if not drag.moving and dx * dx + dy * dy >= pencere.DRAG_START * pencere.DRAG_START then
			drag.moving = true
			changed = true
		end
		if drag.moving then
			local target = laid.drop_target(at)
			if target == drag.source then
				target = nil
			end
			changed = changed or drag.at.x ~= at.x or drag.at.y ~= at.y or drag.target ~= target
			drag.at = { x = at.x, y = at.y }
			drag.target = target
		end
	end
	local over = nil
	if at then
		over = laid.hit(at)
	end
	changed = changed or self.hover ~= over
	self.hover = over
	return changed
end

-- A button went down at `at`: the element under it is the pressed one, and the keyboard moves
-- to the nearest element around it that takes it. The element pressed.
function Ui:press(laid, at)
	local hit = laid.hit(at)
	self.pressed = hit
	self.dropped = nil
	local source = laid.drag_source(at)
	if source ~= nil then
		self.drag = {
			source = source,
			from = { x = at.x, y = at.y },
			at = { x = at.x, y = at.y },
			moving = false,
		}
	else
		self.drag = nil
	end
	local takes = {}
	for _, id in ipairs(laid.focus_order()) do
		takes[id] = true
	end
	for _, id in ipairs(laid.ids_at(at)) do
		if takes[id] then
			self.focus = id
			break
		end
	end
	return hit
end

-- The button came up at `at`. A click is a release over the element the press was on, when it was
-- not dragged: that element. What was dragged is put down (`take_drop`).
function Ui:release(laid, at)
	local drag = self.drag
	self.drag = nil
	if drag and drag.moving then
		self.pressed = nil
		local target = laid.drop_target(at)
		if target == drag.source then
			target = nil
		end
		self.dropped = { source = drag.source, target = target, at = { x = at.x, y = at.y } }
		return nil
	end
	local pressed = self.pressed
	self.pressed = nil
	if pressed ~= nil and laid.hit(at) == pressed then
		return pressed
	end
	return nil
end

-- What is being dragged, once the pointer has moved far enough for it to be a drag: { source =,
-- at = { x =, y = }, target = } — the page draws it where the pointer is and marks the target.
function Ui:dragging()
	local drag = self.drag
	if drag and drag.moving then
		return drag
	end
	return nil
end

-- What was dragged and let go since the last ask: { source =, target =, at = }. Asked once, it is
-- no longer kept.
function Ui:take_drop()
	local dropped = self.dropped
	self.dropped = nil
	return dropped
end

-- Gives up the drag under way, if there is one (the escape key). Whether there was one.
function Ui:cancel_drag()
	if self:dragging() then
		self.drag = nil
		self.pressed = nil
		return true
	end
	return false
end

-- The system's drag of what was carried out of the view is over (the `carried` event, which the
-- page need not pass on: every `Ui` is told): the pointer's moves and its release did not reach the
-- page while it went, so what the pointer held (a drag of the page's own, the element pressed) is
-- let go, nothing dropped and no click, and the element the pointer was over is not known to be that
-- any more (it moved where the system took it). Whether there was anything.
function Ui:carried()
	local was = self.drag ~= nil or self.pressed ~= nil or self.hover ~= nil
	self.drag = nil
	self.pressed = nil
	self.hover = nil
	self.dropped = nil
	return was
end

-- The prelude's: the system's drag out of the view is over; every `Ui` of the page lets go of what
-- it held. Whether any had something (the page is drawn again).
function internal.carried()
	local again = false
	for ui in next, uis do
		if ui:carried() then
			again = true
		end
	end
	return again
end

-- Puts the keyboard on `id`. Whether it moved.
function Ui:focus_on(id)
	local changed = self.focus ~= id
	self.focus = id
	return changed
end

-- Moves the keyboard to the next element that takes it (the previous one when `back`), around
-- from the last to the first. The element the keyboard is on now.
function Ui:focus_step(laid, back)
	local order = laid.focus_order()
	local count = #order
	if count == 0 then
		self.focus = nil
		return nil
	end
	local at = nil
	for index, id in ipairs(order) do
		if id == self.focus then
			at = index
			break
		end
	end
	local nextAt
	if at == nil then
		nextAt = back and count or 1
	elseif back then
		nextAt = (at - 2) % count + 1
	else
		nextAt = at % count + 1
	end
	self.focus = order[nextAt]
	return self.focus
end

-- Where a key goes: the element the keyboard is on, then the named elements around it, the
-- innermost first.
function Ui:key_path(laid)
	if self.focus == nil then
		return {}
	end
	return laid.path_of(self.focus)
end
