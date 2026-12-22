/**
 * What a program tells its terminal of how to bring it back (`OSC 7577`): the reports, what of the
 * process they are made from, and when `serve` writes them.
 */

import { spawnSync } from "node:child_process";
import { createHash } from "node:crypto";
import { readFileSync } from "node:fs";
import { describe, expect, it } from "vitest";

import { ViewControl } from "../src/control.js";
import { toWire } from "../src/json.js";
import { CLEAR, command, report, takeOrigin, Told } from "../src/resume.js";
import type { Origin, Source } from "../src/resume.js";
import { serveWith } from "../src/serve.js";
import type { ServeOptions, ServeResult } from "../src/serve.js";
import { DA_REPLY, Rig, TOKEN, TOKEN_2, options, welcomePayload } from "./support.js";

const SECRET = "dummy-token-replace-me";

/** The cases both program libraries write alike; the first four are the protocol's own. */
const fixture = JSON.parse(
  readFileSync(
    new URL("../../../spec/draft/fixtures/resume/reports.json", import.meta.url),
    "utf8",
  ),
) as {
  token: string;
  time: number;
  cases: { name: string; pid: number; argv: string[] | null; cwd: string | null; report: string }[];
};

const closed = (reason: string) => toWire({ reason });

const source = (more: Partial<Source> = {}): Source => ({
  runtime: "node",
  env: { OSC7577_TOKEN: SECRET },
  argv: ["/usr/bin/node", "/opt/tool/main.js", "a b"],
  execArgv: ["--no-warnings"],
  execPath: () => "/usr/bin/node",
  realPath: (path) => path,
  cwd: () => "/home/user",
  pid: 4242,
  tty: () => true,
  standalone: false,
  sea: false,
  ...more,
});

const origin = (): Origin => takeOrigin(source()) as Origin;

/** The bodies of the reports the program wrote, each checked against its `mac`. */
function reports(rig: Rig): string[] {
  return rig
    .text()
    .split("\x1b]7577;")
    .slice(1)
    .map((rest) => {
      const body = rest.slice(0, rest.indexOf("\x1b\\"));
      const [signed, mac] = body.split(":mac=") as [string, string];
      expect(mac).toBe(createHash("sha256").update(`${signed}:${SECRET}`).digest("hex"));
      return signed;
    });
}

/** What a report asks: its arguments, or `clear`. */
function asks(body: string): string[] | "clear" {
  const argv = /:argv=([^:]*)/.exec(body)?.[1];
  if (argv === undefined) {
    expect(body).toContain(":clear=1");
    return "clear";
  }
  return argv.split(",").map((word) => Buffer.from(word, "base64").toString());
}

const OWN = ["/usr/bin/node", "--no-warnings", "/opt/tool/main.js", "a b"];

/** `serve` on the rig, in a terminal that brings programs back, its view taken. */
async function running(
  rig: Rig,
  more: Partial<ServeOptions> = {},
): Promise<{ served: Promise<ServeResult> }> {
  const served = serveWith(options(more), { ...rig.environment(), resume: origin() });
  await view(rig, TOKEN);
  return { served };
}

/** Answers the program's `hello` and takes the view it opens. */
async function view(rig: Rig, token: string): Promise<void> {
  const hello = await rig.next("hello");
  rig.say("welcome", welcomePayload(token), hello.id);
  rig.sayBytes(DA_REPLY);
  const open = await rig.next("open");
  rig.say("need", toWire({ missing: [] }), open.id);
  await rig.settle();
}

describe("the reports", () => {
  it("are written byte for byte as the shared cases have them", () => {
    expect(fixture.cases.length).toBeGreaterThan(4);
    for (const { name, pid, argv, cwd, report: written } of fixture.cases) {
      const pairs = argv === null ? CLEAR : (command(argv, cwd ?? undefined) ?? CLEAR);
      expect(report(fixture.token, pid, fixture.time, pairs), name).toBe(written);
    }
  });
});

describe("what the reports are made from", () => {
  it("takes the token out of the environment, so that what the program starts does not have it", () => {
    const before = process.env["OSC7577_TOKEN"];
    process.env["OSC7577_TOKEN"] = SECRET;
    try {
      expect(takeOrigin(source({ env: process.env }))?.token).toBe(SECRET);
      const child = spawnSync("sh", ["-c", 'printf %s "${OSC7577_TOKEN-none}"']);
      expect(child.stdout.toString()).toBe("none");
    } finally {
      if (before === undefined) delete process.env["OSC7577_TOKEN"];
      else process.env["OSC7577_TOKEN"] = before;
    }
  });

  it("is nothing without a token, or with input or output that is no terminal", () => {
    // Without a token the descriptors are not so much as asked about.
    const unasked = (): boolean => {
      throw new Error("asked");
    };
    expect(takeOrigin(source({ env: {}, tty: unasked }))).toBeUndefined();
    const piped = source({ tty: () => false });
    expect(takeOrigin(piped)).toBeUndefined();
    expect(piped.env).toEqual({});
  });

  it("names the command that started the program as the runtime runs it", () => {
    expect(takeOrigin(source())?.argv).toEqual(OWN);
    // Deno does not say what a script was allowed to do: an executable of its own alone does.
    const deno = {
      runtime: "deno",
      argv: ["/bin/deno", "/src/main.ts", "x"],
      execArgv: [],
    } as const;
    expect(takeOrigin(source(deno))?.argv).toBeUndefined();
    const built = { ...deno, standalone: true, execPath: () => "/opt/bin/tool" };
    expect(takeOrigin(source(built))?.argv).toEqual(["/opt/bin/tool", "x"]);
    const bun = {
      runtime: "bun",
      argv: ["bun", "compiled://root/tool", "x"],
      execArgv: [],
      execPath: () => "/opt/bin/tool",
    } as const;
    expect(takeOrigin(source(bun))?.argv).toEqual(["/opt/bin/tool", "x"]);
    const sea = {
      sea: true,
      argv: ["/opt/bin/tool", "tool", "x"],
      execArgv: [],
      execPath: () => "/opt/bin/tool",
    } as const;
    expect(takeOrigin(source(sea))?.argv).toEqual(["/opt/bin/tool", "x"]);
  });

  it("names the runtime by the link PATH has, which an update moves along", () => {
    const moved = "/opt/pkg/node/1.0/bin/node";
    const brew = {
      env: { OSC7577_TOKEN: SECRET, PATH: "bin:/usr/bin:/opt/pkg/bin/" },
      execPath: () => moved,
      realPath: (path: string) => {
        if (path === moved || path === "/opt/pkg/bin/node") return moved;
        if (path === "/usr/bin/node") return path;
        throw new Error("no such file");
      },
    };
    expect(takeOrigin(source(brew))?.argv?.[0]).toBe("/opt/pkg/bin/node");
    const none = { ...brew, env: { OSC7577_TOKEN: SECRET, PATH: "/usr/bin" } };
    expect(takeOrigin(source(none))?.argv?.[0]).toBe(moved);
  });

  it("says on the way out what was asked and not told, and nothing after the person's end", () => {
    const told = new Told();
    const origin = takeOrigin(source()) as Origin;
    expect(told.catchUp(origin, false)).toBeUndefined();
    const named = { argv: ["tool", "dir"], cwd: "/srv" };
    expect(told.tell(origin, named, false)).toContain(":cwd=L3Nydg==:");
    expect(told.catchUp(origin, named)).toBeUndefined();
    expect(told.catchUp(origin, false)).toContain(":clear=1:");
    expect(told.tell(origin, named, false)).toBeDefined();
    expect(told.end(origin)).toContain(":clear=1:");
    expect(told.catchUp(origin, named)).toBeUndefined();
  });
});

describe("what serve tells the terminal of how to bring the program back", () => {
  it("says the command once the view is up and takes it back when the person closes it", async () => {
    const rig = new Rig();
    const { served } = await running(rig);
    expect(reports(rig).map(asks)).toEqual([OWN]);
    expect(reports(rig)[0]).toMatch(/^pid=4242:time=\d+:argv=.*:cwd=L2hvbWUvdXNlcg==$/);
    rig.say("closed", closed("user"));
    expect((await served).kind).toBe("closed");
    expect(reports(rig).map(asks)).toEqual([OWN, "clear"]);
    expect(rig.text()).not.toContain(SECRET);
  });

  for (const [signal, after] of [
    ["SIGINT", [OWN, "clear"]],
    ["SIGTERM", [OWN]],
  ] as const) {
    it(`on ${signal} leaves ${after.length === 1 ? "the command with" : "nothing in"} the terminal`, async () => {
      const rig = new Rig();
      await running(rig);
      rig.process.emit(signal);
      const bye = await rig.next("bye");
      rig.say("closed", closed("program"), bye.id);
      await rig.settle();
      expect(rig.terminal.calls.at(-1)).toBe("restore");
      expect(reports(rig).map(asks)).toEqual(after);
    });
  }

  it("says it again after ⌃Z, when the view is up again", async () => {
    const rig = new Rig();
    const { served } = await running(rig);
    rig.process.emit("SIGTSTP");
    const dismiss = await rig.next("dismiss");
    rig.say("closed", closed("program"), dismiss.id);
    await view(rig, TOKEN_2);
    expect(reports(rig).map(asks)).toEqual([OWN, OWN]);
    rig.say("closed", closed("user"));
    await served;
    expect(reports(rig).map(asks)).toEqual([OWN, OWN, "clear"]);
  });

  it("says a command the program names when it changes, and takes it back when asked", async () => {
    const rig = new Rig();
    const control = new ViewControl();
    control.resumeWith(["tool", "one"]);
    const { served } = await running(rig, { control });
    control.resumeWith(["tool", "one"]);
    await rig.settle();
    control.resumeWith(["tool", "two"]);
    await rig.settle();
    control.doNotResume();
    await rig.settle();
    expect(reports(rig).map(asks)).toEqual([["tool", "one"], ["tool", "two"], "clear"]);
    rig.say("closed", closed("user"));
    await served;
    // Nothing was left to take back.
    expect(reports(rig)).toHaveLength(3);
  });

  it("takes it back when the program closes its own view", async () => {
    const rig = new Rig();
    const control = new ViewControl();
    const { served } = await running(rig, { control });
    const closing = control.close();
    const dismiss = await rig.next("dismiss");
    rig.say("closed", closed("program"), dismiss.id);
    expect(await closing).toEqual({ kind: "closed" });
    await served;
    expect(reports(rig).map(asks)).toEqual([OWN, "clear"]);
  });

  it("writes nothing in a terminal that gave no token", async () => {
    const rig = new Rig();
    const served = serveWith(options(), rig.environment());
    await view(rig, TOKEN);
    rig.say("closed", closed("user"));
    await served;
    expect(rig.text()).not.toContain("7577");
  });
});
