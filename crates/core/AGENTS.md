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
| `ik.rs` | Limb and aim constraints |
| `physics.rs` | Rapier world: bodies, colliders, events, interpolation |
| `character.rs` | Kinematic character controller |
| `navigation.rs` | Walkable grid sampled from physics, A* and path smoothing |
| `particles.rs` | Particle systems: emission, motion, draw order |
| `instance.rs` | Placing copies of a loaded model in the scene |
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
| `color.rs` | sRGB and linear conversion, hex colors |

Tests are in `mod tests` at the bottom of each file, except `model/tests.rs`,
`physics/tests.rs` and `tracing/tests.rs`.

## Rules

- Model files are untrusted input. In `model.rs` every failure must be an
  `Err`, never a panic: a panic leaves the wasm engine unusable. Keep the size
  limits and bounds checks.
- Reject or ignore non-finite input from callers rather than letting it into the
  simulation.
- Physics: entity transforms are the public state. Changes made by the game are
  pushed into Rapier before a step, and results written back after. The step is
  fixed at 120 Hz, at most 12 per frame, and rendering interpolates.
- `water.rs` must stay in step with `../web/src/shaders/water.vert`, or objects
  stop floating on the drawn surface.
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
