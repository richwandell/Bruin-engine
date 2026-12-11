// A game project folder in the desktop app, read by the app's main process
// through what its preload script exposes as `window.bruinDesktop`. The main
// process only reaches into the folder the user picked, and refuses paths that
// leave it, so this page cannot read or write anywhere else.

import { sortEntries, type Entry, type Project } from "./project.js";

/** What `electron/preload.cjs` exposes. Paths are from the project's root. */
export interface BruinDesktop {
  /** Asks the user for a folder. Null if they cancelled. */
  pick(): Promise<{ name: string } | null>;
  /** The folder opened last time, if it is still there. */
  last(): Promise<{ name: string } | null>;
  /** Makes the last folder the open one. */
  reopen(): Promise<{ name: string }>;
  list(path: string): Promise<{ name: string; folder: boolean }[]>;
  read(path: string): Promise<{ bytes: Uint8Array; modified: number }>;
  exists(path: string): Promise<boolean>;
  /** Writes a new file, making folders. Fails if there is one already. */
  create(path: string, bytes: Uint8Array): Promise<void>;
}

declare global {
  interface Window {
    /** Present only in the desktop app. */
    bruinDesktop?: BruinDesktop;
  }
}

export class DesktopProject implements Project {
  constructor(
    readonly name: string,
    private readonly api: BruinDesktop,
  ) {}

  async list(path = ""): Promise<Entry[]> {
    const rows = await this.api.list(path);
    return sortEntries(
      rows
        .filter((row) => row.name !== ".DS_Store")
        .map((row) => ({
          name: row.name,
          path: path ? `${path}/${row.name}` : row.name,
          folder: row.folder,
        })),
    );
  }

  async file(path: string): Promise<File> {
    const { bytes, modified } = await this.api.read(path);
    return new File([bytes as BlobPart], path.split("/").pop() ?? path, { lastModified: modified });
  }

  exists(path: string): Promise<boolean> {
    return this.api.exists(path);
  }

  async create(path: string, contents: string | Blob): Promise<void> {
    const bytes =
      typeof contents === "string"
        ? new TextEncoder().encode(contents)
        : new Uint8Array(await contents.arrayBuffer());
    await this.api.create(path, bytes);
  }
}
