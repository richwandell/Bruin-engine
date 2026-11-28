# tests: browser tests

Rust unit tests live beside the code in `crates/core`. This folder tests the
TypeScript API against the real wasm module and a real WebGL2 context.

| File | Purpose |
| --- | --- |
| `smoke.mjs` | Drives both demos in headless Google Chrome |
| `fixtures.mjs` | Small generated models with predictable renderings |
| `sdk.test.mjs` | Math, geometry and mesh builder through the wasm module, in Node |
| `samples.mjs` | Renders a folder of models into one image, for visual checks |
| `output/` | Screenshots and scratch files (gitignored) |

## Run (from the repository root)

```sh
npm run test:rust                 # fast, native
npm run test:browser              # builds everything, then smoke.mjs
npm run test:sdk                  # builds the SDK (after build:wasm), then *.test.mjs
node tests/smoke.mjs --dev        # against the vite dev server
node tests/samples.mjs path/to/models   # after npm run build
npm test                          # all three
```

Needs an installed Google Chrome, or set `CHROME_PATH`.

## Writing a check

Add a `check("what it proves", async () => { ... })` in `smoke.mjs`. Inside
`page.evaluate`, reach the engine through the demo's global, such as
`window.game.engine`, and call `engine.step(dt)` for deterministic time. The
canvas is cleared after each frame, so render and read pixels in the same task.
Page errors and WebGL warnings fail the run. Destroy what a check creates.

## Testing a game

The same approach works for a game: keep rules and simulation in modules with no
engine import so `node --test` can run them, put the engine and game state on
`window` for a Playwright smoke test (pass `--enable-unsafe-swiftshader` for
machines without a GPU), and look at screenshots to judge the visuals.
`../../games/street-takeover/tests` is an example, if present.
