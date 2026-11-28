// The rule of scripts/goldens.mjs: a reading a document shows beside a link to a golden is the golden's
// part "== agent", and one that is not, a link to no file and a golden with no such part are each found.
import { describe, expect, it } from "vitest";
import { agentPart, goldenProblems } from "./goldens.mjs";

const GOLDEN = [
  "== person",
  "Save",
  "== agent",
  "focus: page",
  "items:",
  'abcdef  button "Save"',
  "",
].join("\n");
const shown = (reading) =>
  `# A topic\n\nThe dialog ([\`dialog.txt\`](../drive/src/goldens/dialog.txt), the kit's own):\n\n\`\`\`text\n${reading}\n\`\`\`\n`;
const read = (files) => (path) => files[path];

describe("goldens", () => {
  it("takes the part an agent reads, up to the next part", () => {
    expect(agentPart(GOLDEN)).toBe('focus: page\nitems:\nabcdef  button "Save"');
    expect(agentPart("== person\nSave\n")).toBeUndefined();
  });

  it("finds nothing wrong where the block is the golden's part", () => {
    const files = new Map([
      ["kit/spec/reading.md", shown('focus: page\nitems:\nabcdef  button "Save"')],
    ]);
    expect(goldenProblems(files, read({ "kit/drive/src/goldens/dialog.txt": GOLDEN }))).toEqual([]);
  });

  it("finds a block that the golden has changed under", () => {
    const files = new Map([
      ["kit/spec/reading.md", shown('focus: page\nitems:\nabcdef  button "Keep"')],
    ]);
    const [problem] = goldenProblems(files, read({ "kit/drive/src/goldens/dialog.txt": GOLDEN }));
    expect(problem).toMatch(
      /is no longer its part "== agent": copy that part into the block again/,
    );
  });

  it("finds a link to no file and a golden with no part for an agent", () => {
    const files = new Map([["kit/spec/reading.md", shown("focus: page")]]);
    expect(goldenProblems(files, read({}))[0]).toMatch(/the repository has no such file/);
    expect(
      goldenProblems(files, read({ "kit/drive/src/goldens/dialog.txt": "== person\nSave\n" }))[0],
    ).toMatch(/has no part "== agent"/);
  });
});
