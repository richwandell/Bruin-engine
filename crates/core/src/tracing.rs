//! The scene as rays see it, in the flat arrays that the shaders read.
//!
//! There are two levels. Each mesh has a hierarchy over its triangles, built
//! once in the mesh's own space and shared by every entity that draws it. A
//! second hierarchy is rebuilt every frame over instances, each of which carries
//! the transform that takes a ray into its mesh's space.
//!
//! A mesh spanning much of the scene, such as a whole city merged into one,
//! would overlap everything. So it enters the second level as several instances,
//! each a part of its hierarchy with its own smaller box.
//!
//! Only rigid, solid geometry is here: see [`TraceScene::covers`]. Everything
//! else keeps casting its shadow through the shadow map.

use crate::bvh::{Bvh, Node};
use crate::geometry::{Aabb, Geometry};
use crate::material::Surface;
use crate::raycast::{hit_triangle, hits_aabb};
use crate::scene::{Entity, Scene};
use glam::{Mat4, Vec3, Vec4};
use std::collections::HashMap;

/// `[min.xyz, skip, max.xyz, leaf]`, where `leaf` is `first * 8 + count`, or 0
/// for an inner node.
pub const NODE_FLOATS: usize = 8;
/// A corner and the two edges from it, each padded to four floats.
pub const TRIANGLE_FLOATS: usize = 12;
/// Three rows of the world to mesh transform, then `[root, end, 0, 0]`.
pub const INSTANCE_FLOATS: usize = 16;
/// The most triangles held, across distinct meshes. It keeps every index exact
/// as a float and every texture within the size all devices support. Meshes
/// that do not fit are left to the shadow map.
pub const MAX_TRIANGLES: usize = 1 << 20;

const TRIANGLES_PER_LEAF: usize = 4;
const INSTANCES_PER_LEAF: usize = 2;
/// The most parts a mesh is split into.
const MAX_PARTS: usize = 64;
/// Parts of a hierarchy with fewer nodes than this are not split further.
const SMALLEST_SPLIT: u32 = 32;
/// A mesh is split when its box is longer than this share of the scene's.
const SPLIT_SHARE: f32 = 0.25;
/// Beyond this many instances in a frame, meshes are no longer split.
const SPLIT_BUDGET: usize = 1 << 16;

/// A subtree of a mesh's hierarchy.
#[derive(Clone, Copy)]
struct Part {
    /// Its first node and the one after its last, counted from the mesh's root.
    start: u32,
    end: u32,
    bounds: Aabb,
}

/// Where one mesh sits in the shared arrays.
#[derive(Clone)]
struct Range {
    mesh: u32,
    root: u32,
    nodes: u32,
    first_triangle: u32,
    triangles: u32,
    parts: Vec<Part>,
}

/// Splits a hierarchy into subtrees, opening whichever has the largest box
/// until there are enough or the rest are small.
fn parts(bvh: &Bvh) -> Vec<Part> {
    let part = |start: u32| {
        let node = &bvh.nodes[start as usize];
        Part {
            start,
            end: node.skip,
            bounds: node.bounds,
        }
    };
    let mut parts = vec![part(0)];
    while parts.len() < MAX_PARTS {
        let size = |p: &Part| {
            let d = p.bounds.max - p.bounds.min;
            d.x * d.y + d.y * d.z + d.z * d.x
        };
        let Some(widest) = (0..parts.len())
            .filter(|&i| parts[i].end - parts[i].start >= SMALLEST_SPLIT)
            .max_by(|&a, &b| size(&parts[a]).total_cmp(&size(&parts[b])))
        else {
            break;
        };
        // The first child follows its parent, and the second follows that.
        let first = part(parts[widest].start + 1);
        parts[widest] = part(first.end);
        parts.push(first);
    }
    parts
}

#[derive(Default)]
pub struct TraceScene {
    ranges: Vec<Range>,
    lookup: HashMap<u32, usize>,
    /// Hierarchies over the triangles of every mesh.
    pub mesh_nodes: Vec<f32>,
    pub triangles: Vec<f32>,
    /// Changes whenever `mesh_nodes` or `triangles` do.
    pub geometry_version: u64,
    /// The hierarchy over the instances.
    pub scene_nodes: Vec<f32>,
    pub instances: Vec<f32>,
    /// Entities that rays can hit this frame.
    pub entities: usize,
    /// Their triangles, counting those of each entity.
    pub instanced_triangles: u64,
}

/// Whether an entity is the kind of thing rays can see: visible, casting
/// shadows, not deformed on the GPU, solid all over, and with a transform that
/// a ray can be taken back through.
fn is_rigid_solid(scene: &Scene, entity: &Entity) -> bool {
    // A mesh with morph targets changes shape on the GPU, like a skinned one.
    let deformed = entity.skin.is_some() || !entity.morph.is_empty();
    if !entity.world_visible() || !entity.cast_shadow || deformed {
        return false;
    }
    let world = entity.world();
    if !world.is_finite() || world.determinant().abs() < 1e-12 {
        return false;
    }
    let material = entity
        .material
        .and_then(|m| scene.materials.get(m))
        .unwrap_or(&scene.default_material);
    material.surface != Surface::Water
        && !material.transparent
        && material.sway <= 0.0
        && material.alpha_cutoff <= 0.0
        && material.fade_distance <= 0.0
}

fn push_node(out: &mut Vec<f32>, node: &Node, node_base: u32, item_base: u32) {
    let leaf = if node.count == 0 {
        0
    } else {
        (item_base + node.first) * 8 + node.count
    };
    let (min, max) = (node.bounds.min, node.bounds.max);
    out.extend_from_slice(&[
        min.x,
        min.y,
        min.z,
        (node_base + node.skip) as f32,
        max.x,
        max.y,
        max.z,
        leaf as f32,
    ]);
}

/// A little room, so that rounding cannot lose a hit on a flat box.
fn padded(bounds: Aabb) -> Aabb {
    let largest = bounds.min.abs().max(bounds.max.abs()).max_element();
    bounds.expanded(1e-4 + largest * 1e-6)
}

impl TraceScene {
    pub fn new() -> Self {
        Self::default()
    }

    /// Whether this entity casts its shadow by being traced, as of the last
    /// [`TraceScene::update`].
    pub fn covers(&self, scene: &Scene, entity: &Entity) -> bool {
        entity.mesh.is_some_and(|m| self.lookup.contains_key(&m)) && is_rigid_solid(scene, entity)
    }

    /// How many instances rays can hit, counting each part of a split mesh.
    pub fn instance_count(&self) -> usize {
        self.instances.len() / INSTANCE_FLOATS
    }

    /// Brings the arrays up to date. Call
    /// [`Scene::update_world_transforms`] first.
    pub fn update(&mut self, scene: &Scene) {
        self.forget_destroyed(scene);

        // The entities rays can see, with the box each one fills.
        let mut seen: Vec<(usize, Mat4, Aabb)> = Vec::new();
        self.entities = 0;
        self.instanced_triangles = 0;
        for (_, entity) in scene.entities.iter() {
            if !is_rigid_solid(scene, entity) {
                continue;
            }
            let Some(id) = entity.mesh else { continue };
            let Some(mesh) = scene.meshes.get(id) else {
                continue;
            };
            let Some(index) = self.add(id, mesh) else {
                continue;
            };
            let world = entity.world();
            seen.push((index, world, mesh.bounds.transformed(world)));
            self.entities += 1;
            self.instanced_triangles += u64::from(self.ranges[index].triangles);
        }
        let longest = |b: Aabb| (b.max - b.min).max_element();
        let extent = seen.iter().map(|s| s.2).reduce(Aabb::union);
        let wide = extent.map_or(0.0, longest) * SPLIT_SHARE;

        let mut bounds = Vec::new();
        let mut found: Vec<[f32; INSTANCE_FLOATS]> = Vec::new();
        for (index, world, filled) in seen {
            let range = &self.ranges[index];
            let split = longest(filled) > wide && bounds.len() < SPLIT_BUDGET;
            let inverse = world.inverse();
            let mut instance = [0.0; INSTANCE_FLOATS];
            for row in 0..3 {
                instance[row * 4..row * 4 + 4].copy_from_slice(&inverse.row(row).to_array());
            }
            let mut place = |start: u32, end: u32, filled: Aabb| {
                instance[12] = (range.root + start) as f32;
                instance[13] = (range.root + end) as f32;
                bounds.push(padded(filled));
                found.push(instance);
            };
            if split {
                for part in &range.parts {
                    place(part.start, part.end, part.bounds.transformed(world));
                }
            } else {
                place(0, range.nodes, filled);
            }
        }

        let top = Bvh::build(&bounds, INSTANCES_PER_LEAF);
        self.scene_nodes.clear();
        for node in &top.nodes {
            push_node(&mut self.scene_nodes, node, 0, 0);
        }
        self.instances.clear();
        for &i in &top.order {
            self.instances.extend_from_slice(&found[i as usize]);
        }
    }

    /// The index of the mesh's range, building its hierarchy if it is new.
    fn add(&mut self, id: u32, mesh: &Geometry) -> Option<usize> {
        if let Some(&index) = self.lookup.get(&id) {
            return Some(index);
        }
        let held = self.triangles.len() / TRIANGLE_FLOATS;
        // Triangles with no area can never be hit.
        let corners: Vec<[Vec3; 3]> = mesh
            .triangles()
            .filter(|[a, b, c]| (*b - *a).cross(*c - *a).length_squared() > 0.0)
            .collect();
        if corners.is_empty() || held + corners.len() > MAX_TRIANGLES {
            return None;
        }
        let boxes: Vec<Aabb> = corners
            .iter()
            .map(|c| padded(Aabb::from_points(c)))
            .collect();
        let bvh = Bvh::build(&boxes, TRIANGLES_PER_LEAF);
        let range = Range {
            mesh: id,
            root: (self.mesh_nodes.len() / NODE_FLOATS) as u32,
            nodes: bvh.nodes.len() as u32,
            first_triangle: held as u32,
            triangles: corners.len() as u32,
            parts: parts(&bvh),
        };
        for node in &bvh.nodes {
            push_node(&mut self.mesh_nodes, node, range.root, range.first_triangle);
        }
        for &i in &bvh.order {
            let [a, b, c] = corners[i as usize];
            for v in [a, b - a, c - a] {
                self.triangles
                    .extend_from_slice(&Vec4::from((v, 0.0)).to_array());
            }
        }
        let index = self.ranges.len();
        self.lookup.insert(id, index);
        self.ranges.push(range);
        self.geometry_version += 1;
        Some(index)
    }

    /// Closes up the space left by meshes that have been destroyed.
    fn forget_destroyed(&mut self, scene: &Scene) {
        if self.ranges.iter().all(|r| scene.meshes.contains(r.mesh)) {
            return;
        }
        let ranges = std::mem::take(&mut self.ranges);
        let nodes = std::mem::take(&mut self.mesh_nodes);
        let triangles = std::mem::take(&mut self.triangles);
        self.lookup.clear();
        for old in ranges {
            if !scene.meshes.contains(old.mesh) {
                continue;
            }
            let range = Range {
                root: (self.mesh_nodes.len() / NODE_FLOATS) as u32,
                first_triangle: (self.triangles.len() / TRIANGLE_FLOATS) as u32,
                ..old.clone()
            };
            let from = old.root as usize * NODE_FLOATS;
            for node in nodes[from..][..old.nodes as usize * NODE_FLOATS]
                .as_chunks::<NODE_FLOATS>()
                .0
            {
                let mut node = *node;
                node[3] -= (old.root - range.root) as f32;
                if node[7] != 0.0 {
                    node[7] -= ((old.first_triangle - range.first_triangle) * 8) as f32;
                }
                self.mesh_nodes.extend_from_slice(&node);
            }
            let from = old.first_triangle as usize * TRIANGLE_FLOATS;
            self.triangles
                .extend_from_slice(&triangles[from..][..old.triangles as usize * TRIANGLE_FLOATS]);
            self.lookup.insert(range.mesh, self.ranges.len());
            self.ranges.push(range);
        }
        self.geometry_version += 1;
    }

    /// Whether anything is in the way of a ray. This walks the arrays exactly
    /// as `tracing.glsl` does, so that they can be tested without a GPU.
    pub fn occluded(&self, origin: Vec3, direction: Vec3) -> bool {
        walk(&self.scene_nodes, 0, usize::MAX, origin, direction, |i| {
            let at = &self.instances[i * INSTANCE_FLOATS..][..INSTANCE_FLOATS];
            let rows = Mat4::from_cols_slice(at).transpose();
            // The ray in the mesh's space. Its length changes with the scale,
            // which does not matter to whether it hits.
            let local = (rows * origin.extend(1.0)).truncate();
            let along = (rows * direction.extend(0.0)).truncate();
            let (root, end) = (at[12] as usize, at[13] as usize);
            walk(&self.mesh_nodes, root, end, local, along, |t| {
                let v = &self.triangles[t * TRIANGLE_FLOATS..][..TRIANGLE_FLOATS];
                let corner = Vec3::new(v[0], v[1], v[2]);
                let corners = [
                    corner,
                    corner + Vec3::new(v[4], v[5], v[6]),
                    corner + Vec3::new(v[8], v[9], v[10]),
                ];
                hit_triangle(local, along, corners).is_some()
            })
        })
    }
}

/// Visits the items of every leaf the ray passes through until one hits.
fn walk(
    nodes: &[f32],
    mut node: usize,
    end: usize,
    origin: Vec3,
    direction: Vec3,
    mut hit: impl FnMut(usize) -> bool,
) -> bool {
    while node < end.min(nodes.len() / NODE_FLOATS) {
        let n = &nodes[node * NODE_FLOATS..][..NODE_FLOATS];
        let bounds = Aabb {
            min: Vec3::new(n[0], n[1], n[2]),
            max: Vec3::new(n[4], n[5], n[6]),
        };
        let leaf = n[7] as usize;
        if !hits_aabb(origin, direction, bounds, f32::INFINITY) {
            node = n[3] as usize;
        } else if leaf == 0 {
            node += 1;
        } else {
            if (leaf / 8..leaf / 8 + leaf % 8).any(&mut hit) {
                return true;
            }
            node = n[3] as usize;
        }
    }
    false
}

#[cfg(test)]
mod tests;
