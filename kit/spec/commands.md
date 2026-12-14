# Commands and dragging

## Commands

A **command** (`command(id, title, keys, enabled)`) is something the page can be told to do. The host lists it by its `title` where a person looks for what can be done (its command palette, its menus), and tells the page `{ type = "command", id = id }` when it is asked for there or by its `keys`, in place of the key.

### The keys of a command

The keys are written as a person writes them: modifiers (`cmd`, `ctrl`, `alt`, `shift`) and a key (one character, or the name of a key the page reads) joined by `+`. For example `"cmd+shift+k"`, `"ctrl+enter"`, `"f5"`, and `"cmd++"` for the key `+`.

`pencere.keys(words)` reads them. A modifier or a key by another name (`option`, `esc`, `pageup`, `return`) is an error, here and in `gestures`, `keymap`, `held` and `hold`.

A key is read as a person writes it and as the keyboard in front of them types it. The host tells two characters for a key that types one (the `key` it typed, with shift as it is held, and its `base`, what it types alone: [Host](host.md#the-two-characters-of-a-key)), and a shortcut is read by one rule, whatever binds it (a command, `keymap`, an editor's own keys, `keys.matches`):

- ⌘ (`cmd`) and ⌃ (`ctrl`) are held as the keys say, no more and no fewer. A press with either held is a **command**: ⌥ (`alt`) is one of its modifiers, held as the keys say, and the character the key typed is the key's with shift as it is held and no other modifier applied. A press with neither is **text**: the character it typed is the key's with every modifier held applied (`[` for ⌥ and the key of 8 on a Turkish keyboard);
- keys that name neither `shift` nor `alt` are the character the key **typed**. A letter is the same key in either case (shift says which); a character that has no case (`?`, `/`, a digit, a sign) is its key whether a modifier typed it or not, since one keyboard types it with shift or ⌥ and another without (`/` is shift and 7 on a Turkish one, `?` is shift and the key right of 0 there and shift and `/` on a US one, `[` is ⌥ and 8 there): `"cmd+?"` is the key that types `?`, held with ⌘ and shift, and the bare `"["` is the key that types `[` with whatever it takes. In a command ⌥ is not one of those: `"cmd+["` is no key on a keyboard that types `[` with ⌥ only;
- keys that name `shift` or `alt` are the character the key types **alone**, with exactly the modifiers they name: `"cmd+shift+."` is the key of `.` on every keyboard, whatever shift makes of it, and `"alt+8"` is the key of 8 with ⌥ held, whatever ⌥ makes of it (`[` there, `•` on a US keyboard);
- keys that are no character are those keys, with shift and ⌥ as they say.
- a **dead press** (a key that types nothing with the modifiers held: ⌥E on a US keyboard, ⇧3 on a Turkish one) is read by no keys at all, which is why `"alt+e"` is no key a page can bind on a US keyboard. A script is told its key as the name `dead` (`event.key == "dead"`, the character is `event.base`, `event.dead` is true), so that no read of `event.key` finds the character in it.

`pencere test` checks the keys a page binds against the layouts it knows: a character a layout has no key for, keys that name ⌘ or ⌃ and a character only ⌥ types, a sign written with ⌥, a key that is a dead key on a layout, and two keys the same press satisfies are failures of the test.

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
- An entry may be a **folder**: `{ name = "photos", folder = true }`, with no `size` and no `type` (a folder has neither). A page asks `pencere.has("element.carry_folders")` first. The application is given a folder of that name, and what is in it is the program's to say (it walks the folder it has, `files.send_folder(handle, from)`), not the page's: the page never lists the files inside, so a drag out of a large folder begins at once. The name follows the rule of a file's, and the host gives the folder the first free name (`photos 2`) as it does a file. The `handle` of a folder is the place of the folder, and the program writes into it, never beside it. A folder that is not whole when the person gives up, or that the disk has no room for, is not there at all.
- With `lends = true` in the `carry` (`pencere.has("element.carry_lends")`), a pane of this application that the drag is let go on may also ask **where** a file is, and the page is told `lending` for it with a `handle`, which it passes to its program: `files.lend(handle, path)` says the path on the program's machine. The pane's program moves the file by that path only if it proves the two programs run on one machine as the same user (specification §8.13); otherwise it reads the file by the bytes of a handle, as another application does. A `delivering` that a pane asks has `pane = true`. A page that carries without `lends` is only ever asked for bytes.
- A file is copied: the one the page named stays where it is. A place is made only for the view that carried the file: once that view has ended, what runs in its pane gets none and the application's promise fails.
- A file the person gave up, or one nothing arrived for, is told again with no handle, and what was written is thrown away. Writes the program sends after that are refused.
- The application asks by **number**, and the list the page said may have changed since the drag began (a folder read again, a row moved). The event therefore has `entry`: the file as the page said it when the drag began, which the kit keeps, and the page takes `entry` and not the number for what is delivered. A page that holds the files of a drag apart from the list it shows compares `entry` with what it means to send, and drops the delivery where they differ: a file is never sent under the name of another.

### What may be carried

What a page says to carry is one line:

- at least 1 byte and at most 64 KiB;
- with no line break and no control character: the C0 characters, DEL, the C1 characters, U+2028, U+2029, U+FEFF and the controls of the direction of text, U+202A to U+202E and U+2066 to U+2069;
- and its `url` is a link a host opens ([What a host does for a kit view](host.md)).
- and its `files`, where it says any, are at least 1 and at most 64, each with a `name` of one line (as above) of at most 255 bytes, a whole `size` of bytes from 0, and a `type` of one line of at most 255 bytes where it is given; a folder (`folder = true`) has a name and neither of the other two.

Anything else is the script's mistake where `carry` is called (the protocol, Section 12.3, has why).
