// How a project is chosen: with the browser's folder picker, or in the desktop
// app with the system's. The rest of the studio does not know which it has.

import { lastFolder, pickProject, reopen, supported } from "./browser-project.js";
import { DesktopProject } from "./desktop-project.js";
import type { Project } from "./project.js";

export interface Opener {
  /** Whether a folder can be opened at all. */
  readonly available: boolean;
  pick(): Promise<Project>;
  /** The folder used last time, which one click opens again. */
  last(): Promise<{ name: string; open(): Promise<Project> } | undefined>;
}

const browser: Opener = {
  available: supported(),
  pick: pickProject,
  async last() {
    const folder = await lastFolder();
    return folder && { name: folder.name, open: () => reopen(folder) };
  },
};

function desktop(api: NonNullable<Window["bruinDesktop"]>): Opener {
  return {
    available: true,
    async pick() {
      const picked = await api.pick();
      if (!picked) throw new DOMException("No folder was chosen", "AbortError");
      return new DesktopProject(picked.name, api);
    },
    async last() {
      const folder = await api.last();
      return folder
        ? { name: folder.name, open: async () => new DesktopProject((await api.reopen()).name, api) }
        : undefined;
    },
  };
}

export const opener: Opener = window.bruinDesktop ? desktop(window.bruinDesktop) : browser;
