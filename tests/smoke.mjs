// Runs the built demo in headless Chrome and exercises the TypeScript API
// against the real wasm module and a real WebGL2 context.
//
//   npm run test:browser           (builds first)
//   node tests/smoke.mjs --dev     (against the vite dev server)
//
// Set CHROME_PATH to use a browser other than an installed Google Chrome.

import assert from "node:assert/strict";
import { mkdir, readFile } from "node:fs/promises";
import { fileURLToPath } from "node:url";
import { chromium } from "playwright-core";
import { createServer, preview } from "vite";
import { fixtures } from "./fixtures.mjs";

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
  args: ["--enable-unsafe-swiftshader"],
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
    assert.match(await page.textContent("#score"), /Coins: 1 \/ 12/);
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
    await page.waitForFunction(() =>
      document.getElementById("message").textContent.startsWith("Added mine.glb"),
    );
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
  });

  await page.goto(await serve("acorn-island"));
  await loaded("island");
  await page.waitForTimeout(1200);
  const squirrel = () =>
    page.evaluate(() => {
      const { player } = window.island;
      return {
        state: player.state,
        clip: player.instance.animator.current,
        position: player.position,
      };
    });
  const squirrelIs = (state) =>
    page.waitForFunction((s) => window.island.player.state === s, state, { timeout: 8000 });
  const teleport = (position) =>
    page.evaluate((position) => {
      const { player } = window.island;
      player.entity.position = position;
      player.body.velocity = [0, 0, 0];
    }, position);

  await check("the squirrel walks, runs, jumps and sits down to eat", async () => {
    await squirrelIs("idle");
    const start = (await squirrel()).position;
    await page.keyboard.down("KeyW");
    await squirrelIs("walk");
    await page.waitForTimeout(500);
    await page.keyboard.down("ShiftLeft");
    await squirrelIs("run");
    await page.keyboard.up("ShiftLeft");
    await page.keyboard.up("KeyW");
    assert.ok((await squirrel()).position[2] < start[2] - 1, "did not move forward");
    await squirrelIs("idle");
    await page.keyboard.press("Space", { delay: 200 });
    await squirrelIs("jump");
    await squirrelIs("idle");
    await page.evaluate(() => (window.island.player.sitAfter = 0.5));
    await squirrelIs("sit");
    await page.waitForFunction(
      () => window.island.player.instance.animator.current === "Sit",
      undefined,
      { timeout: 5000 },
    );
    await page.keyboard.down("KeyS");
    await squirrelIs("walk");
    await page.keyboard.up("KeyS");
    assert.equal((await squirrel()).clip, "Walk");
  });

  await check("it swims in deep water", async () => {
    await teleport([-5, 0, 22]);
    await squirrelIs("swim");
    await page.waitForTimeout(1200);
    const { clip, position } = await squirrel();
    assert.equal(clip, "Swim");
    assert.ok(Math.abs(position[1] + 0.4) < 0.4, `floating at ${position[1]}`);
  });

  await check("all twelve golden acorns can be collected", async () => {
    for (let i = 0; i < 12; i++) {
      await page.evaluate(() => {
        const { player, prizes } = window.island;
        const [x, y, z] = prizes[0].at();
        player.entity.position = [x, y - 0.55, z];
        player.body.velocity = [0, 0, 0];
      });
      await page.waitForFunction((n) => window.island.found > n, i, { timeout: 5000 });
    }
    assert.equal(await page.textContent("#count"), "12 / 12");
  });

  await check("every level can be reached on foot", async () => {
    const heights = await page.evaluate(() => {
      const { engine, player, scenery, terrain } = window.island;
      engine.stop();
      const frame = (move) => {
        scenery.update(engine.time);
        const intent = { move, run: false, jumpPressed: false, jumpHeld: false };
        player.update(1 / 60, intent, scenery.bouncy);
        engine.step(1 / 60);
      };
      /** Walks through the points and returns the final height. */
      const walk = (points) => {
        const [x, z] = points[0];
        player.entity.position = [x, terrain.heightAt(x, z) + 0.3, z];
        player.body.velocity = [0, 0, 0];
        for (const [tx, tz] of points) {
          for (let f = 0; f < 720; f++) {
            const p = player.position;
            const distance = Math.hypot(tx - p[0], tz - p[2]);
            if (distance < 0.7) break;
            frame([(tx - p[0]) / distance, (tz - p[2]) / distance]);
          }
        }
        return player.position[1];
      };
      // The mountain path, as laid out in the island's terrain.
      const spiral = Array.from({ length: 41 }, (_, i) => {
        const angle = Math.atan2(27, -29) + (i / 40) * 1.55 * Math.PI * 2;
        const radius = 20 - 15.4 * (i / 40);
        return [29 + Math.cos(angle) * radius, -27 + Math.sin(angle) * radius];
      });
      return {
        terrace: walk([[7, 1], [-2, -5.5], [-11, -12], [-15, -15]]),
        ledge: walk([[-13, -25], [-12, -31], [-28, -31]]),
        knoll: walk([[21, 13], [27, 14], [38, 17]]),
        summit: walk([[11, -5], ...spiral, [29, -27]]),
        cliff: walk([[16, -6], [-2, -22]]),
      };
    });
    const expected = { terrace: 7, ledge: 12.45, knoll: 6, summit: 21.5, cliff: 1.5 };
    for (const [place, height] of Object.entries(expected)) {
      assert.ok(Math.abs(heights[place] - height) < 0.8, `${place}: ${JSON.stringify(heights)}`);
    }
  });

  await check("grass moves with the wind, and water has waves", async () => {
    const changed = await page.evaluate(() => {
      const { engine, player } = window.island;
      for (const entity of [player.entity]) entity.visible = false;
      engine.environment.setInteractor(null);
      const pixels = () => {
        engine.render();
        const copy = document.createElement("canvas");
        copy.width = 320;
        copy.height = 180;
        const context = copy.getContext("2d");
        context.drawImage(engine.canvas, 0, 0, 320, 180);
        return context.getImageData(0, 0, 320, 180).data;
      };
      /** The share of the view that differs after a second. */
      const motion = (eye, target, strength) => {
        engine.environment.setWind({ strength });
        engine.camera.position = eye;
        engine.camera.lookAt(target);
        const before = pixels();
        for (let i = 0; i < 20; i++) engine.step(0.05);
        const after = pixels();
        let different = 0;
        for (let i = 0; i < before.length; i += 4) {
          if (Math.abs(before[i + 1] - after[i + 1]) > 6) different++;
        }
        return different / (before.length / 4);
      };
      // Looking down at open meadow, then out at the open sea.
      const meadow = [[4, 5, 49], [4, 1.4, 44]];
      const result = {
        windy: motion(...meadow, 1.2),
        calm: motion(...meadow, 0),
        sea: motion([82, 6, 10], [90, 0, 0], 1),
      };
      const error = engine.canvas.getContext("webgl2").getError();
      return { ...result, error };
    });
    assert.equal(changed.error, 0);
    assert.ok(changed.windy > 0.03 && changed.windy > changed.calm * 4, JSON.stringify(changed));
    assert.ok(changed.sea > 0.1, JSON.stringify(changed));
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
