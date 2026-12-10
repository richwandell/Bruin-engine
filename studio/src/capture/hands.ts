// The hand screen: camera, tracker and calibration, with a test hand following.

import type { Digit, HandMeasurement } from "bruin-engine";
import { byId, element, message } from "../dom.js";
import { icon, type IconName } from "../ui/icons.js";
import { HandTracker, type SeenHand } from "./hand-tracker.js";

export type Side = "left" | "right";

const DIGITS: readonly Digit[] = ["thumb", "index", "middle", "ring", "little"];
/** The lines drawn between a tracked hand's points. */
const BONES = [
  [0, 1, 2, 3, 4], [0, 5, 6, 7, 8], [9, 10, 11, 12], [13, 14, 15, 16], [0, 17, 18, 19, 20],
  [5, 9, 13, 17],
];

export interface HandContext {
  /** Reads a pose from a tracked hand. Null while the 3D view is not ready. */
  measure(seen: SeenHand, side: Side, neutral: HandMeasurement | null): HandMeasurement | null;
  /** Shows a pose on the test hand. */
  perform(pose: HandMeasurement): void;
  /** The performer chose their other hand. */
  sideChanged(side: Side): void;
}

export class HandPanel {
  /** Seconds counted down before calibrating. */
  countdown = 3;
  /** Seconds the open hand is averaged over. */
  calibration = 1;
  tracker: HandTracker | null = null;

  #stream: MediaStream | null = null;
  #frame = 0;
  #timer = 0;
  #busy = false;
  #samples: HandMeasurement[] | null = null;
  #neutral: HandMeasurement | null = null;
  /** The pose last shown, which the next is blended with. */
  #shown: HandMeasurement | null = null;

  readonly #video = byId<HTMLVideoElement>("hand-camera");
  readonly #overlay = byId<HTMLCanvasElement>("hand-overlay");
  readonly #start = byId<HTMLButtonElement>("hand-toggle");
  readonly #calibrate = byId<HTMLButtonElement>("hand-calibrate");
  readonly #side = byId<HTMLSelectElement>("hand-side");

  constructor(private readonly context: HandContext) {
    this.#start.onclick = () => void (this.#stream ? this.stopCamera() : this.startCamera());
    this.#calibrate.onclick = () => this.calibrate();
    this.#side.value = localStorage.getItem("bruin-studio.hand") === "left" ? "left" : "right";
    this.#side.onchange = () => {
      localStorage.setItem("bruin-studio.hand", this.side);
      // The other hand rests differently.
      this.#neutral = this.#shown = null;
      this.context.sideChanged(this.side);
    };
    this.#buttons();
  }

  /** The performer's hand being tracked. */
  get side(): Side {
    return this.#side.value as Side;
  }

  get cameraOn(): boolean {
    return this.#stream !== null;
  }

  get calibrated(): boolean {
    return this.#neutral !== null;
  }

  async startCamera(): Promise<void> {
    this.#start.disabled = true;
    try {
      this.#status("Waiting for the camera. Allow it if the browser asks.");
      this.#stream = await navigator.mediaDevices.getUserMedia({
        video: { width: { ideal: 1280 }, height: { ideal: 720 }, facingMode: "user" },
        audio: false,
      });
      this.#video.srcObject = this.#stream;
      await this.#video.play();
      this.#status("Loading the hand tracker…");
      this.tracker ??= await HandTracker.create();
      this.#status("Hold one hand up to the camera.");
      let shown = -1;
      const look = () => {
        this.#frame = requestAnimationFrame(look);
        // Each camera frame once, however fast the screen redraws.
        if (this.#video.currentTime === shown || !this.tracker) return;
        shown = this.#video.currentTime;
        try {
          this.feed(this.tracker.see(this.#video, performance.now()));
        } catch (error) {
          this.stopCamera();
          this.#status(`The tracker failed: ${message(error)}`);
        }
      };
      look();
    } catch (error) {
      this.stopCamera();
      this.#status(`The camera could not start: ${message(error)}`);
    } finally {
      this.#start.disabled = false;
      this.#buttons();
    }
  }

  stopCamera(): void {
    cancelAnimationFrame(this.#frame);
    clearTimeout(this.#timer);
    this.#stream?.getTracks().forEach((track) => track.stop());
    this.#stream = null;
    this.#video.srcObject = null;
    this.#busy = false;
    this.#samples = this.#shown = null;
    this.#overlay.getContext("2d")!.clearRect(0, 0, this.#overlay.width, this.#overlay.height);
    byId("hand-countdown").textContent = "";
    byId("hand-tracking").textContent = "";
    this.#status("The camera is off.");
    this.#buttons();
  }

  /** Takes what the tracker saw in one frame. */
  feed(seen: SeenHand | null): void {
    this.#draw(seen);
    byId("hand-tracking").textContent = seen ? "Hand found" : "No hand found";
    if (!seen) return;
    const raw = this.context.measure(seen, this.side, null);
    if (!raw) return;
    this.#samples?.push(raw);
    const pose = this.#neutral ? this.context.measure(seen, this.side, this.#neutral)! : raw;
    // Half way from the last, to steady the tracker's trembling.
    const last = this.#shown;
    if (last) {
      for (const digit of DIGITS) {
        const [now, before] = [pose[digit], last[digit]];
        now.curl = now.curl.map((c, i) => (c + before.curl[i]!) / 2) as typeof now.curl;
        now.spread = (now.spread + before.spread) / 2;
      }
    }
    this.#shown = pose;
    this.context.perform(pose);
    this.#measure(pose);
  }

  /** Measures the open hand, which later bends are counted from. */
  calibrate(): void {
    clearTimeout(this.#timer);
    this.#busy = true;
    this.#buttons();
    const shown = byId("hand-countdown");
    const step = (left: number) => {
      if (left > 0) {
        shown.textContent = String(left);
        this.#status("Hold your hand open and flat, fingers together.");
        this.#timer = window.setTimeout(() => step(left - 1), 1000);
        return;
      }
      shown.textContent = "";
      this.#status("Hold still…");
      this.#samples = [];
      this.#timer = window.setTimeout(() => {
        const samples = this.#samples!;
        this.#samples = null;
        this.#busy = false;
        if (samples.length) {
          this.#neutral = average(samples);
          this.#shown = null;
          this.#status("Calibrated. Try a fist, pointing and counting.");
        } else {
          this.#status("Not calibrated: no hand was seen.");
        }
        this.#buttons();
      }, this.calibration * 1000);
    };
    step(this.countdown);
  }

  #buttons(): void {
    const on = this.#stream !== null;
    const label = (button: HTMLButtonElement, name: IconName, text: string) =>
      button.replaceChildren(icon(name), text);
    label(this.#start, "camera", on ? "Stop camera" : "Start camera");
    this.#start.classList.toggle("primary", !on);
    label(this.#calibrate, "frame", "Calibrate");
    this.#calibrate.disabled = !on || this.#busy;
    byId("hand-mirror").classList.toggle("live", on);
  }

  #status(text: string): void {
    byId("hand-status").textContent = text;
  }

  #draw(seen: SeenHand | null): void {
    const canvas = this.#overlay;
    canvas.width = this.#video.videoWidth || 640;
    canvas.height = this.#video.videoHeight || 360;
    const draw = canvas.getContext("2d")!;
    if (!seen) return;
    const at = (i: number) =>
      [seen.image[i]!.x * canvas.width, seen.image[i]!.y * canvas.height] as const;
    draw.strokeStyle = "#6dffb0";
    draw.lineWidth = 3;
    for (const [first, ...rest] of BONES) {
      draw.beginPath();
      draw.moveTo(...at(first!));
      for (const i of rest) draw.lineTo(...at(i));
      draw.stroke();
    }
    draw.fillStyle = "#fff";
    seen.image.forEach((_, i) => draw.fillRect(at(i)[0] - 3, at(i)[1] - 3, 6, 6));
  }

  /** A bar for each joint, from the knuckle out. */
  #measure(pose: HandMeasurement): void {
    byId("hand-meters").replaceChildren(
      ...DIGITS.flatMap((digit) => [
        element("h3", {}, digit),
        element("ul", { ariaLabel: digit }, ...pose[digit].curl.map((curl, i) => {
          const bar = element("i");
          bar.style.width = `${Math.max(curl, 0) * 100}%`;
          return element(
            "li",
            {},
            element("span", {}, ["knuckle", "middle", "tip"][i]!),
            element("b", {}, bar),
            element("output", {}, curl.toFixed(2)),
          );
        })),
      ]),
    );
  }
}

function average(samples: readonly HandMeasurement[]): HandMeasurement {
  const mean = (of: (pose: HandMeasurement) => number) =>
    samples.reduce((sum, pose) => sum + of(pose), 0) / samples.length;
  return Object.fromEntries(
    DIGITS.map((digit) => [
      digit,
      {
        curl: [0, 1, 2].map((i) => mean((p) => p[digit].curl[i]!)),
        spread: mean((p) => p[digit].spread),
      },
    ]),
  ) as HandMeasurement;
}
