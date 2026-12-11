// A game project folder, as the studio sees it. How it is reached (the browser's
// File System Access API, or the desktop app reading the disk) is up to the
// implementation: see `browser-project.ts`. No browser APIs here, so that Node
// tests can import it.

export interface Entry {
  name: string;
  /** From the project root, with "/" between names. */
  path: string;
  folder: boolean;
}

/** Folders that are listed but not worth opening by accident. */
const QUIET = new Set(["node_modules", ".git", "target"]);

export const quiet = (entry: Entry) => entry.folder && QUIET.has(entry.name);

export interface Project {
  /** The folder's name. */
  readonly name: string;

  /** What a folder holds ("" is the root): folders first, each group by name. */
  list(path?: string): Promise<Entry[]>;

  /** Reads a file; rejects if there is none. `lastModified` shows a change. */
  file(path: string): Promise<File>;

  exists(path: string): Promise<boolean>;

  /**
   * Saves a new file, making folders as needed, and getting permission to write
   * if it has not been given. Never replaces a file.
   */
  create(path: string, contents: string | Blob): Promise<void>;
}

/** Folders first, each group by name. */
export const sortEntries = (entries: Entry[]): Entry[] =>
  entries.sort((a, b) => Number(b.folder) - Number(a.folder) || a.name.localeCompare(b.name));

/** The names along a path. Refuses anything that would leave the project. */
export function split(path: string): string[] {
  const names = path.split("/").filter((name) => name !== "" && name !== ".");
  if (names.includes("..")) throw new Error(`${path} leads outside the project`);
  return names;
}
