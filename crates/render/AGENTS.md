# crates/render: the bgfx renderer

Package `bruin-render`. It implements the `Renderer` trait of
[../api](../api/AGENTS.md) with [bgfx](https://github.com/bkaradzic/bgfx), so
that one renderer can serve the browser and native games.

It is being built to replace the WebGL2 renderer in [../web](../web/AGENTS.md),
which is still the default. Until that one is deleted, **a change to how things
look goes into both**. Build and test with this one by setting
`BRUIN_RENDERER=bgfx`:

```sh
BRUIN_RENDERER=bgfx npm run build
BRUIN_RENDERER=bgfx npm test
```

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
| `ffi.rs` | The bindings, and handle types that free what they hold |

`shaders/` is in bgfx's `.sc` dialect of GLSL. A `.sh` file is included by
others; `varying.def.sc` declares every attribute and varying. The roles match
the table in [../web/AGENTS.md](../web/AGENTS.md).

## Rules

- Only `vec4` and `mat4` uniforms exist. Single values are packed into
  `u_frame` and `u_material`; keep `uniforms.rs` in step with `frame.sh` and
  `material.sh`.
- A new shader program is added in `Gpu::new`. A shader error stops the build.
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
