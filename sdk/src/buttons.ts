/** @internal Which buttons are held, and which changed this frame. */
export class ButtonState<T> {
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
