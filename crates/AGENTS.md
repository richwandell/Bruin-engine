# crates: the engine, in Rust

| Crate | Package | Contents |
| --- | --- | --- |
| [core](core/AGENTS.md) | `bruin-core` | Platform independent logic, testable natively |
| [api](api/AGENTS.md) | `bruin-api` | The calls TypeScript makes, for any renderer |
| [render](render/AGENTS.md) | `bruin-render` | The renderer, on bgfx |
| [web](web/AGENTS.md) | `bruin-wasm` | The browser build |
| [native](native/AGENTS.md) | `bruin-native` | The app that runs games without a browser, in QuickJS |

Games do not need these: they use the TypeScript API in
[../sdk/AGENTS.md](../sdk/AGENTS.md).

## Design

- Rust owns all engine state. TypeScript holds thin objects referring to it by
  generational `u32` handles (0 means none), so a stale reference errors rather
  than touching something else.
- Mostly numbers and typed arrays cross the wasm boundary during a frame. Key
  codes cross as strings when input is polled.
- Logic goes in `core`; `api` only translates calls, `render` only draws, and
  `web` and `native` only join them to where they run. `core` must not depend on anything
  browser specific.
- Rust is for speed and for building on other platforms later, so behavior
  belongs in `core` even when it would be easy to write in the SDK. TypeScript
  holds only wrappers, what a browser alone can do (events, the gamepad API,
  HTML focus, fetching, image decoding, `requestAnimationFrame`), and trivial
  arithmetic (`vec3`, `clamp`) where a call into wasm costs more than the work.
- A function the host calls once per point is made slow by copying its data
  across each time. Offer a prepared form that keeps the data in Rust, as
  `PolygonSet` and `LineSet` do.

## Adding a feature

1. Implement and test it in `core` (`npm run test:rust`).
2. Expose it in `api/src/lib.rs`; draw it in `render/src/passes.rs` if visible.
3. Wrap it in `sdk/src` and export it from `sdk/src/index.ts`.
4. `npm run build`, add a browser check in `tests/smoke.mjs`, run `npm test`.
5. Update the README and the relevant `AGENTS.md`.

Commands run from the repository root.
