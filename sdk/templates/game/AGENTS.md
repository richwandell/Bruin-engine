# __TITLE__

A game on the Bruin engine, written in TypeScript. The engine's guides are in
`node_modules/bruin-engine/`: `AGENTS.md` (the API, start here), `SCENES.md`,
`UI.md` and `FACE.md`.

## Commands

```sh
npm run dev             # the game in a browser, with live reload
npm run build           # the browser build, in dist/
npm run native          # build and open the game in the native app (macOS)
npm run package         # a Mac app and a zip of it, in build/package/
```

## Where files go

```
assets/
  game/     what ships: models, textures, sounds, scenes the game loads
  source/   originals that cannot be remade: bought or generated models, hand
            edited .blend files, face captures, map data, audio masters
src/        code, in Git
tools/      scripts that make assets, in Git
build/      anything a script can remake; ignored, never backed up
```

`assets/` is not in Git. It is kept in S3 and `assets.lock.json`, which Git
holds, records the version of each file a commit uses. Before the first push,
set `"bucket"` in the lock to an S3 bucket's name (or `file:/some/folder` to
try it locally), then:

```sh
npm run assets:hook     # once a clone: push on commit
npm run assets:push     # upload what changed and update the lock
npm run assets:pull     # after cloning, or checking out another commit
npm run assets:status   # what differs from the lock
```

Never put a large file in Git, and never ship `assets/source`.

## Rules

- Load files the game ships by URL from the root of `assets/game`: a file at
  `assets/game/models/robot.glb` is `engine.loadModel("models/robot.glb")`.
- The native app has no HTML or canvas: draw menus and HUDs with `engine.ui`
  and textures with `engine.createPainting`.
