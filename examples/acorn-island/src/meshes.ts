/** Geometry for the island's plants, rocks and props. */
import { vec3, type Engine, type Mesh, type Vec3 } from "game-engine";
import { fbm, mix, smooth } from "./noise";

/** Collects triangles for `engine.createMesh`. */
export class MeshBuilder {
  readonly positions: number[] = [];
  readonly normals: number[] = [];
  readonly uvs: number[] = [];
  readonly colors: number[] = [];
  readonly indices: number[] = [];

  get vertices(): number {
    return this.positions.length / 3;
  }

  /** Returns the new vertex's index. */
  vertex(position: Vec3, color?: [number, number, number, number], uv?: [number, number]): number {
    this.positions.push(...position);
    if (color) this.colors.push(...color);
    if (uv) this.uvs.push(...uv);
    return this.vertices - 1;
  }

  triangle(a: number, b: number, c: number): void {
    this.indices.push(a, b, c);
  }

  build(engine: Engine, colorSpace: "srgb" | "linear" = "srgb"): Mesh {
    return engine.createMesh({
      positions: this.positions,
      normals: this.normals,
      uvs: this.uvs,
      colors: this.colors,
      colorSpace,
      indices: this.indices,
    });
  }
}

/** A sphere of evenly sized triangles. */
function icosphere(detail: number): { points: Vec3[]; faces: [number, number, number][] } {
  const t = (1 + Math.sqrt(5)) / 2;
  const unit = (v: Vec3): Vec3 => {
    const length = Math.hypot(...v);
    return [v[0] / length, v[1] / length, v[2] / length];
  };
  const points: Vec3[] = (
    [
      [-1, t, 0], [1, t, 0], [-1, -t, 0], [1, -t, 0],
      [0, -1, t], [0, 1, t], [0, -1, -t], [0, 1, -t],
      [t, 0, -1], [t, 0, 1], [-t, 0, -1], [-t, 0, 1],
    ] as Vec3[]
  ).map(unit);
  let faces: [number, number, number][] = [
    [0, 11, 5], [0, 5, 1], [0, 1, 7], [0, 7, 10], [0, 10, 11],
    [1, 5, 9], [5, 11, 4], [11, 10, 2], [10, 7, 6], [7, 1, 8],
    [3, 9, 4], [3, 4, 2], [3, 2, 6], [3, 6, 8], [3, 8, 9],
    [4, 9, 5], [2, 4, 11], [6, 2, 10], [8, 6, 7], [9, 8, 1],
  ];
  for (let step = 0; step < detail; step++) {
    const middles = new Map<string, number>();
    const middle = (a: number, b: number) => {
      const key = a < b ? `${a},${b}` : `${b},${a}`;
      let index = middles.get(key);
      if (index === undefined) {
        const [p, q] = [points[a]!, points[b]!];
        index = points.push(unit([p[0] + q[0], p[1] + q[1], p[2] + q[2]])) - 1;
        middles.set(key, index);
      }
      return index;
    };
    faces = faces.flatMap(([a, b, c]): [number, number, number][] => {
      const [ab, bc, ca] = [middle(a, b), middle(b, c), middle(c, a)];
      return [[a, ab, ca], [b, bc, ab], [c, ca, bc], [ab, bc, ca]];
    });
  }
  return { points, faces };
}

export interface Lump {
  center: Vec3;
  radii: Vec3;
}

/** Noisy ellipsoids: boulders, or the clumps of a tree's crown. */
export function lumps(
  engine: Engine,
  shapes: Lump[],
  {
    roughness,
    seed,
    detail = 3,
    color,
  }: {
    roughness: number;
    seed: number;
    detail?: number;
    color?: (position: Vec3) => [number, number, number, number];
  },
): Mesh {
  const builder = new MeshBuilder();
  const sphere = icosphere(detail);
  for (const [n, { center, radii }] of shapes.entries()) {
    const points = sphere.points.map(([x, y, z]): Vec3 => {
      const bump = fbm(x * 2.3 + n * 5, y * 2.3 + z * 1.7, 3, 0, seed) - 0.5;
      const swell = 1 + bump * roughness;
      return [
        center[0] + x * radii[0] * swell,
        center[1] + y * radii[1] * swell,
        center[2] + z * radii[2] * swell,
      ];
    });
    // Smooth normals, shared by every copy of a point.
    const normals = points.map((): Vec3 => [0, 0, 0]);
    for (const face of sphere.faces) {
      const [a, b, c] = face.map((i) => points[i]!) as [Vec3, Vec3, Vec3];
      const normal = vec3.cross(vec3.sub(b, a), vec3.sub(c, a));
      for (const i of face) normals[i] = vec3.add(normals[i]!, normal);
    }
    for (const face of sphere.faces) {
      // Each triangle is textured from whichever side it faces most, so that
      // nothing is stretched.
      const facing = face.reduce((sum, i) => vec3.add(sum, sphere.points[i]!), [0, 0, 0] as Vec3);
      const size = facing.map(Math.abs);
      const axis = size.indexOf(Math.max(...size));
      const [u, v] = [axis === 0 ? 2 : 0, axis === 1 ? 2 : 1];
      const ids = face.map((i) => {
        const p = points[i]!;
        builder.normals.push(...vec3.normalize(normals[i]!));
        return builder.vertex(p, color?.(p), [p[u]! * 0.45, -p[v]! * 0.45]);
      });
      builder.triangle(ids[0]!, ids[1]!, ids[2]!);
    }
  }
  return builder.build(engine);
}

/** The dome and underside of a mushroom cap, with its rim at y = 0. */
export function mushroomCap(engine: Engine, radius: number, height: number): Mesh {
  const builder = new MeshBuilder();
  const segments = 28;
  // (distance from the axis, height) from the apex round to the stem.
  const profile: [number, number][] = [];
  for (let i = 0; i <= 8; i++) {
    const a = (i / 8) * (Math.PI / 2);
    profile.push([Math.sin(a) * radius * (i === 8 ? 1.04 : 1), Math.cos(a) * height]);
  }
  profile.push([radius * 0.92, -0.14], [radius * 0.3, 0.05]);
  profile.forEach(([r, y], i) => {
    for (let j = 0; j <= segments; j++) {
      const a = (j / segments) * Math.PI * 2;
      const underside = i > 8 ? 0.75 : 1;
      builder.vertex(
        [Math.cos(a) * r, y, -Math.sin(a) * r],
        [underside, underside, i > 8 ? 0.85 : 1, 1],
        [(j / segments) * 3, i / 7],
      );
    }
  });
  const row = segments + 1;
  for (let i = 0; i < profile.length - 1; i++) {
    for (let j = 0; j < segments; j++) {
      const a = i * row + j;
      if (i > 0) builder.triangle(a, a + row, a + 1);
      builder.triangle(a + 1, a + row, a + row + 1);
    }
  }
  return builder.build(engine);
}

/** A chunk of land floating in the sky, for the terrain material. */
export function floatingRock(engine: Engine, radius: number, depth: number): Mesh {
  const builder = new MeshBuilder();
  const segments = 30;
  // (radius, height, surface weights) from the middle of the top downward.
  const rings: [number, number, [number, number, number, number]][] = [
    [0.01, 0, [1, 0, 0, 0]],
    [0.45, 0, [0.7, 0, 0, 0.3]],
    [0.8, 0, [1, 0, 0, 0]],
    [1, -0.05, [1, 0, 0, 0]],
    [1.04, -0.35, [0, 1, 0, 0]],
    [0.82, -0.9, [0, 1, 0, 0]],
    [0.55, -depth * 0.55, [0, 1, 0, 0]],
    [0.25, -depth * 0.82, [0, 1, 0, 0]],
    [0.01, -depth, [0, 1, 0, 0]],
  ];
  rings.forEach(([r, y, weights], i) => {
    for (let j = 0; j <= segments; j++) {
      const a = ((j % segments) / segments) * Math.PI * 2;
      const ragged = i < 3 ? 0 : (fbm(Math.cos(a) * 3 + i, Math.sin(a) * 3, 3, 0, 63) - 0.5) * 0.35;
      builder.vertex(
        [Math.cos(a) * radius * r * (1 + ragged), y, -Math.sin(a) * radius * r * (1 + ragged)],
        weights,
      );
    }
  });
  const row = segments + 1;
  for (let i = 0; i < rings.length - 1; i++) {
    for (let j = 0; j < segments; j++) {
      const a = i * row + j;
      if (i > 0) builder.triangle(a, a + row, a + 1);
      if (i < rings.length - 2) builder.triangle(a + 1, a + row, a + row + 1);
    }
  }
  return builder.build(engine, "linear");
}

/** One blade of grass, as foliage: vertex alpha is how freely it sways. */
export function blade(
  builder: MeshBuilder,
  root: Vec3,
  height: number,
  width: number,
  facing: number,
  lean: number,
  base: Vec3,
  tip: Vec3,
): void {
  const side: Vec3 = [Math.cos(facing) * width, 0, -Math.sin(facing) * width];
  const bend: Vec3 = [Math.sin(facing) * lean, 0, Math.cos(facing) * lean];
  const at = (t: number, across: number, bent: number): number => {
    const color: [number, number, number, number] = [
      mix(base[0], tip[0], t),
      mix(base[1], tip[1], t),
      mix(base[2], tip[2], t),
      smooth(0, 1, t) * Math.min(1, height * 1.8),
    ];
    const index = builder.vertex(
      [
        root[0] + side[0] * across + bend[0] * bent,
        root[1] + height * t,
        root[2] + side[2] * across + bend[2] * bent,
      ],
      color,
    );
    builder.normals.push(bend[0] * 0.5, 1, bend[2] * 0.5);
    return index;
  };
  const a = at(0, -1, 0);
  const b = at(0, 1, 0);
  const c = at(0.55, -0.65, 0.35);
  const d = at(0.55, 0.65, 0.35);
  const e = at(1, 0, 1);
  builder.triangle(a, b, d);
  builder.triangle(a, d, c);
  builder.triangle(c, d, e);
}

/** A flower head on a stem. */
export function flower(builder: MeshBuilder, root: Vec3, height: number, petal: Vec3): void {
  blade(builder, root, height, 0.018, root[0] * 7, 0.03, [0.2, 0.45, 0.12], [0.35, 0.6, 0.18]);
  const center: Vec3 = [
    root[0] + Math.sin(root[0] * 7) * 0.03,
    root[1] + height,
    root[2] + Math.cos(root[0] * 7) * 0.03,
  ];
  const add = (dx: number, dy: number, dz: number, color: Vec3) => {
    const index = builder.vertex(
      [center[0] + dx, center[1] + dy, center[2] + dz],
      [color[0], color[1], color[2], Math.min(1, height * 1.8)],
    );
    builder.normals.push(0, 1, 0);
    return index;
  };
  for (let i = 0; i < 5; i++) {
    const a = (i / 5) * Math.PI * 2 + root[2];
    const point = (angle: number, r: number, y: number) =>
      add(Math.cos(angle) * r, y, -Math.sin(angle) * r, petal);
    const middle = add(0, 0.005, 0, petal);
    const left = point(a - 0.42, 0.075, 0.022);
    const far = point(a, 0.115, 0.03);
    const right = point(a + 0.42, 0.075, 0.022);
    builder.triangle(middle, left, far);
    builder.triangle(middle, far, right);
  }
  const gold: Vec3 = [1, 0.78, 0.12];
  const top = add(0, 0.05, 0, gold);
  const ring = [0, 1, 2, 3, 4, 5].map((i) =>
    add(Math.cos((i / 6) * Math.PI * 2) * 0.035, 0.018, -Math.sin((i / 6) * Math.PI * 2) * 0.035, gold),
  );
  ring.forEach((v, i) => builder.triangle(top, v, ring[(i + 1) % 6]!));
}
