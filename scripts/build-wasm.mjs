// Compiles the engine to wasm and generates the JS bindings into sdk/wasm.

import { existsSync } from "node:fs";
import { join } from "node:path";
import { bindgen, run } from "./run.mjs";

if (!existsSync(bindgen)) {
  console.error("wasm-bindgen is missing. Run: npm run setup");
  process.exit(1);
}

run("cargo", ["build", "--release", "--target", "wasm32-unknown-unknown", "-p", "bruin-wasm"]);
run(bindgen, [
  "--target", "web",
  "--remove-name-section",
  "--remove-producers-section",
  "--out-dir", "sdk/wasm",
  join(process.env.CARGO_TARGET_DIR || "target", "wasm32-unknown-unknown", "release", "bruin_wasm.wasm"),
]);
