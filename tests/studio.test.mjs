// The studio's logic that needs no browser: recordings, paths and rotations.

import assert from "node:assert/strict";
import test from "node:test";
import {
  average,
  calibrate,
  fileName,
  parseCapture,
  peaks,
  Recorder,
} from "../studio/src/capture/recording.ts";
import { degrees, short } from "../studio/src/math.ts";
import { baseName, beside, isModel, isScene } from "../studio/src/paths.ts";
import { hasShapes } from "../studio/src/shapes.ts";

const sample = (jaw, blink = 0) => ({
  names: ["jawOpen", "eyeBlinkLeft"],
  weights: [jaw, blink],
  head: null,
});

test("calibrating counts a strength from the relaxed face", () => {
  assert.equal(calibrate(0.2, 0.2), 0);
  assert.equal(calibrate(1, 0.2), 1);
  assert.equal(calibrate(0.1, 0.2), 0);
  assert.ok(Math.abs(calibrate(0.6, 0.2) - 0.5) < 1e-9);
  assert.equal(calibrate(0.6, 0.2, 3), 1);
  assert.equal(calibrate(1, 1), 0);
});

test("a recording starts at time 0 and keeps its shapes in order", () => {
  const recorder = new Recorder();
  recorder.add(sample(0.1), 12);
  recorder.add(sample(0.812345, 0.5), 12.5);
  const neutral = average([sample(0.1), sample(0.3)]);
  assert.deepEqual(neutral.weights, [0.2, 0]);
  const capture = recorder.finish(neutral, "a test", new Date(Date.UTC(2026, 0, 2)));
  assert.deepEqual(capture.shapes, ["jawOpen", "eyeBlinkLeft"]);
  assert.deepEqual(capture.frames.map((f) => f.t), [0, 0.5]);
  assert.deepEqual(capture.frames[1].weights, [0.8123, 0.5]);
  assert.equal(capture.createdAt, "2026-01-02T00:00:00.000Z");
  assert.equal(recorder.seconds, 0.5);
  assert.deepEqual(parseCapture(JSON.stringify(capture)), capture);
  const [jaw, blink] = peaks(capture);
  assert.ok(Math.abs(jaw.peak - calibrate(0.8123, 0.2)) < 1e-9);
  assert.equal(blink.peak, 0.5);
});

test("a recording refuses to be empty or to change shapes", () => {
  assert.throws(() => new Recorder().finish(null, "a test"), /no face/);
  assert.throws(() => average([]), /No face/);
  const recorder = new Recorder();
  recorder.add(sample(0), 0);
  assert.throws(() => recorder.add({ names: ["other"], weights: [0], head: null }, 1), /shapes/);
});

test("other JSON is not a recording", () => {
  for (const text of ["", "null", "[]", "{}", '{"format":"bruin-face-capture"}']) {
    assert.equal(parseCapture(text), null, text);
  }
  const short = { format: "bruin-face-capture", shapes: ["a", "b"], frames: [{ weights: [1] }] };
  assert.equal(parseCapture(JSON.stringify(short)), null);
});

test("recordings are named by when they were made", () => {
  const when = new Date(2026, 10, 3, 4, 5, 6);
  assert.equal(fileName(when), "assets/source/captures/face-20261103-040506.json");
  assert.equal(fileName(when, "m4a"), "assets/source/captures/face-20261103-040506.m4a");
});

const close = (actual, expected, text) =>
  expected.forEach((value, i) => assert.ok(Math.abs(actual[i] - value) < 1e-6, `${text} ${actual}`));

test("paths beside a file stay inside the project", () => {
  assert.equal(beside("a/b/model.gltf", "tex/skin.png"), "a/b/tex/skin.png");
  assert.equal(beside("a/b/level.scene.json", "../skin.png"), "a/skin.png");
  assert.equal(beside("model.gltf", "./data.bin"), "data.bin");
  assert.throws(() => beside("model.gltf", "../secret"), /outside/);
});

test("scenes and models are known by their names", () => {
  assert.equal(baseName("a/b/level.scene.json"), "level.scene.json");
  assert.deepEqual(["a.scene.json", "scene.json", "a.json"].map(isScene), [true, false, false]);
  assert.deepEqual(["a.glb", "a.GLTF", "a.png"].map(isModel), [true, true, false]);
});

/** A turn about one axis, 0 to 2, by an angle in degrees. */
function about(axis, angle) {
  const turn = [0, 0, 0, Math.cos((angle * Math.PI) / 360)];
  turn[axis] = Math.sin((angle * Math.PI) / 360);
  return turn;
}

/** One turn after another: `b`, then `a`. */
function multiply([ax, ay, az, aw], [bx, by, bz, bw]) {
  return [
    aw * bx + ax * bw + ay * bz - az * by,
    aw * by - ax * bz + ay * bw + az * bx,
    aw * bz + ax * by - ay * bx + az * bw,
    aw * bw - ax * bx - ay * by - az * bz,
  ];
}

/** Yaw, then pitch, then roll, as a scene file's `degrees` are applied. */
const turned = ([pitch, yaw, roll]) =>
  multiply(multiply(about(1, yaw), about(0, pitch)), about(2, roll));

test("a rotation is shown as the degrees that make it", () => {
  for (const angles of [
    [0, 0, 0], [30, 0, 0], [0, -150, 0], [0, 0, 75], [20, 110, -40], [-65, -30, 170],
    [90, 30, 0], [-90, -45, 0], [90, 30, 50],
  ]) {
    const wanted = turned(angles);
    const made = turned(degrees(wanted));
    const same = Math.abs(wanted.reduce((sum, v, i) => sum + v * made[i], 0));
    assert.ok(same > 1 - 1e-6, `${angles} came back as ${degrees(wanted)}`);
  }
  close(degrees(turned([20, 110, -40])), [20, 110, -40], "angles");
  assert.deepEqual([1.23456, -0.0001, 2].map(short), ["1.235", "0", "2"]);
});

test("a model's shapes are found without loading it", async () => {
  const shaped = JSON.stringify({ meshes: [{ primitives: [{ targets: [{ POSITION: 0 }] }] }] });
  const plain = JSON.stringify({ meshes: [{ primitives: [{}] }] });
  /** The binary form: a header, the JSON chunk, then data that is not read. */
  const glb = (json) => {
    const head = Buffer.alloc(20);
    head.write("glTF");
    head.writeUInt32LE(2, 4);
    head.writeUInt32LE(20 + json.length + 4, 8);
    head.writeUInt32LE(json.length, 12);
    head.write("JSON", 16);
    return new Blob([head, json, new Uint8Array([1, 2, 3, 4])]);
  };
  assert.equal(await hasShapes(glb(shaped)), true);
  assert.equal(await hasShapes(glb(plain)), false);
  assert.equal(await hasShapes(new Blob([shaped])), true);
  for (const broken of ["", "glTF", "not a model", "{}"]) {
    assert.equal(await hasShapes(new Blob([broken])), false, broken);
  }
});
