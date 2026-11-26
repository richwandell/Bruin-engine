// Renders every model in a folder with the built demo and saves a contact sheet,
// for eyeballing the loader against files from other tools.
//
//   npm run build && node tests/samples.mjs path/to/models [tile width]

import { mkdir, readdir, readFile, writeFile } from "node:fs/promises";
import { join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { chromium } from "playwright-core";
import { preview } from "vite";

const folder = resolve(process.argv[2] ?? "tests/output/samples");
const width = Number(process.argv[3] ?? 480);
const height = Math.round(width * 0.75);
const columns = width > 700 ? 1 : 3;
const root = fileURLToPath(new URL("../examples/orb-collector", import.meta.url));
const output = fileURLToPath(new URL("./output", import.meta.url));
await mkdir(output, { recursive: true });

const names = (await readdir(folder)).filter((n) => /\.(glb|gltf)$/i.test(n)).sort();
const server = await preview({ root, logLevel: "warn" });
const browser = await chromium.launch({
  ...(process.env.CHROME_PATH
    ? { executablePath: process.env.CHROME_PATH }
    : { channel: "chrome" }),
  args: ["--enable-unsafe-swiftshader"],
});

try {
  const page = await browser.newPage({ viewport: { width, height } });
  const problems = [];
  page.on("pageerror", (error) => problems.push(error.message));
  page.on("console", (message) => {
    if (/GL_INVALID|WebGL:/.test(message.text())) problems.push(message.text());
  });
  await page.route("**/samples/*", async (route) => {
    const name = decodeURIComponent(new URL(route.request().url()).pathname.split("/").pop());
    if (!names.includes(name)) return route.fulfill({ status: 404 });
    return route.fulfill({ body: await readFile(join(folder, name)) });
  });
  await page.goto(server.resolvedUrls.local[0]);
  await page.waitForFunction(() => window.game?.engine, undefined, { timeout: 15000 });
  await page.addStyleTag({ content: ".panel { display: none }" });
  await page.evaluate(() => {
    const { engine } = window.game;
    engine.stop();
    for (const entity of [...engine.entities]) entity.destroy();
    engine.environment
      .setBackground("#3a4256")
      .setFog(null)
      .setSun({ direction: [-0.4, -0.8, -0.6], intensity: 1.2, shadowExtent: 4 })
      .setAmbient({ sky: "#cfd8ff", ground: "#6b5a4a", intensity: 0.8 });
  });

  const shots = [];
  for (const name of names) {
    const info = await page.evaluate(async (url) => {
      const { engine } = window.game;
      window.shown?.instance.destroy();
      window.shown?.model.destroy();
      window.shown = undefined;
      try {
        const started = performance.now();
        const model = await engine.loadModel(url);
        const { size, center } = model.bounds;
        const scale = 2 / (Math.hypot(...size) / 1.5 || 1);
        const instance = model.instantiate({
          scale,
          position: center.map((c) => -c * scale),
        });
        // Animated models are shown part way into a walk, or their first clip.
        const clip = model.animations.find((n) => /walk/i.test(n)) ?? model.animations[0];
        if (clip) {
          instance.animator.play(clip);
          instance.animator.time = Math.min(0.4, instance.animator.duration(clip));
          engine.step(0);
        }
        window.shown = { model, instance };
        // Flat test charts are seen head on, solid objects from an angle.
        const flat = size[2] < Math.max(size[0], size[1]) * 0.25;
        engine.camera.position = flat ? [0, 0, 3.4] : [1.9, 1.2, 2.8];
        engine.camera.lookAt([0, 0, 0]);
        engine.camera.setPerspective({ fov: 0.75 });
        engine.render();
        const error = engine.canvas.getContext("webgl2").getError();
        return {
          ms: Math.round(performance.now() - started),
          error,
          triangles: engine.stats.triangles,
          warnings: model.warnings,
          animations: model.animations.slice(0, 8),
        };
      } catch (error) {
        return { failed: error.message };
      }
    }, `samples/${encodeURIComponent(name)}`);
    console.log(name, JSON.stringify(info));
    await page.evaluate(() => {
      window.game.engine.render();
    });
    const image = await page.evaluate(() => {
      window.game.engine.render();
      return window.game.engine.canvas.toDataURL("image/png");
    });
    shots.push({ name, image });
  }

  const sheet = await browser.newPage({ viewport: { width: width * columns, height } });
  await sheet.setContent(
    `<body style="margin:0;background:#000;display:grid;grid-template-columns:repeat(${columns},${width}px);font:14px system-ui;color:#fff">` +
      shots
        .map(
          ({ name, image }) =>
            `<figure style="margin:0;position:relative"><img src="${image}" width="${width}" height="${height}">` +
            `<figcaption style="position:absolute;left:8px;top:6px">${name.replace(/[<>&"]/g, "")}</figcaption></figure>`,
        )
        .join("") +
      "</body>",
  );
  await writeFile(`${output}/samples.png`, await sheet.screenshot({ fullPage: true }));
  console.log(problems.length ? problems : "No page errors or WebGL warnings");
  console.log(`Wrote ${output}/samples.png`);
} finally {
  await browser.close();
  await server.close();
}
