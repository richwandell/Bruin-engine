import { ButtonState } from "./buttons.js";
import type { Vec2 } from "./math.js";

/** Where each button sits in the browser's "standard" gamepad layout. */
const BUTTONS = {
  a: 0,
  b: 1,
  x: 2,
  y: 3,
  leftBumper: 4,
  rightBumper: 5,
  leftTrigger: 6,
  rightTrigger: 7,
  back: 8,
  start: 9,
  leftStick: 10,
  rightStick: 11,
  up: 12,
  down: 13,
  left: 14,
  right: 15,
  home: 16,
} as const;

/**
 * Buttons by their Xbox names, which go by position: `"a"` is the bottom face
 * button (Cross on a PlayStation pad), `"b"` the right, `"x"` the left and `"y"`
 * the top. `"up"` to `"right"` are the directional pad, `"leftStick"` and
 * `"rightStick"` are pressing a stick in, and `"back"` is Share or Select.
 */
export type PadButton = keyof typeof BUTTONS;

export interface RumbleOptions {
  /** Milliseconds. Default 200. */
  duration?: number;
  /** The slow, heavy motor, `0..1`. Default 0.5. */
  strong?: number;
  /** The fast, light motor, `0..1`. Default 0.5. */
  weak?: number;
}

const NAMES = Object.keys(BUTTONS) as PadButton[];
const clamp = (value: number, low = 0, high = 1) => Math.min(high, Math.max(low, value));

/**
 * Polled gamepad state, as `engine.input.gamepad`. With several pads connected
 * it follows whichever last had a button pressed.
 *
 * "Pressed" and "released" are true for the one frame after the change. Browsers
 * only reveal a gamepad once one of its buttons has been pressed. Pads that the
 * browser does not recognize may report their buttons in another order.
 */
export class GamepadInput {
  #buttons = new ButtonState<PadButton>();
  #pad: Gamepad | null = null;
  #deadZone = 0.15;
  /** Whether the pads have been read since the frame began. */
  #current = false;

  /**
   * How far a stick must move from the middle to count, `0..1`, which hides the
   * drift of worn sticks. Movement beyond it is rescaled to start at 0.
   */
  get deadZone(): number {
    return this.#deadZone;
  }
  set deadZone(value: number) {
    this.#deadZone = clamp(value, 0, 0.95);
  }

  get connected(): boolean {
    return this.#read() !== null;
  }

  /** The browser's description of the pad, or `""` without one. */
  get id(): string {
    return this.#read()?.id ?? "";
  }

  /** `x` is positive to the right and `y` positive downward, at most 1 long. */
  get leftStick(): { x: number; y: number } {
    return this.#stick(0);
  }

  get rightStick(): { x: number; y: number } {
    return this.#stick(2);
  }

  /**
   * How far the trigger is pulled, `0..1`. Just 0 or 1 where the browser cannot
   * tell, as with a DualShock 3 in Chrome on macOS.
   */
  get leftTrigger(): number {
    return this.#trigger(BUTTONS.leftTrigger);
  }

  get rightTrigger(): number {
    return this.#trigger(BUTTONS.rightTrigger);
  }

  isDown(button: PadButton): boolean {
    this.#read();
    return this.#buttons.down.has(button);
  }

  wasPressed(button: PadButton): boolean {
    this.#read();
    return this.#buttons.pressed.has(button);
  }

  wasReleased(button: PadButton): boolean {
    this.#read();
    return this.#buttons.released.has(button);
  }

  /** Vibrates the pad, where the pad and browser can. Replaces any earlier rumble. */
  rumble({ duration = 200, strong = 0.5, weak = 0.5 }: RumbleOptions = {}): void {
    const actuator = this.#read()?.vibrationActuator;
    actuator
      ?.playEffect?.("dual-rumble", {
        duration: Math.max(0, duration),
        strongMagnitude: clamp(strong),
        weakMagnitude: clamp(weak),
      })
      // A pad without the right motors rejects, which is nothing to report.
      .catch(() => {});
  }

  /** @internal */
  endFrame(): void {
    // Read even if the game did not, so that the next frame's changes are
    // measured from now.
    this.#read();
    this.#buttons.endFrame();
    this.#current = false;
  }

  /** The pad as it was when first read this frame. */
  #read(): Gamepad | null {
    if (this.#current) return this.#pad;
    this.#current = true;

    const pads = connectedPads();
    const held = (pad: Gamepad) => pad.buttons.some((b) => b.pressed);
    let pad = pads.find((p) => p.index === this.#pad?.index);
    // Move to another pad when it is used and this one is not.
    if (!pad || !held(pad)) {
      pad = pads.find(held) ?? pad ?? pads.find((p) => p.mapping === "standard") ?? pads[0];
    }
    if (pad?.index !== this.#pad?.index) this.#buttons.releaseAll();
    this.#pad = pad ?? null;
    for (const name of NAMES) {
      this.#buttons.set(name, pad?.buttons[BUTTONS[name]]?.pressed ?? false);
    }
    return this.#pad;
  }

  #trigger(index: number): number {
    const button = this.#read()?.buttons[index];
    if (!button) return 0;
    // Chrome on macOS cannot read a DualShock 3's trigger pressure, and reports
    // exactly halfway whether or not it is touched. A real reading practically
    // never lands exactly there, so go by whether it is pressed.
    if (button.value === 0.5) return button.pressed ? 1 : 0;
    return clamp(button.value);
  }

  #stick(first: number): { x: number; y: number } {
    const axes = this.#read()?.axes;
    const [x, y]: Vec2 = [axes?.[first] ?? 0, axes?.[first + 1] ?? 0];
    const length = Math.hypot(x, y);
    // The dead zone is round, so that diagonals are not cut off sooner.
    if (!(length > this.#deadZone)) return { x: 0, y: 0 };
    const scale = Math.min(1, (length - this.#deadZone) / (1 - this.#deadZone)) / length;
    return { x: x * scale, y: y * scale };
  }
}

function connectedPads(): Gamepad[] {
  try {
    const pads = navigator.getGamepads?.() ?? [];
    return Array.from(pads).filter((pad): pad is Gamepad => !!pad?.connected);
  } catch {
    // Not allowed here, as in some embedded frames.
    return [];
  }
}
