-- Schemas: `pencere.schema`. What a call of the view is given (`params`) is checked against one
-- before the handler runs, so that a handler reads what it expects and the view that sent something
-- else is answered `bad-params`, with where it is wrong and never what was there.
--
-- A schema is a table the constructors below make; `check(schema, value)` gives the value (with
-- what is optional left as it was) or raises the failure.

local internal = ...
local limit, failure = internal.limit, internal.failure
local null, regex_new = internal.null, internal.regex_new

local schema = {}

local function make(kind, fields)
	fields = fields or {}
	fields.kind = kind
	return fields
end

-- A schema may be given as the constructor that makes it with no options: `object{ name = schema.string }`.
local function normal(value, name)
	if type(value) == "function" then
		value = value()
	end
	if type(value) ~= "table" or type(value.kind) ~= "string" then
		error(name .. " takes schemas: schema.string, schema.integer{ min = 0 }, …", 3)
	end
	return value
end

local function options_of(name, options, keys, level)
	if options == nil then
		return {}
	end
	if type(options) ~= "table" then
		error(name .. " takes a table of options", level)
	end
	for key in pairs(options) do
		if not keys[key] then
			local names = {}
			for known in pairs(keys) do
				names[#names + 1] = known
			end
			table.sort(names)
			error(name .. ": `" .. tostring(key) .. "` is not an option of it (they are " .. table.concat(names, ", ") .. ")", level)
		end
	end
	return options
end

local function bounds(name, options, level)
	for _, key in ipairs({ "min", "max" }) do
		local value = options[key]
		if value ~= nil and type(value) ~= "number" then
			error(name .. ": " .. key .. " is a number", level)
		end
	end
end

schema.string = function(options, ...)
	limit("schema.string", 1, options, ...)
	options = options_of("schema.string", options, { min = true, max = true, pattern = true }, 3)
	bounds("schema.string", options, 3)
	local pattern
	if options.pattern ~= nil then
		if type(options.pattern) ~= "string" then
			error("schema.string: pattern is the text of a regex pattern", 2)
		end
		pattern = regex_new(options.pattern)
	end
	return make("string", { min = options.min, max = options.max, pattern = pattern })
end

local function number_schema(name, kind)
	return function(options, ...)
		limit(name, 1, options, ...)
		options = options_of(name, options, { min = true, max = true }, 3)
		bounds(name, options, 3)
		return make(kind, { min = options.min, max = options.max })
	end
end
schema.integer = number_schema("schema.integer", "integer")
schema.number = number_schema("schema.number", "number")

schema.boolean = make("boolean")
schema.any = make("any")

schema.enum = function(values, ...)
	limit("schema.enum", 0, ...)
	if type(values) ~= "table" or #values == 0 then
		error("schema.enum takes the list of what it allows", 2)
	end
	return make("enum", { values = values })
end

schema.array = function(item, options, ...)
	limit("schema.array", 1, options, ...)
	options = options_of("schema.array", options, { min = true, max = true }, 3)
	bounds("schema.array", options, 3)
	return make("array", { item = normal(item, "schema.array"), min = options.min, max = options.max })
end

schema.object = function(members, options, ...)
	limit("schema.object", 1, options, ...)
	if type(members) ~= "table" then
		error("schema.object takes a table of the members and their schemas", 2)
	end
	options = options_of("schema.object", options, { strict = true }, 3)
	local checked = {}
	for name, member in pairs(members) do
		if type(name) ~= "string" then
			error("schema.object: a member is named by text", 2)
		end
		checked[name] = normal(member, "schema.object")
	end
	return make("object", { members = checked, strict = options.strict ~= false })
end

schema.map = function(value, options, ...)
	limit("schema.map", 1, options, ...)
	options = options_of("schema.map", options, { max = true }, 3)
	bounds("schema.map", options, 3)
	return make("map", { value = normal(value, "schema.map"), max = options.max })
end

schema.optional = function(inner, ...)
	limit("schema.optional", 0, ...)
	return make("optional", { inner = normal(inner, "schema.optional") })
end

schema.nullable = function(inner, ...)
	limit("schema.nullable", 0, ...)
	return make("nullable", { inner = normal(inner, "schema.nullable") })
end

schema.one_of = function(list, ...)
	limit("schema.one_of", 0, ...)
	if type(list) ~= "table" or #list == 0 then
		error("schema.one_of takes the list of the schemas it allows", 2)
	end
	local alternatives = {}
	for index, item in ipairs(list) do
		alternatives[index] = normal(item, "schema.one_of")
	end
	return make("one_of", { alternatives = alternatives })
end

schema.where = function(inner, test, ...)
	limit("schema.where", 1, test, ...)
	if type(test) ~= "function" then
		error("schema.where takes a schema and the function that tests the value", 2)
	end
	return make("where", { inner = normal(inner, "schema.where"), test = test })
end

-- ---- checking ------------------------------------------------------------------------------------

local function wrong(where, why)
	error(failure("bad-params", (where ~= "" and (where .. ": ") or "") .. why, { where = where }), 0)
end

local function here(where, key)
	if where == "" then
		return tostring(key)
	end
	return where .. "." .. tostring(key)
end

local check

-- Whether a `null` is kept where the schema is: a member that is `null` and whose schema does not say
-- so is absent.
local function accepts_null(s)
	return s.kind == "nullable" or (s.kind == "optional" and accepts_null(s.inner))
end

local function member_of(s, value)
	if value == null and not accepts_null(s) then
		return nil
	end
	return value
end

local function check_object(s, value, where)
	if type(value) ~= "table" then
		wrong(where, "must be an object")
	end
	local out = {}
	for name, member in pairs(s.members) do
		local present = member_of(member, value[name])
		if present == nil then
			if member.kind ~= "optional" then
				wrong(here(where, name), "is missing")
			end
		else
			out[name] = check(member, present, here(where, name))
		end
	end
	for name, given in pairs(value) do
		if s.members[name] == nil and s.strict and given ~= null then
			wrong(here(where, name), "is not allowed")
		end
	end
	return out
end

local function check_array(s, value, where)
	if type(value) ~= "table" then
		wrong(where, "must be a list")
	end
	local count = #value
	if s.min and count < s.min then
		wrong(where, "must have at least " .. s.min .. " items")
	end
	if s.max and count > s.max then
		wrong(where, "must have at most " .. s.max .. " items")
	end
	local out = {}
	for index = 1, count do
		out[index] = check(s.item, member_of(s.item, value[index]), here(where, index - 1))
	end
	return out
end

local function check_map(s, value, where)
	if type(value) ~= "table" then
		wrong(where, "must be an object")
	end
	local count = 0
	local out = {}
	for key, item in pairs(value) do
		count = count + 1
		if s.max and count > s.max then
			wrong(where, "must have at most " .. s.max .. " members")
		end
		if item ~= null or accepts_null(s.value) then
			out[key] = check(s.value, item, here(where, key))
		end
	end
	return out
end

function check(s, value, where)
	local kind = s.kind
	if kind == "any" then
		return value
	elseif kind == "optional" then
		if value == nil then
			return nil
		end
		return check(s.inner, value, where)
	elseif kind == "nullable" then
		if value == null then
			return null
		end
		return check(s.inner, value, where)
	elseif kind == "string" then
		if type(value) ~= "string" then
			wrong(where, "must be text")
		end
		local length = utf8.len(value)
		if length == nil then
			wrong(where, "must be text")
		end
		if s.min and length < s.min then
			wrong(where, "must have at least " .. s.min .. " characters")
		end
		if s.max and length > s.max then
			wrong(where, "must have at most " .. s.max .. " characters")
		end
		if s.pattern and not s.pattern:find(value) then
			wrong(where, "is not in the form it has")
		end
		return value
	elseif kind == "integer" or kind == "number" then
		if type(value) ~= "number" or value ~= value then
			wrong(where, "must be a number")
		end
		if kind == "integer" and value % 1 ~= 0 then
			wrong(where, "must be a whole number")
		end
		if s.min and value < s.min then
			wrong(where, "must be at least " .. s.min)
		end
		if s.max and value > s.max then
			wrong(where, "must be at most " .. s.max)
		end
		return value
	elseif kind == "boolean" then
		if type(value) ~= "boolean" then
			wrong(where, "must be true or false")
		end
		return value
	elseif kind == "enum" then
		for _, allowed in ipairs(s.values) do
			if allowed == value then
				return value
			end
		end
		wrong(where, "is not one of what is allowed")
	elseif kind == "array" then
		return check_array(s, value, where)
	elseif kind == "object" then
		return check_object(s, value, where)
	elseif kind == "map" then
		return check_map(s, value, where)
	elseif kind == "one_of" then
		for _, alternative in ipairs(s.alternatives) do
			local ok, result = pcall(check, alternative, value, where)
			if ok then
				return result
			end
			if type(result) ~= "table" or result.code ~= "bad-params" then
				error(result, 0)
			end
		end
		wrong(where, "is none of what is allowed")
	elseif kind == "where" then
		local result = check(s.inner, value, where)
		local ok, message = s.test(result)
		if not ok then
			wrong(where, type(message) == "string" and message or "is not what it must be")
		end
		return result
	end
	error("not a schema", 0)
end

-- Gives the value that fits the schema (what is optional and absent stays absent), or raises
-- `bad-params` with `where` the place that is wrong (`ids.0`), and never the value.
schema.check = function(s, value, ...)
	limit("schema.check", 1, value, ...)
	s = normal(s, "schema.check")
	return check(s, value, "")
end

-- What `serve` does with the schema of an entry: makes sure it is one, once, and checks with it.
local function verify(s, value)
	return check(s, value, "")
end

return schema, normal, verify
