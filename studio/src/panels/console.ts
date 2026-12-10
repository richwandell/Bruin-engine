// What the studio has to say: loads, warnings and errors.

import { byId, element } from "../dom.js";
import { icon } from "../ui/icons.js";

export type Level = "info" | "good" | "warning" | "error";

const MOST = 200;

export function log(level: Level, text: string): void {
  const list = byId("console");
  const time = new Date().toLocaleTimeString("en-GB");
  const kind = level === "warning" || level === "error" ? "warning" : "spark";
  list.append(
    element(
      "li",
      { className: level },
      element("time", {}, time),
      icon(kind),
      element("span", {}, text),
    ),
  );
  while (list.children.length > MOST) list.firstElementChild!.remove();
  list.parentElement!.scrollTop = list.parentElement!.scrollHeight;
  badge();
  byId("status-text").textContent = text;
  byId("status-text").className = level;
}

export function clearLog(): void {
  byId("console").replaceChildren();
  badge();
}

/** How many warnings and errors are listed, on the Console tab. */
function badge(): void {
  const problems = byId("console").querySelectorAll(".warning, .error").length;
  const shown = byId("problems");
  shown.textContent = problems ? String(problems) : "";
  shown.hidden = problems === 0;
}
