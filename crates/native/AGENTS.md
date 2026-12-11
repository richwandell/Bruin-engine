# crates/native: games without a browser

Package `bruin-native`: a program that opens a window and runs a game's bundled
JavaScript in QuickJS, with the engine's calls going straight to Rust and
drawing done by [../render](../render/AGENTS.md). macOS only so far. `npm run package` in
a game makes a double-clickable app of it (see Packaging).

```sh
npm run native:orbs                                   # bundle Orb Collector and run it
npm run native                                       # in a game: build and run it
npm run test:native
```

The game and the SDK are the same ones the browser runs.
The `bruin-native` command (`../../sdk/bin/native.mjs`) bundles `src/main.ts` into
`<game>/build/native/game.js` with the SDK's wasm module swapped for
`bruin:wasm`, then starts the app with the folder the game's Vite configuration
ships.

| File | Contents |
| --- | --- |
| `build.rs` | Writes the bindings and `bruin:wasm` from the source of `bruin-api` |
| `src/js.rs` | QuickJS, argument conversion, the host functions |
| `src/prelude.js` | The browser the SDK and a game expect: events, frames, `fetch`, `URL`, `Blob`, `localStorage`, gamepads and so on |
| `src/audio.rs`, `src/audio.js` | Web Audio, on the `web-audio-api` crate |
| `src/pads.rs` | Gamepads (`gilrs`), laid out as a browser's standard mapping |
| `src/storage.rs` | Where `localStorage` is kept |
| `src/mp4.rs` | Makes sound that Chrome recorded readable by the decoder |
| `src/app.rs` | The window, and its events turned into DOM events |
| `src/surface.rs` | The window as a surface for the renderer |
| `src/main.rs` | Command line |

Options, after the bundle: `--assets <folder>`, `--title <text>`,
`--frames <count>` (then quit, failing if anything went uncaught),
`--screenshot <file.png>`, `--press <KeyW,Space>`, `--mute` (no sound, though
audio time still passes) and `--data <folder>` (saves). From the build script,
put them after `--`.

## Packaging

`bruin-native package` (`npm run package` in a game) makes
`build/package/<Name>.app` and a `.zip` of it: this program, copied in under the
game's name, with a copy of what the game ships in `Contents/Resources/assets`.
Started with no game named, the program looks there (`Packaged` in
`src/main.rs`), so one program serves every game. It is signed ad hoc, which
makes it start on this Mac and, once downloaded, on others only after right
clicking it and choosing Open: a developer signature and notarization (Apple's
paid program) would remove that. It is for the Mac it was built on (Apple
silicon here).

The game's code and title are not separate files: packaging compiles
`game.js` to QuickJS bytecode (`bruin-native --compile`, which is
`Game::compile` in `src/js.rs`) and writes it with the title into
`Contents/Resources/data.bin`, under a name that does not say what it holds.
macOS signs an app's exact executable bytes, so the game cannot be appended to
the program itself (`codesign` rejects that); a resource file is sealed by the
app's one signature along with everything else in it. This, and compiling to
bytecode rather than shipping source text, keeps a casual look or `strings`
from finding the game's logic as JavaScript; it is not encryption, string
literals (UI text, asset paths) are still stored as plain UTF-8 in the
bytecode's constant pool, and none of it stops someone who dumps the running
program's memory or disassembles the bytecode. Debug info (names and line
numbers, not source text) is kept in the compiled bytecode on purpose: QuickJS
finds a loaded module for `import.meta` by looking up the filename it read
from that debug info, and stripping it breaks that lookup (`import.meta`
throws instead of being `{}` as it is for source loaded directly).

A game's `package.json` may have `"bruin": { "name", "icon", "id" }`: the name
of the window, app and saves (otherwise the folder's name, capitalized), a
square PNG for the icon, and a bundle identifier (default `bruin.game.<name>`,
to be replaced by one the author owns before the app is shared).

## Bindings

A call added to `bruin-api` appears here by itself. `build.rs` reads `lib.rs`,
`controls.rs`, `helpers.rs` and `painting.rs`; a type it has no conversion for stops the build,
and gets an `Argument` or `Give` implementation in `src/js.rs`. What is in
`browser.rs` is written by hand (`js.rs`, and the end of `script` in
`build.rs`), so a new browser-only call needs its native half there.

## Rules

- There is one canvas, which fills the window. Whatever a game asks the
  document for, it gets that canvas: **HTML elements do not exist here**, so
  menus and HUDs must be drawn with `engine.ui`.
- Only add to `prelude.js` what the SDK or a game uses.
- Anything thrown and not caught is printed and fails a `--frames` run.

## Sound, saving and gamepads

- Games use Web Audio and `localStorage` as in a browser, so they need no
  changes. Only the nodes that games and the SDK use exist: gain, oscillator,
  biquad filter, buffer source and the output. Add others to `audio.rs` and
  `audio.js` when one is needed. No click is needed before sound plays.
- Saves are in `~/Library/Application Support/Bruin/<title>/storage.json`; the
  build script uses the game folder's name as the title.
- Rumble does not work: `gilrs` cannot drive it on macOS.

## Speed of game code

QuickJS has no compiler to machine code. Measured before this crate was written
(December 2026, Apple Silicon), updating 100 actors in plain script took 0.75 ms
against 0.065 ms in Chrome's V8, about 12 times slower, while 3,000 calls into
the engine took about 0.22 ms. Games that leave heavy work to the engine are
fine; much logic in TypeScript will be felt.

## Not there yet

A browser canvas (games paint with `engine.createPainting`), rumble, workers,
network requests, and packaging for anything but macOS.
