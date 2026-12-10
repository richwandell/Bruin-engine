// Installs the wasm toolchain. The wasm-bindgen CLI and Emscripten go into
// ./.tools so that their versions are the ones the engine is tested with,
// without touching any global install.

import { existsSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { emsdk, root, run } from "./run.mjs";

const EMSCRIPTEN = "7.0.4";

const manifest = readFileSync(join(root, "crates", "web", "Cargo.toml"), "utf8");
const version = /^wasm-bindgen = "=(.*)"/m.exec(manifest)?.[1];
if (!version) throw new Error("crates/web/Cargo.toml does not pin wasm-bindgen");

run("rustup", ["target", "add", "wasm32-unknown-emscripten"]);
run("cargo", ["install", "wasm-bindgen-cli", "--version", version, "--locked", "--root", ".tools"]);

if (!existsSync(join(emsdk, "emsdk.py"))) {
  run("git", ["clone", "--depth", "1", "https://github.com/emscripten-core/emsdk.git", emsdk]);
}
// Both do nothing when it is already there.
const python = process.platform === "win32" ? "python" : "python3";
for (const step of ["install", "activate"]) run(python, [join(emsdk, "emsdk.py"), step, EMSCRIPTEN]);
