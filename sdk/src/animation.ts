import type { Engine as Core } from "../wasm/engine_wasm.js";

export interface PlayOptions {
  /** Default true. A clip that does not loop holds its last pose. */
  loop?: boolean;
  /** 1 is normal speed, negative plays backwards. */
  speed?: number;
  /** Seconds to cross-fade from the clip that is playing. Default 0.2. */
  fade?: number;
  /** Start from the beginning even if this clip is already playing. */
  restart?: boolean;
}

export type AnimationHandler = (clip: string) => void;

/** @internal */
export interface ClipHandle {
  readonly name: string;
  readonly id: number;
}

/**
 * Plays a model instance's animations, as `instance.animator`. The pose updates
 * when the engine steps. Bones that the current clip animates are overwritten
 * every frame; use IK to adjust them.
 */
export class Animator {
  #handlers = new Set<AnimationHandler>();

  /** @internal */
  constructor(
    private readonly core: Core,
    /** @internal */
    readonly id: number,
    private readonly handles: readonly ClipHandle[],
  ) {}

  /** The names of the available clips. */
  get clips(): string[] {
    return this.handles.map((clip) => clip.name);
  }

  has(name: string): boolean {
    return this.handles.some((clip) => clip.name === name);
  }

  /**
   * Plays a clip, cross-fading from the current one. Calling this again for the
   * clip already playing only updates `loop` and `speed`, so it is fine to call
   * every frame.
   */
  play(
    name: string,
    { loop = true, speed = 1, fade = 0.2, restart = false }: PlayOptions = {},
  ): this {
    this.core.play_animation(this.id, this.#index(name), loop, speed, fade, restart);
    return this;
  }

  /** Fades back to the model's rest pose. */
  stop({ fade = 0.2 } = {}): this {
    this.core.stop_animation(this.id, fade);
    return this;
  }

  /** The clip being played or faded to. */
  get current(): string | null {
    return this.handles[this.core.current_animation(this.id)]?.name ?? null;
  }

  /** Position in the current clip, in seconds. */
  get time(): number {
    return this.core.animation_time(this.id);
  }
  set time(seconds: number) {
    this.core.set_animation_time(this.id, seconds);
  }

  get paused(): boolean {
    return this.core.animation_paused(this.id);
  }
  set paused(paused: boolean) {
    this.core.set_animation_paused(this.id, paused);
  }

  /** The length of a clip in seconds. */
  duration(name: string): number {
    return this.core.clip_duration(this.handles[this.#index(name)]!.id);
  }

  /** Called when a clip played with `loop: false` ends. Returns an unsubscribe function. */
  onFinished(handler: AnimationHandler): () => void {
    this.#handlers.add(handler);
    return () => this.#handlers.delete(handler);
  }

  /** @internal */
  finished(index: number): void {
    const name = this.handles[index]?.name;
    if (name === undefined) return;
    for (const handler of [...this.#handlers]) handler(name);
  }

  #index(name: string): number {
    const index = this.handles.findIndex((clip) => clip.name === name);
    if (index < 0) {
      const available = this.clips.map((c) => `"${c}"`).join(", ");
      throw new Error(`There is no animation "${name}". Available: ${available}`);
    }
    return index;
  }
}
