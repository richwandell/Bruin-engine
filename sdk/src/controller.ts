import type { Engine as Core } from "../wasm/engine_wasm.js";
import type { Entity } from "./entity.js";
import type { Vec3 } from "./math.js";

export interface CharacterOptions {
  /** Default 0.4. */
  radius?: number;
  /** From feet to the top of the head. Default 1.6. */
  height?: number;
  /** The steepest walkable slope, in radians. Default 50°. */
  maxSlope?: number;
  /** How far down the character follows the ground off a rise. Default `radius`. */
  snapDistance?: number;
  /** The tallest kerb it walks up without jumping. Default 0.8 × `radius`. */
  stepHeight?: number;
  /** How hard it shoves dynamic bodies. Default 4. */
  mass?: number;
}

/**
 * Moves an entity as a platform game character: it walks up gentle slopes,
 * slides off steep ones, stops at walls, rides moving platforms, pushes dynamic
 * bodies and sets off sensors. The entity's position is at the character's feet.
 *
 * Each step applies the engine's gravity and moves by `velocity`. Set the
 * horizontal velocity to walk, and the vertical to jump.
 */
export class CharacterController {
  /** @internal */
  constructor(
    private readonly core: Core,
    private readonly lookup: (id: number) => Entity | undefined,
    readonly entity: Entity,
  ) {}

  get velocity(): Vec3 {
    const s = this.core.character_state(this.entity.id);
    return [s[0]!, s[1]!, s[2]!];
  }
  set velocity([x, y, z]: Readonly<Vec3>) {
    this.core.set_character_velocity(this.entity.id, x, y, z);
  }

  /** Whether it stood on walkable ground after the last step. */
  get grounded(): boolean {
    return this.core.character_state(this.entity.id)[3] === 1;
  }

  get groundNormal(): Vec3 {
    const s = this.core.character_state(this.entity.id);
    return [s[4]!, s[5]!, s[6]!];
  }

  /** What is being stood on. */
  get ground(): Entity | null {
    return this.lookup(this.core.character_state(this.entity.id)[7]!) ?? null;
  }

  /** Multiplies the engine's gravity. 0 floats. */
  get gravityScale(): number {
    return this.core.character_state(this.entity.id)[8]!;
  }
  set gravityScale(scale: number) {
    this.core.set_character_gravity_scale(this.entity.id, scale);
  }

  /** Stops controlling the entity. */
  destroy(): void {
    this.core.remove_character(this.entity.id);
  }
}
