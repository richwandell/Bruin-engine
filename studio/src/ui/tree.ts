// A tree of rows that open and close, with icons, selection and an optional
// button at the end of a row. Used for both the project's files and a scene's
// entities.

import { element } from "../dom.js";
import { icon, type IconName } from "./icons.js";

export interface TreeNode {
  label: string;
  icon: IconName;
  /** Identifies the row for `select` and styles it. */
  key: string;
  /** A short note shown after the label. */
  note?: string;
  className?: string;
  /** Present if the row can open. Asked for each time it does. */
  children?: () => TreeNode[] | Promise<TreeNode[]>;
  /** Open when first shown. */
  expanded?: boolean;
  choose?: () => void;
  /** Runs on a double click. */
  activate?: () => void;
  /** A button at the end of the row. */
  action?: { icon: () => IconName; title: string; run: () => void };
}

export class Tree {
  #selected: string | null = null;
  #nodes: TreeNode[] = [];
  /** Which rows are open, kept across refreshes. */
  readonly #open = new Set<string>();
  readonly #closed = new Set<string>();

  constructor(private readonly list: HTMLElement) {
    list.classList.add("tree");
    list.setAttribute("role", "tree");
  }

  async show(nodes: TreeNode[]): Promise<void> {
    this.#nodes = nodes;
    const rows = await Promise.all(nodes.map((node) => this.#row(node, 0)));
    this.list.replaceChildren(...rows);
  }

  /** Opens the rows with these keys, then marks one. */
  async reveal(open: readonly string[], key: string): Promise<void> {
    const closed = open.filter((k) => !this.#open.has(k));
    for (const k of open) {
      this.#open.add(k);
      this.#closed.delete(k);
    }
    this.#selected = key;
    if (closed.length) await this.show(this.#nodes);
    this.select(key);
  }

  clear(): void {
    this.#nodes = [];
    this.#open.clear();
    this.#closed.clear();
    this.#selected = null;
    this.list.replaceChildren();
  }

  /** Marks the row with this key, if it is showing. */
  select(key: string | null): void {
    this.#selected = key;
    for (const row of this.list.querySelectorAll<HTMLElement>(".row")) {
      const chosen = row.dataset.key === key;
      row.classList.toggle("selected", chosen);
      if (chosen) row.scrollIntoView({ block: "nearest" });
    }
  }

  async #row(node: TreeNode, depth: number): Promise<HTMLElement> {
    const item = element("li", { role: "treeitem" });
    const twisty = element("span", { className: "twisty" });
    if (node.children) twisty.append(icon("chevron"));
    const label = element("span", { className: "label" }, node.label);
    const row = element(
      "div",
      { className: `row ${node.className ?? ""}`.trim(), title: node.label, tabIndex: 0 },
      twisty,
      icon(node.icon, `kind kind-${node.icon}`),
      label,
    );
    row.dataset.key = node.key;
    row.style.setProperty("--depth", String(depth));
    if (node.key === this.#selected) row.classList.add("selected");
    if (node.note) row.append(element("span", { className: "note" }, node.note));
    if (node.action) {
      const { action } = node;
      const button = element("button", { className: "row-action", title: action.title },
        icon(action.icon()));
      button.onclick = (event) => {
        event.stopPropagation();
        action.run();
        button.replaceChildren(icon(action.icon()));
      };
      row.append(button);
    }
    item.append(row);

    let group: HTMLElement | null = null;
    const toggle = async (open: boolean) => {
      item.setAttribute("aria-expanded", String(open));
      group?.remove();
      group = null;
      if (open) {
        this.#open.add(node.key);
        this.#closed.delete(node.key);
        const made = element("ul", { role: "group" });
        group = made;
        item.append(made);
        const children = await node.children!();
        made.replaceChildren(...(await Promise.all(children.map((c) => this.#row(c, depth + 1)))));
      } else {
        this.#open.delete(node.key);
        this.#closed.add(node.key);
      }
    };
    row.onclick = () => {
      this.select(node.key);
      node.choose?.();
      // A row that only holds others opens with a click anywhere on it.
      if (node.children && !node.choose) void toggle(!group);
    };
    row.onkeydown = (event) => {
      if (event.key === "Enter" || event.key === " ") {
        event.preventDefault();
        row.click();
      } else if (node.children && event.key === "ArrowRight" && !group) {
        void toggle(true);
      } else if (node.children && event.key === "ArrowLeft" && group) {
        void toggle(false);
      }
    };
    if (node.activate) row.ondblclick = node.activate;
    if (node.children) {
      twisty.onclick = (event) => {
        event.stopPropagation();
        void toggle(!group);
      };
      const open = this.#open.has(node.key) || (node.expanded && !this.#closed.has(node.key));
      item.setAttribute("aria-expanded", String(Boolean(open)));
      if (open) await toggle(true);
    }
    return item;
  }
}
