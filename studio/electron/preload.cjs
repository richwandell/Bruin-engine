// Runs in the page's isolated world and hands it the few calls it may make. The
// page cannot reach Node or the disk any other way. See main.mjs for what each
// one is allowed to do.

const { contextBridge, ipcRenderer } = require("electron");

const call = (channel) => (...args) => ipcRenderer.invoke(channel, ...args);

contextBridge.exposeInMainWorld("bruinDesktop", {
  pick: call("project:pick"),
  last: call("project:last"),
  reopen: call("project:reopen"),
  list: call("project:list"),
  read: call("project:read"),
  exists: call("project:exists"),
  create: call("project:create"),
});
