# What a page asks

This topic says when what a page asks goes to the host and what the host does with it, and more of the files the host gives a page. The functions a page asks with are listed in [Events](events.md#answering-an-event).

## When what is asked goes out

A function that asks (`pencere.copy`, `pencere.open`, `pencere.tell_editor` and the rest) gives nothing back, and what it asks is not done as it is called. The host calls the page and waits for its answer: in `handle`, `message` and `room`, in a timer, and in the functions given to a call or a subscription. What is asked meanwhile, from wherever in the page, goes out as one with that answer, in the order it was asked.

So a page made of parts needs nothing to put them together: its timers, a module of the library and its own `handle` each ask for what they want. Of what they ask in one answer:

- the asks of an editor or a browser all go, those of each in their order;
- the texts of the fields all go, the later one where two are for one field;
- the sounds all go, one list, and `pencere.sound(false)`, the end of every sound, stays where it was said;
- of what says one thing, the last that was asked stands: the keyboard, the pasteboard, the menu, the panel (the Open panel, the Save panel and the pasting of files are one), what to open, the size of the text, the pointer's shape and the vibration;
- the page is closed where any asked, and drawn where any asked for a frame.

The host waits for no answer in `render`, in `settle` and as the script starts. What is asked there goes out with the next answer, and the kit asks to be woken for it. What only the person may ask for is an error there, since it would go out with whatever the person did next, as if they had asked for it: `pencere.open`, `pencere.copy`, `pencere.menu`, `pencere.pick_files`, `pencere.save_file` and `pencere.paste_files`. So is `pencere.redraw`: a page drawn for having been drawn would never rest.

What one answer may hand the editors has a limit, and the decorations past it wait for the next ([Layout and scrolling](layout.md#what-the-kit-puts-together)).

## Fill and keyboard

`pencere.fill` and `pencere.focus` may name a field that the very page the answer comes with brings. A handler that opens a field (a find bar, a palette, a dialog) fills it and sends the keyboard to it at once, as an element is focused when it comes:

```lua
finding = true
pencere.fill("find", { text = last_search, select = true })
pencere.focus("find")
return true
```

A field is the host's only once a frame has laid it out ([What a host does for a kit view](host.md)). So what is asked of a field the host does not have yet waits for the next frame that lays the page out.

It is done once the host has that frame's fields, in the order it was asked (an answer's texts, then its keyboard). What is asked after it waits behind it, though it names a field the host has.

A name that frame still does not have is passed over, as any name that is no field of the page is. Its text is dropped and the keyboard goes to the page. A frame that is not drawn (the view is hidden) leaves it waiting.

## Selected words

`pencere.selection()` is the words the person has selected of the page ([Selecting words](elements.md#selecting-words)), as ⌘C copies them, or nil where nothing is selected. It gives its answer at once: the words on the page, and those of the rows of its long lists that are not, as the lists say them.

`pencere.copy_selection()` puts them on the pasteboard, as `pencere.copy` does with the same words; a selection longer than 1 MiB is left as it was on the pasteboard (⌘C copies up to 16 MiB). `pencere.clear_selection()` takes the selection away.

## Opening an address, a file or a folder

`pencere.open(target)` opens something in what the person chose for it in the terminal: a pane of the terminal's own, an app, or the system's application. The page does not choose and is not told. `target` is one of:

- an address, `"https://example.com/"` or `{ url = "https://example.com/" }`;
- `{ file = path, line =, column = }`: a file of the program's machine, with the line to show and the column in it (both from 1, and a column only with a line) where the page has them;
- `{ folder = path }`: a folder of the program's machine.

An address is `http` or `https`, every byte of it printable ASCII without the space, at most 8192 bytes. A path is absolute, at most 4096 bytes, with no control character. The host **drops** any other: the page is not closed for it and not told, and the rest of the answer stands. A `target` of another shape is an error of the script.

Who asked decides what the host does:

- in answer to something the person did ([as a panel](#a-panel-is-shown-only-in-answer-to-something-the-person-did)), it is opened at once, with no question;
- an address asked for in answer to anything else (a message of the program, a timer) is asked about first;
- a file or a folder asked for in answer to anything else is passed over.

The page is never told what came of it. It is the host's to open and not a message to the program. It is not a span's `link(id)` either, which names a part of a text for the pointer: a page opens what such a part stands for by calling `pencere.open(url)` when that part is pressed.

A host may open no files (a program that draws its own screen in a terminal that hosts no views): `pencere.has("open.file")` says whether it does. Where it does not, a file is passed over and the page has its program do what it can.

### Outside the terminal

`pencere.open(target, { outside = true })` opens it in the system's own application, whatever the person chose for it in the terminal.

- An address goes to the person's own browser, by the rules above.
- A file or a folder goes to the application the program's machine has for it. The program starts it, not the host, or a program on a server could start an application on the person's machine: the kit calls the reserved method `pencere.open` (protocol, [Section 9.2](../../spec/draft/pencere.md#92-the-six-messages)), which the program's library answers. It starts nothing where the person is on another machine than the program (over ssh), and the page is not told.

## The files the person gives

The files the person gives a page (protocol, Section 8.9) come as `files`. Each has:

- `handle`: the host made it of the file (32 lowercase hex digits). A `kind` of `"folder"` has one only where the host reads folders (the program lists the folder by it and opens the files in it, protocol Section 8.14); where it has none, the folder is not read;
- `name`;
- `size`, in bytes;
- `type`: its media type (the host's guess);
- `path`, only where the host knows the program reads the same files as the person.

The name is the person's and the type a guess: words, never a path to join to another.

A page draws such a file as `image("file:" .. handle)` and passes the handle on to its program, which reads the file by it. The handle is nothing once the view has ended.

## Panels and menus

`pencere.pick_files()`, or `pencere.pick_files({ multiple = true })` for several, asks the host for the Open panel, and `pencere.save_file(name)`, or `pencere.save_file({ name =, type = })`, for the Save panel with that name proposed. What the person chooses comes as `files` with `source` `"pick"`, or as `saving`.

`pencere.paste_files()`, or `pencere.paste_files({ move = true })`, asks for the files the person last copied, in this application or in another (`pencere.has("copy.files")`): they come as `files` with `source` `"pane"` (from a pane of this application, with `move`) or `"paste"` (from the system's pasteboard). It is asked in answer to a key or a click of the person's, as the panels are, and the page never reads the pasteboard. Nothing comes when there is nothing to paste.

An answer asks for one panel, the last of these that was called.

### A panel is shown only in answer to something the person did

That is an answer to:

- a press or its release (a button acts on the release);
- a key;
- a pick in a menu;
- a command.

Asked for in answer to anything else (the pointer moving, a wake, a message of the program, the room to send), a panel is passed over, so that a page cannot open panel after panel by itself. The host shows one panel at a time, dropping one asked for while another is up.

### A menu is shown by the same rule

A menu asked for in answer to a message of the program, a wake, the room to send or the pointer moving is passed over. So a program cannot put a menu, and with it a line that pastes, under a person who did not ask for one.

The same is so of a menu asked for in answer to the editor's account of what it did (`edit`, `selection`, `viewport`, `focus`). The page is told that account, and nobody asked for it. Such a menu is passed over without a word to the page: it asks from the press or the key.

### A Paste line is on only in the menu a context press opened

A context press is a press of the right button (a Mac's ⌃ with the main button too, where the drive tells it the page as the right button's, [Events](events.md#a-press-that-opens-a-menu)), in an editor, in a gutter or elsewhere.

In a menu that one of the following asked for:

- a key (Shift F10, which is a command a key did);
- a press of the main button (the second click of a double click too);
- a release;
- a command of the host's list;
- the pick of another menu;

the line stays in its place, so that the page's count of its lines and the number of a pick are what they were. It is off: nothing picks it.

A person who typed a letter and a space, or clicked twice, has not asked to paste. The cost is that the editor's menu from the keyboard has Paste greyed, and ⌘V still pastes.

## Being woken

A page that has something to do later sets a timer ([Timers](layout.md#timers)): the kit has the host wake the page for it, and what the timer asks goes out as an event's answer does.[^work] (Not a menu, a panel, or a file to open: those are the person's.)

A page that wants to be told in `handle` asks `pencere.time.wake(seconds)`. Once the time has come, `handle` is told `{ type = "wake", now = }`, `now` being the time of the frame it is woken at on `render`'s clock, and answers it as any event.

- It is told once, after the timers that were due ran, however many of the times it asked for have come. A page that wants another asks again.
- `pencere.time.wake` gives back a timer, to cancel it by.
- Of the times that are waited for the earliest is the one the host is asked for, so that what one part of a page waits for is not put off by another.

The host wakes a page at most once a frame. A page that asks `pencere.time.wake(0)` each time it is woken is woken once a frame, as one that is `animating` is drawn.

It is not `render`'s `wake_at`, which draws a page at rest again at a time. A wake runs the page's functions, which can ask what a frame cannot.

[^work]: A long document read a piece at a time is one such work, and so are a save once the person stops typing and a search that waits for the typing to stop.

## Text size

`pencere.text_size(points)` asks the host to draw this view that many points larger than its own text. It is a whole number: 0 is as large as the host's text, below 0 smaller.

It is the size of the view, not of the host. The host puts it into the size it draws the view at, within what it can draw, and leaves its own text as it was, so that nothing of the person's terminal stays larger when the view is gone.

The page says it when it wants it, and again to change it,[^size] and is not told what came of it.

It is not the person's act: it may be asked in any answer, to a wake or a program's message as well as to a press. A host that has no such size ignores it.

A size that is not a whole number is an error of the script. It is not the element's `text_size` (the size in points of that element's text).

[^size]: A code editor made larger by a person who reads small print is one: the size is kept in its settings and said when it opens.

## Vibration

`pencere.haptic` asks the trackpad to vibrate, as `pencere.text_size` asks for a size: in any answer, and the page is not told what came of it. What it takes and what the host does are in [Haptics](haptics.md).

## Playing a sound

`pencere.sound` plays a sound or ends them all, as `pencere.haptic` vibrates: in any answer, and the page is not told what came of it. What it takes and what the host does are in [Sounds](sounds.md).
