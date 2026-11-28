import { MeshBuilder as Core } from "../wasm/bruin_wasm.js";
import { parseColor, type ColorInput, type Vec3 } from "./math.js";
import { ready } from "./runtime.js";

export interface ShapeStyle {
  /**
   * For a material with `sway`: how far these vertices move in the wind, from 0
   * at a root to 1 at a tip. Leave it out otherwise.
   */
  bend?: number;
}

export interface BoxStyle extends ShapeStyle {
  /** Radians about Y. */
  yaw?: number;
}

export interface RodStyle extends ShapeStyle {
  /** Sides around it. Default 8. */
  segments?: number;
}

export interface BlobStyle extends ShapeStyle {
  /** How uneven, as a share of the radius. Default 0.22. */
  lumps?: number;
  /** Which lumps: the same seed gives the same shape. Default 1. */
  seed?: number;
}

const triple = (v: Readonly<Vec3>) => Float64Array.of(v[0], v[1], v[2]);
const paint = (color: ColorInput) => triple(parseColor(color));

/**
 * Gathers many simple solids, each its own color, into one mesh, which then
 * draws in a single call: scenery, props and stand-in models.
 *
 * ```ts
 * const tree = new MeshBuilder();
 * tree.rod([0, 0, 0], [0, 2, 0], [0.3, 0.2], 0x5a3d2a);
 * tree.blob([0, 3, 0], [1.5, 1.3, 1.5], "#c8361f");
 * const mesh = engine.createMesh(tree);
 * ```
 *
 * The colors are vertex colors, so draw it with a white material.
 */
export class MeshBuilder {
  /** @internal */
  readonly core: Core;

  constructor() {
    ready();
    this.core = new Core();
  }

  /** A copy of each vertex's x, y and z. */
  get positions(): Float32Array {
    return this.core.positions();
  }

  get normals(): Float32Array {
    return this.core.normals();
  }

  /** sRGB and alpha per vertex. Alpha is 1 unless a shape sets `bend`. */
  get colors(): Float32Array {
    return this.core.colors();
  }

  get indices(): Uint32Array {
    return this.core.indices();
  }

  /** A flat face with its corners counter-clockwise as seen from the front. */
  face(corners: readonly Readonly<Vec3>[], color: ColorInput, { bend = 1 }: ShapeStyle = {}): this {
    const flat = Float64Array.from(corners.flatMap((c) => [c[0], c[1], c[2]]));
    this.core.face(flat, paint(color), bend);
    return this;
  }

  /** A box of `size` along its own x, y and z. */
  box(
    center: Readonly<Vec3>,
    size: Readonly<Vec3>,
    color: ColorInput,
    { yaw = 0, bend = 1 }: BoxStyle = {},
  ): this {
    this.core.cuboid(triple(center), triple(size), paint(color), yaw, bend);
    return this;
  }

  /**
   * A round bar from `from` to `to`, with `radius` or `[at from, at to]`. A
   * radius of 0 makes that end a point, for cones; other ends are closed.
   */
  rod(
    from: Readonly<Vec3>,
    to: Readonly<Vec3>,
    radius: number | readonly [number, number],
    color: ColorInput,
    { segments = 8, bend = 1 }: RodStyle = {},
  ): this {
    const [r0, r1] = typeof radius === "number" ? [radius, radius] : radius;
    this.core.rod(triple(from), triple(to), r0, r1, paint(color), Math.round(segments), bend);
    return this;
  }

  /**
   * A lumpy ball, shaded darker underneath: foliage, bushes, rocks and clouds.
   */
  blob(
    center: Readonly<Vec3>,
    radii: Readonly<Vec3>,
    color: ColorInput,
    { bend = 1, seed = 1, lumps = 0.22 }: BlobStyle = {},
  ): this {
    this.core.blob(triple(center), triple(radii), paint(color), bend, seed, lumps);
    return this;
  }
}
