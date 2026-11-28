// A reading of a page shown in a document is a copy of a reading the kit keeps of its own (a golden,
// kit/drive/src/goldens/, written again by PENCERE_BLESS=1): the paragraph before the block links to
// the file, and the block of `text` after it is the file's part "== agent", as it is now. A golden
// that changes and a document that keeps the old reading stop the build (scripts/check.mjs).
import { posix } from "node:path";

// A link to a golden, the rest of its paragraph, a blank line, and the block of text that follows.
const SHOWN =
  /\]\(([^)\s]*goldens\/[a-z0-9-]+\.txt)\)[^\n]*(?:\n[^\n]+)*\n\n```text\n([\s\S]*?)\n```/g;

/** The part "== agent" of a golden: its lines after that one, up to the next part or the end. */
export function agentPart(golden) {
  const lines = golden.split("\n");
  const at = lines.indexOf("== agent");
  if (at < 0) return undefined;
  const rest = lines.slice(at + 1);
  const end = rest.findIndex((line) => line.startsWith("== "));
  return (end < 0 ? rest : rest.slice(0, end)).join("\n").trimEnd();
}

/** What is wrong with the readings the documents show, a line each; `files` is a map of path to text, `read` gives a file of the repository or nothing. */
export function goldenProblems(files, read) {
  const wrong = [];
  for (const [file, text] of files) {
    if (!file.endsWith(".md")) continue;
    for (const [, link, shown] of text.matchAll(SHOWN)) {
      const path = posix.normalize(posix.join(posix.dirname(file), link));
      const golden = read(path);
      const part = golden === undefined ? undefined : agentPart(golden);
      if (golden === undefined)
        wrong.push(`${file}: shows a reading of ${path}, and the repository has no such file`);
      else if (part === undefined)
        wrong.push(`${file}: shows a reading of ${path}, which has no part "== agent"`);
      else if (shown.trimEnd() !== part)
        wrong.push(
          `${file}: the reading shown after the link to ${path} is no longer its part "== agent": copy that part into the block again`,
        );
    }
  }
  return wrong;
}
