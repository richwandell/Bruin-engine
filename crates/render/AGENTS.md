# crates/render: the bgfx renderer

Package `bruin-render`. All drawing happens here. It implements the `Renderer` trait of
[../api](../api/AGENTS.md) with [bgfx](https://github.com/bkaradzic/bgfx), so
that one renderer can serve the browser and native games.

`npm run setup` fetches bx, bimg and bgfx into `.tools` at pinned commits and
builds `shaderc` (macOS only so far). `build.rs` compiles the C++, makes the
declarations from bgfx's C header (`src/wrapper.h`) and compiles every
`vs_*.sc` and `fs_*.sc`: for WebGL2 in a web build, for Metal otherwise. A
native `cargo test` or `cargo clippy` builds this crate too.

| File in `src/` | Contents |
| --- | --- |
| `lib.rs` | `BgfxRenderer`, the `Surface` it draws into, starting and stopping bgfx |
| `passes.rs` | `Gpu`: everything made by bgfx, and the passes of a frame |
| `uniforms.rs` | Every uniform, and the packing of frame and material values |
| `mesh.rs`, `texture.rs` | Vertex buffers, morph textures, pictures, data textures, mipmaps |
| `post.rs` | Offscreen targets, bloom chain and the final pass |
| `overlay.rs` | The interface pass |
| `tracer.rs` | Data textures holding the ray traced scene |
| `capture.rs` | Screenshots, in native builds |
| `ffi.rs` | The bindings, and handle types that free what they hold |

`shaders/` is in bgfx's `.sc` dialect of GLSL. A `.sh` file is included by
others; `varying.def.sc` declares every attribute and varying.

| Shader | Role |
| --- | --- |
| `vs_mesh`, `mesh.sh` | Attributes, morph targets, skinning, wind (also used by the shadow pass) |
| `fs_standard` | Standard material, normal maps, cut-outs, dithered fades |
| `fs_terrain` | Four layer ground, surface maps, wet band |
| `vs_water`, `fs_water` | Waves, reflections, foam |
| `vs_sky`, `fs_sky`, `sky.sh` | Sky and clouds, also reflected by water |
| `lighting.sh` | PBR shading, shadows, fog, tone mapping |
| `noise.sh` | Shared value noise |
| `tracing.sh` | Shadow rays through the scene's hierarchies |
| `vs_screen`, `fs_bloom_down`, `fs_bloom_up`, `fs_composite` | Post-processing |
| `vs_shadow`, `fs_shadow` | Sun depth pass |
| `vs_particle`, `fs_particle` | Camera facing discs, one instance each |
| `vs_ui`, `fs_ui` | Interface quads: boxes, borders, shadows, images, glyphs |

## Frame

Cull and batch (`RenderList` in core), upload joint matrices, morph weights and
instances, shadow pass (2048 map), opaque batches, sky, then transparent objects
back to front (water first), then particles. With post-processing on, those go to
multisampled offscreen targets instead of the canvas, followed by bloom and
composite. The interface is drawn last.

## Rules

- Only `vec4` and `mat4` uniforms exist. Single values are packed into
  `u_frame` and `u_material`; keep `uniforms.rs` in step with `frame.sh` and
  `material.sh`.
- A new shader program is added to `Programs` in `passes.rs`. A shader error
  stops the build.
- Every scene fragment shader writes both outputs: the finished sRGB color, tone
  mapped in the shader, and the linear light that blooms. Use `write_surface`.
- Some constants are duplicated between Rust and the shaders:
  `MORPH_TEXTURE_WIDTH`, `MAX_POINT_LIGHTS`, `SHADOW_MAP_SIZE`, the width of the
  joint matrix texture and of the ray tracing textures, and texture units.
- Rays give up after a fixed number of visits (`tracing.sh`), which would show
  as missing shadows. Check that when changing how hierarchies are built.
- bgfx draws in the order of its views (shadow, scene, bloom, composite,
  interface), numbered in `passes.rs` and `post.rs`. The scene view keeps the
  order of the calls.
- bgfx has no polygon offset, so `fs_shadow.sc` writes the depth itself.
- It runs once in a program: a second engine fails to start until the first is
  destroyed.
- It cannot recover a lost WebGL context, so it is shut down when the context
  goes and started again when it returns. GPU objects are only a cache of CPU
  data.
- A frame is shown by `present`, not by the draw calls.

## Measuring speed

Time frames paced by `requestAnimationFrame`, on a real GPU
(`--use-angle=metal` on a Mac). Rendering many frames back to back fills the
browser's command queue, and then the CPU time measured is mostly waiting,
which makes this renderer look several times slower than it is.
