#!/usr/bin/env bash
# Compiles the engine to wasm and generates the JS bindings into sdk/wasm.
set -euo pipefail
cd "$(dirname "$0")/.."

if [[ ! -x .tools/bin/wasm-bindgen ]]; then
  echo "wasm-bindgen is missing. Run: npm run setup" >&2
  exit 1
fi

cargo build --release --target wasm32-unknown-unknown -p engine-wasm
.tools/bin/wasm-bindgen \
  --target web \
  --remove-name-section \
  --remove-producers-section \
  --out-dir sdk/wasm \
  "${CARGO_TARGET_DIR:-target}/wasm32-unknown-unknown/release/engine_wasm.wasm"
