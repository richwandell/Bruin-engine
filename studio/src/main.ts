// Bruin Studio: open a game's folder, look through its scenes, models and files,
// and record face performances into it.

import type { Entity } from "bruin-engine";
import { HandPanel } from "./capture/hands.js";
import { CapturePanel } from "./capture/panel.js";
import { byId, count, element, message, size } from "./dom.js";
import { CAPTURES } from "./capture/recording.ts";
import { clearAssets, showAssets } from "./panels/assets.js";
import { clearLog, log } from "./panels/console.js";
import { clearDocument, showDocument } from "./panels/documents.js";
import { Hierarchy } from "./panels/hierarchy.js";
import { Inspector, type Recording } from "./panels/inspector.js";
import { baseName, beside, isModel, isScene } from "./paths.ts";
import { BrowserProject } from "./browser-project.js";
import { opener } from "./opener.js";
import { quiet, type Entry, type Project } from "./project.js";
import { sampleProject } from "./sample.js";
import { hasShapes } from "./shapes.ts";
import { Tree, type TreeNode } from "./ui/tree.js";
import { fileIcon, icon, type IconName } from "./ui/icons.js";
import { Viewport } from "./viewport.js";

type Stage = "home" | "viewport" | "preview";
type Workspace = "editor" | "capture" | "hands";
const WORKSPACES: readonly Workspace[] = ["editor", "capture", "hands"];

/** The file open in the editor. */
interface Open {
  path: string;
  stage: Stage;
  /** To notice when it changes on disk. */
  modified: number;
}

/** Folders not searched for scenes and models. */
const SKIPPED = new Set(["node_modules", ".git", "target", "dist"]);

const viewport = new Viewport(byId<HTMLCanvasElement>("viewport"));
const inspector = new Inspector(viewport);
const hierarchy = new Hierarchy(viewport, (entity) => select(entity, false));
const files = new Tree(byId("tree"));
let project: Project | null = null;
let open: Open | null = null;
let workspace: Workspace = "editor";
/** Counts up as files are asked for, so that only the newest is shown. */
let request = 0;
/** The file whose view the editor's camera is on, kept when it is loaded again. */
let viewed: string | null = null;

const capture = new CapturePanel({
  project: () => project,
  modelShapes: () => viewport.performer.shapes,
  starting: () => viewport.performer.stop(),
  saved: () => void attempt(listTakes),
  perform: (face, neutral) => {
    // A take being played has the model until it is stopped.
    if (viewport.performer.playing) return;
    viewport.performer.perform({
      shapes: face.names,
      weights: face.weights,
      neutral: neutral?.weights,
      head: face.head,
      neutralHead: neutral?.head,
    });
  },
});

/** The test hand on screen mirrors the performer's, so it is the other one. */
const mirrored = () => (hands.side === "right" ? "left" : "right");

const hands: HandPanel = new HandPanel({
  measure: (seen, side, neutral) =>
    viewport.engine?.measureHand(seen.world, side, { neutral }) ?? null,
  perform: (pose) => {
    const content = viewport.content;
    if (content?.kind === "hand") content.hand.pose(pose, { fade: 0 });
  },
  sideChanged: () => void attempt(() => viewport.showHand(mirrored())),
});

/** Runs what a click asked for, logging what went wrong. Cancelling is fine. */
async function attempt(run: () => Promise<unknown>): Promise<void> {
  try {
    await run();
  } catch (error) {
    if (!(error instanceof DOMException && error.name === "AbortError")) {
      log("error", message(error));
    }
  }
}

// ----- the project ------------------------------------------------------------

async function fileNodes(of: Project, path: string): Promise<TreeNode[]> {
  const entries = await of.list(path);
  const filter = byId<HTMLInputElement>("filter").value.trim().toLowerCase();
  return entries
    .filter((e) => e.folder || !filter || e.name.toLowerCase().includes(filter))
    .map((entry) => fileNode(of, entry));
}

function fileNode(of: Project, entry: Entry): TreeNode {
  return {
    key: entry.path,
    label: entry.name,
    icon: fileIcon(entry.name, entry.folder),
    className: [entry.folder ? "folder" : "file", quiet(entry) ? "quiet" : ""].join(" ").trim(),
    ...(entry.folder
      ? { children: () => fileNodes(of, entry.path) }
      : { choose: () => void attempt(() => openFile(entry.path)) }),
  };
}

/** Files anywhere in the project that `wanted` accepts, nearest first. */
async function search(of: Project, wanted: (path: string) => boolean): Promise<string[]> {
  const found: string[] = [];
  let folders = [""];
  for (let depth = 0; depth < 6 && folders.length && found.length < 200; depth++) {
    const next: string[] = [];
    for (const folder of folders.slice(0, 400)) {
      for (const entry of await of.list(folder)) {
        if (entry.folder) {
          if (!SKIPPED.has(entry.name)) next.push(entry.path);
        } else if (wanted(entry.path)) {
          found.push(entry.path);
        }
      }
    }
    folders = next;
  }
  return found;
}

async function showProject(opened: Project): Promise<void> {
  request++;
  capture.stopCamera();
  hands.stopCamera();
  closeFile();
  project = opened;
  viewed = null;
  files.clear();
  byId("project").textContent = opened.name;
  byId("tree-empty").hidden = true;
  await files.show(await fileNodes(opened, ""));
  log("good", `Opened ${opened.name}`);
  await showHome();
  if (workspace === "capture") await enterCapture();
}

/** The project's front page: its scenes, models and recordings. */
async function showHome(): Promise<void> {
  const shown = project;
  byId("welcome").hidden = shown !== null;
  byId("overview").hidden = shown === null;
  setStage("home");
  byId("file-name").textContent = shown ? shown.name : "Welcome";
  byId("doc-icon").replaceChildren(icon("home"));
  if (!shown) return;
  const recorded = (p: string) => p.startsWith(`${CAPTURES}/`) && p.endsWith(".json");
  const found = await search(shown, (p) => isScene(p) || isModel(p) || recorded(p));
  // What a script made, such as trial runs, comes after what the game keeps.
  found.sort((a, b) => Number(a.startsWith("build/")) - Number(b.startsWith("build/")));
  if (project !== shown) return;
  const group = (title: string, list: string[], kind: IconName, empty: string) => [
    element("h3", {}, title, element("small", {}, list.length ? String(list.length) : "")),
    list.length
      ? element(
          "div",
          { className: "cards" },
          ...list.slice(0, 24).map((path) => {
            const folder = path.split("/").slice(0, -1).join("/");
            return element(
              "button",
              { className: "card", title: path, onclick: () => void attempt(() => openFile(path)) },
              element("span", { className: `picture ${kind}` }, icon(kind)),
              element("strong", {}, baseName(path).replace(/\.scene\.json$|\.json$/, "")),
              element("small", {}, folder || "project root"),
            );
          }),
        )
      : element("p", { className: "empty" }, empty),
  ];
  byId("overview").replaceChildren(
    element("h2", {}, shown.name),
    ...group("Scenes", found.filter(isScene), "scene", "No *.scene.json files yet."),
    ...group("Models", found.filter(isModel), "cube", "No .glb or .gltf files."),
    ...group("Face recordings", found.filter(recorded), "face",
      "None yet: record one under Face capture."),
  );
}

// ----- files ------------------------------------------------------------------

function setStage(stage: Stage): void {
  // Nothing is being drawn, so there are no figures to show.
  if (stage !== "viewport") byId("stats").replaceChildren();
  byId("viewport-host").hidden = stage !== "viewport";
  byId("preview").hidden = stage !== "preview";
  byId("home").hidden = stage !== "home";
  byId("reload").hidden = stage !== "viewport";
}

function closeFile(): void {
  open = null;
  byId("scene-error").hidden = true;
  viewport.clear();
  clearDocument();
  clearAssets();
  inspector.clear();
  void hierarchy.refresh("");
  playButtons();
}

/** Reads a file the open scene or model refers to. */
const reader = (of: Project, from: string) => (path: string) => of.file(beside(from, path));

async function recordings(of: Project): Promise<Recording[]> {
  const entries = await of.list(CAPTURES).catch(() => []);
  return entries
    .filter((entry) => !entry.folder && entry.name.endsWith(".json"))
    .map((entry) => {
      const stem = entry.name.slice(0, -".json".length);
      return {
        name: entry.name,
        load: () => of.file(entry.path),
        read: reader(of, entry.path),
        sound: entries.some((e) => e.name === `${stem}.m4a` || e.name === `${stem}.webm`),
      };
    });
}

async function openFile(path: string, keepView = false): Promise<void> {
  const of = project;
  if (!of) return;
  const asked = ++request;
  const current = () => asked === request && project === of;
  const file = await of.file(path);
  if (!current()) return;
  files.select(path);
  byId("file-name").textContent = path;
  byId("doc-icon").replaceChildren(icon(fileIcon(path, false)));
  byId("scene-error").hidden = true;
  if (!isScene(path) && !isModel(path)) {
    closeFile();
    open = { path, stage: "preview", modified: file.lastModified };
    setStage("preview");
    inspector.file(baseName(path), [
      ["path", path],
      ["size", size(file.size)],
      ["changed", new Date(file.lastModified).toLocaleString("en-GB")],
    ]);
    byId("status-text").textContent = path;
    byId("status-text").className = "";
    await showDocument(file, path, current);
    return;
  }
  clearDocument();
  setStage("viewport");
  open = { path, stage: "viewport", modified: file.lastModified };
  byId("loading").hidden = false;
  const started = performance.now();
  try {
    const bytes = new Uint8Array(await file.arrayBuffer());
    if (!current()) return;
    if (isScene(path)) {
      await viewport.showScene(bytes, reader(of, path), keepView && viewed === path);
    } else {
      await viewport.showModel(bytes, reader(of, path));
    }
    if (!current()) return;
    viewed = path;
    const content = viewport.opened!;
    inspector.offer(await recordings(of));
    await hierarchy.refresh(baseName(path));
    if (content.kind === "scene") {
      inspector.scene();
      await showAssets(of, path, content.document, (other) => void attempt(() => openFile(other)));
      const n = content.instance.entities.length;
      const took = Math.round(performance.now() - started);
      log("good", `${keepView ? "Reloaded" : "Loaded"} ${path}: ${n} entities in ${took} ms`);
      for (const warning of content.asset.warnings) log("warning", `Not shown: ${warning}`);
    } else {
      clearAssets();
      // Described, but without a box around the only thing there.
      inspector.entity(content.root, undefined, baseName(path));
      await hierarchy.reveal(content.root);
      log("good", `Loaded ${path}`);
      for (const warning of content.model.warnings) log("warning", `Not shown: ${warning}`);
    }
    playButtons();
  } catch (error) {
    if (!current()) return;
    // The file stays open, so that fixing it reloads it.
    viewport.clear();
    clearAssets();
    inspector.clear("The file could not be loaded.");
    await hierarchy.refresh("");
    playButtons();
    byId("scene-error").hidden = false;
    byId("scene-error-text").textContent = message(error);
    byId("stats").replaceChildren();
    log("error", `${path}: ${message(error)}`);
  } finally {
    if (current()) byId("loading").hidden = true;
  }
}

/** Loads the open scene again when its file has changed, keeping the view. */
async function watch(): Promise<void> {
  const now = open;
  if (!project || !now || workspace !== "editor" || !isScene(now.path)) return;
  const file = await project.file(now.path).catch(() => null);
  if (file && open === now && file.lastModified !== now.modified) {
    now.modified = file.lastModified;
    await openFile(now.path, true);
  }
}
setInterval(() => void attempt(watch), 1000);

// ----- the viewport -----------------------------------------------------------

/** Selects an entity, or the scene itself. */
function select(entity: Entity | null, reveal: boolean): void {
  viewport.select(entity);
  const content = viewport.opened;
  const file = content?.kind === "model" && entity === content.root && open;
  if (entity) {
    inspector.entity(entity, hierarchy.entry(entity), file ? baseName(file.path) : undefined);
  }
  else if (viewport.opened?.kind === "scene") inspector.scene();
  else inspector.clear();
  if (reveal) void hierarchy.reveal(entity);
}

viewport.onPick = (picked) => {
  // A click on part of a model chooses the scene's own entity that holds it.
  let entity = picked;
  if (viewport.opened?.kind === "scene") {
    while (entity && !hierarchy.entry(entity)) entity = entity.parent;
  }
  select(entity, true);
};

viewport.onStats = ({ fps, entities, draws, triangles }) => {
  byId("stats").replaceChildren(
    ...[
      [`${fps} fps`, "Frames a second"],
      [`${count(entities)} entities`, "Entities"],
      [`${count(draws)} draws`, "Draw calls"],
      [`${count(triangles)} triangles`, "Triangles drawn"],
    ].map(([text, title]) => element("span", { title: title! }, text!)),
  );
  if (viewport.playing) inspector.update();
};

function playButtons(): void {
  const scene = viewport.opened?.kind === "scene";
  const button = byId<HTMLButtonElement>("play");
  button.replaceChildren(icon(viewport.playing ? "pause" : "play"));
  button.title = viewport.playing ? "Pause (Space)" : "Play (Space)";
  button.setAttribute("aria-pressed", String(viewport.playing));
  button.disabled = !viewport.opened;
  byId<HTMLButtonElement>("stop").disabled = !scene;
  byId("grid").setAttribute("aria-pressed", String(viewport.gridVisible));
  byId("fog").hidden = !viewport.hasFog;
  byId("fog").setAttribute("aria-pressed", String(viewport.fogVisible));
  byId("viewport-host").classList.toggle("playing", scene && viewport.playing);
}

function togglePlay(): void {
  if (viewport.playing) viewport.playing = false;
  else viewport.play();
  playButtons();
}

async function stop(): Promise<void> {
  viewport.stop();
  playButtons();
  if (open) await hierarchy.refresh(baseName(open.path));
  select(null, false);
}

// ----- face capture -----------------------------------------------------------

/** The model that follows the camera, chosen on the Face capture screen. */
let faceModel: string | null = null;

async function listTakes(): Promise<void> {
  const list = byId("takes");
  const found = project ? await recordings(project) : [];
  inspector.offer(found);
  list.replaceChildren(
    ...found.reverse().map((take) => {
      const button = element("button", { className: "take", title: take.name });
      const mark = () => {
        const playing = list.dataset.playing === take.name && viewport.performer.playing;
        button.replaceChildren(icon(playing ? "stop" : "play"),
          element("span", {}, take.name.replace(/\.json$/, "")),
          ...(take.sound ? [icon("audio", "sounded")] : []));
        button.classList.toggle("playing", Boolean(playing));
      };
      mark();
      button.onclick = () =>
        void attempt(async () => {
          const performer = viewport.performer;
          if (list.dataset.playing === take.name && performer.playing) {
            performer.stop();
          } else if (performer.target) {
            await performer.play(await viewport.ready(), await take.load(), take.read);
            list.dataset.playing = take.name;
          } else {
            log("warning", "Choose a face model to see the recording performed.");
          }
          for (const other of list.querySelectorAll(".take")) other.classList.remove("playing");
          await listTakes();
        });
      return element("li", {}, button);
    }),
  );
  byId("takes-empty").hidden = found.length > 0;
}

async function showFace(path: string): Promise<void> {
  const of = project!;
  const file = await of.file(path);
  viewed = null;
  await viewport.showModel(new Uint8Array(await file.arrayBuffer()), reader(of, path));
  if (workspace !== "capture") return;
  viewport.gridVisible = false;
  viewport.faceOn();
  const shapes = viewport.performer.shapes.length;
  byId("face-hint").textContent = shapes
    ? ""
    : "This model has no shapes, so it cannot follow a face.";
  byId("face-hint").hidden = shapes > 0;
}

/** The project's models that can follow a face: those with shapes. */
async function faceModels(of: Project): Promise<string[]> {
  const found: string[] = [];
  for (const path of await search(of, isModel)) {
    if (await hasShapes(await of.file(path))) found.push(path);
  }
  return found;
}

async function enterCapture(): Promise<void> {
  const choose = byId<HTMLSelectElement>("face-model");
  const models = project ? await faceModels(project) : [];
  if (workspace !== "capture") return;
  choose.replaceChildren(...models.map((path) => element("option", { value: path }, path)));
  choose.disabled = models.length === 0;
  const rig = models.filter((p) => /rig/i.test(baseName(p))).sort().at(-1);
  const wanted = [faceModel, open?.path].find((p) => p && models.includes(p)) ?? rig ?? models[0];
  if (wanted) {
    choose.value = wanted;
    faceModel = wanted;
    await showFace(wanted);
  } else {
    viewport.clear();
    byId("face-hint").hidden = false;
    byId("face-hint").textContent = "Open a project with a model that has face shapes (morph targets) to see it follow you.";
  }
  await listTakes();
}

async function setWorkspace(next: Workspace): Promise<void> {
  if (next === workspace) return;
  workspace = next;
  request++;
  for (const name of WORKSPACES) {
    byId(name).hidden = name !== next;
    byId(`tab-${name}`).setAttribute("aria-selected", String(name === next));
  }
  // There is one 3D view, which moves to whichever screen is showing.
  const canvas = byId("viewport");
  byId("scene-error").hidden = true;
  // A camera is never left on out of sight.
  if (next !== "capture") capture.stopCamera();
  if (next !== "hands") hands.stopCamera();
  if (next === "capture") {
    byId("live").prepend(canvas);
    viewport.clear();
    await enterCapture();
  } else if (next === "hands") {
    byId("hand-live").prepend(canvas);
    await viewport.showHand(mirrored());
  } else {
    byId("viewport-host").prepend(canvas);
    viewport.clear();
    if (open) await openFile(open.path);
    else await showHome();
  }
}

// ----- controls ---------------------------------------------------------------

function wire(): void {
  byId("logo").setAttribute("src", new URL("../../assets/bruin.svg", import.meta.url).href);
  byId("hero-logo").setAttribute("src", new URL("../../assets/bruin.svg", import.meta.url).href);
  for (const holder of document.querySelectorAll<HTMLElement>("[data-icon]")) {
    holder.prepend(icon(holder.dataset.icon as IconName));
  }
  const picking = () => void attempt(async () => showProject(await opener.pick()));
  byId("open").onclick = picking;
  byId("welcome-open").onclick = picking;
  byId("project-button").onclick = () =>
    project && workspace === "editor"
      ? void attempt(async () => {
          closeFile();
          files.select(null);
          await showHome();
        })
      : picking();
  byId("sample").onclick = () => void attempt(async () => showProject(await sampleProject()));
  byId("tab-editor").onclick = () => void attempt(() => setWorkspace("editor"));
  byId("tab-capture").onclick = () => void attempt(() => setWorkspace("capture"));
  byId("tab-hands").onclick = () => void attempt(() => setWorkspace("hands"));

  byId("play").onclick = togglePlay;
  byId("stop").onclick = () => void attempt(stop);
  byId("frame").onclick = () => viewport.frame();
  byId("view-home").onclick = () => viewport.home();
  byId("grid").onclick = () => {
    viewport.gridVisible = !viewport.gridVisible;
    playButtons();
  };
  byId("fog").onclick = () => {
    viewport.fogVisible = !viewport.fogVisible;
    playButtons();
  };
  byId("reload").onclick = () => open && void attempt(() => openFile(open!.path, true));
  byId("clear-console").onclick = clearLog;
  for (const name of ["console", "assets"]) {
    byId(`show-${name}`).onclick = () => {
      for (const other of ["console", "assets"]) {
        byId(`${other}-view`).hidden = other !== name;
        byId(`show-${other}`).setAttribute("aria-selected", String(other === name));
      }
    };
  }
  let typing = 0;
  byId<HTMLInputElement>("filter").oninput = () => {
    clearTimeout(typing);
    typing = window.setTimeout(() => {
      const shown = project;
      if (shown) void attempt(async () => files.show(await fileNodes(shown, "")));
    }, 150);
  };

  const performer = viewport.performer;
  const mirror = byId<HTMLInputElement>("mirror-model");
  mirror.onchange = () => (performer.mirror = mirror.checked);
  const turns = byId<HTMLInputElement>("turns");
  turns.onchange = () => (performer.turns = turns.checked);
  const gain = byId<HTMLInputElement>("gain");
  gain.oninput = () => {
    performer.gain = Number(gain.value);
    byId("gain-value").textContent = Number(gain.value).toFixed(1);
  };
  const choose = byId<HTMLSelectElement>("face-model");
  choose.onchange = () => {
    faceModel = choose.value;
    void attempt(() => showFace(choose.value));
  };

  window.addEventListener("keydown", (event) => {
    const typingIn = event.target instanceof HTMLElement &&
      event.target.closest("input, select, textarea, button, .row");
    if (workspace !== "editor" || open?.stage !== "viewport" || typingIn) return;
    if (event.metaKey || event.ctrlKey || event.altKey) return;
    if (event.code === "KeyF") viewport.frame();
    else if (event.code === "KeyG") byId("grid").click();
    else if (event.code === "KeyH") viewport.home();
    else if (event.code === "KeyV") byId("fog").click();
    else if (event.code === "Escape") select(null, true);
    else if (event.code === "Space") togglePlay();
    else return;
    event.preventDefault();
  });
  splitters();
}

/** Panels whose size is dragged, kept between visits. */
function splitters(): void {
  const style = document.documentElement.style;
  const limits = {
    left: [200, 480],
    right: [240, 520],
    bottom: [60, 480],
    hierarchy: [80, 700],
  } as const;
  for (const handle of document.querySelectorAll<HTMLElement>("[data-resize]")) {
    const name = handle.dataset.resize as keyof typeof limits;
    const [least, most] = limits[name];
    const saved = Number(localStorage.getItem(`bruin-studio.${name}`));
    if (saved) style.setProperty(`--${name}`, `${saved}px`);
    handle.onpointerdown = (event) => {
      handle.setPointerCapture(event.pointerId);
      const sized = byId(handle.dataset.sizes!);
      const box = sized.getBoundingClientRect();
      const horizontal = name === "left" || name === "right";
      const start = horizontal ? event.clientX : event.clientY;
      const from = horizontal ? box.width : box.height;
      const direction = name === "right" || name === "bottom" ? -1 : 1;
      handle.onpointermove = (move) => {
        const moved = (horizontal ? move.clientX : move.clientY) - start;
        const next = Math.min(Math.max(from + moved * direction, least), most);
        style.setProperty(`--${name}`, `${next}px`);
        localStorage.setItem(`bruin-studio.${name}`, String(Math.round(next)));
      };
      handle.onpointerup = () => (handle.onpointermove = null);
    };
  }
}

wire();
inspector.clear();
clearAssets();
playButtons();
void showHome();

if (!opener.available) {
  for (const id of ["open", "welcome-open"]) byId<HTMLButtonElement>(id).disabled = true;
  log("warning", "This browser cannot open folders: use Chrome or Edge. The sample and face " +
    "capture still work.");
} else {
  log("info", "Ready");
  void opener.last().then((folder) => {
    if (!folder || project) return;
    const button = byId<HTMLButtonElement>("reopen");
    button.replaceChildren(icon("refresh"), `Reopen ${folder.name}`);
    button.hidden = false;
    button.onclick = () => void attempt(async () => showProject(await folder.open()));
  });
}

declare global {
  interface Window {
    /** For the browser tests. */
    studio: {
      open(root: FileSystemDirectoryHandle): Promise<void>;
      viewport: Viewport;
      capture: CapturePanel;
      hands: HandPanel;
    };
  }
}

window.studio = { open: (root) => showProject(new BrowserProject(root)), viewport, capture, hands };
