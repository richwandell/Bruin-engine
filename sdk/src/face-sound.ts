// Plays the sound recorded with a face, in time with its performance. The face
// leads: it advances with `engine.step`, and the sound is started, stopped and
// brought back into line to match. Only a browser can play it.

import type { Engine as Core } from "../wasm/bruin_wasm.js";

/** How far the sound may stray from the face before it is restarted. */
const DRIFT = 0.15;
/** Milliseconds without a step after which the game is taken to have stopped. */
const IDLE = 300;

interface Voice {
  buffer: AudioBuffer;
  /** When the sound starts, in the capture's seconds. */
  offset: number;
  gain: GainNode;
  source: AudioBufferSourceNode | null;
  /** Where in the sound the source began, and when. */
  from: number;
  at: number;
  rate: number;
  /** The performance's time at the last step, to see that it is moving. */
  last: number;
}

/** @internal */
export class FaceSounds {
  #context: AudioContext | null = null;
  readonly #voices = new Map<number, Voice>();
  readonly #listening = new AbortController();
  #idle: ReturnType<typeof setTimeout> | undefined;

  get context(): AudioContext {
    if (!this.#context) {
      const context = (this.#context = new AudioContext());
      // A browser lets a page make sound only once its user has done something.
      const wake = () => void context.resume();
      for (const type of ["pointerdown", "keydown", "touchend"]) {
        addEventListener(type, wake, { capture: true, signal: this.#listening.signal });
      }
    }
    return this.#context;
  }

  /** Gives a performance a sound. */
  add(id: number, buffer: AudioBuffer, offset: number, volume: number): void {
    const gain = this.context.createGain();
    gain.gain.value = volume;
    gain.connect(this.context.destination);
    this.#voices.set(id, {
      buffer, offset, gain, source: null, from: 0, at: 0, rate: 1, last: Number.NaN,
    });
  }

  /** Brings every sound into line with its performance, after a step. */
  update(core: Core): void {
    if (!this.#voices.size) return;
    for (const [id, voice] of this.#voices) {
      const state = core.face_state(id);
      if (!state.length) {
        this.#quiet(voice);
        voice.gain.disconnect();
        this.#voices.delete(id);
        continue;
      }
      const [time, , speed, , paused] = state as unknown as [number, number, number, number, number];
      const moved = !Number.isNaN(voice.last) && time !== voice.last;
      voice.last = time;
      const position = time - voice.offset;
      const wanted = moved && paused !== 1 && speed > 0 && this.context.state === "running";
      if (!wanted || position < 0 || position >= voice.buffer.duration) {
        this.#quiet(voice);
      } else if (!voice.source || voice.rate !== speed ||
        Math.abs(this.#heard(voice) - position) > DRIFT) {
        this.#start(voice, position, speed);
      }
    }
    clearTimeout(this.#idle);
    this.#idle = setTimeout(() => this.silence(), IDLE);
  }

  /** Where in its sound a performance is now, or null if it is silent. */
  position(id: number): number | null {
    const voice = this.#voices.get(id);
    return voice?.source ? this.#heard(voice) : null;
  }

  volume(id: number): number {
    return this.#voices.get(id)?.gain.gain.value ?? 0;
  }

  setVolume(id: number, volume: number): void {
    const voice = this.#voices.get(id);
    if (voice) voice.gain.gain.value = volume;
  }

  /** Turns a sound down over `seconds`, as its face eases away. */
  fade(id: number, seconds: number): void {
    const voice = this.#voices.get(id);
    if (!voice) return;
    const { gain } = voice.gain;
    const now = this.context.currentTime;
    gain.setValueAtTime(gain.value, now);
    gain.linearRampToValueAtTime(0, now + Math.max(seconds, 0.01));
  }

  /** Stops what is playing, until the next step says otherwise. */
  silence(): void {
    clearTimeout(this.#idle);
    for (const voice of this.#voices.values()) this.#quiet(voice);
  }

  dispose(): void {
    this.silence();
    this.#voices.clear();
    this.#listening.abort();
    void this.#context?.close();
    this.#context = null;
  }

  #heard({ from, at, rate }: Voice): number {
    return from + (this.context.currentTime - at) * rate;
  }

  #start(voice: Voice, position: number, rate: number): void {
    this.#quiet(voice);
    const source = this.context.createBufferSource();
    source.buffer = voice.buffer;
    source.playbackRate.value = rate;
    source.connect(voice.gain);
    source.start(0, position);
    Object.assign(voice, { source, from: position, at: this.context.currentTime, rate });
  }

  #quiet(voice: Voice): void {
    voice.source?.stop();
    voice.source?.disconnect();
    voice.source = null;
  }
}
