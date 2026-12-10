// The face capture screen: camera, tracker, calibration, recording and saving.

import { byId, element, message } from "../dom.js";
import { icon, type IconName } from "../ui/icons.js";
import type { Project } from "../project.js";
import {
  average,
  calibrate,
  fileName,
  Recorder,
  WEAK,
  type Capture,
  type Sample,
} from "./recording.js";
import { SOURCE, Tracker, type Seen } from "./tracker.js";

type Mode = "idle" | "countdown" | "calibrating" | "recording";

/** How the meters are grouped, by the start of a shape's name. */
const GROUPS: readonly (readonly [string, RegExp])[] = [
  ["Eyes", /^eye/],
  ["Brows", /^brow/],
  ["Jaw", /^jaw/],
  ["Mouth", /^mouth/],
  ["Other", /./],
];

export interface PanelContext {
  project(): Project | null;
  /** The morph targets of the model being looked at, to mark in the meters. */
  modelShapes(): string[];
  /** A recording was saved into the project. */
  saved(): void;
  /** Shows a tracked face on that model, measured from the relaxed one. */
  perform(face: Sample, neutral: { weights: number[]; head: number[] | null } | null): void;
}

export class CapturePanel {
  /** Seconds counted down before calibrating or recording. */
  countdown = 3;
  /** Seconds the relaxed face is averaged over. */
  calibration = 1.5;
  /** The last recording made. */
  last: Capture | null = null;
  tracker: Tracker | null = null;
  mode: Mode = "idle";

  #stream: MediaStream | null = null;
  #frame = 0;
  #recorder: Recorder | null = null;
  #samples: Sample[] = [];
  #neutral: { weights: number[]; head: number[] | null } | null = null;
  #rest: number[] | null = null;
  #timer = 0;
  #meters = new Map<string, { bar: HTMLElement; value: HTMLElement; row: HTMLElement }>();
  #times: number[] = [];

  readonly #video = byId<HTMLVideoElement>("camera");
  readonly #overlay = byId<HTMLCanvasElement>("overlay");
  readonly #start = byId<HTMLButtonElement>("camera-toggle");
  readonly #calibrate = byId<HTMLButtonElement>("calibrate");
  readonly #record = byId<HTMLButtonElement>("record");

  constructor(private readonly context: PanelContext) {
    this.#start.onclick = () => void (this.#stream ? this.stopCamera() : this.startCamera());
    this.#calibrate.onclick = () => this.calibrate();
    this.#record.onclick = () => void (this.mode === "recording" ? this.stop() : this.record());
    this.#buttons();
  }

  get cameraOn(): boolean {
    return this.#stream !== null;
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
      this.#status("Loading the face tracker…");
      this.tracker ??= await Tracker.create();
      this.#status("Looking for a face…");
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

  /** Turns the camera off. A recording in progress is dropped. */
  stopCamera(): void {
    cancelAnimationFrame(this.#frame);
    clearTimeout(this.#timer);
    this.#stream?.getTracks().forEach((track) => track.stop());
    this.#stream = null;
    this.#video.srcObject = null;
    this.#recorder = null;
    this.#rest = null;
    this.mode = "idle";
    this.#overlay.getContext("2d")!.clearRect(0, 0, this.#overlay.width, this.#overlay.height);
    byId("countdown").textContent = "";
    this.#status("The camera is off.");
    this.#buttons();
  }

  /** Takes what the tracker saw in one frame. */
  feed(seen: Seen | null, time = performance.now() / 1000): void {
    this.#draw(seen);
    this.#times = [...this.#times.filter((t) => t > time - 1), time];
    byId("tracking").textContent = seen
      ? `Face found, ${this.#times.length} frames a second`
      : "No face found";
    if (!seen) return;
    if (this.mode === "calibrating") this.#samples.push(seen);
    if (this.mode === "recording") {
      this.#recorder!.add(seen, time);
      this.#status(
        `Recording: ${this.#recorder!.seconds.toFixed(1)} s, ` +
          `${this.#recorder!.frames.length} frames`,
      );
    }
    this.#measure(seen);
    // Until calibrated, the head's turn is counted from where it first was.
    this.#rest ??= seen.head;
    this.context.perform(seen, this.#neutral ?? {
      weights: seen.weights.map(() => 0),
      head: this.#rest,
    });
  }

  /** Measures the relaxed face, which later strengths are counted from. */
  calibrate(): void {
    this.#count("Relax your face and look at the camera", () => {
      this.mode = "calibrating";
      this.#samples = [];
      this.#status("Hold still…");
      this.#buttons();
      this.#timer = window.setTimeout(() => {
        this.mode = "idle";
        try {
          this.#neutral = average(this.#samples);
          this.#status("Calibrated. Record when you are ready.");
        } catch (error) {
          this.#status(`Not calibrated: ${message(error)}`);
        }
        this.#buttons();
      }, this.calibration * 1000);
    });
  }

  record(): void {
    this.#count("Get ready to perform", () => {
      this.mode = "recording";
      this.#recorder = new Recorder();
      this.#status("Recording. Press Stop when you are done.");
      this.#buttons();
    });
  }

  /** Ends the recording and saves it into the project, or downloads it. */
  async stop(): Promise<void> {
    if (this.mode !== "recording") return;
    this.mode = "idle";
    this.#buttons();
    const saved = byId("saved");
    try {
      const now = new Date();
      const capture = this.#recorder!.finish(this.#neutral, SOURCE, now);
      this.last = capture;
      const path = fileName(now);
      const text = JSON.stringify(capture);
      const project = this.context.project();
      const done = `${capture.frames.length} frames`;
      if (!project) {
        this.#download(path, text);
        this.#status(`Downloaded ${done}. Open a project to save into it instead.`);
        return;
      }
      try {
        await project.create(path, text);
        this.#status(`Saved ${done} to ${path} in ${project.name}.`);
        saved.replaceChildren();
        this.context.saved();
      } catch (error) {
        // Keep the performance even if the folder cannot be written.
        const again = element("button", { onclick: () => this.#download(path, text) },
          "Download the recording");
        saved.replaceChildren(again);
        this.#status(`Not saved to the project: ${message(error)}`);
      }
    } catch (error) {
      this.#status(message(error));
    }
  }

  #count(prompt: string, then: () => void): void {
    clearTimeout(this.#timer);
    this.mode = "countdown";
    this.#buttons();
    const shown = byId("countdown");
    const step = (left: number) => {
      if (left <= 0) {
        shown.textContent = "";
        then();
        return;
      }
      shown.textContent = String(left);
      this.#status(prompt);
      this.#timer = window.setTimeout(() => step(left - 1), 1000);
    };
    step(this.countdown);
  }

  #buttons(): void {
    const on = this.#stream !== null;
    const idle = this.mode === "idle";
    const recording = this.mode === "recording";
    const label = (button: HTMLButtonElement, name: IconName, text: string) =>
      button.replaceChildren(icon(name), text);
    label(this.#start, "camera", on ? "Stop camera" : "Start camera");
    this.#start.classList.toggle("primary", !on);
    label(this.#calibrate, "frame", "Calibrate");
    this.#calibrate.disabled = !on || !idle;
    this.#record.disabled = !on || (!idle && !recording);
    label(this.#record, recording ? "stop" : "record", recording ? "Stop and save" : "Record");
    this.#record.classList.toggle("recording", recording);
    byId("mirror").classList.toggle("live", on);
  }

  #status(text: string): void {
    byId("status").textContent = text;
  }

  #draw(seen: Seen | null): void {
    const canvas = this.#overlay;
    canvas.width = this.#video.videoWidth || 640;
    canvas.height = this.#video.videoHeight || 360;
    const draw = canvas.getContext("2d")!;
    draw.fillStyle = "#6dffb0";
    for (const { x, y } of seen?.points ?? []) {
      draw.fillRect(x * canvas.width - 1, y * canvas.height - 1, 2, 2);
    }
  }

  #measure(sample: Sample): void {
    const list = byId("meters");
    if (this.#meters.size === 0) {
      list.replaceChildren();
      const groups = new Map(
        GROUPS.map(([title]) => [title, element("ul", { ariaLabel: title })] as const),
      );
      for (const name of sample.names) {
        const bar = element("i");
        const value = element("output");
        const weak = WEAK.has(name);
        const row = element(
          "li",
          { title: weak ? "The tracker often leaves this one at 0" : name },
          element("span", {}, name),
          element("b", {}, bar),
          value,
        );
        row.classList.toggle("weak", weak);
        this.#meters.set(name, { bar, value, row });
        const [title] = GROUPS.find(([, begins]) => begins.test(name))!;
        groups.get(title)!.append(row);
      }
      for (const [title, group] of groups) {
        if (group.children.length) list.append(element("h3", {}, title), group);
      }
    }
    const model = new Set(this.context.modelShapes());
    sample.names.forEach((name, i) => {
      const meter = this.#meters.get(name);
      if (!meter) return;
      const strength = calibrate(sample.weights[i]!, this.#neutral?.weights[i]);
      meter.bar.style.width = `${strength * 100}%`;
      meter.value.textContent = strength.toFixed(2);
      meter.row.classList.toggle("in-model", model.has(name));
    });
  }

  #download(path: string, text: string): void {
    const url = URL.createObjectURL(new Blob([text], { type: "application/json" }));
    element("a", { href: url, download: path.split("/").pop()! }).click();
    setTimeout(() => URL.revokeObjectURL(url), 10_000);
  }
}
