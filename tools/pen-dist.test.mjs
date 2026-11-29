// What tools/pen-dist.mjs reads before it asks anything of GitHub: the commit of pencere a pen's
// dist.yml calls the workflow at, the repository origin names, and the files release-files.tar
// holds. What it asks of GitHub (the runs, the download, the attestations) is tried on a pen's
// release, not here.

import { describe, expect, it } from "vitest";

import { filesOf, outOf, pinOf, repoOf } from "./pen-dist.mjs";

const COMMIT = "0123456789abcdef0123456789abcdef01234567";

describe("pinOf", () => {
  it("reads the one call at a commit", () => {
    expect(
      pinOf(
        `jobs:\n  dist:\n    uses: bateri/pencere/.github/workflows/pen-dist.yml@${COMMIT} # pen-dist\n`,
      ),
    ).toBe(COMMIT);
  });

  it("refuses a call at a branch or a tag", () => {
    expect(() => pinOf("uses: bateri/pencere/.github/workflows/pen-dist.yml@main")).toThrow(
      /not at a commit/,
    );
  });

  it("refuses no call and two", () => {
    expect(() => pinOf("uses: actions/checkout@v7")).toThrow(/0 times/);
    const call = `uses: bateri/pencere/.github/workflows/pen-dist.yml@${COMMIT}\n`;
    expect(() => pinOf(call + call)).toThrow(/2 times/);
  });
});

describe("repoOf", () => {
  it("reads ssh and https addresses", () => {
    expect(repoOf("git@github.com:bateri/pickpen.git\n")).toBe("bateri/pickpen");
    expect(repoOf("https://github.com/bateri/pickpen")).toBe("bateri/pickpen");
    expect(repoOf("https://github.com/bateri/pickpen.git")).toBe("bateri/pickpen");
  });

  it("refuses another host, and a host that only ends in github.com", () => {
    expect(() => repoOf("git@notgithub.com:bateri/pickpen.git")).toThrow(
      /not a repository on GitHub/,
    );
    expect(() => repoOf("https://evilgithub.com/bateri/pickpen")).toThrow(
      /not a repository on GitHub/,
    );
    expect(() => repoOf("git@example.org:bateri/pickpen.git")).toThrow(
      /not a repository on GitHub/,
    );
  });
});

describe("filesOf", () => {
  it("names the files of release/", () => {
    const listing =
      "release/\nrelease/pickpen-0.2.0-aarch64-apple-darwin\nrelease/pickpen-0.2.0-x86_64-unknown-linux-musl\n";
    expect(filesOf(listing)).toEqual([
      "pickpen-0.2.0-aarch64-apple-darwin",
      "pickpen-0.2.0-x86_64-unknown-linux-musl",
    ]);
  });

  it("refuses what is not a file directly in release/", () => {
    expect(() => filesOf("release/../etc/passwd\n")).toThrow(/not a file of release/);
    expect(() => filesOf("release/sub/file\n")).toThrow(/not a file of release/);
    expect(() => filesOf("other/file\n")).toThrow(/not a file of release/);
    expect(() => filesOf("/release/file\n")).toThrow(/not a file of release/);
  });

  it("refuses a hidden file, such as the ._ file of macOS's tar", () => {
    expect(() => filesOf("release/._pickpen-0.2.0-aarch64-apple-darwin\n")).toThrow(
      /not a file of release/,
    );
    expect(() => filesOf("release/..\n")).toThrow(/not a file of release/);
  });

  it("refuses an empty archive", () => {
    expect(() => filesOf("release/\n")).toThrow(/no file/);
  });
});

describe("outOf", () => {
  it("takes dist/release, whatever it holds", () => {
    expect(outOf("dist/release", true, ["pickpen-0.1.0-aarch64-apple-darwin"])).toBe(
      "dist/release",
    );
  });

  it("takes a directory that is not there or is empty", () => {
    expect(outOf("/tmp/files", false, [])).toBe("/tmp/files");
    expect(outOf("/tmp/files", true, [])).toBe("/tmp/files");
  });

  it("refuses a directory that holds anything else, such as the checkout", () => {
    expect(() => outOf(".", true, ["Makefile", "src"])).toThrow(/not empty/);
    expect(() => outOf("dist", true, ["release"])).toThrow(/not empty/);
    expect(() => outOf("..", true, ["pickpen"])).toThrow(/not empty/);
  });
});
