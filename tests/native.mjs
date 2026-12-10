// Runs Orb Collector in the native app and checks what it drew and printed.
// Needs `build:wasm` and `build:sdk` first, and a screen: it opens a window.

import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { mkdirSync, readFileSync, rmSync, statSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { root, run } from "../scripts/run.mjs";

if (process.platform !== "darwin") {
  console.log("The native app only runs on macOS so far: skipped.");
  process.exit(0);
}

const output = join(root, "tests", "output");
mkdirSync(output, { recursive: true });
const game = join(root, "examples", "orb-collector");
run(process.execPath, ["scripts/build-native.mjs", game, "--no-run"]);
run("cargo", ["build", "--release", "-p", "bruin-native"]);

const app = join(root, process.env.CARGO_TARGET_DIR || "target", "release", "bruin-native");
const assets = join(game, "public");

let failed = 0;
function check(name, body) {
  try {
    body();
    console.log(`  ok    ${name}`);
  } catch (error) {
    failed++;
    console.log(`  FAIL  ${name}\n        ${error.message.replaceAll("\n", "\n        ")}`);
  }
}

const start = (bundle, ...options) =>
  spawnSync(app, [bundle, "--assets", assets, ...options], { encoding: "utf8", timeout: 60_000 });

// The bundle, made to also say where the player got to.
const bundle = join(game, "build", "native", "game.js");
const probe = join(game, "build", "native", "probe.js");
writeFileSync(probe, `${readFileSync(bundle, "utf8")}
setTimeout(() => console.log(JSON.stringify(window.game.level.player.position)), 1000);
`);

for (const [name, moves, ...options] of [
  ["native-still", false],
  ["native-moved", true, "--press", "KeyW"],
]) {
  check(`Orb Collector runs and draws (${name})`, () => {
    const picture = join(output, `${name}.png`);
    rmSync(picture, { force: true });
    const done = start(probe, "--frames", "90", "--screenshot", picture, ...options);
    assert.equal(done.status, 0, done.stderr);
    assert.equal(done.stderr, "", "nothing is reported");
    // A blank picture of one color compresses to almost nothing.
    assert.ok(statSync(picture).size > 100_000, "the picture has little in it");
    // The player starts at z = 8, and W rolls it toward smaller z.
    const [, , z] = JSON.parse(done.stdout.trim());
    assert.equal(z < 6, moves, `the player is at z = ${z}`);
  });
}

check("what a game throws fails the run", () => {
  const broken = join(output, "broken.js");
  writeFileSync(broken, 'requestAnimationFrame(() => { throw new Error("as asked"); });');
  const done = start(broken, "--frames", "5");
  assert.equal(done.status, 1);
  assert.match(done.stderr, /as asked/);
});

console.log(failed ? `\n${failed} native checks failed` : "\nAll native checks passed");
process.exit(failed ? 1 : 0);
