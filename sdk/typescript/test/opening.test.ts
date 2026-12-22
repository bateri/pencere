import { tmpdir } from "node:os";
import { describe, expect, it } from "vitest";
import { openOutside } from "../src/opening.js";

describe("what the page asks to open in the system's application (§9.2)", () => {
  const here = tmpdir();

  it("is one absolute path that is there, on the machine the person is at", async () => {
    for (const params of [{ file: here }, { folder: here }]) {
      expect(await openOutside(params, {}, "true")).toBeUndefined();
      expect(await openOutside(params, { SSH_CONNECTION: "1 2 3 4" }, "true")).toMatchObject({
        code: "unsupported",
      });
    }
    expect(await openOutside({ file: "/no/such/place" }, {}, "true")).toMatchObject({
      code: "gone",
    });
    expect(await openOutside({ file: here }, {}, "no-such-opener-here")).toMatchObject({
      code: "unsupported",
    });
  });

  it("is nothing else", async () => {
    for (const params of [
      undefined,
      null,
      {},
      { file: "notes.txt" },
      { file: "-a" },
      { file: 1 },
      { file: here, folder: here },
      { url: "https://example.com/" },
    ]) {
      expect(await openOutside(params, {}, "true")).toMatchObject({ code: "invalid" });
    }
  });
});
