// The pages of the site as Markdown, for a program or a model that reads them (src/pages/llms.txt.js
// lists them, src/pages/[...path].md.js serves each): what a page shows of a document of the
// repository, as the document writes it. Nothing is written here that the document does not say;
// the page's part of it is cut as the page cuts it (src/components/Numbered.astro), and its links go
// where the page's links go (src/lib/documents.js), to the Markdown of the page where there is one.
import { PAGES, elementPath } from "../docs.js";
import catalog from "../data/catalog.json";
import { FILE as REFERENCE, modules, reference } from "./reference.js";
import { API, testApi } from "./testapi.js";
import { REPO } from "./code.js";
import { linker } from "./documents.js";
import { read, section } from "./repo.js";
import { gallery } from "./gallery.js";
import { fencedLines, headings, slug } from "../../scripts/links.mjs";

/** The pages that have a Markdown: the ones that show a document of the repository. */
export const MARKDOWN = PAGES.filter((page) => page.source);
const HAS = new Set(MARKDOWN.map((page) => `/${page.path}`));

/** The address of a page's Markdown. */
export const markdownPath = (page) => `/${page.path}.md`;

// The document cut at its sections (a heading of depth 2), each with the id the site gives its
// heading: what comes before the first one has none.
function sections(text) {
  const lines = text.split("\n");
  const fenced = fencedLines(lines);
  const ids = headings(text);
  const parts = [{ id: null, lines: [] }];
  let heading = 0;
  for (const [at, line] of lines.entries()) {
    const match = !fenced[at] && line.match(/^(#{1,6})\s/);
    if (match) {
      const { id } = ids[heading++];
      if (match[1].length === 2) parts.push({ id, lines: [] });
    }
    parts.at(-1).lines.push(line);
  }
  return parts;
}

// Each line outside the blocks of code, and outside the code in a line, changed by `change`.
function outsideCode(text, change) {
  const lines = text.split("\n");
  const fenced = fencedLines(lines);
  return lines
    .map((line, at) =>
      fenced[at]
        ? line
        : line
            .split(/(`+[^`]*`+)/)
            .map((piece, i) => (i % 2 ? piece : change(piece)))
            .join(""),
    )
    .join("\n");
}

/** A page's Markdown: its title, what it shows of its document, and where that is in the repository. */
export async function markdown(page, site) {
  const text = read(page.source);
  let shown = text;
  if (page.sections) {
    const parts = sections(text);
    for (const id of page.sections)
      if (!parts.some((part) => part.id === id))
        throw new Error(`${page.source} has no section ${id}.`);
    shown = parts
      .filter((part) =>
        part.id === null ? page.opening !== false : page.sections.includes(part.id),
      )
      .map((part) => part.lines.join("\n"))
      .join("\n");
  }
  // The one section that is the page: its heading is the page's title, the headings in it a level up.
  // So is a page of one section that is named as the page is (an element's: "text", ## Text).
  const named = shown.match(/^##\s+(.*)$/m)?.[1];
  const alone =
    page.sections?.length === 1 && page.opening === false && slug(named ?? "") === slug(page.words);
  if (page.lift || alone)
    shown = outsideCode(shown, (line) => line.replace(/^#(#{1,3})(?=\s)/, "$1"));

  // A note the part names and does not hold is said at its end, as the page says it.
  const notes = new Map(
    [...text.matchAll(/^\[\^([^\]]+)\]:.*$/gm)].map((match) => [match[1], match[0]]),
  );
  const missing = [
    ...new Set([...shown.matchAll(/\[\^([^\]]+)\](?!:)/g)].map((match) => match[1])),
  ].filter(
    (name) =>
      notes.has(name) &&
      !new RegExp(`^\\[\\^${name.replace(/[.*+?^${}()|[\]\\]/g, "\\$&")}\\]:`, "m").test(shown),
  );
  if (missing.length)
    shown = `${shown.trimEnd()}\n\n${missing.map((name) => notes.get(name)).join("\n\n")}\n`;

  // Links go where the page's go; one to a page that has a Markdown goes to that.
  const where = await linker(page.source, page.path);
  const to = (href) => {
    const address = where(href);
    if (!address.startsWith("/")) return address;
    const [path, hash] = address.split("#");
    return new URL(`${HAS.has(path) ? `${path}.md` : path}${hash ? `#${hash}` : ""}`, site).href;
  };
  shown = outsideCode(shown, (line) =>
    line
      .replace(
        /(\]\()([^)\s]+)((?:\s+"[^"]*")?\))/g,
        (_, open, href, close) => `${open}${to(href)}${close}`,
      )
      .replace(/^(\s{0,3}\[[^\]^][^\]]*\]:\s*)(\S+)/, (_, label, href) => `${label}${to(href)}`)
      .replace(
        /(<(?:a|img)\s[^>]*?(?:href|src)=")([^"]*)(")/g,
        (_, open, href, close) => `${open}${to(href)}${close}`,
      ),
  );

  shown = shown.trim();
  const title = shown.startsWith("# ") ? "" : `# ${page.words}\n\n`;
  const of = page.sections ? "a part of " : "";
  return `${title}${shown}\n\n---\n\nThis is ${of}${page.source} of ${REPO}, as ${new URL(`/${page.path}`, site).href} shows it.\n`;
}

// The catalogue's words are HTML (its sentences with their code); a page's Markdown has them as
// Markdown: code between backticks, and the rest as words.
const words = (html) =>
  html
    .replace(/<code>([\s\S]*?)<\/code>/g, "`$1`")
    .replace(/<[^>]+>/g, "")
    .replace(/&lt;/g, "<")
    .replace(/&gt;/g, ">")
    .replace(/&quot;/g, '"')
    .replace(/&#39;/g, "'")
    .replace(/&amp;/g, "&");

/**
 * The pages the site makes of the catalogue (src/data/catalog.json), as Markdown: each component of
 * the library, and each element that no page of the map is the place of. Each is
 * `{ path, words, group, description, markdown(site) }`, from the same entries the HTML pages show.
 */
export const CATALOGUE = [
  // How it works, as the README says it: what pencere is, and how a program and its view work.
  {
    path: "kit",
    words: "How it works",
    group: "Learn",
    first: true,
    description:
      "How a pencere app works: the program, where it was started, and its view, which the person's terminal draws, and the six messages between them.",
    markdown: (site) =>
      [
        "# How it works",
        "",
        read("README.md").split(/\n## /)[0].split("\n").slice(1).join("\n").trim(),
        "",
        section("README.md", "How it works").trim(),
        "",
        "## Where to go",
        "",
        `- The program: ${[
          ["In Lua", "sdk/lua"],
          ["In TypeScript", "sdk/typescript"],
          ["In Rust", "sdk/rust"],
        ]
          .map(([name, path]) => `[${name}](${new URL(`/${path}.md`, site).href})`)
          .join(", ")}.`,
        `- The page: [Elements](${new URL("/kit/elements.md", site).href}), [the page API](${new URL("/kit/spec.md", site).href}), [a web page](${new URL("/sdk/page.md", site).href}).`,
        `- [What a view can do](${new URL("/kit/features.md", site).href}).`,
        "",
      ].join("\n"),
  },
  // What a view can do (src/lib/gallery.js), each with what of it there is over Kitty graphics.
  {
    path: "kit/features",
    words: "What a view can do",
    group: "Learn",
    first: true,
    description:
      "What a pencere view can do, on one page: pictures and PDFs, files, an editor, a browser, canvas, motion, sounds, haptics, the screen reader and commands, and what of each there is over Kitty graphics.",
    markdown: (site) =>
      [
        "# What a view can do",
        "",
        `What a page of the kit does in a terminal that hosts pencere. Over Kitty graphics, the app draws its view itself, and each says what of it there is there, as the table of ${new URL("/kit/other-terminals.md", site).href} has it.`,
        "",
        ...gallery().map((card) => {
          // A link to the Markdown of the page, where the page has one.
          const to = (link) => {
            const [path, at = ""] = link.slice(1).split("#");
            const md =
              MARKDOWN.some((page) => page.path === path) || path.startsWith("kit/elements/");
            return new URL(`/${path}${md ? ".md" : ""}${at ? `#${at}` : ""}`, site).href;
          };
          const who = card.program ? "the program and the page" : "the page";
          const sides = card.languages
            ? ` The program's side: ${card.languages.map(([name, link]) => `[${name}](${to(link)})`).join(", ")}.`
            : "";
          const kitty =
            card.kitty.works === "yes" ? "." : `. ${card.kitty.says.map(words).join(" ")}`;
          return `- [${card.name}](${to(card.href)}) (${who}): ${card.says}${sides} Over Kitty graphics: ${card.kitty.works}${kitty}`;
        }),
        "",
      ].join("\n"),
  },
  ...catalog.elements
    .filter((element) => !PAGES.some((page) => page.path === elementPath(element.name)))
    .map((element) => ({
      path: elementPath(element.name),
      words: element.name,
      group: "The page",
      description: words(element.doc),
      markdown: (site) =>
        [
          `# ${element.name}`,
          "",
          `\`${element.constructor}\`: ${words(element.doc)}`,
          ...(element.demo?.says ? ["", words(element.demo.says)] : []),
          ...(element.demo?.code ? ["", "```lua", element.demo.code.trim(), "```"] : []),
          ...(element.more ?? []).flatMap((more) =>
            more.code
              ? [
                  ...(more.says ? ["", words(more.says)] : []),
                  "",
                  "```lua",
                  more.code.trim(),
                  "```",
                ]
              : [],
          ),
          "",
          "---",
          "",
          `This is the element \`${element.name}\` of the kit, as ${new URL(`/${elementPath(element.name)}`, site).href} shows it.`,
          "",
        ].join("\n"),
    })),
  // The reference of the Lua library, as types/program.luau says each function where it is defined.
  {
    path: "sdk/lua/reference",
    words: "The Lua reference",
    group: "The program",
    description:
      "Every function, option, handle and failure code of the library a pencere app written in Lua has, with whether it waits and what it raises.",
    markdown: () => {
      const { intro } = reference();
      // By the modules an app names, as the pages are: a module's functions, its values, its types.
      const parts = modules().modules;
      const raises = (errors) =>
        errors
          .map((error) => ` Raises \`${error.kind}\`${error.says ? `: ${error.says}` : ""}.`)
          .join("");
      const marks = (entry) =>
        `${entry.yields ? " Waits." : ""}${entry.blocks ? " Holds the app." : ""}`;
      return [
        "# The Lua reference",
        "",
        `${intro.lead} Every function, option, handle and failure code, as ${REFERENCE} says each where it is defined.`,
        ...parts.flatMap((part) => [
          "",
          `## ${part.name}`,
          "",
          ...part.functions.map((fn) =>
            `- \`${fn.signature}\`${fn.says ? `: ${fn.says}` : ":"}${marks(fn)}${raises(fn.errors)}`.replace(
              /\s+/g,
              " ",
            ),
          ),
          ...part.values.map((value) =>
            `- \`${value.name}: ${value.type}\`${value.says ? `: ${value.says}` : ""}`.replace(
              /\s+/g,
              " ",
            ),
          ),
          ...part.types.flatMap((type) => [
            "",
            `### ${type.name}`,
            "",
            ...(type.says ? [type.says, ""] : []),
            ...(type.kind === "alias" ? [`\`${type.alias}\``, ""] : []),
            ...(type.kind === "union"
              ? [type.values.map((value) => `\`${value}\``).join(", "), ""]
              : []),
            ...(type.kind === "record"
              ? type.fields.map((field) =>
                  `- \`${field.name}: ${field.type}\`${field.says ? `: ${field.says}` : ""}${marks(field)}${raises(field.errors)}`.replace(
                    /\s+/g,
                    " ",
                  ),
                )
              : []),
          ]),
        ]),
        "",
      ].join("\n");
    },
  },
  // The test API, as api.lua describes each function where it is defined.
  {
    path: "kit/test-api",
    words: "The test API",
    group: "The program",
    description:
      "Every function a test of a pencere app can call, each as it is described where it is defined.",
    markdown: (site) =>
      [
        "# The test API",
        "",
        `What a test file can call once it has \`require("pencere.test")\`, as ${API} describes each where it is defined. How a test is written is in ${new URL("/kit/command.md#testing-an-app", site).href}.`,
        ...testApi().flatMap((group) => [
          "",
          `## ${group.name}`,
          "",
          ...group.entries.map((entry) => `- \`${entry.call}\`: ${entry.says}`),
        ]),
        "",
      ].join("\n"),
  },
  ...catalog.components.map((component) => ({
    path: `kit/components/${component.name}`,
    words: component.name,
    group: "Components",
    description: words(component.summary),
    markdown: (site) =>
      [
        `# ${component.name}`,
        "",
        ...[component.doc].flat().flatMap((paragraph) => [words(paragraph), ""]),
        ...(component.demo?.code ? ["```lua", component.demo.code.trim(), "```", ""] : []),
        "---",
        "",
        `This is the component \`${component.name}\` of \`@pencere/ui\`, written in ${REPO}/blob/main/${component.source.file}#L${component.source.line}, as ${new URL(`/kit/components/${component.name}`, site).href} shows it.`,
        "",
      ].join("\n"),
  })),
];
