// What the SDK and a game expect of a browser, filled from a window. Only what
// they use is here.
(() => {
  const host = globalThis.__host;

  // ----- console and time ---------------------------------------------------

  const describe = (value) => {
    if (value instanceof Error) return `${value.name}: ${value.message}\n${value.stack ?? ""}`;
    if (typeof value === "object" && value !== null) {
      try {
        return JSON.stringify(value);
      } catch {
        return String(value);
      }
    }
    return String(value);
  };
  const say = (level) => (...values) => host.log(level, values.map(describe).join(" "));
  globalThis.__describe = describe;
  globalThis.console = {
    log: say("log"), info: say("info"), debug: say("debug"),
    warn: say("warning"), error: say("error"),
  };
  globalThis.performance = { now: () => host.now() };

  let frames = new Map();
  const timers = new Map();
  let nextId = 1;
  globalThis.requestAnimationFrame = (callback) => {
    frames.set(nextId, callback);
    return nextId++;
  };
  globalThis.cancelAnimationFrame = (id) => frames.delete(id);
  globalThis.setTimeout = (callback, delay = 0, ...args) => {
    timers.set(nextId, { callback, args, due: host.now() + delay });
    return nextId++;
  };
  globalThis.setInterval = (callback, delay = 0, ...args) => {
    timers.set(nextId, { callback, args, due: host.now() + delay, every: Math.max(delay, 1) });
    return nextId++;
  };
  globalThis.clearTimeout = globalThis.clearInterval = (id) => timers.delete(id);

  // One callback that throws must not stop the others.
  const run = (callback, ...args) => {
    try {
      callback(...args);
    } catch (error) {
      console.error(error);
      host.failed();
    }
  };
  globalThis.__frame = () => {
    const now = host.now();
    for (const [id, timer] of timers) {
      if (timer.due > now) continue;
      if (timer.every) timer.due = now + timer.every;
      else timers.delete(id);
      run(timer.callback, ...timer.args);
    }
    const due = frames;
    frames = new Map();
    for (const callback of due.values()) run(callback, now);
  };

  // ----- events -------------------------------------------------------------

  class AbortSignal {
    aborted = false;
    listeners = [];
  }
  globalThis.AbortSignal = AbortSignal;
  globalThis.AbortController = class AbortController {
    signal = new AbortSignal();
    abort() {
      if (this.signal.aborted) return;
      this.signal.aborted = true;
      for (const stop of this.signal.listeners.splice(0)) stop();
    }
  };

  class EventTarget {
    #listeners = new Map();
    addEventListener(type, listener, options) {
      const signal = options?.signal;
      if (signal?.aborted) return;
      if (!this.#listeners.has(type)) this.#listeners.set(type, new Set());
      this.#listeners.get(type).add(listener);
      signal?.listeners.push(() => this.removeEventListener(type, listener));
    }
    removeEventListener(type, listener) {
      this.#listeners.get(type)?.delete(listener);
    }
    dispatchEvent(event) {
      event.target ??= this;
      for (const listener of [...(this.#listeners.get(event.type) ?? [])]) {
        run((e) => (listener.handleEvent ? listener.handleEvent(e) : listener.call(this, e)), event);
      }
      return !event.defaultPrevented;
    }
  }
  globalThis.EventTarget = EventTarget;

  class Event {
    defaultPrevented = false;
    constructor(type, details) {
      Object.assign(this, details);
      this.type = type;
    }
    preventDefault() {
      this.defaultPrevented = true;
    }
  }
  globalThis.Event = Event;

  // ----- the page: one canvas that fills the window -------------------------

  class HTMLElement extends EventTarget {
    style = {};
    isContentEditable = false;
    tagName = "";
    focus() {}
  }
  class HTMLCanvasElement extends HTMLElement {
    tagName = "CANVAS";
    clientWidth = 0;
    clientHeight = 0;
    width = 0;
    height = 0;
    getBoundingClientRect() {
      return {
        left: 0, top: 0, x: 0, y: 0,
        width: this.clientWidth, height: this.clientHeight,
        right: this.clientWidth, bottom: this.clientHeight,
      };
    }
    setPointerCapture() {}
    releasePointerCapture() {}
    requestPointerLock() {
      document.pointerLockElement = this;
      host.pointerLock(true);
    }
  }
  globalThis.HTMLElement = HTMLElement;
  globalThis.HTMLCanvasElement = HTMLCanvasElement;
  globalThis.HTMLImageElement = class extends HTMLElement {};
  globalThis.OffscreenCanvas = class OffscreenCanvas {};
  globalThis.ImageData = class ImageData {};

  const canvas = new HTMLCanvasElement();
  const body = new HTMLElement();
  const document = Object.assign(new EventTarget(), {
    baseURI: "app:///",
    body,
    activeElement: body,
    pointerLockElement: null,
    // A game asks for its canvas by whatever name its page used.
    getElementById: () => canvas,
    querySelector: () => canvas,
    exitPointerLock() {
      this.pointerLockElement = null;
      host.pointerLock(false);
    },
  });
  Object.defineProperty(document, "title", { set: (title) => host.title(String(title)) });

  const window = new EventTarget();
  for (const name of ["addEventListener", "removeEventListener", "dispatchEvent"]) {
    globalThis[name] = window[name].bind(window);
  }
  globalThis.window = globalThis.self = globalThis;
  globalThis.document = document;
  globalThis.devicePixelRatio = 1;
  globalThis.navigator = {
    userAgent: "Bruin",
    // Nothing here waits for a click before it is allowed.
    userActivation: { hasBeenActive: true, isActive: true },
    getGamepads: () =>
      host.gamepads().map(({ index, id, standard, buttons, axes }) => ({
        index,
        id,
        axes,
        connected: true,
        mapping: standard ? "standard" : "",
        buttons: buttons.map((value) => ({ value, pressed: value > 0.1 })),
      })),
  };

  const observers = new Set();
  globalThis.ResizeObserver = class ResizeObserver {
    constructor(callback) {
      this.callback = callback;
    }
    observe() {
      observers.add(this);
    }
    disconnect() {
      observers.delete(this);
    }
  };

  globalThis.__resize = ({ width, height, ratio }) => {
    Object.assign(canvas, { clientWidth: width, clientHeight: height });
    globalThis.devicePixelRatio = ratio;
    // The engine says otherwise if it draws at another size.
    canvas.width = Math.round(width * ratio);
    canvas.height = Math.round(height * ratio);
    for (const observer of observers) run(observer.callback, [], observer);
  };
  globalThis.__emit = ({ target, type, ...details }) => {
    const to = target === "canvas" ? canvas : window;
    to.dispatchEvent(new Event(type, { ...details, target: target === "canvas" ? canvas : body }));
  };
  globalThis.__locked_motion = (details) => {
    if (document.pointerLockElement !== canvas) return;
    canvas.dispatchEvent(new Event("pointermove", { ...details, clientX: 0, clientY: 0 }));
  };

  // ----- text, files and pictures -------------------------------------------

  globalThis.TextDecoder = class TextDecoder {
    decode(bytes = new Uint8Array()) {
      return host.utf8Decode(ArrayBuffer.isView(bytes) ? bytes : new Uint8Array(bytes));
    }
  };
  globalThis.TextEncoder = class TextEncoder {
    encode(text = "") {
      return host.utf8Encode(String(text));
    }
  };

  // Enough of `URL` for paths within the game and `data:` URIs.
  globalThis.URL = class URL {
    constructor(url, base) {
      let text = String(url);
      if (!/^[a-z][a-z0-9+.-]*:/i.test(text)) {
        if (base === undefined) throw new TypeError(`Invalid URL: ${text}`);
        const from = String(base).replace(/[?#].*$/, "");
        const root = /^[a-z][a-z0-9+.-]*:(\/\/[^/]*)?/i.exec(from)?.[0] ?? "";
        const folder = from.slice(root.length).replace(/[^/]*$/, "");
        const joined = text.startsWith("/") ? text : `${folder || "/"}${text}`;
        const parts = [];
        for (const part of joined.split("/").slice(1)) {
          if (part === "..") parts.pop();
          else if (part !== ".") parts.push(part);
        }
        text = `${root}/${parts.join("/")}`;
      }
      this.href = text;
      this.protocol = text.slice(0, text.indexOf(":") + 1).toLowerCase();
    }
    get pathname() {
      return this.href.replace(/^[a-z][a-z0-9+.-]*:(\/\/[^/]*)?/i, "").replace(/[?#].*$/, "");
    }
    toString() {
      return this.href;
    }
  };

  const base64 = (text) => {
    const digits = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    const clean = text.replace(/[^A-Za-z0-9+/]/g, "");
    const bytes = new Uint8Array(Math.floor((clean.length * 3) / 4));
    let held = 0;
    let bits = 0;
    let at = 0;
    for (const digit of clean) {
      held = ((held << 6) | digits.indexOf(digit)) & 0xffffff;
      bits += 6;
      if (bits >= 8) {
        bits -= 8;
        bytes[at++] = (held >> bits) & 0xff;
      }
    }
    return bytes;
  };

  class Blob {
    constructor(parts = [], { type = "" } = {}) {
      const chunks = parts.map((part) => {
        if (part instanceof Blob) return part.bytes;
        if (typeof part === "string") return host.utf8Encode(part);
        if (ArrayBuffer.isView(part)) {
          return new Uint8Array(part.buffer, part.byteOffset, part.byteLength);
        }
        return new Uint8Array(part);
      });
      this.bytes = new Uint8Array(chunks.reduce((sum, c) => sum + c.length, 0));
      let at = 0;
      for (const chunk of chunks) {
        this.bytes.set(chunk, at);
        at += chunk.length;
      }
      this.type = type;
    }
    get size() {
      return this.bytes.length;
    }
    async arrayBuffer() {
      return this.bytes.slice().buffer;
    }
    async text() {
      return host.utf8Decode(this.bytes);
    }
  }
  globalThis.Blob = Blob;
  globalThis.File = class File extends Blob {
    constructor(parts, name, options) {
      super(parts, options);
      this.name = name;
    }
  };

  const load = (url) => {
    if (url.protocol === "data:") {
      const comma = url.href.indexOf(",");
      const data = url.href.slice(comma + 1);
      return url.href.slice(0, comma).endsWith(";base64")
        ? base64(data)
        : host.utf8Encode(decodeURIComponent(data));
    }
    return host.read(decodeURIComponent(url.pathname.replace(/^\/+/, "")));
  };
  globalThis.fetch = async (source) => {
    const url = new URL(source, document.baseURI);
    const bytes = load(url);
    const blob = new Blob(bytes ? [bytes] : []);
    return {
      ok: bytes !== undefined,
      status: bytes === undefined ? 404 : 200,
      url: url.href,
      blob: async () => blob,
      arrayBuffer: () => blob.arrayBuffer(),
      text: () => blob.text(),
      json: async () => JSON.parse(await blob.text()),
    };
  };

  // ----- saving -------------------------------------------------------------

  let saved;
  const kept = () => {
    if (saved === undefined) {
      try {
        saved = new Map(Object.entries(JSON.parse(host.storageRead() || "{}")));
      } catch {
        console.warn("the saved data could not be read, so it starts empty");
        saved = new Map();
      }
    }
    return saved;
  };
  const keep = () => host.storageWrite(JSON.stringify(Object.fromEntries(kept())));
  globalThis.localStorage = {
    getItem: (key) => kept().get(String(key)) ?? null,
    setItem(key, value) {
      kept().set(String(key), String(value));
      keep();
    },
    removeItem(key) {
      if (kept().delete(String(key))) keep();
    },
    clear() {
      kept().clear();
      keep();
    },
    key: (index) => [...kept().keys()][index] ?? null,
    get length() {
      return kept().size;
    },
  };

  globalThis.__drop = ({ name, bytes }) => {
    const dataTransfer = { files: [new File([bytes], name)] };
    window.dispatchEvent(new Event("drop", { dataTransfer, target: body }));
  };

  globalThis.createImageBitmap = async (source) => {
    if (source instanceof Blob) return host.decodeImage(source.bytes);
    // `ImageData`, or anything else that is already pixels.
    if (source?.data && source.width && source.height) return source;
    throw new TypeError("Only image files and pixels can become textures here");
  };
})();
