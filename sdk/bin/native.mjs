#!/usr/bin/env node
// Builds a game for the native app, and runs it there.
//
//   bruin-native build [game folder]
//   bruin-native run [game folder] [options for the app]
//
// The folder is the current one unless given. The bundle goes to its
// build/native. The app itself is compiled from the engine's source, so this
// needs the package to be linked from an engine checkout, and Rust.

import { spawnSync } from "node:child_process";
import { existsSync } from "node:fs";
import { createRequire } from "node:module";
import { basename, join, resolve } from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";

function fail(message, status = 1) {
  console.error(message);
  process.exit(status);
}

const [command, ...rest] = process.argv.slice(2);
if (command !== "build" && command !== "run") {
  fail("usage: bruin-native build|run [game folder] [options for the app]", 2);
}
const game = resolve(rest[0] && !rest[0].startsWith("-") ? rest.shift() : ".");
if (command === "build" && rest.length) fail(`build takes no options: ${rest.join(" ")}`, 2);

// Node follows the package's link, so this is inside the engine itself.
const engine = fileURLToPath(new URL("../..", import.meta.url));
if (!existsSync(join(engine, "crates", "native", "Cargo.toml"))) {
  fail("The native app is built from the engine's source, which is not beside this package.");
}

// The game's own Vite, and its configuration for where the shipped files are.
const vite = await import(pathToFileURL(createRequire(join(game, "package.json")).resolve("vite")));
const { publicDir } = await vite.resolveConfig({ root: game, logLevel: "warn" }, "build");
const out = join(game, "build", "native");

await vite.build({
  root: game,
  configFile: false,
  publicDir: false,
  logLevel: "warn",
  plugins: [{
    name: "bruin-native",
    enforce: "pre",
    // In place of the wasm module, the app's own calls.
    resolveId: (id) =>
      id.endsWith("wasm/bruin_wasm.js") ? { id: "bruin:wasm", external: true } : null,
  }],
  build: {
    outDir: out,
    emptyOutDir: true,
    target: "es2022",
    minify: false,
    lib: { entry: "src/main.ts", formats: ["es"], fileName: () => "game.js" },
  },
});

const cargo = spawnSync("cargo", ["build", "--release", "-p", "bruin-native"], {
  cwd: engine,
  stdio: "inherit",
});
if (cargo.error?.code === "ENOENT") fail("cargo was not found: install Rust from https://rustup.rs");
if (cargo.status !== 0) process.exit(cargo.status ?? 1);

if (command === "run") {
  const target = resolve(engine, process.env.CARGO_TARGET_DIR || "target");
  const app = join(target, "release", process.platform === "win32" ? "bruin-native.exe" : "bruin-native");
  const done = spawnSync(
    app,
    [join(out, "game.js"), "--assets", publicDir, "--title", basename(game), ...rest],
    { stdio: "inherit" },
  );
  process.exit(done.status ?? 1);
}
