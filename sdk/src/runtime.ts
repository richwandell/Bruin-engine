// Loading the engine's WebAssembly, which everything in Bruin runs in.

import init, { type InitInput } from "../wasm/bruin_wasm.js";

let loading: Promise<void> | undefined;
let loaded = false;

/**
 * Loads the engine's WebAssembly. `Engine.create` does this itself. Call it
 * first where there is no engine, as in a Node test that uses
 * `bruin-engine/math` or `bruin-engine/geometry`:
 *
 * ```ts
 * await loadBruin();
 * ```
 *
 * `source` is where the `.wasm` file is, or its bytes, if not the usual place.
 * Only the first call that succeeds counts.
 */
export function loadBruin(source?: InitInput | Promise<InitInput>): Promise<void> {
  loading ??= load(source).catch((error: unknown) => {
    loading = undefined;
    throw error;
  });
  return loading;
}

async function load(source: InitInput | Promise<InitInput> | undefined): Promise<void> {
  // Without a source it finds the file beside itself, in a browser or in Node.
  await init(source);
  loaded = true;
}

/** @internal Gives a clear error rather than a puzzling one before loading. */
export function ready(): void {
  if (!loaded) throw new Error("Bruin is not loaded yet: await loadBruin() or Engine.create first");
}
