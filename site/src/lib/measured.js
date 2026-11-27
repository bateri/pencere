// The measurements the page on performance and the home page show, read from measurements/README.md
// when the site is built (src/lib/repo.js). A table the page asks for that the document no longer
// has, or a row it no longer has, stops the build.
import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import { section, table, inline } from "./repo.js";

export const MEASURED = "measurements/README.md";
const ROOT = resolve(process.cwd(), "..");

const rows = (title) => {
  const found = table(section(MEASURED, title));
  if (found.length === 0) throw new Error(`${MEASURED} has no table under "${title}".`);
  return found;
};
const row = (title, first) => {
  const found = rows(title).find((cells) => cells[0] === first);
  if (!found) throw new Error(`${MEASURED} has no row "${first}" under "${title}".`);
  return found;
};
const number = (cell) => {
  const value = Number(cell.replace(/[^\d.]/g, ""));
  if (!cell || Number.isNaN(value)) throw new Error(`${MEASURED}: "${cell}" is not a number.`);
  return value;
};
// An amount of bytes as the document writes it ("about 1.2 MB", "2 KB", "about 40 B"), in KB.
const kilobytes = (cell) => {
  const unit = cell.match(/\b(B|KB|MB)\s*$/)?.[1];
  if (!unit) throw new Error(`${MEASURED}: "${cell}" is not an amount of bytes.`);
  return number(cell) * { B: 0.001, KB: 1, MB: 1000 }[unit];
};

/** The setup: what each line of it is, and what it says (HTML). */
export const setup = () => rows("Setup").map(([what, says]) => ({ what, says: inline(says) }));

/** A key as the round trip grows: the round trips added, and the times of vim and of textpen. */
export function distance() {
  const all = rows("A key, as the round trip grows").map((cells) => cells.map(number));
  return {
    trips: all.map(([trip]) => trip),
    text: all.map(([, text]) => text),
    view: all.map(([, , view]) => view),
  };
}

/** Over the internet: a row down in btop and in toppen, and what each sends. */
export function internet() {
  const of = (name) => {
    const [, ms, perKey, minute] = row("Over the internet", name);
    return { ms: number(ms), perKey, minute };
  };
  return { text: of("btop"), view: of("toppen") };
}

/** What crosses the wire: each action, with what came from the server for the program of each way. */
export function crossing() {
  const actions = [];
  for (const [action, program, amount] of rows("What crosses the wire")) {
    if (action) actions.push({ action, rows: [] });
    actions.at(-1).rows.push({ who: program, words: amount, kb: kilobytes(amount) });
  }
  return actions;
}

/** The server's memory, with a web page open: terminal-browser on the server and browserpen. */
export const memory = () =>
  Object.fromEntries(rows("The server's memory").map(([who, amount]) => [who, amount]));

/** What crossed the wire for one page down, as it was recorded (measurements/captures/). */
export const capture = (file) =>
  readFileSync(resolve(ROOT, "measurements/captures", file), "latin1");
