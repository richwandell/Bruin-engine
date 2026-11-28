// Sculpts Bruin, the engine's mascot, from the logo in assets/bruin.svg and
// writes assets/bruin.glb: node scripts/make-bruin.mjs
//
// He faces +Z, stands about 1.65 units tall, and his left is +X. The furry body
// is one smooth skinned surface; the face, paws, headset and controller are
// rigid pieces attached to its bones.

import { writeFile } from "node:fs/promises";
import { GltfBuilder } from "./gltf-writer.mjs";
import {
  add, append, bezier, clamp, cone, cross, dot, ellipsoid, emptyMesh, facing, inverse, join,
  length, linear, mix, mix3, multiply, noise3, normalize, onFront, outline, quaternion, rgb,
  rotate, rotationBetween, scale, smooth, solid, sub, surfaceNets, tube, union,
} from "./sculpt.mjs";

const { sin, cos, min, max, abs, exp, sqrt, hypot, PI } = Math;

// ----- the logo --------------------------------------------------------------

const FUR = rgb(0x2b2536);
const FUR_BODY = rgb(0x241f2f);
const FUR_LIGHT = rgb(0x433955);
const INNER_EAR = rgb(0x8c5b4b);
const MUZZLE = rgb(0xd5a374);
const DARK = rgb(0x17111c);
const BROW = rgb(0x120e19);
const EYE = rgb(0xfff7e6);
const CLAW = rgb(0xe8d5bd);
const TEAL = rgb(0x6ff7e6);
const TEAL_DEEP = rgb(0x14a9b8);
const TEAL_DARK = rgb(0x0f6f80);
const PINK = rgb(0xff4f8b);
const PAD_TOP = rgb(0xffffff);
const PAD_BOTTOM = rgb(0xc3cbe0);
const MENU = rgb(0x8e97b3);
const STICK = rgb(0x554a6c);

/** Model units per pixel of the logo's head. */
const PIXEL = 0.00294;
/** A point of the logo's face as model `[x, y]`. */
const logo = (x, y) => [(x - 256) * PIXEL, 1.19 - (y - 229) * PIXEL];

// ----- skeleton --------------------------------------------------------------

const sides = [
  ["Left", 1],
  ["Right", -1],
];

/** name, parent and bind position. */
const BONES = [
  ["Hips", null, [0, 0.4, 0]],
  ["Spine", "Hips", [0, 0.54, 0]],
  ["Chest", "Spine", [0, 0.7, 0]],
  ["Neck", "Chest", [0, 0.82, 0]],
  ["Head", "Neck", [0, 0.92, 0.01]],
  ...sides.flatMap(([side, x]) => [
    [`${side}Ear`, "Head", [0.25 * x, 1.4, -0.02]],
    [`${side}Arm`, "Chest", [0.23 * x, 0.74, 0]],
    [`${side}ForeArm`, `${side}Arm`, [0.43 * x, 0.6, 0.01]],
    [`${side}Hand`, `${side}ForeArm`, [0.565 * x, 0.415, 0.04]],
    [`${side}UpLeg`, "Hips", [0.14 * x, 0.37, 0]],
    [`${side}Leg`, `${side}UpLeg`, [0.16 * x, 0.23, 0.025]],
    [`${side}Foot`, `${side}Leg`, [0.165 * x, 0.1, 0]],
  ]),
];
const index = (name) => BONES.findIndex(([n]) => n === name);
const bind = (name) => BONES[index(name)][2];

// ----- body ------------------------------------------------------------------

/** `{ bone, distance, color, blend }`, where blend smooths the join. */
const parts = [];
const part = (bone, distance, color = () => FUR_BODY, blend = 0.04) =>
  parts.push({ bone, distance, color, blend });

// A slightly paler chest.
const torso = (p) => {
  const chest = smooth(1.25, 0.55, hypot(p[0] / 0.17, (p[1] - 0.66) / 0.17));
  return mix3(FUR_BODY, FUR_LIGHT, chest * smooth(0.06, 0.18, p[2]) * 0.55);
};

part("Hips", ellipsoid([0, 0.42, 0], [0.245, 0.17, 0.205]), torso);
part("Spine", ellipsoid([0, 0.54, 0.02], [0.268, 0.2, 0.225]), torso, 0.09);
part("Chest", ellipsoid([0, 0.7, 0], [0.245, 0.175, 0.19]), torso, 0.08);
part("Neck", cone([0, 0.78, 0], [0, 0.93, 0.01], 0.165, 0.17), torso, 0.06);
part("Hips", ellipsoid([0, 0.42, -0.215], [0.075, 0.07, 0.065]), undefined, 0.025);

// The paler sweep across the forehead.
const face = (p) => {
  const edge = 1.425 - 0.12 * (p[0] / 0.34) ** 2;
  const sweep = smooth(edge - 0.008, edge + 0.008, p[1]) * smooth(0.02, 0.09, p[2]);
  const fade = smooth(0.36, 0.3, abs(p[0]));
  return mix3(FUR, FUR_LIGHT, sweep * fade);
};
part("Head", ellipsoid([0, 1.19, 0.01], [0.385, 0.33, 0.31]), face, 0.05);
for (const [side, x] of sides) {
  part("Head", ellipsoid([0.17 * x, 1.06, 0.045], [0.2, 0.15, 0.215]), face, 0.06);
  // Tufts of fur at the cheeks.
  const tuft = [
    cone([0.27 * x, 1.03, 0.03], [0.445 * x, 0.985, 0.015], 0.085, 0.006),
    cone([0.25 * x, 0.98, 0.04], [0.37 * x, 0.915, 0.035], 0.065, 0.005),
  ];
  for (const shape of tuft) part("Head", shape, face, 0.022);

  part(`${side}Ear`, ellipsoid([0.29 * x, 1.48, -0.02], [0.138, 0.138, 0.066]), () => FUR_BODY, 0.022);

  const [shoulder, elbow, wrist] = ["Arm", "ForeArm", "Hand"].map((n) => bind(`${side}${n}`));
  part(`${side}Arm`, cone(shoulder, elbow, 0.098, 0.084), undefined, 0.022);
  part(`${side}ForeArm`, cone(elbow, wrist, 0.088, 0.064), undefined, 0.025);

  part(`${side}UpLeg`, cone(bind(`${side}UpLeg`), bind(`${side}Leg`), 0.13, 0.11), undefined, 0.045);
  part(`${side}Leg`, cone(bind(`${side}Leg`), bind(`${side}Foot`), 0.108, 0.092), undefined, 0.03);
  part(`${side}Foot`, ellipsoid([0.17 * x, 0.067, 0.048], [0.108, 0.072, 0.15]), undefined, 0.035);
}

const shapeOf = (group) => (p) => {
  let d = Infinity;
  for (const { distance, blend } of group) {
    const other = distance(p);
    d = d === Infinity ? other : join(d, other, blend);
  }
  return d;
};

// Each arm is a surface of its own, with the shoulder a ball inside the torso.
// Joined to the body, a raised arm would drag a web of fur up with it.
const armOf = ({ bone }) => /^(Left|Right)(Fore)?Arm$/.exec(bone)?.[1];
const trunk = parts.filter((s) => !armOf(s));
const arms = sides.map(([side]) => parts.filter((s) => armOf(s) === side));
const bodyShape = shapeOf(trunk);

// Short tufts of fur ruffle the surface.
const furry = (shape) => (p) =>
  shape(p) - (noise3(p[0] * 42, p[1] * 26, p[2] * 42) - 0.5) * 0.007;

/** Joint influences and fur color at a point on the surface made of `group`. */
function surfaceAt(p, group) {
  const distances = group.map((s) => s.distance(p));
  const nearest = min(...distances);

  let color = [0, 0, 0];
  let total = 0;
  group.forEach((s, i) => {
    const w = exp(-(distances[i] - nearest) / 0.01);
    if (w < 1e-4) return;
    color = add(color, scale(s.color(p), w));
    total += w;
  });
  const grain = 0.86 + 0.28 * noise3(p[0] * 85, p[1] * 40, p[2] * 85);
  color = scale(color, grain / total);

  const bones = new Map();
  group.forEach((s, i) => {
    bones.set(s.bone, min(bones.get(s.bone) ?? Infinity, distances[i]));
  });
  const [main, closest] = [...bones].reduce((a, b) => (b[1] < a[1] ? b : a));
  // Only neighboring bones share a vertex, or a paw would drag the belly.
  const parent = BONES[index(main)][1];
  const related = (name) => name === main || name === parent || BONES[index(name)][1] === main;
  const influences = [...bones]
    .filter(([name]) => related(name))
    .map(([name, d]) => [name, exp(-(d - closest) / 0.035)])
    .sort((a, b) => b[1] - a[1])
    .slice(0, 4);
  const sum = influences.reduce((s, [, w]) => s + w, 0);
  const joints = [0, 0, 0, 0];
  const weights = [0, 0, 0, 0];
  influences.forEach(([name, w], i) => {
    joints[i] = index(name);
    weights[i] = w / sum;
  });
  return { color: linear(color), joints, weights };
}

// ----- attached pieces -------------------------------------------------------

/**
 * Rigid pieces, by node name. Their vertices are in the bind pose's space; each
 * node sits at `origin` and hangs from `bone`.
 */
const pieces = new Map();
function piece(name, bone, origin = bind(bone)) {
  if (!pieces.has(name)) pieces.set(name, { bone, origin, surfaces: new Map() });
  const { surfaces } = pieces.get(name);
  return (material, mesh, color) => {
    if (!surfaces.has(material)) surfaces.set(material, emptyMesh());
    append(surfaces.get(material), mesh, typeof color === "function" ? color : () => color);
  };
}

const speckle = (color, amount, size) => (p) =>
  scale(color, 1 - amount / 2 + amount * noise3(p[0] * size, p[1] * size, p[2] * size));

function sculptFace() {
  const head = piece("Face", "Head");

  const muzzle = union(
    [
      ellipsoid([0, 0.995, 0.255], [0.216, 0.14, 0.172]),
      ellipsoid([0, 1.085, 0.262], [0.145, 0.125, 0.152]),
    ],
    0.08,
  );
  head(
    "fur",
    surfaceNets(muzzle, [-0.25, 0.83, 0.07], [0.25, 1.24, 0.46], 0.009),
    speckle(MUZZLE, 0.12, 90),
  );

  const front = onFront(muzzle, 0, 1.085)[2];
  const nose = union(
    [
      ellipsoid([0, 1.093, front - 0.002], [0.09, 0.046, 0.052]),
      ellipsoid([0, 1.055, front - 0.004], [0.047, 0.04, 0.046]),
    ],
    0.035,
  );
  head("gloss", surfaceNets(nose, [-0.11, 0.99, front - 0.08], [0.11, 1.16, front + 0.08], 0.005), DARK);

  const either = (p) => min(muzzle(p), nose(p));
  const line = (a, b, c, d, radius, count = 28) => {
    const points = Array.from({ length: count + 1 }, (_, i) => {
      const [x, y] = logo(...bezier(a, b, c, d, i / count));
      return onFront(either, x, y, 0.001);
    });
    head("matte", tube(points, radius), DARK);
  };
  line([256, 280], [256, 288], [256, 296], [256, 308], 0.0085, 10);
  line([221, 306], [237, 322], [268, 324], [298, 299], () => 0.0095);

  for (const [side, x] of sides) {
    // Brows slant down toward the nose.
    const brow = Array.from({ length: 17 }, (_, i) => {
      const t = i / 16;
      const [bx, by] = logo(mix(167, 236, t), mix(188.5, 205.5, t) - 2 * sin(t * PI));
      return onFront(bodyShape, bx * -x, by, 0.008);
    });
    piece(`${side}Brow`, "Head", brow[8])(
      "matte",
      tube(brow, (t) => mix(0.026, 0.017, t), { flat: 0.5 }),
      BROW,
    );

    // Eyes, each its own node so that it can blink.
    const [ex, ey] = logo(256 + 50 * x, 220);
    const surface = onFront(bodyShape, ex, ey)[2];
    const center = [ex, ey, surface - 0.006];
    const eye = piece(`${side}Eye`, "Head", center);
    const turn = [0, 0.3 * x, 0];
    const out = rotate(quaternion(turn), [0, 0, 1]);
    const lid = add(center, scale(out, -0.006));
    eye("matte", solid(lid, [0.074, 0.063, 0.03], { turn }), BROW);
    eye("gloss", solid(center, [0.063, 0.052, 0.036], { turn }), EYE);
    const pupil = add(center, add(scale(out, 0.029), [-0.011 * x, -0.002, 0]));
    eye("gloss", solid(pupil, [0.035, 0.036, 0.012], { turn }), DARK);
    const glint = add(pupil, add(scale(out, 0.012), [0.014, 0.014, 0]));
    eye("glow", solid(glint, [0.012, 0.012, 0.004], { turn }), TEAL);

    const ear = piece(`${side}InnerEar`, `${side}Ear`);
    ear(
      "fur",
      solid([0.283 * x, 1.468, 0.034], [0.073, 0.073, 0.021], { turn: [0, 0.1 * x, 0] }),
      speckle(INNER_EAR, 0.14, 100),
    );
  }
}

function sculptHeadset() {
  const add_ = piece("Headset", "Head");
  const teal = (p) => mix3(TEAL_DEEP, TEAL, smooth(1.03, 1.62, p[1]));

  // The band arches behind the ears, following the logo's curve.
  const arch = Array.from({ length: 49 }, (_, i) => {
    const t = i / 48;
    const [x, y] = logo(...bezier([116, 226], [102, 40], [410, 40], [396, 226], t));
    return [x, y, -0.115 * smooth(0, 0.28, min(t, 1 - t)) - 0.01];
  });
  add_("plastic", tube(arch, 0.029, { flat: 1.45 }), teal);
  const lining = arch.slice(9, 40).map(([x, y, z]) => [x * 0.955, y - 0.024, z]);
  add_("matte", tube(lining, 0.017, { flat: 1.8 }), DARK);

  for (const [, x] of sides) {
    const turn = [0, -0.34 * x, 0];
    const q = quaternion(turn);
    const middle = [0.418 * x, 1.165, 0.005];
    const along = (d) => add(middle, rotate(q, [d * x, 0, 0]));
    const box = (d, radii) => solid(along(d), radii, { turn, square: 0.55 });
    add_("matte", box(-0.032, [0.05, 0.166, 0.135]), DARK);
    add_("plastic", box(0.026, [0.058, 0.15, 0.116]), teal);
    add_("matte", box(0.077, [0.018, 0.104, 0.066]), DARK);
    add_("plastic", box(0.086, [0.016, 0.088, 0.05]), TEAL_DARK);
  }

  // The microphone, on his right.
  const boom = Array.from({ length: 33 }, (_, i) =>
    bezier([-0.455, 1.055, 0.075], [-0.49, 0.9, 0.2], [-0.39, 0.885, 0.43], [-0.25, 0.9, 0.46], i / 32),
  );
  add_("matte", tube(boom, 0.016), DARK);
  add_("matte", solid([-0.225, 0.903, 0.467], [0.056, 0.04, 0.04], { turn: [0, 0.25, 0.15] }), DARK);
  add_("glow", solid([-0.215, 0.91, 0.506], [0.014, 0.014, 0.006], { turn: [0, 0.2, 0] }), PINK);
}

/** Where the controller's node rests, and so the center of its shape. */
const PAD_HOME = [0, 0.635, 0.405];

function sculptController() {
  const add_ = piece("Controller", "Chest", PAD_HOME);
  const unit = 0.0022;
  const at = (x, y) => [(x - 256) * unit, (420 - y) * unit];

  // The logo's outline, with its curves sampled.
  const path = [];
  const curve = (...points) => {
    for (let i = 0; i < 14; i++) path.push(at(...bezier(...points, i / 14)));
  };
  const corner = (x, y) => path.push(at(x, y));
  corner(184, 358);
  curve([328, 358], [366, 358], [388, 380], [397, 416]);
  corner(397, 416);
  curve([406, 455], [414, 492], [374, 506], [352, 478]);
  corner(352, 478);
  corner(333, 452);
  corner(179, 452);
  corner(160, 478);
  curve([160, 478], [138, 506], [98, 492], [106, 455]);
  corner(106, 455);
  curve([115, 416], [124, 380], [146, 358], [184, 358]);

  const flat = outline(path);
  const round = 0.032;
  const shell = (p) => {
    const [x, y, z] = sub(p, PAD_HOME);
    const depth = 0.043 + 0.017 * smooth(0.17, 0.3, abs(x)) * smooth(0.06, -0.08, y);
    const side = flat(x, y) + round;
    const face_ = abs(z) - depth + round;
    return min(max(side, face_), 0) + hypot(max(side, 0), max(face_, 0)) - round;
  };
  const low = add(PAD_HOME, [-0.37, -0.22, -0.08]);
  const high = add(PAD_HOME, [0.37, 0.17, 0.08]);
  add_("plastic", surfaceNets(shell, low, high, 0.007), (p) =>
    mix3(PAD_BOTTOM, PAD_TOP, smooth(-0.14, 0.1, p[1] - PAD_HOME[1])),
  );

  const place = (x, y, lift = 0) => {
    const [px, py] = at(x, y);
    return onFront(shell, PAD_HOME[0] + px, PAD_HOME[1] + py, lift);
  };
  const button = (material, x, y, radii, color, lift = 0, square = 1) =>
    add_(material, solid(place(x, y, lift), radii, { square }), color);

  // Directional pad.
  button("matte", 173, 401, [0.058, 0.021, 0.016], rgb(0x2b2536), 0, 0.3);
  button("matte", 173, 401, [0.021, 0.058, 0.0162], rgb(0x2b2536), 0, 0.3);
  for (const [x, y, hex] of [
    [339, 380, 0xffc53d],
    [318, 401, 0x2fb6ff],
    [360, 401, 0xff4f8b],
    [339, 422, 0x3ddc84],
  ]) {
    button("gloss", x, y, [0.022, 0.022, 0.017], rgb(hex), 0, 0.85);
  }
  for (const x of [239.5, 272.5]) button("plastic", x, 380.5, [0.024, 0.01, 0.01], MENU, 0, 0.7);
  for (const x of [224, 288]) {
    button("matte", x, 423, [0.044, 0.044, 0.012], rgb(0x2b2536));
    button("matte", x, 423, [0.02, 0.02, 0.024], DARK, 0.012);
    button("matte", x, 423, [0.029, 0.029, 0.011], STICK, 0.035, 0.8);
  }
  // Shoulder buttons.
  for (const x of [-1, 1]) {
    const center = add(PAD_HOME, [0.18 * x, 0.128, -0.012]);
    add_("matte", solid(center, [0.075, 0.022, 0.03], { turn: [0, 0, -0.1 * x], square: 0.6 }), MENU);
  }
}

/** The middle of a paw, measured from the wrist. */
const PALM = 0.058;

function sculptPawsAndClaws() {
  for (const [side, x] of sides) {
    const wrist = bind(`${side}Hand`);
    const near = (offset) => add(wrist, offset);
    const paw = union(
      [
        ellipsoid(near([0, -0.004, 0]), [0.066, 0.066, 0.064]),
        ellipsoid(near([0, -PALM, 0.004]), [0.092, 0.088, 0.074]),
        ...[-1, 0, 1].map((f) =>
          ellipsoid(near([0.052 * f, -0.12 + 0.008 * abs(f), 0.012]), [0.033, 0.04, 0.045]),
        ),
      ],
      0.022,
    );
    const add_ = piece(`${side}Paw`, `${side}Hand`);
    add_(
      "fur",
      surfaceNets(paw, near([-0.13, -0.2, -0.1]), near([0.13, 0.08, 0.11]), 0.007),
      speckle(FUR, 0.2, 80),
    );
    for (const f of [-1, 0, 1]) {
      const claw = Array.from({ length: 9 }, (_, i) => {
        const t = i / 8;
        const p = near([0.049 * f + 0.004 * f * t, mix(-0.07, -0.135 + 0.008 * abs(f), t), 0]);
        return onFront(paw, p[0], p[1], 0.002);
      });
      add_("plastic", tube(claw, (t) => 0.0115 * sin(0.35 + t * 2.45) + 0.001), CLAW);
    }

    const foot = parts.findLast((s) => s.bone === `${side}Foot`).distance;
    const toes = piece(`${side}Toes`, `${side}Foot`);
    for (const f of [-1, 0, 1]) {
      const claw = Array.from({ length: 9 }, (_, i) =>
        onFront(foot, 0.17 * x + 0.047 * f, mix(0.082, 0.036, i / 8), 0.001),
      );
      toes("plastic", tube(claw, (t) => 0.0105 * sin(0.35 + t * 2.45) + 0.001), CLAW);
    }
  }
}

// ----- animation -------------------------------------------------------------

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
 * Turns an arm so that the wrist reaches `target`, given relative to the chest's
 * bind position, with the elbow out to the side and low. With `hand`, the paw
 * also takes that rotation relative to the chest.
 */
function reach(turn, side, x, target, hand) {
  const world = solve({ turn, move: [0, 0, 0] });
  const chest = world.get("Chest");
  const shoulder = world.get(`${side}Arm`).position;
  const goal = add(chest.position, rotate(chest.rotation, target));
  const upperRest = sub(bind(`${side}ForeArm`), bind(`${side}Arm`));
  const lowerRest = sub(bind(`${side}Hand`), bind(`${side}ForeArm`));
  const [near, far] = [length(upperRest), length(lowerRest)];
  const distance = clamp(length(sub(goal, shoulder)), 0.05, (near + far) * 0.999);
  const along = normalize(sub(goal, shoulder));
  const pole = [x, -0.55, -0.25];
  const bend = normalize(sub(pole, scale(along, dot(pole, along))));
  const c = clamp((near ** 2 + distance ** 2 - far ** 2) / (2 * near * distance), -1, 1);
  const elbow = add(shoulder, scale(add(scale(along, c), scale(bend, sqrt(1 - c * c))), near));

  const parent = chest.rotation;
  const upper = multiply(rotationBetween(rotate(parent, upperRest), sub(elbow, shoulder)), parent);
  const lower = multiply(rotationBetween(rotate(upper, lowerRest), sub(goal, elbow)), upper);
  turn[`${side}Arm`] = multiply(inverse(parent), upper);
  turn[`${side}ForeArm`] = multiply(inverse(upper), lower);
  if (hand) turn[`${side}Hand`] = multiply(inverse(lower), multiply(parent, hand));
}

/** Puts both paws on a controller held at `position` and turned by `rotation`. */
function hold(turn, position, rotation, tap = [0, 0]) {
  for (const [i, [side, x]] of sides.entries()) {
    // Which of the controller's ends is on this side of him.
    const end = rotate(rotation, [1, 0, 0])[0] * x >= 0 ? 1 : -1;
    const grip = [(0.31 + PALM) * end, -0.045, 0.045 + tap[i]];
    const target = sub(add(position, rotate(rotation, grip)), bind("Chest"));
    // Fingers point inward across the grip, with the claws on its face.
    const fingers = rotate(rotation, normalize([-end, -0.22, 0]));
    const front = rotate(rotation, [0, 0, 1]);
    const paw = facing(front, scale(fingers, -1));
    reach(turn, side, x, target, paw);
  }
}

/** Raises one paw to `target`, a point in the bind pose's space, fingers up. */
function raise(turn, side, x, target, lean = 0) {
  const paw = facing([0, 0, 1], [sin(lean), -cos(lean), 0]);
  reach(turn, side, x, sub(target, bind("Chest")), paw);
}

/** Mirrors a left limb pose onto both sides: X turns match, Y and Z flip. */
function both(name, [x = 0, y = 0, z = 0]) {
  return { [`Left${name}`]: [x, y, z], [`Right${name}`]: [x, -y, -z] };
}

const wave = (p, cycles = 1, offset = 0) => sin(p * PI * 2 * cycles + offset);
/** 1 while `p` is between `from` and `to`, easing in and out over `edge`. */
const during = (p, from, to, edge = 0.05) =>
  smooth(from - edge, from + edge, p) * smooth(to + edge, to - edge, p);
/** How open the eyes are, closing briefly at each of `times`. */
const blink = (p, times, width = 0.018) =>
  times.reduce((open, at) => min(open, 1 - 0.92 * max(0, 1 - abs(p - at) / width)), 1);

/** Standing and showing off the controller, as in the logo. */
function idle(p) {
  const breath = wave(p);
  const smirk = during(p, 0.52, 0.74, 0.07);
  const turn = {
    Spine: [0.012 * breath],
    Chest: [-0.018 * breath],
    Head: [0.015 * breath + 0.05 * smirk, 0.1 * wave(p) * (1 - smirk), -0.09 * smirk],
    LeftEar: [0, 0, 0.2 * during(p, 0.3, 0.36, 0.02) * wave(p, 20)],
    RightEar: [0, 0, 0.06 * breath],
  };
  const position = add(PAD_HOME, [0, 0.008 * wave(p, 1, -0.5), 0]);
  const rotation = quaternion([-0.12 + 0.02 * breath, 0, -0.05 * smirk]);
  hold(turn, position, rotation);
  return {
    turn,
    controller: { position, rotation },
    eyes: blink(p, [0.16, 0.8]),
    brows: [0.012 * smirk, -0.008 * smirk],
  };
}

/** Playing: eyes on the controller, leaning into the corners. */
function play(p) {
  const steer = wave(p) * 0.8 + 0.2 * wave(p, 3);
  const mash = [during(p, 0.2, 0.45) * wave(p, 22), during(p, 0.55, 0.9) * wave(p, 26)];
  const intense = during(p, 0.55, 0.9, 0.08);
  const turn = {
    Hips: [0, 0, -0.04 * steer],
    Spine: [0.07 + 0.04 * intense, 0.05 * steer, -0.07 * steer],
    Chest: [0.02, 0.05 * steer, -0.04 * steer],
    Head: [0.17 + 0.05 * intense, 0.06 * steer, 0.04 * steer],
    ...both("Ear", [0.1 * intense, 0, 0]),
  };
  const position = [0.025 * steer, 0.59 + 0.012 * intense + 0.004 * wave(p, 11), 0.405];
  // Its face tips up toward him, with the grips nearest his body.
  const tilt = facing([0, 0.84, -0.54], [0, 0.54, 0.84]);
  const rotation = multiply(quaternion([0.05 * wave(p, 5) * intense, 0, -0.28 * steer]), tilt);
  hold(turn, position, rotation, mash.map((m) => 0.016 * m));
  return {
    turn,
    controller: { position, rotation },
    eyes: blink(p, [0.08]) * mix(1, 0.72, intense),
    brows: [-0.016 * intense, -0.016 * intense],
  };
}

const RELAXED = { ...both("Arm", [-0.05, 0, -0.2]), ...both("ForeArm", [-0.35, 0, -0.1]) };

function hello(p) {
  const swing = wave(p, 2);
  const turn = {
    ...RELAXED,
    Spine: [0, 0, -0.04],
    Chest: [0, -0.06, -0.04],
    Head: [-0.03, -0.1, 0.13 + 0.03 * swing],
    ...both("Ear", [0, 0, 0.05 * swing]),
  };
  raise(turn, "Right", -1, [-0.6 - 0.04 * swing, 0.93 + 0.015 * abs(swing), 0.16], 0.35 * swing - 0.15);
  return { turn, eyes: blink(p, [0.5], 0.03), brows: [0.018, 0.018] };
}

function cheer(p) {
  const air = max(0, sin(p * PI * 2));
  const crouch = max(0, -sin(p * PI * 2));
  const turn = {
    Spine: [0.1 * crouch - 0.08 * air],
    Head: [0.1 * crouch - 0.2 * air],
    ...both("UpLeg", [-0.55 * crouch - 0.25 * air, 0, 0.12 * air]),
    ...both("Leg", [1.0 * crouch + 0.55 * air]),
    ...both("Foot", [-0.45 * crouch + 0.25 * air]),
    ...both("Ear", [-0.2 * air]),
  };
  for (const [side, x] of sides) {
    const target = [0.63 * x, mix(0.68, 0.96, air) - 0.04 * crouch, 0.2 - 0.06 * air];
    raise(turn, side, x, target, -0.45 * x * air);
  }
  return {
    turn,
    lift: 0.2 * air,
    // Eyes shut with delight at the top of the jump.
    eyes: 1 - 0.9 * smooth(0.5, 0.9, air),
    brows: [0.025 * air, 0.025 * air],
  };
}

function walk(p) {
  const a = p * PI * 2;
  // A knee bends while its leg swings forward.
  const leg = (s, c) => ({ thigh: -0.55 * s, knee: 0.7 * max(0, c) + 0.06 });
  const left = leg(sin(a), cos(a));
  const right = leg(-sin(a), -cos(a));
  return {
    move: [0.028 * sin(a), 0, 0],
    lift: 0.02 * abs(cos(a)),
    turn: {
      Hips: [0, 0.12 * sin(a), 0.07 * cos(a)],
      Spine: [0.05, -0.07 * sin(a), -0.05 * cos(a)],
      Chest: [0.02, -0.08 * sin(a)],
      Head: [-0.05 + 0.025 * wave(p, 2), 0.04 * sin(a), -0.025 * cos(a)],
      LeftUpLeg: [left.thigh],
      RightUpLeg: [right.thigh],
      LeftLeg: [left.knee],
      RightLeg: [right.knee],
      LeftFoot: [-(left.thigh + left.knee) * 0.8],
      RightFoot: [-(right.thigh + right.knee) * 0.8],
      LeftArm: [0.5 * sin(a) - 0.05, 0, -0.17],
      RightArm: [-0.5 * sin(a) - 0.05, 0, 0.17],
      ...both("ForeArm", [-0.4, 0, -0.08]),
      ...both("Ear", [0.06 * wave(p, 2)]),
    },
  };
}

function run(p) {
  const a = p * PI * 2;
  const thigh = (s) => -0.9 * s - 0.2;
  const knee = (c) => 1.25 * max(0, c) + 0.22;
  const [lt, rt] = [thigh(sin(a)), thigh(-sin(a))];
  const [lk, rk] = [knee(cos(a)), knee(-cos(a))];
  return {
    lift: 0.075 * abs(cos(a)),
    turn: {
      Hips: [0.1, 0.16 * sin(a)],
      Spine: [0.18, -0.12 * sin(a)],
      Chest: [0.06, -0.1 * sin(a)],
      Head: [-0.28 + 0.045 * wave(p, 2), 0.05 * sin(a)],
      LeftUpLeg: [lt],
      RightUpLeg: [rt],
      LeftLeg: [lk],
      RightLeg: [rk],
      LeftFoot: [-(lt + lk) * 0.55],
      RightFoot: [-(rt + rk) * 0.55],
      LeftArm: [1.0 * sin(a) - 0.2, 0, -0.14],
      RightArm: [-1.0 * sin(a) - 0.2, 0, 0.14],
      ...both("ForeArm", [-1.1, 0, -0.06]),
      ...both("Ear", [-0.2 + 0.1 * wave(p, 2)]),
    },
    brows: [-0.014, -0.014],
  };
}

const CLIPS = {
  Idle: [4.2, idle],
  Play: [3.2, play],
  Wave: [1.6, hello],
  Cheer: [1.1, cheer],
  Walk: [0.76, walk],
  Run: [0.5, run],
};

/** Points that may touch the ground, as `[bone, offset from the bone]`. */
const CONTACTS = sides.flatMap(([side]) => [
  [`${side}Foot`, [0, -0.104, -0.05]],
  [`${side}Foot`, [0, -0.1, 0.15]],
]);

/** How far the lowest contact point of a pose is above the ground. */
const clearance = (pose) => {
  const world = solve(pose);
  return min(
    ...CONTACTS.map(([bone, offset]) => {
      const { rotation, position } = world.get(bone);
      return add(position, rotate(rotation, offset))[1];
    }),
  );
};

/** Quaternions as one flat list, each on the same side as the one before. */
function continuous(rotations) {
  let previous;
  return rotations.flatMap((q) => {
    const flip = previous && q.reduce((s, v, i) => s + v * previous[i], 0) < 0;
    previous = flip ? q.map((v) => -v) : q;
    return previous;
  });
}

// ----- assembly --------------------------------------------------------------

function bruin() {
  const builder = new GltfBuilder();
  const material = (name, roughness, extra = {}) => [
    name,
    builder.material({
      name,
      pbrMetallicRoughness: { metallicFactor: 0, roughnessFactor: roughness },
      ...extra,
    }),
  ];
  const materials = Object.fromEntries([
    material("fur", 0.88),
    material("matte", 0.62),
    material("plastic", 0.34),
    material("gloss", 0.14),
    material("glow", 1, { extensions: { KHR_materials_unlit: {} } }),
  ]);
  builder.json.extensionsUsed = ["KHR_materials_unlit"];

  const primitive = (data) => {
    if (data.positions.length > 65535) throw new Error("Too many vertices for 16-bit indices");
    return builder.primitive(
      Object.fromEntries(
        Object.entries(data).map(([key, value]) =>
          key === "material" ? [key, value] : [key, value.flat()],
        ),
      ),
    );
  };

  for (const [name, parent, position] of BONES) {
    const translation = parent ? sub(position, bind(parent)) : position;
    const children = BONES.flatMap(([, p], i) => (p === name ? [i] : []));
    builder.node({ name, translation, children }, { root: false });
  }

  const surfaces = [
    [trunk, [-0.5, -0.03, -0.34], [0.5, 1.66, 0.42]],
    ...arms.map((group, i) => {
      const x = sides[i][1];
      return [group, [min(0.08 * x, 0.68 * x), 0.31, -0.15], [max(0.08 * x, 0.68 * x), 0.88, 0.18]];
    }),
  ];
  const body = builder.mesh(
    surfaces.map(([group, low, high]) => {
      const surface = surfaceNets(furry(shapeOf(group)), low, high, 0.0125);
      const skinData = surface.positions.map((p) => surfaceAt(p, group));
      return primitive({
        ...surface,
        colors: skinData.map((v) => v.color),
        joints: skinData.map((v) => v.joints),
        weights: skinData.map((v) => v.weights),
        material: materials.fur,
      });
    }),
  );
  const skin = builder.skin(
    BONES.map((_, i) => i),
    BONES.map(([, , [x, y, z]]) => [1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0, -x, -y, -z, 1]),
  );

  sculptFace();
  sculptHeadset();
  sculptController();
  sculptPawsAndClaws();
  const nodes = new Map();
  for (const [name, { bone, origin, surfaces }] of pieces) {
    const mesh = builder.mesh(
      [...surfaces].map(([m, data]) =>
        primitive({
          ...data,
          positions: data.positions.map((p) => sub(p, origin)),
          material: materials[m],
        }),
      ),
    );
    const node = builder.node(
      { name, mesh, translation: sub(origin, bind(bone)) },
      { root: false },
    );
    builder.json.nodes[index(bone)].children.push(node);
    nodes.set(name, { node, bone, origin });
  }
  for (const node of builder.json.nodes) {
    if (node.children?.length === 0) delete node.children;
  }

  const skinned = builder.node({ name: "Body", mesh: body, skin }, { root: false });
  builder.node({ name: "Bruin", children: [index("Hips"), skinned] });

  for (const [name, [duration, animate]] of Object.entries(CLIPS)) {
    const frames = max(2, Math.round(duration * 30));
    const times = Array.from({ length: frames + 1 }, (_, i) => (i / frames) * duration);
    const poses = times.map((t) => {
      const pose = { move: [0, 0, 0], lift: 0, eyes: 1, brows: [0, 0], ...animate(t / duration) };
      // Put whatever is lowest on the ground, so that feet never float.
      pose.move = add(pose.move, [0, pose.lift - clearance(pose), 0]);
      return pose;
    });
    const channel = (node, path, values) => ({ node, path, times, values });
    const channels = BONES.map(([bone]) =>
      channel(index(bone), "rotation", continuous(poses.map((pose) => quaternion(pose.turn[bone])))),
    );
    channels.push(
      channel(index("Hips"), "translation", poses.flatMap((pose) => add(bind("Hips"), pose.move))),
    );

    // Every clip sets the controller and face, so that none lingers from another.
    const pad = nodes.get("Controller");
    const held = poses.map((pose) => pose.controller ?? { position: PAD_HOME, hidden: true });
    channels.push(
      channel(pad.node, "translation", held.flatMap((c) => sub(c.position, bind(pad.bone)))),
      channel(pad.node, "rotation", continuous(held.map((c) => c.rotation ?? [0, 0, 0, 1]))),
      channel(pad.node, "scale", held.flatMap((c) => (c.hidden ? [0.001, 0.001, 0.001] : [1, 1, 1]))),
    );
    sides.forEach(([side], i) => {
      const eye = nodes.get(`${side}Eye`);
      channels.push(channel(eye.node, "scale", poses.flatMap((pose) => [1, pose.eyes, 1])));
      const brow = nodes.get(`${side}Brow`);
      const rest = sub(brow.origin, bind(brow.bone));
      channels.push(
        channel(brow.node, "translation", poses.flatMap((pose) => add(rest, [0, pose.brows[i], 0]))),
      );
    });
    builder.animation(name, channels);
  }
  return builder.glb();
}

const output = new URL("../assets/bruin.glb", import.meta.url);
const bytes = bruin();
await writeFile(output, bytes);
console.log(`Wrote assets/bruin.glb (${(bytes.length / 1024 / 1024).toFixed(2)} MB)`);
