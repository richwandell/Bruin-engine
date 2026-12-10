//! Triangle accurate ray casting against visible meshes.

use crate::geometry::Aabb;
use crate::scene::Scene;
use glam::Vec3;

#[derive(Clone, Copy, Debug)]
pub struct Ray {
    pub origin: Vec3,
    /// Unit length.
    pub direction: Vec3,
}

impl Ray {
    pub fn new(origin: Vec3, direction: Vec3) -> Self {
        Self {
            origin,
            direction: direction.normalize_or_zero(),
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct RayHit {
    pub entity: u32,
    pub distance: f32,
    pub point: Vec3,
    /// World space surface normal, facing the ray origin.
    pub normal: Vec3,
}

pub(crate) fn hits_aabb(origin: Vec3, direction: Vec3, bounds: Aabb, max: f32) -> bool {
    let mut near = 0.0f32;
    let mut far = max;
    for axis in 0..3 {
        if direction[axis].abs() < 1e-12 {
            if origin[axis] < bounds.min[axis] || origin[axis] > bounds.max[axis] {
                return false;
            }
            continue;
        }
        let a = (bounds.min[axis] - origin[axis]) / direction[axis];
        let b = (bounds.max[axis] - origin[axis]) / direction[axis];
        near = near.max(a.min(b));
        far = far.min(a.max(b));
    }
    // Flat meshes have zero thickness bounds, so allow for rounding.
    near <= far + 1e-4
}

/// Möller–Trumbore, hitting both sides of the triangle.
pub(crate) fn hit_triangle(origin: Vec3, direction: Vec3, [a, b, c]: [Vec3; 3]) -> Option<f32> {
    let (e1, e2) = (b - a, c - a);
    let p = direction.cross(e2);
    let det = e1.dot(p);
    if det.abs() < 1e-12 {
        return None;
    }
    let inverse = 1.0 / det;
    let s = origin - a;
    let u = s.dot(p) * inverse;
    if !(-1e-6..=1.0 + 1e-6).contains(&u) {
        return None;
    }
    let q = s.cross(e1);
    let v = direction.dot(q) * inverse;
    if v < -1e-6 || u + v > 1.0 + 1e-6 {
        return None;
    }
    let t = e2.dot(q) * inverse;
    (t >= 0.0).then_some(t)
}

fn face_normal([a, b, c]: [Vec3; 3]) -> Vec3 {
    (b - a).cross(c - a)
}

/// The closest triangle hit no further than `limit`.
fn nearest(
    origin: Vec3,
    direction: Vec3,
    triangles: impl Iterator<Item = [Vec3; 3]>,
    mut limit: f32,
) -> Option<(f32, [Vec3; 3])> {
    let mut best = None;
    for triangle in triangles {
        if let Some(t) = hit_triangle(origin, direction, triangle) {
            if t <= limit {
                limit = t;
                best = Some((t, triangle));
            }
        }
    }
    best
}

/// Nearest hit along the ray, skipping hidden entities, `ignore` and its
/// descendants. Call [`Scene::update_world_transforms`] first.
pub fn raycast(scene: &Scene, ray: Ray, max_distance: f32, ignore: Option<u32>) -> Option<RayHit> {
    if ray.direction == Vec3::ZERO {
        return None;
    }
    let mut best: Option<RayHit> = None;
    for (id, entity) in scene.entities.iter() {
        if !entity.world_visible() || ignore.is_some_and(|i| scene.is_within(id, i)) {
            continue;
        }
        let Some(mesh) = entity.mesh.and_then(|m| scene.meshes.get(m)) else {
            continue;
        };
        let limit = best.map_or(max_distance, |h| h.distance);
        let hit = match scene.joint_matrices(entity) {
            // Posed vertices are already in world space.
            Some(palette) => {
                let scale = palette
                    .iter()
                    .flat_map(|m| [m.x_axis, m.y_axis, m.z_axis])
                    .map(|axis| axis.truncate().length())
                    .fold(0.0, f32::max);
                let reach = mesh.morph_reach(&entity.morph) * scale;
                if !hits_aabb(
                    ray.origin,
                    ray.direction,
                    mesh.skinned_bounds(&palette).expanded(reach),
                    limit,
                ) {
                    continue;
                }
                let positions = mesh.skin(&mesh.morphed_positions(&entity.morph), &palette);
                let triangles = mesh
                    .indices
                    .as_chunks::<3>()
                    .0
                    .iter()
                    .map(|t| t.map(|i| positions[i as usize]));
                nearest(ray.origin, ray.direction, triangles, limit)
                    .map(|(t, triangle)| (t, face_normal(triangle)))
            }
            None => {
                let world = entity.world();
                if world.determinant().abs() < 1e-12 {
                    continue;
                }
                let inverse = world.inverse();
                // The direction is deliberately not normalized in local space,
                // which keeps the ray parameter equal to world space distance.
                let origin = inverse.transform_point3(ray.origin);
                let direction = inverse.transform_vector3(ray.direction);
                if !hits_aabb(origin, direction, mesh.morphed_bounds(&entity.morph), limit) {
                    continue;
                }
                let positions = mesh.morphed_positions(&entity.morph);
                let triangles = mesh.triangles_of(&positions);
                nearest(origin, direction, triangles, limit).map(|(t, triangle)| {
                    let normal = inverse.transpose().transform_vector3(face_normal(triangle));
                    (t, normal)
                })
            }
        };
        if let Some((t, normal)) = hit {
            let mut normal = normal.normalize_or_zero();
            if normal.dot(ray.direction) > 0.0 {
                normal = -normal;
            }
            best = Some(RayHit {
                entity: id,
                distance: t,
                point: ray.origin + ray.direction * t,
                normal,
            });
        }
    }
    best
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geometry::Geometry;

    #[test]
    fn finds_nearest_scaled_hit_and_honours_ignore() {
        let mut scene = Scene::new();
        let mesh = scene.meshes.insert(Geometry::cuboid(1.0, 1.0, 1.0));
        let mut spawn = |z: f32, scale: f32| {
            let id = scene.spawn();
            scene.set_mesh(id, Some(mesh)).unwrap();
            let t = &mut scene.entity_mut(id).unwrap().transform;
            t.position.z = z;
            t.scale = Vec3::splat(scale);
            id
        };
        let near = spawn(-5.0, 2.0);
        let far = spawn(-10.0, 1.0);
        scene.update_world_transforms(1.0);

        let ray = Ray::new(Vec3::ZERO, Vec3::NEG_Z);
        let hit = raycast(&scene, ray, 100.0, None).unwrap();
        assert_eq!(hit.entity, near);
        assert!((hit.distance - 4.0).abs() < 1e-5);
        assert!(hit.normal.abs_diff_eq(Vec3::Z, 1e-5));

        let hit = raycast(&scene, ray, 100.0, Some(near)).unwrap();
        assert_eq!(hit.entity, far);
        assert!((hit.distance - 9.5).abs() < 1e-5);
        assert!(raycast(&scene, ray, 3.0, None).is_none());
    }

    #[test]
    fn hits_flat_planes() {
        let mut scene = Scene::new();
        let mesh = scene.meshes.insert(Geometry::plane(10.0, 10.0));
        let id = scene.spawn();
        scene.set_mesh(id, Some(mesh)).unwrap();
        scene.update_world_transforms(1.0);
        let ray = Ray::new(Vec3::new(1.0, 5.0, 1.0), Vec3::NEG_Y);
        let hit = raycast(&scene, ray, 100.0, None).unwrap();
        assert!((hit.distance - 5.0).abs() < 1e-5);
    }
}
