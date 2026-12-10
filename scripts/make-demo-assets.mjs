// Generates the demo's models: node scripts/make-demo-assets.mjs

import { mkdir, writeFile } from "node:fs/promises";
import { GltfBuilder, png } from "./gltf-writer.mjs";
import { robot } from "./robot.mjs";

/** Each demo keeps its own models. */
async function save(demo, file, bytes) {
  const folder = new URL(`../examples/${demo}/public/models/`, import.meta.url);
  await mkdir(folder, { recursive: true });
  await writeFile(new URL(file, folder), bytes);
}

// ----- crate: a textured box with normal and roughness maps ----------------

const SIZE = 128;
const BORDER = 15;
const clamp = (v) => Math.max(0, Math.min(SIZE - 1, v));
const noise = (x, y) => {
  const s = Math.sin(x * 12.9898 + y * 78.233) * 43758.5453;
  return s - Math.floor(s);
};

/** What the crate face is made of at a pixel. */
function face(x, y) {
  const edge = Math.min(x, y, SIZE - 1 - x, SIZE - 1 - y);
  const brace = Math.abs(x - (SIZE - 1 - y)) < 9;
  const nail = [
    [8, 8],
    [SIZE - 9, 8],
    [8, SIZE - 9],
    [SIZE - 9, SIZE - 9],
  ].some(([nx, ny]) => Math.hypot(x - nx, y - ny) < 3.2);
  const raised = edge < BORDER || brace;
  const gap = !raised && y % 25 < 2;
  return { edge, brace, nail, raised, gap };
}

function height(x, y) {
  const f = face(clamp(x), clamp(y));
  if (f.nail) return 4.5;
  if (f.raised) return 3 - (f.edge === BORDER - 1 ? 1.2 : 0);
  return f.gap ? -1.5 : 0;
}

const color = png(SIZE, SIZE, (x, y) => {
  const { nail, raised, gap } = face(x, y);
  if (nail) return [150, 152, 160, 255];
  const grain = noise(Math.floor(x / 11), Math.floor(y / 2)) * 26 + noise(x, y) * 10;
  const shade = (raised ? 1.08 : 0.92) * (gap ? 0.45 : 1);
  return [168 + grain, 112 + grain * 0.8, 60 + grain * 0.5, 255].map((v, i) =>
    i === 3 ? v : Math.min(255, v * shade),
  );
});

const normal = png(SIZE, SIZE, (x, y) => {
  // +Y of a glTF normal map points to the top of the image.
  const nx = -(height(x + 1, y) - height(x - 1, y)) * 0.35;
  const ny = -(height(x, y - 1) - height(x, y + 1)) * 0.35;
  const length = Math.hypot(nx, ny, 1);
  return [nx, ny, 1].map((v) => Math.round((v / length) * 127.5 + 127.5)).concat(255);
});

// Occlusion, roughness and metalness packed into red, green and blue.
const surface = png(SIZE, SIZE, (x, y) => {
  const { nail, gap } = face(x, y);
  return [gap ? 120 : 255, nail ? 90 : 215, nail ? 255 : 0, 255];
});

function boxData() {
  const faces = [
    [[1, 0, 0], [0, 0, -1], [0, 1, 0]],
    [[-1, 0, 0], [0, 0, 1], [0, 1, 0]],
    [[0, 1, 0], [1, 0, 0], [0, 0, -1]],
    [[0, -1, 0], [1, 0, 0], [0, 0, 1]],
    [[0, 0, 1], [1, 0, 0], [0, 1, 0]],
    [[0, 0, -1], [-1, 0, 0], [0, 1, 0]],
  ];
  const data = { positions: [], normals: [], uvs: [], indices: [] };
  faces.forEach(([n, u, v], f) => {
    for (const [s, t] of [[-1, -1], [1, -1], [1, 1], [-1, 1]]) {
      data.positions.push(...n.map((c, i) => (c + u[i] * s + v[i] * t) / 2));
      data.normals.push(...n);
      data.uvs.push((s + 1) / 2, (1 - t) / 2);
    }
    data.indices.push(...[0, 1, 2, 0, 2, 3].map((i) => f * 4 + i));
  });
  return data;
}

{
  const builder = new GltfBuilder();
  const surfaceTexture = builder.texture(surface);
  const material = builder.material({
    name: "wood",
    pbrMetallicRoughness: {
      baseColorTexture: { index: builder.texture(color) },
      metallicRoughnessTexture: { index: surfaceTexture },
    },
    normalTexture: { index: builder.texture(normal) },
    occlusionTexture: { index: surfaceTexture },
  });
  const mesh = builder.mesh([builder.primitive({ ...boxData(), material })]);
  builder.node({ name: "Crate", mesh });
  await save("orb-collector", "crate.glb", builder.glb());
  await save("courtyard", "crate.glb", builder.glb());
}

// ----- tree: flat shaded, vertex colored, with a node hierarchy ------------

/** Triangles of a capped frustum from `y0` to `y1`, without shared vertices. */
function frustum(y0, y1, bottom, top, segments, twist = 0) {
  const positions = [];
  const ring = (radius, y, j) => {
    const angle = (j / segments) * Math.PI * 2 + twist;
    return [Math.cos(angle) * radius, y, -Math.sin(angle) * radius];
  };
  for (let j = 0; j < segments; j++) {
    const [b0, b1] = [ring(bottom, y0, j), ring(bottom, y0, j + 1)];
    const [t0, t1] = [ring(top, y1, j), ring(top, y1, j + 1)];
    positions.push(...b0, ...b1, ...t1);
    if (top > 0) positions.push(...b0, ...t1, ...t0);
    positions.push(0, y0, 0, ...b1, ...b0);
  }
  return positions;
}

{
  const builder = new GltfBuilder();
  const bark = builder.material({
    name: "bark",
    pbrMetallicRoughness: {
      baseColorFactor: [0.16, 0.08, 0.035, 1],
      metallicFactor: 0,
      roughnessFactor: 0.95,
    },
  });
  const leaves = builder.material({
    name: "leaves",
    pbrMetallicRoughness: { metallicFactor: 0, roughnessFactor: 0.85 },
  });

  const trunk = builder.mesh([
    builder.primitive({ positions: frustum(0, 1.3, 0.32, 0.2, 7), material: bark }),
  ]);
  // Three stacked cones, lighter toward the top. Colors are linear.
  const tiers = [
    { y0: 0, y1: 1.6, radius: 1.35, color: [0.025, 0.15, 0.055] },
    { y0: 0.8, y1: 2.3, radius: 1.05, color: [0.045, 0.23, 0.07] },
    { y0: 1.6, y1: 2.9, radius: 0.75, color: [0.09, 0.32, 0.09] },
  ];
  const foliage = builder.mesh(
    tiers.map(({ y0, y1, radius, color }, i) => {
      const positions = frustum(y0, y1, radius, 0, 8, i * 0.4);
      const colors = Array.from({ length: positions.length / 3 }, () => [...color, 1]).flat();
      return builder.primitive({ positions, colors, material: leaves });
    }),
  );

  const trunkNode = builder.node({ name: "Trunk", mesh: trunk }, { root: false });
  const foliageNode = builder.node(
    { name: "Foliage", mesh: foliage, translation: [0, 1.1, 0] },
    { root: false },
  );
  builder.node({ name: "Tree", children: [trunkNode, foliageNode] });
  await save("orb-collector", "tree.glb", builder.glb());
  await save("courtyard", "tree.glb", builder.glb());
}

await save("character-animation", "robot.glb", robot());
await save("courtyard", "robot.glb", robot());

// ----- the courtyard's paving: flagstones with sunken joints ----------------

{
  const size = 256;
  const stones = 4; // along each side of the repeating tile
  const cell = size / stones;
  /** Which stone a pixel is on, and how far it is from that stone's edge. */
  const stone = (x, y) => {
    const row = Math.floor((((y % size) + size) % size) / cell);
    const shifted = (((x + (row % 2) * (cell / 2)) % size) + size) % size;
    const column = Math.floor(shifted / cell);
    const u = shifted - column * cell;
    const v = (((y % cell) + cell) % cell);
    return { row, column, edge: Math.min(u, v, cell - 1 - u, cell - 1 - v) };
  };
  const depth = (x, y) => Math.min(stone(x, y).edge, 4);
  const paving = png(size, size, (x, y) => {
    const { row, column, edge } = stone(x, y);
    const tone = 150 + noise(row + 3, column + 7) * 42 + noise(x, y) * 14;
    const shade = edge < 2 ? 0.55 : 1;
    return [tone * 1.04 * shade, tone * 0.98 * shade, tone * 0.9 * shade, 255].map((v, i) =>
      i === 3 ? v : Math.min(255, v),
    );
  });
  const bumps = png(size, size, (x, y) => {
    const nx = -(depth(x + 1, y) - depth(x - 1, y)) * 0.3;
    const ny = -(depth(x, y - 1) - depth(x, y + 1)) * 0.3;
    const length = Math.hypot(nx, ny, 1);
    return [nx, ny, 1].map((v) => Math.round((v / length) * 127.5 + 127.5)).concat(255);
  });
  const folder = new URL("../examples/courtyard/public/textures/", import.meta.url);
  await mkdir(folder, { recursive: true });
  await writeFile(new URL("paving.png", folder), paving);
  await writeFile(new URL("paving-normal.png", folder), bumps);
}


console.log("Wrote each demo's models to its public/models folder");
