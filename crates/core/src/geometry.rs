//! CPU side triangle meshes and primitive generators.
//!
//! Conventions: right handed, +Y up, counter-clockwise front faces, and UV
//! `(0, 0)` at the top-left of a texture.

use glam::{Mat4, Vec2, Vec3, Vec4};
use std::f32::consts::{PI, TAU};
use std::fmt;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Aabb {
    pub min: Vec3,
    pub max: Vec3,
}

impl Aabb {
    pub fn from_points(points: &[Vec3]) -> Self {
        let mut min = Vec3::splat(f32::INFINITY);
        let mut max = Vec3::splat(f32::NEG_INFINITY);
        for &p in points {
            min = min.min(p);
            max = max.max(p);
        }
        Self { min, max }
    }

    pub fn center(&self) -> Vec3 {
        (self.min + self.max) * 0.5
    }

    pub fn half_extents(&self) -> Vec3 {
        (self.max - self.min) * 0.5
    }

    pub fn overlaps(&self, other: &Aabb) -> bool {
        self.min.cmple(other.max).all() && self.max.cmpge(other.min).all()
    }

    /// Grown by `margin` on every side.
    pub fn expanded(&self, margin: f32) -> Self {
        Self {
            min: self.min - Vec3::splat(margin),
            max: self.max + Vec3::splat(margin),
        }
    }

    /// The smallest box around both.
    pub fn union(self, other: Aabb) -> Self {
        Self {
            min: self.min.min(other.min),
            max: self.max.max(other.max),
        }
    }

    /// The axis aligned box around this one after an affine transform.
    pub fn transformed(&self, matrix: Mat4) -> Self {
        let center = matrix.transform_point3(self.center());
        let half = self.half_extents();
        let extent: Vec3 = matrix.x_axis.truncate().abs() * half.x
            + matrix.y_axis.truncate().abs() * half.y
            + matrix.z_axis.truncate().abs() * half.z;
        Self {
            min: center - extent,
            max: center + extent,
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum GeometryError {
    Empty,
    BadLength(&'static str),
    BadWeights,
    IndexOutOfRange(u32),
    NotFinite,
}

impl fmt::Display for GeometryError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Empty => write!(f, "geometry has no vertices"),
            Self::BadLength(what) => write!(f, "{what} has the wrong length"),
            Self::BadWeights => write!(f, "joint weights must be finite and not negative"),
            Self::IndexOutOfRange(i) => write!(f, "index {i} is out of range"),
            Self::NotFinite => write!(f, "geometry contains NaN or infinite values"),
        }
    }
}

impl std::error::Error for GeometryError {}

#[derive(Clone, Debug)]
pub struct Geometry {
    pub positions: Vec<Vec3>,
    pub normals: Vec<Vec3>,
    pub uvs: Vec<Vec2>,
    /// Linear RGBA per vertex, or empty for plain white.
    pub colors: Vec<Vec4>,
    pub indices: Vec<u32>,
    pub bounds: Aabb,
    /// Up to four joints influencing each vertex, or empty if not skinned.
    pub joints: Vec<[u16; 4]>,
    /// The influence of each of those joints, summing to 1.
    pub weights: Vec<[f32; 4]>,
    /// For each joint, the bind pose box of the vertices it influences.
    joint_bounds: Vec<Option<Aabb>>,
}

#[derive(Default)]
struct Builder {
    positions: Vec<Vec3>,
    normals: Vec<Vec3>,
    uvs: Vec<Vec2>,
    indices: Vec<u32>,
}

impl Builder {
    fn vertex(&mut self, position: Vec3, normal: Vec3, uv: Vec2) -> u32 {
        self.positions.push(position);
        self.normals.push(normal);
        self.uvs.push(uv);
        self.positions.len() as u32 - 1
    }

    fn triangle(&mut self, a: u32, b: u32, c: u32) {
        self.indices.extend_from_slice(&[a, b, c]);
    }

    fn finish(self) -> Geometry {
        let bounds = Aabb::from_points(&self.positions);
        Geometry {
            positions: self.positions,
            normals: self.normals,
            uvs: self.uvs,
            colors: Vec::new(),
            indices: self.indices,
            bounds,
            joints: Vec::new(),
            weights: Vec::new(),
            joint_bounds: Vec::new(),
        }
    }
}

impl Geometry {
    /// Builds a mesh from flat arrays. All but `positions` may be empty:
    /// normals are then computed, UVs zeroed, vertices white and used in order.
    /// `colors` is linear RGBA.
    pub fn from_buffers(
        positions: &[f32],
        normals: &[f32],
        uvs: &[f32],
        colors: &[f32],
        indices: &[u32],
    ) -> Result<Self, GeometryError> {
        if positions.is_empty() {
            return Err(GeometryError::Empty);
        }
        if !positions.len().is_multiple_of(3) {
            return Err(GeometryError::BadLength("positions"));
        }
        let count = positions.len() / 3;
        if !normals.is_empty() && normals.len() != count * 3 {
            return Err(GeometryError::BadLength("normals"));
        }
        if !uvs.is_empty() && uvs.len() != count * 2 {
            return Err(GeometryError::BadLength("uvs"));
        }
        if !colors.is_empty() && colors.len() != count * 4 {
            return Err(GeometryError::BadLength("colors"));
        }
        if positions
            .iter()
            .chain(normals)
            .chain(uvs)
            .chain(colors)
            .any(|v| !v.is_finite())
        {
            return Err(GeometryError::NotFinite);
        }
        let indices: Vec<u32> = if indices.is_empty() {
            (0..count as u32).collect()
        } else {
            indices.to_vec()
        };
        if !indices.len().is_multiple_of(3) {
            return Err(GeometryError::BadLength("indices"));
        }
        if let Some(&bad) = indices.iter().find(|&&i| i as usize >= count) {
            return Err(GeometryError::IndexOutOfRange(bad));
        }

        let positions: Vec<Vec3> = positions
            .as_chunks()
            .0
            .iter()
            .copied()
            .map(Vec3::from_array)
            .collect();
        let normals = if normals.is_empty() {
            compute_normals(&positions, &indices)
        } else {
            normals
                .as_chunks()
                .0
                .iter()
                .copied()
                .map(Vec3::from_array)
                .collect()
        };
        let uvs = if uvs.is_empty() {
            vec![Vec2::ZERO; count]
        } else {
            uvs.as_chunks()
                .0
                .iter()
                .copied()
                .map(Vec2::from_array)
                .collect()
        };
        let colors = colors
            .as_chunks()
            .0
            .iter()
            .copied()
            .map(Vec4::from_array)
            .collect();
        let bounds = Aabb::from_points(&positions);
        Ok(Self {
            positions,
            normals,
            uvs,
            colors,
            indices,
            bounds,
            joints: Vec::new(),
            weights: Vec::new(),
            joint_bounds: Vec::new(),
        })
    }

    /// Adds skinning data: four joint indices and weights per vertex. Weights
    /// are normalized, and the index of an unused influence is ignored.
    pub fn with_skinning(
        mut self,
        mut joints: Vec<[u16; 4]>,
        mut weights: Vec<[f32; 4]>,
    ) -> Result<Self, GeometryError> {
        if joints.len() != self.positions.len() || weights.len() != self.positions.len() {
            return Err(GeometryError::BadLength("joints and weights"));
        }
        for w in &mut weights {
            if w.iter().any(|v| !v.is_finite() || *v < 0.0) {
                return Err(GeometryError::BadWeights);
            }
            let sum: f32 = w.iter().sum();
            if sum > 1e-6 && sum.is_finite() {
                *w = w.map(|v| v / sum);
            } else {
                *w = [1.0, 0.0, 0.0, 0.0];
            }
        }
        for (vertex, weight) in joints.iter_mut().zip(&weights) {
            for (joint, &w) in vertex.iter_mut().zip(weight) {
                if w == 0.0 {
                    *joint = 0;
                }
            }
        }
        let count = joints.iter().flatten().max().map_or(0, |&j| j as usize + 1);
        let mut joint_bounds: Vec<Option<Aabb>> = vec![None; count];
        for ((&position, vertex), weight) in self.positions.iter().zip(&joints).zip(&weights) {
            for (&joint, &w) in vertex.iter().zip(weight) {
                if w > 0.0 {
                    let point = Aabb {
                        min: position,
                        max: position,
                    };
                    let slot = &mut joint_bounds[joint as usize];
                    *slot = Some(slot.map_or(point, |b| b.union(point)));
                }
            }
        }
        self.joints = joints;
        self.weights = weights;
        self.joint_bounds = joint_bounds;
        Ok(self)
    }

    /// How many joints a skin needs in order to drive this mesh; 0 if it has no
    /// skinning data.
    pub fn joint_count(&self) -> usize {
        self.joint_bounds.len()
    }

    /// A box containing the posed mesh, without posing every vertex: each vertex
    /// is a weighted average of points inside its joints' transformed boxes.
    /// `palette` must have at least [`Geometry::joint_count`] matrices.
    pub fn skinned_bounds(&self, palette: &[Mat4]) -> Aabb {
        self.joint_bounds
            .iter()
            .zip(palette)
            .filter_map(|(bounds, &matrix)| bounds.map(|b| b.transformed(matrix)))
            .reduce(Aabb::union)
            .unwrap_or(self.bounds)
    }

    /// Vertex positions in the pose given by `palette`, as the GPU computes them.
    pub fn skinned_positions(&self, palette: &[Mat4]) -> Vec<Vec3> {
        self.positions
            .iter()
            .zip(&self.joints)
            .zip(&self.weights)
            .map(|((&position, joints), weights)| {
                joints
                    .iter()
                    .zip(weights)
                    .filter(|(_, &w)| w > 0.0)
                    .map(|(&j, &w)| palette[j as usize].transform_point3(position) * w)
                    .sum()
            })
            .collect()
    }

    /// Vertex data as `[px, py, pz, nx, ny, nz, u, v]` per vertex.
    pub fn interleaved(&self) -> Vec<f32> {
        let mut out = Vec::with_capacity(self.positions.len() * 8);
        for ((p, n), uv) in self.positions.iter().zip(&self.normals).zip(&self.uvs) {
            out.extend_from_slice(&[p.x, p.y, p.z, n.x, n.y, n.z, uv.x, uv.y]);
        }
        out
    }

    pub fn triangles(&self) -> impl Iterator<Item = [Vec3; 3]> + '_ {
        self.indices.as_chunks::<3>().0.iter().map(|t| {
            [
                self.positions[t[0] as usize],
                self.positions[t[1] as usize],
                self.positions[t[2] as usize],
            ]
        })
    }

    pub fn cuboid(width: f32, height: f32, depth: f32) -> Self {
        let half = Vec3::new(width, height, depth) * 0.5;
        // (normal, u axis, v axis) with u × v = normal.
        let faces = [
            (Vec3::X, Vec3::NEG_Z, Vec3::Y),
            (Vec3::NEG_X, Vec3::Z, Vec3::Y),
            (Vec3::Y, Vec3::X, Vec3::NEG_Z),
            (Vec3::NEG_Y, Vec3::X, Vec3::Z),
            (Vec3::Z, Vec3::X, Vec3::Y),
            (Vec3::NEG_Z, Vec3::NEG_X, Vec3::Y),
        ];
        let mut b = Builder::default();
        for (n, u, v) in faces {
            let corners = [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)];
            let ids = corners.map(|(s, t): (f32, f32)| {
                let p = (n + u * s + v * t) * half;
                b.vertex(p, n, Vec2::new((s + 1.0) * 0.5, (1.0 - t) * 0.5))
            });
            b.triangle(ids[0], ids[1], ids[2]);
            b.triangle(ids[0], ids[2], ids[3]);
        }
        b.finish()
    }

    /// A flat plane in XZ facing +Y.
    pub fn plane(width: f32, depth: f32) -> Self {
        let (x, z) = (width * 0.5, depth * 0.5);
        let mut b = Builder::default();
        let a = b.vertex(Vec3::new(-x, 0.0, -z), Vec3::Y, Vec2::new(0.0, 0.0));
        let c = b.vertex(Vec3::new(x, 0.0, -z), Vec3::Y, Vec2::new(1.0, 0.0));
        let d = b.vertex(Vec3::new(x, 0.0, z), Vec3::Y, Vec2::new(1.0, 1.0));
        let e = b.vertex(Vec3::new(-x, 0.0, z), Vec3::Y, Vec2::new(0.0, 1.0));
        b.triangle(a, e, d);
        b.triangle(a, d, c);
        b.finish()
    }

    pub fn sphere(radius: f32, segments: u32, rings: u32) -> Self {
        let segments = segments.clamp(3, 512);
        let rings = rings.clamp(2, 512);
        let mut b = Builder::default();
        for i in 0..=rings {
            let v = i as f32 / rings as f32;
            let phi = v * PI;
            for j in 0..=segments {
                let u = j as f32 / segments as f32;
                let theta = u * TAU;
                let n = Vec3::new(phi.sin() * theta.cos(), phi.cos(), -phi.sin() * theta.sin());
                b.vertex(n * radius, n, Vec2::new(u, v));
            }
        }
        let row = segments + 1;
        for i in 0..rings {
            for j in 0..segments {
                let a = i * row + j;
                let bottom = a + row;
                let d = a + 1;
                // One triangle of each quad is degenerate at the poles.
                if i != 0 {
                    b.triangle(a, bottom, d);
                }
                if i != rings - 1 {
                    b.triangle(d, bottom, bottom + 1);
                }
            }
        }
        b.finish()
    }

    /// A capped cylinder along Y. A radius of zero at one end makes a cone.
    pub fn cylinder(radius_top: f32, radius_bottom: f32, height: f32, segments: u32) -> Self {
        let segments = segments.clamp(3, 512);
        let half = height * 0.5;
        let mut b = Builder::default();
        for (i, (radius, y)) in [(radius_top, half), (radius_bottom, -half)]
            .into_iter()
            .enumerate()
        {
            for j in 0..=segments {
                let u = j as f32 / segments as f32;
                let (sin, cos) = (u * TAU).sin_cos();
                let slope = radius_bottom - radius_top;
                let n = Vec3::new(cos * height, slope, -sin * height).normalize_or_zero();
                b.vertex(
                    Vec3::new(cos * radius, y, -sin * radius),
                    n,
                    Vec2::new(u, i as f32),
                );
            }
        }
        let row = segments + 1;
        for j in 0..segments {
            let (a, bottom) = (j, j + row);
            if radius_top > 0.0 {
                b.triangle(a, bottom, a + 1);
            }
            if radius_bottom > 0.0 {
                b.triangle(a + 1, bottom, bottom + 1);
            }
        }
        for (radius, y, normal) in [
            (radius_top, half, Vec3::Y),
            (radius_bottom, -half, Vec3::NEG_Y),
        ] {
            if radius <= 0.0 {
                continue;
            }
            let center = b.vertex(Vec3::new(0.0, y, 0.0), normal, Vec2::splat(0.5));
            let first = center + 1;
            for j in 0..=segments {
                let (sin, cos) = (j as f32 / segments as f32 * TAU).sin_cos();
                b.vertex(
                    Vec3::new(cos * radius, y, -sin * radius),
                    normal,
                    Vec2::new(0.5 + cos * 0.5, 0.5 - sin * 0.5 * normal.y),
                );
            }
            for j in 0..segments {
                if normal.y > 0.0 {
                    b.triangle(center, first + j, first + j + 1);
                } else {
                    b.triangle(center, first + j + 1, first + j);
                }
            }
        }
        b.finish()
    }

    /// A ring around the Y axis.
    pub fn torus(radius: f32, tube: f32, segments: u32, tube_segments: u32) -> Self {
        let segments = segments.clamp(3, 512);
        let tube_segments = tube_segments.clamp(3, 512);
        let mut b = Builder::default();
        for i in 0..=tube_segments {
            let v = i as f32 / tube_segments as f32;
            let (ps, pc) = (v * TAU).sin_cos();
            for j in 0..=segments {
                let u = j as f32 / segments as f32;
                let (ts, tc) = (u * TAU).sin_cos();
                let n = Vec3::new(pc * tc, ps, -pc * ts);
                let ring = Vec3::new(radius * tc, 0.0, -radius * ts);
                b.vertex(ring + n * tube, n, Vec2::new(u, 1.0 - v));
            }
        }
        let row = segments + 1;
        for i in 0..tube_segments {
            for j in 0..segments {
                let a = i * row + j;
                let up = a + row;
                b.triangle(a, a + 1, up);
                b.triangle(a + 1, up + 1, up);
            }
        }
        b.finish()
    }
}

/// Area weighted smooth vertex normals.
fn compute_normals(positions: &[Vec3], indices: &[u32]) -> Vec<Vec3> {
    let mut normals = vec![Vec3::ZERO; positions.len()];
    for t in indices.as_chunks::<3>().0 {
        let [a, b, c] = [t[0] as usize, t[1] as usize, t[2] as usize];
        let n = (positions[b] - positions[a]).cross(positions[c] - positions[a]);
        normals[a] += n;
        normals[b] += n;
        normals[c] += n;
    }
    for n in &mut normals {
        *n = n.try_normalize().unwrap_or(Vec3::Y);
    }
    normals
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every triangle must be non-degenerate and wound so that its face normal
    /// agrees with its vertex normals.
    fn assert_well_formed(name: &str, g: &Geometry) {
        assert_eq!(g.positions.len(), g.normals.len());
        assert_eq!(g.positions.len(), g.uvs.len());
        for t in g.indices.as_chunks::<3>().0 {
            let [a, b, c] = [t[0] as usize, t[1] as usize, t[2] as usize];
            let face = (g.positions[b] - g.positions[a]).cross(g.positions[c] - g.positions[a]);
            assert!(face.length() > 1e-7, "{name}: degenerate triangle {t:?}");
            let vertex = g.normals[a] + g.normals[b] + g.normals[c];
            assert!(face.dot(vertex) > 0.0, "{name}: inverted triangle {t:?}");
        }
    }

    #[test]
    fn primitives_are_well_formed() {
        assert_well_formed("cuboid", &Geometry::cuboid(1.0, 2.0, 3.0));
        assert_well_formed("plane", &Geometry::plane(4.0, 2.0));
        assert_well_formed("sphere", &Geometry::sphere(1.0, 16, 8));
        assert_well_formed("cylinder", &Geometry::cylinder(0.5, 0.5, 2.0, 12));
        assert_well_formed("cone", &Geometry::cylinder(0.0, 1.0, 2.0, 12));
        assert_well_formed("inverted cone", &Geometry::cylinder(1.0, 0.0, 2.0, 12));
        assert_well_formed("torus", &Geometry::torus(1.0, 0.25, 24, 12));
    }

    #[test]
    fn custom_geometry_gets_normals_and_default_indices() {
        let tri = [0., 0., 0., 1., 0., 0., 0., 1., 0.];
        let g = Geometry::from_buffers(&tri, &[], &[], &[], &[]).unwrap();
        assert_eq!(g.indices, vec![0, 1, 2]);
        assert_eq!(g.normals, vec![Vec3::Z; 3]);
        assert_eq!(g.interleaved().len(), 24);
    }

    #[test]
    fn custom_geometry_is_validated() {
        let tri = [0., 0., 0., 1., 0., 0., 0., 1., 0.];
        let build = |p: &[f32], i: &[u32]| Geometry::from_buffers(p, &[], &[], &[], i).unwrap_err();
        assert_eq!(build(&[], &[]), GeometryError::Empty);
        assert_eq!(build(&tri[..8], &[]), GeometryError::BadLength("positions"));
        assert_eq!(build(&tri, &[0, 1]), GeometryError::BadLength("indices"));
        assert_eq!(build(&tri, &[0, 1, 3]), GeometryError::IndexOutOfRange(3));
        assert_eq!(build(&[f32::NAN; 9], &[]), GeometryError::NotFinite);
    }
}
