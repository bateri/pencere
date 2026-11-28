// The pages of the site as Markdown, for a program or a model that reads them (src/pages/llms.txt.js
// lists them, src/pages/[...path].md.js serves each): what a page shows of a document of the
// repository, as the document writes it. Nothing is written here that the document does not say;
// the page's part of it is cut as the page cuts it (src/components/Numbered.astro), and its links go
// where the page's links go (src/lib/documents.js), to the Markdown of the page where there is one.
import { PAGES } from "../docs.js";
import { REPO } from "./code.js";
import { linker } from "./documents.js";
import { read } from "./repo.js";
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
