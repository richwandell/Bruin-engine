import type { Engine as Core } from "../wasm/bruin_wasm.js";
import type { Entity } from "./entity.js";
import type { Vec3 } from "./math.js";

/** The digits of the standard hand. A model may have fewer. */
export type Digit = "thumb" | "index" | "middle" | "ring" | "little";

const DIGITS: readonly Digit[] = ["thumb", "index", "middle", "ring", "little"];

/** How one digit is held. */
export interface DigitPose {
  /**
   * How bent its joints are, from 0 (as the model rests) to 1 (fully): one
   * number for all three, or each from the knuckle out.
   */
  curl: number | readonly [number, number, number];
  /** Sideways at the knuckle, in radians, away from the middle of the hand. */
  spread?: number;
}

/** Digits to move; a number is a curl. Those left out stay as they are. */
export type HandPose = Partial<Record<Digit, DigitPose | number>>;

/** Every digit of a hand as read from a tracker. */
export type HandMeasurement = Record<Digit, { curl: [number, number, number]; spread: number }>;

export interface MeasureHandOptions {
  /** The performer's open hand, which bends are counted from. */
  neutral?: HandMeasurement | null;
}

/** @internal */
export function measureHand(
  core: Core,
  points: readonly { x: number; y: number; z: number }[],
  side: "left" | "right",
  { neutral }: MeasureHandOptions = {},
): HandMeasurement {
  const flat = Float32Array.from(points.flatMap(({ x, y, z }) => [x, y, z]));
  const rest = neutral ? DIGITS.flatMap((d) => [...neutral[d].curl, neutral[d].spread]) : [];
  const read = core.measure_hand(flat, side === "right", Float32Array.from(rest));
  return Object.fromEntries(
    DIGITS.map((digit, i) => {
      const [a, b, c, spread] = read.slice(i * 4, i * 4 + 4) as unknown as number[];
      return [digit, { curl: [a!, b!, c!], spread: spread! }];
    }),
  ) as HandMeasurement;
}

/** A straight part of an object, which fingers close round. */
export interface Handle {
  /**
   * Its two ends, in the object's own space. `from` goes by the little finger
   * and `to` by the thumb, so a can is held upright.
   */
  from: Readonly<Vec3>;
  to: Readonly<Vec3>;
  radius: number;
  /** A side of the object to turn the way the fingers point, such as a nozzle. */
  front?: Readonly<Vec3>;
}

export interface CreateHandOptions {
  /** Which hand it is. By default the bone's name says. */
  side?: "left" | "right";
  /** Half a finger's width, in the hand's units. By default from its bones. */
  thickness?: number;
}

export interface HandChange {
  /** Seconds to move there. Default 0.2. */
  fade?: number;
}

export interface GripOptions extends HandChange {
  /**
   * Put the object in the hand: make it a child of the hand bone, with the
   * handle in the palm. Default true. With false it must already be there.
   */
  place?: boolean;
}

/**
 * The fingers of one hand. It moves with `engine.step`, over whatever animates
 * the finger bones, until `relax`.
 */
export class Hand {
  /** The digits the model has. */
  readonly digits: readonly Digit[];
  #destroyed = false;

  /** @internal */
  constructor(
    private readonly core: Core,
    private readonly id: number,
  ) {
    this.digits = core.hand_digits(id) as Digit[];
  }

  /** Moves the digits named, leaving the others as they are. */
  pose(pose: HandPose, { fade = 0.2 }: HandChange = {}): this {
    const which: number[] = [];
    const values: number[] = [];
    for (const [name, given] of Object.entries(pose)) {
      const index = DIGITS.indexOf(name as Digit);
      if (index < 0) throw new Error(`There is no digit "${name}". There are: ${DIGITS.join(", ")}`);
      const { curl, spread = 0 } = typeof given === "number" ? { curl: given } : given!;
      which.push(index);
      values.push(...(typeof curl === "number" ? [curl, curl, curl] : curl), spread);
    }
    this.core.pose_hand(this.id, Uint32Array.from(which), Float32Array.from(values), fade);
    return this;
  }

  /** Closes the fingers round a handle of `object`, each until it meets it. */
  grip(object: Entity, handle: Handle, { fade = 0.2, place = true }: GripOptions = {}): this {
    this.core.grip_hand(
      this.id,
      object.id,
      Float32Array.from(handle.from),
      Float32Array.from(handle.to),
      handle.radius,
      handle.front && Float32Array.from(handle.front),
      place,
      fade,
    );
    return this;
  }

  /** Gives the fingers back to the animation. A held object stays where it is. */
  relax({ fade = 0.2 }: HandChange = {}): this {
    this.core.relax_hand(this.id, fade);
    return this;
  }

  /** Each joint's curl of a digit as it is now, from the knuckle out. */
  curl(digit: Digit): [number, number, number] {
    const at = 1 + DIGITS.indexOf(digit) * 4;
    const state = this.core.hand_state(this.id);
    return [state[at]!, state[at + 1]!, state[at + 2]!];
  }

  /** How far the fingers are the hand's rather than the animation's, 0 to 1. */
  get weight(): number {
    return this.core.hand_state(this.id)[0]!;
  }

  /** Stops posing the fingers. Safe to call twice. */
  destroy(): void {
    if (this.#destroyed) return;
    this.#destroyed = true;
    this.core.destroy_hand(this.id);
  }
}
