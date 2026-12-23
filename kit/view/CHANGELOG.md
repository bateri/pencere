# Changelog

All notable changes to the `pencere-view` crate are recorded here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/) and the crate follows
[semantic versioning](https://semver.org/).

## [Unreleased]

### Fixed

- **What comes back elsewhere is a new one.** A box that comes back while it goes takes over from the one that went only where it stands where that stood (or follows its `place`); a card that is asked for by another element comes in as one that is new, and the one that went is not drawn beside it.
- **What comes back while it goes is the one element.** A dialog asked for again in its going was drawn twice; it now takes over from how faint and how far off the going one was drawn. What was in a box that goes out of its own ends with the box.
- **What goes out goes as its motion eases it** (`ease`, where it went out by an ease out whatever the page said), and **a box built past the end of the view of a box that scrolls does not come in**: it is not seen to, and a long list built as it scrolls no longer has rows that fade in out of sight.
- **What goes out of an overlay is drawn while it goes.** An element that says how it `exit`s was lost with the box that held it when that went too (a dialog's card and its scrim, with the overlay that held them), and when no box with an id held it. It is held by the box with an id right above it, and by the page where it is in an overlay or no box with an id is above it; what is in a box that goes and is no overlay goes with it, as it did. A box that goes out of its own has what is in it in its going. `Laid::ids_at`, the bars of a box that scrolls and what a screen reader is told (`Laid::accessible`) ignore what is going: the pointer is over what is under a scrim that fades, and nobody is read a dialog that has gone.

### Changed

- **Breaking: `Reply::open` takes the place of `Reply::link`.** It is an `Open`: an address, a file with its line and column, or a folder (`OpenTarget`), and whether an address goes to the person's own browser (`outside`). `Reply::with_link` is gone.
- **Source-breaking for a program that builds or matches these field by field** (`Event`, `FileEntry`, `FileSource` and `Panel` are not `non_exhaustive`): `FileEntry` has `handle`, `mark` and `token`, `Event::Files` has `moving`, and `Event::Delivering` has `drag` and `pane`. Add the fields or `..`.

### Added

- **`Event::CopySelection`, `Reply::clear_selection`, `Laid::selection`, `selection_ends` and `misspoken_rows`**: what the drive and a module say to each other of a selection whose rows are not all on the page (`Reply` has a new field; add it or `..`).
- **Selecting a page's words**: `Element::selectable` and `copy_between` say which boxes' words the person can select, `Selection`, `region_at`, `Letters` and `Laid::highlight` work out and draw what is selected (`Meta` has new fields; add them or `..`).
- **`Motion::set`** (a number the page says): a box whose set is another than at the last frame (a list that goes into another folder) has what is inside it placed at once, nothing coming in, going out, sliding or following a colour, and what was going from it is not drawn; a change inside one set moves as it does.
- **`Element::truncate_fade_by(points)` and `Style::fade`**: a line of text that thins out where it does not fit is whole `points` in from the end of its box, in place of two of its letters' widths.
- **A folder the person gave may have a `handle`** (`FileEntry::handle`, the page's `files` entry): the program lists the folder by it and opens the files in it (specification §8.14). A page that is given none does not offer the folder to its program.
- **`Carry::lends`, `Event::Lending`, `FileSource::Pane`, `FileEntry::{mark, token}`, `Event::Files::moving`, `Event::Delivering::{drag, pane}`, `Reply::copy_files`, `CopyFiles` and `Panel::Paste`**: a pane of the application asks where a carried file is, the page is given the files of another pane (with a path and a mark where they were lent), says the files it copies and asks for a paste.
- **`CarryFile::folder` and `Event::Delivering::entry`**: an element says a folder it carries, and a page is told the entry the drag carried at the number asked for.
- **`Press` and `Shortcut::matches`**: a key pressed is two characters, what it typed and what it types alone (`base`), and one rule reads every shortcut: ⌘ and ⌃ are held as the keys say, keys that name neither shift nor alt are what the key typed, keys that name them are what it types alone. A press with neither ⌘ nor ⌃ is text, and what ⌥ typed is its character (`[` for ⌥8 on a Turkish keyboard); with either held it is a command and ⌥ is a modifier.
- **`Carry::files`, `CarryFile` and `Event::Delivering`**: the files an element says it carries for an application that takes files, and the ask of that application for one.
- **`Key::Dead(char)`** is the key of a press that types no character with the modifiers held (⌥E on a US keyboard, ⇧3 on a Turkish one): no shortcut reads it, and an editor or a field is told it as text, to make an accent of with the next key. `pencere test` fails for a key a page binds that is a dead key on a layout (`alt+e` on a US keyboard).
- **`Inspected::opacity`** says how much of an element shows: its own opacity times those of the boxes that hold it.
- **`Shortcut::words`** writes a shortcut as a page writes it (`"cmd+shift+k"`), and **`Laid::every_command`** lists every command of a page, enabled or not, with its keys.

### Changed

- **`Input::Key` and `Input::KeyUp` have `base`**, and `Laid::command_for` and the host calls that look a key up take a `Press`. A host that cannot tell which key a character came from leaves it `None`.

## [0.5.0] - 2026-12-08

### Changed

- **Rich text with mixed faces sits on one baseline**, as inline text does in a style sheet, and a line is as tall as its tallest part needs.
- **An editor is cut at its own rounded corners**: its text, its gutter and the line of its caret.
- **A host's text field uses its element's font** (face, size and weight, inherited as with a style sheet's `font: inherit`). `Field` has a `font`, `field_font` is gone and `field_line_height` takes a font: a host measures the line of each font its fields use.
- **Scroll bars sit inside the border**, in the padding box, as in a style sheet.
- **Every `Measure` reports an `ascent`** (`Metrics::ascent`): where the baseline sits in a line, so that rows can line up on it.
- **A browser sits in its element's content box and an editor in its padding box**, as in a style sheet. `EditorSlot` and `BrowserSlot` carry `padding_box` and `content`; `EditorRoom` has an `inset`.
- **New fields for code that builds these types in full**: `Clip::fade`, `EditorOptions::fade`, `Zone::rows`, `Extent::row`, `EditorMetrics::row`, `Meta::scroll_link`, `Meta::scrollbar_width`, `Meta::scroll_fade`. `Style::truncate` is now a `Truncate` (`No`, `Ellipsis`, `Fade`) and `Items` has a `Baseline` arm.
- **A border takes room in a box, as the padding does** (a style sheet's `border-box`, which every element now is): the `w` and the `h` a page gives are the box's, border included, and what the box holds (its children, words, picture, sparkline or canvas) stands inside the border and the padding. A box is never smaller than its border and padding, one with no width is as wide as what it holds with them added, a box that is `absolute` stands against its parent's padding box, and a box that scrolls goes to the end of its padding inside its border. A border no longer lies under what is in the box: the ground of a child does not cover it. A page written for the border that took no room is as it was but for that (a box that is to be as large as it was has a point less of padding for each point of border). It changes how a page is laid out and drawn, not what its code means, so the kit's `lua` version stays `0.1` before `1.0`; a page asks `pencere.has("layout.border_box")` where it depends on it. `Laid::spills` measures from the box less its border too, and the text field's boxes (`Field`) are the element's own, from Taffy's.
- **`Field` has a `padding_box` and a `text` field**: the room less its border, where a field of lines cuts its text and scrolls it, and where the text stands, the padding box less its element's padding (`rect` stays the whole room, the pointer's). A `Field { .. }` written out in full needs both.
- **`Meta` has a `field_rows` field.** A `Meta { .. }` written out in full needs `field_rows: None`.
- **`BrowserError` has a `certificate` field and `BrowserAsk` three more variants.** A `BrowserError { .. }`
  written out in full needs `certificate: None`, and a `match` on every `BrowserAsk` needs the arms for
  `ClearCache`, `ClearSiteData` and `Proceed` (or a catch-all).
- **`Reply` has `haptic`, `sound` and `diagnostics` fields.** A `Reply { .. }` written out in full needs `haptic: None`, `sound: Vec::new()` and `diagnostics: Vec::new()`.
- **What a box that clips cuts is a `Clip`: a rectangle and, where the box is rounded, its corners.** The `clip` of a `Node` and of every `Paint` is a `Clip` (`Clip::new(rect)` is the rectangle it was; `clip.rect` reads it), with a `Round` (a rectangle and four radii) where the corners are round. A box that says `clip()` or `scroll()` cuts at its padding box, with the radius of its corners less the width of its border (never below nothing), so what is inside never shows past the border's inner edge. A square box that clips keeps the corners of the rounded one around it, and where two rounded boxes clip the inner has its corners and the outer cuts as a rectangle. A box scrolled without a new layout keeps the corners of its cut, and `Laid::hit` does not answer in a corner that is cut. A host that cuts at `clip.rect` only is as it was, but for the padding box.

### Added

- **An element can have a description without a tip** (`Element::description`), read by a screen reader as `aria-description` is.
- **A long list can be as wide as its widest row** (`List::content_width(ContentWidth::Widest)`), and keeps that width as rows come and go.
- **`Measure::field_baseline`** tells where a host's text field draws its words, so that a label and its field line up; `field_baseline_in` estimates it when the host does not say.
- **`Element::outline(width, color, offset)`**: a focus ring that takes no room, drawn over the box and what is in it and cut by the boxes around it. It is a quad with a border and no fill, so a host has nothing new to draw.
- **`Element::items_baseline()`** lines up a row's children on the baseline of their first line of words.
- **Clips can have a soft edge** (`Clip::fade`): what is drawn fades out towards an edge instead of stopping at it. Editors use it for long lines, and `Element::truncate_fade` for text.
- **`Element::scroll_link(name, axis)`**: boxes with the same name scroll together in the same frame, each stopping at its own end.
- **`Element::scrollbar_width(ScrollbarWidth::None)`**: a box that scrolls with no bar, whatever the system says of bars.
- **`Element::scroll_fade(points)`**: what a box that scrolls holds thins out at each edge that has more past it (`FadeEdge::continues` says which).
- **`Zone::rows`** sizes a zone in editor rows (`Measure::zone_heights` tells the layout how tall those gaps are).
- **`Extent::row`** and **`EditorMetrics::row`** report how tall an editor's row is.
- **`break_rows`**: the rows a text is broken into in a width, as a field of lines breaks it (at its words, every space kept where it was typed), which a host that draws such a field breaks its text with.
- **`Element::field_rows`**: a field of lines is as tall as that many lines of the host's field (1 to 100) and its padding and border, in the place of its height. The host says its line with **`Measure::field_line`**; where it says nothing the engine measures one in the field's font (`field_line_height`).
- **`ZOOM_TEXT`**, the kit's text size (12.5 points), which `pencere-drive` had.
- **`Element::m`, `mx`, `my` and `h_pct`**: the margin of every side and of each axis at once, as `p`, `px` and `py` are of the padding, and a share of the parent's height, as `w_pct` is of its width.
- **`pencere_view::sound::{Sound, Source, Play, Ask, Voices}` and `Reply::sound`**: what a page asks of the sounds of its view (a sound of the kit's by its name, a file of the page's, as loud and as fast as it says, or the end of every sound) and the samples a host is given to play. `Sound` moved here from `pencere-sandbox` so that a reply can carry it (`pencere_sandbox::sounds::Sound` is the same type). `Voices` keeps the rule that a view plays eight sounds at once and the ninth silences the one that has played longest.
- **`pencere_view::sound::NAMES`**: the names of the twenty sounds of the kit's palette (`tap`, `select`, `toggle_on`, `toggle_off`, `type`, `open`, `close`, `snap`, `copy`, `delete`, `success`, `warning`, `error`, `send`, `receive`, `notify`, `attention`, `start`, `complete`, `celebrate`) and `is_name`.
- **`pencere_view::haptic`**: a vibration of the trackpad as a pattern of events (`Event`, `Pattern`: a tap or a held event with a strength, a share of the strongest the device gives, and a sharpness from 0 to 1, at most 256 events and 60 seconds; `Pattern::with_peak` puts its strongest moment at a strength and keeps its shape), the thirteen ready patterns by name (`NAMES`, `preset`) and `Haptic`, the ask a page makes. `Reply::haptic` carries it and `Reply::diagnostics` the sentences for the page's author that a reply earns (a name the kit has no pattern for).
- **A laid-out page lists its elements, named or not** (`Laid::inspect(&page)`): each one's place in
  the tree the page wrote (`Inspected::path`), its box, clip, padding, border and scrolling, whether it
  is hidden, a layer or going out, and the part of its style that placed it (`Placing`: margin, flex,
  grid, sizes). `Laid::inspect_at(point)` finds the topmost element under a point (`ids_at` finds only
  named ones), and `Laid::elements` counts them. `Display`, `Direction`, `Items`, `Justify`, `Length`
  and `Overflow` are now exported, as `Placing` is made of them.
- **`Event::LinkDropped { at, url }`**: the person dropped an address on the page, from another application or from the terminal.
- **A browser can empty its cache, a site's data, and go on past a certificate**: `BrowserAsk::ClearCache`,
  `ClearSiteData` and `Proceed`, and `BrowserError::certificate` (why the browser did not trust the site's
  certificate, when that failed the load).
- **The vocabulary of what a screen reader is told**: the roles `dialog`, `alertdialog`, `group`, `list`,
  `listitem`, `listbox`, `option` (`ListOption`), `table`, `row`, `cell`, `columnheader`, `tree`, `treeitem`,
  `tablist`, `status` and `alert` after the first thirteen; the states `State::mixed`, `level`, `setsize`,
  `posinset`, `rowcount`, `colcount`, `rowindex`, `colindex` and `sort` (`Sort`); `Element::mixed`, `level`,
  `position`, `table_size`, `cell_at`, `sorted` and `role_description`; and `Accessible::detail`
  (`Detail`: what the tip says more than the name, its keys, the page's name for the kind, and the
  `Action`s, the commands defined on an element but the outermost).
- **`Event::CommandOn` and `Event::Reveal`**: a command done on an element, and something to be shown.
- **A layer shuts the page behind it out of what is read** (`Element::layer`, `Laid::accessible_behind`):
  the root of a layer drawn over the page says whether it is modal; with a modal one in front, what is
  outside it (and outside a layer that is not modal and is drawn after it) is not in `Laid::accessible`,
  and `accessible_behind` says how many items that was. What a modal opens from inside it (a menu, a
  popover, a tip) is in it, by where it was written.
- **`AccessibleRole::None`**: an element that answers the pointer or holds words and is no control to a
  person who reads by ear (a scrim, a card that takes the click) is not read; what is inside it is.
- **`Accessible::parent`**: an element that has a role and holds controls is a group, and what is
  inside it is its children.
- **`Element::fallback_name`**: the name an element is read by where it has none of its own (a row of
  controls: "Row 3"); it never replaces a name.
- **`Laid::reached_where_shown`**: whether a press where an element shows (or a link in a text of many looks, where it stands in its text) reaches it, or something that answers the pointer lies over it.
- **`Laid::ids_behind`**: the names of the elements a modal layer in front shuts out of `accessible`, for a reader that lists a page's fields, editors and boxes that scroll apart from its items.
- **`Accessible::pressable`**: whether an element answers the pointer, whatever its role says it is (a
  text that is pressed is a control read as words; the reading's audit finds it).
- **`Laid::scroll_areas`**: the boxes that scroll and have a name, each with how far it is scrolled and
  the part of it that shows.
- **A browser the host keeps** (`Element::browser`, `BrowserOptions`, `BrowserAsk`, `BrowserState`,
  `Laid::browsers`, `Paint::Browser`): the room of a browser the host draws, as an editor's room is.
  The page asks it to go, back, forward, reload (with or without its cache), stop, find text, zoom
  and open the host's tools, and is told its address, title, status, errors, what a search finds and
  its zoom (`Event::Browser`, `BrowserRefused`, `BrowserWindow`, which says whether the person asked
  for it behind the page). A browser goes only to `http`, `https`, `about:blank` and `data:`
  addresses (`go_refusal`), and an ask the kit does not know is refused (`BrowserRefusal::Ask`) and
  does not fail the page; so is a pattern to find that is not a search's, longer than
  `PATTERN_BYTES` or with a control character (`find_refusal`, `BrowserRefusal::Pattern`). A key the
  browser has no use for is the page's. Its accessible role is `browser`, and a second room of the
  same name draws no browser.
- **A path can glow, be painted with a gradient, mix with what is under it, have a dashed line and be
  moved**: `Path::shadow(dx, dy, blur, colour)` (a shadow of the path, a glow with no offset),
  `Brush` (a colour, `Brush::linear` or `Brush::radial` with `Stop`s) for `Path::fill_brush` and
  `Path::stroke_brush`, `Path::blend(Blend)` (`Normal`, `Add`, `Screen`, `Multiply`),
  `Path::dash(lengths, offset)`, `Path::cap(Cap)` and `Path::join(Join)` for the line, and
  `Path::transform(Matrix)` (`Matrix::from_parts` scales, turns and moves in one fixed order).
  `Brush::color` is the colour of a brush that is one.
- **Sharp dots and pixel art** (`path().crisp(true)`): a path can be drawn with no smoothing, so
  dots and bars stay whole pixels and meet without a seam at any text size.
- **An element can say what it carries out of the view** (`Element::carry(Carry)`, with
  `Carry::text`, `Carry::path` and `Carry::url`): `Laid::carry_at(point)` gives the
  topmost element with a name that carries (`Carrying { id, carry, rect, draggable }`; one above it that
  answers the pointer (a text field and an editor too), is hidden or is disabled hides it), `Event::Carried { id, done }` is the end of the
  system's drag, and `Ui::carried()` lets go of what the pointer held. `DRAG_START` (the distance
  that starts a drag, 4 points) is exported. `Reply::text_size` is how many points larger than the host's
  text the view is to be drawn.
- **A box that scrolls can be zoomed** (`Element::zoom(Zoom)`, `Zoom { min, max, smart, wheel }`):
  `Scrolls::magnify`, `smart_magnify` and `zoom_wheel` zoom it about the point under the fingers, a
  scale stays within the range and is pulled past it where the host is elastic, `ScrollTo` has
  `zoom` and `at` (a page asks for a scale), `Scrolls::advance_zoom` and `zooming` say what a frame
  owes the zoom, and `Scrolls::zoom_of` reads it. What the box holds is laid out at the scale
  (`Style::zoomed`, put in by `apply`), so a word is in a larger face and a picture is asked larger.
  `Extent` has `zoom`. **Breaking:** `Event::Scrolled` carries `Vec<Scrolled>` (`id`, `offset`,
  `zoom`; `Scrolled::at` for one that does not zoom) and not `Vec<(Id, Point)>`; `ScrollTo` has two
  fields more, `Extent` one, and `Scrolls::apply` takes `&mut self`. The gap and the fixed tracks of
  the box are what it holds too (they are laid out at the scale), a range that comes or moves holds the
  scale (the page is told), and a box that stops saying a zoom is at its size again.
- **`Input` carries what a trackpad's fingers and a mouse's side buttons do**: `Magnify`,
  `SmartMagnify`, `Rotate`, `Swipe`, `Pressure` and `Extra` (a button beyond the third, never a
  `Press`), with `GesturePhase` for the part of a pinch or a rotation. `Scroll` has `phase`,
  `precise` and `mods`, `Move` and `Release` have `mods`. **Breaking:** `Input::Move` is `Move { at,
mods }` and `Input::Release` has `mods`, so a host or a page that builds or matches them names
  the field.
- **`Drawing::Cells` and `Drawing::CoarseImages`**: what a host may say (`Program::draws`) about how its
  page is drawn, in character cells and in pictures too coarse to read a small one by. `pencere.draws()`
  has them as `cells` and `coarse_images`. The engine lays a page out in pixels whatever a host says.
- **`Laid::spills` and `Spill`**: the boxes of a page laid out that stand past the inside of the
  box they are in (that box less its padding) by more than half a pixel: each with its box, that
  inside, how far it stands past it on each side, the names of the two and the first words in each.
  What a box that scrolls holds, what is laid over a box (`absolute`, an overlay), what is hidden or
  has no size and what stands in an editor's room are not looked at. None on a page whose sizes come
  out as they were written: what a test of a page looks at for every size of its window.
- **`Picture::shown`**: what of the whole image is inside the picture's clip, as shares of it like
  `crop`. A host that rasterises a large SVG or page draws that part and not all of it
  (`pencere-sandbox`'s `Images::picture`).
- **Springs that bounce, and more that can move.** `Motion::bounce` lets a spring swing past its target and settle, and a spring keeps its speed when its target changes on the way. A motion can now also follow corner radius, border, shadow, padding and text size.
- **Turned, scaled and looping pictures.** `Element::turned` and `Element::scaled` turn and scale a picture or a canvas about its middle; `Motion::cycle` repeats a move for as long as the element is on the page, such as a pulse or a spinner.
- **Boxes that open to their content.** `Motion::auto_size` moves a box to the size its content needs, for an answer that opens and closes.

### Changed

- **A row holds its cells.** A `cell` in a `row` is read apart, in the row, as a control is, so that a screen
  reader goes from cell to cell; its words stay in the row's name.
- **Fewer layouts while something moves.** A move that only paints, such as a colour, an opacity or a spin, no longer lays the page out at every frame.
- **A labelled `dialog`, `alertdialog`, `group`, `list`, `listbox`, `table`, `tree` or `tablist` is a group with no
  control in it too**: its name is the label and what is written in it is read under it (not what the label says
  already), as on the web; before, the words in it were dropped. The roles of an item (`row`, `cell`,
  `columnheader`, `tab`, `option`, `listitem`, `treeitem`, `status`, `alert`) with no control in them are read as
  before, by their label or else by what is in them. A heading that repeats the label (a dialog's title) is read
  after the dialog, as on the web, and the audit does not count it as said twice.
- **`role("none")` yields to a label**: an element with `none` that also has a label is read by it, as with no role
  at all (a button where it answers the pointer, with the tip and commands it has); `none` is for the element
  that has nothing to say (a scrim that answers the pointer), and is not read, nor are its commands listed.
- **Breaking for hosts: new fields and variants.** `State`, `Accessible` and `Meta` have new public fields
  (`State::mixed`, `level`, `setsize`, `posinset`, `rowcount`, `colcount`, `rowindex`, `colindex`, `sort`;
  `Accessible::parent`, `detail`, `pressable`; `Meta::layer`, `fallback`, `role_description`, `commands`),
  `AccessibleRole` and `Event` have new variants (`Event::CommandOn`, `Event::Reveal`), and none is
  `#[non_exhaustive]`: a host that builds these types, or matches them without a `_` arm, is written again.
  A host that decides what presses by the role of an element (`button`, `menu_item`, `tab`) must decide it
  by `Accessible::pressable`: the library's rows are `option`, `treeitem` and `row` now and answer the
  pointer all the same.
- **Breaking: a path is painted with a `Brush`.** `Path::fill` is an `Option<Brush>` and `Stroke` has
  a `brush` where it had a `color`, with `dash`, `dash_offset`, `cap` and `join`, and is no longer
  `Copy`. `Path::fill(colour)` and `Path::stroke(width, colour)` are called as they were. A path
  that is turned for a spin keeps its points and its `transform` turns instead.
- **Breaking:** `Picture` has `shown`, so a host that builds one with a struct literal names it
  (`crop` where it knows no better: `(0, 0, 1, 1)` is all of the image).
- **Breaking: an element that is no editor holds no room for an editor's options**
  (`wire::Meta::editor` is `Option<Box<EditorOptions>>`; `Element::editor` takes the options as
  before). The options are 928 bytes and were held in every element, of 1728: an element is now
  808 bytes, and a box of a page laid out 704 where it was 1608. A page of thousands of elements
  that is built every second asked for that room again each time.
- **A picture all outside its clip is not in the draw list** (a page of a long document scrolled
  out of the box it is in): what a host asks the pixels of is what it shows, and a picture it does
  not show no longer holds room of the pixels a view may have. Its box's fill is drawn as before.

### Fixed

- **A page comes to rest when a box leaves it mid-scroll.**
- **A press where a gone box's scroll bar was reaches what is there now.**
- **A text that wraps draws as many lines as its box is tall for.** A line up to a pixel wider than
  its box was drawn whole, in a box made a line taller; it now breaks there, in the box it already had.
- **A long list is built for the window it has, not for the page's.** `Built` keeps how tall the
  window was that its rows were built for, and `stale` is true where the window is less than three
  quarters of that. A list is first built before its box is laid out, for a window as tall as the
  page; a list that was laid out in half of the page went on making the rows of five pages at
  every build until it grew or shrank by a row. It is built again once, when it is laid out, for
  its own window.
- **A layout asks for the room of its boxes once.** The tree and the list of boxes are made as long
  as the page has elements, where they grew to that by doubling at every layout: a page of some
  thousand elements that is built every second asked for and let go of twice its size in large
  blocks each time, which a system's allocator holds on to.
- **A control with an icon alone is said by its tip.** `Laid::accessible` gave a button, a link, a
  checkbox, a switch, a radio, a tab or a menu item with no label (or an empty one) and no words inside it
  an empty name; it takes the words of its `tip` now (never its keys). A label or words inside still come
  first.
- **A dialog over a scrim is read.** `Laid::accessible` said an element that answers the pointer, or
  says what it is, as one name with all it holds, so a scrim that answers the pointer swallowed the
  dialog laid inside it (one button named by its title, no OK, no Cancel, no field), and a row swallowed the
  checkbox in it. An element that holds a control (an element that answers the pointer or has a
  role, a field, an editor, a browser, a link) has its controls read each apart after it. With a label
  it is said by that alone and the words inside it that are in none of its controls are read apart
  in their place, as words; with none it is said by those words, else by its tip, and is not read
  where it has none of these. An element with no control in it is said as before.
- **A button that holds a heading, a picture or a progress is read, and so is a row with nothing but
  controls in it.** A heading, a picture or a progress inside an element that answers the pointer was
  taken for a control, so that a button with only such things in it lost its name and was not read at
  all (`div().press(..).child(text("Settings").role(Heading(2)))` was a button "Settings" before the fix
  above). A pressed heading or picture is a control all the same. Only what a person works on (a button, a link, a checkbox, a switch, a radio, a tab, a menu
  item, a slider, a field, an editor, a browser) is read apart now. And a box that holds controls and has
  no words of its own was dropped even when it said what it is or was chosen (a row of a grid whose cells
  are all controls, with its `selected`); only a box with no role and no state (a scrim) is.
- **A label's words are not said twice.** An element with a label that holds a control (a tab with a close
  button, a head with an edge) read the words inside it apart after the label that says them (`tab
"Files"` and `text "Files"`). A text inside that is the label's words, or one part of the label set off
  by a comma, a colon or a semicolon, but not between digits ("name" of "name, sorted ascending"; "1,024" and "10:30" are whole), whatever the case, spacing and
  marks between words, is left out: whole words only, so "Set" is not said by "Settings" nor "api" by
  "Add rate limiting to the public API". The words the label does not say are read as before.
- **An overlay inside an element that holds controls is read in its place, and a label does not silence it.** Its words were taken for the
  element's own name; they are read apart now, as those of a zone are.

### Added

- `Element::page(n)`, `Image::page` and `Picture::page`: which page of the file an image shows, from
  1 (`1` where it is not said), for a file that has pages (a PDF). The Lua page API has it as
  `pencere.image(src):page(n)`.

### Changed

- **`Measure::image(src, page)` takes the page of the file**, as `Images::size` of the sandbox
  does: a page a file does not have is `None`.

## [0.4.1] - 2026-11-05

Released with the other crates; no change of its own.

## [0.4.0] - 2026-11-03

The engine of version `0.1` of the kit (`pencere:view@0.1.0`, `lua` `0.1`).

### Added

- `Menu::pastes_for(event)` and `Menu::for_event(event)`: whether a Paste line of a menu asked for in the
  reply to `event` is on (only a press of the right button, in an editor, a gutter or elsewhere), and the
  menu with its Paste lines off, in their places, where it is not.
- **Files beside the bundle** (specification §8.8 to §8.10): `Event::Files` says how the person gave
  them (`FileSource`: a drop, a paste, a pick in the Open panel) and each file's `FileEntry` (the
  handle, the name, the size, the media type, the path where the host knows the program reads the
  same files); `Event::FilesOver` and `Event::FilesLeft` while files are dragged over the page;
  `Event::Saving` for the place the person chose in the Save panel; `Reply::panel` (`Panel::Pick`,
  `Panel::Save`), shown only for a reply to what the person did (`Panel::follows`). **Breaking:**
  `Event::Files` has `source` and `entries`.
- **A press that opens a menu** (`Pressing::Context`, `gestures = { ["right+press"] = "context" }`):
  outside every selection one caret is put there, inside one the selections stay; the press is told
  the page as any, and `Place` has `inside` (the place was in a selection or at a caret before the
  press moved the caret) and `version`.
- **Breaking:** `Place` has `inside` and `version`, and `MenuEntry` has `Paste` (a match that names
  every entry, a struct literal of `Place`, must say them).
- **Breaking:** the page's key action that deletes to the start or the end of the line is
  `KeyAction::DeleteToLineStart` and `DeleteToLineEnd` (they were `ToLineStart` and `ToLineEnd`), as the
  commands are; `ColumnEvents::menu` is `ColumnEvents::context`, and `GutterKind` has `Context`, the
  press that opens a menu.
- `EditCommand::Copy` and `EditCommand::Cut`, as the editor's keys do them. There is no command that
  pastes: a page cannot read the pasteboard. `MenuEntry::Paste { title, enabled, editor }` is a
  line the host performs itself when it is picked; it has no keys, so that no key picks it.
- `copy_key(key, mods)`: whether a key is the system's own copy or cut (⌘C, ⌘X and no other
  modifier). A host that keeps programs from its pasteboard writes what a key copies only then;
  `Panel::follows` is the rule for a menu as well as a panel.

### Fixed

- A shortcut of a character that has no case (`?`, `/`, a digit) is done whether shift typed it or
  not: `?` is shift and `/` on a US keyboard and `/` is shift and 7 on a Turkish one, and a command
  bound to either was never done. Keys that name shift still want it, and a letter still tells its
  case. `Field::covered` says that something the page draws after a field lies over it (a popover,
  a dialog), so that a host, which draws its fields above the page, can leave it unshown.

- **A pick is of the menu the host showed.** A host shows one menu at a time and does not show one
  asked for while another is up, so the page's latest menu is not always the one the person picked
  from. `Menu` has a `serial` (the page's number for it) and `Event::MenuPick` is
  `MenuPick { serial, index }`: the host hands back the number of the menu it showed. **Breaking:**
  a `Menu` literal says its `serial`, and a match on `Event::MenuPick(index)` names both fields.
- An inline widget keeps room outside its box, between it and the characters beside it
  (`WidgetGroup::margin`, 3 points; `Widget::margin_left`/`margin_right` say another): the box of a
  hint stood against the character after it.

- A gap kept open for the page (`Mark::Zone`) is as tall as its `height`, not as tall as the whole
  rows that hold it: the text after it follows at once, with no band under what stands in it.

- A box's bars answer the pointer only where nothing is drawn over them: under a dialog or a popup
  (an overlay, or anything after the box in the paint order) a bar was lit by the pointer and took
  its press, which was the dialog's.

### Added

- **What a host says of its terminal**: `TerminalLook` (`TerminalCaret`, `TerminalSelection`: each field
  an `Option`, in the words and units of the editor's options), `TerminalLook::fill` (the look put in
  an editor's options where the page said nothing, a field at a time), `Drawing` (`Shadow`) and
  `Event::TerminalLook`.

- **A caret that glides**: `Caret::motion` (`CaretMotion`: `Snap`, `Ease(seconds)`, `Spring(stiffness)`;
  `limits::CARET_EASE`, `CARET_SPRING`). The default is `Snap`, as a caret was.

- **How a caret looks and blinks**: `Caret::radius`, `glow` (`limits::CARET_GLOW`), `blink`,
  `blink_interval` (`limits::BLINK_INTERVAL`), `blink_for` (`limits::BLINK_FOR`) and `unfocused`
  (`CaretUnfocused`: `Hidden`, `Hollow`, `Solid`). The defaults are what a caret was: a square bar
  that blinks every half second for 15 seconds after it moved and is not drawn away from the keyboard.

- **Round selections**: `EditorOptions::selection` (`SelectionLook::radius`, a fraction of a row's
  height, `limits::ROUNDING`) and `pencere_view::bands` (`Band`, `Part`, `rounded`): the shape of a
  selection over lines, one rule for an editor and a terminal's grid (the corners that are open are
  rounded, the turns inward are filled by a square cut by a quarter of a circle, edges less than
  `LEVEL` apart are one).

- `Zone::side` (`ZoneSide::Above`): a gap before its line, for a code lens.

- **Widgets**: `Mark::Widget(Widget)` (parts, `WidgetSide`, group, `id`, `label`, `cursor`, `anchor`,
  `pad_left`/`pad_right`), `EditorOptions::widgets` (`WidgetGroup`, `WidgetShow`), `limits::WIDGET_*`,
  `HoverEvent::over` and `id` (`HoverOver`), `TargetSource::Widget`.

- **Looks drawn by the modifiers held and the pointer's place, presses that are the page's, the editor's
  keys as the page changed them.** `Look::held`, `over`, `cursor` (`Look::shows`), `EditorEvents::target`,
  `LinkOptions` (`links.delay`), `EditorOptions::gestures` (`Gesture`, `Pressing`), `keymap`
  (`Keybinding`, `KeyAction`) and `chord_timeout`, `Event::Target(TargetEvent)` and
  `Event::KeymapPending`.

- **The pointer's rest, the names of ranges and of styles.** `EditorOptions::events` (`hover`) and
  `hover` (`delay`, 0.3 s, `limits::HOVER_DELAY`), `Event::Hover(HoverEvent)` (`Dwell`, `Leave`, the
  word's range and box, the `hits` of the styles with a name under it), `Look::id`, `Mark::Anchor` (a
  name for a range, at most `limits::ANCHORS` to an editor), `Id::anchor(name)` (what an overlay is
  anchored to, as to `Id::caret`), `Measure::anchors` (their boxes in the content),
  `Queries::word_at` and `TextSnapshot::word_range`, and `Column::pad` (the room the numbers keep
  to their left). An overlay anchored to a range that is out of the room is not shown.

- **The gutter is a row of named columns, its markers have shapes, and an editor has an overview
  ruler and zones.** `EditorOptions::gutters` (`Column`: `name`, `width`, `events`, `hover`) lists the
  columns from the left, the editor's `marks`, `numbers` and `folds` where it lists none; `marks`
  (`MarkLooks`: `bar`, `hover`, `ruler`) and `colors.mark_hover` are the measures and the colour.
  `Mark::Gutter` is a `GutterMark` (`column`, `shape` (`Dot`, `Bar`, `Above`, `Below`, `Image`),
  `color`, `id`, `label`, `cursor`, `hover`, `pressed`), and there are `Mark::Ruler` (`RulerMark`,
  `RulerLane`) and `Mark::Zone` (`Zone`). `Event::Gutter` (`GutterEvent`, `GutterKind`, `GutterHit`)
  tells the page of the pointer in a column that hears it. `Element::zone` makes an element the
  content of an editor's zone, `Meta::zone` carries it, and `Measure::zones` says where the editor
  keeps each gap, so that the layout puts the element there and it scrolls with the text.

- **The time of day, the host's keyboard, and what spins.** `WallTime` (Unix seconds and the
  person's offset from UTC) and `KeyConvention` (`Mac`, `Windows`, `Linux`, with `primary`, the main
  modifier) are what a host says of its system; `Shortcut::parse_for` reads `mod` as that modifier
  (`"mod+s"`). `Motion::spin(seconds)` turns an element's picture or canvas round, clockwise, a turn
  in so many seconds, while it is on the page and not under Reduce Motion (`Motions` asks for every
  frame meanwhile): a canvas is turned in its paths, a picture says how far (`Picture::turn`) for
  the host to draw it turned.
- **An editor's new commands and asks.** `EditCommand::{FoldAll, DeleteLines, SelectLine,
DuplicateLinesUp, JoinLines, InsertBlankLine, SplitLine, TransposeChars, DeleteToLineStart,
DeleteToLineEnd}`; `EditorAsk::Change` has `history` and `tag` (told back in `Edited::tag`);
  `EditorAsk::Reveal` has an `align` (`RevealAlign`); `EditorOptions::matches` (`Matches`) and
  `EditorColors::matches` mark the other places of the main selection's text
  (`limits::MATCH_LENGTH`, `limits::MATCHES_IN_VIEW`); `Event::EditorReady` tells a page an editor
  it named was made.
- **A command has as many keys as do it.** `Command::keys` is a list (`Command::keys(shortcut)` adds
  one; `done_by` asks whether a key is one of them), as an editor's keybindings are: each does it, a
  list shows the first, and keys a nearer command has are taken from a farther one's and its others
  kept. A menu's entry has keys as a command does (`MenuEntry::Item::keys`, a `Shortcut`) where it
  had a character. `Shortcut::parse` reads the key `+` (`cmd++`).
- **What a field does with a key, and what a page puts in one.** `FieldState::takes` is the kit's
  rule of the keys a host's field keeps, asked with the field's kind, its length and what is
  selected: escape, tab and the function keys are the page's; in one line enter and the keys that go
  up and down; a chord of command or control unless it is the field's own (select all, paste, undo,
  redo, and copy and cut with something selected); and backspace, left and home at the start,
  delete, right and end at the end, where nothing is selected (an empty field gives backspace to the
  page). A reply's `fill` is a `Fill` for each field: a text, what is selected in it (`select`,
  characters, `select_all`), or both.
- **Editors.** `editor(id, EditorOptions)` makes a box the room of an editor of text of the host's
  (the `pencere-editor` crate): it scrolls as a box does, over the content the host's editor says
  (`Measure::editor`), and draws in its place of the list (`Paint::Editor`, an `EditorSlot`). A text
  inside the room is its hint, and is not drawn. `Laid::editors` finds every editor on the page, the
  hidden ones too (`EditorRoom`); the caret has a name of its own (`Id::caret`), which an overlay is
  anchored to and `bounds` answers, and an editor scrolled with an overlay on its caret says the
  page wants laying out again (`Laid::wants_layout`). `Measure::offsets` says where across a line
  each place is, by default from the start of the line up to it measured. What a page and an
  editor say to each other is plain data, `pencere_view::edit`: changes, ranges, versions, origins,
  decorations by layer (`Decorate`, `Mark`, `Look`), the editor's options, its commands, the asks of
  a reply (`EditorAsk`), refusals, the copy of the text a page reads (`TextSnapshot`) and the floors
  both sides hold a page to (`edit::limits`). `Event` has `Pointer` (with the `Place` under the
  pointer), `Edit`, `Selection`, `Viewport` and `EditorRefused`; `Reply::editor` asks; `Queries`
  reads an editor's text (each with a default of none).
- **How an editor looks is the page's.** `EditorOptions` says how tall a row is (`line_height`,
  times the font's size), the room around the text (`padding`), the rows kept about the caret when
  it scrolls (`scroll_margin`), what the line numbers count (`Numbers`: absolute, relative, hidden),
  where the caret's line is drawn (`LineHighlight`: across the text, the gutter or both), the caret
  (`Caret`: a bar, a block or a line under the character, as tall as the row or the text, how wide,
  its colour and the colour of the character under a block) and the colour of everything the editor
  draws besides the text (`EditorColors`). Each colour is a `Tint`: the theme's, none, or the
  page's. What a page leaves out is the default, today's look; `EditorOptions::held` takes each
  number into what an editor takes (`edit::limits`).
- **What an editor's search finds.** `EditCommand::Find` has `word` (only a whole word: no letter
  or digit, of any script, and no `_` beside it); `EditCommand::Replace` and `ReplaceAll` put a
  text in place of the main selection's match, or of every match (a regular expression's groups put
  in by `$1`, `${1}`, `$name`, `${name}`, `$$`), `SelectFound` selects every match and
  `SelectOccurrences` every place of the main selection's text. `Event::Found` tells a page what
  its editor's search finds (`edit::Found`: the version searched, how many matches, which of them
  the main selection is on, from 1, and whether there may be more), at most
  `edit::limits::FIND_MATCHES`.
- **What a page says of its language.** `EditorOptions::comment` is a `CommentTokens`: a line
  comment, a block comment (`open`, `close`) or both (`CommentTokens::line`,
  `CommentTokens::block`); `EditCommand::ToggleComment` comments with the line comment, or with the
  block comment around the lines of each range where the language has none, and
  `EditCommand::ToggleBlockComment` puts each range in the block comment or takes it out.
  `EditorOptions::indent` (`IndentRules`: `increase`, `decrease`, regular expressions) says how the
  language indents, and `EditorOptions::folds` (`Folds::Page`, `Folds::Indent`) whether the editor
  folds by the indent besides the page's folds. An editor that says none of them is as it was.
  `edit::limits::PATTERN_SIZE` is how large a pattern of an editor's may compile to.
- **What is not seen.** `EditorOptions::whitespace` (`Whitespace`: `None`, `Boundary`, `Selection`,
  `Trailing`, `All`, VS Code's `renderWhitespace`) says which spaces and tabs an editor shows, and
  `EditorOptions::indent_guides` whether it draws the guides of the indent; `EditorColors` has
  `whitespace`, `indent_guides` and `active_indent_guide` (the guide of the block the main caret is
  in). An editor that says neither is as it was.
- **Links.** `Reply::link` asks the host to open an address in the person's browser, by the rule of
  a web page's `link` (`http` or `https`, printable ASCII, at most 8192 bytes; any other is dropped
  and the page is not told); `Reply::with_link` says it in a reply.
- **Wakes.** `Reply::wake` asks the host to wake the page that many seconds from now, and
  `Event::Wake { now }` is the wake, at the time of the frame it comes at: the work a page does
  over time (a long document read a piece at a time, a save once the person stops typing) goes on
  with no event of the person's. Of the times a page asks the earliest stands; `Reply::with_wake`
  says it in a reply, the earlier of two where it is said twice.
- **Long lists that keep up with the wheel.** `Built` is which rows of a long list a page builds as
  the host scrolls it: two views ahead of what is in view, the way the list goes, half a view behind
  (all of it the other way at an end of the list, which can only go back), and the same rows again
  until what is in view comes within a view of their end (`Built::span`); `Built::stale` says
  whether a box the host scrolled is to be built again. `Rows::even(count, height)` is a list of
  rows of one height with no table of where each starts, and `Rows::from_tops` one from the sums a
  page keeps. `List` is all of it for one list a page keeps: `List::build` fills the list's box
  with a spacer, the rows near what is in view and a spacer (it takes `&self`, so a page builds it
  as it builds the rest), `List::settle` and `List::scrolled` say whether the page is to be built
  again for it, and `List::reveal`, `List::scroll_to` and `List::offset` are how far it is scrolled.

- **Overlays.** `overlay()` takes an element out of the flow and out of every box that holds it: it
  is placed against the page by its `inset`, drawn after everything else, cut by no box around it
  and found by the pointer first, and is still as faint as what holds it, hidden with it, and on the
  path a key takes out of it. `anchor(id, Side)` places one beside another element (`Side::Below`,
  `Above`, `Right`, `Left`), with `anchor_gap` and `anchor_align`; it goes on the other side where
  the page has not the room, and is moved along the side to stay on the page.
- **Text of many looks.** `rich([span("…"), …])`: one paragraph of parts (`Span`), each with its own
  colour, weight, italic, underline, strike, face, a ground behind its words (`bg`) and a `link(id)`
  that answers the pointer by that name (`Laid::hit`) and is read as a link. It wraps across the parts
  and does not break a word made of two of them; one that does not wrap is cut with "…" inside the
  part that runs over.
- **Canvases.** `canvas([path()…])`: paths of `move_to`, `line_to`, `quad_to`, `cubic_to`, `close`,
  `rect`, `arc` (degrees clockwise from the top) and `circle`, with a `fill` and a `stroke`, drawn
  in the box's points. The draw list hands them to the host as a `Paint::Figure`.
- **Commands.** `command(Command::new(id, title).keys(Shortcut::parse("cmd+k")?))` on an element and
  `focused(true)` on the one the keyboard is on; `Laid::commands` is what can be done now (the
  focused element's and those of the boxes around it, the nearest first, a key taken by the nearest)
  and `Laid::command_for(key, mods)` the command a key does. `Event::Command(id)` tells a page the
  command asked for.
- **Dragging.** `draggable(id)` and `drop_target(id)`; `Ui` keeps the drag (`dragging`, `take_drop`,
  `cancel_drag`, after `DRAG_START` points), and `Laid::drag_source` and `Laid::drop_target` (in
  `Queries` too) say what is at a point.
- **Screen readers.** `role(AccessibleRole::…)` — `Link`, `Checkbox`, `Switch`, `Radio`, `Tab`,
  `MenuItem`, `Heading(level)`, `Image`, `Progress`, `Slider` besides `Button` and `Text` — and the
  state `checked`, `selected`, `expanded`, `disabled` (which also keeps an element from the pointer
  and the keyboard) and `value`, in `Accessible::state`.
- `bg_gradient(angle, from, to)`: a fill from one colour to another (`Quad::gradient`); a line of
  text on it is read against its middle.
- `Button::Middle`, `Input::KeyUp`, `Input::Mods` and `Event::Files`.
- `max_h` on an element, as the Lua page API has it.

- **The host scrolls.** `Scrolls` is how far each box of a page is scrolled, kept by the host and
  not the page: the wheel and the trackpad move a box at once on the page already laid out
  (`Scrolls::wheel`, with the system's `Phase` of the gesture: a gesture stays with the box it
  started on, and with `set_elastic` a box pulled past its end springs back; what of the turn no
  box took is the page's, `Wheeled::left`), its bars are drawn
  as the system's are (`Bars`) and are dragged and clicked (`press`, `point`, `release`,
  `set_track_jumps`), and a page asks for a box to go somewhere (`ScrollTo`, `Scrolls::ask`, over a
  glide or at once). A box moves without the page being laid out again (`Scrolls::place` moves what
  is inside it on the `Laid` it has), and the page is told where its boxes went
  (`Scrolls::take_moved`, `Event::Scrolled`). `Extent::offset` is how far a box is scrolled.

### Changed

- **Breaking:** `KeyAction::Paste` is gone, with the `paste` of a page's `keymap`: no key a page
  chooses pastes. The person's own paste key and the host's menu entry (`MenuEntry::Paste`) stay.

- **The kit is version `0.1`** (`pencere:view@0.1.0`, `lua` `0.1`). While the specification is a
  draft the versions of `lua` and `web` are `0.x`: a change an existing view can notice moves the
  minor number (`0.2` after `0.1`), an addition does not, and a host opens one version. A program
  whose version the host does not open is not opened, and says so in a sentence that names both
  sides.

- **A modifier has one name.** `Shortcut::parse` reads `cmd`, `ctrl`, `alt` and `shift`; `command`,
  `super`, `meta`, `control`, `option` and `opt` are not keys.
- **A place of an editor's text is a byte of its UTF-8, not a character** (`Change`, `Range`,
  `Edited`, `Selection`, `Decoration`, `Decorate`, `EditorAsk::Reveal`, the places of `HoverEvent`,
  `TargetEvent`, `GutterHit` and `Place`, and `Fill::select`), counted from 0 as before: the unit of a
  Luau string, so that a script need not turn characters into bytes. A place inside a character is
  refused, not rounded (`Refusal::MidCharacter`, `"mid-character"`). `TextSnapshot::len_chars` is
  `len_bytes`, its other queries answer in bytes, and `inside_character` tells a place that is
  inside one.

- How far a box is scrolled is no longer the page's: `Element::scroll()` makes a box that scrolls,
  in place of `scroll_y(offset)` and `scroll_x(offset)`, and `Ui` keeps no offsets (`scroll_offset`,
  `scroll_to`, `set_scroll`, `scroll_by` and `settle` are gone; the host's `Scrolls` does it). A
  wheel no box took is still told to the page (`Input::Scroll`).
- `Kind`, `Meta`, `Style`, `Paint`, `Quad`, `Accessible`, `AccessibleRole`, `Input`, `Event`,
  `Button` and the `Queries` trait have the members above: a host or a page that matches them all
  or builds them whole is written again for them.
- **Words fade with their box.** A line of text in the draw list keeps its own colour (`Run::color`,
  its own opacity included) and says apart from it how much of it shows (`Run::opacity`: the
  `opacity` of its element and the boxes that hold it, and what a motion fades), as an editor's place
  already did (`EditorSlot::opacity`). A host that holds words to a lowest contrast lays the opacity
  over what it holds: before, it held the faded colour, so words that came or went with their row
  stopped fading at the floor and appeared or vanished at once, and `opacity` could not make words
  fainter than the floor. A host that builds a `Run` gives it an `opacity`.

### Fixed

- **Negative margins in a row.** An element with margins below nothing (a line seven points wide to
  the pointer that gives three back on each side) takes the room it is left with from its row, as
  in a style sheet. The layout crate is taffy 0.15 (was 0.10), whose sizing of a box from its
  content counted such an element at its width times its margins, and pushed what came after it
  past the page.
- **The wheel and a click over an overlay.** `Laid::ids_at` is the topmost element under the point
  and what holds it, out to the page, as an event bubbles in a browser. It was every named element
  there, in whatever branch, so the wheel over a palette with nothing to scroll moved the list it
  covers, and a click there could give the keyboard to a field under it.

## [0.3.1] - 2026-10-26

### Fixed

- 0.3.0 never reached crates.io: it was tagged and drafted, and the release workflow then skipped
  its publishing. This is the same code, released.

## [0.3.0] - 2026-10-26

### Fixed

- A box inside another's padding stands in its middle on a page drawn at a scale that is not a
  whole number of pixels to a point (a terminal's zoom): each length a page gives in points is
  rounded to whole pixels on its own, so a padding is as many pixels on each side. The edges were
  rounded where the fractions added up to, a pixel more on one side than the other.

### Added

- **Motion.** `motion(Motion)` on an element says how a change of it moves instead of jumping: its
  colours, opacity, a size in points, its place among the others, and how it comes in and goes
  out (`Shift`), over a time along an `Ease` (`Out`, `Linear`, `InOut`, `Spring`). The host lays the
  page out with `Motions::layout`, which keeps by id where each element was, and again at each
  frame while `Motions::moving()`; an element that is gone is drawn while it goes, and cannot be
  pressed. Nothing moves under Reduce Motion, on a resize, or for what scrolling brings in or out.
- **Tips.** `tip(words, keys)` on an element is what the host says while the pointer rests on it;
  `Laid::tips()` lists them.
- **A fade's own time and curve.** `Fades::to_over(id, level, seconds)` and
  `Fades::level_eased(id, ease)`.

- **Text that wraps.** `wrap()` on a text puts its words in new lines where its box is too narrow
  for them, and at its line breaks; a word longer than the box is broken where it must be. The box
  is as tall as the lines, and in a row it gives its room away down to the longest word. Each line
  is measured by the host, as a line always is, so the lines break where the host's font says.
  Without `wrap` a text is one line, as before.
- **A colour taken toward another.** `Color::toward(other, amount)` mixes a colour part of the way
  toward another (`Color::mix`, a `Mix`), in sRGB, before its opacity: a highlight that comes in on
  its ground, a word that brightens. `Color::resolve` is how every host resolves a colour, mix and
  opacity included; `Color::faded` multiplies the opacity.
- **An element's opacity.** `opacity(0..1)` on any element fades it and everything inside it: each
  thing it draws (fills, borders, shadows, words, pictures, sparklines, and the grounds a line is
  read against) is that much fainter, and nothing of an element at nothing is drawn.
- **Italic, and lines under and through words.** `italic()`, `underline()` and `strike()` are
  inherited like the rest of the text's style: `Font::italic`, `Run::underline`, `Run::strike`.
- **As many text fields as a page names.** `field(id, FieldKind)` (or `text_field(id)`, one line)
  makes an element the room of a host's field named `id`, of a kind: `Line`, `Lines` or `Secret`.
  `Laid::fields` lists them with where each stands, its kind, its hint (the first text inside it,
  which the page does not draw) and its label. A host that shows a hint shows the page's.
- **Labels.** `label(words)` says what an element is for a person who does not see it; the host
  gives it to the system's screen reader (`Meta::label`).
- **Scrolling across.** `Extent` is the content's and the box's `Size` (`max_offset` down,
  `max_offset_x` across), `Input::Scroll` has a `dx`, and `Ui::scroll_by(laid, at, dx, dy)` moves
  the innermost box with room each way (`Ui::scroll_offset_x`, `Ui::set_scroll_x`).
- **More of what the person did.** A press says its `count` (2: the second of a double click); the
  keys `Backspace`, `Delete` and `Function(1..=20)`; `Event::Focus` when the person clicks into a
  field; `Cursor` has the resize, not-allowed, grab, grabbing and crosshair shapes.

### Changed

- A text field is named: `Event::Text { field, text }` says which field, `Keyboard::Field(id)` sends
  the keyboard to one, and `Reply::fill` puts texts in fields. `Laid::text_field` and
  `Laid::text_field_hint` are `Laid::fields`, and `Queries` no longer has `text_field`.
- An image's opacity is its element's (`Element::opacity` on any element); `Image::opacity` is gone.

## [0.2.0] - 2026-10-25

### Added

- The crate itself, and its first release (the pencere crates are released together at one version,
  which began at 0.2.0: there is no 0.1.0 of this one). It is the page engine of the terminal that
  wrote it first: elements and their style, layout, the draw list, what a page remembers between
  frames, and the flat list a sandboxed page hands out (`wire`). The container list that served as
  its worked page and gauge is the example `containers-page`, no longer part of the engine.
- **Colours.** A `Role` names a colour of the theme: its nine roles, the colour of rules and borders
  (`Role::Border`, specification §11.2), `Selection` and the sixteen ANSI colours (`Black` …
  `BrightWhite`, in the order of the palette: `Role::ANSI`, `Role::ansi_index`). A `Color` is a
  `Source` (a role, or an `Rgba` value with an optional form for a dark theme) and an opacity:
  `Color { source, alpha }` (`Color::role()` gives the role). `Rgba::parse` reads `#rrggbb` and
  `#rrggbbaa`. The engine resolves none of it: the host takes the role from its theme and the form
  of a value that goes with its brightness (`Source::value`).
- **`Run::grounds`.** Each line of text in the draw list names the fills under it, nearest first,
  up to the first opaque one (`Color::is_opaque`), unresolved: what a host needs to hold the text
  to its lowest contrast.
- **Images.** `image(src, fit)` is an element that draws a file of the view's bundle (`Kind::Image`;
  `.tint(colour)` and `.opacity(x)` on it; `Fit::Contain` or `Fit::Cover`). The host says how large
  an image is (`Measure::image`, in pixels of the image, `None` while it is not known), the engine
  makes the room (a side the style leaves out follows the proportions, both the image's own size)
  and the draw list holds `Paint::Image(Picture)`: where it is drawn, the share of the image it
  shows (`crop`, which is how `cover` cuts), the unresolved tint, the opacity and the corners.
  `Picture::full()` is the size the whole image comes to, which is what a vector image is drawn at.
  An image whose box takes its size from the image has the border and the padding beside it, and
  one held only by a `min_w`/`max_w`/`min_h`/`max_h` keeps its other side in proportion where it has
  no padding or border.
