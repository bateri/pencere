// What tools/pen-dist.mjs reads before it asks anything of GitHub: the commit of pencere a pen's
// dist.yml calls the workflow at, the repository origin names, the files release-files.tar holds,
// where the files may go, a [patch] in Cargo.toml and the command line. What it asks of GitHub (the
// runs, the download, the attestations) is tried on a pen's release, not here.

import { describe, expect, it } from "vitest";

import { argsOf, filesOf, outOf, patched, pinOf, repoOf } from "./pen-dist.mjs";

const COMMIT = "0123456789abcdef0123456789abcdef01234567";
const CALL = `uses: bateri/pencere/.github/workflows/pen-dist.yml@${COMMIT}`;

describe("pinOf", () => {
  it("reads the one call at a commit", () => {
    expect(pinOf(`jobs:\n  dist:\n    ${CALL} # pen-dist\n`)).toBe(COMMIT);
  });

  it("refuses a call at a branch or a tag", () => {
    expect(() => pinOf("    uses: bateri/pencere/.github/workflows/pen-dist.yml@main")).toThrow(
      /not at a commit/,
    );
  });

  it("refuses no call and two", () => {
    expect(() => pinOf("uses: actions/checkout@v7")).toThrow(/0 times/);
    expect(() => pinOf(`${CALL}\n${CALL}\n`)).toThrow(/2 times/);
  });

  it("does not count a call in a comment, as the Makefile does not", () => {
    expect(pinOf(`# was ${CALL.replace(COMMIT, "f".repeat(40))}\n    ${CALL}\n`)).toBe(COMMIT);
  });
});

describe("repoOf", () => {
  it("reads ssh and https addresses", () => {
    expect(repoOf("git@github.com:bateri/pickpen.git\n")).toBe("bateri/pickpen");
    expect(repoOf("https://github.com/bateri/pickpen")).toBe("bateri/pickpen");
    expect(repoOf("https://github.com/bateri/pickpen.git")).toBe("bateri/pickpen");
    expect(repoOf("https://token@github.com/bateri/pickpen")).toBe("bateri/pickpen");
    expect(repoOf("ssh://git@ssh.github.com:443/bateri/pickpen.git")).toBe("bateri/pickpen");
  });

  it("refuses another host, wherever github.com is in its address", () => {
    for (const address of [
      "git@example.org:bateri/pickpen.git",
      "git@notgithub.com:bateri/pickpen.git",
      "https://evilgithub.com/bateri/pickpen",
      "https://evil.com/x@github.com/bateri/pickpen",
      "https://evil.com//github.com/bateri/pickpen",
    ]) {
      expect(() => repoOf(address)).toThrow(/not a repository on GitHub/);
    }
  });

  it("does not say the credentials of an address it refuses", () => {
    expect(() => repoOf("https://user:secret@gitlab.com/bateri/pickpen")).toThrow(
      /origin is https:\/\/gitlab\.com\/bateri\/pickpen,/,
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
    expect(outOf("dist/release", "directory", ["pickpen-0.1.0-aarch64-apple-darwin"])).toBe(
      "dist/release",
    );
  });

  it("takes a directory that is not there or is empty", () => {
    expect(outOf("/tmp/files", "none", [])).toBe("/tmp/files");
    expect(outOf("/tmp/files", "directory", [])).toBe("/tmp/files");
  });

  it("refuses a directory that holds anything else, such as the checkout", () => {
    expect(() => outOf(".", "directory", ["Makefile", "src"])).toThrow(/not empty/);
    expect(() => outOf("dist", "directory", ["release"])).toThrow(/not empty/);
    expect(() => outOf("..", "directory", ["pickpen"])).toThrow(/not empty/);
  });

  it("refuses a file and an empty name", () => {
    expect(() => outOf("Makefile", "other", [])).toThrow(/not a directory/);
    expect(() => outOf("", "none", [])).toThrow(/no directory/);
  });
});

describe("patched", () => {
  it("sees a [patch] section of any source", () => {
    expect(patched('[package]\nname = "x"\n\n[patch."https://github.com/bateri/pencere"]\n')).toBe(
      true,
    );
    expect(patched("[patch.crates-io]\npencere = { path = '../pencere' }\n")).toBe(true);
  });

  it("does not see a word patch elsewhere", () => {
    expect(patched('[package]\ndescription = "a [patch] of it"\n[dependencies]\n')).toBe(false);
  });
});

describe("argsOf", () => {
  it("reads the three options and the words", () => {
    expect(argsOf(["0.2.0", "--repo", "bateri/pickpen", "--out", "/tmp/x"])).toEqual({
      options: { repo: "bateri/pickpen", out: "/tmp/x" },
      words: ["0.2.0"],
    });
  });

  it("refuses an option it does not know, and one without a value", () => {
    expect(() => argsOf(["--comit", "abc"])).toThrow(/not an option/);
    expect(() => argsOf(["--commit"])).toThrow(/no value/);
    expect(() => argsOf(["--commit", "--out", "x"])).toThrow(/no value/);
  });
});
