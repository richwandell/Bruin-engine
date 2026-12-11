#!/usr/bin/env node
// Keeps a game's assets/ folder in S3, with Git recording which version of each
// file a commit uses. It is the bruin-assets command of the bruin-engine package,
// which a game runs from its npm scripts:
//
//   "assets:status": "bruin-assets status",
//   "assets:push": "bruin-assets push",       (-- --prune records deletions)
//   "assets:pull": "bruin-assets pull",       (-- --force drops unpushed changes)
//   "assets:hook": "bruin-assets install-hook"
//
// assets.lock.json, which Git holds, names the bucket and lists each file with
// the SHA-256 of its contents. A file is stored under that fingerprint, so it is
// uploaded once and never overwritten, and checking out an old commit and
// pulling gives that commit's files. Needs the AWS CLI, signed in.

import { execFileSync } from "node:child_process";
import { createHash } from "node:crypto";
import { createReadStream, existsSync } from "node:fs";
import {
  chmod, copyFile, mkdir, readdir, readFile, rename, rm, writeFile,
} from "node:fs/promises";
import { dirname, join, relative, resolve, sep } from "node:path";

const LOCK = "assets.lock.json";
const FOLDER = "assets";
/** Left behind by editors and tools, and not worth keeping. */
const IGNORED = /(^|\/)(\.DS_Store|Thumbs\.db|__pycache__(\/|$))|\.blend[0-9]+$|\.assets-part$/;

class Refused extends Error {}

async function readLock() {
  const text = await readFile(LOCK, "utf8").catch(() => {
    throw new Refused(
      `There is no ${LOCK} here. Run this in a game's folder, with a lock file such as\n` +
        '{ "bucket": "my-assets", "region": "us-east-1", "game": "my-game", "files": {} }',
    );
  });
  const lock = JSON.parse(text);
  if (!lock.bucket || !/^[\w-]+$/.test(lock.game ?? "")) {
    throw new Refused(`${LOCK} needs a "bucket" (an S3 bucket's name, or file:/some/folder to try it here) and a "game" name`);
  }
  lock.files ??= {};
  // The file comes from a repository, so it may not name anything outside.
  for (const [path, hash] of Object.entries(lock.files)) {
    const inside = relative(resolve(FOLDER), resolve(FOLDER, path));
    if (!inside || inside.startsWith("..") || inside !== path.split("/").join(sep)) {
      throw new Refused(`${LOCK} lists "${path}", which is not a path inside ${FOLDER}/`);
    }
    if (!/^[0-9a-f]{64}$/.test(hash)) throw new Refused(`${LOCK}: ${path} has no fingerprint`);
  }
  return lock;
}

async function fingerprint(path) {
  const hash = createHash("sha256");
  for await (const chunk of createReadStream(path)) hash.update(chunk);
  return hash.digest("hex");
}

/** Every file in assets/, by its path there, with its fingerprint. */
async function local() {
  const found = {};
  if (!existsSync(FOLDER)) return found;
  const entries = await readdir(FOLDER, { recursive: true, withFileTypes: true });
  for (const entry of entries) {
    const path = relative(FOLDER, join(entry.parentPath, entry.name)).split(sep).join("/");
    if (IGNORED.test(path)) continue;
    if (entry.isSymbolicLink()) throw new Refused(`${FOLDER}/${path} is a link: put the file there`);
    if (entry.isFile()) found[path] = await fingerprint(join(FOLDER, path));
  }
  return found;
}

/** Where the files are kept: S3, or for tests a folder given as "file:<path>". */
function store({ bucket, game, region = "us-east-1" }) {
  if (bucket.startsWith("file:")) {
    const folder = join(bucket.slice(5), game);
    return {
      list: async () => new Set(await readdir(folder).catch(() => [])),
      put: async (path, hash) => {
        await mkdir(folder, { recursive: true });
        await copyFile(path, join(folder, hash));
      },
      get: (hash, path) => copyFile(join(folder, hash), path),
    };
  }
  const aws = (...args) =>
    execFileSync("aws", [...args, "--region", region], {
      encoding: "utf8",
      stdio: ["ignore", "pipe", "inherit"],
      maxBuffer: 64 * 1024 * 1024,
    });
  const at = (hash) => `s3://${bucket}/${game}/${hash}`;
  return {
    async list() {
      const keys = JSON.parse(
        aws("s3api", "list-objects-v2", "--bucket", bucket, "--prefix", `${game}/`,
          "--query", "Contents[].Key", "--output", "json") || "null",
      );
      return new Set((keys ?? []).map((key) => key.slice(game.length + 1)));
    },
    put: async (path, hash) =>
      void aws("s3", "cp", path, at(hash), "--only-show-errors", "--checksum-algorithm", "SHA256"),
    get: async (hash, path) => void aws("s3", "cp", at(hash), path, "--only-show-errors"),
  };
}

/** What differs between the folder and the lock. */
function compare(files, locked) {
  return {
    added: Object.keys(files).filter((path) => !(path in locked)),
    changed: Object.keys(files).filter((path) => path in locked && locked[path] !== files[path]),
    missing: Object.keys(locked).filter((path) => !(path in files)),
  };
}

const listed = (paths) => paths.map((path) => `  ${FOLDER}/${path}`).join("\n");

async function status() {
  const lock = await readLock();
  const { added, changed, missing } = compare(await local(), lock.files);
  for (const [title, paths] of [["New", added], ["Changed", changed], ["Not here", missing]]) {
    if (paths.length) console.log(`${title}:\n${listed(paths)}`);
  }
  if (!added.length && !changed.length && !missing.length) console.log("Assets match the lock.");
}

async function push(prune) {
  const lock = await readLock();
  const files = await local();
  const { added, changed, missing } = compare(files, lock.files);
  if (missing.length && !prune) {
    throw new Refused(
      `These are in ${LOCK} but not here:\n${listed(missing)}\n` +
        "Run `npm run assets:pull` to get them, or `npm run assets:push -- --prune` " +
        "if you deleted them.",
    );
  }
  // Nothing new needs no network, so that commits work offline.
  if (!added.length && !changed.length && !missing.length) return;
  const to = store(lock);
  const stored = await to.list();
  for (const path of [...added, ...changed]) {
    const hash = files[path];
    if (stored.has(hash)) continue;
    console.log(`Uploading ${FOLDER}/${path}`);
    await to.put(join(FOLDER, path), hash);
    stored.add(hash);
  }
  lock.files = Object.fromEntries(Object.entries(files).sort(([a], [b]) => (a < b ? -1 : 1)));
  await writeFile(LOCK, `${JSON.stringify(lock, null, 2)}\n`);
  console.log(`${Object.keys(files).length} assets recorded in ${LOCK}`);
}

async function pull(force) {
  const lock = await readLock();
  const files = await local();
  const wanted = Object.entries(lock.files).filter(([path, hash]) => files[path] !== hash);
  const { added } = compare(files, lock.files);
  if (added.length) console.log(`Here but not in ${LOCK}, and left alone:\n${listed(added)}`);
  if (!wanted.length) return console.log("Assets are up to date.");
  const from = store(lock);
  const stored = await from.list();
  // Nothing is touched unless everything that would be replaced is safe.
  const unsaved = wanted.map(([path]) => path).filter((p) => files[p] && !stored.has(files[p]));
  if (unsaved.length && !force) {
    throw new Refused(
      `These have changes that were never pushed:\n${listed(unsaved)}\n` +
        "Copy them elsewhere or push them, or `npm run assets:pull -- --force` to lose " +
        "the changes.",
    );
  }
  for (const [path, hash] of wanted) {
    console.log(`Downloading ${FOLDER}/${path}`);
    const target = join(FOLDER, path);
    const part = `${target}.assets-part`;
    await mkdir(dirname(target), { recursive: true });
    try {
      await from.get(hash, part);
      if ((await fingerprint(part)) !== hash) throw new Refused(`${path} arrived damaged`);
      await rename(part, target);
    } finally {
      await rm(part, { force: true });
    }
  }
}

/** What marks a hook as this tool's own, to be replaced when it changes. */
const MARK = "# Uploads changed assets and records them in this commit.";

/** A pre-commit hook that pushes, so that a commit never names unstored files. */
async function installHook() {
  await readLock();
  const git = (...args) => execFileSync("git", args, { encoding: "utf8" }).trim();
  const hook = resolve(git("rev-parse", "--git-path", "hooks/pre-commit"));
  // Git runs hooks at the top of the repository, which may be above the game.
  const folder = git("rev-parse", "--show-prefix") || ".";
  const text = `#!/bin/sh
${MARK}
cd "${folder}" || exit 1
[ -d ${FOLDER} ] || exit 0
node_modules/.bin/bruin-assets push && git add ${LOCK}
`;
  const existing = await readFile(hook, "utf8").catch(() => null);
  if (existing !== null && !existing.includes(MARK)) {
    throw new Refused(`There is already a hook at ${hook}; add the push to it by hand`);
  }
  await mkdir(dirname(hook), { recursive: true });
  await writeFile(hook, text);
  await chmod(hook, 0o755);
  console.log("Installed: each commit now pushes changed assets.");
}

const [command, ...flags] = process.argv.slice(2);
const commands = {
  status,
  push: () => push(flags.includes("--prune")),
  pull: () => pull(flags.includes("--force")),
  "install-hook": installHook,
};
try {
  if (!commands[command]) throw new Refused("Use: status, push, pull or install-hook");
  await commands[command]();
} catch (error) {
  console.error(error instanceof Refused ? error.message : error);
  process.exitCode = 1;
}
