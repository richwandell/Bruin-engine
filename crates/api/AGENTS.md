# crates/api: the calls TypeScript makes

Package `bruin-api`. A thin, handle based layer over `bruin-core` that holds the
`Engine` and everything else the SDK calls. It draws nothing: an `Engine` is
given something that implements `Renderer`, so that every build of the engine
offers the same calls.

| File in `src/` | Contents |
| --- | --- |
| `lib.rs` | `Engine` and most calls, and the model, scene and menu file types |
| `controls.rs` | More of `Engine`: input, gamepad, frame clock, follow cameras |
| `helpers.rs` | Calls that need no engine: colors, math, shapes, mesh builder, menus |
| `painting.rs` | `Painting`: the calls onto `bruin-core`'s painter |
| `render.rs` | The `Renderer` trait and the types that cross it |
| `error.rs` | `Error`, which a browser receives as a thrown `Error` |
| `browser.rs` | The few calls that need a browser type or a JavaScript function |
| `tests.rs` | Runs calls with no browser and a renderer that draws nothing |

## Rules

- A call here must work without a browser. One that takes or returns something
  only a browser has goes in `browser.rs`.
- The native app's bindings are generated from `lib.rs`, `controls.rs`,
  `helpers.rs` and `painting.rs` ([../native](../native/AGENTS.md)). Run `npm run test:native`
  after adding a call.
- Return `Error` for bad calls; do not panic. `JsError` cannot be made outside
  wasm, which is why it is not used.
- Logic goes in `core`. These calls only translate.
- Public calls take sRGB colors; lighting is linear.
- `wasm-bindgen` is pinned here and in `../web/Cargo.toml`, and must match the
  CLI in `.tools`. After changing the version, run `npm run setup`.

See [../AGENTS.md](../AGENTS.md) for how a feature reaches TypeScript.
