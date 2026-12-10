import { UiDocument, type Engine as Core } from "../wasm/bruin_wasm.js";
import type { Input } from "./input.js";
import { parseColor, type ColorInput } from "./math.js";
import { read, referrer, type ModelSource, type ReadReference } from "./model.js";
import type { Texture } from "./resources.js";

/** A font that comes with the engine (Poppins). */
export type BuiltInFont = "regular" | "bold" | "black";

/** A loaded font, for `ui.text`. */
export class Font {
  #destroyed = false;

  /** @internal */
  constructor(
    private readonly core: Core,
    /** @internal */
    readonly id: number,
  ) {}

  get destroyed(): boolean {
    return this.#destroyed;
  }

  destroy(): void {
    if (this.#destroyed) return;
    this.#destroyed = true;
    this.core.ui_remove_font(this.id);
  }
}

/** A place on the canvas, in CSS pixels from its top left. */
export interface UiRect {
  x: number;
  y: number;
  width: number;
  height: number;
}

export interface UiShadow {
  /** Default black. */
  color?: ColorInput;
  /** `0..1`. Default 0.5. */
  opacity?: number;
  /** How far it softens, for a box. Default 12. */
  blur?: number;
  x?: number;
  /** Default 4. */
  y?: number;
}

export interface UiBox extends UiRect {
  /** None leaves the inside empty. */
  color?: ColorInput;
  /** `0..1`. Default 1. */
  opacity?: number;
  /** Corner rounding. A large number makes a pill or a circle. */
  radius?: number;
  /** A second color to blend to, downward unless `angle` (radians) says otherwise. */
  gradient?: { to: ColorInput; opacity?: number; angle?: number };
  /** A line just inside the edge. */
  border?: { width: number; color: ColorInput; opacity?: number };
  shadow?: UiShadow;
}

export interface UiImage extends UiRect {
  /** Multiplies the picture. Default white. */
  tint?: ColorInput;
  opacity?: number;
  radius?: number;
  /** Turns it about its middle, in radians clockwise. */
  angle?: number;
  /** The part of the texture to show, `[left, top, right, bottom]` in `0..1`. */
  source?: readonly [number, number, number, number];
}

export interface UiTextStyle {
  font: Font;
  /** Height in CSS pixels. Default 16. */
  size?: number;
  /** Break lines between words to fit this width. */
  maxWidth?: number;
  /** As a multiple of the size. Default 1.25. */
  lineHeight?: number;
}

export interface UiText extends UiTextStyle {
  /** The left edge, middle or right edge of the text, as `align` says. */
  x: number;
  /** The top of the first line. */
  y: number;
  color?: ColorInput;
  opacity?: number;
  align?: "left" | "center" | "right";
  /** A copy beneath, offset; `blur` is not used on text. */
  shadow?: UiShadow;
}

export interface UiSize {
  width: number;
  height: number;
}

export interface UiLoadOptions {
  /** Where the file's own references are, if it was not loaded from a URL. */
  baseUrl?: string | URL;
  /** Gets the files it refers to, in place of fetching them. */
  read?: ReadReference;
  /** Fonts to use in place of the engine's own, by the names the file uses. */
  fonts?: Partial<Record<BuiltInFont, Font>>;
}

/** What `set` changes about one node of a menu. */
export interface MenuNodeState {
  text?: string;
  /** A bar's fill, `0..1`. */
  value?: number;
  visible?: boolean;
  /** A named style of the file, laid over the node's own; `""` takes it off. */
  style?: string;
}

export type MenuActionHandler = (action: string, id: string) => void;

/**
 * A menu or panel from a `*.ui.json` file. While shown it is drawn every render
 * and its buttons answer to the mouse, keyboard and gamepad.
 */
export class Menu {
  #destroyed = false;
  #actions = new Set<MenuActionHandler>();
  #cancels = new Set<() => void>();

  /** @internal */
  constructor(
    private readonly core: Core,
    /** @internal */
    readonly id: number,
    private readonly forget: () => void,
    private readonly textures: Texture[],
  ) {}

  get destroyed(): boolean {
    return this.#destroyed;
  }

  get shown(): boolean {
    return !this.#destroyed && this.core.ui_menu_shown(this.id);
  }

  /**
   * Shows the menu above any already shown, its first button focused. It takes
   * input from the next frame on, so the key that opened it presses nothing.
   */
  show(): this {
    this.#check();
    this.core.ui_show_menu(this.id, true);
    return this;
  }

  hide(): this {
    if (!this.#destroyed) this.core.ui_show_menu(this.id, false);
    return this;
  }

  /** Changes the node with this `id`. */
  set(node: string, { text, value, visible, style }: MenuNodeState): this {
    this.#check();
    this.core.ui_set_menu_node(this.id, node, text, value, visible, style);
    return this;
  }

  /**
   * Where the node with this `id` was last drawn, or `null` if it was not. For
   * drawing something of your own in a space the file leaves for it.
   */
  rect(node: string): UiRect | null {
    this.#check();
    const found = this.core.ui_menu_rect(this.id, node);
    if (!found) return null;
    const [x, y, width, height] = found as unknown as [number, number, number, number];
    return { x, y, width, height };
  }

  /** The `id` of the button with the focus, if the menu has it. */
  get focused(): string | null {
    return this.#destroyed ? null : (this.core.ui_menu_focus(this.id) ?? null);
  }

  /** Gives the button with this `id` the focus. */
  focus(node: string): this {
    this.#check();
    this.core.ui_focus_menu(this.id, node);
    return this;
  }

  /** Calls `handler` when a button is pressed. Returns a function that stops it. */
  onAction(handler: MenuActionHandler): () => void {
    this.#actions.add(handler);
    return () => this.#actions.delete(handler);
  }

  /** Calls `handler` when B / Circle backs out of the menu. */
  onCancel(handler: () => void): () => void {
    this.#cancels.add(handler);
    return () => this.#cancels.delete(handler);
  }

  /** @internal */
  emit(cancel: boolean, action: string, id: string): void {
    if (cancel) for (const handler of [...this.#cancels]) handler();
    else for (const handler of [...this.#actions]) handler(action, id);
  }

  /** Removes the menu and frees its images. */
  destroy(): void {
    if (this.#destroyed) return;
    this.#destroyed = true;
    this.core.ui_remove_menu(this.id);
    for (const texture of this.textures) texture.destroy();
    this.forget();
  }

  #check(): void {
    if (this.#destroyed) throw new Error("The menu has been destroyed");
  }
}

const ALIGN = { left: 0, center: 1, right: 2 } as const;

const rgba = (color: ColorInput, opacity = 1) =>
  Float32Array.of(...parseColor(color), opacity);

const dropShadow = ({ color = "#000000", opacity = 0.5, blur = 12, x = 0, y = 4 }: UiShadow) =>
  Float32Array.of(...parseColor(color), opacity, blur, x, y);

/**
 * Boxes, images and text over the 3D view, drawn by the engine. Whatever is
 * drawn shows at the next render and is then forgotten, so draw it every frame,
 * in order from back to front.
 */
export class Ui {
  #menus = new Map<number, Menu>();
  #fonts = new Map<BuiltInFont, Promise<Font>>();
  #pointing = false;

  /** @internal */
  constructor(
    private readonly core: Core,
    private readonly canvas: HTMLCanvasElement,
    private readonly input: Input,
    private readonly createTexture: (picture: Blob) => Promise<Texture>,
    private readonly assertAlive: () => void,
  ) {}

  /**
   * Loads a menu file (`*.ui.json`) and the images it names. The menu starts
   * hidden.
   */
  async load(source: ModelSource, options: UiLoadOptions = {}): Promise<Menu> {
    const { bytes, url } = await read(source);
    const base = options.baseUrl ? new URL(options.baseUrl, document.baseURI) : url;
    const referred = referrer(base, options.read);
    this.assertAlive();
    const file = new UiDocument(bytes);
    // Each at its image's place in the document.
    const textures: (Texture | undefined)[] = [];
    try {
      const names = ["regular", "bold", "black"] as const;
      const fonts = await Promise.all(
        names.map((name) => options.fonts?.[name] ?? this.#builtIn(name)),
      );
      // Every one settled before any failure is thrown, so that none is leaked.
      const loading = file.images().map(async (uri, i) => {
        textures[i] = await this.createTexture(await referred(uri));
      });
      await Promise.allSettled(loading);
      await Promise.all(loading);
      this.assertAlive();
      const ordered = textures as Texture[];
      const id = this.core.ui_add_menu(
        file,
        Uint32Array.from(ordered, (texture) => texture.id),
        Uint32Array.from(fonts, (font) => font.id),
      );
      const menu = new Menu(this.core, id, () => this.#menus.delete(id), ordered);
      this.#menus.set(id, menu);
      return menu;
    } catch (error) {
      for (const texture of textures) texture?.destroy();
      throw error;
    } finally {
      file.free();
    }
  }

  #builtIn(name: BuiltInFont): Promise<Font> {
    let font = this.#fonts.get(name);
    if (!font) {
      font = this.loadFont(name);
      this.#fonts.set(name, font);
      font.catch(() => this.#fonts.delete(name));
    }
    return font;
  }

  /**
   * Draws the shown menus and handles their input, returning the handlers to
   * run once the frame is drawn.
   * @internal
   */
  update(): () => void {
    if (this.#menus.size === 0 && !this.#pointing) return () => {};
    this.#scale();
    // Reads the pad, which the core otherwise only has when a game asks.
    void this.input.gamepad.connected;
    const events = this.core.ui_update_menus(this.width, this.height);
    const pointing = this.core.ui_over_button();
    if (pointing !== this.#pointing) {
      this.#pointing = pointing;
      this.canvas.style.cursor = pointing ? "pointer" : "";
    }
    return () => {
      for (let i = 0; i < events.length; i += 4) {
        const menu = this.#menus.get(Number(events[i]));
        menu?.emit(events[i + 1] === "cancel", events[i + 2]!, events[i + 3]!);
      }
    };
  }

  /** The canvas's width in the CSS pixels everything is placed in. */
  get width(): number {
    return this.canvas.clientWidth;
  }

  get height(): number {
    return this.canvas.clientHeight;
  }

  /**
   * A font by name, one of the engine's own, or from a `.ttf` or `.otf` file
   * given as a URL, `Blob` or bytes.
   */
  async loadFont(source: BuiltInFont | ModelSource = "regular"): Promise<Font> {
    // Written out in full, so that bundlers carry the files along.
    const builtIn =
      source === "regular" ? new URL("../fonts/Poppins-Regular.ttf", import.meta.url)
      : source === "bold" ? new URL("../fonts/Poppins-Bold.ttf", import.meta.url)
      : source === "black" ? new URL("../fonts/Poppins-Black.ttf", import.meta.url)
      : null;
    const { bytes } = await read(builtIn ?? (source as ModelSource));
    return new Font(this.core, this.core.ui_add_font(bytes));
  }

  box(box: UiBox): this {
    this.#scale();
    const { x, y, width, height, color, opacity = 1, radius = 0 } = box;
    const { gradient, border, shadow } = box;
    const fill = color === undefined ? new Float32Array(4) : rgba(color, opacity);
    this.core.ui_box(
      x,
      y,
      width,
      height,
      fill,
      gradient && rgba(gradient.to, gradient.opacity ?? opacity),
      gradient?.angle ?? 0,
      radius,
      border && Float32Array.of(border.width, ...rgba(border.color, border.opacity)),
      shadow && dropShadow(shadow),
    );
    return this;
  }

  image(texture: Texture, image: UiImage): this {
    if (texture.destroyed) throw new Error("The texture has been destroyed");
    this.#scale();
    const { x, y, width, height, tint = "#ffffff", opacity = 1, radius = 0, angle = 0 } = image;
    const source = Float32Array.from(image.source ?? [0, 0, 1, 1]);
    this.core.ui_image(texture.id, x, y, width, height, source, rgba(tint, opacity), radius, angle);
    return this;
  }

  /** Draws text and returns the size it took. `\n` starts a new line. */
  text(content: string, style: UiText): UiSize {
    return this.#text(content, style, style.x);
  }

  /** The size text would take. */
  measure(content: string, style: UiTextStyle): UiSize {
    return this.#text(content, { ...style, x: 0, y: 0 }, undefined);
  }

  #text(content: string, style: UiText, x: number | undefined): UiSize {
    const { font, y, size = 16, maxWidth, lineHeight = 1.25 } = style;
    const { color = "#ffffff", opacity = 1, align = "left", shadow } = style;
    if (font.destroyed) throw new Error("The font has been destroyed");
    this.#scale();
    const [width, height] = this.core.ui_text(
      content,
      x,
      y,
      font.id,
      size,
      rgba(color, opacity),
      ALIGN[align],
      maxWidth,
      lineHeight,
      shadow && dropShadow({ y: 2, ...shadow }),
    ) as unknown as [number, number];
    return { width, height };
  }

  /** Text is rasterized for the screen's own pixels. */
  #scale(): void {
    this.core.ui_set_scale(this.canvas.width / Math.max(this.canvas.clientWidth, 1));
  }
}
