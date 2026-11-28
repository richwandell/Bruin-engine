import type { Engine as Core } from "../wasm/bruin_wasm.js";
import { parseColor, type ColorInput, type Vec3 } from "./math.js";

export interface SunOptions {
  /** The direction the light travels in. */
  direction?: Readonly<Vec3>;
  color?: ColorInput;
  intensity?: number;
  shadows?: boolean;
  /**
   * Half width of the area around the view that receives shadows. Smaller
   * values give sharper shadows.
   */
  shadowExtent?: number;
}

export interface AmbientOptions {
  /** Light arriving from above. */
  sky?: ColorInput;
  /** Light arriving from below. */
  ground?: ColorInput;
  intensity?: number;
}

export interface FogOptions {
  /** Defaults to the sky's horizon color, or else the background. */
  color?: ColorInput;
  near: number;
  far: number;
}

export interface SkyOptions {
  /** Color overhead. */
  top?: ColorInput;
  horizon?: ColorInput;
  /** How cloudy, `0..1`. */
  clouds?: number;
}

export interface WindOptions {
  /** The way it blows over the ground, as `[x, z]`. */
  direction?: [number, number];
  /** 0 is calm, 1 a good breeze. */
  strength?: number;
}

const rgb = (color: ColorInput) => Float32Array.from(parseColor(color));
const optional = (color: ColorInput | undefined) => (color === undefined ? undefined : rgb(color));

/** Background, sky, global lights, wind and fog. */
export class Environment {
  /** @internal */
  constructor(private readonly core: Core) {}

  setBackground(color: ColorInput): this {
    this.core.set_background(...parseColor(color));
    return this;
  }

  /** A gradient sky with the sun and drifting clouds, or `null` for none. */
  setSky(sky: SkyOptions | null): this {
    if (sky) this.core.set_sky(optional(sky.top), optional(sky.horizon), sky.clouds);
    else this.core.clear_sky();
    return this;
  }

  /** Moves foliage, water waves and clouds. */
  setWind({ direction, strength }: WindOptions): this {
    this.core.set_wind(direction && Float32Array.from(direction), strength);
    return this;
  }

  get wind(): Required<WindOptions> {
    const [x, z, strength] = this.core.wind();
    return { direction: [x!, z!], strength: strength! };
  }

  /**
   * Foliage parts around this sphere, typically the player, and leaves between
   * it and the camera dissolve so that it stays in view. `null` turns it off.
   */
  setInteractor(position: Readonly<Vec3> | null, radius = 1): this {
    const [x, y, z] = position ?? [0, 0, 0];
    this.core.set_interactor(x, y, z, position ? radius : 0);
    return this;
  }

  /** The directional light, which casts the shadows. Set `intensity: 0` to turn it off. */
  setSun({ color, intensity, direction, shadows, shadowExtent }: SunOptions): this {
    this.core.set_sun(
      optional(color),
      intensity,
      direction && Float32Array.from(direction),
      shadows,
      shadowExtent,
    );
    return this;
  }

  setAmbient({ sky, ground, intensity }: AmbientOptions): this {
    this.core.set_ambient(optional(sky), optional(ground), intensity);
    return this;
  }

  /** Linear distance fog, or `null` for none. */
  setFog(fog: FogOptions | null): this {
    if (fog) this.core.set_fog(optional(fog.color), fog.near, fog.far);
    else this.core.clear_fog();
    return this;
  }
}
