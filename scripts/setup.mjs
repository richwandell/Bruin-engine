// Installs what the engine is built with: the wasm toolchain and bgfx. They go
// into ./.tools so that their versions are the ones the engine is tested with,
// without touching any global install.

import { spawnSync } from "node:child_process";
import { existsSync, readdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { availableParallelism } from "node:os";
import { join } from "node:path";
import { emsdk, root, run } from "./run.mjs";

const EMSCRIPTEN = "7.0.4";
// bgfx and the two libraries it needs, which change together.
const BGFX = {
  bx: "65b866cbbfca746c6b58ed65e4ca08d1aee90e2d",
  bimg: "8ac8ecf85671fb4923bf8e4ca53c1af38563298a",
  bgfx: "61b4c8ba29208d443000a970c15680b58a38b6e4",
};

const manifest = readFileSync(join(root, "crates", "web", "Cargo.toml"), "utf8");
const version = /^wasm-bindgen = "=(.*)"/m.exec(manifest)?.[1];
if (!version) throw new Error("crates/web/Cargo.toml does not pin wasm-bindgen");

run("rustup", ["target", "add", "wasm32-unknown-emscripten"]);
run("cargo", ["install", "wasm-bindgen-cli", "--version", version, "--locked", "--root", ".tools"]);

if (!existsSync(join(emsdk, "emsdk.py"))) {
  run("git", ["clone", "--depth", "1", "https://github.com/emscripten-core/emsdk.git", emsdk]);
}
// Both do nothing when it is already there.
const python = process.platform === "win32" ? "python" : "python3";
for (const step of ["install", "activate"]) run(python, [join(emsdk, "emsdk.py"), step, EMSCRIPTEN]);

for (const [name, commit] of Object.entries(BGFX)) {
  const folder = join(root, ".tools", name);
  if (!existsSync(join(folder, ".git"))) {
    run("git", ["init", "--quiet", folder]);
    run("git", ["-C", folder, "remote", "add", "origin", `https://github.com/bkaradzic/${name}.git`]);
  }
  const head = spawnSync("git", ["-C", folder, "rev-parse", "--verify", "--quiet", "HEAD"]);
  if (head.stdout.toString().trim() === commit) continue;
  run("git", ["-C", folder, "fetch", "--depth", "1", "origin", commit]);
  run("git", ["-C", folder, "checkout", "--quiet", "--detach", commit]);
}

// bgfx's shader compiler, which `crates/render` runs when it is built.
if (process.platform === "darwin") {
  const bgfx = join(root, ".tools", "bgfx");
  const system = process.arch === "arm64" ? "osx-arm64" : "osx-x64";
  const built = join(bgfx, ".build", system);
  const stamp = join(built, "bin", "commits");
  const commits = Object.values(BGFX).join("\n");
  const upToDate =
    existsSync(join(built, "bin", "shadercRelease")) &&
    existsSync(stamp) &&
    readFileSync(stamp, "utf8") === commits;
  if (!upToDate) {
    const genie = join(root, ".tools", "bx", "tools", "bin", "darwin", "genie");
    run(genie, ["--with-tools", `--gcc=${system}`, "gmake"], process.env, bgfx);
    const jobs = `-j${availableParallelism()}`;
    run("make", ["-C", `.build/projects/gmake-${system}`, "config=release", "shaderc", jobs], process.env, bgfx);
    // Only the program is used, and what it is made from takes 3 GB.
    for (const name of readdirSync(join(built, "bin"))) {
      if (name !== "shadercRelease") rmSync(join(built, "bin", name), { recursive: true });
    }
    rmSync(join(built, "obj"), { recursive: true, force: true });
    writeFileSync(stamp, commits);
  }
} else {
  console.warn("bgfx's shader compiler is only built on macOS so far: crates/render will not build here.");
}
