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
// A value a module has that is not a function (`os.platform = ""`, `json.null = (0 :: any) :: Null`).
const VALUE = /^([a-z_]+(?:\.[a-z_]\w*)+) = (.*)$/;
// A module given its place in the library (`pencere.fs = fs`): not a value of its own.
const PLACED = /^pencere\.(\w+) = \1$/;

/** The type a value is declared with: what it is cast to, or the kind of what stands there. */
function typeOfValue(written) {
  const cast = written.lastIndexOf(":: ");
  if (cast >= 0) return written.slice(cast + 3).trim();
  if (/^"/.test(written)) return "string";
  if (/^-?\d/.test(written)) return "number";
  if (/^(true|false)$/.test(written)) return "boolean";
  return "any";
}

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
  const parts = [{ name: "The module", functions: [], values: [], types: [] }];
  let docs = [];
  for (let at = end + 1; at < lines.length; at++) {
    const line = lines[at];
    const part = PART.exec(line);
    if (part) {
      parts.push({ name: part[1], functions: [], values: [], types: [] });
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
      // A function that gives nothing is written whole on its line: its `end` is not of its call.
      current.functions.push({
        signature: fn[1].replace(/\s+end$/, ""),
        line: at,
        ...described(docs),
      });
      docs = [];
      continue;
    }
    const value = VALUE.exec(line);
    if (value && !PLACED.test(line)) {
      current.values.push({
        name: value[1],
        type: typeOfValue(value[2]),
        line: at,
        ...described(docs),
      });
      docs = [];
      continue;
    }
    const type = TYPE.exec(line);
    if (type) {
      const [, name, rest] = type;
      const item = { name, line: at, ...described(docs) };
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
  const populated = parts.filter(
    (part) => part.functions.length || part.values.length || part.types.length,
  );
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

/** What a type says in the terms of other types: its fields' types, what it is another name for, its values. */
const written = (type) =>
  type.kind === "record"
    ? `${type.head ?? ""} ${type.fields.map((field) => field.type).join(" ")}`
    : type.kind === "alias"
      ? type.alias
      : type.values.join(" ");

const names = (text, name) => new RegExp(`\\b${name}\\b`).test(text);

/**
 * The library by its modules, as an app names them (`fs`, `time`; what the module itself has is
 * `pencere`): [{ name, functions, values, types }], in the order the file first names each. A type is
 * with the module whose function or value is the first to take or give it, or, where none does, with
 * the module of the type that holds it; one nothing names is with the function that follows it in its
 * part of the file (or, where none does, the one before it).
 * `home` says for each type the module it is with.
 */
export function modules() {
  const { parts } = reference();
  const order = [];
  const by = new Map();
  const of = (name) => {
    if (!by.has(name)) {
      by.set(name, { name, functions: [], values: [], types: [] });
      order.push(name);
    }
    return by.get(name);
  };
  of("pencere");
  const moduleOf = (dotted) => dotted.slice(0, dotted.indexOf("."));
  const said = []; // every function and value, with its module and what it says in types
  const types = [];
  for (const part of parts) {
    for (const fn of part.functions) {
      const name = fn.signature.slice(0, fn.signature.indexOf("("));
      const module = moduleOf(name);
      of(module).functions.push({ ...fn, name });
      said.push({ module, part: part.name, line: fn.line, text: fn.signature });
    }
    for (const value of part.values) {
      const module = moduleOf(value.name);
      of(module).values.push(value);
      said.push({ module, part: part.name, line: value.line, text: value.type });
    }
    types.push(...part.types.map((type) => ({ ...type, part: part.name })));
  }
  said.sort((a, b) => a.line - b.line);
  const home = new Map();
  for (const type of types) {
    const first = said.find((entry) => names(entry.text, type.name));
    if (first) home.set(type.name, first.module);
  }
  for (let found = true; found;) {
    found = false;
    for (const type of types) {
      if (home.has(type.name)) continue;
      const holder = types.find(
        (other) => home.has(other.name) && names(written(other), type.name),
      );
      if (holder) {
        home.set(type.name, home.get(holder.name));
        found = true;
      }
    }
  }
  for (const type of types) {
    if (!home.has(type.name)) {
      const near = said.filter((entry) => entry.part === type.part);
      const beside =
        near.find((entry) => entry.line > type.line) ??
        near.filter((entry) => entry.line < type.line).pop();
      home.set(type.name, beside?.module ?? "pencere");
    }
    of(home.get(type.name)).types.push(type);
  }
  for (const module of by.values()) {
    module.functions.sort((a, b) => a.line - b.line);
    module.values.sort((a, b) => a.line - b.line);
    module.types.sort((a, b) => a.line - b.line);
  }
  return { modules: order.map((name) => by.get(name)), home };
}

/** Where the list of a call's arguments ends: the place of the bracket that closes the one at `open`. */
function closing(text, open) {
  let depth = 0;
  for (let at = open; at < text.length; at++) {
    const c = text[at];
    if (c === "(" || c === "{" || c === "[") depth += 1;
    else if (c === ")" || c === "}" || c === "]") {
      depth -= 1;
      if (depth === 0) return at;
    }
  }
  return -1;
}

/** The arguments between two brackets, cut at the commas that are not inside another bracket. */
function cut(list) {
  const pieces = [];
  let depth = 0;
  let from = 0;
  for (let at = 0; at < list.length; at++) {
    const c = list[at];
    if (c === "(" || c === "{" || c === "[") depth += 1;
    else if (c === ")" || c === "}" || c === "]") depth -= 1;
    else if (c === "," && depth === 0) {
      pieces.push(list.slice(from, at).trim());
      from = at + 1;
    }
  }
  const last = list.slice(from).trim();
  if (last) pieces.push(last);
  return pieces;
}

/** A signature as it is read: on one line where it is short, an argument a line where it is not. */
export function laid(signature, width = 72) {
  if (signature.length <= width) return signature;
  const open = signature.indexOf("(");
  const close = open < 0 ? -1 : closing(signature, open);
  if (close < 0) return signature;
  const pieces = cut(signature.slice(open + 1, close));
  if (pieces.length < 2) return signature;
  return `${signature.slice(0, open + 1)}\n${pieces.map((piece) => `  ${piece}`).join(",\n")}\n${signature.slice(close)}`;
}

/**
 * A field of a handle that is a function, as it is called: `wait: (self: Task) -> ...any` of `Task`
 * is `task:wait(): ...any`. Nothing where the field is not a function that takes the handle.
 */
export function method(owner, field) {
  if (!field.type.startsWith("(")) return null;
  const close = closing(field.type, 0);
  const arrow = close < 0 ? null : /^\s*->\s*(.*)$/.exec(field.type.slice(close + 1));
  if (!arrow) return null;
  const taken = cut(field.type.slice(1, close));
  if (!/^self\b/.test(taken[0] ?? "")) return null;
  const gives = arrow[1].trim();
  const handle = owner[0].toLowerCase() + owner.slice(1);
  return `${handle}:${field.name}(${taken.slice(1).join(", ")})${gives && gives !== "()" ? `: ${gives}` : ""}`;
}

/** The address of a module's page. */
export const modulePath = (name) => `sdk/lua/reference/${name}`;

const escaped = (text) =>
  text.replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;").replace(/"/g, "&quot;");

/**
 * A signature or a type as HTML, each type of the library a link to where it is described: on this
 * page (`here`, a module's name) by its name alone, on another module's by that page.
 */
export function linked(text, home, here) {
  return escaped(text).replace(/\b[A-Z]\w*\b/g, (name) => {
    const module = home.get(name);
    if (!module) return name;
    return `<a href="${module === here ? "" : `/${modulePath(module)}`}#${name}">${name}</a>`;
  });
}
