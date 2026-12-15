-- @pencere/ui, the grid: rows and columns of values, a header that stays, columns that are sized.
--
--   u:grid("result", { columns = { { key = "id", title = "id", type = "int", align = "end" }, … },
--       count = 120000, cell = function(row, column) return rows[row] and rows[row][column.key] end,
--       state = G })
--       -- select { row, column }, open { row, column }, sort { column }, resize { column, width, final },
--       -- need { first, last }, context { row, column, at }

local core = require("./core")
local look = require("./look")

local layout = pencere.layout
local alpha = pencere.alpha

local grid = {}

-- How wide a column is where nothing says: a guess of its title's length (the page cannot measure
-- text), at least this much and at most that.
local MIN_WIDTH, MAX_WIDTH, EDGE = 56, 480, 7
local CHAR = 7.4
-- How far the grid is scrolled across, in views, before its columns are made again: what was made
-- reaches a view past what is in view, so half a view is the time the host and the page have between.
local AWAY = 0.5

local function widths_of(props, state)
	local widths = {}
	local total = 0
	for index, column in props.columns do
		local width = state.widths[column.key] or column.width
		if width == nil then
			width = math.min(math.max(utf8.len(column.title or tostring(column.key)) * CHAR + 40, 96), MAX_WIDTH)
		end
		widths[index] = math.max(width, MIN_WIDTH)
		total += widths[index]
	end
	return widths, total
end

local function number_width(props, count)
	if props.numbers == false then
		return 0
	end
	return math.max(#tostring(count) * CHAR + 22, 44)
end

local function column_at(props, widths, number, x)
	local left = number
	for index, width in widths do
		if x < left + width then
			return x >= number and index or 1
		end
		left += width
	end
	return #props.columns
end

-- The columns to build with the grid scrolled `x` across: those in view and a view of them each way,
-- for the host scrolls across before the page is made again; and where the first starts. A grid
-- builds a cell for each of its rows made and each of these columns, so this is a cost a view of
-- columns more at each side of what is in view adds to every frame; it is as much as the page is
-- scrolled across before it is made again (`AWAY`) and no more.
local function columns_near(widths, number, x, view)
	local from, to = x - view, x + view * 2
	local left = number
	local first, last, start = nil, 0, number
	for index, width in widths do
		if left + width > from and left < to then
			if first == nil then
				first, start = index, left
			end
			last = index
		end
		left += width
	end
	return first or 1, last, start
end

local function rows_of(props, state, height)
	return pencere.Rows.even(props.count, height)
end

-- Scrolls the least that shows the chosen cell: down in the rows, across in the outer box.
local function reveal(u, id, props, state, cell)
	local t = u.theme
	local height = props.row_height or t.size.row
	local body = u:name(id, "body")
	local rows = rows_of(props, state, height)
	local extent = layout.scroll_extent(body)
	if extent ~= nil then
		local y = layout.scroll_offset(body)
		local to = rows:reveal(cell.row, y, extent.view)
		if to ~= y then
			layout.scroll_to(body, { y = to })
		end
	end
	if props.select == "row" then
		-- A row is chosen, not a cell: the grid stays where it is across.
		return
	end
	local widths = widths_of(props, state)
	local number = number_width(props, props.count)
	local left = number
	for index = 1, cell.column - 1 do
		left += widths[index]
	end
	local right = left + widths[cell.column]
	local across = layout.scroll_extent(id)
	if across ~= nil then
		local _, x = layout.scroll_offset(id)
		x = x or 0
		if left - number < x then
			layout.scroll_to(id, { x = math.max(left - number, 0) })
		elseif right > x + across.view_w then
			layout.scroll_to(id, { x = right - across.view_w })
		end
	end
end

-- The cell the cursor moves to from `name`, or nil where it stays.
local function moved(props, state, name, page)
	local cell = state.cursor or { row = 1, column = 1 }
	local row, column = cell.row, cell.column
	if state.cursor == nil then
		return { row = 1, column = 1 }
	end
	local rows_only = props.select == "row"
	if rows_only and (name == "left" or name == "right") then
		return nil
	end
	if name == "up" then
		row -= 1
	elseif name == "down" then
		row += 1
	elseif name == "left" then
		column -= 1
	elseif name == "right" then
		column += 1
	elseif name == "page_up" then
		row -= page
	elseif name == "page_down" then
		row += page
	elseif name == "home" and rows_only then
		row = 1
	elseif name == "end" and rows_only then
		row = props.count
	elseif name == "home" then
		column = 1
	elseif name == "end" then
		column = #props.columns
	else
		return nil
	end
	row = math.min(math.max(row, 1), math.max(props.count, 1))
	column = math.min(math.max(column, 1), #props.columns)
	if row == cell.row and column == cell.column then
		return nil
	end
	return { row = row, column = column }
end

-- The words a row is said by to a screen reader, from the values of the cells it draws (`values[first..last]`,
-- nil where a cell is not read yet): the row's number first where it has one, then each cell's words. Nil
-- where a cell is an element, whose words are the ones drawn in it; "Row N, loading" where cells are in view
-- and none is read, and "Row N" where no column is in view.
local function row_words(place, numbered, values, first, last)
	local words = {}
	if numbered then
		table.insert(words, tostring(place))
	end
	-- No column in view to read: the row has a number and nothing else to say it by.
	if first > last then
		return "Row " .. place
	end
	local read = 0
	for index = first, last do
		local value = values[index]
		if value ~= nil then
			read += 1
			if type(value) ~= "string" and type(value) ~= "number" then
				return nil
			end
			table.insert(words, tostring(value))
		end
	end
	if read == 0 then
		return "Row " .. place .. ", loading"
	end
	return table.concat(words, " ")
end

-- A grid of what a query or a table gives: `columns` are `{ key, title, type, align, width }` (`align`
-- "end" is for numbers), `count` how many rows there are, `cell(row, column)` the value of one cell as
-- words, an element, or nil where its row has not been read yet. The rows are a long list's: only
-- those near what is in view are made, and the columns the same across. The header does not scroll
-- down, and goes across with the rows; the person drags the edge of a column's name to size it
-- (`resize { column, width, final }`: `final = false` as it goes, `true` when it is let go after it went,
-- and `width` is always there; a press on the edge that does not move it says nothing: `state.widths` keeps what the
-- page has not said), and presses its name to sort (`sort { column }`: the page orders its rows and
-- says it in `state.sort = { column = key, descending = }`, which the header draws). A press on a cell
-- chooses it (`select { row, column }`), a second opens it (`open`), the right button asks for a menu
-- (`context { row, column, at }`); with the keyboard the arrow keys, page up and down, home and end (a row's
-- first and last column) go from cell to cell and enter opens. With `select = "row"` the grid chooses
-- rows, not cells: the whole row is drawn chosen, up and down and the page keys go from row to row,
-- home and end go to the first and the last row, left and right are the page's, and the actions
-- still say the column pressed. Rows it has no cell for are asked as
-- `need { first, last }` when they come into view. The width of a column is a guess of its title's
-- length until a page can measure text; give `width` or let the person size it.
--
-- To a screen reader a row is said by the words of its cells, its number first and no column's title
-- (the head says them once), and a control a cell holds (a mark, a fold button, a button) is read apart
-- from it, with its state; the row is `selected` while its cell is chosen. The words are the cells' values
-- (`tostring` of each, a cell not read yet left out) of the cells it draws, where each is words or a number;
-- a row none of whose cells is read yet is "Row N, loading", and where a cell is an element the row is
-- said by the words drawn in it, as an element's are. `row_label(row)` is the words to say a row by
-- where the page has better than its cells' (nil leaves it to them); the words in its cells that no
-- control holds and the label does not say are then read apart, after it. A column's edge is a slider
-- of the column's width, said "<title> column width", in points. As the pointer takes an edge to the
-- narrowest or the widest a column goes the reply carries a vibration, once as it gets there (not while it
-- stays): `haptic` is a ready pattern's name or a pattern of the page's own ("tick" where it says nothing),
-- `false` for none.
-- `scrollbar` is `"auto"` (the system's) or `"none"`: a grid with no bar.
local Grid = core.component("grid", {
	state = function()
		return { cursor = nil, widths = {}, sort = nil }
	end,
	check = function(props)
		if type(props.columns) ~= "table" or #props.columns == 0 then
			return "a grid has columns: grid(id, { columns = { { key =, title = } }, count =, cell = function(row, column) … end })"
		end
		if type(props.count) ~= "number" then
			return "a grid says how many rows it has: grid(id, { count = })"
		end
		if type(props.cell) ~= "function" then
			return "a grid asks for each cell: cell = function(row, column) → words, an element or nil"
		end
		if props.select ~= nil and props.select ~= "cell" and props.select ~= "row" then
			return 'a grid chooses a "cell" or a "row", not ' .. tostring(props.select)
		end
		local bad = core.scrollbar_check(props, "a grid")
		if bad then
			return bad
		end
		if props.row_label ~= nil and type(props.row_label) ~= "function" then
			return "a grid's row_label is a function (row) → the words to say the row by, or nil"
		end
		return core.haptic_check(props.haptic, "a grid")
	end,
	view = function(u, id, props, state)
		local t = u.theme
		state.widths = state.widths or {}
		local height = props.row_height or t.size.row
		local head = props.head_height or (t.size.row + 4)
		local widths, content = widths_of(props, state)
		local number = number_width(props, props.count)
		local body_name = u:part(id, "body")
		local _, x = layout.scroll_offset(id)
		x = x or 0
		local view_w = state.view_w or u.size.w
		local first_column, last_column, start = columns_near(widths, number, x, view_w)
		state.built_x = x
		local room = math.max(number + content, view_w)
		local rows = pencere.Rows.even(props.count, height)
		local body_h = math.max((state.view_h or u.size.h) - head - 1, height * 2)
		local keyboard = u:focus_within(body_name)
		local chosen = state.cursor

		local header = pencere.div():row():h(head):w(room):no_shrink():bg(t.surface):role("row"):fallback_name("Header")
		if look.in_cells() then
			-- It centres its cells' words (the cells are as tall as it is), which on the cells of a
			-- terminal makes it as many rows as the lines in its cells, one for a title and two where a
			-- column says its type: a box that centres is the nearest number of rows of the oddness of
			-- what is in it. Only there: a page that is not on cells is laid out as it always was.
			header:items_center()
		end
		-- The head of the numbers only where the rows have numbers: a box of no width still has its
		-- padding, and would put every head of a column that far to the right of its cells.
		if number > 0 then
			header:child(
				pencere.div():w(number):h_full():no_shrink():row():items_center():justify_end():pr(10):child(
					pencere.text("#"):text_size(t.text.tiny):color(t.ink_quiet)
				)
			)
		end
		for index = first_column, last_column do
			local column = props.columns[index]
			local part = u:part(id, "head", column.key)
			local sorted = state.sort ~= nil and state.sort.column == column.key
			local over = u:hovered(part)
			local cell = pencere.div()
				:press(part)
				:role("columnheader")
				:label(column.title or tostring(column.key))
				:cell_at(nil, index)
				:row()
				:items_center()
				:gap(4)
				:w(widths[index])
				:h_full()
				:px(8)
				:no_shrink()
				:bg(over and t.hover or nil)
				:motion({ seconds = t.motion, color = true })
			if sorted then
				cell:sorted(state.sort.descending and "descending" or "ascending")
			end
			if column.align == "end" then
				cell:justify_end()
			end
			local title = pencere.div():col():min_w(0):child(
				pencere.text(column.title or tostring(column.key)):weight(600):truncate("fade", look.fade(t)):color(over and t.ink or t.ink_dim)
			)
			if column.type ~= nil and column.type ~= "" then
				title:child(pencere.text(column.type):text_size(t.text.tiny):color(t.ink_quiet):truncate("fade", look.fade(t)))
			end
			-- The title and the type of a column that is set to the end stand at its end, as its cells' words do.
			if column.align == "end" then
				title:items_end()
			end
			cell:child(title)
			if sorted then
				cell:child(look.glyph(state.sort.descending and "chevron_down" or "chevron_up", 12, "accent"))
			end
			-- The edge that sizes: a handle the width of a finger on the column's right, with a line in it
			-- that shows under the pointer.
			local edge = u:part(id, "edge", column.key)
			local held = u.capture ~= nil and u.capture.mount == id and u.capture.key == column.key
			local active = u:hovered(edge) or held
			local handle = pencere.div()
				:press(edge)
				:role("slider")
				:label((column.title or tostring(column.key)) .. " column width")
				:value(string.format("%d pt", math.floor(widths[index] + 0.5)))
				:absolute()
				:inset(0, 0, 0, nil)
				:w(EDGE)
			cell:child(
				handle:child(
					pencere.div():absolute():inset(active and 0 or 8, 0, active and 0 or 8, nil):w(active and 2 or 1):bg(
						active and t.ring or alpha(t.line, 0.7)
					)
				)
			)
			header:child(cell)
		end

		local body = pencere.div():id(body_name):col():w(room):h(body_h):no_shrink():scroll():scrollbar_width(props.scrollbar or "auto"):focusable()
		body:list(rows, function(place)
			local row_part = u:part(id, "row", place)
			local line = pencere.div()
				:press(row_part)
				:role("row")
				:fallback_name("Row " .. place)
				:cell_at(place, nil)
				:selected(chosen ~= nil and chosen.row == place)
				:row()
				:items_center()
				:h(height)
				:w(room)
				:no_shrink()
			-- A row is said by the words of its cells (the number first), and the controls in its cells
			-- (a mark, a fold button) apart from it; the page's `row_label` is its name where it gives one.
			local values = {}
			for index = first_column, last_column do
				values[index] = props.cell(place, props.columns[index])
			end
			local named = props.row_label ~= nil and props.row_label(place) or nil
			if named == nil then
				named = row_words(place, number > 0, values, first_column, last_column)
			end
			if named ~= nil then
				line:label(tostring(named))
			end
			local rows_only = props.select == "row"
			if rows_only and chosen ~= nil and chosen.row == place then
				line:bg(keyboard and t.chosen or t.chosen_blurred)
			elseif u:hovered(row_part) then
				line:bg(t.hover)
			elseif place % 2 == 0 then
				line:bg(alpha("foreground", 0.025))
			end
			if number > 0 then
				line:child(
					pencere.div():w(number):h_full():no_shrink():row():items_center():justify_end():pr(10):child(
						pencere.text(tostring(place)):text_size(t.text.small):color(t.ink_quiet)
					)
				)
			end
			if start > number then
				line:child(pencere.div():w(start - number):h_full():no_shrink())
			end
			for index = first_column, last_column do
				local column = props.columns[index]
				local width = widths[index]
				local value = values[index]
				-- A cell of its own to a screen reader, in its column: it goes from cell to cell, and up
				-- and down a column, as in a table of the platform's.
				local cell = pencere.div()
					:role("cell")
					:cell_at(nil, index)
					:w(width)
					:h_full()
					:no_shrink()
					:px(8)
					:row()
					:items_center()
					:clip()
				if value == nil then
					-- Nothing to say yet: the dot is drawn, the cell is read empty (its row says it is
					-- loading).
					cell:label("")
					local dot = pencere.text("·"):color(t.ink_quiet):grow(1):min_w(0):truncate("fade", look.fade(t))
					if column.align == "end" then
						dot:align("end")
					end
					cell:child(dot)
				elseif type(value) == "string" or type(value) == "number" then
					-- The words fill the cell and are cut at its edge: no box between them and the cell.
					local words = pencere.text(value):grow(1):min_w(0):truncate("fade", look.fade(t))
					-- The words fill the cell, so it is they that stand at its end, not the cell's content.
					if column.align == "end" then
						words:align("end")
					end
					cell:child(words)
				else
					local held = pencere.div():grow(1):min_w(0):row():items_center():child(value)
					if column.align == "end" then
						held:justify_end()
					end
					cell:child(held)
				end
				if column.align == "end" then
					cell:justify_end()
				end
				if not rows_only and chosen ~= nil and chosen.row == place and chosen.column == index then
					-- The border takes a point of the padding: the words of the cell stand where they did.
					cell:bg(alpha("accent", keyboard and 0.22 or 0.12)):border(1, alpha("accent", keyboard and 0.9 or 0.45)):px(7)
				end
				line:child(cell)
			end
			return line
		end)

		local grid = pencere.div():id(id):col():grow(1):min_h(0):min_w(0):scroll():scrollbar_width(props.scrollbar or "auto"):role("table"):label(props.label or "Table"):table_size(props.count, #props.columns):child(header)
		-- A rule under the head is a row of its own on the cells of a terminal (a point is a row there),
		-- one a table has not the rows to spare: the head is told from the rows by its words alone.
		if not look.in_cells() then
			grid:child(u:rule("x"):w(room))
		end
		return grid:child(body)
	end,
	press = function(u, id, props, state, part, key, event)
		if part == "edge" then
			local widths = widths_of(props, state)
			for index, column in props.columns do
				if column.key == key then
					-- An edge pressed at a limit has not reached it by being dragged: no vibration for the push.
					local at = widths[index] <= MIN_WIDTH or widths[index] >= MAX_WIDTH * 2
					state.origin = { key = key, width = widths[index], moved = false, limited = at }
				end
			end
			return false, nil, true
		elseif part == "head" then
			return nil
		elseif part ~= "row" then
			return nil
		end
		local box = layout.bounds(u:name(id, "row", key))
		local widths = widths_of(props, state)
		local number = number_width(props, props.count)
		local column = box ~= nil and column_at(props, widths, number, event.x - box.x) or 1
		if event.button == "right" then
			state.cursor = { row = key, column = column }
			return true, { kind = "context", row = key, column = column, at = { x = event.x, y = event.y } }
		elseif event.button ~= "left" then
			return false
		end
		local was = state.cursor
		state.cursor = { row = key, column = column }
		if event.count == 2 then
			return true, { kind = "open", row = key, column = column }
		end
		if was == nil or was.row ~= key or was.column ~= column then
			return true, { kind = "select", row = key, column = column }
		end
		return true
	end,
	click = function(_, _, props, _, part, key)
		if part ~= "head" then
			return nil
		end
		return true, { kind = "sort", column = key }
	end,
	drag = function(_, _, props, state, part, key, at)
		if part ~= "edge" or state.origin == nil then
			return nil
		end
		local wanted = state.origin.width + at.dx
		local width = math.min(math.max(wanted, MIN_WIDTH), MAX_WIDTH * 2)
		local touch
		state.origin.limited, touch = core.limit_touch(state.origin.limited, wanted <= MIN_WIDTH or wanted >= MAX_WIDTH * 2, props.haptic)
		if state.widths[key] == width then
			return touch or false
		end
		state.widths[key] = width
		state.origin.moved = true
		return touch and pencere.merge(touch, true) or true, { kind = "resize", column = key, width = width, final = false }
	end,
	release = function(_, _, _, state, part, key)
		if part ~= "edge" or state.origin == nil then
			return nil
		end
		local moved = state.origin.moved
		state.origin = nil
		if not moved then
			return false
		end
		return true, { kind = "resize", column = key, width = state.widths[key], final = true }
	end,
	cursor = function(_, _, _, _, part)
		if part == "edge" then
			return "resize_horizontal"
		end
		return nil
	end,
	key = function(u, id, props, state, event, part)
		local mods = event.mods or {}
		if part ~= "body" or mods.command or mods.control or mods.alt then
			return nil
		end
		local body = u:name(id, "body")
		local extent = layout.scroll_extent(body)
		local height = props.row_height or u.theme.size.row
		local page = math.max(math.floor((extent and extent.view or 0) / height) - 1, 1)
		if event.key == "enter" and state.cursor ~= nil then
			return true, { kind = "open", row = state.cursor.row, column = state.cursor.column }
		end
		local cell = moved(props, state, event.key, page)
		if cell == nil then
			if state.cursor == nil and props.count > 0 and (event.key == "down" or (event.key == "right" and props.select ~= "row")) then
				cell = { row = 1, column = 1 }
			else
				return nil
			end
		end
		state.cursor = cell
		reveal(u, id, props, state, cell)
		return true, { kind = "select", row = cell.row, column = cell.column }
	end,
	reveal = function(u, id, props, state, part, key, event)
		-- The row `index` (from 1), or the row that is the target, scrolled into view, and the cursor moved
		-- to it (in the column it is in).
		local row = event.index
		if part == "row" then
			row = tonumber(key)
		elseif part ~= nil then
			return nil
		end
		if row == nil or row < 1 or row > props.count then
			return nil
		end
		local cell = { row = row, column = state.cursor and state.cursor.column or 1 }
		state.cursor = cell
		reveal(u, id, props, state, cell)
		return true, { kind = "select", row = cell.row, column = cell.column, how = "reveal" }
	end,
	scrolled = function(u, id, props, state, part, _, box)
		if part == nil then
			-- Across: the columns are made again where it has gone past what was made.
			if state.built_x == nil or math.abs(box.x - state.built_x) > (state.view_w or u.size.w) * AWAY then
				return true
			end
			return nil
		end
		if part ~= "body" then
			return nil
		end
		local first, last = pencere.list_window(u:name(id, "body"))
		if first == nil then
			return nil
		end
		local from, to = nil, nil
		for row = first, last do
			if props.cell(row, props.columns[1]) == nil then
				from = from or row
				to = row
			end
		end
		if from == nil or (state.asked_from == from and state.asked_to == to) then
			return nil
		end
		state.asked_from, state.asked_to = from, to
		return true, { kind = "need", first = from, last = to }
	end,
	settle = function(u, id, props, state)
		local extent = layout.scroll_extent(id)
		if extent == nil then
			return false
		end
		local again = false
		if extent.view_w ~= nil and extent.view_w ~= state.view_w then
			state.view_w = extent.view_w
			again = true
		end
		if extent.view ~= nil and extent.view ~= state.view_h then
			state.view_h = extent.view
			again = true
		end
		if state.cursor ~= nil and state.revealed ~= state.cursor then
			state.revealed = state.cursor
			reveal(u, id, props, state, state.cursor)
		end
		return again
	end,
})
grid.grid = Grid

return grid
