// Drives Bruin Studio in headless Google Chrome, with a pretend project folder
// (in the browser's private file system) and a pretend camera.
//
//   npm run test:studio
//
// Needs the studio built, after `npm run assets -w bruin-studio` (the build does
// not run it) has fetched the face tracker and copied the sample. Set
// CHROME_PATH to use another browser.

import assert from "node:assert/strict";
import { existsSync } from "node:fs";
import { mkdir, readFile } from "node:fs/promises";
import { fileURLToPath } from "node:url";
import { chromium } from "playwright-core";
import { preview } from "vite";
import { fixtures } from "./fixtures.mjs";

const root = fileURLToPath(new URL("../studio", import.meta.url));
const output = fileURLToPath(new URL("./output", import.meta.url));
await mkdir(output, { recursive: true });
for (const needed of [
  "mediapipe/face_landmarker.task", "mediapipe/hand_landmarker.task", "sample/manifest.json",
  "hands/right.glb",
]) {
  if (!existsSync(`${root}/dist/${needed}`)) {
    throw new Error("Run: npm run assets -w bruin-studio && npm run build -w bruin-studio");
  }
}

const server = await preview({ root, logLevel: "warn" });
const browser = await chromium.launch({
  ...(process.env.CHROME_PATH
    ? { executablePath: process.env.CHROME_PATH }
    : { channel: "chrome" }),
  args: [
    "--enable-unsafe-swiftshader",
    "--use-fake-device-for-media-stream",
    "--use-fake-ui-for-media-stream",
  ],
});

const problems = [];
const outside = [];
let failed = 0;
let running = "starting up";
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

/** A triangle in a .gltf that keeps its data in a second file. */
function splitModel() {
  const data = Buffer.alloc(36);
  [0, 0, 0, 1, 0, 0, 0, 1, 0].forEach((n, i) => data.writeFloatLE(n, i * 4));
  const document = {
    asset: { version: "2.0" },
    scene: 0,
    scenes: [{ nodes: [0] }],
    nodes: [{ mesh: 0 }],
    meshes: [{
      primitives: [{ attributes: { POSITION: 0 }, targets: [{ POSITION: 0 }] }],
      extras: { targetNames: ["jawOpen"] },
    }],
    accessors: [
      { bufferView: 0, componentType: 5126, count: 3, type: "VEC3", min: [0, 0, 0], max: [1, 1, 0] },
    ],
    bufferViews: [{ buffer: 0, byteLength: 36 }],
    buffers: [{ uri: "triangle.bin", byteLength: 36 }],
  };
  return { document: JSON.stringify(document), data };
}

/** A small level that uses a texture and a model from beside it. */
const yard = {
  format: "bruin-scene",
  version: 1,
  name: "Yard",
  environment: {
    background: "#203040",
    sun: { direction: [-0.4, -0.8, -0.3], intensity: 2 },
    ambient: { intensity: 0.8 },
    // Only far off, where the checks of what is drawn do not reach.
    fog: { near: 200, far: 300, color: "#ff00ff" },
  },
  camera: { position: [0, 5, 10], target: [0, 0.5, 0], fov: 50 },
  textures: { paving: { src: "../textures/paving.png" } },
  materials: { ground: { texture: "paving" }, red: { color: "#d04040" } },
  meshes: {
    floor: { type: "plane", width: 12, depth: 12 },
    block: { type: "box", width: 1, height: 1, depth: 1 },
  },
  models: { robot: "../models/robot.glb" },
  entities: [
    { name: "Ground", mesh: "floor", material: "ground" },
    {
      name: "Floor",
      position: [0, -0.5, 0],
      body: { type: "static", shape: { type: "box", size: [12, 1, 12] } },
    },
    { name: "Block", position: [0, 0.5, 0], mesh: "block", material: "red" },
    {
      name: "Box",
      position: [-3, 3, 0],
      mesh: "block",
      material: "red",
      body: { type: "dynamic", shape: { type: "box", size: [1, 1, 1] } },
    },
    { name: "Posts", children: [{ name: "Lamp", position: [0, 2, 0], light: { color: "#ffcc88" } }] },
    {
      name: "Robot",
      position: [3, 0, 0],
      degrees: [0, -30, 0],
      model: "robot",
      animation: { clip: "Idle" },
    },
  ],
};

try {
  const context = await browser.newContext({ viewport: { width: 1440, height: 900 } });
  await context.grantPermissions(["camera"]);
  const page = await context.newPage();
  const address = server.resolvedUrls.local[0];
  page.on("pageerror", (error) => problems.push(error.message));
  page.on("console", (message) => {
    const text = message.text();
    // MediaPipe logs its start up as errors and warnings, and its blocked
    // metrics request is the point of one check.
    const expected = /odml\.pa\.googleapis|Content Security Policy|^[IWE]\d{4} |TensorFlow|XNNPACK|gl_context|GL version|OpenGL/;
    if (["error", "warning"].includes(message.type()) && !expected.test(text)) problems.push(text);
  });
  page.on("request", (request) => {
    const url = request.url();
    if (!url.startsWith(address) && !/^(data|blob):/.test(url)) outside.push(url);
  });
  await page.addInitScript(() => {
    window.blocked = [];
    document.addEventListener("securitypolicyviolation", (event) => {
      window.blocked.push(event.blockedURI);
    });
  });
  await page.goto(address);
  await page.waitForFunction(() => window.studio);

  const shot = (name) => page.screenshot({ path: `${output}/studio-${name}.png` });
  const file = (path) => page.locator(`#tree .row[data-key="${path}"]`);
  const row = (name) =>
    page.locator("#hierarchy .row", {
      has: page.locator(".label", { hasText: new RegExp(`^${name}$`) }),
    });
  const content = (kind) =>
    page.waitForFunction(
      (kind) => window.studio.viewport.content?.kind === kind &&
        document.querySelector("#loading").hidden,
      kind,
      { timeout: 30000 },
    );
  const camera = () =>
    page.evaluate(() => window.studio.viewport.engine.camera.position.map((v) => +v.toFixed(3)));
  /** A frame or two, so that what was asked for has been drawn. */
  const drawnOnce = () =>
    page.evaluate(() => new Promise((done) => requestAnimationFrame(() => requestAnimationFrame(done))));
  const found = (name) =>
    page.evaluate(
      (name) => window.studio.viewport.content.instance.find(name).position,
      name,
    );
  const inspected = () => page.locator("#inspector .subject strong").textContent();
  /** The values the inspector shows for one of an entity's vectors. */
  const vector = (label) =>
    page
      .locator("#inspector .vector", { has: page.locator("> span", { hasText: label }) })
      .first()
      .locator("output")
      .allTextContents();

  /** Writes files, given as bytes or text, into the pretend project. */
  const write = (files) =>
    page.evaluate(async (files) => {
      for (const [path, contents] of files) {
        const names = path.split("/");
        const name = names.pop();
        let folder = window.game;
        for (const part of names) folder = await folder.getDirectoryHandle(part, { create: true });
        const writable = await (await folder.getFileHandle(name, { create: true })).createWritable();
        await writable.write(Uint8Array.from(atob(contents), (c) => c.charCodeAt(0)));
        await writable.close();
      }
    }, Object.entries(files).map(([path, bytes]) => [path, Buffer.from(bytes).toString("base64")]));

  /** How much of the 3D view differs from its top left corner. */
  async function drawn() {
    await page.waitForTimeout(500);
    const image = (
      await page.locator("#viewport").screenshot({ style: ".toolbar, .hint { display: none }" })
    ).toString("base64");
    return page.evaluate(async (image) => {
      const picture = new Image();
      picture.src = `data:image/png;base64,${image}`;
      await picture.decode();
      const canvas = Object.assign(document.createElement("canvas"),
        { width: picture.width, height: picture.height });
      const draw = canvas.getContext("2d");
      draw.drawImage(picture, 0, 0);
      const { data } = draw.getImageData(0, 0, canvas.width, canvas.height);
      // Away from the corner, whose rounding shows the page behind.
      const corner = (12 * canvas.width + 12) * 4;
      let different = 0;
      for (let i = 0; i < data.length; i += 4) {
        if (Math.abs(data[i] - data[corner]) + Math.abs(data[i + 2] - data[corner + 2]) > 12) {
          different++;
        }
      }
      return different / (data.length / 4);
    }, image);
  }

  await check("the studio opens on a welcome screen", async () => {
    assert.ok(await page.locator("#welcome").isVisible());
    assert.ok(await page.locator("#sample").isVisible());
    assert.ok(await page.evaluate(() => document.querySelector("#hero-logo").naturalWidth > 0));
    await shot("welcome");
  });

  await check("the sample scene opens from the welcome screen", async () => {
    await page.click("#sample");
    await page.locator('#overview .card[title$="courtyard.scene.json"]').click();
    await content("scene");
    assert.equal(await page.textContent("#project"), "Courtyard sample");
    assert.equal(await row("Courtyard").count(), 1);
    assert.ok(await page.evaluate(() => window.studio.viewport.content.instance.entities.length > 40));
    assert.ok((await drawn()) > 0.2, "little was drawn");
    assert.ok(await page.locator("#problems").isHidden(), await page.textContent("#console"));
    await shot("sample");
  });

  const split = splitModel();
  const example = (path) => readFile(new URL(`../examples/${path}`, import.meta.url));
  await page.evaluate(async () => {
    const disk = await navigator.storage.getDirectory();
    await disk.removeEntry("pretend-game", { recursive: true }).catch(() => {});
    window.game = await disk.getDirectoryHandle("pretend-game", { create: true });
  });
  await write({
    "package.json": '{ "name": "pretend-game" }',
    "src/main.ts": 'export const greeting = "<b>hello</b>";\n',
    "node_modules/thing/index.js": "",
    "public/levels/yard.scene.json": JSON.stringify(yard),
    "public/textures/paving.png": await example("courtyard/public/textures/paving.png"),
    "public/models/robot.glb": await example("character-animation/public/models/robot.glb"),
    "public/split/triangle.gltf": split.document,
    "public/split/triangle.bin": split.data,
    // A square whose shapes "right" and "up" move it.
    "public/shapes/square.glb": fixtures()["morph.glb"],
    "levels/broken.scene.json": JSON.stringify({
      format: "bruin-scene",
      version: 1,
      entities: [{ name: "Box", mesh: "crate" }],
    }),
    "assets/source/captures/face-test.json": JSON.stringify({
      format: "bruin-face-capture",
      version: 1,
      createdAt: "2026-01-01T00:00:00.000Z",
      source: "a test",
      shapes: ["right", "up"],
      neutral: [0, 0],
      neutralHead: null,
      frames: [
        { t: 0, weights: [0.8, 0.2], head: null },
        { t: 60, weights: [0.8, 0.2], head: null },
      ],
    }),
  });
  await page.evaluate(() => window.studio.open(window.game));

  await check("the front page lists the project's scenes, models and recordings", async () => {
    await page.locator('#overview .card[title="assets/source/captures/face-test.json"]').waitFor();
    const cards = await page.locator("#overview .card").evaluateAll((all) => all.map((c) => c.title));
    assert.deepEqual(cards.sort(), [
      "assets/source/captures/face-test.json",
      "levels/broken.scene.json",
      "public/levels/yard.scene.json",
      "public/models/robot.glb",
      "public/shapes/square.glb",
      "public/split/triangle.gltf",
    ]);
    // Opening a project leaves nothing of the one before.
    assert.equal(await page.locator("#hierarchy .row").count(), 0);
    await shot("overview");
  });

  await check("the project's files are listed, folders first, and filtered", async () => {
    const top = () => page.locator("#tree > li > .row .label").allTextContents();
    assert.deepEqual(await top(),
      ["assets", "levels", "node_modules", "public", "src", "package.json"]);
    await page.fill("#filter", "nothing like it");
    await page.waitForFunction(() => document.querySelectorAll("#tree > li").length === 5);
    await page.fill("#filter", "");
    await page.waitForFunction(() => document.querySelectorAll("#tree > li").length === 6);
  });

  await check("a text file is shown as text", async () => {
    await file("src").click();
    await file("src/main.ts").click();
    await page.waitForSelector("#preview pre");
    assert.match(await page.textContent("#preview"), /<b>hello<\/b>/);
    assert.equal(await page.locator("#preview b").count(), 0);
    assert.equal(await inspected(), "main.ts");
  });

  await check("a scene opens with its entities, settings and assets", async () => {
    await file("public").click();
    await file("public/levels").click();
    await file("public/levels/yard.scene.json").click();
    await content("scene");
    await row("Robot").waitFor();
    assert.deepEqual(await page.locator("#hierarchy .row .label").allTextContents(),
      ["Yard", "Ground", "Floor", "Block", "Box", "Posts", "Robot"]);
    assert.equal(await row("Floor").locator(".note").textContent(), "static");
    assert.equal(await inspected(), "Yard");
    assert.match(await page.textContent("#inspector"), /Sun.*Ambient light.*Camera/s);
    await page.click("#show-assets");
    assert.deepEqual(await page.locator("#assets .card strong").allTextContents(),
      ["robot", "paving", "ground", "red", "floor", "block"]);
    assert.ok((await drawn()) > 0.1, "little was drawn");
    // The view starts where the scene's camera is.
    assert.deepEqual(await camera(), [0, 5, 10]);
    await shot("scene");
  });

  await check("a scene's fog can be put aside, and stays aside when it reloads", async () => {
    const color = () =>
      page.evaluate(async () => {
        await new Promise((done) => requestAnimationFrame(() => requestAnimationFrame(done)));
        const { engine } = window.studio.viewport;
        engine.render();
        const gl = engine.canvas.getContext("webgl2");
        const pixel = new Uint8Array(4);
        const [x, y] = [gl.drawingBufferWidth >> 1, gl.drawingBufferHeight >> 1];
        gl.readPixels(x, y, 1, 1, gl.RGBA, gl.UNSIGNED_BYTE, pixel);
        return [...pixel];
      });
    const clear = await color();
    // Near fog hides everything in its color.
    const near = { ...yard.environment, fog: { near: 0.1, far: 1, color: "#ff00ff" } };
    await write({
      "public/levels/yard.scene.json": JSON.stringify({ ...yard, environment: near }),
    });
    await page.waitForFunction(
      () => window.studio.viewport.content?.document.environment.fog.near === 0.1);
    assert.deepEqual((await color()).slice(0, 3), [255, 0, 255]);
    await page.click("#fog");
    assert.deepEqual(await color(), clear);
    await page.click("#reload");
    await content("scene");
    assert.deepEqual(await color(), clear);
    await page.click("#fog");
    assert.deepEqual((await color()).slice(0, 3), [255, 0, 255]);
    await write({ "public/levels/yard.scene.json": JSON.stringify(yard) });
    await page.waitForFunction(
      () => window.studio.viewport.content?.document.environment.fog.near === 200);
    await content("scene");
  });

  await check("an entity chosen from the list is described and outlined", async () => {
    await row("Robot").click();
    assert.equal(await inspected(), "Robot");
    assert.deepEqual(await vector("Position"), ["3", "0", "0"]);
    assert.deepEqual(await vector("Rotation"), ["0", "-30", "0"]);
    assert.equal(await page.locator("#inspector .chip-button").count(), 4);
    assert.equal(await page.evaluate(() => window.studio.viewport.selected.name), "Robot");
    await row("Box").click();
    assert.match(await page.textContent("#inspector"), /Physics.*dynamic/s);
    await row("Posts").locator(".twisty").click();
    await row("Lamp").click();
    assert.match(await page.textContent("#inspector"), /Point light.*#ffcc88/s);
    await shot("selected");
  });

  await check("a row's eye hides an entity", async () => {
    const shown = () =>
      page.evaluate(() => window.studio.viewport.content.instance.find("Block").visible);
    await row("Block").hover();
    await row("Block").locator(".row-action").click();
    assert.equal(await shown(), false);
    await row("Block").locator(".row-action").click();
    assert.equal(await shown(), true);
  });

  await check("clicking in the view selects what is there", async () => {
    await page.keyboard.press("Tab");
    const box = await page.locator("#viewport").boundingBox();
    await drawnOnce();
    // The camera looks at the middle of the block.
    await page.mouse.click(box.x + box.width / 2, box.y + box.height / 2);
    assert.equal(await inspected(), "Block");
    assert.ok(await row("Block").evaluate((r) => r.classList.contains("selected")));
    await page.keyboard.press("Escape");
    assert.equal(await inspected(), "Yard");
  });

  await check("play moves the scene, and stop puts it back", async () => {
    await drawnOnce();
    assert.equal((await found("Box"))[1], 3, "moved before play was pressed");
    await page.click("#play");
    await page.waitForFunction(
      () => window.studio.viewport.content.instance.find("Box").position[1] < 1,
    );
    await page.click("#play");
    const paused = await found("Box");
    await page.waitForTimeout(300);
    assert.deepEqual(await found("Box"), paused);
    await page.click("#stop");
    assert.equal((await found("Box"))[1], 3);
    assert.equal(await page.evaluate(() => window.studio.viewport.playing), false);
  });

  const drag = async () => {
    const box = await page.locator("#viewport").boundingBox();
    const [x, y] = [box.x + box.width / 2, box.y + box.height / 2];
    await page.mouse.move(x, y);
    await page.mouse.down();
    await page.mouse.move(x + 150, y + 20, { steps: 6 });
    await page.mouse.up();
    await drawnOnce();
  };

  await check("dragging turns the view, and H returns to the scene's camera", async () => {
    await drag();
    assert.notDeepEqual(await camera(), [0, 5, 10]);
    await page.keyboard.press("h");
    await drawnOnce();
    assert.deepEqual(await camera(), [0, 5, 10]);
  });

  await check("a scene reloads when its file is saved, keeping the view", async () => {
    await drag();
    const before = await camera();
    const longer = { ...yard, entities: [...yard.entities, { name: "Newcomer" }] };
    await write({ "public/levels/yard.scene.json": JSON.stringify(longer) });
    await row("Newcomer").waitFor({ timeout: 10000 });
    await content("scene");
    await drawnOnce();
    assert.deepEqual(await camera(), before);
    assert.match(await page.textContent("#console"), /Reloaded public\/levels\/yard\.scene\.json/);
  });

  await check("a scene with a mistake says what it is, and loads once fixed", async () => {
    await file("levels").click();
    await file("levels/broken.scene.json").click();
    await page.waitForSelector("#scene-error", { state: "visible" });
    assert.match(await page.textContent("#scene-error-text"),
      /invalid scene file: entities\[0\].*crate/);
    assert.equal(await page.locator("#hierarchy .row").count(), 0);
    assert.ok(await page.locator("#problems").isVisible());
    await shot("error");
    await write({
      "levels/broken.scene.json": JSON.stringify({
        format: "bruin-scene",
        version: 1,
        meshes: { crate: { type: "box" } },
        entities: [{ name: "Box", mesh: "crate" }],
      }),
    });
    await content("scene");
    await row("Box").waitFor();
    assert.ok(await page.locator("#scene-error").isHidden());
  });

  await check("a model is drawn, with its animations", async () => {
    await file("public/models").click();
    await file("public/models/robot.glb").click();
    await content("model");
    await page.waitForSelector("#inspector .chip-button");
    assert.equal(await inspected(), "robot.glb");
    await page.click("#grid");
    assert.ok((await drawn()) > 0.02, "nothing was drawn");
    await page.locator("#inspector .chip-button", { hasText: "Wave" }).click();
    assert.ok(await page.locator("#stop").isDisabled());
    await shot("model");
  });

  await check("a .gltf loads with the files beside it", async () => {
    await file("public/split").click();
    await file("public/split/triangle.gltf").click();
    await page.waitForFunction(() => document.querySelector("#inspector .shapes"));
    assert.match(await page.textContent("#inspector .shapes"), /Shapes \(1\).*jawOpen/s);
    assert.ok((await drawn()) > 0.01, "nothing was drawn");
  });

  const weights = () =>
    page.evaluate(() =>
      ["right", "up"].map((n) => +window.studio.viewport.performer.weight(n).toFixed(2)));

  await check("a model with shapes is posed with sliders", async () => {
    await file("public/shapes").click();
    await file("public/shapes/square.glb").click();
    await page.waitForFunction(
      () => document.querySelectorAll("#inspector .shapes input").length === 2);
    await page.locator("#inspector .shapes input").first().fill("1");
    assert.deepEqual(await weights(), [1, 0]);
  });

  /** A performance eases in, so wait until the recording's face is on in full. */
  const eased = () =>
    page.waitForFunction(() => {
      const worn = (name) => window.studio.viewport.performer.weight(name);
      return Math.abs(worn("right") - 0.8) < 1e-3 && Math.abs(worn("up") - 0.2) < 1e-3;
    });

  await check("a recording is performed on the model", async () => {
    await page.click("#perform");
    await eased();
    // Mirroring only swaps sides, and these shapes have none.
    assert.deepEqual(await weights(), [0.8, 0.2]);
    await page.click("#perform");
    assert.equal(await page.evaluate(() => window.studio.viewport.performer.playing), false);
    // The face goes back to how the slider left it, and the sliders say so.
    await page.waitForFunction(() => window.studio.viewport.performer.weight("up") === 0);
    assert.deepEqual(await weights(), [1, 0]);
    assert.deepEqual(
      await page.locator("#inspector .shapes input").evaluateAll((all) => all.map((i) => i.value)),
      ["1", "0"]);
  });

  await check("face capture shows a model of the project", async () => {
    await page.click("#tab-capture");
    // The model that was open is the one chosen.
    await page.waitForFunction(
      () => document.querySelector("#face-model").value === "public/shapes/square.glb" &&
        window.studio.viewport.performer.shapes.length === 2);
    // The robot has no shapes, so it is not offered.
    assert.deepEqual(await page.locator("#face-model option").allTextContents(),
      ["public/shapes/square.glb", "public/split/triangle.gltf"]);
    assert.ok(await page.locator("#live #viewport").isVisible(), "the view did not move here");
  });

  await check("a recording is performed from the list, as strongly as asked", async () => {
    await page.locator("#takes .take", { hasText: "face-test" }).click();
    await eased();
    assert.deepEqual(await weights(), [0.8, 0.2]);
    await page.locator("#gain").fill("2");
    await page.waitForFunction(() => window.studio.viewport.performer.weight("right") === 1);
    await page.locator("#gain").fill("1");
    await page.locator("#takes .take.playing").click();
    await page.waitForFunction(() => !window.studio.viewport.performer.playing);
  });

  await check("the camera starts and the face tracker loads from this server", async () => {
    await page.click("#camera-toggle");
    await page.waitForFunction(
      () => document.querySelector("#tracking").textContent === "No face found",
      undefined,
      { timeout: 90000 },
    );
    assert.ok(await page.evaluate(() => window.studio.capture.cameraOn));
  });

  await check("a performance is calibrated, recorded and saved into the project", async () => {
    // The pretend camera shows no face, so one is described to the panel.
    await page.evaluate(() => {
      const names = ["jawOpen", "eyeBlinkLeft", "cheekPuff"];
      window.face = (jaw) => ({ names, weights: [jaw, 0.1, 0], head: null, points: [] });
      window.studio.capture.countdown = 0;
      window.studio.capture.calibration = 0.4;
    });
    await page.click("#calibrate");
    await page.evaluate(() => window.studio.capture.feed(window.face(0.2)));
    await page.waitForFunction(() => window.studio.capture.mode === "idle");
    assert.match(await page.textContent("#status"), /Calibrated/);
    await page.click("#record");
    await page.evaluate(() => {
      for (let i = 0; i < 10; i++) window.studio.capture.feed(window.face(0.2 + i * 0.08), i / 10);
    });
    assert.equal(await page.textContent('#meters li[title="jawOpen"] output'), "0.90");
    // The model on screen has none of these shapes.
    assert.equal(await page.locator("#meters li.in-model").count(), 0);
    await shot("capture");
    await page.click("#record");
    await page.waitForFunction(() => /^Saved/.test(document.querySelector("#status").textContent));
    const saved = await page.evaluate(async () => {
      let folder = window.game;
      for (const name of ["assets", "source", "captures"]) {
        folder = await folder.getDirectoryHandle(name);
      }
      for await (const handle of folder.values()) {
        if (handle.name === "face-test.json") continue;
        return { name: handle.name, capture: JSON.parse(await (await handle.getFile()).text()) };
      }
    });
    assert.match(saved.name, /^face-\d{8}-\d{6}\.json$/);
    assert.equal(saved.capture.frames.length, 10);
    assert.deepEqual(saved.capture.neutral, [0.2, 0.1, 0]);
    await page.waitForFunction(() => document.querySelectorAll("#takes .take").length === 2);
  });

  await check("a tracked face drives the model as it happens", async () => {
    await page.evaluate(() => {
      window.studio.capture.feed(
        { names: ["right", "up", "other"], weights: [0.5, 1, 0], head: null, points: [] }, 99);
    });
    // Measured from the neutral face calibrated above, which had other shapes
    // in the first two places: 0.2 and 0.1.
    assert.deepEqual(await weights(), [0.38, 1]);
    await shot("live");
  });

  await check("sound is recorded with a take when asked, and plays in time with it", async () => {
    await page.locator("label.switch:has(#sound-toggle)").click();
    await page.click("#record");
    await page.waitForFunction(() => window.studio.capture.mode === "recording");
    await page.evaluate(async () => {
      // As many shapes as the neutral face calibrated above has.
      const face = { names: ["right", "up", "other"], weights: [0.8, 0.2, 0], head: null, points: [] };
      for (let i = 0; i < 20; i++) {
        window.studio.capture.feed(face, performance.now() / 1000);
        await new Promise((done) => setTimeout(done, 60));
      }
    });
    await page.click("#record");
    await page.waitForFunction(
      () => /^Saved .* and their sound/.test(document.querySelector("#status").textContent));
    const saved = await page.evaluate(async () => {
      let folder = window.game;
      for (const name of ["assets", "source", "captures"]) {
        folder = await folder.getDirectoryHandle(name);
      }
      const capture = window.studio.capture.last;
      const sound = await (await folder.getFileHandle(capture.audio.file)).getFile();
      return { audio: capture.audio, size: sound.size };
    });
    assert.match(saved.audio.file, /^face-\d{8}-\d{6}\.(m4a|webm)$/);
    assert.ok(saved.size > 1000, `${saved.size} bytes of sound`);
    assert.ok(Math.abs(saved.audio.offset) < 0.5, `offset ${saved.audio.offset}`);

    const take = page.locator("#takes .take:has(.sounded)");
    await take.click();
    await page.waitForFunction(() => window.studio.viewport.performer.soundPosition !== null);
    const [sound, time] = await page.evaluate(() => {
      const { performer } = window.studio.viewport;
      return [performer.soundPosition, performer.target.face.time];
    });
    assert.ok(Math.abs(sound - (time - saved.audio.offset)) < 0.2, `${sound} against ${time}`);
    await take.click();
    await page.waitForFunction(() => window.studio.viewport.performer.soundPosition === null);
    await page.locator("label.switch:has(#sound-toggle)").click();
    console.log(`        recorded ${saved.audio.file.split(".").pop()}, ` +
      `starting ${saved.audio.offset} s from the first frame`);
  });

  await check("leaving the screen turns the camera off and restores the editor", async () => {
    await page.click("#tab-editor");
    assert.equal(await page.evaluate(() => window.studio.capture.cameraOn), false);
    assert.equal(await page.evaluate(() => document.querySelector("#camera").srcObject), null);
    await content("model");
    assert.ok(await page.locator("#viewport-host #viewport").isVisible());
  });

  await check("the hand tracker loads from this server and drives a test hand", async () => {
    await page.click("#tab-hands");
    await page.waitForFunction(() => window.studio.viewport.content?.kind === "hand");
    await page.click("#hand-toggle");
    await page.waitForFunction(
      () => document.querySelector("#hand-tracking").textContent === "No hand found",
      undefined,
      { timeout: 90000 },
    );
    // The pretend camera shows no hand, so one is described: a right hand,
    // open, or with its fingers folded into the palm.
    const bend = () =>
      page.evaluate(async () => {
        await new Promise((done) => requestAnimationFrame(() => requestAnimationFrame(done)));
        return window.studio.viewport.content.hand.curl("middle").map((c) => +c.toFixed(2));
      });
    await page.evaluate(() => {
      window.hand = (curl) => {
        // The camera sees y downward and z away from itself.
        const world = Array.from({ length: 21 }, () => ({ x: 0, y: 0, z: 0 }));
        for (let i = 1; i <= 4; i++) world[i] = { x: 0.021 * i, y: -0.013 * i, z: 0 };
        [0.03, 0.01, -0.01, -0.03].forEach((x, finger) => {
          const start = 5 + finger * 4;
          const length = Math.hypot(x, 0.09);
          world[start] = { x, y: -0.09, z: 0 };
          let turned = 0;
          let at = world[start];
          [[0.04, 1.5], [0.025, 1.75], [0.02, 1.35]].forEach(([bone, full], joint) => {
            turned += curl * full;
            at = {
              x: at.x + (x / length) * Math.cos(turned) * bone,
              y: at.y - (0.09 / length) * Math.cos(turned) * bone,
              // The palm faces the camera, so fingers fold toward it.
              z: at.z - Math.sin(turned) * bone,
            };
            world[start + joint + 1] = at;
          });
        });
        return { world, image: world.map((p) => ({ x: 0.5 + p.x * 3, y: 0.7 + p.y * 3 })) };
      };
      window.studio.hands.feed(window.hand(0));
    });
    assert.deepEqual(await bend(), [0, 0, 0]);
    await page.evaluate(() => {
      for (let i = 0; i < 12; i++) window.studio.hands.feed(window.hand(0.8));
    });
    for (const curl of await bend()) assert.ok(Math.abs(curl - 0.8) < 0.02, `bent ${curl}`);
    await shot("hands");
    assert.equal(await page.locator("#hand-meters li").count(), 15);
    await page.click("#tab-editor");
    assert.equal(await page.evaluate(() => window.studio.hands.cameraOn), false);
  });

  await check("a saved recording is shown over time", async () => {
    await page.evaluate(() => window.studio.open(window.game)); // lists the new file
    for (const path of ["assets", "assets/source", "assets/source/captures"]) {
      await file(path).click();
    }
    await page.locator("#tree .row", { hasText: /face-[\d-]+\.json/ }).first().click();
    await page.waitForSelector("table.capture");
    assert.match(await page.textContent("#preview"), /10 frames.*calibrated/);
    await shot("recording");
  });

  await check("a narrow window keeps every panel on screen", async () => {
    await page.setViewportSize({ width: 1024, height: 700 });
    const width = await page.evaluate(() => document.documentElement.scrollWidth);
    assert.equal(width, 1024);
    for (const id of ["#hierarchy-panel", "#files-panel", "#stage-panel", "#right", "#bottom-panel"]) {
      const box = await page.locator(id).boundingBox();
      assert.ok(box.x >= 0 && box.x + box.width <= 1024 && box.y + box.height <= 700, id);
    }
  });

  await check("nothing is sent to another server", async () => {
    // Closing the tracker makes MediaPipe try to send its metrics at once.
    await page.evaluate(() => window.studio.capture.tracker.close());
    await page.waitForTimeout(2000);
    assert.deepEqual(outside, []);
    const blocked = await page.evaluate(() => window.blocked);
    console.log(`        blocked: ${blocked.join(", ") || "nothing was attempted"}`);
  });

  await check("no errors or warnings", async () => assert.deepEqual(problems, []));
} finally {
  await browser.close();
  await server.close();
}
console.log(failed ? `\n${failed} checks failed` : "\nAll checks passed");
process.exit(failed ? 1 : 0);
