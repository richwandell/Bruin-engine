// Has a model in the studio perform a face, live or from a recording. The
// engine does the performing, as it does in a game.

import type {
  Engine, Entity, FacePerformance, FaceSample, ReadReference,
} from "bruin-engine";

export class Performer {
  /** The recording being performed, if any. */
  #recording: FacePerformance | null = null;
  #target: Entity | null = null;
  /** Counts up as recordings are asked for, so that only the newest plays. */
  #request = 0;
  // The model moves like a reflection, since the performer is watching it.
  #mirror = true;
  #gain = 1;
  #turns = true;

  /** Told when a shape's weight changes, to move sliders. */
  onWeight: (name: string, weight: number) => void = () => {};

  /** The entity that performs, or none. */
  attach(entity: Entity | null): void {
    this.stop();
    this.#target = entity?.alive && entity.morphs.length ? entity : null;
  }

  get target(): Entity | null {
    return this.#target?.alive ? this.#target : null;
  }

  get shapes(): string[] {
    return this.target?.morphs ?? [];
  }

  weight(name: string): number {
    return this.target?.getMorph(name) ?? 0;
  }

  /** Whether a recording is being performed. */
  get playing(): boolean {
    return this.#recording?.playing ?? false;
  }

  /** The model's left follows the performer's right. */
  set mirror(mirror: boolean) {
    this.#mirror = mirror;
    const face = this.target?.face;
    if (face) face.mirror = mirror;
  }

  /** Strengthens every shape. */
  set gain(gain: number) {
    this.#gain = gain;
    const face = this.target?.face;
    if (face) face.gain = gain;
  }

  /** The model also turns as the performer's head does. */
  set turns(turns: boolean) {
    this.#turns = turns;
    const target = this.target;
    target?.face?.setTurn(turns ? target : null);
  }

  get #options() {
    const turn = this.#turns ? this.target! : undefined;
    return { mirror: this.#mirror, gain: this.#gain, turn };
  }

  /** Poses the model from one tracked face. */
  perform(face: FaceSample): void {
    this.#request++;
    this.#recording = null;
    this.target?.poseFace(face, this.#options);
    this.update();
  }

  /** Where in its sound the recording is, in seconds, or null while silent. */
  get soundPosition(): number | null {
    return this.#recording?.soundPosition ?? null;
  }

  /**
   * Performs a recording's file over and over, with its sound if it has one,
   * which `read` gets.
   */
  async play(engine: Engine, file: Blob, read: ReadReference): Promise<void> {
    const request = ++this.#request;
    const capture = await engine.loadFaceCapture(file, { read });
    try {
      if (request !== this.#request || !this.target) return;
      this.#recording = this.target.playFace(capture, this.#options);
    } finally {
      // The performance keeps what it needs.
      capture.destroy();
    }
  }

  /** Leaves the face as it was before performing. */
  stop(): void {
    this.#request++;
    this.#recording = null;
    this.target?.stopFace({ fade: 0 });
    this.#report();
  }

  /** Call after the engine steps, to tell of the weights a performance set. */
  update(): void {
    if (this.target?.face) this.#report();
  }

  #report(): void {
    for (const name of this.shapes) this.onWeight(name, this.weight(name));
  }
}
