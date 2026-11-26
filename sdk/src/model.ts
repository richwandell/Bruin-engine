import { ModelData, model_buffer_uris } from "../wasm/engine_wasm.js";
import type { Engine } from "./engine.js";
import type { Entity, EntityOptions } from "./entity.js";
import type { Quat, Vec3 } from "./math.js";
import type { Clip, Material, Mesh, Skin, Texture, TextureWrap } from "./resources.js";

/** A URL, or the contents of a `.glb` or `.gltf` file. A `File` is a `Blob`. */
export type ModelSource = string | URL | ArrayBuffer | Uint8Array | Blob;

export interface LoadModelOptions {
  /**
   * Where the files a model refers to are found. Defaults to the model's own
   * URL, so it is only needed when loading from memory.
   */
  baseUrl?: string | URL;
}

/** The space a model occupies at scale 1, relative to its origin. */
export interface ModelBounds {
  min: Vec3;
  max: Vec3;
  size: Vec3;
  center: Vec3;
}

/** As for `engine.spawn`, except that the model supplies meshes and materials. */
export type ModelInstanceOptions = Omit<EntityOptions, "mesh" | "material">;

/** What the engine reports about a parsed file. */
interface Description {
  meshCount: number;
  materials: MaterialDescription[];
  textures: { image: number; nearest: boolean; wrapS: TextureWrap; wrapT: TextureWrap }[];
  images: { uri: string | null; mimeType: string | null }[];
  nodes: {
    name: string;
    translation: Vec3;
    rotation: Quat;
    scale: Vec3;
    children: number[];
    primitives: { mesh: number; material: number }[];
    skin: number | null;
  }[];
  roots: number[];
  skins: { joints: number[] }[];
  animations: { name: string }[];
  bounds: [Vec3, Vec3];
  warnings: string[];
}

interface MaterialDescription {
  color: Vec3;
  opacity: number;
  emissive: Vec3;
  emissiveIntensity: number;
  metallic: number;
  roughness: number;
  unlit: boolean;
  doubleSided: boolean;
  transparent: boolean;
  alphaCutoff: number;
  baseColorTexture: number | null;
  metallicRoughnessTexture: number | null;
  normalTexture: number | null;
  normalScale: number;
  occlusionTexture: number | null;
  occlusionStrength: number;
  emissiveTexture: number | null;
}

interface Resources {
  meshes: Mesh[];
  materials: Material[];
  textures: Texture[];
  skins: Skin[];
  clips: Clip[];
}

/**
 * A loaded glTF model. Place copies of it in the scene with `instantiate`; they
 * all share its meshes, materials and textures.
 */
export class Model {
  #destroyed = false;

  /** @internal */
  constructor(
    private readonly engine: Engine,
    private readonly description: Description,
    private readonly resources: Resources,
  ) {}

  get bounds(): ModelBounds {
    const [min, max] = this.description.bounds;
    return {
      min: [...min],
      max: [...max],
      size: [max[0] - min[0], max[1] - min[1], max[2] - min[2]],
      center: [(min[0] + max[0]) / 2, (min[1] + max[1]) / 2, (min[2] + max[2]) / 2],
    };
  }

  /** The names of the animations, playable through `instance.animator`. */
  get animations(): string[] {
    return this.description.animations.map((animation) => animation.name);
  }

  /** Parts of the file that were skipped because they are not supported. */
  get warnings(): readonly string[] {
    return this.description.warnings;
  }

  /** Changing these affects every instance. */
  get materials(): readonly Material[] {
    return this.resources.materials;
  }

  get destroyed(): boolean {
    return this.#destroyed;
  }

  /**
   * Adds the model to the scene and returns its root entity. The file's nodes,
   * including bones, become descendants carrying their names, so
   * `root.find("Wheel")` works. A physics body goes on the root. If the model is
   * animated, the root has an `animator`.
   */
  instantiate(options: ModelInstanceOptions = {}): Entity {
    if (this.#destroyed) throw new Error("The model has been destroyed");
    const { nodes, roots } = this.description;
    const { meshes, materials, skins, clips } = this.resources;
    const { castShadow } = options;

    const root = this.engine.spawn(options);
    root.isModelRoot = true;
    try {
      const entities: Entity[] = [];
      const skinned: [Entity, number][] = [];
      const pending = roots.map((index): [number, Entity] => [index, root]).reverse();
      while (pending.length > 0) {
        const [index, parent] = pending.pop()!;
        const node = nodes[index]!;
        const entity = this.engine.spawn({
          name: node.name,
          parent,
          position: node.translation,
          rotation: node.rotation,
          scale: node.scale,
          castShadow,
        });
        entities[index] = entity;
        for (const { mesh, material } of node.primitives) {
          // An entity draws one mesh, so further primitives become children.
          const target =
            node.primitives.length === 1 ? entity : this.engine.spawn({ parent: entity, castShadow });
          target.mesh = meshes[mesh]!;
          target.material = materials[material]!;
          if (node.skin !== null) skinned.push([target, node.skin]);
        }
        for (let i = node.children.length - 1; i >= 0; i--) {
          pending.push([node.children[i]!, entity]);
        }
      }
      // Joints may come after the meshes they drive, so bind them last.
      for (const [entity, skin] of skinned) {
        const joints = this.description.skins[skin]!.joints.map((i) => entities[i]!);
        this.engine.bindSkin(entity, skins[skin]!, joints);
      }
      if (clips.length > 0) this.engine.createAnimator(root, entities, clips);
    } catch (error) {
      root.destroy();
      throw error;
    }
    return root;
  }

  /** Frees the model's resources. Existing instances lose their meshes. */
  destroy(): void {
    if (this.#destroyed) return;
    this.#destroyed = true;
    release(this.resources);
  }
}

function release(resources: Resources): void {
  for (const list of Object.values(resources)) {
    for (const resource of list) resource.destroy();
  }
}

/** @internal */
export async function loadModel(
  engine: Engine,
  source: ModelSource,
  options: LoadModelOptions,
): Promise<Model> {
  const { bytes, url } = await read(source);
  const base = options.baseUrl ? new URL(options.baseUrl, document.baseURI) : url;

  engine.assertAlive();
  const buffers = await Promise.all(
    model_buffer_uris(bytes).map(async (uri) => {
      const response = await fetchOk(resolve(uri, base));
      return new Uint8Array(await response.arrayBuffer());
    }),
  );
  engine.assertAlive();

  const resources: Resources = {
    meshes: [],
    materials: [],
    textures: [],
    skins: [],
    clips: [],
  };
  const parsed = new ModelData(bytes, buffers);
  let description: Description;
  const embedded: (Blob | undefined)[] = [];
  try {
    description = JSON.parse(parsed.description()) as Description;
    description.images.forEach((image, index) => {
      if (image.uri === null) {
        const data = parsed.image(index) as Uint8Array<ArrayBuffer>;
        embedded[index] = new Blob([data], { type: image.mimeType ?? "" });
      }
    });
    for (let i = 0; i < description.meshCount; i++) {
      resources.meshes.push(engine.createModelMesh(parsed, i));
    }
    for (let i = 0; i < description.skins.length; i++) {
      resources.skins.push(engine.createModelSkin(parsed, i));
    }
    description.animations.forEach(({ name }, i) => {
      resources.clips.push(engine.createModelClip(parsed, i, name));
    });
  } catch (error) {
    release(resources);
    throw error;
  } finally {
    parsed.free();
  }

  try {
    // One texture per glTF texture and color space it is used in.
    const blobs = new Map<number, Promise<Blob>>();
    const textures = new Map<string, Promise<Texture>>();

    const imageBlob = (index: number) => {
      let blob = blobs.get(index);
      if (!blob) {
        const { uri } = description.images[index]!;
        blob =
          uri === null
            ? Promise.resolve(embedded[index]!)
            : fetchOk(resolve(uri, base)).then((response) => response.blob());
        blobs.set(index, blob);
      }
      return blob;
    };

    const texture = (index: number | null, colorSpace: "srgb" | "linear") => {
      if (index === null) return Promise.resolve(null);
      const key = `${index}:${colorSpace}`;
      let created = textures.get(key);
      if (!created) {
        const { image, nearest, wrapS, wrapT } = description.textures[index]!;
        created = imageBlob(image).then((blob) =>
          engine.createTextureFromImage(blob, {
            filter: nearest ? "nearest" : "linear",
            wrap: [wrapS, wrapT],
            colorSpace,
          }),
        );
        textures.set(key, created);
      }
      return created;
    };

    const requested = Promise.all(
      description.materials.map((m) =>
        Promise.all([
          texture(m.baseColorTexture, "srgb"),
          texture(m.metallicRoughnessTexture, "linear"),
          texture(m.normalTexture, "linear"),
          texture(m.occlusionTexture, "linear"),
          texture(m.emissiveTexture, "srgb"),
        ]),
      ),
    );
    // Wait for every texture, even after a failure, so that none can be leaked.
    // `requested` may reject during the wait, so it needs a handler right away.
    const [settled] = await Promise.all([
      Promise.allSettled(textures.values()),
      requested.catch(() => undefined),
    ]);
    for (const result of settled) {
      if (result.status === "fulfilled") resources.textures.push(result.value);
    }
    const maps = await requested;
    engine.assertAlive();

    description.materials.forEach((m, i) => {
      const [base, metallicRoughness, normal, occlusion, emissive] = maps[i]!;
      resources.materials.push(
        engine.createMaterial({
          color: m.color,
          opacity: m.opacity,
          emissive: m.emissive,
          emissiveIntensity: m.emissiveIntensity,
          metallic: m.metallic,
          roughness: m.roughness,
          unlit: m.unlit,
          doubleSided: m.doubleSided,
          transparent: m.transparent,
          alphaCutoff: m.alphaCutoff,
          texture: base,
          metallicRoughnessTexture: metallicRoughness,
          normalTexture: normal,
          normalScale: m.normalScale,
          occlusionTexture: occlusion,
          occlusionStrength: m.occlusionStrength,
          emissiveTexture: emissive,
        }),
      );
    });
  } catch (error) {
    // A destroyed engine has already freed everything.
    if (!engine.destroyed) release(resources);
    throw error;
  }
  return new Model(engine, description, resources);
}

async function read(source: ModelSource): Promise<{ bytes: Uint8Array; url?: URL }> {
  if (typeof source === "string" || source instanceof URL) {
    const url = new URL(source, document.baseURI);
    const response = await fetchOk(url);
    return {
      bytes: new Uint8Array(await response.arrayBuffer()),
      // Relative files are resolved against wherever redirects ended up.
      url: response.url ? new URL(response.url) : url,
    };
  }
  if (source instanceof Blob) return { bytes: new Uint8Array(await source.arrayBuffer()) };
  return { bytes: new Uint8Array(source) };
}

/** Models may only refer to `data:` URIs and relative paths. */
function resolve(uri: string, base: URL | undefined): URL {
  if (/^data:/i.test(uri)) return new URL(uri);
  if (/^([a-z][a-z0-9+.-]*:|[/\\]{2})/i.test(uri)) {
    throw new Error(`The model refers to "${uri}"; only relative and data: URIs are loaded`);
  }
  if (!base) {
    throw new Error(`The model refers to the file "${uri}"; pass baseUrl to say where it is`);
  }
  return new URL(uri, base);
}

async function fetchOk(url: URL): Promise<Response> {
  const response = await fetch(url);
  if (!response.ok) {
    const name = url.protocol === "data:" ? "a data: URI" : url.href;
    throw new Error(`Could not load ${name}: HTTP ${response.status}`);
  }
  return response;
}
