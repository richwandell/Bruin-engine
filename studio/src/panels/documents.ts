// Shows a file that is not drawn in 3D: text, a picture, sound, video or a face
// recording.

import { calibrate, parseCapture, peaks, type Capture } from "../capture/recording.js";
import { byId, element } from "../dom.js";

const IMAGES = /\.(png|jpe?g|webp|gif|svg)$/i;
const SOUNDS = /\.(mp3|wav|ogg|m4a)$/i;
const VIDEOS = /\.(mp4|webm|mov)$/i;
const TEXT =
  /(\.(ts|tsx|js|mjs|cjs|json|md|txt|html|css|rs|toml|lock|py|sh|ya?ml|csv|xml|wgsl|glsl)|(^|\/)(LICENSE|NOTICE|\.gitignore))$/i;
/** Longer text is cut off. */
const MOST_TEXT = 400_000;

let link: string | null = null;

export function clearDocument(): void {
  if (link) URL.revokeObjectURL(link);
  link = null;
  byId("preview").replaceChildren();
}

/** Fills the preview with a file's contents. `current` says if it is still wanted. */
export async function showDocument(
  file: File,
  path: string,
  current: () => boolean,
): Promise<void> {
  clearDocument();
  const preview = byId("preview");
  /** A link to the file's contents, with its type, which a disk file may lack. */
  const address = () => {
    const typed = /\.svg$/i.test(path) ? new Blob([file], { type: "image/svg+xml" }) : file;
    link = URL.createObjectURL(typed);
    return link;
  };
  preview.className = "";
  if (IMAGES.test(path)) {
    preview.className = "centered";
    preview.append(element("img", { src: address(), alt: path }));
  } else if (SOUNDS.test(path)) {
    preview.className = "centered";
    preview.append(element("audio", { src: address(), controls: true }));
  } else if (VIDEOS.test(path)) {
    preview.className = "centered";
    preview.append(element("video", { src: address(), controls: true, loop: true }));
  } else if (TEXT.test(path)) {
    // Recordings are long, so they are read whole to be recognized.
    const whole = path.endsWith(".json") && file.size <= MOST_TEXT * 50;
    const text = await (whole ? file : file.slice(0, MOST_TEXT)).text();
    if (!current()) return;
    const capture = whole ? parseCapture(text) : null;
    if (capture) {
      preview.append(...describe(capture));
    } else {
      const lines = text.slice(0, MOST_TEXT);
      const numbers = lines.split("\n").map((_, i) => i + 1).join("\n");
      preview.className = "code";
      preview.append(element("pre", { className: "numbers" }, numbers), element("pre", {}, lines));
      if (file.size > MOST_TEXT) preview.append(element("p", {}, "The rest is not shown."));
    }
  } else {
    preview.className = "centered";
    preview.append(element("p", { className: "empty" }, "There is no preview for this kind of file."));
  }
}

/** A recording: how long, and how each shape that moved changes over it. */
function describe(capture: Capture): HTMLElement[] {
  const seconds = capture.frames.at(-1)?.t ?? 0;
  const rate = seconds > 0 ? (capture.frames.length - 1) / seconds : 0;
  const summary = element(
    "p",
    { className: "summary" },
    `Face capture: ${seconds.toFixed(1)} s, ${capture.frames.length} frames ` +
      `(${rate.toFixed(0)} a second), ${capture.neutral ? "calibrated" : "not calibrated"}, ` +
      `${capture.audio ? `with sound (${capture.audio.file})` : "no sound"}. ` +
      `${capture.source}.`,
  );
  const moved = peaks(capture)
    .filter(({ peak }) => peak >= 0.1)
    .sort((a, b) => b.peak - a.peak);
  const rows = moved.map(({ name, peak }) => {
    const index = capture.shapes.indexOf(name);
    const graph = element("canvas", { width: 600, height: 36 });
    const draw = graph.getContext("2d")!;
    draw.beginPath();
    draw.moveTo(0, graph.height);
    capture.frames.forEach((frame, i) => {
      const x = seconds > 0 ? (frame.t / seconds) * graph.width : i;
      const value = calibrate(frame.weights[index]!, capture.neutral?.[index]);
      draw.lineTo(x, graph.height - 1 - value * (graph.height - 2));
    });
    draw.strokeStyle = "#ff4f8b";
    draw.lineWidth = 1.5;
    draw.stroke();
    draw.lineTo(graph.width, graph.height);
    draw.fillStyle = "#ff4f8b22";
    draw.fill();
    return element(
      "tr",
      {},
      element("th", {}, name),
      element("td", {}, graph),
      element("td", {}, peak.toFixed(2)),
    );
  });
  const table = element("table", { className: "capture" }, ...rows);
  const quiet = element("p", { className: "empty" },
    `${capture.shapes.length - moved.length} shapes stayed near 0.`);
  return [summary, table, quiet];
}
