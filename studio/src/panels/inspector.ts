// What is selected: an entity, the scene's settings, or a file.

import type { Entity, ReadReference } from "bruin-engine";
import { byId, count, element, message } from "../dom.js";
import { degrees, short } from "../math.js";
import { icon, type IconName } from "../ui/icons.js";
import { log } from "./console.js";
import type { SceneDocumentEntity, Viewport } from "../viewport.js";

export interface Recording {
  name: string;
  load(): Promise<Blob>;
  /** Gets the files the recording names, such as its sound. */
  read: ReadReference;
  sound: boolean;
}

/** A shape that curves another halfway, as the engine wears it in a performance. */
const CORRECTIVE = "_half";

type Row = HTMLElement | null | false;

const root = () => byId("inspector");

function section(title: string, ...rows: Row[]): HTMLElement {
  return element(
    "details",
    { className: "section", open: true },
    element("summary", {}, icon("chevron"), title),
    element("div", { className: "body" }, ...rows),
  );
}

function property(label: string, value: string | HTMLElement | null): HTMLElement {
  return element(
    "div",
    { className: "property" },
    element("span", {}, label),
    typeof value === "string" ? element("output", {}, value) : value,
  );
}

function vector(label: string, values: readonly number[]): HTMLElement {
  const fields = values.map((v, i) =>
    element(
      "span",
      { className: `axis axis-${"xyz"[i]}` },
      element("i", {}, "XYZ"[i]!),
      element("output", {}, short(v)),
    ),
  );
  return element("div", { className: "property vector" }, element("span", {}, label),
    element("div", { className: "fields" }, ...fields));
}

/** A color from a file: `"#rrggbb"`, `"#rgb"` or `[r, g, b]`. */
function css(color: unknown): string {
  if (typeof color === "string") return color;
  if (Array.isArray(color)) {
    return `rgb(${color.map((c) => Math.round(Number(c) * 255)).join(" ")})`;
  }
  return "#ffffff";
}

function swatch(label: string, color: unknown): HTMLElement {
  const chip = element("i", { className: "chip" });
  chip.style.background = css(color);
  const text = typeof color === "string" ? color : css(color);
  return property(label, element("output", {}, chip, text));
}

/** A number, a flag, or anything else a file might hold. */
const written = (value: unknown): string =>
  typeof value === "number"
    ? short(value)
    : JSON.stringify(value, (_, v: unknown) => (typeof v === "number" ? Number(short(v)) : v))
        .replaceAll(",", ", ");

function heading(name: string, kind: string, of: IconName): HTMLElement {
  return element(
    "div",
    { className: "subject" },
    element("span", { className: "badge" }, icon(of)),
    element("div", {}, element("strong", {}, name), element("span", {}, kind)),
  );
}

const length = (list: unknown): number => (Array.isArray(list) ? list.length : 0);
/** The size of a mesh given as its vertices, which without indices are used in order. */
const vertices = (mesh: Record<string, unknown>) => length(mesh.positions) / 3;
const triangles = (mesh: Record<string, unknown>) =>
  (length(mesh.indices) || vertices(mesh)) / 3;

export class Inspector {
  #live: (() => void) | null = null;
  #sliders = new Map<string, HTMLInputElement>();
  #recordings: Recording[] = [];

  constructor(private readonly viewport: Viewport) {
    viewport.performer.onWeight = (name, weight) => {
      const slider = this.#sliders.get(name);
      if (slider) slider.value = String(weight);
    };
  }

  /** The recordings that a model with shapes can perform. */
  offer(recordings: Recording[]): void {
    this.#recordings = recordings;
  }

  clear(text = "Select something to see what it holds."): void {
    this.#live = null;
    this.#sliders.clear();
    root().replaceChildren(element("p", { className: "empty" }, text));
  }

  /** Brings values that move up to date. */
  update(): void {
    this.#live?.();
  }

  file(name: string, rows: [string, string][]): void {
    this.#live = null;
    root().replaceChildren(
      heading(name, "File", "file"),
      section("Details", ...rows.map(([label, value]) => property(label, value))),
    );
  }

  scene(): void {
    const content = this.viewport.content;
    if (content?.kind !== "scene") return this.clear();
    this.#live = null;
    this.#sliders.clear();
    const document = content.document;
    const env = (document.environment ?? {}) as Record<string, Record<string, unknown> | string>;
    const part = (name: string) => env[name] as Record<string, unknown> | undefined;
    const rows = (values: Record<string, unknown> | undefined): HTMLElement[] =>
      Object.entries(values ?? {}).map(([key, value]) =>
        /color|top|horizon|sky|ground/i.test(key)
          ? swatch(key, value)
          : property(key, written(value)),
      );
    const totals: [string, number][] = [
      ["Entities", content.instance.entities.length],
      ["Meshes", Object.keys(document.meshes ?? {}).length],
      ["Materials", Object.keys(document.materials ?? {}).length],
      ["Textures", Object.keys(document.textures ?? {}).length],
      ["Models", Object.keys(document.models ?? {}).length],
    ];
    const post = document.postProcessing as Record<string, unknown> | undefined;
    root().replaceChildren(
      heading(document.name ?? "Scene", "Scene settings", "scene"),
      section("Contents", ...totals.map(([label, n]) => property(label, count(n)))),
      ...[
        env.background !== undefined && section("Background", swatch("color", env.background)),
        part("sun") && section("Sun", ...rows(part("sun"))),
        part("sky") && section("Sky", ...rows(part("sky"))),
        part("ambient") && section("Ambient light", ...rows(part("ambient"))),
        part("fog") && section("Fog", ...rows(part("fog"))),
        part("wind") && section("Wind", ...rows(part("wind"))),
        document.camera &&
          section("Camera", ...rows(document.camera as Record<string, unknown>)),
        post && section("Post-processing", ...rows(post)),
      ].filter((s): s is HTMLElement => Boolean(s)),
    );
  }

  /** `name` is what to call it if it has none. */
  entity(entity: Entity, entry: SceneDocumentEntity | undefined, name = "(unnamed)"): void {
    const content = this.viewport.content;
    if (!entity.alive || !content) return this.clear();
    this.#sliders.clear();
    const document = content.kind === "scene" ? content.document : null;
    const isRoot = content.kind === "model" && entity === content.root;
    const kind = entry?.model || isRoot ? "Model" : entry?.light ? "Light" : entity.mesh ? "Mesh" : "Group";
    const icons = { Model: "cube", Light: "light", Mesh: "mesh", Group: "group" } as const;

    const transform = element("div", {});
    const bounds = element("div", {});
    this.#live = () => {
      if (!entity.alive) return;
      transform.replaceChildren(
        vector("Position", entity.position),
        vector("Rotation", degrees(entity.rotation)),
        vector("Scale", entity.scale),
      );
      const box = entity.bounds;
      bounds.replaceChildren(
        ...(box
          ? [vector("Size", box.size), vector("Center", box.center)]
          : [element("p", { className: "empty" }, "Draws nothing.")]),
      );
    };
    this.#live();

    const sections: Row[] = [section("Transform", transform)];

    const mesh = entry?.mesh ? document?.meshes?.[entry.mesh] : undefined;
    if (mesh) {
      const { type, ...settings } = mesh;
      sections.push(
        section(
          "Mesh",
          property("name", entry!.mesh!),
          property("shape", type),
          ...(type === "data"
            ? [
                property("vertices", count(vertices(settings))),
                property("triangles", count(triangles(settings))),
              ]
            : Object.entries(settings).map(([k, v]) => property(k, written(v)))),
        ),
      );
    }

    const material = entry?.material ? document?.materials?.[entry.material] : undefined;
    if (material) {
      sections.push(
        section(
          "Material",
          property("name", entry!.material!),
          ...Object.entries(material).map(([key, value]) =>
            /^(color|emissive)$/.test(key) ? swatch(key, value) : property(key, written(value)),
          ),
        ),
      );
    } else if (entity.material) {
      const o = entity.material.options;
      sections.push(
        section(
          "Material",
          swatch("color", o.color ?? "#ffffff"),
          property("roughness", short(o.roughness ?? 0.6)),
          property("metallic", short(o.metallic ?? 0)),
          property("textured", o.texture ? "yes" : "no"),
        ),
      );
    }

    if (entry?.light) {
      sections.push(
        section(
          "Point light",
          swatch("color", entry.light.color ?? "#ffffff"),
          property("intensity", short(entry.light.intensity ?? 8)),
          property("range", short(entry.light.range ?? 10)),
        ),
      );
    }

    if (entry?.body || entry?.collider) {
      const { body } = entry;
      const shape = body ? Object.entries(body.shape) : [];
      sections.push(
        section(
          "Physics",
          body ? property("body", body.type ?? "dynamic") : null,
          ...shape.map(([k, v]) => property(k === "type" ? "shape" : k, written(v).replaceAll('"', ""))),
          body?.mass !== undefined && property("mass", short(body.mass)),
          entry.collider ? property("collider mesh", entry.collider) : null,
        ),
      );
    }

    // The model an instance came from, with what it can do.
    const model =
      content.kind === "model"
        ? isRoot ? content.model : null
        : entry?.model
          ? content.asset.models[Object.keys(content.document.models ?? {}).sort().indexOf(entry.model)]
          : null;
    if (model) {
      const file = entry?.model ? document?.models?.[entry.model] : undefined;
      const clips = model.animations.map((name) => {
        const button = element("button", { className: "chip-button" }, icon("play"), name);
        button.onclick = () => {
          entity.animator?.play(name);
          this.viewport.play();
        };
        return button;
      });
      sections.push(
        section(
          "Model",
          file ? property("file", file) : null,
          vector("Size", model.bounds.size),
          clips.length ? element("div", { className: "chips" }, ...clips) : null,
          ...model.warnings.map((w) => element("p", { className: "warning" }, `Not shown: ${w}`)),
        ),
      );
    }
    if (entity.morphs.length && (model || !entry)) sections.push(...this.#shapes(entity, isRoot));

    sections.push(section("World bounds", bounds));
    root().replaceChildren(
      heading(entity.name || name, kind, icons[kind]),
      ...sections.filter((s): s is HTMLElement => Boolean(s)),
    );
  }

  /** Sliders for an entity's shapes, and recordings to perform on it. */
  #shapes(entity: Entity, performs: boolean): Row[] {
    // Correctives follow the shape they correct.
    const names = entity.morphs.filter((name) => !name.endsWith(CORRECTIVE));
    const rows = names.map((name) => {
      const slider = element("input", { type: "range", min: "0", max: "1", step: "0.01" });
      slider.value = String(entity.getMorph(name));
      slider.oninput = () => {
        const weight = Number(slider.value);
        entity.setMorph(name, weight);
        const corrective = name + CORRECTIVE;
        if (entity.morphs.includes(corrective)) {
          entity.setMorph(corrective, 4 * weight * (1 - weight));
        }
      };
      this.#sliders.set(name, slider);
      return element("label", { className: "slider" }, element("span", {}, name), slider);
    });
    const shapes = section(`Shapes (${names.length})`, ...rows);
    shapes.classList.add("shapes");
    return [performs ? this.#player() : null, shapes];
  }

  #player(): HTMLElement | null {
    const performer = this.viewport.performer;
    if (this.#recordings.length === 0) {
      return section(
        "Face recordings",
        element("p", { className: "empty" }, "No recordings yet. Make one under Face capture."),
      );
    }
    const select = element("select", { id: "recording" },
      ...this.#recordings.map((r) => element("option", { value: r.name }, r.name)));
    select.value = this.#recordings.at(-1)!.name; // the newest
    const play = element("button", { id: "perform", className: "primary" });
    const show = () => {
      play.replaceChildren(
        icon(performer.playing ? "stop" : "play"),
        performer.playing ? "Stop" : "Perform",
      );
    };
    show();
    play.onclick = async () => {
      if (performer.playing) {
        performer.stop();
      } else {
        const chosen = this.#recordings.find((r) => r.name === select.value)!;
        this.viewport.play();
        try {
          await performer.play(await this.viewport.ready(), await chosen.load(), chosen.read);
        } catch (error) {
          log("error", `${chosen.name}: ${message(error)}`);
        }
      }
      show();
    };
    select.onchange = () => {
      performer.stop();
      show();
    };
    return section("Face recordings", select, play);
  }
}
