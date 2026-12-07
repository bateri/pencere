-- The calls of the file browser, made on a root: what the page may ask, and nothing outside the root. The
-- program of `browse-lua` serves them; the tests call them as the page does, on a tree of their own.
--
-- It starts no other program and reads no words of a failure: what goes wrong on the machine is a table
-- with a `code`, which is passed on to the page as it is, and the few that are its own are made with `failure`.

local pencere = require("pencere")
local fs, path, schema, text, time = pencere.fs, pencere.path, pencere.schema, pencere.text, pencere.time

-- How much of a file the preview reads, and how many names a search gives at most.
local PREVIEW = 2048
local FOUND = 200

local M = {}

local function failure(code, message)
	return pencere.failure(code, message)
end

-- Makes the calls and the topics of a browser of the tree at `root`.
function M.new(root)
	root = path.normalize(path.absolute(root))
	local self = { root = root }

	-- A path the page gave, made absolute below the root: a path that leaves it is refused.
	local function inside(given)
		local full = path.normalize(path.absolute(path.expand(given) or given))
		local from = path.relative(full, root)
		if from == ".." or string.sub(from, 1, 3) == "../" then
			error(failure("denied", "that is outside the root"))
		end
		return full
	end

	-- One name of a folder, as the page shows it.
	local function describe(entry)
		local kind = entry.kind == "link" and (entry.kind_at or "other") or entry.kind
		return {
			name = entry.name,
			kind = kind,
			link = entry.kind == "link",
			size = entry.size,
			modified = time.iso(entry.modified, { utc = true }),
			mode = string.format("%04o", entry.mode),
			owner = entry.owner or tostring(entry.uid),
			hidden = entry.hidden or string.sub(entry.name, 1, 1) == ".",
		}
	end

	local calls = {}

	-- A folder: its names, folders first and the rest as a person orders them, and the folder above it
	-- where there is one inside the root.
	calls.list = {
		params = schema.object({ dir = schema.string() }),
		run = function(params)
			local dir = inside(params.dir)
			local entries = {}
			for _, entry in ipairs(fs.list(dir)) do
				entries[#entries + 1] = describe(entry)
			end
			table.sort(entries, function(a, b)
				if (a.kind == "dir") ~= (b.kind == "dir") then
					return a.kind == "dir"
				end
				return text.compare(a.name, b.name, true) < 0
			end)
			local up = dir ~= root and path.dirname(dir) or nil
			return { dir = dir, up = up, entries = entries }
		end,
	}

	-- A name changed in its folder. A name that is taken is `exists` and nothing is touched.
	calls.rename = {
		params = schema.object({ dir = schema.string(), from = schema.string(), to = schema.string() }),
		run = function(params)
			local dir = inside(params.dir)
			if params.to == "" or path.basename(params.to) ~= params.to then
				error(failure("invalid", "a name is one name, not a path"))
			end
			fs.rename(path.join(dir, params.from), path.join(dir, params.to))
			return { name = params.to }
		end,
	}

	-- A copy or a move, told how far it is; the person may give it up, and what it had made of a file
	-- is not left as a part.
	local function transfer(how)
		return {
			params = schema.object({ from = schema.string(), to = schema.string() }),
			cancel = true,
			lane = "disk",
			run = function(params, call)
				local done = how(inside(params.from), inside(params.to), {
					progress = function(progress)
						call:progress(progress.done, progress.total, progress.path)
						return not call.cancelled
					end,
				})
				return { files = done.files, bytes = done.bytes, skipped = #done.skipped }
			end,
		}
	end
	calls.copy = transfer(fs.copy)
	calls.move = transfer(fs.move)

	-- What was put in the trash, by a number that is the page's to give back.
	local trashed, count = {}, 0
	calls.trash = {
		params = schema.object({ path = schema.string() }),
		run = function(params)
			local entry = fs.trash(inside(params.path))
			count += 1
			trashed[count] = entry
			return { id = count }
		end,
	}
	calls.untrash = {
		params = schema.object({ id = schema.integer() }),
		run = function(params)
			local entry = trashed[params.id]
			if entry == nil then
				error(failure("not-found", "that was not put in the trash by this program"))
			end
			fs.untrash(entry)
			trashed[params.id] = nil
			return {}
		end,
	}

	-- The first of a file: its text, or that it is not text, and how big it is.
	calls.preview = {
		params = schema.object({ path = schema.string() }),
		run = function(params)
			local full = inside(params.path)
			local stat = fs.stat(full)
			if stat == nil then
				error(failure("not-found", "there is nothing there"))
			elseif stat.kind ~= "file" then
				error(failure("invalid", "only a file is shown"))
			end
			local head = fs.read(full, { length = PREVIEW })
			local whole, valid = text.valid(head)
			-- A cut in the middle of a letter is not a file that is not text.
			local binary = not whole and #head - valid > 3
			return {
				size = stat.size,
				binary = binary,
				text = (not binary) and string.sub(head, 1, valid) or nil,
				truncated = stat.size > #head,
			}
		end,
	}

	-- The room a folder takes with all that is in it. It goes on until it is done or given up.
	calls.size = {
		params = schema.object({ path = schema.string() }),
		cancel = true,
		run = function(params)
			local walked = fs.walk(inside(params.path), { stat = true, on_entries = function() end })
			return { bytes = walked.bytes, files = walked.files, dirs = walked.dirs }
		end,
	}

	-- A search by name below a folder. A new query ends the one before it: the walk of the first is told to
	-- stop at its next batch of names, and answers what it had found, `complete = false`.
	local latest = 0
	calls.search = {
		params = schema.object({ dir = schema.string(), query = schema.string() }),
		cancel = true,
		run = function(params, call)
			latest += 1
			local mine = latest
			local dir = inside(params.dir)
			local query = text.lower(params.query)
			local found = {}
			local complete = true
			local ok, why = pcall(fs.walk, dir, {
				stat = false,
				on_entries = function(entries)
					if mine ~= latest or call.cancelled then
						return false
					end
					for _, entry in ipairs(entries) do
						if query ~= "" and string.find(text.lower(entry.name), query, 1, true) then
							found[#found + 1] = { path = entry.path, name = entry.name, kind = entry.kind }
						end
					end
					if #found >= FOUND then
						complete = false
						return false
					end
				end,
			})
			if not ok then
				if type(why) ~= "table" or why.code ~= "stopped" then
					error(why, 0)
				end
				complete = complete and mine == latest and not call.cancelled
			end
			return { found = found, complete = complete }
		end,
	}

	-- A topic: what is in a folder changed. The page asks for the folder again.
	local topics = {}
	topics.changes = {
		params = schema.object({ dir = schema.string() }),
		run = function(params, subscription)
			local watch = fs.watch(inside(params.dir), function(changes)
				subscription:push({ changes = #changes }, { latest = true })
			end, { recursive = false })
			subscription:on_end(function()
				watch:stop()
			end)
		end,
	}

	self.calls = calls
	self.topics = topics
	return self
end

return M
