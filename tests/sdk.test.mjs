// The parts of Bruin that need no engine, run in Node through the wasm module.
// Build the wasm and the SDK first.

import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { test } from "node:test";
// By the names games import them by.
import {
  averagePoint, distanceToLine, distanceToLines, distanceToSegment, insideAnyPolygon, insidePolygon, orientedBox,
  pointsAlongLine, polygonArea, polygonBounds, trimOutline,
} from "bruin-engine/geometry";
import { clamp, heading, loadBruin, parseColor, random, turnBetween, turnToward } from "bruin-engine/math";
import { MeshBuilder } from "../sdk/dist/mesh-builder.js";
import { SceneData, UiDocument } from "../sdk/wasm/bruin_wasm.js";

// Nothing here may run before the module is loaded.
await assert.rejects(async () => insidePolygon([[0, 0]], 0, 0), /await loadBruin/);
await loadBruin();

const near = (a, b, within = 1e-6) => assert.ok(Math.abs(a - b) < within, `${a} is not ${b}`);
const square = [[0, 0], [10, 0], [10, 10], [0, 10]];
/** An L shape, which has one corner turning inward. */
const corner = [[0, 0], [4, 0], [4, 2], [2, 2], [2, 4], [0, 4]];

test("points are found inside polygons, whichever way round they go", () => {
  for (const outline of [corner, [...corner].reverse()]) {
    assert.ok(insidePolygon(outline, 1, 3));
    assert.ok(insidePolygon(outline, 3, 1));
    assert.ok(!insidePolygon(outline, 3, 3));
    assert.ok(!insidePolygon(outline, -1, 1));
  }
  const either = insideAnyPolygon([square, [[20, 0], [30, 0], [25, 5]]]);
  assert.deepEqual([either(5, 5), either(25, 2), either(15, 5)], [true, true, false]);
});

test("bounds, area and middle", () => {
  assert.deepEqual(polygonBounds(corner), { minX: 0, minZ: 0, maxX: 4, maxZ: 4 });
  assert.equal(polygonArea(corner), 12);
  assert.equal(polygonArea([...corner].reverse()), 12);
  assert.deepEqual(averagePoint(square), [5, 5]);
  assert.deepEqual(averagePoint([]), [0, 0]);
});

test("distances to segments, open lines and closed outlines", () => {
  near(distanceToSegment(5, 3, [0, 0], [10, 0]), 3);
  near(distanceToSegment(13, 4, [0, 0], [10, 0]), 5);
  near(distanceToSegment(3, 4, [0, 0], [0, 0]), 5);
  // The side from the last corner back to the first counts only when closed.
  near(distanceToLine(square, 1, 5), 5);
  near(distanceToLine(square, 1, 5, { closed: true }), 1);
  assert.equal(distanceToLine([[1, 1]], 0, 0), Infinity);
});

test("the nearest of many lines, less its radius", () => {
  const gap = distanceToLines([square, [[20, 0], [30, 0]]], { radii: [0, 2] });
  near(gap(1, 5), 5);
  near(gap(25, 5), 3);
  near(distanceToLines([square], { closed: true })(1, 5), 1);
  assert.equal(distanceToLines([])(0, 0), Infinity);
});

test("points are spaced along a line, around its corners", () => {
  const points = pointsAlongLine([[0, 0], [5, 0], [5, 5]], 4);
  assert.deepEqual(points, [[2, 0], [5, 1], [5, 5]].slice(0, points.length));
  assert.equal(points.length, 2);
  assert.deepEqual(pointsAlongLine([[0, 0]], 1), []);
  for (const bad of [0, -1, Number.NaN]) assert.throws(() => pointsAlongLine(square, bad));
});

test("the oriented box hugs a turned rectangle", () => {
  const turn = (x, z) => [3 + x * Math.cos(0.5) - z * Math.sin(0.5), 7 + x * Math.sin(0.5) + z * Math.cos(0.5)];
  const box = orientedBox([turn(-4, -1), turn(4, -1), turn(4, 1), turn(-4, 1)]);
  near(box.x, 3);
  near(box.z, 7);
  near(box.halfLength, 4);
  near(box.halfWidth, 1);
  near(Math.abs(box.axis[0] * Math.cos(0.5) + box.axis[1] * Math.sin(0.5)), 1);
});

test("outlines are cut exactly where they cross", () => {
  const strip = [[4, -1], [6, -1], [6, 11], [4, 11]];
  const lines = trimOutline(square, [strip], (x, z) => !insidePolygon(strip, x, z));
  const lengths = lines.flatMap((l) => l.slice(1).map((p, i) => Math.hypot(p[0] - l[i][0], p[1] - l[i][1])));
  near(lengths.reduce((a, b) => a + b, 0), 36);
  assert.ok(lines.some((l) => l.some(([x, z]) => x === 4 && z === 0)));
});

test("headings turn the short way and no further than asked", () => {
  near(heading(0, 1), 0);
  near(heading(1, 0), Math.PI / 2);
  near(turnBetween(3, -3), 2 * Math.PI - 6);
  near(turnToward(0, 1, 0.25), 0.25);
  near(turnToward(0, -0.1, 0.25), -0.1);
  near(turnToward(3, -3, 0.1), 3.1);
  assert.deepEqual([clamp(5, 0, 1), clamp(-5, 0, 1), clamp(0.5, 0, 1)], [1, 0, 0.5]);
});

test("a seed repeats its numbers, all below one", () => {
  const take = (seed) => Array.from({ length: 200 }, random(seed));
  assert.deepEqual(take(7), take(7));
  assert.notDeepEqual(take(7), take(8));
  assert.ok(take(7).every((v) => v >= 0 && v < 1));
});

/** Six times the volume enclosed: positive when every face looks outward. */
function volume({ positions, indices }) {
  let sum = 0;
  for (let i = 0; i < indices.length; i += 3) {
    const [a, b, c] = [0, 1, 2].map((k) => positions.slice(indices[i + k] * 3, indices[i + k] * 3 + 3));
    sum +=
      a[0] * (b[1] * c[2] - b[2] * c[1]) +
      a[1] * (b[2] * c[0] - b[0] * c[2]) +
      a[2] * (b[0] * c[1] - b[1] * c[0]);
  }
  return sum / 6;
}

test("built solids are closed, face outward and are opaque", () => {
  near(volume(new MeshBuilder().box([1, 2, 3], [2, 3, 4], "#fff", { yaw: 0.7 })), 24, 1e-4);
  // A square rod two long with corners one from its middle.
  near(volume(new MeshBuilder().rod([0, 0, 0], [0, 2, 0], 1, "#fff", { segments: 4 })), 4, 1e-4);
  near(volume(new MeshBuilder().rod([0, 0, 0], [3, 0, 0], [1, 0], "#fff", { segments: 4 })), 2, 1e-4);
  const ball = new MeshBuilder().blob([0, 0, 0], [2, 2, 2], "#fff", { lumps: 0 });
  assert.ok(volume(ball) > 22 && volume(ball) < 34, `${volume(ball)}`);
  assert.ok(ball.colors.every((v, i) => i % 4 !== 3 || v === 1));
});

test("every vertex has a normal and a color, and bend goes in alpha", () => {
  const builder = new MeshBuilder()
    .box([0, 0, 0], [1, 1, 1], 0xff0000, { bend: 0.25 })
    .rod([0, 0, 0], [1, 1, 0], [0.2, 0.1], "#0f0")
    .blob([0, 3, 0], [1, 1, 1], [0, 0, 1], { bend: 0, seed: 5 });
  const count = builder.positions.length / 3;
  assert.equal(builder.normals.length, count * 3);
  assert.equal(builder.colors.length, count * 4);
  assert.ok(builder.indices.every((i) => Number.isInteger(i) && i >= 0 && i < count));
  assert.deepEqual([...builder.colors.slice(0, 4)], [1, 0, 0, 0.25]);
  assert.equal(builder.colors.at(-1), 0);
  for (let i = 0; i < builder.normals.length; i += 3) {
    near(Math.hypot(...builder.normals.slice(i, i + 3)), 1, 1e-5);
  }
  assert.throws(() => builder.face([[0, 0, 0], [1, 0, 0]], "#fff"));
});

test("colors are read, and bad ones named", () => {
  assert.deepEqual(parseColor("#f80"), [1, 136 / 255, 0]);
  assert.deepEqual(parseColor(0x0080ff), [0, 128 / 255, 1]);
  assert.deepEqual(parseColor([0.1, 0.2, 0.3]), [0.1, 0.2, 0.3]);
  for (const bad of ["red", "#12", "123456"]) assert.throws(() => parseColor(bad), /Invalid color/);
});

test("what a game's callback throws comes back to it", () => {
  const boom = new Error("boom");
  assert.throws(
    () => trimOutline(square, [], () => { throw boom; }),
    (error) => error === boom,
  );
});

test("the example in the scene file reference is a valid scene", async () => {
  const text = await readFile(new URL("../sdk/SCENES.md", import.meta.url), "utf8");
  const example = text.match(/## An example\n\n```json\n([\s\S]*?)```/)[1];
  const scene = new SceneData(new TextEncoder().encode(example));
  const described = JSON.parse(scene.description());
  assert.equal(described.meshCount, 3);
  assert.deepEqual(described.textures.map((t) => t.colorSpace), ["srgb", "linear"]);
  scene.free();
});

test("the example in the menu file reference is a valid menu", async () => {
  const text = await readFile(new URL("../sdk/UI.md", import.meta.url), "utf8");
  const example = text.match(/## An example\n\n```json\n([\s\S]*?)```/)[1];
  const menu = new UiDocument(new TextEncoder().encode(example));
  assert.deepEqual(menu.images(), []);
  menu.free();
});
