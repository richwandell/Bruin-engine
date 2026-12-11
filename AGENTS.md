# Bruin

Bruin is a small 3D game engine written in Rust, compiled to WebAssembly and rendering
with bgfx on WebGL2, or natively. **Games are written in TypeScript** against the `bruin-engine`
package in `sdk/`. Building a game does not require touching any Rust.

## Where to look

| Task | Read |
| --- | --- |
| Use the API in a game | [sdk/AGENTS.md](sdk/AGENTS.md): start here |
| Describe a level as a scene file | [sdk/SCENES.md](sdk/SCENES.md) |
| Play a recorded face on a character | [sdk/FACE.md](sdk/FACE.md) |
| Make menus and HUDs | [sdk/UI.md](sdk/UI.md) |
| Find a worked example | [examples/AGENTS.md](examples/AGENTS.md) |
| Change engine behavior (scene, physics, import, animation) | [crates/core/AGENTS.md](crates/core/AGENTS.md) |
| Change what TypeScript calls in the engine | [crates/api/AGENTS.md](crates/api/AGENTS.md) |
| Change rendering or shaders | [crates/render/AGENTS.md](crates/render/AGENTS.md) |
| Change how the browser build is made | [crates/web/AGENTS.md](crates/web/AGENTS.md) |
| Run games without a browser | [crates/native/AGENTS.md](crates/native/AGENTS.md) |
| Test an engine change | [tests/AGENTS.md](tests/AGENTS.md) |
| Look at a game's scenes and models, or record face capture | [studio/AGENTS.md](studio/AGENTS.md) |
| Build scripts and generated models | [scripts/AGENTS.md](scripts/AGENTS.md) |
| User facing overview, glTF support table | [README.md](README.md) |

`target/`, `.tools/`, `node_modules/`, `sdk/dist/` and `sdk/wasm/` are
generated. Never edit them.

## Commands (run in this folder)

```sh
npm run setup        # once: wasm target, Emscripten, wasm-bindgen and bgfx into ./.tools, npm packages
npm run build:wasm   # Rust -> sdk/wasm
npm run build:sdk    # sdk/src -> sdk/dist
npm run build        # both, plus every demo
npm run dev          # build and serve Orb Collector (also dev:orbs, dev:character,
                     # dev:courtyard, dev:studio)
npm run native:orbs  # Orb Collector in the native app (macOS)
npm run package:orbs # ... as an app, in examples/orb-collector/build/package
npm test             # Rust tests, then browser tests
```

Requires Rust (via rustup), Node, Git, Python 3 and a browser with WebGL2, and
for bgfx a C++ compiler (on a Mac, Xcode's command line tools).
Tested with Rust 1.100 and Node 24. Emscripten takes about 1.6 GB.

## Starting a new game

```sh
npx --package bruin-engine bruin-new my-game
cd my-game && npm install && npm run dev
```

`bruin-new` (`sdk/bin/new.mjs`) makes the folder from `sdk/templates/game/`: the
`package.json`, Vite and TypeScript settings, `index.html`, a small playable
`src/main.ts`, a `.gitignore`, an `assets.lock.json`, the `assets/game` and
`assets/source` folders, and the game's own `AGENTS.md` and `CLAUDE.md` (which
load the engine's guides from `node_modules/bruin-engine`). The template is the
only copy of this boilerplate: change a new game's starting files there, not
here. `tests/new.test.mjs` makes a game and builds it.

A game in this repository's family lives in its own folder beside the engine, at
`../games/<name>`, and consumes the **built** SDK: after changing the engine,
run `build:wasm` and `build:sdk`. Make it with `node sdk/bin/new.mjs
../games/<name>`, then in its `package.json` replace the `bruin-engine`
dependency with `"file:../../game-engine/sdk"`, add the script `"engine:build":
"npm --prefix ../../game-engine run build:wasm && npm --prefix
../../game-engine run build:sdk"`, point its `CLAUDE.md` at
`@../../game-engine/AGENTS.md`, and allow the engine's folder in `vite.config.js`
(`server: { fs: { allow: [here, engine] } }`, with `engine` the real path of
`../../game-engine/sdk`).

`build:web` makes the site in `dist/`. `build:native` makes
`build/native/game.js` and compiles the app that runs it; `native` does both and
opens the game; `package` makes `build/package/<Name>.app` and a zip, to hand to
someone (see [crates/native/AGENTS.md](crates/native/AGENTS.md)). The native app runs on macOS so far, and has no HTML or HTML
canvas: draw menus and HUDs with `engine.ui` and textures with
`engine.createPainting`. Ignore `build/` in Git.

## Where a game keeps its files

Every game uses the same layout:

```
assets/
  game/     what ships: models, textures, sounds, scenes the game loads
  source/   originals that cannot be remade: bought or generated models, hand
            edited .blend files, face captures, map data, audio masters
src/ tools/ code, in Git
build/      anything a script can remake; ignored, never backed up
```

**Everything in `assets/` is kept in S3 and nothing in it in Git.** Git holds
`assets.lock.json`, which names the bucket and lists each file with a
fingerprint of its contents, so every commit says which version of each asset it
uses. A file is stored under its fingerprint: unchanged files are stored once,
and a changed one never overwrites the old.

A new game's `.gitignore` lists `assets/` and `build/`, and its folder holds:

```json
{ "bucket": "<the shared bucket>", "region": "us-east-1", "game": "my-game", "files": {} }
```

Take the bucket's name from another game's `assets.lock.json`. Then:

```sh
npm run assets:hook   # once a clone: push on commit
npm run assets:pull   # after cloning, or checking out another commit
npm run assets:push   # upload what changed and update the lock; the hook does this
npm run assets:status # what differs from the lock
```

The `bruin-assets` command comes with the `bruin-engine` package, so run
`npm install` first. It needs the AWS CLI, signed in. `npm run assets:push --
--prune` records deletions, and `npm run assets:pull -- --force` discards changes
that were never pushed. Deploying should push first.
Never put a large file in Git, and never ship `assets/source`. A hand edit turns
a generated file into an original: move it to `assets/source/`.

## What the engine does not provide

Plan to do these in the game, with browser APIs, or extend the engine:

- Audio other than a face capture's sound (use Web Audio) and saving
  (`localStorage`).
- Menu controls other than buttons (sliders, text entry, scrolling lists).
- Touch controls, and input for more than one gamepad at a time.
- Environment maps, textured or colliding particles, and screen effects other
  than bloom and color grading.
- Navigation over more than one level, or around moving obstacles.
- A scene editor: scene files are written by hand, by a script, or saved from
  code with `engine.exportScene`.
- Changing a mesh's vertices or a texture's pixels after creation.
- Physics joints, compound shapes and collision filtering. Bodies and
  characters cannot have a parent.
- Shadows from more than the one sun. Only the 16 point lights nearest the
  camera are used.
- Animation layers (one clip at a time, plus cross-fades), root motion and
  clips that animate morph targets (set their weights from the game).
