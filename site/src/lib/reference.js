// The reference of the Lua library (`require("@pencere")`), as cli/types/program.luau says it where
// each function is defined: the comment above a function or a type is what it does, `@yields` says it
// waits, `@error` the failure it raises and the codes it raises it with, and a field of a record has the
// comment above it. A `-- ---- name ---` line opens a part of the library. The runner's own tests hold
// the file to what the runner gives; the site shows it, and fails where the file is not read as
// declared.
import { read } from "./repo.js";

export const FILE = "cli/types/program.luau";

// What a line of the file is, said once.
const PART = /^-- ---- (.+?) -+$/;
const FUNCTION = /^function ([A-Za-z_][\w.:]*\(.*)$/;
const TYPE = /^(?:export )?type (\w+) = ?(.*)$/;

/** The words a comment says (`--- …` lines) as a function's or a type's: the text, whether it waits or holds the app, what it raises. */
function described(lines) {
  const says = [];
  const mark = { yields: false, blocks: false, errors: [], params: [], returns: [] };
  let last = null;
  for (const line of lines) {
    const tag = /^@(yields|blocks|error|param|return)\b\s*(.*)$/.exec(line);
    if (tag) {
      const [, name, rest] = tag;
      if (name === "yields" || name === "blocks") {
        mark[name] = true;
        last = null;
      } else if (name === "error") {
        const cut = rest.indexOf(" -- ");
        last = {
          kind: cut < 0 ? rest : rest.slice(0, cut),
          says: cut < 0 ? "" : rest.slice(cut + 4),
        };
        mark.errors.push(last);
      } else if (name === "param") {
        const cut = rest.indexOf(" ");
        last = {
          name: rest.slice(0, cut < 0 ? rest.length : cut),
          says: cut < 0 ? "" : rest.slice(cut + 1),
        };
        mark.params.push(last);
      } else {
        const cut = rest.indexOf(" -- ");
        last = {
          type: cut < 0 ? rest : rest.slice(0, cut),
          says: cut < 0 ? "" : rest.slice(cut + 4),
        };
        mark.returns.push(last);
      }
    } else if (last) {
      last.says = `${last.says} ${line}`.trim();
    } else {
      says.push(line);
    }
  }
  return { says: says.join(" ").replace(/\s+/g, " ").trim(), ...mark };
}

/** The fields of a record, from the lines inside its braces: [{ name, type, says, yields, blocks, errors }]. */
function fields(body) {
  const found = [];
  let docs = [];
  let depth = 0;
  for (const line of body) {
    const trimmed = line.trim();
    if (trimmed.startsWith("--")) {
      // A comment: a field's words where it stands before one, and nothing to count in any case.
      if (depth === 0 && trimmed.startsWith("---")) docs.push(trimmed.slice(3).trim());
      continue;
    }
    const code = line.replace(/"[^"]*"/g, '""');
    if (depth === 0) {
      if (trimmed) {
        const field = /^(\[[^\]]+\]|[A-Za-z_]\w*)(\??): ?(.*)$/.exec(trimmed);
        if (!field)
          throw new Error(`${FILE}: "${trimmed.slice(0, 60)}" is not a field of a record.`);
        found.push({ name: field[1], type: field[3].replace(/,$/, ""), ...described(docs) });
        docs = [];
      }
    } else if (found.length) {
      found[found.length - 1].type += ` ${line.trim()}`;
    }
    for (const c of code) {
      if (c === "{" || c === "(") depth += 1;
      else if (c === "}" || c === ")") depth -= 1;
    }
    if (depth < 0) depth = 0;
  }
  for (const each of found) each.type = each.type.replace(/,$/, "").replace(/\s+/g, " ");
  return found;
}

/**
 * The reference: { intro, codes, parts }. `intro` is what the file says of itself ({ lead, tags }),
 * `codes` the failure codes, and each part, the library as the file lays it out, has `functions`
 * ({ signature, says, yields, blocks, errors, params, returns }) and `types` ({ name, says, kind,
 * fields | values | alias }).
 */
export function reference() {
  const lines = read(FILE).split("\n");
  const start = lines.findIndex((line) => line === "--[[");
  const end = lines.findIndex((line) => line === "]]");
  if (start < 0 || end < start)
    throw new Error(`${FILE}: it does not open with the comment that says what it is.`);
  const intro = introduction(lines.slice(start + 1, end));
  const parts = [{ name: "The module", functions: [], types: [] }];
  let docs = [];
  for (let at = end + 1; at < lines.length; at++) {
    const line = lines[at];
    const part = PART.exec(line);
    if (part) {
      parts.push({ name: part[1], functions: [], types: [] });
      docs = [];
      continue;
    }
    if (line.startsWith("---")) {
      docs.push(line.slice(3).trim());
      continue;
    }
    const current = parts[parts.length - 1];
    const fn = FUNCTION.exec(line);
    if (fn) {
      current.functions.push({ signature: fn[1], ...described(docs) });
      docs = [];
      continue;
    }
    const type = TYPE.exec(line);
    if (type) {
      const [, name, rest] = type;
      const item = { name, ...described(docs) };
      if (rest.endsWith("{")) {
        const body = [];
        while (at + 1 < lines.length && lines[at + 1] !== "}") body.push(lines[++at]);
        at += 1;
        item.kind = "record";
        item.fields = fields(body);
        item.head = rest.slice(0, -1).trim();
      } else if (rest === "") {
        const values = [];
        while (at + 1 < lines.length && /^\t\|/.test(lines[at + 1]))
          values.push(lines[++at].replace(/^\t\| ?/, ""));
        item.kind = "union";
        item.values = values;
      } else {
        item.kind = "alias";
        item.alias = rest;
      }
      current.types.push(item);
      docs = [];
      continue;
    }
    if (
      line.trim() !== "" &&
      !line.startsWith("--") &&
      !line.startsWith("\t") &&
      !/^(?:(?:local|end|return)\b|[\w.]+ = )/.test(line)
    ) {
      throw new Error(
        `${FILE}:${at + 1}: "${line.slice(0, 60)}" is none of a function, a type or a part.`,
      );
    }
    if (line.trim() === "") docs = [];
  }
  const codes =
    parts.flatMap((part) => part.types).find((type) => type.name === "Code")?.values ?? [];
  const populated = parts.filter((part) => part.functions.length || part.types.length);
  if (!populated.some((part) => part.functions.length))
    throw new Error(`${FILE}: no function is described.`);
  return { intro, codes: codes.map((code) => code.replace(/^"|"$/g, "")), parts: populated };
}

/** What the file says of itself, before its first declaration: the lead paragraph, the marks, the rest. */
function introduction(lines) {
  const paragraphs = [];
  let current = [];
  for (const line of lines) {
    if (line.trim() === "") {
      if (current.length) paragraphs.push(current);
      current = [];
    } else {
      current.push(line);
    }
  }
  if (current.length) paragraphs.push(current);
  const text = [];
  const tags = [];
  for (const paragraph of paragraphs) {
    if (/^\s+@\w+/.test(paragraph[0])) {
      for (const line of paragraph) {
        const tag = /^\s+@(\w+)\s+(.*)$/.exec(line);
        if (tag) tags.push({ tag: `@${tag[1]}`, says: tag[2].trim() });
        else if (tags.length) tags[tags.length - 1].says += ` ${line.trim()}`;
      }
    } else {
      text.push(paragraph.join(" ").replace(/\s+/g, " ").trim());
    }
  }
  return { lead: text[0] ?? "", rest: text.slice(1), tags };
}
