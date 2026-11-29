// The site for a program or a model that reads it (llmstxt.org): what pencere is, in the README's
// words, and each page that shows a document of the repository, as Markdown, under the part of the
// site's map it is in (src/docs.js). A page with no part of its own is in its parent page's; one with
// neither is under "Optional", which a reader may leave out.
import { PAGES } from "../docs.js";
import { CATALOGUE, MARKDOWN, markdownPath } from "../lib/markdown.js";
import { paragraphs, read } from "../lib/repo.js";

const groupOf = (page) =>
  page.group ??
  PAGES.filter((other) => other.group && page.path.startsWith(`${other.path}/`)).sort(
    (a, b) => b.path.length - a.path.length,
  )[0]?.group ??
  "Optional";

export const GET = ({ site }) => {
  const readme = read("README.md");
  const opening = paragraphs(readme.slice(0, readme.indexOf("\n## "))).find(
    (words) => !words.startsWith("#"),
  );
  if (!opening)
    throw new Error(
      "README.md: no paragraph before its first section, for llms.txt to say what pencere is.",
    );
  const groups = new Map();
  for (const page of MARKDOWN) {
    const group = groupOf(page);
    if (!groups.has(group)) groups.set(group, []);
    const said = page.description ? `: ${page.description}` : "";
    // A page with no words of its own on what it is (an element's) is named with its parent's.
    const parent = page.description
      ? undefined
      : PAGES.filter((other) => page.path.startsWith(`${other.path}/`)).sort(
          (a, b) => b.path.length - a.path.length,
        )[0];
    const name = parent ? `${parent.words}: ${page.words}` : page.words;
    groups.get(group).push(`- [${name}](${new URL(markdownPath(page), site).href})${said}`);
  }
  // The pages made of the catalogue: the elements with the page's other topics, the components after
  // the library's modules.
  // The pages a reader starts from stand first in their part, in their order.
  for (const page of CATALOGUE.filter((each) => each.first).toReversed()) {
    if (!groups.has(page.group)) groups.set(page.group, []);
    groups
      .get(page.group)
      .unshift(`- [${page.words}](${new URL(`/${page.path}.md`, site).href}): ${page.description}`);
  }
  for (const page of CATALOGUE.filter((each) => !each.first)) {
    if (!groups.has(page.group)) groups.set(page.group, []);
    groups
      .get(page.group)
      .push(`- [${page.words}](${new URL(`/${page.path}.md`, site).href}): ${page.description}`);
  }
  // "Optional" comes last, as llms.txt has it.
  // The components follow the library they are of.
  const named = [...groups.keys()].filter((group) => group !== "Components");
  named.splice(named.indexOf("Library") + 1, 0, "Components");
  const order = named.sort((a, b) => (a === "Optional") - (b === "Optional"));
  const text = [
    "# pencere",
    "",
    `> ${opening.replace(/\s*\n\s*/g, " ")}`,
    "",
    `Each link is a page of ${new URL("/", site).href} as Markdown, read from the documents of the repository. Writing an app needs the parts from Learn to The program; For terminals is for making a terminal host pencere.`,
    ...order.flatMap((group) => ["", `## ${group}`, "", ...groups.get(group)]),
    "",
  ].join("\n");
  return new Response(text, { headers: { "Content-Type": "text/plain; charset=utf-8" } });
};
