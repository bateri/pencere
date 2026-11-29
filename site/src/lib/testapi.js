// The test API (`require("pencere.test")`), as host/test/src/api.lua describes it where each function
// is defined: `-- ## A group` names the group the descriptions after it are in, and a description
// opens with how the function is called, then `): ` and what it does (`-- page:press(keys): …`), on
// as many comment lines as it takes. The runner's own test holds every function to a description
// (host/test/src/described.rs); the site shows them, grouped, and fails where one is not of that form.
import { read } from "./repo.js";

export const API = "host/test/src/api.lua";

// How a description opens: the module, `test(…)` or `test.name(…)`, a locator's or the page's
// function, or a matcher of `expect(…)`.
const OPENS = /^(?:test(?:\.[a-z_]+)?|locator:[a-z_]+|page:[a-z_]+|expect\([^)]*\):[a-z_]+)\(/;

/** The groups of the test API: [{ name, entries: [{ call, says }] }], the module's first, then the locator's, the page's and the expectations. */
export function testApi() {
  const groups = [];
  const lines = read(API).split("\n");
  let group = null;
  for (let at = 0; at < lines.length; at++) {
    const line = lines[at].trim();
    if (line.startsWith("-- ## ")) {
      const name = line.slice(6).trim();
      group = groups.find((each) => each.name === name);
      if (!group) groups.push((group = { name, entries: [] }));
      continue;
    }
    if (!line.startsWith("-- ") || !OPENS.test(line.slice(3))) continue;
    // The description and the comment lines that go on with it.
    let text = line.slice(3);
    while (at + 1 < lines.length) {
      const next = lines[at + 1].trim();
      if (!next.startsWith("-- ") || next.startsWith("-- ## ") || OPENS.test(next.slice(3))) break;
      text += ` ${next.slice(3)}`;
      at += 1;
    }
    const cut = text.indexOf("): ");
    if (cut < 0)
      throw new Error(
        `${API}:${at + 1}: "${text.slice(0, 60)}…" says how it is called but not, after "): ", what it does.`,
      );
    if (!group) throw new Error(`${API}:${at + 1}: a description before any "-- ## " group.`);
    group.entries.push({ call: text.slice(0, cut + 1), says: text.slice(cut + 3).trim() });
  }
  if (groups.every((each) => each.entries.length === 0))
    throw new Error(`${API}: no function is described.`);
  // A reader goes from the module to what it finds, to the page, to what is expected: a group stands
  // where most of its functions are called on, and groups of one kind keep the file's order.
  const RANK = ["test", "locator", "page", "expect"];
  const rank = (group) => {
    const counts = RANK.map(
      (receiver) => group.entries.filter((entry) => entry.call.startsWith(receiver)).length,
    );
    return counts.indexOf(Math.max(...counts));
  };
  return groups
    .filter((each) => each.entries.length > 0)
    .map((group, at) => ({ group, at }))
    .sort((a, b) => rank(a.group) - rank(b.group) || a.at - b.at)
    .map(({ group }) => group);
}
