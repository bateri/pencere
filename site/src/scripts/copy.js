// Copying what a block of code or a command says (styles/copy.css). Without a script there is no button,
// and the text is selected by hand.

/** The button copies what `text` gives, and says for a moment that it did; where the browser will not
 * let a page write to the clipboard, it says to select the text instead. */
export function copies(button, text) {
  let back;
  button.addEventListener("click", async () => {
    clearTimeout(back);
    try {
      await navigator.clipboard.writeText(text());
      button.textContent = "Copied";
      back = setTimeout(() => (button.textContent = "Copy"), 1600);
    } catch {
      button.textContent = "Select it";
    }
  });
}

// Plain text is a tree of files, what a program printed, a grammar or a frame of the wire: there is
// nothing in it to paste, and it has no button, unless its page says that its blocks are there to be
// pasted (src/docs.js, `copy`: a prompt). A block of code or of commands has one on every page.
const PLAIN = new Set(["text", "plaintext", "txt"]);

/** Gives each block of code under `root` a button that copies it, in a column of its own beside the
 * lines: at the top, or, where the block is one line, at the end of the line. */
export function blocks(root = document) {
  for (const pre of root.querySelectorAll("pre.astro-code")) {
    if (PLAIN.has(pre.dataset.language ?? "") && !pre.closest("[data-copy-blocks]")) continue;
    const said = (pre.textContent ?? "").replace(/\n$/, "");
    const box = document.createElement("div");
    box.className = said.includes("\n") ? "copy" : "copy copy--line";
    pre.replaceWith(box);
    box.append(pre);
    const button = document.createElement("button");
    button.type = "button";
    button.className = "copy__button";
    button.textContent = "Copy";
    box.append(button);
    copies(button, () => said);
  }
}
