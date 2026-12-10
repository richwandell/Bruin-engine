# examples: demo games

One self-contained Vite project per folder. Copy patterns from these when
building a game; the API rules are in [../sdk/AGENTS.md](../sdk/AGENTS.md).

| Folder | Run from the repository root | Copy it for |
| --- | --- | --- |
| `orb-collector` | `npm run dev:orbs` | Compact whole game: rigid bodies, sensors, lights, picking, model loading, restart |
| `character-animation` | `npm run dev:character` | Clips driven by movement, one-shot actions, look and reach IK |
| `courtyard` | `npm run dev:courtyard` | A level from a scene file: finding entities by name, restarting, clicking physics objects |

## Where each technique is

| Technique | File |
| --- | --- |
| Environment set up (background, fog, sun) in code | `orb-collector` or `character-animation`, `src/main.ts` |
| A scene file | `courtyard/public/scenes/courtyard.scene.json` |
| Loading a scene and acting on it | `courtyard/src/main.ts` |
| Ball rolling, ground check, sensor pickups | `orb-collector/src/main.ts` |
| Click to pick and shove, orbit camera | `orb-collector/src/main.ts` |
| Building and tearing down a level | `orb-collector/src/main.ts` (`buildLevel`, `destroyLevel`) |
| Normalizing the size of a dropped model with `bounds` | `orb-collector/src/main.ts` (`addModel`) |
| Finding bones by name, IK weights that fade in | `character-animation/src/main.ts` |

Larger games live outside this repository, if present:

- `../../games/acorn-island`: open world platformer. Chunked terrain with
  colliders, water, swaying grass, sky, platforming and gliding character
  movement, follow camera using `raycastColliders`, minimap.
- `../../games/street-takeover`: custom frame loop with pause, fixed step car
  simulation independent of the engine, pooled effects, merged static geometry,
  gamepad driving and menus, and Web Audio.

## Shape of a demo

`index.html` (the canvas, and any HTML HUD; Orb Collector draws its own with
`engine.ui`, so that it also runs natively), `src/main.ts`, `public/models/` (served at
`models/...`), `package.json` depending on `"bruin-engine": "*"`, a
`tsconfig.json` extending `../tsconfig.base.json`, and a `vite.config.js` that
excludes `bruin-engine` from `optimizeDeps`.

Adding a demo: the root workspaces pick up `examples/*`, but add `dev:<name>`
and the `build` entry in the root `package.json`, then run `npm install`.
New games normally go in their own folder instead: see
[../AGENTS.md](../AGENTS.md).

Each demo puts its state on `window` (`window.game`, `window.character`,
`window.courtyard`) for the browser tests. If you change a demo, check
`../tests/smoke.mjs`, which depends on its behavior and element ids. The demos'
models and textures are generated: edit `../scripts`, not the files. The
courtyard's scene file is not generated: edit it directly. It and the files
beside it are also the studio's sample project.
