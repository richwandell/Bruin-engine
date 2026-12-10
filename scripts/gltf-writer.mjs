// A minimal glTF 2.0 and PNG writer, used to generate the demo's models and the
// browser tests' fixtures.

import { crc32, deflateSync } from "node:zlib";

/** Encodes an RGBA PNG. `pixel(x, y)` returns `[r, g, b, a]`, top row first. */
export function png(width, height, pixel) {
  const rows = Buffer.alloc(height * (width * 4 + 1));
  for (let y = 0; y < height; y++) {
    for (let x = 0; x < width; x++) {
      rows.set(pixel(x, y), y * (width * 4 + 1) + 1 + x * 4);
    }
  }
  const chunk = (type, data) => {
    const body = Buffer.concat([Buffer.from(type), data]);
    const out = Buffer.alloc(body.length + 8);
    out.writeUInt32BE(data.length, 0);
    body.copy(out, 4);
    out.writeUInt32BE(crc32(body), body.length + 4);
    return out;
  };
  const header = Buffer.alloc(13);
  header.writeUInt32BE(width, 0);
  header.writeUInt32BE(height, 4);
  header.set([8, 6, 0, 0, 0], 8); // 8 bits per channel, RGBA
  return Buffer.concat([
    Buffer.from([137, 80, 78, 71, 13, 10, 26, 10]),
    chunk("IHDR", header),
    chunk("IDAT", deflateSync(rows)),
    chunk("IEND", Buffer.alloc(0)),
  ]);
}

const WIDTHS = { SCALAR: 1, VEC2: 2, VEC3: 3, VEC4: 4, MAT4: 16 };

export class GltfBuilder {
  json = {
    asset: { version: "2.0", generator: "bruin-engine scripts/gltf-writer.mjs" },
    scene: 0,
    scenes: [{ nodes: [] }],
    nodes: [],
    meshes: [],
    materials: [],
    textures: [],
    images: [],
    samplers: [],
    accessors: [],
    bufferViews: [],
  };
  #chunks = [];
  #length = 0;

  #view(bytes) {
    const padded = Buffer.alloc(Math.ceil(bytes.length / 4) * 4);
    padded.set(bytes);
    this.json.bufferViews.push({ buffer: 0, byteOffset: this.#length, byteLength: bytes.length });
    this.#chunks.push(padded);
    this.#length += padded.length;
    return this.json.bufferViews.length - 1;
  }

  #accessor(array, componentType, type) {
    const width = WIDTHS[type];
    const accessor = {
      bufferView: this.#view(Buffer.from(array.buffer)),
      componentType,
      count: array.length / width,
      type,
    };
    // A loop, since a large mesh has too many values to spread into Math.min.
    accessor.min = Array(width).fill(Infinity);
    accessor.max = Array(width).fill(-Infinity);
    for (let i = 0; i < array.length; i++) {
      const c = i % width;
      accessor.min[c] = Math.min(accessor.min[c], array[i]);
      accessor.max[c] = Math.max(accessor.max[c], array[i]);
    }
    return this.json.accessors.push(accessor) - 1;
  }

  /** Adds an embedded image and returns the index of a texture using it. */
  texture(pngBytes, sampler = {}) {
    const image = this.json.images.push({
      bufferView: this.#view(pngBytes),
      mimeType: "image/png",
    });
    const samplerIndex = this.json.samplers.push(sampler);
    return this.json.textures.push({ source: image - 1, sampler: samplerIndex - 1 }) - 1;
  }

  material(material) {
    return this.json.materials.push(material) - 1;
  }

  /**
   * A mesh primitive from flat arrays; only `positions` is required. Each of the
   * morph `targets` is `{ positions, normals? }`: what it adds to each vertex.
   */
  primitive({ positions, normals, uvs, colors, joints, weights, indices, targets, material }) {
    const float = (values, type) => this.#accessor(Float32Array.from(values), 5126, type);
    const attributes = { POSITION: float(positions, "VEC3") };
    if (normals) attributes.NORMAL = float(normals, "VEC3");
    if (uvs) attributes.TEXCOORD_0 = float(uvs, "VEC2");
    if (colors) attributes.COLOR_0 = float(colors, "VEC4");
    if (joints) {
      attributes.JOINTS_0 = this.#accessor(Uint16Array.from(joints), 5123, "VEC4");
      attributes.WEIGHTS_0 = float(weights, "VEC4");
    }
    const primitive = { attributes, material };
    if (targets) {
      primitive.targets = targets.map((target) => {
        const added = { POSITION: float(target.positions, "VEC3") };
        if (target.normals) added.NORMAL = float(target.normals, "VEC3");
        return added;
      });
    }
    if (indices) {
      primitive.indices = this.#accessor(Uint16Array.from(indices), 5123, "SCALAR");
    }
    return primitive;
  }

  /** `names` names the morph targets, and `weights` are what they start at. */
  mesh(primitives, { names, weights } = {}) {
    const mesh = { primitives, weights };
    if (names) mesh.extras = { targetNames: names };
    return this.json.meshes.push(mesh) - 1;
  }

  /** Adds a skin from joint node indices and their inverse bind matrices. */
  skin(joints, matrices) {
    const inverseBindMatrices = this.#accessor(Float32Array.from(matrices.flat()), 5126, "MAT4");
    this.json.skins ??= [];
    return this.json.skins.push({ joints, inverseBindMatrices }) - 1;
  }

  /** Channels are `{ node, path, times, values, interpolation? }`. */
  animation(name, channels) {
    const animation = { name, samplers: [], channels: [] };
    for (const { node, path, times, values, interpolation } of channels) {
      const sampler = animation.samplers.push({
        input: this.#accessor(Float32Array.from(times), 5126, "SCALAR"),
        output: this.#accessor(
          Float32Array.from(values),
          5126,
          path === "rotation" ? "VEC4" : "VEC3",
        ),
        interpolation,
      });
      animation.channels.push({ sampler: sampler - 1, target: { node, path } });
    }
    this.json.animations ??= [];
    this.json.animations.push(animation);
  }

  /** Adds a node, to the scene unless it will be another node's child. */
  node(node, { root = true } = {}) {
    const index = this.json.nodes.push(node) - 1;
    if (root) this.json.scenes[0].nodes.push(index);
    return index;
  }

  #document(uri) {
    const json = { ...this.json, buffers: [{ byteLength: this.#length, uri }] };
    // glTF does not allow empty arrays.
    for (const [key, value] of Object.entries(json)) {
      if (Array.isArray(value) && value.length === 0) delete json[key];
    }
    return Buffer.from(JSON.stringify(json));
  }

  /** `.gltf` JSON referring to `uri`, and the binary to serve there. */
  gltf(uri) {
    return { json: this.#document(uri), bin: Buffer.concat(this.#chunks) };
  }

  /** A single file binary `.glb`. */
  glb() {
    const chunk = (type, data, fill) => {
      const length = Math.ceil(data.length / 4) * 4;
      const out = Buffer.alloc(8 + length, fill);
      out.writeUInt32LE(length, 0);
      out.write(type, 4, "latin1");
      data.copy(out, 8);
      return out;
    };
    const body = Buffer.concat([
      chunk("JSON", this.#document(undefined), 0x20),
      chunk("BIN\0", Buffer.concat(this.#chunks), 0),
    ]);
    const header = Buffer.alloc(12);
    header.write("glTF", 0, "latin1");
    header.writeUInt32LE(2, 4);
    header.writeUInt32LE(12 + body.length, 8);
    return Buffer.concat([header, body]);
  }
}
