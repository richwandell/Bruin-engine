import type { Engine as Core } from "../wasm/bruin_wasm.js";
import type { Vec3 } from "./math.js";

export interface FollowCameraOptions {
  /** Where the camera sits, measured from what it looks at. Default `[0, 10, 10]`. */
  offset?: Readonly<Vec3>;
  /** Look this many seconds ahead of a moving target. Default 0. */
  lead?: number;
  /** How quickly it catches up, per second; `Infinity` is at once. Default 5. */
  smoothing?: number;
}

/** In the order the core keeps them. */
const enum Setting {
  X,
  Y,
  Z,
  Lead,
  Smoothing,
  Zoom,
}

/**
 * A camera that glides after something from a fixed angle, as in top down and
 * three quarter view games. It moves `engine.camera`; set the projection there.
 */
export class FollowCamera {
  #destroyed = false;
  readonly #id: number;

  /** @internal */
  constructor(
    private readonly core: Core,
    options: FollowCameraOptions = {},
  ) {
    this.#id = core.create_follow();
    try {
      if (options.offset) this.offset = options.offset;
      if (options.lead !== undefined) this.lead = options.lead;
      if (options.smoothing !== undefined) this.smoothing = options.smoothing;
    } catch (error) {
      core.destroy_follow(this.#id);
      throw error;
    }
  }

  #get(setting: Setting): number {
    return this.core.follow_settings(this.#id)[setting]!;
  }

  #set(setting: Setting, ...values: number[]): void {
    const settings = this.core.follow_settings(this.#id);
    settings.set(values, setting);
    this.core.set_follow_settings(this.#id, settings);
  }

  /** Where the camera sits, measured from what it looks at. */
  get offset(): Vec3 {
    return [this.#get(Setting.X), this.#get(Setting.Y), this.#get(Setting.Z)];
  }
  set offset([x, y, z]: Readonly<Vec3>) {
    this.#set(Setting.X, x, y, z);
  }

  get lead(): number {
    return this.#get(Setting.Lead);
  }
  set lead(seconds: number) {
    this.#set(Setting.Lead, seconds);
  }

  get smoothing(): number {
    return this.#get(Setting.Smoothing);
  }
  set smoothing(perSecond: number) {
    this.#set(Setting.Smoothing, perSecond);
  }

  /** Scales the offset: above 1 is farther away. */
  get zoom(): number {
    return this.#get(Setting.Zoom);
  }
  set zoom(scale: number) {
    this.#set(Setting.Zoom, scale);
  }

  /** What it is looking at now. */
  get focus(): Vec3 {
    const f = this.core.follow_focus(this.#id);
    return [f[0]!, f[1]!, f[2]!];
  }

  /** Jolts the view by about `amount` units, dying away within half a second. */
  shake(amount: number): void {
    this.core.shake_follow(this.#id, amount);
  }

  /** Jumps straight to a target, as after a respawn or a cut. */
  snap([x, y, z]: Readonly<Vec3>): void {
    this.core.snap_follow(this.#id, x, y, z);
  }

  /** Call once a frame with where the target is, and how fast it is moving. */
  update(dt: number, [x, y, z]: Readonly<Vec3>, velocity: Readonly<Vec3> = [0, 0, 0]): void {
    this.core.update_follow(this.#id, dt, x, y, z, ...(velocity as Vec3));
  }

  destroy(): void {
    if (this.#destroyed) return;
    this.core.destroy_follow(this.#id);
    this.#destroyed = true;
  }
}
