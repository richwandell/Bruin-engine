#!/usr/bin/env node
// Builds a game for the native app, and runs it there.
//
//   bruin-native build [game folder]
//   bruin-native run [game folder] [options for the app]
//   bruin-native package [game folder]
//
// The folder is the current one unless given. The bundle goes to its
// build/native, and `package` makes build/package/<Name>.app (and a .zip of it)
// from that and the files the game ships. The app itself is compiled from the
// engine's source, so this needs the package to be linked from an engine
// checkout, and Rust.
//
// A game may say more in its package.json:
//   "bruin": { "name": "Bruin Falls", "icon": "assets/game/ui/logo.png", "id": "com.example.bruinfalls" }
// The name is for the window, the app and where saves go. The icon is a square
// PNG, 1024 pixels or more being best.

import { spawnSync } from "node:child_process";
import {
  chmodSync, cpSync, copyFileSync, existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync,
  writeFileSync,
} from "node:fs";
import { tmpdir } from "node:os";
import { createRequire } from "node:module";
import { basename, join, resolve } from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";

function fail(message, status = 1) {
  console.error(message);
  process.exit(status);
}

const [command, ...rest] = process.argv.slice(2);
if (!["build", "run", "package"].includes(command)) {
  fail("usage: bruin-native build|run|package [game folder] [options for the app]", 2);
}
const game = resolve(rest[0] && !rest[0].startsWith("-") ? rest.shift() : ".");
if (command !== "run" && rest.length) fail(`build takes no options: ${rest.join(" ")}`, 2);

// Node follows the package's link, so this is inside the engine itself.
const engine = fileURLToPath(new URL("../..", import.meta.url));
if (!existsSync(join(engine, "crates", "native", "Cargo.toml"))) {
  fail("The native app is built from the engine's source, which is not beside this package.");
}

const manifest = existsSync(join(game, "package.json"))
  ? JSON.parse(readFileSync(join(game, "package.json"), "utf8"))
  : {};
const settings = manifest.bruin ?? {};
/** "street-takeover" is "Street Takeover". */
const name =
  settings.name ??
  basename(game).split(/[-_\s]+/).filter(Boolean)
    .map((word) => word[0].toUpperCase() + word.slice(1)).join(" ");
const slug = name.toLowerCase().replace(/[^a-z0-9]+/g, "-").replace(/^-|-$/g, "") || "game";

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
    [join(out, "game.js"), "--assets", publicDir, "--title", name, ...rest],
    { stdio: "inherit" },
  );
  process.exit(done.status ?? 1);
}

if (command === "package") {
  if (process.platform !== "darwin") fail("Packaging is only for macOS so far.");
  const target = resolve(engine, process.env.CARGO_TARGET_DIR || "target");
  const program = join(target, "release", "bruin-native");
  const folder = join(game, "build", "package");
  const app = join(folder, `${name}.app`);
  rmSync(folder, { recursive: true, force: true });
  const resources = join(app, "Contents", "Resources");
  mkdirSync(join(app, "Contents", "MacOS"), { recursive: true });
  mkdirSync(resources, { recursive: true });

  const binary = join(app, "Contents", "MacOS", slug);
  copyFileSync(program, binary);
  chmodSync(binary, 0o755);

  // The game's code and title go in one file with a name that doesn't say
  // what it holds, instead of a `game.js` sitting in plain sight: see
  // `Packaged` in crates/native/src/main.rs for the layout this writes. macOS
  // signs the program's exact bytes, so the game cannot be appended there; a
  // resource file is sealed by the same signature as the rest of the app.
  // Compiled to QuickJS bytecode first, with its source text stripped: what
  // ships is not readable as JavaScript (see Game::compile).
  const title = Buffer.from(name, "utf8");
  const bytecode = join(out, "game.bin");
  const compiled = spawnSync(binary, ["--compile", join(out, "game.js"), bytecode], { encoding: "utf8" });
  if (compiled.status !== 0) fail(`compiling the game failed:\n${compiled.stdout}${compiled.stderr}`);
  const source = readFileSync(bytecode);
  const titleLength = Buffer.alloc(8);
  titleLength.writeBigUInt64LE(BigInt(title.length));
  const inner = Buffer.concat([titleLength, title, source]);
  const innerLength = Buffer.alloc(8);
  innerLength.writeBigUInt64LE(BigInt(inner.length));
  const footer = Buffer.concat([innerLength, Buffer.from("BRG1", "ascii")]);
  writeFileSync(join(resources, "data.bin"), Buffer.concat([inner, footer]));
  // What the game ships, and nothing it is made from.
  if (existsSync(publicDir)) cpSync(publicDir, join(resources, "assets"), { recursive: true });
  else mkdirSync(join(resources, "assets"));

  const tool = (program, args) => {
    const done = spawnSync(program, args, { encoding: "utf8" });
    if (done.status !== 0) fail(`${program} failed:\n${done.stdout}${done.stderr}`);
  };
  if (settings.icon) {
    // An icon is a folder of one picture at each size the system asks for.
    const source = resolve(game, settings.icon);
    if (!existsSync(source)) fail(`The icon ${settings.icon} does not exist.`);
    const work = mkdtempSync(join(tmpdir(), "bruin-icon-"));
    const sizes = join(work, "icon.iconset");
    mkdirSync(sizes);
    for (const size of [16, 32, 128, 256, 512]) {
      tool("sips", ["-z", size, size, source, "--out", join(sizes, `icon_${size}x${size}.png`)]);
      tool("sips", ["-z", size * 2, size * 2, source, "--out", join(sizes, `icon_${size}x${size}@2x.png`)]);
    }
    tool("iconutil", ["-c", "icns", sizes, "-o", join(resources, "icon.icns")]);
    rmSync(work, { recursive: true, force: true });
  }

  const text = (value) =>
    String(value).replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;");
  const version = manifest.version ?? "1.0.0";
  writeFileSync(
    join(app, "Contents", "Info.plist"),
    `<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleName</key><string>${text(name)}</string>
  <key>CFBundleDisplayName</key><string>${text(name)}</string>
  <key>CFBundleExecutable</key><string>${slug}</string>
  <key>CFBundleIdentifier</key><string>${text(settings.id ?? `bruin.game.${slug}`)}</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleShortVersionString</key><string>${text(version)}</string>
  <key>CFBundleVersion</key><string>${text(version)}</string>${
    settings.icon ? "\n  <key>CFBundleIconFile</key><string>icon</string>" : ""
  }
  <key>LSApplicationCategoryType</key><string>public.app-category.games</string>
  <key>LSMinimumSystemVersion</key><string>13.0</string>
  <key>NSHighResolutionCapable</key><true/>
  <key>NSSupportsAutomaticGraphicsSwitching</key><true/>
</dict>
</plist>
`,
  );
  // Not signed by a developer, but a program that is not signed at all will not
  // start on every Mac.
  tool("codesign", ["--force", "--deep", "--sign", "-", app]);
  // A zip is what can be sent: Finder zips an app the same way.
  const zip = join(folder, `${name}.zip`);
  tool("ditto", ["-c", "-k", "--keepParent", app, zip]);
  console.log(`Packaged ${app}\n          ${zip}`);
}
