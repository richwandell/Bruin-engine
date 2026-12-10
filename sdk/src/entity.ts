import type { Engine as Core } from "../wasm/bruin_wasm.js";
import {
  FacePerformance,
  type FaceCapture,
  type FaceOptions,
  type FaceSample,
  type PlayFaceOptions,
} from "./face.js";
import type { FaceSounds } from "./face-sound.js";
import type { Animator } from "./animation.js";
import { parseColor, type ColorInput, type Quat, type Vec3 } from "./math.js";
import type { Material, Mesh } from "./resources.js";

/** A box along the world's axes. */
export interface Bounds {
  min: Vec3;
  max: Vec3;
  size: Vec3;
  center: Vec3;
}

export type ShapeOptions =
  | { type: "sphere"; radius: number }
  /** `size` is the full width, height and depth. */
  | { type: "box"; size: Readonly<Vec3> }
  /** Upright. `height` includes the round ends. */
  | { type: "capsule"; radius: number; height: number }
  /** Upright. */
  | { type: "cylinder"; radius: number; height: number }
  /** The tightest convex shape around a mesh, such as a rock. */
  | { type: "convexHull"; mesh: Mesh }
  /** A mesh's exact triangles. For static and kinematic bodies only. */
  | { type: "mesh"; mesh: Mesh };

export interface BodyOptions {
  /** Default `"dynamic"`. */
  type?: "static" | "dynamic" | "kinematic";
  /**
   * Dimensions are in world units: the entity's scale applies only to the
   * `convexHull` and `mesh` shapes.
   */
  shape: ShapeOptions;
  /** Default 1. */
  mass?: number;
  /** Bounciness, `0..1`. Default 0. */
  restitution?: number;
  /** Default 0.5. */
  friction?: number;
  /** Default 1. */
  gravityScale?: number;
  /** Report collisions without blocking anything. */
  sensor?: boolean;
  /** Keep a dynamic body from rotating. */
  lockRotation?: boolean;
  /** Stop fast bodies passing through thin things. Default true. */
  ccd?: boolean;
  /** Slows movement over time. Default 0. */
  linearDamping?: number;
  /** Slows spinning over time. Default 0. */
  angularDamping?: number;
  velocity?: Readonly<Vec3>;
  /** Radians per second about each axis. */
  angularVelocity?: Readonly<Vec3>;
}

export interface PointLightOptions {
  color?: ColorInput;
  /** Default 8. */
  intensity?: number;
  /** Distance at which the light fades out completely. Default 10. */
  range?: number;
}

export interface EntityOptions {
  name?: string;
  parent?: Entity;
  mesh?: Mesh;
  material?: Material;
  position?: Readonly<Vec3>;
  rotation?: Readonly<Quat>;
  /** Alternative to `rotation`: radians about X, Y and Z. */
  euler?: Readonly<Vec3>;
  scale?: Readonly<Vec3> | number;
  visible?: boolean;
  castShadow?: boolean;
  light?: PointLightOptions;
  body?: BodyOptions;
  /** See `entity.setCollider`. */
  collider?: Mesh;
}

export interface Collision {
  /** The entity whose handler is being called. */
  entity: Entity;
  /** May already be destroyed when `started` is false. */
  other: Entity;
  /** True when contact begins, false when it ends. */
  started: boolean;
}

export type CollisionHandler = (collision: Collision) => void;

const BODY_TYPES = { static: 0, dynamic: 1, kinematic: 2 } as const;
const SHAPE_TYPES = {
  sphere: 0,
  box: 1,
  capsule: 2,
  cylinder: 3,
  convexHull: 4,
  mesh: 5,
} as const;

/**
 * An object in the scene. Create one with `engine.spawn()`.
 *
 * Vector getters return copies: assign a new value (`e.position = [1, 2, 3]`)
 * instead of mutating the returned array. Using a destroyed entity throws.
 */
export class Entity {
  /** Free for your game to use. */
  readonly userData: Record<string, unknown> = {};

  #mesh: Mesh | null = null;
  #material: Material | null = null;
  // Copies of what the core holds, still readable once the entity is gone.
  #name = "";
  #visible = true;
  #castShadow = true;
  #alive = true;
  #animator: Animator | null = null;
  /** @internal */
  readonly collisionHandlers = new Set<CollisionHandler>();

  /** @internal */
  constructor(
    private readonly core: Core,
    private readonly onDestroy: (ids: Uint32Array) => void,
    private readonly lookup: (id: number) => Entity | undefined,
    /** Every entity's performances, by their core ids. */
    private readonly faces: Map<number, FacePerformance>,
    private readonly sounds: FaceSounds,
    readonly id: number,
  ) {}

  /** For finding it again with `find`. Need not be unique. */
  get name(): string {
    return this.#name;
  }
  set name(name: string) {
    if (this.#alive) this.core.set_entity_name(this.id, name);
    this.#name = name;
  }

  /** @internal Takes note of what the core set up, as for a model instance. */
  adopt(
    mesh: Mesh | null,
    material: Material | null,
    castShadow: boolean,
    visible = true,
  ): void {
    this.#visible = visible;
    this.#name = this.core.entity_name(this.id);
    this.#mesh = mesh;
    this.#material = material;
    this.#castShadow = castShadow;
  }

  get alive(): boolean {
    return this.#alive;
  }

  /** Plays animations. Set on the root of an instance of an animated model. */
  get animator(): Animator | null {
    return this.#animator;
  }

  /** @internal */
  attachAnimator(animator: Animator): void {
    this.#animator = animator;
  }

  // ----- transform ---------------------------------------------------------

  /** Relative to the parent. */
  get position(): Vec3 {
    return toVec3(this.core.position(this.id));
  }
  set position([x, y, z]: Readonly<Vec3>) {
    this.core.set_position(this.id, x, y, z);
  }

  get worldPosition(): Vec3 {
    return toVec3(this.core.world_position(this.id));
  }

  get rotation(): Quat {
    const q = this.core.rotation(this.id);
    return [q[0]!, q[1]!, q[2]!, q[3]!];
  }
  set rotation([x, y, z, w]: Readonly<Quat>) {
    this.core.set_rotation(this.id, x, y, z, w);
  }

  get scale(): Vec3 {
    return toVec3(this.core.scale(this.id));
  }
  set scale(value: Readonly<Vec3> | number) {
    const [x, y, z] = typeof value === "number" ? [value, value, value] : value;
    this.core.set_scale(this.id, x, y, z);
  }

  /** Radians, applied as yaw (Y), then pitch (X), then roll (Z). */
  setEuler(x: number, y: number, z: number): this {
    this.core.set_euler(this.id, x, y, z);
    return this;
  }

  /** Rotates by `angle` radians about an axis in the parent's space. */
  rotate([x, y, z]: Readonly<Vec3>, angle: number): this {
    this.core.rotate(this.id, x, y, z, angle);
    return this;
  }

  translate([x, y, z]: Readonly<Vec3>): this {
    const p = this.position;
    this.position = [p[0] + x, p[1] + y, p[2] + z];
    return this;
  }

  /** Turns the entity's -Z axis toward a world space point. */
  lookAt([x, y, z]: Readonly<Vec3>): this {
    this.core.look_at(this.id, x, y, z);
    return this;
  }

  // ----- appearance --------------------------------------------------------

  get mesh(): Mesh | null {
    return this.#mesh?.destroyed ? null : this.#mesh;
  }
  set mesh(mesh: Mesh | null) {
    this.core.set_mesh(this.id, mesh?.id ?? 0);
    this.#mesh = mesh;
  }

  /** `null` uses the plain default material. */
  get material(): Material | null {
    return this.#material?.destroyed ? null : this.#material;
  }
  set material(material: Material | null) {
    this.core.set_material(this.id, material?.id ?? 0);
    this.#material = material;
  }

  /** Hiding an entity also hides its descendants. */
  get visible(): boolean {
    return this.#visible;
  }
  set visible(visible: boolean) {
    this.core.set_visible(this.id, visible);
    this.#visible = visible;
  }

  /**
   * The box around everything this entity and its descendants draw, in world
   * space and in their current shapes, hidden ones included. Null if they draw
   * nothing.
   */
  get bounds(): Bounds | null {
    const b = this.core.entity_bounds(this.id);
    if (b.length === 0) return null;
    const min: Vec3 = [b[0]!, b[1]!, b[2]!];
    const max: Vec3 = [b[3]!, b[4]!, b[5]!];
    return {
      min,
      max,
      size: [max[0] - min[0], max[1] - min[1], max[2] - min[2]],
      center: [(min[0] + max[0]) / 2, (min[1] + max[1]) / 2, (min[2] + max[2]) / 2],
    };
  }

  /**
   * The names of the morph targets (Blender's shape keys) on this entity and
   * its descendants, such as every part of a model instance.
   */
  get morphs(): string[] {
    return this.core.morph_names(this.id);
  }

  /**
   * Sets the weight of the morph target called `name`, on this entity and every
   * descendant that has it. 0 is none of the shape and 1 all of it; other
   * finite numbers are allowed. Throws on unknown names.
   */
  setMorph(name: string, weight: number): this {
    if (this.core.set_morph(this.id, name, weight) === 0) throw this.#noMorph(name);
    return this;
  }

  /** The weight of the morph target called `name`. Throws on unknown names. */
  getMorph(name: string): number {
    const weight = this.core.morph(this.id, name);
    if (weight === undefined) throw this.#noMorph(name);
    return weight;
  }

  #noMorph(name: string): Error {
    const known = this.morphs.map((n) => `"${n}"`).join(", ");
    return new Error(`No morph target "${name}". There are: ${known || "none"}`);
  }

  /**
   * Performs a face capture on this entity's morph targets and its
   * descendants', matching them by name. It replaces what the face was doing,
   * easing from it. Time passes with `engine.step`.
   */
  playFace(capture: FaceCapture, options: PlayFaceOptions = {}): FacePerformance {
    const { loop = true, speed = 1, fade = 0.15, mirror = false, gain = 1 } = options;
    const { turn, pivot, sound = true, volume = 1 } = options;
    const id = this.core.play_face(
      this.id,
      capture.id,
      loop,
      speed,
      fade,
      mirror,
      gain,
      turn?.id ?? 0,
      pivot && Float32Array.from(pivot),
    );
    if (capture.audio && sound) this.sounds.add(id, capture.audio, capture.audioOffset, volume);
    return this.#performance(id);
  }

  /**
   * Wears one moment of a live face at once, and holds it until the next. Call
   * it for every frame a face tracker sees.
   */
  poseFace(sample: FaceSample, options: FaceOptions = {}): FacePerformance {
    const { mirror = false, gain = 1, turn, pivot } = options;
    const numbers = (list: readonly number[] | null | undefined) =>
      list ? Float32Array.from(list) : undefined;
    const id = this.core.pose_face(
      this.id,
      [...sample.shapes],
      Float32Array.from(sample.weights),
      numbers(sample.neutral),
      numbers(sample.head),
      numbers(sample.neutralHead),
      mirror,
      gain,
      turn?.id ?? 0,
      numbers(pivot),
    );
    return this.#performance(id);
  }

  /** The face this entity is performing, if any. */
  get face(): FacePerformance | null {
    const id = this.#alive ? this.core.face_of(this.id) : 0;
    return id ? this.#performance(id) : null;
  }

  /** Ends this entity's performance, if any, easing back over `fade` seconds. */
  stopFace(options: { fade?: number } = {}): this {
    this.face?.stop(options);
    return this;
  }

  #performance(id: number): FacePerformance {
    let found = this.faces.get(id);
    if (!found) {
      for (const [other, performance] of this.faces) {
        if (!performance.playing) this.faces.delete(other);
      }
      found = new FacePerformance(this.core, id, this.sounds);
      this.faces.set(id, found);
    }
    return found;
  }

  get castShadow(): boolean {
    return this.#castShadow;
  }
  set castShadow(cast: boolean) {
    this.core.set_cast_shadow(this.id, cast);
    this.#castShadow = cast;
  }

  /** Attaches a point light to this entity, or removes it with `null`. */
  setLight(light: PointLightOptions | null): this {
    if (light === null) {
      this.core.remove_point_light(this.id);
    } else {
      const color = parseColor(light.color ?? "#ffffff");
      this.core.set_point_light(this.id, ...color, light.intensity ?? 8, light.range ?? 10);
    }
    return this;
  }

  /**
   * Makes the entity solid to characters and `raycastColliders`, using a mesh's
   * triangles placed by the entity's transform. It need not be the visible mesh,
   * and `null` removes it. Moving the entity moves the collider.
   */
  setCollider(mesh: Mesh | null): this {
    this.core.set_collider(this.id, mesh?.id ?? 0);
    return this;
  }

  // ----- hierarchy ---------------------------------------------------------

  get parent(): Entity | null {
    if (!this.#alive) return null;
    return this.lookup(this.core.parent(this.id)) ?? null;
  }
  /** The local transform is kept. Entities with a physics body cannot have a parent. */
  set parent(parent: Entity | null) {
    if (parent && !parent.alive) throw new Error("The parent entity has been destroyed");
    this.core.set_parent(this.id, parent?.id ?? 0);
  }

  get children(): readonly Entity[] {
    if (!this.#alive) return [];
    return Array.from(this.core.children(this.id), (id) => this.lookup(id)!);
  }

  /** The nearest descendant with this name, searching level by level. */
  find(name: string): Entity | undefined {
    if (!this.#alive) return undefined;
    return this.lookup(this.core.find_entity(this.id, name));
  }

  // ----- physics -----------------------------------------------------------

  /**
   * Adds or replaces this entity's rigid body. Once it has one, physics moves
   * and rotates the entity; setting `position` or `rotation` teleports it.
   */
  addBody(options: BodyOptions): this {
    const { shape } = options;
    let [x, y, z, mesh] = [0, 0, 0, 0];
    switch (shape.type) {
      case "sphere":
        x = shape.radius;
        break;
      case "box":
        [x, y, z] = [shape.size[0] / 2, shape.size[1] / 2, shape.size[2] / 2];
        break;
      case "capsule":
      case "cylinder":
        [x, y] = [shape.radius, shape.height];
        break;
      default:
        mesh = shape.mesh.id;
    }
    this.core.add_body(
      this.id,
      BODY_TYPES[options.type ?? "dynamic"],
      SHAPE_TYPES[shape.type],
      x,
      y,
      z,
      mesh,
      options.mass ?? 1,
      options.restitution ?? 0,
      options.friction ?? 0.5,
      options.gravityScale ?? 1,
      options.sensor ?? false,
      options.lockRotation ?? false,
      options.ccd ?? true,
      options.linearDamping ?? 0,
      options.angularDamping ?? 0,
    );
    if (options.velocity) this.velocity = options.velocity;
    if (options.angularVelocity) this.angularVelocity = options.angularVelocity;
    return this;
  }

  removeBody(): this {
    this.core.remove_body(this.id);
    return this;
  }

  get hasBody(): boolean {
    return this.core.has_body(this.id);
  }

  /** Units per second. Requires a body. */
  get velocity(): Vec3 {
    return toVec3(this.core.velocity(this.id));
  }
  set velocity([x, y, z]: Readonly<Vec3>) {
    this.core.set_velocity(this.id, x, y, z);
  }

  /** Radians per second about each world axis. Requires a body. */
  get angularVelocity(): Vec3 {
    return toVec3(this.core.angular_velocity(this.id));
  }
  set angularVelocity([x, y, z]: Readonly<Vec3>) {
    this.core.set_angular_velocity(this.id, x, y, z);
  }

  /**
   * Instantly changes a dynamic body's motion. Applied at a world space `point`
   * away from its middle, it also sets the body spinning.
   */
  applyImpulse([x, y, z]: Readonly<Vec3>, point?: Readonly<Vec3>): this {
    if (point) this.core.apply_impulse_at(this.id, x, y, z, point[0], point[1], point[2]);
    else this.core.apply_impulse(this.id, x, y, z);
    return this;
  }

  /** Instantly changes how a dynamic body spins. */
  applyTorqueImpulse([x, y, z]: Readonly<Vec3>): this {
    this.core.apply_torque_impulse(this.id, x, y, z);
    return this;
  }

  /** Called when this entity's body starts or stops touching another. Returns an unsubscribe function. */
  onCollision(handler: CollisionHandler): () => void {
    this.collisionHandlers.add(handler);
    return () => this.collisionHandlers.delete(handler);
  }

  // ----- lifetime ----------------------------------------------------------

  /** Destroys this entity and all of its descendants. Safe to call twice. */
  destroy(): void {
    if (!this.#alive) return;
    this.onDestroy(this.core.despawn(this.id));
  }

  /** @internal */
  markDestroyed(): void {
    this.#alive = false;
    this.collisionHandlers.clear();
    this.#animator = null;
  }
}

function toVec3(values: Float32Array): Vec3 {
  return [values[0]!, values[1]!, values[2]!];
}
