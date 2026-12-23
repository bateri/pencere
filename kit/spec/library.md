# The kit's library

`require("@pencere/<name>")` is a module of the **kit's library**: Luau that the kit writes on this page API alone ([the topics of the page API](../SPEC.md), and nothing of the interpreter's besides), at the kit's version, for what every page would otherwise write again.

A host that runs the kit's interpreter MUST give a script the library of its own kit's version; the kit's sandbox does (`pencere_sandbox::library`). A page needs nothing else to use it, and MAY write its own instead.

- The alias is `@pencere`, in any letter case, as Luau's aliases are.
- A module of the library requires another with `@pencere/`, `./` or `@self/`, as the scripts of a bundle require one another, and reaches no script of the bundle: a path past the library's root is an error.
- A script of the bundle reaches the library through the alias alone, as no path of a bundle has an `@` in it.
- A module made of several files has the others as its parts (`@pencere/languages/sql`).
  - A script of the bundle cannot require them (`@pencere/languages` is the module, and the only name it has); only the library's own modules can.
  - What they are may change with any version of the kit.
- A name the library has nothing at is an error, raised at the line of the `require`, that says so (`the kit's library has no module "x"`).
- A module runs once in a page, as a script of the bundle does.
- An error at a line of a module says the module and the line (`@pencere/syntax:12: …`). An error a module raises for what its caller gave it says the caller's line.
- The modules do not count toward the size of a script ([What a host does for a kit view](host.md): 4 MiB). The kit holds them to 1 MiB together.
- The kit's parts are in four layers: the host, the prelude, the library and the app ([`README.md`](../README.md), "Where a part of the kit goes").
  - What a layer uses is below it:
    - a module of the library is what an app could have written on the page API, and requires no script of an app;
    - the prelude requires no module of the library.

## `@pencere/syntax`

A language that colours an editor is the page's, and `@pencere/syntax` makes one the way CodeMirror's `StreamLanguage` does.

### Defining a language

`Syntax.define { name =, start =, token =, copy =, equal =, blank =, styles = }` (with `local Syntax = require("@pencere/syntax")`) reads a line a token at a time:

- `token(stream, state)` takes at least a character from the stream and says the name of its style, or nil.
- The state carries what a line leaves open to the next:
  - `start()` is the state before the first line;
  - `copy` and `equal` copy and compare two states, by default tables all the way down;
  - `blank(state)` is told of a line with nothing on it.

### The styles of a language

`styles` gives a name a look, a decoration's (`color`, `background`, `weight`, `italic`, `underline`, `strike`):

- a name may be several apart (`"keyword strong"`, the later's look over the earlier's);
- a dotted one falls back to what is before its last dot (`"string.special"` to `"string"`);
- and one no style says is not coloured.

### The stream

The stream is the line, its `\r` left out (`string`), and where it is (`pos`, and `start` where the token began, bytes from 1). It has:

- `sol()`, `eol()`, `peek()` and `next()` (a character is a whole UTF-8 sequence);
- `eat(match)` and `eat_while(match)` (a character is itself, a longer string a Lua pattern the character matches, a function says yes or no);
- `eat_space()`, `skip_to_end()`, `skip_to(text)`;
- `backup(count)` (characters);
- `column()` and `indentation()` (a tab to its next stop);
- `match(pattern, consume, case_insensitive)` (a Lua pattern read where the stream is: the text matched or its captures, taken unless `consume` is false);
- and `current()`.

A `token` that takes nothing fails the page, as any error of the language's does, in words that say the language's name and the line (`sql: line 12: …`).

### The tokens of a text

- `language:tokens(text, state, tab_width)` is a line's tokens, `{ from =, to =, name = }` in bytes from 1 with the end not in the range ([Counting](counting.md)), so that `string.sub(text, from, to - 1)` is the token, for a text that is not in an editor.
  - `state` is the state before the text, `start()`'s where nil.
  - `tab_width` is what a tab is to the stream's columns, 4.
- `language:look(name)` is the look its styles give a token's name (a copy; nil for none), found as the syntax finds it.

### Colouring an editor

`Syntax.new(language, id, { layer =, step =, margin =, tab_width = })` colours the editor `id` with the language.

A syntax keeps the state before every 32nd line of the document (a checkpoint) and before each line of the window it colours, and no other, so that what it holds grows with a document 32 lines at a time. A line whose state it does not keep is read from the checkpoint before it.

The syntax is given every event of the page (`syntax:handle(event)`):

- an `edit` makes it read again from the first line the change touched (from the checkpoint before it, where that line's state is not kept) until a line whose state is kept ends in the state it ended in before;
- a `viewport` says what to colour;
- for those two it does a call's work at once;
- any other event (the pointer moving, a key) costs it nothing, what is left being its timer's.

The syntax colours the lines in view and `margin` lines on each side (as many as are in view) in the layer `layer` (`"syntax"`), a line again only where it or the state before it changed, and takes away what it coloured out of them.

### What a call reads

- One call reads at most `step` bytes (20 000), the lines to colour first, and a line to its first 10 000 characters (the state after it is the state there).
- The syntax holds at most 10 000 decorations for the page, half of what one answer may hand the editors (a line that would take it past that waits for the next call).

Where the lines in view are further on than a call reads to:

- they are coloured from the state the language starts in;
- and the calls after read on to them and colour again what that got wrong.

### What it asks of the editor

A syntax asks the editor for its colours itself (`pencere.tell_editor`), as it is given an event: the page does nothing for them but call `syntax:handle(event)`.

While there is more to do (`syntax:busy()`) the syntax goes on by itself, a call a frame:

- a timer of its own (`pencere.time.after(0, …)`) wakes the page;
- the syntax does the next call;
- and asks the editor for what it found, so that a large document is coloured to its end with no event of the person's.

`syntax:work()` does a call at once, for a page that wants one.

### Ending a syntax

`syntax:close()` ends the syntax for a page that colours the editor another way from then on (the language of the file changed):

- its timer is cut;
- its layer is emptied of what it coloured;
- and `handle`, `work` and a second `close` do nothing after it.

The page makes the syntax that takes its place after the close. That one has not seen the viewport the editor told, and is given it before it colours anything:

```lua
syntax:close()
syntax = Syntax.new(language, "code")
syntax:handle(last_viewport) -- the last `viewport` event of the editor
```

## `@pencere/languages`

The languages an editor reads are the page's, and `@pencere/languages` (with `local languages = require("@pencere/languages")`) knows the kit's as CodeMirror's `@codemirror/language-data` does.

A **description** of each says what it is called and how a file in it is told, and costs nothing to keep. The **language** is built from one only when a page loads it.

### A description

A description is a frozen table:

- `name`;
- `aliases`, its other names;
- `extensions`, what a file's name ends in after its last dot;
- `filenames`, whole names of files in it (`"Makefile"`, `".bashrc"`);
- `patterns`, Lua patterns a file's whole name in lower case is in it by (`"^dockerfile[%.%-]"`);
- `interpreters`, the programs a `#!` first line runs a script in it with, without their version (`"python"`);
- and `first_line`, a Lua pattern the first line of a file in it matches (`"^%s*<%?xml"`), or nil.

Names, aliases, extensions and file names are matched in any letter case.

### The kit's languages

The kit's languages are C, C#, C++, CSS, Diff, Dockerfile, Go, HTML, INI, Java, JavaScript, JSON, JSX, Kotlin, Less, Lua, Makefile, Markdown, PHP, PostgreSQL, Python, Ruby, Rust, SCSS, Shell, SQL, SQLite, Swift, TOML, TSX, TypeScript, XML and YAML. None is plain text: that is the page's word for a file in none of them.

### Finding a language

- `languages.list()` is every description, sorted by name in any case, a new list each call.
- `languages.find(name)` is the description whose name or one of whose aliases is `name`, in any case, or nil.
- `languages.detect(path, first_line)` is the description of the file at `path` (its whole name, after the last `/` or `\`; nil for a document with no name) whose first line is `first_line` (or nil), by:
  - its whole name (`filenames`);
  - then `patterns`;
  - then its extension;
  - then its first line: the program of a `#!` line (the one `env` is given, past its options and settings; `python3.12` is `python`), then `first_line`.
  - The result is nil where none of them says a language.
- `languages.load(which)` is the language `which` says (a name or an alias in any case, or a description), built the first time it is asked for and the same table after; nil for a name the module does not know.
- `languages.loaded(which)` is the language where it has been built, nil otherwise: for a page that would not build one in a call that is short of time.
- An argument that is neither a name nor one of the module's descriptions is an error at the caller's line.

### A language

A language is a frozen `{ name =, description =, syntax =, config = }`:

- `syntax` is a language of `@pencere/syntax`: `Syntax.new(language.syntax, id)` colours an editor with it, and `language.syntax:tokens(line, state)` a text that is not in one.
- `config` is what an editor is told of the language, in the editor's own options ([The editor](editor.md#an-editor-and-its-language)):
  - `comment`, `indent` (in Rust's syntax), `folds` (`"indent"`), `pairs`;
  - and `hard_tabs` and `tab_width` only where the language or its one formatter fixes how it indents (Go and the Makefile, tabs; Rust and Python, four spaces; YAML, two spaces and no tabs).

A page gives `config` to an editor as it is (`pencere.editor(id, language.config)`), its own options in a copy (`table.clone(language.config)`). A page that gives the editor another `tab_width` gives `Syntax.new` the same.

### Loading a language

Requiring the module builds no language: it reads its descriptions alone, and the module of readers a language is built with is required when it is first loaded.

A language that holds another loads the other by name, through the module, when it first meets it:

- HTML loads its scripts and styles by the tag's `lang` or `type` (`lang="ts"`, `type="module"`, `type="text/css"`), a script being read to the tag that closes it, on its own line too;
- Markdown loads the code in a fence, by the first word of the fence's info.

A held language the module does not know is read as text.

A reader takes at least a character a token and does work in proportion to the line. Where nothing is open at a line's end, a reader leaves the empty state `{}`, which the lines after it share.

### SQL

SQL is three descriptions that share one reader.

- `PostgreSQL` and `SQLite` each read the characters the two databases read apart as its own does:
  - `[` (a subscript or `ARRAY[…]` in PostgreSQL, a quoted name in SQLite);
  - `?` (an operator of `jsonb` in PostgreSQL, a parameter in SQLite);
  - and `@name`, `$name` (parameters of SQLite).
- `SQL`, for a file that does not say its database, reads the forms of both:
  - a `[` right after a name or a bracket is a subscript and any other opens a name;
  - `?|` and `?&` are operators and any other `?` is a parameter.
- Each of the three reads:
  - `--` and `/* */` comments (nested in PostgreSQL);
  - strings in `'` over lines (`''` a quote in one);
  - `E'…'` and `X'…'`;
  - `$tag$…$tag$` (PostgreSQL's and SQL's);
  - quoted names in `"` and in `` ` `` (SQLite's and SQL's);
  - `$1` and `:name` parameters and `::` casts.
- `#` is no comment: PostgreSQL's `#>` is an operator.

### The looks of the tokens

`languages.styles` is the one table of looks every language names its tokens from (a look is what `Syntax.define`'s styles say one is), frozen, in the theme's roles:

| Tokens                                                       | Look                             |
| ------------------------------------------------------------ | -------------------------------- |
| `keyword`, `heading`                                         | `accent` (`heading` bold)        |
| `keyword.modifier`, `variable.special`                       | `accent`, italic                 |
| `string`, `code`, `inserted`                                 | `success`                        |
| `number`, `atom`, `constant`, `attribute`, `list`, `changed` | `warning`                        |
| `type`                                                       | `info`                           |
| `link`, `url`                                                | `info` (`link` underlined)       |
| `tag`, `deleted`                                             | `error`                          |
| `invalid`                                                    | `error`, a wavy underline        |
| `comment`, `quote`                                           | `dim` toward `quiet`, italic     |
| `punctuation`, `operator`, `meta`                            | `foreground` toward `background` |
| `function`, `property`, `string.special`, `escape`, `regexp` | mixed from two roles             |
| `emphasis`, `strong`, `strike`                               | the face's alone                 |

`languages.look(name)` is the look a token named `name` has by `styles`, as `language:look` finds it ([The kit's library](library.md#penceresyntax), `@pencere/syntax`), or nil. It is for a page that colours code that is not in an editor.

## `@pencere/fuzzy`

What a person types, found in texts the way a picker, a palette or a filter finds it (`local fuzzy = require("@pencere/fuzzy")`).

### What matches

A pattern is in a text where each of its characters is there, in order, with anything between them. A space in the pattern is not looked for.

### How a match scores

Of the ways a pattern is in a text, the one that scores best is taken, as fzf's second algorithm scores it:

- a character scores more at the start of the text and of a word (after a space, after one of `/ \ : , ; |`, after any other character that is not a letter or a digit, a capital after a small letter, a digit after what is not one);
- a run scores more than the same characters apart;
- a gap costs;
- and a first character late in the text costs a point for each character before it, at most five.

### Matching one text

`fuzzy.match(pattern, text, options)` is the score and the places of the pattern's characters, or nil where it is not there.

- The places are bytes from 1, in order, the byte each character starts at, as in [Counting](counting.md); in a text that is not UTF-8 they are a byte a character.
- A text is matched in its first 64 KiB.
- An empty pattern is in every text, with a score of 0 and no places.
- `options.case` is `"smart"` (the default: a capital is told from its small letter only where the pattern has a capital), `"ignore"` or `"respect"`.
  - A letter is lowered by Unicode's simple mapping for ASCII, Latin-1, Latin Extended-A, the letters in pairs of Latin Extended-B and Latin Extended Additional, Greek, Cyrillic, Armenian and the full-width Latin letters, and any other is compared as it is.
- With `options.path` the text is a path:
  - a `/` and a `\` are one character;
  - a pattern with a `/` in it is matched against the whole path;
  - and any other pattern, where it is in the path's last part (the name; a separator at the end left out), scores above any match that is not.
- `options.highlight` says which places (the score is the same):
  - `"best"` (the default), those that gave the score;
  - or `"first"`, where the pattern is first all there, from as late a first character as that allows.
- A match whose table of scores would pass 32 768 places is scored along the places `"first"` gives.

### Filtering a list

`fuzzy.filter(pattern, items, options)` is the items the pattern is in, `{ { item =, index =, score =, positions = }, ... }`:

- a higher score first, and of two the same the earlier item;
- with an empty pattern every item in order.

Its options are those of `match` and two of its own:

- `text` (an item's text where the items are not strings: a function of the item, or the name of its field; a number is its digits);
- and `limit` (how many to keep at most: the best, kept as they are found).

The call does all at once.

### Searching a step at a time

`fuzzy.search(pattern, items, options)` (the same options) goes through the items a list holds when it is made a step at a time:

- `search:step(budget)` goes through at least one item, until what it compared (bytes of text and places of the tables of scores) comes to `budget` (60 000 unless said, some milliseconds), and says whether it is over;
- `search:results()` is the best so far, in order (a list without a `limit` is sorted again as it grows: a long one is searched with a limit);
- `search:progress()` is how many items it went through and of how many;
- `search:done()` is whether it goes no further (it went through every item or was cancelled);
- `search:cancel()` stops it, keeping what it found;
- `search:run(on_progress)` does a step at once and returns what `on_progress(search)` returns for it: whether a frame is worth drawing, for the page to return. It then goes on by itself, a step a frame: a timer of its own (`pencere.time.after(0, …)`) wakes the page, does a step and tells `on_progress`, which says the same of that step, until it is done or cancelled;
- `search:narrow(pattern)` is a search for `pattern` in its place, with its items and options, and cancels it:
  - where every text the new pattern is in, the old one's is in as well (its characters in the new pattern's in order, told apart in case no less), it goes only through what the old one found and the items it had not gone through.

An error a list's item gives (no text) is the caller's, at its line; in a step `run` goes on with, the page's.

### Marking the places

`fuzzy.spans(text, positions, look, from, to)` is the text as parts of a text of many looks (`pencere.rich`):

- the characters at the places in `look`, what a `pencere.span` says (`color`, `weight`, `italic`, `underline`, `strike`, `family`, `bg`, `link`; `{ color = "accent", weight = 700 }` where none is given);
- the rest in the element's own look.

The places are bytes from 1, as `fuzzy.match` gives them.

`from` and `to` (a range `[from, to)` of bytes, `1` and `#text + 1` where left out) take a part of the text, the places counted in the whole:

- places outside the part are passed over;
- and one inside a character of a text in UTF-8, as an end of the part is, is an error at the caller's line.

The call makes at most 1 024 parts, the rest plain in the last.

## `@pencere/keys`

Keys as a page writes them (`"cmd+shift+k"`, [Commands and dragging](commands.md)), as a person reads them (`local keys = require("@pencere/keys")`).

### Reading keys

`keys.parse(words)` is `pencere.keys(words)` with the key checked and named as a key event names it (`"page_up"`, `"delete"`, `"enter"`, `"escape"`, `" "`, `"f1"` to `"f20"`, or one character, a letter in its small form: `"CMD+Shift+K"` is the key `"k"`), or nil and why for words that are not keys.

### Caps and labels

- `keys.caps(words, options)` is a cap for each key (`{ "⇧", "⌘", "K" }`).
- `keys.label(words, options)` is the label: on a Mac the caps with nothing between (`"⇧⌘K"`), elsewhere joined by `+` (`"Ctrl+Shift+K"`).

`words` are words or what `keys.parse` made; words that are not keys are an error at the caller's line.

### On a Mac

A Mac writes the modifiers in the order ⌃ ⌥ ⇧ ⌘ and the arrows `↑ ↓ ← →`.

A Mac writes the other keys that are not characters as words, as any other platform does (`Enter`, `Esc`, `Tab`, `Backspace`, `Delete`, `Space`, `Home`, `End`, `PageUp`, `PageDown`), unless the page asks for their glyphs (`options.symbols`, below):

- `⇞ ⇟` (page up, down);
- `↖ ↘` (home, end);
- `↩` (enter);
- `⎋` (escape);
- `⇥` (tab);
- `⌫` (backspace);
- `⌦` (delete);
- `␣` (space).

### On any other platform

Any other platform writes `Ctrl`, `Alt`, `Shift`, `Super` (`Win` on Windows) in that order and `Up`, `Down`, `Left`, `Right`, `PageUp`, `PageDown`, `Home`, `End`, `Enter`, `Esc`, `Tab`, `Backspace`, `Delete`, `Space`.

### Function keys and letters

A Mac and any other platform both write a function key `F5` and a letter as a capital (ASCII, Latin-1, Latin Extended-A, Greek and Cyrillic; another character as it is).

### The command key and the main modifier

`cmd` is the command key, matched as it is and never as control: elsewhere than on a Mac it is the system's logo key, `Super` (`Win` on Windows).

`mod+…` is the host's main modifier ([Commands and dragging](commands.md)): `⌘` on a Mac, `Ctrl` elsewhere.

### The symbols and the platform

- `options.symbols` is whether a Mac writes the glyphs of the keys above (false where it is not given, unless `keys.set_symbols(true)` said so for the page; `keys.symbols()` says which).
- `options.platform` is `"mac"`, `"windows"`, `"linux"` or `"other"` (a platform a page does not name: written as Linux is).
  - Where it is not given it is `keys.platform()`, which `keys.set_platform(name)` sets for the page and which is the host's keyboard convention, `pencere.keyboard()` ([Commands and dragging](commands.md)), or `"mac"` where the page API says none.
  - Windows writes the command key `Win`, Linux and `"other"` `Super`.

### Matching a key event

`keys.matches(event, words)` is whether a key event (`key` or `key_up`, or a table with no `type`) is those keys:

- command and control held as the keys say, no more and no fewer;
- and the same key as the host reads a command's keys ([Commands](commands.md#the-keys-of-a-command)): keys that name neither shift nor alt are the character the key typed (`event.key`, in either case; a character that has no case is the key whether shift typed it or not, and in a press that is text, whether alt did), keys that name shift or alt are the character it types alone (`event.base`) with exactly the modifiers they name.

An event of another type is not those keys.

## `@pencere/markdown`

`@pencere/markdown` (with `local markdown = require("@pencere/markdown")`) reads Markdown and draws it.

### The dialect

The dialect is CommonMark (0.31.2) with GitHub's extensions (GFM):

- tables, their columns aligned as the delimiter row says (`\|` a pipe in a cell);
- task lists;
- strikethrough (`~` or `~~`);
- and the links that need no brackets (`www.…`, `http://…`, `https://…`, `ftp://…`, an address of mail).

HTML in the text, a block of it or a tag in a line, is kept as the text it is and drawn so, never run.

A reference to a character is the character HTML names (every name of WHATWG's list, and numbers).

### The tree of a text

`markdown.parse(text)` is the tree of the text, read at once: `{ type = "document", children = { block, ... } }`.

Every block says the lines of the text it came from: `line` (from 1, [Counting](counting.md)) and `lines`.

A block is:

- a `heading` (`level`, `children`);
- a `paragraph` (`children`);
- a `quote` (`children`);
- a `list` (`ordered`, `start`, `tight`, `children`: its items);
- an `item` (`checked`: nil, or true or false for a task; `children`);
- `code` (`language`: the first word of its fence's info, or nil; `info`; `text`, its last line break left out);
- `html` (`text`);
- a `rule`;
- or a `table` (`align`: a list of `"left"`, `"center"`, `"right"` or false; `head`: a list of cells; `rows`: a list of lists of cells; a cell is a list of inlines).

An inline is:

- `text` (`text`);
- `emphasis`, `strong` or `strike` (`children`);
- `code` (`text`);
- a `link` (`href`, `title`, `children`);
- an `image` (`src`, `title`, `alt`: its description as plain text);
- `html` (`text`);
- a `softbreak` or a `hardbreak`.

An address is written as commonmark.js writes it: a byte an address may not hold, or one that is not printable ASCII, is `%XX`.

### Drawing a document

`markdown.render(document, options)` is the element of a document, a column of its blocks:

- a paragraph is a text of many looks that wraps;
- a heading is such a text, bold, in the size `headings` gives its level (`{ 22, 18, 16, 14.5, 13.5, 13 }`), with the role of a heading;
- a list is a column of rows, a marker and the item's blocks (a task's marker a checkbox);
- a quote is its blocks beside a bar;
- a table is a grid with a column for each of its columns (at most 64);
- a block of code is a box in the terminal's font;
- HTML is a box of its text;
- a rule is a line.

The `options` of a draw are each optional:

- `id`, the start of the names of its elements (`"markdown"`);
- `colors`, roles of the theme:
  - `text` (its words; the box's where nil);
  - `quiet` (`"dim"`);
  - `link` (`"accent"`);
  - `code` (`"raised2"`);
  - `head` (`"raised1"`);
  - `quote` and `rule` (`"border"`);
- `gap`, the points between blocks (12);
- `size`, the size of the text the page sets, for what it works out before the layout (13);
- `link`, `code`, `image` and `languages`, below;
- `selectable` (true), whether its words can be selected and copied ([Selecting words](elements.md#selecting-words));
- and `limit`, the most elements it makes (10 000), what is past it left out and an "…" in its place.

The words of a document are selected as they read, marks of Markdown (`**`, a code's fence) left out: its blocks an empty line apart in a copy, the items of a tight list a line apart, a list's markers and numbers as they are drawn, a table's cells a tab apart, and nothing for a checkbox, a rule or an image the page draws. `markdown.words(document, options)` is all of them, as ⌘C copies them: what a page gives a long list of its own (`box:list`'s `words`) for a row that is a whole text. A `code` of the page's is taken to draw the code's text, and an `image` of the page's no words: mark what a `code` draws besides with `selectable(false)`, so that a copy of a block that is not on the page is what one on it is. A long list inside such an element need not say `key` and `words`: its rows that are not made are left out of a copy.

An option it has no such name for, or one of the wrong kind, fails the page at the line of the page's call.

Two draws on one page have different ids.

### Links, images and code

A link is a part of a text named `<id>/link/<n>`.

Given the page's events, `markdown.handle(event)` does what a click on a link is to do (the left button pressed and let go on it): it calls `link(href)` and returns what that returns, whether a frame is worth drawing. By default an `http` or `https` address is opened (`pencere.open(href)`) and nothing is done for any other. It returns nil for every other event.

`markdown.href(id)` is the address of the link of that name, for a page that finds what was clicked its own way.

An image is its description, as words of the text, since a page reaches only the pictures of its bundle. Where `image(src, alt, title)` is given, an image is the element it returns, and the text around it stands in a row that wraps.

A block of code is the element `code(language, text)` returns. Where that is not given, the block is coloured line by line:

- by the language `languages` finds:
  - `find(word)`, then `load(description)`, which returns `{ syntax = }`, as `@pencere/languages` does;
  - by default that module, looked for when code is first drawn;
- and a token in the look that `syntax:look(name)` gives.

A draw colours at most 20 000 bytes of code and draws the rest plain.

### A document kept for a text that changes

`markdown.document()` is a document kept for a text that changes.

- `doc:set(text)` reads again what changed.
  - It starts at the block before the first line that changed, where that line may go on with that block (the line right after it, or, after blank lines, a list or code indented; a table whose header was the last line of a paragraph is read with that paragraph), and otherwise at the line after that block.
  - It reads until, in the lines it did not change, a block begins at a line where one began before; the blocks after that are the ones it had, moved by the lines the change added or took.
  - A change inside a fence, a list or a quote so reads that block again, and no more.
  - Where a definition of a link changes, the blocks that looked up its label have their inlines read again.
- One call reads at most 20 000 bytes (a line and a block cost besides their bytes).
  - The rest is read by a timer of its own (`pencere.time.after(0, …)`), a call a frame, each asking for a frame, while `doc:busy()`.
  - `doc:work()` does a call's work at once.
  - Until it is done, `doc:tree()` is the document as far as it is read.
  - `doc:reread()` is how many lines and blocks the last change was read in, so far.
- `doc:words(options)` is `markdown.words` of its tree.
- `doc:render(options)` is `markdown.render`'s element of it:
  - a block that is as it was, drawn with the same options, is the element it was;
  - code left plain for want of what a draw colours is coloured in the draws after, and a frame is asked for each.
- `doc:list(id, options)` is a box named `id` that scrolls and holds the blocks as a long list (`box:list`, [Layout and scrolling](layout.md)), which the page sizes with the builders after it (`doc:list("preview"):size_full()`).
  - A block is a row named `<id>/block/<n>`, as tall as it is likely to be until the layout says. A block that grows or changes keeps its name, so what is selected in it stays while the words up to the selection's end are the same.
  - It says its rows' `key` and `words` itself, so that a copy has the blocks that are not on the page.
  - `doc:settle()`, which the page's `settle` returns, reads how tall the rows made came out, and is true where one changed.
  - `doc:reveal(line)` scrolls the list to the block that holds line `line` of the text, and again as the layout says where that block stands.
  - A document's id is `markdown<n>` unless the options say otherwise.

## `@pencere/terminal`

Editors that look as the person's terminal draws its cursor and its selection (`local terminal = require("@pencere/terminal")`).

The host says how it draws them (`pencere.terminal_look()`, [Layout and scrolling](layout.md)) and applies none of it. This is for a page that wants its editors to take it where the page says nothing.

- `terminal.editor(options, look)` is a copy of `options` (an editor's options; none: `{}`) with each field of `look` that the page did not write put in it, a field at a time.
  - `caret` and `selection` are merged, not replaced, so that a page that writes `caret = { shape = "bar" }` keeps its bar and takes the rest of the terminal's.
  - What the page wrote stays, `false` and `0` included.
  - `look` is `pencere.terminal_look()` where none is given (a page that shows the look itself, a settings view, gives its own).
  - A host that says nothing gives `options` back as they were.
  - A table that is not options or a look, or an `options.caret` that is not a table, is an error at the caller's line.
- A page calls it from `render`, so that the options follow the setting: it asks again when the page is told `terminal_look`.
- A page in Rust (`pencere_page`) asks `terminal_look()` and puts it in the options with `TerminalLook::fill`.
  - A field of the options at the editor's default is taken for one the page said nothing of (a Rust page cannot tell a default it wrote from one it left, as a Lua page's table can).

## `@pencere/ui`

The components of a page (`local ui = require("@pencere/ui")`), written on the page API alone.

A component is a method of a context that the page makes once (`local u = ui.new()`) and calls in `render` with a name and its props, and what the person does with it comes back from `handle` as **actions**.

- The context sees to what the hand did (`pencere.Ui`, the keyboard's place, the layers in front).
- The page keeps what it would miss if it were lost (`props.state`, a table the component changes in place, or, where none is given, one the context keeps by the name for as long as the component is drawn).

### A frame and its events

- `u:begin(size, now, reduce_motion)` and `u:finish(root)` (`root`, `animating`, `wake_at`: what `render` returns) bracket a render.
- `u:settle()` is `settle`'s.
- `u:handle(event)` returns whether a frame is worth drawing, the actions (`{ from = name, kind = …, … }`) and whether a component took the event, and the page does the rest of the event where none did. What the components want of the host (the keyboard, the pointer's shape, a vibration) they ask for themselves.

```lua
handle = function(event)
	local frame, actions, taken = u:handle(event)
	for _, act in actions do
		frame = on_action(act) or frame
	end
	if not taken then
		frame = on_event(event) or frame
	end
	return frame
end
```

### Looks and nesting

- Components are drawn in the theme's roles and a few sizes (`ui.new({ theme =, density = "regular" | "compact" })`), never in values; the host keeps their words readable.
- A component inside another says its action to the one around it first, which may take it for its own; one it does not take is the page's.

### A popover

A `popover` stands by an element (`anchor = "name"`), by the caret of an editor (`anchor = pencere.caret_of(editor)`) or by a range of its text (`anchor = pencere.range_of(editor, name)`).

The popover says `{ kind = "dismiss" }` at what `dismiss` lists:

- `"escape"`;
- `"away"` (a press outside it that is not on its anchor, a click into a field outside it among them);
- and, by an editor, `"edit"`, `"caret"` (the selection moved), `"scroll"` (the lines in view changed) and `"leave"`.

By an editor all of them are listed, by an element the first two.

`"leave"` waits `hide_delay` (0.3 seconds): the card stays if the pointer came onto it or rested on another word in that time (the page forwards the editor's `hover` events and its `wake` to `u:handle`, as it forwards every event).

`focus = true` writes the commands `up`, `down`, `page_up` and `page_down` (while it is open) which scroll the card's body, and the keyboard stays in the editor.

A card of a range that is not in the room is not shown.

`step` (40 points) and `page` (0.9 of the card) say how far the keys of a card that has the focus scroll it. `max_height` (320 points) says how tall it grows.

A card does not close of itself when the pointer was on it as `hide_delay` ended and goes off it later: it goes at what else `dismiss` lists.

### The menu of an editor

`u:editor_menu(id, { editor =, at =, read_only =, before =, after = })` is the menu of an editor, the same in every editor of every page. Called in `handle`, it asks the host for it and returns `true` (nil where there is no place to open it at). It has:

- Cut, Copy, Paste, Select All, Toggle Line Comment and Select All Occurrences, each with the keys the editor has for it now (`layout.keymap`, as the page changed them);
- the page's own lines before and after (`before`, `after`, `"-"` for a rule).

The page opens the menu:

- from the `press` of a right button in an editor written with `gestures = { ["right+press"] = "context" }` (`at` is the press's `x` and `y`);
- or, without `at`, under the caret for the keyboard (`ui.EDITOR_MENU_COMMAND`, Shift F10, is the command of that).

Copy, Cut and the rest are not greyed for an empty selection, as the keys are not (Copy and Cut take the caret's line). `read_only` greys Cut, Paste and Toggle Line Comment.

Paste is the host's line (`paste = editor`):

- the page neither reads the pasteboard nor asks the editor to paste;
- and the line is on only in the menu a right press opens: in the one Shift F10 asks for it is greyed.

`u:editor_menu_pick(act)` asks the editor for the line picked and returns `true`. It does nothing and returns nil for the page's own lines, for Paste and for an action that is no pick of that menu.

### The components

- `button`, `icon_button`, `toggle`, `badge`, `kbd`, `rule`, `banner`, `spinner`, `progress`; `input`, `segments`, `tabs`, `picker`; `modal`, `dialog`, `toasts`, `menu` (the host's), `editor_menu`, `popover`; `list`, `palette`, `completions`, `tree`, `tiles`, `grid`; `split`, `status`; `find_bar`. `ui.commands(list)` writes the page's commands once for the host, the palette and the help, and holds them while a modal is in front.

**A dialog's keys.** `u:dialog(id, { title =, message =, input =, actions = { { key =, title =, primary =, danger =, keys = } }, guard = })` is answered by Enter, which does the `primary` action (the first where none is) from wherever the keyboard is in the dialog, whatever button has it; by the space bar, which does the button that has the keyboard; by a click; and by the `keys` an action says. Escape and a click on the scrim give up. A `danger` action is never done by Enter (where it is the primary one, Enter does nothing), and a click or the space bar does it. No key answers in the first `guard` seconds the dialog is on the page (0.4 unless the page says another number; `guard = 0` for none): what the person pressed for the page that was there before, or typed while the question was on its way, is no answer to it; a click is. Enter in the dialog's field is the dialog's Enter. A page that changes the dialogs it shows asks `pencere.has("ui.dialog.guard")` first.

### A field of text

`u:input(id, { label =, hint =, kind =, state =, tone =, lead =, trail =, select =, escape =, rows =, text_size = })` is the host's field of text in a box of the theme: its ground, a border of one point (a `tone` changes its colour; the keyboard's ring is an [outline](layout.md#the-ring-around-a-box) around the box, which takes no room) and the theme's padding. The box is as tall as a control (`size.control`), border included, as [a box of the kit is](layout.md#the-box-of-an-element); a field of one line is the same size it has always been. A `lead` or a `trail` as tall as a control (a button of the theme's size) does not change that: it stands in the middle of the field over the border at the top and the bottom (the kit gives it a vertical margin of -1, so that a vertical margin the page gave it is not kept); one taller makes the field as tall as itself.

A field of `lines` with no `lead` and no `trail` is the field element itself: the ground, the border and the padding are its own, so that the host scrolls the text in the padding and the first and the last line stand a padding from the edge ([Text fields](host.md#text-fields)). With a `lead` or a `trail` the box holds them with the field inside it, as the other kinds are made, as tall as a control at the least, and the text scrolls in the field. The element that carries the input's name is a plain one around the field, as large as it is.

`rows` (a field of `lines` only; a page asks `pencere.has("ui.input.rows")` first) is how many lines the field is as tall as, from 1 to 100: that many of the host's lines, the padding and the border, with no least height. A page does not give `rows` and a height.

`text_size` (a page asks `pencere.has("ui.input.text_size")` first) is the size of the field's words in points, above nothing: the host sets a field in the text of its element ([the font of its words](elements.md#the-font-of-its-words)), and the input says the size on its field, so that its hint is in it too. Without it the field is in the text of the box the input stands in, which is the kit's own size where no box says another. A box of one line is as tall as a control at the least, and where `text_size` is said as tall as 1.4 times it, so that larger words are not squeezed (where the size comes from a box around the input, the hint inside it is what makes the box taller, and an input with no hint keeps the height of a control).

### A picker

`u:picker(id, { anchor =, items =, multi =, state =, label = })` is a card by the control that opened it (`anchor`, an element's name) with a field that narrows its items and the items under it. It is there to choose one or, with `multi`, several, as a field of labels or the values of a filter does. The host's menu closes at every pick; the picker stays.

Its `items` are `{ key, title, hint, icon, on, enabled }` and a list's own (`selectable`, `tip`, `carry`), `on` what is chosen now, which the page holds.

A row of one is `pick { item }` (and the page stops drawing it), a row of several `toggle { item, on }` with `on` what it is to become, each a click or enter.

The keyboard stays in the field, enter selects what was typed, and escape or a press outside it that is not on its anchor is `dismiss`.

`search = false` leaves the field out (the space bar chooses as enter does). `side`, `gap`, `align`, `width`, `rows`, `height`, `inset`, `hint` and `empty` place, size and word the picker.

### A menu from the page

`u:menu(id, entries, { near =, at = })`, called in `handle`, asks the host for a menu at an element (below its left edge) or at a place (`at = { x =, y = }`), and returns `true`:

- where `near` is not laid out it opens at `at`;
- and where there is no `at` either there is no menu, and it returns nil;
- with neither given, it is an error.

A press of the right button on a tab, a row, a cell or a line of a tree is the action `{ kind = "context", … at = { x =, y = } }`, which the page answers by calling `u:menu`. What is picked in a menu comes back as `{ kind = "menu", entry = key }`.

### Keys, marks and sizes

`list`, `tree`, `palette`, `picker` and `completions` take `key_map = { j = "down" }` for keys of their own, and a shortcut for keys held with a modifier (`["ctrl+n"] = "down"`). A list with `multi` says `mark { marked }`.

### What moves

What the library moves is the host's to move ([Motion](motion.md)), and none of it moves under Reduce Motion or on the first frame of a page. How it goes is the page's: the theme's `moves` are `seconds` (0.24), `ease` (`"out"`) and `rise` (8 points, how far a card stands off where it rests while it comes and goes), `ui.new({ theme = { moves = { seconds = 0.3 } } })`. A component that says its own `motion` (`{ seconds =, ease =, rise = }`) does it over that instead. `ease` is `"out"`, `"linear"`, `"in-out"` or `"spring"`; `seconds` is a number, none or more, and `rise` a number of points: a theme or a component that says otherwise is an error where it is made. `pencere.has("ui.theme.moves")`.

- A **modal**, a **dialog** and a **palette** fade their scrim in and out and fade and sink their card as it comes and goes: it is drawn while it goes, and takes neither the pointer nor the keyboard. `motion = false` is at once. `pencere.has("ui.modal.exit")`.
- A **list** moves its rows with `motion = true` (or `{ seconds =, ease =, rise =, color =, place =, enter =, exit =, set = }`, each of `color`, `place`, `enter` and `exit` `false` for a part not wanted): a row added fades in, a row taken fades out where it was and the others slide to their place, and the ground of a row that is chosen, marked or under the pointer follows. What scrolling brings into view, a row built past the end of the view and the first frame do not move, so a long list built as it scrolls moves the same way, and a row that takes the place of one the page had not read yet (a list with a `count` that reads its items as they scroll) is there and does not come in. The one `seconds` is the slide's and the ground's. A list with no `motion` is as it was. `pencere.has("ui.list.motion")`.
- A list that shows another set of rows (it goes into another folder) says it with `set`, a string or a number: `motion = { set = path }`. Where `set` is another than at the last frame the rows are placed at once, none coming in, going out, sliding or following a colour (a row of the same name in both stays where it is now, and the rows of the old are not drawn going), and a change within one set moves as above. The scroll of the list is the page's (`layout.scroll_to` in the same frame), and what the list kept of the placeholders it drew for the last set is let go. `pencere.has("ui.list.motion_set")`.
- A **tree** and **tiles** move as a list does, with the same `motion` (`true`, or a table with the same names, `set` too): a node that opens fades in below its folder and the rows under slide down, one that closes goes out. The tiles wrap to the width of the view, and where that is another number in a line they are placed there at once, as the tiles of another `set` are. `pencere.has("ui.tree.motion")`, `pencere.has("ui.tiles.motion")`.
- A **popover** goes out as it comes in: the card fades and sinks by the theme's `rise` over the theme's `moves.seconds` (0.24) and is drawn while it goes, taking neither the pointer nor the keyboard; it comes in over 0.12 seconds as it did, or the `seconds` of a `motion` the page says (`{ seconds =, ease =, rise = }`; an ease out unless it says another), and `motion = false` is at once. A card by an editor's caret or a range of its text goes at once unless the page says a `motion`: the text it stands by scrolls and changes. `u:menu` is the host's menu: the page asks for it and the host shows it, as the system's menus go. `pencere.has("ui.popover.exit")`.
- A **progress** with `motion = true` (or `{ seconds =, ease = }`) and an `id` has its fill follow its value (the fill is `<id>/fill`). `pencere.has("ui.progress.motion")`.
- The words of a name that is cut fade at the end of their room (`truncate("fade")`, no "…"), over two of the letters' widths, or over the theme's `fade` points (`ui.new({ theme = { fade = 22 } })`). `pencere.has("ui.theme.fade")`.

### A range, a drag of rows and tiles

Where a `list`, a `tree` or `tiles` has `multi`, a press with shift held marks the rows from the anchor to the one pressed, and only those: `mark { marked, key, how = "range" }`, `key` being the row the cursor is on now. The anchor is the row last pressed, marked with control or the space bar, or reached by a key with no shift; shift with a key that moves the cursor moves it on and marks the rows between. A press with no modifier marks and unmarks nothing, and a page that wants the marks gone clears `state.marks` itself. A page asks `pencere.has("ui.list.range")` first, and `pencere.has("ui.tree.multi")` for a tree.

A row or a tile that is marked is `selected` to a screen reader and in [a reading](reading.md), as the one the cursor is on is. Where some are marked and the one the cursor is on is not, that one also has the description "not marked": it is where the keyboard is, and not one of those chosen. Only the rows that are built are read, those in view and a few around them, so whoever reads a long range scrolls the list and reads again.

`drag = true` lets a row be dragged within the view, and a press on it still chooses it. `drop(item)` says whether a row takes what is dragged onto it (a tree's `item` is what its `item(key)` said, with its `key`): a row that does take it is drawn as it is while the pointer over it holds a drag (`look.dropping`, and `look.dragged` for the rows dragged), and a drag let go over one is `move { keys, target, copy }`: the keys of the rows dragged, in the list's order (all the rows marked where the one pressed is among them, itself alone otherwise), the key of the row it came down on, and `copy` where alt was held as the button came up. The escape key gives the drag up, and a row that is among those dragged takes nothing. A row with a `carry` is the system's drag from the moment the pointer leaves the view, as before ([Commands](commands.md#carrying)). A page asks `pencere.has("ui.list.drag")` first. A tree's item says `icon_tone` as it says `tone`, for the icon alone: the icon is the colour of what kind of node it is and the words keep their own (`pencere.has("ui.tree.icon_tone")`).

While rows are dragged the list draws it: a **card** goes with the pointer, over the whole page, 14 points right of it and 14 below (96 to 320 points wide and 30 high, as the card the system's drag shows past the edge of the view; the end of words that do not fit fades), with the icon and the words of the row (a list's `card(item)` says `{ icon =, title = }`, an icon a glyph's name or an element, and without it the item's `icon` and `title`; a tree's is the node's icon and title; where the page has no room right of the pointer or below it the card is on the other side, never under it), and with many rows dragged a stack of the first one's icon and "N items". The rows dragged are faint where they were (`look.dragged` is true for them, as before). Where alt is held a plus on the card says it is a copy, as the drop's `copy` does. The pointer is `grabbing` over a row that takes the drop and `not_allowed` where nothing does, and a list that is dragged at the top or the bottom of goes by itself, faster the nearer the edge (up to 480 points a second) for as long as the pointer stays. The card is an overlay named `drag-card` (`drag-card/words`, and `drag-card/copy` where alt is held). Where the pointer is past the page's edge the card is not drawn: a row with a `carry` is the system's drag from there (the page is told the pointer left), and the rows stay faint until it is over.

What a drag may be put down on is not the list's own rows alone: a row of another list, tree or tiles that has `drop` (with or without `drag`) takes it and draws itself as the row of the list does, and the drag let go there is `move { keys, target, into, copy }` of the list it came from, where `target` is the key of the row and `into` is `{ list =, key = }`, the name the page gave that list (a tree's, not its list's) and the key of the row (the page knows what folder that is). An element of the page that is a `drop_target` (`:drop_target(name)`) takes it too: the drag let go over it is `move { keys, target = name, copy }` (no `into`), and the page draws it as marked while `u:dragging()`'s `target` is its name. A page asks `pencere.has("ui.list.drag_card")` and `pencere.has("ui.list.drop_anywhere")` first.

Files dragged in from outside the view are over a row where `u:row_at(id, at)` gives its key (nil where the row takes no drop): the page writes it to `state.target` as it hears `files_over` (and clears it as it hears `files_left` or `files`), and the list draws the row as it draws one a drag in the view is over.

`u:tiles(id, { items =, state =, tile =, tile_width =, tile_height =, gap =, pad = })` is a list's items laid out in lines that wrap to the width of the view, each tile `tile_width` by `tile_height` points (96 by 96) with `gap` points between them (8) and `pad` at the sides (8); as many stand in a line as the width holds, and the lines are built as they scroll into view. `tile(item, index, look)` makes what is in a tile (the item's `icon` over its `title` where the page has none). It has a list's `state { cursor, marks, anchor, target }`, `multi`, `drag`, `drop`, `carry`, `tip`, `enabled` and actions (`select`, `open`, `context`, `mark`, `move`). The arrow keys move a tile across or a line down, page up and down by the lines in view, home and end to the first and the last; shift marks the tiles between the anchor and the cursor. A screen reader reads a table of rows of cells. A page asks `pencere.has("ui.tiles")` first.

A `list`'s `inset` is the room around its rows: above the first, below the last and on each side of the ground of every row. Its `radius` rounds the corners of that ground (the theme's `chip` by default where there is an inset). A list with no inset is as wide as it is and its rows are square, as those of a `tree` are. The `picker`, the `palette` and the `completions` keep the ground of the row chosen inside their card: their rows are inset on every side, and the corners of the ground are the card's less the inset. The words of a row of a `picker` or a `palette` start where the words of its field do. A row that a list draws on its own says its `icon` (a glyph's name), `title`, `detail` and `hint`.

Between the panes of a `split` there is a line of one point, which both panes touch; the edge that is dragged is a box seven points across laid over it, so that a press within three points of the line holds the edge on either side of it, whichever pane is the sized one, and does not go to what the pane has there. It is read, and the keyboard comes to it, between the panes. A `grid`'s column has its edge as a box laid over the cell's right edge. A `split`'s edge and a `grid`'s column say `resize { size, final }` (`{ column, width, final }`):

- `final = false` while it is dragged;
- and `true` when it is let go after it moved and at each step of the keys.

A press that does not move one of them says nothing.

The middle group of a `status` is in the middle of the bar where there is room for it: a group at a side that is wider than the room it has pushes it, as the middle track of `1fr auto 1fr` is pushed in a style sheet. The last group stands at the end.

As the pointer takes one of them to the limit of its size (a `split`'s `min` or `max`, the narrowest or the widest a `grid`'s column goes), the component has the trackpad vibrate, once as it gets there: not while it is held there or taken past it, and not for the keys; it vibrates again if the pointer leaves the limit and comes back. A press that begins at the limit and pushes on does not. The option `haptic` of the `split` and the `grid` is a ready pattern's name or a pattern of the page's own ([Haptics](haptics.md)); `"tick"` where it says nothing, `false` for none. A kit that has it says so: `pencere.has("ui.split.haptic")` and `pencere.has("ui.grid.haptic")`.

### A grid and a tree to a screen reader

- A `grid`'s row is read by the words of its cells (its number first, no column's title; "Row N, loading" where none is read yet). Each cell is also read apart from the row, in its column (`cell`, with the controls in it under it), so that a screen reader goes from cell to cell.
- `row_label(row)` gives the words to say the row by where the page has better.
- A `grid`'s edge is a `slider` said "`<title>` column width", with its width in points.
- A `tree`'s arrow is a button said "Expand `<name>`" or "Collapse `<name>`".

### Icons and labels

- An `icon` that a component or one of its items takes is an element the page made, a path of the page's own bundle (`"icons/save.svg"`: an SVG or a PNG, tinted in the colour the component draws it in), or the name of one of the library's glyphs: `check`, `chevron_down`, `chevron_left`, `chevron_right`, `chevron_up`, `close`, `dash`, `dot`, `info`, `plus`, `warning`.
- An icon-only button and a field must say what they are in words (`label`), or the page fails at the line that drew them.
- A layer takes the keyboard when it opens and gives it back when it closes, unless the page sent it elsewhere (`u:focus`) in the answer that closed it.

## `@pencere/charts`

Charts drawn on a canvas, made in two halves: what a chart is (its model) and how it is painted (a painter) (`local charts = require("@pencere/charts")`). The kit paints smooth lines and fills; a page, or a kit of its own, may give another painter and keep the chart's scale, model and pointer as they are.

### An area chart

`charts.area(spec)` is a box `spec.w` by `spec.h` points (a chart has no size of its own) with a canvas in it: a line for each of `spec.series`:

- a series is `{ values =, role = }`, the values oldest first, the newest at the right edge;
- a line shorter than `count` starts further right;
- and a series of fewer than two values draws nothing.

Each line has the area under it, between 0 and `ceiling`.

The other fields:

- `count` is how many samples the box is across (the longest series', where not given; 2 to 4000, the steps a path takes);
- `ceiling` is the top of the scale (the largest value shown where not given, and 1 where it, or every value, is 0 or less);
- `rules` are the fractions of the height a quiet rule is drawn at (`{ 0.5 }`);
- `marker` is the sample under the pointer, counted back from the newest (none outside the samples);
- `painter` is how the chart is drawn (`charts.smooth`);
- and `label` is what a screen reader says of it.

### A kept drawing

A chart with an `id` keeps its drawing while what it shows is the same:

- a pointer that moves paints the marker again and nothing else;
- and a new sample draws it again.

A drawing is kept:

- for the frame it was drawn in and the one after, a frame being seen to begin when a chart it drew is asked for again (two charts on a page have two ids);
- and for 64 charts a frame at most.

One the page stops drawing is let go once the page draws its charts again, and the last a page drew are kept while it draws none.

### The model

`charts.model(spec)` is the model a painter is given, in the points of the box: `{ w =, h =, rules = { y, … }, series = { { role =, points = { { x, y }, … } } }, marker = { x =, points = { { x, y, role }, … } } }`:

- x rising;
- a pixel at the top and the foot left clear;
- a rule's `y` on the middle of a pixel;
- and no `marker` where the chart has none.

### A painter

A painter is `{ area = function(model) -> paths, marker = function(model) -> paths }`: `area` is given the model with no marker, `marker` the model with one.

`charts.painter(options)` makes the kit's, each look an option:

- `line` (how wide a line is, 1.5 points);
- `fill` (how opaque the area under a line is, in the line's colour, 0.2);
- `ink` (the colour of the rules and the marker, `"foreground"`);
- `rule` (0.07) and `marker` (0.45), how opaque they are;
- and `dot` (the side of the marker's dot on each line, 4 points).

`charts.smooth` is `charts.painter()`.

A page makes a painter once, not in `render`: a chart's drawing is kept for the painter that drew it.

### The sample under the pointer

`charts.back_at({ w =, count = }, x)` is the sample under the point `x` of the box (0 at its left edge), counted back from the newest as `marker` takes it, or nil outside the box.

Where the pointer is, is the page's to tell (its `move` events, [Events](events.md#what-a-page-is-told), and `pencere.layout.bounds`).

### Charts and older kits

A page that may run where the kit has no such module asks for it with `pcall(require, "@pencere/charts")`, which is false there.

## `@pencere/query`

What a page reads of its program, kept by what it asked (`local query = require("@pencere/query")`).

A page asks its program with `pencere.call`, and the answers come later and in no order. Every page then keeps the same ledger: whether the data is on its way, here or lost; the old data that stays while a new answer is awaited; the answer to a choice the person has left, which is let go of; the one call that is out; the data that is asked again when it goes stale. `@pencere/query` keeps it once, for any method of the program.

### A context

`query.new(options)` is a context, one for a page (a page may have several, each with its own keys). `options.keep` is how long, in seconds, data that no render asks for is kept ([What is let go of](#what-is-let-go-of)): 300 unless said.

A mistake of the page (a method that is no string, params that are no table, an option the call does not have or a value it cannot take) is an error at the line of the page.

### Asking

`q:get(method, params, options)` is what `render` asks. It returns what is known of the key and asks the program where the data is missing or stale. What it returns is `{ status =, data =, error =, fetching = }`:

- `status` is `"loading"` (there is no data, and it is asked), `"ready"` (there is data) or `"failed"` (there is no data, and the last call failed);
- `data` is what the program answered. A JSON `null` is an answer: the status is `"ready"` and `data` is nil;
- `error` is `{ code =, message = }` of the last call that failed, and stays until a call answers or a `set` puts data in the key. A call that fails where there is data leaves the status `"ready"` and the old `data`: the page shows both. A call asked again after a failure with no data is `"loading"` again, with the error still there;
- `fetching` is whether a call is out.

The key is the method and its params as `pencere.json.encode` writes them (the members in order): the same params are one key however they were made, and `nil` and `{}` are one key. The call is made with the params as the key says them, not with the table the page may change later; where there are none it has none, or `{}`, as the page that made the key gave them. A key has one call out at most: asked again in the same render, or while its call is out, it makes no second call.

The module's own callbacks (an answer, a timer) ask for a frame, so that what changed is seen at the next render.

### What a handler does

`get` is the render's. What an event, a message or a timer does uses:

- `q:peek(method, params)` is what `get` would return, or nil where the context knows nothing of the key. It asks nothing and counts as no use of the data;
- `q:set(method, params, data)` puts data in a key, as a topic's push gives it (`pencere.subscribe`). Of a `set` and an answer, the one that comes last is the data. The next `get` does not ask on its account;
- `q:invalidate(method, params)` and `q:forget(method, params)`.

Where `params` is left out, `get`, `peek` and `set` mean the key of no params, and `invalidate` and `forget` every key of the method; `{}` is the key of no params in all five.

A handler changes what the next render shows, and asks for it as any handler does (it returns `true`). A `get` made where no render is (a handler that must ask at once) is a render's for the module.

### When data is stale

A key is asked again by the next `get` where it is stale:

- `q:invalidate` made it so. Where its call is out, the answer is written all the same and the key stays stale: the render that the answer asks for asks again;
- the `stamp` the page gives is not the one the data was asked under (compared with `==`). The stamp is a value the page makes of what the data is asked from (an `updated` time, a signature of its choices); the old data stays in the meantime. The stamp is the key's, one for each render: a render that asks one key under two stamps asks it again after every answer. A key made by `set` takes the stamp of the first `get` that follows, as what it holds is as new as the page says;
- `every` seconds have gone by since its last answer, for as long as the page goes on asking ([Asking every so often](#asking-every-so-often)).

A key whose call failed is not asked again by the render that shows it, only by one of these: a failing program is not asked on every frame.

A window of time is a stamp: `stamp = math.floor(now / 10)` is data that is ten seconds old at most.

### Asking every so often

`every = seconds` asks the key again after each answer, a failed one too, for as long as the page goes on asking:

- the timer is made from an answer, so that a call that takes longer than `every` does not overlap the next and is not given up;
- the key is asked again if a `get` came since the answer. If none did (what was on the page is gone from it) the polling stops, and the next `get` sets it going again: at once where `every` has gone by since the last answer, else at the time that is left;
- the interval is at least `every` seconds: the timer counts from the next wake, a frame at most more, and an answer is told at the time the host last gave the page. A key that a `set` made is asked `every` seconds after the `set`.

What the page may rely on is that, and that the polling goes on while the page asks. In a view that is not seen it may be sparser, or not happen at all, and a page does not rely on either: the module makes the page again for every answer or timer that asks a frame, seen or not, so a page that asks for the key whenever it is made is asked on, as seldom as the host lets it wake (a host MAY hold the wakes of a page that is not seen to one a second, [What a host does for a kit view](host.md)). That a host stops the polling of a page that is not seen is no change of what this says.

### What replaces what

`slot = name` makes the key the one of that slot. A slot has one key at a time, and where another is asked in it the call of the one before it is given up (`pencere.cancel`, and its answer is let go of). What that one had told stays in the context. A page that asks for each text a person types, in one slot, leaves the program no answers to work on for the texts the person has gone past.

The call is given up at the next wake, not at once. A key that is asked for in the same render by a part of the page that has no slot for it, or another slot, keeps its call, whether that `get` comes after the key that took the slot or before it. A render is told by its time where it has one: the page is made again for an event at the time of the frame before it, so that two renders may have one time.

`q:forget` lets go of a key: its data, its timer and its call, which is given up. The next `get` asks from the start.

### What is let go of

Data that no render asks for in `keep` seconds is let go of, as `forget` does it.

- A `get` that sees a later time than the one before it (a new render) lets go of the keys last asked for more than `keep` seconds before the render that came before it. A `get` that is made where no render is is a render's.
- Only `get` counts as using data. `peek`, `set` and `invalidate` do not, and none of them lets go of anything.
- Time with no render is not counted: a view that nothing asks a frame of, while it is not seen, comes back with the data it showed. Where something does ask a frame (an answer, a timer, a handler that returns `true`), the page is made and time goes on, and what it asks for stays while the keys it does not ask for are let go of after `keep`.

### The same data

An answer, or a `set`, whose data is alike to what the key holds (the same all the way down: tables by their members) leaves the table that is held: a page that keeps a row by the identity of a table, a menu open on it, keeps it. The frame that the answer asks is drawn all the same, for `fetching` changed.

The comparison goes no further than the first difference. A member that was JSON `null` is no member of a table, and the comparison does not see it: an answer with `a = null` and one with no `a` are alike, and the table that is kept is the older (`pencere.json.has` tells what it was read with).

### What the program pushes

A topic's data is put in with `q:set`, or the key is made stale with `q:invalidate`. Of a push and an answer the one that comes last is the data. Where the program numbers its data, `version = function(data) return … end` (a number, or nil) lets go of an answer or a `set` whose version is less than the held data's.

`every` and `version` are those of the last `get` of the key.

### A kit that has no query module

A kit that is older than the module has none: `require("@pencere/query")` fails the page where it runs. A page asks `pencere.has("library.query")` first, and requires the module only where the answer is true ([Asking whether the kit has what a page needs](accessibility.md#asking-whether-the-kit-has-what-a-page-needs)):

```lua
if pencere.has == nil or not pencere.has("library.query") then
	return { render = function()
		return pencere.div():size_full():items_center():justify_center():child(
			pencere.text("This needs a newer version of the application: please update it."))
	end }
end
local query = require("@pencere/query")
```

`require` is run where the line is reached, so a script that is not run asks for no module: the other scripts of the page require it, and only those the page reaches after the question.
