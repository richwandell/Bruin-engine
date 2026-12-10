# Menu files (`*.ui.json`)

A menu, panel or HUD described as data. The engine lays it out, draws it over
the view and works its buttons, so it looks and behaves the same wherever the
engine runs. No HTML or CSS is involved.

```ts
const pause = await engine.ui.load("ui/pause.ui.json");

pause.onAction((action) => {
  if (action === "resume") pause.hide();
  if (action === "restart") restart();
});
pause.onCancel(() => pause.hide()); // B / Circle on a gamepad

engine.run(() => {
  if (engine.input.wasPressed("Escape")) pause.shown ? pause.hide() : pause.show();
  if (pause.shown) return; // the game decides what "paused" means
  // ...
});
```

## An example

```json
{
  "format": "bruin-ui",
  "version": 1,
  "fit": [900, 600],
  "styles": {
    "card": {
      "padding": [28, 40],
      "gap": 14,
      "align": "center",
      "background": "#141a2ee6",
      "radius": 24,
      "shadow": { "blur": 40, "y": 12 }
    },
    "choice": {
      "width": 260,
      "font": "bold",
      "size": 20,
      "background": "#ffffff1c",
      "radius": 26,
      "focus": {
        "background": "#f2c230",
        "color": "#1d2338",
        "outline": { "color": "#ffffff" }
      }
    }
  },
  "root": {
    "align": "center",
    "justify": "center",
    "background": "#00000060",
    "children": [
      {
        "style": "card",
        "children": [
          { "type": "text", "text": "Paused", "font": "black", "size": 46, "uppercase": true },
          { "type": "bar", "id": "health", "width": 260, "value": 0.7, "fill": "#e5533d" },
          { "type": "button", "id": "resume", "action": "resume", "style": "choice", "text": "Resume" },
          { "type": "button", "id": "restart", "action": "restart", "style": "choice", "text": "Start again" }
        ]
      }
    ]
  }
}
```

## The file

| Field | |
| --- | --- |
| `format`, `version` | `"bruin-ui"` and `1` |
| `root` | The outermost node. It always fills the view |
| `styles` | Named sets of style properties, and optionally `focus` |
| `images` | Names for pictures: `{ "logo": "art/logo.png" }`, relative to this file |
| `fit` | `[width, height]`. In a smaller view the whole menu shrinks to fit |

Mistakes are reported with their place, such as
`root.children[0].colour: is not a field of this kind of node`.

## Nodes

Every node takes `type` (default `"box"`), `id`, `style` (a name, or a list
applied in order), `visible`, `focus` and any style property.

| `type` | Also takes | |
| --- | --- | --- |
| `box` | `children` | Holds other nodes |
| `text` | `text` | Wraps to the width it is given. `\n` starts a new line |
| `image` | `image` | A name from `images`. Needs `width` and `height` |
| `button` | `action`, `text` or `children` | Can be focused and pressed |
| `bar` | `value` | Filled from the left by `0..1`, in the `fill` color |

## Layout

Nodes are laid out like CSS flexbox. All lengths are CSS pixels; `width`,
`height` and the like also take a share, such as `"50%"`.

| Property | |
| --- | --- |
| `direction` | `"column"` (default) or `"row"` |
| `gap` | Space between children |
| `align` | Across the direction: `"stretch"` (default), `"start"`, `"center"`, `"end"` |
| `justify` | Along it: `"start"`, `"center"`, `"end"`, `"between"` |
| `padding`, `margin` | A number, `[vertical, horizontal]` or `[top, right, bottom, left]` |
| `width`, `height`, `minWidth`, `maxWidth`, `maxHeight` | |
| `grow` | Share of the spare space to take |
| `position` | `"absolute"` places the node by `top`, `right`, `bottom`, `left` |

A button has `[10, 24]` of padding unless it says otherwise, and a bar is 12
tall.

## Looks

| Property | |
| --- | --- |
| `background` | A color |
| `gradient` | `{ "to": color, "angle": degrees }`: from `background`, downward at 0, rightward at 90 |
| `radius` | Corner rounding. A large number makes a pill |
| `border` | `{ "width", "color" }`, inside the edge |
| `outline` | `{ "width", "color", "gap" }`, outside it |
| `shadow` | `{ "color", "blur", "x", "y" }` |
| `fill`, `fillGradient` | A bar's filled part |
| `tint` | Multiplies an image |

These pass down to the nodes inside, as in CSS:

| Property | |
| --- | --- |
| `color` | Of text. Default white |
| `size` | Of text. Default 16 |
| `font` | `"regular"` (default), `"bold"`, `"black"` |
| `textAlign` | `"left"`, `"center"`, `"right"`. A button's label is centered by default |
| `lineHeight` | As a multiple of the size. Default 1.25 |
| `textShadow` | `{ "color", "x", "y" }` |
| `uppercase` | `true` or `false` |

Colors are `"#rgb"`, `"#rrggbb"`, `"#rrggbbaa"` or `[r, g, b, a]` in `0..1`.

`focus` holds the properties that change while a button has the focus. It
changes looks only: the layout stays as it was.

## Working a menu

| | Mouse | Keyboard | Gamepad |
| --- | --- | --- | --- |
| Move the focus | Point | Arrows or WASD | D-pad or left stick |
| Press | Click | Enter or Space | A / Cross |
| Back out (`onCancel`) | | | B / Circle |

Only the topmost shown menu that has a button takes input, so a HUD can stay up
over or under it. A menu takes no input on the frame it is shown. Escape is left
to the game.

The game still sees the same keys and clicks through `engine.input`, so ignore
them while a menu is open if they would also do something in the world.

## From code

```ts
const menu = await engine.ui.load(source, { baseUrl, read, fonts });
menu.show(); menu.hide(); menu.shown;
menu.set("health", { value: 0.4 });          // also { text, visible }
menu.set("dot", { style: "rescued" });       // a style over its own; "" takes it off
menu.rect("map");                            // { x, y, width, height } | null
menu.focused;                                // a button's id | null
menu.focus("restart");
const stop = menu.onAction((action, id) => {});
menu.onCancel(() => {});
menu.destroy();                              // and its images
```

`source` is a URL, `Blob` or bytes. Give `baseUrl` or `read` for a file that
names images and was not loaded from a URL. `fonts` replaces the built-in ones,
as in `{ bold: await engine.ui.loadFont("fonts/mine.ttf") }`.

What a file cannot say, such as a map, a label that follows something in the
world or a message that fades, draw each frame with `engine.ui` (see its types).
`rect` places it within a space the file leaves, and `image` takes an `angle`.

Shown menus are drawn by `engine.render`, over anything drawn with `engine.ui`
that frame. A game with its own loop calls `render` once per frame, then
`input.endFrame`.
