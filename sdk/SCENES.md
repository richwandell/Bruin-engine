# Scene files

A scene file (`*.scene.json`) is a level as data: the environment and camera,
the textures, materials, meshes and models used, and a tree of entities that
draw them, with lights and physics. Load one with `engine.loadScene`, and look
at it in Bruin Studio.

```ts
const level = await engine.loadScene("scenes/yard.scene.json");
const world = level.instantiate(); // also applies the camera and environment

world.find("Crate")!.applyImpulse([0, 5, 0]);

// Start the level again, leaving the camera where it is.
world.destroy();
const again = level.instantiate({ settings: false });

level.destroy(); // frees its meshes, materials, textures and models
```

## Saving

A level built in code can be written out as a scene file, to look at in Bruin
Studio:

```ts
const { scene, files, warnings } = await engine.exportScene({
  name: "Downtown",
  roots: [town], // default every entity
  textureFolder: "downtown",
});
```

`scene` is the file's text, and `files` maps each picture's path, relative to the
scene file, to a PNG `Blob`. Saving them is up to the caller: run the game's
building code in a headless browser to write them to disk.

| Option | Default | |
| --- | --- | --- |
| `name` | none | The scene's name |
| `roots` | every entity | What to save, each with its descendants |
| `textureFolder` | `"textures"` | Where the pictures go, beside the scene file |
| `camera` | true | Save the camera as it is |

Saved are entities with their names, transforms, meshes, materials, textures and
point lights, the environment, camera and post-processing. Meshes are written as
`data`, since a mesh does not remember how it was made, and assets are named
after the first entity using them, so name your entities and hang them under
named groups.

Not saved: physics and characters (listed in `warnings`), particles, navigation,
and anything the code does each frame. Skinned or morphing meshes and terrain
materials are refused, so leave them out of `roots`. A still model is saved as
its meshes. Transparent pixels may lose color precision in the PNGs.

## Loading

`loadScene` takes a URL, a `File` or `Blob`, or the file's bytes.

| Option | Use |
| --- | --- |
| `baseUrl` | Where referenced files are, when loading from memory |
| `read(path)` | Gets referenced files yourself, instead of fetching. Returns a `Blob` or bytes. Paths are relative to the scene file |

The result is a `SceneAsset`:

| Member | |
| --- | --- |
| `instantiate({ parent, settings })` | Places a copy. `settings` (default true) applies the file's environment, camera and post-processing. A scene with bodies cannot have a `parent` |
| `models`, `warnings` | The models it loaded, and what was skipped in them |
| `destroy()` | Frees what it loaded |

and each copy a `SceneInstance`:

| Member | |
| --- | --- |
| `entities` | One for each entity in the file, in the file's order, parents first |
| `roots` | Those with no parent in the file |
| `find(name)` | The first with that name, then searching inside models |
| `destroy()` | Removes the copy |

The entities are ordinary ones: move them, add to them, give them behavior.
Keep game rules in code, and find what they act on by name.

## An example

```json
{
  "format": "bruin-scene",
  "version": 1,
  "name": "Yard",
  "environment": {
    "background": "#1d2338",
    "sky": { "top": "#2b3f78", "horizon": "#f2a874", "clouds": 0.4 },
    "sun": { "direction": [-0.6, -0.5, -0.4], "color": "#ffd2a1", "intensity": 1.8, "shadowExtent": 20 },
    "ambient": { "sky": "#8d9fe0", "ground": "#5a4436", "intensity": 0.55 },
    "fog": { "near": 30, "far": 90 },
    "wind": { "direction": [1, 0.4], "strength": 0.6 }
  },
  "postProcessing": { "bloom": { "strength": 0.5, "threshold": 1.1 }, "vignette": 0.2 },
  "camera": { "position": [8, 5, 10], "target": [0, 1, 0], "fov": 50 },
  "textures": {
    "paving": { "src": "../textures/paving.png" },
    "paving-normal": { "src": "../textures/paving-normal.png" }
  },
  "materials": {
    "paving": { "texture": "paving", "normalTexture": "paving-normal", "textureRepeat": [8, 8], "roughness": 0.9 },
    "wood": { "color": "#a8723c", "roughness": 0.8 },
    "lamplight": { "color": "#ffe1b5", "emissive": "#ffab4a", "emissiveIntensity": 3 }
  },
  "meshes": {
    "ground": { "type": "plane", "width": 24, "depth": 24 },
    "crate": { "type": "box", "width": 1, "height": 1, "depth": 1 },
    "bulb": { "type": "sphere", "radius": 0.2 }
  },
  "models": { "robot": "../models/robot.glb" },
  "entities": [
    { "name": "Ground", "mesh": "ground", "material": "paving", "collider": "ground" },
    {
      "name": "Crate",
      "position": [2, 2, 0],
      "degrees": [0, 30, 0],
      "mesh": "crate",
      "material": "wood",
      "body": { "shape": { "type": "box", "size": [1, 1, 1] }, "mass": 2 }
    },
    {
      "name": "Lamp",
      "position": [-3, 0, -2],
      "children": [
        {
          "name": "Bulb",
          "position": [0, 3, 0],
          "mesh": "bulb",
          "material": "lamplight",
          "castShadow": false,
          "light": { "color": "#ffb765", "intensity": 10, "range": 9 }
        }
      ]
    },
    { "name": "Robot", "position": [0, 0, 2], "model": "robot", "animation": { "clip": "Idle" } }
  ]
}
```

## Format

Everything but `format` and `version` is optional. A field the engine does not
know is an error, so a misspelling is caught rather than ignored.

Conventions are the engine's: right handed, +Y up, -Z forward. Colors are
`"#rrggbb"`, `"#rgb"` or `[r, g, b]` from 0 to 1. **Angles in a file are in
degrees** (the API uses radians).

| Top level | |
| --- | --- |
| `format` | `"bruin-scene"` |
| `version` | `1` |
| `name` | Shown by tools |
| `environment` | See below |
| `postProcessing` | `bloom: { strength, threshold }`, `saturation`, `contrast`, `vignette` |
| `camera` | See below |
| `textures`, `materials`, `meshes`, `models` | Assets, each by a name of your choosing |
| `entities` | A list of entities |

### Environment

| Section | Fields |
| --- | --- |
| `background` | A color |
| `sky` | `top`, `horizon`, `clouds` (0 to 1) |
| `sun` | `direction` (the way the light travels), `color`, `intensity`, `shadows`, `shadowExtent` |
| `ambient` | `sky`, `ground`, `intensity` |
| `fog` | `near`, `far` (both required), `color` (default: the sky's horizon, or the background) |
| `wind` | `direction` as `[x, z]`, `strength` |

An `environment` section replaces the whole environment: what it leaves out takes
the engine's default, not the current value.

### Camera

`position`, with one of `target`, `degrees` or `rotation` (a quaternion); `fov`
(vertical, degrees, default 60), `near`, `far`; or `orthographic: { height }`
instead of `fov`. What is left out stays as it was.

### Assets

**Textures:** `src`, `filter` (`"linear"` or `"nearest"`), `wrap` (`"repeat"`,
`"clamp"`, `"mirror"`, or two of them for u and v), `colorSpace` (`"srgb"` or
`"linear"`). The color space follows from how materials use the texture, so it is
rarely needed: normal, roughness and occlusion maps are linear.

**Materials:** `color`, `opacity`, `transparent`, `emissive`,
`emissiveIntensity`, `metallic`, `roughness`, `unlit`, `doubleSided`,
`texture`, `textureRepeat`, `metallicRoughnessTexture`, `normalTexture`,
`normalScale`, `occlusionTexture`, `occlusionStrength`, `emissiveTexture`,
`alphaCutoff`, `fadeDistance`, `sway`, and `water` as
`{ shallow, deep, waveHeight, foam }`. They mean what they do in
`engine.createMaterial`; textures are given by name.

**Meshes:** a `type` and its measures.

| `type` | Fields and defaults |
| --- | --- |
| `box` | `width`, `height`, `depth` (1) |
| `plane` | `width`, `depth` (10) |
| `sphere` | `radius` (0.5), `segments` (32), `rings` (16) |
| `cylinder` | `radiusTop`, `radiusBottom` (0.5; 0 makes a cone), `height` (1), `segments` (32) |
| `torus` | `radius` (0.5), `tube` (0.15), `segments` (48), `tubeSegments` (16) |
| `prism` | `points` as `[[x, z], ...]`, `height` (1), `closed`, `caps` |
| `data` | `positions`, and optionally `normals`, `uvs`, `colors` (RGBA), `colorSpace` (`"srgb"` or `"linear"`), `indices`, as flat lists, like `createMesh` |

**Models:** a name for each `.glb` or `.gltf` file.

Files are referred to by paths relative to the scene file, or by `data:` URIs.
Other hosts and schemes are refused.

### Entities

| Field | |
| --- | --- |
| `name` | For `find` |
| `position` | `[x, y, z]`, relative to the parent |
| `degrees` | `[x, y, z]`: pitch, yaw and roll, applied as `setEuler` does |
| `rotation` | A quaternion `[x, y, z, w]`, instead of `degrees` |
| `scale` | A number, or `[x, y, z]` |
| `visible`, `castShadow` | Default true |
| `mesh`, `material` | Names of a mesh and a material to draw it with |
| `model` | Name of a model, instead of a mesh |
| `animation` | With a model: `{ clip, speed, loop }` |
| `morphs` | With a model: `{ "<shape name>": weight }` |
| `light` | A point light: `color`, `intensity` (8), `range` (10) |
| `body` | Physics, only on top level entities. See below |
| `collider` | Name of a mesh to make solid as it is, for level geometry |
| `children` | Entities under this one |

**Bodies:** `type` (`"dynamic"` by default, `"static"` or `"kinematic"`),
`shape`, `mass`, `restitution`, `friction`, `gravityScale`, `sensor`,
`lockRotation`, `ccd`, `linearDamping`, `angularDamping`. A shape is one of:

```json
{ "type": "sphere", "radius": 0.5 }
{ "type": "box", "size": [1, 1, 1] }
{ "type": "capsule", "radius": 0.3, "height": 1.6 }
{ "type": "cylinder", "radius": 0.5, "height": 1 }
{ "type": "convexHull", "mesh": "rock" }
{ "type": "mesh", "mesh": "ramp" }
```

A `mesh` shape cannot be dynamic.

## Errors

A file with a mistake is refused whole, with the place and what is wrong:

```
invalid scene file: entities[3].mesh: there is no mesh "crat". There are: "bulb", "crate", "ground"
```

Animation and morph names are checked against the models. A file may be up to
64 MB, with 20,000 entities, 4,096 assets of a kind and 48 levels of children.

## Not in scene files yet

Terrain materials, characters, particles, navigation and inverse kinematics are
set up in code, on the loaded entities.
