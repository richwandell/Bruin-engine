// The demo's rigged character: a robot facing +Z with a skinned mesh and the
// clips Idle, Walk, Run and Wave. Bone names follow the usual humanoid rigs.

import { GltfBuilder } from "./gltf-writer.mjs";

/** name, parent, and bind pose position. The robot's left is +X. */
const BONES = [
  ["Hips", null, [0, 1.0, 0]],
  ["Spine", "Hips", [0, 1.18, 0]],
  ["Chest", "Spine", [0, 1.38, 0]],
  ["Neck", "Chest", [0, 1.66, 0]],
  ["Head", "Neck", [0, 1.76, 0]],
  ...[
    ["Left", 1],
    ["Right", -1],
  ].flatMap(([side, x]) => [
    [`${side}UpperArm`, "Chest", [0.27 * x, 1.58, 0]],
    [`${side}ForeArm`, `${side}UpperArm`, [0.33 * x, 1.29, -0.025]],
    [`${side}Hand`, `${side}ForeArm`, [0.38 * x, 1.0, 0]],
    [`${side}UpLeg`, "Hips", [0.13 * x, 0.97, 0]],
    [`${side}Leg`, `${side}UpLeg`, [0.14 * x, 0.53, 0.02]],
    [`${side}Foot`, `${side}Leg`, [0.15 * x, 0.09, 0]],
  ]),
];
const index = (name) => BONES.findIndex(([n]) => n === name);
const bind = (name) => BONES[index(name)][2];

const add = (a, b) => a.map((v, i) => v + b[i]);
const sub = (a, b) => a.map((v, i) => v - b[i]);
const scale = (a, s) => a.map((v) => v * s);
const cross = (a, b) => [
  a[1] * b[2] - a[2] * b[1],
  a[2] * b[0] - a[0] * b[2],
  a[0] * b[1] - a[1] * b[0],
];
const normalize = (a) => scale(a, 1 / Math.hypot(...a));

// ----- mesh ----------------------------------------------------------------

/** One part per material: flat shaded triangles with joint influences. */
const parts = {};

/** A vertex is a position with `[bone, weight]` influences. */
function triangle(material, ...vertices) {
  const part = (parts[material] ??= { positions: [], joints: [], weights: [] });
  for (const { position, influences } of vertices) {
    part.positions.push(...position);
    for (let i = 0; i < 4; i++) {
      const [bone, weight] = influences[i] ?? [null, 0];
      part.joints.push(bone === null ? 0 : index(bone));
      part.weights.push(weight);
    }
  }
}

/**
 * An eight sided limb from a bone toward a point. Near its start it blends with
 * the parent bone, so the joint bends smoothly.
 */
function limb(material, bone, to, startRadius, endRadius, parent) {
  const from = bind(bone);
  const axis = normalize(sub(to, from));
  const u = normalize(cross(axis, Math.abs(axis[2]) < 0.9 ? [0, 0, 1] : [1, 0, 0]));
  const v = cross(axis, u);
  const SIDES = 8;
  const RINGS = 5;
  const influences = (t) => {
    const shared = parent && t < 0.3 ? 0.5 * (1 - t / 0.3) : 0;
    return shared > 0
      ? [
          [bone, 1 - shared],
          [parent, shared],
        ]
      : [[bone, 1]];
  };
  const vertex = (ring, side) => {
    const t = ring / RINGS;
    const angle = (side / SIDES) * Math.PI * 2;
    const radius = startRadius + (endRadius - startRadius) * t;
    const outward = add(scale(u, Math.cos(angle)), scale(v, Math.sin(angle)));
    const center = add(from, scale(sub(to, from), t));
    return { position: add(center, scale(outward, radius)), influences: influences(t) };
  };
  for (let side = 0; side < SIDES; side++) {
    for (let ring = 0; ring < RINGS; ring++) {
      const [a, b] = [vertex(ring, side), vertex(ring, side + 1)];
      const [c, d] = [vertex(ring + 1, side + 1), vertex(ring + 1, side)];
      triangle(material, a, b, c);
      triangle(material, a, c, d);
    }
    const start = { position: from, influences: influences(0) };
    const end = { position: to, influences: influences(1) };
    triangle(material, start, vertex(0, side + 1), vertex(0, side));
    triangle(material, end, vertex(RINGS, side), vertex(RINGS, side + 1));
  }
}

function box(material, bone, center, size) {
  const faces = [
    [[1, 0, 0], [0, 0, -1], [0, 1, 0]],
    [[-1, 0, 0], [0, 0, 1], [0, 1, 0]],
    [[0, 1, 0], [1, 0, 0], [0, 0, -1]],
    [[0, -1, 0], [1, 0, 0], [0, 0, 1]],
    [[0, 0, 1], [1, 0, 0], [0, 1, 0]],
    [[0, 0, -1], [-1, 0, 0], [0, 1, 0]],
  ];
  for (const [n, u, v] of faces) {
    const [a, b, c, d] = [
      [-1, -1],
      [1, -1],
      [1, 1],
      [-1, 1],
    ].map(([s, t]) => ({
      position: center.map((p, i) => p + ((n[i] + u[i] * s + v[i] * t) * size[i]) / 2),
      influences: [[bone, 1]],
    }));
    triangle(material, a, b, c);
    triangle(material, a, c, d);
  }
}

function buildMesh() {
  limb("shell", "Hips", bind("Spine"), 0.17, 0.14);
  limb("dark", "Spine", bind("Chest"), 0.13, 0.15, "Hips");
  limb("shell", "Chest", bind("Neck"), 0.23, 0.14, "Spine");
  limb("dark", "Neck", bind("Head"), 0.065, 0.065, "Chest");
  box("shell", "Head", [0, 1.89, 0], [0.32, 0.27, 0.28]);
  box("visor", "Head", [0, 1.91, 0.145], [0.24, 0.075, 0.02]);
  box("dark", "Head", [0, 2.07, 0], [0.025, 0.1, 0.025]);
  box("visor", "Head", [0, 2.13, 0], [0.055, 0.055, 0.055]);
  for (const side of ["Left", "Right"]) {
    limb("shell", `${side}UpperArm`, bind(`${side}ForeArm`), 0.09, 0.065, "Chest");
    limb("dark", `${side}ForeArm`, bind(`${side}Hand`), 0.065, 0.05, `${side}UpperArm`);
    box("shell", `${side}Hand`, add(bind(`${side}Hand`), [0, -0.065, 0]), [0.1, 0.13, 0.12]);
    limb("shell", `${side}UpLeg`, bind(`${side}Leg`), 0.115, 0.08, "Hips");
    limb("dark", `${side}Leg`, bind(`${side}Foot`), 0.085, 0.06, `${side}UpLeg`);
    box("shell", `${side}Foot`, add(bind(`${side}Foot`), [0, -0.045, 0.06]), [0.16, 0.09, 0.28]);
  }
}

// ----- animation -----------------------------------------------------------

const multiply = ([ax, ay, az, aw], [bx, by, bz, bw]) => [
  aw * bx + ax * bw + ay * bz - az * by,
  aw * by - ax * bz + ay * bw + az * bx,
  aw * bz + ax * by - ay * bx + az * bw,
  aw * bw - ax * bx - ay * by - az * bz,
];

/** Radians about X, then Y, then Z. */
function quaternion([x = 0, y = 0, z = 0]) {
  const about = (axis, angle) => {
    const out = [0, 0, 0, Math.cos(angle / 2)];
    out[axis] = Math.sin(angle / 2);
    return out;
  };
  return multiply(about(2, z), multiply(about(1, y), about(0, x)));
}

const { sin, cos, max, abs, min, PI } = Math;

/**
 * Each clip maps a phase in `0..1` to bone rotations, plus `bob`, the height of
 * the hips. A negative X rotation swings a hanging limb forward.
 */
const CLIPS = {
  Idle: [
    2.4,
    (p) => {
      const s = sin(p * PI * 2);
      return {
        bob: 0.008 * s,
        Spine: [0.025 * s],
        Head: [0, 0.18 * sin(p * PI * 2 + 1)],
        LeftUpperArm: [0, 0, 0.07 + 0.025 * s],
        RightUpperArm: [0, 0, -0.07 - 0.025 * s],
        LeftForeArm: [-0.18],
        RightForeArm: [-0.18],
      };
    },
  ],
  Walk: [
    1.0,
    (p) => {
      const a = p * PI * 2;
      return {
        bob: 0.03 * abs(cos(a)) - 0.025,
        Spine: [0.05],
        Chest: [0, 0.1 * sin(a)],
        LeftUpLeg: [-0.55 * sin(a)],
        RightUpLeg: [0.55 * sin(a)],
        LeftLeg: [0.95 * max(0, cos(a)) + 0.05],
        RightLeg: [0.95 * max(0, -cos(a)) + 0.05],
        LeftUpperArm: [0.45 * sin(a), 0, 0.08],
        RightUpperArm: [-0.45 * sin(a), 0, -0.08],
        LeftForeArm: [-0.35],
        RightForeArm: [-0.35],
      };
    },
  ],
  Run: [
    0.64,
    (p) => {
      const a = p * PI * 2;
      return {
        bob: 0.09 * abs(cos(a)) - 0.07,
        Spine: [0.22],
        Chest: [0, 0.18 * sin(a)],
        Head: [-0.15],
        LeftUpLeg: [-0.95 * sin(a) - 0.15],
        RightUpLeg: [0.95 * sin(a) - 0.15],
        LeftLeg: [1.6 * max(0, cos(a)) + 0.3],
        RightLeg: [1.6 * max(0, -cos(a)) + 0.3],
        LeftUpperArm: [0.9 * sin(a), 0, 0.12],
        RightUpperArm: [-0.9 * sin(a), 0, -0.12],
        LeftForeArm: [-1.4],
        RightForeArm: [-1.4],
      };
    },
  ],
  Wave: [
    2.0,
    (p) => {
      const ease = (t) => t * t * (3 - 2 * t);
      const raised = ease(min(1, p / 0.25, (1 - p) / 0.25));
      return {
        bob: 0,
        Head: [0, 0, 0.12 * raised],
        RightUpperArm: [0, 0, -0.07 - 2.2 * raised],
        RightForeArm: [-0.18 * (1 - raised), 0, (-0.6 + 0.5 * sin(p * PI * 12)) * raised],
        LeftUpperArm: [0, 0, 0.07],
        LeftForeArm: [-0.18],
      };
    },
  ],
};

export function robot() {
  const builder = new GltfBuilder();
  const material = (name, color, metallic, roughness, extra = {}) => [
    name,
    builder.material({
      name,
      pbrMetallicRoughness: {
        baseColorFactor: [...color, 1],
        metallicFactor: metallic,
        roughnessFactor: roughness,
      },
      ...extra,
    }),
  ];
  const materials = Object.fromEntries([
    material("shell", [0.55, 0.63, 0.74], 0.25, 0.4),
    material("dark", [0.045, 0.05, 0.065], 0.3, 0.55),
    material("visor", [0.02, 0.25, 0.3], 0, 0.2, { emissiveFactor: [0.1, 0.85, 1] }),
  ]);

  for (const key of Object.keys(parts)) delete parts[key];
  buildMesh();

  // Bones are nodes 0.. in the order of `BONES`.
  for (const [name, parent, position] of BONES) {
    const translation = parent ? sub(position, bind(parent)) : position;
    const children = BONES.flatMap(([, p], i) => (p === name ? [i] : []));
    builder.node(
      { name, translation, ...(children.length && { children }) },
      { root: false },
    );
  }
  const skin = builder.skin(
    BONES.map((_, i) => i),
    BONES.map(([, , [x, y, z]]) => [1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0, -x, -y, -z, 1]),
  );
  const mesh = builder.mesh(
    Object.entries(parts).map(([name, part]) =>
      builder.primitive({ ...part, material: materials[name] }),
    ),
  );
  const body = builder.node({ name: "Body", mesh, skin }, { root: false });
  builder.node({ name: "Robot", children: [index("Hips"), body] });

  for (const [name, [duration, pose]] of Object.entries(CLIPS)) {
    const frames = Math.round(duration * 30);
    const times = Array.from({ length: frames + 1 }, (_, i) => (i / frames) * duration);
    const poses = times.map((t) => pose(t / duration));
    const channels = Object.keys(poses[0])
      .filter((key) => key !== "bob")
      .map((bone) => ({
        node: index(bone),
        path: "rotation",
        times,
        values: poses.flatMap((p) => quaternion(p[bone])),
      }));
    channels.push({
      node: index("Hips"),
      path: "translation",
      times,
      values: poses.flatMap((p) => add(bind("Hips"), [0, p.bob, 0])),
    });
    builder.animation(name, channels);
  }
  return builder.glb();
}
