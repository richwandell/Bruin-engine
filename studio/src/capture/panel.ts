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
import { Microphone } from "./microphone.js";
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
  /** A recording is about to be made: nothing else should be playing. */
  starting(): void;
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
  /** Open from the countdown to the end of a recording made with sound. */
  #microphone: Microphone | null = null;

  readonly #video = byId<HTMLVideoElement>("camera");
  readonly #overlay = byId<HTMLCanvasElement>("overlay");
  readonly #start = byId<HTMLButtonElement>("camera-toggle");
  readonly #calibrate = byId<HTMLButtonElement>("calibrate");
  readonly #record = byId<HTMLButtonElement>("record");
  readonly #sound = byId<HTMLInputElement>("sound-toggle");

  constructor(private readonly context: PanelContext) {
    this.#start.onclick = () => void (this.#stream ? this.stopCamera() : this.startCamera());
    this.#calibrate.onclick = () => this.calibrate();
    this.#record.onclick = () => void (this.mode === "recording" ? this.stop() : this.record());
    this.#sound.checked = localStorage.getItem("bruin-studio.sound") === "on";
    this.#sound.onchange = () =>
      localStorage.setItem("bruin-studio.sound", this.#sound.checked ? "on" : "off");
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
      // When the camera took the frame, which is when the sound of it was made:
      // later, once it has been tracked, would put the face behind the voice.
      let taken: number | undefined;
      const note: VideoFrameRequestCallback = (_, frame) => {
        taken = frame.captureTime;
        if (this.#stream) this.#video.requestVideoFrameCallback(note);
      };
      this.#video.requestVideoFrameCallback(note);
      const look = () => {
        this.#frame = requestAnimationFrame(look);
        // Each camera frame once, however fast the screen redraws.
        if (this.#video.currentTime === shown || !this.tracker) return;
        shown = this.#video.currentTime;
        try {
          const when = (taken ?? performance.now()) / 1000;
          this.feed(this.tracker.see(this.#video, performance.now()), when);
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
    this.#microphone?.close();
    this.#microphone = null;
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

  record(): void | Promise<void> {
    this.context.starting();
    const count = () =>
      this.#count("Get ready to perform", () => {
        this.mode = "recording";
        this.#recorder = new Recorder();
        this.#microphone?.start();
        this.#status("Recording. Press Stop when you are done.");
        this.#buttons();
      });
    if (!this.#sound.checked) return count();
    // Asked for before the countdown, so that a prompt does not eat the take.
    this.mode = "countdown";
    this.#buttons();
    this.#status("Waiting for the microphone. Allow it if the browser asks.");
    return Microphone.open().then(
      (microphone) => {
        // The camera may have been turned off while the browser asked.
        if (this.mode !== "countdown") return microphone.close();
        this.#microphone = microphone;
        count();
      },
      (error) => {
        this.mode = "idle";
        this.#buttons();
        this.#status(`${message(error)}. Turn off Record sound to record without it.`);
      },
    );
  }

  /** Ends the recording and saves it into the project, or downloads it. */
  async stop(): Promise<void> {
    if (this.mode !== "recording") return;
    this.mode = "idle";
    this.#buttons();
    const saved = byId("saved");
    const microphone = this.#microphone;
    this.#microphone = null;
    const recorder = this.#recorder!;
    try {
      const sound = (await microphone?.stop()) ?? null;
      const now = new Date();
      const capture = recorder.finish(this.#neutral, SOURCE, now);
      const files: [string, Blob | string][] = [];
      if (sound) {
        const file = fileName(now, sound.extension);
        // How long after the first frame the sound began; usually a shade before.
        const offset = Math.round((sound.started - recorder.start) * 1000) / 1000;
        capture.audio = { file: file.split("/").pop()!, offset };
        // First, so that a capture never names a sound that was not saved.
        files.push([file, sound.data]);
      }
      this.last = capture;
      const path = fileName(now);
      files.push([path, JSON.stringify(capture)]);
      const project = this.context.project();
      const done = `${capture.frames.length} frames${sound ? " and their sound" : ""}`;
      const silent = microphone && !sound ? " No sound reached the microphone." : "";
      const download = () => {
        for (const [name, contents] of files) this.#download(name, contents);
      };
      if (!project) {
        download();
        this.#status(`Downloaded ${done}. Open a project to save into it instead.${silent}`);
        return;
      }
      try {
        for (const [name, contents] of files) await project.create(name, contents);
        this.#status(`Saved ${done} to ${path} in ${project.name}.${silent}`);
        saved.replaceChildren();
        this.context.saved();
      } catch (error) {
        // Keep the performance even if the folder cannot be written.
        saved.replaceChildren(
          element("button", { onclick: download }, "Download the recording"));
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
    this.#sound.disabled = !idle;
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

  #download(path: string, contents: Blob | string): void {
    const blob = typeof contents === "string"
      ? new Blob([contents], { type: "application/json" })
      : contents;
    const url = URL.createObjectURL(blob);
    element("a", { href: url, download: path.split("/").pop()! }).click();
    setTimeout(() => URL.revokeObjectURL(url), 10_000);
  }
}
