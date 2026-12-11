# Bruin Studio

The engine's interface in the browser. It opens a game's folder from disk, shows
its scenes and models as the engine draws them, previews other files, and
records face performances from a webcam into the project. It does not edit or
save scenes yet: the only thing it writes is a new capture.

```sh
npm run dev:studio          # from the repository root: build, then serve
npm run test:studio         # build, then tests/studio.mjs in headless Chrome
```

Opening a folder needs Chrome or Edge (the File System Access API).

## Desktop app

The same page in an Electron window, with the project read from disk by the
app's main process instead of the browser's folder picker. Everything the page
does is unchanged; the desktop is where features a browser cannot do (running
builds, watching files, writing scenes) will go.

```sh
npm run dev:studio:app      # from the repository root: build the engine, then open the app
npm run test:studio-desktop # opens a window and checks the above
```

`electron/main.mjs` serves `dist/` as `bruin://studio/` (a secure origin, so the
camera and wasm work), answers the page's folder calls, and cancels every
request to another server. `electron/preload.cjs` exposes those calls as
`window.bruinDesktop` and nothing else: the page has no Node. The main process
reaches only the folder the user picked, refuses paths that leave it, and only
answers the studio's own page. `src/desktop-project.ts` is the `Project` that
uses them, and `src/opener.ts` picks it over the browser's when
`window.bruinDesktop` exists. Not packaged as an installable app yet.

## Screens

- **Editor:** hierarchy and project files on the left, the open file in the
  middle, console and assets below it, the inspector on the right. A scene or
  model is drawn in the 3D view; anything else gets a preview; with nothing
  open there is a welcome page or the project's front page.
- **Hands:** the camera drives a test hand, to judge how well a webcam follows
  fingers. It records nothing yet. The test hand is the mirror of the
  performer's.
- **Face capture:** camera and recordings, a model following the face, and a
  meter for each shape. Only models with morph targets are offered.

Keys over a scene or model: F frames the selection, H returns to the opening
view, G shows the grid, V shows a scene's fog, Space plays or pauses, Escape
deselects. Putting fog aside is only the studio's view: the file keeps it.

| File | Purpose |
| --- | --- |
| `index.html` | The whole page's markup and its security policy |
| `src/styles.css` | All styling. Colors and sizes are variables at the top |
| `src/main.ts` | The project, opening files, switching screens, controls, `window.studio` for tests |
| `src/viewport.ts` | The one 3D view: loading, orbit camera, grid, selection, picking, play and stop |
| `src/panels/` | `hierarchy`, `inspector`, `assets`, `documents` (previews), `console` |
| `src/ui/` | The tree used for entities and files, and the icons |
| `src/project.ts` | `Project`, the interface the studio uses for a game's folder (list, read, create). No browser APIs |
| `src/desktop-project.ts`, `src/opener.ts` | `Project` for the desktop app, and the choice between it and the browser's way of opening one |
| `electron/` | The desktop app: `main.mjs` (window, `bruin://` page server, folder calls, blocking requests), `preload.cjs` |
| `src/browser-project.ts` | `BrowserProject`: the folder through the File System Access API; picking and reopening the last one. |
| `src/sample.ts` | Copies the courtyard demo into the browser's storage as a sample project |
| `src/shapes.ts` | Whether a model has morph targets, from its description alone |
| `src/paths.ts`, `src/math.ts` | File paths, and rotations as degrees |
| `src/dom.ts` | Building elements |
| `src/capture/tracker.ts` | MediaPipe Face Landmarker |
| `src/capture/recording.ts` | The capture format, calibration, saving names |
| `src/capture/panel.ts` | Camera, calibrate, record, meters |
| `src/capture/microphone.ts` | The sound recorded with a take, when asked for |
| `src/capture/hands.ts`, `hand-tracker.ts` | The Hands screen, and MediaPipe Hand Landmarker. The engine turns its points into a pose (`engine.measureHand`) |
| `src/capture/test-hand.ts` | Loads the hand it drives: the WebXR generic hand (MIT), whose joints `hands.mjs` chains for `setup.mjs` |
| `src/capture/performer.ts` | Has a model perform, live or from a recording, with the engine |
| `setup.mjs` | Fills `public/`, which Git ignores: the sample project, and MediaPipe's wasm and face model (downloaded, checksummed) |

## Rules

- **Nothing leaves the computer.** The `Content-Security-Policy` in
  `index.html` blocks connections to other servers. MediaPipe's package sends
  usage metrics to Google, and this is what stops it: do not loosen it.
  `tests/studio.mjs` checks that no outside request is made.
- The microphone is asked for only when recording with Record sound on, and
  released when the take ends.
- Face frames are timed by when the camera took them, not when they were
  tracked, so that they line up with the sound.
- Writing to the project is asked for only when saving, and `Project.create`
  never replaces a file.
- Show text from a project with `textContent` (or `element`), never as HTML.
- A scene is parsed and built by the engine (`engine.loadScene`). The studio
  reads the JSON only to name and describe what the engine made: entity `n` of
  an instance is the `n`th of the file's entities, parents first.
- The viewport owns its entities for the grid and selection box. Keep them out
  of picking and out of the entity count.
- Loading is asynchronous and the user clicks on: check that a result is still
  wanted before showing it (`request` in `main.ts` and `viewport.ts`).
- A scene file open in the editor is reloaded when it changes on disk, keeping
  the view. Changes to the files it refers to are not watched.
- There is one 3D canvas. It moves to the Face capture screen and back.
- Panels take a `Project`, never `BrowserProject`: only `main.ts` and `sample.ts` build one.
- `project.ts`, `recording.ts`, `paths.ts`, `math.ts` and `shapes.ts` use no browser or engine APIs, so
  that `tests/studio.test.mjs` can run them in Node. An import between such files
  keeps its `.ts` extension.
- Engine behavior belongs in the engine, not here.

## Face captures

Saved to `assets/source/captures/face-<date>-<time>.json` in the opened project. The format,
and how a model follows it, are described in [../sdk/FACE.md](../sdk/FACE.md).
The studio writes it (`recording.ts`) and the engine reads and performs it
(`../crates/core/src/face.rs`): change the three together.

The studio performs with the engine (`playFace`, `poseFace`), so a model moves
as it will in a game. It differs in one setting: it mirrors by default, since
the performer is watching.
