// @ts-check
import { existsSync } from "node:fs";
import { resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { defineConfig } from "astro/config";
import { theme } from "./src/lib/code.js";
import { repository } from "./scripts/watch.mjs";

// The sketches the site came from are kept beside it by whoever works on it (lab/), and are not in
// the repository. Where they are, they are shown while the site is watched; they are never built.
const lab = existsSync(fileURLToPath(new URL("./lab/lab.mjs", import.meta.url)))
  ? [(await import("./lab/lab.mjs")).lab()]
  : [];

// `npm run dev:mock`: @bateri/mockup is read from the folder beside the repository (MOCKUP_DIR) instead of the
// commit the lock file names, so a change made in the mockup shows on the page. Only while the site is watched:
// a build always takes the package, so a local state is never built into the site.
const mockup =
  process.env.MOCKUP_DIR && process.argv.includes("dev") ? resolve(process.env.MOCKUP_DIR) : null;

export default defineConfig({
  site: "https://pencere.dev",
  server: { port: 4823 },
  // The pages come out as kit/elements.html: a host of static files serves them at /kit/elements.
  build: { format: "file" },
  compressHTML: false,
  // The specification is Markdown, read from the repository as it is; its code takes the site's colours.
  // A block of Rust that a document marks for rustdoc ("rust,no_run": compiled, not run) is Rust.
  markdown: { shikiConfig: { theme, langAlias: { "rust,no_run": "rust" } } },
  // While the site is watched, a change to a file of the repository that a page shows is shown too.
  vite: {
    plugins: [repository()],
    ...(mockup
      ? {
          resolve: { alias: { "@bateri/mockup": mockup } },
          server: { fs: { allow: [fileURLToPath(new URL("..", import.meta.url)), mockup] } },
        }
      : {}),
  },
  integrations: lab,
});
