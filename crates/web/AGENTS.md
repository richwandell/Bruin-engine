# crates/web: the browser build

Package `bruin-wasm`. Build from the repository root with `npm run build:wasm`,
which writes `sdk/wasm`.

It joins the calls TypeScript makes ([../api](../api/AGENTS.md)) to the bgfx
renderer ([../render](../render/AGENTS.md)), and holds only what that takes in a
browser.

| File in `src/` | Contents |
| --- | --- |
| `lib.rs` | `create_engine` |
| `canvas.rs` | The canvas as a surface for the renderer, and image pixels for it |
| `bin/bruin_engine.rs` | The program Emscripten builds |

It is built with Emscripten (`wasm32-unknown-emscripten`), so that C++ can be
linked in. Emscripten makes a program, not a library: `src/bin/bruin_engine.rs`
is that program, and the exports of this crate and `bruin-api` come with it. Its
link settings are in `scripts/build-wasm.mjs`, as is the wrapper that gives the
SDK named exports. `wasm-bindgen` calls its Emscripten output experimental, so
run all the tests after changing either version.

Rust is built with wasm's vector instructions (`+simd128`), which makes
painting a fifth faster. Browsers have had them since 2023 at the latest.

`wasm-bindgen` is pinned in `Cargo.toml` and in `../api/Cargo.toml`, and must
match the CLI in `.tools`. After changing the version, run `npm run setup`.

See [../AGENTS.md](../AGENTS.md) for how a feature reaches TypeScript.
