# crates/web: the browser build and its renderer

Package `bruin-wasm`. Build from the repository root with `npm run build:wasm`,
which writes `sdk/wasm`.

It is built with Emscripten (`wasm32-unknown-emscripten`), so that C++ can be
linked in. Emscripten makes a program, not a library: `src/bin/bruin_engine.rs`
is that program, and the exports of this crate and `bruin-api` come with it. Its
link settings are in `scripts/build-wasm.mjs`, as is the wrapper that gives the
SDK named exports. `wasm-bindgen` calls its Emscripten output experimental, so
run all the tests after changing either version. What TypeScript calls is in
[../api](../api/AGENTS.md); this crate draws it with WebGL2.

With `BRUIN_RENDERER=bgfx` the build has the `bgfx` feature instead, and draws
with [../render](../render/AGENTS.md), which is to replace the WebGL2 renderer
here. Until then, a change to how things look goes into both.

| File in `src/` | Contents |
| --- | --- |
| `lib.rs` | `create_engine`, which joins a renderer to the calls |
| `canvas.rs` | The canvas as a surface for the bgfx renderer, and image pixels for it |
| `renderer.rs` | `WebGlRenderer`: resources and passes, textures, context restore |
| `gl.rs` | Context creation, shader compiling, the `uniforms!` macro |
| `tracer.rs` | Data textures holding the ray traced scene (texture units 7 to 10) |
| `post.rs` | Offscreen targets, bloom chain and the final pass |
| `overlay.rs` | The interface pass, over the finished frame (its atlas is on unit 1) |
| `shaders/` | GLSL ES 3.0, joined at compile time by `include_str!` |

| Shader | Role |
| --- | --- |
| `common.vert.glsl` | Attributes, morph targets, skinning, wind (mesh and shadow passes) |
| `mesh.vert`, `mesh.frag` | Standard material, normal maps, cut-outs, dithered fades |
| `terrain.frag` | Four layer ground, surface maps (units 5, 11 to 13), wet band |
| `water.vert`, `water.frag` | Waves, reflections, foam |
| `sky.vert`, `sky.glsl`, `sky.frag` | Sky and clouds, also reflected by water |
| `lighting.glsl` | PBR shading, shadows, fog, tone mapping |
| `noise.glsl` | Shared value noise |
| `tracing.glsl` | Shadow rays through the scene's hierarchies |
| `post.vert`, `bloom_down.frag`, `bloom_up.frag`, `composite.frag` | Post-processing |
| `shadow.vert`, `shadow.frag` | Sun depth pass |
| `particle.vert`, `particle.frag` | Camera facing discs, one instance each |
| `ui.vert`, `ui.frag` | Interface quads: boxes, borders, shadows, images, glyphs |

## Frame

Cull and batch (`RenderList` in core), upload joint matrices, morph weights
(unit 15; a mesh's targets are a texture array on unit 14) and instances,
shadow pass (2048 map), opaque batches, sky, then transparent objects back to
front (water first), then particles. With post-processing on, those go to multisampled offscreen
targets instead of the canvas, followed by resolve, bloom and composite.

## Rules

- Shaders have no `#version` line or includes of their own. Which files make up
  each program is listed in `Resources::new` in `renderer.rs`; order matters.
- A new uniform must be added to the `uniforms!` list.
- Every scene fragment shader writes both outputs: `out_color` (finished sRGB,
  tone mapped in the shader) and `out_glow` (linear light that blooms). Use
  `write_surface`. A program missing one fails to draw with post-processing on.
- GPU objects are only a cache of CPU data: anything new must be rebuilt in
  `WebGlRenderer`'s `restore` after a lost context.
- Some constants are duplicated between Rust and GLSL: vertex attribute
  locations, `JOINT_TEXTURE_WIDTH`, `MORPH_TEXTURE_WIDTH`, `MAX_POINT_LIGHTS`, the 2048 wide rows of the
  ray tracing textures.
- Rays give up after a fixed number of visits (`tracing.glsl`), which would show
  as missing shadows. Check that when changing how hierarchies are built.
- Measure performance on a real GPU (`--use-angle=metal` on a Mac), not the
  software renderer. Render a long batch of frames and wait once at the end
  (`readPixels`): waiting after every frame gives noisy, inflated times.
- `wasm-bindgen` is pinned in `Cargo.toml` and in `../api/Cargo.toml`, and must
  match the CLI in `.tools`. After changing the version, run `npm run setup`.
- A shader error only shows when the engine is created in a browser, so run
  `npm run test:browser` after any shader change.

See [../AGENTS.md](../AGENTS.md) for how a feature reaches TypeScript.
