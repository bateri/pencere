--!strict
--[[
The library an app of the `pencere` runner has: `local pencere = require("@pencere")` (an app written before
took `require("pencere")`, which gives the same).

This file is the reference. It is Luau, so an editor that reads it can complete and check what an
app writes against it, and the tests of the runner check that it says what the runner gives, name
for name: a function the runner has and this file has not (or the other way round), a key of an
options table, a method of a handle.

Everything an app runs is a task: the script itself, each call of the view, each callback. A task
that waits is suspended and the loop goes on with the others. A task is cancelled by `t:cancel()` (see
`task`): `cancelled` is raised at the wait it is in and at every wait after, so a `pcall` that
tolerates a failure cannot swallow it, and what the wait was for is let go of with it. When the
script returns (or `exit` is called) what is pending is cancelled, the app waits for that to end
(parts removed, programs gone), and then ends.

`http`'s `on_chunk` and the `progress` of `fs.remove`, `fs.copy`, `fs.move` and `worker:call` are called by the
loop itself, as plain calls and not as tasks: they do not wait. A call in one of them to a function that waits
raises, and the work that told it is stopped for that; what must wait is left to a task of its own.

What a type cannot say is said in the comment of the function:

  @yields   the function waits: the app goes on with other work meanwhile, and only the task that
            called it is held. A function with no mark answers at once, or (`@blocks`) holds the
            whole app until it answers.
  @error    the failure it raises, and the codes it raises it with.
  @param    what an argument is, where its name and type do not say it.

A failure of the machine is raised as a table `Failure` (below), whose `tostring` is the message;
the codes are a closed list, `Code`. A mistake of the one who calls (an option a function does not
read, an argument too many, a wrong kind of argument) is raised as a text that names the function
and the line, and is not a `Failure`. Paths, names, the environment and the arguments are bytes: a
name that is not UTF-8 is listed, read and written as it is, and `text.to_wire` carries it where
only text can go. Sizes are bytes, times are seconds, a time of day is seconds since 1970. The
module and its tables cannot be written to.
]]

--- What went wrong on the machine, as the code of what it was.
export type Code =
	| "not-found"
	| "exists"
	| "denied"
	| "not-a-directory"
	| "is-a-directory"
	| "not-empty"
	| "cross-device"
	| "inside"
	| "space"
	| "busy"
	| "io"
	| "timeout"
	| "cancelled"
	| "stopped"
	| "too-large"
	| "invalid"
	| "unsupported"
	| "broken-pipe"
	| "ended"
	| "bad-params"
	| "internal"
	| "database"
	| "no-host"
	| "refused"
	| "tls"
	| "closed"

--- What is raised where a function fails on the machine. `tostring` of it is `message`.
export type Failure = {
	code: Code,
	message: string,
	--- What the failure was about, as the bytes it is.
	path: string?,
	--- What the system said, where it said a number.
	errno: number?,
	--- The byte of a text at which it could not be read (`json.decode`, `regex.new`, an SQL statement; from 1).
	at: number?,
	--- What kind of the code it is, where the code has kinds: of `database`, a word as `syntax`,
	--- `constraint`, `readonly`, `busy`, `interrupted`, `cantopen`, `bind`, `error` (see `sqlite`).
	kind: string?,
}

local nothing: any = nil

local pencere = {}
local fs = {}
local path = {}
local env = {}
local os = {}
local json = {}
local hash = {}
local base64 = {}
local hex = {}
local random = {}
local gzip = {}
local image = {}
local pdf = {}
local sqlite = {}
local sys = {}
local http = {}
local net = {}
local ws = {}
local worker = {}
local url = {}
local io = {}
local text = {}
local regex = {}
local process = {}
local time = {}
local files = {}
local app = {}
local task = {}
local schema = {}
pencere.fs = fs
pencere.path = path
pencere.env = env
pencere.os = os
pencere.json = json
pencere.hash = hash
pencere.base64 = base64
pencere.hex = hex
pencere.random = random
pencere.gzip = gzip
pencere.image = image
pencere.pdf = pdf
pencere.sqlite = sqlite
pencere.sys = sys
pencere.http = http
pencere.net = net
pencere.ws = ws
pencere.worker = worker
pencere.url = url
pencere.io = io
pencere.text = text
pencere.regex = regex
pencere.process = process
pencere.time = time
pencere.files = files
pencere.app = app
pencere.task = task
pencere.schema = schema

-- ---- task ------------------------------------------------------------------------------------

--- A piece of work that goes on while others do.
export type Task = {
	--- Whether it has ended.
	done: boolean,
	--- Waits until it has ended, and gives what it returned or raises what it raised. Any number of
	--- tasks may wait for it. Cancelling the one that waits does not cancel it.
	--- @yields
	wait: (self: Task) -> ...any,
	--- Cancels it: it is raised `cancelled` at the wait it is in, or at the next. With `wait = true`
	--- this returns when it has ended (its clean-up done); otherwise at once.
	cancel: (self: Task, options: TaskCancelOptions?) -> (),
}

export type TaskCancelOptions = {
	--- Return when the task has ended. Default false.
	wait: boolean?,
}

export type TaskAllOptions = {
	--- At most this many at a time. Default: all at once.
	limit: number?,
}

export type TaskSettleOptions = {
	--- At most this many at a time. Default: all at once.
	limit: number?,
}

--- What `task.event` gives.
export type Event = {
	--- Wakes every task that waits, with the values.
	fire: (self: Event, ...any) -> (),
	--- Waits until the event is fired and gives `true` and its values; with `seconds`, `false` where
	--- they passed first (asked for, not a failure).
	--- @yields
	wait: (self: Event, seconds: number?) -> ...any,
}

export type TaskQueueOptions = {
	--- How many run at once. Default 1.
	concurrency: number?,
}

--- What `task.queue` gives: work that goes one after another (or `concurrency` at a time).
export type Queue = {
	--- Runs the function when its turn has come, first come first served, and gives what it gives or
	--- raises what it raised. A task cancelled while it waits its turn leaves the queue.
	--- @yields
	run: (self: Queue, fn: (...any) -> ...any, ...any) -> ...any,
	--- How many wait their turn, and how many have it.
	size: (self: Queue) -> (number, number),
}

export type TaskBackoffOptions = {
	--- The first wait, seconds. Default 1.
	first: number?,
	--- The longest wait. Default 30.
	longest: number?,
	--- What each wait is multiplied by to make the next. Default 2.
	factor: number?,
}

--- What `task.backoff` gives: waits that grow.
export type Backoff = {
	--- Waits what this time is; the next is longer.
	--- @yields
	wait: (self: Backoff) -> (),
	--- Makes the next wait the first.
	reset: (self: Backoff) -> (),
}

--- Runs the function with its arguments as a task, until it first waits. A failure it ends with, that
--- nobody waits for, is told in the log (a cancel is not).
function task.spawn(fn: (...any) -> ...any, ...: any): Task
	return nothing
end

--- Waits for all of them and gives what each returned (the first value). A list holds functions,
--- which are run as tasks of the call's, or tasks. The first failure cancels the rest and is raised.
--- Cancelling the one that waits cancels what the call started, and not the tasks it was given.
--- @yields
function task.all(list: { (() -> any) | Task }, options: TaskAllOptions?): { any }
	return nothing
end

--- Waits for all of them and raises nothing: `{ true, ... }` for what returned and `{ false, failure }`
--- for what failed. Cancelling the one that waits cancels what the call started.
--- @yields
function task.settle(list: { (() -> ...any) | Task }, options: TaskSettleOptions?): { { any } }
	return nothing
end

--- Waits for the first to end and gives its place in the list and what it returned (or raises what
--- it raised); the others are cancelled and waited for.
--- @yields
function task.race(list: { (() -> ...any) | Task }): (number, ...any)
	return nothing
end

--- Runs the function as a task and waits for it, for the seconds at most; where they pass first it
--- is cancelled, waited for, and `timeout` is raised. It ends only a function that waits.
--- @yields
--- @error Failure -- `timeout`
function task.timeout(seconds: number, fn: (...any) -> ...any, ...: any): ...any
	return nothing
end

--- Runs the function with no wait in it raising `cancelled`; if the task was cancelled meanwhile it is
--- raised when this returns. For what must be finished: a write, a clean-up.
function task.shield(fn: (...any) -> ...any, ...: any): ...any
	return nothing
end

--- Whether the task has been cancelled: for a loop that does not wait.
function task.cancelled(): boolean
	return false
end

--- Something tasks wait on until another wakes them.
function task.event(): Event
	return nothing
end

--- A queue that runs the work given to it one after another (or `concurrency` at a time).
function task.queue(options: TaskQueueOptions?): Queue
	return nothing
end

--- Waits that grow: each `wait` is longer than the one before, up to `longest`; `reset` starts over.
function task.backoff(options: TaskBackoffOptions?): Backoff
	return nothing
end

-- ---- schema ----------------------------------------------------------------------------------

export type SchemaStringOptions = { min: number?, max: number?, pattern: string? }
export type SchemaNumberOptions = { min: number?, max: number? }
export type SchemaArrayOptions = { min: number?, max: number? }
export type SchemaObjectOptions = { strict: boolean? }
export type SchemaMapOptions = { max: number? }

--- Text; `min` and `max` count characters, and `pattern` is the text of a `regex` pattern the value
--- must have a match of.
function schema.string(options: SchemaStringOptions?): Schema
	return nothing
end

--- A whole number.
function schema.integer(options: SchemaNumberOptions?): Schema
	return nothing
end

--- A number, at least `min` and at most `max`.
function schema.number(options: SchemaNumberOptions?): Schema
	return nothing
end

--- `true` or `false`.
schema.boolean = {} :: Schema

--- Anything.
schema.any = {} :: Schema

--- One of the values listed.
function schema.enum(values: { any }): Schema
	return nothing
end

--- A list whose items are all `item`, with at least `min` and at most `max` of them.
function schema.array(item: Schema | (() -> Schema), options: SchemaArrayOptions?): Schema
	return nothing
end

--- A table with the members listed; one that is not listed is not allowed unless `strict` is false.
function schema.object(members: { [string]: Schema | (() -> Schema) }, options: SchemaObjectOptions?): Schema
	return nothing
end

--- A table of any names whose values are all as `value` says.
function schema.map(value: Schema | (() -> Schema), options: SchemaMapOptions?): Schema
	return nothing
end

--- A member that may be absent.
function schema.optional(inner: Schema | (() -> Schema)): Schema
	return nothing
end

--- A value that may be `json.null`, which is then kept as it is: elsewhere a `null` is absent.
function schema.nullable(inner: Schema | (() -> Schema)): Schema
	return nothing
end

--- A value that is any one of the schemas.
function schema.one_of(list: { Schema | (() -> Schema) }): Schema
	return nothing
end

--- A value that is as `inner` says and for which `test` gives true, or false and the words of why.
function schema.where(inner: Schema | (() -> Schema), test: (value: any) -> (boolean, string?)): Schema
	return nothing
end

--- The value, if it is as the schema says; or raises `bad-params`, whose message says where it is wrong
--- (`ids.0`) and never what was there.
--- @error Failure -- `bad-params`
function schema.check(s: Schema | (() -> Schema), value: any): any
	return nothing
end

-- ---- the app ---------------------------------------------------------------------------------

--- The name of the app, as it was started.
pencere.name = ""

--- One option of `args.parse`.
export type ArgsOption = {
	--- A letter: `-n`.
	short: string?,
	--- `"flag"` (the default) is there or not (`true`); `"value"` takes the word after it (`--name value`,
	--- `--name=value`, `-n value`, `-nvalue`).
	takes: string?,
	--- What the usage says of it.
	help: string?,
}

--- What `args.parse` is asked to read the arguments by. The first word that is the name of a command chooses it,
--- and the words after it are read by its spec as well as by this one.
export type ArgsSpec = {
	--- The usage, instead of the one made of the rest of the spec.
	usage: string?,
	--- What the usage says of the command, where this is one.
	help: string?,
	options: { [string]: ArgsOption }?,
	commands: { [string]: ArgsSpec }?,
}

--- What `args.parse` read: the options that were given (`true` for a flag, the text for one that takes a
--- value; the last of an option given twice), the words that are neither (in order), and the name of the command
--- (`"remote add"` for a command inside a command).
export type ArgsResult = {
	options: { [string]: string | boolean },
	positionals: { string },
	command: string?,
}

--- The arguments the app was started with, as bytes, and the reader of them. A built app takes `--log FILE` itself,
--- wherever it comes among them, until a `--`; the first `--` ends the options the runner reads and is not in the list.
export type Args = {
	[number]: string,
	--- Reads the arguments by the spec. A line that is wrong (an option the spec does not have, a value that
	--- is missing, a word that is no command where the spec has commands) says why and prints the usage on the
	--- standard error, and ends the app with the status 2; `-h` and `--help` print the usage on the standard
	--- output and end it with 0, unless the spec has an option of that name.
	--- @error string -- a spec that is not a table
	parse: (spec: ArgsSpec) -> ArgsResult,
}
pencere.args = {} :: Args

--- Ends the app with this status (0 unless told), once what is pending has been cancelled and has
--- ended. It does not return.
--- @error string -- the status is not a whole number from 0 to 255
function pencere.exit(code: number?) end

--- Makes a failure of the app's own, with the words and the fields it says. `tostring` of it is the
--- message, and a call of the view that raises one answers the view with its code.
--- @param fields More fields of the failure; `code` and `message` are not replaced by them.
function pencere.failure(code: string, message: string, fields: { [string]: any }?): any
	return nothing
end

-- ---- the view --------------------------------------------------------------------------------

--- One of the views `serve` may show, in the order the app prefers them.
export type ViewSpec = {
	--- `"lua"` is a page of the kit, drawn by the terminal; `"web"` is a web page.
	kind: string,
	--- The page of a `"lua"` view, a path in the packed app.
	page: string?,
	--- The directory of the assets of a `"lua"` view.
	assets: string?,
	--- The directory of a `"web"` view.
	dir: string?,
}

--- What a web page may reach: origins (`connect`, `resources`, `frames`, `base`) and what it may ask
--- for (`permissions`: `"camera"`, `"microphone"`, `"geolocation"`, `"clipboardWrite"`).
export type Access = {
	connect: { string }?,
	resources: { string }?,
	frames: { string }?,
	base: { string }?,
	permissions: { string }?,
}

--- A picture of the app, for a background.
export type Icon = {
	--- A file of the app: `"assets/icon-32-dark.png"`.
	file: string,
	--- `"dark"` or `"light"`; none for either.
	theme: string?,
}

--- The terminal the app runs in, as it named itself.
export type Host = {
	--- The product's name in lower case (`"bateri"`), to be compared as it is.
	name: string,
	--- The terminal's own text, to be compared for equality only.
	version: string,
}

--- What a call of the view is given, besides its parameters.
export type Call = {
	method: string,
	--- Whether the view gave the call up (or is over). The handler of a call that is `cancel = true` is
	--- cancelled as well.
	cancelled: boolean,
	--- Tells the view how far the call is, with a note.
	progress: (self: Call, done: number, total: number?, note: string?) -> (),
	--- Runs the function when the view gives the call up (at once, if it has).
	on_cancel: (self: Call, hook: () -> ...any) -> ...any,
}

export type SubscriptionPushOptions = {
	--- Does not wait for the terminal, and replaces a value that is still waiting to go: for what
	--- is only worth its latest value (a position, a progress).
	latest: boolean?,
}

--- What a topic of the view is given: the subscription it feeds.
export type Subscription = {
	topic: string,
	--- Whether the view ended the subscription (or is over).
	cancelled: boolean,
	--- Sends the view a value, in the order of the pushes, and returns whether it was sent: `false`
	--- once the subscription is over. Waits while the terminal is behind (the app goes on with other
	--- work meanwhile); `latest` does not wait. A value the terminal does not take in one message
	--- raises `too-large`.
	--- @yields
	--- @error Failure -- `too-large`, `invalid`
	push: (self: Subscription, value: any, options: SubscriptionPushOptions?) -> boolean,
	--- Ends the subscription from the app's side: the view is told with the failure, `ended` where
	--- there is none, and nothing more is pushed.
	close: (self: Subscription, failure: { code: string, message: string? }?) -> (),
	--- Runs the function when the subscription ends: the view cancelled it, or is over.
	on_end: (self: Subscription, cleanup: () -> ...any) -> ...any,
}

--- A schema: what a value must be, made by the constructors of `schema`.
export type Schema = { kind: string }

--- What a call of the view is, besides a function: the handler and what is asked of the call.
export type ServeCallOptions = {
	--- The handler, given the checked parameters and the call.
	run: (params: any, call: Call) -> ...any,
	--- What the parameters must be: the view whose call is not so is answered `bad-params`, with where
	--- it is wrong and never what was there. A `null` is absent unless the schema says `nullable`.
	params: Schema | (() -> Schema) | nil,
	--- The handler's task is cancelled when the view gives the call up. Default false: it runs to its end.
	cancel: boolean?,
	--- The calls of one lane run one after another, in the order the view made them.
	lane: string?,
}

--- What a topic of the view is, besides a function.
export type ServeTopicOptions = {
	--- The handler, given the checked parameters and the subscription; it is cancelled when the
	--- subscription ends.
	run: (params: any, subscription: Subscription) -> ...any,
	params: Schema | (() -> Schema) | nil,
}

export type ServeOptions = {
	--- What a web page may reach.
	access: Access?,
	--- The directory of the assets of the page.
	assets: string?,
	--- What the view may ask, by name: each is a function `(params, call: Call) -> value` (a value, or
	--- `error({ code =, message = })`), or a table of `ServeCallOptions`. (Typed `any` in the entries: the checker
	--- takes no table whose members are a function or a table, and refuses what is right.)
	calls: { [string]: any }?,
	--- Runs, once the terminal is the shell's again, where the view cannot be shown: the app's text.
	fallback: ((outcome: ServeOutcome) -> ...any)?,
	--- For a program in a pipeline: the view is shown on the controlling terminal, and stdin and
	--- stdout stay the data's.
	filter: boolean?,
	--- The picture of the app, a file of it.
	icon: string?,
	--- Pictures for each background and size.
	icons: { Icon }?,
	--- Called with the terminal when it is first known, and again when another one is.
	on_host: ((host: Host) -> ...any)?,
	--- The page of the kit, a path in the packed app.
	page: string?,
	--- The name of the program, as the terminal shows it.
	program: string?,
	--- What the app takes while it runs: `"url"`, `"file"`, `"folder"`. The view subscribes to the
	--- topic `pencere.take` and is pushed each thing the terminal hands the app: `{ url = }`,
	--- `{ file =, line =, column = }` or `{ folder = }`.
	takes: { string }?,
	--- The title of the view.
	title: string?,
	--- What the view may subscribe to, by name.
	--- Each is a function `(params, subscription: Subscription)` or a table of `ServeTopicOptions`.
	topics: { [string]: any }?,
	--- Draw the page as pictures in the terminal the app was started in where it speaks the Kitty
	--- graphics protocol. Default true; `false` keeps it from that.
	tui: boolean?,
	--- The views, in the order preferred. Told none of `page`, `web` and `views`, `serve` shows what
	--- the app has in `view/`.
	views: { ViewSpec }?,
	--- A web page, the directory of it.
	web: string?,
}

--- How `serve` ended.
export type ServeOutcome = {
	--- Whether a view was shown.
	shown: boolean,
	--- The status the app is to end with.
	status: number,
	--- Where `shown`: `"user"`, `"view"`, `"program"`, `"error"`, `"signal"`, `"terminal"` or `"other"`.
	ended: string?,
	--- Where not `shown`: `"no-tty"`, `"no-host"`, `"no-common-version"`, `"no-common-view"`,
	--- `"refused"`, `"failed"`, `"timeout"`, `"interrupted"` or `"other"`.
	reason: string?,
	--- The signal that ended it, where it was one.
	signal: string?,
	code: string?,
	message: string?,
	--- The kind of the view shown.
	kind: string?,
	--- The version of the terminal's answer.
	version: string?,
}

--- Shows the view and waits until it is over. A terminal that has no view to show is not an error:
--- `shown` is false and says why. A page that fails is shown again from the start, once in a minute.
--- @yields
--- @error string -- an option `serve` does not read, or a view is already shown
function pencere.serve(options: ServeOptions): ServeOutcome
	return nothing
end

--- Ends the view the app is showing, from the app's side; `serve` then returns, with `ended` being
--- `"program"`. Whether there was a view to close. Asked in a call of the view, it is done once that
--- call's answer has gone, so that the answer reaches the page.
function pencere.close_view(): boolean
	return false
end

--- The terminal the app runs in, or nil where it named none, where no pencere terminal answered, and
--- while no view is served. It changes when another terminal starts the view again: ask when you
--- need it. What a terminal can do is for its features to say, never its name.
function pencere.host(): Host?
	return nothing
end

--- Names what the view shows: the terminal titles its pane `{program} · {title}`, `program` being
--- `serve`'s; nil asks the program's name back. Said before `serve`, it is written once a view is
--- shown; with no view nothing is written. The page says its own with `pencere.title`, and the last
--- one said stands. The title the terminal had is given back when the app ends.
--- @error string -- the title is not text
function pencere.title(title: string?) end

export type StatusOptions = {
	--- `"idle"`, `"working"`, `"blocked"` (it cannot go on until the person acts), `"done"` (a result
	--- not seen yet) or `"error"`.
	state: string,
	--- How far it has got, 0 to 100.
	percent: number?,
	--- What the work is called; a longer one than 192 bytes is cut.
	text: string?,
	--- Which of the app's works: a path of names of letters, digits and `_ . + -` (`"build/test"`);
	--- none for the app itself.
	id: string?,
}

--- Says what the app is doing, for the terminal to show while the person looks elsewhere; nil takes
--- back all of it. It is written while a view is shown, and only when it changes. When the app ends
--- what is idle, working or blocked is taken back; `done` and `error` stay with the terminal. The page
--- says its own with `pencere.status`; for one `id` the last to speak stands, and what a page left
--- working or blocked goes with the page.
--- @error string -- a state that is none of the five, a value of another kind, or an option it does
--- not read
function pencere.status(status: StatusOptions?) end

export type HandoffOptions = {
	argv: { string }?,
	cwd: string?,
	env: { [string]: string }?,
}

--- What a program that was handed the terminal ended with.
export type HandoffResult = {
	code: number?,
	signal: string?,
	--- Whether the view is shown again.
	view: boolean,
	--- Where not `view`: why (`"timeout"`, `"failed"`, `"interrupted"`, …).
	reason: string?,
}

--- Gives the terminal to a program and takes it back when it ends: the view is closed, the program
--- runs in the foreground as a shell runs a command, and then the same `serve` shows its view again.
--- With no view up the program runs all the same. The task that asked waits, and the app goes on.
--- @yields
--- @param argv The program and its arguments, or the options with `argv` in them.
--- @error Failure -- `not-found`, `denied`, `io` where the program could not run; `unsupported` where
--- the terminal cannot close a view for the program; `busy` where it is lent already or the view cannot
--- be closed now
function pencere.handoff(argv: { string } | HandoffOptions): HandoffResult
	return nothing
end

-- ---- files beside the view's bundle ----------------------------------------------------------

export type FilesReceiveOptions = {
	--- Replace what is at `to`. Without it a file there raises `exists`.
	replace: boolean?,
	--- Where the terminal handed the page the file (a program on the person's machine): the file is
	--- copied from there, and no byte of it crosses the terminal. Needs `size`.
	path: string?,
	--- Told how many bytes have come; answering `false` gives the receiving up.
	progress: ((bytes: number) -> boolean?)?,
	--- The size the page says the file at `path` has.
	size: number?,
}

export type FilesReceiveFolderOptions = {
	--- Where the terminal handed the page the folder (a program on the person's machine): the tree is
	--- copied from there where the program can show it reads the person's files, and no byte of it
	--- crosses the terminal.
	path: string?,
	--- Told how far the folder has come, before each entry and between the pieces of a file;
	--- answering `false` gives the folder up.
	progress: ((far: FilesFolderProgress) -> boolean?)?,
}

--- How far a folder being received has come.
export type FilesFolderProgress = {
	--- Files that are in.
	files: number,
	--- Bytes of files that are in, those of the file that is coming included.
	bytes: number,
	--- Files the terminal has listed so far, and their bytes where it said them.
	listed_files: number,
	listed_bytes: number,
	--- The listing is at its end: the two above are the folder's.
	listed_all: boolean,
}

export type FilesSendOptions = {
	--- Told how many bytes have gone; it cannot stop the saving.
	progress: ((bytes: number) -> ...any)?,
}

export type FilesSendFolderOptions = {
	--- Told how many bytes of files are out so far; answering `false` gives the folder up.
	progress: ((bytes: number) -> boolean?)?,
}

--- What the folder has that did not go, and why.
export type FilesLeftOut = {
	--- Where in the folder it is: names joined with `/`.
	path: string,
	--- `"unreadable"` (not allowed to read it, it went away or changed), `"special"` (a socket, a pipe
	--- or a device), `"name"` (the terminal does not take its name or its link's target), or the
	--- terminal's own code for what it refused (`"exists"`, `"link"`, `"io"`, …).
	reason: string,
}

--- What a folder came to once the terminal gave it its name.
export type FilesSentFolder = {
	--- The bytes of the files that went.
	bytes: number,
	files: number,
	--- The folders made inside it, empty ones among them.
	folders: number,
	--- The links made, as links.
	links: number,
	--- What did not go, in the order the walk met it.
	left_out: { FilesLeftOut },
}

--- Receives the folder the person gave (the `handle` of an entry of a `files` event that is a folder,
--- `pencere.has("element.carry_folders")` and a terminal that lists `folder-read`) into `to`: the tree
--- is built in a hidden folder beside it and given its name when whole, in one step; a `to` that is
--- taken raises `exists` and nothing is read. Where `path` (what the page was handed with the folder)
--- is one the program can show it reads, the tree is copied from there; any other way, it is read from
--- the terminal. What cannot be read or made is left out and listed in `left_out`, those the terminal
--- says it left out too; the rest of the folder lands, a link as a link, never followed. A `progress`
--- that answers `false` gives the folder up (nothing is kept) and `ended` is raised.
--- @yields
--- @error Failure -- `exists`, `ended`, `io` where `to` cannot be written in, `handle` or `gone` where
--- the folder is no more, `unsupported` for a terminal that does not list `folder-read`
function files.receive_folder(handle: any, to: string, options: FilesReceiveFolderOptions?): FilesSentFolder
	return nothing
end

--- Lets go of a `handle` of a file or a folder the person gave, and of the files opened of the
--- folder: the terminal drops what it holds for them and refuses them from then on. Nothing is
--- answered; a terminal that does not list `folder-read` is told nothing.
function files.forget(handle: any)
end

--- Gives the view a file to draw, read once, and returns the name it draws it by (`"sha256:…"`),
--- once the terminal holds it. A file the view has already is not sent again.
--- @yields
--- @error Failure -- the terminal's own code, `unsupported` before the view is up, `ended`, `io`
function files.attach(path: string): string
	return nothing
end

--- As `attach`, for bytes the app has.
--- @yields
--- @error Failure -- as `attach`
function files.attach_data(bytes: string): string
	return nothing
end

--- Lets the view go of a name `attach` gave.
function files.detach(name: string) end

--- Receives the file the person gave the view (the `handle` its page passed on) into `to`, and
--- returns its size. It is written beside `to` and given its name at the end; a part that is not
--- finished is deleted. Make `to` of `files.safe_name`.
--- @yields
--- @error Failure -- the terminal's own code, `ended`, `io`, `exists`
function files.receive(handle: any, to: string, options: FilesReceiveOptions?): number
	return nothing
end

--- Writes the file `from` to the place the person chose in the Save panel, and returns its size once
--- the terminal has saved it.
--- @yields
--- @error Failure -- the terminal's own code, `ended`, `io`
function files.send(handle: any, from: string, options: FilesSendOptions?): number
	return nothing
end

--- Writes the folder `from` to the place of a folder an application that takes folders asked the
--- terminal for (the `handle` the page was told, `pencere.has("element.carry_folders")`): the tree is
--- walked in order, a folder made before what is in it, each file sent by the handle the terminal
--- makes for it, a link made as a link by the target it has (never followed or read), and the folder
--- ended last, when the terminal gives it its name in one step. `from` is a folder, not a link to one.
--- What cannot be read or sent (a file you may not read, a socket, a name the terminal does not take)
--- is left out and listed in `left_out`; the rest of the folder lands. A `progress` that answers
--- `false` gives the folder up (it is not left half there), and `ended` is raised; it is asked before
--- each entry and before the folder is ended, with the bytes of files sent so far (the same number
--- more than once), and between the pieces of a file that goes by messages.
--- @yields
--- @error Failure -- the terminal's own code (`handle`, `space`, `cancelled`, … when the folder is
--- stopped), `ended`, `io` when `from` is not a folder or cannot be listed, `unsupported` for a terminal
--- that does not make the place of a folder
function files.send_folder(handle: any, from: string, options: FilesSendFolderOptions?): FilesSentFolder
	return nothing
end

--- Says where, on this machine, the file or folder of a `handle` is, when the terminal asked for it
--- (its page was told `lending`, `pencere.has("element.carry_lends")`): `path` is absolute. The
--- terminal hands it, with the mark this makes of what is at the path now, to the view the person
--- carried it to, if the two programs are on one machine (`files.is_lent` says it for the one that
--- receives). Nothing is sent when the terminal does not list `lend`.
--- @yields
--- @error Failure -- the terminal's own code (`handle`, `invalid`), `ended`, `io` when nothing is at
--- the path, `unsupported` for a terminal that does not ask for paths
function files.lend(handle: any, path: string): boolean
	return false
end

--- Whether `path` is what the program whose `here` token is `token` lent, with the `mark` it lent
--- it with: that program reads its pipe on this machine, by this account, and what is at the path
--- now has the mark. Anything else is a `false`, and the file comes by its bytes (`files.receive`
--- with the `handle`). It does not wait, and never raises for a path that is not there.
function files.is_lent(path: string, mark: string, token: string): boolean
	return false
end

--- Writes the bytes to the place the person chose in the Save panel, and returns their count once the
--- terminal has saved them.
--- @yields
--- @error Failure -- the terminal's own code, `ended`, `io`
function files.send_data(handle: any, bytes: string): number
	return nothing
end

--- The name the person gave, with nothing a path could be made of.
function files.safe_name(name: string): string
	return nothing
end

-- ---- the files the app came with -------------------------------------------------------------

--- Reads a file the app came with, by its path in the packed app (`"assets/icon.png"` is
--- `src/assets/icon.png`): from the directory the app is run from, inside the executable when it was
--- built. `fs.read` reads the machine's.
--- @error Failure -- `not-found`
function app.read(path: string): string
	return nothing
end

--- Whether the app came with a file at the path (as `app.read` takes it).
function app.exists(path: string): boolean
	return false
end

--- The names in a directory of the app (`""` is the top of it).
function app.list(dir: string): { string }
	return nothing
end

export type AppDirOptions = {
	--- Make the folder (and those above it) where it is not there, for the person only. Default false: the path
	--- is told and nothing is made.
	make: boolean?,
}

--- Where the app keeps what it keeps for the person: `"config"`, `"data"`, `"cache"` or `"state"`, named by
--- the app below the folder `XDG_CONFIG_HOME`, `XDG_DATA_HOME`, `XDG_CACHE_HOME` or `XDG_STATE_HOME` says
--- (where it is set to a path from the root), else `~/.config`, `~/.local/share`, `~/.cache` or
--- `~/.local/state`, on a Mac too. Nil where there is no home folder. The folder is made only by `make`.
--- @error string -- another kind
--- @error Failure -- `denied`, `not-a-directory`, `io`: from making the folder
--- @yields
function app.dir(kind: string, options: AppDirOptions?): string?
	return nothing
end

--- The release the app was made for (`pencere dist 1.2.3` gives it): nil where it was made for none, as an app
--- that is run from its directory.
app.version = nil :: string?

--- The words that start this app again from a shell: its own file where it was built, the command that runs
--- it where it is run from its directory.
function app.command(): { string }
	return nothing
end

-- ---- fs --------------------------------------------------------------------------------------

--- What a file is: `"file"`, `"dir"`, `"link"` (a link that is not followed) or `"other"`.
export type Kind = string

--- What the system says of a file. Times are seconds since 1970.
export type Stat = {
	kind: Kind,
	--- Bytes.
	size: number,
	--- Bytes the file takes on the disk, which is not its size (a file with holes, a block that is not full).
	allocated: number,
	modified: number,
	--- Where the file system keeps it; nil where it does not.
	created: number?,
	accessed: number,
	--- The twelve permission bits, as a number (`tonumber("644", 8)`), without the kind of the file.
	mode: number,
	uid: number,
	gid: number,
	--- The names the system has for them, where it has.
	owner: string?,
	group: string?,
	--- The number of names the file has.
	links: number,
	inode: number,
	device: number,
	--- The system's own flag (macOS `UF_HIDDEN`), which is not a name that starts with a dot.
	hidden: boolean,
}

--- What a listing says of each name. With `stat = false` it is `name`, `kind`, and for a link `target` and
--- `kind_at` only.
export type Entry = Stat & {
	--- The bytes of the name.
	name: string,
	--- Where a link points, as written.
	target: string?,
	--- What a link points at; nil for a link to nothing.
	kind_at: Kind?,
}

--- How much room a file system has, in bytes.
export type Space = {
	total: number,
	free: number,
	--- What this person may use.
	available: number,
}

export type Change = {
	path: string,
	--- `"created"`, `"modified"`, `"removed"`, `"renamed"` or `"other"`; `"lost"` where the system dropped
	--- changes it had not told (`path` is then the directory that was watched, or the one to look at again).
	kind: string,
	dir: boolean,
}

export type FsReadOptions = {
	--- Where to start, in bytes. Default 0.
	offset: number?,
	--- At most this many bytes. Default: to the end.
	length: number?,
}

export type FsWriteOptions = {
	--- Write under a name of its own beside the place and rename it at the end, so that what is read is
	--- the old file or the new and never half; what is replaced keeps its mode. `false` writes in place:
	--- the file keeps its inode, its owner and its other names. Default true.
	atomic: boolean?,
	--- Write through a link. `false` replaces the link. Default true.
	follow: boolean?,
	--- The permission bits a new file has; a file that is replaced keeps its own unless it is told.
	mode: number?,
	--- Have the system store the file before the function returns. Default false.
	sync: boolean?,
}

export type FsCreateOptions = {
	--- The permission bits. Default `0o666` less what the person's mask takes away.
	mode: number?,
}

export type FsListOptions = {
	--- Give the whole `Stat` for each name. `false` gives `name` and `kind`. Default true.
	stat: boolean?,
	--- Give the stat of what a link points at. Default false: the link's own.
	follow: boolean?,
	--- Give the names that start with a dot and the ones the system flags. Default true.
	hidden: boolean?,
}

export type FsMkdirOptions = {
	mode: number?,
	--- Make the ones above it too, and take a directory that is there. Default true.
	parents: boolean?,
	--- Raise `exists` where the last name is taken. Default false.
	exclusive: boolean?,
}

export type FsRemoveOptions = {
	--- Also what is inside a directory. Default false: a directory with something in it is `not-empty`.
	recursive: boolean?,
	--- Told `{ files, done, path }` as it goes, the latest and never waited for; answering `false` ends
	--- it with `stopped`.
	progress: ((progress: { files: number, done: number, path: string }) -> boolean?)?,
}

export type FsRenameOptions = {
	--- Replace what is at `to`. Without it a name that is taken raises `exists` and nothing changes.
	replace: boolean?,
}

export type FsSymlinkOptions = {
	--- Replace what is at the path, in one step. Default false: `exists`.
	replace: boolean?,
}

export type FsLinkOptions = {
	--- Replace what is at `to`, in one step. Default false: `exists`.
	replace: boolean?,
}

export type FsTouchOptions = {
	--- Seconds since 1970. Default now.
	modified: number?,
	accessed: number?,
}

export type FsCopyOptions = {
	--- Replace what is at `to`: a file by the one copied, and a folder that is there is filled. Without it a
	--- name that is taken raises `exists` before anything is written.
	replace: boolean?,
	--- Told `{ done, total, files, path }` (bytes done, bytes in all, files finished, the file it is in) as it
	--- goes, the latest and never waited for; answering `false` ends it with `stopped`.
	progress: ((progress: CopyProgress) -> boolean?)?,
}

export type FsMoveOptions = {
	--- As for `fs.copy`.
	replace: boolean?,
	--- As for `fs.copy`: told `{ done, total, files, path }`; answering `false` ends it with `stopped`.
	progress: ((progress: CopyProgress) -> boolean?)?,
}

export type CopyProgress = {
	done: number,
	total: number,
	files: number,
	path: string,
}

--- What was passed over, and why: a folder or a file that could not be read.
export type Skipped = {
	path: string,
	code: string,
}

--- What a copy or a move did.
export type Copied = {
	--- Files and links that were made. A move on the same file system renames and copies nothing: 0.
	files: number,
	--- Bytes written. 0 for a rename.
	bytes: number,
	skipped: { Skipped },
}

export type FsWalkOptions = {
	--- How many folders down. Default: all of them (`1` is what `fs.list` gives).
	depth: number?,
	--- Give the names that start with a dot and the ones the system flags. Default true.
	hidden: boolean?,
	--- Go into a link to a folder (one that leads back into a folder the walk is in is not entered twice).
	--- Default false: a link is an entry and nothing more.
	follow: boolean?,
	--- Names left out, and what is in a folder that is left out: `*` is what is in one name, `**` what may
	--- cross a slash, `?` one byte. A glob with a slash is matched against the path from `dir`.
	ignore: { string }?,
	--- Give the whole `Stat` for each entry. `false` gives `path`, `name` and `kind`. Default true.
	stat: boolean?,
	--- Given the entries as they are read, in batches and in order, and never held for; answering `false`
	--- ends the walk with `stopped`. The result has no `entries` then.
	on_entries: ((entries: { WalkEntry }) -> boolean?)?,
}

--- What a walk found: `path` is where it is (with `dir` in front), `name` the last of it.
export type WalkEntry = Stat & {
	path: string,
	name: string,
}

export type Walked = {
	--- All of them, in the order they were read; nil where `on_entries` was given.
	entries: { WalkEntry }?,
	files: number,
	dirs: number,
	bytes: number,
	skipped: { Skipped },
}

export type FsOpenOptions = {
	--- The permission bits of a file that is made. Default `0o666` less what the person's mask takes away.
	mode: number?,
	--- With `"w"` (and `"a"`): raise `exists` where the name is taken, in one step. Default false.
	exclusive: boolean?,
}

--- A file the app has open. Its calls wait, and are done one after the other in the order they were made.
export type File = {
	--- Up to `n` bytes (default 1 MiB), at least one; nil at the end. What a pipe has given is what it gives.
	--- @yields
	read: (self: File, n: number?) -> string?,
	--- The next line without its end (`\n` or `\r\n`); nil at the end.
	--- @yields
	read_line: (self: File) -> string?,
	--- @yields
	write: (self: File, data: string) -> (),
	--- Where the file is now. `whence` is `"set"` (the default), `"cur"` or `"end"`.
	--- @yields
	seek: (self: File, offset: number?, whence: string?) -> number,
	--- To `size`, or to where the file is.
	--- @yields
	truncate: (self: File, size: number?) -> (),
	--- The system has stored it.
	--- @yields
	sync: (self: File) -> (),
	--- @yields
	stat: (self: File) -> Stat,
	--- The calls after raise `invalid`.
	--- @yields
	close: (self: File) -> (),
}

--- An advisory lock on a file, held until `release` or until nothing refers to it.
export type Lock = {
	--- Whether it was held.
	release: (self: Lock) -> boolean,
}

--- Where a file went when it was trashed: `path` is where it is now, `from` where it was.
export type Trashed = {
	path: string,
	from: string,
}

export type FsWatchOptions = {
	--- Also the directories below. Default true.
	recursive: boolean?,
}

--- What watches a directory.
export type Watch = {
	--- Stops it; whether it was watching.
	stop: (self: Watch) -> boolean,
	active: (self: Watch) -> boolean,
}

--- The bytes of the file; a path that is not absolute is from `fs.cwd()`. It reads to the end of the
--- file (a file the system makes up says its size is 0 and has bytes all the same), and what it reads from
--- a FIFO is what a writer gives. Waits.
--- @yields
--- @error Failure -- `not-found`, `denied`, `is-a-directory`, `cancelled`, `io`
function fs.read(path: string, options: FsReadOptions?): string
	return nothing
end

--- Writes the file whole, replacing what was there (the one function that replaces by its purpose). A write
--- that has begun is finished; cancelled before it is, an atomic write leaves the old file and no part.
--- The owner and the attributes of what is replaced are not kept by an atomic write; `atomic = false`
--- keeps them.
--- @yields
--- @error Failure -- `denied`, `is-a-directory`, `space`, `cancelled`, `io`
function fs.write(path: string, data: string, options: FsWriteOptions?) end

--- Writes at the end of the file, making it where it is not, in one write.
--- @yields
--- @error Failure -- `denied`, `is-a-directory`, `space`, `io`
function fs.append(path: string, data: string) end

--- Makes an empty file only where nothing is: it never truncates, never writes through a link, and the
--- name is taken in one step.
--- @yields
--- @error Failure -- `exists`, `denied`, `not-found`, `io`
function fs.create(path: string, options: FsCreateOptions?) end

--- Renames. Without `replace` a name that is taken raises `exists` and both stay as they were, in one
--- step. The message names both paths, and the failure's `path` is the one that failed.
--- @yields
--- @error Failure -- `exists`, `not-found`, `denied`, `cross-device`, `io`
function fs.rename(from: string, to: string, options: FsRenameOptions?) end

--- Whether the person running the app may write to it, as the system answers (the mode is not all).
--- @yields
function fs.writable(path: string): boolean
	return false
end

--- Whether the person may do what the letters say: `"r"`, `"w"`, `"x"`; `""` asks whether it is there.
--- @yields
function fs.access(path: string, how: string?): boolean
	return false
end

--- What is in a directory, by name (the bytes of it).
--- @yields
--- @error Failure -- `not-found`, `denied`, `not-a-directory`, `cancelled`, `io`
function fs.list(dir: string, options: FsListOptions?): { Entry }
	return nothing
end

--- What a file is, or nil where nothing is; a link is followed, and one that leads nowhere is nothing.
--- @yields
--- @error Failure -- `denied`, `not-a-directory` (a name of the path is a file), `io`
function fs.stat(path: string): Stat?
	return nothing
end

--- As `stat`, without following a link: what it says is the link's own, and `kind` is `"link"`.
--- @yields
--- @error Failure -- `denied`, `not-a-directory`, `io`
function fs.lstat(path: string): Stat?
	return nothing
end

--- Whether anything is there; a link that leads nowhere is not.
--- @yields
function fs.exists(path: string): boolean
	return false
end

--- Whether two paths are the same file (the same device and inode, through links). False where one is not there.
--- @yields
function fs.same(a: string, b: string): boolean
	return false
end

--- Makes the directory and, by default, the ones above it.
--- @yields
--- @error Failure -- `exists`, `denied`, `not-a-directory`, `io`
function fs.mkdir(path: string, options: FsMkdirOptions?) end

--- Removes a file or a link (not what it leads to), or a directory with `recursive`. Cancelled, what was
--- removed stays removed.
--- @yields
--- @error Failure -- `not-found`, `denied`, `not-empty`, `cancelled`, `stopped`, `io`
function fs.remove(path: string, options: FsRemoveOptions?) end

--- Where a link points, as it was written.
--- @yields
--- @error Failure -- `not-found`, `invalid` (it is not a link), `denied`, `io`
function fs.readlink(path: string): string
	return nothing
end

--- Makes a link at `path` that points at `target` (which need not be there).
--- @yields
--- @error Failure -- `exists`, `denied`, `not-found`, `io`
function fs.symlink(target: string, path: string, options: FsSymlinkOptions?) end

--- Makes `to` another name of the file `from`.
--- @yields
--- @error Failure -- `exists`, `not-found`, `denied`, `cross-device`, `io`
function fs.link(from: string, to: string, options: FsLinkOptions?) end

--- The path with every link followed and every `.` and `..` resolved.
--- @yields
--- @error Failure -- `not-found`, `denied`, `io`
function fs.realpath(path: string): string
	return nothing
end

--- Sets the permission bits of a file (`tonumber("644", 8)`), through a link.
--- @yields
--- @error Failure -- `not-found`, `denied`, `io`
function fs.chmod(path: string, mode: number) end

--- Sets the times of a file to now, or the ones given, making the file where it is not.
--- @yields
--- @error Failure -- `denied`, `not-found`, `io`
function fs.touch(path: string, options: FsTouchOptions?) end

--- Makes a directory of a new name in the system's directory for temporary files, and gives its path.
--- The app removes it.
--- @yields
--- @error Failure -- `denied`, `space`, `io`
function fs.temp_dir(prefix: string?): string
	return nothing
end

--- Makes an empty file of a new name, readable and writable by the person alone, in the directory for
--- temporary files, and gives its path. The app removes it.
--- @yields
--- @error Failure -- `denied`, `space`, `io`
function fs.temp_file(prefix: string?): string
	return nothing
end

--- How much room the file system a path is on has.
--- @yields
--- @error Failure -- `not-found`, `denied`, `io`
function fs.space(path: string): Space
	return nothing
end

--- Whether a name is a part: what `fs.write`, and a file received for the view, are written under until
--- they are whole (a name that starts with a dot and ends with `.pencere-part`). It only looks at the
--- name.
function fs.is_part(name: string): boolean
	return false
end

--- Copies a file or a folder to `to` (the new path, not a folder to put it in). A file is written under a
--- part beside the place and given its name at the end; links are copied as links; modes and times are kept.
--- What cannot be read is passed over and told in `skipped`. Cancelled or stopped, what was finished stays and
--- there is no part. A folder cannot be copied into itself: `inside`, and nothing is written.
--- @yields
--- @error Failure -- `inside`, `exists`, `not-found`, `denied`, `space`, `cancelled`, `stopped`, `io`
function fs.copy(from: string, to: string, options: FsCopyOptions?): Copied
	return nothing
end

--- Moves a file or a folder to `to`. On the same file system it is a rename in one step. Across file systems it
--- copies and then removes: stopped halfway, the source is whole and what was copied is taken away; a source
--- that had something passed over is not removed.
--- @yields
--- @error Failure -- `inside`, `exists`, `not-found`, `denied`, `space`, `cancelled`, `stopped`, `io`
function fs.move(from: string, to: string, options: FsMoveOptions?): Copied
	return nothing
end

--- Goes through a folder and what is under it: each entry is `path`, `name`, `kind` and, unless `stat` is
--- false, what `fs.stat` gives. Entries come in the order they are read, in a folder by name. A folder that
--- cannot be read is passed over and told in `skipped`.
--- @yields
--- @error Failure -- `not-found`, `denied`, `not-a-directory`, `cancelled`, `stopped`, `io`
function fs.walk(dir: string, options: FsWalkOptions?): Walked
	return nothing
end

--- Opens a file: `how` is `"r"` (the default), `"w"` (made, and emptied), `"a"` (made, written at the end) or
--- `"r+"` (read and written, where it is). Opening a pipe waits for the other end.
--- @yields
--- @error Failure -- `not-found`, `exists`, `denied`, `is-a-directory`, `io`
function fs.open(path: string, how: string?, options: FsOpenOptions?): File
	return nothing
end

--- Takes an advisory lock on the file (made where it is not; a folder is locked as it is), waiting while
--- another holds it. Other programs that ask for the lock wait too; it keeps nothing out that does not ask.
--- @yields
--- @error Failure -- `denied`, `cancelled`, `io`
function fs.lock(path: string): Lock
	return nothing
end

--- Moves a file or a folder to the trash of the volume it is on: the freedesktop trash on Linux, `~/.Trash`
--- (or `.Trashes/<uid>` at the top of another volume) on a Mac. The name is changed where it is taken.
--- @yields
--- @error Failure -- `not-found`, `denied`, `unsupported`, `io`
function fs.trash(path: string): Trashed
	return nothing
end

--- Puts a trashed file back where it was; `exists` where something is there now, `not-found` where the
--- folder it was in is gone.
--- @yields
--- @error Failure -- `exists`, `not-found`, `denied`, `io`
function fs.untrash(entry: Trashed) end

--- The directory the app works in; nothing in the library changes it.
function fs.cwd(): string
	return nothing
end

--- Calls the function with the files that changed under the directory. The system tells; nothing is
--- polled.
--- @error Failure -- `not-found`, `denied`, `io`
function fs.watch(dir: string, on_change: (changes: { Change }) -> ...any, options: FsWatchOptions?): Watch
	return nothing
end

-- ---- path ------------------------------------------------------------------------------------

--- What goes between the parts of a path.
path.separator = "/"

--- Joins the parts with the separator; a part that begins with it replaces what came before.
function path.join(...: string): string
	return nothing
end

--- The directory part; `"."` where there is none.
function path.dirname(path: string): string
	return nothing
end

--- The last part; `""` where there is none (`/` has none, nor has `..`).
function path.basename(path: string): string
	return nothing
end

--- What follows the last dot of the last part (`gz` of `a.tar.gz`); `""` where there is none, and for a name that
--- starts with its only dot (`.bashrc`) and one that ends in it (`a.`).
function path.extension(path: string): string
	return nothing
end

--- The path from the root; a relative one is from `fs.cwd()`. A `..` in it is left where it is (`normalize` undoes it).
--- @error Failure -- `io`
function path.absolute(path: string): string
	return nothing
end

--- The last part without what `extension` gives (`b.tar` of `a/b.tar.gz`); a name that starts with a dot is
--- all stem (`.bashrc`). `""` where there is no last part.
function path.stem(path: string): string
	return nothing
end

--- The path without `.`, without doubled separators and without the `..` that undo a part before them, by the
--- text alone (no link is followed, nothing is asked of the disk). `..` above the root of an absolute path is the
--- root, above the start of a relative one it stays. `"."` where nothing is left.
function path.normalize(path: string): string
	return nothing
end

--- Whether the path begins at the root.
function path.is_absolute(path: string): boolean
	return false
end

--- How to get to `path` from the folder `from`, by the text (both made absolute from `fs.cwd()` and normalized
--- first): `"../x"`, or `"."` for the same place.
--- @error Failure -- `io`
function path.relative(path: string, from: string): string
	return nothing
end

--- `~` and `~/…` with the home folder of the person (`os.home()`) in the place of the tilde; any other path as
--- it is (`~user` is not looked up). Nil for a path with a tilde where there is no home folder.
function path.expand(path: string): string?
	return nothing
end

--- Whether the whole of `path` is what the glob says: `*` is anything in one name (not a `/`), `**` anything
--- that may have `/` in it, `?` one byte; every other byte is itself. The same globs `fs.walk` ignores by.
function path.match(glob: string, path: string): boolean
	return false
end

-- ---- env, os ---------------------------------------------------------------------------------

--- A variable of the environment, or nil.
function env.get(name: string): string?
	return nothing
end

--- The environment, as a table of names and values.
function env.all(): { [string]: string }
	return nothing
end

--- What the system is called: `"macos"` or `"linux"`.
os.platform = ""

--- The kind of processor: `"aarch64"`, `"x86_64"`…
os.arch = ""

--- The home directory, or nil where there is none.
function os.home(): string?
	return nothing
end

--- The directory for temporary files, as the system names it (it may end with a `/`).
function os.tmpdir(): string
	return nothing
end

--- The name of the machine, or nil where the system has none.
function os.hostname(): string?
	return nothing
end

--- The name of the person running the app, or nil where the system has none.
function os.username(): string?
	return nothing
end

--- The number of the person the app acts as (the effective one).
function os.uid(): number
	return 0
end

--- The number of the group the app acts as (the effective one).
function os.gid(): number
	return 0
end

--- The name the system's records give the number (what `fs.stat` says an `owner` is), or nil where they give none
--- (the records are asked each time: nothing is kept).
function os.user(uid: number): string?
	return nothing
end

--- How many processors the app may use at once.
function os.cores(): number
	return 1
end

--- The size of a page of memory, in bytes.
function os.page_size(): number
	return 0
end

--- How many ticks of the clock a second has, as the times of `/proc` are counted in.
function os.clock_ticks(): number
	return 0
end

-- ---- json, hash ------------------------------------------------------------------------------

--- What `json.decode` gives for `null`, and `json.encode` sends as `null`: a nil would be no field.
export type Null = typeof(setmetatable({}, {} :: { __type: "json.null" }))
json.null = (0 :: any) :: Null

export type JsonEncodeOptions = {
	--- `true` for two spaces to a level, or a number of spaces from 1 to 16, one member to a line. Default
	--- false: no space at all.
	indent: (boolean | number)?,
	--- Write the members of an object by the order of their names. Default true. An object that was read
	--- with `ordered` is written in the order it was read in, whatever this is; with it false the members
	--- of any other table come in the order the table gives them, which is none to rely on.
	sort: boolean?,
}

--- The text of a value, with no space in it. A table with only a list in it is an array; an empty table is
--- `[]`, and `json.object()` is `{}`. A number with no fraction is written without one (`3`, not `3.0`;
--- `-0` is `0`), and one of 2^53 or more is written as the double it is. A text that is not UTF-8 is
--- refused: `text.to_wire` it first. The time it takes grows with the size of the value.
--- @error Failure -- `invalid`
function json.encode(value: any, options: JsonEncodeOptions?): string
	return nothing
end

export type JsonDecodeOptions = {
	--- Keep a member that is `null` as `json.null` (it is left out otherwise). Default false. A `null` in
	--- a list is always `json.null`, so that the items after it keep their places.
	null: boolean?,
	--- Remember the order the members of each object came in, which `json.encode`, `json.keys` and the
	--- text of an object written again keep. A key that comes twice keeps its first place and its last
	--- value. Default false.
	ordered: boolean?,
	--- Read `// to the end of the line` and `/* between */` as white space. Default false.
	comments: boolean?,
}

--- The value a text says. A `null` that is the whole text, or a member of an object, is `nil` (`json.null`
--- with `null`); an object with no member is the one `json.object()` makes. A number is a double: an integer
--- of 2^53 or more is not kept whole. The time it takes grows with the size of the text.
--- @error Failure -- `invalid`, with `at` the byte (counted from 1) it could not read
function json.decode(text: string, options: JsonDecodeOptions?): any
	return nothing
end

export type JsonLinesOptions = {
	--- As `json.decode`'s.
	null: boolean?,
	--- As `json.decode`'s.
	ordered: boolean?,
	--- As `json.decode`'s.
	comments: boolean?,
}

--- The values of a text that has one JSON value to a line: a line that is empty is passed over, and the
--- text may end with a line end or not. The options are `json.decode`'s and are the same for each line; a
--- line that is not JSON raises `invalid`, with `at` the byte of the whole text (an app that must go on
--- past a bad line splits the text with `text.lines` and reads each with `pcall`).
--- @error Failure -- `invalid`
function json.lines(text: string, options: JsonLinesOptions?): { any }
	return nothing
end

--- The names of the members of an object: in the order it was read in when it was read with `ordered`
--- (names that came after it are by name, after those), else by name. A name that is not text is left out.
--- @error Failure -- `invalid`, where a name is not UTF-8
function json.keys(object: { [string]: any }): { string }
	return nothing
end

--- An empty table that `json.encode` sends as `{}`.
function json.object(): { [string]: any }
	return nothing
end

--- 64 hex digits.
function hash.sha256(data: string): string
	return nothing
end

--- 128 hex digits.
function hash.sha512(data: string): string
	return nothing
end

--- The keyed digest of RFC 2104, as hex: `algorithm` is `"sha256"` or `"sha512"`.
--- @error string -- another algorithm
function hash.hmac(algorithm: string, key: string, data: string): string
	return nothing
end

--- The digest of a file, as hex, read off the loop in pieces (`algorithm` is `"sha256"` by default).
--- @yields
--- @error Failure -- `not-found`, `denied`, `is-a-directory`, `io`, `cancelled`
function hash.file(path: string, algorithm: string?): string
	return nothing
end

--- A digest that is made of pieces: `:update` them, then ask for `:hex()` (more may be given after it).
export type Hasher = {
	update: (self: Hasher, data: string) -> (),
	hex: (self: Hasher) -> string,
}

--- A hasher that is given the data in pieces with `update`; `hex` gives the digest.
--- @error string -- another algorithm: `"sha256"` or `"sha512"`
function hash.new(algorithm: string): Hasher
	return nothing
end

export type Base64EncodeOptions = {
	--- The URL-safe alphabet (`-` and `_`). Default false.
	url: boolean?,
	--- Pad to a multiple of four with `=`. Default true, and false for `url`.
	pad: boolean?,
}

--- The bytes as base64 (RFC 4648).
function base64.encode(data: string, options: Base64EncodeOptions?): string
	return nothing
end

export type Base64DecodeOptions = {
	--- The URL-safe alphabet. Default false.
	url: boolean?,
}

--- The bytes of a base64 text, with the padding or without; nothing else (no space, no line break) is allowed.
--- @error Failure -- `invalid`, with `at` the first byte that is not of the alphabet
function base64.decode(text: string, options: Base64DecodeOptions?): string
	return nothing
end

--- The bytes as lowercase hex digits.
function hex.encode(data: string): string
	return nothing
end

--- The bytes of hex digits (capitals or small letters).
--- @error Failure -- `invalid`, with `at` the byte that is not a digit, or the length if it is odd
function hex.decode(text: string): string
	return nothing
end

--- `n` bytes from the system's source of randomness, up to 1 MiB.
--- @error string -- a number that is not from 0 to 1048576
--- @error Failure -- `io`
function random.bytes(n: number): string
	return nothing
end

--- `n` random bytes as 2n hex digits.
--- @error string -- a number that is not from 0 to 1048576
function random.hex(n: number): string
	return nothing
end

--- A version 4 UUID, as `8-4-4-4-12` hex digits.
function random.uuid(): string
	return nothing
end

--- The bytes compressed as a gzip file (the bytes of what is compressed need not be the same in the two kinds of
--- runner; what is decoded is). Off the loop.
--- @yields
function gzip.encode(data: string): string
	return nothing
end

export type GzipDecodeOptions = {
	--- More bytes than this (a gigabyte by default) is `too-large`.
	max: number?,
}

--- What a gzip file (or several joined) holds: given as the bytes, or as `{ path = }` to be read off the
--- disk. Off the loop.
--- @yields
--- @error Failure -- `invalid` (not gzip), `too-large`, `not-found`, `denied`, `io`
function gzip.decode(source: string | { path: string }, options: GzipDecodeOptions?): string
	return nothing
end

-- ---- image, pdf ------------------------------------------------------------------------------

--- Where a picture or a document is read from: a path, or its bytes as `{ data = }`.
export type PictureSource = string | { data: string }

--- What a picture is: `format` is `"png"`, `"jpeg"`, `"svg"` or `"pdf"`; `width` and `height` are its size
--- in pixels (a drawing's or a page's own size, in points, rounded up, of the first page); `pages` is 1
--- but for a PDF.
export type ImageInfo = {
	format: "png" | "jpeg" | "svg" | "pdf",
	width: number,
	height: number,
	pages: number,
}

--- What `image.info` says of a picture, read from its header: no pixel is made, so a picture too large
--- to decode (up to 64 MiB of file) is told as it is. The decoders are the ones a view shows its pictures
--- with. Off the loop.
--- @yields
--- @error Failure -- `not-found`, `denied`, `is-a-directory`, `unsupported` (not a PNG, JPEG, SVG or PDF), `invalid` (it cannot be read), `too-large` (a file of more than 64 MiB), `io`, `cancelled`
function image.info(source: PictureSource): ImageInfo
	return nothing
end

export type ImageThumbnailOptions = {
	--- The widest the picture made may be, in pixels: a whole number from 1 to 4096. Required.
	width: number,
	--- The tallest it may be: a whole number from 1 to 4096. Required.
	height: number,
	--- Which page of a PDF, from 1 (the default).
	page: number?,
}

--- A PNG of the picture that fits in `width` by `height` with the proportions kept, to be shown by a
--- view whatever the picture was: no side past 4096 pixels and no more than 8 MiB, which a view takes. A
--- PNG or a JPEG is not made larger; a drawing or a page is drawn at the size, and is as sharp. The file
--- may be larger than a view takes (up to 64 MiB, 16384 pixels a side and 256 MiB of pixels): that is
--- what it is for. Off the loop.
--- @yields
--- @error Failure -- `not-found`, `denied`, `is-a-directory`, `unsupported`, `invalid` (it cannot be read, or has no such `page`), `too-large` (past the limits above, or a thumbnail of more than 8 MiB), `io`, `cancelled`
--- @error string -- `width` or `height` missing or out of range, an option that is not one of these
function image.thumbnail(source: PictureSource, options: ImageThumbnailOptions): string
	return nothing
end

--- The size of a page of a PDF, in points (the crop box turned by `/Rotate`; a side past 16384 is scaled
--- down to it with the proportions kept).
export type PdfPage = {
	width: number,
	height: number,
}

--- A line of text on a page: `x` and `y` are the left and the top of its box in points from the top left
--- of the page as it is shown (the box is the size of the font tall, the baseline a fifth of it above the
--- bottom), `w` and `h` its size; `xs` says where each letter of `text` begins (one for each character,
--- in points from the left of the page; the letters of a ligature share its width, and a space put
--- between two words begins where the word before ends).
export type PdfLine = {
	x: number,
	y: number,
	w: number,
	h: number,
	text: string,
	xs: { number },
}

--- The text of a page, from the top down and from left to right on one baseline. `whole` is false where a
--- limit (`seconds`, `max_glyphs`) cut it short: what is there is what was read by then.
export type PdfText = {
	lines: { PdfLine },
	whole: boolean,
}

export type DocTextOptions = {
	--- How long the glyphs of the page are gathered for. Default 10.
	seconds: number?,
	--- The most glyphs kept. Default 200000.
	max_glyphs: number?,
}

--- A document that is open: the size of each of its `pages`, and `:text(page)` and `:close()`.
export type Doc = {
	pages: { PdfPage },
	--- The text a page carries (from 1): what the file says, in the letters its fonts map to Unicode;
	--- a page that is a picture of text has none, and none is recognised. Off the loop.
	--- @yields
	--- @error Failure -- `invalid` (the document is closed, or the page cannot be read), `cancelled`
	--- @error string -- `page` out of range, an option that is not one of these
	text: (self: Doc, page: number, options: DocTextOptions?) -> PdfText,
	--- Lets the document go. Its `:text` fails after.
	close: (self: Doc) -> (),
}

--- Opens a PDF (up to 64 MiB, 20000 pages). The file is read and parsed off the loop; nothing of the
--- machine is read for it, and no link in it is followed. A PDF with a password is `invalid`.
--- @yields
--- @error Failure -- `not-found`, `denied`, `is-a-directory`, `unsupported` (not a PDF), `invalid`, `too-large`, `io`, `cancelled`
function pdf.open(source: PictureSource): Doc
	return nothing
end

-- ---- sqlite ----------------------------------------------------------------------------------

--- A value for `sqlite.blob`, which binds it as a blob and not as text.
export type Blob = typeof(setmetatable({}, {} :: { __type: "sqlite.blob" }))

--- What SQLite stores. A `NULL` is `sqlite.null` (a list cannot hold a nil); an integer or a real is a
--- number, and a whole number a number cannot hold exactly (past 2^53) is its digits, as text; text and a
--- blob are strings.
export type SqlValue = number | string | Null | Blob

--- The version of SQLite the runner has in it, as `"3.51.1"`: the same on every machine.
sqlite.version = ""

--- The `NULL` of a database, in a row and as a parameter; the value `json.null` is.
sqlite.null = (0 :: any) :: Null

--- The bytes as a blob, to be bound as a parameter (a string binds as text and must be UTF-8).
function sqlite.blob(bytes: string): Blob
	return nothing
end

export type SqliteOpenOptions = {
	--- Open the file to read only; a statement that writes fails with kind `readonly`. Default false.
	read_only: boolean?,
	--- Make the file where it is not. Default true; false and no file is `not-found`.
	create: boolean?,
	--- How many seconds a statement waits for another connection's lock before it fails with kind
	--- `busy`: from 0 to 3600, default 5.
	busy: number?,
}

export type DbRunOptions = {
	--- The most rows the result holds (the others are left, and `cut` says so). Default 100000.
	max_rows: number?,
	--- Also say what SQLite holds in each value (`"null"`, `"integer"`, `"real"`, `"text"` or `"blob"`),
	--- in `kinds`, a list of rows as `rows` is. Default false.
	kinds: boolean?,
}

--- A column of a result: its name, and the type its table declared for it (none for an expression).
export type DbColumn = {
	name: string,
	type: string?,
}

--- What a statement gave: the `columns` and the `rows` (a list of values for each, in the order of the
--- columns), what it `changed` and the `last_id` that was inserted (for a statement that writes; 0 for
--- one that reads), and whether `cut` the rows short of `max_rows`.
export type DbResult = {
	columns: { DbColumn },
	rows: { { SqlValue } },
	kinds: { { string } }?,
	changes: number,
	last_id: number,
	cut: boolean,
}

--- A database that is open. What two tasks ask of it runs one after the other, in the order it was asked.
--- A statement is ended where the task that waits for it is given up (`task.timeout`, `task.cancel`): it
--- fails, and the database is as it was and can be used. A failure of SQLite is `{ code = "database",
--- message, at?, kind }`: `kind` is one of `syntax` (`at` is the byte of the statement, from 1),
--- `constraint`, `readonly`, `busy`, `locked`, `interrupted`, `cantopen`, `corrupt`, `notadb`, `full`,
--- `bind` (parameters that are not the statement's), `multiple` (more than one statement: use `exec`),
--- `empty` or `error`.
export type Db = {
	--- Runs one statement. `params` is a list for `?` or a table of names for `:name`, `@name` and
	--- `$name` (the sign may be left out). Off the loop.
	--- @yields
	--- @error Failure -- `database`, `invalid` (the database is closed), `cancelled`, `timeout`
	--- @error string -- a parameter that is not a number, a text, a blob or `sqlite.null`
	run: (self: Db, sql: string, params: ({ SqlValue } | { [string]: SqlValue })?, options: DbRunOptions?) -> DbResult,
	--- Runs several statements, one after the other, and gives nothing; the ones before a failure have been run.
	--- @yields
	--- @error Failure -- `database`, `invalid` (the database is closed), `cancelled`, `timeout`
	exec: (self: Db, sql: string) -> (),
	--- Ends the statement that is running, from any task; it fails with kind `interrupted`. The database stays.
	interrupt: (self: Db) -> (),
	--- Closes it, after what was asked before. A statement after it is `invalid`.
	--- @yields
	close: (self: Db) -> (),
}

--- Opens the database in the file at `path` (made if there is none, unless `create` is false), or one
--- in memory (`":memory:"`) that is gone with the last of its handles. The file is opened off the loop.
--- @yields
--- @error Failure -- `not-found` (no file and `create = false`), `denied`, `database` (not a database, a directory, no room), `cancelled`
function sqlite.open(path: string, options: SqliteOpenOptions?): Db
	return nothing
end

-- ---- sys -------------------------------------------------------------------------------------

-- What the machine is doing, as numbers that only add up: every function is a snapshot, a reading that is a
-- rate (the share of a core that was busy, the bytes a second) is the difference of two snapshots over the
-- seconds between them, and the caller takes it. So any number of tasks can read at any interval, and none
-- shortens the interval of another. A field the system does not give to this user is `nil`. Sizes are bytes,
-- times are seconds (CPU time too, with fractions). There is no GPU and no temperature.

export type SysInfo = {
	--- `"macOS 26.4.1"`, `"Ubuntu 24.04.1 LTS"`.
	os_name: string,
	--- The kernel's release: `"25.4.0"`, `"6.8.0-45-generic"`.
	kernel: string,
	--- The processor's brand text.
	cpu: string,
	logical: number,
	physical: number,
	--- Bytes of physical memory.
	memory: number?,
	--- Seconds since 1970 the machine started.
	boot_time: number,
}

--- What a processor (or all of them) has done since boot, in CPU-seconds.
export type SysCpuTimes = {
	user: number,
	system: number,
	idle: number,
	--- Linux: nice, waiting for input and output, interrupts and stolen time; macOS: nice.
	other: number,
	--- In a core's entry only: MHz; `nil` where the system does not tell (macOS, most virtual machines).
	frequency: number?,
}

export type SysCpu = {
	--- `time.monotonic()` when it was read.
	at: number,
	total: SysCpuTimes,
	cores: { SysCpuTimes },
}

export type SysMemory = {
	total: number,
	--- As the system counts them: `total - available`, and what a program can have without making another give it up.
	used: number,
	available: number,
	--- What programs hold. macOS: anonymous pages less the purgeable ones; Linux: `total - free - cached`.
	app: number,
	--- File pages that can be dropped. macOS: file-backed and purgeable; Linux: `Cached + Buffers + SReclaimable - Shmem`.
	cached: number,
	--- macOS only.
	wired: number?,
	--- macOS only.
	compressed: number?,
	--- macOS: what is left of the total after the rest; Linux: `MemFree`. `app + cached + free + wired + compressed == total`.
	free: number,
	swap_total: number,
	swap_used: number,
	--- 0 to 100: macOS `100 - kern.memorystatus_level`, Linux the "some avg10" of the pressure stall information
	--- (`nil` on a kernel without it). They are not the same measure.
	pressure: number?,
}

export type SysLoad = {
	one: number,
	five: number,
	fifteen: number,
}

--- A network interface's bytes since it came up.
export type SysInterface = {
	name: string,
	received: number,
	sent: number,
}

--- A disk's bytes since boot: a whole disk (`"disk0"`, `"nvme0n1"`), not a partition or what is stacked on others.
export type SysDisk = {
	name: string,
	read: number,
	written: number,
}

export type SysVolume = {
	device: string,
	mount: string,
	fs: string,
	--- `nil` where the system does not say (a mount that does not answer).
	total: number?,
	available: number?,
}

export type SysProcessesOptions = {
	--- Give `argv` for each process. Default false.
	argv: boolean?,
}

--- Who a process is. `(pid, start)` names it for as long as the machine is up.
export type SysProcessId = {
	pid: number,
	ppid: number,
	--- Whole seconds since 1970 it started.
	start: number,
	--- The kernel's short name.
	name: string,
	uid: number,
	euid: number,
}

export type SysProcess = SysProcessId & {
	--- The real user's name; `nil` where there is none.
	user: string?,
	--- One letter: `R` running, `S` sleeping, `D` waiting on a disk, `T` stopped, `Z` a zombie, `I` idle, `X` dead.
	state: string,
	nice: number,
	--- `nil` for another user's process on macOS without more rights.
	threads: number?,
	--- User and system CPU-seconds so far; `nil` as `threads`.
	cpu_time: number?,
	--- Resident and virtual bytes; `nil` as `threads`.
	memory: number?,
	virtual: number?,
	--- Disk bytes so far; `nil` where the system refuses (Linux: another user's process; macOS: as `threads`).
	read: number?,
	written: number?,
	--- Only with `argv = true`; `{}` where refused or empty (a thread of the kernel).
	argv: { string }?,
}

export type SysProcessOptions = {
	--- Also give what it runs with: waits. Default false.
	detail: boolean?,
}

export type SysEnvEntry = {
	name: string,
	value: string,
}

export type SysProcessDetail = SysProcessId & {
	argv: { string },
	--- `nil` where the system refuses.
	exe: string?,
	cwd: string?,
	--- In the system's order.
	env: { SysEnvEntry }?,
	--- How many.
	open_files: number?,
}

export type SysListeningOptions = {
	protocol: ("tcp" | "udp")?,
	--- Only the sockets of the processes whose effective user is this.
	uid: number?,
}

export type SysSocket = {
	--- `"tcp"` (listening) or `"udp"` (bound, not connected).
	protocol: string,
	family: number,
	--- `"0.0.0.0"` and `"::"` for every address.
	address: string,
	port: number,
	--- `nil` where the holder is not this user's to see (Linux); on macOS such sockets are not listed at all.
	pid: number?,
}

--- What the machine is; read once.
--- @error Failure -- `unsupported`
function sys.info(): SysInfo
	return nothing
end

--- The processors' times since boot.
function sys.cpu(): SysCpu
	return nothing
end

function sys.memory(): SysMemory
	return nothing
end

function sys.load(): SysLoad
	return nothing
end

--- Every interface, none left out.
function sys.network(): { SysInterface }
	return nothing
end

--- @yields
function sys.disks(): { SysDisk }
	return nothing
end

--- Every mount; the caller filters. Waits: a mount that is gone blocks the system's own answer.
--- @yields
function sys.volumes(): { SysVolume }
	return nothing
end

--- Every process this user can see.
--- @yields
function sys.processes(options: SysProcessesOptions?): { SysProcess }
	return nothing
end

--- Who a process is, at once; `nil` where there is no such process. With `detail = true` it also gives what it
--- runs with, and waits.
--- @yields -- only with `detail`
function sys.process(pid: number, options: SysProcessOptions?): (SysProcessId | SysProcessDetail)?
	return nothing
end

--- The sockets that wait for a connection (`tcp`) or are bound and not connected (`udp`).
--- @yields
function sys.listening(options: SysListeningOptions?): { SysSocket }
	return nothing
end

-- ---- http and net ------------------------------------------------------------------------------

export type HttpRequestOptions = {
	--- An `http://` or `https://` address; with `unix`, a path (`"/v1.43/info"`) will do. No part of the address is
	--- made of the environment: no proxy is used.
	url: string,
	--- Default `"GET"`.
	method: string?,
	--- Names and values; they are sent as they are (a `Content-Length` of a body is made).
	headers: { [string]: string }?,
	--- The body to send.
	body: string?,
	--- Send the file as the body, read as it goes (not both `body` and `body_file`).
	body_file: string?,
	--- Seconds for the whole call. None by default (a connection that is not made in 30 seconds fails).
	timeout: number?,
	--- How many times a redirect is followed: default 5; 0 gives the 3xx as the answer.
	redirects: number?,
	--- The most bytes a body kept in memory may be: default 64 MiB. Past it, `too-large`.
	max_body: number?,
	--- Write the body to this file (made of a part beside it and put in its place when it is whole, so that a call
	--- given up leaves no part): the body is then not kept. Only an answer that is a success (2xx) is written; the
	--- body of any other is kept and given in `body`, and the file is left as it was.
	into: string?,
	--- Called with each piece of the body as it comes, on the loop's thread, in order; the pieces are not kept
	--- (with a success, `body` is absent). It answers `false` to stop the call, which raises `stopped`.
	on_chunk: ((chunk: string) -> boolean?)?,
	--- The path of a socket of the file system: the server is reached on it, whatever the address says of the host
	--- (Docker's, for one). Only `http`.
	unix: string?,
	--- A PEM file of the certificates `https` is checked against, instead of the machine's own.
	ca_file: string?,
}

export type HttpResponse = {
	--- The status. It is data, never a failure: a 404 is an answer.
	status: number,
	--- Names in lower case; a name that came more than once has its values joined with `, `.
	headers: { [string]: string },
	--- The bytes of the body (absent when it went to `into` or to `on_chunk`).
	body: string?,
}

--- Makes the call and gives the answer. What fails is the connection: `no-host` (the name has no address),
--- `refused`, `tls` (the server is not the one the roots vouch for; on a machine that has no roots it says
--- to give `ca_file`), `timeout`, `too-large` (more than `max_body`), `stopped`, and the file's own codes for
--- `body_file` and `into`.
--- @yields
--- @error Failure -- `no-host`, `refused`, `tls`, `timeout`, `too-large`, `cancelled`, `stopped`, `invalid`, `io`
function http.request(options: HttpRequestOptions): HttpResponse
	return nothing
end

export type NetReachableOptions = {
	--- Seconds to wait for a connection: default 1.
	timeout: number?,
}

--- Whether a connection to the door is made within the time (a name that has no address is `false`).
--- @yields
function net.reachable(host: string, port: number, options: NetReachableOptions?): boolean
	return nothing
end

export type WsConnectOptions = {
	--- Names and values sent with the opening request (a login, a cookie).
	headers: { [string]: string }?,
	--- The protocols the app speaks, in the order it likes them; the server's choice is `socket.protocol`.
	protocols: { string }?,
	--- Seconds to make the connection and the handshake: default 30.
	timeout: number?,
	--- A PEM file of the certificates `wss` is checked against, instead of the machine's own.
	ca_file: string?,
}

--- What a message is: a text, or bytes.
export type WsMessage = { text: string } | { binary: string }

--- How a connection ended: the code the other side gave (`1000` is an ordinary closing; `1005` is a closing
--- without a code, `1006` a connection that ended without one) and its reason.
export type WsClosed = {
	code: number,
	reason: string,
}

--- A web socket. One thread of the runner owns the connection, so any number of tasks may `send` while another
--- waits to `receive`; pings are answered, and messages are not compressed.
export type Socket = {
	--- The protocol the server chose, if it did.
	protocol: string?,
	--- `nil` while the connection is open; once it has ended, how it did.
	closed: WsClosed?,
	--- Hands a message over: a text (UTF-8), or `{ binary = bytes }`. It does not wait for the message to be sent.
	--- @error Failure -- `closed` (the connection has ended)
	--- @error string -- anything that is not a text or `{ binary = bytes }`
	send: (self: Socket, message: string | { binary: string }) -> (),
	--- Waits for the next message: `{ text = ... }` or `{ binary = ... }`; `nil` when the connection has ended
	--- (`socket.closed` says how). With `seconds`, `timeout` when none came in time. A wait that is given up
	--- leaves the socket open, and what comes is kept for the next `receive`.
	--- @yields
	--- @error Failure -- `timeout`, `cancelled`
	receive: (self: Socket, seconds: number?) -> WsMessage?,
	--- Sends a ping; the other side's pong is answered by the library and is not a message.
	--- @error Failure -- `closed`
	ping: (self: Socket) -> (),
	--- Begins the closing (`code` 1000 to 1003, 1007 to 1014 or 3000 to 4999, default 1000; `reason` at most 123 bytes)
	--- and waits until the other side has answered it, or for a few seconds. A socket already closed is left as it is.
	--- @yields
	close: (self: Socket, code: number?, reason: string?) -> (),
}

--- Opens a web socket (`ws://` or `wss://`): the connection, the TLS and the handshake are made off the loop.
--- @yields
--- @error Failure -- `no-host`, `refused` (also a server that answers the opening with anything but a web socket), `tls`, `timeout`, `invalid`, `cancelled`
function ws.connect(url: string, options: WsConnectOptions?): Socket
	return nothing
end

-- ---- worker ------------------------------------------------------------------------------------

export type WorkerStartOptions = {
	--- How many interpreters, each on a thread of its own, to make of the module: default 1 (most 64). A call
	--- goes to the one that has the fewest calls on it, so with 2 two calls run at the same time.
	count: number?,
}

export type WorkerCallOptions = {
	--- Called, on the app's loop, with the latest of what the function told with `job:progress` (the ones it
	--- told in between are not heard). It answers `false` to give the call up: the call raises `stopped`.
	progress: ((value: any) -> boolean?)?,
}

--- What a function of a worker's module is given with its params. (A worker is made in the module; this is
--- made by the runner for each call.)
export type Job = {
	--- Whether the app has given the call up (the task that waited for it was cancelled, or its `progress`
	--- answered `false`): a function that loops reads it, and ends. A function that has read it as `true` ends itself;
	--- one that has not is ended where it runs, at its next call or turn of a loop, when it is given up (one that
	--- catches that and goes on is ended again, and again). Work a call does in a coroutine of its own is not ended
	--- this way: it reads `job.cancelled`.
	cancelled: boolean,
	--- Tells the app how far the call has got; the value is copied. It does not wait for the app.
	progress: (job: Job, value: any) -> (),
}

--- A worker: the app's module, loaded once in an interpreter of its own that runs on a thread of its own. What the
--- module holds stays between calls; nothing else is shared with the app.
export type Worker = {
	--- Runs the function `name` of the module with `(params, job)` and waits for what it gives back. In the worker it
	--- runs as a task, started in the order of the calls, so while it waits the worker's other calls run (a call that
	--- computes holds the thread it is on). `params` and the result cross as copies: a text is bytes, a table is
	--- made again, and a function, a handle or a table that holds itself cannot cross (`invalid` is raised where it
	--- is). A failure of the function crosses with its code (an error that is not a failure is `internal`); the task
	--- that waits being cancelled ends the call in the worker, where it waits or where it computes, and the worker
	--- and what it holds stay.
	--- @yields
	--- @error Failure -- the function's own, `not-found` (the module has no such function), `invalid` (a value that cannot cross), `cancelled`, `stopped`, `closed` (the worker has been stopped)
	call: (self: Worker, name: string, params: any?, options: WorkerCallOptions?) -> any,
	--- Ends the threads, at once and without waiting for what they compute: the calls that were not answered raise
	--- `closed`. A worker that is not held any more is stopped as well, and so is every one at the end of the app.
	stop: (self: Worker) -> (),
}

--- Loads the module `module` of the app (as `require(module)` finds it: a table of functions) in `count`
--- interpreters on threads of their own, and waits until each has loaded it. A worker shares no memory with the
--- app: only copies cross. In it the library is there (its `require` finds the app's other modules, `io.write`
--- and `print` go where the app's go, the programs it starts are ended with it) but for `serve`, `files`,
--- `handoff`, `close_view`, `host`, `process.on_signal` (a signal comes to the app) and the reading of the
--- standard input. At the end of the app the threads are stopped, and given a moment (a second and a half at
--- most) to end the programs they started; a call that computes is ended where it runs, and is not waited for after
--- that.
--- @yields
--- @error Failure -- `not-found` (the module), `invalid` (it is not a table), `internal` (it failed to load), `cancelled`
function worker.start(module: string, options: WorkerStartOptions?): Worker
	return nothing
end

--- A URL taken apart as it is written: nothing is decoded; the scheme and the host are in small letters, and
--- `path` is `""` where there is none.
export type UrlParts = {
	scheme: string,
	userinfo: string?,
	host: string?,
	port: number?,
	path: string,
	query: string?,
	fragment: string?,
}

--- The parts of an address, as the text has them.
--- @error Failure -- `invalid`, with `at`: a text with no scheme, a port that is no number from 0 to 65535, a `[` with no `]`
function url.parse(text: string): UrlParts
	return nothing
end

export type UrlEncodeOptions = {
	--- Bytes that are left as they are, as `"/"` for a path.
	keep: string?,
}

--- Every byte but letters, digits and `-._~` (and those of `keep`) as `%XX`.
function url.encode(text: string, options: UrlEncodeOptions?): string
	return nothing
end

--- The bytes a `%XX` text says; a `+` stays a plus.
--- @error Failure -- `invalid`, with `at` the `%` that has no two hexadecimal digits after it
function url.decode(text: string): string
	return nothing
end

--- The members of a query (`a=1&b=x%20y`, with or without the `?`): `+` is a space, a name that comes again
--- keeps its last value, a name with no `=` is the empty text.
--- @error Failure -- `invalid`
function url.query(text: string): { [string]: string }
	return nothing
end

-- ---- io --------------------------------------------------------------------------------------

--- What `io.read_stdin` gives: the reading of the standard input.
export type Reading = {
	--- Reads no more and does not call `on_end`; what writes the input is told it has no reader.
	--- Whether it was reading.
	stop: () -> boolean,
	active: () -> boolean,
	--- Waits until the input has ended or was stopped.
	wait: () -> (),
}

--- Writes to the standard output: the terminal's own text, for the interface an app shows where there
--- is no view, and what a filter says to the next program of its pipeline. (`print` is for the person: it goes
--- to the log, or to the standard error where there is none; it is never in what is written here.) It returns when
--- the bytes are written: a pipe whose reader is slow holds the app until the reader takes them.
--- @blocks
--- @error Failure -- `broken-pipe`, `io`
function io.write(text: string) end

--- As `write`, to the standard error.
--- @blocks
--- @error Failure -- `broken-pipe`, `io`
function io.ewrite(text: string) end

--- Whether `"stdin"`, `"stdout"` or `"stderr"` is a terminal.
function io.is_terminal(stream: string): boolean
	return false
end

export type IoReadLineOptions = {
	--- The terminal does not show what is typed (a password); it shows it again when the line is read, the task
	--- is cancelled or the app ends. Default false.
	secret: boolean?,
}

--- Reads a line of the standard input, after writing the prompt to the standard error (so a filter's output stays
--- clean); nil where the input has ended (a last line with
--- no end is a line). The task waits and the app goes on with other work. Standard input is one buffer for
--- `read_line`, `read` and `read_stdin`: what one reads past what it was asked for, the next is given.
--- @yields
--- @error string -- the input is being read by `read_stdin`, or another task waits for it
function io.read_line(prompt: string?, options: IoReadLineOptions?): string?
	return nothing
end

--- Reads what has come of the standard input, up to `n` bytes (64 KiB by default): at least one byte, waiting
--- until there is one; nil where the input has ended (an input that cannot be read, a closed descriptor or
--- a read that fails, counts as ended).
--- @yields
--- @error string -- the input is being read by `read_stdin`, or another task waits for it
function io.read(n: number?): string?
	return nothing
end

--- The rows and the columns of the terminal the app is in, or nil where there is none.
--- @return number? -- rows
--- @return number? -- columns
function io.size(): (number?, number?)
	return nothing, nothing
end

--- Gives the standard input as it arrives, without holding the app: `on_data` is given each piece
--- (up to 64 KiB, exactly as written), and `on_end` once when the input ends. One reading at a time.
--- @error string -- the input is being read already, or a task waits for it (`read`, `read_line`)
function io.read_stdin(on_data: (bytes: string) -> ...any, on_end: (() -> ...any)?): Reading
	return nothing
end

-- ---- text, regex -----------------------------------------------------------------------------

--- Which of two names comes first as people read them (`file9` before `file10`, `a` beside `A`):
--- -1, 0 or 1. `tie` breaks the tie of names that read alike by their bytes.
function text.compare(a: string, b: string, tie: boolean?): number
	return 0
end

--- Whether the bytes are UTF-8, and how many bytes from the start are (all of them when it is).
--- @return boolean -- whether all of it is UTF-8
--- @return number -- the length of the longest start that is
function text.valid(s: string): (boolean, number)
	return false, 0
end

--- The text with its letters in small letters by Unicode's mapping, the one that is made of the whole
--- word (`Σ` at the end of a word is `ς`, `İ` is `i̇`: an `i` and a combining dot). A byte that is not UTF-8
--- stays as it is.
function text.lower(s: string): string
	return nothing
end

--- The text with its letters in capitals by Unicode's mapping (`ß` is `SS`). A byte that is not UTF-8 stays
--- as it is.
function text.upper(s: string): string
	return nothing
end

--- The text without the white space at both ends (what Unicode says is white space: a space, a tab, a line
--- end, `U+00A0` and the rest). A byte that is not UTF-8 is not white space.
function text.trim(s: string): string
	return nothing
end

--- The lines of the text, each without the end that closed it: `\n`, `\r\n` or a lone `\r`. A last line with no
--- end counts, and the end of the last line does not make another, empty one; an empty text has none.
function text.lines(s: string): { string }
	return nothing
end

--- How many columns the text takes in a terminal: a wide character (CJK, most emoji) two, a combining mark and
--- a control character none, any other one; a run of bytes that is not UTF-8 is one character.
function text.width(s: string): number
	return 0
end

--- Bytes that sort with `<` on strings as `text.compare(a, b, true)` orders the names: a list sorted by
--- this key (compute it once for each name) is in the order people read them, and two names that read
--- alike are told apart by their bytes.
function text.sort_key(s: string): string
	return nothing
end

--- The text with each run of bytes that is not UTF-8 replaced by U+FFFD.
function text.lossy(s: string): string
	return nothing
end

--- How many UTF-16 units the bytes `i` to `j` are (all by default), as a page counts them.
function text.units(s: string, i: number?, j: number?): number
	return 0
end

--- The byte at which the `units`-th UTF-16 unit begins, counting from the byte `i`, or nil.
function text.index(s: string, units: number, i: number?): number?
	return nothing
end

--- The size the protocol counts a message by: the text's UTF-8 before any escape. `wire_size`,
--- `wire_fit`, `units` and `index` read the bytes they are given (a run of bytes that is not UTF-8 is
--- one character) and ask for no more of the text than they need.
function text.wire_size(s: string): number
	return 0
end

--- How far a piece of the text goes that starts at the byte `i` and takes at most `budget` bytes of
--- a message (a piece has one character at least and does not end inside one), and how many UTF-16
--- units that piece is.
--- @return number -- the byte the piece ends at
--- @return number -- the UTF-16 units it is
function text.wire_fit(s: string, i: number, budget: number): (number, number)
	return 0, 0
end

--- Text that can go to the page, to `json.encode` or into a message, made of bytes.
function text.to_wire(bytes: string): string
	return nothing
end

--- The bytes `to_wire` made the text of.
--- @error Failure -- `invalid`, where the text was not made by `to_wire`
function text.from_wire(text: string): string
	return nothing
end

export type RegexNewOptions = {
	--- Default false.
	ignore_case: boolean?,
	--- No letter, digit or `_` beside the match: a match that is a part of a word is passed over. Default false.
	whole_word: boolean?,
	--- `^` and `$` are the edges of each line, not only of the text. Default false.
	multi_line: boolean?,
	--- `.` matches a line end too. Default false.
	dot_all: boolean?,
}

--- Where a match is, and what its groups took: `first` and `last` are bytes of the text (counting from 1, as
--- `string.find`; `last` is `first - 1` for a match with nothing in it), `[n]` is the text of the group `n`
--- or `false` for a group that took no part in the match, and `names` has the same for the groups with a name.
export type Match = {
	first: number,
	last: number,
	names: { [string]: string | boolean },
	[number]: string | boolean,
}

export type RegexMatchesOptions = {
	--- At most this many (1 or more). Default all of them.
	limit: number?,
}

export type RegexLinesOptions = {
	--- At most this many lines (1 or more). Default all of them.
	limit: number?,
}

export type RegexReplaceOptions = {
	--- At most this many matches (1 or more). Default all of them.
	limit: number?,
}

--- A line that has a match: its number (counting from 1) and where the first match in it is, in bytes of the
--- line, as `Pattern.find` says it.
export type LineMatch = {
	line: number,
	first: number,
	last: number,
}

--- A pattern a person typed. Every method takes text that is UTF-8 (`text.valid`) and raises where it is not,
--- and reads it in time that grows with the text.
export type Pattern = {
	--- The first and last byte (counting from 1) of the first match at or after `init` (a negative
	--- `init` counts from the end), as `string.find` gives them; nil where there is none.
	find: (self: Pattern, text: string, init: number?) -> (number?, number?),
	--- The first match at or after `init`, with its groups; nil where there is none.
	match: (self: Pattern, text: string, init: number?) -> Match?,
	--- Each match, one after the other and not over one another (an empty match right after a match is not one).
	matches: (self: Pattern, text: string, options: RegexMatchesOptions?) -> { Match },
	--- Each line of the text (ended by `\n`, `\r\n` or a lone `\r`) that has a match in it: its number and where its first
	--- match is in it. A line is searched alone, so `^` and `$` are its edges.
	lines: (self: Pattern, text: string, options: RegexLinesOptions?) -> { LineMatch },
	--- The text with each match replaced, and how many were. A replacement that is text says `$1` or `${name}` for
	--- a group (`$$` for a `$`; a group that took no part is nothing); a function is given the `Match` and
	--- answers the text that goes there (`nil` or `false` leaves the match as it is). The function cannot wait.
	replace: (self: Pattern, text: string, replacement: string | (match: Match) -> string?, options: RegexReplaceOptions?) -> (string, number),
	--- The pieces of the text between the matches (one more than the matches); with a `limit` of n, n pieces at
	--- most, the last the rest of the text. A match with nothing in it splits between characters.
	split: (self: Pattern, text: string, limit: number?) -> { string },
}

--- A pattern: groups, `|`, repeats, `\d \w \s \b`, `\p{L}`, `(?i)`; no back-references and no
--- look-ahead or look-behind (it is refused with the words for it), so no pattern can hold the app.
--- @error Failure -- `invalid`, with `at` where the engine says where
function regex.new(pattern: string, options: RegexNewOptions?): Pattern
	return nothing
end

--- The text with each character a pattern would read as more than itself written so that it is read as itself.
function regex.escape(text: string): string
	return nothing
end

-- ---- process, time ---------------------------------------------------------------------------

export type ProcessSpawnOptions = {
	--- The program and its arguments; no shell reads them.
	argv: { string }?,
	--- Start from an empty environment (`env` is then all it has). Default false.
	clear_env: boolean?,
	--- The directory it starts in; one that is not there is `not-found` and names the folder.
	cwd: string?,
	--- Added to the environment of the app.
	env: { [string]: string }?,
	--- Written to its input, which is then closed (with `stdin = "null"`).
	input: string?,
	--- Ends a program that says more than this many bytes (line ends included).
	max_output: number?,
	--- Called when it ends: its status, the signal that ended it, whether `max_output` did, and whether
	--- `timeout` did.
	on_exit: ((code: number?, signal: string?, overflowed: boolean, timed_out: boolean) -> ...any)?,
	--- As `on_stdout`.
	on_stderr: ((line: string) -> ...any)?,
	--- Given each line as the program says it. A handler that waits (`time.sleep`, an `fs` call) holds the lines
	--- after it, and once the program has ended what it has not taken in within a quarter of a second is not
	--- given: what must be had whole is taken by a handler that does not wait (it hands the line to a task of its
	--- own), or read from what `process.run` gives with no handler.
	on_stdout: ((line: string) -> ...any)?,
	--- `"end"` ends a program that says more than `max_output` (the default); `"cut"` leaves it running and
	--- drops what is over, and `overflowed` says it.
	overflow: string?,
	--- `stdout = "raw"` and `stderr = "raw"`: output that is not text (a list ended by NUL) comes as
	--- written, in pieces and not lines.
	raw: boolean?,
	--- In a session of its own, which has no controlling terminal: it cannot open `/dev/tty`. Default
	--- false: in a group of its own.
	session: boolean?,
	--- `"lines"` (the default), `"raw"`, `"pipe"` (read with `child:read`), `"discard"` or `"inherit"`
	--- (the app's own); `stderr` may also be `"stdout"`, which says both to one place.
	stderr: string?,
	--- `"null"` (the default: empty, or `input`), `"pipe"` (written by `child:write`) or `"inherit"`.
	stdin: string?,
	stdout: string?,
	--- Ends it, and what it started, after this many seconds.
	timeout: number?,
	--- Names taken out of the environment.
	unset: { string }?,
}

export type ProcessRunOptions = {
	--- The list form: `process.run { "docker", "ps" }`.
	[number]: string,
	argv: { string }?,
	clear_env: boolean?,
	cwd: string?,
	env: { [string]: string }?,
	input: string?,
	max_output: number?,
	on_exit: ((code: number?, signal: string?) -> ...any)?,
	--- As in `process.spawn`: once the program has ended, what a handler that waits has not taken in within a
	--- quarter of a second is not given, and is not in the `stdout` this returns either.
	on_stderr: ((line: string) -> ...any)?,
	on_stdout: ((line: string) -> ...any)?,
	overflow: string?,
	raw: boolean?,
	session: boolean?,
	stderr: string?,
	stdin: string?,
	stdout: string?,
	--- Ends it, and what it started, after this many seconds.
	timeout: number?,
	unset: { string }?,
}

export type RunResult = {
	--- Its status; nil where a signal ended it.
	code: number?,
	signal: string?,
	--- Whether it ended with 0 and said no more than `max_output`.
	ok: boolean,
	timed_out: boolean,
	overflowed: boolean,
	--- What it said, as written, made valid text and with one final line end taken off; exactly as written
	--- with `raw`.
	stdout: string,
	stderr: string,
}

--- A program the app started.
export type Child = {
	pid: number,
	--- Sends a signal (`"TERM"` by default; `"KILL"`, `"INT"`, `"HUP"`, `"QUIT"`, `"USR1"`, `"USR2"`
	--- or a number); whether it was alive to be sent one.
	kill: (self: Child, signal: (string | number)?) -> boolean,
	alive: (self: Child) -> boolean,
	--- Writes to its input (`stdin = "pipe"`); waits for the program to take it.
	--- @yields
	--- @error Failure -- `broken-pipe`, `invalid`
	write: (self: Child, data: string) -> (),
	--- Closes its input.
	--- @yields
	close: (self: Child) -> (),
	--- Up to `n` bytes of what it says (`stdout = "pipe"`), at least one; nil when it has ended and all was
	--- read. A program that says more than is read waits to say it.
	--- @yields
	read: (self: Child, n: number?) -> string?,
	--- Waits until it has ended.
	--- @yields
	wait: (self: Child) -> { code: number?, signal: number? },
}

--- What `process.on_signal` gives: `stop` takes the function away and puts back what the signal did.
export type SignalHook = {
	stop: (self: SignalHook) -> boolean,
	active: (self: SignalHook) -> boolean,
}

export type ProcessSignalOptions = {
	--- Seconds since 1970 that the process began: only a process that began then is signalled, so that a
	--- number that was taken again by another program is not.
	started: number?,
}

--- Starts a program in a group of its own, so that what is sent to it reaches everything it started;
--- its output comes a line at a time. Everything that is wrong with the options is told before it starts.
--- @error Failure -- `not-found`, `denied`, `io`
function process.spawn(options: ProcessSpawnOptions): Child
	return nothing
end

--- Runs a program and waits for it, not for what it left running; the app's other work goes on meanwhile.
--- @yields
--- @error Failure -- `not-found`, `denied`, `io`, `cancelled`
function process.run(options: ProcessRunOptions | { string }): RunResult
	return nothing
end

--- The path of the program a name stands for, found as the app's `PATH` says; nil where there is none.
function process.which(name: string): string?
	return nothing
end

--- The words of a command line, each quoted for a shell if it needs it.
function process.quote(argv: { string }): string
	return nothing
end

--- The number of this process.
process.pid = 0

--- The path of the program that is running (the runner).
process.exe = ""

--- Sends a signal to one process; whether it was there. With `started` it is sent only if the process began
--- then. A group is not a process: a number under 2 is a mistake.
--- @error Failure -- `denied`, `io`
function process.signal(pid: number, signal: (string | number), options: ProcessSignalOptions?): boolean
	return false
end

--- The nice value of a process, or sets it.
--- @error Failure -- `not-found`, `denied`, `io`
function process.priority(pid: number, nice: number?): number
	return 0
end

--- Calls the function when the app is sent the signal (`"term"`, `"hup"`, `"int"`, `"usr1"` or `"usr2"`), with its name. The
--- first signal is the app's to answer; where a view is served it ends it (`ended = "signal"`) and the lines
--- after `serve` run; a second signal of the kind ends the app at once.
function process.on_signal(name: string, fn: (name: string) -> ...any): SignalHook
	return nothing
end

--- What goes off after the time: `cancel` and `stop` do the same, and say whether it was waiting.
export type Timer = {
	cancel: (self: Timer) -> boolean,
	stop: (self: Timer) -> boolean,
	active: (self: Timer) -> boolean,
	--- Waits again from now: for the time it had, or for `seconds` (which a timer that goes off every so often
	--- takes for the time between its runs, and which is then more than 0). Whether it was waiting: one that
	--- has gone off, or was stopped, is not started again (make another).
	--- @error string -- a time that is negative or further off than the clock can say
	reset: (self: Timer, seconds: number?) -> boolean,
}

--- Seconds since 1970.
function time.now(): number
	return 0
end

--- Seconds from a point that does not move back with the clock.
function time.monotonic(): number
	return 0
end

--- The time of a date as text, in seconds since 1970 (with the fraction of a second the text has): RFC 3339 and
--- ISO 8601, `2026-10-24T19:46:22+03:00`, `2026-10-24T16:46:22.5Z`, `20261024T164622Z` and a date alone
--- (`2026-10-24`, `20261024`, midnight). `T` may be a space, and a zone is `Z`, `+03:00`, `+0300` or `+03`, which
--- may stand after a space and be followed by its name, as `date` and `docker ps` write it
--- (`2026-10-25 13:57:05 +0300 +03`). A time without a zone is UTC: the library has no zone database, and
--- what a person's date is called is formatted on the page. A second of 60 is read, and the year is
--- four digits.
--- @error Failure -- `invalid`, with `at` the byte (counted from 1) it could not read
function time.parse(text: string): number
	return 0
end

export type TimeIsoOptions = {
	--- Write the time in UTC, with a `Z`; false writes it in the machine's zone, with its offset (`+03:00`,
	--- and `+00:00` for UTC). Default true.
	utc: boolean?,
	--- Digits of the fraction of a second, 0 to 9. Default 0.
	fractions: number?,
}

--- The time as text, `2026-10-24T16:46:22Z`.
--- @error Failure -- `invalid`, for a time that is not in the years 0000 to 9999
--- @error string -- `fractions` that is not a whole number from 0 to 9
function time.iso(seconds: number, options: TimeIsoOptions?): string
	return nothing
end

--- How far the machine's time zone is east of UTC at the time (now by default), in seconds: 10800 for
--- `+03:00`. 0 where the system cannot say.
--- @error Failure -- `invalid`, for a time that is not a number
function time.offset(seconds: number?): number
	return 0
end

--- Calls the function once after the seconds.
--- @error string -- a time that is negative or further off than the clock can say
function time.after(seconds: number, fn: () -> ...any): Timer
	return nothing
end

--- Calls the function every so many seconds.
--- @error string -- a time that is not above 0 or further off than the clock can say
function time.every(seconds: number, fn: () -> ...any): Timer
	return nothing
end

--- Waits the seconds; the app goes on with other work meanwhile.
--- @yields
function time.sleep(seconds: number) end

return pencere
