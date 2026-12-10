# scripts: setup, build and demo assets

| File | Purpose | Run from the repository root |
| --- | --- | --- |
| `setup.mjs` | Adds the wasm target; installs the pinned Emscripten, `wasm-bindgen` CLI and bgfx into `.tools`, and builds bgfx's shader compiler | `npm run setup` (runs this, then `npm install`) |
| `build-wasm.mjs` | Release build of `bruin-wasm` with Emscripten; writes `sdk/wasm`: the module, its types and a wrapper with named exports | `npm run build:wasm` |
| `build-native.mjs` | Bundles a game for the native app and runs it ([../crates/native](../crates/native/AGENTS.md)) | `node scripts/build-native.mjs <game folder>` |
| `run.mjs` | Paths and running tools, shared by the two above | imported by them |
| `record-audio.swift` | Records the audio the Mac is playing to `recordings/` (Enter or Ctrl+C stops). macOS only | `npm run record` |
| `make-demo-assets.mjs` | Regenerates the demos' `.glb` models (crate, tree and the rest) and the courtyard's textures | `node scripts/make-demo-assets.mjs` |
| `robot.mjs` | The animated robot used by the character demo | imported by the generator |
| `make-bruin.mjs` | Sculpts the Bruin mascot from the logo into `assets/bruin.glb` | `node scripts/make-bruin.mjs` |
| `sculpt.mjs` | Distance shapes, surface meshing, tubes and rotations for sculpting in code | imported by `make-bruin.mjs` |
| `gltf-writer.mjs` | Minimal glTF and PNG writer (`GltfBuilder`, `png`) | also used by `tests/fixtures.mjs` |

## Making models for a game

`gltf-writer.mjs` can generate meshes, textures, skins and animations in code,
which is useful when a game has no art files. `robot.mjs` is the smaller worked
example of a rigged, animated character with clips, and
`../../games/acorn-island/scripts/squirrel.mjs`, if present, a larger one. For static geometry,
building it at run time with `engine.createMesh` is usually simpler.

The generator writes into `examples/<demo>/public/models/`. A game should keep
its own generator and output in its own folder.
