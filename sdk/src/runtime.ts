// Loading the engine's WebAssembly, which everything in Bruin runs in.

import init, { type InitInput } from "../wasm/bruin_wasm.js";

declare const process: { versions?: { node?: string } } | undefined;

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
  const module = source ?? (await fromDisk());
  await init(module === undefined ? undefined : { module_or_path: module });
  loaded = true;
}

/** Node cannot `fetch` a file, so there the module is read from disk. */
async function fromDisk(): Promise<Uint8Array<ArrayBuffer> | undefined> {
  if (typeof process === "undefined" || !process?.versions?.node) return undefined;
  const url = new URL("../wasm/bruin_wasm_bg.wasm", import.meta.url);
  if (url.protocol !== "file:") return undefined;
  // Named through a variable so that bundlers leave it to Node.
  const files = "node:fs/promises";
  const { readFile } = await import(/* @vite-ignore */ files);
  return readFile(url);
}

/** @internal Gives a clear error rather than a puzzling one before loading. */
export function ready(): void {
  if (!loaded) throw new Error("Bruin is not loaded yet: await loadBruin() or Engine.create first");
}
