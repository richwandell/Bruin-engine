// Helpers for sculpting models in code: vectors, rotations, signed distance
// shapes, surface meshing and a few ready-made solids.

const { sin, cos, min, max, abs, floor, ceil, sqrt, hypot, sign, PI } = Math;

// ----- vectors ---------------------------------------------------------------

export const add = (a, b) => [a[0] + b[0], a[1] + b[1], a[2] + b[2]];
export const sub = (a, b) => [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
export const scale = (a, s) => [a[0] * s, a[1] * s, a[2] * s];
export const dot = (a, b) => a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
export const cross = (a, b) => [
  a[1] * b[2] - a[2] * b[1],
  a[2] * b[0] - a[0] * b[2],
  a[0] * b[1] - a[1] * b[0],
];
export const length = (a) => hypot(a[0], a[1], a[2]);
export const normalize = (a) => scale(a, 1 / (length(a) || 1));
export const clamp = (v, lo = 0, hi = 1) => max(lo, min(hi, v));
export const mix = (a, b, t) => a + (b - a) * t;
export const mix3 = (a, b, t) => [mix(a[0], b[0], t), mix(a[1], b[1], t), mix(a[2], b[2], t)];
export const smooth = (lo, hi, v) => {
  const t = clamp((v - lo) / (hi - lo));
  return t * t * (3 - 2 * t);
};
/** A point on a cubic Bézier curve. */
export const bezier = (a, b, c, d, t) =>
  a.map((_, i) => {
    const u = 1 - t;
    return u * u * u * a[i] + 3 * u * u * t * b[i] + 3 * u * t * t * c[i] + t * t * t * d[i];
  });

// ----- rotations, as [x, y, z, w] ---------------------------------------------

export const multiply = ([ax, ay, az, aw], [bx, by, bz, bw]) => [
  aw * bx + ax * bw + ay * bz - az * by,
  aw * by - ax * bz + ay * bw + az * bx,
  aw * bz + ax * by - ay * bx + az * bw,
  aw * bw - ax * bx - ay * by - az * bz,
];

/** Radians about X, then Y, then Z; quaternions pass through unchanged. */
export function quaternion(turn = []) {
  if (turn.length === 4) return turn;
  const [x = 0, y = 0, z = 0] = turn;
  const about = (axis, angle) => {
    const out = [0, 0, 0, cos(angle / 2)];
    out[axis] = sin(angle / 2);
    return out;
  };
  return multiply(about(2, z), multiply(about(1, y), about(0, x)));
}

export const rotate = (q, v) => {
  const u = [q[0], q[1], q[2]];
  const t = scale(cross(u, v), 2);
  return add(add(v, scale(t, q[3])), cross(u, t));
};

export const inverse = ([x, y, z, w]) => [-x, -y, -z, w];

/** The shortest rotation taking one direction to another. */
export function rotationBetween(from, to) {
  const [a, b] = [normalize(from), normalize(to)];
  const q = [...cross(a, b), 1 + dot(a, b)];
  const size = hypot(...q);
  return q.map((v) => v / size);
}

/** The rotation that turns +Z toward `front` and then +Y as near `up` as it can. */
export function facing(front, up) {
  const first = rotationBetween([0, 0, 1], front);
  const z = normalize(front);
  const flat = (v) => normalize(sub(v, scale(z, dot(v, z))));
  const [from, to] = [flat(rotate(first, [0, 1, 0])), flat(up)];
  const angle = Math.atan2(dot(cross(from, to), z), dot(from, to));
  const roll = [...scale(z, sin(angle / 2)), cos(angle / 2)];
  return multiply(roll, first);
}

// ----- color and noise --------------------------------------------------------

const toLinear = (c) => (c <= 0.04045 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4);
/** `0xrrggbb` as sRGB components. */
export const rgb = (hex) => [(hex >> 16) & 255, (hex >> 8) & 255, hex & 255].map((v) => v / 255);
/** sRGB components as a linear vertex color. */
export const linear = (color) => [...color.map((c) => toLinear(clamp(c))), 1];

export function noise3(x, y, z) {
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

// ----- signed distance shapes -------------------------------------------------

/** A capsule whose radius changes from one end to the other. */
export const cone = (a, b, ra, rb) => (p) => {
  const ab = sub(b, a);
  const t = clamp(dot(sub(p, a), ab) / dot(ab, ab));
  return length(sub(p, add(a, scale(ab, t)))) - mix(ra, rb, t);
};

export const ellipsoid = (center, radii) => (p) => {
  const q = sub(p, center);
  const k0 = hypot(q[0] / radii[0], q[1] / radii[1], q[2] / radii[2]);
  const k1 = hypot(q[0] / radii[0] ** 2, q[1] / radii[1] ** 2, q[2] / radii[2] ** 2);
  return k1 > 0 ? (k0 * (k0 - 1)) / k1 : -min(...radii);
};

/** Joins two distances, rounding off the crease over about `blend`. */
export const join = (a, b, blend) => {
  const h = clamp(0.5 + (0.5 * (a - b)) / blend);
  return mix(a, b, h) - blend * h * (1 - h);
};

export const union =
  (shapes, blend = 0.03) =>
  (p) =>
    shapes.reduce((d, shape) => (d === Infinity ? shape(p) : join(d, shape(p), blend)), Infinity);

/** Signed distance to a closed 2D outline. */
export function outline(points) {
  return (x, y) => {
    let best = Infinity;
    let inside = false;
    for (let i = 0, j = points.length - 1; i < points.length; j = i++) {
      const [ax, ay] = points[j];
      const [bx, by] = points[i];
      const [ex, ey] = [bx - ax, by - ay];
      const t = clamp(((x - ax) * ex + (y - ay) * ey) / (ex * ex + ey * ey || 1));
      best = min(best, hypot(x - ax - ex * t, y - ay - ey * t));
      if (ay > y !== by > y && x < ax + (ex * (y - ay)) / ey) inside = !inside;
    }
    return inside ? -best : best;
  };
}

/** The point where a line toward -Z first meets a shape, `lift` out from it. */
export function onFront(field, x, y, lift = 0) {
  let z = 1;
  for (let i = 0; i < 400 && z > -1; i++) {
    const d = field([x, y, z]);
    if (d < 0.0004) return [x, y, z + lift];
    z -= max(d * 0.7, 0.0004);
  }
  throw new Error(`No surface in front of ${x}, ${y}`);
}

// ----- meshes ----------------------------------------------------------------

export const emptyMesh = () => ({ positions: [], normals: [], colors: [], indices: [] });

/** Surface nets: one vertex in each grid cell that the surface passes through. */
export function surfaceNets(field, low, high, cell) {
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
            for (let a = 0; a < 3; a++) sum[a] += mix(corners[from][a], corners[to][a], t);
            crossings++;
          }
        }
        if (crossings === 0) continue;
        cellVertex[id(i, j, k)] = positions.length;
        positions.push(add(point(i, j, k), scale(sum, cell / crossings)));
      }
    }
  }

  const e = cell * 0.3;
  const normals = positions.map((p) =>
    normalize(
      [0, 1, 2].map((a) => {
        const offset = [0, 0, 0];
        offset[a] = e;
        return field(add(p, offset)) - field(sub(p, offset));
      }),
    ),
  );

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
          ].map(
            ([a, b]) =>
              cellVertex[id(i - a * u[0] - b * w[0], j - a * u[1] - b * w[1], k - a * u[2] - b * w[2])],
          );
          if (quad.includes(-1)) continue;
          for (const tri of [
            [quad[0], quad[1], quad[2]],
            [quad[0], quad[2], quad[3]],
          ]) {
            const [a, b, c] = tri.map((t) => positions[t]);
            const front = cross(sub(b, a), sub(c, a));
            const outward = add(normals[tri[0]], add(normals[tri[1]], normals[tri[2]]));
            indices.push(...(dot(front, outward) >= 0 ? tri : [tri[0], tri[2], tri[1]]));
          }
        }
      }
    }
  }
  return { positions, normals, indices };
}

/** Appends vertices to a mesh. `color(p)` returns sRGB components. */
export function append(target, { positions, normals, indices }, color) {
  const base = target.positions.length;
  for (const p of positions) {
    target.positions.push(p);
    target.colors.push(linear(color(p)));
  }
  target.normals.push(...normals);
  target.indices.push(...indices.map((i) => i + base));
}

/**
 * A superellipsoid: an ellipsoid when `square` is 1, and closer to a rounded
 * box as it falls toward 0.
 */
export function solid(center, radii, { turn, square = 1, segments = 28, rings = 18 } = {}) {
  const q = quaternion(turn);
  const power = (v, e) => sign(v) * abs(v) ** e;
  const mesh = { positions: [], normals: [], indices: [] };
  for (let i = 0; i <= rings; i++) {
    const phi = (i / rings - 0.5) * PI;
    for (let j = 0; j <= segments; j++) {
      const theta = (j / segments) * PI * 2;
      // The shape's poles are on its Y axis.
      const parts = [
        [cos(phi), cos(theta)],
        [sin(phi), 1],
        [cos(phi), -sin(theta)],
      ];
      const at = (e) =>
        parts.map(([a, b], axis) =>
          axis === 1 ? power(a, e) : power(a, e) * power(b, e),
        );
      const p = at(square).map((v, a) => v * radii[a]);
      const n = at(2 - square).map((v, a) => v / radii[a]);
      mesh.positions.push(add(center, rotate(q, p)));
      mesh.normals.push(rotate(q, normalize(n)));
    }
  }
  const row = segments + 1;
  for (let i = 0; i < rings; i++) {
    for (let j = 0; j < segments; j++) {
      const a = i * row + j;
      if (i !== 0) mesh.indices.push(a, a + 1, a + row);
      if (i !== rings - 1) mesh.indices.push(a + 1, a + row + 1, a + row);
    }
  }
  return mesh;
}

/**
 * A tube with rounded ends along `points`. `radius(t)` is its half width at
 * `t` along it, and `flat` squashes it toward the `normal` direction.
 */
export function tube(points, radius, { segments = 14, flat = 1, normal = [0, 0, 1] } = {}) {
  const mesh = { positions: [], normals: [], indices: [] };
  const last = points.length - 1;
  const direction = (i) => normalize(sub(points[min(i + 1, last)], points[max(i - 1, 0)]));
  const rings = [];
  const CAP = 5;
  for (let i = -CAP; i <= last + CAP; i++) {
    const j = clamp(i, 0, last);
    const tilt = (abs(i - j) / CAP) * (PI / 2);
    const end = i < 0 ? -1 : i > last ? 1 : 0;
    rings.push({ j, along: end * sin(tilt), around: end ? sqrt(max(0, 1 - sin(tilt) ** 2)) : 1 });
  }
  for (const { j, along, around } of rings) {
    const t = direction(j);
    const side = normalize(cross(normal, t));
    const up = cross(t, side);
    const r = typeof radius === "function" ? radius(j / last) : radius;
    for (let s = 0; s <= segments; s++) {
      const a = (s / segments) * PI * 2;
      const offset = add(scale(side, cos(a) * around), scale(up, sin(a) * around * flat));
      mesh.positions.push(add(points[j], scale(add(offset, scale(t, along)), r)));
      const n = add(scale(side, cos(a) * around), scale(up, (sin(a) * around) / flat));
      mesh.normals.push(normalize(add(n, scale(t, along))));
    }
  }
  const row = segments + 1;
  for (let i = 0; i < rings.length - 1; i++) {
    for (let s = 0; s < segments; s++) {
      const a = i * row + s;
      mesh.indices.push(a, a + 1, a + row, a + 1, a + row + 1, a + row);
    }
  }
  return mesh;
}
