import { Painting as CorePainting, type Engine as Core } from "../wasm/bruin_wasm.js";
import type { PixelData } from "./engine.js";
import type { Font } from "./ui.js";

export type PaintLineCap = "butt" | "round" | "square";
export type PaintLineJoin = "miter" | "round" | "bevel";
export type PaintStyle = string | PaintGradient;

const CAPS: PaintLineCap[] = ["butt", "round", "square"];
const JOINS: PaintLineJoin[] = ["miter", "round", "bevel"];
const ALIGNS = { left: 0, start: 0, center: 1, right: 2, end: 2 } as const;
const BASELINES = { alphabetic: 0, top: 1, middle: 2, bottom: 3 } as const;

/** A fill or line that changes color across the picture. */
export class PaintGradient {
  /** @internal */ readonly offsets: number[] = [];
  /** @internal */ readonly colors: string[] = [];

  /** @internal Use `painting.createLinearGradient` or `createRadialGradient`. */
  constructor(readonly line: number[]) {}

  /** `offset` is `0..1` along the gradient. */
  addColorStop(offset: number, color: string): void {
    if (!(offset >= 0 && offset <= 1)) throw new RangeError("A color stop is from 0 to 1");
    this.offsets.push(offset);
    this.colors.push(color);
  }
}

/** The settings that `save` keeps. The engine keeps its own beside them. */
interface Settings {
  fillStyle: PaintStyle;
  strokeStyle: PaintStyle;
  /** How many of a gradient's stops the engine has, to send later ones. */
  sentStops: [fill: number, stroke: number];
  lineWidth: number;
  lineCap: PaintLineCap;
  lineJoin: PaintLineJoin;
  lineDash: number[];
  shadowColor: string;
  shadowBlur: number;
  shadowOffsetX: number;
  shadowOffsetY: number;
  font: Font | null;
  fontSize: number;
  textAlign: keyof typeof ALIGNS;
  textBaseline: keyof typeof BASELINES;
}

/**
 * A picture painted with the calls of a 2D canvas, for textures a game makes
 * itself. The engine paints it, so it looks the same in the browser and
 * natively. Make one with `engine.createPainting`, pass it to
 * `engine.createTexture`, then `destroy()` it.
 *
 * Where it differs from a canvas: colors are `#rgb`, `#rrggbb` (with or
 * without alpha), `rgb()`, `rgba()`, `hsl()`, `hsla()` or `transparent`, and
 * others throw; `font` is one the engine has loaded, with `fontSize` beside it;
 * a radial gradient's circles share a middle.
 */
export class Painting {
  #raw: CorePainting | null;
  #saved: Settings[] = [];
  #now: Settings = {
    fillStyle: "#000000",
    strokeStyle: "#000000",
    sentStops: [0, 0],
    lineWidth: 1,
    lineCap: "butt",
    lineJoin: "miter",
    lineDash: [],
    shadowColor: "transparent",
    shadowBlur: 0,
    shadowOffsetX: 0,
    shadowOffsetY: 0,
    font: null,
    fontSize: 10,
    textAlign: "start",
    textBaseline: "alphabetic",
  };

  /** @internal */
  constructor(
    private readonly core: Core,
    readonly width: number,
    readonly height: number,
  ) {
    this.#raw = new CorePainting(width, height);
  }

  /** @internal The engine's painting. */
  get raw(): CorePainting {
    if (!this.#raw) throw new Error("This painting has been destroyed");
    return this.#raw;
  }

  get destroyed(): boolean {
    return this.#raw === null;
  }

  /** Frees the picture. Textures made from it keep their pixels. */
  destroy(): void {
    this.#raw?.free();
    this.#raw = null;
  }

  // ----- settings ----------------------------------------------------------

  get fillStyle(): PaintStyle {
    return this.#now.fillStyle;
  }
  set fillStyle(style: PaintStyle) {
    this.#style(0, style);
  }

  get strokeStyle(): PaintStyle {
    return this.#now.strokeStyle;
  }
  set strokeStyle(style: PaintStyle) {
    this.#style(1, style);
  }

  get lineWidth(): number {
    return this.#now.lineWidth;
  }
  set lineWidth(width: number) {
    if (!(width > 0 && Number.isFinite(width))) return;
    this.#now.lineWidth = width;
    this.#line();
  }

  get lineCap(): PaintLineCap {
    return this.#now.lineCap;
  }
  set lineCap(cap: PaintLineCap) {
    this.#now.lineCap = cap;
    this.#line();
  }

  get lineJoin(): PaintLineJoin {
    return this.#now.lineJoin;
  }
  set lineJoin(join: PaintLineJoin) {
    this.#now.lineJoin = join;
    this.#line();
  }

  /** Lengths of dash and gap in turn; `[]` for a solid line. */
  setLineDash(lengths: number[]): void {
    if (!lengths.every((length) => length >= 0 && Number.isFinite(length))) return;
    this.#now.lineDash = [...lengths];
    this.raw.dash(new Float32Array(lengths));
  }

  getLineDash(): number[] {
    return [...this.#now.lineDash];
  }

  get shadowColor(): string {
    return this.#now.shadowColor;
  }
  set shadowColor(color: string) {
    this.#shadow({ shadowColor: color });
  }

  /** In the picture's pixels, whatever the transform, as are the offsets. */
  get shadowBlur(): number {
    return this.#now.shadowBlur;
  }
  set shadowBlur(blur: number) {
    if (blur >= 0 && Number.isFinite(blur)) this.#shadow({ shadowBlur: blur });
  }

  get shadowOffsetX(): number {
    return this.#now.shadowOffsetX;
  }
  set shadowOffsetX(offset: number) {
    if (Number.isFinite(offset)) this.#shadow({ shadowOffsetX: offset });
  }

  get shadowOffsetY(): number {
    return this.#now.shadowOffsetY;
  }
  set shadowOffsetY(offset: number) {
    if (Number.isFinite(offset)) this.#shadow({ shadowOffsetY: offset });
  }

  /** A font from `engine.ui.loadFont`, needed before painting text. */
  get font(): Font | null {
    return this.#now.font;
  }
  set font(font: Font | null) {
    this.#now.font = font;
    this.#font();
  }

  /** In pixels, before the transform. */
  get fontSize(): number {
    return this.#now.fontSize;
  }
  set fontSize(size: number) {
    if (!(size > 0 && Number.isFinite(size))) return;
    this.#now.fontSize = size;
    this.#font();
  }

  get textAlign(): keyof typeof ALIGNS {
    return this.#now.textAlign;
  }
  set textAlign(align: keyof typeof ALIGNS) {
    this.#now.textAlign = align;
    this.#placing();
  }

  get textBaseline(): keyof typeof BASELINES {
    return this.#now.textBaseline;
  }
  set textBaseline(baseline: keyof typeof BASELINES) {
    this.#now.textBaseline = baseline;
    this.#placing();
  }

  // ----- gradients ---------------------------------------------------------

  createLinearGradient(x0: number, y0: number, x1: number, y1: number): PaintGradient {
    return new PaintGradient([x0, y0, x1, y1]);
  }

  /** The circles must share a middle, the second the larger. */
  createRadialGradient(
    x0: number,
    y0: number,
    r0: number,
    x1: number,
    y1: number,
    r1: number,
  ): PaintGradient {
    return new PaintGradient([x0, y0, r0, x1, y1, r1]);
  }

  // ----- transform ---------------------------------------------------------

  save(): void {
    this.raw.save();
    this.#saved.push({ ...this.#now, sentStops: [...this.#now.sentStops] });
  }

  restore(): void {
    const settings = this.#saved.pop();
    if (!settings) return;
    this.raw.restore();
    this.#now = settings;
  }

  translate(x: number, y: number): void {
    this.raw.translate(x, y);
  }

  scale(x: number, y: number): void {
    this.raw.scale(x, y);
  }

  /** Clockwise, in radians. */
  rotate(angle: number): void {
    this.raw.rotate(angle);
  }

  setTransform(a: number, b: number, c: number, d: number, e: number, f: number): void {
    this.raw.set_transform(a, b, c, d, e, f);
  }

  resetTransform(): void {
    this.raw.set_transform(1, 0, 0, 1, 0, 0);
  }

  // ----- paths -------------------------------------------------------------

  beginPath(): void {
    this.raw.begin_path();
  }

  moveTo(x: number, y: number): void {
    this.raw.move_to(x, y);
  }

  lineTo(x: number, y: number): void {
    this.raw.line_to(x, y);
  }

  closePath(): void {
    this.raw.close_path();
  }

  arc(
    x: number,
    y: number,
    radius: number,
    startAngle: number,
    endAngle: number,
    counterclockwise = false,
  ): void {
    this.raw.arc(x, y, radius, startAngle, endAngle, counterclockwise);
  }

  rect(x: number, y: number, width: number, height: number): void {
    this.moveTo(x, y);
    this.lineTo(x + width, y);
    this.lineTo(x + width, y + height);
    this.lineTo(x, y + height);
    this.closePath();
    this.moveTo(x, y);
  }

  fill(): void {
    this.#gradient(0);
    this.raw.fill();
  }

  stroke(): void {
    this.#gradient(1);
    this.raw.stroke();
  }

  /** Paints only inside the path from here on, until `restore`. */
  clip(): void {
    this.raw.clip();
  }

  fillRect(x: number, y: number, width: number, height: number): void {
    this.#gradient(0);
    this.raw.fill_rect(x, y, width, height);
  }

  strokeRect(x: number, y: number, width: number, height: number): void {
    this.#gradient(1);
    this.raw.stroke_rect(x, y, width, height);
  }

  clearRect(x: number, y: number, width: number, height: number): void {
    this.raw.clear_rect(x, y, width, height);
  }

  // ----- text and pictures -------------------------------------------------

  /** One line of text, in the fill style. */
  fillText(text: string, x: number, y: number): void {
    this.#gradient(0);
    this.raw.fill_text(text, x, y);
  }

  measureText(text: string): { width: number } {
    return { width: this.raw.measure_text(text) };
  }

  /** Draws another painting, or part of one, as a canvas's `drawImage` does. */
  drawImage(source: Painting, x: number, y: number, width?: number, height?: number): void;
  drawImage(
    source: Painting,
    sx: number,
    sy: number,
    sw: number,
    sh: number,
    x: number,
    y: number,
    width: number,
    height: number,
  ): void;
  drawImage(source: Painting, ...at: (number | undefined)[]): void {
    if (source === this) throw new Error("A painting cannot be drawn onto itself");
    const [sx, sy, sw, sh, x, y, width, height] = (
      at.length > 4 ? at
      : [0, 0, source.width, source.height, at[0], at[1],
         at[2] ?? source.width, at[3] ?? source.height]
    ) as number[];
    this.raw.draw(source.raw, sx!, sy!, sw!, sh!, x!, y!, width!, height!);
  }

  /** Replaces pixels, ignoring the transform and the clip. `ImageData` works. */
  putImageData({ width, height, data }: PixelData, x: number, y: number): void {
    const bytes = new Uint8Array(data.buffer, data.byteOffset, data.byteLength);
    this.raw.put_pixels(bytes, width, height, x, y);
  }

  /** A copy of the whole picture, RGBA from the top row. */
  getImageData(): { width: number; height: number; data: Uint8Array } {
    return { width: this.width, height: this.height, data: this.raw.pixels() };
  }

  // ----- sending settings --------------------------------------------------

  /** `which` is 0 for the fill and 1 for the line. */
  #style(which: 0 | 1, style: PaintStyle): void {
    if (typeof style === "string") this.raw.color(which === 1, style);
    this.#now[which === 0 ? "fillStyle" : "strokeStyle"] = style;
    this.#now.sentStops[which] = 0;
  }

  /** A gradient is sent when first painted with, as stops may follow it. */
  #gradient(which: 0 | 1): void {
    const style = which === 0 ? this.#now.fillStyle : this.#now.strokeStyle;
    if (typeof style === "string") return;
    if (this.#now.sentStops[which] === style.offsets.length && style.offsets.length > 0) return;
    this.raw.gradient(
      which === 1,
      new Float32Array(style.line),
      new Float32Array(style.offsets),
      style.colors,
    );
    this.#now.sentStops[which] = style.offsets.length;
  }

  #line(): void {
    const { lineWidth, lineCap, lineJoin } = this.#now;
    this.raw.line(lineWidth, CAPS.indexOf(lineCap), JOINS.indexOf(lineJoin));
  }

  #shadow(change: Partial<Settings>): void {
    const next = { ...this.#now, ...change };
    this.raw.shadow(next.shadowColor, next.shadowBlur, next.shadowOffsetX, next.shadowOffsetY);
    this.#now = next;
  }

  #font(): void {
    const { font, fontSize } = this.#now;
    if (!font) return;
    if (font.destroyed) throw new Error("That font has been destroyed");
    this.raw.font(this.core, font.id, fontSize);
  }

  #placing(): void {
    const { textAlign, textBaseline } = this.#now;
    this.raw.text_placing(ALIGNS[textAlign], BASELINES[textBaseline]);
  }
}
