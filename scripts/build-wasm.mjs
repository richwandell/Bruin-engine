// Compiles the engine to wasm with Emscripten and writes sdk/wasm: its module,
// the types, and a wrapper that gives the SDK named exports.

import { copyFileSync, existsSync, mkdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { delimiter, join, resolve } from "node:path";
import { bindgen, emsdk, root, run } from "./run.mjs";

const emscripten = join(emsdk, "upstream", "emscripten");
if (!existsSync(bindgen) || !existsSync(emscripten)) {
  console.error("The wasm toolchain is missing. Run: npm run setup");
  process.exit(1);
}

const target = "wasm32-unknown-emscripten";
const built = join(resolve(root, process.env.CARGO_TARGET_DIR || "target"), target);
const types = join(built, "bruin_engine.d.ts");

// While the bgfx renderer is being brought up to match the WebGL2 one, it is
// built only when asked for.
const bgfx = process.env.BRUIN_RENDERER === "bgfx";

const link = [
  "-sWASM_BINDGEN",
  "-Wno-experimental",
  // wasm-bindgen passes a setting that this Emscripten no longer needs.
  "-Wno-deprecated",
  "-sMODULARIZE",
  "-sEXPORT_ES6",
  "-sENVIRONMENT=web,node",
  "-sALLOW_MEMORY_GROWTH",
  "-sSTACK_SIZE=2MB",
  "--emit-tsd",
  types,
  ...(bgfx
    ? [
        "-sMIN_WEBGL_VERSION=2",
        "-sMAX_WEBGL_VERSION=2",
        "-sFULL_ES3",
        // bgfx is C++.
        "-sDEFAULT_TO_CXX",
        // How the wrapper tells bgfx which canvas to draw into.
        "-sEXPORTED_RUNTIME_METHODS=specialHTMLTargets",
      ]
    : []),
];
run(
  "cargo",
  [
    "rustc", "--release", "--target", target, "-p", "bruin-wasm", "--bin", "bruin_engine",
    ...(bgfx ? ["--features", "bgfx"] : []),
    "--", ...link.flatMap((flag) => ["-C", `link-arg=${flag}`]),
  ],
  {
    ...process.env,
    EMSDK: emsdk,
    // emcc runs tsc to write the types.
    PATH: [emscripten, join(root, ".tools", "bin"), join(root, "node_modules", ".bin"), process.env.PATH].join(delimiter),
    RUSTFLAGS: "-Crelocation-model=static",
  },
);

const out = join(root, "sdk", "wasm");
rmSync(out, { recursive: true, force: true });
mkdirSync(out, { recursive: true });
for (const file of ["bruin_engine.js", "bruin_engine.wasm"]) {
  copyFileSync(join(built, "release", file), join(out, file));
}
copyFileSync(types, join(out, "bruin_engine.d.ts"));

// What the engine exports, as the types list it.
const declared = /^interface BindgenModule \{\n([\s\S]*?)^\}/m.exec(readFileSync(types, "utf8"))?.[1];
if (!declared) throw new Error("Emscripten's types are not laid out as expected");
const classes = [...declared.matchAll(/^ {4}(\w+): typeof \w+;/gm)].map((m) => m[1]);
const functions = [...declared.matchAll(/^ {4}(\w+)\(/gm)].map((m) => m[1]);
const names = [...classes, ...functions];

writeFileSync(join(out, "bruin_wasm.js"), `// Written by scripts/build-wasm.mjs.
import factory from "./bruin_engine.js";

export let ${names.join(", ")};

/** Loads the module and fills in the exports above. */
export default async function init(input) {
  const from = await input;
  const options = {};
  if (typeof from === "string" || from instanceof URL) {
    options.locateFile = () => String(from);
  } else if (from instanceof Response || from instanceof Request) {
    const response = from instanceof Request ? await fetch(from) : from;
    options.wasmBinary = await response.arrayBuffer();
  } else if (from instanceof WebAssembly.Module) {
    options.instantiateWasm = (imports, done) => {
      WebAssembly.instantiate(from, imports).then((instance) => done(instance, from));
      return {};
    };
  } else if (from) {
    options.wasmBinary = from;
  }
  const loaded = await factory(options);
  ({ ${names.join(", ")} } = loaded);
${bgfx ? `  const create = create_engine;
  create_engine = (canvas, antialias) => {
    loaded.specialHTMLTargets["!bruin"] = canvas;
    return create(canvas, antialias);
  };
` : ""}}
`);

writeFileSync(join(out, "bruin_wasm.d.ts"), `// Written by scripts/build-wasm.mjs.
import type { MainModule } from "./bruin_engine.js";

${classes.map((name) => `export declare const ${name}: MainModule["${name}"];
export type ${name} = MainModule["${name}"]["prototype"];`).join("\n")}
${functions.map((name) => `export declare const ${name}: MainModule["${name}"];`).join("\n")}

/** Where the \`.wasm\` file is, or what is in it. */
export type InitInput = string | URL | Request | Response | BufferSource | WebAssembly.Module;
export default function init(input?: InitInput | Promise<InitInput>): Promise<void>;
`);
