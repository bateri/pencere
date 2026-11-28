// A package's CHANGELOG.md (Keep a Changelog), as the changelog page shows it: each release, newest
// first, with what is not released yet as its first, and in each the kinds of change (Added, Changed,
// Fixed…) and their entries. Nothing is written here that the file does not say: an entry is shown
// as its first words (the bold sentence it opens with, or else its first sentence) and opens to the
// rest of it.
import { read, rich, sentence } from "./repo.js";

/**
 * The releases of a changelog: [{ version, date, kinds: [{ name, entries: [{ head, rest }] }] }], where
 * `version` is "Unreleased" and `date` is nothing for what is not released yet, and `head` and `rest`
 * are HTML. A kind named twice in a release is one. A release with no entry is left out.
 */
export function releases(file) {
  const text = read(file);
  const found = [];
  let release = null;
  let kind = null;
  let entry = null;
  for (const line of text.replace(/\r/g, "").split("\n")) {
    let match;
    if ((match = line.match(/^## \[([^\]]+)\](?:\s*-\s*(\d{4}-\d{2}-\d{2}))?/))) {
      release = { version: match[1], date: match[2] ?? null, kinds: [] };
      found.push(release);
      kind = entry = null;
    } else if (/^## /.test(line) || /^\[[^\]]+\]:\s/.test(line)) {
      release = kind = entry = null;
    } else if (!release) {
      continue;
    } else if ((match = line.match(/^### (.+)/))) {
      const name = match[1].trim();
      kind = release.kinds.find((each) => each.name === name);
      if (!kind) release.kinds.push((kind = { name, entries: [] }));
      entry = null;
    } else if ((match = line.match(/^- (.*)/)) && kind) {
      entry = [match[1]];
      kind.entries.push(entry);
    } else if (line.trim() !== "" && entry) {
      // A line of the entry, however it is indented (a line that goes on inside code may stand at
      // the margin), or an item of a list inside it.
      entry.push(line.trim());
    } else if (line.trim() === "" && entry) {
      entry.push("");
    }
  }
  const shown = found
    .map((each) => ({
      ...each,
      kinds: each.kinds
        .map((k) => ({ name: k.name, entries: k.entries.map(split) }))
        .filter((k) => k.entries.length),
    }))
    .filter((each) => each.kinds.length);
  if (!shown.some((each) => each.date))
    throw new Error(
      `${file}: no release with a version and a date, for the changelog page to show.`,
    );
  return shown;
}

// A sentence up to its first colon outside code, where it has one: what an entry is, before what it
// says of it ("`pencere.handoff` is the library's hand-off: the same serve shows…").
function clause(text) {
  let code = false;
  for (let i = 0; i < text.length; i++) {
    if (text[i] === "`") code = !code;
    else if (!code && text[i] === ":" && text[i + 1] === " " && i > 20) return text.slice(0, i);
  }
  return text;
}

// An entry: its first words, and the rest. The rest keeps its paragraphs and the items of a list.
function split(lines) {
  const blocks = [];
  let current = null;
  for (const line of lines) {
    if (line === "") current = null;
    else if (line.startsWith("- ") && blocks.length)
      blocks.push((current = { item: true, text: line.slice(2) }));
    else if (current) current.text += ` ${line}`;
    else blocks.push((current = { item: false, text: line }));
  }
  const [first, ...more] = blocks;
  const bold = first.text.match(/^\*\*(.+?)\*\*[:.]?\s*(.*)$/);
  const head = bold ? bold[1] : clause(sentence(first.text));
  const after = bold ? bold[2] : first.text.slice(head.length).replace(/^[:.]?\s*/, "");
  if (after) more.unshift({ item: false, text: after });
  let rest = "";
  for (const [at, block] of more.entries()) {
    if (!block.item) rest += `<p>${rich(block.text)}</p>`;
    else {
      if (!more[at - 1]?.item) rest += "<ul>";
      rest += `<li>${rich(block.text)}</li>`;
      if (!more[at + 1]?.item) rest += "</ul>";
    }
  }
  return { head: rich(head), rest };
}
