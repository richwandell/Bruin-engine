import { menu_key_step, menu_next, MenuCursor } from "../wasm/bruin_wasm.js";
import type { GamepadInput } from "./gamepad.js";

export interface MenuOptions {
  /**
   * The buttons of whatever menu is open, in order, or none while playing. Asked
   * each time, so it can follow screens being shown and hidden.
   */
  items: () => Iterable<HTMLElement>;
  /** Called when B / Circle is pressed on the gamepad while a menu is open. */
  cancel?: () => void;
}

/**
 * Lets HTML menus be worked from a keyboard or gamepad: up and down move the
 * focus, and A / Cross presses the focused item. Enter, Space and the mouse
 * already work on real `<button>`s.
 *
 * Call `update` once a frame, before `engine.input.endFrame`, for the gamepad.
 * Escape is left to the game, which usually also uses it to pause.
 */
export class MenuControls {
  #abort = new AbortController();
  #cursor = new MenuCursor();

  /** @internal */
  constructor(
    private readonly pad: GamepadInput,
    private readonly options: MenuOptions,
    engineGone: AbortSignal,
  ) {
    window.addEventListener(
      "keydown",
      (event) => {
        const step = menu_key_step(event.code);
        if (!step || !this.#items().length) return;
        // These keys mean something else where text or a value is being edited.
        const target = event.target as Element | null;
        if (target?.matches?.("input, textarea, select")) return;
        event.preventDefault();
        this.move(step);
      },
      { signal: AbortSignal.any([this.#abort.signal, engineGone]) },
    );
  }

  #items(): HTMLElement[] {
    return [...this.options.items()];
  }

  /** Focuses the first item, for when a menu opens, or nothing if none is. */
  focusFirst(): void {
    (document.activeElement as HTMLElement | null)?.blur();
    this.#items()[0]?.focus();
  }

  /** Moves the focus down by `step` items, wrapping around. */
  move(step: number): void {
    const items = this.#items();
    const focused = items.indexOf(document.activeElement as HTMLElement);
    items[menu_next(focused, step, items.length)]?.focus();
  }

  update(): void {
    const items = this.#items();
    const flicked = this.#cursor.flick(this.pad.leftStick.y);
    if (!items.length) return;
    if (this.pad.wasPressed("down") || flicked > 0) this.move(1);
    if (this.pad.wasPressed("up") || flicked < 0) this.move(-1);
    if (this.pad.wasPressed("a")) {
      const focused = items.find((item) => item === document.activeElement) ?? items[0]!;
      focused.click();
    } else if (this.pad.wasPressed("b")) this.options.cancel?.();
  }

  /** Stops listening to the keyboard. */
  destroy(): void {
    this.#abort.abort();
  }
}
