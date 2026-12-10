// Puts what the studio serves but Git does not hold into public/: the courtyard
// demo as a sample project, the face tracker's wasm files from the npm package,
// and Google's face model, downloaded once.
//
//   node setup.mjs

import { createHash } from "node:crypto";
import { cp, mkdir, readdir, readFile, rm, writeFile } from "node:fs/promises";
import { createRequire } from "node:module";
import { dirname, join, relative, sep } from "node:path";
import { fileURLToPath } from "node:url";

const MODEL =
  "https://storage.googleapis.com/mediapipe-models/face_landmarker/face_landmarker/float16/1/face_landmarker.task";
const SHA256 = "64184e229b263107bc2b804c6625db1341ff2bb731874b0bcc2fe6544e0bc9ff";

const here = dirname(fileURLToPath(import.meta.url));
const output = join(here, "public", "mediapipe");
const library = dirname(createRequire(import.meta.url).resolve("@mediapipe/tasks-vision"));
await mkdir(output, { recursive: true });
await cp(join(library, "wasm"), join(output, "wasm"), { recursive: true });

const sample = join(here, "public", "sample");
await rm(sample, { recursive: true, force: true });
await cp(join(here, "..", "examples", "courtyard", "public"), join(sample, "public"), {
  recursive: true,
});
const files = (await readdir(sample, { recursive: true, withFileTypes: true }))
  .filter((entry) => entry.isFile() && entry.name !== ".DS_Store")
  .map((entry) => relative(sample, join(entry.parentPath, entry.name)).split(sep).join("/"));
await writeFile(join(sample, "manifest.json"), JSON.stringify(files.sort()));

const path = join(output, "face_landmarker.task");
const digest = (bytes) => createHash("sha256").update(bytes).digest("hex");
const present = await readFile(path).catch(() => null);
if (!present || digest(present) !== SHA256) {
  console.log("Downloading the face model from Google");
  const response = await fetch(MODEL);
  if (!response.ok) throw new Error(`${MODEL}: ${response.status} ${response.statusText}`);
  const bytes = Buffer.from(await response.arrayBuffer());
  if (SHA256 && digest(bytes) !== SHA256) {
    throw new Error(`The downloaded model is not the expected one (sha256 ${digest(bytes)})`);
  }
  await writeFile(path, bytes);
  console.log(`${(bytes.length / 1e6).toFixed(1)} MB, sha256 ${digest(bytes)}`);
}
