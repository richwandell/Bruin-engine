# crates/web: renderer and wasm bindings

Package `engine-wasm`. Build from the repository root with `npm run build:wasm`,
which writes the JS bindings to `sdk/wasm`.

| File in `src/` | Contents |
| --- | --- |
| `lib.rs` | The `wasm_bindgen` API: thin, handle based calls into `engine-core` |
| `renderer.rs` | WebGL2 resources and passes, textures, context restore |
| `gl.rs` | Context creation, shader compiling, the `uniforms!` macro |
| `tracer.rs` | Data textures holding the ray traced scene (texture units 7 to 10) |
| `shaders/` | GLSL ES 3.0, joined at compile time by `include_str!` |

| Shader | Role |
| --- | --- |
| `common.vert.glsl` | Attributes, skinning, wind (mesh and shadow passes) |
| `mesh.vert`, `mesh.frag` | Standard material, normal maps, cut-outs, dithered fades |
| `terrain.frag` | Four layer ground |
| `water.vert`, `water.frag` | Waves, reflections, foam |
| `sky.vert`, `sky.glsl`, `sky.frag` | Sky and clouds, also reflected by water |
| `lighting.glsl` | PBR shading, shadows, fog, tone mapping |
| `noise.glsl` | Shared value noise |
| `tracing.glsl` | Shadow rays through the scene's hierarchies |
| `shadow.vert`, `shadow.frag` | Sun depth pass |

## Frame

Cull and batch (`RenderList` in core), upload joint matrices and instances,
shadow pass (2048 map), opaque batches, sky, then transparent objects back to
front (water first).

## Rules

- Shaders have no `#version` line or includes of their own. Which files make up
  each program is listed in `Resources::new` in `renderer.rs`; order matters.
- A new uniform must be added to the `uniforms!` list.
- GPU objects are only a cache of CPU data: anything new must be rebuilt in
  `Renderer::restore` after a lost context.
- Some constants are duplicated between Rust and GLSL: vertex attribute
  locations, `JOINT_TEXTURE_WIDTH`, `MAX_POINT_LIGHTS`, the 2048 wide rows of the
  ray tracing textures.
- Rays give up after a fixed number of visits (`tracing.glsl`), which would show
  as missing shadows. Check that when changing how hierarchies are built.
- Measure ray tracing on a real GPU (`--use-angle=metal` on a Mac), not the
  software renderer.
- Public calls take sRGB colors; lighting is linear.
- Return `JsError` for bad calls from JavaScript; do not panic.
- `wasm-bindgen` is pinned in `Cargo.toml` and must match the CLI in `.tools`.
  After changing the version, run `npm run setup`.
- A shader error only shows when the engine is created in a browser, so run
  `npm run test:browser` after any shader change.

See [../AGENTS.md](../AGENTS.md) for how a feature reaches TypeScript.
