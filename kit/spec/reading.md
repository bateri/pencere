# The reading of a page

An agent that uses a page reads it as text: what a person sees of it, and a name for each thing to point at. That text is the page's **reading**. A terminal gives it to an agent (bateri's `bateri view`), and an app's test sets it against a file it keeps ([`page:reading()`](../../cli/README.md#how-the-page-is-read-and-how-it-is-built)); it is the same in both, and the same for every host.

This is the reading of the library's dialog that asks to save a file, opened over a page ([`dialog.txt`](../drive/src/goldens/dialog.txt), one of the readings the kit keeps of its own components):

```text
focus: page
rest: motion
note: behind the modal in front, 2 items of the page, not read
items:
ssqwpq  alertdialog "Save changes to a.lua?" [action "Close"]
          text "Your changes will be lost."
jgf45p    button "Don't Save"
hcjzws    button "Save"
fields:
vdr9rr  field "File name" = "a.lua"
commands:
  "Save" [cmd+s] (disabled)
  "Help" [f1]
```

The dialog's name is `ssqwpq`, and its line of text and its two buttons are two spaces in under it because they are in it; the line of text has no name, as plain text has none. The page behind the dialog is not read, and the `note` says how much of it is left out. `rest: motion` says that something on the page moves, which is not waited for. To press Save, an agent names `hcjzws` (with bateri, `bateri view click hcjzws`).

## What it holds

A reading says, in this order, `focus` always and the others only where they have something:

- `focus`: where the keyboard is, the page or a field, an editor or a browser by its name.
- `rest`: what the page has still to do of what it was told, where it has something: it is still taking it in, a call to its program waits for an answer (what the program pushes, and a subscription, are not calls), images are loading, or it is still settling. `motion` says that something moves, which is not waited for: a page that always moves can be at rest, and one whose program makes a new page at every frame is not while it does.
- `selected`: the words the person has selected of the page ([Selecting words](elements.md#selecting-words)), those on it.
- `note`: what the reading leaves out, such as how many items of the page are behind a modal layer in front ([Layers](accessibility.md#layers)).
- `items`: the elements, one a line, as a screen reader reads them ([What an element says to a screen reader](accessibility.md#what-an-element-says-to-a-screen-reader)): the name, the role, the words, and in brackets what more it says. An item in a group ([Groups](accessibility.md#groups)) is two spaces in under it.
- `fields`: each field, its label, its text after `=`, and in brackets what it is for (`description`) where it has been said.
- `editors`: each editor, the lines it shows of how many and where its caret is, then those lines.
- `scrolls`: each box that scrolls, how far it is (in percent) and whether there is more above or below.
- `commands`: the page's commands, with their keys, and `(disabled)` for one that cannot be done now.
- `menu`: the lines of a menu that is open.

The value of a secret field is in no reading: a host is never asked for it.

## In the brackets

What an element says of itself, in this order:

- `checked` or `unchecked`, `mixed`, `selected`, `expanded` or `collapsed`, `disabled`, `value "…"`;
- `level N`, `N of M`, `rows R, columns C`, `row N`, `column N`, `sorted ascending` or `sorted descending`;
- `roledescription "…"`, `description "…"` where the page gave one or the tip says more than the name, `keys "…"` of the tip, and `action "…"` for each command defined on the element ([Actions](accessibility.md#actions)). A field's `description` is on its line of `fields`, and not on an item's: a field is not one.

## The names

- A name is six letters: the element's `id`, mixed and written in base 32 (`k3f9qa`). It is the same at every reading of a page that keeps the element, and the same for whoever reads: nothing is remembered between readings.
- Where two elements of a reading come to the same name, both are marked with a `!` after it, and the name is refused; the whole id (16 hex digits) names either.
- Plain text has no name: an element with no `id` cannot be pointed at.

What is read is cleaned: a control character is `?`, a long word is cut (a `…` says so), and a line break stays, with what follows it under the line.

## As data

A program reads the same reading as JSON. `format` is 2 (a reading with no `format` is the flat one of before), each item has `parent`, the place in `items` (from 0) of the group it is in, and `behind` is how many items of the page a modal layer in front leaves out. Each field has its `description`, null where it has none.

## What is wrong with a page

The **audit** of a reading lists the flaws that a person who reads by ear and an agent meet first, each with the line of the reading it is on and the name that line begins with:

- `nameless`: a control with no name;
- `twice`: the same words twice in a row;
- `no id`: a control with no `id`, and so no name to point at;
- `misfit`: an element that answers the pointer and says it only shows;
- `covered`: an item, a field or an editor that is read, and that something that answers the pointer lies over, so that a press on it goes to the thing over it: the scrim of a layer that was not said to be a modal one ([A layer left unsaid](accessibility.md#a-layer-left-unsaid)). Not where the thing over it is in a layer that is not modal, a popover or a toast.

The list is empty where the page is read well, and a test holds the page to that.

## A page that is easy to read

Three things make a page easy to read and to drive: a name (`id`) on every element that answers a press, a title on every command, and a label or a hint on every field.
