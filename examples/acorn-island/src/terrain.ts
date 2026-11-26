/**
 * The shape of Acorn Island: beaches, a meadow with a lake and river, two
 * terraces, an east hill and a mountain with a path spiralling to its summit.
 */
import type { Engine, Material, Vec3 } from "game-engine";
import { clamp, fbm, mix, noise, smooth } from "./noise";

/** The calm water level. */
export const SEA = 0;
export const MEADOW = 1.6;
/** The terrain covers `-HALF..HALF` in x and z. */
export const HALF = 88;
const CELL = 0.8;
const CELLS = Math.round((HALF * 2) / CELL);
const CHUNK = 22;

type Point = [x: number, z: number, height: number];

/** Sloped paths between levels, as `[x, z, height]` at each end. */
export const RAMPS: { from: Point; to: Point; width: number }[] = [
  { from: [7, 1, MEADOW], to: [-11, -12, 7], width: 4.6 },
  { from: [-13, -31, 7], to: [-27, -31, 12.5], width: 4 },
  { from: [21, 13, MEADOW], to: [32, 15, 6], width: 4.2 },
];

export const MOUNTAIN = { x: 29, z: -27, base: 20, top: 4.6, height: 21.5, turns: 1.55 };
const MOUNTAIN_START = Math.atan2(-MOUNTAIN.z, -MOUNTAIN.x);

/** Trails worn into the meadow, as polylines. */
const TRAILS: [number, number][][] = [
  [[4, 46], [3, 30], [10, 16], [7, 1]],
  [[10, 16], [21, 13]],
  [[7, 1], [12, -10], [15.5, -14.5]],
  [[3, 30], [-12, 40], [-22, 38], [-24.2, 36.2]],
  [[-28, 25.8], [-30, 14], [-20, 4], [7, 1]],
];

const RIVER: [number, number][] = [[-14, 27], [-26, 31], [-38, 38], [-52, 44], [-76, 62]];
export const LAKE = { x: -5, z: 22, rx: 13, rz: 9.5 };

/** Distance to a segment, and how far along it the nearest point is. */
function toSegment(x: number, z: number, ax: number, az: number, bx: number, bz: number) {
  const dx = bx - ax;
  const dz = bz - az;
  const t = clamp(((x - ax) * dx + (z - az) * dz) / (dx * dx + dz * dz));
  return { distance: Math.hypot(x - ax - dx * t, z - az - dz * t), t };
}

function toPolyline(x: number, z: number, line: [number, number][]): number {
  let best = Infinity;
  for (let i = 1; i < line.length; i++) {
    const [a, b] = [line[i - 1]!, line[i]!];
    best = Math.min(best, toSegment(x, z, a[0], a[1], b[0], b[1]).distance);
  }
  return best;
}

/** A raised area with steep sides and a ragged outline. */
function terrace(x: number, z: number, cx: number, cz: number, rx: number, rz: number): number {
  const wobble = (fbm(x * 0.11, z * 0.11, 3, 0, 51) - 0.5) * 3.2;
  const outside = (Math.hypot((x - cx) / rx, (z - cz) / rz) - 1) * Math.min(rx, rz) + wobble;
  return smooth(0.75, -0.55, outside);
}

/** The height of a point on the spiral path, 0 at its foot and 1 at the top. */
export function spiral(s: number): Vec3 {
  const { x, z, base, top, height, turns } = MOUNTAIN;
  const angle = MOUNTAIN_START + s * turns * Math.PI * 2;
  const radius = mix(base, top, s);
  return [x + Math.cos(angle) * radius, mix(MEADOW, height, s), z + Math.sin(angle) * radius];
}

/** Terrain height, and how much of a worn path there is there. */
function shape(x: number, z: number): { height: number; path: number } {
  // The coastline wanders; land meets the sea in a gentle beach.
  const coast = Math.hypot(x, z * 1.04) + (fbm(x * 0.045, z * 0.045, 3, 0, 52) - 0.5) * 16;
  const rolling = (fbm(x * 0.055, z * 0.055, 4, 0, 53) - 0.5) * 1.7;
  let height = MEADOW + rolling * smooth(60, 48, coast);
  height = mix(height, 0.55, smooth(54, 60, coast));
  height = mix(height, -1.3, smooth(60, 65, coast));
  height = mix(height, -7, smooth(65, 80, coast));
  let path = 0;

  const raise = (amount: number, to: number) => {
    height = mix(height, to + (noise(x * 0.3, z * 0.3, 0, 54) - 0.5) * 0.18, amount);
  };
  raise(terrace(x, z, -22, -19, 23, 18), 7);
  raise(terrace(x, z, -31, -29, 11, 10), 12.5);
  raise(terrace(x, z, 37, 16, 11.5, 10.5), 6);

  // The mountain: a steep cone with a ledge winding around it.
  const { x: mx, z: mz, base, top, turns } = MOUNTAIN;
  const radius = Math.hypot(x - mx, z - mz);
  if (radius < base + 4) {
    const crag = (fbm(x * 0.25, z * 0.25, 3, 0, 55) - 0.5) * 1.5;
    const rise = clamp((base + 1.6 - radius + crag) / (base - top));
    let slope = mix(height, MOUNTAIN.height, rise);
    slope = radius < top + 0.8 ? MOUNTAIN.height : slope;
    const angle = Math.atan2(z - mz, x - mx) - MOUNTAIN_START;
    const turn = (((angle / (Math.PI * 2)) % 1) + 1) % 1;
    for (let lap = 0; lap < 2; lap++) {
      const s = (turn + lap) / turns;
      if (s > 1) continue;
      const across = Math.abs(radius - mix(base, top, s));
      const on = smooth(2.9, 2.0, across);
      if (on > 0) {
        slope = mix(slope, spiral(s)[1], on);
        path = Math.max(path, smooth(1.9, 1.1, across));
      }
    }
    height = Math.max(height, slope);
  }

  for (const { from, to, width } of RAMPS) {
    const { distance, t } = toSegment(x, z, from[0], from[1], to[0], to[1]);
    const on = smooth(width / 2 + 0.7, width / 2 - 0.3, distance);
    if (on > 0) {
      height = mix(height, mix(from[2], to[2], t), on);
      path = Math.max(path, smooth(width / 2, width / 2 - 1.2, distance));
    }
  }
  for (const trail of TRAILS) {
    const wander = (noise(x * 0.4, z * 0.4, 0, 56) - 0.5) * 0.9;
    path = Math.max(path, smooth(1.5, 0.7, toPolyline(x, z, trail) + wander));
  }

  // Carve the lake and the river that drains it to the sea.
  const lake = (Math.hypot((x - LAKE.x) / LAKE.rx, (z - LAKE.z) / LAKE.rz) - 1) * LAKE.rz;
  height = Math.min(height, mix(-2.2, Math.max(height, MEADOW), smooth(-4, 2.2, lake)));
  const river = toPolyline(x, z, RIVER) + (noise(x * 0.2, z * 0.2, 0, 57) - 0.5) * 1.4;
  height = Math.min(height, mix(-1.7, Math.max(height, MEADOW), smooth(1.4, 5.2, river)));

  return { height, path };
}

export interface Terrain {
  /** Height of the ground, matching the drawn triangles at grid points. */
  heightAt(x: number, z: number): number;
  /** The upward surface normal. */
  normalAt(x: number, z: number): Vec3;
  /** `[grass, rock, sand, dirt]`, adding up to 1. */
  surfaceAt(x: number, z: number): [number, number, number, number];
}

export function createTerrain(engine: Engine, material: Material): Terrain {
  const side = CELLS + 1;
  const heights = new Float32Array(side * side);
  const paths = new Float32Array(side * side);
  for (let j = 0; j < side; j++) {
    for (let i = 0; i < side; i++) {
      const { height, path } = shape(i * CELL - HALF, j * CELL - HALF);
      heights[j * side + i] = height;
      paths[j * side + i] = path;
    }
  }

  /** Bilinear sample of a grid at a world position. */
  const sample = (grid: Float32Array, x: number, z: number) => {
    const u = clamp((x + HALF) / CELL, 0, CELLS - 1e-4);
    const v = clamp((z + HALF) / CELL, 0, CELLS - 1e-4);
    const i = Math.floor(u);
    const j = Math.floor(v);
    const at = (di: number, dj: number) => grid[(j + dj) * side + i + di]!;
    return mix(mix(at(0, 0), at(1, 0), u - i), mix(at(0, 1), at(1, 1), u - i), v - j);
  };
  const heightAt = (x: number, z: number) => sample(heights, x, z);
  const normalAt = (x: number, z: number): Vec3 => {
    const dx = heightAt(x + CELL, z) - heightAt(x - CELL, z);
    const dz = heightAt(x, z + CELL) - heightAt(x, z - CELL);
    const length = Math.hypot(dx, CELL * 2, dz);
    return [-dx / length, (CELL * 2) / length, -dz / length];
  };
  const surfaceAt = (x: number, z: number): [number, number, number, number] => {
    const height = heightAt(x, z);
    const steep = 1 - normalAt(x, z)[1];
    const ragged = (noise(x * 0.9, z * 0.9, 0, 58) - 0.5) * 0.08;
    const rock = smooth(0.15, 0.3, steep + ragged);
    const sand = (1 - rock) * smooth(1.2, 0.72, height + ragged * 3);
    const dirt = (1 - rock - sand) * sample(paths, x, z);
    return [Math.max(0, 1 - rock - sand - dirt), rock, sand, dirt];
  };

  // One entity per chunk, so that whatever is out of view is not drawn.
  for (let cj = 0; cj < CELLS; cj += CHUNK) {
    for (let ci = 0; ci < CELLS; ci += CHUNK) {
      const width = Math.min(CHUNK, CELLS - ci);
      const depth = Math.min(CHUNK, CELLS - cj);
      const positions: number[] = [];
      const normals: number[] = [];
      const colors: number[] = [];
      const indices: number[] = [];
      for (let j = 0; j <= depth; j++) {
        for (let i = 0; i <= width; i++) {
          const x = (ci + i) * CELL - HALF;
          const z = (cj + j) * CELL - HALF;
          positions.push(x, heights[(cj + j) * side + ci + i]!, z);
          normals.push(...normalAt(x, z));
          colors.push(...surfaceAt(x, z));
        }
      }
      const row = width + 1;
      for (let j = 0; j < depth; j++) {
        for (let i = 0; i < width; i++) {
          const a = j * row + i;
          const [b, c, d] = [a + 1, a + row, a + row + 1];
          const y = (n: number) => positions[n * 3 + 1]!;
          // Split each square along its flatter diagonal, for cleaner ledges.
          if (Math.abs(y(a) - y(d)) < Math.abs(y(b) - y(c))) {
            indices.push(a, c, d, a, d, b);
          } else {
            indices.push(a, c, b, b, c, d);
          }
        }
      }
      const mesh = engine.createMesh({
        positions,
        normals,
        colors,
        colorSpace: "linear",
        indices,
      });
      engine.spawn({ mesh, material, collider: mesh });
    }
  }

  return { heightAt, normalAt, surfaceAt };
}

/** A grid covering the sea and lakes, with the depth under each vertex. */
export function createWater(engine: Engine, terrain: Terrain, material: Material): void {
  // Fine near the island, coarser out to the horizon.
  const lines: number[] = [];
  for (let v = -HALF - 4; v <= HALF + 4; v += 1.05) lines.push(v);
  for (let v = lines.at(-1)!, step = 2; v < 420; step *= 1.35) lines.push((v += step));
  for (let v = lines[0]!, step = 2; v > -420; step *= 1.35) lines.unshift((v -= step));

  const positions: number[] = [];
  const colors: number[] = [];
  const indices: number[] = [];
  for (const z of lines) {
    for (const x of lines) {
      const outside = Math.max(Math.abs(x), Math.abs(z)) > HALF;
      const depth = outside ? 8 : Math.max(0, SEA - terrain.heightAt(x, z));
      positions.push(x, SEA, z);
      colors.push(clamp(depth / 8), 0, 0, 1);
    }
  }
  const n = lines.length;
  for (let j = 0; j < n - 1; j++) {
    for (let i = 0; i < n - 1; i++) {
      const a = j * n + i;
      // Water that is entirely under land need not be drawn at all.
      const dry = [a, a + 1, a + n, a + n + 1].every((k) => colors[k * 4] === 0);
      if (!dry) indices.push(a, a + n, a + n + 1, a, a + n + 1, a + 1);
    }
  }
  const mesh = engine.createMesh({ positions, colors, colorSpace: "linear", indices });
  engine.spawn({ mesh, material, castShadow: false });
}
