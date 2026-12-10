# crates/core: platform independent engine logic

Package `bruin-core`. No browser dependencies, so everything here is unit
tested natively: `npm run test:rust` from the repository root, or `cargo test`.

| File in `src/` | Contents |
| --- | --- |
| `scene.rs` | `Scene`, entities, hierarchy, transforms, `SceneError` |
| `arena.rs` | Generational handle storage |
| `geometry.rs` | Meshes, primitive generators, validation, skinned bounds |
| `material.rs` | Material data and surface kind (standard, terrain, water) |
| `camera.rs` | Projections, view matrices, screen rays, follow camera |
| `environment.rs` | Sun, shadow matrix, ambient, fog, sky, wind, point lights |
| `model.rs` | glTF 2.0 import |
| `animation.rs` | Clips, sampling, cross-fading animators |
| `skin.rs` | Skinning and joint matrices |
| `morph.rs` | Setting morph target weights by name; targets live in `geometry.rs` |
| `face.rs` | Face captures, and performing them on morph targets and a head |
| `hand.rs` | The standard hand: finger bones by name, poses and grips |
| `ik.rs` | Limb and aim constraints |
| `physics.rs` | Rapier world: bodies, colliders, events, interpolation |
| `character.rs` | Kinematic character controller |
| `navigation.rs` | Walkable grid sampled from physics, A* and path smoothing |
| `particles.rs` | Particle systems: emission, motion, draw order |
| `instance.rs` | Placing copies of a loaded model in the scene |
| `scene_file.rs` | Scene files: parsing, checking, and building their entities |
| `scene_file/export.rs` | Writing a scene as a file |
| `outline.rs` | 2D shape queries for laying out levels |
| `mesh_builder.rs` | Colored solids merged into one mesh |
| `input.rs` | Keyboard, mouse, gamepad and menu cursor state |
| `clock.rs` | Frame timestamps into game time |
| `math.rs` | Headings and the seeded random generator |
| `raycast.rs` | Triangle accurate rays against visible meshes |
| `bvh.rs` | Bounding volume hierarchy for stackless traversal |
| `tracing.rs` | The ray traced scene as flat arrays, and which entities are in it |
| `water.rs` | Gerstner waves |
| `culling.rs` | Frustum tests |
| `render_list.rs` | Culling, instancing batches, light selection, transparency order |
| `color.rs` | sRGB and linear conversion, hex and CSS colors |
| `paint.rs` | Painting pictures as a 2D canvas does, on tiny-skia |
| `ui.rs` | The interface: boxes, images and text as one list of quads, and the glyph atlas |
| `ui/menu.rs` | Menu files: parsing, flexbox layout, focus, input and drawing |

Tests are in `mod tests` at the bottom of each file, except `face/tests.rs`,
`hand/tests.rs`, `model/tests.rs`, `paint/tests.rs`, `ui/tests.rs`, `ui/menu/tests.rs`, `physics/tests.rs`, `scene_file/tests.rs` and
`tracing/tests.rs`.

## Rules

- Model files are untrusted input. In `model.rs` every failure must be an
  `Err`, never a panic: a panic leaves the wasm engine unusable. Keep the size
  limits and bounds checks.
- Scene files are untrusted input too, with the same rule. Their errors name
  the place in the file. Check everything in `parse`, so that building cannot
  fail halfway; what only the models can answer is checked in
  `add_scene_asset`.
- A new scene file field goes in `scene_file.rs`, `scene_file/export.rs`,
  `../../sdk/SCENES.md` and, if the studio should show it,
  `../../studio/src/viewport.ts`. A saved scene must draw as the one it was
  saved from: `tests/smoke.mjs` compares the pixels. A change that old
  files cannot be read with needs a new `VERSION`.
- Menu files are untrusted input too: `Document::parse` checks everything and
  names the place. A new field goes there and in `../../sdk/UI.md`.
- Capture files are untrusted input as well. A change to their format is made in
  `face.rs`, `../../sdk/FACE.md` and the studio's `recording.ts` together.
- A step restores finger joints, IK, then the heads performances turned,
  animates, simulates, performs faces, solves IK and poses hands. Whatever turns a bone after animation must be
  undone in the reverse order.
- A quad's twenty numbers are read by `../web/src/overlay.rs` and its shaders:
  change them together. Keep drawing decisions here, so that another renderer
  only has to draw the list.
- Reject or ignore non-finite input from callers rather than letting it into the
  simulation.
- Physics: entity transforms are the public state. Changes made by the game are
  pushed into Rapier before a step, and results written back after. The step is
  fixed at 120 Hz, at most 12 per frame, and rendering interpolates.
- `water.rs` must stay in step with `../web/src/shaders/water.vert`, or objects
  stop floating on the drawn surface.
- A mesh with morph targets is deformed in the vertex shader. Anything that
  reads vertices on the CPU (picking, culling) must apply the entity's weights,
  and ray tracing leaves such meshes to the shadow map.
- `tracing.rs` lays out the arrays that `../web/src/shaders/tracing.glsl` reads.
  Change them together; `TraceScene::occluded` walks them as the shader does, so
  tests can check the format against testing every triangle.
- An entity casts its shadow by ray or by the shadow map, never neither:
  `TraceScene::covers` must agree with what `update` puts in.
- IK is undone at the start of each step and solved again at the end, so
  corrections never accumulate.
- `MAX_POINT_LIGHTS` and `FLOATS_PER_INSTANCE` in `render_list.rs` are mirrored
  in the renderer and shaders.

See [../AGENTS.md](../AGENTS.md) for how a feature reaches TypeScript.
