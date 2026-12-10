// Writes the keys bateri keeps from a page by default, in the form `kit/drive/src/keyboards/kept.txt`
// keeps them (the keys as a page writes them, then the command bateri calls them):
//
//   node tools/kept-keys.mjs <bateri>/crates/bt-shell-common/src/shortcuts/table.rs > kit/drive/src/keyboards/kept.txt
//
// The list is a warning for `pencere test`, not the host's word: a person can change every one of
// these keys in bateri's settings, and another host keeps others. It is made from bateri's table,
// the one place that says what bateri's menu binds, so it is not written by hand a second time
// (bateri's own check keeps it in step with its table).
//
// Which keys go in: the shortcuts of every command of the table that is not a **content** command
// (those are the program's while a view covers the pane, and a page is such a view), with the
// families (the digits of the tabs and the groups, the arrows) expanded, except the commands whose
// menu item is enabled only while the application is asking something or doing something that
// takes a moment; a key pressed at any other time reaches the page:
//
//   - install_programs_here, programs_not_here: enabled only while the card a new server asks with
//     is up (`AppDelegate::validate_menu_item`, the items of `installProgramsHere:` and
//     `programsNotHere:`);
//   - cancel_upload: enabled only while an upload goes on.
//
// The other items, though some are grey at times (a split that does not fit, a next tab with one
// tab), are enabled while a page is in front, and the menu takes their key then.
//
// And one key that is the system's and bateri's table does not name: ⌃Space, the input-source key
// of macOS, which the system takes before any application.
import { readFileSync } from "node:fs";

const NOT_KEPT = new Set(["install_programs_here", "programs_not_here", "cancel_upload"]);
const SYSTEM = [["ctrl+space", "input_source"]];

const path = process.argv[2];
if (path === undefined) {
  console.error("usage: node tools/kept-keys.mjs <bateri's shortcuts/table.rs>");
  process.exit(64);
}
const text = readFileSync(path, "utf8");
const start = text.indexOf("pub const COMMANDS");
const end = text.indexOf("];", start);
if (start < 0 || end < 0) {
  console.error(`no COMMANDS in ${path}`);
  process.exit(1);
}
const body = text.slice(start, end).replace(/\/\/[^\n]*/g, "");

const kept = new Map();
const words = (list) =>
  [...list.matchAll(/"((?:[^"\\]|\\.)*)"/g)].map((found) => found[1].replace(/\\\\/g, "\\"));
for (const found of body.matchAll(
  /(content\(\s*)?(?:literal\(\s*)?command\(\s*"([a-z_]+)",\s*"[^"]*",\s*&\[((?:\s*"(?:[^"\\]|\\.)*"\s*,?)*)\s*\]/g,
)) {
  const [, content, name, list] = found;
  if (content || NOT_KEPT.has(name)) continue;
  for (const shortcut of words(list)) kept.set(shortcut, name);
}
const arrows = ["left", "right", "up", "down"];
const digits = [1, 2, 3, 4, 5, 6, 7, 8, 9].map(String);
for (const found of body.matchAll(
  /family\(\s*"([a-z_]+)",\s*"[^"]*",\s*&\[((?:\s*"[^"]*"\s*,?)*)\s*\],\s*Family::(\w+)/g,
)) {
  const [, name, mods, kind] = found;
  // The tabs are ⌘1 to ⌘9; the groups take ⌃⌘0 too (bateri's `Family::Groups` is 0 to 9).
  const keys = kind === "Tabs" ? digits : kind === "Groups" ? ["0", ...digits] : arrows;
  for (const mod of words(mods)) for (const key of keys) kept.set(`${mod}+${key}`, name);
}

const KEYS = {
  return: "enter",
  plus: "+",
  pageup: "page_up",
  pagedown: "page_down",
  esc: "escape",
};
const ORDER = ["cmd", "ctrl", "alt", "shift"];
function asWritten(shortcut) {
  const parts = shortcut.endsWith("++")
    ? [...shortcut.slice(0, -2).split("+"), "+"]
    : shortcut.split("+");
  const key = parts.pop();
  const mods = parts.map((mod) => ({ option: "alt", mod: "cmd" })[mod] ?? mod);
  mods.sort((a, b) => ORDER.indexOf(a) - ORDER.indexOf(b));
  return [...mods, KEYS[key.toLowerCase()] ?? key.toLowerCase()].join("+");
}

const lines = [...kept]
  .map(([shortcut, name]) => [asWritten(shortcut), name])
  .concat(SYSTEM)
  .sort(([a], [b]) => (a < b ? -1 : a > b ? 1 : 0));
console.log(
  "# The keys bateri keeps from a page by default, written by tools/kept-keys.mjs: do not edit.",
);
console.log(
  "# Each is a key of a menu item of bateri's shortcut table that a page is not in front of; see the tool.",
);
for (const [keys, name] of lines) console.log(`${keys} ${name}`);
