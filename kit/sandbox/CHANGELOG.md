# Changelog

All notable changes to the `pencere-sandbox` crate are recorded here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/) and the crate follows
[semantic versioning](https://semver.org/).

## [Unreleased]

### Changed

- **Breaking: a page asks by calling a function, and `lua` is 0.2.** `pencere.copy(text)`, `pencere.redraw()`, `pencere.close()`, `pencere.focus(name)`, `pencere.fill(field, text)`, `pencere.cursor(shape)`, `pencere.menu(menu)`, `pencere.pick_files()`, `pencere.save_file(name)`, `pencere.paste_files()`, `pencere.text_size(points)`, `pencere.haptic(what)`, `pencere.sound(what)`, `pencere.tell_editor(name, ask)` and `pencere.tell_browser(name, ask)` take the place of the table a handler returned. A handler returns `true` to draw a frame, `false` or nothing.
- **Breaking: `pencere.merge` and the reply's `wake` are gone.** What a page's parts ask goes out together by itself, and `pencere.time.wake(seconds)` has `handle` told `wake`.
- **Breaking: `pencere.open` takes the place of `link`.** What the person pressed opens at once, with no question; an address the page opens of itself is still asked about.
- **Breaking: the library asks for itself.** `u:handle(event)` returns `frame, actions, taken`; `u:menu`, `u:editor_menu` and `u:editor_menu_pick` do what they say and return `true` or nil; `syntax:reply` and `syntax:asks` are gone, and `syntax:close()` returns nothing.
- **Breaking: the `link` of `@pencere/markdown` does what a press on a link is to do**, and returns whether to draw a frame. By default it opens a web address.
- **Breaking for a host that implements the interface**: `reply.open` in place of `reply.link`, and `system.opens-files`.
- **A row that is marked is read as selected**, in a list, a tree and tiles with `multi`: a screen reader and an agent that reads the page heard only the row the cursor was on. Where others are marked and that row is not, it says "not marked".
- **A modal, a dialog and a palette go out as they come in**, over the theme's `moves` (0.24 seconds; they came in over 0.14 and went at once): the card fades and sinks, the scrim fades, both are drawn while they go, and `motion` (`{ seconds =, ease =, rise = }` or `false`) says otherwise for one (`pencere.has("ui.modal.exit")`). A page that reads the words of a dialog right after it was answered finds them there until they have gone.
- **The names a list, a tree, a palette, a picker, tiles, a grid and tabs cut fade** (`truncate("fade")`) in place of ending in "…", and a palette that is searching says "Searching".

### Added

- **The words of a `@pencere/markdown` document can be selected and copied** (`selectable = false` turns it off), and **`markdown.words(tree)` and `doc:words()`** are all of them as words.
- **`pencere.selection()`, `pencere.copy_selection()` and `pencere.clear_selection()`**, and **a long list's `key` and `words`** (`box:list(rows, make, { key =, words = })`): a list whose words can be selected says both, so that rows that are not on the page are copied too.
- **`:selectable()` and `:copy_between(words)`** on an element: the person can select and copy the words inside it, and says what stands between those of its children. A drag that becomes a selection tells the page a `leave` with `taken`.
- **`pencere.open(target, { outside })`** opens an address, a file (with a line and a column) or a folder in what the person chose for it in the terminal, or with `outside` in the system's own application. `pencere.has("open.file")` says whether the host opens files, and `Program::opens_files` is where a host says it.
- **`pencere.title(title)` and `pencere.status(status)`**: a page names what its view shows and says what it is doing, for the program to tell its terminal (`pencere.has("title")`, `pencere.has("status")`).
- **A list takes a `set`**: `motion = { set = "path" }` (a string or a number) says which set the rows are of, and where it is another than at the last frame the rows are placed at once, with none coming in, going out, sliding or following a colour (a row of the same name in both stays where it is now); a change within one set moves as before (`pencere.has("ui.list.motion_set")`). It stands on the element's `motion = { set = }`, a string or a number that does the same for what is inside any element with an id (`pencere.has("motion.set")`; the interface's `motion` has `set`).
- **A tree and tiles move as a list does**: `motion = true` or `{ seconds =, ease =, rise =, color =, place =, enter =, exit =, set = }` on `u:tree` and `u:tiles` (`pencere.has("ui.tree.motion")`, `pencere.has("ui.tiles.motion")`); tiles that wrap to another number in a line are placed there at once.
- **A popover goes out as it comes in**: the card fades and sinks over the theme's `moves` (0.24 seconds) and is drawn while it goes, `motion = false` is at once, and `{ seconds =, ease =, rise = }` says another way (`pencere.has("ui.popover.exit")`). It comes in over 0.12 seconds as before, a card by an editor's caret or range goes at once unless the page says a `motion`, and `u:menu` is the host's menu and goes as the host's does.
- **A list moves its rows** with `motion = true` or `{ seconds =, ease =, rise =, color =, place =, enter =, exit = }`: a row added comes in, a row taken goes out, the others slide to their place and the ground of a row follows the pointer and the cursor (`pencere.has("ui.list.motion")`). A list with no `motion` is as it was.
- **A progress follows its value** with an `id` and `motion = true` or `{ seconds =, ease = }`: the fill (`<id>/fill`) moves instead of jumping (`pencere.has("ui.progress.motion")`).
- **The theme's `moves`** (`seconds`, `ease`, `rise`) and **`fade`** (how far in from the end of its room a cut name is whole, points): what the library moves and fades by (`pencere.has("ui.theme.moves")`, `pencere.has("ui.theme.fade")`).
- **`truncate("fade", points)`**: how far in from the end of its box a text that thins out is whole (two of its letters' widths where it says none; `pencere.has("text.truncate_fade_width")`). The interface's `style` has `fade`.
- **A page lends, copies files and asks for a paste**: `carry({ lends = true })` and the event `lending { carry, index, entry, drag, handle }` (`pencere.has("element.carry_lends")`), a `files` event with `source = "pane"`, `move` and, per file, `mark` and `token`, `delivering` with `drag` and `pane`, `pencere.copy({ text =, files =, id =, cut = })` and `pencere.paste_files({ move = true })` (`pencere.has("copy.files")`). The interface has `lending`, `copy-files`, `paste-panel` and the new fields.
- **A dialog's guard**: no key answers a dialog in the first `guard` seconds it is on the page (0.4 unless `u:dialog` says another; `pencere.has("ui.dialog.guard")`).
- **An element carries folders**: `carry({ files = { { name = "photos", folder = true } } })` (`pencere.has("element.carry_folders")`), and `delivering` has the `entry` the drag carried at that number.
- **A key event has `base`**, the character the key types alone (`pencere.has("event.key_base")`), and `keys.matches` reads shortcuts by the rule of the host's commands: a bare `"["` is the key that types it, ⌥8 on a Turkish keyboard, and `"alt+8"` is the key of 8 with ⌥. The interface's `key-press` has `base`.
- **A key that types no character with the modifiers held is a dead press**: ⌥E on a US keyboard, ⇧3 on a Turkish one. A key event of one is the key named `dead` (`event.key == "dead"`, as an arrow is `"up"`, so that a page that reads `event.key` itself never takes it for the character), with `event.dead = true` and the character the key types alone as `event.base`; `keys.matches` reads it as no keys. The interface's `key` has `dead`.
- **An element carries files for another application**: `carry({ files = { { name =, size =, type = } } })` (at most 64, names of one line) says the files a drag out of the view is, by name and never by path, and the page is told `delivering { carry, index, handle, name }` when the application asks for one (`pencere.has("element.carry_files")`). The interface is `pencere:view` with `carry.files`, `carry-files` in the frame and the event `delivering`.
- **A list and a tree mark a range**: with `multi`, shift with a press or an arrow key marks the rows from the anchor (`mark { marked, key, how = "range" }`); a tree takes `multi`.
- **A list and a tree drag their rows**: `drag` and `drop(item)` make a row a source and a target, and a drop is `move { keys, target, copy }` (`copy` with alt held); `u:row_at` gives the row that files dragged in from outside are over.
- **A drag of rows is seen**: a list, a tree and tiles draw a card at the pointer (the row's icon and words, "N items" for many, a plus where alt makes it a copy), fade the rows dragged, show the pointer as `grabbing` over what takes the drop and `not_allowed` over what does not, and scroll by themselves while the pointer is at their top or bottom edge; a list's `card(item)` says what the card shows. `u:dragging()` says what is dragged. `pencere.has("ui.list.drag_card")`.
- **A drag of rows is put down anywhere**: a row of another list, tree or tiles that has `drop`, and any element the page made a `drop_target`, takes it; the list it came from says `move { keys, target, into, copy }` (`into` is the other list's name and the row's key, `target` the page's own name for an element that is no row). `pencere.has("ui.list.drop_anywhere")`.
- **A tree node's `icon_tone`** colours its icon alone, the words keep their colour. `pencere.has("ui.tree.icon_tone")`.
- **`u:tiles`**: tiles that wrap to the width of the view, with a list's keys, marks, drag and drop, and a `tile` function for what is in each.

### Changed

- **Enter in a dialog is the primary action's, from wherever the keyboard is**, the space bar does the button that has it, and a `danger` action is never done by Enter (where it is the primary one, Enter does nothing). A page that pressed Enter on a button of a dialog with the keyboard on it now does the primary action.
- **`pencere.layout.keymap` lists the editor's new keys**: fold `ctrl+-`, unfold `ctrl++` or `ctrl+=`, select next `ctrl+g`, a caret above and below `ctrl+shift+up` and `ctrl+shift+down`; indent and outdent are `tab` and `shift+tab` alone.

### Fixed

- **What a page asks its program in `settle` goes out at once.** It waited in the kit until something else was said to the page, so pictures asked for once the rows were laid out could stay out until a key was pressed.
- **The keyboard stays where the page sent it as a layer closes.** A palette or a dialog took it back to where it was before it opened, and a dialog a palette led to gave it back to the palette that was gone.
- **The shape a page asks for stands as the pointer comes off a component.** The library said the arrow over it as the pointer left a split's handle or a grid's edge, so a row beside it had the hand only from the next move on.

## [0.5.0] - 2026-12-08

### Changed

- **The decoders of images and PDFs are `pencere-images`'**: the formats and limits are the same, in one crate that programs read pictures with too.
- **A call cut off says what it spent**: `Fault::Timeout` carries a `Spent` (exported), the time
  that passed, how much of it the module's thread ran on a processor and how many pages the process
  read from disk meanwhile, and its sentence ends with them: `the page did not come back within 5 s
(a call: a frame, a settle, an event): 6.12 s passed, 0.02 s of it running, 1840 pages read from
disk`. A page that ran its whole time is told from one that waited for a processor or for its
  memory. The last two are read by the application: `Program::thread_time` and
  `Program::pages_read`, read on the module's thread before and after each call, are `None` by
  default, and then the sentence says what passed alone.
- **A list lets a key it cannot use reach the page**, so a page can move the keyboard on from its first row.
- **A status bar measures what it drew** and is laid out again where the words were wider than it guessed.
- **A drawer is a modal dialog**: the keyboard stays in it and a screen reader reads it by name.
- **A toast goes as it comes**, and the ones that stay slide into the room it leaves.
- **A tab with unsaved changes says so** to a screen reader.
- **A palette and a picker do not search their headings**: with a query a heading stands over the matches of its group.
- **A disabled row takes the cursor but is not opened or marked**, as in a listbox. A press on a tree's chosen folder now opens or closes it.
- **A picker's card fits the room** above or below its anchor.
- **A strip of tabs has no scroll bar and thins out where it goes on**: `u:tabs` gets `scrollbar = "none"` and `fade = 22` by default, a mouse's wheel turned down scrolls it across, and the tab in front is brought into view clear of the thinned edge.
- **Focus rings are outlines**: the library's controls get a 2-point ring in the theme's `ring` colour, a point outside them (inside for tabs, segments and toggles). A control no longer changes size or shifts its label when it is focused.
- **The library's parts stand where a style sheet would put them**: the replace row of a `find_bar` is under the find row at both edges, and its buttons start where the count and the arrows of the find row do (the two rows are one grid); the number of a row of a `grid` is in the middle of the row and at the right of its column, and a column that is `align = "end"` ends its words, head and type at its end; the row chosen of a `list` with an `inset` stands inside it on every side with round corners (the theme's `chip`, as the `picker`'s and the `palette`'s do in their cards), and a list with none is as wide as it is, its rows square; the edge of a `split` is a line of a point that the panes touch, with its grip laid over it, so that a press within three points of the line holds it on either side, whichever pane is the sized one; a `rule("y")` in a row is as tall as the row; the middle group of a `status` is in the middle of the bar where there is room for it, and a wide group at a side pushes it; the words of a row of a `palette` or a `picker` start where those of its field do; the guides of a `tree` go through the middle of the arrow of the node above; and a `button` with an icon has as much of its padding seen on the left as on the right (it is narrower by what the glyph does not draw, `look.bearing`). A `list` row that a page does not make says its `icon` and `detail` too, which the `completions` had in their items and did not show; an `icon` that is no glyph's name and no path is an error at the page's line in a `list`, the `completions`, a `palette` and a `picker`, where it was not read before. A `split`'s grip is seven points across as before, but only a point of it is in the row: the other pane has six points more room.
- **An input of lines is the field itself in a box of the theme**: its ground, border and padding are the field element's own, so that the host scrolls the text in the padding and the first line stands a padding from the edge (it stood 2 points from it); an element around it, as large as it is, carries the input's name. An input with a `lead` or a `trail`, and the inputs of one line, are made as they were.
- **The library's components keep their size now that a border takes room**: an input, a toast and a chosen grid cell have a point less of padding, and a card is two points taller for its border, with its chosen row inside it.
- **A find bar's replace field has its words under those of the find field** where the page gives that one a `lead`.
- **A dialog's field description is read once**: a screen reader and an agent are told it with the field, and not again as words under it.
- **A field of one line stays as tall as a control with a button as large as a control in its `lead` or `trail`**: it no longer grows two points while the button is there.

### Added

- **A palette, a picker, a dialog and a find bar hand their field the page's `lead`, `trail`, `description` and `text_size`**, so a palette can show the chip of its mode.
- **An element can have a description without a tip** (`description`), read by a screen reader as `aria-description` is.
- **`u:spinner` and `u:progress`**: a ring that goes round for what is waited for, and a bar of how far something has come.
- **A status item can shrink or belong to a group** (`shrink`, `group`).
- **A find bar can search a page** (`source = "page"`, `options`), and alt enter selects every match.
- **A dialog's actions take `keys`** and its field a `description`.
- **Toasts take an `inset`**, and a split a `drawer_width`.
- **A tree takes `pad`, `inset` and `radius`**, as a list does.
- **A tab can have a trail** after its title (a lock, a mark).
- **A palette's `empty` and `footer` and a picker's `empty` can be elements.**
- **A dialog's actions and a segment's items take a `tip`**, and the segment's its `keys`.
- **The library's lists share one set of options**: `row`, `current`, an item's `tip` and `carry`, and heading rows (`selectable = false`) work in `list`, `tree`, `palette`, `picker` and `completions`; `open` says which key opened the row (`with`).
- **A list or a tree can be as wide as its widest row** (`content_width = "widest"`) and scroll across.
- **A tree can leave out its arrows and set its indent** (`arrows = false`, `indent`).
- **A palette highlights the matches its page's `filter` finds**, and can say it is still searching (`searching`).
- **`key_map` takes shortcuts** such as `ctrl+n`, in every list of the library.
- **`grow()` with nothing is `grow(1)`**, as a style sheet's `grow` is. Ask `pencere.has("layout.grow_bare")`.
- **Text fields take their element's font**, inherited like any other text, and `u:input` takes a `text_size`. Ask `pencere.has("layout.field_font")` and `pencere.has("ui.input.text_size")`.
- **`outline(width, color, offset)`** draws a ring around a box that takes no room; a negative offset draws it inside. Ask `pencere.has("element.outline")`.
- **`items_baseline()`** lines up the text of a row's children on one baseline. Ask `pencere.has("element.items_baseline")`.
- **Browsers and editors respect their element's border and padding.** Ask `pencere.has("layout.replaced_content_box")`.
- **Text can fade out where it is cut**: an editor's `fade` option (22 points by default, 0 for none) and `truncate("fade")` for a line of text that does not fit. Ask `pencere.has("editor.fade")` and `pencere.has("text.truncate_fade")`.
- **`scroll_link(name, axis)`**: boxes with the same name scroll together, in the same frame (`"y"` by default, `"x"` or `"both"`). Ask `pencere.has("element.scroll_link")`.
- **`scrollbar_width("none")`**: a box that scrolls with no bar, as a style sheet's `scrollbar-width: none` does. Ask `pencere.has("element.scrollbar_width")`.
- **`scroll_fade(points)`**: what a box that scrolls holds thins out at each edge that has more past it. Ask `pencere.has("element.scroll_fade")`.
- **`scrollbar` and `fade` of `u:tabs`, and `scrollbar` of the library's other boxes that scroll** (`list`, `grid`, `tree`, `palette`, `picker`, `completions`, `popover`): `"none"` takes the bar off. Ask `pencere.has("ui.tabs.scrollbar")`, `"ui.tabs.fade"` and `"ui.list.scrollbar"`.
- **Zones sized in rows**: `{ from =, to =, zone = "peek", rows = 3 }` stays three rows tall whatever the row height, and `pencere.layout.scroll_extent(editor).row` gives that height. Ask `pencere.has("editor.zone_rows")`.
- **The edge of a `split` and of a `grid`'s column ticks when the pointer takes it to its limit.** The reply carries `haptic = "tick"` once as the size reaches `min` or `max` (the narrowest or the widest of a column), not while it is held there and not for the arrow keys, and again if the pointer leaves the limit and comes back. The option `haptic` of both names another pattern or is `false` for none (`pencere.has("ui.split.haptic")`, `"ui.grid.haptic"`).
- **`rows` of `u:input`** in `@pencere/ui`: an input of kind `"lines"` is as tall as that many lines of the host's field, its padding and its border (`u:input(id, { kind = "lines", rows = 3 })`); `pencere.has("ui.input.rows")` names it. The interpreter is rebuilt with it.
- **`pencere.has("layout.border_box")`**: a border takes room in a box, inside its `w` and `h`, as the padding does. The interpreter is rebuilt with it.
- **`rows` of a text field** in a script: `text_field(id, "lines", { rows = 3 })` makes the field as tall as three lines of the host's field, as `Element::field_rows` does; `pencere.has("text_field.rows")` names it. The interpreter is rebuilt with it.
- **`m`, `mx`, `my` and `h_pct` of an element** in a script, as in Rust; `pencere.has` names them (`"element.mx"`). The interpreter is rebuilt with them.
- **`sound` in a reply** of the interface `pencere:view` (`sound-ask`): a sound of the kit's by name, `{ name =, volume =, pitch = }`, a file (`{ file =, volume =, pitch = }`), a list of these in order (at most 64), or `false` for the end of every sound; `pencere.merge` keeps every sound of the replies it puts together. A name the kit has no sound for is a diagnostic and the rest of the reply goes through; a wrong shape or a `volume` or `pitch` out of its range is the script's error. `pencere.has` names `sound`, `sound.wav`, `sound.ogg` and `sound.<name>` for each of the palette. `sounds::play_of` makes a palette sound for a play (at the pitch asked, with the little difference of the sounds heard often). The interpreter is rebuilt with it.
- **`pencere_sandbox::sounds`**, the sounds of a page: the kit's own palette of twenty sounds made by synthesis, the same on every system and made once (`palette`, `palette_wavs`), and the files a page names, WAV or Ogg Vorbis told from their bytes and decoded off the thread that asks (`Sounds`: 8 MiB a file, 64 MiB of samples and 1024 paths a view, one that is not decoded in a second is dropped and the author told; `SoundLimits`). They are read by `hound` (WAV, Apache-2.0) and `lewton` (Ogg Vorbis, MIT OR Apache-2.0) with the `ogg` container reader it reads through (BSD-3-Clause), and the palette's materials and recipes come from Cuelume and uisfx (MIT, in `NOTICE`).
- **`haptic` in a reply** of the interface `pencere:view` (`haptic-ask`): a ready pattern by name (as the kit made it, or with its strongest moment as strong as `intensity` says, the rest in proportion), a pattern of the page's own (`intensity` of an event is 0.3 where it is not said), or its end. A strength is a share of the strongest the device gives; the ready patterns top out at 0.3. A name the kit has no pattern for is a diagnostic and the rest of the reply goes through; a wrong shape, a number out of its range or a pattern past 256 events or 60 seconds is the script's error. The interpreter is rebuilt with it.
- **`carry` of a tab** in `@pencere/ui`: an item of `tabs` may say what dragging the tab out of the view hands to the host's system drag (`carry = { text =, url = }`, as `Element:carry`), as the tab of a browser hands its address.
- **The event `link-dropped`** of the interface `pencere:view`: the person dropped an address on the page. A change of the interface is a new build of the interpreter. `Module::event` leaves an address that is not an `http` or `https` link a page may open.
- **`clear_cache`, `clear_site_data` and `proceed` asks of a browser**, and `certificate` in the error of a
  browser's state (the interface `browser-ask-kind` and `browser-error`); the interpreter is rebuilt with them.
- **The library's components are read as what they are**: a modal, a dialog (`alertdialog` where an action is
  `danger`) and a palette with a label are a `dialog` named by it, with what is in it under it; the scrim
  that answers the pointer to give up is `none` (not read: a person gives up with escape; it was a
  button "Close …"), and a dialog's title is its name and no heading inside it; the card lists one action,
  "Close" (`ui.dismiss`), that gives the layer up as escape does, done on the card or with no element named, as a terminal's list of commands does it (`dismiss = false` lists none). A list is a `listbox` of
  `option`s with their place (`1 of 200`), a tree a `tree` of `treeitem`s with their `level`, a grid a `table` (its label, "Table"
  where it has none) with a header `row` of `columnheader`s (`column N`, `sorted ascending`) and `row`s
  (`row N`), whose rows have "Row N" where their cells say nothing, tabs a `tablist` of `tab`s with their place,
  segments their place, a toast a `status` (`alert` for the tones `warn` and `bad`) and the count of a find
  bar a `status`. A list asked to show a row (`reveal`) scrolls to it, builds it and moves its cursor there
  (`{ kind = "select", key =, how = "reveal" }`).
- **A grid and a list show the row a `reveal` names**: a grid scrolls to the row (by its number or its name),
  moves its cursor there and says `{ kind = "select", row =, column =, how = "reveal" }`; a list does so for the
  row that is the target (`pencere.has("ui.grid.reveal")`, `"ui.list.reveal"`).
- **The page API's new vocabulary, and a way to ask for it**: the roles `dialog` … `alert` (sixteen, by the
  web's names), `Element:mixed`, `level`, `position`, `table_size`, `cell_at`, `sorted` and
  `role_description`, `pencere.roles` and `pencere.has(name)` (`"role.<role>"`, `"element.<method>"`,
  `"event.reveal"`, `"command.target"`): a page asks before it uses what a kit has not always had; a test fails
  for an element method that is new and has no name. The page is told `{ type = "command", id =, target = }` when a
  command is done on an element and `{ type = "reveal", target =, index = }` when something is to be shown (WIT
  `event.command-on` and `event.reveal`, and `node.role-description`, `state.mixed` … `state.sort`).
- **`Element:layer(modal)` and `Element:fallback_name(words)`, and the role `"none"`** of the page's
  `Element:role`: a layer that shuts the page behind it out of what a screen reader and an agent read, the
  name an element falls back on, and an element that is not read. The library's modals, dialogs and
  palettes are modal layers, its popovers, completions, drawers and toasts layers that leave the page. A role
  this kit does not know is left out of the element with a warning (`warn`), and does not fail the page.
- **`row_label(row)` of `ui.grid`**: the words a screen reader and an agent say a row by where the page
  has better than its cells' (nil leaves it to them), checked to be a function.
- **`Module::idle`**: whether the module has done everything it was told and what came of it is out,
  without waiting (`flush` waits), so that a host can tell a page that has more to say from one that
  has said it.
- **`pencere.browser(id, options)`**: the room of a browser the host keeps, with `profile`, `windows`
  and `keys`. A page asks it to go somewhere in a reply (`browser = { web = { go = address } }`, the
  reply to its program's answer and to a timer as well as to an event), to
  find, zoom (`{ zoom = 1.25 }`) or open the host's tools, and is told what it is and does by
  `browser`, `browser_refused` and `browser_window` events; an ask the kit does not know is refused
  to the page (`"ask"`) and not an error. A reply asks at most 64 things of its browsers, and a page
  that asks more fails saying so; `pencere.merge` keeps the browser asks of every reply it puts
  together, as it does an editor's. The interpreter component (`luau.wasm`) is rebuilt for it.
- **A page can glow, paint with a gradient, blend, dash a line and move a path**: `path:shadow(dx,
dy, blur, color)` (a glow with no offset), `pencere.linear` and `pencere.radial` for a path's
  `fill` and `stroke`, `path:blend("add" | "screen" | "multiply")`, `path:dash(pattern, offset)`,
  `path:cap(...)`, `path:join(...)` and `path:transform({ scale =, rotate =, translate =, origin = })`.
  A page asks for them first (`pencere.Path.shadow ~= nil`). The interface between the interpreter
  and the sandbox changed, so an interpreter built before this does not run (`make luau`).
- **`draw_figure` draws the effects of a path**: a shadow (blurred as a box's is, a glow with no
  offset), linear and radial gradients (in a fill and in a line), a blend (`Add`, `Screen`,
  `Multiply`), a line's dashes, ends and turns, and a transform. `Blur` is the blur a
  box's shadow and a path's have in common.
- **A picker** (`u:picker` of `@pencere/ui`): a card by the control that opened it, with a field that
  narrows its items, to choose one or several. With `multi` each row has a box and a click or enter
  turns it on or off while the card stays open, so that a page's labels or the values of a filter are
  chosen in one go and not one menu at a time.
- **`Module::party` and `Module::renders`**: the events of one act of the editors (a letter typed is a
  change and a move of the carets) are told as one command, each handled and answered, the page made
  once after the last; `renders` counts the pages the module made.
- **Charts for pages** (`@pencere/charts`): a page draws a chart of numbers over time (processor
  use, memory, a network) with one call, and the kit takes care of its scale, its size and the moment
  under the pointer. How a chart looks is a part of its own, a painter, so an app can trade the kit's
  smooth lines for a look of its own, such as dots, without writing the chart again.
- **Sharp dots and pixel art** (`pencere.path():crisp()`): a path can be drawn with no smoothing, so
  small squares stay sharp squares at any text size instead of getting soft edges and faint seams.
  The interface between the interpreter and the sandbox changed, so an interpreter built before this
  does not run (`make luau`).
- **A page says how large its text is to be drawn, and what an element carries**: a reply's
  `text_size = points` (a whole number, below 0 for smaller; the later of two replies in one answer
  stands), `element:carry({ text = | path =, url = })` and the `carried` event
  (`{ type = "carried", id =, done = }`; the page's `Ui`s let go of what the pointer held without
  the page passing it on). A carry that is not one line of at most 64 KiB without a control character,
  one that has both a text and a path, an element with no name and a `url` that is no web address are
  the script's mistake at the script's line, and again, from a module that did not make them with the
  prelude, a malformed frame (`pencere_wire::carry` holds the rule). `pencere.DRAG_START` is the
  number the host starts a drag at. The WIT interface has `text-size` in a reply, `carry` on a node
  and `carried` among the events: a `luau.wasm` of an earlier build does not run (`make luau`).
- **A page says a box that zooms and asks for its scale** (`kit/spec/layout.md`):
  `element:zoom({ min =, max =, smart =, wheel = })`,
  `pencere.layout.zoom_to(id, scale, { at =, animate = })`, `pencere.layout.zoom_of(id)`,
  `scroll_extent(id).zoom`, and `zoom` on each box of a `scrolled` event. A zoom on a box that does not scroll, a range that is none (a size at 0 or less,
  `min` above `max`, a wheel below 0) and an editor inside a box that zooms fail the page as
  malformed; a long list (`:list`) on a box that zooms is refused, in either order, as is a range that is none
  (the line of the script that said it). The interface (`view.wit`) has `zoom-range`, `style.zoom`, `layout.zoom-to`,
  `extent.zoom` and `scrolled.zoom`; the interpreter is built again.
- **A script is told what a trackpad's fingers and a mouse's side buttons do** (`kit/spec/events.md`): `magnify`, `smart_magnify`, `rotate`, `swipe`, `pressure` and
  `extra_press`/`extra_release` events, `mods` on `move` and `release` (over an editor too), and
  `phase`, `precise` and `mods` on `wheel`. A run of pinches or rotations one gesture makes that the
  page is too slow to hear one by one is one event (a factor of them all, a turn by all of them); a
  gesture's beginning and end are told as they were. The interface (`view.wit`) has them, and
  `luau.wasm` is built from it. **Breaking:** `pointer-move` of the interface is a record with
  `mods`, and so are `release`, `scroll` and the pointer an editor is told of.

- **Features `compiler` and `pdf`, both on by default.** Without `compiler` the runtime links no
  code generator and the interpreter is compiled while the crate is built (`build.rs`, with
  `Engine::precompile_component`, for the target the crate is built for, the engine configured by
  one file (`engine_config.rs`) for the build and for `sandbox::engine`), and a page loads it as it
  is. The build then compiles the interpreter on the machine that builds it, with a code generator
  for every architecture, so that an executable for another one (Intel macOS or Linux from Apple
  silicon) is built too. Without `pdf` the PDF reader (`hayro`) is not linked and a PDF a page shows
  is refused as an image that cannot be read (`this build has no PDF reader`). A consumer that took
  the crate with `default-features = false` has neither now.
- **Features `compiler` and `pdf`, both on by default, and `precompile`, off.** Without `compiler`
  the runtime links no code generator, and the interpreter is compiled while the crate is built
  (`build.rs`, with `Engine::precompile_component`, for the target the crate is built for, the
  engine configured by one file (`engine_config.rs`) for the build and for `sandbox::engine`), and a
  page loads it as it is. That is what `precompile` asks for: the build then compiles the
  interpreter on the machine that builds it, with a code generator for every architecture, so that
  an executable for another one (Intel macOS or Linux from Apple silicon) is built too, and the
  crate has that code generator as a dependency of its build only then. A build with neither
  `compiler` nor `precompile` fails and says so; where both are on (a build of the crate's tests
  with another package's features) `compiler` wins. Without `pdf` the PDF reader (`hayro`) is not
  linked and a PDF a page shows is refused as an image that cannot be read, with the diagnostic
  `this build has no PDF reader`. A consumer that took the crate with `default-features = false` has
  neither now, and takes `precompile` to build.
- **The library follows a host that says it draws in character cells (`pencere.draws().cells`):**
  glyphs are characters, a grid's head and a palette's rows are rows, and a status bar guesses a word
  a column wide. Where the host says nothing the library draws as it did. An item of a status bar can
  say its `width`, points, where its words are an element. The interpreter has `cells` and
  `coarse_images` in `pencere.draws()`.
- **`u:palette` takes `inset`, the points around its rows (4 as before).**
- **`Images::picture(&Picture)`, `Bitmap::part` and `Bitmap::crop_of(&Picture)`: a large SVG or page
  of a PDF is drawn only where it is seen.** A page whose whole is more than 512 by 512 pixels at the
  size it is shown at is drawn in the part that is seen (`Picture::shown` of `pencere-view`), 128
  pixels more on each side, rounded out to a grid, at most 4096 on a side; what is held is the screen
  and not the page, a page may be far larger than 4096 pixels (to 16 sides) and is sharp at every
  zoom, and a page scrolled a little asks for nothing more. The whole page at a small size stands in
  while a part is drawn (a box is not empty), the size a large page is drawn at goes in steps, and a
  part that is not the one wanted when its turn comes is not drawn. A terminal draws its pictures with
  `picture` and the texture crop `crop_of`; `Images::bitmap` is still the whole image at a size.
  Before, a page that was larger than the pixels a view may hold, or two of them, was drawn smaller
  than shown or waited for room.
- **More motion for pages.** `motion` takes `bounce`, `rounded`, `border`, `shadow`, `padding`, `text_size`, `loop` and `auto_size`, and `Element:transform({ rotate =, scale = })` turns and scales a picture or a canvas. Each one is listed in `pencere.has`.
- **`@pencere/query`: a page keeps what it reads of its program.** A page no longer writes the
  bookkeeping of its calls itself. In `render`, `q:get(method, params)` gives what is known of an
  answer (`status`, `data`, `error`, `fetching`) and asks the program only when it has to; the old data
  stays on screen while a new answer comes. A read is asked again when the page makes it stale
  (`q:invalidate`), when a `stamp` the page gives changes, or every so often while it is shown
  (`every`); a `slot` keeps one live read and gives up the one before it; what no render asked for in
  `keep` seconds is let go of. A page asks `pencere.has("library.query")` before it requires the
  module. The rules are in the library's specification (`kit/spec/library.md`).
- **`Module::time_calls(on)`**: how long each call into the page's script took (a page made, an event,
  a message), handed out with the module's other output (`Update::calls`). Off unless a host asks for
  it; then no clock is read.

### Changed

- **A `grid`'s cells are read one by one.** Each cell of a row is a `cell` in its column, so that VoiceOver goes
  from cell to cell and up and down a column; the row is still read whole by their words.
- **Where a browser's `profile` is kept** (`kit/spec/browser.md`, specification Section 12): on the computer that
  shows the page and, for a program that runs on a server, at that server too (unless the person has
  chosen to keep none there), so that every computer that shows the program finds the same sessions. Nothing of it passes through the protocol and the
  page never reads it; the `profile` option and the kit do not change.
- The rows of the library's lists, palettes, trees and grids are `option`, `treeitem`, `row` and
  `columnheader` to a screen reader, where they were `menu_item` and `button`: a host that presses an
  element by its role must press by `Accessible::pressable` (Section 2.5). The `command` a page lists on
  an element (`Element:command`) done on it reaches the page's `on_action` as `{ from = "commands",
kind = "command", id =, target =, key = }`, where `key` is the row's if the element is part of a list or
  a grid.
- Where the host says `cells`, a grid has no rule under its head and a palette none under its field and
  above its footer. A page that is not on cells is laid out as it was.
- `pencere.layout.keymap` lists the keys of the host's keyboard: where ⌃ is the main modifier (`"windows"`,
  `"linux"`) `ctrl+a` is `select_all`, not the line's start, and `ctrl+z`, `ctrl+y`, `ctrl+left`,
  `ctrl+right`, `ctrl+home`, `ctrl+end` (with `shift` the last four extend) are in it, first, so a menu
  shows Ctrl+Z for undo; a Mac's list is as it was. The interpreter is built again.

- **A run of one key of movement is one page.** `Module` handles every key of an arrow, a page
  key, home or end that is told again while the page is not yet made, each in its turn, and makes
  the page after the last of them (as for a run of pointer moves or of wheel turns), where it made
  a page for each: a held key fell behind the page it moved. A key with a chord, and every other
  key, is a page each as before.
- **The card of a modal is no taller than the page under its top** (`@pencere/ui`: `u:modal`,
  `u:dialog`, a palette): the page's height less the card's top and the page's edge, and what is in
  it may be shorter than it would be on its own, so that the part of it that scrolls gives way. A
  page had to work out how tall its list may be from the points of the card's other parts. A card
  that fits is as it was.
- **A settle that changed the page and what changes it right after are one page.** `Module` makes
  the page a settle asked for after the rest of what waited with it, where it made it at once: a
  page that heard its program, was woken or was told a key as it was laid out was made twice over,
  the first time for nothing. A settle with nothing after it is a page as before, for the time it
  was made for last.
- **The pixels of an SVG or a page that were not asked for at the host's last frame are let go of
  for room at once**, not after `ImageLimits::idle` (a page scrolled to had to wait for the page
  scrolled away from); and a drawing may take the room of the pixels of the same page that stand in
  for it, when there is no other. A PNG or a JPEG is held as before.
- **An unknown motion field no longer stops a page.** The kit warns once and leaves it out, so a page written for a newer kit still runs.

### Fixed

- **The row chosen in a picker, a palette or the completions stays inside the card.** Its ground was as wide as the card and square, and its corners stood out of the card's round ones: the rows of a `list` are now inset on their sides as above and below, and a list's `radius` (`pencere.has("ui.list.radius")`) rounds them, the card's less the inset.
- **A grid's rows are read by their cells.** `ui.grid` named every row "Row N" to a screen reader and
  an agent, and said nothing of what a cell held. A row is said by the words of its cells (its
  number first, no column's title: the head says them once; "Row N, loading" where none is read yet),
  and a control a cell holds (a mark, a fold button) is read apart from it, with its state.
- **A grid's edge and a tree's arrow have a name.** Each column's edge was a button with no name; it is a
  slider said "<title> column width", with its width in points, as a split's edge says its own. A tree's
  arrow is a button said "Expand <name>" or "Collapse <name>".
- **A grid's head and a tab are not read twice.** The title in a head or a tab that holds a control was
  read after the label that says it (`tab "X"` and `text "X"`); see `pencere-view`.
- **A click into a field closes a popover.** The host keeps such a press (the page is told the field
  has the keyboard, not that a button went down), so a popover, and the new picker, stayed open when
  the person clicked into a field outside it. A click into the control it stands by (a field, or one
  inside it) is still the page's.
- **One click picks a palette's row and a completion.** The row under the pointer was chosen as
  the pointer came to it, so the click on it said nothing and only a double click picked it. A press
  on a row of a list whose cursor follows the pointer says `select` now, on the row chosen already too.
- **The pointer keeps the shape a component of the library asks for.** A split's handle or a
  column's edge showed the resize pointer only as the pointer came onto it, and the arrow at the
  next move, press or turn of the wheel. Every reply to the pointer says its shape now, as the
  kit's spec says.
- **A long list of the script is built for the window it has, not for the page's**
  (`pencere.Built`, and so `box:list`, as `pencere-view`'s `Built`): a list laid out in a window
  less than three quarters of the one its rows were built for is built again for it, once.
  `make luau` rebuilt the interpreter.
- **A frame's elements are taken into a list as long as they are**, not one that doubles until
  they fit.
- **The rows of a list keep their height when there are more of them than fit.** A row of `u:list`
  (and so of `u:palette`) is `no_shrink`: a list squeezed its rows when its content was more than
  its box.
- **A picture the host shows is not left empty for want of room.** An SVG or a page of a PDF that
  has no room at the size it is shown at, and no pixels at any other size, is drawn at a half, a
  quarter, … of it, the first that fits, and stands in (the host draws it larger) until the size
  is drawn; one whose pixels alone are more than a view may hold is too. The host is woken, with
  nothing asked, when the size may have room — once the pixels of the pictures it no longer asks
  for have gone unasked for `ImageLimits::idle` and letting them go would make room enough — and
  not at rest while the room is held by what it shows. Pixels are let go for a new drawing only
  where that makes room enough for it. Before, a page of a PDF on a display with two pixels to the
  point (27 MiB a page in a wide pane) found the 64 MiB held by the pages beside it and stayed an
  empty box, and was tried again only when the person did something.

### Added

- **PDF.** `Images` reads a PDF, told from its bytes (`%PDF-`), and draws a page of it at the size
  it is asked at, again for every other, so that a page shown larger is sharp. A PDF is one path
  however many pages it has: each page has its own size (the document's crop box in points, turned
  by `/Rotate`) and its own drawings, and the view's 1024 paths are not spent on pages. The paper
  is white. Nothing is run and nothing is read of the machine: the fonts a PDF does not carry
  are the fourteen substitutes the renderer holds itself. The kit asks for a page with
  `pencere.image(src):page(n)` (from 1; a file that has no pages is its only page, and a page it
  has not leaves the box empty with a diagnostic that says how many pages the file has). A file
  of more than 20000 pages, an encrypted one and one that cannot be read leave their box empty
  with the reason. The interpreter is rebuilt (`make luau`).
- New dependency `hayro` 0.9 with `embed-fonts` and `embed-cmaps` (Apache-2.0 OR MIT), with what it brings:
  `hayro-interpret`, `hayro-syntax`, `hayro-font`, `hayro-cmap`, `hayro-postscript`, `hayro-ccitt`,
  `hayro-jbig2`, `hayro-jpeg2000` (all Apache-2.0 OR MIT), `vello_cpu`, `vello_common`, `glifo`,
  `peniko`, `color`, `fearless_simd`, `linebender_resource_handle`, `fastrand` (Apache-2.0 OR MIT),
  `skrifa`, `read-fonts`, `font-types` (MIT OR Apache-2.0), `pic-scale` (BSD-3-Clause OR
  Apache-2.0), `ab_glyph_rasterizer` (Apache-2.0), `guillotiere` (MIT/Apache-2.0), `phf` and
  `synstructure` (MIT), `yoke` and `zerofrom` (Unicode-3.0), `foldhash` (Zlib), `bytemuck_derive`
  (Zlib OR Apache-2.0 OR MIT), `brotli` (BSD-3-Clause AND MIT), `brotli-decompressor`,
  `alloc-no-stdlib` and `alloc-stdlib` (BSD-3-Clause). The fourteen fonts of `embed-fonts` are
  Foxit's, from PDFium (BSD-3-Clause, the notice is in the `hayro-font` crate), and add about
  260 KiB. The predefined CMaps of `embed-cmaps`, through which most Chinese, Japanese and Korean
  text is read, are Adobe's (BSD-3-Clause, the notice is in the `hayro-cmap` crate), and add about
  450 KiB.

### Changed

- Building from source asks for Rust 1.99 (the `rust-version` of the repository, was 1.88).
- **`Images::size(src, page)` and `Images::bitmap(src, page, whole)` take the page of the file**,
  from 1; 1 is the page of a file that has none (a PNG, a JPEG, an SVG). A host passes
  `Picture::page` and the page it was asked for by `Measure::image`.
- A file that is none of the formats is told as not being "a PNG, JPEG, SVG or PDF file".

## [0.4.1] - 2026-11-05

### Added

- `figure_key`: what `draw_figure` would give a figure, its bitmap's `id` and size, without drawing it,
  so that a host that holds the pixels does not draw them again with each frame. A canvas that fills a
  good part of a screen takes tens of milliseconds to draw.

## [0.4.0] - 2026-11-03

### Added

- `print(...)` and `warn(...)` in a page (the entry script, the scripts it requires and the kit's
  library): each is a `call` of the reserved method `pencere.log` with `{ text, level }` (`"info"` or
  `"warn"`), so a page can say a line to its program's log; nothing of the interface changes. The
  arguments are made text as `tostring` does and joined with tabs; a line is cut at 8192 bytes, never
  inside a character, and ends with `… (N more bytes)`; at most 64 lines are out at once, and what
  is printed past that is dropped, with one `warn` line that says how many before the next one; a
  program that answers `not-found` is sent no more. The answers are the prelude's and never reach the
  page's `message`. The base library's `print` is no longer taken away (the prelude's takes the name),
  and the interpreter is rebuilt (`make luau`). See `kit/spec/program.md`.
- **What a page printed in a call that failed is said before the page is closed.** The last 16 of the
  lines that were waiting for the end of the call are said to the program (the line printed just
  before an error is the one a person looks for), and nothing else the call would have asked: a call
  that fails in the script's first run says none, since the page does not start. A message the page
  sent with `pencere.send` before the call failed, which the host had accepted, now reaches the
  program too, as `program.send` says it will.

- `ui.grid` chooses rows with `select = "row"`: the whole row is drawn chosen, up and down and the page
  keys go from row to row, home and end go to the first and the last row, and left and right are left
  to the page. A table of things to act on (processes, containers) chooses a row; `"cell"`, the default,
  stays for a table of values.

- **`pencere:view@0.1.0`**, and the Lua page API `0.1`: the files beside the bundle (specification
  §8.8 to §8.10). The `files` event carries its `source` and each file's handle, name, size, type
  and path (Lua `event.files`, each `{ handle =, name =, size =, type =, path =, kind = }`); new
  events `files-over`, `files-left` and `saving`; a reply's `panel` (Lua `pick = true` or
  `{ multiple = true }`, `save = "name"` or `{ name =, type = }`, one a reply, the last of merged
  replies), passed over in the reply to anything but a press or its release, a key, a pick in a menu
  or a command;
  images named `sha256:` (a file the program attached) and `file:` (one the person gave), which a
  host's `Assets` answers from its own tables, and `Images::forget` for the names the program let go
  of. The interpreter is rebuilt. **Breaking:** the sandbox opens `pencere:view@0.1.0`, not `2.0.0`.
- The interface has `pressing.context`, `editor-command.copy` and `.cut`, `menu-entry.paste` and
  `place.inside` and `.version`; Lua pages write `["right+press"] = "context"`,
  `{ command = "copy" }` / `"cut"`, a menu entry `{ paste = editor }` (the line says "Paste" whatever the page wrote) and read
  `event.place.inside`. The interpreter is rebuilt.
- `@pencere/ui`: `u:editor_menu` and `u:editor_menu_pick`, the menu of an editor (Cut, Copy, Paste, Select
  All, Toggle Line Comment, Select All Occurrences, with the editor's keys, the page's lines around them),
  and `ui.EDITOR_MENU_COMMAND` (Shift F10) to open it at the caret; `u:menu` passes a line's `paste`.
- `@pencere/syntax`: `syntax:close()` ends a syntax for a page that colours the editor another way from
  then on: its timer is cut, `handle`, `work`, `reply` and `asks` do nothing after it, and it returns the
  list for the reply's `editor[id]` that empties the layer it coloured.

### Changed

- **A Paste line of a menu is on only in the menu a right press opened.** In a menu that a key (Shift F10 is a
  command a key did), the main button (the second click of a double click too), a release, a command or
  the pick of another menu asked for, the line stays in its place, so that the page's count of its
  lines and the number of a pick are what they were, and is off: nothing picks it. A key and a plain
  click are not the person's word to read the pasteboard. `u:editor_menu` gives Paste no `keys` and its
  Shift F10 menu has the line greyed (⌘V pastes).
- A command a key did is the person's word for the pasteboard (`Answer::person`) only when the key is
  the system's copy or cut (`Module::event_by_key`): a page that binds a plain key to a command that
  copies, or asks its editor to copy, has not the person's word for it. A command of the host's list
  still is. The page is told the command as before.
- **Breaking:** `Answer` has `person`: whether the event it answers was the person's word for writing
  their pasteboard: a press or its release, a pick in a menu, a command, and of the keys only the
  system's copy and cut (`pencere_view::copy_key`). A reply to any other key, to what the program
  said, to a wake or to a change of the room is not. The host takes it to keep what only the person
  may ask of it (the pasteboard) from the program.
- **A menu is shown by the rule a panel is** (`Panel::follows`): a menu a page asks for in its reply to a
  message of the program, to a wake, to the room to send or to the pointer moving is passed over. A
  program could put a menu with a line that pastes under a person who did not ask for one, and the
  person's click on it read the pasteboard into an editor.
- **Breaking:** the line of a menu that pastes (`paste = editor`, `menu-paste`) has no `keys`: no key
  picks it, and what a page writes there is not read. The interface's `menu-paste` loses `keys`. The
  interpreter is rebuilt (`make luau`).
- The person's paste key, `cmd+v`, may be written back in a `keymap` as `pencere.layout.keymap` lists it
  (`"paste"`): it changes nothing, the editor has it anyway. A page that gives the list back is no
  longer failed; any other key that does `"paste"` still is.
- **Breaking:** the interface's `key-action` has no `paste`: `keymap = { enter = "paste" }` fails the
  page where it is written, as any word that is no command of an editor does. The keymap was a way for
  a page to read the pasteboard, which a page never does: text reaches an editor from it only on the
  person's own paste key and the person's pick of a menu entry the host performs itself. The
  interpreter is rebuilt (`make luau`). `lua` stays `0.1` while the specification is a draft.

- **The kind `lua` is `0.1`, and the interface is `pencere:view@0.1.0`.** `pencere.version` is the
  string `"0.1"` (it was the number `2`). While the specification is a draft the versions of `lua`
  and `web` are `0.x`: a change an existing view can notice moves the minor number (`0.2` after
  `0.1`), an addition does not, and a host opens one version. A program whose version the host does
  not open is not opened, and says so in a sentence that names both sides. The interpreter is
  rebuilt. **Breaking:** the sandbox opens `pencere:view@0.1.0`, and a component built against
  `pencere:view@3.0.0` is refused.

- A flag of an element or a part (`wrap`, `hidden`, `no_shrink`, `absolute`, `overlay`, `clip`, `scroll`,
  `italic`, `underline`, `strike`, `truncate`, `focusable`, `focused`, `checked`, `selected`, `expanded`,
  `disabled`, a part's `bold`) is on when it is called with nothing and otherwise what it is given:
  `false` and `nil` are off. `:italic(false)` used to make a text italic, `:hidden(false)` to hide a
  box and `:selected(nil)` to select a row. `italic(false)`, `underline(false)` and `strike(false)` take
  back what an element would inherit, `hidden(false)`, `no_shrink(false)`, `clip(false)`, `scroll(false)`
  and a part's `bold(false)` only what they said themselves (`:weight(300):bold(false)` is 300), and
  `:hidden()` no longer depends on the order it is said in with `row`, `col` and `grid`.
- **What the program says after the page gave a request up is not told to the page.** A `response`,
  `push` or `progress` for a request the page cancelled, or a subscription that ended, used to reach
  the page's `message`; now one whose `id` is a number the kit gave out and has no request for is
  dropped, and `message` has the numbers the kit did not give (a page that numbers its own
  messages, as `containers.lua` does, takes them from beyond the kit's).
- **`pencere.subscribe(topic, params, on_value, on_error)`.** A subscription the program refuses or
  ends with an error calls `on_error(err)` once, the subscription is over and no push follows;
  without `on_error` it ends without a word. It used to reach `message` as an answer to nothing.
- **`pencere.call`, `pencere.subscribe` and `pencere.cancel` check their arguments:** `method` and
  `topic` are strings, `params` nil or a table, the functions nil or functions, the `id` of `cancel` a
  whole number from 1; a mistake is an error at the line of the script.
- **Words of the Lua page API that said one thing and meant another, or two things, or were written two ways, are one
  now** (`wit` of `pencere:view@0.1.0`, and the interpreter is rebuilt):
  - A menu's entry is a table with a `title` or `"-"`; a `key` of an entry is the page's own field and no
    longer read as keys (write `keys = "ctrl+w"`), any other word is an error where it used to be a line,
    and a menu with no `entries` is an error where it used to be an empty one.
  - The event of a wheel no box took is `wheel`, as `Page::wheel` is, and not `scroll`; `scrolled` is as it was.
  - An editor's keymap word for deleting to the start or the end of the line is `delete_to_line_start` and
    `delete_to_line_end`, the word of the command (`to_line_start` and `to_line_end` are errors); in the
    interface `key-action` has `delete-to-line-start` and `delete-to-line-end`.
  - An editor's option `keys` is `input` (`"editor"` or `"page"`; the interface's `editor-options.input` of
    `editor-input`).
  - A gesture's count is written `press*2` (`press*3`), the way a keyboard types it; `press×2`, `pressx2` and
    the word `"nothing"` are errors (`false` is the press that does nothing).
  - A gutter column's events are `"press"`, `"context"` and `"hover"` (`"menu"` before), and the press that
    opens a menu is told as `kind = "context"` (it was `"press"` with a `button`): the interface's
    `column-events.context` and `gutter-kind.context`.
  - `pencere.layout.word_at(editor, at)` gives `{ from =, to = }`, or nil, and not two numbers.
  - `pencere.keys` reads the modifiers `cmd`, `ctrl`, `alt`, `shift` and `mod` and the keys of the
    specification: `command`, `super`, `meta`, `control`, `option`, `opt`, and the keys `return`, `esc`,
    `pageup`, `pagedown` and `del` are errors (so is a key that is none), and `@pencere/keys` reads no more
    than it. `gestures`, `keymap`, `held` and `hold` read the same modifiers: `held = "command"` is
    `held = "cmd"`, `hold = "control+alt"` is `hold = "ctrl+alt"`.
- **`@pencere/ui`** (a library of the kit's, which a page takes from the interpreter's build):
  - `u:menu` with a `near` that is not laid out opens at `at` where the page gave one, and gives nil (no
    menu) where it did not; it was an error that took the page down. With neither it is still an error.
    Given both, it opens by `near` where that is laid out (it opened at `at` before).
  - The right press of a tab, a row of a list, a cell of a grid or a line of a tree is the action
    `{ kind = "context", … }` and not `kind = "menu"`, so that the request and the pick (`kind = "menu"`,
    `entry = key`) are two words.
  - A `split`'s edge and a `grid`'s column say `resize { …, final }`: `final = false` as it is dragged,
    `true` when it is let go after it moved and at each step of the keys. `resized` is gone, a press that
    does not move the edge says nothing (it said a `resized` with no `width` in a grid), and `width` is
    always there.
  - `ui.component` is no longer handed to a page: the library's components are the ones a page draws.
  - A list and a tree take `key_map` for keys of their own (`keys` before, which a `list` also meant
    for the keys of an item), and the `mark` of a list carries them as `marked`.
- **`@pencere/languages`, `@pencere/keys` and the library's parts.** A description has no `family` (the
  module of readers a language is built with is the module's own). `keys.parse` gives a letter in its
  small form (`"CMD+Shift+K"` is the key `"k"`; `keys.label`, `keys.caps` and `keys.matches` say what
  they said). A script of the page cannot `require("@pencere/languages/sql")` or any other part of a
  module of the library: it is not found, while `require("@pencere/languages")` and the module's own
  parts work as before; the interpreter is rebuilt (`make luau`). The specification says that of an
  object the page API gives only the fields and methods it names are the contract.
- The fields of a timer (`fn`, `waiting` and the others) are no longer there to read or write: a
  timer has `:cancel()` and `:active()`. `pencere.f32` is gone from the page API; the interpreter is
  rebuilt (`make luau`).
- `pencere:view@0.1.0`: an element names the options of its editor by their place in the frame's
  new `editors` list (`node.editor: option<u32>`), as it names its words and its commands, instead
  of carrying room for them. A node is 736 bytes in the interpreter, not 1 728: a page of 8 300
  elements is drawn in 28 MiB of its memory (36 before, 60 with the list grown by doubling), one of
  16 000 in 54.
- **Places of the Lua page API are bytes of the text, counted from 1, and so are lines.** A script
  gives `string.find`'s results to an editor as they are: the places of `layout.editor_text`,
  `line_start`, `line_of`, `word_at`, of the `edit`, `selection`, `hover`, `target` and `gutter`
  events and of an editor's asks (`change`, `select`, `reveal`, `decorate`), and a field's `select`,
  are bytes from 1, a range `[from, to)` (`string.sub(text, from, to - 1)`); the `line` of a
  `gutter` or `hover` event, the `first` and `last` of a `viewport` and the lines of `line_start`
  and `line_of` are from 1. A place inside a character is an error at the script's line (the
  `layout` queries) or an `editor_refused` with `"mid-character"` (an ask). The interface
  (`pencere:view@0.1.0`) says it: `char-range` is `byte-range`, `refusal` has `mid-character`, and
  `editor-text`, `line-of` and `word-at` are `result`s.
  The library follows: `@pencere/syntax` `tokens` and the decorations it makes are bytes of the line
  from 1, `@pencere/fuzzy` `positions` are the bytes the matched characters start at (from 1), and
  `fuzzy.spans` takes them with a `from` and `to` that are a range `[from, to)` of bytes (a place or
  an end inside a character is an error).

- **The prelude's own is out of a script's reach, and what it makes public is frozen.** `pencere.host`
  (the raw functions of the host), `pencere._keymaps`, `pencere._lists`, `pencere._time` and
  `pencere.layout._heard` / `_asked`, and the entry points the bridge calls (`pencere.start`,
  `render`, `settle`, `handle`, `message`, `room`), are no fields of anything a script or a module of
  the library is given (the bridge hands the prelude's parts a table of their own); `pencere.json`, `pencere.layout`,
  `pencere.time`, the classes of elements, spans, paths and timers (and their metatables) and
  `pencere.json.null` are read only once the prelude is made, so a script cannot change what another
  one, or the library, is given. A script that assigns into one of them now fails at its line. The
  interpreter is rebuilt.
- **`pencere.json.decode` and the messages of a page's program are read by the bridge** (C++, in
  `kit/luau/bridge/json.cpp`) and not by the Lua that was run for every message: the same values,
  `null`s, reasons and places for the same texts (`json.has` and `json.is_null` as before, and a
  depth of 127).
  `json.encode` stays in Lua.
- **A call of the page API that is refused names the line of the script that made it**, however many
  helpers of the prelude lie between (`script.lua:12: tip takes the words, not number`), where some of
  the refusals named a line of the prelude (`json.decode(nil)`, the errors of `json.encode`, a long
  list in a box that cannot hold it, the points and places given to `pencere.layout`). `:grid()` and
  `:grid_rows()` refuse what is not a list of tracks when they are called, and not once the tree is
  made. What a function of the page returned and the page API finds wrong (`render`'s result, a
  reply's `wake`), and a style value found wrong once the tree is made, still say their words alone.
- **A terminal gives a page time for a busy machine.** `ModuleLimits::default()` is now a call of
  5 s and a start of 10 s (it was 250 ms and 2 s), and the protocol's floors are
  `ModuleLimits::floor()` (the old values): what an author's page is tested against, since a page
  that stays within them opens on every host. The limit is the wall clock's and the page runs on a
  thread of its own, so 250 ms protected no one's smoothness and ended a page when the machine
  was busy. `Fault::Timeout` is now `Fault::Timeout { limit, within }` (`TimeLimit::Call` or
  `TimeLimit::Start`, and how long it was), and says so: "the page did not come back within 5 s (a
  call: a frame, a settle, an event)". **Breaking** for a host that matches `Fault::Timeout`. A test
  that means the floor (a page held to what every host gives) says `ModuleLimits::floor()`:
  `default()` no longer is it, and a test that built on it is loosened without a compile error.
- **A module that is let go of in a call has the call cut short.** Longer limits would have left a
  page that does not come back running for seconds after its view was gone: dropping a `Module` now
  interrupts the call it is in (`Runner::interrupter`, which a runner with a call to cut gives).

### Removed

- **WebAssembly component pages.** `Module::from_component`, the `compile` time of `ModuleLimits`
  (nothing is compiled for a page any more but the interpreter, once) and the guest SDK
  (`pencere-page`, `kit/guest/sdk`) are gone: a page is a Lua script. The interface `view.wit` is
  now the link between the interpreter and the sandbox and no page is written against it. The
  tests that ran modules built with the SDK (`guests_tests`) run scripts: the limits of time,
  memory and stack, a full mailbox, a flood of messages, and the drawing and the readings of the
  container list.

### Fixed

- A page of many elements no longer runs out of its memory as it is drawn: the interpreter counts a
  frame's elements and takes the list of its nodes once, at that size. Grown by doubling, the list of
  a page past 8 192 elements held the room of three times as many nodes while it moved, and a page
  of a long table (a system monitor on a large screen) was closed for it.
- A list whose cursor follows the pointer (a palette, completions) no longer scrolls to the row the
  pointer comes to: that row is in view already, and scrolling to one its edge cut brought the next
  row under the pointer, chose it and scrolled again, so the list ran away from a resting hand.
- `keys.matches` takes a character that has no case (`?`, `/`, a digit) as its key whether shift
  typed it or not, as the host does a command's keys: on a Turkish keyboard `/` is shift and 7.

- **A pick is told the page with the entry of the menu the person was shown.** A host shows one menu
  at a time, so a script that mapped the pick's `index` to the menu it asked for last could run a line
  of a menu the person never saw. The prelude numbers each menu a reply asks for, keeps the entries of
  the last sixteen and tells the pick with `event.entry`, the table the script wrote for the line; a
  pick of a menu it does not know, one picked from already, or a line that is no entry is not told.
  `menu` in the interface has a `serial` and `menu-pick` is a record of it and the `index`. `@pencere/ui`
  (`u:menu`, `u:editor_menu`) reads the pick from `event.entry`. The interpreter is rebuilt.
- **A page of large pictures no longer loses them as it is scrolled.** `Images` kept a PNG or a JPEG
  at the file's own size, so six screenshots of 2560 by 1600 pixels (98 MB) went past the 64 MiB
  a view holds: the ones nothing had asked for in two seconds were let go, and scrolling back
  left their places empty until the files were decoded again. A PNG or a JPEG is now decoded when
  its pixels are first drawn, shrunk to the size they are drawn at (each pixel the average of the
  ones it covers) and only that is kept: six screenshots shown 1560 pixels wide are 48 MB. The
  size is rounded up to a multiple of 256 pixels of the long side, and never past the file's, so
  that a pane that is dragged larger decodes a file once for each step; for a larger size the
  file is decoded again from the bytes `Assets::read` gives while the nearest held size is what
  there is (the host draws it larger), and for a smaller one the larger is what there is, with
  nothing decoded. A box that had pixels is never empty. `Images::size` (the layout) is still the
  file's size, now read from the header on the first ask, so the pixels of a picture that is not
  drawn are never decoded; a file whose pixels turn out not to decode is refused when they are
  asked for. `Bitmap::id` is new for every size, as for an SVG; the host changes nothing.
- A reply to what the program said (or to its room) is posted whenever it asks the host something:
  its `editor` asks and its `fill` too, which were dropped (a page could not load a file it was sent
  into its editor, nor mark a mistake its program told it of, unless the same reply also moved the
  keyboard).
- The answer to the pointer over an editor (`Event::Pointer`) is the pointer's (`Answer::pointer`),
  as the answer to a move beside it is: the shape a page asks for over its editor is taken, where
  the one it asked for just before (a divider's) stayed over the editor.

### Added

- `Program::terminal_look` and `Program::draws` (none unless the application says), and what a page
  reads of them: `pencere.terminal_look()`, `pencere.draws()`, the event `terminal_look` (the interface's
  `system.terminal-look`, `system.draws`, `event.terminal-look`).
- **`@pencere/terminal`** of the kit's library: `terminal.editor(options, look)`, the options of an
  editor with the look of the person's terminal put in where the page said nothing, a field at a time.

- `caret.motion` crosses the interface (`caret-motion`).

- `caret` (`radius`, `glow`, `blink`, `blink_interval`, `blink_for`, `unfocused`) of an editor's
  options crosses the interface (`editor-caret`, `caret-unfocused`).

- `selection` (`radius`) of an editor's options and `margin` (a group's) and `margin_left`,
  `margin_right` (a widget's) cross the interface (`selection-look`, `widget-group.margin`,
  `widget.margin-left`, `margin-right`).

- `side = "above"` of a zone (`zone.side`) crosses the interface.

- `widget` decorations, `widgets` (groups of them), `hover`'s `over` and `id`, and `target`'s
  `source = "widget"` cross the interface (`mark.widget`, `widget-group`); a widget of more than 8 parts
  or 200 characters is refused.

- **`gestures`, `keymap`, `chord_timeout`, `links`, `events = { "target" }`, and a look's `held`, `over`
  and `cursor` cross the interface** (`gesture-binding`, `key-binding`, `editor-target`,
  `keymap-pending`), `target` and `keymap_pending` events reach a page, `pencere.layout.keymap(editor)`
  says what an editor's keys do, and a table the page writes wrongly (a press of the page's with no
  `"target"` in the events, a chord of five keys, a command that needs more than its name) fails
  where it is written.

- **The pointer's rest, names for ranges and styles cross the interface** (`editor-hover`,
  `editor-events`, `hover-options`, `mark.anchor`, `look.id`, `layout.word-at`, `gutter-column.pad`),
  and the page API has `events = { "hover" }`, `hover = { delay = }`, `{ anchor = "name" }`,
  `pencere.range_of(editor, name)`, `pencere.layout.word_at(editor, at)` and a style's `id`.
- **`@pencere/ui`'s `popover` stands by the caret or a range of an editor** and closes at what its
  `dismiss` lists (`escape`, `away`, `edit`, `caret`, `scroll`, `leave`), waiting `hide_delay` (0.3 s)
  for the pointer to come back before `leave`; `focus = true` scrolls the card with ↑ ↓ ⇞ ⇟.
  `u:handle` tells a component a `wake` it asked for (`spec.wake`), and `u:over(id)` whether the pointer
  is over an element that does not answer it.

- **The gutter's columns, markers, ruler marks and zones, and the event of the pointer in a column,
  across the interface and in Lua.** `gutters = { "numbers", { name =, width =, events =, hover = } }`
  and `marks = { bar =, hover =, ruler = }` in an editor's options, `colors.mark_hover`; decorations
  `{ gutter =, column =, shape =, image =, id =, label =, cursor =, hover =, pressed = }`,
  `{ ruler =, lane = }` and `{ zone =, height = }`; `element:zone(id)`; the event `gutter`. The
  interpreter is built again with them.

- **The kit's library.** A script requires `@pencere/<name>`, a module of Luau the kit writes on the
  page API alone, at the kit's version: the interpreter asks for it under `@pencere/` (no path of a
  bundle has an `@`) and the sandbox gives it from the crate (`library`, `library::MODULES`, the
  directory `library/`), whatever the bundle, without counting it toward what the page's own
  scripts may come to. Its modules require one another and never a script of the bundle; an error
  at a line of one says `@pencere/<name>:<line>`. They are held to `library::LIBRARY_SIZE` (1 MiB)
  together when the crate is built, and a module is mended without a new interpreter.
- `@pencere/languages`, a module of the kit's library: the descriptions of 33 languages and `list`,
  `find`, `detect` (by a file's whole name, its extension and its first line) and `load`, which
  builds a language when a page first asks for it: its `syntax` for `@pencere/syntax` and its
  `config` for `pencere.editor`, its colours in the theme's roles (`styles`, `look`). Each family of
  readers is a module of its own, required only when one of its languages is loaded. SQL is `SQL`,
  `PostgreSQL` and `SQLite`, one reader telling the two databases' forms apart. The example
  `editor-lua` takes its SQL from it.
- `@pencere/fuzzy`, a module of the kit's library: what a person types found in texts and ordered
  as fzf's second algorithm scores it (a path's name before its directories, smart case in many
  scripts, places in characters), a list at once (`filter`) or searched a slice a frame by itself
  (`search`, `run`, `narrow`), the characters found drawn in a look (`spans`).
- `@pencere/keys`, a module of the kit's library: keys written as a Mac writes them (`⇧⌘K`) or
  another platform (`Ctrl+Shift+K`), as key caps, and matched against a key event as a command's are.
  The platform is the page's to say (`set_platform`: `mac`, `windows`, `linux`, `other`) and is the
  host's keyboard (`pencere.keyboard()`) where it says none.
- `@pencere/markdown`, a module of the kit's library: Markdown (CommonMark 0.31.2 with GitHub's
  tables, task lists, strikethrough and bare links) read into a tree of blocks and inlines that say
  their lines, and drawn as elements in the theme's roles (links that answer a press, code coloured
  by `@pencere/languages`). A document kept for a text that changes is read again only from the
  block a change touched, a large one over several frames, and a long one is drawn a view at a time.
- `pencere.merge(first, second, …)`: replies as one, as the kit puts together what a page's parts
  answer (every ask of an editor in order, a frame where either wants one, the earlier wake).
- **A `null` member is told from an absent one.** `pencere.json.has(object, key)` and
  `pencere.json.is_null(object, key)` say whether an object decoded had a key and whether as `null`,
  for the program's messages too, while `if v.key then` reads both alike as before; what is decoded
  is encoded again with its `null`s, and an empty list as a list (it was written as `{}`).
- **The time of day and the host's keyboard.** The interface's `system` (`wall-clock`, `keyboard`)
  is answered by `Program::wall_clock` (by default the system's clock in UTC: the sandbox knows no
  time zone, a host that knows the person's says it) and `Program::keyboard` (by default the system
  it is built for). A script reads them as `pencere.time.wall()` (seconds, offset) and
  `pencere.keyboard()` (`"mac"`, `"windows"`, `"linux"`), and `pencere.keys` reads `mod` as the main
  modifier. A motion's `spin` crosses the interface.
- **An editor's new commands and asks across the interface.** The editor's new commands (`fold-all`,
  `delete-lines`, `select-line`, `duplicate-lines-up`, `join-lines`, `insert-blank-line`,
  `split-line`, `transpose-chars`, `delete-to-line-start`, `delete-to-line-end`), a change's
  `history` and `tag` (the tag counted in what a reply may hand the editors, and told back in
  `edited`), a reveal's `align`, an editor's `matches` and `colors.matches`, and the event
  `editor-ready`; a script says them as `{ command = "join_lines" }`, `{ change =, base =, history =
false, tag = "disk" }`, `{ reveal =, version =, align = "center" }`, `matches = "word"` and `{
type = "editor_ready", editor =, version = }`.
- **Fields, menus and commands as the engine has them now.** A reply's `fill` is a `field-fill` for
  each field (a text, what is selected, or both) and a script's `fill = { [name] = { text =, select
= { from =, to = } or true } }` too (the old `{ [name] = text }` is read as it was); a command's
  keys are a list (`keys: list<shortcut>`, a script's `command(id, title, { "ctrl+page_down",
"ctrl+alt+right" })`), held to what an element's commands are held to; a menu's entry has keys
  (`keys: option<shortcut>`), which a script writes as a command's (`keys = "ctrl+w"`, or `key` as
  before). `pencere.keys` reads `pageup`, `pagedown` and `del` as the engine does, and the key `+`
  (`"cmd++"`).
- **A host that drives a page by hand can wait for it.** `Module::flush` waits, as long as it is
  told to, until the module has done everything posted to it before and put out what came of it —
  the page an event or the program's words made it make again included; `Images::busy` says whether
  a file is still being decoded or drawn. Neither is for a frame, which never waits: they are for a
  test or a picture of the page, which wants the page whole and no guess at how long that takes.
- **Editors.** The interface has `node.editor`, the events `editor-pointer`, `edit`, `selection`,
  `viewport` and `editor-refused`, a reply's `editor` asks, and `layout.editor-version`,
  `editor-length`, `editor-lines`, `editor-text`, `line-start` and `line-of`, which read the copy of
  each editor's text the application posts (`Module::texts`, before the events that tell of its
  version). A reply is held to the text (1 MiB) and the decorations (20 000) it may hand the editors
  (`ModuleLimits::editor_text`, `editor_decorations`, `editor_asks`), a read of a text to 1 MiB. The
  interpreter speaks them as the Lua page API: `pencere.editor`, `pencere.caret_of`, the text of an
  editor through `pencere.layout`, the events and the `editor` of a reply.
- **How an editor looks.** `editor-options` carries `line-height`, `padding`, `scroll-margin`,
  `numbers`, `current-line` (`line-highlight`), `caret` (`editor-caret`, with `caret-height`) and
  `colors` (`editor-colors`), each colour an `editor-tint` (the theme's, off, or a colour); a number
  the page does not say is the editor's default, and every number is held to what an editor takes.
  In Lua they are options of `pencere.editor` of the same names, `caret` and `colors` tables of
  their own, a colour `false` for none; an option an editor has no such name for fails the page
  where it is said.
- **What an editor's search finds.** The interface's `find` has `word`, the editor's commands
  `replace`, `replace-all`, `select-found` and `select-occurrences`, and the event `found` (the
  version searched, how many matches, which of them the main selection is on, from 1, whether there
  may be more). In Lua they are `{ command = "find", …, word = }`, `{ command = "replace", text = }`,
  `{ command = "replace_all", text = }`, `"select_found"`, `"select_occurrences"` and the event
  `found` (`current` nil for none). What a replacement puts in counts toward the text a reply may
  hand the editors.
- **What a page says of its editor's language.** The interface's `editor-options` has `comment` (a
  `comment-tokens`: a line comment and a `block-comment`), `indent` (`indent-rules`: `increase`,
  `decrease`) and `folds` (`editor-folds`: `page`, `indent`), and the command
  `toggle-block-comment`. In Lua they are `comment = "--"` or `{ line =, block = { open, close } }`,
  `indent = { increase =, decrease = }`, `folds = "page" | "indent"` and `"toggle_block_comment"`. A
  rule of the indent that is not a regular expression fails the page, the words naming the option
  (`indent.increase`) and what is wrong with it, and so do more than 64 different ones in the
  editors of one frame; each is compiled when a frame first says it, not again while the frames
  after say it too. For that the crate depends on `regex` (MIT or Apache-2.0), the editor's own, and
  compiles them as the editor does (a test holds the two to the same patterns).
- **What an editor shows of what is not seen.** The interface's `editor-options` has `whitespace`
  (`editor-whitespace`: `none`, `boundary`, `selection`, `trailing`, `all`) and `indent-guides`, and
  its `editor-colors` `whitespace`, `indent-guides` and `active-indent-guide`, each appended. In Lua
  they are `whitespace = "boundary"`, `indent_guides = true` and the colours of the same names.
- **Links.** The interface's `reply` has `link` (appended): an address the page asks the host to
  open in the person's browser. The sandbox hands on only one the host may open, by the rule of a
  web page's `link` (`pencere_wire::link::is_openable`: `http` or `https`, printable ASCII without
  the space, at most 8192 bytes), as `Reply::link`, and drops any other without closing the page; a
  reply to what the program said that asks to open a link is posted like one that fills a field. In
  Lua it is `link = "https://..."` in a reply; a `link` that is not a string is an error of the
  script.
- **Wakes.** The interface's `reply` and `frame` have `wake` (appended): in how many seconds the
  page asks to be woken; its `event` has `wake` (appended), the time it is woken at. A `wake` that
  is not a number of seconds (below 0, not a number, infinite) is not a reply, or not a page. The
  module keeps what a page asks, so that every host does the same: the seconds counted from the
  time it asked at (`Program::now`, else the last frame's and what passed since), the earliest of
  all its replies and frames asked standing, as `Update::wake`, told on every taking until the page
  is woken; `Module::wake(now)` wakes it at a frame at or after that time (`Event::Wake`), once a
  frame at most (one at a time no later than the last wake's, or before the time asked, is passed
  over; of wakes that waited while it was busy the newest is the one), and a page drawn again for
  what it did then is drawn at the wake's time. The `wake` of a reply or a frame the application
  takes is none: the module's to keep. `Frame` has a public `wake` field for it: code that writes a
  `Frame` whole names it (`wake: None`). In Lua a reply's `wake = seconds` asks, and `handle` is told
  `{ type = "wake", now = }`; a `wake` that is not a number of seconds, 0 or more, is an error of
  the script.
- `pencere.time`: timers, named as the program runner's. `pencere.time.after(seconds, fn)` and
  `pencere.time.every(seconds, fn)` return a timer (`:cancel()`, whether it was waiting;
  `:active()`), and `pencere.time.now()` is the time the host last gave the page (a frame's, a
  wake's). The kit asks for the wakes its timers want with the page's replies and frames, runs the
  ones due when the page is woken, in the order of their times and before the page's `handle` hears
  of the wake (only where it asked a `wake` itself), and puts what each returns into the reply. A
  timer set outside a wake counts from the next one, which is asked for at once (never early, for
  the time the page last had may be old); `every` runs once for runs it fell behind on; an error in
  a timer is the page's, with its line; a timer set in `settle`, which has no reply, has the page
  rendered again, and its frame asks. A page that sets none and asks no `wake` is asked and told
  nothing new. What the page's parts return together (its own reply, its timers', a syntax's) is
  held to what a reply may hand the editors: the decorations past that wait for the next reply, in
  their order, and a wake is asked for it at once.

- The interface is `pencere:view@2.0.0`: overlays and anchors, texts of many looks, canvases,
  commands, dragging, roles and states, fills from one colour to another, and the middle button, keys
  that go up, the modifiers alone, commands and dropped files as events (see `pencere-view`). What a
  module says of them is read with the care the rest is: parts of a text, paths of a canvas and
  commands of an element are held to `ModuleLimits::parts` (1024), steps of a path to `values`, and
  every part counts toward the bytes of a frame.
- `draw_figure`: a canvas's paths in pixels (premultiplied RGBA, the box's size), each colour as the
  host resolves it — the one rasteriser every host draws a figure with. The same figure in the same
  colours has the same `Bitmap::id`, and a figure's id is never an image's.
- The interpreter speaks the Lua page API (`pencere.version`): `pencere.rich`, `pencere.span`,
  `pencere.canvas`, `pencere.path`, `pencere.keys`, the element methods `overlay`, `anchor`,
  `bg_gradient`, `max_h`, `role`, `checked`, `selected`, `expanded`, `disabled`, `value`, `command`,
  `focused`, `draggable` and `drop_target`, `layout.drag_source` and `layout.drop_target`, the drag
  of `pencere.Ui`, and the events `key_up`, `mods`, `command` and `files`.
- `box:list(rows, make)`: a long list in a box the host scrolls, only the rows near what is in view
  made, and the frames it needs asked for by the kit (a `scrolled` event near the end of the rows
  made, a layout that gives it a taller window), whatever the page answers; a box that cannot hold
  one is refused by name. `pencere.list_window(id)` says the rows a list made and how tall its
  window is. Under them, `pencere.Built`, which rows of a long list to build as the host scrolls it
  and whether a `scrolled` box is to be built again, and `pencere.Rows.even` and
  `pencere.Rows.from_tops`, as the engine's `Built` and `Rows` (see `pencere-view`).
- `@pencere/syntax`, a module of the kit's library: a language that colours an editor, as
  CodeMirror's `StreamLanguage` does. `Syntax.define(spec)` (`name`, `start`, `token`, `copy`,
  `equal`, `blank`, `styles`) reads a line a token at a time from a stream (`sol`, `eol`, `peek`,
  `next`, `eat`, `eat_while`, `eat_space`, `skip_to_end`, `skip_to`, `backup`, `column`,
  `indentation`, `match` with Lua's patterns, `current`) with a state carried from line to line,
  and a token's name is looked up in its `styles` by each of its names and by what is before a dot.
  `Syntax.new(language, editor, options)` keeps the state at a checkpoint every 32 lines and at
  each line of the window it colours (what it holds grows with a document a checkpoint at a time: a
  document of 60 000 lines whose states are a kibibyte each fits in a page's 64 MiB), reads again
  after an edit only until a kept state is what it was, colours the lines in view and a margin (in characters)
  and takes away the rest, and reads at most `step` bytes a call (20 000), lines in view far on
  coloured from a guess and read to in the frames after, by itself: a timer of its own wakes the
  page a frame at a time while there is more, and hands what it finds to the editor with the wake's
  reply, so that a large document is coloured to its end with no event of the person's (`handle`,
  `reply`, and `work`, `busy`, `asks` for a page that wants them). `handle` works at once for its
  editor's `edit` and `viewport` alone, and a syntax holds at most 10 000 decorations for the page,
  half of what a reply may hand the editors. `language:tokens(text, state, tab_width)` is a line's
  tokens, for a text that is not in an editor, and `language:look(name)` the look of a token's name. A token that reads nothing fails the page with the
  language's name and the line. A page that does not require it has none of it.

### Changed

- **`@pencere/keys` writes the keys that are no characters as words on a Mac too** (`Enter`, `Esc`,
  `Tab`, `Backspace`, `Delete`, `Space`, `Home`, `End`, `PageUp`, `PageDown`; the arrows and ⌘⇧⌥⌃ stay
  signs); the glyphs (`↩ ⎋ ⇥ ⌫ ⌦ ␣ ⇞ ⇟ ↖ ↘`) are `options.symbols = true` or `keys.set_symbols(true)`.

- A component written against `pencere:view@1.0.0` is refused, in words that name both versions.
- The application scrolls a page's boxes, not the page: a style says no offset (`scroll-x` and
  `scroll-y` are gone from the interface), `extent` says how far a box is scrolled, the module asks
  for a box to be scrolled by `layout.scroll-to` (what it asked is in `Update::asks`, for the
  application's `Scrolls`), and is told where its boxes went (`event.scrolled`, a run of which is
  each box where it stands last). The Lua page API has `:scroll()`,
  `pencere.layout.scroll_offset(id)`, `pencere.layout.scroll_to(id, { y =, x =, animate = })` and
  the `scrolled` event, in place of `scroll_y(offset)`, `scroll_x(offset)` and the offsets `Ui` kept.
- A run of wheel turns over one point that waits for the page is one turn by all of them, as a run
  of pointer moves is the last of them: a page slower to make than the wheel turns does not fall
  further behind with every turn.

## [0.3.1] - 2026-10-26

### Fixed

- 0.3.0 never reached crates.io: it was tagged and drafted, and the release workflow then skipped
  its publishing. This is the same code, released.

## [0.3.0] - 2026-10-26

### Added

- The interface says an element's `motion` and `tip` (both on a node), held to sane values (a move
  of at most two seconds; what is not a number is none). The Lua prelude writes them
  (`motion({...})`, `tip(words, keys)`), gives a fade its own time (`fades:to(id, level, seconds)`)
  and curve (`fades:level(id, ease)`, `pencere.ease(t, ease)`).
- `Module::wait_for_frame(size, within)`: waits, at most `within`, for a page made for `size`
  that the host has not taken. For a resized pane, so the page laid out for the old size is not
  drawn for a frame; a page made again for the old size meanwhile does not end the wait.

### Changed

- The interface (`pencere:view@1.0.0`, a draft until a host other than this repository's runs it)
  says what `pencere-view` added: a colour's `mix`, an element's `opacity` (an image's is its
  element's), `italic`, `underline` and `strike`, named fields of three kinds (`field` and `label`
  on a node, `text` and `focus` events with the field, `keyboard.field(id)`, `reply.fill`), a
  press's `count`, a scroll's `dx`, an extent across as well as down, the keys `backspace`,
  `delete` and `function`, and six more shapes of the pointer. `layout.text-field` is gone: a
  field's box is `bounds` of its name. The interpreter (`luau.wasm`) is built from it, and its page
  API has `pencere.mix`, `opacity` on any element, `italic`, `underline`, `strike`, `label`,
  `text_field(id, kind)`, `scroll_x`, and `Ui:scroll_by(laid, at, dx, dy)`.

## [0.2.0] - 2026-10-25

### Added

- The crate itself, and its first release (the pencere crates are released together at one version,
  which began at 0.2.0: there is no 0.1.0 of this one). It is taken from the terminal that wrote it
  first: the sandbox, its limits and watchdog, the thread a module runs on, and the embedded
  interpreter. The interface is `pencere:view@1.0.0` and the Lua global is `pencere`.
- `kit/SPEC.md`: the Lua page API, the colour strings, the recommended formulas of the derived tones and the sandbox floors.
- **A frame says what it says once.** The words of every line of text and the paths of pictures,
  the values of sparklines and the tracks of grids are three lists of the frame, and a menu's
  titles one string; an element (an entry) names the part it means (`slice`: a start and a
  length). A module cannot make the application copy one buffer for every element that
  points at it: the lists are taken in once, as large as the module's memory, and what the
  elements read of them is counted each time against `ModuleLimits::frame_bytes` (4 MiB). A part
  past its list, one that begins or ends inside a character, or a frame past the limit is not a page.
- **`ModuleLimits::compile`.** Compiling a component is held to a time (20 s); a component that takes
  longer is refused, in words, and its compiling ends on its own thread. A component written
  against another version of the interface than this one's is refused with a sentence that names both
  (`this view is written against `pencere:view@0.5.0`; this terminal opens `pencere:view@1.0.0``),
  and not with the runtime's words.
- **Images.** `ImageLimits::work_bytes` (the memory one image may be worked in: what a decoder
  holds, the layers an SVG is drawn on), `sizes` (an SVG is drawn at a few sizes, each its own
  raster, and a size past them is the nearest) and `idle` (how long pixels nothing asks for are
  kept when their room is needed). A drawing that unfolds into more than a hundred thousand parts is
  refused, and its parsed shapes are counted in the pixels of the view. A JPEG is held the way its
  EXIF orientation says, as a web view shows it.
- The package carries what it is built from and nothing of the repository around it: the interface
  it reads is its own copy (`wit/view.wit`, equal to the kit's `kit/wit/view.wit`, which `make check`
  keeps so), and the tests of `src/`, which read files of the repository, are left out.
- **`Program::now`.** An application that keeps a clock it can read from any thread says what it
  reads (the same seconds `render` is given as `now`), and the page that is made again because its
  program said something is made for that time. Without it (the default, `None`) the time is that
  of the last frame and what the system's clock says has passed since: right as long as
  the application's clock goes as the system's does, which a clock that stands still or is driven by
  hand does not. A time that is not a number, or is earlier than the last frame's, is not taken.
- **Images.** `Images` decodes the files of a view's bundle (`Assets`, a path to bytes) for the
  `image` element: PNG, JPEG and SVG, off the thread that draws, once for each path. It gives the
  host the size of an image for the layout (`Images::size`), the pixels to draw (`Images::bitmap`,
  premultiplied RGBA with an `id`; an SVG is drawn at the size it is asked and again for another),
  and one wake for what arrived (`Images::poll`: `relayout`, `redraw`, `diagnostics`). Held to
  `ImageLimits`: 4096 pixels a side, 64 MiB of decoded pixels, 8 MiB a file, 1024 paths. An SVG
  reads nothing it names, draws no text and loads no font. The interface and the Lua page API have
  the element (`pencere.image(src):fit("contain" | "cover"):tint(…):opacity(…)`); the
  interface is `pencere:view@1.0.0`.
- New dependencies, all of them MIT, Apache-2.0, BSD or Zlib: `png` 0.18, `zune-jpeg` 0.5.15 with
  `zune-core`, and `resvg` 0.48.1 with no default features (so no text, no raster images and no
  compressed files) and what it brings: `usvg`, `tiny-skia` and `tiny-skia-path` (BSD-3-Clause),
  `svgtypes`, `kurbo`, `roxmltree`, `simplecss`, `data-url`, `strict-num`, `imagesize`, `rgb`,
  `float-cmp`, `euclid`, `polycool`, `siphasher`, `pico-args`, `bytemuck`, `arrayref`, `flate2`,
  `zlib-rs`, `fdeflate`, `miniz_oxide`, `adler2`, `simd-adler32`, `num-traits`, `autocfg`.
- The interface and the Lua page API carry the new colours: the theme's ANSI palette and selection
  as roles (`"red"`, `"bright-red"`, `"selection"`, and `"border"` for the colour of rules and borders), and values (`"#rrggbb"`, `"#rrggbbaa"`,
  `{ light = "#…", dark = "#…" }`, with an opacity as before: `pencere.alpha(colour, 0.5)`). The
  interface is `pencere:view@1.0.0`.
- `pencere.json` of the Lua page API reads and writes arrays and objects nested up to 127 levels; at 128 it is neither (specification §4.5).
- **`require` in a script.** A script may load the other scripts of its bundle, and nothing else:
  Luau's own require-by-string (`require("./screens/logs")`, `require("../parts/table")`, directories
  with an `init` script, `@self`), relative to the path of the script that asks, over the files the
  bundle's manifest types `text/x-lua`. A path that leaves the bundle's root, an absolute path, an
  alias (there is no configuration file), a file that is not a script and a name the bundle has
  nothing at are errors that name the path, at the line of the `require`. Each script runs once per
  page, in a thread with globals of its own, and a cycle is an error that names the chain. An error
  in a required script (a syntax error too) says that script's own file and line; the entry's says
  its path too (`page.lua:12:`). The bytes of the scripts a page loads, the
  entry's included, are held together to `ModuleLimits::component` (4 MiB); a script that is
  alone over it is not started. For this the interface `pencere:view@1.0.0` has
  `script.path`, `script.has-module` and `script.module` beside `script.source`, `Module::from_script`
  takes a `Script` (the entry, its path in the bundle and the bundle) and `Assets` has
  `media_type`, which says what the manifest typed a file. The interpreter carries Luau's
  `Require` and `Config` libraries (about 190 KB more).
- A helper of the Lua page API that is given the wrong argument (`pencere.text` of a value that is
  not a string or a number, `pencere.spark` of a non-list, `children` of a non-list) raises the
  error at the line of the script that called it, not at a line of the prelude.
