//! CPU side triangle meshes and primitive generators.
//!
//! Conventions: right handed, +Y up, counter-clockwise front faces, and UV
//! `(0, 0)` at the top-left of a texture.

use glam::{Mat4, Vec2, Vec3, Vec4};
use std::borrow::Cow;
use std::f32::consts::{PI, TAU};
use std::fmt;

/// Upper bound on the morph targets of one mesh.
pub const MAX_MORPH_TARGETS: usize = 256;
/// A morph weight closer to 0 than this changes nothing.
pub const MORPH_EPSILON: f32 = 1e-5;

/// A second shape of a mesh, as the difference from it. Each is added to the
/// mesh in proportion to a weight, as for Blender's shape keys.
#[derive(Clone, Debug)]
pub struct MorphTarget {
    pub name: String,
    /// What is added to each vertex's position.
    pub positions: Vec<Vec3>,
    /// What is added to each vertex's normal, or empty.
    pub normals: Vec<Vec3>,
}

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
    BadOutline,
    TooManyTargets,
}

impl fmt::Display for GeometryError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Empty => write!(f, "geometry has no vertices"),
            Self::BadLength(what) => write!(f, "{what} has the wrong length"),
            Self::BadWeights => write!(f, "joint weights must be finite and not negative"),
            Self::IndexOutOfRange(i) => write!(f, "index {i} is out of range"),
            Self::NotFinite => write!(f, "geometry contains NaN or infinite values"),
            Self::TooManyTargets => write!(
                f,
                "a mesh may have at most {MAX_MORPH_TARGETS} morph targets"
            ),
            Self::BadOutline => write!(
                f,
                "an outline needs a positive height and at least 3 corners that do not cross, \
                 or 2 if it is open"
            ),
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
    pub morphs: Vec<MorphTarget>,
    /// The weight each target starts with, one per target.
    pub morph_defaults: Vec<f32>,
    /// For each target, the box around what it adds to the positions.
    morph_bounds: Vec<Aabb>,
}

/// Positive when the corners run from +X toward +Y.
fn signed_area(points: &[Vec2]) -> f32 {
    (0..points.len())
        .map(|i| points[i].perp_dot(points[(i + 1) % points.len()]))
        .sum::<f32>()
        * 0.5
}

/// Whether any two sides of a closed outline pass through each other.
fn crosses_itself(points: &[Vec2]) -> bool {
    let side = |a: Vec2, b: Vec2, p: Vec2| (b - a).perp_dot(p - a);
    let count = points.len();
    (0..count).any(|i| {
        let (a, b) = (points[i], points[(i + 1) % count]);
        (i + 2..count).any(|j| {
            let (c, d) = (points[j], points[(j + 1) % count]);
            side(a, b, c) * side(a, b, d) < 0.0 && side(c, d, a) * side(c, d, b) < 0.0
        })
    })
}

/// Splits a simple polygon with a positive area into triangles, by clipping
/// off one corner at a time. `None` if its edges cross.
fn triangulate(points: &[Vec2]) -> Option<Vec<[u32; 3]>> {
    let turn = |a: Vec2, b: Vec2, c: Vec2| (b - a).perp_dot(c - a);
    let mut left: Vec<usize> = (0..points.len()).collect();
    let mut triangles = Vec::with_capacity(points.len() - 2);
    let (mut i, mut misses) = (0, 0);
    while left.len() > 3 {
        let n = left.len();
        let [p, q, r] = [left[(i + n - 1) % n], left[i % n], left[(i + 1) % n]];
        let [a, b, c] = [points[p], points[q], points[r]];
        let bend = turn(a, b, c);
        // A corner in a straight line goes without leaving a triangle.
        let straight = bend.abs() < 1e-7;
        let ear = bend > 0.0
            && !left.iter().any(|&k| {
                let m = points[k];
                ![a, b, c].contains(&m)
                    && turn(a, b, m) >= 0.0
                    && turn(b, c, m) >= 0.0
                    && turn(c, a, m) >= 0.0
            });
        if ear || straight {
            if ear {
                triangles.push([p as u32, q as u32, r as u32]);
            }
            left.remove(i % n);
            misses = 0;
        } else {
            i += 1;
            misses += 1;
            if misses > n {
                return None;
            }
        }
    }
    triangles.push([left[0] as u32, left[1] as u32, left[2] as u32]);
    Some(triangles)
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
            morphs: Vec::new(),
            morph_defaults: Vec::new(),
            morph_bounds: Vec::new(),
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
            morphs: Vec::new(),
            morph_defaults: Vec::new(),
            morph_bounds: Vec::new(),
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

    /// Adds morph targets. `defaults` are their starting weights; any missing
    /// are 0, and extra ones are ignored.
    pub fn with_morphs(
        mut self,
        morphs: Vec<MorphTarget>,
        mut defaults: Vec<f32>,
    ) -> Result<Self, GeometryError> {
        if morphs.len() > MAX_MORPH_TARGETS {
            return Err(GeometryError::TooManyTargets);
        }
        let count = self.positions.len();
        for target in &morphs {
            if target.positions.len() != count
                || !(target.normals.is_empty() || target.normals.len() == count)
            {
                return Err(GeometryError::BadLength("a morph target"));
            }
            if !target
                .positions
                .iter()
                .chain(&target.normals)
                .all(|v| v.is_finite())
            {
                return Err(GeometryError::NotFinite);
            }
        }
        defaults.resize(morphs.len(), 0.0);
        if !defaults.iter().all(|w| w.is_finite()) {
            return Err(GeometryError::NotFinite);
        }
        self.morph_bounds = morphs
            .iter()
            .map(|target| Aabb::from_points(&target.positions))
            .collect();
        self.morphs = morphs;
        self.morph_defaults = defaults;
        Ok(self)
    }

    /// The targets that change the mesh at these weights, with their weights.
    pub fn active_morphs<'a>(&self, weights: &'a [f32]) -> impl Iterator<Item = (usize, f32)> + 'a {
        weights
            .iter()
            .take(self.morphs.len())
            .enumerate()
            .filter(|(_, w)| w.abs() > MORPH_EPSILON)
            .map(|(i, &w)| (i, w))
    }

    /// A box containing the mesh at these morph weights, without moving every
    /// vertex.
    pub fn morphed_bounds(&self, weights: &[f32]) -> Aabb {
        self.active_morphs(weights)
            .fold(self.bounds, |bounds, (i, w)| {
                let moved = self.morph_bounds[i];
                let (a, b) = (moved.min * w, moved.max * w);
                Aabb {
                    min: bounds.min + a.min(b),
                    max: bounds.max + a.max(b),
                }
            })
    }

    /// The furthest any vertex can be moved by these morph weights.
    pub fn morph_reach(&self, weights: &[f32]) -> f32 {
        self.active_morphs(weights)
            .map(|(i, w)| {
                let moved = self.morph_bounds[i];
                moved.min.abs().max(moved.max.abs()).length() * w.abs()
            })
            .sum()
    }

    /// Vertex positions at these morph weights, in the mesh's own space.
    pub fn morphed_positions(&self, weights: &[f32]) -> Cow<'_, [Vec3]> {
        let mut out = Cow::Borrowed(&self.positions[..]);
        for (i, w) in self.active_morphs(weights) {
            for (position, &added) in out.to_mut().iter_mut().zip(&self.morphs[i].positions) {
                *position += added * w;
            }
        }
        out
    }

    /// Vertex positions in the pose given by `palette`, as the GPU computes them.
    pub fn skinned_positions(&self, palette: &[Mat4]) -> Vec<Vec3> {
        self.skin(&self.positions, palette)
    }

    /// `positions`, one per vertex of this mesh, moved by its joints.
    pub fn skin(&self, positions: &[Vec3], palette: &[Mat4]) -> Vec<Vec3> {
        positions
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
        self.triangles_of(&self.positions)
    }

    /// The mesh's triangles with its vertices at `positions`.
    pub fn triangles_of<'a>(
        &'a self,
        positions: &'a [Vec3],
    ) -> impl Iterator<Item = [Vec3; 3]> + 'a {
        self.indices
            .as_chunks::<3>()
            .0
            .iter()
            .map(move |t| t.map(|i| positions[i as usize]))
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

    /// A shape drawn on the ground and pulled up to `height`: `points` are
    /// `[x, z]` corners, in either direction round.
    ///
    /// A `closed` outline makes walls facing outward, with a roof and a floor
    /// if `caps`. An open one is a thin wall along the line. Wall UVs are in
    /// world units, along the outline and down from the top; cap UVs are x and z.
    pub fn prism(
        points: &[Vec2],
        height: f32,
        closed: bool,
        caps: bool,
    ) -> Result<Self, GeometryError> {
        if !height.is_finite() || points.iter().any(|p| !p.is_finite()) {
            return Err(GeometryError::NotFinite);
        }
        let mut points = points.to_vec();
        points.dedup_by(|a, b| a.abs_diff_eq(*b, 1e-5));
        if closed && points.len() > 1 && points[0].abs_diff_eq(points[points.len() - 1], 1e-5) {
            points.pop();
        }
        if height <= 0.0 || points.len() < if closed { 3 } else { 2 } {
            return Err(GeometryError::BadOutline);
        }
        if closed {
            let area = signed_area(&points);
            if area.abs() < 1e-8 || crosses_itself(&points) {
                return Err(GeometryError::BadOutline);
            }
            // Walk it from +X toward +Z, which puts the outside on the right.
            if area < 0.0 {
                points.reverse();
            }
        }
        let count = points.len();
        let edges = if closed { count } else { count - 1 };
        let total: f32 = (0..edges)
            .map(|i| points[i].distance(points[(i + 1) % count]))
            .sum();

        let mut b = Builder::default();
        let mut walked = 0.0;
        for i in 0..edges {
            let (from, to) = (points[i], points[(i + 1) % count]);
            let along = (to - from).normalize_or_zero();
            let normal = Vec3::new(along.y, 0.0, -along.x);
            let length = from.distance(to);
            let (u_from, u_to) = (total - walked, total - walked - length);
            walked += length;
            let mut corner = |p: Vec2, y: f32, u: f32| {
                b.vertex(Vec3::new(p.x, y, p.y), normal, Vec2::new(u, height - y))
            };
            let a = corner(from, 0.0, u_from);
            let c = corner(to, 0.0, u_to);
            let d = corner(to, height, u_to);
            let e = corner(from, height, u_from);
            b.triangle(a, e, d);
            b.triangle(a, d, c);
        }
        if closed && caps {
            let triangles = triangulate(&points).ok_or(GeometryError::BadOutline)?;
            for (y, normal) in [(height, Vec3::Y), (0.0, Vec3::NEG_Y)] {
                let first = b.positions.len() as u32;
                for &p in &points {
                    b.vertex(Vec3::new(p.x, y, p.y), normal, p);
                }
                for &[i, j, k] in &triangles {
                    // Corners that run from +X toward +Z face downward.
                    if y > 0.0 {
                        b.triangle(first + i, first + k, first + j);
                    } else {
                        b.triangle(first + i, first + j, first + k);
                    }
                }
            }
        }
        Ok(b.finish())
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

    /// An L shape, which has one corner turning inward.
    fn corner_house() -> Vec<Vec2> {
        [
            (0.0, 0.0),
            (4.0, 0.0),
            (4.0, 2.0),
            (2.0, 2.0),
            (2.0, 4.0),
            (0.0, 4.0),
        ]
        .map(|(x, z)| Vec2::new(x, z))
        .to_vec()
    }

    fn signed_volume(g: &Geometry) -> f32 {
        g.triangles().map(|[a, b, c]| a.dot(b.cross(c)) / 6.0).sum()
    }

    #[test]
    fn prisms_face_outward_whichever_way_they_are_drawn() {
        let mut points = corner_house();
        for _ in 0..2 {
            let g = Geometry::prism(&points, 3.0, true, true).unwrap();
            // 12 square units of floor, 3 high.
            assert!((signed_volume(&g) - 36.0).abs() < 1e-3);
            assert_eq!(g.indices.len() / 3, 6 * 2 + 4 * 2);
            for [a, b, c] in g.indices.as_chunks::<3>().0 {
                let [p, q, r] = [a, b, c].map(|&i| g.positions[i as usize]);
                let face = (q - p).cross(r - p).normalize();
                assert!(face.abs_diff_eq(g.normals[*a as usize], 1e-4));
            }
            points.reverse();
        }
    }

    #[test]
    fn open_and_uncapped_prisms_are_only_walls() {
        let points = corner_house();
        let ring = Geometry::prism(&points, 1.0, true, false).unwrap();
        assert_eq!(ring.indices.len() / 3, 12);
        let wall = Geometry::prism(&points[..3], 2.0, false, true).unwrap();
        assert_eq!(wall.indices.len() / 3, 4);
        assert_eq!(wall.bounds.max, Vec3::new(4.0, 2.0, 2.0));
        // UVs run in world units from the top.
        assert!(wall.uvs.iter().any(|uv| *uv == Vec2::new(6.0, 2.0)));
    }

    #[test]
    fn bad_outlines_are_refused() {
        let points = corner_house();
        assert!(Geometry::prism(&points, 0.0, true, true).is_err());
        assert!(Geometry::prism(&points[..2], 1.0, true, true).is_err());
        assert!(Geometry::prism(&points[..1], 1.0, false, false).is_err());
        assert!(Geometry::prism(&points, f32::NAN, true, true).is_err());
        let flat = [Vec2::ZERO, Vec2::X, Vec2::X * 2.0];
        assert!(Geometry::prism(&flat, 1.0, true, true).is_err());
        let bow = [
            Vec2::ZERO,
            Vec2::new(3.0, 2.0),
            Vec2::X * 3.0,
            Vec2::new(0.0, 1.0),
        ];
        assert!(Geometry::prism(&bow, 1.0, true, true).is_err());
    }
}
