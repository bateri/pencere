// The lines this repository releases (RELEASING.md): a line has one version, its CHANGELOG.md
// file(s) and its tags (`<line>-v<version>`). `release.mjs` is the one that reads this table.

/**
 * The lines. A line is released the same way whatever it is (`make release-prepare`, pushed to
 * main, then the release workflow and a maintainer's approval); its `kind` decides what is
 * published:
 *
 * - `npm`: a package, published to npm by the release workflow. `dir` holds it.
 * - `crates`: crates published to crates.io, **one version for all of them**. `members` are the
 *   crates in the order they are published: a crate comes after every crate it depends on by path.
 *   Each member has a `dir`, a `name`, the `entries` a package of it is useless without, and a
 *   `manifest` when it is not a member of the repository's own cargo workspace.
 * - `binary`: an executable, built for each of `targets` by the release workflow and attached as
 *   `<binary>-<version>-<target>` to a GitHub release with `SHA256SUMS`, as is each of its
 *   `companions`, built beside it. `dir` holds its crate.
 *
 * `title` is what a release commit names (`Release <title> <version>`). `retired` are the npm
 * packages a line replaces, each with the message `npm deprecate` gives it. `pins` are the places
 * the projects `pencere new` makes ask for the line, each the text written before the version in
 * `file` (the version ends at the next `"`) and its `form`: `minor` is `x.y` (Cargo's "0.5" takes
 * any 0.5.z), `full` is the version. `make release-prepare` moves them with the version, and a
 * release of a version they do not ask for is refused, so that a new project builds against it.
 */
export const LINES = {
  "sdk-typescript": {
    dir: "sdk/typescript",
    kind: "npm",
    name: "@pencere/sdk",
    title: "@pencere/sdk",
    entries: ["dist/index.js", "dist/index.d.ts"],
    pins: [{ file: "cli/templates/ts/deno.json", before: '"npm:@pencere/sdk@^', form: "full" }],
  },
  crates: {
    kind: "crates",
    title: "the pencere crates",
    pins: [{ file: "cli/templates/rust/Cargo.toml.tmpl", before: 'pencere = "', form: "minor" }],
    members: [
      {
        dir: "wire",
        name: "pencere-wire",
        entries: ["src/lib.rs"],
      },
      {
        dir: "host/rust",
        name: "pencere-host",
        entries: ["src/lib.rs"],
      },
      {
        dir: "kit/view",
        name: "pencere-view",
        entries: ["src/lib.rs"],
      },
      {
        dir: "kit/editor",
        name: "pencere-editor",
        entries: ["src/lib.rs"],
      },
      {
        dir: "kit/images",
        name: "pencere-images",
        entries: ["src/lib.rs"],
      },
      {
        dir: "kit/sandbox",
        name: "pencere-sandbox",
        // The interpreter, the licences of what is built into it and the interface the crate reads
        // (a copy of kit/wit/view.wit: a crate cannot read outside itself) are part of the crate.
        entries: [
          "src/lib.rs",
          "luau/luau.wasm",
          "luau/inputs.sha256",
          "wit/view.wit",
          "licenses/llvm.txt",
          "licenses/lua.txt",
          "licenses/luau.txt",
          "licenses/wasi-libc.txt",
        ],
      },
      {
        dir: "program",
        name: "pencere",
        entries: ["src/lib.rs"],
      },
      {
        dir: "kit/drive",
        name: "pencere-drive",
        // After the program library, which it serves a page's program with (the feature `program`).
        entries: ["src/lib.rs"],
      },
    ],
  },
  cli: {
    dir: "cli",
    kind: "binary",
    name: "pencere-cli",
    title: "pencere",
    binary: "pencere",
    // Built beside it, for the same targets, and released with it: the runner of an app's tests, which
    // `pencere test` runs. It is a program of its own because it links the kit, which the command,
    // copied into every app, must not.
    companions: ["pencere-test"],
    entries: ["src/main.rs"],
    // Macs with Apple silicon and Linux: there is no file for an Intel Mac.
    targets: ["aarch64-apple-darwin", "aarch64-unknown-linux-musl", "x86_64-unknown-linux-musl"],
    // The TypeScript `@pencere/cli` and the generator `create-pencere`, which the command replaces.
    retired: {
      "@pencere/cli":
        "Replaced by the pencere command (pencere new, pencere build): install it from the GitHub releases of bateri/pencere. A TypeScript program uses @pencere/sdk.",
      "create-pencere":
        "Replaced by the pencere command (pencere new): install it from the GitHub releases of bateri/pencere. A TypeScript program uses @pencere/sdk.",
    },
  },
};
