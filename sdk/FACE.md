# Face performances

Record a face in Bruin Studio and play it on a character in a game. The studio
saves `assets/source/captures/face-<date>-<time>.json` in the project. Copy the
take you want to ship to where the game serves it, such as
`assets/game/captures/`.

```ts
const head = (await engine.loadModel("models/head.glb")).instantiate();
const line = await engine.loadFaceCapture("captures/hello.json");

const acting = head.playFace(line, { loop: false });
acting.onFinished(() => console.log("done"));
```

It advances with `engine.step`, which `engine.run` calls, so a paused game
pauses the face. It works alongside the body's animation.

## Sound

Turn on **Record sound** in the studio to record your voice with a take. It is
saved beside the capture, which names it: copy both files to the game, keeping
the sound file's name (the capture may be renamed). `loadFaceCapture` fetches and
decodes the sound, and `playFace` plays it in time with the face: it stops when
the game pauses, follows `speed` and `time`, and ends with the performance. A
negative speed is silent.

Browsers let a page make sound only after its user has clicked, tapped or typed
(a gamepad button does not count). Until then the face moves silently, and the
sound joins in where the face is.

| `loadFaceCapture` option | |
| --- | --- |
| `read(path)` | Gets the sound yourself, such as when loading from memory |
| `baseUrl` | Where it is, when loading from memory |
| `audio: false` | Load the face alone |

## What the model needs

Morph targets (Blender's shape keys) with ARKit blend shape names, such as
`jawOpen` and `eyeBlinkLeft`. Targets are matched by name on the entity and all
its descendants, so perform on the root of a model, or on a whole character.
Targets with other names are left alone, and so are shapes the model lacks.
`Left` is the character's own left.

A target named `<shape>_half` is a corrective: it is worn at `4w(1-w)` of its
shape's weight `w`, most when the shape is halfway. A blink often needs one to
curve the lid round the eyeball. Blinks are also strengthened, since trackers
rarely report a full one.

## Options

| `playFace` option | Default | |
| --- | --- | --- |
| `loop` | true | Start again at the end |
| `speed` | 1 | Below 0 plays backward |
| `fade` | 0.15 | Seconds to ease in from the face as it is, and back out at the end |
| `gain` | 1 | Strengthens every shape |
| `sound` | true | Play the capture's sound, if it has one |
| `volume` | 1 | How loud, from 0 to 1 |
| `mirror` | false | Swap sides, as in a mirror. The studio previews this way |
| `turn` | none | A part that turns as the performer's head did |
| `pivot` | | The point `turn` turns about, in its own space |

The result is a `FacePerformance`, also found as `entity.face`:

| Member | |
| --- | --- |
| `playing` | False once over, stopped or replaced |
| `time`, `duration` | Seconds; setting `time` seeks |
| `speed`, `loop`, `paused`, `gain`, `mirror`, `volume` | Change them as it plays |
| `soundPosition` | Seconds into the sound, or `null` while silent |
| `setTurn(part, pivot?)` | Choose what turns, or `null` |
| `stop({ fade })` | Eases the face back to how it was. Also `entity.stopFace()` |
| `onFinished(handler)` | At the end, if `loop` is false |

An entity gives one performance at a time. Playing another eases from the face
as it is, so lines can follow each other from `onFinished`. While it plays it
sets its targets every step, over anything `setMorph` did to them.

A capture can be shared by any number of characters. `line.destroy()` frees it
once nothing will play it again; performances under way carry on.

## Head turns

Pass `turn` to move the head as the performer did:

```ts
// A character: turn its neck bone, on top of whatever animates it.
character.playFace(line, { turn: character.find("Neck")! });

// A head on its own: turn all of it, about where its neck would be.
head.playFace(line, { turn: head });
```

The turn is measured from the relaxed head and applied about the axes of the
part's model, which faces +Z as glTF models do. It is added after animation and
before IK, and undone before the next step, so it does not build up.

## Live faces

A game that tracks a face itself can wear each frame of it:

```ts
head.poseFace({ shapes, weights, neutral, head: matrix, neutralHead }, { turn: head });
```

The face holds until the next call, or until `stopFace`.
The engine does no tracking: Bruin Studio uses MediaPipe's Face Landmarker.

## Capture files

```ts
{
  format: "bruin-face-capture", version: 1,
  createdAt: string, source: string,
  shapes: string[],              // ARKit names; "Left" is the performer's left
  neutral: number[] | null,      // the relaxed face, which strengths count from
  neutralHead: number[] | null,
  frames: { t: number, weights: number[], head: number[] | null }[],
  // Optional: a sound file beside this one, and when it starts, in seconds from
  // the capture's start.
  audio?: { file: string, offset: number },
}
```

`weights` are as tracked, 0 to 1, in the order of `shapes`, and `t` counts
seconds, never backward. `head` is a 4 by 4 transformation matrix, column by
column, in the camera's space (x to the image's right, y up, z toward the
camera). Record with **Calibrate** first: an uncalibrated face keeps whatever
the tracker read in the performer's relaxed one.

There is no tongue shape, and cheek puff and nose sneer are reported to stay
near 0.
