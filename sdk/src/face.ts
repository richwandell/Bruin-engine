import type { Engine as Core } from "../wasm/bruin_wasm.js";
import type { Entity } from "./entity.js";
import type { FaceSounds } from "./face-sound.js";
import type { Vec3 } from "./math.js";
import type { ReadReference } from "./model.js";

/** A loaded face capture, made by Bruin Studio. Play it with `entity.playFace`. */
export class FaceCapture {
  #destroyed = false;

  /** @internal */
  constructor(
    private readonly core: Core,
    /** @internal */
    readonly id: number,
    /** Seconds from its start to its last frame. */
    readonly duration: number,
    /** The ARKit blend shape names it holds, such as `"jawOpen"`. */
    readonly shapes: readonly string[],
    readonly frames: number,
    /** Whether the relaxed face was measured. An uncalibrated one looks tense. */
    readonly calibrated: boolean,
    /** What tracked it. */
    readonly source: string,
    /** The sound recorded with it, or null if it has none or it was not loaded. */
    readonly audio: AudioBuffer | null,
    /** When that sound starts, in seconds from the capture's start. */
    readonly audioOffset: number,
  ) {}

  /** Frees it. Performances already playing carry on. */
  destroy(): void {
    if (this.#destroyed) return;
    this.#destroyed = true;
    this.core.destroy_face_capture(this.id);
  }
}

export interface LoadFaceOptions {
  /** Where its sound is, when loading from memory. Default the capture's own URL. */
  baseUrl?: string | URL;
  /**
   * Used instead of fetching the sound it names. The path is relative to the
   * capture file.
   */
  read?: ReadReference;
  /** False to load the face alone. Default true. */
  audio?: boolean;
}

/** What a face drives, besides its shapes. */
export interface FaceOptions {
  /**
   * Move like a reflection, the model's left following the performer's right,
   * as in a mirror. Default false: the model does what the performer did.
   */
  mirror?: boolean;
  /** Strengthens every shape. Default 1. */
  gain?: number;
  /**
   * A part that turns as the performer's head did, such as a neck bone or the
   * whole head model. It must belong to a model facing +Z, or face +Z itself.
   */
  turn?: Entity;
  /**
   * The point `turn` turns about, in its own space. Default its origin, or if
   * it is the performing entity itself, where a neck would be.
   */
  pivot?: Readonly<Vec3>;
}

export interface PlayFaceOptions extends FaceOptions {
  /** Default true. */
  loop?: boolean;
  /** 1 is as recorded. Default 1. */
  speed?: number;
  /**
   * Seconds taken to ease from the face as it is into the performance, and back
   * out when a performance that does not loop ends. Default 0.15.
   */
  fade?: number;
  /** Play the capture's sound, if it has one. Default true. */
  sound?: boolean;
  /** How loud, from 0 to 1. Default 1. */
  volume?: number;
}

/** One moment of a tracked face. */
export interface FaceSample {
  shapes: readonly string[];
  /** A strength from 0 to 1 for each shape, as tracked. */
  weights: readonly number[];
  /** The relaxed face to measure from, a strength for each shape. */
  neutral?: readonly number[] | null;
  /** The tracker's 4 by 4 head matrix, column by column. */
  head?: readonly number[] | null;
  /** The head matrix while relaxed. Without it the head does not turn. */
  neutralHead?: readonly number[] | null;
}

/** Called when a performance with `loop: false` reaches its end. */
export type FaceHandler = () => void;

/**
 * A face being performed by an entity. It advances with `engine.step`. Once it
 * is over, stopped or replaced, `playing` is false and changing it does nothing.
 */
export class FacePerformance {
  readonly #handlers = new Set<FaceHandler>();

  /** @internal */
  constructor(
    private readonly core: Core,
    /** @internal */
    readonly id: number,
    private readonly sounds: FaceSounds,
  ) {}

  /** How loud its sound is; 0 if it has none. */
  get volume(): number {
    return this.sounds.volume(this.id);
  }
  set volume(volume: number) {
    this.sounds.setVolume(this.id, volume);
  }

  /**
   * Where in its sound it is playing now, in seconds, or null while silent: with
   * no sound, paused, or before the page's user has first clicked or typed.
   */
  get soundPosition(): number | null {
    return this.sounds.position(this.id);
  }

  /** `[time, duration, speed, loop, paused, mirror, gain]`, empty once over. */
  #state(): Float32Array {
    return this.core.face_state(this.id);
  }

  get playing(): boolean {
    return this.#state().length > 0;
  }

  /** Seconds into the capture; 0 once over. */
  get time(): number {
    return this.#state()[0] ?? 0;
  }
  set time(seconds: number) {
    if (this.playing) this.core.set_face_time(this.id, seconds);
  }

  /** The capture's length in seconds; 0 once over. */
  get duration(): number {
    return this.#state()[1] ?? 0;
  }

  get speed(): number {
    return this.#state()[2] ?? 0;
  }
  set speed(speed: number) {
    if (this.playing) this.core.set_face_speed(this.id, speed);
  }

  get loop(): boolean {
    return this.#state()[3] === 1;
  }
  set loop(loop: boolean) {
    if (this.playing) this.core.set_face_loop(this.id, loop);
  }

  get paused(): boolean {
    return this.#state()[4] === 1;
  }
  set paused(paused: boolean) {
    if (this.playing) this.core.set_face_paused(this.id, paused);
  }

  get mirror(): boolean {
    return this.#state()[5] === 1;
  }
  set mirror(mirror: boolean) {
    if (this.playing) this.core.set_face_mirror(this.id, mirror);
  }

  get gain(): number {
    return this.#state()[6] ?? 0;
  }
  set gain(gain: number) {
    if (this.playing) this.core.set_face_gain(this.id, gain);
  }

  /** Chooses the part that turns with the performer's head, or none. */
  setTurn(turn: Entity | null, pivot?: Readonly<Vec3>): this {
    if (this.playing) {
      this.core.set_face_turn(this.id, turn?.id ?? 0, pivot && Float32Array.from(pivot));
    }
    return this;
  }

  /** Eases the face back to how it was before, over `fade` seconds. */
  stop({ fade = 0.15 } = {}): void {
    if (!this.playing) return;
    this.sounds.fade(this.id, fade);
    this.core.stop_face(this.id, fade);
  }

  /** Called when it reaches its end, if it does not loop. Returns an unsubscribe function. */
  onFinished(handler: FaceHandler): () => void {
    this.#handlers.add(handler);
    return () => this.#handlers.delete(handler);
  }

  /** @internal */
  finished(): void {
    for (const handler of [...this.#handlers]) handler();
  }
}
