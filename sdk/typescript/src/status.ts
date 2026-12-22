/**
 * What a program tells its terminal about itself outside the messages of its view (§7.3): what the
 * view shows (`OSC 2`) and what the program is doing (`OSC 7501`). The program says it with
 * `ViewControl` and its page with the calls `pencere.title` and `pencere.status`; both are held in
 * {@link Words}, and {@link Told} is what of it the terminal has, so that only what changed is
 * written and what has to be taken back on the way out is known.
 */

import { toBase64, utf8Bytes, utf8Length } from "./bytes.js";
import type { Status, StatusState } from "./page/index.js";
import type { Wish } from "./resume.js";

export type { Status, StatusState };

/** Saves the terminal's title on its stack, and gives it back (xterm's window operations). */
export const SAVE_TITLE = "\x1b[22;2t";
export const RESTORE_TITLE = "\x1b[23;2t";

// The limits of `OSC 7501`, as the terminals that read it hold a report to them: a report that
// breaks one is dropped whole, so a text is cut and an id is held to them here.
/** The bytes of a `title`, decoded. The title of `OSC 2` is cut to the same. */
export const MAX_TITLE = 192;
export const MAX_ID = 128;
export const MAX_SEGMENT = 32;
export const MAX_DEPTH = 8;
export const MAX_APP = 32;
/** The records a terminal keeps; a page does not open one past them. */
export const MAX_RECORDS = 256;

const STATES: ReadonlySet<string> = new Set(["idle", "working", "blocked", "done", "error"]);

/** A state that says the program is still there: taken back when it leaves; a result is not. */
const live = (state: StatusState): boolean =>
  state === "idle" || state === "working" || state === "blocked";

/** A state that says something is under way, which a page that is gone cannot finish. */
const underWay = (state: StatusState): boolean => state === "working" || state === "blocked";

/**
 * Without what a terminal would act on or a person could not see: control characters, the line and
 * paragraph separators, and the format characters but the joiners and the direction marks
 * (U+200C to U+200F), which text needs.
 */
const HOSTILE = /(?![\u200c-\u200f])[\p{Cc}\p{Cf}\u2028\u2029]/gu;

/** `text` cleaned, without the blanks at its ends and at most `most` bytes; `undefined` when nothing is left. */
function clean(text: string, most: number): string | undefined {
  let kept = "";
  let bytes = 0;
  for (const char of text.replace(HOSTILE, "")) {
    bytes += utf8Length(char);
    if (bytes > most) break;
    kept += char;
  }
  kept = kept.trim();
  return kept === "" ? undefined : kept;
}

/** `id` within the protocol's limits; empty is the program's own record. */
function heldId(id: string): string {
  let held = "";
  const segments = id
    .split("/")
    .map((segment) => segment.replace(/[^A-Za-z0-9_.+-]/g, "").slice(0, MAX_SEGMENT))
    .filter((segment) => segment !== "")
    .slice(0, MAX_DEPTH);
  for (const segment of segments) {
    const next = held === "" ? segment : `${held}/${segment}`;
    if (next.length > MAX_ID) break;
    held = next;
  }
  return held;
}

/** The status as it is held and told: cleaned and within the limits. */
function hold(status: Status): Status {
  const held: Status = { state: status.state };
  const { percent, text, id } = status;
  if (typeof percent === "number" && Number.isFinite(percent))
    held.percent = Math.round(Math.min(100, Math.max(0, percent)));
  const cleaned = typeof text === "string" ? clean(text, MAX_TITLE) : undefined;
  if (cleaned !== undefined) held.text = cleaned;
  const path = typeof id === "string" ? heldId(id) : "";
  if (path !== "") held.id = path;
  return held;
}

/** Whether the record `id` is one below `above`, which a `clear` of `above` takes with it. */
export function below(id: string, above: string): boolean {
  return above === "" ? id !== "" : id.startsWith(`${above}/`);
}

/** The title the terminal is told for what the view shows: `{program} · {shown}`, or the one there is. */
function titled(program: string | undefined, shown: string | undefined): string | undefined {
  const name = program === undefined ? undefined : clean(program, MAX_TITLE);
  const joined =
    name !== undefined && shown !== undefined ? `${name} \u00b7 ${shown}` : (name ?? shown);
  return joined === undefined ? undefined : clean(joined, MAX_TITLE);
}

/** The `app` of the reports of a program called `program`. */
function appName(program: string | undefined): string | undefined {
  const name = program?.replace(/[^A-Za-z0-9_.+-]/g, "").slice(0, MAX_APP);
  return name === "" ? undefined : name;
}

const idPair = (id: string): string => (id === "" ? "" : `:id=${id}`);

/** The payload of the report of `status`, which is held. */
function report(id: string, status: Status, app: string | undefined): string {
  let payload = `state=${status.state}${idPair(id)}`;
  if (status.percent !== undefined) payload += `:progress=${status.percent}`;
  if (app !== undefined) payload += `:app=${app}`;
  if (status.text !== undefined) payload += `:title=${toBase64(utf8Bytes(status.text))}`;
  return payload;
}

const statusText = (payload: string): string => `\x1b]7501;${payload}\x1b\\`;
const clearText = (id: string): string => statusText(`state=clear${idPair(id)}`);

/**
 * What the params of a `pencere.title` ask: `{ title }`, with `undefined` for the program's name
 * back. `undefined` where they ask neither, and the title is left as it is.
 */
export function readTitle(params: unknown): { title: string | undefined } | undefined {
  if (params === undefined || params === null) return { title: undefined };
  if (typeof params !== "object" || Array.isArray(params)) return undefined;
  const { title } = params as Record<string, unknown>;
  if (title === undefined || title === null) return { title: undefined };
  return typeof title === "string" ? { title } : undefined;
}

/**
 * What the params of a `pencere.status` say: `{ status }`, with `undefined` for taking back what
 * was said. `undefined` where they say neither.
 */
export function readStatus(params: unknown): { status: Status | undefined } | undefined {
  if (params === undefined || params === null) return { status: undefined };
  if (typeof params !== "object" || Array.isArray(params)) return undefined;
  const { state, percent, text, id } = params as Record<string, unknown>;
  if (state === undefined || state === null) return { status: undefined };
  if (typeof state !== "string" || !STATES.has(state)) return undefined;
  const status: Status = { state: state as StatusState };
  if (typeof percent === "number") status.percent = percent;
  if (typeof text === "string") status.text = text;
  if (typeof id === "string") status.id = id;
  return { status };
}

/** Who said a status. */
export type Speaker = "program" | "page";

/** The words for one id: the program's, and the page's where it spoke last. */
interface Spoken {
  program?: Status | undefined;
  page?: Status | undefined;
}

const stands = (record: Spoken): Status | undefined => record.page ?? record.program;

/** What has been said. */
export class Words {
  /** What the view shows, as last said; `said` alone is the program's name asked back. */
  #title: { said: string | undefined } | undefined;
  readonly #records = new Map<string, Spoken>();
  /** How the program is brought back after a restart, which is told beside these (`resume.ts`). */
  resume: Wish;

  name(shown: string | undefined): void {
    this.#title = { said: shown === undefined ? undefined : clean(shown, MAX_TITLE) };
  }

  /** Whether a title was said at all. */
  get named(): boolean {
    return this.#title !== undefined;
  }

  say(by: Speaker, status: Status | undefined): void {
    if (status !== undefined) {
      const held = hold(status);
      const id = held.id ?? "";
      // A page is not trusted with the program's memory.
      if (by === "page" && this.#records.size >= MAX_RECORDS && !this.#records.has(id)) return;
      const record = this.#records.get(id) ?? {};
      if (by === "program") {
        record.program = held;
        record.page = undefined;
      } else record.page = held;
      this.#records.set(id, record);
      return;
    }
    for (const [id, record] of this.#records) {
      record[by] = undefined;
      if (stands(record) === undefined) this.#records.delete(id);
    }
  }

  /** The page is gone: what it said was under way is not, and the program's word of the same stands again. */
  pageGone(): void {
    for (const [id, record] of this.#records) {
      if (record.page !== undefined && underWay(record.page.state)) record.page = undefined;
      if (stands(record) === undefined) this.#records.delete(id);
    }
  }

  /**
   * Lets go of the results the terminal has: they stay with it, and are no news for a view that
   * another `serve` shows.
   */
  settle(told: Told): void {
    for (const [id, record] of this.#records) {
      const state = stands(record)?.state;
      if (state !== undefined && !live(state) && told.hasResult(id)) this.#records.delete(id);
    }
  }

  /** The records that stand, in the order of their ids. */
  standing(): Array<[string, Status]> {
    return [...this.#records.keys()]
      .sort()
      .map((id) => [id, stands(this.#records.get(id) as Spoken) as Status]);
  }

  /** The title the terminal of a program called `program` is told, if anything was said. */
  title(program: string | undefined): string | undefined {
    return this.#title === undefined ? undefined : titled(program, this.#title.said);
  }

  /** The status that stands for `id` (empty is the program's own). */
  status(id: string): Status | undefined {
    const record = this.#records.get(id);
    return record === undefined ? undefined : stands(record);
  }
}

/** A word for the terminal: an escape sequence, and what it is about. */
export interface Word {
  tag: "save" | "title" | "restore" | "status" | "clear" | "resume";
  /** The record, for a `status` and a `clear`. */
  id: string;
  text: string;
}

/** What the terminal has been told, so that what changed is written and nothing twice. */
export class Told {
  #title: string | undefined;
  /** The title was saved on the terminal's stack and not given back. */
  #saved = false;
  /** By id: the state said, and the report. */
  readonly #statuses = new Map<string, { state: StatusState; report: string }>();

  /** What is to be written for the terminal to have `words`, of a program called `program`. */
  changes(words: Words, program: string | undefined): Word[] {
    const out: Word[] = [];
    if (words.named) this.#retitle(words.title(program), out);
    const app = appName(program);
    // What no longer stands is taken back first: a clear takes the records below too.
    for (const id of [...this.#statuses.keys()].sort()) {
      if (!this.#statuses.has(id) || words.status(id) !== undefined) continue;
      // Where a record below still stands, this one is put to rest and not cleared.
      if (words.standing().some(([other]) => below(other, id))) {
        this.#report(id, { state: "idle" }, app, out);
        continue;
      }
      out.push({ tag: "clear", id, text: clearText(id) });
      for (const other of this.#statuses.keys())
        if (other === id || below(other, id)) this.#statuses.delete(other);
    }
    for (const [id, status] of words.standing()) this.#report(id, status, app, out);
    return out;
  }

  #retitle(title: string | undefined, out: Word[]): void {
    if (title !== undefined && title !== this.#title) {
      if (!this.#saved) {
        this.#saved = true;
        out.push({ tag: "save", id: "", text: SAVE_TITLE });
      }
      out.push({ tag: "title", id: "", text: `\x1b]2;${title}\x1b\\` });
      this.#title = title;
    } else if (title === undefined && this.#saved) {
      out.push({ tag: "restore", id: "", text: RESTORE_TITLE });
      this.#saved = false;
      this.#title = undefined;
    }
  }

  #report(id: string, status: Status, app: string | undefined, out: Word[]): void {
    const payload = report(id, status, app);
    if (this.#statuses.get(id)?.report === payload) return;
    out.push({ tag: "status", id, text: statusText(payload) });
    this.#statuses.set(id, { state: status.state, report: payload });
  }

  /**
   * What takes back, on the way out of the terminal, what would go on saying the program is there:
   * its idle, working and blocked records. Results stay. The title is the caller's to give back
   * ({@link RESTORE_TITLE}), once the save of it has been written.
   */
  unsaid(): string {
    let out = "";
    const cleared: string[] = [];
    const ids = [...this.#statuses.keys()].sort();
    for (const id of ids) {
      const told = this.#statuses.get(id);
      if (told === undefined || !live(told.state)) continue;
      if (cleared.some((above) => below(id, above))) continue;
      // A `clear` would take a result below with it.
      const result = ids.some((other) => {
        const state = this.#statuses.get(other)?.state;
        return state !== undefined && !live(state) && below(other, id);
      });
      if (result) out += statusText(`state=idle${idPair(id)}`);
      else {
        out += clearText(id);
        cleared.push(id);
      }
    }
    return out;
  }

  /** Whether the terminal was told nothing that still stands with it. */
  get empty(): boolean {
    return this.#title === undefined && !this.#saved && this.#statuses.size === 0;
  }

  /** Whether the terminal has a result for `id`. */
  hasResult(id: string): boolean {
    const told = this.#statuses.get(id);
    return told !== undefined && !live(told.state);
  }

  /**
   * A view is asked for anew: the terminal may be another one, or have forgotten, so what is under
   * way is said once more. A result is not: it would be news again. What no longer stands in
   * `words` is still remembered, to be taken back.
   */
  anew(words: Words): void {
    this.#title = undefined;
    for (const [id, told] of this.#statuses)
      if (live(told.state) && words.status(id) !== undefined) this.#statuses.delete(id);
  }

  /** What {@link Told.unsaid} gives was written, and the title given back. */
  takenBack(): void {
    this.#title = undefined;
    this.#saved = false;
    for (const [id, told] of this.#statuses) if (live(told.state)) this.#statuses.delete(id);
  }
}
