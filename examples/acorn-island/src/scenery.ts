/** Everything standing on the island: plants, rocks, the bridge and platforms. */
import type { Engine, Entity, Material, Vec3 } from "game-engine";
import { blade, floatingRock, flower, lumps, MeshBuilder, mushroomCap } from "./meshes";
import { fbm, mix, noise, random, smooth } from "./noise";
import { LAKE, SEA, spiral, type Terrain } from "./terrain";
import type { Textures } from "./textures";

export const START: Vec3 = [4, 3, 45];
const BRIDGE = { from: [-23.9, 35.9] as const, to: [-28.4, 25.9] as const };
const SKY_ISLAND: Vec3 = [-57.5, 16.5, -29];

export interface Scenery {
  /** Moves rafts and platforms. Call before the engine steps. */
  update(time: number): void;
  /** Mushroom caps, which bounce whoever lands on them. */
  bouncy: Set<Entity>;
  /** Where the golden acorns go; a function for those on moving things. */
  acorns: (Vec3 | (() => Vec3))[];
}

export function createScenery(
  engine: Engine,
  terrain: Terrain,
  textures: Textures,
  materials: { terrain: Material; water: Material },
): Scenery {
  const { heightAt, surfaceAt, normalAt } = terrain;
  const matte = (options: Parameters<Engine["createMaterial"]>[0]) =>
    engine.createMaterial({ roughness: 0.95, ...options });
  const wood = matte({ texture: textures.wood });
  const darkWood = matte({ texture: textures.bark, color: "#d9c4b0" });
  const stone = matte({ texture: textures.rock, color: "#e8e4dc" });

  const unitBox = engine.createBox();
  /** A solid box of any size. */
  const block = (size: Vec3, position: Vec3, material: Material, yaw = 0, solid = true) =>
    engine.spawn({
      mesh: unitBox,
      material,
      position,
      euler: [0, yaw, 0],
      scale: size,
      collider: solid ? unitBox : undefined,
    });

  /** Whether a spot is open grass, away from paths, water and the start. */
  const meadow = (x: number, z: number, clear: number) =>
    heightAt(x, z) > 1.05 &&
    surfaceAt(x, z)[0] > 0.85 &&
    Math.hypot(x - START[0], z - START[2]) > clear &&
    [
      [clear * 0.4, 0],
      [-clear * 0.4, 0],
      [0, clear * 0.4],
      [0, -clear * 0.4],
    ].every(([dx, dz]) => surfaceAt(x + dx!, z + dz!)[3] < 0.3);

  // ----- trees ---------------------------------------------------------------

  const trunkMesh = engine.createCylinder({
    radiusTop: 0.2,
    radiusBottom: 0.4,
    height: 3,
    segments: 12,
  });
  const trunkCollider = engine.createCylinder({
    radiusTop: 0.3,
    radiusBottom: 0.38,
    height: 3,
    segments: 8,
  });
  const barkMaterial = matte({ texture: textures.bark, textureRepeat: [2, 1.5] });
  const leafMaterial = matte({
    texture: textures.leaves,
    sway: 0.13,
    roughness: 1,
  });
  const crowns = [1, 2, 3].map((seed) => {
    const next = random(seed * 17);
    const clumps = [{ center: [0, 0.35, 0] as Vec3, radii: [1.55, 1.35, 1.55] as Vec3 }];
    for (let i = 0; i < 6; i++) {
      const angle = (i / 6) * Math.PI * 2 + next();
      const size = 0.72 + next() * 0.4;
      clumps.push({
        center: [Math.cos(angle) * 1.15, next() * 1.3 - 0.4, Math.sin(angle) * 1.15],
        radii: [size, size * 0.85, size],
      });
    }
    clumps.push({ center: [0.15, 1.65, -0.1], radii: [0.9, 0.75, 0.9] });
    return lumps(engine, clumps, {
      roughness: 0.5,
      seed,
      detail: 2,
      color: ([x, y, z]) => {
        const up = smooth(-1.2, 2.2, y);
        const warm = fbm(x * 0.9, z * 0.9, 2, 0, seed + 5);
        return [mix(0.62, 1, up) + warm * 0.15, mix(0.7, 1, up), mix(0.62, 0.8, up), 0.25 + up * 0.75];
      },
    });
  });

  const tree = (x: number, y: number, z: number, scale: number, variant: number) => {
    const root = engine.spawn({
      position: [x, y - 0.15, z],
      euler: [0, variant * 2.1 + x, 0],
      scale,
    });
    engine.spawn({
      parent: root,
      mesh: trunkMesh,
      material: barkMaterial,
      position: [0, 1.5, 0],
      collider: trunkCollider,
    });
    engine.spawn({
      parent: root,
      mesh: crowns[variant % crowns.length]!,
      material: leafMaterial,
      position: [0, 3.7, 0],
    });
  };

  const placed: [number, number][] = [];
  const next = random(101);
  for (let tries = 0; tries < 2500 && placed.length < 46; tries++) {
    const x = next() * 130 - 65;
    const z = next() * 130 - 65;
    // Groves rather than an even sprinkling.
    if (noise(x * 0.07, z * 0.07, 0, 102) < 0.45 || !meadow(x, z, 7)) continue;
    if (placed.some(([px, pz]) => Math.hypot(x - px, z - pz) < 5.2)) continue;
    if (Math.hypot(x - 29, z + 27) < 24) continue;
    placed.push([x, z]);
    tree(x, heightAt(x, z), z, 0.85 + next() * 0.4, placed.length);
  }

  // ----- rocks ---------------------------------------------------------------

  const boulders = [4, 5, 6].map((seed) =>
    lumps(engine, [{ center: [0, 0, 0], radii: [1, 0.78, 0.9] }], {
      roughness: 0.75,
      seed: seed + 70,
      detail: 2,
    }),
  );
  let rocks = 0;
  for (let tries = 0; tries < 1200 && rocks < 34; tries++) {
    const x = next() * 140 - 70;
    const z = next() * 140 - 70;
    const height = heightAt(x, z);
    if (height < -0.6 || surfaceAt(x, z)[3] > 0.1 || normalAt(x, z)[1] < 0.9) continue;
    if (Math.hypot(x - START[0], z - START[2]) < 6) continue;
    const size = 0.25 + next() ** 2 * 1.2;
    const mesh = boulders[rocks % boulders.length]!;
    engine.spawn({
      mesh,
      material: stone,
      position: [x, height + size * 0.22, z],
      euler: [next() * 0.3, next() * 6, next() * 0.3],
      scale: size,
      collider: mesh,
    });
    rocks++;
  }

  // ----- grass and flowers ---------------------------------------------------

  const grassMaterial = matte({
    sway: 0.3,
    fadeDistance: 58,
    doubleSided: true,
    roughness: 1,
  });
  const PATCH = 9;
  const petals: Vec3[] = [
    [1, 1, 0.96],
    [1, 0.55, 0.75],
    [0.62, 0.66, 1],
    [1, 0.85, 0.2],
    [1, 0.42, 0.3],
  ];
  for (let pz = -72; pz < 72; pz += PATCH) {
    for (let px = -72; px < 72; px += PATCH) {
      const builder = new MeshBuilder();
      const next = random(((px + 100) * 977 + pz) | 0);
      for (let gz = 0; gz < PATCH; gz += 0.34) {
        for (let gx = 0; gx < PATCH; gx += 0.34) {
          const x = px + gx + next() * 0.3;
          const z = pz + gz + next() * 0.3;
          const height = heightAt(x, z);
          if (height < 0.15) continue;
          const thick = fbm(x * 0.16, z * 0.16, 3, 0, 110);
          const root: Vec3 = [x, height - 0.04, z];
          const [grass, , sand] = surfaceAt(x, z);
          // Tall reeds fringe the lake and river.
          const shore = height < 1.05 && Math.hypot(x, z) < 52 && sand > 0.2;
          if (shore && next() < 0.2) {
            blade(builder, root, 0.7 + next() * 0.7, 0.035, next() * 6.3, 0.2, [0.22, 0.38, 0.12], [0.72, 0.78, 0.36]);
            continue;
          }
          if (grass < 0.82 || height < 1.0 || next() > 0.42 + thick * 0.75) continue;
          const dry = fbm(x * 0.055, z * 0.055, 2, 0, 111);
          const base: Vec3 = [0.2 + dry * 0.16, 0.4 + dry * 0.08, 0.09];
          const tip: Vec3 = [0.4 + dry * 0.42, 0.68 + dry * 0.08, 0.17];
          const tall = 0.13 + thick ** 2 * 0.42 + next() * 0.12;
          blade(builder, root, tall, 0.028 + next() * 0.022, next() * 6.3, 0.05 + next() * 0.15, base, tip);
          const bloom = noise(x * 0.19, z * 0.19, 0, 112);
          if (bloom > 0.66 && next() < 0.07) {
            const color = petals[Math.floor(noise(x * 0.07, z * 0.07, 0, 113) * 17) % petals.length]!;
            flower(builder, root, 0.28 + next() * 0.2, color);
          }
        }
      }
      if (builder.vertices === 0) continue;
      engine.spawn({
        mesh: builder.build(engine),
        material: grassMaterial,
        castShadow: false,
      });
    }
  }

  // ----- the bridge ----------------------------------------------------------

  const [ax, az] = BRIDGE.from;
  const [bx, bz] = BRIDGE.to;
  const span = Math.hypot(bx - ax, bz - az);
  const yaw = Math.atan2(bx - ax, bz - az);
  const [ha, hb] = [heightAt(ax, az), heightAt(bx, bz)];
  const deck = (t: number): Vec3 => [
    mix(ax, bx, t),
    mix(ha, hb, t) + Math.sin(t * Math.PI) * 0.55,
    mix(az, bz, t),
  ];
  const PLANKS = 22;
  const across: Vec3 = [Math.cos(yaw), 0, -Math.sin(yaw)];
  for (let i = 0; i <= PLANKS; i++) {
    const [x, y, z] = deck(i / PLANKS);
    block([2.7, 0.2, span / PLANKS - 0.04], [x, y - 0.08, z], wood, yaw);
    if (i % 4 !== 1 && i !== PLANKS) continue;
    for (const side of [-1.3, 1.3]) {
      block([0.18, 1.1, 0.18], [x + across[0] * side, y + 0.4, z + across[2] * side], darkWood, yaw);
    }
  }
  for (let i = 0; i < 8; i++) {
    const [x0, y0, z0] = deck(i / 8);
    const [x1, y1, z1] = deck((i + 1) / 8);
    for (const side of [-1.3, 1.3]) {
      const rail = block(
        [0.12, 0.12, Math.hypot(x1 - x0, y1 - y0, z1 - z0) + 0.05],
        [(x0 + x1) / 2 + across[0] * side, (y0 + y1) / 2 + 0.88, (z0 + z1) / 2 + across[2] * side],
        darkWood,
      );
      rail.setEuler(-Math.atan2(y1 - y0, Math.hypot(x1 - x0, z1 - z0)), yaw, 0);
    }
  }

  // ----- the sky island and platforms ----------------------------------------

  const sky = floatingRock(engine, 5.6, 6);
  engine.spawn({ mesh: sky, material: materials.terrain, position: SKY_ISLAND, collider: sky });
  tree(SKY_ISLAND[0] - 2.8, SKY_ISLAND[1], SKY_ISLAND[2] + 1.6, 0.9, 1);
  const meadowAloft = new MeshBuilder();
  const scatter = random(207);
  for (let i = 0; i < 420; i++) {
    const angle = scatter() * Math.PI * 2;
    const radius = Math.sqrt(scatter()) * 4.9;
    const root: Vec3 = [
      SKY_ISLAND[0] + Math.cos(angle) * radius,
      SKY_ISLAND[1] - 0.03,
      SKY_ISLAND[2] + Math.sin(angle) * radius,
    ];
    if (i % 17 === 0) flower(meadowAloft, root, 0.3, petals[i % petals.length]!);
    else blade(meadowAloft, root, 0.18 + scatter() * 0.26, 0.035, angle * 3, 0.1, [0.2, 0.42, 0.1], [0.45, 0.72, 0.2]);
  }
  engine.spawn({ mesh: meadowAloft.build(engine), material: grassMaterial, castShadow: false });

  /** A wooden platform, whose deck is the top of the returned entity. */
  const platform = (width: number, depth: number) => {
    const root = engine.spawn();
    for (let i = 0; i < 5; i++) {
      engine.spawn({
        parent: root,
        mesh: unitBox,
        material: i % 2 ? wood : darkWood,
        position: [((i - 2) * width) / 5, -0.16, 0],
        scale: [width / 5 - 0.03, 0.3, depth],
        collider: unitBox,
      });
    }
    return root;
  };
  const lift = platform(3.4, 3.4);
  const stepping = platform(2.6, 2.6);
  stepping.position = [-47.4, 9.4, -19];
  const rafts = [platform(2.8, 2.8), platform(2.4, 2.4)];

  const waterAt = (x: number, z: number) => SEA + engine.waterHeight(materials.water, x, z);

  // ----- mushrooms -----------------------------------------------------------

  const stemMesh = engine.createCylinder({ radiusTop: 0.45, radiusBottom: 0.65, height: 1.4 });
  const capMesh = mushroomCap(engine, 1.65, 0.95);
  const stemMaterial = matte({ color: "#f4e6cc" });
  const capMaterial = matte({ texture: textures.mushroom, roughness: 0.55 });
  const bouncy = new Set<Entity>();
  const mushroom = (x: number, z: number) => {
    const y = heightAt(x, z);
    engine.spawn({ mesh: stemMesh, material: stemMaterial, position: [x, y + 0.65, z], collider: stemMesh });
    bouncy.add(
      engine.spawn({ mesh: capMesh, material: capMaterial, position: [x, y + 1.35, z], collider: capMesh }),
    );
    return y + 2.3;
  };
  const high = mushroom(-12, -24);
  mushroom(-31, 13);
  mushroom(19, -2);

  // ----- where the golden acorns are -----------------------------------------

  const above = (x: number, z: number, lift = 0.75): Vec3 => [x, heightAt(x, z) + lift, z];
  /** The first dry sand walking outward from the center. */
  const beach = (angle: number): Vec3 => {
    let r = 66;
    while (r > 40 && heightAt(Math.cos(angle) * r, Math.sin(angle) * r) < 0.6) r -= 0.5;
    return above(Math.cos(angle) * r, Math.sin(angle) * r);
  };
  const middle = deck(0.5);
  const ridge = spiral(0.52);

  return {
    bouncy,
    acorns: [
      above(10, 34),
      [middle[0], middle[1] + 0.75, middle[2]],
      () => {
        const [x, y, z] = rafts[0]!.position;
        return [x, y + 0.85, z];
      },
      beach(1.15),
      above(-31, -9),
      above(-34, -33),
      [SKY_ISLAND[0] + 1, SKY_ISLAND[1] + 0.85, SKY_ISLAND[2] - 1.5],
      above(40, 19),
      above(29, -27, 1),
      [ridge[0], ridge[1] + 0.8, ridge[2]],
      [-12, high + 4.6, -24],
      () => [-70, waterAt(-70, 2) + 0.35, 2],
    ],
    update(time) {
      // Rafts drift across the lake, riding the waves.
      rafts.forEach((raft, i) => {
        const swing = Math.sin(time * 0.22 + i * 2.6);
        const x = LAKE.x + swing * 6.5;
        const z = LAKE.z + (i === 0 ? -3.2 : 3.4);
        const y = waterAt(x, z) * 0.8 + 0.36;
        raft.position = [x, y, z];
        raft.setEuler(
          (waterAt(x, z - 1.2) - waterAt(x, z + 1.2)) * 0.12,
          swing * 0.15,
          (waterAt(x + 1.2, z) - waterAt(x - 1.2, z)) * 0.12,
        );
      });
      // A lift from the Sunny Ledge up to the sky island, pausing at each end.
      const t = smooth(0.18, 0.82, Math.abs(((time / 11) % 1) * 2 - 1));
      lift.position = [mix(-43.4, -50.2, t), mix(12.45, 16.45, t), -29];
      stepping.position = [-47.4, 9.4 + Math.sin(time * 0.7) * 1.6, -19];
    },
  };
}
