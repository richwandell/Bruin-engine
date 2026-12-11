// Bruin Studio as a desktop app: the same page the browser serves, in a window,
// with the project folder read from disk by this process rather than through the
// browser's folder picker.
//
//   npm run desktop -w bruin-studio     (from the repository root)
//
// The page is served from `dist/` under bruin://studio/, a secure origin, so the
// camera and wasm work as they do over https. Nothing leaves the computer: every
// request to another server is cancelled here, as well as by the page's own
// Content-Security-Policy.

import { app, BrowserWindow, dialog, ipcMain, protocol, session, systemPreferences } from "electron";
import { mkdir, readdir, readFile, stat, writeFile } from "node:fs/promises";
import { dirname, extname, join, normalize, sep } from "node:path";
import { fileURLToPath } from "node:url";

const here = dirname(fileURLToPath(import.meta.url));
const dist = join(here, "..", "dist");
const ORIGIN = "bruin://studio";
// For working on the page: `STUDIO_URL=http://localhost:5173 npm run desktop`.
const dev = process.env.STUDIO_URL ? new URL(process.env.STUDIO_URL).origin : null;

protocol.registerSchemesAsPrivileged([
  { scheme: "bruin", privileges: { standard: true, secure: true, supportFetchAPI: true, stream: true } },
]);

const TYPES = {
  ".html": "text/html; charset=utf-8",
  ".js": "text/javascript",
  ".mjs": "text/javascript",
  ".css": "text/css",
  ".json": "application/json",
  ".wasm": "application/wasm",
  ".svg": "image/svg+xml",
  ".png": "image/png",
  ".jpg": "image/jpeg",
  ".ttf": "font/ttf",
  ".glb": "model/gltf-binary",
};

/** Serves `dist/`, and nothing outside it. */
async function serve(request) {
  const url = new URL(request.url);
  let path = decodeURIComponent(url.pathname);
  if (path.endsWith("/")) path += "index.html";
  const file = normalize(join(dist, path));
  if (!file.startsWith(dist + sep)) return new Response("Not found", { status: 404 });
  try {
    const bytes = await readFile(file);
    return new Response(bytes, {
      headers: { "content-type": TYPES[extname(file).toLowerCase()] ?? "application/octet-stream" },
    });
  } catch {
    return new Response("Not found", { status: 404 });
  }
}

// ----- the project folder -----------------------------------------------------
//
// One folder is open at a time, and every call is relative to it.

let root = null;
const lastFile = () => join(app.getPath("userData"), "last-project.json");

/** The path inside the project, or an error if it would leave it. */
function inside(path) {
  if (!root) throw new Error("No project is open");
  const names = String(path).split("/").filter((name) => name !== "" && name !== ".");
  if (names.some((name) => name === ".." || name.includes("\\") || name.includes("\0"))) {
    throw new Error(`${path} leads outside the project`);
  }
  return join(root, ...names);
}

const opened = (folder) => {
  root = folder;
  return { name: folder.split(sep).pop() };
};

async function remember(folder) {
  await writeFile(lastFile(), JSON.stringify({ folder })).catch(() => undefined);
}

async function lastFolder() {
  try {
    const { folder } = JSON.parse(await readFile(lastFile(), "utf8"));
    return (await stat(folder)).isDirectory() ? folder : null;
  } catch {
    return null;
  }
}

/** Only the studio's own page may ask. */
function trusted(event) {
  const url = event.senderFrame?.url ?? "";
  return url.startsWith(`${ORIGIN}/`) || (dev !== null && url.startsWith(dev));
}

function handle(channel, run) {
  ipcMain.handle(channel, (event, ...args) => {
    if (!trusted(event)) throw new Error("Not allowed");
    return run(event, ...args);
  });
}

handle("project:pick", async (event) => {
  const window = BrowserWindow.fromWebContents(event.sender);
  const { canceled, filePaths } = await dialog.showOpenDialog(window, {
    title: "Open a game's folder",
    properties: ["openDirectory", "createDirectory"],
  });
  if (canceled || !filePaths[0]) return null;
  await remember(filePaths[0]);
  return opened(filePaths[0]);
});

handle("project:last", async () => {
  const folder = await lastFolder();
  return folder ? { name: folder.split(sep).pop() } : null;
});

handle("project:reopen", async () => {
  const folder = await lastFolder();
  if (!folder) throw new Error("The last project is gone");
  return opened(folder);
});

handle("project:list", async (_event, path) => {
  const entries = await readdir(inside(path), { withFileTypes: true });
  return Promise.all(
    entries.map(async (entry) => ({
      name: entry.name,
      // A link to a folder (node_modules often is) counts as the folder.
      folder: entry.isDirectory() || (entry.isSymbolicLink() && (await stat(join(inside(path), entry.name)).then((s) => s.isDirectory(), () => false))),
    })),
  );
});

handle("project:read", async (_event, path) => {
  const file = inside(path);
  const [bytes, info] = await Promise.all([readFile(file), stat(file)]);
  return { bytes, modified: info.mtimeMs };
});

handle("project:exists", (_event, path) =>
  stat(inside(path)).then(() => true, () => false),
);

handle("project:create", async (_event, path, bytes) => {
  const file = inside(path);
  await mkdir(dirname(file), { recursive: true });
  // "wx": fails if the file is there, so nothing is ever replaced.
  await writeFile(file, bytes, { flag: "wx" });
});

// ----- the window -------------------------------------------------------------

function lockDown() {
  const ses = session.defaultSession;
  // The page may use the camera and microphone, and nothing else.
  const allowed = (webContents, permission) => {
    const url = webContents?.getURL() ?? "";
    return permission === "media" && (url.startsWith(`${ORIGIN}/`) || (dev !== null && url.startsWith(dev)));
  };
  ses.setPermissionCheckHandler((webContents, permission) => allowed(webContents, permission));
  ses.setPermissionRequestHandler(async (webContents, permission, grant, details) => {
    if (!allowed(webContents, permission)) return grant(false);
    // macOS asks for the camera and microphone itself, once per app.
    if (process.platform === "darwin") {
      for (const kind of details.mediaTypes ?? []) {
        const type = kind === "video" ? "camera" : "microphone";
        if (!(await systemPreferences.askForMediaAccess(type))) return grant(false);
      }
    }
    grant(true);
  });
  // Nothing leaves the computer (MediaPipe's package would report usage to Google).
  ses.webRequest.onBeforeRequest({ urls: ["http://*/*", "https://*/*", "ws://*/*", "wss://*/*"] }, (details, done) => {
    const ok = dev !== null && new URL(details.url).origin === dev;
    if (!ok) console.log(`blocked: ${details.url}`);
    done({ cancel: !ok });
  });
}

function open() {
  const window = new BrowserWindow({
    width: 1440,
    height: 900,
    minWidth: 900,
    minHeight: 600,
    title: "Bruin Studio",
    backgroundColor: "#0e0b14",
    webPreferences: {
      preload: join(here, "preload.cjs"),
      contextIsolation: true,
      nodeIntegration: false,
      sandbox: true,
    },
  });
  // The page stays where it is: links open nothing.
  window.webContents.setWindowOpenHandler(() => ({ action: "deny" }));
  window.webContents.on("will-navigate", (event, url) => {
    if (!url.startsWith(`${ORIGIN}/`) && !(dev && url.startsWith(dev))) event.preventDefault();
  });
  void window.loadURL(dev ?? `${ORIGIN}/index.html`);
  return window;
}

app.whenReady().then(() => {
  protocol.handle("bruin", serve);
  lockDown();
  open();
  app.on("activate", () => BrowserWindow.getAllWindows().length === 0 && open());
});

app.on("window-all-closed", () => app.quit());
