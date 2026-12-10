// Small models with predictable renderings, served to the browser tests.

import { GltfBuilder, png } from "../scripts/gltf-writer.mjs";

/** A 2×2 square facing +Z, with (0, 0) UVs at its top left. */
const QUAD = {
  positions: [-1, -1, 0, 1, -1, 0, 1, 1, 0, -1, 1, 0],
  uvs: [0, 1, 1, 1, 1, 0, 0, 0],
  indices: [0, 1, 2, 0, 2, 3],
};

const NEAREST = { magFilter: 9728, minFilter: 9728, wrapS: 33071, wrapT: 33071 };

function quad(material, extra = {}) {
  const builder = new GltfBuilder();
  const index = builder.material(material(builder));
  const mesh = builder.mesh([builder.primitive({ ...QUAD, ...extra, material: index })]);
  builder.node({ mesh });
  return builder;
}

/** A gray surface whose normal map tilts every normal by `y`. */
function normalMapped(y) {
  const length = Math.hypot(y, 1);
  const encode = (v) => Math.round((v / length) * 127.5 + 127.5);
  return quad((builder) => ({
    pbrMetallicRoughness: {
      baseColorFactor: [0.3, 0.3, 0.3, 1],
      metallicFactor: 0,
      roughnessFactor: 1,
    },
    normalTexture: {
      index: builder.texture(png(4, 4, () => [128, encode(y), encode(1), 255])),
    },
  })).glb();
}

/** What a target adds to each corner of the square, the same for all four. */
const all = (x, y, z) => Array(4).fill([x, y, z]).flat();

/**
 * A small green square with morph targets that move it right and up. It starts
 * as far up as the file's own weight puts it: not at all.
 */
function morphing() {
  const builder = new GltfBuilder();
  const material = builder.material({
    pbrMetallicRoughness: { baseColorFactor: [0, 1, 0, 1] },
    extensions: { KHR_materials_unlit: {} },
  });
  builder.json.extensionsUsed = ["KHR_materials_unlit"];
  const mesh = builder.mesh(
    [
      builder.primitive({
        ...QUAD,
        positions: QUAD.positions.map((v) => v * 0.2),
        targets: [{ positions: all(0.5, 0, 0) }, { positions: all(0, 0.6, 0) }],
        material,
      }),
    ],
    { names: ["right", "up"], weights: [0, 0] },
  );
  builder.node({ name: "Square", mesh });
  return builder.glb();
}

/** A gray square with one target that turns its normals from +Z to +X. */
function turning() {
  const builder = new GltfBuilder();
  const material = builder.material({
    pbrMetallicRoughness: {
      baseColorFactor: [0.5, 0.5, 0.5, 1],
      metallicFactor: 0,
      roughnessFactor: 1,
    },
  });
  const mesh = builder.mesh(
    [
      builder.primitive({
        ...QUAD,
        normals: all(0, 0, 1),
        targets: [{ positions: all(0, 0, 0), normals: all(1, 0, -1) }],
        material,
      }),
    ],
    { names: ["turn"] },
  );
  builder.node({ mesh });
  return builder.glb();
}

/**
 * A small green square bound to one joint, with a clip that slides the joint
 * from x = -0.5 to x = 0.5. The mesh node is placed far away, which skinning
 * must ignore.
 */
function skinned({ morph = false } = {}) {
  const builder = new GltfBuilder();
  const material = builder.material({
    pbrMetallicRoughness: { baseColorFactor: [0, 1, 0, 1] },
    extensions: { KHR_materials_unlit: {} },
  });
  builder.json.extensionsUsed = ["KHR_materials_unlit"];
  const mesh = builder.mesh([
    builder.primitive({
      ...QUAD,
      positions: QUAD.positions.map((v) => v * 0.2),
      joints: Array(16).fill(0),
      weights: Array(4).fill([1, 0, 0, 0]).flat(),
      targets: morph ? [{ positions: all(0, 0.6, 0) }] : undefined,
      material,
    }),
  ], { names: morph ? ["up"] : undefined });
  const joint = builder.node({ name: "Joint" });
  const skin = builder.skin([joint], [[1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1]]);
  builder.node({ name: "Mesh", mesh, skin, translation: [100, 0, 0] });
  builder.animation("Move", [
    { node: joint, path: "translation", times: [0, 1], values: [-0.5, 0, 0, 0.5, 0, 0] },
  ]);
  return builder.glb();
}

export function fixtures() {
  // Unlit, masked: texture alpha 0 on the left half and 1 on the right.
  const cutout = quad(
    (builder) => ({
      pbrMetallicRoughness: {
        baseColorTexture: {
          index: builder.texture(
            png(2, 1, (x) => [255, 255, 255, x === 0 ? 0 : 255]),
            NEAREST,
          ),
        },
      },
      alphaMode: "MASK",
      extensions: { KHR_materials_unlit: {} },
    }),
    { colors: Array(4).fill([0, 1, 0, 1]).flat() },
  );
  cutout.json.extensionsUsed = ["KHR_materials_unlit"];
  const external = cutout.gltf("cutout.bin");

  const draco = quad(() => ({}));
  draco.json.extensionsRequired = ["KHR_draco_mesh_compression"];

  const brokenImage = quad((builder) => ({
    pbrMetallicRoughness: {
      baseColorTexture: { index: builder.texture(Buffer.from("not a png")) },
      metallicRoughnessTexture: { index: builder.texture(png(1, 1, () => [0, 0, 0, 255])) },
    },
  }));

  return {
    "skinned.glb": skinned(),
    "morph-skinned.glb": skinned({ morph: true }),
    "morph.glb": morphing(),
    "morph-normals.glb": turning(),
    "cutout.gltf": external.json,
    "cutout.bin": external.bin,
    "remote.gltf": quad(() => ({})).gltf("https://example.com/data.bin").json,
    "draco.glb": draco.glb(),
    "broken-image.glb": brokenImage.glb(),
    "normal-flat.glb": normalMapped(0),
    "normal-up.glb": normalMapped(0.7),
    "normal-down.glb": normalMapped(-0.7),
  };
}
