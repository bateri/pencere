// What a view can do, gathered on one page (src/pages/kit/features.astro): a card for each thing,
// with the words that lead a reader to it, the page where it is said in full, whether the program
// takes part or the page does it alone, and what of it there is over Kitty graphics, where the app
// draws its view itself. That last is read from the table of the command's README ("What changes
// over Kitty graphics"), by the names of its rows: the site says nothing of it on its own, and a
// card that names a row the table no longer has stops the build.
import { section, table, rich } from "./repo.js";

const KITTY = ["cli/README.md", "What changes over Kitty graphics"];

// Where the program's side of a card is said, in each language: the files a program hands its page
// and takes from it.
const FILES = [
  ["Lua", "/sdk/lua#files-with-the-view"],
  ["TypeScript", "/sdk/typescript#files"],
  ["Rust", "/sdk/rust#files-with-the-view"],
];

// The cards, the most asked for first. `shot` is a picture of public/shots/ (made from demos/ by
// shots.sh); a card with none is a line of the list under the pictures. `corner`: where a cell is
// narrower than the picture, its top-left corner is shown at its own size, not the whole made small.
// `program`: the program takes part (it hands the page the file, or takes the one the person gave),
// and `languages` are where each language says how. `kitty`: the rows of the table the card is.
const CARDS = [
  {
    name: "Pictures and PDFs",
    says: "A page draws the files of its own and the ones its program hands it: a picture, or a PDF a page at a time.",
    href: "/kit/elements/image",
    program: true,
    languages: FILES,
    shot: "elements/image",
    kitty: ["Pictures and PDFs"],
  },
  {
    name: "An editor of text",
    says: "The terminal's own editor of text, which the page fills and marks.",
    href: "/kit/spec/editor",
    shot: "elements/editor",
    corner: true,
    kitty: ["The editor"],
  },
  {
    name: "Canvas",
    says: "Paths of the page's own, drawn in a box.",
    href: "/kit/spec/canvas",
    shot: "elements/canvas-effects",
    kitty: ["Canvas"],
  },
  {
    name: "Files given and saved",
    says: "A file dropped on the page, pasted or opened goes to the program, and one it gives is saved where the person chooses.",
    href: "/sdk/lua#files-with-the-view",
    program: true,
    languages: FILES,
    mark: "files",
    kitty: ["Opening and saving a file", "A file dropped or pasted on the page"],
  },
  {
    name: "A browser",
    says: "Web pages in a room of the page, which the page sends where it wants.",
    href: "/kit/spec/browser",
    mark: "browser",
    kitty: ["A browser"],
  },
  {
    name: "Motion",
    says: "A change of the page moves instead of jumping.",
    href: "/kit/spec/motion",
    mark: "motion",
    kitty: ["Motion"],
  },
  {
    name: "Sounds",
    says: "A click when a toggle flips, a chime when a result lands: the kit's sounds, or the page's own.",
    href: "/kit/spec/sounds",
    mark: "sound",
    kitty: ["Sounds"],
  },
  {
    name: "Haptics",
    says: "A tap of the trackpad under the finger when something clicks into place.",
    href: "/kit/spec/haptics",
    mark: "haptic",
    kitty: ["Vibration of the trackpad"],
  },
  {
    name: "The screen reader",
    says: "Each element says what it is and where it stands, so that the page is read as it looks.",
    href: "/kit/spec/accessibility",
    mark: "reader",
    kitty: ["The screen reader"],
  },
  {
    name: "Carrying out of the view",
    says: "An element dragged out of the page, into another application, takes what it carries with it.",
    href: "/kit/spec/commands#carrying",
    mark: "carry",
    kitty: ["Carrying out of the view"],
  },
  {
    name: "Commands",
    says: "What the page can be told to do, with its keys, where the person looks for what can be done.",
    href: "/kit/spec/commands",
    mark: "commands",
    kitty: ["Commands"],
  },
];

const WORKS = ["yes", "in part", "no"];

/** The cards of what a view can do, each with what the table says of it over Kitty graphics:
 * `works` ("yes", "in part" or "no") and `says`, the table's words for each of its rows. */
export function gallery() {
  const rows = table(section(...KITTY));
  if (rows.length === 0) throw new Error(`${KITTY.join(", ")}: the table is not there.`);
  const row = (name) => {
    const found = rows.find(([on]) => on === name);
    if (!found) throw new Error(`${KITTY.join(", ")}: the table has no row "${name}".`);
    const [, works, says] = found;
    if (!WORKS.includes(works))
      throw new Error(
        `${KITTY.join(", ")}, "${name}": works is ${WORKS.join(", ")}, not "${works}".`,
      );
    return { works, says: rich(says) };
  };
  return CARDS.map((card) => {
    const of = card.kitty.map(row);
    const works = of.every((each) => each.works === of[0].works) ? of[0].works : "in part";
    return { ...card, kitty: { works, says: of.map((each) => each.says) } };
  });
}
