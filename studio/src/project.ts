// A game project folder on disk, read through the browser's File System Access
// API. Nothing is uploaded: the browser hands the page the folder the user picks.

export interface Entry {
  name: string;
  /** From the project root, with "/" between names. */
  path: string;
  folder: boolean;
}

/** Folders that are listed but not worth opening by accident. */
const QUIET = new Set(["node_modules", ".git", "target"]);

export const quiet = (entry: Entry) => entry.folder && QUIET.has(entry.name);

export class Project {
  constructor(readonly root: FileSystemDirectoryHandle) {}

  get name(): string {
    return this.root.name;
  }

  /** What a folder holds: folders first, each group by name. */
  async list(path = ""): Promise<Entry[]> {
    const folder = await this.folder(path);
    const entries: Entry[] = [];
    for await (const handle of folder.values()) {
      if (handle.name === ".DS_Store") continue;
      entries.push({
        name: handle.name,
        path: path ? `${path}/${handle.name}` : handle.name,
        folder: handle.kind === "directory",
      });
    }
    return entries.sort(
      (a, b) => Number(b.folder) - Number(a.folder) || a.name.localeCompare(b.name),
    );
  }

  async file(path: string): Promise<File> {
    const names = split(path);
    const name = names.pop();
    if (!name) throw new Error("No file named");
    const folder = await this.folder(names.join("/"));
    return (await folder.getFileHandle(name)).getFile();
  }

  async exists(path: string): Promise<boolean> {
    return this.file(path).then(
      () => true,
      () => false,
    );
  }

  /**
   * Saves a new file, making folders as needed, and asking the user for
   * permission to write if it has not been given. Never replaces a file.
   */
  async create(path: string, contents: string | Blob): Promise<void> {
    const state = await this.root.requestPermission({ mode: "readwrite" });
    if (state !== "granted") throw new Error("Permission to write was not given");
    if (await this.exists(path)) throw new Error(`${path} already exists`);
    const names = split(path);
    const name = names.pop()!;
    let folder = this.root;
    for (const part of names) folder = await folder.getDirectoryHandle(part, { create: true });
    const writable = await (await folder.getFileHandle(name, { create: true })).createWritable();
    await writable.write(contents);
    await writable.close();
  }

  private async folder(path: string): Promise<FileSystemDirectoryHandle> {
    let folder = this.root;
    for (const part of split(path)) folder = await folder.getDirectoryHandle(part);
    return folder;
  }
}

/** The names along a path. Refuses anything that would leave the project. */
function split(path: string): string[] {
  const names = path.split("/").filter((name) => name !== "" && name !== ".");
  if (names.includes("..")) throw new Error(`${path} leads outside the project`);
  return names;
}

export const supported = (): boolean => "showDirectoryPicker" in window;

export async function pickProject(): Promise<Project> {
  const root = await window.showDirectoryPicker({ id: "bruin-project", mode: "read" });
  const project = new Project(root);
  await remember(root).catch(() => undefined);
  return project;
}

// The last folder is kept in IndexedDB, so that it can be reopened with a click.

const STORE = "projects";

function database(): Promise<IDBDatabase> {
  return new Promise((resolve, reject) => {
    const request = indexedDB.open("bruin-studio", 1);
    request.onupgradeneeded = () => request.result.createObjectStore(STORE);
    request.onsuccess = () => resolve(request.result);
    request.onerror = () => reject(request.error);
  });
}

async function transact<T>(
  mode: IDBTransactionMode,
  run: (store: IDBObjectStore) => IDBRequest<T>,
): Promise<T> {
  const db = await database();
  try {
    return await new Promise<T>((resolve, reject) => {
      const transaction = db.transaction(STORE, mode);
      const request = run(transaction.objectStore(STORE));
      transaction.oncomplete = () => resolve(request.result);
      transaction.onerror = () => reject(transaction.error);
    });
  } finally {
    db.close();
  }
}

const remember = (handle: FileSystemDirectoryHandle) =>
  transact("readwrite", (store) => store.put(handle, "last"));

export const lastFolder = (): Promise<FileSystemDirectoryHandle | undefined> =>
  transact("readonly", (store) => store.get("last")).catch(() => undefined);

/** Call from a click: the browser asks the user to allow reading again. */
export async function reopen(root: FileSystemDirectoryHandle): Promise<Project> {
  const state = await root.requestPermission({ mode: "read" });
  if (state !== "granted") throw new Error("Permission to read was not given");
  return new Project(root);
}
