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
import { rigHand } from "./hands.mjs";

const MODELS = "https://storage.googleapis.com/mediapipe-models";
/** The trackers' models, each with the checksum it must have. */
const TRACKERS = {
  "face_landmarker.task": [
    "face_landmarker/face_landmarker/float16/1",
    "64184e229b263107bc2b804c6625db1341ff2bb731874b0bcc2fe6544e0bc9ff",
  ],
  "hand_landmarker.task": [
    "hand_landmarker/hand_landmarker/float16/1",
    "fbc2a30080c3c557093b5ddfc334698132eb341044ccee322ccf8bcf3607cde1",
  ],
};

const here = dirname(fileURLToPath(import.meta.url));
const output = join(here, "public", "mediapipe");
const library = dirname(createRequire(import.meta.url).resolve("@mediapipe/tasks-vision"));
await mkdir(output, { recursive: true });
await cp(join(library, "wasm"), join(output, "wasm"), { recursive: true });

// The hand the Hands screen drives, with its licence beside it.
const hands = dirname(
  createRequire(import.meta.url).resolve("@webxr-input-profiles/assets/package.json"),
);
await mkdir(join(here, "public", "hands"), { recursive: true });
for (const side of ["left", "right"]) {
  const glb = await readFile(join(hands, "dist", "profiles", "generic-hand", `${side}.glb`));
  await writeFile(join(here, "public", "hands", `${side}.glb`), rigHand(glb, side));
}
await cp(join(hands, "LICENSE.md"), join(here, "public", "hands", "LICENSE.md"));

const sample = join(here, "public", "sample");
await rm(sample, { recursive: true, force: true });
await cp(join(here, "..", "examples", "courtyard", "public"), join(sample, "public"), {
  recursive: true,
});
const files = (await readdir(sample, { recursive: true, withFileTypes: true }))
  .filter((entry) => entry.isFile() && entry.name !== ".DS_Store")
  .map((entry) => relative(sample, join(entry.parentPath, entry.name)).split(sep).join("/"));
await writeFile(join(sample, "manifest.json"), JSON.stringify(files.sort()));

const digest = (bytes) => createHash("sha256").update(bytes).digest("hex");
for (const [name, [folder, checksum]] of Object.entries(TRACKERS)) {
  const path = join(output, name);
  const present = await readFile(path).catch(() => null);
  if (present && digest(present) === checksum) continue;
  console.log(`Downloading ${name} from Google`);
  const url = `${MODELS}/${folder}/${name}`;
  const response = await fetch(url);
  if (!response.ok) throw new Error(`${url}: ${response.status} ${response.statusText}`);
  const bytes = Buffer.from(await response.arrayBuffer());
  if (digest(bytes) !== checksum) {
    throw new Error(`${name} is not the expected one (sha256 ${digest(bytes)})`);
  }
  await writeFile(path, bytes);
  console.log(`${(bytes.length / 1e6).toFixed(1)} MB`);
}
