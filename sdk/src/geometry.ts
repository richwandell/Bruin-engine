// Questions about flat shapes, such as a map's footprints, shores and roads, for
// laying out levels. Points are `[x, z]` on the ground, though nothing here
// depends on which two axes they are.
//
// The work is done by the engine's Rust core. No engine is needed, so these also
// run in Node and in tests after `await loadBruin()`.

import {
  average_point,
  inside_polygon,
  line_distance,
  LineSet,
  oriented_box,
  points_along,
  polygon_area,
  polygon_bounds,
  PolygonSet,
  segment_distance,
  trim_outline,
} from "../wasm/bruin_wasm.js";
import { ready } from "./runtime.js";

export { loadBruin } from "./runtime.js";

export type Point2 = readonly [number, number];

export interface Box2 {
  minX: number;
  minZ: number;
  maxX: number;
  maxZ: number;
}

export interface OrientedBox2 {
  /** The middle. */
  x: number;
  z: number;
  /** The direction of the longer side, as a unit vector. */
  axis: Point2;
  /** Half the longer side, along `axis`. */
  halfLength: number;
  /** Half the shorter side. */
  halfWidth: number;
}

/** Points as the core takes them: `x, z, x, z, ...`. */
function flat(points: readonly Point2[]): Float64Array {
  ready();
  const out = new Float64Array(points.length * 2);
  points.forEach(([x, z], i) => {
    out[i * 2] = x;
    out[i * 2 + 1] = z;
  });
  return out;
}

/** Several outlines: all their points, and how many each has. */
function many(outlines: readonly (readonly Point2[])[]): [Float64Array, Uint32Array] {
  return [flat(outlines.flat()), Uint32Array.from(outlines, (o) => o.length)];
}

function pairs(values: Float64Array): [number, number][] {
  return Array.from({ length: values.length / 2 }, (_, i) => [values[i * 2]!, values[i * 2 + 1]!]);
}

/** Whether a point lies inside a polygon, whichever way round its corners go. */
export function insidePolygon(polygon: readonly Point2[], x: number, z: number): boolean {
  return inside_polygon(flat(polygon), x, z);
}

export function polygonBounds(points: readonly Point2[]): Box2 {
  const [minX, minZ, maxX, maxZ] = polygon_bounds(flat(points));
  return { minX: minX!, minZ: minZ!, maxX: maxX!, maxZ: maxZ! };
}

/**
 * Makes a test for being inside any of some polygons, which skips far ones
 * quickly. Worth keeping when asking about many points.
 */
export function insideAnyPolygon(
  polygons: readonly (readonly Point2[])[],
): (x: number, z: number) => boolean {
  const set = new PolygonSet(...many(polygons));
  return (x, z) => set.contains(x, z);
}

/** The area enclosed, which is never negative. */
export function polygonArea(polygon: readonly Point2[]): number {
  return polygon_area(flat(polygon));
}

/** The average of some points: a rough middle for a footprint. */
export function averagePoint(points: readonly Point2[]): [number, number] {
  const [x, z] = average_point(flat(points));
  return [x!, z!];
}

export function distanceToSegment(x: number, z: number, a: Point2, b: Point2): number {
  ready();
  return segment_distance(x, z, a[0], a[1], b[0], b[1]);
}

/**
 * Distance to a line through some points, or with `closed` to the edge of the
 * polygon they make. Infinite if there are fewer than two.
 */
export function distanceToLine(
  points: readonly Point2[],
  x: number,
  z: number,
  { closed = false } = {},
): number {
  return line_distance(flat(points), x, z, closed);
}

/**
 * Makes a function giving the distance to the nearest of some lines, with
 * `closed` to the nearest edge of some polygons. Each line's entry in `radii`,
 * such as half a road's width, is taken off its distance. Much quicker than
 * asking `distanceToLine` of each when asking about many points.
 */
export function distanceToLines(
  lines: readonly (readonly Point2[])[],
  { closed = false, radii = [] as readonly number[] } = {},
): (x: number, z: number) => number {
  const set = new LineSet(...many(lines), Float64Array.from(radii), closed);
  return (x, z) => set.distance(x, z);
}

/**
 * Points `spacing` apart along a line, starting half a space in: where to stand
 * posts or lamps.
 */
export function pointsAlongLine(points: readonly Point2[], spacing: number): [number, number][] {
  return pairs(points_along(flat(points), spacing));
}

/**
 * The smallest rectangle around a polygon that lines up with one of its sides,
 * for fitting a roof or rows of parking.
 */
export function orientedBox(polygon: readonly Point2[]): OrientedBox2 {
  const [x, z, ax, az, halfLength, halfWidth] = oriented_box(flat(polygon));
  return { x: x!, z: z!, axis: [ax!, az!], halfLength: halfLength!, halfWidth: halfWidth! };
}

/**
 * The parts of a polygon's edge for which `keep` is true, as open lines. The
 * edge is cut exactly where it crosses any of `cutters`, and `keep` is asked
 * about the middle of each piece. Useful for a wall along a shore with a gap
 * exactly where a bridge crosses.
 */
export function trimOutline(
  polygon: readonly Point2[],
  cutters: readonly (readonly Point2[])[],
  keep: (x: number, z: number) => boolean,
): Point2[][] {
  const found = trim_outline(flat(polygon), ...many(cutters), keep);
  const lines: Point2[][] = [];
  // Each line comes as its length followed by that many points.
  for (let i = 0; i < found.length; i += 1 + found[i]! * 2) {
    lines.push(pairs(found.subarray(i + 1, i + 1 + found[i]! * 2)));
  }
  return lines;
}
