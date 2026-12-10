// The 3D view: one engine drawing a scene or a model, with an editor's camera, a
// ground grid, selection, and play and stop.

import {
  Engine,
  MeshBuilder,
  type Entity,
  type Hand,
  type FogOptions,
  type Material,
  type Mesh,
  type Model,
  type ReadReference,
  type SceneAsset,
  type SceneInstance,
  type Vec3,
} from "bruin-engine";
import { Performer } from "./capture/performer.js";
import { loadTestHand, type TestHand } from "./capture/test-hand.js";

/** What a scene file holds, as far as the studio looks into it. */
export interface SceneDocumentEntity {
  name?: string;
  mesh?: string;
  material?: string;
  model?: string;
  light?: { color?: string | number[]; intensity?: number; range?: number };
  body?: { type?: string; mass?: number; shape: Record<string, unknown> };
  collider?: string;
  animation?: { clip: string; speed?: number; loop?: boolean };
  children?: SceneDocumentEntity[];
}

export interface SceneDocument {
  name?: string;
  environment?: Record<string, unknown>;
  postProcessing?: Record<string, unknown>;
  camera?: { position?: Vec3; target?: Vec3; fov?: number };
  textures?: Record<string, { src: string }>;
  materials?: Record<string, Record<string, unknown>>;
  meshes?: Record<string, Record<string, unknown> & { type: string }>;
  models?: Record<string, string>;
  entities?: SceneDocumentEntity[];
}

/** What the editor can open from a project: not the studio's own test hand. */
export type Opened = Exclude<Content, { kind: "hand" }>;

export type Content =
  | { kind: "scene"; asset: SceneAsset; instance: SceneInstance; document: SceneDocument }
  | { kind: "model"; model: Model; root: Entity }
  | { kind: "hand"; model: TestHand; hand: Hand };

/** Where the editor's camera is: turned about a target, some distance off. */
interface Orbit {
  yaw: number;
  pitch: number;
  distance: number;
  target: Vec3;
  fov: number;
}

const HOME: Orbit = { yaw: 0.6, pitch: 0.35, distance: 8, target: [0, 0.5, 0], fov: Math.PI / 4 };
const ACCENT = "#ff4f8b";

export class Viewport {
  engine: Engine | null = null;
  content: Content | null = null;
  selected: Entity | null = null;
  /** Physics and animation run while true. */
  playing = false;
  readonly performer = new Performer();

  onPick: (entity: Entity | null) => void = () => {};
  /** A few times a second, with what is being drawn. */
  onStats: (stats: { fps: number; entities: number; draws: number; triangles: number }) => void =
    () => {};

  #creating: Promise<Engine> | null = null;
  #request = 0;
  /** The pending frame. */
  #handle = 0;
  #orbit: Orbit = { ...HOME };
  #home: Orbit = { ...HOME };
  #gridOn = true;
  #fogOn = true;
  #grid: Entity | null = null;
  #gridSize = 0;
  #gridMaterials: Material[] = [];
  #gridMeshes: Mesh[] = [];
  #box: Entity | null = null;
  #frames = 0;
  #since = 0;

  constructor(private readonly canvas: HTMLCanvasElement) {
    this.#listen();
  }

  get gridVisible(): boolean {
    return this.#gridOn;
  }
  set gridVisible(on: boolean) {
    this.#gridOn = on;
    if (this.#grid?.alive) this.#grid.visible = on;
  }

  /** Whether the scene has fog to show. */
  get hasFog(): boolean {
    return this.content?.kind === "scene" && this.content.document.environment?.fog !== undefined;
  }

  /** Fog can be put aside to see a whole level from far off. */
  get fogVisible(): boolean {
    return this.#fogOn;
  }
  set fogVisible(on: boolean) {
    this.#fogOn = on;
    this.#applyFog();
  }

  #applyFog(): void {
    if (this.content?.kind !== "scene" || !this.hasFog) return;
    const fog = this.content.document.environment!.fog as FogOptions;
    this.engine?.environment.setFog(this.#fogOn ? fog : null);
  }

  /** The project's file being shown, if one is. */
  get opened(): Opened | null {
    return this.content?.kind === "hand" ? null : this.content;
  }

  async ready(): Promise<Engine> {
    this.#creating ??= Engine.create(this.canvas).then((engine) => {
      this.engine = engine;
      return engine;
    });
    return this.#creating;
  }

  /** Shows a scene file. `read` gets the files it refers to. */
  async showScene(bytes: Uint8Array, read: ReadReference, keepView = false): Promise<void> {
    const request = ++this.#request;
    const engine = await this.ready();
    const asset = await engine.loadScene(bytes, { read });
    if (request !== this.#request) return asset.destroy();
    const document = JSON.parse(new TextDecoder().decode(bytes)) as SceneDocument;
    const view = this.#orbit;
    this.clear();
    this.#neutralLight(engine);
    let instance: SceneInstance;
    try {
      instance = asset.instantiate();
    } catch (error) {
      asset.destroy();
      throw error;
    }
    this.content = { kind: "scene", asset, instance, document };
    this.#applyFog();
    // A floor would hide the grid, so scenes start without it.
    this.#home = this.#sceneView(engine, document);
    this.#orbit = keepView ? view : { ...this.#home };
    this.#makeHelpers(engine, 40);
    this.gridVisible = false;
    this.#run();
  }

  /** Shows a model from the bytes of a `.glb` or `.gltf` file. */
  async showModel(bytes: Uint8Array, read: ReadReference): Promise<void> {
    const request = ++this.#request;
    const engine = await this.ready();
    const model = await engine.loadModel(bytes, { read });
    if (request !== this.#request) return model.destroy();
    this.clear();
    this.#neutralLight(engine);
    const root = model.instantiate();
    this.content = { kind: "model", model, root };
    const { center, size, min } = model.bounds;
    const radius = Math.max(Math.hypot(...size) / 2, 1e-3);
    const fov = Math.PI / 6;
    this.#home = {
      yaw: 0.4,
      pitch: 0.15,
      fov,
      distance: (radius / Math.sin(fov / 2)) * 1.05,
      target: center,
    };
    this.#orbit = { ...this.#home };
    this.#makeHelpers(engine, radius * 8, min[1]);
    this.gridVisible = true;
    this.performer.attach(root);
    // Models move on their own; there is nothing else to simulate.
    this.playing = true;
    this.#run();
  }

  /** Shows the test hand, which `content.hand` poses. */
  async showHand(side: "left" | "right"): Promise<void> {
    const request = ++this.#request;
    const engine = await this.ready();
    if (request !== this.#request) return;
    const model = await loadTestHand(engine, side);
    if (request !== this.#request) return model.destroy();
    this.clear();
    this.#neutralLight(engine);
    const hand = engine.createHand(model.wrist);
    this.content = { kind: "hand", model, hand };
    this.#home = { yaw: 0, pitch: 0.1, distance: 1.7, target: [0, 0.2, 0], fov: 0.45 };
    this.#orbit = { ...this.#home };
    this.playing = true;
    this.#run();
  }

  /** Empties the view, and drops anything still loading. */
  clear(): void {
    this.#request++;
    this.pause();
    this.performer.attach(null);
    this.selected = null;
    this.playing = false;
    this.#box?.destroy();
    this.#grid?.destroy();
    this.#box = this.#grid = null;
    for (const resource of [...this.#gridMeshes, ...this.#gridMaterials]) resource.destroy();
    this.#gridMeshes = [];
    this.#gridMaterials = [];
    const content = this.content;
    this.content = null;
    if (content?.kind === "scene") {
      content.instance.destroy();
      content.asset.destroy();
    } else if (content?.kind === "hand") {
      content.hand.destroy();
      content.model.destroy();
    } else if (content) {
      content.root.destroy();
      content.model.destroy();
    }
    this.engine?.render();
  }

  /** Stops drawing, for when the view is hidden. */
  pause(): void {
    cancelAnimationFrame(this.#handle);
  }

  resume(): void {
    if (this.content) this.#run();
  }

  play(): void {
    if (this.content) this.playing = true;
  }

  /** Stops a scene and builds it afresh, as the file has it. */
  stop(): void {
    const content = this.content;
    if (content?.kind !== "scene" || !this.engine) return;
    this.playing = false;
    this.selected = null;
    content.instance.destroy();
    content.instance = content.asset.instantiate({ settings: false });
    this.engine.step(0);
  }

  select(entity: Entity | null): void {
    this.selected = entity?.alive ? entity : null;
  }

  /** Looks at an entity from here, or back at the whole view. */
  frame(entity: Entity | null = this.selected): void {
    const bounds = entity?.alive ? entity.bounds : null;
    if (!entity?.alive) {
      this.#orbit = { ...this.#home };
      return;
    }
    const target = bounds?.center ?? entity.worldPosition;
    const radius = bounds ? Math.max(Math.hypot(...bounds.size) / 2, 0.15) : 1;
    this.#orbit = {
      ...this.#orbit,
      target,
      distance: (radius / Math.sin(this.#orbit.fov / 2)) * 1.25,
    };
  }

  /** Back to the view it opened with: a scene's own camera. */
  home(): void {
    this.#orbit = { ...this.#home };
  }

  /** Looks at the performing model head on, while a camera or recording drives it. */
  faceOn(): void {
    this.#orbit = { ...this.#home, yaw: 0, pitch: 0, distance: this.#home.distance * 0.85 };
  }

  #run(): void {
    const engine = this.engine!;
    let last = performance.now();
    // The studio drives the loop itself: stopped means time stands still.
    const frame = () => {
      if (!this.content) return;
      const now = performance.now();
      const dt = Math.min((now - last) / 1000, 0.1);
      last = now;
      engine.step(this.playing ? dt : 0);
      this.performer.update();
      this.#aim(engine);
      this.#outline();
      engine.render();
      engine.input.endFrame();
      this.#count(engine, now);
      this.#handle = requestAnimationFrame(frame);
    };
    cancelAnimationFrame(this.#handle);
    this.#handle = requestAnimationFrame(frame);
  }

  #count(engine: Engine, now: number): void {
    this.#frames++;
    if (now - this.#since < 400) return;
    const stats = engine.stats;
    const helpers = (this.#grid?.alive ? 1 : 0) + (this.#box?.alive ? 13 : 0);
    this.onStats({
      fps: Math.round((this.#frames * 1000) / (now - this.#since)),
      entities: stats.entities - helpers,
      draws: stats.drawCalls,
      triangles: stats.triangles,
    });
    this.#frames = 0;
    this.#since = now;
  }

  #neutralLight(engine: Engine): void {
    engine.setPostProcessing(null);
    engine.environment
      .setBackground("#1a1723")
      .setSky(null)
      .setFog(null)
      .setSun({
        direction: [-0.5, -0.65, -0.55],
        color: "#fff4e6",
        intensity: 2.2,
        shadows: false,
        shadowExtent: 25,
      })
      .setAmbient({ sky: "#cfd8ee", ground: "#6b5f55", intensity: 0.8 });
  }

  /** The editor camera that matches a scene's own. */
  #sceneView(engine: Engine, document: SceneDocument): Orbit {
    const { camera } = document;
    if (!camera?.position) return { ...HOME, distance: 18, target: [0, 1, 0] };
    const position = engine.camera.position;
    const forward = engine.camera.forward;
    let target = camera.target;
    if (!target) {
      // Where the view meets the ground, or a little way ahead.
      const along = forward[1] < -0.05 ? Math.min(-position[1] / forward[1], 200) : 10;
      target = position.map((p, i) => p + forward[i]! * along) as Vec3;
    }
    const offset = position.map((p, i) => p - target[i]!) as Vec3;
    const distance = Math.max(Math.hypot(...offset), 0.1);
    return {
      target,
      distance,
      yaw: Math.atan2(offset[0], offset[2]),
      pitch: Math.asin(Math.max(-1, Math.min(1, offset[1] / distance))),
      fov: ((camera.fov ?? 60) * Math.PI) / 180,
    };
  }

  #aim(engine: Engine): void {
    const { yaw, pitch, distance, target, fov } = this.#orbit;
    engine.camera.setPerspective({
      fov,
      near: Math.max(distance / 200, 0.01),
      far: Math.max(distance * 20, 500),
    });
    engine.camera.position = [
      target[0] + distance * Math.sin(yaw) * Math.cos(pitch),
      target[1] + distance * Math.sin(pitch),
      target[2] + distance * Math.cos(yaw) * Math.cos(pitch),
    ];
    engine.camera.lookAt(target);
  }

  /** The ground grid and the box around the selection: the studio's own entities. */
  #makeHelpers(engine: Engine, extent: number, height = 0): void {
    // A round step, so there are about twenty lines each way.
    const rough = extent / 20;
    const power = 10 ** Math.floor(Math.log10(rough));
    const step = power * ([1, 2, 5, 10].find((m) => m * power >= rough) ?? 10);
    this.#gridSize = step * 10;
    const line = (color: string) => {
      const material = engine.createMaterial({ color, unlit: true });
      this.#gridMaterials.push(material);
      return material;
    };
    this.#grid = engine.spawn({ name: "studio grid" });
    const faint = new MeshBuilder();
    const strong = new MeshBuilder();
    const half = this.#gridSize;
    for (let i = -10; i <= 10; i++) {
      const at = i * step;
      const into = i % 5 === 0 ? strong : faint;
      const thick = step * (i === 0 ? 0.025 : 0.012);
      into.box([at, 0, 0], [thick, thick * 0.1, half * 2], "#ffffff");
      into.box([0, 0, at], [half * 2, thick * 0.1, thick], "#ffffff");
    }
    for (const [builder, color] of [[faint, "#332d45"], [strong, "#514769"]] as const) {
      const mesh = engine.createMesh(builder);
      this.#gridMeshes.push(mesh);
      engine.spawn({
        parent: this.#grid,
        mesh,
        material: line(color),
        position: [0, height, 0],
        castShadow: false,
      });
    }
    const edge = engine.createBox();
    this.#gridMeshes.push(edge);
    const glow = engine.createMaterial({ color: ACCENT, unlit: true });
    this.#gridMaterials.push(glow);
    this.#box = engine.spawn({ name: "studio selection", visible: false });
    for (let i = 0; i < 12; i++) {
      engine.spawn({ parent: this.#box, mesh: edge, material: glow, castShadow: false });
    }
  }

  /** Fits the selection's box around it, as thin bars along its twelve edges. */
  #outline(): void {
    const box = this.#box;
    if (!box?.alive) return;
    const bounds = this.selected?.alive ? this.selected.bounds : null;
    box.visible = bounds !== null;
    if (!bounds) return;
    const { min, max, size } = bounds;
    const thick = this.#orbit.distance * 0.0022;
    const bars = box.children;
    let next = 0;
    for (let axis = 0; axis < 3; axis++) {
      const [a, b] = [(axis + 1) % 3, (axis + 2) % 3];
      for (const [first, second] of [[0, 0], [0, 1], [1, 0], [1, 1]]) {
        const position: Vec3 = [0, 0, 0];
        position[axis] = (min[axis]! + max[axis]!) / 2;
        position[a!] = first ? max[a!]! : min[a!]!;
        position[b!] = second ? max[b!]! : min[b!]!;
        const scale: Vec3 = [thick, thick, thick];
        scale[axis] = size[axis]! + thick;
        const bar = bars[next++]!;
        bar.position = position;
        bar.scale = scale;
      }
    }
  }

  /** The scene's entity under a point, ignoring the studio's own. */
  #pick(x: number, y: number): Entity | null {
    const engine = this.engine;
    if (!engine || !this.content) return null;
    const shown = [this.#grid, this.#box].map((helper) => helper?.visible ?? false);
    if (this.#grid) this.#grid.visible = false;
    if (this.#box) this.#box.visible = false;
    const hit = engine.pick(x, y);
    if (this.#grid) this.#grid.visible = shown[0]!;
    if (this.#box) this.#box.visible = shown[1]!;
    return hit?.entity ?? null;
  }

  #listen(): void {
    const canvas = this.canvas;
    /** How far the pointer has gone since it was pressed on the view, if it was. */
    let travelled: number | null = null;
    canvas.addEventListener("contextmenu", (event) => event.preventDefault());
    canvas.addEventListener("pointerdown", (event) => {
      canvas.setPointerCapture(event.pointerId);
      travelled = 0;
    });
    canvas.addEventListener("pointermove", (event) => {
      if (travelled === null || !canvas.hasPointerCapture(event.pointerId)) return;
      travelled += Math.abs(event.movementX) + Math.abs(event.movementY);
      const o = this.#orbit;
      // Right or middle button, or Shift, slides the view; otherwise it turns.
      if (event.buttons & 6 || event.shiftKey) {
        const scale = (2 * o.distance * Math.tan(o.fov / 2)) / canvas.clientHeight;
        const right: Vec3 = [Math.cos(o.yaw), 0, -Math.sin(o.yaw)];
        const up: Vec3 = [
          -Math.sin(o.yaw) * Math.sin(o.pitch),
          Math.cos(o.pitch),
          -Math.cos(o.yaw) * Math.sin(o.pitch),
        ];
        o.target = o.target.map(
          (t, i) => t - right[i]! * event.movementX * scale + up[i]! * event.movementY * scale,
        ) as Vec3;
      } else {
        o.yaw -= event.movementX * 0.006;
        o.pitch = Math.min(Math.max(o.pitch + event.movementY * 0.006, -1.5), 1.5);
      }
    });
    canvas.addEventListener("pointerup", (event) => {
      const clicked = event.button === 0 && travelled !== null && travelled <= 4;
      travelled = null;
      if (!clicked) return;
      const box = canvas.getBoundingClientRect();
      this.onPick(this.#pick(event.clientX - box.left, event.clientY - box.top));
    });
    canvas.addEventListener(
      "wheel",
      (event) => {
        event.preventDefault();
        const o = this.#orbit;
        const zoomed = o.distance * Math.exp(event.deltaY * 0.001);
        o.distance = Math.min(Math.max(zoomed, 0.02), 2000);
      },
      { passive: false },
    );
  }
}
