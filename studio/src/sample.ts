// The courtyard demo, copied into the browser's own storage so that it can be
// opened without picking a folder. Its files are served by the studio.

import { BrowserProject } from "./browser-project.js";
import type { Project } from "./project.js";

export async function sampleProject(): Promise<Project> {
  const base = new URL("sample/", document.baseURI);
  const get = async (path: string) => {
    const response = await fetch(new URL(path, base));
    if (!response.ok || response.headers.get("content-type")?.includes("text/html")) {
      throw new Error("The sample is missing. Run: npm run assets -w bruin-studio");
    }
    return response;
  };
  const files = (await (await get("manifest.json")).json()) as string[];
  const disk = await navigator.storage.getDirectory();
  await disk.removeEntry("Courtyard sample", { recursive: true }).catch(() => undefined);
  const root = await disk.getDirectoryHandle("Courtyard sample", { create: true });
  for (const path of files) {
    const names = path.split("/");
    const name = names.pop()!;
    let folder = root;
    for (const part of names) folder = await folder.getDirectoryHandle(part, { create: true });
    const writable = await (await folder.getFileHandle(name, { create: true })).createWritable();
    await writable.write(await (await get(path)).blob());
    await writable.close();
  }
  return new BrowserProject(root);
}
