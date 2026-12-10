// Bundles a game for the native app, and runs it there:
//   node scripts/build-native.mjs <game folder> [-- options for the app]
// The bundle goes to <game folder>/build/native, and `--no-run` stops there.

import { spawnSync } from "node:child_process";
import { basename, join, resolve } from "node:path";
import { build, resolveConfig } from "vite";
import { root, run } from "./run.mjs";

const [folder, ...rest] = process.argv.slice(2);
if (!folder) {
  console.error("usage: node scripts/build-native.mjs <game folder> [--no-run] [-- options]");
  process.exit(2);
}
const game = resolve(folder);
const out = join(game, "build", "native");

// The game's own configuration says where the files it ships are.
const { publicDir } = await resolveConfig({ root: game, logLevel: "warn" }, "build");

await build({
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

if (!rest.includes("--no-run")) {
  run("cargo", ["build", "--release", "-p", "bruin-native"]);
  const target = resolve(root, process.env.CARGO_TARGET_DIR || "target");
  const done = spawnSync(
    join(target, "release", process.platform === "win32" ? "bruin-native.exe" : "bruin-native"),
    [join(out, "game.js"), "--assets", publicDir, "--title", basename(game), ...rest.filter((arg) => arg !== "--")],
    { stdio: "inherit" },
  );
  process.exit(done.status ?? 1);
}
