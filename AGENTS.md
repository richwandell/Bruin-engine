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

Games live in their own folder beside the engine, at `../games/<name>` as seen
from here, so the engine is `../../game-engine` from a game. A game consumes the
**built** SDK: after changing the engine, run `build:wasm` and `build:sdk`.

`package.json`:

```json
{
  "name": "my-game",
  "private": true,
  "type": "module",
  "scripts": {
    "dev": "vite",
    "build": "npm run build:web",
    "build:web": "tsc -p tsconfig.json && vite build",
    "build:native": "tsc -p tsconfig.json && bruin-native build",
    "native": "bruin-native run",
    "package": "tsc -p tsconfig.json && bruin-native package",
    "preview": "vite preview",
    "engine:build": "npm --prefix ../../game-engine run build:wasm && npm --prefix ../../game-engine run build:sdk",
    "assets:status": "bruin-assets status",
    "assets:push": "bruin-assets push",
    "assets:pull": "bruin-assets pull",
    "assets:hook": "bruin-assets install-hook"
  },
  "dependencies": { "bruin-engine": "file:../../game-engine/sdk" },
  "devDependencies": { "typescript": "^7.0.2", "vite": "^8.4.0" }
}
```

`vite.config.js` (both settings are needed to load the `.wasm` file):

```js
import { realpathSync } from "node:fs";
import { fileURLToPath } from "node:url";
import { defineConfig } from "vite";

const here = fileURLToPath(new URL(".", import.meta.url));
const engine = realpathSync(fileURLToPath(new URL("../../game-engine/sdk", import.meta.url)));

export default defineConfig({
  base: "./",
  // What ships. The rest of assets/ is what it is made from.
  publicDir: "assets/game",
  // Pre-bundling would break the SDK's relative URL to its .wasm file.
  optimizeDeps: { exclude: ["bruin-engine"] },
  // The engine is linked from outside this folder.
  server: { fs: { allow: [here, engine] } },
});
```

`tsconfig.json`:

```json
{
  "compilerOptions": {
    "target": "ES2022",
    "module": "ESNext",
    "moduleResolution": "bundler",
    "lib": ["ES2022", "DOM"],
    "types": [],
    "strict": true,
    "noUnusedLocals": true,
    "noUnusedParameters": true,
    "noEmit": true
  },
  "include": ["src"]
}
```

`index.html` (the canvas must get its size from CSS):

```html
<!doctype html>
<html lang="en">
  <head>
    <meta charset="utf-8" />
    <meta name="viewport" content="width=device-width, initial-scale=1" />
    <title>My Game</title>
    <link rel="icon" href="data:," />
    <style>
      html, body { margin: 0; height: 100%; overflow: hidden; }
      canvas { display: block; width: 100%; height: 100%; outline: none; }
      #hud { position: fixed; top: 12px; left: 12px; color: #fff; pointer-events: none; }
    </style>
  </head>
  <body>
    <canvas id="game" tabindex="0"></canvas>
    <div id="hud"></div>
    <script type="module" src="/src/main.ts"></script>
  </body>
</html>
```

`src/main.ts`:

```ts
import { Engine } from "bruin-engine";

const engine = await Engine.create(document.querySelector<HTMLCanvasElement>("#game")!);

engine.environment.setSky({}).setFog({ near: 40, far: 120 });

engine.spawn({
  mesh: engine.createPlane({ width: 40, depth: 40 }),
  material: engine.createMaterial({ color: "#6a9a4c", roughness: 0.9 }),
});
// The plane has no thickness, so physics gets a slab just beneath it.
engine.spawn({
  position: [0, -0.5, 0],
  body: { type: "static", shape: { type: "box", size: [40, 1, 40] } },
});

const player = engine.spawn({ position: [0, 1, 0] }); // position is at the feet
engine.spawn({
  parent: player,
  mesh: engine.createBox({ width: 0.7, height: 1.4, depth: 0.7 }),
  position: [0, 0.7, 0],
});
const body = engine.createCharacter(player, { radius: 0.35, height: 1.4 });

engine.camera.position = [0, 6, 12];

engine.run(() => {
  const { input } = engine;
  const [, vy] = body.velocity;
  const jump = body.grounded && input.wasPressed("Space");
  body.velocity = [
    input.axis(["KeyA", "ArrowLeft"], ["KeyD", "ArrowRight"]) * 5,
    jump ? 7 : vy,
    input.axis(["KeyW", "ArrowUp"], ["KeyS", "ArrowDown"]) * 5,
  ];
  engine.camera.lookAt(player.position);
});
```

Then `npm install`, `npm run engine:build` and `npm run dev`.

Give a new game its own `AGENTS.md`, and a `CLAUDE.md` containing
`@AGENTS.md` and `@../../game-engine/AGENTS.md`, so that this context loads
while working on the game.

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
