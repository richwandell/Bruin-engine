#!/usr/bin/env bash
# Installs the wasm toolchain. The wasm-bindgen CLI goes into ./.tools so that
# its version always matches the crate, without touching any global install.
set -euo pipefail
cd "$(dirname "$0")/.."

version=$(sed -n 's/^wasm-bindgen = "=\(.*\)"/\1/p' crates/web/Cargo.toml)

rustup target add wasm32-unknown-unknown
cargo install wasm-bindgen-cli --version "$version" --locked --root .tools
