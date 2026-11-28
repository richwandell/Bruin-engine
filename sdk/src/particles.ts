import type { Engine as Core } from "../wasm/bruin_wasm.js";
import { parseColor, type ColorInput, type Vec3 } from "./math.js";

export interface ParticleOptions {
  /** The most alive at once; beyond it, new ones replace old. Default 500. */
  capacity?: number;
  /** Acceleration on every particle. Smoke rises with a positive Y. */
  gravity?: Readonly<Vec3>;
  /** How quickly motion dies away, per second. Default 0. */
  drag?: number;
  /** Add light to what is behind, as fire does, instead of covering it. */
  additive?: boolean;
  /** How much of their light blooms when post-processing is on. Default 0. */
  glow?: number;
}

/** A number, or one value at birth and another at death. */
type Change<T> = T | [T, T];

export interface ParticleBurst {
  position: Readonly<Vec3>;
  /** How many. Default 1. */
  count?: number;
  /** How far from `position` they may start. Default 0. */
  jitter?: number;
  /** Shared velocity, in units per second. */
  velocity?: Readonly<Vec3>;
  /** Extra speed in a random direction, up to this much. Default 0. */
  spread?: number;
  /** Seconds, or the shortest and longest. Default 1. */
  life?: number | [number, number];
  /** Diameter in world units, constant or from birth to death. Default 0.2. */
  size?: Change<number>;
  /** Default white. A pair fades from the first color to the second. */
  color?: ColorInput;
  /** Color at death, if it changes. */
  endColor?: ColorInput;
  /** `0..1`, constant or from birth to death. Default `[1, 0]`. */
  opacity?: Change<number>;
}

const pair = <T>(value: Change<T>): [T, T] =>
  Array.isArray(value) ? (value as [T, T]) : [value, value];

/**
 * Soft round specks that fly, fade and expire on their own, advanced by
 * `engine.step`. All of one source's particles draw in one call.
 */
export class Particles {
  #destroyed = false;
  readonly #id: number;

  /** @internal */
  constructor(
    private readonly core: Core,
    {
      capacity = 500,
      gravity = [0, 0, 0],
      drag = 0,
      additive = false,
      glow = 0,
    }: ParticleOptions,
  ) {
    this.#id = core.create_particles(capacity, ...(gravity as Vec3), drag, additive, glow);
  }

  emit({
    position,
    count = 1,
    jitter = 0,
    velocity = [0, 0, 0],
    spread = 0,
    life = 1,
    size = 0.2,
    color = "#ffffff",
    endColor = color,
    opacity = [1, 0],
  }: ParticleBurst): void {
    const [startOpacity, endOpacity] = pair(opacity);
    this.core.emit_particles(
      this.#id,
      Float32Array.of(
        ...(position as Vec3),
        ...(velocity as Vec3),
        spread,
        jitter,
        count,
        ...pair(life),
        ...pair(size),
        ...parseColor(color),
        startOpacity,
        ...parseColor(endColor),
        endOpacity,
      ),
    );
  }

  /** How many are alive. */
  get count(): number {
    return this.core.particle_count(this.#id);
  }

  /** Removes every particle now. */
  clear(): void {
    this.core.clear_particles(this.#id);
  }

  destroy(): void {
    if (this.#destroyed) return;
    this.core.destroy_particles(this.#id);
    this.#destroyed = true;
  }
}
