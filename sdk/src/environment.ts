import type { Engine as Core } from "../wasm/engine_wasm.js";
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

/** Background, sky, global lights, wind and fog. */
export class Environment {
  #background: ColorInput = "#14171f";
  #fog: FogOptions | null = null;
  #sun: Required<SunOptions> = {
    direction: [-0.4, -1, -0.3],
    color: "#ffffff",
    intensity: 1,
    shadows: true,
    shadowExtent: 25,
  };
  #ambient: Required<AmbientOptions> = {
    sky: "#bfd1f2",
    ground: "#594d40",
    intensity: 0.5,
  };

  #sky: SkyOptions | null = null;
  #wind: Required<WindOptions> = { direction: [0.8, 0.6], strength: 0.5 };

  /** @internal */
  constructor(private readonly core: Core) {
    this.setBackground(this.#background);
    this.setSun({});
    this.setAmbient({});
  }

  setBackground(color: ColorInput): this {
    this.core.set_background(...parseColor(color));
    this.#background = color;
    // Fog without its own color follows the background.
    if (this.#fog) this.setFog(this.#fog);
    return this;
  }

  /** A gradient sky with the sun and drifting clouds, or `null` for none. */
  setSky(sky: SkyOptions | null): this {
    if (sky) {
      const { top = "#3f7fd9", horizon = "#bfe3f5", clouds = 0.5 } = sky;
      this.core.set_sky(...parseColor(top), ...parseColor(horizon), clouds);
    } else {
      this.core.clear_sky();
    }
    this.#sky = sky;
    // Fog without its own color matches the horizon.
    if (this.#fog) this.setFog(this.#fog);
    return this;
  }

  /** Moves foliage, water waves and clouds. */
  setWind(changes: WindOptions): this {
    const wind = { ...this.#wind, ...changes };
    this.core.set_wind(wind.direction[0], wind.direction[1], wind.strength);
    this.#wind = wind;
    return this;
  }

  get wind(): Required<WindOptions> {
    return { direction: [...this.#wind.direction], strength: this.#wind.strength };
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
  setSun(changes: SunOptions): this {
    const sun = { ...this.#sun, ...changes };
    this.core.set_sun_light(...parseColor(sun.color), sun.intensity);
    this.core.set_sun_direction(...(sun.direction as Vec3));
    this.core.set_sun_shadows(sun.shadows, sun.shadowExtent);
    this.#sun = sun;
    return this;
  }

  setAmbient(changes: AmbientOptions): this {
    const ambient = { ...this.#ambient, ...changes };
    this.core.set_ambient(
      ...parseColor(ambient.sky),
      ...parseColor(ambient.ground),
      ambient.intensity,
    );
    this.#ambient = ambient;
    return this;
  }

  /** Linear distance fog, or `null` for none. */
  setFog(fog: FogOptions | null): this {
    if (fog) {
      const horizon = this.#sky ? (this.#sky.horizon ?? "#bfe3f5") : undefined;
      const color = fog.color ?? horizon ?? this.#background;
      this.core.set_fog(...parseColor(color), fog.near, fog.far);
    } else {
      this.core.clear_fog();
    }
    this.#fog = fog;
    return this;
  }
}
