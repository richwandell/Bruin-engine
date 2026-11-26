/** Seamlessly tiling textures, painted when the game starts. */
import type { Engine, Texture } from "game-engine";
import { clamp, fbm, mix, noise, random, smooth } from "./noise";

const SIZE = 512;
type Color = [number, number, number];

const blend = (a: Color, b: Color, t: number): Color => [
  mix(a[0], b[0], t),
  mix(a[1], b[1], t),
  mix(a[2], b[2], t),
];

class Canvas {
  readonly data = new Uint8Array(SIZE * SIZE * 4).fill(255);

  /** Fills every pixel from texture coordinates in `0..1`. */
  fill(shade: (u: number, v: number) => Color): this {
    for (let y = 0; y < SIZE; y++) {
      for (let x = 0; x < SIZE; x++) this.set(x, y, shade(x / SIZE, y / SIZE));
    }
    return this;
  }

  /** Writes a pixel, wrapping around the edges. */
  set(x: number, y: number, [r, g, b]: Color, alpha = 1): void {
    const i = (((Math.round(y) + SIZE) % SIZE) * SIZE + ((Math.round(x) + SIZE) % SIZE)) * 4;
    const d = this.data;
    d[i] = mix(d[i]!, clamp(r, 0, 255), alpha);
    d[i + 1] = mix(d[i + 1]!, clamp(g, 0, 255), alpha);
    d[i + 2] = mix(d[i + 2]!, clamp(b, 0, 255), alpha);
  }

  /** A soft edged ellipse, lit from the top. */
  spot(x: number, y: number, rx: number, ry: number, angle: number, color: Color): void {
    const cos = Math.cos(angle);
    const sin = Math.sin(angle);
    const reach = Math.ceil(Math.max(rx, ry));
    for (let dy = -reach; dy <= reach; dy++) {
      for (let dx = -reach; dx <= reach; dx++) {
        const u = (dx * cos + dy * sin) / rx;
        const v = (-dx * sin + dy * cos) / ry;
        const d = u * u + v * v;
        if (d > 1) continue;
        const light = 1 - (dy / reach) * 0.18;
        this.set(
          x + dx,
          y + dy,
          [color[0] * light, color[1] * light, color[2] * light],
          smooth(1, 0.65, d),
        );
      }
    }
  }
}

function grass(): Canvas {
  const canvas = new Canvas().fill((u, v) => {
    const broad = fbm(u * 6, v * 6, 4, 6, 1);
    return blend([58, 118, 34], [104, 166, 48], smooth(0.25, 0.75, broad));
  });
  const next = random(2);
  // Thousands of short blades, brighter toward the tip.
  for (let i = 0; i < 5200; i++) {
    const x = next() * SIZE;
    const y = next() * SIZE;
    const length = 6 + next() * 13;
    const lean = (next() - 0.5) * 0.9;
    const tone = next();
    const base = blend([54, 108, 28], [96, 150, 40], tone);
    const tip = blend([120, 180, 55], [190, 214, 90], tone * tone);
    for (let t = 0; t < length; t++) {
      const f = t / length;
      const color = blend(base, tip, f);
      canvas.set(x + lean * t, y - t, color, 0.9);
      if (f < 0.55) canvas.set(x + lean * t + 1, y - t, color, 0.6);
    }
  }
  return canvas;
}

function rock(): Canvas {
  return new Canvas().fill((u, v) => {
    const warp = fbm(u * 4, v * 4, 3, 4, 5);
    // Horizontal strata, which read as layers on cliff faces.
    const strata = noise(v * 12 + warp * 3, u * 2, 12, 6);
    const grain = fbm(u * 24, v * 24, 3, 24, 7);
    const crack = Math.abs(fbm(u * 5 + warp, v * 9 + warp, 4, 0, 8) - 0.5);
    let color = blend([112, 98, 84], [176, 160, 138], smooth(0.2, 0.8, strata));
    color = blend(color, [139, 134, 126], smooth(0.35, 0.75, warp));
    const shade = 0.8 + grain * 0.42 - smooth(0.035, 0.0, crack) * 0.32;
    return [color[0] * shade, color[1] * shade, color[2] * shade];
  });
}

function sand(): Canvas {
  return new Canvas().fill((u, v) => {
    const broad = fbm(u * 5, v * 5, 3, 5, 11);
    const ripple = Math.sin((v * 22 + fbm(u * 4, v * 4, 3, 4, 12) * 5) * Math.PI * 2);
    const grain = noise(u * 256, v * 256, 256, 13);
    const color = blend([214, 184, 128], [240, 217, 164], broad);
    const shade = 0.93 + ripple * 0.035 + grain * 0.14;
    return [color[0] * shade, color[1] * shade, color[2] * shade];
  });
}

function dirt(): Canvas {
  const canvas = new Canvas().fill((u, v) => {
    const broad = fbm(u * 7, v * 7, 4, 7, 17);
    const grain = noise(u * 128, v * 128, 128, 18);
    const color = blend([128, 88, 52], [184, 140, 90], broad);
    const shade = 0.88 + grain * 0.24;
    return [color[0] * shade, color[1] * shade, color[2] * shade];
  });
  const next = random(19);
  for (let i = 0; i < 520; i++) {
    const radius = 1.5 + next() ** 3 * 9;
    const tone = blend([135, 112, 90], [205, 186, 158], next());
    canvas.spot(next() * SIZE, next() * SIZE, radius, radius * 0.7, next() * 3, tone);
  }
  return canvas;
}

function wood(): Canvas {
  return new Canvas().fill((u, v) => {
    const plank = Math.floor(v * 4);
    const grain = fbm(u * 3 + plank * 7, v * 40, 4, 0, 23);
    const rings = Math.sin((v * 90 + fbm(u * 2, v * 8, 3, 0, 24) * 14) * 1.3);
    const gap = smooth(0.05, 0.0, Math.min((v * 4) % 1, 1 - ((v * 4) % 1)));
    const color = blend([132, 88, 48], [190, 138, 82], grain);
    const shade = (0.94 + rings * 0.07) * (1 - gap * 0.55) * (0.9 + (plank % 2) * 0.14);
    return [color[0] * shade, color[1] * shade, color[2] * shade];
  });
}

function bark(): Canvas {
  return new Canvas().fill((u, v) => {
    const warp = fbm(u * 6, v * 3, 3, 0, 29);
    const ridge = Math.abs(noise(u * 16 + warp * 2.5, v * 4, 16, 30) - 0.5) * 2;
    const grain = fbm(u * 32, v * 32, 3, 32, 31);
    const color = blend([54, 36, 24], [138, 102, 70], smooth(0.05, 0.75, ridge));
    const shade = 0.8 + grain * 0.4;
    return [color[0] * shade, color[1] * shade, color[2] * shade];
  });
}

function leaves(): Canvas {
  const canvas = new Canvas().fill((u, v) =>
    blend([30, 82, 24], [52, 112, 30], fbm(u * 8, v * 8, 3, 8, 37)),
  );
  const next = random(38);
  const COUNT = 2600;
  for (let i = 0; i < COUNT; i++) {
    const x = next() * SIZE;
    const y = next() * SIZE;
    const angle = next() * Math.PI;
    const tone = blend([46, 112, 28], [150, 194, 60], (i / COUNT) * (0.4 + next() * 0.6));
    canvas.spot(x, y, 9 + next() * 7, 4.5 + next() * 3.5, angle, tone);
  }
  return canvas;
}

function mushroom(): Canvas {
  const canvas = new Canvas().fill((u, v) => {
    const grain = fbm(u * 16, v * 16, 3, 16, 41);
    return [214 + grain * 30, 40 + grain * 24, 34 + grain * 16];
  });
  const next = random(42);
  for (let i = 0; i < 38; i++) {
    const radius = 14 + next() * 24;
    canvas.spot(next() * SIZE, next() * SIZE, radius, radius, 0, [255, 244, 224]);
  }
  return canvas;
}

export interface Textures {
  grass: Texture;
  rock: Texture;
  sand: Texture;
  dirt: Texture;
  wood: Texture;
  bark: Texture;
  leaves: Texture;
  mushroom: Texture;
}

export function createTextures(engine: Engine): Textures {
  const upload = (canvas: Canvas) =>
    engine.createTexture({ width: SIZE, height: SIZE, data: canvas.data });
  return {
    grass: upload(grass()),
    rock: upload(rock()),
    sand: upload(sand()),
    dirt: upload(dirt()),
    wood: upload(wood()),
    bark: upload(bark()),
    leaves: upload(leaves()),
    mushroom: upload(mushroom()),
  };
}
