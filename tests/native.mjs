// Runs Orb Collector in the native app and checks what it drew and printed.
// Needs `build:wasm` and `build:sdk` first, and a screen: it opens a window.

import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { mkdirSync, readFileSync, rmSync, statSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { root, run } from "../scripts/run.mjs";
import { HASH, paintSample } from "./painting-sample.mjs";

if (process.platform !== "darwin") {
  console.log("The native app only runs on macOS so far: skipped.");
  process.exit(0);
}

const output = join(root, "tests", "output");
mkdirSync(output, { recursive: true });
const game = join(root, "examples", "orb-collector");
run(process.execPath, ["sdk/bin/native.mjs", "build", game]);

const app = join(root, process.env.CARGO_TARGET_DIR || "target", "release", "bruin-native");
const assets = join(game, "public");
// The checks keep their saves to themselves.
const saves = join(output, "native-saves");
rmSync(saves, { recursive: true, force: true });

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
  spawnSync(app, [bundle, "--assets", assets, "--mute", "--data", saves, ...options], { encoding: "utf8", timeout: 60_000 });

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

// Packaged as an app, it starts with no arguments, from anywhere, and finds its
// own game.
check("a packaged app runs by itself", () => {
  run(process.execPath, ["sdk/bin/native.mjs", "package", game]);
  const app = join(game, "build", "package", "Orb Collector.app");
  const picture = join(output, "native-packaged.png");
  rmSync(picture, { force: true });
  const done = spawnSync(
    join(app, "Contents", "MacOS", "orb-collector"),
    ["--frames", "60", "--mute", "--data", saves, "--screenshot", picture],
    { encoding: "utf8", timeout: 60_000, cwd: "/" },
  );
  assert.equal(done.status, 0, done.stderr);
  assert.equal(done.stderr, "", "nothing is reported");
  assert.ok(statSync(picture).size > 100_000, "the picture has little in it");
  const signed = spawnSync("codesign", ["--verify", "--deep", "--strict", app], { encoding: "utf8" });
  assert.equal(signed.status, 0, signed.stderr);
});

// The same painting as in the browser, so the same pixels.
const painting = join(game, "build", "native", "painting.js");
writeFileSync(painting, `${readFileSync(bundle, "utf8")}
setTimeout(async () => console.log((await (${paintSample})(window.game.engine)).hash), 500);
`);
check("a painting has the same pixels as in the browser", () => {
  const done = start(painting, "--frames", "90");
  assert.equal(done.status, 0, done.stderr);
  assert.equal(done.stdout.trim(), HASH);
});

// What the SDK and games ask of a browser beyond drawing.
const BROWSER = `
const say = (name, value) => console.log(name + " " + JSON.stringify(value));
const audio = new AudioContext();
const gain = audio.createGain();
gain.gain.value = 0.5;
gain.connect(audio.destination);
say("gain", gain.gain.value);

const filter = audio.createBiquadFilter();
filter.type = "highpass";
filter.frequency.setValueAtTime(500, audio.currentTime);
const tone = audio.createOscillator();
tone.type = "square";
tone.frequency.exponentialRampToValueAtTime(40, audio.currentTime + 0.1);
tone.connect(filter).connect(gain);
tone.start();
tone.stop(audio.currentTime + 0.1);

const noise = audio.createBuffer(1, 4800, audio.sampleRate);
noise.getChannelData(0).fill(0.1);
const source = audio.createBufferSource();
source.buffer = noise;
source.loop = true;
source.playbackRate.value = 2;
source.connect(gain);
source.start(0, 0.01);
source.stop();
source.disconnect();

// A tenth of a second of silence, as a WAV file.
const wav = new DataView(new ArrayBuffer(44 + 1600));
const word = (at, text) => [...text].forEach((c, i) => wav.setUint8(at + i, c.charCodeAt(0)));
word(0, "RIFF"); wav.setUint32(4, 36 + 1600, true); word(8, "WAVEfmt ");
wav.setUint32(16, 16, true); wav.setUint16(20, 1, true); wav.setUint16(22, 1, true);
wav.setUint32(24, 8000, true); wav.setUint32(28, 16000, true);
wav.setUint16(32, 2, true); wav.setUint16(34, 16, true);
word(36, "data"); wav.setUint32(40, 1600, true);
const decoded = await audio.decodeAudioData(wav.buffer);
say("seconds", Math.round(decoded.duration * 100) / 100);
say("samples", decoded.getChannelData(0).length > 0);

const runs = Number(localStorage.getItem("runs") ?? 0) + 1;
localStorage.setItem("runs", runs);
say("runs", runs);
say("pads", Array.isArray(navigator.getGamepads()));
setTimeout(() => say("playing", audio.currentTime > 0.1), 500);
`;

check("sound, saving and gamepads answer as a browser would", () => {
  const probe = join(output, "browser.js");
  writeFileSync(probe, BROWSER);
  for (const runs of [1, 2]) {
    // Long enough for the timer: no frame takes less than 4 ms.
    const done = start(probe, "--frames", "200");
    assert.equal(done.status, 0, done.stderr);
    assert.equal(done.stderr, "");
    assert.deepEqual(done.stdout.trim().split("\n"), [
      "gain 0.5", "seconds 0.1", "samples true", `runs ${runs}`, "pads true", "playing true",
    ]);
  }
});

check("what a game throws fails the run", () => {
  const broken = join(output, "broken.js");
  writeFileSync(broken, 'requestAnimationFrame(() => { throw new Error("as asked"); });');
  const done = start(broken, "--frames", "5");
  assert.equal(done.status, 1);
  assert.match(done.stderr, /as asked/);
});

console.log(failed ? `\n${failed} native checks failed` : "\nAll native checks passed");
process.exit(failed ? 1 : 0);
