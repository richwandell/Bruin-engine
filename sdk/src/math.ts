// Colors, headings and random numbers run in the engine's Rust core, so call
// `loadBruin` (or `Engine.create`) before using them.

import {
  color_from_number,
  heading as coreHeading,
  parse_hex_color,
  Random,
  turn_between,
  turn_toward,
} from "../wasm/bruin_wasm.js";
import { ready } from "./runtime.js";

export { loadBruin } from "./runtime.js";

export type Vec2 = [number, number];
export type Vec3 = [number, number, number];
/** `[x, y, z, w]` */
export type Quat = [number, number, number, number];

/** `0xff8800`, `"#ff8800"`, `"#f80"` or sRGB components in `0..1`. */
export type ColorInput = number | string | Readonly<Vec3>;

export function parseColor(color: ColorInput): Vec3 {
  if (typeof color !== "number" && typeof color !== "string") {
    return [color[0], color[1], color[2]];
  }
  ready();
  const parsed = typeof color === "number" ? color_from_number(color) : parse_hex_color(color);
  if (!parsed) throw new Error(`Invalid color "${color}": expected "#rgb" or "#rrggbb"`);
  return [parsed[0]!, parsed[1]!, parsed[2]!];
}

export const clamp = (value: number, low: number, high: number): number =>
  Math.min(high, Math.max(low, value));

// ----- headings on the ground ------------------------------------------------
// Radians about +Y, where 0 faces +Z as glTF models do, so that
// `setEuler(0, heading(dx, dz), 0)` turns a model to face `(dx, dz)`.

/** The heading that faces along `(dx, dz)`. */
export function heading(dx: number, dz: number): number {
  ready();
  return coreHeading(dx, dz);
}

/** The short way round from heading `a` to heading `b`, in `-PI..PI`. */
export function turnBetween(a: number, b: number): number {
  ready();
  return turn_between(a, b);
}

/** Turns heading `from` the short way toward `to`, by at most `step`. */
export function turnToward(from: number, to: number, step: number): number {
  ready();
  return turn_toward(from, to, step);
}

/**
 * A repeatable source of numbers in `0..1`: the same seed gives the same
 * sequence, so that a generated level comes out the same every time.
 */
export function random(seed: number): () => number {
  ready();
  const source = new Random(seed);
  return () => source.next_unit();
}

/**
 * Small allocation-per-call vector helpers for game code. Plain arithmetic, so
 * they stay in TypeScript: crossing into WebAssembly would cost more than the
 * work.
 */
export const vec3 = {
  add: (a: Readonly<Vec3>, b: Readonly<Vec3>): Vec3 => [a[0] + b[0], a[1] + b[1], a[2] + b[2]],
  sub: (a: Readonly<Vec3>, b: Readonly<Vec3>): Vec3 => [a[0] - b[0], a[1] - b[1], a[2] - b[2]],
  scale: (a: Readonly<Vec3>, s: number): Vec3 => [a[0] * s, a[1] * s, a[2] * s],
  dot: (a: Readonly<Vec3>, b: Readonly<Vec3>): number => a[0] * b[0] + a[1] * b[1] + a[2] * b[2],
  cross: (a: Readonly<Vec3>, b: Readonly<Vec3>): Vec3 => [
    a[1] * b[2] - a[2] * b[1],
    a[2] * b[0] - a[0] * b[2],
    a[0] * b[1] - a[1] * b[0],
  ],
  length: (a: Readonly<Vec3>): number => Math.hypot(a[0], a[1], a[2]),
  distance: (a: Readonly<Vec3>, b: Readonly<Vec3>): number => vec3.length(vec3.sub(a, b)),
  /** Returns the zero vector unchanged. */
  normalize: (a: Readonly<Vec3>): Vec3 => vec3.scale(a, 1 / (vec3.length(a) || 1)),
  lerp: (a: Readonly<Vec3>, b: Readonly<Vec3>, t: number): Vec3 => [
    a[0] + (b[0] - a[0]) * t,
    a[1] + (b[1] - a[1]) * t,
    a[2] + (b[2] - a[2]) * t,
  ],
};
