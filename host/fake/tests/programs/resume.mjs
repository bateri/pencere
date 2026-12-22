// A program in a terminal that brings programs back: with `OSC7577_TOKEN` in its environment the SDK
// tells the terminal how the program is started again, and takes the token out before the program
// starts anything. Once its view is closed the program says what a child of it finds of the token,
// as `CHILD:…`.
//
//   node resume.mjs [named]
import { spawn } from "node:child_process";

import { bundleFromFiles, serve, ViewControl } from "@pencere/sdk";

const control = new ViewControl();
if (process.argv[2] === "named") control.resumeWith(["tool", "the place"]);

await serve({
  views: [
    {
      kind: "web",
      bundle: bundleFromFiles([
        { path: "index.html", data: new TextEncoder().encode("<!doctype html><p>resume\n") },
      ]),
    },
  ],
  program: "resume",
  control,
  calls: { ready: () => ({}) },
});

const script = 'printf %s "${OSC7577_TOKEN-none}"';

/** What a child of the program finds of the token. Bun hands `env` on only where it is told to. */
function childFinds() {
  if (typeof Deno !== "undefined") {
    const out = new Deno.Command("sh", { args: ["-c", script] }).outputSync().stdout;
    return new TextDecoder().decode(out);
  }
  return new Promise((resolve) => {
    const child = spawn("sh", ["-c", script], {
      env: process.env,
      stdio: ["ignore", "pipe", "inherit"],
    });
    let said = "";
    child.stdout.on("data", (chunk) => (said += chunk));
    child.on("close", () => resolve(said));
  });
}

process.stdout.write(`CHILD:${await childFinds()}\n`);
