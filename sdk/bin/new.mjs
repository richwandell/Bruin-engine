#!/usr/bin/env node
// Makes a new game in the layout every Bruin game uses. It is the bruin-new
// command of the bruin-engine package:
//
//   npx --package bruin-engine bruin-new my-game
//   cd my-game && npm install && npm run dev
//
// The folder's name is the game's name. The files come from templates/game,
// with __SLUG__ (the package name), __TITLE__ (shown to players) and __ENGINE__
// (this version of the engine) filled in. Never writes into a folder that
// already has something in it.

import { existsSync } from "node:fs";
import { mkdir, readdir, readFile, writeFile } from "node:fs/promises";
import { basename, dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const here = dirname(fileURLToPath(import.meta.url));
const template = join(here, "..", "templates", "game");
/** npm drops a packaged .gitignore, so the template calls it this. */
const RENAMED = { gitignore: ".gitignore" };

const fail = (message) => {
  console.error(`bruin-new: ${message}`);
  process.exit(1);
};

const [target, ...rest] = process.argv.slice(2);
if (!target || target.startsWith("-") || rest.length) {
  fail("usage: bruin-new <folder>   (the folder's name is the game's name)");
}

const folder = resolve(target);
const name = basename(folder);
const slug = name.toLowerCase().replace(/[^a-z0-9]+/g, "-").replace(/^-+|-+$/g, "");
if (!slug) fail(`"${name}" has no letters or numbers to name a game after`);
const title = slug.split("-").map((word) => word[0].toUpperCase() + word.slice(1)).join(" ");

if (existsSync(folder) && (await readdir(folder)).length > 0) {
  fail(`${folder} is not empty`);
}

const { version } = JSON.parse(await readFile(join(here, "..", "package.json"), "utf8"));
const fill = (text) =>
  text.replaceAll("__SLUG__", slug).replaceAll("__TITLE__", title).replaceAll("__ENGINE__", version);

async function copy(from, to) {
  await mkdir(to, { recursive: true });
  for (const entry of await readdir(from, { withFileTypes: true })) {
    const source = join(from, entry.name);
    const destination = join(to, RENAMED[entry.name] ?? entry.name);
    if (entry.isDirectory()) await copy(source, destination);
    else await writeFile(destination, fill(await readFile(source, "utf8")));
  }
}

await copy(template, folder);
// Empty folders that the layout names (see AGENTS.md in the new game).
for (const empty of ["assets/game", "assets/source"]) {
  await mkdir(join(folder, empty), { recursive: true });
}

console.log(`Made ${title} in ${folder}

  cd ${target}
  npm install
  npm run dev

Its AGENTS.md says where files go and how to keep assets/ in S3.`);
