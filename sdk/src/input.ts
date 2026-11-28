import type { Engine as Core } from "../wasm/bruin_wasm.js";
import { GamepadInput } from "./gamepad.js";

const SCROLL_KEYS = new Set(["Space", "ArrowUp", "ArrowDown", "ArrowLeft", "ArrowRight"]);

/** In the order the core knows them. */
const enum State {
  Down,
  Pressed,
  Released,
}

/**
 * Polled keyboard, mouse and gamepad state. Keys are named by `KeyboardEvent.code`
 * (`"KeyW"`, `"Space"`, `"ShiftLeft"`), which is independent of keyboard layout.
 * Mouse buttons are 0 (left), 1 (middle) and 2 (right).
 *
 * "Pressed" and "released" are true for the one frame after the change.
 */
export class Input {
  #abort = new AbortController();

  readonly gamepad: GamepadInput;

  /** @internal Listens to the browser and passes what happens to the core. */
  constructor(
    private readonly canvas: HTMLCanvasElement,
    private readonly core: Core,
  ) {
    const { signal } = this.#abort;
    this.gamepad = new GamepadInput(core, signal);

    window.addEventListener(
      "keydown",
      (event) => {
        if (isTyping(event.target)) return;
        const onGame = event.target === document.body || event.target === canvas;
        if (onGame && SCROLL_KEYS.has(event.code)) event.preventDefault();
        if (!event.repeat) core.key(event.code, true);
      },
      { signal },
    );
    window.addEventListener(
      "keyup",
      (event) => {
        core.key(event.code, false);
        // macOS swallows other keyups while the command key is held.
        if (event.key === "Meta") core.release_keys();
      },
      { signal },
    );
    window.addEventListener("blur", () => core.release_input(), { signal });

    const pointer = (event: PointerEvent) => {
      const rect = canvas.getBoundingClientRect();
      core.pointer(event.clientX - rect.left, event.clientY - rect.top, event.buttons);
    };
    canvas.addEventListener(
      "pointerdown",
      (event) => {
        // Keep receiving events if a drag leaves the canvas.
        canvas.setPointerCapture(event.pointerId);
        pointer(event);
      },
      { signal },
    );
    canvas.addEventListener(
      "pointermove",
      (event) => {
        core.pointer_moved(event.movementX, event.movementY);
        pointer(event);
      },
      { signal },
    );
    canvas.addEventListener("pointerup", pointer, { signal });
    canvas.addEventListener("pointercancel", () => core.release_mouse(), { signal });
    canvas.addEventListener(
      "wheel",
      (event) => {
        event.preventDefault();
        // Firefox reports lines rather than pixels.
        core.scroll(event.deltaY, event.deltaMode === 1);
      },
      { signal, passive: false },
    );
    canvas.addEventListener("contextmenu", (event) => event.preventDefault(), { signal });
    canvas.style.touchAction = "none";
  }

  /** Whether the engine, and with it the core's state, is gone. */
  get #gone(): boolean {
    return this.#abort.signal.aborted;
  }

  #key(code: string, state: State): boolean {
    return !this.#gone && this.core.key_state(code, state);
  }

  #button(button: number, state: State): boolean {
    return !this.#gone && this.core.mouse_button_state(button, state);
  }

  #mouse(index: number): number {
    return this.#gone ? 0 : this.core.mouse_state()[index]!;
  }

  isDown(code: string): boolean {
    return this.#key(code, State.Down);
  }
  wasPressed(code: string): boolean {
    return this.#key(code, State.Pressed);
  }
  wasReleased(code: string): boolean {
    return this.#key(code, State.Released);
  }

  /** -1, 0 or 1 from two sets of keys: `axis(["KeyA", "ArrowLeft"], ["KeyD", "ArrowRight"])`. */
  axis(negative: string | string[], positive: string | string[]): number {
    return this.#gone ? 0 : this.core.key_axis([negative].flat(), [positive].flat());
  }

  isMouseDown(button = 0): boolean {
    return this.#button(button, State.Down);
  }
  wasMousePressed(button = 0): boolean {
    return this.#button(button, State.Pressed);
  }
  wasMouseReleased(button = 0): boolean {
    return this.#button(button, State.Released);
  }

  /** In CSS pixels from the canvas's top left. */
  get mouse(): { x: number; y: number } {
    return { x: this.#mouse(0), y: this.#mouse(1) };
  }

  /** Mouse movement since the last frame. Works with pointer lock. */
  get mouseDelta(): { x: number; y: number } {
    return { x: this.#mouse(2), y: this.#mouse(3) };
  }

  /** Vertical scroll since the last frame, in pixels. Positive is toward the user. */
  get wheelDelta(): number {
    return this.#mouse(4);
  }

  /** Must be called from a user gesture such as a click. */
  requestPointerLock(): void {
    this.canvas.requestPointerLock();
  }
  exitPointerLock(): void {
    if (this.pointerLocked) document.exitPointerLock();
  }
  get pointerLocked(): boolean {
    return document.pointerLockElement === this.canvas;
  }

  /** Clears per frame state. `engine.run` calls this for you. */
  endFrame(): void {
    if (this.#gone) return;
    this.core.end_key_frame();
    this.gamepad.endFrame();
  }

  /** @internal */
  dispose(): void {
    this.#abort.abort();
  }
}

function isTyping(target: EventTarget | null): boolean {
  return (
    target instanceof HTMLElement &&
    (target.isContentEditable || /^(INPUT|TEXTAREA|SELECT)$/.test(target.tagName))
  );
}
