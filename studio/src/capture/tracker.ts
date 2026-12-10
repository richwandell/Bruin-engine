// Google's MediaPipe Face Landmarker: a video frame in, blend shapes out. It
// runs in the browser, from files that setup.mjs puts in public/mediapipe.

import { FaceLandmarker, FilesetResolver } from "@mediapipe/tasks-vision";
import type { Sample } from "./recording.js";

export const SOURCE = "MediaPipe Face Landmarker";

export interface Seen extends Sample {
  /** The face mesh's points over the image, each 0 to 1 across and down. */
  points: { x: number; y: number }[];
}

export class Tracker {
  private constructor(private readonly landmarker: FaceLandmarker) {}

  static async create(base = new URL("mediapipe/", document.baseURI)): Promise<Tracker> {
    const model = new URL("face_landmarker.task", base);
    const found = await fetch(model, { method: "HEAD" });
    // A dev server answers a missing file with its page.
    if (!found.ok || found.headers.get("content-type")?.includes("text/html")) {
      throw new Error("The face model is missing. Run: npm run assets -w bruin-studio");
    }
    const files = await FilesetResolver.forVisionTasks(new URL("wasm", base).href);
    const landmarker = await FaceLandmarker.createFromOptions(files, {
      baseOptions: { modelAssetPath: model.href, delegate: "GPU" },
      runningMode: "VIDEO",
      numFaces: 1,
      outputFaceBlendshapes: true,
      outputFacialTransformationMatrixes: true,
    });
    return new Tracker(landmarker);
  }

  /** The face in the current frame, if there is one. `time` is in milliseconds. */
  see(video: HTMLVideoElement, time: number): Seen | null {
    const result = this.landmarker.detectForVideo(video, time);
    const shapes = result.faceBlendshapes?.[0]?.categories;
    const points = result.faceLandmarks[0];
    if (!shapes?.length || !points) return null;
    // "_neutral" is the tracker's own score for a blank face, not a shape.
    const named = shapes.filter((shape) => shape.categoryName !== "_neutral");
    const head = result.facialTransformationMatrixes?.[0]?.data;
    return {
      names: named.map((shape) => shape.categoryName),
      weights: named.map((shape) => shape.score),
      head: head ? Array.from(head) : null,
      points,
    };
  }

  close(): void {
    this.landmarker.close();
  }
}
