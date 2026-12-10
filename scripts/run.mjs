// What the toolchain scripts share: where the repository is, and running its
// tools the same way on every system.

import { spawnSync } from "node:child_process";
import { join } from "node:path";
import { fileURLToPath } from "node:url";

export const root = fileURLToPath(new URL("..", import.meta.url));

/** Where `setup.mjs` installs the wasm-bindgen CLI. */
export const bindgen = join(
  root, ".tools", "bin", process.platform === "win32" ? "wasm-bindgen.exe" : "wasm-bindgen",
);

/** Runs a program at the repository root, and exits if it fails. */
export function run(program, args) {
  const done = spawnSync(program, args, { cwd: root, stdio: "inherit" });
  if (done.error?.code === "ENOENT") {
    console.error(`${program} was not found. Install Rust with rustup: https://rustup.rs`);
    process.exit(1);
  }
  if (done.error) throw done.error;
  if (done.status !== 0) process.exit(done.status ?? 1);
}
