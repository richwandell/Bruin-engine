// Google's MediaPipe Hand Landmarker: a video frame in, a hand's 21 points out.
// Like the face tracker, it runs in the browser from files in public/mediapipe.

import { FilesetResolver, HandLandmarker } from "@mediapipe/tasks-vision";

export interface SeenHand {
  /** The points over the image, each 0 to 1 across and down. */
  image: { x: number; y: number }[];
  /** The same points in space, in metres, whatever the hand's distance. */
  world: { x: number; y: number; z: number }[];
}

export class HandTracker {
  private constructor(private readonly landmarker: HandLandmarker) {}

  static async create(base = new URL("mediapipe/", document.baseURI)): Promise<HandTracker> {
    const model = new URL("hand_landmarker.task", base);
    const found = await fetch(model, { method: "HEAD" });
    // A dev server answers a missing file with its page.
    if (!found.ok || found.headers.get("content-type")?.includes("text/html")) {
      throw new Error("The hand model is missing. Run: npm run assets -w bruin-studio");
    }
    const files = await FilesetResolver.forVisionTasks(new URL("wasm", base).href);
    const landmarker = await HandLandmarker.createFromOptions(files, {
      baseOptions: { modelAssetPath: model.href, delegate: "GPU" },
      runningMode: "VIDEO",
      numHands: 1,
    });
    return new HandTracker(landmarker);
  }

  /** The hand in the current frame, if there is one. `time` is in milliseconds. */
  see(video: HTMLVideoElement, time: number): SeenHand | null {
    const result = this.landmarker.detectForVideo(video, time);
    const [image] = result.landmarks;
    const [world] = result.worldLandmarks;
    return image && world ? { image, world } : null;
  }

  close(): void {
    this.landmarker.close();
  }
}
