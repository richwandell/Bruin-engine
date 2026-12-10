// The entities in the viewport, as a tree.

import type { Entity } from "bruin-engine";
import { byId } from "../dom.js";
import { Tree, type TreeNode } from "../ui/tree.js";
import type { IconName } from "../ui/icons.js";
import type { SceneDocumentEntity, Viewport } from "../viewport.js";

export class Hierarchy {
  readonly #tree = new Tree(byId("hierarchy"));
  /** The scene file's entry for each of its entities. */
  #entries = new Map<Entity, SceneDocumentEntity>();
  #keys = new Map<Entity, string>();

  constructor(
    private readonly viewport: Viewport,
    /** An entity was chosen, or the scene itself with null. */
    private readonly choose: (entity: Entity | null) => void,
  ) {}

  entry(entity: Entity): SceneDocumentEntity | undefined {
    return this.#entries.get(entity);
  }

  /** Lists what the viewport holds now. */
  async refresh(name: string): Promise<void> {
    const content = this.viewport.content;
    this.#entries.clear();
    this.#keys.clear();
    byId("hierarchy-empty").hidden = content !== null;
    if (!content) return this.#tree.clear();
    if (content.kind === "model") {
      const top = this.#node(content.root, "0", name, true);
      await this.#tree.show([{ ...top, icon: "cube", className: "scene-root" }]);
      return;
    }
    // The file's entities are listed in the order the engine made them.
    let index = 0;
    const walk = (list: SceneDocumentEntity[]) => {
      for (const entry of list) {
        this.#entries.set(content.instance.entities[index++]!, entry);
        walk(entry.children ?? []);
      }
    };
    walk(content.document.entities ?? []);
    await this.#tree.show([
      {
        key: "scene",
        label: content.document.name ?? name,
        icon: "scene",
        className: "scene-root",
        expanded: true,
        choose: () => this.choose(null),
        children: () => content.instance.roots.map((e, i) => this.#node(e, String(i), e.name)),
      },
    ]);
    this.#tree.select("scene");
  }

  /** Opens the tree down to an entity and marks it. */
  async reveal(entity: Entity | null): Promise<void> {
    if (!entity) return this.#tree.select(this.viewport.content?.kind === "scene" ? "scene" : null);
    const chain: Entity[] = [];
    for (let at: Entity | null = entity; at; at = at.parent) chain.unshift(at);
    const content = this.viewport.content;
    if (!content) return;
    const roots = content.kind === "scene" ? [...content.instance.roots] : [content.root];
    const top = roots.indexOf(chain[0]!);
    if (top < 0) return;
    let key = String(top);
    const open = content.kind === "scene" ? ["scene"] : [];
    for (let i = 1; i < chain.length; i++) {
      open.push(key);
      key = `${key}.${chain[i - 1]!.children.indexOf(chain[i]!)}`;
    }
    await this.#tree.reveal(open, key);
  }

  #node(entity: Entity, key: string, name: string, expanded = false): TreeNode {
    const entry = this.#entries.get(entity);
    let kind: IconName = entity.mesh ? "mesh" : "group";
    if (entry?.model) kind = "cube";
    else if (entry?.light) kind = "light";
    else if (!entry && !entity.mesh && entity.children.length === 0) kind = "bone";
    this.#keys.set(entity, key);
    const node: TreeNode = {
      key,
      label: name || (entity.mesh ? "mesh" : "node"),
      icon: kind,
      expanded,
      choose: () => this.choose(entity),
      activate: () => this.viewport.frame(entity),
      action: {
        icon: () => (entity.alive && entity.visible ? "eye" : "eyeOff"),
        title: "Show or hide",
        run: () => {
          if (entity.alive) entity.visible = !entity.visible;
        },
      },
    };
    if (entry?.body) node.note = entry.body.type ?? "dynamic";
    if (!entity.alive) return node;
    if (entity.children.length) {
      node.children = () =>
        entity.children.map((child, i) => this.#node(child, `${key}.${i}`, child.name));
    }
    return node;
  }
}
