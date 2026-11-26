export type Vec2 = [number, number];
export type Vec3 = [number, number, number];
/** `[x, y, z, w]` */
export type Quat = [number, number, number, number];

/** `0xff8800`, `"#ff8800"`, `"#f80"` or sRGB components in `0..1`. */
export type ColorInput = number | string | Readonly<Vec3>;

export function parseColor(color: ColorInput): Vec3 {
  if (typeof color === "number") {
    return [((color >> 16) & 255) / 255, ((color >> 8) & 255) / 255, (color & 255) / 255];
  }
  if (typeof color !== "string") return [color[0], color[1], color[2]];

  const match = /^#([0-9a-f]{3}|[0-9a-f]{6})$/i.exec(color);
  if (!match) throw new Error(`Invalid color "${color}": expected "#rgb" or "#rrggbb"`);
  let hex = match[1]!;
  if (hex.length === 3) hex = [...hex].map((c) => c + c).join("");
  return parseColor(parseInt(hex, 16));
}

/** Small allocation-per-call vector helpers for game code. */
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
