// The panes on the home page that show a program made with pencere. What is in one is the program's
// own interface drawn with real elements (the pens of @bateri/mockup), not a picture of it. A pane is
// still and takes no presses: nothing in it runs, and the card or the figure around it is what is
// read. An element asks for one with data-pen (the program's name) and data-show:
//
//   corner  on a program's card. The pane is 800 wide and near its real size, with a heading (the
//           program's mark, which the page sets in data-mark; its name, what it calls its view). Its top left corner is seen; it
//           runs off the card's right and bottom. The way the bateri landing page lists its pens.
//   whole   in the figure of a pane's three moments. The pane has no heading, since the figure
//           draws the terminal's tab over it, and is brought whole to the size of its place.
import { h } from "@bateri/mockup/pencere/kit.js";
import { toppen } from "@bateri/mockup/toppen/toppen.js";
import { dockerpen } from "@bateri/mockup/dockerpen/dockerpen.js";
import { sqlpen } from "@bateri/mockup/sqlpen/sqlpen.js";
import { textpen } from "@bateri/mockup/textpen/textpen.js";
import { pickpen } from "@bateri/mockup/pickpen/pickpen.js";
import { linearpen } from "@bateri/mockup/linearpen/linearpen.js";
import { lspen } from "@bateri/mockup/lspen/lspen.js";

const MAKE = { toppen, dockerpen, sqlpen, textpen, pickpen, linearpen, lspen };
// The state a pen starts in, one of its MOMENTS, where it has one the card is better for than the
// default: linearpen's default is an issue open over the whole pane, and its card shows the list.
// lspen has no default and its card shows its icons, the pictures of a folder, where a list would look like textpen's tree.
const MOMENT = { linearpen: "list", lspen: "icons" };

// A pane is laid out 800 wide (900 for toppen, below), a pen's middle layout. On a card 470 of that is seen, after a margin
// at the left and the top that goes with the card's width. toppen's middle layout runs to 900, and at
// 800 its Memory card has no room for "In use of 16.0 GiB" on one line: it is laid out 900 wide. lspen lays itself out
// for its moment's width (1280), not for its pane's: its pane is that wide, and the card sees the places and the first icons.
const WIDTH = { toppen: 900, lspen: 1280 };
const PANE = 800,
  SEEN = 470,
  LEFT = 0.075,
  TOP = 0.085,
  HEAD = 34;

const fit = new ResizeObserver((entries) => {
  for (const { target: place } of entries) {
    const pane = place.querySelector(".pen-pane");
    const w = place.clientWidth;
    if (!w) continue;
    if (place.dataset.show === "whole") {
      // In a narrow place the pane is laid out narrower, so that a pen takes its narrow layout
      // and its text is not brought down past reading.
      const wide = Math.min(PANE, Math.max(440, Math.round(w * 1.25)));
      const s = w / wide;
      Object.assign(pane.style, {
        left: "0",
        top: "0",
        width: `${wide}px`,
        height: `${Math.ceil(place.clientHeight / s)}px`,
        transform: `scale(${s.toFixed(4)})`,
      });
    } else {
      const left = Math.round(w * LEFT),
        top = Math.round(w * TOP);
      const s = (w - left) / SEEN;
      Object.assign(pane.style, {
        left: `${left}px`,
        top: `${top}px`,
        width: `${WIDTH[place.dataset.pen] ?? PANE}px`,
        height: `${Math.ceil((place.clientHeight - top) / s) + 40}px`,
        transform: `scale(${s.toFixed(4)})`,
      });
    }
  }
});

for (const place of document.querySelectorAll("[data-pen]")) {
  const name = place.dataset.pen;
  if (!MAKE[name]) continue;
  const whole = place.dataset.show === "whole";
  const pane = h(`<div class="pen-pane"></div>`);
  pane.inert = true;
  if (!whole) {
    pane.append(
      h(
        `<div class="pen-pane__head">${place.dataset.mark || ""}${place.dataset.place ? `<em>${place.dataset.place}</em>` : ""}<b>${name}</b><span>${place.dataset.title || ""}</span></div>`,
      ),
    );
  }
  const pen = MAKE[name]({ close() {} }, MOMENT[name]);
  const under = whole ? 0 : HEAD;
  pen.style.cssText = `left:0;top:${under}px;width:100%;height:calc(100% - ${under}px)`;
  pane.append(pen);
  place.append(pane);
  fit.observe(place);
}
