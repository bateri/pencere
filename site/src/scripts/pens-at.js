// A pen's interface in every element with data-pen-at, laid out `data-wide` pixels wide (or at a
// fixed scale, `data-scale`) and brought to the element's size, so that panes side by side show their
// text at one size.
import { toppen } from "./pens/toppen.js";
import { dockerpen } from "./pens/dockerpen.js";
import { sqlpen } from "./pens/sqlpen.js";
import { textpen } from "./pens/textpen.js";
const MAKE = { toppen, dockerpen, sqlpen, textpen };
const places = [...document.querySelectorAll("[data-pen-at]")];
const fit = new ResizeObserver((entries) => {
  for (const { target: place } of entries) {
    const pane = place.firstElementChild;
    const w = place.clientWidth,
      h = place.clientHeight;
    if (!w) continue;
    const s = place.dataset.scale
      ? Number(place.dataset.scale)
      : w / Number(place.dataset.wide || 800);
    Object.assign(pane.style, {
      left: "0",
      top: "0",
      width: `${w / s}px`,
      height: `${h / s}px`,
      transform: `scale(${s})`,
    });
  }
});
for (const place of places) {
  const make = MAKE[place.dataset.penAt];
  if (!make) continue;
  const pane = document.createElement("div");
  pane.className = "pen-pane";
  pane.inert = true;
  const pen = make({ close() {} });
  pen.style.cssText = "left:0;top:0;width:100%;height:100%";
  pane.append(pen);
  place.append(pane);
  fit.observe(place);
}
