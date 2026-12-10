import { SceneData, type Engine as Core } from "../wasm/bruin_wasm.js";
import type { Engine, PostProcessing, PostProcessingOptions } from "./engine.js";
import type { Entity } from "./entity.js";
import { read, referrer, type Model, type ModelSource, type ReadReference } from "./model.js";
import type { Material, MaterialOptions, Mesh, Texture, TextureOptions } from "./resources.js";

export interface LoadSceneOptions {
  /**
   * Where the files a scene refers to are found. Defaults to the scene's own
   * URL, so it is only needed when loading from memory.
   */
  baseUrl?: string | URL;
  /**
   * Used instead of fetching the files the scene and its models refer to. Paths
   * are relative to the scene file.
   */
  read?: ReadReference;
}

export interface SceneInstanceOptions {
  /**
   * Hangs the scene under this entity. Not possible for a scene with physics
   * bodies, which cannot have a parent.
   */
  parent?: Entity;
  /**
   * Replace the environment, camera and post-processing with those in the file,
   * where it has them. Default true; pass false to add the entities alone.
   */
  settings?: boolean;
}

export interface ExportSceneOptions {
  /** The scene's name, shown by tools. */
  name?: string;
  /**
   * What to save, each with its descendants. Default every entity. Leave out
   * what a scene file cannot hold, such as animated characters.
   */
  roots?: readonly Entity[];
  /** Where the textures go, relative to the scene file. Default `"textures"`. */
  textureFolder?: string;
  /** Save the camera as it is. Default true. */
  camera?: boolean;
}

/** A scene file and the files it refers to, for the caller to save. */
export interface SceneExport {
  /** The text of the `*.scene.json` file. */
  scene: string;
  /** Pictures to save, by their paths relative to the scene file. */
  files: Map<string, Blob>;
  /** What the file leaves out, such as physics. */
  warnings: string[];
}

/** What the engine reports about a parsed file that the browser has to act on. */
interface Description {
  textures: TextureDescription[];
  /** Material options, with each texture given as an index. */
  materials: Record<string, unknown>[];
  models: string[];
  meshCount: number;
  postProcessing: PostProcessingOptions | null;
}

interface TextureDescription {
  src: string;
  filter: "linear" | "nearest";
  wrap: NonNullable<TextureOptions["wrap"]>;
  colorSpace: "srgb" | "linear";
}

/** What the core reports it built. Handles of 0 are never used. */
interface Built {
  nodes: number[];
  roots: number[];
  spawned: {
    entity: number;
    mesh: number | null;
    material: number | null;
    visible: boolean;
    castShadow: boolean;
  }[];
  models: { entity: number; model: number; animator: number | null }[];
}

/** @internal A loaded scene's own resources. */
export interface SceneResources {
  textures: Texture[];
  models: Model[];
  meshes: Mesh[];
  materials: Material[];
}

const TEXTURE_OPTIONS = [
  "texture",
  "metallicRoughnessTexture",
  "normalTexture",
  "occlusionTexture",
  "emissiveTexture",
] as const;

/** One placed copy of a scene. */
export class SceneInstance {
  /** @internal */
  constructor(
    /**
     * The entity made for each entity in the file, in the file's order, parents
     * before their children.
     */
    readonly entities: readonly Entity[],
    /** Those with no parent in the file. */
    readonly roots: readonly Entity[],
  ) {}

  /** The first of the scene's entities with this name, searching its models too. */
  find(name: string): Entity | undefined {
    for (const entity of this.entities) {
      if (entity.alive && entity.name === name) return entity;
    }
    for (const root of this.roots) {
      const found = root.find(name);
      if (found) return found;
    }
    return undefined;
  }

  /** Destroys everything this copy added. Safe to call twice. */
  destroy(): void {
    for (const root of this.roots) root.destroy();
  }
}

/**
 * A loaded scene file. Place it with `instantiate`; copies share its meshes,
 * materials, textures and models.
 */
export class SceneAsset {
  #destroyed = false;

  /** @internal */
  constructor(
    private readonly engine: Engine,
    private readonly description: Description,
    private readonly resources: SceneResources,
    /** The core's record of the file. */
    private readonly asset: number,
  ) {}

  /** The models the file uses, in the order of their names. */
  get models(): readonly Model[] {
    return this.resources.models;
  }

  /** Parts of the scene's models that were skipped because they are not supported. */
  get warnings(): readonly string[] {
    return this.resources.models.flatMap((model) => [...model.warnings]);
  }

  get destroyed(): boolean {
    return this.#destroyed;
  }

  /** Builds the scene's entities, and by default applies its settings. */
  instantiate({ parent, settings = true }: SceneInstanceOptions = {}): SceneInstance {
    if (this.#destroyed) throw new Error("The scene has been destroyed");
    if (parent && !parent.alive) throw new Error("The parent entity has been destroyed");
    // Before building, so that a device that cannot do it leaves nothing behind.
    const post = this.description.postProcessing;
    if (settings && post) this.engine.setPostProcessing(post);
    const built = JSON.parse(
      this.engine.instantiateScene(this.asset, parent?.id ?? 0, settings),
    ) as Built;
    return this.engine.adoptScene(built, this.resources);
  }

  /** Frees the scene's resources. Existing instances lose their meshes. */
  destroy(): void {
    if (this.#destroyed) return;
    this.#destroyed = true;
    this.engine.destroySceneAsset(this.asset);
    release(this.resources);
  }
}

/** @internal */
export type BuiltScene = Built;

function release(resources: SceneResources): void {
  for (const list of Object.values(resources)) {
    for (const resource of list) resource.destroy();
  }
}

/** A path relative to a file, itself relative to the scene. */
function beside(file: string, path: string): string {
  const names = file.split("/").slice(0, -1);
  for (const part of path.split("/")) {
    if (part === "." || part === "") continue;
    if (part === ".." && names.length && names[names.length - 1] !== "..") names.pop();
    else names.push(part);
  }
  return names.join("/");
}

/** @internal */
export async function loadScene(
  engine: Engine,
  source: ModelSource,
  options: LoadSceneOptions,
): Promise<SceneAsset> {
  const { bytes, url } = await read(source);
  const base = options.baseUrl ? new URL(options.baseUrl, document.baseURI) : url;
  const referred = referrer(base, options.read);

  engine.assertAlive();
  const data = new SceneData(bytes);
  const resources: SceneResources = { textures: [], models: [], meshes: [], materials: [] };
  try {
    const description = JSON.parse(data.description()) as Description;

    const loadModel = async (uri: string) => {
      const { read: reader } = options;
      if (reader && !/^data:/i.test(uri)) {
        const path = decodeURIComponent(uri);
        // The model's own references are relative to the model.
        return engine.loadModel(await referred(uri), {
          read: (inner) => reader(beside(path, inner)),
        });
      }
      const whole = /^data:/i.test(uri) ? new URL(uri) : base && new URL(uri, base);
      if (!whole) {
        throw new Error(`The scene refers to the file "${uri}"; pass baseUrl to say where it is`);
      }
      return engine.loadModel(whole);
    };
    const loadTexture = async (texture: TextureDescription) =>
      engine.createTextureFromImage(await referred(texture.src), texture);

    // Wait for everything, even after a failure, so that nothing can be leaked.
    const models = description.models.map(loadModel);
    const textures = description.textures.map(loadTexture);
    await Promise.allSettled([...models, ...textures]);
    for (const [list, loading] of [
      [resources.models, models],
      [resources.textures, textures],
    ] as const) {
      for (const result of await Promise.allSettled(loading)) {
        if (result.status === "fulfilled") (list as unknown[]).push(result.value);
      }
    }
    await Promise.all([...models, ...textures]);
    engine.assertAlive();

    for (let i = 0; i < description.meshCount; i++) {
      resources.meshes.push(engine.createSceneMesh(data, i));
    }
    for (const described of description.materials) {
      const options = { ...described } as Record<string, unknown>;
      for (const name of TEXTURE_OPTIONS) {
        const index = options[name] as number | undefined;
        if (index !== undefined) options[name] = resources.textures[index]!;
      }
      resources.materials.push(engine.createMaterial(options as MaterialOptions));
    }
    const asset = engine.createSceneAsset(data, resources);
    return new SceneAsset(engine, description, resources, asset);
  } catch (error) {
    // A destroyed engine has already freed everything.
    if (!engine.destroyed) release(resources);
    throw error;
  } finally {
    data.free();
  }
}

/** A texture's picture as a PNG file. */
async function picture(core: Core, texture: number): Promise<Blob> {
  const [width, height] = core.texture_size(texture) as unknown as [number, number];
  const bitmap = core.texture_bitmap(texture);
  const pixels = bitmap ? undefined : core.texture_pixels(texture);
  const canvas = new OffscreenCanvas(width, height);
  const draw = canvas.getContext("2d")!;
  if (bitmap) draw.drawImage(bitmap, 0, 0);
  else {
    const data = new Uint8ClampedArray(pixels!);
    draw.putImageData(new ImageData(data, width, height), 0, 0);
  }
  return canvas.convertToBlob({ type: "image/png" });
}

/** @internal */
export async function exportScene(
  core: Core,
  post: Readonly<PostProcessing> | null,
  options: ExportSceneOptions,
): Promise<SceneExport> {
  const { name, roots, textureFolder = "textures", camera = true } = options;
  if (roots?.some((entity) => !entity.alive)) throw new Error("A root has been destroyed");
  // An empty list of roots means everything to the core, but nothing here.
  if (roots?.length === 0) throw new Error("There are no roots to save");
  // A file without a bloom section has the usual glow, so none is said as 0.
  const written = post && { ...post, bloom: post.bloom || { strength: 0 } };
  const saved = JSON.parse(
    core.export_scene(
      Uint32Array.from(roots ?? [], (entity) => entity.id),
      name,
      textureFolder,
      camera,
      written ? JSON.stringify(written) : undefined,
    ),
  ) as { scene: string; textures: [number, string][]; warnings: string[] };
  // Copied out of the engine before waiting, in case the game moves on.
  const pictures = saved.textures.map(
    async ([texture, path]) => [path, await picture(core, texture)] as const,
  );
  return {
    scene: saved.scene,
    files: new Map(await Promise.all(pictures)),
    warnings: saved.warnings,
  };
}
