// Records the performer's voice while their face is recorded.

import { message } from "../dom.js";

/** The formats to record in, best first: every browser can play AAC. */
const FORMATS = ["audio/mp4;codecs=mp4a.40.2", "audio/webm;codecs=opus"];

export interface Sound {
  data: Blob;
  /** `"m4a"` or `"webm"`. */
  extension: string;
  /** When it began, in seconds on the clock of `performance.now`. */
  started: number;
}

export class Microphone {
  readonly #chunks: Blob[] = [];
  #recorder: MediaRecorder | null = null;
  #started = 0;

  private constructor(private readonly stream: MediaStream) {}

  /** Asks for the microphone. Nothing is recorded until `start`. */
  static async open(): Promise<Microphone> {
    try {
      return new Microphone(await navigator.mediaDevices.getUserMedia({ audio: true }));
    } catch (error) {
      throw new Error(`The microphone could not start: ${message(error)}`);
    }
  }

  start(): void {
    const mimeType = FORMATS.find((type) => MediaRecorder.isTypeSupported(type));
    const recorder = new MediaRecorder(this.stream, mimeType ? { mimeType } : {});
    this.#started = performance.now() / 1000;
    recorder.onstart = () => (this.#started = performance.now() / 1000);
    recorder.ondataavailable = (event) => this.#chunks.push(event.data);
    recorder.start();
    this.#recorder = recorder;
  }

  /** Ends the recording and lets go of the microphone. Null if nothing came. */
  async stop(): Promise<Sound | null> {
    const recorder = this.#recorder;
    if (recorder && recorder.state !== "inactive") {
      await new Promise((done) => {
        recorder.onstop = done;
        recorder.stop();
      });
    }
    this.close();
    const type = recorder?.mimeType ?? "";
    const data = new Blob(this.#chunks, { type });
    if (!data.size) return null;
    const extension = type.startsWith("audio/mp4") ? "m4a" : "webm";
    return { data, extension, started: this.#started };
  }

  /** Lets go of the microphone, dropping what was recorded. */
  close(): void {
    if (this.#recorder?.state === "recording") this.#recorder.stop();
    this.stream.getTracks().forEach((track) => track.stop());
  }
}
