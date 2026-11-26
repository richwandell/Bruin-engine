export const clamp = (v: number, lo = 0, hi = 1) => Math.max(lo, Math.min(hi, v));
export const mix = (a: number, b: number, t: number) => a + (b - a) * t;
/** 0 below `lo`, 1 above `hi` (or the reverse if `lo > hi`), eased between. */
export const smooth = (lo: number, hi: number, v: number) => {
  const t = clamp((v - lo) / (hi - lo));
  return t * t * (3 - 2 * t);
};

/** A repeatable random value in `0..1` for a pair of integers. */
export function hash(x: number, y: number, seed = 0): number {
  let h = (x * 374761393 + y * 668265263 + seed * 2246822519) | 0;
  h = Math.imul(h ^ (h >>> 13), 1274126177);
  return ((h ^ (h >>> 16)) >>> 0) / 4294967296;
}

/** A seeded sequence of random values in `0..1`. */
export function random(seed: number): () => number {
  let i = 0;
  return () => hash(i++, seed, 91);
}

/** Smooth noise in `0..1`. With a `period`, it tiles after that many cells. */
export function noise(x: number, y: number, period = 0, seed = 0): number {
  const ix = Math.floor(x);
  const iy = Math.floor(y);
  const fx = x - ix;
  const fy = y - iy;
  const wrap = (v: number) => (period ? ((v % period) + period) % period : v);
  const corner = (dx: number, dy: number) => hash(wrap(ix + dx), wrap(iy + dy), seed);
  const sx = fx * fx * (3 - 2 * fx);
  const sy = fy * fy * (3 - 2 * fy);
  return mix(mix(corner(0, 0), corner(1, 0), sx), mix(corner(0, 1), corner(1, 1), sx), sy);
}

/** Several octaves of noise, in `0..1`. */
export function fbm(x: number, y: number, octaves = 4, period = 0, seed = 0): number {
  let sum = 0;
  let amplitude = 0.5;
  let total = 0;
  for (let i = 0; i < octaves; i++) {
    const scale = 2 ** i;
    sum += amplitude * noise(x * scale, y * scale, period * scale, seed + i);
    total += amplitude;
    amplitude *= 0.5;
  }
  return sum / total;
}
