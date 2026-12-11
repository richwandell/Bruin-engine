<p align="center">
  <img src="assets/bruin.svg" width="240"
       alt="Bruin: a black bear wearing a headset and holding a game controller">
</p>

# Bruin

Bruin is a small 3D game engine written in Rust, compiled to WebAssembly,
rendering with [bgfx](https://github.com/bkaradzic/bgfx) on WebGL2. Games are written in TypeScript,
and run in a browser or, on a Mac, as a native app with no browser at all (see
[Running natively](#running-natively)).

## Quick start

Requires Rust (via rustup), Node, Git, Python 3 and a browser with WebGL2.
For bgfx it also needs a C++ compiler (on a Mac, Xcode's command line tools).
Tested with Rust 1.100 and Node 24. Emscripten takes about 1.6 GB.

```sh
npm run setup   # once: wasm target, Emscripten, wasm-bindgen and bgfx (into ./.tools), npm packages
npm run dev     # builds the engine and serves Orb Collector
```

## Starting a game

```sh
npx --package bruin-engine bruin-new my-game
cd my-game && npm install && npm run dev
```

This makes the folder layout every Bruin game uses, with a small playable
scene to start from and a guide (`AGENTS.md`) for whoever works on it, you or an
AI assistant.

## Demos

Each demo is a self-contained project in its own folder under `examples`.

| Folder | Run it with | What it shows |
| --- | --- | --- |
| [orb-collector](examples/orb-collector/src/main.ts) | `npm run dev:orbs` | A small game: physics, lights, picking and model loading |
| [character-animation](examples/character-animation/src/main.ts) | `npm run dev:character` | Animation clips and inverse kinematics; drop in your own character |
| [courtyard](examples/courtyard/src/main.ts) | `npm run dev:courtyard` | A level loaded from a [scene file](examples/courtyard/public/scenes/courtyard.scene.json) |

## Bruin Studio

The engine's interface in the browser: open a game's folder, look at its levels
and models as the engine draws them, and record face performances.

```sh
npm run dev:studio   # builds the engine and serves the studio
```

No game at hand? **Try the sample scene** on the welcome screen.

It also runs as a desktop app, which reads project folders from disk itself
and so works without Chrome's folder picker: `npm run dev:studio:app`.

- **Scenes:** open a `*.scene.json` file to walk around the level, pick entities
  in the view or the hierarchy, and read their transforms, meshes, materials,
  lights and physics. Play runs physics and animation; stop puts the level back.
  The view reloads when you save the file, and a mistake in it is shown with its
  place in the file.
- **Models:** glTF models with their animations and sliders for their morph
  targets. Text, images, sound, video and face recordings are previewed.
- **Face capture:** record your face with the webcam, using Google's MediaPipe
  Face Landmarker. It saves the strength of each ARKit blend shape and the
  head's position to `assets/source/captures/` in the project, and your voice if
  you turn on Record sound. Video is not saved, and the
  page is blocked from contacting other servers. A model with ARKit named
  shapes follows your face live, or performs a recording.

The studio shows and previews; it does not yet edit or save scenes. A scene's
fog can be put aside to see a whole level from far off. Opening
folders needs Chrome or Edge. The first run downloads a 3.8 MB face model from
Google. See [studio/AGENTS.md](studio/AGENTS.md) for more.

## Writing a game

```ts
import { Engine } from "bruin-engine";

const engine = await Engine.create(document.querySelector("canvas")!);

const ground = engine.createPlane({ width: 20, depth: 20 });
const box = engine.createBox();
const red = engine.createMaterial({ color: "#e8484f", roughness: 0.4 });

engine.spawn({ mesh: ground });
// The visible plane has no thickness, so give physics a slab just beneath it.
engine.spawn({
  position: [0, -0.5, 0],
  body: { type: "static", shape: { type: "box", size: [20, 1, 20] } },
});

const player = engine.spawn({
  mesh: box,
  material: red,
  position: [0, 3, 0],
  body: { shape: { type: "box", size: [1, 1, 1] } },
});

engine.camera.position = [0, 5, 10];
engine.camera.lookAt([0, 0, 0]);

engine.run(({ dt }) => {
  const x = engine.input.axis("KeyA", "KeyD");
  const [, vy] = player.velocity;
  player.velocity = [x * 5, vy, 0];
  if (engine.input.wasPressed("Space")) player.applyImpulse([0, 6, 0]);
  player.rotate([0, 1, 0], dt);
});
```

The canvas takes its size from CSS; the engine keeps the drawing buffer matched
to it. For complete games, see the demos above.

## Scene files

A level can be data instead of code. A `*.scene.json` file names the textures,
materials, meshes and models it uses, and lists a tree of entities with their
lights and physics, along with the camera and environment.

```json
{
  "format": "bruin-scene",
  "version": 1,
  "camera": { "position": [0, 4, 8], "target": [0, 0, 0] },
  "materials": { "red": { "color": "#e8484f" } },
  "meshes": { "block": { "type": "box" }, "ground": { "type": "plane" } },
  "entities": [
    { "name": "Ground", "mesh": "ground", "collider": "ground" },
    {
      "name": "Block",
      "position": [0, 3, 0],
      "mesh": "block",
      "material": "red",
      "body": { "shape": { "type": "box", "size": [1, 1, 1] } }
    }
  ]
}
```

```ts
const level = await engine.loadScene("scenes/level.scene.json");
const world = level.instantiate(); // entities, camera and environment
world.find("Block")!.applyImpulse([0, 5, 0]);
world.destroy(); // and instantiate again to restart
level.destroy();
```

A level built in code can be saved as a scene file too, to look at in Bruin
Studio:

```ts
const { scene, files } = await engine.exportScene({ name: "Downtown" });
```

[sdk/SCENES.md](sdk/SCENES.md) describes the whole format, and what saving
leaves out.

## Loading models

```ts
const robot = await engine.loadModel("models/robot.glb");

const first = robot.instantiate({ position: [0, 0, 0] });
const second = robot.instantiate({ position: [3, 0, 0], scale: 0.5 });
first.find("Head")?.rotate([0, 1, 0], 0.5); // nodes keep their names

console.log(robot.bounds.size, robot.warnings);
robot.destroy(); // frees the meshes, materials and textures
```

`loadModel` takes a URL, a `File` or `Blob`, or the file's bytes. Instances share
the model's meshes and materials. To give one physics, pass `body` to
`instantiate`; the collider is centered on the model's origin, which is often at
its feet. To place it differently, make an entity with the body and instantiate
the model as its child, offset using `bounds`.

To try a file, drag a `.glb` onto the Orb Collector window, or onto the
character animation demo if it is an animated character.

| Supported (glTF 2.0) | Not supported yet |
| --- | --- |
| `.glb`, and `.gltf` with relative or `data:` URIs | Animation of morph target weights |
| Node hierarchy, shared meshes, sparse accessors | Draco and Meshopt compression, quantized meshes |
| Triangles, strips and fans; vertex colors | Points and lines |
| Metallic-roughness materials with all five texture maps | Other material extensions, texture transforms |
| Opaque, cut-out and blended transparency | Textures on a second UV set, KTX2 textures |
| `KHR_materials_unlit`, `KHR_materials_emissive_strength` | Cameras and lights stored in the file |
| Skinned meshes, up to four joints per vertex | More joint influences (the first four are used) |
| Morph targets (shape keys), positions and normals, up to 256 a mesh | Morph targets of tangents |
| Translation, rotation and scale animation, all interpolation modes | Animation of material or other properties |

A file that *requires* an unsupported extension is rejected. Other unsupported
features are skipped and listed in `model.warnings`.

## Character animation

An instance of an animated model has an `animator`. Clips keep the names given in
the file.

```ts
const knight = await engine.loadModel("models/knight.glb");
const hero = knight.instantiate();
const animator = hero.animator!;

console.log(knight.animations); // e.g. ["Idle", "Walk", "Attack"]
animator.play("Idle");

engine.run(() => {
  // Safe to call every frame: a clip that is already playing carries on.
  animator.play(engine.input.isDown("KeyW") ? "Walk" : "Idle", { fade: 0.25 });
});
```

For a one-off action, play it with `loop: false` and use `animator.onFinished`
to return to what came before. Bones are ordinary entities, so attaching an item
is just parenting: `sword.parent = hero.find("mixamorig:RightHand")!`. The item
inherits the bone's scale, which some exporters set to 0.01.

### Inverse kinematics

IK adjusts the animated pose each frame so that part of the body meets a target,
which can be a point or an entity to follow.

```ts
// Bend the arm (the hand's parent and grandparent) so the hand reaches a lever.
const reach = engine.createLimbIK(hero.find("RightHand")!, { target: lever });
reach.pole = [1, 0, -1]; // optional: a point the elbow bends toward
reach.weight = 0.5; // blend between animation (0) and full IK (1)

// Turn the head to watch an enemy, by at most 60 degrees.
engine.createAimIK(hero.find("Head")!, { target: enemy, maxAngle: Math.PI / 3 });
```

Limb IK works on legs too, for planting feet. Create aim constraints right after
instantiating, while the model is in its rest pose, and see `AimIKOptions` if the
model does not face +Z.

Moving the character through the world is up to your code: the engine plays
whatever motion is in a clip, and does not turn it into movement of the root.
See [the character demo](examples/character-animation/src/main.ts) for a complete controller.

## Morph targets

Shapes made with Blender's shape keys, such as a face's smile or blink, are set
by name. 0 is none of a shape and 1 all of it.

```ts
const head = (await engine.loadModel("models/head.glb")).instantiate();

console.log(head.morphs); // e.g. ["jawOpen", "mouthSmileLeft", ...]
engine.run(({ time }) => {
  head.setMorph("jawOpen", (1 + Math.sin(time * 3)) / 2);
});
head.getMorph("jawOpen");
```

A name moves every part below the entity that has it, so one call opens a mouth
and drops the teeth with it. Each instance has its own weights. Morphing runs on
the GPU, alone or with skinning, and picking and culling follow the shape. The
game sets the weights: clips in a file that animate them are not played.
Meshes with morph targets cast their shadows through the shadow map, even with
ray tracing on, and physics colliders keep the mesh's unmorphed shape.

### Face performances

Bruin Studio records your face with a webcam into the project. A game plays the
file on any model whose morph targets have ARKit names:

```ts
const line = await engine.loadFaceCapture("captures/hello.json");

const acting = character.playFace(line, {
  loop: false,
  turn: character.find("Neck"), // the head moves as yours did
});
acting.onFinished(() => character.playFace(idleFace));
```

It advances with the game's frames, eases in and out, and works alongside body
animation. A take recorded with **Record sound** on plays your voice in time with
it. See [sdk/FACE.md](sdk/FACE.md).

### Hands and grips

A model with finger bones named like `Index1` has hands that can be posed, and
that close round what they hold:

```ts
const hand = engine.createHand(bear.find("RightHand")!);
hand.grip(can, { from: [0, -0.1, 0], to: [0, 0.1, 0], radius: 0.04 });
hand.pose({ index: 0.8 }); // pull a trigger while the rest hold on
hand.pose({ index: 0, middle: 0 }, { fade: 0.4 });
hand.relax(); // back to the animation
```

Each finger of a grip closes until it touches the handle, so no object needs an
animation of its own. The standard hand is a thumb and four fingers; a model may
have fewer.

## Interface

The engine draws boxes, images and text over the view, so that an interface looks
the same wherever the engine runs:

```ts
const bold = await engine.ui.loadFont("bold");

engine.run(() => {
  const { ui } = engine;
  ui.box({ x: 12, y: 12, width: 200, height: 56, radius: 16, color: "#191326", opacity: 0.85 });
  ui.text(`Score ${score}`, { x: 28, y: 28, font: bold, size: 20 });
});
```

Boxes have rounded corners, gradients, borders and soft shadows; text wraps,
aligns and is rasterized for the screen. Poppins (regular, bold and black) comes
with the engine, under the [Open Font License](sdk/fonts/OFL.txt).

Menus are files. The engine lays them out like flexbox and works their buttons
with the mouse, keyboard and gamepad:

```ts
const pause = await engine.ui.load("ui/pause.ui.json");
pause.onAction((action) => action === "resume" && pause.hide());
pause.show();
```

[sdk/UI.md](sdk/UI.md) describes the whole format.

## Gamepads

```ts
const pad = engine.input.gamepad;

engine.run(() => {
  const { x, y } = pad.leftStick; // zeros within the dead zone
  const throttle = pad.rightTrigger; // 0..1
  if (pad.wasPressed("a")) pad.rumble({ duration: 150, strong: 0.6 });
});
```

Buttons go by their Xbox names, which mean positions: `"a"` is the bottom face
button on any standard pad. A browser reveals a pad only after one of its
buttons is pressed. A DualShock 3 in Chrome on macOS has no trigger pressure, so
its triggers read 0 or 1. With several connected, the one last used is followed, so
there is no support for local multiplayer yet. Rumble works where the browser
and pad support it.

## Outdoor worlds

### Characters on terrain

A collider makes any mesh solid, and a character controller walks on it.

```ts
const ground = engine.spawn({ mesh: hills, material, collider: hills });

const player = engine.spawn({ position: [0, 5, 0] }); // position is at the feet
const body = engine.createCharacter(player, { radius: 0.35, height: 1.2 });

engine.run(() => {
  const [, vy] = body.velocity;
  const jump = body.grounded && engine.input.wasPressed("Space");
  body.velocity = [engine.input.axis("KeyA", "KeyD") * 4, jump ? 9 : vy, 0];
});
```

It climbs slopes up to `maxSlope`, slides off steeper ones, stops at walls,
steps up kerbs, follows the ground downhill and rides moving platforms.
`body.ground` is what it stands on, and `engine.raycastColliders` keeps a camera
out of the scenery. Characters, colliders and the rigid bodies of `addBody` share
one physics world, so a character shoves loose crates and sets off sensors, and
crates rest on terrain.

### Sky, wind, water, terrain and foliage

```ts
engine.environment.setSky({ clouds: 0.5 }).setWind({ direction: [1, 0.4], strength: 0.8 });

// Four tiling textures, chosen per vertex: grass, rock, sand and dirt.
const layers: [Texture, Texture, Texture, Texture] = [grass, rock, sand, dirt];
const land = engine.createMaterial({ terrain: { layers } });

// For relief and gloss, give each layer a map: a normal in RGB, roughness in
// alpha (a "linear" texture). `wet` darkens and glosses a band by the water.
land.set({ terrain: { layers, surfaces, wet: { level: 0.4, reach: 0.5 } }, normalScale: 1 });

// Waves follow the wind. Vertex red holds the depth of the water divided by 8.
const sea = engine.createMaterial({ water: { waveHeight: 0.4 } });
const bob = engine.waterHeight(sea, boat.position[0], boat.position[2]);

// Bends in the wind: vertex alpha is 0 at the roots and 1 at the tips.
const blades = engine.createMaterial({ sway: 0.3, fadeDistance: 60, doubleSided: true });
engine.environment.setInteractor(player.position, 1); // grass parts around this
```

Pass data in vertex colors with `createMesh({ colorSpace: "linear", … })`.
Acorn Island, a game kept in its own folder beside the engine, uses all of this.

### Buildings, pathfinding and particles

`createPrism` pulls a shape drawn on the ground up into a solid, for buildings,
platforms and walls. A navigation grid, sampled from the level's colliders and
static bodies, finds ways around them.

```ts
const house = engine.createPrism({ points: [[0, 0], [8, 0], [8, 5], [0, 5]], height: 4 });
engine.spawn({ mesh: house, collider: house });

const nav = engine.createNavigation({
  min: [-40, -2, -40],
  max: [40, 10, 40], // below any roof that should not count as ground
  radius: 0.5,
  reachableFrom: player.position,
});
const next = nav.findPath(bear.position, player.position)?.[0]; // steer toward it
```

Particles are soft round specks that the engine moves, fades and draws in one
call.

```ts
const spray = engine.createParticles({ capacity: 600, drag: 2, glow: 0.4 });
spray.emit({
  position: nozzle,
  velocity: [0, 0, 8],
  spread: 2,
  count: 12,
  life: [0.3, 0.6],
  size: [0.2, 1],
  color: "#ffb347",
});
const label = engine.camera.worldToScreen(player.position); // for HTML over the view
```

### Scenery, camera and menus

`MeshBuilder` merges many colored solids into one mesh. A follow camera and menu
controls cover what most games need around the action.

```ts
const tree = new MeshBuilder();
tree.rod([0, 0, 0], [0, 2, 0], [0.3, 0.2], 0x5a3d2a);
tree.blob([0, 3, 0], [1.5, 1.3, 1.5], "#c8361f");
engine.spawn({ mesh: engine.createMesh(tree) });

const follow = engine.createFollowCamera({ offset: [0, 14, 11], lead: 0.3 });
const menu = engine.createMenuControls({ items: () => document.querySelectorAll(".menu button") });

engine.run(({ dt }) => {
  follow.update(dt, player.position, player.velocity);
  menu.update(); // gamepad; the keyboard is already handled
});
```

Flat shape questions for laying out levels, such as `insidePolygon` and
`distanceToLines`, are in `bruin-engine/geometry`, and heading and seeded random
helpers in `bruin-engine/math`. Neither needs an engine, so they also work in
Node after `await loadBruin()`.

## Painting

`createPainting` is the 2D canvas calls (paths, gradients, shadows, text),
painted by the engine instead of the browser, so a texture comes out the same
in a browser and in a native app. It has no HTML canvas to depend on.

```ts
const sign = engine.createPainting(256, 128);
sign.fillStyle = "rgba(25, 19, 38, 0.9)";
sign.fillRect(0, 0, 256, 128);
sign.font = await engine.ui.loadFont("bold"); // or a .ttf file
sign.fontSize = 32;
sign.fillStyle = "rgb(255, 255, 255)";
sign.fillText("Bruin Falls", 24, 76);
const texture = engine.createTexture(sign, { wrap: "clamp" });
sign.destroy(); // the texture keeps the pixels
```

It differs from a canvas in a few ways: no CSS color names or font strings, one
line of text at a time, and no curves besides `arc`. See
[sdk/AGENTS.md](sdk/AGENTS.md).

## Running natively

The same TypeScript game can run without a browser. `crates/native` is an app
that runs the game's code in [QuickJS](https://bellard.org/quickjs/), in a
window, with the same bgfx renderer, and with sound, saving and gamepads. It
has no HTML or canvas, so a native game draws menus and HUDs with `engine.ui`
and textures with `createPainting`. macOS only so far (Apple silicon).

A game gets the `bruin-native` command from the `bruin-engine` package:

```json
"scripts": {
  "build:native": "tsc -p tsconfig.json && bruin-native build",
  "native": "bruin-native run",
  "package": "tsc -p tsconfig.json && bruin-native package"
}
```

`build` bundles the game into `build/native/game.js` and compiles the app;
`run` does both and opens the game. Try it with `npm run native:orbs`.

### Packaging

`npm run package` in a game makes `build/package/<Name>.app` and a `.zip` of it,
to hand to someone. It is the engine's native program under the game's name,
with a copy of what the game ships (`assets/game`) inside. A game may name
itself in its `package.json`:

```json
"bruin": { "name": "Bruin Falls", "icon": "assets/source/icon.png", "id": "com.example.bruinfalls" }
```

The name is also the window's title and where saves go. The icon is a square
PNG; the id should be one you own before the app is shared.

The app is signed ad hoc: it starts on the Mac that made it, and on others only
after right clicking it and choosing Open. A developer signature and Apple's
notarization would remove that.

The game's code is compiled to QuickJS bytecode with its source text left out,
and stored in a file in the app that does not say what it holds, so the app
holds no readable JavaScript. This is not encryption. Text in the game, such as
menu wording and file names, is still readable in it, and someone who inspects the
running program or disassembles the bytecode can still recover the game's
logic. See [crates/native/AGENTS.md](crates/native/AGENTS.md).

## Bloom and color

```ts
engine.setPostProcessing({
  bloom: { strength: 0.8, threshold: 1.2 },
  saturation: 1.08,
  contrast: 1.04,
  vignette: 0.2,
}); // null turns it off again
```

Off by default. Emissive materials, the brightest reflections, the sun and its
glitter on water spill light over their surroundings. For something to glow,
give it an `emissive` color. With bloom at zero and neutral grading the picture
is unchanged. It cost about 3 ms of GPU time a frame on an Apple M3 at
1920×1080.

## Ray traced shadows

```ts
engine.setRayTracing({ shadows: true }); // null turns it off again
```

This is experimental and off by default. Rigid, solid geometry then casts sharp
sun shadows over any distance, found by tracing a ray from every lit pixel in
the fragment shader. Skinned, swaying, cut-out and fading casters keep using the
shadow map, so their shadows still stop `shadowExtent` from the view.

It is expensive. GPU time per frame on an Apple M3 at 1920×1080:

| Game | Off | On |
| --- | --- | --- |
| Acorn Island | 5–7 ms | 12–19 ms |
| Street Takeover | 5–6 ms | 11–28 ms |

## API

Conventions: right handed, +Y up, -Z forward, angles in radians, quaternions as
`[x, y, z, w]`, colors as `"#rrggbb"`, `0xrrggbb` or `[r, g, b]` in `0..1`.

| Object | What it does |
| --- | --- |
| `Engine` | `create`, `run`, `stop`, `step`, `render`, `destroy`, `stats` |
| helpers | `MeshBuilder`, `createFollowCamera`, `createMenuControls`; `bruin-engine/math`, `bruin-engine/geometry` |
| navigation | `createNavigation`; `findPath`, `nearestPoint`, `canWalkStraight`, `destroy` |
| particles | `createParticles`; `emit`, `count`, `clear`, `destroy` |
| screen effects | `engine.setPostProcessing`, `engine.postProcessing` |
| ray tracing | `engine.setRayTracing`, `engine.rayTracing` |
| meshes | `createBox`, `createSphere`, `createPlane`, `createCylinder` (also cones), `createTorus`, `createPrism`, `createMesh` (custom vertices) |
| materials | `createMaterial`, `material.set` : color, opacity, metallic, roughness, emissive, unlit, double sided, textures, `sway`, `fadeDistance`, `terrain`, `water` |
| textures | `createTexture` (raw pixels or a painting), `createTextureFromImage`, `loadTexture` |
| painting | `createPainting`: the 2D canvas calls (paths, gradients, shadows, text), painted by the engine |
| models | `loadModel`, `model.instantiate`, `model.animations`, `model.bounds`, `model.destroy` |
| interface | `engine.ui`: `load` (menu files), `loadFont`, `box`, `image`, `text`, `measure` |
| scenes | `loadScene`, `scene.instantiate`, `instance.find`, `instance.destroy`, `scene.destroy`, `exportScene` |
| faces | `loadFaceCapture`; `entity.playFace`, `poseFace`, `stopFace`, `face`; `time`, `paused`, `onFinished`, `stop` |
| `entity.animator` | `play`, `stop`, `current`, `time`, `paused`, `duration`, `clips`, `onFinished` |
| IK | `engine.createLimbIK`, `engine.createAimIK`; `target`, `weight`, `pole`, `maxAngle`, `destroy` |
| `Entity` | `spawn`, `find`, `position`, `rotation`, `scale`, `setEuler`, `rotate`, `lookAt`, `parent`, `mesh`, `material`, `visible`, `castShadow`, `setLight`, `bounds`, `morphs`, `setMorph`, `destroy` |
| physics | `engine.gravity`, `entity.addBody` (sphere, box, capsule, cylinder, convex hull, mesh), `velocity`, `angularVelocity`, `applyImpulse`, `applyTorqueImpulse`, `onCollision` |
| characters | `entity.setCollider`, `engine.createCharacter`, `raycastColliders`; `velocity`, `grounded`, `ground`, `gravityScale` |
| queries | `engine.raycast`, `engine.raycastCollidersAll`, `engine.pick`, `engine.find` |
| `engine.camera` | `position`, `lookAt`, `setEuler`, `setPerspective`, `setOrthographic`, `screenRay`, `worldToScreen` |
| `engine.environment` | `setBackground`, `setSky`, `setSun`, `setAmbient`, `setFog`, `setWind`, `setInteractor` |
| `engine.input` | `isDown`, `wasPressed`, `axis`, mouse buttons, `mouse`, `mouseDelta`, `wheelDelta`, pointer lock |
| `engine.input.gamepad` | `connected`, `isDown`, `wasPressed`, `leftStick`, `rightStick`, triggers, `deadZone`, `rumble` |

Every option is documented on its TypeScript type.

Two things worth knowing:

- Vector getters return copies. Write `e.position = [1, 2, 3]`, not
  `e.position[0] = 1`.
- Meshes, materials and textures are not garbage collected. Call `destroy()` on
  the ones you no longer need.

## Layout

| Path | Contents |
| --- | --- |
| `crates/core` | Platform independent Rust: scene graph, geometry, scene files, face performances, glTF import and model instances, animation, skinning, IK, physics and characters (on Rapier), navigation, particles, input, cameras, level geometry helpers, water waves, raycasting, culling, draw batching, ray tracing hierarchies |
| `crates/api` | The calls the TypeScript API makes, independent of how they are drawn |
| `crates/render` | The renderer and its shaders, on bgfx |
| `crates/web` | The browser build |
| `crates/native` | Runs games without a browser: QuickJS, a window and the same renderer. macOS so far: `npm run native:orbs`, or `npm run package:orbs` for an app. Also the `bruin-native` command (`build`, `run`, `package`) that games use |
| `sdk` | The TypeScript API (npm package `bruin-engine`) |
| `examples` | One folder per demo |
| `studio` | Bruin Studio: scenes, models, project files and webcam face capture in the browser |
| `scripts` | Build scripts, and the generator for the demos' models |
| `tests/smoke.mjs` | Browser tests of the API against the demos |
| `tests/samples.mjs` | Renders a folder of models to one image, for visual checks |
| `tests/studio.mjs` | Browser tests of Bruin Studio |

## How it works

Rust owns all engine state and behavior, including input, model instances and
the helpers above. TypeScript holds thin objects that refer to it by
generational integer handles, so a stale reference throws rather than silently
touching something else, and does what only a browser can: events, fetching,
decoding images and driving frames.

Physics is [Rapier](https://rapier.rs). Each frame runs your `update`, then
animation, physics and characters at a fixed 120 Hz (rendering interpolates
between steps) and inverse kinematics, then event handlers, then rendering. Skinned meshes, wind and waves are computed on
the GPU. The
renderer culls to the view, draws entities sharing a mesh and material in one
instanced call, renders a shadow map for the sun, shades with a physically based
model, and draws transparent objects back to front.

## Tests

```sh
npm run test:rust      # engine logic, runs natively
npm run test:browser   # builds, then drives the demos in headless Google Chrome
npm run test:sdk       # the helpers that need no engine, in Node
npm test               # all of them
```

## Current limitations

- The native app runs on macOS only; Windows, Linux and Android need their own
  builds of the renderer. It has no HTML, so games must use `engine.ui` and
  `createPainting`. Packaged apps are not notarized.
- Bodies and characters must not have a parent. Joints, compound shapes and
  collision filtering, which Rapier supports, are not exposed yet.
- The wasm file is about 1 MB compressed, mostly Rapier.
- One shadow casting directional light, plus the 16 point lights nearest the
  camera (without shadows).
- Ray tracing covers sun shadows only, runs at full resolution, and does not see
  skinned, morphing or swaying geometry.
- One animation clip plays at a time (plus cross-fades); there are no per-bone
  layers, such as waving while walking, and no root motion.
- Animation clips do not move morph targets; the game sets their weights, or
  plays a face capture.
- Characters block each other but do not push, and their feet are not placed on
  slopes.
- Water reflects the sky only, not the scenery.
- Scene files cannot describe terrain materials, characters or particles.
  `exportScene` also leaves out physics, and refuses skinned and morphing
  meshes.
- No engine audio API beyond the sound recorded with a face capture (games use
  Web Audio in a browser), and no environment maps. Without environment maps,
  metals look flatter than in model viewers.
- Particles are untextured discs, unlit and without collisions.
- Navigation is one flat layer, sampled when built: it does not cover ground
  under a bridge or roof, or follow moving obstacles.
- Post-processing is bloom and color grading only: no ambient occlusion, depth of
  field or motion blur. Fog and transparency still blend as they do without it.

## License

Copyright 2026 Rich Wandell. Licensed under the [Apache License 2.0](LICENSE).

You may use, change and share this engine, including in commercial games. When
you share it, or anything built with it, you must give credit:

- include a copy of the [license](LICENSE),
- include the attribution in [NOTICE](NOTICE), for example in your game's
  credits or an accompanying notices file, and
- say so in any engine files you changed.

The license itself sets out the exact terms.
