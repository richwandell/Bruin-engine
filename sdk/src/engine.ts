import init, { Engine as Core, type InitInput, type ModelData } from "../wasm/engine_wasm.js";
import { Animator } from "./animation.js";
import { Camera } from "./camera.js";
import { CharacterController, type CharacterOptions } from "./controller.js";
import { Entity, type CollisionHandler, type EntityOptions } from "./entity.js";
import { Environment } from "./environment.js";
import { AimIK, LimbIK, type AimIKOptions, type LimbIKOptions } from "./ik.js";
import { Input } from "./input.js";
import type { Vec3 } from "./math.js";
import { loadModel, type LoadModelOptions, type Model, type ModelSource } from "./model.js";
import {
  Clip,
  Material,
  Mesh,
  Skin,
  Texture,
  textureArguments,
  type MaterialOptions,
  type TextureOptions,
} from "./resources.js";

export interface EngineOptions {
  /** Default true. */
  antialias?: boolean;
  /** Match the drawing buffer to the canvas's CSS size. Default true. */
  autoResize?: boolean;
  /** Caps the resolution on high density screens. Default 2. */
  maxPixelRatio?: number;
  /** Where to load the `.wasm` file from, if your bundler cannot resolve it. */
  wasmUrl?: InitInput;
}

export interface RayTracingOptions {
  /**
   * Rigid, solid geometry casts sharp sun shadows over any distance by tracing a
   * ray from every lit pixel. Skinned, swaying, cut-out and fading casters keep
   * using the shadow map. It costs much more GPU time. Default true.
   */
  shadows?: boolean;
}

export interface BloomOptions {
  /** How strong the glow is. Default 0.6. */
  strength?: number;
  /**
   * How bright reflected light must be before it glows, where about 1 is a
   * white surface in full sun. Emissive materials always glow. Default 1.2.
   */
  threshold?: number;
}

export interface PostProcessingOptions {
  /**
   * Light spilling from emissive materials, bright reflections, the sun and its
   * glitter on water. `false` for none. Default on.
   */
  bloom?: BloomOptions | false;
  /** 0 is gray and 1 unchanged. Default 1. */
  saturation?: number;
  /** 1 is unchanged. Default 1. */
  contrast?: number;
  /** Darkening toward the corners, `0..1`. Default 0. */
  vignette?: number;
}

/** Post-processing options with every default filled in. */
export interface PostProcessing {
  bloom: Required<BloomOptions> | false;
  saturation: number;
  contrast: number;
  vignette: number;
}

export interface Frame {
  /** Seconds since the previous frame, capped at 0.1. */
  dt: number;
  /** Seconds the loop has been running. */
  time: number;
  /** Frame counter starting at 0. */
  index: number;
}

export interface RenderStats {
  drawCalls: number;
  triangles: number;
  entities: number;
  /** Entities that rays can hit. 0 unless ray tracing. */
  tracedInstances: number;
  /** Their triangles, counting every instance. */
  tracedTriangles: number;
}

export interface RaycastOptions {
  maxDistance?: number;
  /** An entity the ray passes through, with its children. Typically the one casting it. */
  ignore?: Entity;
}

export interface RaycastHit {
  entity: Entity;
  distance: number;
  point: Vec3;
  normal: Vec3;
}

export interface MeshData {
  /** x, y, z per vertex. */
  positions: ArrayLike<number>;
  /** x, y, z per vertex. Computed when omitted. */
  normals?: ArrayLike<number>;
  /** u, v per vertex, with (0, 0) at the texture's top left. */
  uvs?: ArrayLike<number>;
  /** r, g, b, a per vertex in `0..1`, multiplied with the material's color. */
  colors?: ArrayLike<number>;
  /** How to read `colors`. Use `"linear"` when they are data. Default `"srgb"`. */
  colorSpace?: "srgb" | "linear";
  /** Counter-clockwise triangles. Vertices are used in order when omitted. */
  indices?: ArrayLike<number>;
}

export interface PixelData {
  width: number;
  height: number;
  /** RGBA bytes, top row first. `ImageData` works as is. */
  data: Uint8Array | Uint8ClampedArray;
}

let wasmReady: Promise<unknown> | undefined;

export class Engine {
  readonly camera: Camera;
  readonly environment: Environment;
  readonly input: Input;

  #core: Core;
  #entities = new Map<number, Entity>();
  /** Destroyed since physics last ran, kept so their "contact ended" events can be delivered. */
  #destroyedEntities = new Map<number, Entity>();
  #collisionHandlers = new Set<CollisionHandler>();
  #animators = new Map<number, Animator>();
  #gravity: Vec3 = [0, -9.81, 0];
  #rayTracing: Required<RayTracingOptions> | null = null;
  #postProcessing: PostProcessing | null = null;
  #frameRequest = 0;
  #contextLost = false;
  #destroyed = false;
  #resizeObserver?: ResizeObserver;
  #abort = new AbortController();

  /** Loads the wasm module and creates an engine drawing into `canvas`. */
  static async create(canvas: HTMLCanvasElement, options: EngineOptions = {}): Promise<Engine> {
    wasmReady ??= init(
      options.wasmUrl === undefined ? undefined : { module_or_path: options.wasmUrl },
    ).catch((error: unknown) => {
      wasmReady = undefined;
      throw error;
    });
    await wasmReady;
    return new Engine(canvas, options);
  }

  private constructor(
    readonly canvas: HTMLCanvasElement,
    options: EngineOptions,
  ) {
    this.#core = new Core(canvas, options.antialias ?? true);
    this.camera = new Camera(this.#core, canvas);
    this.environment = new Environment(this.#core);
    this.input = new Input(canvas);

    const { signal } = this.#abort;
    canvas.addEventListener(
      "webglcontextlost",
      (event) => {
        // Without this the browser never restores the context.
        event.preventDefault();
        this.#contextLost = true;
      },
      { signal },
    );
    canvas.addEventListener(
      "webglcontextrestored",
      () => {
        this.#core.restore_context();
        this.#contextLost = false;
      },
      { signal },
    );

    if (options.autoResize ?? true) {
      const resize = () => {
        const ratio = Math.min(window.devicePixelRatio || 1, options.maxPixelRatio ?? 2);
        const { clientWidth: width, clientHeight: height } = canvas;
        this.resize(Math.round(width * ratio), Math.round(height * ratio));
        // A canvas without a CSS size takes it from the buffer, which would
        // grow on every resize. Pin it to what it was.
        if (canvas.clientWidth !== width) canvas.style.width = `${width}px`;
        if (canvas.clientHeight !== height) canvas.style.height = `${height}px`;
      };
      this.#resizeObserver = new ResizeObserver(resize);
      this.#resizeObserver.observe(canvas);
      resize();
    }
  }

  // ----- meshes ------------------------------------------------------------

  createBox({ width = 1, height = 1, depth = 1 } = {}): Mesh {
    return this.#mesh(this.#core.create_cuboid(width, height, depth));
  }

  /** A flat rectangle in the XZ plane, facing up. */
  createPlane({ width = 10, depth = 10 } = {}): Mesh {
    return this.#mesh(this.#core.create_plane(width, depth));
  }

  createSphere({ radius = 0.5, segments = 32, rings = 16 } = {}): Mesh {
    return this.#mesh(this.#core.create_sphere(radius, segments, rings));
  }

  /** Set one radius to 0 for a cone. */
  createCylinder({ radiusTop = 0.5, radiusBottom = 0.5, height = 1, segments = 32 } = {}): Mesh {
    return this.#mesh(this.#core.create_cylinder(radiusTop, radiusBottom, height, segments));
  }

  /** A ring around the Y axis. */
  createTorus({ radius = 0.5, tube = 0.15, segments = 48, tubeSegments = 16 } = {}): Mesh {
    return this.#mesh(this.#core.create_torus(radius, tube, segments, tubeSegments));
  }

  /** Custom geometry. */
  createMesh({
    positions,
    normals = [],
    uvs = [],
    colors = [],
    colorSpace = "srgb",
    indices = [],
  }: MeshData): Mesh {
    // Uint32Array.from would silently wrap negative or fractional indices.
    for (let i = 0; i < indices.length; i++) {
      const index = indices[i]!;
      if (!Number.isInteger(index) || index < 0) throw new Error(`Invalid mesh index ${index}`);
    }
    return this.#mesh(
      this.#core.create_mesh(
        Float32Array.from(positions),
        Float32Array.from(normals),
        Float32Array.from(uvs),
        Float32Array.from(colors),
        Uint32Array.from(indices),
        colorSpace === "linear",
      ),
    );
  }

  /** @internal */
  createModelMesh(model: ModelData, index: number): Mesh {
    return this.#mesh(this.#core.create_model_mesh(model, index));
  }

  /** @internal */
  createModelSkin(model: ModelData, index: number): Skin {
    return new Skin(this.#core, this.#core.create_model_skin(model, index));
  }

  /** @internal */
  createModelClip(model: ModelData, index: number, name: string): Clip {
    return new Clip(this.#core, this.#core.create_model_clip(model, index), name);
  }

  /** @internal */
  bindSkin(entity: Entity, skin: Skin, joints: Entity[]): void {
    this.#core.set_skin(entity.id, skin.id, Uint32Array.from(joints, (joint) => joint.id));
  }

  /** @internal */
  createAnimator(root: Entity, targets: Entity[], clips: Clip[]): void {
    const id = this.#core.create_animator(
      root.id,
      Uint32Array.from(targets, (target) => target.id),
      Uint32Array.from(clips, (clip) => clip.id),
    );
    const animator = new Animator(this.#core, id, clips);
    this.#animators.set(id, animator);
    root.attachAnimator(animator);
  }

  #mesh(id: number): Mesh {
    return new Mesh(this.#core, id);
  }

  // ----- materials and textures --------------------------------------------

  createMaterial(options: MaterialOptions = {}): Material {
    return new Material(this.#core, options);
  }

  /**
   * How far a water material's surface is above its calm level at a point, in
   * deep water. Waves shrink in shallows by `clamp(depth / 1.5, 0.08, 1)`.
   */
  waterHeight(material: Material, x: number, z: number): number {
    return this.#core.water_height(material.id, x, z);
  }

  createTexture({ width, height, data }: PixelData, options: TextureOptions = {}): Texture {
    const bytes = new Uint8Array(data.buffer, data.byteOffset, data.byteLength);
    const id = this.#core.create_texture_from_pixels(
      width,
      height,
      bytes,
      ...textureArguments(options),
    );
    return new Texture(this.#core, id, options.colorSpace ?? "srgb");
  }

  /** From anything the browser can decode: an image, canvas, video frame or `Blob`. */
  async createTextureFromImage(
    source: ImageBitmapSource,
    options: TextureOptions = {},
  ): Promise<Texture> {
    const bitmap = await createImageBitmap(source, {
      premultiplyAlpha: "none",
      colorSpaceConversion: "none",
    });
    this.assertAlive();
    const id = this.#core.create_texture_from_bitmap(bitmap, ...textureArguments(options));
    return new Texture(this.#core, id, options.colorSpace ?? "srgb");
  }

  async loadTexture(url: string | URL, options: TextureOptions = {}): Promise<Texture> {
    const response = await fetch(url);
    if (!response.ok) throw new Error(`Could not load texture ${url}: HTTP ${response.status}`);
    return this.createTextureFromImage(await response.blob(), options);
  }

  // ----- models ------------------------------------------------------------

  /** Loads a glTF 2.0 model (`.glb` or `.gltf`). */
  loadModel(source: ModelSource, options: LoadModelOptions = {}): Promise<Model> {
    return loadModel(this, source, options);
  }

  // ----- inverse kinematics ------------------------------------------------

  /**
   * Makes the bone `end`, such as a hand or foot, reach for a target by bending
   * its parent and grandparent.
   */
  createLimbIK(end: Entity, options: LimbIKOptions = {}): LimbIK {
    const id = this.#core.create_limb_ik(end.id);
    try {
      const ik = new LimbIK(this.#core, id, options);
      if (options.pole) ik.pole = options.pole;
      return ik;
    } catch (error) {
      this.#core.destroy_ik(id);
      throw error;
    }
  }

  /** Turns a bone toward a target, for example a head to look at something. */
  createAimIK(bone: Entity, options: AimIKOptions = {}): AimIK {
    let model: Entity | null = bone;
    while (model && !model.isModelRoot) model = model.parent;
    const reference = options.relativeTo === undefined ? (model ?? bone) : options.relativeTo;
    const [x, y, z] = options.forward ?? (model ? [0, 0, 1] : [0, 0, -1]);
    const id = this.#core.create_aim_ik(bone.id, reference?.id ?? 0, x!, y!, z!);
    try {
      const ik = new AimIK(this.#core, id, options);
      if (options.maxAngle !== undefined) ik.maxAngle = options.maxAngle;
      return ik;
    } catch (error) {
      this.#core.destroy_ik(id);
      throw error;
    }
  }

  // ----- entities ----------------------------------------------------------

  spawn(options: EntityOptions = {}): Entity {
    const id = this.#core.spawn();
    const entity = new Entity(this.#core, (ids) => this.#forget(ids), id);
    this.#entities.set(id, entity);
    try {
      const { name, parent, mesh, material, position, rotation, euler, scale } = options;
      if (name !== undefined) entity.name = name;
      if (parent) entity.parent = parent;
      if (mesh) entity.mesh = mesh;
      if (material) entity.material = material;
      if (position) entity.position = position;
      if (rotation) entity.rotation = rotation;
      if (euler) entity.setEuler(...(euler as Vec3));
      if (scale !== undefined) entity.scale = scale;
      if (options.visible !== undefined) entity.visible = options.visible;
      if (options.castShadow !== undefined) entity.castShadow = options.castShadow;
      if (options.light) entity.setLight(options.light);
      if (options.body) entity.addBody(options.body);
      if (options.collider) entity.setCollider(options.collider);
    } catch (error) {
      entity.destroy();
      throw error;
    }
    return entity;
  }

  /** All live entities. */
  get entities(): IterableIterator<Entity> {
    return this.#entities.values();
  }

  /** The first live entity with this name. */
  find(name: string): Entity | undefined {
    for (const entity of this.#entities.values()) {
      if (entity.name === name) return entity;
    }
    return undefined;
  }

  #forget(ids: Uint32Array): void {
    for (const id of ids) {
      const entity = this.#entities.get(id);
      if (!entity) continue;
      if (entity.animator) this.#animators.delete(entity.animator.id);
      entity.markDestroyed();
      this.#entities.delete(id);
      this.#destroyedEntities.set(id, entity);
    }
  }

  // ----- physics and queries -----------------------------------------------

  get gravity(): Vec3 {
    return [...this.#gravity];
  }
  set gravity([x, y, z]: Readonly<Vec3>) {
    this.#core.set_gravity(x, y, z);
    this.#gravity = [x, y, z];
  }

  /** Called once per pair when two bodies start or stop touching. Returns an unsubscribe function. */
  onCollision(handler: CollisionHandler): () => void {
    this.#collisionHandlers.add(handler);
    return () => this.#collisionHandlers.delete(handler);
  }

  /** The nearest visible mesh along a ray, tested per triangle. */
  raycast(
    origin: Readonly<Vec3>,
    direction: Readonly<Vec3>,
    { maxDistance = Infinity, ignore }: RaycastOptions = {},
  ): RaycastHit | null {
    const r = this.#core.raycast(
      ...(origin as Vec3),
      ...(direction as Vec3),
      maxDistance,
      ignore?.alive ? ignore.id : 0,
    );
    return this.#hit(r);
  }

  #hit(r: Float64Array): RaycastHit | null {
    if (r.length === 0) return null;
    return {
      entity: this.#entities.get(r[0]!)!,
      distance: r[1]!,
      point: [r[2]!, r[3]!, r[4]!],
      normal: [r[5]!, r[6]!, r[7]!],
    };
  }

  /**
   * The nearest solid thing along a ray: colliders and bodies, but not sensors
   * or characters. Much cheaper than `raycast` on big scenes.
   */
  raycastColliders(
    origin: Readonly<Vec3>,
    direction: Readonly<Vec3>,
    { maxDistance = Infinity, ignore }: RaycastOptions = {},
  ): RaycastHit | null {
    const r = this.#core.raycast_colliders(
      ...(origin as Vec3),
      ...(direction as Vec3),
      maxDistance,
      ignore?.alive ? ignore.id : 0,
    );
    return this.#hit(r);
  }

  /** Controls an entity without a parent as a walking, jumping character. */
  createCharacter(entity: Entity, options: CharacterOptions = {}): CharacterController {
    const { radius = 0.4, height = 1.6, maxSlope = (50 * Math.PI) / 180 } = options;
    this.#core.create_character(
      entity.id,
      radius,
      height,
      maxSlope,
      options.snapDistance ?? radius,
      options.stepHeight ?? radius * 0.8,
      options.mass ?? 4,
    );
    return new CharacterController(this.#core, (id) => this.#entities.get(id), entity);
  }

  /** Seconds simulated, which drives wind and water. */
  get time(): number {
    return this.#core.time();
  }

  /** What is under a point in CSS pixels, such as `engine.input.mouse`. */
  pick(x: number, y: number, options?: RaycastOptions): RaycastHit | null {
    const ray = this.camera.screenRay(x, y);
    return this.raycast(ray.origin, ray.direction, options);
  }

  // ----- post-processing ---------------------------------------------------

  /**
   * Turns screen effects on, or off with `null` (the default). May be called at
   * any time. Throws if the device cannot render to high range textures, leaving
   * the engine as it was.
   */
  setPostProcessing(options: PostProcessingOptions | null): void {
    const settings: PostProcessing | null = options && {
      bloom: options.bloom !== false && {
        strength: options.bloom?.strength ?? 0.6,
        threshold: options.bloom?.threshold ?? 1.2,
      },
      saturation: options.saturation ?? 1,
      contrast: options.contrast ?? 1,
      vignette: options.vignette ?? 0,
    };
    const bloom = settings?.bloom || { strength: 0, threshold: 0 };
    this.#core.set_post_processing(
      settings !== null,
      bloom.strength,
      bloom.threshold,
      settings?.saturation ?? 1,
      settings?.contrast ?? 1,
      settings?.vignette ?? 0,
    );
    this.#postProcessing = settings;
  }

  get postProcessing(): Readonly<PostProcessing> | null {
    return this.#postProcessing;
  }

  // ----- ray tracing -------------------------------------------------------

  /**
   * Turns ray traced effects on, or off with `null` (the default). May be
   * changed at any time. The sun's `shadows` setting still applies.
   */
  setRayTracing(options: RayTracingOptions | null): void {
    const settings = options && { shadows: options.shadows ?? true };
    this.#core.set_ray_traced_shadows(settings?.shadows ?? false);
    this.#rayTracing = settings;
  }

  get rayTracing(): Readonly<Required<RayTracingOptions>> | null {
    return this.#rayTracing;
  }

  // ----- frame loop --------------------------------------------------------

  /**
   * Starts the game loop. Each frame calls `update`, advances animation, physics
   * and IK, delivers events and renders. If a callback throws, the loop stops.
   */
  run(update?: (frame: Frame) => void): void {
    this.stop();
    let last: number | undefined;
    let time = 0;
    let index = 0;
    const tick = (now: number) => {
      // Requested first, so that `stop()` inside a callback cancels it.
      this.#frameRequest = requestAnimationFrame(tick);
      if (this.#contextLost) return;
      const dt = last === undefined ? 0 : Math.min(Math.max(now - last, 0) / 1000, 0.1);
      last = now;
      time += dt;
      try {
        update?.({ dt, time, index: index++ });
        if (this.#destroyed) return;
        this.step(dt);
        if (this.#destroyed) return;
        this.render();
      } catch (error) {
        this.stop();
        throw error;
      } finally {
        this.input.endFrame();
      }
    };
    this.#frameRequest = requestAnimationFrame(tick);
  }

  stop(): void {
    cancelAnimationFrame(this.#frameRequest);
    this.#frameRequest = 0;
  }

  /**
   * Advances animation, physics and IK, then delivers events. For custom loops;
   * `run` does this.
   */
  step(dt: number): void {
    this.#simulate(dt);
    if (this.#destroyed) return;
    const finished = this.#core.take_finished();
    for (let i = 0; i < finished.length; i += 2) {
      if (this.#destroyed) return;
      this.#animators.get(finished[i]!)?.finished(finished[i + 1]!);
    }
  }

  #simulate(dt: number): void {
    // A short frame may only accumulate time, reporting nothing yet.
    if (!this.#core.will_simulate(dt)) {
      this.#core.step(dt);
      return;
    }
    // Anything destroyed from here on, including by a handler below, ends its
    // contacts in a later step, so it goes into a fresh map.
    const retiring = this.#destroyedEntities;
    this.#destroyedEntities = new Map();
    const lookup = (id: number) =>
      this.#entities.get(id) ?? retiring.get(id) ?? this.#destroyedEntities.get(id);

    const events = this.#core.step(dt);
    for (let i = 0; i < events.length; i += 3) {
      if (this.#destroyed) return;
      const a = lookup(events[i]!);
      const b = lookup(events[i + 1]!);
      const started = events[i + 2] === 1;
      // A handler earlier in this batch may have destroyed either entity.
      if (!a || !b || (started && !(a.alive && b.alive))) continue;
      if (!a.alive && !b.alive) continue;
      for (const handler of [...this.#collisionHandlers]) {
        handler({ entity: a, other: b, started });
      }
      this.#notify(a, b, started);
      this.#notify(b, a, started);
    }
  }

  #notify(entity: Entity, other: Entity, started: boolean): void {
    for (const handler of [...entity.collisionHandlers]) {
      if (!entity.alive || (started && !other.alive)) return;
      handler({ entity, other, started });
    }
  }

  /** Draws the current state. For custom loops; `run` does this. */
  render(): void {
    this.#core.render();
  }

  /** Sets the drawing buffer size in device pixels. Only needed without `autoResize`. */
  resize(width: number, height: number): void {
    this.#core.resize(width, height);
  }

  /** Counts for the last rendered frame. */
  get stats(): RenderStats {
    const [drawCalls, triangles, entities, tracedInstances, tracedTriangles] = this.#core.stats();
    return {
      drawCalls: drawCalls!,
      triangles: triangles!,
      entities: entities!,
      tracedInstances: tracedInstances!,
      tracedTriangles: tracedTriangles!,
    };
  }

  get destroyed(): boolean {
    return this.#destroyed;
  }

  /** @internal */
  assertAlive(): void {
    if (this.#destroyed) throw new Error("The engine has been destroyed");
  }

  /** Stops the loop, removes event listeners and frees the wasm engine. */
  destroy(): void {
    if (this.#destroyed) return;
    this.#destroyed = true;
    this.stop();
    this.#abort.abort();
    this.#resizeObserver?.disconnect();
    this.input.dispose();
    for (const entity of this.#entities.values()) entity.markDestroyed();
    this.#entities.clear();
    this.#destroyedEntities.clear();
    this.#collisionHandlers.clear();
    this.#animators.clear();
    this.#core.free();
  }
}
