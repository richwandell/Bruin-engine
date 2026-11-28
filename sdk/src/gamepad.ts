import type { Engine as Core } from "../wasm/bruin_wasm.js";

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

const clamp = (value: number) => Math.min(1, Math.max(0, value));

/** In the order the core knows them. */
const enum State {
  Down,
  Pressed,
  Released,
}

/**
 * Polled gamepad state, as `engine.input.gamepad`. With several pads connected
 * it follows whichever last had a button pressed.
 *
 * "Pressed" and "released" are true for the one frame after the change. Browsers
 * only reveal a gamepad once one of its buttons has been pressed. Pads that the
 * browser does not recognize may report their buttons in another order.
 */
export class GamepadInput {
  /** The browser's object for the pad the core chose. */
  #pad: Gamepad | null = null;

  /** @internal */
  constructor(
    private readonly core: Core,
    private readonly engineGone: AbortSignal,
  ) {}

  /**
   * How far a stick must move from the middle to count, `0..1`, which hides the
   * drift of worn sticks. Movement beyond it is rescaled to start at 0.
   */
  get deadZone(): number {
    return this.engineGone.aborted ? 0 : this.core.pad_dead_zone();
  }
  set deadZone(value: number) {
    if (!this.engineGone.aborted) this.core.set_pad_dead_zone(value);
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
    return this.#button(button, State.Down);
  }

  wasPressed(button: PadButton): boolean {
    return this.#button(button, State.Pressed);
  }

  wasReleased(button: PadButton): boolean {
    return this.#button(button, State.Released);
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
    this.core.end_pad_frame();
  }

  #button(button: PadButton, state: State): boolean {
    this.#read();
    return !this.engineGone.aborted && this.core.pad_button_state(BUTTONS[button], state);
  }

  /** Gives the core the pads as they are, once a frame. */
  #read(): Gamepad | null {
    if (this.engineGone.aborted) return null;
    if (!this.core.pad_needs_read()) return this.#pad;
    const pads = connectedPads();
    const chosen = this.core.pad_choose(
      Uint32Array.from(pads, (pad) => pad.index),
      Uint8Array.from(pads, (pad) => Number(pad.buttons.some((b) => b.pressed))),
      Uint8Array.from(pads, (pad) => Number(pad.mapping === "standard")),
    );
    const pad = pads[chosen] ?? null;
    this.core.pad_read(
      pad?.index ?? -1,
      Float64Array.from(pad?.buttons ?? [], (b) => b.value),
      Uint8Array.from(pad?.buttons ?? [], (b) => Number(b.pressed)),
      Float64Array.from(pad?.axes ?? []),
    );
    this.#pad = pad;
    return pad;
  }

  #trigger(button: number): number {
    this.#read();
    return this.engineGone.aborted ? 0 : this.core.pad_trigger(button);
  }

  #stick(firstAxis: number): { x: number; y: number } {
    this.#read();
    if (this.engineGone.aborted) return { x: 0, y: 0 };
    const [x, y] = this.core.pad_stick(firstAxis);
    return { x: x!, y: y! };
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
