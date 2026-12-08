# Releasing

This repository releases three **lines**, each with its own version, changelog and tags. A release
of one line does not release another.

| Line             | What                                                                          | Channel        | Tag                       |
| ---------------- | ----------------------------------------------------------------------------- | -------------- | ------------------------- |
| `sdk-typescript` | `@pencere/sdk` (`sdk/typescript`)                                             | npm            | `sdk-typescript-v<x.y.z>` |
| `crates`         | eight crates, one version for all                                             | crates.io      | `crates-v<x.y.z>`         |
| `cli`            | the `pencere` command, three executables, and the runner of tests, three more | GitHub release | `cli-v<x.y.z>`            |

The specification is dated by hand (see [The specification](#the-specification)).

## Versions and changelogs

- [Semantic versioning](https://semver.org/). While a line is `0.x`, a minor release may break.
- The wire has its own version (today `1`, a draft), separate from the packages'.
- Every change a user would notice goes under `## [Unreleased]` in the package's `CHANGELOG.md`, in
  the same commit as the change. A release only moves that section under a version and a date.

## A release

1. `make release-prepare LINE=<line> VERSION=<x.y.z>` sets the version in the manifests and
   lockfiles, moves the version the projects of `pencere new` ask for (`cli/templates`, the line's
   `pins` in `tools/lines.mjs`) and dates the changelog(s). Commit it as `Release <line> <version>` and push it to
   `main`, directly or through a pull request.
2. The release workflow (`release.yml`) runs on the push. It finds each line whose version has no
   tag yet; a commit that moved no version ends here.
3. The gate of the release is the gate's own run of that push (`check.yml`): the workflow waits for
   its result and does not run it a second time. Meanwhile, for each line, it checks the version
   and changelog and checks the package (`npm pack`, `cargo publish --dry-run`) or builds the six
   executables, so that a package it would refuse is known in minutes. Only when the gate is green
   does it sum and attest the executables (provenance), push the tag and write a **draft** GitHub
   release. A gate that failed by chance is run again in its own run (**Re-run failed jobs**), and
   then the release run's failed jobs. A push that changes only the site (`site/`) runs no gate, so
   a release still untagged when one comes is finished by running its own release run again, on its
   own commit.
4. The run waits in the `release` environment. GitHub notifies the reviewers; one of them opens
   the run and chooses **Review deployments → Approve**. Only then is anything published: npm and
   crates.io through trusted publishing (no tokens), and the command's draft made public as
   **Latest**. Rejected, nothing is published.

Check it afterwards: `npm view @pencere/sdk version`, `cargo info pencere@<version>`,
`gh release view cli-v<version>`.

The workflow is started by the push, not by the end of the gate's own run (`workflow_run`):
crates.io refuses trusted publishing to a run started that way. So it waits for that run instead,
and a test of the release tools holds the workflow to both.

**If something fails.** Before the tag, nothing is public: fix it and push again. A tag is never
moved; a broken release is followed by a new version. A release that stopped after its tag is
finished by running the workflow by hand on `main` (**Run workflow**, or
`gh workflow run release.yml -f line=<line>`), one line at a time; what is published already is
skipped. If `main` has gone on since the tag, the run finishes the release from the tag's commit:
it waits for the gate's run of that commit, and checks, builds and publishes what was tagged.

**Trying it.** `make rehearse LINE=<line>` runs the checks of a prepared line on any branch.
`make dist` builds the six executables locally. **Run workflow** with **rehearse** builds on any
branch and publishes nothing.

### What the checks refuse

- a version that is not after the last tag, or manifests that disagree with the changelog;
- a non-empty `## [Unreleased]`, or an empty release section;
- a template of `pencere new` that does not ask for the version (a project it makes would not build);
- a commit whose gate is not green, or a tag on a commit that is not one of `main`'s;
- a package missing `LICENSE`, `NOTICE`, `README.md` or `CHANGELOG.md`, or one that carries tests
  or build output; a crate missing crates.io metadata;
- command files that are not exactly the six executables of this version (the command and the
  runner of tests, for each of three targets) with correct sums.

## The crates

They share one version because they ask for each other by version. They are published in this
order, each after the ones it depends on: `pencere-wire`, `pencere-host`, `pencere-view`,
`pencere-editor`, `pencere-images`, `pencere-sandbox`, `pencere`, `pencere-drive` (`tools/lines.mjs`;
the drive comes after the program library, which serves a page's program in the same process). A
crate with no change of its own gets "Released with the other crates; no change of its own." in its
changelog.

Each crate is dry-run on its own, with its dependencies patched to the repository, because none of
them is on crates.io at the new version yet. The sandbox carries a copy of `kit/wit/view.wit`;
`make check` keeps the copy equal.

A crate that is new to crates.io is published the first time by hand (`cargo publish -p <crate>`
from the tag), since a trusted publisher can only be set on an existing crate.

## The command

The release is six files and `SHA256SUMS`: `pencere-<version>-<target>` for macOS on Apple silicon
and Linux on arm64 and x86_64, and beside each the runner of tests, `pencere-test-<version>-<target>`, a program
of its own because it links the kit with its code generator and hosts the view under no terminal,
which the command (copied into every app) does not: the command links the kit through `pencere-tui`
alone, to draw an app's page in a terminal that hosts no views, with the interpreter compiled by the
build and no code generator, and the executables are built with the `dist` profile of `Cargo.toml`
(by themselves, not beside the runner of tests: the features of the kit's crates are those of all
that one `cargo` run builds). `cli/install.sh` installs the newest command only; `pencere test`
fetches the runner of tests of its own version from the same release the first time it is run, and
`pencere build --target` fetches runners from it too.

The command comes in two kinds, which `pencere build` makes apps of: with the terminal in it (the
release's six; `cargo build --profile dist -p pencere-cli`), and without it
(`pencere build --no-terminal`; `--no-default-features`, which links none of the kit and is the
smaller file). The second is not one of the six: `make runner TARGET=<target> KIND=no-terminal`
builds it (`tools/dist.sh runner`), and `pencere build --no-terminal` fetches
`pencere-no-terminal-<version>-<target>` from a release that carries it, or takes the one `--runner`
names. Publishing it is a matter of its own: `tools/dist.sh sums`, the release workflow and
`tools/release.mjs` list the six files and know no seventh.

There is no file for an Intel Mac: the command's last release with one is 0.5.0 (`cli-v0.5.0`), and
`pencere build --target` names no Intel target after it.

The runner of tests for the Linux targets links the WebAssembly runtime statically against musl:
`tools/dist.sh linux` is where that is proved, and a target that cannot build it is not released for
until it can.

The command is published after the SDK and the crates, and only once the versions it makes new
projects with are on npm and crates.io, so that `pencere new` never makes a project that cannot
build.

`cli-v0.1.0` belongs to the retired `@pencere/cli`; the command started at `0.2.0`. That package
and `create-pencere` are deprecated on npm, by hand (npm asks for the second factor); the log of the
command's publication prints these while they are not:

```sh
npm deprecate "@pencere/cli@*" "Replaced by the pencere command (pencere new, pencere build): install it from the GitHub releases of bateri/pencere. A TypeScript program uses @pencere/sdk."
npm deprecate "create-pencere@*" "Replaced by the pencere command (pencere new): install it from the GitHub releases of bateri/pencere. A TypeScript program uses @pencere/sdk."
```

## Settings the workflow relies on

None of these is a secret.

- **GitHub** → Settings → Environments → `release`: **Required reviewers**, and deployments from
  `main` only. A publishing job refuses to run if the environment has no reviewers, because GitHub
  would otherwise create it empty and publish without asking.
- **npm**, `@pencere/sdk`: trusted publisher GitHub Actions, `bateri/pencere`, `release.yml`,
  environment `release`; tokens disallowed.
- **crates.io**, each of the eight crates (`pencere-wire`, `pencere-host`, `pencere-view`,
  `pencere-editor`, `pencere-images`, `pencere-sandbox`, `pencere`, `pencere-drive`): trusted
  publisher GitHub, `bateri/pencere`, `release.yml`, environment `release`. A crate without it is
  refused with `403 … The provided access token is not valid for crate …` when its turn comes,
  after the ones before it went out; run the workflow again for the line once it is set.

## The specification

When the wire of the draft is settled:

1. Copy `spec/draft/` to `spec/<YYYY-MM-DD>/` and point `tools/check-spec.mjs` and the fixture
   tests at it.
2. Never edit that directory again; a change of the wire is a new version in the draft.
3. Tag the commit `spec-<YYYY-MM-DD>`.
