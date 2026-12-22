# The page and its program

What the page says to its program is the messages of the protocol (Section 9.2):

- `pencere.call(method, params, done, progress)` asks and is answered once;
- `pencere.subscribe(topic, params, on_value, on_error)` asks to hear a topic;
- `pencere.cancel(id)` gives either up;
- `print` and `warn`, `pencere.title` and `pencere.status`, below, are calls too;
- `pencere.json` encodes and decodes JSON (arrays and objects nested up to 127 levels, the outermost counting as the first: protocol, Section 4.5).

## Reading JSON

`pencere.json.decode(text)` is the reader the program's own messages are read with. It gives the value, or nil and why (`a comma or a brace was expected at 12`, the place counted from 1; nil alone for the text `null`). It reads a message of any length the limits of the protocol ([Section 9.3](../../spec/draft/pencere.md#93-carrying-them)) allow.

A member that is `null` holds nothing in what is decoded, as one that is not there does, so that `if changes.git then` reads both alike.

Where they mean different things:

- `pencere.json.has(object, key)` says whether the object had the key (`null` too);
- `pencere.json.is_null(object, key)` says whether it had it as `null`.

Both answer for every object decoded, those of the program's messages included, while the page has set nothing at that key.

What is decoded is encoded again as it was: its `null` members, and an empty list as a list.

## Sending

A message the program cannot take yet waits its turn (`pencere.send`, the raw word, says whether it took the message). The host holds the page to the limits of [What a host does for a kit view](host.md).

## What a call is given

- `method` and `topic` are strings;
- `params` is nil or a table;
- `done`, `progress`, `on_value` and `on_error` are nil or functions;
- and the `id` of `pencere.cancel` is the number a request was given (a whole number from 1).

Anything else is a mistake of the script, at its line ([The Lua page API](page.md)).

`done(result, err)` is called once when the program answers a call, with its `result`, or with `nil` and `err`, `{ code =, message = }`. `progress(report)`, `on_value(value)` and `on_error(err)` are called as the program says. What each of them returns is the page's reply to it, as `handle`'s is ([What a reply may ask](events.md#what-a-reply-may-ask)): `nil`, `true`, `false` or a table. A function that has nothing to ask returns nothing, and one that returns a number or a string is a mistake of the script ([What a reply may ask](events.md#what-a-reply-may-ask)).

`pencere.call` and `pencere.subscribe` give back the number of the request, which the kit chooses, from 1 and up.

## The end of a subscription

A subscription the program refuses, or ends with an error (protocol, Section 9.2), calls `on_error` once with the error, `{ code =, message = }` as a call's. The subscription is then over, and no value follows. Without an `on_error` it ends without a word.

A subscription is answered by an error and by nothing else: a `response` with a `result` to a `subscribe` is ignored.

## After a request is given up

What the program says after the page gave a request up (`pencere.cancel`), or after it ended, is not told to the page. A `response`, `push` or `progress` whose `id` is a whole number from 1 that the kit has given out and has no request for is dropped, and so is one of a kind that request does not take.

Only a message with another `id` reaches `message`.

A page that numbers its own messages (`pencere.send`) takes its numbers from beyond those the kit gives out (the kit takes the next one for each request, and for each line of `print` and `warn`), as the protocol has it that no two requests of a page share one.

## What the terminal hands the program

A program that takes things while it runs (protocol, [Section 10.9](../../spec/draft/pencere.md#109-something-for-the-program-to-take): an address the person opened, a file, a folder) tells its page of each through a topic of the reserved names, `pencere.take`.

The page subscribes with `pencere.subscribe("pencere.take", nil, function(take) ... end)`, and each thing is one value:

- `{ url = }`;
- `{ file =, line =, column = }` (the `line` and the `column` only when there are any);
- or `{ folder = }`.

The page has it at once, as the program's library pushes it when it reads it. What came before the page had subscribed is its first values (up to eight).

A program that takes nothing answers `not-found`, which `on_error` is told.

A page that does not subscribe cannot tell that the topic is there, and neither `pencere.version` nor the version of `lua` changes for it.

## A page that starts again

A page may start again while its program runs on: the terminal was restarted and shows the view anew (protocol, [Section 10.7](../../spec/draft/pencere.md#107-restart)), or the page failed and its program showed it again from the start (protocol, [Section 9.8](../../spec/draft/pencere.md#98-kit-views); the program's library does this at most once a minute). It begins with nothing. The terminal keeps neither the page's state nor the text of its fields.

So what the program holds for the page (a filter, a sort, what is folded) the page reads back from the program's first answer, and does not overwrite with its own empty state. State the program shapes its answers by, such as a filter or a sort, has one owner: the program.

### Keeping the page's state: `kept.read` and `kept.keep`

State that only the page holds (the item that is open, where the cursor is, what the person has typed) the page leaves with the program's library, which keeps one value of the page in memory, for as long as the program runs. The template of `pencere new` has the helper for it, `lib/kept.lua`, which asks nothing of the kit:

```lua
local kept = require("./lib/kept")

-- Once, as the page opens: what it left, and whether it is shown again after it failed.
kept.read(function(was, failed)
	if type(was) == "table" then
		draft = was.draft -- what the person wrote comes back always
		if not failed then
			open, cursor = was.open, was.cursor -- the place does not come back after a failure
		end
	end
	return true
end)

-- After each event: sent only where it differs from what was sent last.
kept.keep({ draft = draft, open = open, cursor = cursor })
```

- **`kept.read(done)`** asks once, when the page opens (a second call is an error), and calls `done(was, failed)`. `was` is the value the page left last, or nil when it left none. The page may ask at the same time as it asks the program for what it shows (`boot`, say).
- **`kept.keep(value)`** leaves a value, after each event: it sends only a value that differs from the last one, as `pencere.json.encode` writes the two, and what it sends is the value as it was given, not the table the page changes in place afterwards. `kept.keep(value, seconds)` is for what changes at every key: the value is sent once it has stood still for that long, and a value that comes while another waits takes its place.
- **Until the answer to `kept.read` has come** `kept.keep` sends nothing, so that a page that opens empty cannot write over what it was left, and it does not hold the value back for later: what the page changes in that time is not left. What the answer means for a change made meanwhile is the page's to decide: it shows nothing a person can change until the answer has come, or it lets what the answer brings win over what changed in the meantime.
- **After a failure** the page decides what to put back, since the program cannot know whether what was kept made it fail: the text the person wrote and the lists the person made, and not the place the page was at (the item that is open, a filter the page itself applies, what is folded, the cursor), which `failed` tells the page to leave out. The next `kept.keep` writes those empty. After the terminal restarts nothing is left out.
- **When the program answers with an error** the helper tells three things apart by the code (the tries and the times are constants at the top of `lib/kept.lua`):
  - `not-found`, the program's library has no such call: the helper says nothing for as long as the page lives, and `kept.read` ends with nothing left (`done(nil, false)`).
  - `message-too-long` and `bad-params`, the program refuses a value: what the program holds stays what it was, and the value is not sent again for as long as it is the page's value. A different value is sent, and if the page then comes back to the refused one, it is tried once more. A value whose JSON text is over a million bytes is taken for refused without asking: a call that says more than a page may say at once (1 MiB) is not refused, it ends the page.
  - any other code is a failure of the moment, `not-read` among them. The helper sends the value again, three times at most and a second apart, and lets it go if a different one has come in the meantime. When the tries are over the value is let go of and is not taken for refused: the next `kept.keep` of the same value tries again. `kept.read` asks again three times at most, a quarter of a second apart, and then ends with nothing left, and the helper says nothing for as long as the page lives: a page that was not told what it left does not write over it.

### The two calls: `pencere.kept` and `pencere.keep`

The helper is two calls of the protocol ([Section 9.2](../../spec/draft/pencere.md#92-the-six-messages)), answered by the program's library itself and never asked of the application:

- `pencere.call("pencere.kept", nil, done)` answers `{ value = … }`: the value left last, and nil when none was. For the view shown again after the page failed it answers `{ value = …, failed = true }`; the view after that has no `failed`.
- `pencere.call("pencere.keep", { value = … }, done)` replaces the value, and answers `{}`. The value is any JSON value, `null` included; the page puts what it has to put back into one table. Nil cannot be a member of a table, so `{ value = nil }` is a table with no `value`: the helper sends nil as `null`.

A page that makes the calls itself asks first and leaves nothing until the answer to `pencere.kept` has come: a page that opens empty and leaves before it knows what it was left writes over it.

A `pencere.keep` that is refused leaves what was kept as it was:

- `not-read`: the view has not asked (`pencere.kept`) since it began, so that a page that has not asked cannot write over what it was left;
- `bad-params`: the `params` are not a table with a `value`;
- `message-too-long`: the value does not fit an answer.

A program whose library does not know the pair answers `not-found` to both, and the page works as it did, with nothing kept.

## `print` and `warn`

`print(...)` and `warn(...)` are global functions of the page: the script has them, and so has every script it requires and every module of the kit's library, as it has `pencere`. A script that assigns a name `print` or `warn` of its own has its own, in its own globals, as it does for any name. They return nothing.

A page has no screen to print to, no standard output and no files, and the program that shows it may be on another machine. The line goes to the program, which writes it to its log: not to the screen, and not to the page.

Each call sends one `call` (protocol, Section 9.2) of the reserved method `pencere.log` with the params `{ text = <the line>, level = "info" | "warn" }`: `"info"` for `print`, `"warn"` for `warn`.

It is an ordinary call of the page's, which the program's library answers itself, with `{}`, without a handler of the application's. It goes through the same queue as the page's other messages, in order, and counts toward the messages to the program a call may say ([What a host does for a kit view](host.md)).

A page of any kind may send it (a `web` view's page as well), and nothing in the interface, the bridge or the host changes for it. The answer is the prelude's: it is never delivered to the page's `message`.

- **The line** is each argument made text as `tostring` makes it, joined with a tab, so `print("a", 1, nil, true)` says `a<TAB>1<TAB>nil<TAB>true`. A line may hold line breaks. A line of more than 8192 bytes is cut at that many, never inside a character (the cut goes back to the character before it), and ends with `… (N more bytes)`, `N` the bytes that were left out.
- **At most 64 lines are out at once**: waiting to be sent, or sent and not yet answered. A line printed while 64 are out is dropped, and counted. When there is room again (for it and for what follows), one `warn` line, `N lines of print were dropped`, is sent before the next line, and the count starts again. A program that never answers costs the page the 64 lines and nothing more: what the page remembers of its lines does not grow.
- **A program that has no `pencere.log`** answers `not-found`. From then on, for as long as the page lives, `print` and `warn` say nothing (they are no-ops, and what was waiting to be sent is let go). A program whose library serves it need not keep what it is told: a program MAY cut a line or leave one out (protocol, Section 9.2).
- **A page that fails** says the last 16 lines that were waiting for the end of its call before it is closed, so that a page that printed and then made an error has said what it printed. It says nothing else it was going to say (a `pencere.call` made in the call that failed is not made). A script that fails in its first run, the one that starts it, says nothing: no page starts.
- **The line is what the page says**, untrusted as everything the page says is: a program writes the control characters in it as a visible escape before it writes it to a place a terminal may read (protocol, Section 9.2).

Neither `pencere.version` nor the version of `lua` changes for `print` and `warn`: a page that does not use them cannot tell that they are there.

## The title and the status

A page says what its terminal is to know of it while the person looks elsewhere:

- `pencere.title(title)` names what the view shows (a file, a container): the program's library titles the pane with the program's name and it. Nil asks the program's name back.
- `pencere.status(status)` says what the page is doing: `{ state = "idle" | "working" | "blocked" | "done" | "error", percent =, text =, id = }`, with `percent` 0 to 100, `text` what the work is called and `id` which of the works it is (`"copy"`, `"build/test"`; none for the program itself). Nil takes back what the page said.

Each call sends one `call` (protocol, Section 9.2) of a reserved method, `pencere.title` with `{ title = }` and `pencere.status` with the status as its params, and none where nil is given; the program's library answers it itself and writes what changed to its terminal (protocol, Section 7.3). The page is told nothing of the answer. The program says its own with its library, and for one `id` the last to speak stands. What a page left `working` or `blocked` goes when the page does, so a page that starts again says it again.

An argument of another shape raises an error at the line that gave it. `pencere.has("title")` and `pencere.has("status")` say whether the kit has them.

## The other scripts of the bundle

The entry of the bundle is the script, and it may split itself over the other files of its bundle whose media type is `text/x-lua` with `require`, by Luau's own rules for requiring by string, so that the editors and the language server of Luau read the paths as they are meant:

- A path starts with `./` or `../` and is relative to the requiring script's own path in the bundle (`require("./screens/logs")` in `app/main.lua` is `app/screens/logs`; the script's path is the `path` its manifest names).
- A path has no extension: `name` is the script `name.luau` or `name.lua`, or the script `name/init.luau` or `name/init.lua`, and it is one of them, or an error.
- An `init` script is the module of its directory. Within it `./` is relative to the directory's parent, and `@self/` is the directory itself (`require("@self/child")`).
- The bundle is the whole world, with the kit's library beside it ([The kit's library](library.md)). These are all errors that say the path:
  - a path that goes out of the root of the bundle with `../`;
  - an absolute path;
  - a path with no `./` or `../`;
  - an alias other than `@self` and `@pencere` (there is no configuration file to define one);
  - a file that is in the bundle but is not typed `text/x-lua`;
  - and a name the bundle has nothing at.

  They are raised at the line of the `require`. `require` reads no file of the system.

- A script runs once per page, in a thread with globals of its own like the entry's, when it is first required. What it returns (exactly one value) is what every `require` of it returns.
- A script that requires itself through others is an error that names the chain (`require cycle: a.lua -> b.lua -> a.lua`). The entry is not a module: it cannot be required.
- An error in a required script, a syntax error included, says the script's own path and line (`screens/logs.lua:12: ...`); the entry's say its path as well.
- The text of the scripts a page loads, the entry's too, is held to the size of a script together (the floor of [What a host does for a kit view](host.md): 4 MiB): a `require` past it is an error that says so.
