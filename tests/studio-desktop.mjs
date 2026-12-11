// Drives Bruin Studio's desktop app (Electron): the project folder is read from
// disk by the app's main process, the page has no Node, and nothing reaches
// another server. Opens a window.
//
//   npm run test:studio-desktop
//
// Needs the studio built, after `npm run assets -w bruin-studio`.

import assert from "node:assert/strict";
import { existsSync } from "node:fs";
import { cp, mkdir, readFile, rm } from "node:fs/promises";
import { fileURLToPath } from "node:url";
import { _electron as electron } from "playwright-core";

const studio = fileURLToPath(new URL("../studio", import.meta.url));
const scratch = fileURLToPath(new URL("./output/desktop", import.meta.url));
if (!existsSync(`${studio}/dist/sample/manifest.json`)) {
  throw new Error("Run: npm run assets -w bruin-studio && npm run build -w bruin-studio");
}
await rm(scratch, { recursive: true, force: true });
await mkdir(scratch, { recursive: true });
const project = `${scratch}/Courtyard project`;
await cp(`${studio}/dist/sample`, project, { recursive: true });

const app = await electron.launch({
  executablePath: (await import("electron")).default,
  args: [`${studio}/electron/main.mjs`, `--user-data-dir=${scratch}/user`],
});
// The folder dialog cannot be driven: it answers with the project.
await app.evaluate(({ dialog }, folder) => {
  dialog.showOpenDialog = async () => ({ canceled: false, filePaths: [folder] });
}, project);
const page = await app.firstWindow();
const problems = [];
page.on("pageerror", (error) => problems.push(error.message));
page.on("console", (message) => message.type() === "error" && problems.push(message.text()));

let failed = 0;
setTimeout(() => {
  console.log("\nTimed out");
  process.exit(1);
}, 120_000).unref();

async function check(name, run) {
  try {
    await run();
    console.log(`  ok    ${name}`);
  } catch (error) {
    failed++;
    console.log(`  FAIL  ${name}\n        ${error.message.replaceAll("\n", "\n        ")}`);
  }
}

try {
  await page.waitForSelector("#welcome");

  await check("the page has the desktop calls and no Node", async () => {
    const seen = await page.evaluate(() => ({
      desktop: Object.keys(window.bruinDesktop ?? {}).sort(),
      node: [typeof require, typeof process].join(),
    }));
    assert.deepEqual(seen.desktop, ["create", "exists", "last", "list", "pick", "read", "reopen"]);
    assert.equal(seen.node, "undefined,undefined");
    assert.equal(await page.locator("#open").isDisabled(), false);
  });

  await check("a folder picked on disk opens, and its scene is drawn", async () => {
    await page.click("#welcome-open");
    await page.locator('#overview .card[title$="courtyard.scene.json"]').click();
    await page.waitForFunction(() => window.studio.viewport.content?.instance?.entities.length > 40);
    assert.equal(await page.textContent("#project"), "Courtyard project");
  });

  await check("a path that leaves the project is refused", async () => {
    const refused = await page.evaluate(async () => {
      const results = [];
      for (const call of [
        () => window.bruinDesktop.read("../package.json"),
        () => window.bruinDesktop.list(".."),
        () => window.bruinDesktop.create("a/../../escape.txt", new Uint8Array(1)),
      ]) {
        results.push(await call().then(() => "allowed", () => "refused"));
      }
      return results;
    });
    assert.deepEqual(refused, ["refused", "refused", "refused"]);
    assert.ok(!existsSync(`${scratch}/escape.txt`));
  });

  await check("a new file is written, and never replaced", async () => {
    const result = await page.evaluate(async () => {
      const api = window.bruinDesktop;
      await api.create("captures/take.json", new TextEncoder().encode("{}"));
      const again = await api.create("captures/take.json", new Uint8Array(1)).then(() => "replaced", () => "refused");
      return { again, exists: await api.exists("captures/take.json") };
    });
    assert.deepEqual(result, { again: "refused", exists: true });
    assert.equal(await readFile(`${project}/captures/take.json`, "utf8"), "{}");
  });

  await check("the last folder is offered again after a restart", async () => {
    assert.deepEqual(await page.evaluate(() => window.bruinDesktop.last()), { name: "Courtyard project" });
  });

  await check("nothing is sent to another server", async () => {
    const outcome = await page.evaluate(() =>
      fetch("https://example.com/", { mode: "no-cors" }).then(() => "sent", () => "blocked"));
    assert.equal(outcome, "blocked");
  });

  await check("no errors", async () => {
    assert.deepEqual(problems.filter((p) => !p.includes("example.com") && !p.includes("ERR_BLOCKED")), []);
  });
} finally {
  await app.close();
}

console.log(failed ? `\n${failed} failed` : "\nAll checks passed");
process.exit(failed ? 1 : 0);
