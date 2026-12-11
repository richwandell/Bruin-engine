# sdk: the TypeScript API

The npm package `bruin-engine`. This is the only layer game code imports.

It is a thin layer: behavior lives in the Rust core (see
[../crates/AGENTS.md](../crates/AGENTS.md)), and these files wrap it and do what
only a browser can. Do not add logic here.

| File | Contents |
| --- | --- |
| `src/index.ts` | Everything public. Add new exports here |
| `src/engine.ts` | `Engine`: creation, meshes, textures, spawning, queries, frame loop |
| `src/entity.ts` | `Entity`: transform, hierarchy, lights, bodies, colliders, collisions |
| `src/resources.ts` | `Mesh`, `Material`, `Texture` and their options |
| `src/painting.ts` | `Painting`: the 2D canvas calls, painted by the engine |
| `src/model.ts` | glTF loading and `model.instantiate` |
| `src/scene.ts` | Scene files: `loadScene`, `SceneAsset`, `SceneInstance` |
| `src/ui.ts` | `Ui`, `Font` and `Menu`: boxes, images, text and menu files; `fonts/` holds Poppins (OFL) |
| `src/face.ts` | `FaceCapture`, `FacePerformance` and their options |
| `src/face-sound.ts` | Playing a capture's sound in time with its performance |
| `src/hand.ts` | `Hand`: finger poses and grips |
| `src/animation.ts` | `Animator` |
| `src/ik.ts` | Limb and aim IK |
| `src/controller.ts` | `CharacterController` |
| `src/camera.ts` | `Camera` |
| `src/environment.ts` | Background, sky, sun, ambient, fog, wind |
| `src/input.ts` | Keyboard and mouse |
| `src/navigation.ts` | `Navigation`: walkable grid and paths |
| `src/particles.ts` | `Particles` |
| `src/geometry.ts` | 2D shape queries, also `bruin-engine/geometry` |
| `src/runtime.ts` | `loadBruin`, which loads the wasm module |
| `src/mesh-builder.ts` | `MeshBuilder`: colored solids merged into one mesh |
| `src/follow-camera.ts` | `FollowCamera` |
| `src/menu.ts` | `MenuControls`: HTML menus from keyboard and pad |
| `src/gamepad.ts` | `engine.input.gamepad` |
| `src/buttons.ts` | Pressed and released bookkeeping for both |
| `src/math.ts` | `Vec2`, `Vec3`, `Quat`, `ColorInput`, `vec3`, headings, seeded random; also `bruin-engine/math` |
| `bin/native.mjs` | The `bruin-native` command games use to build and run natively: see [../crates/native/AGENTS.md](../crates/native/AGENTS.md) |
| `bin/new.mjs`, `templates/game/` | The `bruin-new` command and the files of a new game. `__SLUG__`, `__TITLE__` and `__ENGINE__` are filled in; `gitignore` is renamed because npm drops a packaged `.gitignore` |
| `bin/assets.mjs` | The `bruin-assets` command games use for their `assets/` folder: see [../AGENTS.md](../AGENTS.md). Plain Node, shipped as it is |
| `dist/`, `wasm/` | Generated (`npm run build:sdk`, `build:wasm`). Do not edit |

Every option is documented on its TypeScript type: read the source file when
unsure rather than guessing a name.

## Conventions

- Right handed, +Y up, **-Z forward**. Radians. Quaternions are `[x, y, z, w]`.
- `setEuler(x, y, z)` applies yaw (Y), then pitch (X), then roll (Z).
- Colors are `"#rgb"`, `"#rrggbb"`, `0xrrggbb` or sRGB `[r, g, b]` in `0..1`.
  CSS names such as `"red"` throw.
- Keys are `KeyboardEvent.code`: `"KeyW"`, `"Space"`, `"ShiftLeft"`.
- UV `(0, 0)` is the top left of a texture. Triangles are counter-clockwise.

## API summary

```ts
const engine = await Engine.create(canvas, { antialias, autoResize, maxPixelRatio, wasmUrl });

// frame loop
engine.run(({ dt, time, index }) => {});  engine.stop();  engine.destroy();
engine.step(dt);  engine.render();        // custom loops
engine.time; engine.stats;                // { drawCalls, triangles, entities, tracedInstances, tracedTriangles }
engine.setRayTracing({ shadows });  engine.setRayTracing(null);  engine.rayTracing;
engine.setPostProcessing({ bloom: { strength, threshold }, saturation, contrast, vignette });
engine.setPostProcessing(null);  engine.postProcessing;

// resources
engine.createBox({ width, height, depth });  engine.createPlane({ width, depth });
engine.createSphere({ radius, segments, rings });  engine.createTorus({ radius, tube });
engine.createCylinder({ radiusTop, radiusBottom, height, segments }); // radius 0 = cone
engine.createPrism({ points: [[x, z], ...], height, closed, caps });
engine.createMesh({ positions, normals, uvs, colors, colorSpace, indices });
engine.createMaterial(options);  material.set(changes);  material.options;
engine.createTexture({ width, height, data }, { filter, wrap, colorSpace }); // ImageData works

// painting: textures a game draws itself, with a 2D canvas's calls
const p = engine.createPainting(512, 192);
p.fillStyle = "rgba(31, 77, 52, 0.9)"; p.strokeStyle; p.lineWidth; p.lineCap; p.lineJoin;
p.fillRect(x, y, w, h); p.strokeRect(...); p.clearRect(...); p.setLineDash([4, 2]);
p.beginPath(); p.moveTo(x, y); p.lineTo(x, y); p.arc(x, y, r, from, to); p.rect(...);
p.closePath(); p.fill(); p.stroke(); p.clip();
p.save(); p.restore(); p.translate(x, y); p.rotate(a); p.scale(x, y); p.setTransform(...);
p.shadowColor; p.shadowBlur; p.shadowOffsetX; p.shadowOffsetY;
p.createLinearGradient(...); p.createRadialGradient(...); // then .addColorStop(at, color)
p.font = font; p.fontSize = 40; p.textAlign; p.textBaseline; p.fillText(text, x, y);
p.measureText(text); p.drawImage(other, x, y); p.putImageData(pixels, x, y); p.getImageData();
engine.createTexture(p, { wrap: "clamp" }); p.destroy();
await engine.createTextureFromImage(canvasOrBlob, options);
await engine.loadTexture(url, options);
await engine.loadModel(urlOrFileOrBytes, { baseUrl, read });
mesh.destroy();  material.destroy();  texture.destroy();  model.destroy();

// face captures from Bruin Studio (described in FACE.md)
const line = await engine.loadFaceCapture(urlOrFileOrBytes, { read, baseUrl, audio });
line.duration; line.shapes; line.calibrated; line.destroy();
const acting = entity.playFace(line, { loop, speed, fade, gain, mirror, turn, pivot, sound, volume });
acting.playing; acting.time; acting.paused; acting.onFinished(() => {}); acting.stop({ fade });
entity.face; entity.stopFace({ fade });
entity.poseFace({ shapes, weights, neutral, head, neutralHead }, { gain, mirror, turn });

// scene files (*.scene.json, described in SCENES.md)
const level = await engine.loadScene(urlOrFileOrBytes, { baseUrl, read });
const world = level.instantiate({ parent, settings });
world.entities; world.roots; world.find(name); world.destroy();
level.models; level.warnings; level.destroy();
const { scene, files, warnings } = await engine.exportScene({ name, roots, textureFolder, camera });

// entities
engine.spawn({ name, parent, mesh, material, position, rotation, euler, scale,
               visible, castShadow, light, body, collider });
engine.find(name);  engine.entities;
entity.position; entity.rotation; entity.scale; entity.worldPosition;
entity.setEuler(x, y, z); entity.rotate(axis, angle); entity.translate(v); entity.lookAt(p);
entity.parent; entity.children; entity.find(name); entity.userData;
entity.mesh; entity.material; entity.visible; entity.castShadow;
entity.morphs; entity.setMorph(name, weight); entity.getMorph(name); // shape keys
entity.setLight({ color, intensity, range });  entity.setCollider(mesh);
entity.bounds; // { min, max, size, center } of what it and its children draw, or null
entity.destroy();  entity.alive;

// physics
engine.gravity = [0, -9.81, 0];
entity.addBody({ type, shape, mass, restitution, friction, gravityScale, sensor,
                 lockRotation, ccd, linearDamping, angularDamping, velocity, angularVelocity });
entity.velocity; entity.angularVelocity; entity.removeBody();
entity.applyImpulse(v, worldPoint?);  entity.applyTorqueImpulse(v);
entity.onCollision(({ entity, other, started }) => {});  engine.onCollision(handler);

// characters
const body = engine.createCharacter(entity, { radius, height, maxSlope, snapDistance, stepHeight, mass });
body.velocity; body.grounded; body.ground; body.groundNormal; body.gravityScale; body.destroy();

// queries
engine.raycast(origin, direction, { maxDistance, ignore });         // visible meshes
engine.raycastColliders(origin, direction, { maxDistance, ignore }); // solids only
engine.raycastCollidersAll(origin, direction, opts); // every solid passed through
engine.pick(cssX, cssY, options);   // -> { entity, distance, point, normal } | null

// camera
engine.camera.position; engine.camera.forward; engine.camera.lookAt(p); engine.camera.setEuler(x, y, z);
engine.camera.setPerspective({ fov, near, far });  engine.camera.setOrthographic({ height, near, far });
engine.camera.screenRay(cssX, cssY);
engine.camera.worldToScreen(point);       // -> { x, y, depth } | null (behind)

// navigation
const nav = engine.createNavigation({ min, max, cellSize, radius, height,
  stepHeight, maxSlope, reachableFrom });
nav.findPath(from, to, { reach });        // -> Vec3[] (excluding from) | null
nav.nearestPoint(point, reach); nav.canWalkStraight(a, b); nav.destroy();

// particles (advanced by engine.step)
const p = engine.createParticles({ capacity, gravity, drag, additive, glow });
p.emit({ position, count, jitter, velocity, spread, life, size, color, endColor, opacity });
p.count; p.clear(); p.destroy();

// environment (chainable)
engine.environment.setBackground(color).setSky({ top, horizon, clouds })
  .setSun({ direction, color, intensity, shadows, shadowExtent })
  .setAmbient({ sky, ground, intensity }).setFog({ near, far, color })
  .setWind({ direction: [x, z], strength }).setInteractor(position, radius);

// input
input.isDown(code); input.wasPressed(code); input.wasReleased(code); input.axis(neg, pos);
input.isMouseDown(button); input.wasMousePressed(button); input.wasMouseReleased(button);
input.mouse; input.mouseDelta; input.wheelDelta;
input.requestPointerLock(); input.exitPointerLock(); input.pointerLocked; input.endFrame();

// gamepad
const pad = input.gamepad;  pad.connected; pad.id; pad.deadZone = 0.15;
pad.leftStick; pad.rightStick;            // { x, y }, +y is down
pad.leftTrigger; pad.rightTrigger;        // 0..1
pad.isDown("a"); pad.wasPressed("start"); pad.wasReleased("rightBumper");
// a b x y leftBumper rightBumper leftTrigger rightTrigger back start
// leftStick rightStick up down left right home
pad.rumble({ duration, strong, weak });

// camera that follows, and menus
const follow = engine.createFollowCamera({ offset, lead, smoothing });
follow.snap(target); follow.update(dt, target, velocity); follow.shake(amount);
follow.zoom; follow.focus;
const menu = engine.createMenuControls({ items: () => buttons, cancel });
menu.focusFirst(); menu.update(); menu.move(1); menu.destroy();

// building scenery: shapes chain, and the builder is mesh data
const m = new MeshBuilder();
m.box(center, size, color, { yaw, bend }).rod(from, to, radius, color, { segments });
m.blob(center, radii, color, { seed, lumps }).face(corners, color);
engine.createMesh(m);

// helpers needing no engine, usable in Node: "bruin-engine/math" and
// "bruin-engine/geometry". Await loadBruin() first where there is no Engine.
await loadBruin();
clamp; heading(dx, dz); turnBetween(a, b); turnToward(a, b, step); random(seed);
insidePolygon; insideAnyPolygon; distanceToSegment; distanceToLine;
distanceToLines(lines, { closed, radii }); // -> (x, z) => nearest, for many points
polygonBounds; polygonArea; averagePoint; pointsAlongLine; orientedBox; trimOutline;

// interface, drawn by the engine in CSS pixels from the top left. Draw it every
// frame (in `update`), back to front: it is gone after the next render.
const font = await engine.ui.loadFont("bold"); // "regular" "bold" "black", or a .ttf/.otf
engine.ui.box({ x, y, width, height, color, opacity, radius, gradient, border, shadow });
engine.ui.image(texture, { x, y, width, height, radius, angle, tint, source });
engine.ui.text("Score", { x, y, font, size, color, align, maxWidth, shadow }); // -> size
engine.ui.measure("Score", { font, size }); engine.ui.width; engine.ui.height;
const menu = await engine.ui.load("ui/pause.ui.json"); // see UI.md
menu.show(); menu.hide(); menu.shown; menu.focus(id); menu.destroy();
menu.set(id, { text, value, visible, style }); menu.rect(id); menu.focused;
menu.onAction((action, id) => {}); menu.onCancel(() => {});

// hands: finger bones below the hand bone, named like Index1 (Thumb1..3, up to
// three joints; a fourth marks the tip)
const hand = engine.createHand(model.find("RightHand")!, { side, thickness });
hand.digits; // of "thumb" "index" "middle" "ring" "little"
hand.pose({ index: 0.5, thumb: { curl: [0.2, 0.4, 0.4], spread: 0.1 } }, { fade });
hand.grip(can, { from, to, radius, front }, { fade, place }); // closes until touching
hand.curl("index"); hand.weight; hand.relax({ fade }); hand.destroy();
engine.measureHand(points21, "right", { neutral }); // tracker points -> a pose

// animation and IK
instance.animator?.play(name, { loop, speed, fade, restart }); // .stop({ fade })
animator.clips; animator.has(name); animator.current; animator.time; animator.paused;
animator.duration(name); animator.onFinished((name) => {});
engine.createLimbIK(handOrFoot, { target, weight, pole });
engine.createAimIK(bone, { target, weight, maxAngle, forward, relativeTo });
```

## Rules that avoid bugs

**Objects and memory**

- One engine draws at a time: `destroy()` it before creating another, even on
  another canvas.
- Vector getters return copies. Write `e.position = [1, 2, 3]`;
  `e.position[0] = 1` does nothing. The same goes for `velocity` and the camera.
- Using a destroyed entity throws; check `alive` if it may be gone.
  `destroy()` takes descendants with it.
- Meshes, materials and textures are never garbage collected. Create them once,
  share them, and `destroy()` the ones that are finished with. Do not create
  them per frame or per respawn.
- Copy before destroying while iterating: `[...engine.entities]`.

**Painting**

- Paint with `engine.createPainting`, not an HTML canvas: a native game has no
  page, and a painting has the same pixels everywhere.
- It differs from a canvas: no CSS color names and no CSS font string (load the
  font with `engine.ui.loadFont`, then set `font` and `fontSize`); one line of
  text at a time and no `strokeText`; no curves besides `arc`; the circles of a
  radial gradient share a middle; no blend modes or filters.
- Paint at load, not every frame: the processor does the work, and a texture
  keeps the pixels it was made from. For things that change, use `engine.ui`.
- `destroy()` a painting once its texture is made.
- Strokes cost the most. For very many tiny ones, `lineCap = "butt"` is twice as
  fast as `"round"`.

**Loading**

- Everything runs in the wasm module. `Engine.create` loads it; before that, or
  in a Node test, `await loadBruin()`. Do not call SDK functions at a module's
  top level.
- Ask many questions of the same shapes through `insideAnyPolygon` and
  `distanceToLines`, which keep them in the engine, not one call per shape.
- `input.mouse` and `input.mouseDelta` are copies: read them each frame.

**Scenes**

- A level that is mostly placement belongs in a scene file; rules and behavior
  stay in code, which finds entities with `world.find(name)`. Read
  [SCENES.md](SCENES.md) before writing one.
- Angles in a scene file are in degrees. The API uses radians.
- Only top level entities in a file may have a `body`.
- `instantiate` replaces the camera and environment. Pass `settings: false` to
  restart a level, or to add a scene to one already set up.
- Destroy the instance to remove a level, and the asset too once nothing will
  place it again: it owns the meshes, materials, textures and models.
- `exportScene` writes a level built in code as a scene file. Name entities and
  group them under named parents, which name the saved assets and make the
  studio's hierarchy usable. Pass `roots` to leave out characters.

**Frame loop**

- `run` does: your `update`, then animation, physics at a fixed 120 Hz and IK,
  then collision and animation handlers, then rendering. `dt` is capped at 0.1
  and is 0 on the first frame. A throw in a callback stops the loop.
- To pause, or to drive time yourself (tests), write the loop:
  `update(dt); engine.step(paused ? 0 : dt); engine.render(); engine.input.endFrame();`
  Forgetting `endFrame` leaves "pressed" state stuck.
- "Pressed" and "released" are true for one frame only.

**Gamepads**

- Support keyboard and pad together: read both each frame and combine them.
  Keep stick movement analog rather than rounding it to -1, 0 or 1.
- Sticks give `+y` downward, so forward is `-leftStick.y`.
- Always read triggers through `leftTrigger` and `rightTrigger`, never raw
  `navigator.getGamepads()`: Chrome on macOS reports a DualShock 3's triggers as
  half pulled at all times, which the engine corrects (they become 0 or 1).
- Name buttons for players on both kinds of pad, such as "A / Cross".
- Every menu must work from the pad, or a pad player cannot start the game.
  Menu files do. For an HTML menu use `createMenuControls` and call its
  `update` once a frame.
- A pad button press is not a "user gesture": it cannot start Web Audio or
  request pointer lock or fullscreen.
- To test, replace `navigator.getGamepads` with a function returning a fake pad.

**Physics**

- Three ways to be solid, sharing one world: rigid bodies (`addBody`),
  triangle colliders (`setCollider`, for level geometry) and characters
  (`createCharacter`, for anything that walks).
- `createPlane` has no thickness: give the ground a static box under it, or use
  `setCollider` on a terrain mesh.
- Body shape dimensions are world units; entity `scale` only affects
  `convexHull` and `mesh` shapes, read when the body is added. `mesh` shapes
  cannot be dynamic. Box `size` is the full size.
- Bodies and characters need an entity without a parent. Children are fine, so
  parent the visuals to the body.
- Setting `position` or `rotation` on a body teleports it. Drive a dynamic or
  kinematic body with `velocity`; a teleported kinematic body does not push.
- Triggers are `sensor: true` bodies with `onCollision`. When `started` is
  false, `other` may already be destroyed.
- A character's position is at its feet. Each step applies gravity to
  `body.velocity`, so keep the current `y` when setting horizontal motion.
  Characters block each other but do not push. Use `body.ground` to learn what
  it stands on.
- Move platforms by setting the position of an entity with a collider, in
  `update`; characters ride them.

**Queries**

- `raycast` and `pick` test visible triangles and return the entity with the
  mesh, often a child of the one with the body: walk up `parent` to find it.
- `raycastColliders` is much cheaper and ignores sensors and characters. Its
  `ignore` skips that one entity, not its children.
- To fade what hides the player, cast `raycastCollidersAll` from them to the
  camera. A prism collider is only as tall as its mesh, so include the roof.

**Models and animation**

- Put files in the game's `public/models/` and load `"models/x.glb"`. Check
  `model.warnings`. See the README for what glTF features are supported.
- glTF models face **+Z**, while `lookAt` points **-Z** at the target. To face a
  direction of travel use `setEuler(0, Math.atan2(dx, dz), 0)`.
- A `body` passed to `instantiate` is centered on the model's origin, often its
  feet. Otherwise make an entity with the body and instantiate the model as its
  child, offset with `model.bounds`.
- Instances share materials. Setting `opacity` on a loaded model's material
  also needs `transparent: true`.
- `animator.play` is safe to call every frame for a looping clip. Play one-shot
  clips (`loop: false`) once: calling again after it ends restarts it. Unknown
  names throw.
- Create aim IK right after `instantiate`, in the rest pose. Limb IK needs the
  bone to have a parent and grandparent.

- Morph targets (Blender's shape keys) are set by name on any entity, usually a
  model instance's root: every descendant with that name follows. Unknown names
  throw, so check `entity.morphs` when a name may be missing. Weights are per
  instance and the game sets them each time they change; clips do not animate
  them. Colliders and ray traced shadows ignore the morphing.

**Hands**

- Create a hand right after instantiating, like aim IK: the bones' pose then is
  what curl 0 means.
- `curl` is a share of each joint's full bend, so a pose means the same on any
  hand. Radians are only for `spread`.
- A grip is solved when called, against the handle as a straight bar of that
  radius. Pose a free finger afterwards to move it while the rest hold on.
- A handle slimmer than the fingers are long grips best; a fat one leaves them
  open. Animation clips that move finger bones are overridden until `relax`.

**Interface**

- Make menus and HUDs as `*.ui.json` files, described in [UI.md](UI.md), not
  as HTML: they are laid out, drawn and worked by the engine. Draw by hand with
  `engine.ui.box`, `image` and `text` only what a file cannot say.
- A menu's buttons also reach `engine.input`; skip game controls while it shows.
- It is drawn over the finished picture, after bloom and grading.
- Load fonts and textures once. Text is laid out left to right, one character at
  a time: scripts that join or reorder letters, and color emoji, do not work.

**Face performances**

- Read [FACE.md](FACE.md). The model needs morph targets with ARKit names.
- `playFace` loops by default, like `animator.play`: pass `loop: false` for a
  line that is said once.
- Call it once, not every frame: each call starts the capture again.
- A capture recorded with sound plays it. The sound follows `engine.step`, and
  is silent until the page has had a click, tap or key press.
- A performance sets its targets every step. To control a shape yourself while
  one plays, use one the capture does not have.
- Pass `turn` to move the head: a neck bone on a character, or the head model
  itself. Without it only the face moves.

**Navigation and particles**

- Build navigation after the level's colliders and static bodies exist. It is a
  snapshot: characters, sensors and moving bodies are ignored.
- Keep `max[1]` below roofs and canopies with colliders, since ground is the
  highest surface under it. Pass `reachableFrom` so that wall tops and the
  insides of buildings are dropped.
- `radius` should be at least the character's. Steer toward `path[0]` and ask
  again a few times a second, not for every walker on every frame.
- A prism collider is hollow, like any mesh collider. An open prism makes an
  invisible wall along a line, such as a riverbank.
- Particles move only when the engine steps, so a paused game freezes them.

**Materials and rendering**

- Normal, metallic-roughness and occlusion textures need
  `colorSpace: "linear"` or the material throws.
- `emissiveTexture` shows nothing while `emissive` is black (the default).
- `sway` makes foliage: vertex **alpha** is the wind weight (0 at the root).
  Without vertex colors the whole mesh sways.
- `terrain` needs vertex colors with `colorSpace: "linear"`: red grass, green
  rock, blue sand, alpha dirt. `terrain.surfaces` takes one `"linear"` map per
  layer (normal in RGB with +Y up, roughness in alpha) and is ignored unless
  all four are present; `normalScale` sets its strength. Without it the ground
  is smooth and matte. `terrain.wet: { level, reach }` darkens and glosses
  ground near water.
- `material.set({ terrain })` replaces the whole terrain object: pass `layers`
  and anything else you want to keep.
- For relief on other materials, use `normalTexture`, and one linear texture as
  both `occlusionTexture` (red) and `metallicRoughnessTexture` (roughness in
  green, metallic in blue) with `roughness: 1`. Games on this engine have no
  environment reflections, so keep metals few.
- Judge relief from screenshots. Thin dark lines in a height field turn into
  hard outlines, and gentle slopes vanish.
- `water` needs linear vertex colors with depth / 8 in red. Match floating
  objects with `engine.waterHeight(material, x, z)` plus the calm level, scaled
  by `clamp(depth / 1.5, 0.08, 1)` in shallows.
- A material cannot be turned back from terrain or water.
- Entities sharing a mesh and material draw in one call. Merge static geometry
  into larger meshes, but split big worlds into chunks so that culling works.
  Each transparent object costs its own draw call and casts no shadow.
- A smaller `shadowExtent` gives sharper shadows over a smaller area.

**Bloom and grading** (off by default)

- Only emitted light and very bright reflections glow. A bright `unlit` color
  does not: give the material `emissive`, with `color: "#000000"` if the look
  should stay the same.
- High `emissiveIntensity` washes out an object's shading. Raise bloom
  `strength` before pushing it far.
- Night scenes gain much more than bright ones.
- `setPostProcessing` throws on a device without float render targets, so
  catch it and carry on.

**Ray tracing** (experimental, off by default)

- `setRayTracing({})` traces sharp sun shadows over any distance for rigid,
  solid casters. Skinned, swaying, cut-out and fading ones stay in the shadow
  map, and transparent ones and water cast nothing.
- It costs two to five times the GPU time of a frame (measured on an Apple M3 at
  1080p). Make it a player choice, and measure.
- A mesh's hierarchy is built when rays first need it, and destroying a traced
  mesh uploads them all again. Create meshes at load, not during play.
- Rays hold up to about a million triangles across distinct meshes. Beyond that,
  further meshes use the shadow map.

## Changing the SDK

Run `npm run build:sdk` from the repository root (it type checks). A feature
that needs new engine behavior starts in `crates/core`, gets a binding in
`crates/api/src/lib.rs`, then a wrapper here: run `build:wasm` before
`build:sdk` so the generated types exist. Keep the doc comments, since they are
the API reference, and update this file and the README table.
