// What the pages of the site show of the project, each value with the file it is read from when
// the site is built (src/lib/repo.js). Nothing of the project is said here: a function finds what
// a file says, and the page shows that.
import {
  having,
  read,
  section,
  block,
  blocks,
  commands,
  table,
  paragraphs,
  sentence,
  inline,
  rich,
  items,
} from "./repo.js";

/** Installing: the command's one line (the command's own README), the libraries' lines, and the words for them. */
export function install() {
  const command = block("cli/README.md", "Install", "sh");
  const said = section("README.md", "Install");
  const [libraries] = blocks(said).filter((entry) => entry.lang === "sh");
  if (!libraries) throw new Error("README.md, Install: the libraries' lines are not there.");
  const words = paragraphs(said);
  return {
    command: command.code.trim(),
    // The sentence over the command's line, without a pointer to a README, which would be a page here.
    says: rich(command.before.replace(/\s*\(\[[^\]]*\]\([^)]*\)\)/, "").replace(/:$/, ".")),
    libraries: libraries.code.trim().split("\n"),
    librariesSay: rich(libraries.before.replace(/:$/, "")),
    host: rich(words.at(-1)),
  };
}

/** How it works, in the README's words: the six messages, how they are carried, and how early it is. */
export function works() {
  const how = paragraphs(section("README.md", "How it works"));
  const messages = how.find((words) => words.includes("While the view is up,"));
  const carried = how.find((words) => words.startsWith("The messages ride"));
  const status = paragraphs(section("README.md", "Status")).find((words) =>
    words.startsWith("Early:"),
  );
  if (!messages || !carried || !status)
    throw new Error(
      "README.md, How it works and Status: the sentences of the home page are not there.",
    );
  const early = sentence(status)
    .replace(/^Early:\s*/, "")
    .replace(/`/g, "");
  return {
    // What is said of the six messages, from the sentence that says there are six.
    messages: rich(messages.slice(messages.indexOf("While the view is up,"))),
    carried: inline(sentence(carried)),
    early: inline(early.charAt(0).toUpperCase() + early.slice(1)),
  };
}

/** How pencere works, whole, in the README's words: what the program and the terminal each do, the two
 * families of views, how the messages are carried, and the sandbox; and, from the README's opening,
 * where a program runs. */
export function howItWorks() {
  const said = section("README.md", "How it works");
  const how = paragraphs(said);
  const find = (start) => {
    const found = how.find((words) => words.startsWith(start));
    if (!found) throw new Error(`README.md, How it works: no paragraph opens with "${start}".`);
    return rich(found);
  };
  const families = items(said);
  const opening = paragraphs(read("README.md").split(/\n## /)[0]).find((words) =>
    words.startsWith("A program running in a terminal"),
  );
  if (families.length !== 2 || !opening)
    throw new Error(
      "README.md: the opening, or the two families of views of How it works, are not where they were.",
    );
  return {
    opens: find("The program does not draw the view."),
    families: { says: find("There are two families of views"), each: families.map(rich) },
    carried: find("The messages ride"),
    sandbox: find("The view runs on the machine"),
    program: rich(opening),
  };
}

/** The programs made with pencere: the README's table of them in its order, and what it says of them all. */
export function pens() {
  const said = section("README.md", "Pens");
  const cells = [...said.matchAll(/<b><a href="([^"]+)">(\w+)<\/a><\/b><br>([\s\S]*?)<\/td>/g)];
  const own = said.match(/<b>Your own<\/b><br>([\s\S]*?)(?::\s*<a |<\/td>)/);
  if (cells.length === 0 || !own)
    throw new Error("README.md, Pens: the table of the programs is not there.");
  const words = paragraphs(said)[0];
  const first = sentence(words);
  return {
    // What the README says of every one of them, after it has said what they are.
    says: rich(words.slice(first.length).trim()),
    pens: cells.map(([, repo, name, words]) => ({ name, repo, words: words.trim() })),
    own: `${own[1].trim()}.`,
  };
}

/** The first app, in each language the README writes it in: the language, what is said of it, the code. */
export function firstApps() {
  const said = section("README.md", "A first app, in three languages");
  const apps = blocks(said)
    .map((entry) => ({ ...entry, name: entry.before.match(/\*\*([^*]+)\*\*,\s*([\s\S]*)$/) }))
    .filter((entry) => entry.name)
    .map(({ lang, code, name: [, name, note] }) => {
      const first = sentence(note.replace(/:$/, "."));
      return { lang, name, note: rich(first[0].toUpperCase() + first.slice(1)), code };
    });
  if (apps.length === 0)
    throw new Error("README.md, A first app: no block of code under a language's name.");
  return { says: rich(paragraphs(said)[0].split(/\s*\*\*/)[0]), apps };
}

/** The kit's library: what it is, and each module's name and the sentence its section opens with (kit/spec/library.md). */
export function library() {
  const said = section("kit/spec/library.md", "The kit's library");
  const [head, ...parts] = said.split(/\n## /);
  const modules = parts.map((part) => {
    const [title, ...rest] = part.split("\n");
    return {
      name: title.replace(/`/g, "").trim(),
      says: inline(sentence(paragraphs(rest.join("\n"))[0])),
    };
  });
  if (modules.length === 0)
    throw new Error("kit/spec/library.md names no module of the kit's library.");
  return { says: inline(sentence(paragraphs(head)[0])), modules };
}

/** What the page API says an element is (kit/spec/elements.md). */
export const elements = () => ({
  says: inline(paragraphs(section("kit/spec/elements.md", "Elements"))[0]),
});

/** The command's own lines of use, each with what its README says of it after `#` (cli/README.md, Use). */
export const use = () =>
  commands(block("cli/README.md", "Use", "sh").code).map((line) => ({
    ...line,
    says: inline(line.says),
  }));

/** The other kinds of project the command makes: the lines of its README's second block of use. */
export const kinds = () =>
  commands(block("cli/README.md", "Use", "sh", 1).code).map((line) => ({
    ...line,
    says: inline(line.says),
  }));

/** Installing the command: its README's line, and the sentence that says where it goes. */
export const command = () => ({
  // The paragraph after the one over the line: where the command goes.
  says: inline(sentence(paragraphs(section("cli/README.md", "Install"))[1])),
});

// The names `pencere new` has for its projects, in cli/src/new.rs.
const TEMPLATES = { lua: "LUA", "lua-web": "LUA_WEB", ts: "TS", "ts-lua": "TS_LUA", rust: "RUST" };

/** The project `pencere new` makes: its files as the command writes them, and what its README says of them. */
export function project(template, name) {
  const source = read("cli/src/new.rs");
  const list = source.match(
    new RegExp(`const ${TEMPLATES[template]}: Template = &\\[([\\s\\S]*?)\\n\\];`),
  );
  if (!list) throw new Error(`cli/src/new.rs has no list of the files of the ${template} project.`);
  const files = [...list[1].matchAll(/\(\s*"([^"]+)",/g)].map((match) => match[1]);
  const file = (path) =>
    read(`cli/templates/${template}/${path}`).replaceAll("{{name}}", name).trimEnd();
  return { files, tree: tree(name, files), file, says: items(file("README.md")).map(inline) };
}

// A list of paths as a tree: directories first, as the command's README draws one.
function tree(root, files) {
  const lines = [`${root}/`];
  const walk = (paths, depth) => {
    const dirs = [
      ...new Set(paths.filter((path) => path.includes("/")).map((path) => path.split("/")[0])),
    ];
    for (const dir of dirs) {
      lines.push(`${"  ".repeat(depth)}${dir}/`);
      walk(
        paths
          .filter((path) => path.startsWith(`${dir}/`))
          .map((path) => path.slice(dir.length + 1)),
        depth + 1,
      );
    }
    for (const path of paths.filter((path) => !path.includes("/")))
      lines.push(`${"  ".repeat(depth)}${path}`);
  };
  walk(files, 1);
  return lines.join("\n");
}

/** The examples of the repository: each directory of examples/ with a README, and how that README opens. */
export const examples = () =>
  having("examples", "README.md").map((name) => {
    const words = paragraphs(read(`examples/${name}/README.md`))[0];
    if (!words) throw new Error(`examples/${name}/README.md says nothing of the example.`);
    return { name, says: inline(sentence(words).replace(/:$/, ".")) };
  });

/** The terminals an app is shown in today, as the command's README lists them ("In other terminals"):
 * each one's name (a link where it has one), whether it hosts pencere, and whether it speaks the Kitty
 * graphics protocol (a cell with ✓). */
export function terminals() {
  const rows = table(section("cli/README.md", "In other terminals"));
  if (rows.length === 0)
    throw new Error("cli/README.md, In other terminals: the table of the terminals is not there.");
  const yes = (cell) => {
    if (cell !== "✓" && cell !== "")
      throw new Error(`cli/README.md, In other terminals: a cell is ✓ or empty, not "${cell}".`);
    return cell === "✓";
  };
  return rows.map(([name, hosts, kitty]) => ({
    name: rich(name),
    hosts: yes(hosts),
    kitty: yes(kitty),
  }));
}

/** The prompt that starts an app with an agent, as the command's README gives it ("With an agent"),
 * and the sentence that leads to it. */
export function agentPrompt() {
  const { code, before } = block("cli/README.md", "With an agent", "text");
  return { says: inline(before), code };
}

/** An app's two parts, as the command's README opens "An app" with them, and what each sends the
 * other, as the README's "How it works" names the messages. A link of the paragraph goes where the
 * docs' pages send it (src/lib/documents.js), as `page` would show it. */
export async function twoParts(page) {
  const opens = paragraphs(section("cli/README.md", "An app"))[0];
  // Loaded here and not at the top: the scripts of the build read this file outside the site's
  // builder, and the documents are read through it.
  const { linker } = await import("./documents.js");
  const where = await linker("cli/README.md", page);
  const said = opens?.replace(/\]\(([^)\s]+)\)/g, (_, href) => `](${where(href)})`);
  if (!said?.startsWith("An app is two parts"))
    throw new Error(
      "cli/README.md, An app: it no longer opens with the two parts of an app, which Start shows.",
    );
  const how = paragraphs(section("README.md", "How it works")).join(" ").replace(/\s+/g, " ");
  const sends = how.match(/The view sends (.+?); the program sends (.+?)\./);
  if (!sends)
    throw new Error("README.md, How it works: no sentence of what the view and the program send.");
  const names = (list) => [...list.matchAll(/`([^`]+)`/g)].map((match) => match[1]);
  return { says: rich(said), view: names(sends[1]), program: names(sends[2]) };
}
