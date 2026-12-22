/**
 * How the program is brought back after a restart: the Program Resume Protocol (`OSC 7577`,
 * https://www.superlogical.com/rex/docs/build/program-resume).
 *
 * A terminal that can start a program again gives its first process a secret, `OSC7577_TOKEN`. The
 * program signs a report of the command that brings it back with it and writes the report to the
 * terminal, which keeps the last one and starts it after a restart. The first `serve` of a process
 * takes the token out of the environment, so that what the program starts from then on cannot
 * report in its place, and a `serve` tells the terminal while its view is up ({@link Told}). The
 * command is the one that started the program unless it names another (`ViewControl.resumeWith`).
 * A program that has no token says nothing.
 */

import { realpathSync } from "node:fs";
import { isatty } from "node:tty";

import { sha256 } from "./bundle.js";
import { toBase64, utf8Bytes } from "./bytes.js";
import { runtime } from "./terminal.js";
import type { Runtime } from "./terminal.js";

/** The variable a terminal gives its token in. */
const TOKEN_VARIABLE = "OSC7577_TOKEN";
/**
 * The most bytes of a report, framing included, and the most arguments: what every terminal has to
 * take. A longer one could be refused unheard, and the command before it would stand.
 */
const MAX_BYTES = 2048;
const MAX_ARGUMENTS = 64;
/** The pairs of the report that takes the command back. */
export const CLEAR = "clear=1";
/**
 * What a value of a report cannot hold: a control character, a replacement character (which stands
 * for bytes that were no text) and half a surrogate pair.
 */
const UNSAYABLE = /[\u0000-\u001f\u007f-\u009f\ufffd\p{Surrogate}]/u;

/**
 * What the program wants told: the command that started it (`undefined`), another with the
 * directory the program was in when it named it, or (`false`) that it is not to be brought back.
 */
export type Wish = Named | false | undefined;

/** A command the program names. */
export interface Named {
  readonly argv: readonly string[];
  readonly cwd: string | undefined;
}

/** What the reports of a process are made with. */
export interface Origin {
  readonly token: string;
  readonly pid: number;
  /** The command that started the program, where the runtime can tell it, and the directory it was started in. */
  readonly argv: readonly string[] | undefined;
  readonly cwd: string | undefined;
}

/** What of a process its {@link Origin} is read from; a test lends another. */
export interface Source {
  runtime: Runtime;
  env: Record<string, string | undefined>;
  argv: readonly string[];
  execArgv: readonly string[];
  execPath: () => string;
  /** The file a path leads to, its links followed. */
  realPath: (path: string) => string;
  cwd: () => string;
  pid: number;
  /** Whether the program's input and output are both a terminal. */
  tty: () => boolean;
  /** Deno's: whether this is an executable of its own (`deno compile`). */
  standalone: boolean;
  /** Node's: whether this is a single executable application. */
  sea: boolean;
}

/** `value()`, or `undefined` where the runtime does not let the program ask (Deno without `--allow-read`). */
function ask<T>(value: () => T): T | undefined {
  try {
    return value();
  } catch {
    return undefined;
  }
}

/** The directory the program is in, where it can be told. */
export const directoryNow = (cwd: () => string = () => process.cwd()): string | undefined =>
  ask(cwd);

/**
 * `path` as `PATH` names it, where that is a link to it: a package manager's link stays where an
 * update moves the file it leads to.
 */
function byItsName(source: Source, path: string): string {
  // Deno asks the person for what it was not allowed to read.
  if (source.runtime === "deno") return path;
  const target = ask(() => source.realPath(path));
  if (target === undefined) return path;
  const name = path.slice(path.lastIndexOf("/") + 1);
  for (const directory of (source.env["PATH"] ?? "").split(":")) {
    if (!directory.startsWith("/")) continue;
    const link = `${directory.replace(/\/+$/, "")}/${name}`;
    if (ask(() => source.realPath(link)) === target) return link;
  }
  return path;
}

/** The command that started the program of `source`. */
function startedBy(source: Source): string[] | undefined {
  const { argv, runtime } = source;
  const path = ask(source.execPath);
  if (path === undefined) return undefined;
  const own = byItsName(source, path);
  if (runtime === "deno") {
    // Deno does not say what a script was allowed to do when it was run: only an executable of its
    // own names itself whole.
    return source.standalone ? [own, ...argv.slice(2)] : undefined;
  }
  // An executable of `bun build --compile` names a file inside itself for its script, and one of
  // Node's names itself a second time.
  if (source.sea || (runtime === "bun" && /^(compiled:\/\/|\/\$bunfs\/)/.test(argv[1] ?? ""))) {
    return [own, ...argv.slice(2)];
  }
  return [own, ...source.execArgv, ...argv.slice(1)];
}

/**
 * The origin of the reports of `source`, its token taken out of its environment. `undefined` where
 * there is no token, and where the program's input or output is no terminal: it is part of a
 * pipeline, which its command alone does not bring back.
 */
export function takeOrigin(source: Source): Origin | undefined {
  const token = source.env[TOKEN_VARIABLE];
  if (token === undefined) return undefined;
  delete source.env[TOKEN_VARIABLE];
  if (token === "" || !source.tty()) return undefined;
  return { token, pid: source.pid, argv: startedBy(source), cwd: directoryNow(source.cwd) };
}

/** What Deno's global says that nothing else does. */
interface DenoGlobal {
  build?: { standalone?: boolean };
  permissions?: { querySync?(of: { name: "env"; variable: string }): { state: string } };
}

/** Whether this process is a single executable application of Node's (an older Node cannot say). */
function singleExecutable(): boolean {
  const builtin = (process as { getBuiltinModule?: (id: string) => unknown }).getBuiltinModule;
  const sea = builtin?.("node:sea") as { isSea?: () => boolean } | undefined;
  return sea?.isSea?.() === true;
}

/** This process, or `undefined` where the program may not read the token (Deno without `--allow-env`). */
function thisProcess(): Source | undefined {
  const deno = (globalThis as { Deno?: DenoGlobal }).Deno;
  // Deno asks the person for a permission it was not given; a token is not worth a question.
  if (runtime === "deno") {
    const asked = { name: "env", variable: TOKEN_VARIABLE } as const;
    if (deno?.permissions?.querySync?.(asked).state !== "granted") return undefined;
  }
  return {
    runtime,
    env: process.env,
    argv: process.argv,
    execArgv: process.execArgv,
    execPath: () => process.execPath,
    realPath: (path) => realpathSync(path),
    cwd: () => process.cwd(),
    pid: process.pid,
    // Asked of the descriptors: making `process.stdin` for a pipe would stop its reads blocking.
    tty: () => isatty(0) && isatty(1),
    standalone: deno?.build?.standalone === true,
    sea: runtime === "node" && singleExecutable(),
  };
}

let taken = false;
let origin: Origin | undefined;

/** The origin of this process's reports, made the first time it is asked for. */
export function systemOrigin(): Origin | undefined {
  if (!taken) {
    taken = true;
    const source = thisProcess();
    origin = source === undefined ? undefined : takeOrigin(source);
  }
  return origin;
}

/** `text` as a value of a report. */
const value = (text: string): string => toBase64(utf8Bytes(text));

/**
 * The `argv` and `cwd` pairs of the command `argv`, run in `cwd`. `undefined` for one the protocol
 * cannot say, or that a terminal does not have to take.
 */
export function command(argv: readonly string[], cwd: string | undefined): string | undefined {
  if (argv.length > MAX_ARGUMENTS) return undefined;
  const directory = cwd?.startsWith("/") === true ? cwd : undefined;
  const [first, ...rest] = argv;
  if (first === undefined || first === "" || first.startsWith("-")) return undefined;
  let program = first;
  // A path from the directory the program is in is none from where it will be started.
  if (first.includes("/") && !first.startsWith("/")) {
    if (directory === undefined) return undefined;
    program = `${directory.replace(/\/+$/, "")}/${first.replace(/^(\.\/+)+/, "")}`;
  }
  const words = [program, ...rest];
  if (words.some((word) => UNSAYABLE.test(word))) return undefined;
  const pairs = `argv=${words.map(value).join(",")}`;
  // A directory that cannot be said is left out: the terminal reads the process's own.
  if (directory === undefined || UNSAYABLE.test(directory)) return pairs;
  return `${pairs}:cwd=${value(directory)}`;
}

/**
 * The report of `pairs` by the process `pid` at `time`, or the one that takes the command back
 * where it would be longer than a terminal has to take.
 */
export function report(token: string, pid: number, time: number, pairs: string): string {
  const signed = (pairs: string): string => {
    const body = `pid=${pid}:time=${time}:${pairs}`;
    return `\x1b]7577;${body}:mac=${sha256(utf8Bytes(`${body}:${token}`))}\x1b\\`;
  };
  const text = signed(pairs);
  // Every character of a report is ASCII: its length is its bytes.
  return text.length > MAX_BYTES ? signed(CLEAR) : text;
}

/**
 * The pairs that say what `wish` asks: {@link CLEAR} for a command that cannot be reported, so that
 * an earlier one is not brought back in its place; `undefined` where there is nothing to say (the
 * runtime cannot tell the command that started the program).
 */
function pairsOf(origin: Origin, wish: Wish): string | undefined {
  if (wish === false) return CLEAR;
  if (wish !== undefined) return command(wish.argv, wish.cwd) ?? CLEAR;
  if (origin.argv === undefined) return undefined;
  return command(origin.argv, origin.cwd) ?? CLEAR;
}

/** The report of `pairs` made now. */
const signedNow = (origin: Origin, pairs: string): string =>
  report(origin.token, origin.pid, Math.floor(Date.now() / 1000), pairs);

/** What the terminal has been told, so that a report is written when there is something new. */
export class Told {
  #pairs: string | undefined;
  #ended = false;

  /**
   * The report to write for `wish`: where it says something new, or, with `again`, in any case (a
   * view is shown anew, or the terminal was given to the shell meanwhile).
   */
  tell(origin: Origin, wish: Wish, again: boolean): string | undefined {
    const pairs = pairsOf(origin, wish);
    if (pairs === undefined || (!again && pairs === this.#pairs)) return undefined;
    this.#pairs = pairs;
    return signedNow(origin, pairs);
  }

  /**
   * The report for what was asked and not told while no view was up to tell it over, the program
   * leaving: only where the terminal has been told something.
   */
  catchUp(origin: Origin, wish: Wish): string | undefined {
    if (this.#pairs === undefined || this.#ended) return undefined;
    return this.tell(origin, wish, false);
  }

  /** The person ended the program: the report that takes back the command told, if one was. */
  end(origin: Origin): string | undefined {
    this.#ended = true;
    if (this.#pairs === undefined || this.#pairs === CLEAR) return undefined;
    this.#pairs = CLEAR;
    return signedNow(origin, CLEAR);
  }
}
