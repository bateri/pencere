/**
 * A file or a folder the page asks to open in the system's own application for it, with the call
 * `pencere.open` (§9.2): the program does it, on the machine it runs on. The terminal would be the
 * wrong one to ask, because a program of another machine could then have it start an application on
 * the person's.
 */

import { spawn } from "node:child_process";
import { existsSync } from "node:fs";
import { isAbsolute } from "node:path";

/** Why it was not opened: the code and the words of the call's error. */
export interface OpenRefused {
  code: string;
  message: string;
}

/** What sshd writes into the environment of a session. */
const SESSION = ["SSH_CONNECTION", "SSH_CLIENT", "SSH_TTY"];

/** The path the params name: `file` or `folder`, one of them, absolute. */
function pathOf(params: unknown): string | undefined {
  if (typeof params !== "object" || params === null) return undefined;
  const { file, folder } = params as { file?: unknown; folder?: unknown };
  const path = file ?? folder;
  if ((file ?? undefined) !== undefined && (folder ?? undefined) !== undefined) return undefined;
  return typeof path === "string" && isAbsolute(path) ? path : undefined;
}

/** The program that opens a file here. */
function systemOpener(): string {
  return process.platform === "darwin" ? "/usr/bin/open" : "xdg-open";
}

/**
 * Starts the system's application for what `params` name, unless the person is on another machine
 * than this one: an application started here would be on a screen they are not at. `undefined`
 * once it is started.
 */
export function openOutside(
  params: unknown,
  env: Readonly<Record<string, string | undefined>> = process.env,
  opener: string = systemOpener(),
): Promise<OpenRefused | undefined> {
  const path = pathOf(params);
  if (path === undefined) {
    return Promise.resolve({
      code: "invalid",
      message: "It takes the absolute path of a file or a folder.",
    });
  }
  if (SESSION.some((name) => (env[name] ?? "") !== "")) {
    return Promise.resolve({
      code: "unsupported",
      message: "The program runs on another machine.",
    });
  }
  if (!existsSync(path)) {
    return Promise.resolve({ code: "gone", message: "It is not there." });
  }
  return new Promise((resolve) => {
    // The path is absolute, so it is never read as one of the opener's options.
    const child = spawn(opener, [path], { detached: true, stdio: "ignore" });
    child.once("error", () => {
      resolve({
        code: "unsupported",
        message: "This machine has no program that opens files.",
      });
    });
    child.once("spawn", () => {
      child.unref();
      resolve(undefined);
    });
  });
}
