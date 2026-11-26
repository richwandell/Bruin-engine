import type { Engine as Core } from "../wasm/engine_wasm.js";
import { parseColor, type ColorInput, type Vec2 } from "./math.js";

abstract class Resource {
  #destroyed = false;

  /** @internal */
  constructor(readonly id: number) {}

  get destroyed(): boolean {
    return this.#destroyed;
  }

  /** Frees the resource. Anything still using it falls back to having none. */
  destroy(): void {
    if (this.#destroyed) return;
    this.release();
    this.#destroyed = true;
  }

  protected abstract release(): void;
}

/** Geometry that any number of entities can share. */
export class Mesh extends Resource {
  /** @internal */
  constructor(
    private readonly core: Core,
    id: number,
  ) {
    super(id);
  }

  protected release(): void {
    this.core.destroy_mesh(this.id);
  }
}

/** @internal A model's joint bind data. */
export class Skin extends Resource {
  constructor(
    private readonly core: Core,
    id: number,
  ) {
    super(id);
  }

  protected release(): void {
    this.core.destroy_skin(this.id);
  }
}

/** @internal One of a model's animations. */
export class Clip extends Resource {
  constructor(
    private readonly core: Core,
    id: number,
    readonly name: string,
  ) {
    super(id);
  }

  protected release(): void {
    this.core.destroy_clip(this.id);
  }
}

export type TextureWrap = "repeat" | "clamp" | "mirror";

export interface TextureOptions {
  /** `"nearest"` keeps pixel art crisp. Default `"linear"`. */
  filter?: "linear" | "nearest";
  /** Behaviour outside `0..1` UVs, for both axes or as `[u, v]`. Default `"repeat"`. */
  wrap?: TextureWrap | [TextureWrap, TextureWrap];
  /**
   * `"srgb"` (the default) for pictures: color and emissive maps. `"linear"`
   * for data: normal, metallic-roughness and occlusion maps.
   */
  colorSpace?: "srgb" | "linear";
}

const WRAP_CODES = { repeat: 0, clamp: 1, mirror: 2 } as const;

/** @internal The arguments the wasm texture constructors share. */
export function textureArguments({
  filter = "linear",
  wrap = "repeat",
  colorSpace = "srgb",
}: TextureOptions): [boolean, number, number, boolean] {
  const [u, v] = typeof wrap === "string" ? [wrap, wrap] : wrap;
  return [filter === "nearest", WRAP_CODES[u], WRAP_CODES[v], colorSpace === "srgb"];
}

export class Texture extends Resource {
  /** @internal */
  constructor(
    private readonly core: Core,
    id: number,
    readonly colorSpace: "srgb" | "linear",
  ) {
    super(id);
  }

  protected release(): void {
    this.core.destroy_texture(this.id);
  }
}

/** Ground that blends four tiling textures, chosen by the mesh's vertex colors. */
export interface TerrainOptions {
  /**
   * Textures for grass, rock, sand and dirt, weighted by vertex red, green,
   * blue and alpha. Rock is projected from three sides, so cliffs look right.
   * Pass vertex colors with `colorSpace: "linear"`.
   */
  layers: [Texture, Texture, Texture, Texture];
  /** Texture repeats per world unit. Default 0.25. */
  scale?: number;
  /**
   * Relief and gloss for each layer, in the same order: a tangent space normal
   * with +Y up in red, green and blue, and roughness in alpha. They need
   * `"linear"` textures. The material's `normalScale` sets the strength of the
   * relief. Without them the ground is smooth and matte.
   */
  surfaces?: [Texture, Texture, Texture, Texture];
  /**
   * Darkens and glosses the ground around a water level, as on a shore: fully
   * at `level`, fading out `reach` above it. Default `reach` 0.6.
   */
  wet?: { level: number; reach?: number };
}

/**
 * Water with waves that follow the wind, sky reflections and foam on the shore.
 * Give the mesh vertex colors (`colorSpace: "linear"`) with the water's depth
 * divided by 8 in red.
 */
export interface WaterOptions {
  shallow?: ColorInput;
  deep?: ColorInput;
  /** Roughly how high waves rise in a good wind. Default 0.35. */
  waveHeight?: number;
  /** `0..1`. Default 0.8. */
  foam?: number;
}

export interface MaterialOptions {
  color?: ColorInput;
  /** `0..1`. Values below 1 make the material transparent. */
  opacity?: number;
  emissive?: ColorInput;
  emissiveIntensity?: number;
  /** `0..1` */
  metallic?: number;
  /** `0..1` */
  roughness?: number;
  /** Ignore lighting and show the color as is. */
  unlit?: boolean;
  doubleSided?: boolean;
  /** Force alpha blending, for example for a texture with transparency. */
  transparent?: boolean;
  /** Multiplied with `color`. */
  texture?: Texture | null;
  /** How many times the textures repeat across the mesh's UVs. */
  textureRepeat?: Vec2;
  /**
   * Roughness in green, metallic in blue, multiplied with those values. Needs a
   * `"linear"` texture.
   */
  metallicRoughnessTexture?: Texture | null;
  /** Tangent space normals with +Y up. Needs a `"linear"` texture. */
  normalTexture?: Texture | null;
  /** Strength of the normal map. Default 1. */
  normalScale?: number;
  /** Darkens ambient light by the red channel. Needs a `"linear"` texture. */
  occlusionTexture?: Texture | null;
  /** `0..1`. Default 1. */
  occlusionStrength?: number;
  /** Multiplied with `emissive`, which therefore must not be black. */
  emissiveTexture?: Texture | null;
  /**
   * Cut-out transparency: pixels with less alpha than this are not drawn.
   * Default 0, which is off.
   */
  alphaCutoff?: number;
  /**
   * Makes the material foliage that bends in the wind, by about this distance.
   * Vertex alpha is how much each vertex moves: 0 at the root, 1 at the tip.
   */
  sway?: number;
  /** Dissolve away and stop drawing beyond this distance. 0, the default, never. */
  fadeDistance?: number;
  terrain?: TerrainOptions;
  water?: WaterOptions;
}

/** In the order of the engine's texture slots. */
const MAPS = [
  { option: "texture", linear: false },
  { option: "metallicRoughnessTexture", linear: true },
  { option: "normalTexture", linear: true },
  { option: "occlusionTexture", linear: true },
  { option: "emissiveTexture", linear: false },
] as const;

export class Material extends Resource {
  #options: MaterialOptions = {
    color: "#ffffff",
    opacity: 1,
    emissive: "#000000",
    emissiveIntensity: 1,
    metallic: 0,
    roughness: 0.6,
    unlit: false,
    doubleSided: false,
    texture: null,
    textureRepeat: [1, 1],
    metallicRoughnessTexture: null,
    normalTexture: null,
    normalScale: 1,
    occlusionTexture: null,
    occlusionStrength: 1,
    emissiveTexture: null,
    alphaCutoff: 0,
    sway: 0,
    fadeDistance: 0,
  };

  /** @internal */
  constructor(
    private readonly core: Core,
    options: MaterialOptions,
  ) {
    super(core.create_material());
    try {
      this.set(options);
    } catch (error) {
      core.destroy_material(this.id);
      throw error;
    }
  }

  get options(): Readonly<MaterialOptions> {
    return this.#options;
  }

  /** Changes the given properties, leaving the rest as they are. */
  set(changes: MaterialOptions): this {
    const o = { ...this.#options, ...changes };
    const color = parseColor(o.color!);
    const emissive = parseColor(o.emissive!);
    // Check everything before changing anything.
    for (const { option, linear } of MAPS) {
      if (linear && o[option]?.colorSpace === "srgb") {
        throw new Error(`${option} needs a texture created with colorSpace: "linear"`);
      }
    }

    if (o.terrain?.surfaces?.some((t) => t.colorSpace === "srgb")) {
      throw new Error('terrain.surfaces need textures created with colorSpace: "linear"');
    }

    this.core.set_material_color(this.id, ...color, o.opacity!);
    this.core.set_material_emissive(this.id, ...emissive, o.emissiveIntensity!);
    this.core.set_material_surface(this.id, o.metallic!, o.roughness!);
    this.core.set_material_flags(
      this.id,
      o.unlit!,
      o.doubleSided!,
      o.transparent ?? o.opacity! < 1,
    );
    MAPS.forEach(({ option }, slot) => {
      const texture = o[option];
      const id = texture && !texture.destroyed ? texture.id : 0;
      this.core.set_material_texture(this.id, slot, id);
    });
    this.core.set_material_maps(
      this.id,
      ...o.textureRepeat!,
      o.normalScale!,
      o.occlusionStrength!,
      o.alphaCutoff!,
    );
    this.core.set_material_foliage(this.id, o.sway!, o.fadeDistance!);
    if (o.terrain) {
      const { layers, surfaces = [], scale = 0.25, wet } = o.terrain;
      const ids = (textures: Texture[]) =>
        Uint32Array.from(textures, (t) => (t.destroyed ? 0 : t.id));
      this.core.set_material_terrain(
        this.id,
        ids(layers),
        ids(surfaces),
        scale,
        wet?.level ?? 0,
        wet ? (wet.reach ?? 0.6) : 0,
      );
    }
    if (o.water) {
      const { shallow = "#3fb9b4", deep = "#0c4a75", waveHeight = 0.35, foam = 0.8 } = o.water;
      this.core.set_material_water(
        this.id,
        ...parseColor(shallow),
        ...parseColor(deep),
        waveHeight,
        foam,
      );
    }
    this.#options = o;
    return this;
  }

  protected release(): void {
    this.core.destroy_material(this.id);
  }
}
