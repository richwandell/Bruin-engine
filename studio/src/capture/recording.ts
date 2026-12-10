// A face performance as numbers: what is saved to a project, and how it is read.
// No browser or tracker here, so that Node tests can run it.

export const FORMAT = "bruin-face-capture";

export interface Frame {
  /** Seconds from the start of the recording. */
  t: number;
  /** Each shape's strength from 0 to 1, in the order of `shapes`, as tracked. */
  weights: number[];
  /**
   * Where the head is: the tracker's 4 by 4 transformation matrix, 16 numbers
   * as it gives them. Null if it gave none.
   */
  head: number[] | null;
}

export interface Capture {
  format: typeof FORMAT;
  version: 1;
  createdAt: string;
  source: string;
  /** ARKit blend shape names, such as "jawOpen". */
  shapes: string[];
  /** The performer's relaxed face, to subtract; null if it was not measured. */
  neutral: number[] | null;
  /** The head matrix while relaxed. */
  neutralHead: number[] | null;
  frames: Frame[];
  /**
   * The sound recorded with it: a file beside this one, and when it starts, in
   * seconds from the first frame.
   */
  audio?: { file: string; offset: number };
}

export interface Sample {
  names: string[];
  weights: number[];
  head: number[] | null;
}

/**
 * Shapes that people report MediaPipe leaves near zero whatever the face does.
 * It has no tongue shape at all.
 */
export const WEAK = new Set(["cheekPuff", "noseSneerLeft", "noseSneerRight"]);

const round = (value: number) => Math.round(value * 10000) / 10000;

/** A strength measured from the relaxed face: 0 there, still 1 at full. */
export function calibrate(weight: number, neutral = 0, gain = 1): number {
  const span = Math.max(1 - neutral, 1e-3);
  return Math.min(Math.max(((weight - neutral) / span) * gain, 0), 1);
}

/** The average face over some samples, used as the neutral one. */
export function average(samples: readonly Sample[]): { weights: number[]; head: number[] | null } {
  if (samples.length === 0) throw new Error("No face was seen");
  const mean = (lists: number[][]) =>
    lists[0]!.map((_, i) => round(lists.reduce((sum, list) => sum + list[i]!, 0) / lists.length));
  const heads = samples.flatMap((sample) => (sample.head ? [sample.head] : []));
  return {
    weights: mean(samples.map((sample) => sample.weights)),
    head: heads.length ? mean(heads) : null,
  };
}

export class Recorder {
  readonly frames: Frame[] = [];
  #names: string[] | null = null;
  #start = 0;

  /** `time` is in seconds, from any fixed moment. */
  add(sample: Sample, time: number): void {
    if (!this.#names) {
      this.#names = [...sample.names];
      this.#start = time;
    } else if (sample.names.join() !== this.#names.join()) {
      throw new Error("The tracker changed its shapes during a recording");
    }
    this.frames.push({
      // A camera's own times may be a shade behind the clock used before them.
      t: Math.max(round(time - this.#start), this.seconds),
      weights: sample.weights.map(round),
      head: sample.head?.map(round) ?? null,
    });
  }

  /** The time of the first frame, on the clock `add` was given. */
  get start(): number {
    return this.#start;
  }

  get seconds(): number {
    return this.frames.at(-1)?.t ?? 0;
  }

  finish(
    neutral: { weights: number[]; head: number[] | null } | null,
    source: string,
    createdAt = new Date(),
  ): Capture {
    if (!this.#names) throw new Error("Nothing was recorded: no face was seen");
    return {
      format: FORMAT,
      version: 1,
      createdAt: createdAt.toISOString(),
      source,
      shapes: this.#names,
      neutral: neutral?.weights ?? null,
      neutralHead: neutral?.head ?? null,
      frames: this.frames,
    };
  }
}

/** The capture in a file's text, or null if it is some other JSON. */
export function parseCapture(text: string): Capture | null {
  let value: Partial<Capture> | null;
  try {
    value = JSON.parse(text) as Partial<Capture> | null;
  } catch {
    return null;
  }
  if (value?.format !== FORMAT || !Array.isArray(value.shapes) || !Array.isArray(value.frames)) {
    return null;
  }
  const count = value.shapes.length;
  const whole = value.frames.every((frame) => frame.weights?.length === count);
  return whole ? (value as Capture) : null;
}

/** The strongest each shape gets, measured from the neutral face. */
export function peaks(capture: Capture): { name: string; peak: number }[] {
  return capture.shapes.map((name, i) => ({
    name,
    peak: capture.frames.reduce(
      (most, frame) => Math.max(most, calibrate(frame.weights[i]!, capture.neutral?.[i])),
      0,
    ),
  }));
}

/** Where a project keeps its recordings: with the originals it cannot remake. */
export const CAPTURES = "assets/source/captures";

/** Where a recording made at `date` is saved in a project. */
export function fileName(date: Date, extension = "json"): string {
  const two = (n: number) => String(n).padStart(2, "0");
  const day = `${date.getFullYear()}${two(date.getMonth() + 1)}${two(date.getDate())}`;
  const time = `${two(date.getHours())}${two(date.getMinutes())}${two(date.getSeconds())}`;
  return `${CAPTURES}/face-${day}-${time}.${extension}`;
}
