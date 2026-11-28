import type { Engine as Core } from "../wasm/bruin_wasm.js";
import type { Vec3 } from "./math.js";

export interface NavigationOptions {
  /**
   * The box to cover. Ground is looked for downward from `max`'s height, so keep
   * that below any roof that should not count as ground.
   */
  min: Readonly<Vec3>;
  max: Readonly<Vec3>;
  /** Spacing of the grid. Smaller is finer and slower. Default 0.5. */
  cellSize?: number;
  /** How far a walker's middle stays from walls. Default 0.5. */
  radius?: number;
  /** The room a walker needs above the ground. Default 1.8. */
  height?: number;
  /** The tallest step it takes. Default 0.4. */
  stepHeight?: number;
  /** Steepest walkable slope in radians. Default 50 degrees. */
  maxSlope?: number;
  /**
   * Keep only ground that can be walked to from here, which discards the tops
   * of walls and the insides of buildings.
   */
  reachableFrom?: Readonly<Vec3>;
}

/**
 * Where walkers can go, as a snapshot of the level's colliders and static
 * bodies. Characters, sensors and moving bodies are not part of it. Steer a
 * character toward the first point of a path, and ask again as things move.
 */
export class Navigation {
  #destroyed = false;
  readonly #id: number;

  /** @internal */
  constructor(
    private readonly core: Core,
    options: NavigationOptions,
  ) {
    const {
      min,
      max,
      cellSize = 0.5,
      radius = 0.5,
      height = 1.8,
      stepHeight = 0.4,
      maxSlope = (50 * Math.PI) / 180,
      reachableFrom,
    } = options;
    this.#id = core.create_navigation(
      Float32Array.of(...(min as Vec3), ...(max as Vec3)),
      cellSize,
      radius,
      height,
      stepHeight,
      maxSlope,
      Float32Array.from(reachableFrom ?? []),
    );
  }

  /**
   * The corners of a short way between two points, not including `from`, or
   * `null` if there is none. Ends up to `reach` off walkable ground are brought
   * onto it. Default `reach` 2.
   */
  findPath(from: Readonly<Vec3>, to: Readonly<Vec3>, { reach = 2 } = {}): Vec3[] | null {
    const flat = this.core.navigation_path(
      this.#id,
      ...(from as Vec3),
      ...(to as Vec3),
      reach,
    );
    if (flat.length === 0) return null;
    const path: Vec3[] = [];
    for (let i = 0; i < flat.length; i += 3) path.push([flat[i]!, flat[i + 1]!, flat[i + 2]!]);
    return path;
  }

  /** The walkable ground at, or within `reach` of, a point. */
  nearestPoint(point: Readonly<Vec3>, reach = 2): Vec3 | null {
    const p = this.core.navigation_nearest(this.#id, ...(point as Vec3), reach);
    return p.length === 0 ? null : [p[0]!, p[1]!, p[2]!];
  }

  /** Whether a walker can go in a straight line between two points. */
  canWalkStraight(from: Readonly<Vec3>, to: Readonly<Vec3>): boolean {
    return this.core.navigation_clear(this.#id, ...(from as Vec3), ...(to as Vec3));
  }

  destroy(): void {
    if (this.#destroyed) return;
    this.core.destroy_navigation(this.#id);
    this.#destroyed = true;
  }
}
