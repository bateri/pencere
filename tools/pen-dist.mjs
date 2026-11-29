// The maintainer's half of the pen-dist workflow (.github/workflows/pen-dist.yml), run in a pen's
// checkout on the machine that signs its releases. A pen's Makefile fetches this file at the commit
// of pencere its .github/workflows/dist.yml calls the workflow at, so that what is built on GitHub
// and what takes it here are of one commit.
//
//   release <version>   push HEAD to release/v<version>, which starts the pen's gate and dist
//                       workflows; wait for the dist run that push started; then `fetch` its files
//   fetch [--commit <sha>] [--out <dir>]
//                       take the files of the newest green dist run of the commit (HEAD) into the
//                       directory (dist/release; emptied first, so that a refusal leaves nothing in
//                       it): each only when its attestation holds (`verify`, below)
//   gate                refuse unless the newest run of the pen's check workflow on a push of HEAD
//                       is finished and green, and every executable in dist/release is attested as
//                       built from HEAD: what `make release` holds a release to
//
// A file's attestation holds when it says the pen-dist workflow built it, at the commit of pencere
// that the commit's own dist.yml names, on GitHub's own runners, from that commit. --repo
// <owner>/<repo> names the pen's repository on GitHub; by default it is origin's. Nothing here
// signs, tags or publishes: `make sums`, `make release` and `make publish` do, after it.

import { execFileSync } from "node:child_process";
import {
  chmodSync,
  copyFileSync,
  existsSync,
  lstatSync,
  mkdirSync,
  mkdtempSync,
  readdirSync,
  rmSync,
} from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { pathToFileURL } from "node:url";

export const WORKFLOW = "bateri/pencere/.github/workflows/pen-dist.yml";
const CALLER = ".github/workflows/dist.yml";
const OUT = "dist/release";
// What `make sums` writes next to the executables in dist/release: not built on GitHub.
const SIGNED_HERE = new Set(["SHA256SUMS", "app.json", "app.json.sig"]);
// The versions tools/release.mjs takes: x.y.z, with a pre-release after a hyphen.
const VERSION = /^\d+\.\d+\.\d+(?:-[0-9A-Za-z.-]+)?$/;

class Refusal extends Error {}
const refuse = (message) => {
  throw new Refusal(message);
};

/** The commit of pencere a pen's dist.yml calls the workflow at: one call, at a full commit. */
export function pinOf(text) {
  const calls = [
    ...text.matchAll(/uses:\s*bateri\/pencere\/\.github\/workflows\/pen-dist\.yml@(\S+)/g),
  ];
  if (calls.length !== 1) refuse(`${CALLER} calls ${WORKFLOW} ${calls.length} times, not once`);
  const ref = calls[0][1];
  if (!/^[0-9a-f]{40}$/.test(ref)) refuse(`${CALLER} calls ${WORKFLOW} at ${ref}, not at a commit`);
  return ref;
}

/** The repository on GitHub that a remote's address names. */
export function repoOf(address) {
  const found = /(?:^|@|\/\/)github\.com[:/]([\w.-]+\/[\w.-]+?)(?:\.git)?\/?$/.exec(address.trim());
  if (!found) refuse(`origin is ${address.trim()}, not a repository on GitHub`);
  return found[1];
}

/** The files a listing of release-files.tar names: files directly in release/, none hidden. */
export function filesOf(listing) {
  const files = [];
  for (const line of listing.split("\n")) {
    const entry = line.trim().replace(/^\.\//, "");
    if (entry === "" || entry === "release" || entry === "release/") continue;
    const found = /^release\/([^/.][^/]*)$/.exec(entry);
    if (!found) refuse(`release-files.tar holds ${entry}, which is not a file of release/`);
    files.push(found[1]);
  }
  if (files.length === 0) refuse("release-files.tar holds no file");
  return files;
}

/**
 * Where fetch may put the files, emptied first: dist/release, the directory of a release, or a
 * directory that is not there yet or is empty. Anything else may be the checkout, or above it.
 */
export function outOf(out, exists, entries) {
  if (resolve(out) === resolve(OUT)) return out;
  if (exists && entries.length > 0) {
    refuse(`${out} is not empty: fetch writes into ${OUT}, or into a directory of its own`);
  }
  return out;
}

function run(command, args, options = {}) {
  try {
    return execFileSync(command, args, {
      encoding: "utf8",
      stdio: ["ignore", "pipe", "pipe"],
      ...options,
    });
  } catch (error) {
    const said = `${error.stderr ?? ""}${error.stdout ?? ""}`.trim();
    refuse(`${command} ${args.join(" ")} failed${said ? `:\n${said}` : ""}`);
  }
}

const sleep = (ms) => new Promise((done) => setTimeout(done, ms));

function runs(repo, workflow, commit, extra = []) {
  const fields = "databaseId,status,conclusion,event,headBranch,createdAt";
  const args = [
    "run",
    "list",
    "-R",
    repo,
    "--workflow",
    workflow,
    "--commit",
    commit,
    "--json",
    fields,
  ];
  return JSON.parse(run("gh", [...args, ...extra]));
}

/** The commit of pencere a commit's own dist.yml names. */
const pinAt = (commit) => pinOf(run("git", ["show", `${commit}:${CALLER}`]));

function verify(repo, file, commit, pin) {
  run("gh", [
    "attestation",
    "verify",
    file,
    "-R",
    repo,
    "--signer-workflow",
    `github.com/${WORKFLOW}`,
    "--signer-digest",
    pin,
    "--source-digest",
    commit,
    "--deny-self-hosted-runners",
  ]);
}

function fetchFiles(repo, commit, out) {
  outOf(out, existsSync(out), existsSync(out) ? readdirSync(out) : []);
  rmSync(out, { recursive: true, force: true });
  const pin = pinAt(commit);
  const [green] = runs(repo, "dist.yml", commit, ["--status", "success", "--limit", "1"]);
  if (!green) refuse(`${repo} has no green run of dist.yml on ${commit}`);
  const scratch = mkdtempSync(join(tmpdir(), "pen-dist-"));
  try {
    const id = String(green.databaseId);
    run("gh", ["run", "download", id, "-R", repo, "-n", "release-files", "-D", scratch]);
    const archive = join(scratch, "release-files.tar");
    const files = filesOf(run("tar", ["-tf", archive]));
    const unpacked = join(scratch, "x");
    mkdirSync(unpacked);
    run("tar", ["-xf", archive, "-C", unpacked]);
    for (const name of files) {
      const file = join(unpacked, "release", name);
      if (!lstatSync(file).isFile()) refuse(`release-files.tar's ${name} is not a file`);
      verify(repo, file, commit, pin);
      console.log(
        `pen-dist: ${name}: built by ${WORKFLOW}@${pin.slice(0, 7)} from ${commit.slice(0, 7)}`,
      );
    }
    mkdirSync(out, { recursive: true });
    for (const name of files) {
      const from = join(unpacked, "release", name);
      copyFileSync(from, join(out, name));
      chmodSync(join(out, name), lstatSync(from).mode & 0o777);
    }
    console.log(`pen-dist: ${files.length} files of run ${id} in ${out}`);
  } finally {
    rmSync(scratch, { recursive: true, force: true });
  }
}

async function release(repo, version) {
  if (!VERSION.test(version ?? "")) refuse("usage: pen-dist.mjs release <x.y.z>");
  if (run("git", ["status", "--porcelain"]).trim() !== "") refuse("the working tree is not clean");
  const commit = run("git", ["rev-parse", "HEAD"]).trim();
  const branch = `release/v${version}`;
  const there = run("git", ["ls-remote", "origin", `refs/heads/${branch}`]).split(/\s/)[0];
  if (there === commit) {
    refuse(
      `${branch} is at ${commit.slice(0, 7)} already, and a push of it starts nothing: take the files of its green run with \`make dist-fetch\`, or run its run again (gh run rerun <id> -R ${repo})`,
    );
  }
  const before = new Set(runs(repo, "dist.yml", commit).map((one) => one.databaseId));
  run("git", ["push", "origin", `+HEAD:refs/heads/${branch}`]);
  console.log(`pen-dist: ${commit.slice(0, 7)} pushed to ${branch}; waiting for its dist run`);
  let started;
  for (let tries = 0; !started && tries < 60; tries += 1) {
    const found = runs(repo, "dist.yml", commit, ["--event", "push", "--branch", branch]);
    started = found.find((one) => !before.has(one.databaseId));
    if (!started) await sleep(5000);
  }
  if (!started) refuse(`no dist run started for ${commit} on ${branch}`);
  const id = String(started.databaseId);
  try {
    execFileSync("gh", ["run", "watch", id, "-R", repo, "--exit-status"], { stdio: "inherit" });
  } catch {
    refuse(`the dist run ${id} failed: gh run view ${id} -R ${repo} --log-failed`);
  }
  fetchFiles(repo, commit, OUT);
}

function gate(repo, commit) {
  const [newest] = runs(repo, "check.yml", commit, ["--event", "push", "--limit", "1"]);
  if (!newest) refuse(`${repo} has no run of check.yml on a push of ${commit}: push it first`);
  const id = newest.databaseId;
  if (newest.status !== "completed") {
    refuse(`check.yml's run ${id} on ${commit} is ${newest.status}: gh run watch ${id} -R ${repo}`);
  }
  if (newest.conclusion !== "success") {
    refuse(`check.yml's run ${id} on ${commit} is ${newest.conclusion}, not green`);
  }
  console.log(`pen-dist: the gate is green on ${commit.slice(0, 7)} (check.yml run ${id})`);
  if (!existsSync(OUT)) refuse(`there is no ${OUT}: make dist-ci`);
  const pin = pinAt(commit);
  const built = readdirSync(OUT).filter((name) => !SIGNED_HERE.has(name));
  if (built.length === 0) refuse(`${OUT} holds no executable: make dist-ci`);
  for (const name of built) {
    verify(repo, join(OUT, name), commit, pin);
    console.log(
      `pen-dist: ${OUT}/${name}: built by ${WORKFLOW}@${pin.slice(0, 7)} from ${commit.slice(0, 7)}`,
    );
  }
}

async function main(argv) {
  const [command, ...rest] = argv;
  const options = {};
  const words = [];
  for (let i = 0; i < rest.length; i += 1) {
    if (rest[i].startsWith("--")) options[rest[i].slice(2)] = rest[(i += 1)];
    else words.push(rest[i]);
  }
  const repo = options.repo ?? repoOf(run("git", ["remote", "get-url", "origin"]));
  const head = run("git", ["rev-parse", "HEAD"]).trim();
  if (command === "release") return release(repo, words[0]);
  if (command === "fetch") {
    const commit = run("git", ["rev-parse", `${options.commit ?? head}^{commit}`]).trim();
    return fetchFiles(repo, commit, options.out ?? OUT);
  }
  if (command === "gate") return gate(repo, head);
  refuse("usage: pen-dist.mjs release <x.y.z> | fetch [--commit <sha>] [--out <dir>] | gate");
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  main(process.argv.slice(2)).catch((error) => {
    if (!(error instanceof Refusal)) throw error;
    console.error(`pen-dist: ${error.message}`);
    process.exit(1);
  });
}
