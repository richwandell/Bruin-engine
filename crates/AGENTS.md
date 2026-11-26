# crates: the engine, in Rust

| Crate | Package | Contents |
| --- | --- | --- |
| [core](core/AGENTS.md) | `engine-core` | Platform independent logic, testable natively |
| [web](web/AGENTS.md) | `engine-wasm` | WebGL2 renderer, shaders, wasm bindings |

Games do not need these: they use the TypeScript API in
[../sdk/AGENTS.md](../sdk/AGENTS.md).

## Design

- Rust owns all engine state. TypeScript holds thin objects referring to it by
  generational `u32` handles (0 means none), so a stale reference errors rather
  than touching something else.
- Only numbers and typed arrays cross the wasm boundary during a frame.
- Logic goes in `core`; `web` only translates calls and draws. `core` must not
  depend on anything browser specific.

## Adding a feature

1. Implement and test it in `core` (`npm run test:rust`).
2. Expose it in `web/src/lib.rs`; draw it in `web/src/renderer.rs` if visible.
3. Wrap it in `sdk/src` and export it from `sdk/src/index.ts`.
4. `npm run build`, add a browser check in `tests/smoke.mjs`, run `npm test`.
5. Update the README and the relevant `AGENTS.md`.

Commands run from the repository root.
