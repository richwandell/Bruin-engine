// The Acorn Island hero: a squirrel facing +Z, about 1.1 units tall. Its body is
// one smooth surface meshed from blended shapes, skinned to a skeleton with
// ears and a five part tail.

import { GltfBuilder } from "./gltf-writer.mjs";

const { sin, cos, min, max, abs, exp, sqrt, hypot, floor, ceil, PI } = Math;

// ----- vectors ---------------------------------------------------------------

const add = (a, b) => [a[0] + b[0], a[1] + b[1], a[2] + b[2]];
const sub = (a, b) => [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
const scale = (a, s) => [a[0] * s, a[1] * s, a[2] * s];
const dot = (a, b) => a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
const cross = (a, b) => [
  a[1] * b[2] - a[2] * b[1],
  a[2] * b[0] - a[0] * b[2],
  a[0] * b[1] - a[1] * b[0],
];
const length = (a) => hypot(a[0], a[1], a[2]);
const normalize = (a) => scale(a, 1 / (length(a) || 1));
const clamp = (v, lo = 0, hi = 1) => max(lo, min(hi, v));
const mix = (a, b, t) => a + (b - a) * t;
const mix3 = (a, b, t) => [mix(a[0], b[0], t), mix(a[1], b[1], t), mix(a[2], b[2], t)];
const smooth = (lo, hi, v) => {
  const t = clamp((v - lo) / (hi - lo));
  return t * t * (3 - 2 * t);
};

// ----- skeleton --------------------------------------------------------------

const sides = [
  ["Left", 1],
  ["Right", -1],
];

/** name, parent and bind position. The squirrel's left is +X. */
const BONES = [
  ["Hips", null, [0, 0.3, -0.01]],
  ["Spine", "Hips", [0, 0.41, 0]],
  ["Chest", "Spine", [0, 0.52, 0.01]],
  ["Neck", "Chest", [0, 0.62, 0.03]],
  ["Head", "Neck", [0, 0.68, 0.04]],
  ...sides.flatMap(([side, x]) => [
    [`${side}Ear`, "Head", [0.12 * x, 0.92, 0.02]],
    [`${side}Arm`, "Chest", [0.12 * x, 0.54, 0.03]],
    [`${side}ForeArm`, `${side}Arm`, [0.225 * x, 0.455, 0.055]],
    [`${side}Hand`, `${side}ForeArm`, [0.28 * x, 0.365, 0.095]],
    [`${side}UpLeg`, "Hips", [0.1 * x, 0.29, 0]],
    [`${side}Leg`, `${side}UpLeg`, [0.135 * x, 0.18, 0.075]],
    [`${side}Foot`, `${side}Leg`, [0.135 * x, 0.07, 0]],
  ]),
  ["Tail1", "Hips", [0, 0.27, -0.13]],
  ["Tail2", "Tail1", [0, 0.31, -0.3]],
  ["Tail3", "Tail2", [0, 0.47, -0.42]],
  ["Tail4", "Tail3", [0, 0.68, -0.45]],
  ["Tail5", "Tail4", [0, 0.88, -0.38]],
];
const index = (name) => BONES.findIndex(([n]) => n === name);
const bind = (name) => BONES[index(name)][2];

// ----- colors ----------------------------------------------------------------

const toLinear = (c) => (c <= 0.04045 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4);
const rgb = (hex) => [(hex >> 16) & 255, (hex >> 8) & 255, hex & 255].map((v) => v / 255);

const FUR = rgb(0xc8692c);
const FUR_DARK = rgb(0x8c421c);
const CREAM = rgb(0xfbe6c4);
const PINK = rgb(0xe8978a);
const PAW = rgb(0x6e3618);
const TAIL_TIP = rgb(0xf0b06a);

function noise3(x, y, z) {
  const hash = (i, j, k) => {
    const s = sin(i * 127.1 + j * 311.7 + k * 74.7) * 43758.5453;
    return s - floor(s);
  };
  const [i, j, k] = [floor(x), floor(y), floor(z)];
  const [fx, fy, fz] = [x - i, y - j, z - k].map((f) => f * f * (3 - 2 * f));
  const at = (dz) =>
    mix(
      mix(hash(i, j, k + dz), hash(i + 1, j, k + dz), fx),
      mix(hash(i, j + 1, k + dz), hash(i + 1, j + 1, k + dz), fx),
      fy,
    );
  return mix(at(0), at(1), fz);
}

// ----- shapes ----------------------------------------------------------------

/** A capsule whose radius changes from one end to the other. */
const cone = (a, b, ra, rb) => (p) => {
  const ab = sub(b, a);
  const t = clamp(dot(sub(p, a), ab) / dot(ab, ab));
  return length(sub(p, add(a, scale(ab, t)))) - mix(ra, rb, t);
};

const ellipsoid = (center, radii) => (p) => {
  const q = sub(p, center);
  const k0 = hypot(q[0] / radii[0], q[1] / radii[1], q[2] / radii[2]);
  const k1 = hypot(q[0] / radii[0] ** 2, q[1] / radii[1] ** 2, q[2] / radii[2] ** 2);
  return k1 > 0 ? (k0 * (k0 - 1)) / k1 : -min(...radii);
};

/** `{ bone, distance, color, blend }`, where blend smooths the join. */
const parts = [];
const part = (bone, distance, color = () => FUR, blend = 0.035) =>
  parts.push({ bone, distance, color, blend });

// A cream bib from the throat down the belly.
const torso = (p) => {
  const oval = hypot(p[0] / 0.115, (p[1] - 0.43) / 0.215);
  return mix3(FUR, CREAM, smooth(1.12, 0.8, oval) * smooth(0.035, 0.085, p[2]));
};

part("Hips", ellipsoid([0, 0.31, -0.005], [0.16, 0.145, 0.14]), torso);
part("Spine", ellipsoid([0, 0.41, 0.012], [0.148, 0.165, 0.128]), torso, 0.07);
part("Chest", ellipsoid([0, 0.52, 0.015], [0.122, 0.12, 0.108]), torso, 0.06);
part("Neck", cone([0, 0.58, 0.02], [0, 0.69, 0.04], 0.082, 0.085), torso, 0.05);

const face = (p) => {
  const muzzle = smooth(1.25, 0.8, hypot(p[0] / 0.135, (p[1] - 0.715) / 0.075));
  const brow = smooth(1.2, 0.7, hypot((abs(p[0]) - 0.082) / 0.06, (p[1] - 0.82) / 0.075));
  const crown = smooth(0.84, 0.93, p[1]) * smooth(0.09, 0.02, abs(p[0]));
  const front = smooth(0.1, 0.16, p[2]);
  return mix3(mix3(FUR, FUR_DARK, crown * 0.7), CREAM, max(muzzle, brow * 0.85) * front);
};
part("Head", ellipsoid([0, 0.78, 0.05], [0.205, 0.172, 0.178]), face, 0.04);
part("Head", ellipsoid([0, 0.727, 0.2], [0.072, 0.052, 0.066]), face, 0.04);
for (const [side, x] of sides) {
  part("Head", ellipsoid([0.1 * x, 0.718, 0.12], [0.092, 0.07, 0.082]), face, 0.04);

  const ear = (p) => {
    const inner = smooth(1.1, 0.6, hypot((p[0] - 0.14 * x) / 0.034, (p[1] - 0.975) / 0.065));
    return mix3(FUR, PINK, inner * smooth(0.025, 0.04, p[2]));
  };
  part(`${side}Ear`, ellipsoid([0.14 * x, 0.975, 0.012], [0.056, 0.098, 0.034]), ear, 0.025);
  const tuft = cone([0.15 * x, 1.04, 0.008], [0.178 * x, 1.14, -0.004], 0.024, 0.004);
  part(`${side}Ear`, tuft, () => FUR_DARK, 0.02);

  part(`${side}Arm`, cone(bind(`${side}Arm`), bind(`${side}ForeArm`), 0.058, 0.043), undefined, 0.03);
  const wrist = bind(`${side}Hand`);
  part(`${side}ForeArm`, cone(bind(`${side}ForeArm`), wrist, 0.044, 0.033), undefined, 0.02);
  const palm = add(wrist, [0.008 * x, -0.016, 0.014]);
  part(`${side}Hand`, ellipsoid(palm, [0.04, 0.038, 0.044]), () => PAW, 0.015);
  for (const finger of [-1, 0, 1]) {
    const tip = add(palm, [(0.016 * finger + 0.012) * x, -0.036, 0.024 - abs(finger) * 0.006]);
    part(`${side}Hand`, cone(palm, tip, 0.016, 0.011), () => PAW, 0.008);
  }

  const thigh = ellipsoid([0.118 * x, 0.255, 0.018], [0.082, 0.115, 0.108]);
  part(`${side}UpLeg`, thigh, undefined, 0.035);
  part(`${side}Leg`, cone(bind(`${side}Leg`), bind(`${side}Foot`), 0.062, 0.038), undefined, 0.025);
  const foot = cone([0.135 * x, 0.045, -0.015], [0.145 * x, 0.04, 0.13], 0.036, 0.038);
  part(`${side}Foot`, foot, () => PAW, 0.025);
  for (const toe of [-1, 0, 1]) {
    const at = [(0.145 + 0.024 * toe) * x, 0.028, 0.168 - abs(toe) * 0.012];
    part(`${side}Foot`, ellipsoid(at, [0.019, 0.022, 0.027]), () => PAW, 0.012);
  }
}

// The tail: fat, fluffy and paler toward its edges and tip.
const TAIL = [...["Tail1", "Tail2", "Tail3", "Tail4", "Tail5"].map(bind), [0, 0.99, -0.22]];
const TAIL_RADII = [0.05, 0.095, 0.14, 0.168, 0.145, 0.07];
for (let i = 0; i < 5; i++) {
  const base = cone(TAIL[i], TAIL[i + 1], TAIL_RADII[i], TAIL_RADII[i + 1]);
  const fluffy = (p) => {
    const tufts = noise3(p[0] * 34, p[1] * 17, p[2] * 34) - 0.5;
    return base(p) - tufts * 0.022 * smooth(0, 2, i);
  };
  const color = (p) => {
    const stripe = smooth(0.35, 0.75, noise3(p[0] * 9, p[1] * 5.5, p[2] * 9));
    const edge = smooth(0.09, 0.17, abs(p[0]));
    const tip = smooth(0.82, 1.02, p[1]);
    return mix3(mix3(FUR, FUR_DARK, stripe * 0.8), TAIL_TIP, max(edge * 0.55, tip));
  };
  part(`Tail${i + 1}`, fluffy, color, 0.06);
}

/** Signed distance to the whole body. */
function body(p) {
  let d = Infinity;
  for (const { distance, blend } of parts) {
    const other = distance(p);
    const h = clamp(0.5 + (0.5 * (d - other)) / blend);
    d = d === Infinity ? other : mix(d, other, h) - blend * h * (1 - h);
  }
  return d;
}

// ----- meshing ---------------------------------------------------------------

/** Surface nets: one vertex in each grid cell that the surface passes through. */
function surfaceNets(field, low, high, cell) {
  const size = [0, 1, 2].map((a) => ceil((high[a] - low[a]) / cell) + 1);
  const [nx, ny, nz] = size;
  const point = (i, j, k) => [low[0] + i * cell, low[1] + j * cell, low[2] + k * cell];
  const values = new Float32Array(nx * ny * nz);
  const id = (i, j, k) => i + nx * (j + ny * k);
  for (let k = 0; k < nz; k++) {
    for (let j = 0; j < ny; j++) {
      for (let i = 0; i < nx; i++) values[id(i, j, k)] = field(point(i, j, k));
    }
  }

  const positions = [];
  const cellVertex = new Int32Array(nx * ny * nz).fill(-1);
  const corners = [0, 1, 2, 3, 4, 5, 6, 7].map((c) => [c & 1, (c >> 1) & 1, (c >> 2) & 1]);
  for (let k = 0; k < nz - 1; k++) {
    for (let j = 0; j < ny - 1; j++) {
      for (let i = 0; i < nx - 1; i++) {
        const v = corners.map(([a, b, c]) => values[id(i + a, j + b, k + c)]);
        const sum = [0, 0, 0];
        let crossings = 0;
        for (let from = 0; from < 8; from++) {
          for (const bit of [1, 2, 4]) {
            const to = from | bit;
            if (to === from || v[from] < 0 === v[to] < 0) continue;
            const t = v[from] / (v[from] - v[to]);
            for (let a = 0; a < 3; a++) {
              sum[a] += mix(corners[from][a], corners[to][a], t);
            }
            crossings++;
          }
        }
        if (crossings === 0) continue;
        cellVertex[id(i, j, k)] = positions.length;
        positions.push(add(point(i, j, k), scale(sum, cell / crossings)));
      }
    }
  }

  const normals = positions.map((p) => {
    const e = 0.004;
    return normalize(
      [0, 1, 2].map((a) => {
        const offset = [0, 0, 0];
        offset[a] = e;
        return field(add(p, offset)) - field(sub(p, offset));
      }),
    );
  });

  // Each grid edge that crosses the surface joins the four cells around it.
  const indices = [];
  for (let k = 1; k < nz - 1; k++) {
    for (let j = 1; j < ny - 1; j++) {
      for (let i = 1; i < nx - 1; i++) {
        for (let axis = 0; axis < 3; axis++) {
          const next = [i, j, k];
          next[axis]++;
          if (values[id(i, j, k)] < 0 === values[id(...next)] < 0) continue;
          const u = [0, 0, 0];
          const w = [0, 0, 0];
          u[(axis + 1) % 3] = 1;
          w[(axis + 2) % 3] = 1;
          const quad = [
            [0, 0],
            [1, 0],
            [1, 1],
            [0, 1],
          ].map(([a, b]) => cellVertex[id(i - a * u[0] - b * w[0], j - a * u[1] - b * w[1], k - a * u[2] - b * w[2])]);
          if (quad.includes(-1)) continue;
          for (const tri of [
            [quad[0], quad[1], quad[2]],
            [quad[0], quad[2], quad[3]],
          ]) {
            const [a, b, c] = tri.map((t) => positions[t]);
            const facing = cross(sub(b, a), sub(c, a));
            const outward = add(normals[tri[0]], add(normals[tri[1]], normals[tri[2]]));
            indices.push(...(dot(facing, outward) >= 0 ? tri : [tri[0], tri[2], tri[1]]));
          }
        }
      }
    }
  }
  return { positions, normals, indices };
}

/** Joint influences and fur color at a point on the body. */
function surfaceAt(p) {
  const distances = parts.map((s) => s.distance(p));
  const nearest = min(...distances);

  let color = [0, 0, 0];
  let total = 0;
  parts.forEach((s, i) => {
    const w = exp(-(distances[i] - nearest) / 0.008);
    if (w < 1e-4) return;
    color = add(color, scale(s.color(p), w));
    total += w;
  });
  const grain = 0.9 + 0.2 * noise3(p[0] * 70, p[1] * 45, p[2] * 70);
  color = scale(color, grain / total).map((c) => toLinear(clamp(c)));

  const bones = new Map();
  parts.forEach((s, i) => {
    bones.set(s.bone, min(bones.get(s.bone) ?? Infinity, distances[i]));
  });
  const [main, closest] = [...bones].reduce((a, b) => (b[1] < a[1] ? b : a));
  // Only neighboring bones share a vertex, or a paw would drag the belly.
  const parent = BONES[index(main)][1];
  const related = (name) => name === main || name === parent || BONES[index(name)][1] === main;
  const influences = [...bones]
    .filter(([name]) => related(name))
    .map(([name, d]) => [name, exp(-(d - closest) / 0.028)])
    .sort((a, b) => b[1] - a[1])
    .slice(0, 4);
  const sum = influences.reduce((s, [, w]) => s + w, 0);
  const joints = [0, 0, 0, 0];
  const weights = [0, 0, 0, 0];
  influences.forEach(([name, w], i) => {
    joints[i] = index(name);
    weights[i] = w / sum;
  });
  return { color: [...color, 1], joints, weights };
}

/** A smooth ellipsoid bound to one bone, for eyes and other details. */
function blob(target, bone, center, radii, segments = 16, rings = 10) {
  const base = target.positions.length / 3;
  for (let i = 0; i <= rings; i++) {
    const phi = (i / rings) * PI;
    for (let j = 0; j <= segments; j++) {
      const theta = (j / segments) * PI * 2;
      const n = [sin(phi) * cos(theta), cos(phi), -sin(phi) * sin(theta)];
      target.positions.push(...center.map((c, a) => c + n[a] * radii[a]));
      target.normals.push(...normalize(n.map((v, a) => v / radii[a])));
      target.joints.push(index(bone), 0, 0, 0);
      target.weights.push(1, 0, 0, 0);
    }
  }
  const row = segments + 1;
  for (let i = 0; i < rings; i++) {
    for (let j = 0; j < segments; j++) {
      const a = base + i * row + j;
      if (i !== 0) target.indices.push(a, a + row, a + 1);
      if (i !== rings - 1) target.indices.push(a + 1, a + row, a + row + 1);
    }
  }
}

function details() {
  const empty = () => ({ positions: [], normals: [], joints: [], weights: [], indices: [] });
  const [eyes, shine, nose, teeth] = [empty(), empty(), empty(), empty()];
  for (const [, x] of sides) {
    blob(eyes, "Head", [0.082 * x, 0.808, 0.202], [0.043, 0.054, 0.032]);
    blob(shine, "Head", [0.082 * x + 0.013, 0.832, 0.231], [0.014, 0.016, 0.006], 10, 6);
    blob(shine, "Head", [0.082 * x - 0.012, 0.789, 0.232], [0.006, 0.007, 0.003], 8, 5);
    blob(nose, "Head", [0.012 * x, 0.717, 0.262], [0.016, 0.004, 0.006], 8, 5);
    blob(teeth, "Head", [0.0085 * x, 0.699, 0.255], [0.008, 0.013, 0.005], 8, 5);
  }
  blob(nose, "Head", [0, 0.746, 0.264], [0.027, 0.019, 0.017]);
  return { eyes, shine, nose, teeth };
}

// ----- animation -------------------------------------------------------------

const multiply = ([ax, ay, az, aw], [bx, by, bz, bw]) => [
  aw * bx + ax * bw + ay * bz - az * by,
  aw * by - ax * bz + ay * bw + az * bx,
  aw * bz + ax * by - ay * bx + az * bw,
  aw * bw - ax * bx - ay * by - az * bz,
];

/** Radians about X, then Y, then Z; quaternions pass through unchanged. */
function quaternion(turn = []) {
  if (turn.length === 4) return turn;
  const [x = 0, y = 0, z = 0] = turn;
  const about = (axis, angle) => {
    const out = [0, 0, 0, cos(angle / 2)];
    out[axis] = sin(angle / 2);
    return out;
  };
  return multiply(about(2, z), multiply(about(1, y), about(0, x)));
}

const rotate = (q, v) => {
  const u = [q[0], q[1], q[2]];
  const t = scale(cross(u, v), 2);
  return add(add(v, scale(t, q[3])), cross(u, t));
};

const inverse = ([x, y, z, w]) => [-x, -y, -z, w];

/** The shortest rotation taking one direction to another. */
function rotationBetween(from, to) {
  const [a, b] = [normalize(from), normalize(to)];
  const q = [...cross(a, b), 1 + dot(a, b)];
  const size = hypot(...q);
  return q.map((v) => v / size);
}

/** World rotation and position of every bone in a pose. */
function solve(pose) {
  const world = new Map();
  for (const [name, parent, position] of BONES) {
    const local = quaternion(pose.turn[name]);
    if (!parent) {
      world.set(name, { rotation: local, position: add(position, pose.move) });
      continue;
    }
    const p = world.get(parent);
    world.set(name, {
      rotation: multiply(p.rotation, local),
      position: add(p.position, rotate(p.rotation, sub(position, bind(parent)))),
    });
  }
  return world;
}

/**
 * Turns an arm so that the wrist reaches `offset` from the chest's bind
 * position, with the elbow out to the side and low.
 */
function reach(turn, side, x, offset) {
  const world = solve({ turn, move: [0, 0, 0] });
  const chest = world.get("Chest");
  const shoulder = world.get(`${side}Arm`).position;
  const target = add(
    chest.position,
    rotate(chest.rotation, [offset[0] * x, offset[1], offset[2]]),
  );
  const upperRest = sub(bind(`${side}ForeArm`), bind(`${side}Arm`));
  const lowerRest = sub(bind(`${side}Hand`), bind(`${side}ForeArm`));
  const [near, far] = [length(upperRest), length(lowerRest)];
  const distance = clamp(length(sub(target, shoulder)), 0.02, (near + far) * 0.999);
  const along = normalize(sub(target, shoulder));
  const pole = [1 * x, -0.7, -0.1];
  const side_ = normalize(sub(pole, scale(along, dot(pole, along))));
  const c = clamp((near ** 2 + distance ** 2 - far ** 2) / (2 * near * distance), -1, 1);
  const elbow = add(shoulder, scale(add(scale(along, c), scale(side_, sqrt(1 - c * c))), near));

  const parent = chest.rotation;
  const upper = multiply(rotationBetween(rotate(parent, upperRest), sub(elbow, shoulder)), parent);
  const lower = multiply(
    rotationBetween(rotate(upper, lowerRest), sub(target, elbow)),
    upper,
  );
  turn[`${side}Arm`] = multiply(inverse(parent), upper);
  turn[`${side}ForeArm`] = multiply(inverse(upper), lower);
}

/** Points that may touch the ground, as `[bone, offset from the bone]`. */
const CONTACTS = [
  ...sides.flatMap(([side]) => [
    [`${side}Foot`, [0, -0.07, -0.025]],
    [`${side}Foot`, [0, -0.067, 0.16]],
  ]),
  ["Hips", [0, -0.14, -0.05]],
];

/** How far the lowest contact point of a pose is above the ground. */
function clearance(pose) {
  const world = solve(pose);
  return min(
    ...CONTACTS.map(([bone, offset]) => {
      const { rotation, position } = world.get(bone);
      return add(position, rotate(rotation, offset))[1];
    }),
  );
}

/** Mirrors a left limb pose onto both sides: X turns match, Y and Z flip. */
function both(name, [x = 0, y = 0, z = 0]) {
  return { [`Left${name}`]: [x, y, z], [`Right${name}`]: [x, -y, -z] };
}

function tail(turns) {
  return Object.fromEntries(turns.map((turn, i) => [`Tail${i + 1}`, turn]));
}

const wave = (p, cycles = 1, offset = 0) => sin(p * PI * 2 * cycles + offset);
/** 1 while `p` is between `from` and `to`, easing in and out over `edge`. */
const during = (p, from, to, edge = 0.05) =>
  smooth(from - edge, from + edge, p) * smooth(to + edge, to - edge, p);

const STAND_ARMS = {
  ...both("Arm", [-0.1, 0, -0.28]),
  ...both("ForeArm", [-0.5, 0, -0.28]),
};

function idle(p) {
  const breath = wave(p);
  const twitch = during(p, 0.66, 0.72, 0.02) * wave(p, 18);
  return {
    turn: {
      Spine: [0.015 * breath],
      Chest: [-0.012 * breath],
      Head: [0.02 * breath, 0.3 * wave(p, 1, 0.4) * during(p, 0.15, 0.5, 0.1), 0.05 * wave(p, 2)],
      LeftEar: [0, 0, 0.28 * twitch],
      RightEar: [0, 0, -0.1 * twitch],
      ...STAND_ARMS,
      ...tail([0, 1, 2, 3, 4].map((i) => [0.035 * wave(p, 1, -i * 0.6), 0, 0.05 * wave(p, 1, -i * 0.7)])),
    },
  };
}

function walk(p) {
  const a = p * PI * 2;
  // A knee bends while its leg swings forward.
  const leg = (s, c) => ({ thigh: -0.62 * s, knee: 0.75 * max(0, c) + 0.06 });
  const left = leg(sin(a), cos(a));
  const right = leg(-sin(a), -cos(a));
  return {
    move: [0.022 * sin(a), 0, 0],
    lift: 0.018 * abs(cos(a)),
    turn: {
      Hips: [0, 0.1 * sin(a), 0.065 * cos(a)],
      Spine: [0.07, -0.06 * sin(a), -0.045 * cos(a)],
      Chest: [0.02, -0.07 * sin(a)],
      Head: [-0.07 + 0.025 * wave(p, 2), 0.03 * sin(a), -0.02 * cos(a)],
      LeftUpLeg: [left.thigh],
      RightUpLeg: [right.thigh],
      LeftLeg: [left.knee],
      RightLeg: [right.knee],
      LeftFoot: [-(left.thigh + left.knee) * 0.75],
      RightFoot: [-(right.thigh + right.knee) * 0.75],
      LeftArm: [0.55 * sin(a) - 0.05, 0, -0.22],
      RightArm: [-0.55 * sin(a) - 0.05, 0, 0.22],
      LeftForeArm: [-0.5, 0, -0.15],
      RightForeArm: [-0.5, 0, 0.15],
      LeftEar: [0.06 * wave(p, 2)],
      RightEar: [0.06 * wave(p, 2)],
      ...tail([0, 1, 2, 3, 4].map((i) => [0.07 * wave(p, 2, -i * 0.8), 0, 0.09 * wave(p, 1, -i * 0.6)])),
    },
  };
}

function run(p) {
  const a = p * PI * 2;
  const thigh = (s) => -1.0 * s - 0.2;
  const knee = (c) => 1.35 * max(0, c) + 0.25;
  const [lt, rt] = [thigh(sin(a)), thigh(-sin(a))];
  const [lk, rk] = [knee(cos(a)), knee(-cos(a))];
  return {
    lift: 0.07 * abs(cos(a)),
    turn: {
      Hips: [0.12, 0.16 * sin(a)],
      Spine: [0.24, -0.12 * sin(a)],
      Chest: [0.08, -0.1 * sin(a)],
      Head: [-0.38 + 0.04 * wave(p, 2), 0.05 * sin(a)],
      LeftUpLeg: [lt],
      RightUpLeg: [rt],
      LeftLeg: [lk],
      RightLeg: [rk],
      LeftFoot: [-(lt + lk) * 0.5],
      RightFoot: [-(rt + rk) * 0.5],
      LeftArm: [1.15 * sin(a) - 0.2, 0, -0.18],
      RightArm: [-1.15 * sin(a) - 0.2, 0, 0.18],
      LeftForeArm: [-1.15, 0, -0.1],
      RightForeArm: [-1.15, 0, 0.1],
      ...both("Ear", [-0.25 + 0.1 * wave(p, 2)]),
      ...tail([-0.45, -0.4, -0.35, -0.12, 0.1].map((x, i) => [x + 0.13 * wave(p, 2, -i * 0.9), 0, 0.07 * wave(p, 1, -i * 0.7)])),
    },
  };
}

function jump(p) {
  const t = smooth(0, 1, p);
  return {
    grounded: false,
    move: [0, 0.03 * t, 0],
    turn: {
      Spine: [mix(0.2, -0.08, t)],
      Head: [mix(-0.1, -0.18, t)],
      LeftUpLeg: [mix(-0.5, -1.05, t)],
      RightUpLeg: [mix(-0.5, -0.35, t)],
      LeftLeg: [mix(0.9, 1.5, t)],
      RightLeg: [mix(0.9, 0.85, t)],
      ...both("Foot", [mix(0, 0.35, t)]),
      LeftArm: [mix(0.2, -2.1, t), 0, mix(-0.2, 0.25, t)],
      RightArm: [mix(0.2, 0.5, t), 0, mix(0.2, -0.35, t)],
      ...both("ForeArm", [-0.45]),
      ...both("Ear", [-0.2 * t]),
      ...tail([-0.1, -0.3, -0.35, -0.2, 0.05].map((x) => [x * t])),
    },
  };
}

function fall(p) {
  return {
    grounded: false,
    turn: {
      Spine: [0.04],
      Head: [0.12],
      ...both("UpLeg", [-0.45, 0, 0.18]),
      ...both("Leg", [0.55]),
      ...both("Foot", [0.15]),
      LeftArm: [-0.5 + 0.25 * wave(p), 0, 0.75 + 0.2 * wave(p, 2)],
      RightArm: [-0.5 - 0.25 * wave(p), 0, -0.75 - 0.2 * wave(p, 2, 1)],
      ...both("ForeArm", [-0.35]),
      ...both("Ear", [0.15, 0, 0.1 * wave(p, 2)]),
      ...tail([0.2, 0.22, 0.12, 0.12, 0.15].map((x, i) => [x + 0.08 * wave(p, 2, -i)])),
    },
  };
}

/** Sitting back on its haunches with paws held up to its mouth. */
function sitPose() {
  const thigh = -1.38;
  const knee = 2.0;
  const lean = -0.14;
  return {
    Hips: [lean],
    Spine: [0.13],
    Chest: [0.09],
    Head: [0.02],
    ...both("UpLeg", [thigh, 0, 0.24]),
    ...both("Leg", [knee]),
    ...both("Foot", [-(lean + thigh + knee)]),
    ...both("Hand", [-0.5, 0, -0.25]),
    ...tail([0.3, 0.2, 0.08, 0.2, 0.42].map((x) => [x])),
  };
}

function sit(p) {
  const base = sitPose();
  const breath = wave(p, 2);
  const nibble = during(p, 0.2, 0.55, 0.05);
  const chew = nibble * wave(p, 42);
  const look = during(p, 0.68, 0.9, 0.06);
  const turned = (name, dx = 0, dy = 0, dz = 0) => {
    const [x = 0, y = 0, z = 0] = base[name] ?? [];
    return [x + dx, y + dy, z + dz];
  };
  const turn = {
    ...base,
    Spine: turned("Spine", 0.018 * breath),
    Head: turned("Head", 0.3 * nibble + 0.05 * chew, 0.55 * look * wave(p, 4.5), 0.09 * look),
    LeftEar: [0, 0, 0.25 * during(p, 0.78, 0.82, 0.015) * wave(p, 30)],
    Tail4: turned("Tail4", 0.05 * breath),
    Tail5: turned("Tail5", 0.09 * wave(p, 3), 0, 0.12 * during(p, 0.6, 0.75) * wave(p, 12)),
  };
  // The paws rest at the chest, and come up to the mouth to nibble.
  const wrist = mix3([0.045, -0.035, 0.18], [0.035, 0.045, 0.205], nibble);
  wrist[1] += 0.006 * chew;
  for (const [side, x] of sides) reach(turn, side, x, wrist);
  return { turn };
}

function sitDown(p) {
  const t = smooth(0, 1, p);
  const from = idle(0).turn;
  const to = sit(0).turn;
  const turn = {};
  for (const [name] of BONES) {
    const a = quaternion(from[name]);
    let b = quaternion(to[name]);
    if (a.reduce((s, v, i) => s + v * b[i], 0) < 0) b = b.map((v) => -v);
    const q = a.map((v, i) => mix(v, b[i], t));
    const size = hypot(...q);
    turn[name] = q.map((v) => v / size);
  }
  return { turn };
}

function swim(p) {
  const a = p * PI * 2;
  return {
    grounded: false,
    move: [0, 0.02 * wave(p, 2), 0],
    turn: {
      Hips: [0.62, 0, 0.06 * sin(a)],
      Spine: [0.18],
      Head: [-0.72],
      LeftUpLeg: [0.15 + 0.5 * sin(a)],
      RightUpLeg: [0.15 - 0.5 * sin(a)],
      ...both("Leg", [0.4]),
      ...both("Foot", [0.5]),
      LeftArm: [-1.55 + 0.75 * sin(a), 0, -0.15 + 0.25 * cos(a)],
      RightArm: [-1.55 - 0.75 * sin(a), 0, 0.15 + 0.25 * cos(a)],
      LeftForeArm: [-0.55 - 0.3 * cos(a)],
      RightForeArm: [-0.55 + 0.3 * cos(a)],
      ...tail([-0.55, -0.45, -0.35, -0.1, 0.1].map((x, i) => [x, 0, 0.14 * wave(p, 1, -i * 0.8)])),
    },
  };
}

const CLIPS = {
  Idle: [3.6, idle],
  Walk: [0.66, walk],
  Run: [0.44, run],
  Jump: [0.35, jump],
  Fall: [0.5, fall],
  SitDown: [0.65, sitDown],
  Sit: [7, sit],
  Swim: [0.9, swim],
};

// ----- assembly --------------------------------------------------------------

export function squirrel() {
  const builder = new GltfBuilder();
  const material = (name, hex, roughness, extra = {}) =>
    builder.material({
      name,
      pbrMetallicRoughness: {
        baseColorFactor: [...rgb(hex).map(toLinear), 1],
        metallicFactor: 0,
        roughnessFactor: roughness,
      },
      ...extra,
    });
  const fur = material("fur", 0xffffff, 0.92);
  const shine = material("shine", 0xffffff, 1, { extensions: { KHR_materials_unlit: {} } });
  builder.json.extensionsUsed = ["KHR_materials_unlit"];

  const surface = surfaceNets(body, [-0.42, -0.02, -0.68], [0.42, 1.18, 0.32], 0.0135);
  const skinData = surface.positions.map(surfaceAt);
  const primitives = [
    builder.primitive({
      positions: surface.positions.flat(),
      normals: surface.normals.flat(),
      colors: skinData.flatMap((v) => v.color),
      joints: skinData.flatMap((v) => v.joints),
      weights: skinData.flatMap((v) => v.weights),
      indices: surface.indices,
      material: fur,
    }),
  ];
  const extra = details();
  const materials = {
    eyes: material("eyes", 0x1c0f0a, 0.12),
    shine,
    nose: material("nose", 0x4a2018, 0.45),
    teeth: material("teeth", 0xfff6e6, 0.4),
  };
  for (const [name, data] of Object.entries(extra)) {
    primitives.push(builder.primitive({ ...data, material: materials[name] }));
  }

  for (const [name, parent, position] of BONES) {
    const translation = parent ? sub(position, bind(parent)) : position;
    const children = BONES.flatMap(([, p], i) => (p === name ? [i] : []));
    builder.node({ name, translation, ...(children.length && { children }) }, { root: false });
  }
  const skin = builder.skin(
    BONES.map((_, i) => i),
    BONES.map(([, , [x, y, z]]) => [1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0, -x, -y, -z, 1]),
  );
  const mesh = builder.mesh(primitives);
  const skinned = builder.node({ name: "Body", mesh, skin }, { root: false });
  builder.node({ name: "Squirrel", children: [index("Hips"), skinned] });

  for (const [name, [duration, animate]] of Object.entries(CLIPS)) {
    const frames = max(2, Math.round(duration * 30));
    const times = Array.from({ length: frames + 1 }, (_, i) => (i / frames) * duration);
    const poses = times.map((t) => {
      const pose = { move: [0, 0, 0], lift: 0, grounded: true, ...animate(t / duration) };
      // Put whatever is lowest on the ground, so that feet never float.
      if (pose.grounded) {
        pose.move = add(pose.move, [0, pose.lift - clearance(pose), 0]);
      }
      return pose;
    });
    const channels = BONES.map(([bone]) => ({
      node: index(bone),
      path: "rotation",
      times,
      values: poses.flatMap((pose) => quaternion(pose.turn[bone])),
    }));
    channels.push({
      node: index("Hips"),
      path: "translation",
      times,
      values: poses.flatMap((pose) => add(bind("Hips"), pose.move)),
    });
    builder.animation(name, channels);
  }
  return builder.glb();
}

/** An acorn about 0.3 tall, centered on its middle. */
export function acorn() {
  const builder = new GltfBuilder();
  const material = (name, hex, roughness) =>
    builder.material({
      name,
      pbrMetallicRoughness: {
        baseColorFactor: [...rgb(hex).map(toLinear), 1],
        metallicFactor: 0,
        roughnessFactor: roughness,
      },
    });
  const empty = () => ({ positions: [], normals: [], joints: [], weights: [], indices: [] });
  const [nut, cap] = [empty(), empty()];
  blob(nut, "Hips", [0, -0.025, 0], [0.1, 0.125, 0.1], 20, 14);
  blob(nut, "Hips", [0, -0.14, 0], [0.018, 0.028, 0.018], 8, 6);
  blob(cap, "Hips", [0, 0.065, 0], [0.118, 0.062, 0.118], 20, 10);
  for (let i = 0; i < 26; i++) {
    const a = i * 2.4;
    const y = 0.07 + (i % 3) * 0.018;
    const r = 0.11 * sqrt(max(0.1, 1 - ((y - 0.065) / 0.062) ** 2));
    blob(cap, "Hips", [cos(a) * r, y, sin(a) * r], [0.022, 0.016, 0.022], 7, 5);
  }
  blob(cap, "Hips", [0.008, 0.145, 0], [0.014, 0.035, 0.014], 8, 6);
  const mesh = builder.mesh(
    [
      [nut, material("nut", 0xc98a3c, 0.35)],
      [cap, material("cap", 0x7a4a22, 0.8)],
    ].map(([{ positions, normals, indices }, m]) =>
      builder.primitive({ positions, normals, indices, material: m }),
    ),
  );
  builder.node({ name: "Acorn", mesh });
  return builder.glb();
}
