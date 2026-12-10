// The bruin-assets command, with a folder standing in for the S3 bucket.

import assert from "node:assert/strict";
import { execFileSync, spawnSync } from "node:child_process";
import { existsSync } from "node:fs";
import { mkdir, mkdtemp, readFile, rm, symlink, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import test from "node:test";
import { fileURLToPath } from "node:url";

const script = fileURLToPath(new URL("../sdk/bin/assets.mjs", import.meta.url));

/** A game with an empty bucket, and ways to act on it. */
async function game(context) {
  const root = await mkdtemp(join(tmpdir(), "bruin-assets-"));
  context.after(() => rm(root, { recursive: true, force: true }));
  const folder = join(root, "game");
  await mkdir(folder);
  const lock = { bucket: `file:${join(root, "bucket")}`, game: "test-game", files: {} };
  await writeFile(join(folder, "assets.lock.json"), JSON.stringify(lock));
  const path = (name) => join(folder, name);
  return {
    folder,
    path,
    run: (...args) => {
      const done = spawnSync(process.execPath, [script, ...args], { cwd: folder, encoding: "utf8" });
      return { ok: done.status === 0, text: done.stdout + done.stderr };
    },
    write: async (name, text) => {
      await mkdir(dirname(path(name)), { recursive: true });
      await writeFile(path(name), text);
    },
    read: (name) => readFile(path(name), "utf8"),
    locked: async () => Object.keys(JSON.parse(await readFile(path("assets.lock.json"))).files),
  };
}

test("what is pushed can be pulled again, version by version", async (context) => {
  const { run, write, read, path, locked } = await game(context);
  await write("assets/game/models/a.glb", "first");
  await write("assets/source/b.txt", "kept");
  await write("assets/source/.DS_Store", "clutter");
  await write("assets/source/c.blend1", "backup");
  assert.ok(run("push").ok);
  assert.deepEqual(await locked(), ["game/models/a.glb", "source/b.txt"]);
  const first = await read("assets.lock.json");
  assert.equal(run("push").text, "", "nothing new says nothing");

  await write("assets/game/models/a.glb", "second");
  assert.match(run("status").text, /Changed:\n  assets\/game\/models\/a\.glb/);
  assert.ok(run("push").ok);

  // An older lock brings back the older file.
  await write("assets.lock.json", first);
  assert.ok(run("pull").ok);
  assert.equal(await read("assets/game/models/a.glb"), "first");

  await rm(path("assets"), { recursive: true });
  assert.ok(run("pull").ok);
  assert.equal(await read("assets/source/b.txt"), "kept");
});

test("nothing is lost without being asked", async (context) => {
  const { run, write, read, path, locked } = await game(context);
  await write("assets/a.txt", "one");
  await write("assets/b.txt", "two");
  assert.ok(run("push").ok);

  // A clone that has not pulled does not wipe the lock.
  await rm(path("assets/b.txt"));
  const refused = run("push");
  assert.ok(!refused.ok);
  assert.match(refused.text, /assets\/b\.txt[\s\S]*--prune/);
  assert.deepEqual(await locked(), ["a.txt", "b.txt"]);

  // A change never pushed is not written over.
  await write("assets/a.txt", "unsaved");
  const kept = run("pull");
  assert.ok(!kept.ok);
  assert.match(kept.text, /never pushed[\s\S]*assets\/a\.txt/);
  assert.equal(await read("assets/a.txt"), "unsaved");
  assert.ok(!existsSync(path("assets/b.txt")), "nothing is touched when something is refused");
  assert.ok(run("pull", "--force").ok);
  assert.equal(await read("assets/a.txt"), "one");

  await rm(path("assets/b.txt"));
  assert.ok(run("push", "--prune").ok);
  assert.deepEqual(await locked(), ["a.txt"]);
});

test("a lock cannot reach outside assets/", async (context) => {
  const { run, write, read } = await game(context);
  const lock = JSON.parse(await read("assets.lock.json"));
  for (const path of ["../escape", "/etc/escape", "a/../../escape"]) {
    await write("assets.lock.json", JSON.stringify({ ...lock, files: { [path]: "0".repeat(64) } }));
    assert.match(run("pull").text, /not a path inside/);
  }
});

test("the commit hook records what a commit uses", async (context) => {
  const { folder, run, write } = await game(context);
  const git = (...args) => execFileSync("git", args, { cwd: folder, encoding: "utf8" });
  git("init", "-q");
  git("config", "user.email", "test@example.com");
  git("config", "user.name", "Test");
  await write(".gitignore", "assets/\nnode_modules/\n");
  // As npm installs it, which is all the hook may rely on.
  await mkdir(join(folder, "node_modules", ".bin"), { recursive: true });
  await symlink(script, join(folder, "node_modules", ".bin", "bruin-assets"));
  await write("assets/a.txt", "one");
  assert.ok(run("install-hook").ok);
  git("add", ".gitignore");
  git("commit", "-qm", "first");
  assert.match(git("show", "HEAD:assets.lock.json"), /"a\.txt"/);
  assert.equal(git("ls-files"), ".gitignore\nassets.lock.json\n");
});
