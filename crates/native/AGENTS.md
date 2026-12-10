# crates/native: games without a browser

Package `bruin-native`: a program that opens a window and runs a game's bundled
JavaScript in QuickJS, with the engine's calls going straight to Rust and
drawing done by [../render](../render/AGENTS.md). macOS only so far.

```sh
npm run native:orbs                                   # bundle Orb Collector and run it
node scripts/build-native.mjs <game folder>           # any game
npm run test:native
```

The game and the SDK are the same ones the browser runs.
`scripts/build-native.mjs` bundles `src/main.ts` into
`<game>/build/native/game.js` with the SDK's wasm module swapped for
`bruin:wasm`, then starts the app with the folder the game's Vite configuration
ships.

| File | Contents |
| --- | --- |
| `build.rs` | Writes the bindings and `bruin:wasm` from the source of `bruin-api` |
| `src/js.rs` | QuickJS, argument conversion, the host functions |
| `src/prelude.js` | The browser the SDK and a game expect: events, frames, `fetch`, `URL`, `Blob` and so on |
| `src/app.rs` | The window, and its events turned into DOM events |
| `src/surface.rs` | The window as a surface for the renderer |
| `src/main.rs` | Command line |

Options, after the bundle: `--assets <folder>`, `--title <text>`,
`--frames <count>` (then quit, failing if anything went uncaught),
`--screenshot <file.png>` and `--press <KeyW,Space>`. From the build script,
put them after `--`.

## Bindings

A call added to `bruin-api` appears here by itself. `build.rs` reads `lib.rs`,
`controls.rs` and `helpers.rs`; a type it has no conversion for stops the build,
and gets an `Argument` or `Give` implementation in `src/js.rs`. What is in
`browser.rs` is written by hand (`js.rs`, and the end of `script` in
`build.rs`), so a new browser-only call needs its native half there.

## Rules

- There is one canvas, which fills the window. Whatever a game asks the
  document for, it gets that canvas: **HTML elements do not exist here**, so
  menus and HUDs must be drawn with `engine.ui`.
- Only add to `prelude.js` what the SDK or a game uses.
- Anything thrown and not caught is printed and fails a `--frames` run.

## Not there yet

Gamepads, sound (`AudioContext`, so a face capture with sound fails), saving
(`localStorage`), a browser canvas for painting textures, workers, network
requests, and packaging as an app to hand to someone.
