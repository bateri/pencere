/**
 * What a program says of itself to its terminal (§7.3): the title of what its view shows and its
 * status, written between the frames of the view and taken back on the way out.
 */

import { readFileSync } from "node:fs";
import { describe, expect, it } from "vitest";

import { ViewControl } from "../src/control.js";
import { toWire } from "../src/json.js";
import {
  MAX_APP,
  MAX_DEPTH,
  MAX_ID,
  MAX_RECORDS,
  MAX_SEGMENT,
  MAX_TITLE,
  Told,
  Words,
  readStatus,
  readTitle,
} from "../src/status.js";
import { Rig, TOKEN, TOKEN_2, offers, shown, welcomePayload } from "./support.js";

const SAVE = "\x1b[22;2t";
const GIVEN_BACK = "\x1b[23;2t";
const LEFT = "\x1b[?1049l";

/** As the rig reads what is no frame: a byte is a character. */
const bytes = (text: string): string => Buffer.from(text).toString("latin1");
const title = (text: string): string => bytes(`\x1b]2;${text}\x1b\\`);
const report = (payload: string): string => `\x1b]7501;${payload}\x1b\\`;
const count = (text: string, wanted: string): number => text.split(wanted).length - 1;

interface Step {
  title?: string | null;
  status?: unknown;
  page?: unknown;
  page_gone?: boolean;
  no_view?: boolean;
  new_view?: boolean;
  writes: string;
}

interface Case {
  name: string;
  program: string | null;
  steps: Step[];
  leaves: string;
}

const fixture = JSON.parse(
  readFileSync(
    new URL("../../../spec/draft/fixtures/terminal/status.json", import.meta.url),
    "utf8",
  ),
) as { cases: Case[] };

describe("the words of the terminal (fixtures, the same bytes as the Rust library's)", () => {
  it.each(fixture.cases)("$name", ({ program, steps, leaves }) => {
    const words = new Words();
    const told = new Told();
    let saved = false;
    for (const step of steps) {
      if (step.title !== undefined) words.name(step.title ?? undefined);
      for (const [key, by] of [
        ["status", "program"],
        ["page", "page"],
      ] as const) {
        if (!(key in step)) continue;
        const read = readStatus(step[key] ?? undefined);
        expect(read).toBeDefined();
        words.say(by, read?.status);
      }
      if (step.page_gone === true) words.pageGone();
      if (step.new_view === true) told.anew(words);
      const written = step.no_view === true ? [] : told.changes(words, program ?? undefined);
      for (const word of written)
        if (word.tag === "save" || word.tag === "restore") saved = word.tag === "save";
      expect(written.map((word) => word.text).join("")).toBe(step.writes);
    }
    expect(told.unsaid() + (saved ? GIVEN_BACK : "")).toBe(leaves);
  });
});

describe("the limits", () => {
  it("are those of OSC 7501, and what is over them is cut", () => {
    expect([MAX_TITLE, MAX_ID, MAX_SEGMENT, MAX_DEPTH, MAX_APP]).toEqual([192, 128, 32, 8, 32]);
    expect(MAX_RECORDS).toBe(256);
    const full = new Words();
    for (let id = 0; id <= MAX_RECORDS; id++) full.say("page", { state: "done", id: `${id}` });
    expect(full.standing()).toHaveLength(MAX_RECORDS);
    // The program's own word is taken past what a page may open.
    full.say("program", { state: "done" });
    expect(full.status("")).toBeDefined();
    const words = new Words();
    words.say("program", {
      state: "working",
      percent: 250,
      text: "é".repeat(200),
      id: `${"x".repeat(40)}/a b//c`,
    });
    const id = `${"x".repeat(32)}/ab/c`;
    expect(words.status(id)).toEqual({
      state: "working",
      percent: 100,
      text: "é".repeat(96),
      id,
    });
    words.say("program", { state: "idle", id: "a/".repeat(20) });
    expect(words.status("a/a/a/a/a/a/a/a")).toBeDefined();
    words.name("a\x1b]2;x\x07b\u202e");
    expect(words.title("p\u202een")).toBe("pen · a]2;xb");
    words.name("t".repeat(300));
    expect(words.title(undefined)).toHaveLength(192);
  });

  it("reads the params of a page as the Rust library does", () => {
    expect(readStatus(undefined)).toEqual({ status: undefined });
    expect(readStatus({})).toEqual({ status: undefined });
    expect(readStatus({ state: "clear" })).toBeUndefined();
    expect(readStatus([1])).toBeUndefined();
    expect(readStatus({ state: "working", text: 7 })).toEqual({ status: { state: "working" } });
    expect(readTitle(undefined)).toEqual({ title: undefined });
    expect(readTitle({ title: "a" })).toEqual({ title: "a" });
    expect(readTitle({ title: 3 })).toBeUndefined();
    expect(readTitle("a")).toBeUndefined();
  });
});

const working = { state: "working" } as const;

describe("serve", () => {
  it("writes what was said before the view after the open, once, and takes it back on the way out", async () => {
    const rig = new Rig();
    const control = new ViewControl();
    control.title("photos");
    control.status({ state: "working", percent: 42, text: "Copying" });
    await shown(rig, { control, program: "test" });
    const status = report("state=working:progress=42:app=test:title=Q29weWluZw==");
    const text = rig.text();
    expect(text).toContain(SAVE + title("test · photos") + status);
    const open = rig.written.findIndex((w) => w.type === "message" && w.message.kind === "open");
    const said = rig.written.findIndex((w) => w.type === "text" && w.text.includes(SAVE));
    expect(said).toBeGreaterThan(open);

    control.title("photos");
    control.status({ state: "working", percent: 42, text: "Copying" });
    control.status({ state: "done", id: "copy" });
    await rig.settle();
    expect(count(rig.text(), status)).toBe(1);
    expect(count(rig.text(), "\x1b]2;")).toBe(1);

    rig.process.emit("exit", 0);
    await rig.settle();
    const end = rig.text();
    // The root has a result below it: it is put to rest, so that a clear does not take that.
    const rest = end.lastIndexOf(report("state=idle"));
    const back = end.lastIndexOf(GIVEN_BACK);
    expect(rest).toBeGreaterThan(0);
    expect(back).toBeGreaterThan(rest);
    expect(end.lastIndexOf(LEFT)).toBeGreaterThan(back);
    expect(end).not.toContain("state=clear");
  });

  it("writes a result said the moment before it leaves", async () => {
    const rig = new Rig();
    const control = new ViewControl();
    await shown(rig, { control, program: "test" });
    control.status(working);
    control.status({ state: "done" });
    rig.process.emit("exit", 0);
    await rig.settle();
    expect(rig.text()).toContain(report("state=done:app=test"));
    expect(rig.text()).not.toContain("state=clear");
  });

  it("leaves the result the page's question stood over, and does not say it in another serve", async () => {
    const control = new ViewControl();
    const rig = new Rig();
    await shown(rig, { control, program: "test" });
    control.status({ state: "done" });
    rig.sayView({ call: { id: 1, method: "pencere.status", params: { state: "blocked" } } });
    await rig.nextJson();
    await rig.settle();
    rig.process.emit("exit", 0);
    await rig.settle();
    const end = rig.text();
    const done = end.lastIndexOf(report("state=done:app=test"));
    expect(done).toBeGreaterThan(end.lastIndexOf(report("state=blocked:app=test")));
    expect(end.slice(done)).not.toContain("state=clear");

    const again = new Rig();
    await shown(again, { control, program: "test" });
    again.process.emit("exit", 0);
    await again.settle();
    expect(again.text()).not.toContain("state=done");
  });

  it("puts a word between two frames of a large answer, never inside one", async () => {
    const rig = new Rig();
    const control = new ViewControl();
    await shown(rig, {
      control,
      program: "test",
      calls: {
        big: () => {
          let percent = 0;
          const timer = setInterval(() => {
            control.status({ state: "working", percent: percent++, id: "copy" });
            if (percent > 200) clearInterval(timer);
          }, 1);
          return "x".repeat(600_000);
        },
      },
    });
    rig.sayView({ call: { id: 1, method: "big" } });
    // The rig throws for a frame a word was written into.
    const answer = (await rig.nextJson()) as { response: { result: string } };
    expect(answer.response.result).toHaveLength(600_000);
    const last = report("state=working:id=copy:progress=100:app=test");
    for (let i = 0; i < 200 && !rig.text().includes(last); i++) await rig.settle();
    expect(rig.text()).toContain(last);
    expect(rig.errors).toEqual([]);
  });

  it("writes what the page says, and takes back what it left under way when the view goes", async () => {
    const rig = new Rig();
    const control = new ViewControl();
    await shown(rig, { control, program: "test" });
    control.status({ state: "working", percent: 40 });
    const copying = report("state=working:progress=40:app=test");
    rig.sayView({ call: { id: 1, method: "pencere.title", params: { title: "a.txt" } } });
    expect(await rig.nextJson()).toEqual({ response: { id: 1, result: {} } });
    rig.sayView({
      call: { id: 2, method: "pencere.status", params: { state: "blocked", text: "Q" } },
    });
    await rig.nextJson();
    await rig.settle();
    expect(rig.text()).toContain(title("test · a.txt"));
    expect(rig.text()).toContain(report("state=blocked:app=test:title=UQ=="));

    // The terminal starts the view anew: the page that asked is gone, so is its question.
    rig.say("welcome", welcomePayload(TOKEN_2, ["dismiss"], offers("web"), { restart: true }));
    const open = await rig.next("open");
    await rig.settle();
    const opened = rig.written.findIndex((w) => w.type === "message" && w.message === open);
    const after = rig.written
      .slice(opened)
      .flatMap((w) => (w.type === "text" ? [w.text] : []))
      .join("");
    expect(after).toContain(copying);
    expect(after).toContain(title("test · a.txt"));
    // The title is saved once.
    expect(count(rig.text(), SAVE)).toBe(1);
  });

  it("gives the title and the status back on ⌃Z and says them again when the view is back", async () => {
    const rig = new Rig();
    const control = new ViewControl();
    control.title("job");
    control.status(working);
    await shown(rig, { control, program: "test" });
    const atWork = report("state=working:app=test");
    expect(rig.text()).toContain(atWork);

    rig.process.emit("SIGTSTP");
    const dismiss = await rig.next("dismiss");
    rig.say("closed", toWire({ reason: "program" }), dismiss.id);
    const hello = await rig.next("hello");
    const stopped = rig.text();
    const cleared = stopped.lastIndexOf(report("state=clear"));
    const back = stopped.lastIndexOf(GIVEN_BACK);
    expect(cleared).toBeGreaterThan(0);
    expect(back).toBeGreaterThan(cleared);
    expect(stopped.lastIndexOf(LEFT)).toBeGreaterThan(back);

    rig.say("welcome", welcomePayload(TOKEN), hello.id);
    await rig.next("open");
    await rig.settle();
    expect(count(rig.text(), atWork)).toBe(2);
    expect(count(rig.text(), title("test · job"))).toBe(2);
    expect(count(rig.text(), SAVE)).toBe(2);
    rig.process.emit("exit", 0);
  });
});
