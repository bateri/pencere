# Commands and dragging

## Commands

A **command** (`command(id, title, keys, enabled)`) is something the page can be told to do. The host lists it by its `title` where a person looks for what can be done (its command palette, its menus), and tells the page `{ type = "command", id = id }` when it is asked for there or by its `keys`, in place of the key.

### The keys of a command

The keys are written as a person writes them: modifiers (`cmd`, `ctrl`, `alt`, `shift`) and a key (one character, or the name of a key the page reads) joined by `+`. For example `"cmd+shift+k"`, `"ctrl+enter"`, `"f5"`, and `"cmd++"` for the key `+`.

`pencere.keys(words)` reads them. A modifier or a key by another name (`option`, `esc`, `pageup`, `return`) is an error, here and in `gestures`, `keymap`, `held` and `hold`.

A letter is the same key in either case. A character that has no case (`?`, `/`, a digit) is its key whether shift typed it or not, since one keyboard types it with shift and another without (`/` is shift and 7 on a Turkish one). Keys that name `shift` still want it.

`mod` is the main modifier of the host's system (CodeMirror's `Mod`, Electron's `CmdOrCtrl`): `"mod+s"` is ⌘S on a Mac and Ctrl+S elsewhere.

`pencere.keyboard()` says how the host's system makes and writes its shortcuts:

- `"mac"`: ⌘ the main modifier, the keys written as signs, ⌘⇧K;
- `"windows"`: Ctrl the main one, the keys written as words, Ctrl+Shift+K;
- `"linux"`: as Windows, the logo key Super.

What a page shows of a shortcut follows it.

A command that more than one set of keys does has a list of them (`{ "ctrl+page_down", "ctrl+alt+right" }`), as an editor's keybindings do. Each of them does it, and a list of the commands shows the first.

### Where a command is done

A command can be done while the keyboard is on its element or inside it. The page says which element has the keyboard with `focused()` (the element its `Ui` says has the focus).

The commands of the page's outermost box can be done whatever has the keyboard.

Where two say the same keys, the one nearer the keyboard is done. One that is not `enabled` is listed and its keys do nothing (they are a key for the page).

## Dragging

- An element that can be **dragged** (`draggable(id)`) answers the pointer as a pressed one does.
- A **drop target** (`drop_target(id)`) is where what is dragged can be put down.

The page's `Ui` keeps the drag ([Layout and scrolling](layout.md)). What the page draws of it while it goes (an overlay at the pointer, the target marked) is the page's; the library's lists, trees and tiles draw the drag of their rows themselves ([Library](library.md#a-range-a-drag-of-rows-and-tiles)).

## Carrying

An element can be **carried** out of the view: `carry({ text = "words" })` or `carry({ path = "/a/file" })`, and `url = "https://..."` besides for the applications that take an address.

The element has a name already (`id`, or `draggable(id)` first). A person who presses on it and moves the pointer `pencere.DRAG_START` points (the host's own number) hands it to the host's system drag, to a terminal pane or another application.

An element that is also `draggable` is the page's own drag while the pointer is in the view, and the system's from the moment it leaves. The page does not hear the pointer move or let go while the system carries. It is told `carried` when that is over ([Events](events.md#what-a-page-is-told)).

### Carrying files

`carry({ text = "/a/file", files = { { name = "file.png", size = 1200, type = "image/png" } } })` also says the files the element is, for the applications that take files (Finder, Mail, Slack): names and sizes, never paths. `type` is a media type and may be left out. A page asks `pencere.has("element.carry_files")` first.

- A drop on another application gives it a file for each, and not the `text` or the `path` (a terminal pane takes those, as it does for a carry that says no files).
- The host asks for each file when the person lets go, which may be after `carried`, and the page is told `delivering` for it ([Events](events.md#what-a-page-is-told)): the handle of a place to write the file to, and its name. The page passes the handle to its program, which writes the file by it with `files.send(handle, from)`, as for a place chosen in the Save panel.
- The name is the page's words and the person does not see it before the drop: the host writes the file under one part of it (what follows the last `/` or `\`, with no control character, no line or paragraph separator (U+2028, U+2029), no byte order mark (U+FEFF), no control of the direction of text (U+202A to U+202E, U+2066 to U+2069), no space at either end and no dot or space at its start, at most 255 bytes; a name that is nothing, or only dots, is no file), so that `.zshrc` is written as `zshrc`, and shows the person the names it will write. It never replaces a file that is where it writes: the file has another name there (`name 2.ext`) or is not written.
- A file is copied: the one the page named stays where it is. A place is made only for the view that carried the file: once that view has ended, what runs in its pane gets none and the application's promise fails.
- A file the person gave up, or one nothing arrived for, is told again with no handle, and what was written is thrown away. Writes the program sends after that are refused.

### What may be carried

What a page says to carry is one line:

- at least 1 byte and at most 64 KiB;
- with no line break and no control character: the C0 characters, DEL, the C1 characters, U+2028, U+2029, U+FEFF and the controls of the direction of text, U+202A to U+202E and U+2066 to U+2069;
- and its `url` is a link a host opens ([What a host does for a kit view](host.md)).
- and its `files`, where it says any, are at least 1 and at most 64, each with a `name` of one line (as above) of at most 255 bytes, a whole `size` of bytes from 0, and a `type` of one line of at most 255 bytes where it is given.

Anything else is the script's mistake where `carry` is called (the protocol, Section 12.3, has why).
