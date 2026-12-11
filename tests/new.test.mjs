// `bruin-new` (sdk/bin/new.mjs) makes a game that type checks and builds. The
// game is made inside this repository, so it finds the engine's workspace link
// in node_modules the way an installed package would be found.

import assert from "node:assert/strict";
import { execFileSync, spawnSync } from "node:child_process";
import { existsSync } from "node:fs";
import { mkdir, readFile, rm, writeFile } from "node:fs/promises";
import { test } from "node:test";
import { fileURLToPath } from "node:url";

const repo = fileURLToPath(new URL("..", import.meta.url));
const scratch = `${repo}tests/output/new`;
const game = `${scratch}/My Test Game`;
const bin = (name) => `${repo}node_modules/.bin/${name}`;
const make = (folder) =>
  spawnSync("node", [`${repo}sdk/bin/new.mjs`, folder], { encoding: "utf8" });

await rm(scratch, { recursive: true, force: true });
await mkdir(scratch, { recursive: true });

test("a new game has the layout and its names filled in", async () => {
  const made = make(game);
  assert.equal(made.status, 0, made.stderr);
  for (const path of [
    "package.json", "vite.config.js", "tsconfig.json", "index.html", "src/main.ts",
    ".gitignore", "AGENTS.md", "CLAUDE.md", "assets.lock.json", "assets/game", "assets/source",
  ]) {
    assert.ok(existsSync(`${game}/${path}`), `${path} is missing`);
  }
  const pkg = JSON.parse(await readFile(`${game}/package.json`, "utf8"));
  const engine = JSON.parse(await readFile(`${repo}sdk/package.json`, "utf8")).version;
  assert.equal(pkg.name, "my-test-game");
  assert.equal(pkg.dependencies["bruin-engine"], `^${engine}`);
  assert.equal(JSON.parse(await readFile(`${game}/assets.lock.json`, "utf8")).game, "my-test-game");
  assert.match(await readFile(`${game}/index.html`, "utf8"), /<title>My Test Game<\/title>/);
  for (const file of ["package.json", "index.html", "AGENTS.md", "assets.lock.json"]) {
    assert.doesNotMatch(await readFile(`${game}/${file}`, "utf8"), /__[A-Z]+__/, file);
  }
});

test("it never writes into a folder that has something in it", async () => {
  await writeFile(`${game}/keep.txt`, "mine");
  const again = make(game);
  assert.notEqual(again.status, 0);
  assert.match(again.stderr, /not empty/);
  assert.equal(await readFile(`${game}/keep.txt`, "utf8"), "mine");
  assert.notEqual(make(`${scratch}/!!!`).status, 0);
});

test("the game type checks and builds", () => {
  execFileSync(bin("tsc"), ["-p", "tsconfig.json"], { cwd: game, stdio: "pipe" });
  execFileSync(bin("vite"), ["build", "--logLevel", "warn"], { cwd: game, stdio: "pipe" });
  assert.ok(existsSync(`${game}/dist/index.html`));
});
