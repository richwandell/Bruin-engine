// Runs the built demo in headless Chrome and exercises the TypeScript API
// against the real wasm module and a real WebGL2 context.
//
//   npm run test:browser           (builds first)
//   node tests/smoke.mjs --dev     (against the vite dev server)
//
// Set CHROME_PATH to use a browser other than an installed Google Chrome.

import assert from "node:assert/strict";
import { mkdir, readFile, writeFile } from "node:fs/promises";
import { fileURLToPath } from "node:url";
import { chromium } from "playwright-core";
import { createServer, preview } from "vite";
import { loadBruin } from "../sdk/dist/runtime.js";
import { MeshBuilder } from "../sdk/dist/mesh-builder.js";
import { fixtures } from "./fixtures.mjs";
import { HASH, paintSample } from "./painting-sample.mjs";

const demo = (name) => fileURLToPath(new URL(`../examples/${name}`, import.meta.url));
const root = demo("orb-collector");
const output = fileURLToPath(new URL("./output", import.meta.url));
await mkdir(output, { recursive: true });

const servers = [];
/** Serves one demo and returns its URL. */
async function serve(name) {
  let server;
  if (process.argv.includes("--dev")) {
    server = await createServer({ root: demo(name), logLevel: "warn" });
    await server.listen();
  } else {
    server = await preview({ root: demo(name), logLevel: "warn" });
  }
  servers.push(server);
  return server.resolvedUrls.local[0];
}
const url = await serve("orb-collector");

const browser = await chromium.launch({
  ...(process.env.CHROME_PATH
    ? { executablePath: process.env.CHROME_PATH }
    : { channel: "chrome" }),
  // Lets machines without a usable GPU fall back to software rendering.
  // The second lets a page make sound without a click, as a test has none.
  args: ["--enable-unsafe-swiftshader", "--autoplay-policy=no-user-gesture-required"],
});

const problems = [];
let failed = 0;
let running = "starting up";

// A stuck browser or server must not hang the run.
setTimeout(() => {
  console.log(`\nTimed out while ${running}`);
  process.exit(1);
}, 240_000).unref();

async function check(name, run) {
  running = `checking "${name}"`;
  try {
    await run();
    console.log(`  ok    ${name}`);
  } catch (error) {
    failed++;
    console.log(`  FAIL  ${name}\n        ${error.message.replaceAll("\n", "\n        ")}`);
  }
}

try {
  const page = await browser.newPage({ viewport: { width: 1280, height: 720 } });
  page.on("pageerror", (error) => problems.push(error.message));
  page.on("console", (message) => {
    const text = message.text();
    if (message.type() === "error" || /GL_INVALID|WebGL:/.test(text)) problems.push(text);
  });

  // The canvas has id "game", so `window.game` exists before the game does.
  const loaded = (name = "game") =>
    page.waitForFunction((n) => window[n]?.engine, name, { timeout: 15000 });
  await page.goto(url);
  await loaded();
  await page.waitForTimeout(1500);

  /** Renders, then samples the canvas in the same task, before it is cleared. */
  const sample = () =>
    page.evaluate(() => {
      const { engine } = window.game;
      engine.render();
      const gl = engine.canvas.getContext("webgl2");
      const error = gl.getError();
      const copy = document.createElement("canvas");
      copy.width = 160;
      copy.height = 90;
      const context = copy.getContext("2d");
      context.drawImage(engine.canvas, 0, 0, 160, 90);
      const { data } = context.getImageData(0, 0, 160, 90);
      const colors = new Set();
      for (let i = 0; i < data.length; i += 4) {
        colors.add(`${data[i] >> 3},${data[i + 1] >> 3},${data[i + 2] >> 3}`);
      }
      return { error, colors: colors.size, stats: engine.stats };
    });

  await check("renders the scene without GL errors", async () => {
    const { error, colors, stats } = await sample();
    assert.equal(error, 0, "gl.getError()");
    assert.ok(colors > 50, `only ${colors} distinct colors on screen`);
    assert.ok(stats.drawCalls > 5, JSON.stringify(stats));
    assert.ok(stats.triangles > 1000, JSON.stringify(stats));
  });
  await page.screenshot({ path: `${output}/demo.png` });

  const player = () => page.evaluate(() => window.game.level.player.position);

  await check("physics rests the player on the floor", async () => {
    const [, y] = await player();
    assert.ok(Math.abs(y - 0.6) < 0.05, `player height ${y}`);
  });

  await check("keyboard input moves the player", async () => {
    const before = await player();
    await page.keyboard.down("KeyW");
    await page.waitForTimeout(500);
    await page.keyboard.up("KeyW");
    const after = await player();
    assert.ok(after[2] < before[2] - 0.5, `z went from ${before[2]} to ${after[2]}`);
  });

  await check("space jumps", async () => {
    await page.evaluate(() => {
      const { player } = window.game.level;
      player.position = [0, 0.6, 8];
      player.velocity = [0, 0, 0];
    });
    await page.waitForTimeout(200);
    await page.keyboard.press("Space", { delay: 50 });
    await page.waitForTimeout(150);
    const [, y] = await player();
    assert.ok(y > 1, `height ${y}`);
  });

  await check("sensor collisions collect coins", async () => {
    // Start fresh: the movement checks may already have picked up a coin.
    await page.keyboard.press("KeyR", { delay: 50 });
    await page.waitForTimeout(200);
    await page.evaluate(() => {
      const { level } = window.game;
      level.player.position = level.coins[0].position;
    });
    await page.waitForFunction(() => !window.game.level.coins[0].alive, undefined, {
      timeout: 3000,
    });
    assert.equal(await page.evaluate(() => window.game.level.collected), 1);
    assert.match(await page.evaluate(() => window.game.hud.score), /Coins: 1 \/ 12/);
  });

  await check("clicking a crate picks and shoves it", async () => {
    await page.keyboard.press("KeyR", { delay: 50 });
    await page.waitForTimeout(1200);
    const target = await page.evaluate(() => {
      const { engine } = window.game;
      for (let y = 0; y < 720; y += 8) {
        for (let x = 0; x < 1280; x += 8) {
          let crate = engine.pick(x, y)?.entity;
          while (crate && crate.name !== "crate") crate = crate.parent;
          if (crate) {
            window.picked = crate;
            window.before = crate.position;
            return { x, y };
          }
        }
      }
    });
    assert.ok(target, "no crate is visible");
    await page.mouse.click(target.x, target.y, { delay: 50 });
    await page.waitForTimeout(300);
    const moved = await page.evaluate(() => {
      const p = window.picked.position;
      return Math.hypot(...p.map((v, i) => v - window.before[i]));
    });
    assert.ok(moved > 0.3, `crate moved ${moved}`);
  });

  await check("API errors are thrown and leave the engine usable", async () => {
    const messages = await page.evaluate(() => {
      const { engine } = window.game;
      const attempt = (fn) => {
        try {
          fn();
          return "did not throw";
        } catch (error) {
          return error.message;
        }
      };
      const parent = engine.spawn();
      const child = engine.spawn({ parent });
      const count = engine.stats.entities;
      const results = [
        attempt(() => (parent.parent = child)),
        attempt(() => child.addBody({ shape: { type: "sphere", radius: 1 } })),
        attempt(() => engine.createMesh({ positions: [0, 0, 0], indices: [0, 1, 2] })),
        attempt(() => engine.createMesh({ positions: [0, 0, 0], indices: [-1, 0, 0] })),
        attempt(() => engine.createMaterial({ color: "tomato" })),
        attempt(() => engine.spawn({ body: { shape: { type: "sphere", radius: -1 } } })),
      ];
      if (engine.stats.entities !== count) results.push("leaked an entity");
      parent.destroy();
      parent.destroy();
      results.push(child.alive ? "child survived" : attempt(() => child.position));
      return results;
    });
    const expected = [
      /descendant of itself/,
      /without a parent/,
      /out of range/,
      /Invalid mesh index/,
      /Invalid color/,
      /must be positive/,
      /does not exist/,
    ];
    assert.equal(messages.length, expected.length, messages.join("\n"));
    expected.forEach((pattern, i) => assert.match(messages[i], pattern));
    assert.equal((await sample()).error, 0);
  });

  await check("destroying inside a collision handler still ends the contact", async () => {
    const log = await page.evaluate(async () => {
      const { engine } = window.game;
      const shape = { type: "sphere", radius: 1 };
      const position = [0, 50, 0];
      const trigger = engine.spawn({ position, body: { type: "static", sensor: true, shape } });
      const visitor = engine.spawn({ position, body: { shape, gravityScale: 0 } });
      const seen = [];
      visitor.onCollision(({ other, started }) => {
        seen.push(`${started ? "start" : "end"} alive=${other.alive}`);
        if (started) other.destroy();
      });
      await new Promise((resolve) => setTimeout(resolve, 200));
      const result = { seen, trigger: trigger.alive };
      visitor.destroy();
      return result;
    });
    assert.deepEqual(log, { seen: ["start alive=true", "end alive=false"], trigger: false });
  });

  await check("rigid bodies tumble, spin and take every shape", async () => {
    const result = await page.evaluate(() => {
      const { engine } = window.game;
      const mesh = engine.createBox();
      const floor = engine.spawn({
        position: [200, -0.5, 0],
        body: { type: "static", shape: { type: "box", size: [60, 1, 20] } },
      });
      const shapes = [
        { type: "capsule", radius: 0.3, height: 1 },
        { type: "cylinder", radius: 0.5, height: 1 },
        { type: "convexHull", mesh },
        { type: "box", size: [1, 1, 1] },
      ];
      const resting = shapes.map((shape, i) =>
        engine.spawn({ position: [185 + i * 3, 0.7, 0], body: { shape } }),
      );
      const tipped = engine.spawn({
        position: [200, 2, 0],
        euler: [0, 0, 0.5],
        body: { shape: { type: "box", size: [1, 1, 1] } },
      });
      const wheel = engine.spawn({
        position: [205, 0.5, 0],
        body: { shape: { type: "sphere", radius: 0.5 }, gravityScale: 0 },
      });
      wheel.applyImpulse([1, 0, 0], [205, 1, 0]);
      const spin = wheel.angularVelocity[2];
      const locked = engine.spawn({
        position: [210, 2, 0],
        euler: [0, 0, 0.5],
        body: { shape: { type: "box", size: [1, 1, 1] }, lockRotation: true },
      });
      for (let i = 0; i < 150; i++) engine.step(1 / 60);
      const rotate = ([x, y, z, w]) => [2 * (x * y - w * z), 1 - 2 * (x * x + z * z), 2 * (y * z + w * x)];
      let refused;
      try {
        engine.spawn({ body: { shape: { type: "mesh", mesh } } });
      } catch (error) {
        refused = error.message;
      }
      const out = {
        heights: resting.map((e) => Math.round(e.position[1] * 10) / 10),
        flat: Math.max(...rotate(tipped.rotation).map(Math.abs)),
        locked: locked.rotation[2],
        spin,
        refused,
      };
      for (const e of [floor, tipped, wheel, locked, ...resting]) e.destroy();
      mesh.destroy();
      return out;
    });
    assert.deepEqual(result.heights, [0.5, 0.5, 0.5, 0.5]);
    assert.ok(result.flat > 0.99, `tilted box ended at ${result.flat}`);
    assert.ok(Math.abs(result.locked - Math.sin(0.25)) < 1e-3, `${result.locked}`);
    assert.ok(result.spin < -1, `spin ${result.spin}`);
    assert.match(result.refused, /convex hull/);
  });

  await check("demo models load with their hierarchy and textures", async () => {
    const result = await page.evaluate(() => {
      const { engine } = window.game;
      const entities = [...engine.entities];
      const crate = engine.find("crate").find("Crate");
      const tree = entities.find((e) => e.name === "Tree");
      const o = crate.material.options;
      return {
        maps: [o.texture, o.normalTexture, o.metallicRoughnessTexture, o.occlusionTexture].map(
          (t) => t?.colorSpace,
        ),
        // One child per primitive of a multi part mesh.
        foliage: tree.find("Foliage").children.length,
        trunk: Boolean(tree.find("Trunk").mesh),
      };
    });
    assert.deepEqual(result, {
      maps: ["srgb", "linear", "linear", "linear"],
      foliage: 3,
      trunk: true,
    });
  });

  // A bare scene for pixel exact checks of imported materials.
  const files = fixtures();
  await page.route("**/fixtures/*", (route) => {
    const body = files[new URL(route.request().url()).pathname.split("/").pop()];
    return route.fulfill(body ? { body } : { status: 404 });
  });
  await page.evaluate(() => {
    const { engine } = window.game;
    engine.stop();
    for (const entity of [...engine.entities]) entity.destroy();
    engine.environment.setFog(null).setBackground("#000000");
    engine.camera.position = [0, 0, 5];
    engine.camera.lookAt([0, 0, 0]);
    engine.camera.setOrthographic({ height: 2 });
    /** The color at a point of the view, with x and y in -1..1. */
    window.pixel = (x, y) => {
      engine.render();
      const gl = engine.canvas.getContext("webgl2");
      const out = new Uint8Array(4);
      const px = gl.drawingBufferWidth / 2 + (x * gl.drawingBufferHeight) / 2;
      const py = (gl.drawingBufferHeight / 2) * (1 + y);
      gl.readPixels(px, py, 1, 1, gl.RGBA, gl.UNSIGNED_BYTE, out);
      return [...out].slice(0, 3);
    };
    window.show = async (url) => {
      const model = await engine.loadModel(url);
      const instance = model.instantiate();
      return { model, instance };
    };
  });

  await check("external files, cut-out transparency and vertex colors", async () => {
    const result = await page.evaluate(async () => {
      const { model, instance } = await window.show("fixtures/cutout.gltf");
      const colors = [window.pixel(-0.5, 0), window.pixel(0.5, 0)];
      const warnings = model.warnings;
      instance.destroy();
      model.destroy();
      return { colors, warnings };
    });
    // The left half of the texture is transparent; the right is white, tinted
    // by green vertex colors.
    assert.deepEqual(result, {
      colors: [
        [0, 0, 0],
        [0, 255, 0],
      ],
      warnings: [],
    });
  });

  await check("normal maps are oriented as glTF specifies", async () => {
    const brightness = await page.evaluate(async () => {
      const { engine } = window.game;
      engine.environment
        .setAmbient({ intensity: 0.1 })
        .setSun({ direction: [0, -1, -1], intensity: 1, shadows: false });
      const results = {};
      for (const name of ["flat", "up", "down"]) {
        const { model, instance } = await window.show(`fixtures/normal-${name}.glb`);
        results[name] = window.pixel(0, 0)[0];
        instance.destroy();
        model.destroy();
      }
      return results;
    });
    // The sun is above, so normals tilted toward the top of the texture are lit
    // more than flat ones, and those tilted down less.
    const { flat, up, down } = brightness;
    assert.ok(up > flat + 15 && flat > down + 15, JSON.stringify(brightness));
  });

  await check("skinned meshes follow their animation on the GPU and in raycasts", async () => {
    const result = await page.evaluate(async () => {
      const { engine } = window.game;
      const { model, instance } = await window.show("fixtures/skinned.glb");
      const { animator } = instance;
      const finished = [];
      animator.onFinished((name) => finished.push(name));
      animator.play("Move", { loop: false });
      const poses = [0, 1].map((time) => {
        animator.time = time;
        engine.step(0);
        return [-0.5, 0.5].map((x) => ({
          green: window.pixel(x, 0)[1],
          hit: engine.raycast([x, 0, 5], [0, 0, -1])?.entity.name ?? null,
        }));
      });
      animator.play("Move", { loop: false, restart: true });
      for (let i = 0; i < 4; i++) engine.step(0.4);
      let unknown;
      try {
        animator.play("Nope");
      } catch (error) {
        unknown = error.message;
      }
      model.destroy();
      let destroyed;
      try {
        animator.play("Move");
      } catch (error) {
        destroyed = error.message;
      }
      const clips = animator.clips;
      instance.destroy();
      return { poses, finished, unknown, destroyed, clips };
    });
    const shown = { green: 255, hit: "Mesh" };
    const empty = { green: 0, hit: null };
    assert.deepEqual(result.poses, [
      [shown, empty],
      [empty, shown],
    ]);
    assert.deepEqual(result.finished, ["Move"]);
    assert.deepEqual(result.clips, ["Move"]);
    assert.match(result.unknown, /Available: "Move"/);
    assert.match(result.destroyed, /destroyed/);
    assert.equal((await sample()).error, 0);
  });

  await check("morph targets move each instance on the GPU and in raycasts", async () => {
    const result = await page.evaluate(async () => {
      const { engine } = window.game;
      const model = await engine.loadModel("fixtures/morph.glb");
      const [above, below] = [0.35, -0.65].map((y) => model.instantiate({ position: [0, y, 0] }));
      const at = (x, y) => ({
        green: window.pixel(x, y)[1],
        hit: engine.raycast([x, y, 5], [0, 0, -1]) !== null,
      });
      const look = () => [at(0, 0.35), at(0.5, 0.35), at(0, -0.65), at(0.5, -0.65), at(0, -0.05)];
      const rest = look();
      below.setMorph("right", 1);
      const one = look();
      above.setMorph("right", 1).setMorph("up", 0.5);
      below.setMorph("right", 0).setMorph("up", 1);
      const both = { raised: at(0.5, 0.65), lifted: at(0, -0.05), left: at(0, -0.65) };
      const error = (run) => {
        try {
          run();
        } catch (thrown) {
          return thrown.message;
        }
      };
      const out = {
        warnings: model.warnings,
        names: above.morphs,
        weight: below.getMorph("up"),
        rest,
        one,
        both,
        draws: engine.stats.drawCalls,
        unknown: error(() => above.setMorph("jaw", 1)),
        infinite: error(() => above.setMorph("up", Infinity)),
      };
      for (const entity of [above, below]) entity.destroy();
      model.destroy();
      return out;
    });
    const shown = { green: 255, hit: true };
    const empty = { green: 0, hit: false };
    assert.deepEqual(result.warnings, []);
    assert.deepEqual(result.names, ["right", "up"]);
    assert.equal(result.weight, 1);
    assert.deepEqual(result.rest, [shown, empty, shown, empty, empty]);
    assert.deepEqual(result.one, [shown, empty, empty, shown, empty]);
    assert.deepEqual(result.both, { raised: shown, lifted: shown, left: empty });
    assert.equal(result.draws, 1, "instances of a morphing mesh share a draw call");
    assert.match(result.unknown, /No morph target "jaw".*"right", "up"/);
    assert.match(result.infinite, /finite/);
  });

  await check("morph targets turn normals, ride on skins and cast shadows", async () => {
    const result = await page.evaluate(async () => {
      const { engine } = window.game;
      engine.environment
        .setAmbient({ intensity: 0.1 })
        .setSun({ direction: [0, 0, -1], intensity: 1, shadows: false });
      let { model, instance } = await window.show("fixtures/morph-normals.glb");
      const facing = window.pixel(0, 0)[0];
      instance.setMorph("turn", 1);
      const turned = window.pixel(0, 0)[0];
      instance.destroy();
      model.destroy();

      ({ model, instance } = await window.show("fixtures/morph-skinned.glb"));
      instance.animator.play("Move", { loop: false });
      instance.animator.time = 1;
      engine.step(0);
      instance.setMorph("up", 1);
      const skinned = {
        there: window.pixel(0.5, 0.6)[1],
        gone: window.pixel(0.5, 0)[1],
        hit: engine.raycast([0.5, 0.6, 5], [0, 0, -1])?.entity.name ?? null,
      };
      instance.destroy();
      model.destroy();

      // A wall behind the square, with the sun from the side: the shadow falls
      // half a unit to the right of it.
      engine.environment.setSun({ direction: [1, 0, -1], shadows: true, shadowExtent: 3 });
      const mesh = engine.createPlane({ width: 6, depth: 6 });
      const wall = engine.spawn({ mesh, position: [0, 0, -0.5], euler: [Math.PI / 2, 0, 0] });
      ({ model, instance } = await window.show("fixtures/morph.glb"));
      const before = window.pixel(0.5, 0)[0];
      instance.setMorph("up", 1);
      const after = window.pixel(0.5, 0)[0];
      const moved = window.pixel(0.5, 0.6)[0];
      instance.destroy();
      model.destroy();
      wall.destroy();
      mesh.destroy();
      engine.environment.setSun({ shadows: false });
      return { facing, turned, skinned, before, after, moved };
    });
    assert.ok(result.facing > result.turned + 40, JSON.stringify(result));
    assert.deepEqual(result.skinned, { there: 255, gone: 0, hit: "Mesh" });
    assert.ok(result.after > result.before + 30, JSON.stringify(result));
    assert.ok(result.after > result.moved + 30, JSON.stringify(result));
  });

  await check("a face capture is performed on a model as the engine steps", async () => {
    const result = await page.evaluate(async () => {
      const { engine } = window.game;
      const model = await engine.loadModel("fixtures/morph.glb");
      const instance = model.instantiate({ position: [0, 0.35, 0] });
      const text = (value) => new TextEncoder().encode(JSON.stringify(value));
      const line = await engine.loadFaceCapture(text({
        format: "bruin-face-capture",
        version: 1,
        shapes: ["right", "up"],
        frames: [{ t: 0, weights: [0, 0] }, { t: 1, weights: [1, 0] }],
      }));
      const refused = await engine.loadFaceCapture(text({})).then(() => "loaded", (e) => e.message);
      const error = (run) => {
        try {
          run();
        } catch (thrown) {
          return thrown.message;
        }
      };

      let finished = 0;
      const acting = instance.playFace(line, { loop: false, fade: 0 });
      acting.onFinished(() => finished++);
      engine.step(0.5);
      const halfway = {
        weight: instance.getMorph("right"),
        time: acting.time,
        same: instance.face === acting,
      };
      engine.step(0.6);
      const end = {
        weight: instance.getMorph("right"),
        finished,
        hit: engine.raycast([0.5, 0.35, 5], [0, 0, -1]) !== null,
      };
      engine.step(0.1);
      const after = {
        weight: instance.getMorph("right"),
        playing: acting.playing,
        face: instance.face,
        finished,
      };

      // A live face, turning the whole model with the head.
      const turned = (angle) => {
        const [c, s] = [Math.cos(angle), Math.sin(angle)];
        return [c, 0, -s, 0, 0, 1, 0, 0, s, 0, c, 0, 0, 0, -60, 1];
      };
      const sample = { shapes: ["up"], weights: [1], head: turned(0.5), neutralHead: turned(0) };
      const live = instance.poseFace(sample, { turn: instance });
      const worn = instance.getMorph("up");
      engine.step(0);
      engine.step(0);
      const turn = instance.rotation[1];
      const kept = instance.poseFace(sample, { turn: instance }) === live;
      instance.stopFace({ fade: 0 });
      engine.step(0);
      const settled = { rotation: instance.rotation, position: instance.position };

      const plain = engine.spawn();
      const nothing = error(() => plain.playFace(line));
      const info = [line.duration, line.frames, line.calibrated, [...line.shapes]];
      const looping = instance.playFace(line);
      line.destroy();
      engine.step(0.25);
      const carried = looping.playing && instance.getMorph("right") > 0;
      const gone = error(() => instance.playFace(line));
      instance.destroy();
      plain.destroy();
      model.destroy();
      return {
        info, refused, halfway, end, after, worn, turn, kept, settled, nothing, carried, gone,
        left: looping.playing,
      };
    });
    assert.deepEqual(result.info, [1, 2, false, ["right", "up"]]);
    assert.match(result.refused, /invalid face capture/);
    assert.deepEqual(result.halfway, { weight: 0.5, time: 0.5, same: true });
    assert.deepEqual(result.end, { weight: 1, finished: 1, hit: true });
    assert.deepEqual(result.after, { weight: 0, playing: false, face: null, finished: 1 });
    assert.equal(result.worn, 1);
    assert.ok(Math.abs(result.turn - Math.sin(0.25)) < 1e-5, `turned ${result.turn}`);
    assert.ok(result.kept, "a live face is one performance");
    assert.deepEqual(result.settled.rotation, [0, 0, 0, 1]);
    assert.ok(Math.abs(result.settled.position[1] - 0.35) < 1e-6);
    assert.ok(Math.abs(result.settled.position[0]) < 1e-6);
    assert.match(result.nothing, /no morph targets/);
    assert.ok(result.carried, "a destroyed capture carries on where it plays");
    assert.match(result.gone, /does not exist/);
    assert.equal(result.left, false, "destroying the entity ends its performance");
  });

  await check("a capture's sound plays in time with its face", async () => {
    const result = await page.evaluate(async () => {
      const { engine } = window.game;
      const model = await engine.loadModel("fixtures/morph.glb");
      const instance = model.instantiate();
      // Two seconds of tone, as a sound file.
      const rate = 8000;
      const wav = new DataView(new ArrayBuffer(44 + rate * 4));
      const text = (at, s) => [...s].forEach((c, i) => wav.setUint8(at + i, c.charCodeAt(0)));
      text(0, "RIFF"); wav.setUint32(4, 36 + rate * 4, true); text(8, "WAVEfmt ");
      wav.setUint32(16, 16, true); wav.setUint16(20, 1, true); wav.setUint16(22, 1, true);
      wav.setUint32(24, rate, true); wav.setUint32(28, rate * 2, true);
      wav.setUint16(32, 2, true); wav.setUint16(34, 16, true); text(36, "data");
      wav.setUint32(40, rate * 4, true);
      for (let i = 0; i < rate * 2; i++) wav.setInt16(44 + i * 2, Math.sin(i / 3) * 3000, true);
      const capture = new TextEncoder().encode(JSON.stringify({
        format: "bruin-face-capture",
        version: 1,
        shapes: ["right"],
        frames: [{ t: 0, weights: [0] }, { t: 2, weights: [1] }],
        audio: { file: "voice.wav", offset: 0.2 },
      }));
      const asked = [];
      const read = async (path) => (asked.push(path), new Blob([wav.buffer]));
      const line = await engine.loadFaceCapture(capture, { read });
      const silent = await engine.loadFaceCapture(capture, { audio: false });
      const refused = await engine
        .loadFaceCapture(capture, { read: async () => new Blob(["not sound"]) })
        .then(() => "loaded", (e) => e.message);
      await new Promise((done) => setTimeout(done, 200));

      const acting = instance.playFace(line, { fade: 0, volume: 0.5 });
      const at = () => acting.soundPosition;
      engine.step(0.05);
      engine.step(0.05);
      const early = at();
      engine.step(0.4);
      const within = { sound: at(), time: acting.time, volume: acting.volume };
      engine.step(0);
      const paused = at();
      engine.step(0.05);
      const resumed = at();
      // A jump in the face moves the sound with it.
      acting.time = 1.5;
      engine.step(0.05);
      const sought = at();
      acting.stop({ fade: 0 });
      engine.step(0.05);
      const stopped = at();
      const muted = instance.playFace(line, { sound: false });
      engine.step(0.3);
      engine.step(0.3);
      const out = {
        asked, has: line.audio.duration, none: silent.audio, refused,
        early, within, paused, resumed, sought, stopped, muted: muted.soundPosition,
      };
      instance.destroy();
      model.destroy();
      line.destroy();
      silent.destroy();
      return out;
    });
    assert.deepEqual(result.asked, ["voice.wav"]);
    assert.ok(Math.abs(result.has - 2) < 0.05, String(result.has));
    assert.equal(result.none, null);
    assert.match(result.refused, /sound "voice.wav"/);
    const near = (a, b) => assert.ok(a !== null && Math.abs(a - b) < 0.1, `${a} is not ${b}`);
    assert.equal(result.early, null, "the sound starts later than the face");
    near(result.within.sound, result.within.time - 0.2);
    assert.equal(result.within.volume, 0.5);
    assert.equal(result.paused, null);
    near(result.resumed, 0.35);
    near(result.sought, 1.35);
    assert.equal(result.stopped, null);
    assert.equal(result.muted, null);
  });

  await check("a hand poses its fingers and closes round what it is given", async () => {
    const result = await page.evaluate(() => {
      const { engine } = window.game;
      const bone = (name, parent, position) => engine.spawn({ name, parent, position });
      const wrist = bone("RightHand", undefined, [0, 1, 0]);
      for (const [finger, z] of [["Index", 0.09], ["Middle", 0.03], ["Ring", -0.03]]) {
        let at = bone(`${finger}1`, wrist, [-0.2, 0, z]);
        for (let i = 2; i <= 4; i++) at = bone(`${finger}${i}`, at, [-0.1, 0, 0]);
      }
      const hand = engine.createHand(wrist);
      const tip = () => wrist.find("Index4").worldPosition;
      const straight = tip();
      hand.pose({ index: 0.5 }, { fade: 0 });
      engine.step(0.016);
      const posed = tip();
      const can = engine.spawn({ mesh: engine.createCylinder({ radiusTop: 0.07, radiusBottom: 0.07, height: 0.4 }) });
      hand.grip(can, { from: [0, -0.2, 0], to: [0, 0.2, 0], radius: 0.07 }, { fade: 0.5 });
      engine.step(0.25);
      const halfway = hand.curl("middle")[1];
      engine.step(0.25);
      const out = {
        digits: hand.digits,
        straight,
        posed,
        halfway,
        held: hand.curl("middle"),
        parent: can.parent === wrist,
        below: can.worldPosition[1] < 1,
      };
      hand.relax({ fade: 0 });
      engine.step(0.016);
      out.relaxed = tip();
      let error = "";
      try {
        hand.pose({ toe: 1 });
      } catch (thrown) {
        error = thrown.message;
      }
      out.error = error;
      hand.destroy();
      wrist.destroy();
      return out;
    });
    assert.deepEqual(result.digits, ["index", "middle", "ring"]);
    assert.ok(result.posed[1] < result.straight[1] - 0.1, JSON.stringify(result));
    assert.ok(result.held[1] > 0.3, JSON.stringify(result));
    assert.ok(result.halfway > 0 && result.halfway < result.held[1], JSON.stringify(result));
    assert.ok(result.parent && result.below, JSON.stringify(result));
    assert.ok(Math.abs(result.relaxed[1] - 1) < 1e-5, JSON.stringify(result));
    assert.match(result.error, /no digit "toe"/);
  });

  await check("the engine draws boxes, images and text over the view", async () => {
    const result = await page.evaluate(async () => {
      const { engine } = window.game;
      const { ui, canvas } = engine;
      const gl = canvas.getContext("webgl2");
      const scale = canvas.width / canvas.clientWidth;
      /** The color at a place in CSS pixels. */
      const at = (x, y) => {
        const out = new Uint8Array(4);
        gl.readPixels(Math.round(x * scale), canvas.height - 1 - Math.round(y * scale), 1, 1,
          gl.RGBA, gl.UNSIGNED_BYTE, out);
        return [...out.slice(0, 3)];
      };
      const font = await ui.loadFont("bold");
      const pixels = new Uint8Array([40, 200, 90, 255, 40, 200, 90, 255,
        40, 200, 90, 255, 40, 200, 90, 255]);
      const texture = engine.createTexture({ width: 2, height: 2, data: pixels });
      const draw = () => {
        ui.box({ x: 10, y: 10, width: 100, height: 60, color: "#3366cc", radius: 20,
          border: { width: 4, color: "#ff0000" } });
        ui.box({ x: 10, y: 80, width: 100, height: 100, color: "#000000",
          gradient: { to: "#ffffff" } });
        ui.box({ x: 130, y: 10, width: 60, height: 60, color: "#ffffff", opacity: 0.5 });
        ui.box({ x: 130, y: 10, width: 60, height: 60 });
        ui.image(texture, { x: 10, y: 190, width: 50, height: 50 });
        ui.box({ x: 200, y: 10, width: 120, height: 50, color: "#000000" });
        return ui.text("HHHH", { x: 260, y: 15, font, size: 32, align: "center" });
      };
      const frame = (post) => {
        engine.setPostProcessing(post);
        engine.render();
        const under = at(160, 40);
        const size = draw();
        engine.render();
        // The brightest pixel of a row through the letters.
        let ink = 0;
        for (let x = 200; x < 320; x++) ink = Math.max(ink, at(x, 35)[0]);
        return {
          size, ink, under,
          fill: at(60, 40), border: at(12, 40), corner: at(11, 11),
          top: at(60, 82)[0], bottom: at(60, 178)[0],
          faded: at(160, 40), image: at(35, 215),
          error: gl.getError(),
        };
      };
      const plain = frame(null);
      const glowing = frame({ bloom: { strength: 0.5 } });
      engine.setPostProcessing(null);
      engine.render();
      const gone = at(60, 40);
      const measured = ui.measure("HHHH", { font, size: 32 });
      const wrapped = ui.measure("one two three", { font, size: 20, maxWidth: 60 });
      let error = "";
      font.destroy();
      try {
        ui.text("x", { x: 0, y: 0, font });
      } catch (thrown) {
        error = thrown.message;
      }
      texture.destroy();
      return { plain, glowing, gone, measured, wrapped, error };
    });
    for (const frame of [result.plain, result.glowing]) {
      assert.equal(frame.error, 0);
      assert.deepEqual(frame.fill, [0x33, 0x66, 0xcc]);
      assert.deepEqual(frame.border, [255, 0, 0]);
      assert.notDeepEqual(frame.corner, [255, 0, 0], "the corner is not rounded");
      assert.ok(frame.top < 20 && frame.bottom > 235, JSON.stringify(frame));
      // Half white over what was there.
      assert.ok(Math.abs(frame.faded[0] - (255 + frame.under[0]) / 2) < 3, JSON.stringify(frame));
      assert.deepEqual(frame.image, [40, 200, 90]);
      assert.ok(frame.ink > 240, `no text: ${frame.ink}`);
      assert.deepEqual(frame.size, result.measured);
    }
    assert.notDeepEqual(result.gone, [0x33, 0x66, 0xcc], "it outlived its frame");
    assert.equal(result.wrapped.height, 75);
    assert.match(result.error, /destroyed/);
  });

  await check("a painting paints, and makes a texture", async () => {
    // The function is sent as text, as the demo's bundle has no module of it.
    const result = await page.evaluate(async (source) => {
      const paint = new Function(`return (${source})`)();
      const { pixels, ...rest } = await paint(window.game.engine);
      const canvas = document.createElement("canvas");
      [canvas.width, canvas.height] = rest.size;
      const image = new ImageData(new Uint8ClampedArray(pixels), ...rest.size);
      canvas.getContext("2d").putImageData(image, 0, 0);
      return { ...rest, png: canvas.toDataURL() };
    }, paintSample.toString());
    await writeFile(`${output}/painting.png`, Buffer.from(result.png.split(",")[1], "base64"));
    assert.deepEqual(result.size, [256, 192]);
    assert.ok(result.wide > 100 && result.wide < 256, `text is ${result.wide} wide`);
    assert.equal(result.hash, HASH, "see tests/output/painting.png");
  });

  await check("a menu file is laid out and worked with the mouse and keyboard", async () => {
    const started = await page.evaluate(async () => {
      const { engine } = window.game;
      const picture = new OffscreenCanvas(4, 4);
      const paint = picture.getContext("2d");
      paint.fillStyle = "#ff00ff";
      paint.fillRect(0, 0, 4, 4);
      const png = await picture.convertToBlob();
      const button = (id, text) => ({
        type: "button", id, action: id, style: "choice", text,
      });
      const file = {
        format: "bruin-ui",
        version: 1,
        images: { mark: "mark.png" },
        styles: {
          choice: {
            width: 200, height: 40, background: "#204080",
            focus: { background: "#20a040" },
          },
        },
        root: {
          align: "center", justify: "center", gap: 10,
          children: [
            { type: "image", id: "mark", image: "mark", width: 40, height: 40 },
            button("play", "Play"),
            button("quit", "Quit"),
          ],
        },
      };
      const asked = [];
      const menu = await engine.ui.load(new TextEncoder().encode(JSON.stringify(file)), {
        read: async (path) => (asked.push(path), png),
      });
      const log = [];
      menu.onAction((action, id) => log.push(`${action}:${id}`));
      menu.onCancel(() => log.push("cancel"));
      menu.show();
      window.menuTest = { menu, log };
      const { clientWidth: width, clientHeight: height } = engine.canvas;
      return { asked, width, height, shown: menu.shown };
    });
    try {
      assert.deepEqual(started.asked, ["mark.png"]);
      assert.ok(started.shown);

      // A column of 40, 40 and 40 with two gaps, in the middle of the view.
      const x = started.width / 2;
      const top = (started.height - 140) / 2;
      const play = top + 70;
      const quit = top + 120;
      // One turn of the game loop, which earlier checks have stopped.
      const frame = () =>
        page.evaluate(() => {
          window.game.engine.render();
          window.game.engine.input.endFrame();
        });
      /** The color at a place, read in the same task as a render. */
      const at = (px, py) =>
        page.evaluate(([px, py]) => {
          const { engine } = window.game;
          const { canvas } = engine;
          const gl = canvas.getContext("webgl2");
          const scale = canvas.width / canvas.clientWidth;
          const out = new Uint8Array(4);
          engine.render();
          gl.readPixels(Math.round(px * scale), canvas.height - 1 - Math.round(py * scale), 1, 1,
            gl.RGBA, gl.UNSIGNED_BYTE, out);
          return [...out.slice(0, 3)];
        }, [px, py]);

      await frame();
      assert.deepEqual(await at(x, top + 20), [255, 0, 255], "the image");
      assert.deepEqual(await at(x - 90, play), [32, 160, 64], "the first button has the focus");
      assert.deepEqual(await at(x - 90, quit), [32, 64, 128]);

      await page.keyboard.press("ArrowDown", { delay: 50 });
      await frame();
      assert.deepEqual(await at(x - 90, quit), [32, 160, 64]);
      await page.keyboard.press("Enter", { delay: 50 });
      await frame();

      await page.mouse.move(x, play);
      await frame();
      const cursor = () => page.evaluate(() => window.game.engine.canvas.style.cursor);
      assert.equal(await cursor(), "pointer");
      await page.mouse.click(x, play, { delay: 50 });
      await frame();

      const ended = await page.evaluate(async () => {
        const { menu, log } = window.menuTest;
        menu.set("play", { visible: false });
        menu.focus("quit");
        menu.hide();
        const shown = menu.shown;
        menu.destroy();
        let error = "";
        try {
          menu.show();
        } catch (thrown) {
          error = thrown.message;
        }
        let refused = "";
        try {
          await window.game.engine.ui.load(new TextEncoder().encode('{"format":"bruin-ui"}'));
        } catch (thrown) {
          refused = thrown.message;
        }
        delete window.menuTest;
        return { log, shown, error, refused };
      });
      await frame();
      assert.deepEqual(ended.log, ["quit:quit", "play:play"]);
      assert.equal(ended.shown, false);
      assert.match(ended.error, /destroyed/);
      assert.match(ended.refused, /invalid ui file: version/);
      assert.equal(await cursor(), "");
    } finally {
      await page.evaluate(() => window.menuTest?.menu.destroy());
    }
  });

  await check("bad models are rejected without leaking or breaking the engine", async () => {
    const result = await page.evaluate(async () => {
      const { engine } = window.game;
      const message = (promise) =>
        promise.then(
          () => "loaded",
          (error) => error.message,
        );
      const bytes = async (name) => (await fetch(`fixtures/${name}`)).arrayBuffer();
      const messages = [
        await message(engine.loadModel("fixtures/missing.glb")),
        await message(engine.loadModel(new TextEncoder().encode("hello"))),
        await message(engine.loadModel(await bytes("cutout.gltf"))),
        await message(engine.loadModel("fixtures/draco.glb")),
        await message(engine.loadModel("fixtures/broken-image.glb")),
        await message(engine.loadModel("fixtures/remote.gltf")),
      ];
      // With a base URL the same bytes load from memory.
      const model = await engine.loadModel(await bytes("cutout.gltf"), {
        baseUrl: "fixtures/",
      });
      const instance = model.instantiate();
      model.destroy();
      const result = { messages, orphan: instance.children[0].mesh };
      instance.destroy();
      return result;
    });
    const expected = [
      /HTTP 404/,
      /not a .gltf or .glb/,
      /pass baseUrl/,
      /KHR_draco_mesh_compression/,
      /decode|image/i,
      /only relative and data: URIs/,
    ];
    expected.forEach((pattern, i) => assert.match(result.messages[i], pattern));
    assert.equal(result.orphan, null);
    assert.equal((await sample()).error, 0);
    // The deliberately missing file is the one expected console error.
    const index = problems.findIndex((p) => p.includes("404"));
    if (index >= 0) problems.splice(index, 1);
  });

  await check("custom meshes, image textures and an orthographic camera", async () => {
    await page.evaluate(async () => {
      const { engine } = window.game;
      engine.stop();
      const source = document.createElement("canvas");
      source.width = source.height = 64;
      const context = source.getContext("2d");
      context.fillStyle = "#ff00ff";
      context.fillRect(0, 0, 64, 64);
      const texture = await engine.createTextureFromImage(source);
      const mesh = engine.createMesh({ positions: [-3, -3, 0, 3, -3, 0, 0, 3, 0] });
      const material = engine.createMaterial({ texture, unlit: true });
      for (const entity of [...engine.entities]) entity.destroy();
      engine.spawn({ mesh, material });
      engine.environment.setFog(null);
      engine.camera.position = [0, 0, 5];
      engine.camera.lookAt([0, 0, 0]);
      engine.camera.setOrthographic({ height: 8 });
    });
    const center = () =>
      page.evaluate(() => {
        const { engine } = window.game;
        engine.render();
        const gl = engine.canvas.getContext("webgl2");
        const pixel = new Uint8Array(4);
        gl.readPixels(
          gl.drawingBufferWidth >> 1,
          gl.drawingBufferHeight >> 1,
          1,
          1,
          gl.RGBA,
          gl.UNSIGNED_BYTE,
          pixel,
        );
        return { pixel: [...pixel], error: gl.getError() };
      });
    assert.deepEqual(await center(), { pixel: [255, 0, 255, 255], error: 0 });

    // The same picture must come back after the GPU context is lost.
    await page.evaluate(async () => {
      const { engine } = window.game;
      const gl = engine.canvas.getContext("webgl2");
      const extension = gl.getExtension("WEBGL_lose_context");
      engine.run();
      const once = (name) =>
        new Promise((resolve) => engine.canvas.addEventListener(name, resolve, { once: true }));
      const lost = once("webglcontextlost");
      extension.loseContext();
      await lost;
      await new Promise((resolve) => setTimeout(resolve, 100));
      const restored = once("webglcontextrestored");
      extension.restoreContext();
      await restored;
      engine.stop();
    });
    assert.deepEqual(await center(), { pixel: [255, 0, 255, 255], error: 0 });
  });

  await check("ray traced shadows reach beyond the shadow map and follow the scene", async () => {
    const result = await page.evaluate(async () => {
      const { engine } = window.game;
      engine.stop();
      engine.environment
        .setFog(null)
        .setSun({ direction: [1, -1, 0], intensity: 1, shadows: true, shadowExtent: 1 });
      engine.camera.setOrthographic({ height: 20 }).setEuler(-Math.PI / 2, 0, 0);
      engine.camera.position = [500, 30, 0];
      const floorMesh = engine.createPlane({ width: 60, depth: 60 });
      const boxMesh = engine.createBox({ width: 4, height: 1, depth: 4 });
      const floor = engine.spawn({ mesh: floorMesh, position: [500, 0, 0] });
      // Its shadow falls 8 units along +X.
      const box = engine.spawn({ mesh: boxMesh, position: [500, 8, 0] });

      /** Brightness of the floor at a distance along X from the middle. */
      const light = (x) => {
        engine.render();
        const { width, height } = engine.canvas;
        const copy = document.createElement("canvas");
        copy.width = width;
        copy.height = height;
        const context = copy.getContext("2d");
        context.drawImage(engine.canvas, 0, 0);
        const scale = height / 20;
        return context.getImageData(width / 2 + x * scale, height / 2, 1, 1).data[1];
      };
      const read = () => ({ shadow: light(8), open: light(-8), stats: engine.stats });
      const out = { off: read() };
      engine.setRayTracing({});
      out.setting = engine.rayTracing;
      out.on = read();
      box.position = [492, 8, 0];
      out.moved = { there: light(0), gone: light(8) };
      box.position = [500, 8, 0];
      box.scale = [1, 1, 1];

      // Materials that rays skip leave the shadow to the map, which is too small here.
      const swaying = engine.createMaterial({ sway: 0.1 });
      box.material = swaying;
      out.swaying = read();
      box.material = null;
      box.castShadow = false;
      out.shadowless = read();
      box.castShadow = true;
      engine.environment.setSun({ shadows: false });
      out.sunOff = read();
      engine.environment.setSun({ shadows: true });

      // Destroying a mesh moves the others within the ray tracing data.
      floorMesh.destroy();
      floor.mesh = engine.createPlane({ width: 60, depth: 60 });
      out.rebuilt = read();
      boxMesh.destroy();
      out.destroyed = read();
      box.mesh = engine.createSphere({ radius: 2 });
      out.replaced = read();

      const lose = engine.canvas.getContext("webgl2").getExtension("WEBGL_lose_context");
      const event = (name) =>
        new Promise((resolve) => engine.canvas.addEventListener(name, resolve, { once: true }));
      const lost = event("webglcontextlost");
      lose.loseContext();
      await lost;
      const restored = event("webglcontextrestored");
      await new Promise((resolve) => setTimeout(resolve, 50));
      lose.restoreContext();
      await restored;
      out.restored = read();

      engine.setRayTracing(null);
      out.offAgain = read();
      out.settingOff = engine.rayTracing;
      out.error = engine.canvas.getContext("webgl2").getError();

      floor.destroy();
      box.destroy();
      engine.camera.setPerspective({});
      engine.environment.setFog({ near: 30, far: 65 }).setSun({ direction: [-0.5, -1, -0.35], shadowExtent: 24 });
      return out;
    });
    const lit = ({ shadow, open }) => shadow > open - 8;
    const shaded = ({ shadow, open }) => shadow < open - 40;
    const say = (key) => `${key}: ${JSON.stringify(result[key])}`;
    for (const key of ["off", "swaying", "shadowless", "sunOff", "destroyed", "offAgain"]) {
      assert.ok(lit(result[key]), say(key));
    }
    for (const key of ["on", "rebuilt", "replaced", "restored"]) assert.ok(shaded(result[key]), say(key));
    assert.ok(result.moved.there < result.moved.gone - 40, say("moved"));
    assert.deepEqual(result.setting, { shadows: true });
    assert.equal(result.settingOff, null);
    assert.equal(result.off.stats.tracedInstances, 0);
    assert.ok(result.on.stats.tracedInstances > 2, say("on"));
    assert.ok(result.on.stats.tracedTriangles > 12, say("on"));
    assert.equal(result.offAgain.stats.tracedInstances, 0);
    assert.equal(result.error, 0);
  });

  await check("terrain surface maps bend light the right way on every side", async () => {
    const result = await page.evaluate(() => {
      const { engine } = window.game;
      engine.stop();
      engine.environment
        .setFog(null)
        .setAmbient({ intensity: 0.1 })
        .setSun({ intensity: 1, shadows: false });
      engine.camera.setOrthographic({ height: 4 });
      const pixel = (r, g, b, a, colorSpace) =>
        engine.createTexture({ width: 1, height: 1, data: new Uint8Array([r, g, b, a]) }, { colorSpace });
      const gray = pixel(128, 128, 128, 255, "srgb");
      /** A map leaning toward the texture's right (x) or top (y). */
      const leaning = (x, y, roughness = 255) => {
        const length = Math.hypot(x, y, 1);
        const encode = (v) => Math.round((v / length) * 127.5 + 127.5);
        return pixel(encode(x), encode(y), encode(1), roughness, "linear");
      };
      const material = engine.createMaterial({
        terrain: { layers: [gray, gray, gray, gray] },
      });
      /** A square facing `normal`, wholly of one layer. */
      const square = (normal, u, v, layer) => {
        const corners = [[-1, -1], [1, -1], [1, 1], [-1, 1]];
        const colors = [0, 0, 0, 0];
        colors[layer] = 1;
        const mesh = engine.createMesh({
          positions: corners.flatMap(([s, t]) => u.map((c, i) => 800 + c * s * 2 + v[i] * t * 2)),
          normals: corners.flatMap(() => normal),
          colors: corners.flatMap(() => colors),
          colorSpace: "linear",
          indices: [0, 1, 2, 0, 2, 3],
        });
        return engine.spawn({ mesh, material });
      };
      /** Brightness in the middle, lit from the direction `toSun`. */
      const light = (normal, toSun) => {
        engine.environment.setSun({ direction: toSun.map((c) => -c) });
        engine.camera.position = [800, 800, 800].map((c, i) => c + normal[i] * 5);
        engine.camera.lookAt([800, 800, 800]);
        engine.render();
        const copy = document.createElement("canvas");
        copy.width = copy.height = 1;
        const context = copy.getContext("2d");
        const { width, height } = engine.canvas;
        context.drawImage(engine.canvas, width / 2, height / 2, 1, 1, 0, 0, 1, 1);
        return context.getImageData(0, 0, 1, 1).data[1];
      };

      // [face, u, v with u x v = face, layer, lean, the way it should tip]
      const cases = [
        ["top, right", [0, 1, 0], [1, 0, 0], [0, 0, -1], 0, [0.8, 0], [1, 0, 0]],
        ["top, up", [0, 1, 0], [1, 0, 0], [0, 0, -1], 2, [0, 0.8], [0, 0, -1]],
        ["top rock", [0, 1, 0], [1, 0, 0], [0, 0, -1], 1, [0.8, 0], [1, 0, 0]],
        ["x side, right", [1, 0, 0], [0, 0, -1], [0, 1, 0], 1, [0.8, 0], [0, 0, 1]],
        ["x side, up", [1, 0, 0], [0, 0, -1], [0, 1, 0], 1, [0, 0.8], [0, -1, 0]],
        ["z side, right", [0, 0, 1], [1, 0, 0], [0, 1, 0], 1, [0.8, 0], [1, 0, 0]],
        ["z side, up", [0, 0, 1], [1, 0, 0], [0, 1, 0], 1, [0, 0.8], [0, -1, 0]],
      ];
      const out = {};
      for (const [name, normal, u, v, layer, [x, y], tip] of cases) {
        const entity = square(normal, u, v, layer);
        const map = leaning(x, y);
        material.set({ terrain: { layers: [gray, gray, gray, gray], surfaces: [map, map, map, map] } });
        const from = (sign) => light(normal, normal.map((c, i) => c + tip[i] * sign));
        out[name] = { toward: from(1), away: from(-1) };
        entity.mesh.destroy();
        entity.destroy();
      }

      const floor = square([0, 1, 0], [1, 0, 0], [0, 0, -1], 2);
      const level = leaning(0, 0);
      const maps = [level, level, level, level];
      const layers = [gray, gray, gray, gray];
      const overhead = () => light([0, 1, 0], [0.6, 1, 0]);
      material.set({ terrain: { layers } });
      out.plain = overhead();
      material.set({ terrain: { layers, wet: { level: 800, reach: 1 } } });
      out.wet = overhead();
      material.set({ terrain: { layers, wet: { level: 790, reach: 1 } } });
      out.dry = overhead();
      // Losing a map falls back to smooth ground rather than lighting nonsense.
      material.set({ terrain: { layers, surfaces: maps } });
      level.destroy();
      out.mapLost = overhead();
      try {
        material.set({ terrain: { layers, surfaces: layers } });
      } catch (error) {
        out.refused = error.message;
      }
      out.error = engine.canvas.getContext("webgl2").getError();
      floor.destroy();
      material.destroy();
      engine.camera.setPerspective({});
      engine.environment
        .setFog({ near: 30, far: 65 })
        .setAmbient({ intensity: 0.55 })
        .setSun({ direction: [-0.5, -1, -0.35], shadows: true });
      return out;
    });
    const { plain, wet, dry, mapLost, refused, error, ...sides } = result;
    for (const [name, { toward, away }] of Object.entries(sides)) {
      assert.ok(toward > away + 25, `${name}: ${toward} toward, ${away} away`);
    }
    assert.ok(wet < plain - 15, `wet ${wet}, plain ${plain}`);
    assert.ok(Math.abs(dry - plain) <= 1, `dry ${dry}, plain ${plain}`);
    assert.ok(Math.abs(mapLost - plain) <= 1, `map lost ${mapLost}, plain ${plain}`);
    assert.match(refused, /linear/);
    assert.equal(error, 0);
  });

  await check("post-processing leaves the picture alone until asked to change it", async () => {
    const result = await page.evaluate(async () => {
      const { engine } = window.game;
      engine.stop();
      engine.camera.setPerspective({});
      engine.camera.position = [0, 12, 18];
      engine.camera.lookAt([0, 0, 0]);
      const gl = engine.canvas.getContext("webgl2");
      const pixels = () => {
        engine.render();
        const copy = document.createElement("canvas");
        copy.width = 320;
        copy.height = 180;
        const context = copy.getContext("2d");
        context.drawImage(engine.canvas, 0, 0, 320, 180);
        return context.getImageData(0, 0, 320, 180).data;
      };
      /** The share of pixels that differ noticeably. */
      const changed = (a, b) => {
        let n = 0;
        for (let i = 0; i < a.length; i += 4) {
          if ([0, 1, 2].some((c) => Math.abs(a[i + c] - b[i + c]) > 3)) n++;
        }
        return n / (a.length / 4);
      };
      const plain = pixels();
      engine.setPostProcessing({ bloom: false });
      const neutral = changed(plain, pixels());
      engine.setPostProcessing({ bloom: { strength: 0 } });
      const zero = changed(plain, pixels());
      engine.setPostProcessing(null);
      const off = changed(plain, pixels());
      return { neutral, zero, off, error: gl.getError() };
    });
    assert.ok(result.neutral < 0.01 && result.zero < 0.01 && result.off === 0, JSON.stringify(result));
    assert.equal(result.error, 0);
  });

  await check("bloom spreads from light sources only, and grading applies", async () => {
    const result = await page.evaluate(async () => {
      const { engine } = window.game;
      engine.environment.setFog(null).setBackground("#101010");
      engine.camera.setOrthographic({ height: 20 }).setEuler(-Math.PI / 2, 0, 0);
      engine.camera.position = [900, 30, 0];
      const mesh = engine.createBox({ width: 2, height: 1, depth: 2 });
      const lamp = engine.createMaterial({ color: "#000000", emissive: "#ff8020", emissiveIntensity: 4 });
      const paper = engine.createMaterial({ color: "#ffffff", unlit: true });
      const box = engine.spawn({ mesh, material: lamp, position: [900, 0, 0] });
      const gl = engine.canvas.getContext("webgl2");
      /** The color at an offset from the middle, in world units. */
      const at = (x, z = 0) => {
        engine.render();
        const { width, height } = engine.canvas;
        const copy = document.createElement("canvas");
        copy.width = width;
        copy.height = height;
        const context = copy.getContext("2d");
        context.drawImage(engine.canvas, 0, 0);
        const scale = height / 20;
        return [...context.getImageData(width / 2 + x * scale, height / 2 + z * scale, 1, 1).data].slice(0, 3);
      };
      const read = () => ({ middle: at(0), near: at(1.8), far: at(9, 8) });
      const out = { off: read() };
      engine.setPostProcessing({ bloom: { strength: 1 } });
      out.setting = engine.postProcessing;
      out.on = read();
      box.material = paper;
      out.paper = read();
      box.material = lamp;
      engine.setPostProcessing({ saturation: 0 });
      out.gray = read();
      engine.setPostProcessing({ bloom: false, vignette: 1 });
      box.scale = 30;
      out.vignette = { middle: at(0), corner: at(16, 9) };
      box.scale = 1;

      // A new size needs new targets.
      engine.setPostProcessing({ bloom: { strength: 1 } });
      const { width, height } = engine.canvas;
      engine.resize(width >> 1, height >> 1);
      out.resized = read();
      engine.resize(width, height);

      const lose = gl.getExtension("WEBGL_lose_context");
      const event = (name) =>
        new Promise((resolve) => engine.canvas.addEventListener(name, resolve, { once: true }));
      const lost = event("webglcontextlost");
      lose.loseContext();
      await lost;
      const restored = event("webglcontextrestored");
      await new Promise((resolve) => setTimeout(resolve, 50));
      lose.restoreContext();
      await restored;
      out.restored = read();

      // Together with ray tracing, which uses many of the same texture units.
      engine.environment.setSun({ shadows: true });
      engine.setRayTracing({});
      out.traced = read();
      engine.setRayTracing(null);
      try {
        engine.setPostProcessing({ contrast: Number.NaN });
      } catch (error) {
        out.refused = error.message;
      }
      out.kept = engine.postProcessing?.bloom?.strength;
      engine.setPostProcessing(null);
      out.error = gl.getError();

      box.destroy();
      engine.camera.setPerspective({});
      engine.environment.setFog({ near: 30, far: 65 }).setBackground("#27324a");
      return out;
    });
    const say = (key) => `${key}: ${JSON.stringify(result[key])}`;
    const { off, on, paper } = result;
    for (const key of ["on", "resized", "restored", "traced"]) {
      assert.ok(result[key].near[0] > off.near[0] + 25, say(key));
      // Warm light stays warm as it spreads.
      assert.ok(result[key].near[0] > result[key].near[2] + 10, say(key));
    }
    assert.ok(Math.abs(on.far[0] - off.far[0]) < 10, say("on"));
    assert.ok(Math.abs(paper.near[0] - off.near[0]) <= 2, say("paper"));
    const [r, g, b] = result.gray.middle;
    assert.ok(Math.max(r, g, b) - Math.min(r, g, b) <= 2, say("gray"));
    assert.ok(result.vignette.corner[0] < result.vignette.middle[0] * 0.6, say("vignette"));
    assert.deepEqual(result.setting.bloom, { strength: 1, threshold: 1.2 });
    assert.match(result.refused, /finite/);
    assert.equal(result.kept, 1);
    assert.equal(result.error, 0);
  });

  await check("a character follows a navigation path around a building", async () => {
    const result = await page.evaluate(() => {
      const { engine } = window.game;
      engine.stop();
      const made = [];
      const spawn = (options) => {
        const entity = engine.spawn(options);
        made.push(entity);
        return entity;
      };
      spawn({
        position: [600, -0.5, 0],
        body: { type: "static", shape: { type: "box", size: [40, 1, 40] } },
      });
      // An L shaped house between the start and the goal.
      const walls = engine.createPrism({
        points: [[-2, -8], [2, -8], [2, 4], [-6, 4], [-6, 1], [-2, 1]],
        height: 3,
      });
      spawn({ position: [600, 0, 0], mesh: walls, collider: walls });
      const nav = engine.createNavigation({
        min: [580, -2, -20],
        max: [620, 10, 20],
        cellSize: 0.5,
        radius: 0.6,
        height: 1.6,
        reachableFrom: [590, 0, 0],
      });
      const goal = [609, 0, -2];
      const walker = spawn({ position: [591, 0.1, -2] });
      const body = engine.createCharacter(walker, { radius: 0.4, height: 1.4 });
      const straight = nav.canWalkStraight(walker.position, goal);
      const first = nav.findPath(walker.position, goal);
      const inside = nav.nearestPoint([600, 0, -3], 0.5);
      let closest = Infinity;
      let steps = 0;
      for (; steps < 900; steps++) {
        const at = walker.position;
        closest = Math.hypot(at[0] - goal[0], at[2] - goal[2]);
        if (closest < 0.4) break;
        const next = nav.findPath(at, goal)?.[0];
        if (!next) break;
        const [dx, dz] = [next[0] - at[0], next[2] - at[2]];
        const size = Math.hypot(dx, dz) || 1;
        const speed = Math.min(6, size * 20);
        body.velocity = [(dx / size) * speed, body.velocity[1], (dz / size) * speed];
        engine.step(1 / 60);
      }
      const out = { straight, corners: first?.length, inside, closest, steps };
      nav.destroy();
      try {
        nav.findPath([0, 0, 0], goal);
      } catch (error) {
        out.destroyed = error.message;
      }
      try {
        engine.createNavigation({ min: [0, 0, 0], max: [0, 0, 0] });
      } catch (error) {
        out.refused = error.message;
      }
      try {
        engine.createPrism({ points: [[0, 0], [1, 1]] });
      } catch (error) {
        out.outline = error.message;
      }
      for (const entity of made) entity.destroy();
      walls.destroy();
      return out;
    });
    const say = JSON.stringify(result);
    assert.equal(result.straight, false, say);
    assert.ok(result.corners >= 2, say);
    assert.equal(result.inside, null, say);
    assert.ok(result.closest < 0.4, say);
    assert.match(result.destroyed, /destroyed/);
    assert.match(result.refused, /min below max/);
    assert.match(result.outline, /outline/);
  });

  await check("particles are drawn, fade, expire and project to the screen", async () => {
    const result = await page.evaluate(() => {
      const { engine } = window.game;
      engine.environment.setFog(null).setBackground("#000000");
      engine.camera.setPerspective({ fov: 1 });
      engine.camera.position = [700, 0, 10];
      engine.camera.lookAt([700, 0, 0]);
      const gl = engine.canvas.getContext("webgl2");
      const middle = () => {
        engine.render();
        const pixel = new Uint8Array(4);
        const { drawingBufferWidth: w, drawingBufferHeight: h } = gl;
        gl.readPixels(w >> 1, h >> 1, 1, 1, gl.RGBA, gl.UNSIGNED_BYTE, pixel);
        return [...pixel].slice(0, 3);
      };
      const out = { empty: middle() };
      const specks = engine.createParticles({ capacity: 4, glow: 2 });
      const burst = { position: [700, 0, 0], size: 3, color: "#ff0000", life: 1, opacity: 1 };
      specks.emit({ ...burst, count: 10 });
      out.count = specks.count;
      out.full = middle();
      engine.setPostProcessing({ bloom: { strength: 0.5, threshold: 0.2 } });
      out.bloomed = middle();
      engine.setPostProcessing(null);
      specks.emit({ ...burst, color: "#00ff00", opacity: [0.5, 0], count: 4 });
      out.mixed = middle();
      engine.step(0.6);
      out.alive = specks.count;
      engine.step(0.6);
      out.gone = specks.count;
      out.after = middle();

      const fire = engine.createParticles({ additive: true });
      fire.emit({ ...burst, color: "#800000", opacity: 1 });
      fire.emit({ ...burst, color: "#008000", opacity: 1 });
      out.added = middle();
      fire.clear();
      out.cleared = fire.count;

      const point = engine.camera.worldToScreen([702, 1, 0]);
      const ray = engine.camera.screenRay(point.x, point.y);
      const along = -ray.origin[2] / ray.direction[2];
      out.back = [0, 1].map((i) => ray.origin[i] + ray.direction[i] * along);
      out.behind = engine.camera.worldToScreen([700, 0, 20]);

      specks.destroy();
      fire.destroy();
      try {
        specks.emit(burst);
      } catch (error) {
        out.destroyed = error.message;
      }
      out.error = gl.getError();
      engine.environment.setFog({ near: 30, far: 65 }).setBackground("#27324a");
      return out;
    });
    const say = JSON.stringify(result);
    assert.deepEqual(result.empty, [0, 0, 0], say);
    assert.equal(result.count, 4, say);
    assert.ok(result.full[0] > 200 && result.full[1] < 20, say);
    assert.ok(result.bloomed[0] >= result.full[0], say);
    assert.ok(result.mixed[1] > 40 && result.mixed[0] < result.full[0], say);
    assert.equal(result.alive, 4, say);
    assert.equal(result.gone, 0, say);
    assert.deepEqual(result.after, [0, 0, 0], say);
    assert.ok(result.added[0] > 60 && result.added[1] > 60, say);
    assert.equal(result.cleared, 0, say);
    assert.ok(Math.abs(result.back[0] - 702) < 0.01 && Math.abs(result.back[1] - 1) < 0.01, say);
    assert.equal(result.behind, null, say);
    assert.match(result.destroyed, /destroyed/);
    assert.equal(result.error, 0, say);
  });

  await check("rays can report every solid they pass through", async () => {
    const result = await page.evaluate(() => {
      const { engine } = window.game;
      engine.stop();
      const mesh = engine.createBox({ width: 2, height: 2, depth: 2 });
      const near = engine.spawn({ position: [800, 0, 0], mesh, collider: mesh });
      const far = engine.spawn({
        position: [806, 0, 0],
        body: { type: "static", shape: { type: "box", size: [2, 2, 2] } },
      });
      const cast = (options) => engine.raycastCollidersAll([795, 0, 0], [1, 0, 0], options);
      const names = (hits) => hits.map((h) => (h.entity === near ? "near" : h.entity === far ? "far" : "?"));
      const hits = cast();
      const out = {
        all: names(hits),
        distances: hits.map((h) => Math.round(h.distance)),
        limited: names(cast({ maxDistance: 6 })),
        ignored: names(cast({ ignore: near })),
      };
      near.destroy();
      far.destroy();
      mesh.destroy();
      return out;
    });
    assert.deepEqual(result, {
      all: ["near", "far"],
      distances: [4, 10],
      limited: ["near"],
      ignored: ["far"],
    });
  });

  await check("a follow camera glides after its target and snaps to it", async () => {
    const result = await page.evaluate(() => {
      const { engine } = window.game;
      const follow = engine.createFollowCamera({ offset: [0, 8, 6], lead: 0.5, smoothing: 4 });
      const round = (v) => v.map((x) => Math.round(x * 100) / 100);
      follow.snap([10, 1, 20]);
      const out = { snapped: round(engine.camera.position), forward: round(engine.camera.forward) };
      follow.update(0.25, [20, 1, 20]);
      out.partway = follow.focus[0];
      for (let i = 0; i < 200; i++) follow.update(0.05, [20, 1, 20], [4, 0, 0]);
      out.led = round(follow.focus);
      follow.zoom = 2;
      follow.update(0, [0, 0, 0]);
      // Time standing still moves nothing but the zoom.
      out.zoomed = round(engine.camera.position);
      follow.shake(5);
      follow.update(0.016, [20, 1, 20], [4, 0, 0]);
      out.shaken = Math.hypot(...engine.camera.position.map((v, i) => v - out.zoomed[i]));
      for (let i = 0; i < 200; i++) follow.update(0.05, [20, 1, 20], [4, 0, 0]);
      out.settled = Math.hypot(...engine.camera.position.map((v, i) => v - out.zoomed[i]));
      return out;
    });
    const say = JSON.stringify(result);
    assert.deepEqual(result.snapped, [10, 9, 26], say);
    assert.deepEqual(result.forward, [0, -0.8, -0.6], say);
    assert.ok(result.partway > 15 && result.partway < 17.5, say);
    assert.deepEqual(result.led, [22, 1, 20], say);
    assert.deepEqual(result.zoomed, [22, 17, 32], say);
    assert.ok(result.shaken > 0.01 && result.shaken < 5, say);
    assert.ok(result.settled < 0.01, say);
  });

  await check("a mesh builder's shapes are drawn solid in their colors", async () => {
    // Built here, then handed to the page as plain arrays.
    await loadBruin();
    const builder = new MeshBuilder();
    builder.box([900, 0, 0], [4, 4, 1], "#ff0000").rod([906, -2, 0], [906, 2, 0], 1.5, 0x00ff00);
    builder.blob([894, 0, 0], [2, 2, 2], [0, 0, 1], { lumps: 0 });
    const result = await page.evaluate((data) => {
      const { engine } = window.game;
      const mesh = engine.createMesh(data);
      const entity = engine.spawn({ mesh, material: engine.createMaterial({ unlit: true }) });
      engine.environment.setFog(null).setBackground("#000000");
      engine.camera.setOrthographic({ height: 20 });
      engine.camera.position = [900, 0, 20];
      engine.camera.lookAt([900, 0, 0]);
      const at = (x) => {
        engine.render();
        const gl = engine.canvas.getContext("webgl2");
        const { drawingBufferWidth: w, drawingBufferHeight: h } = gl;
        const pixel = new Uint8Array(4);
        gl.readPixels(w / 2 + (x * h) / 20, h >> 1, 1, 1, gl.RGBA, gl.UNSIGNED_BYTE, pixel);
        return [...pixel];
      };
      const out = { box: at(0), rod: at(6), blob: at(-6), error: engine.canvas.getContext("webgl2").getError() };
      entity.destroy();
      mesh.destroy();
      engine.camera.setPerspective({});
      engine.environment.setFog({ near: 30, far: 65 }).setBackground("#27324a");
      return out;
    }, Object.fromEntries(["positions", "normals", "colors", "indices"].map((k) => [k, [...builder[k]]])));
    assert.deepEqual(result.box, [255, 0, 0, 255]);
    assert.deepEqual(result.rod, [0, 255, 0, 255]);
    assert.ok(result.blob[2] > 150 && result.blob[0] === 0 && result.blob[3] === 255, `${result.blob}`);
    assert.equal(result.error, 0);
  });

  await check("menu controls follow the keyboard and gamepad", async () => {
    await page.evaluate(() => {
      const { engine } = window.game;
      const panel = document.createElement("div");
      panel.id = "menu-test";
      panel.style.cssText = "position:fixed;top:0;left:0";
      panel.innerHTML = "<button>One</button><button>Two</button><button>Three</button><input>";
      document.body.append(panel);
      const state = { open: true, pressed: [], cancelled: 0 };
      for (const button of panel.querySelectorAll("button")) {
        button.addEventListener("click", () => state.pressed.push(button.textContent));
      }
      const menu = engine.createMenuControls({
        items: () => (state.open ? panel.querySelectorAll("button") : []),
        cancel: () => state.cancelled++,
      });
      menu.focusFirst();
      window.menuTest = { menu, state, panel };
    });
    const focused = () => page.evaluate(() => document.activeElement?.textContent || null);
    assert.equal(await focused(), "One");
    await page.keyboard.press("ArrowDown");
    assert.equal(await focused(), "Two");
    await page.keyboard.press("KeyW");
    await page.keyboard.press("ArrowUp");
    assert.equal(await focused(), "Three");
    await page.keyboard.press("Enter");
    const result = await page.evaluate(() => {
      const { engine } = window.game;
      const { menu, state, panel } = window.menuTest;
      const real = navigator.getGamepads;
      const buttons = Array.from({ length: 17 }, () => ({ pressed: false, value: 0 }));
      const pad = { id: "test", index: 0, connected: true, mapping: "standard", axes: [0, 0, 0, 0], buttons };
      navigator.getGamepads = () => [pad];
      const frame = () => {
        menu.update();
        engine.input.endFrame();
      };
      const press = (index) => {
        buttons[index] = { pressed: true, value: 1 };
        frame();
        buttons[index] = { pressed: false, value: 0 };
        frame();
      };
      frame();
      const out = {};
      press(13);
      out.wrapped = document.activeElement.textContent;
      // A held stick moves once.
      pad.axes[1] = 1;
      frame();
      frame();
      out.flicked = document.activeElement.textContent;
      pad.axes[1] = 0;
      frame();
      press(0);
      press(1);
      state.open = false;
      press(0);
      press(1);
      out.pressed = state.pressed;
      out.cancelled = state.cancelled;
      menu.destroy();
      state.open = true;
      window.dispatchEvent(new KeyboardEvent("keydown", { code: "ArrowDown" }));
      out.after = document.activeElement.textContent;
      navigator.getGamepads = real;
      panel.remove();
      return out;
    });
    assert.deepEqual(result, {
      wrapped: "One",
      flicked: "Two",
      pressed: ["Three", "Two"],
      cancelled: 1,
      after: "Two",
    });
  });

  await check("gamepads report sticks, buttons, triggers and rumble", async () => {
    const result = await page.evaluate(async () => {
      const { engine } = window.game;
      engine.stop();
      const { input } = engine;
      const pad = input.gamepad;
      const original = navigator.getGamepads;
      let pads = [];
      navigator.getGamepads = () => pads;
      const rumbles = [];
      const fake = (index, mapping = "standard") => ({
        index,
        id: `pad ${index}`,
        mapping,
        connected: true,
        axes: [0, 0, 0, 0],
        buttons: Array.from({ length: 17 }, () => ({ pressed: false, value: 0 })),
        vibrationActuator: {
          playEffect: (type, options) => (rumbles.push([type, options]), Promise.resolve()),
        },
      });
      const press = (p, i, down = true) => (p.buttons[i] = { pressed: down, value: down ? 1 : 0 });
      /** Ends the frame, so that the next reading starts a new one. */
      const next = () => input.endFrame();
      const edges = () => [pad.isDown("a"), pad.wasPressed("a"), pad.wasReleased("a")];
      const out = {};

      next();
      out.none = [pad.connected, pad.id, pad.leftStick, pad.rightTrigger, ...edges()];
      pad.rumble();

      const first = fake(0);
      pads = [null, first];
      next();
      first.axes = [0.1, 0.05, 1, 1];
      out.resting = pad.leftStick;
      out.corner = Math.hypot(pad.rightStick.x, pad.rightStick.y);
      first.axes = [0.575, 0, 0, 0];
      next();
      out.half = pad.leftStick.x;
      pad.deadZone = 0;
      out.raw = pad.leftStick.x;
      pad.deadZone = 0.15;

      // A DualShock 3 in Chrome on macOS says halfway whatever its triggers do.
      first.buttons[6] = { pressed: false, value: 0.5 };
      first.buttons[7] = { pressed: false, value: 0.5 };
      next();
      out.stuck = [pad.leftTrigger, pad.rightTrigger, pad.isDown("rightTrigger")];
      first.buttons[7] = { pressed: true, value: 0.5 };
      next();
      out.digital = [pad.leftTrigger, pad.rightTrigger, pad.isDown("rightTrigger")];
      first.buttons[7] = { pressed: true, value: 128 / 255 };
      next();
      out.nearHalf = pad.rightTrigger;
      first.buttons[6] = { pressed: false, value: 0 };

      press(first, 0);
      first.buttons[7] = { pressed: true, value: 0.4 };
      next();
      out.pressed = edges();
      out.trigger = [pad.rightTrigger, pad.leftTrigger];
      out.again = edges();
      next();
      out.held = edges();
      press(first, 0, false);
      next();
      out.released = edges();
      // A frame in which the game reads nothing still moves time on.
      next();
      press(first, 0);
      next();
      next();
      out.unread = edges();

      // The pad being used takes over, and the other's buttons are let go.
      press(first, 0, false);
      first.buttons[7] = { pressed: false, value: 0 };
      const second = fake(1, "");
      pads = [first, second];
      next();
      out.stays = pad.id;
      press(second, 9);
      next();
      out.switched = [pad.id, pad.wasPressed("start")];
      pad.rumble({ duration: 90, strong: 2, weak: -1 });

      pads = [first];
      next();
      out.unplugged = [pad.id, pad.isDown("start"), pad.wasReleased("start")];

      navigator.getGamepads = () => {
        throw new Error("blocked");
      };
      next();
      out.blocked = pad.connected;

      // In the engine's own loop a press is seen exactly once.
      navigator.getGamepads = () => [first];
      next();
      let seen = 0;
      let frames = 0;
      engine.run(() => {
        if (frames++ === 3) press(first, 3);
        if (pad.wasPressed("y")) seen++;
      });
      await new Promise((resolve) => setTimeout(resolve, 300));
      engine.stop();
      out.loop = [seen, frames > 6];
      navigator.getGamepads = original;
      next();
      out.rumbles = rumbles;
      return out;
    });
    const origin = { x: 0, y: 0 };
    assert.deepEqual(result.none, [false, "", origin, 0, false, false, false]);
    assert.deepEqual(result.resting, origin);
    assert.ok(Math.abs(result.corner - 1) < 1e-9, `corner ${result.corner}`);
    assert.ok(Math.abs(result.half - 0.5) < 1e-9, `half ${result.half}`);
    assert.ok(Math.abs(result.raw - 0.575) < 1e-9, `raw ${result.raw}`);
    assert.deepEqual(result.pressed, [true, true, false]);
    assert.deepEqual(result.again, [true, true, false]);
    assert.deepEqual(result.stuck, [0, 0, false]);
    assert.deepEqual(result.digital, [0, 1, true]);
    assert.equal(result.nearHalf, 128 / 255);
    assert.deepEqual(result.trigger, [0.4, 0]);
    assert.deepEqual(result.held, [true, false, false]);
    assert.deepEqual(result.released, [false, false, true]);
    assert.deepEqual(result.unread, [true, false, false]);
    assert.equal(result.stays, "pad 0");
    assert.deepEqual(result.switched, ["pad 1", true]);
    assert.deepEqual(result.unplugged, ["pad 0", false, true]);
    assert.equal(result.blocked, false);
    assert.deepEqual(result.loop, [1, true]);
    assert.deepEqual(result.rumbles, [
      ["dual-rumble", { duration: 90, strongMagnitude: 1, weakMagnitude: 0 }],
    ]);
  });

  await check("a dropped model file is added to the game", async () => {
    await page.reload();
    await loaded();
    const bytes = [...(await readFile(`${root}/public/models/tree.glb`))];
    const before = await page.evaluate(() => window.game.engine.stats.entities);
    await page.evaluate((data) => {
      const transfer = new DataTransfer();
      transfer.items.add(new File([new Uint8Array(data)], "mine.glb"));
      window.dispatchEvent(new DragEvent("drop", { dataTransfer: transfer, cancelable: true }));
    }, bytes);
    await page.waitForFunction(() => window.game.hud.message.startsWith("Added mine.glb"));
    await page.waitForTimeout(100);
    const after = await page.evaluate(() => window.game.engine.stats.entities);
    assert.ok(after > before + 3, `${before} -> ${after} entities`);
  });

  await page.goto(await serve("character-animation"));
  await loaded("character");
  const playing = () => page.evaluate(() => window.character.hero.instance.animator.current);
  const becomes = (name) =>
    page.waitForFunction(
      (n) => window.character.hero.instance.animator.current === n,
      name,
      { timeout: 5000 },
    );

  await check("movement drives the character's animations", async () => {
    await becomes("Idle");
    const start = await page.evaluate(() => window.character.hero.anchor.position);
    await page.keyboard.down("KeyW");
    await becomes("Walk");
    await page.waitForTimeout(400);
    await page.keyboard.down("ShiftLeft");
    await becomes("Run");
    await page.keyboard.up("ShiftLeft");
    await page.keyboard.up("KeyW");
    await becomes("Idle");
    const end = await page.evaluate(() => window.character.hero.anchor.position);
    assert.ok(Math.hypot(end[0] - start[0], end[2] - start[2]) > 0.2, `${start} -> ${end}`);
    await page.keyboard.press("KeyE", { delay: 50 });
    await becomes("Wave");
    await page.waitForTimeout(1000);
    assert.equal(await playing(), "Wave");
    await becomes("Idle");
  });

  await check("bones animate while a clip plays", async () => {
    const leg = () =>
      page.evaluate(() => window.character.hero.instance.find("LeftUpLeg").rotation[0]);
    await page.keyboard.down("KeyW");
    await becomes("Walk");
    const angles = [];
    for (let i = 0; i < 6; i++) {
      await page.waitForTimeout(130);
      angles.push(await leg());
    }
    await page.keyboard.up("KeyW");
    assert.ok(Math.max(...angles) - Math.min(...angles) > 0.2, angles.join(", "));
    await becomes("Idle");
  });

  await check("inverse kinematics reaches for the orb and releases it", async () => {
    const reach = (offset) =>
      page.evaluate((offset) => {
        const { hero, orb } = window.character;
        const yaw = hero.yaw;
        const forward = [Math.sin(yaw), 0, Math.cos(yaw)];
        const right = [-forward[2], 0, forward[0]];
        const shoulder = hero.hand.parent.parent.worldPosition;
        orb.position = shoulder.map(
          (v, i) => v + right[i] * offset[0] + forward[i] * offset[1],
        );
      }, offset);
    const gap = () =>
      page.evaluate(() => {
        const { hero, orb } = window.character;
        return Math.hypot(...hero.hand.worldPosition.map((v, i) => v - orb.position[i]));
      });
    await reach([0.2, 0.4]);
    await page.waitForTimeout(1500);
    const touching = await gap();
    assert.ok(touching < 0.03, `hand is ${touching} from the orb`);
    await reach([3, 0.5]);
    await page.waitForTimeout(1500);
    const rested = await page.evaluate(() => window.character.hero.reach.weight);
    assert.ok(rested < 0.01, `weight ${rested}`);
  });

  await check("destroy shuts the engine down cleanly", async () => {
    await page.evaluate(async () => {
      const { engine } = window.character;
      const entity = engine.spawn();
      engine.run(() => engine.destroy());
      await new Promise((resolve) => setTimeout(resolve, 200));
      engine.destroy();
      if (entity.alive) throw new Error("entity outlived the engine");
    });
    // Another can be made afterwards. This one has no antialiasing, so its
    // post-processing targets are not multisampled.
    const error = await page.evaluate(async () => {
      const { engine } = window.character;
      const canvas = document.createElement("canvas");
      canvas.style.cssText = "position:fixed;width:200px;height:100px";
      document.body.append(canvas);
      const other = await engine.constructor.create(canvas, { antialias: false });
      other.spawn({ mesh: other.createBox() });
      other.setPostProcessing({});
      other.render();
      const error = canvas.getContext("webgl2").getError();
      other.destroy();
      canvas.remove();
      return error;
    });
    assert.equal(error, 0);
  });

  const courtyard = await serve("courtyard");

  await check("a scene file builds its level, with models, physics and settings", async () => {
    await page.goto(courtyard);
    await loaded("courtyard");
    await page.waitForTimeout(1500);
    const result = await page.evaluate(() => {
      const { engine, world } = window.courtyard;
      engine.stop();
      const scene = world();
      const robot = scene.find("Robot");
      const crate = scene.find("Crate 3");
      engine.render();
      const gl = engine.canvas.getContext("webgl2");
      return {
        error: gl.getError(),
        entities: scene.entities.length,
        roots: scene.roots.map((e) => e.name),
        clip: robot.animator.current,
        bone: robot.find("Head") !== undefined,
        orb: scene.find("Orb").mesh !== null && scene.find("Orb").material !== null,
        crate: crate.position[1],
        resting: Math.abs(crate.velocity[1]) < 0.05,
        camera: engine.camera.forward[1] < 0,
        post: engine.postProcessing.vignette,
        warnings: window.courtyard.scene.warnings,
        bounds: scene.find("Fountain").bounds,
        stats: engine.stats,
      };
    });
    assert.equal(result.error, 0);
    assert.ok(result.entities > 40, String(result.entities));
    assert.deepEqual(result.roots.slice(0, 4), ["Ground", "Floor slab", "Walls", "Fountain"]);
    assert.equal(result.clip, "Wave");
    assert.ok(result.bone && result.orb && result.camera, JSON.stringify(result));
    // The crate stacked on two others is still up there.
    assert.ok(result.crate > 1.3 && result.crate < 1.7 && result.resting, JSON.stringify(result));
    assert.ok(Math.abs(result.post - 0.22) < 1e-6, String(result.post));
    assert.deepEqual(result.warnings, []);
    assert.ok(result.bounds.max[1] > 2.2 && result.bounds.size[0] > 3.5, JSON.stringify(result));
    assert.ok(result.stats.drawCalls > 20, JSON.stringify(result.stats));
    await page.screenshot({ path: `${output}/courtyard.png` });
  });

  await check("scene instances can be repeated, hung on parents and destroyed", async () => {
    const result = await page.evaluate(async () => {
      const { engine, scene, world } = window.courtyard;
      const count = () => engine.stats.entities;
      world().destroy();
      engine.step(0);
      const empty = count();
      engine.camera.position = [1, 2, 3];
      const first = scene.instantiate({ settings: false });
      const one = count() - empty;
      const second = scene.instantiate({ settings: false });
      const two = count() - empty;
      const kept = engine.camera.position;
      first.destroy();
      second.destroy();
      const message = (run) => {
        try {
          run();
        } catch (error) {
          return error.message;
        }
      };
      const holder = engine.spawn();
      const parented = message(() => scene.instantiate({ parent: holder }));
      holder.destroy();

      // A scene from memory, reading its files from somewhere of its own.
      const asked = [];
      const small = {
        format: "bruin-scene",
        version: 1,
        textures: { stones: { src: "art/paving%20stones.png" } },
        materials: { floor: { texture: "stones" } },
        meshes: { floor: { type: "plane" } },
        models: { tree: "../models/tree.glb" },
        entities: [
          { name: "Floor", mesh: "floor", material: "floor", visible: false },
          { name: "Tree", model: "tree" },
        ],
      };
      const bytes = async (url) => (await fetch(url)).blob();
      const loaded = await engine.loadScene(new TextEncoder().encode(JSON.stringify(small)), {
        read: (path) => {
          asked.push(path);
          return bytes(path.endsWith(".png") ? "textures/paving.png" : "models/tree.glb");
        },
      });
      const hung = engine.spawn({ position: [0, 5, 0] });
      const placed = loaded.instantiate({ parent: hung });
      const out = {
        empty,
        one,
        two,
        kept,
        parented,
        asked: asked.sort(),
        visible: placed.find("Floor").visible,
        under: placed.find("Tree").worldPosition,
        textured: placed.find("Floor").material.options.texture !== null,
      };
      placed.destroy();
      hung.destroy();
      loaded.destroy();
      out.after = count();
      out.destroyed = message(() => loaded.instantiate());

      const fails = (text, options) =>
        engine.loadScene(new TextEncoder().encode(text), options).then(
          () => "loaded",
          (error) => error.message,
        );
      out.errors = [
        await fails("{}"),
        await fails(JSON.stringify({ ...small, models: { tree: "https://example.com/a.glb" } })),
        await fails(JSON.stringify(small)),
        await fails(
          JSON.stringify({ ...small, entities: [{ model: "tree", animation: { clip: "Fly" } }] }),
          { read: (path) => bytes(path.endsWith(".png") ? "textures/paving.png" : "models/tree.glb") },
        ),
      ];
      return out;
    });
    assert.ok(result.one > 40, String(result.one));
    assert.equal(result.two, result.one * 2);
    assert.deepEqual(result.kept, [1, 2, 3]);
    assert.match(result.parented, /without a parent/);
    assert.deepEqual(result.asked, ["../models/tree.glb", "art/paving stones.png"]);
    assert.equal(result.visible, false);
    assert.deepEqual(result.under, [0, 5, 0]);
    assert.equal(result.textured, true);
    assert.equal(result.after, result.empty);
    assert.match(result.destroyed, /destroyed/);
    assert.match(result.errors[0], /format: must be "bruin-scene"/);
    assert.match(result.errors[1], /only relative and data: URIs/);
    assert.match(result.errors[2], /pass baseUrl/);
    assert.match(result.errors[3], /no animation "Fly"/);
  });

  await check("what the engine holds is saved as a scene file that draws the same", async () => {
    const result = await page.evaluate(async () => {
      const { engine, MeshBuilder } = window.courtyard;
      const { camera, environment } = engine;
      for (const entity of [...engine.entities]) entity.destroy();
      engine.step(0);

      // A painted texture, one from pixels, built and custom meshes, water,
      // swaying leaves, a light and a still model.
      const canvas = new OffscreenCanvas(64, 64);
      const paint = canvas.getContext("2d");
      for (let i = 0; i < 64; i++) {
        paint.fillStyle = `hsl(${i * 11} 60% 50%)`;
        paint.fillRect((i % 8) * 8, Math.floor(i / 8) * 8, 8, 8);
      }
      const painted = await engine.createTextureFromImage(canvas, { wrap: "mirror" });
      const dots = engine.createTexture(
        { width: 2, height: 2, data: new Uint8Array([255, 255, 255, 255, 40, 40, 40, 255,
          40, 40, 40, 255, 255, 255, 255, 255]) },
        { filter: "nearest" },
      );
      const ground = engine.spawn({
        name: "Ground",
        mesh: engine.createPlane({ width: 14, depth: 14 }),
        material: engine.createMaterial({ texture: painted, textureRepeat: [3, 3] }),
      });
      const props = engine.spawn({ name: "Props", position: [0, 0.01, 0] });
      const builder = new MeshBuilder();
      builder.rod([0, 0, 0], [0, 1.5, 0], [0.3, 0.15], "#5a3d2a");
      builder.blob([0, 2, 0], [1, 0.9, 1], "#c8361f", { bend: 1, seed: 3 });
      const leaves = engine.createMaterial({ sway: 0.2, roughness: 0.9 });
      engine.spawn({ name: "Maple", parent: props, mesh: engine.createMesh(builder),
        material: leaves, position: [-2.5, 0, 0], scale: 1.2, euler: [0, 0.7, 0] });
      engine.spawn({ name: "Block", parent: props, mesh: engine.createBox(),
        material: engine.createMaterial({ texture: dots, emissive: "#4060ff", emissiveIntensity: 2 }),
        position: [2, 0.5, 1] });
      engine.spawn({
        name: "Pond",
        parent: props,
        mesh: engine.createMesh({
          positions: [-1, 0.05, 1, 1, 0.05, 1, 1, 0.05, 3, -1, 0.05, 3],
          colors: [0.1, 0, 0, 1, 0.2, 0, 0, 1, 0.1, 0, 0, 1, 0.05, 0, 0, 1],
          colorSpace: "linear",
          indices: [0, 2, 1, 0, 3, 2],
        }),
        material: engine.createMaterial({ water: { shallow: "#5e8a78", waveHeight: 0.07 } }),
        castShadow: false,
      });
      engine.spawn({ name: "Lamp", position: [1, 2, 2],
        light: { color: "#ffbe6a", intensity: 7, range: 8 } });
      const model = await engine.loadModel("models/tree.glb");
      model.instantiate({ position: [3, 0, -3] });
      engine.spawn({ name: "Unsaved", position: [0, 9, 0] });
      environment.setSky({ clouds: 0.3 }).setFog({ near: 8, far: 40, color: "#a8738a" });
      engine.setPostProcessing({ bloom: false, saturation: 1.2, vignette: 0.3 });
      camera.setPerspective({ fov: 0.8, near: 0.3, far: 200 });
      camera.position = [0, 5, 9];
      camera.lookAt([0, 0.5, 0]);

      const pixels = () => {
        engine.render();
        const gl = engine.canvas.getContext("webgl2");
        const out = new Uint8Array(gl.drawingBufferWidth * gl.drawingBufferHeight * 4);
        gl.readPixels(0, 0, gl.drawingBufferWidth, gl.drawingBufferHeight, gl.RGBA,
          gl.UNSIGNED_BYTE, out);
        return out;
      };
      const before = pixels();
      const draws = engine.stats.drawCalls;
      const roots = [...engine.entities].filter((e) => !e.parent && e.name !== "Unsaved");
      const saved = await engine.exportScene({ name: "Saved", roots, textureFolder: "art" });
      const bodied = engine.spawn({ body: { type: "static", shape: { type: "sphere", radius: 1 } } });
      const warned = (await engine.exportScene({ roots: [bodied] })).warnings;
      const empty = await engine.exportScene({ roots: [] }).then(() => "saved", (e) => e.message);

      // Start again from nothing but the file.
      for (const entity of [...engine.entities]) entity.destroy();
      environment.setSky(null).setFog(null).setBackground("#000000");
      engine.setPostProcessing(null);
      camera.position = [0, 0, 0];
      const level = await engine.loadScene(new TextEncoder().encode(saved.scene), {
        read: (path) => saved.files.get(path),
      });
      const world = level.instantiate();
      const after = pixels();
      let total = 0;
      let far = 0;
      for (let i = 0; i < before.length; i++) {
        const difference = Math.abs(before[i] - after[i]);
        total += difference;
        if (difference > 8) far++;
      }
      const file = JSON.parse(saved.scene);
      const out = {
        mean: total / before.length,
        far: far / before.length,
        lit: before.some((v, i) => i % 4 !== 3 && v > 60),
        draws: [draws, engine.stats.drawCalls],
        files: [...saved.files.keys()].sort(),
        types: [...saved.files.values()].every((blob) => blob.type === "image/png"),
        textures: Object.keys(file.textures).length,
        post: file.postProcessing,
        names: world.roots.map((e) => e.name),
        warnings: saved.warnings,
        warned,
        empty,
      };
      world.destroy();
      level.destroy();
      model.destroy();
      void ground;
      return out;
    });
    assert.ok(result.lit, "nothing was drawn");
    assert.ok(result.mean < 0.5 && result.far < 0.005, JSON.stringify(result));
    assert.equal(result.draws[1], result.draws[0]);
    assert.ok(result.textures === 2 && result.files.length === 2, String(result.files));
    assert.ok(result.files.every((path) => /^art\/[\w-]+\.png$/.test(path)), String(result.files));
    assert.ok(result.types);
    assert.equal(result.post.bloom.strength, 0);
    assert.deepEqual(result.names.slice(0, 2), ["Ground", "Props"]);
    assert.deepEqual(result.warnings, []);
    assert.match(result.warned[0], /physics is not saved/);
    assert.match(result.empty, /no roots/);
  });

  await check("no errors or WebGL warnings in the console", async () => {
    assert.deepEqual(problems, []);
  });
} finally {
  running = "shutting down";
  await browser.close();
  for (const server of servers) await server.close();
}

console.log(failed ? `\n${failed} check(s) failed` : "\nAll browser checks passed");
process.exitCode = failed ? 1 : 0;
