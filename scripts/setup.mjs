// Installs the wasm toolchain. The wasm-bindgen CLI goes into ./.tools so that
// its version always matches the crate, without touching any global install.

import { readFileSync } from "node:fs";
import { join } from "node:path";
import { root, run } from "./run.mjs";

const manifest = readFileSync(join(root, "crates", "web", "Cargo.toml"), "utf8");
const version = /^wasm-bindgen = "=(.*)"/m.exec(manifest)?.[1];
if (!version) throw new Error("crates/web/Cargo.toml does not pin wasm-bindgen");

run("rustup", ["target", "add", "wasm32-unknown-unknown"]);
run("cargo", ["install", "wasm-bindgen-cli", "--version", version, "--locked", "--root", ".tools"]);
