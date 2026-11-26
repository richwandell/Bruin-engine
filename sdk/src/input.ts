/** Bit in `PointerEvent.buttons` for each `PointerEvent.button` number. */
const BUTTON_BITS = [1, 4, 2, 8, 16];
const SCROLL_KEYS = new Set(["Space", "ArrowUp", "ArrowDown", "ArrowLeft", "ArrowRight"]);

class ButtonState<T> {
  readonly down = new Set<T>();
  readonly pressed = new Set<T>();
  readonly released = new Set<T>();

  set(button: T, isDown: boolean): void {
    if (isDown === this.down.has(button)) return;
    if (isDown) {
      this.down.add(button);
      this.pressed.add(button);
    } else {
      this.down.delete(button);
      this.released.add(button);
    }
  }

  releaseAll(): void {
    for (const button of [...this.down]) this.set(button, false);
  }

  endFrame(): void {
    this.pressed.clear();
    this.released.clear();
  }
}

/**
 * Polled keyboard and mouse state. Keys are named by `KeyboardEvent.code`
 * (`"KeyW"`, `"Space"`, `"ShiftLeft"`), which is independent of keyboard layout.
 * Mouse buttons are 0 (left), 1 (middle) and 2 (right).
 *
 * "Pressed" and "released" are true for the one frame after the change.
 */
export class Input {
  #keys = new ButtonState<string>();
  #buttons = new ButtonState<number>();
  #abort = new AbortController();

  /** In CSS pixels from the canvas's top left. */
  readonly mouse = { x: 0, y: 0 };
  /** Mouse movement since the last frame. Works with pointer lock. */
  readonly mouseDelta = { x: 0, y: 0 };
  /** Vertical scroll since the last frame, in pixels. Positive is toward the user. */
  wheelDelta = 0;

  /** @internal */
  constructor(private readonly canvas: HTMLCanvasElement) {
    const { signal } = this.#abort;

    window.addEventListener(
      "keydown",
      (event) => {
        if (isTyping(event.target)) return;
        const onGame = event.target === document.body || event.target === canvas;
        if (onGame && SCROLL_KEYS.has(event.code)) event.preventDefault();
        if (!event.repeat) this.#keys.set(event.code, true);
      },
      { signal },
    );
    window.addEventListener(
      "keyup",
      (event) => {
        this.#keys.set(event.code, false);
        // macOS swallows other keyups while the command key is held.
        if (event.key === "Meta") this.#keys.releaseAll();
      },
      { signal },
    );
    window.addEventListener(
      "blur",
      () => {
        this.#keys.releaseAll();
        this.#buttons.releaseAll();
      },
      { signal },
    );

    const pointer = (event: PointerEvent) => {
      const rect = canvas.getBoundingClientRect();
      this.mouse.x = event.clientX - rect.left;
      this.mouse.y = event.clientY - rect.top;
      BUTTON_BITS.forEach((bit, button) => {
        this.#buttons.set(button, (event.buttons & bit) !== 0);
      });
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
        this.mouseDelta.x += event.movementX;
        this.mouseDelta.y += event.movementY;
        pointer(event);
      },
      { signal },
    );
    canvas.addEventListener("pointerup", pointer, { signal });
    canvas.addEventListener("pointercancel", () => this.#buttons.releaseAll(), { signal });
    canvas.addEventListener(
      "wheel",
      (event) => {
        event.preventDefault();
        // Firefox reports lines rather than pixels.
        this.wheelDelta += event.deltaMode === 1 ? event.deltaY * 16 : event.deltaY;
      },
      { signal, passive: false },
    );
    canvas.addEventListener("contextmenu", (event) => event.preventDefault(), { signal });
    canvas.style.touchAction = "none";
  }

  isDown(code: string): boolean {
    return this.#keys.down.has(code);
  }
  wasPressed(code: string): boolean {
    return this.#keys.pressed.has(code);
  }
  wasReleased(code: string): boolean {
    return this.#keys.released.has(code);
  }

  /** -1, 0 or 1 from two sets of keys: `axis(["KeyA", "ArrowLeft"], ["KeyD", "ArrowRight"])`. */
  axis(negative: string | string[], positive: string | string[]): number {
    const held = (codes: string | string[]) =>
      [codes].flat().some((code) => this.isDown(code)) ? 1 : 0;
    return held(positive) - held(negative);
  }

  isMouseDown(button = 0): boolean {
    return this.#buttons.down.has(button);
  }
  wasMousePressed(button = 0): boolean {
    return this.#buttons.pressed.has(button);
  }
  wasMouseReleased(button = 0): boolean {
    return this.#buttons.released.has(button);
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
    this.#keys.endFrame();
    this.#buttons.endFrame();
    this.mouseDelta.x = 0;
    this.mouseDelta.y = 0;
    this.wheelDelta = 0;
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
