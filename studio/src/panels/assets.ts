// What a scene is made from: its models, materials, textures and meshes.

import { byId, element } from "../dom.js";
import { beside } from "../paths.js";
import type { Project } from "../project.js";
import { icon, type IconName } from "../ui/icons.js";
import type { SceneDocument } from "../viewport.js";

let links: string[] = [];

export function clearAssets(): void {
  for (const link of links) URL.revokeObjectURL(link);
  links = [];
  byId("assets").replaceChildren(element("p", { className: "empty" }, "Open a scene to see its assets."));
}

function card(
  name: string,
  detail: string,
  face: IconName | HTMLElement,
  open?: () => void,
): HTMLElement {
  const picture = element("span", { className: "picture" },
    typeof face === "string" ? icon(face) : face);
  const made = element("button", { className: "card", title: `${name}\n${detail}` }, picture,
    element("strong", {}, name), element("small", {}, detail));
  if (open) made.onclick = open;
  else made.classList.add("still");
  return made;
}

/** A ball lit from above left, in a material's color. */
function ball(material: Record<string, unknown>): HTMLElement {
  const css = (color: unknown, usual: string) =>
    Array.isArray(color)
      ? `rgb(${color.map((c) => Math.round(Number(c) * 255)).join(" ")})`
      : typeof color === "string" ? color : usual;
  const glows = material.emissive !== undefined;
  const base = css(glows ? material.emissive : material.color, "#ffffff");
  const made = element("i", { className: "ball" });
  made.style.background = `radial-gradient(circle at 34% 30%, #fff9 0, ${base} 28%, #0009 100%), ${base}`;
  if (glows) made.style.boxShadow = `0 0 14px ${base}`;
  return made;
}

export async function showAssets(
  project: Project,
  path: string,
  document: SceneDocument,
  open: (path: string) => void,
): Promise<void> {
  clearAssets();
  const cards: HTMLElement[] = [];
  for (const [name, source] of Object.entries(document.models ?? {})) {
    if (/^data:/i.test(source)) cards.push(card(name, "model", "cube"));
    else {
      const target = beside(path, decodeURIComponent(source));
      cards.push(card(name, "model", "cube", () => open(target)));
    }
  }
  for (const [name, texture] of Object.entries(document.textures ?? {})) {
    let face: IconName | HTMLElement = "image";
    let target: string | null = null;
    if (!/^data:/i.test(texture.src)) {
      try {
        target = beside(path, decodeURIComponent(texture.src));
        const link = URL.createObjectURL(await project.file(target));
        links.push(link);
        face = element("img", { src: link, alt: "" });
      } catch {
        target = null; // The scene itself reports what is missing.
      }
    }
    const goes = target;
    cards.push(card(name, "texture", face, goes ? () => open(goes) : undefined));
  }
  for (const [name, material] of Object.entries(document.materials ?? {})) {
    cards.push(card(name, "material", ball(material)));
  }
  for (const [name, mesh] of Object.entries(document.meshes ?? {})) {
    cards.push(card(name, mesh.type, "mesh"));
  }
  byId("assets").replaceChildren(
    ...(cards.length ? cards : [element("p", { className: "empty" }, "This scene has no assets.")]),
  );
}
