import type { Engine as Core } from "../wasm/engine_wasm.js";
import type { Entity } from "./entity.js";
import type { Vec3 } from "./math.js";

/** A world space point, or an entity to follow. */
export type IKTarget = Readonly<Vec3> | Entity;

export interface IKOptions {
  target?: IKTarget;
  /** `0..1`: how much of the correction to apply. Default 1. */
  weight?: number;
}

export interface LimbIKOptions extends IKOptions {
  /** A world space point the elbow or knee bends toward. */
  pole?: Readonly<Vec3>;
}

export interface AimIKOptions extends IKOptions {
  /**
   * The direction the bone faces now. Defaults to +Z, the front of a glTF model,
   * or to an entity's own -Z when it is not part of a model.
   */
  forward?: Readonly<Vec3>;
  /**
   * Whose space `forward` is in, or `null` for the world. Defaults to the model
   * instance the bone belongs to, or else the bone itself.
   */
  relativeTo?: Entity | null;
  /** The furthest the bone turns from its animated pose, in radians. Default π/2. */
  maxAngle?: number;
}

/**
 * An inverse kinematics correction, applied after animation on every step. It
 * disappears when its bone is destroyed.
 */
export class IKConstraint {
  #weight = 1;

  /** @internal */
  constructor(
    protected readonly core: Core,
    /** @internal */
    readonly id: number,
    options: IKOptions,
  ) {
    if (options.target !== undefined) this.target = options.target;
    if (options.weight !== undefined) this.weight = options.weight;
  }

  get alive(): boolean {
    return this.core.has_ik(this.id);
  }

  /** What to reach for or look at. */
  set target(target: IKTarget) {
    if ("id" in target) {
      if (!target.alive) throw new Error("The IK target has been destroyed");
      this.core.set_ik_entity(this.id, target.id);
    } else {
      this.core.set_ik_point(this.id, target[0], target[1], target[2]);
    }
  }

  get weight(): number {
    return this.#weight;
  }
  set weight(weight: number) {
    this.core.set_ik_weight(this.id, weight);
    this.#weight = weight;
  }

  /** Safe to call twice. The bones return to their animated pose on the next step. */
  destroy(): void {
    this.core.destroy_ik(this.id);
  }
}

/** Bends an arm or leg so that the hand or foot reaches the target. */
export class LimbIK extends IKConstraint {
  set pole(pole: Readonly<Vec3> | null) {
    if (pole) this.core.set_ik_pole(this.id, pole[0], pole[1], pole[2]);
    else this.core.clear_ik_pole(this.id);
  }
}

/** Turns a bone, such as a head, toward the target. */
export class AimIK extends IKConstraint {
  set maxAngle(radians: number) {
    this.core.set_ik_max_angle(this.id, radians);
  }
}
