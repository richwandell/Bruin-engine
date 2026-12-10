//! Turns a scene into the list of instanced draws for one frame.

use crate::culling::Frustum;
use crate::environment::PointLight;
use crate::material::Surface;
use crate::scene::Scene;
use crate::tracing::TraceScene;
use glam::{Mat4, Vec3};
use std::collections::BTreeMap;

pub const MAX_POINT_LIGHTS: usize = 16;
/// A column major world matrix, then the index of the instance's first joint
/// matrix, which is negative for meshes that are not skinned, then the index of
/// its first pair in `morphs` and how many it has.
pub const FLOATS_PER_INSTANCE: usize = 19;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Batch {
    pub mesh: u32,
    /// `None` is the scene's default material.
    pub material: Option<u32>,
    /// The transform flips handedness, so front faces are wound clockwise.
    pub mirrored: bool,
    pub first_instance: u32,
    pub instance_count: u32,
}

#[derive(Default)]
pub struct RenderList {
    /// Per instance data, indexed by the batches.
    pub instances: Vec<f32>,
    /// Column major joint matrices of every skinned instance in the frame.
    pub joints: Vec<f32>,
    /// A target and its weight for each morph target in use by an instance.
    pub morphs: Vec<f32>,
    pub shadow: Vec<Batch>,
    pub opaque: Vec<Batch>,
    /// One entry per object, sorted back to front.
    pub transparent: Vec<Batch>,
    /// World positions of the lights nearest to the camera.
    pub point_lights: Vec<(Vec3, PointLight)>,
}

/// Ordered so that batches sharing a shader are drawn together.
type BatchKey = (Surface, Option<u32>, u32, bool);

#[derive(Clone, Copy)]
struct Instance {
    world: Mat4,
    first_joint: f32,
    first_morph: f32,
    morph_count: f32,
}

impl RenderList {
    fn push_batch(&mut self, key: BatchKey, instances: &[Instance]) -> Batch {
        let first_instance = (self.instances.len() / FLOATS_PER_INSTANCE) as u32;
        for instance in instances {
            self.instances
                .extend_from_slice(&instance.world.to_cols_array());
            self.instances.extend_from_slice(&[
                instance.first_joint,
                instance.first_morph,
                instance.morph_count,
            ]);
        }
        Batch {
            material: key.1,
            mesh: key.2,
            mirrored: key.3,
            first_instance,
            instance_count: instances.len() as u32,
        }
    }

    /// Builds the frame. `shadow_matrix` is `None` when shadows are off.
    /// Entities that `traced` covers cast their shadows by ray tracing, so they
    /// are left out of the shadow map. Call [`Scene::update_world_transforms`]
    /// first.
    pub fn build(
        scene: &Scene,
        view_projection: Mat4,
        shadow_matrix: Option<Mat4>,
        traced: Option<&TraceScene>,
    ) -> Self {
        let view = Frustum::new(view_projection);
        let light_view = shadow_matrix.map(Frustum::new);
        let eye = scene.camera.position;
        let forward = scene.camera.forward();

        let mut opaque: BTreeMap<BatchKey, Vec<Instance>> = BTreeMap::new();
        let mut shadow: BTreeMap<BatchKey, Vec<Instance>> = BTreeMap::new();
        let mut transparent: Vec<(f32, BatchKey, Instance)> = Vec::new();
        let mut list = Self::default();

        for (_, entity) in scene.entities.iter() {
            if !entity.world_visible() {
                continue;
            }
            let world = entity.world();
            if let Some(light) = entity.light {
                list.point_lights.push((world.w_axis.truncate(), light));
            }
            let Some(mesh_id) = entity.mesh else { continue };
            let Some(mesh) = scene.meshes.get(mesh_id) else {
                continue;
            };
            let material = entity
                .material
                .and_then(|m| scene.materials.get(m))
                .unwrap_or(&scene.default_material);
            // A skinned mesh is placed by its joints alone, which are already in
            // world space; its own entity's transform does not apply.
            let palette = scene.joint_matrices(entity);
            let (world, bounds) = match &palette {
                Some(palette) => {
                    // Morphing happens before the joints, which may scale it.
                    let scale = palette
                        .iter()
                        .flat_map(|m| [m.x_axis, m.y_axis, m.z_axis])
                        .map(|axis| axis.truncate().length())
                        .fold(0.0, f32::max);
                    let reach = mesh.morph_reach(&entity.morph) * scale;
                    (Mat4::IDENTITY, mesh.skinned_bounds(palette).expanded(reach))
                }
                None => (world, mesh.morphed_bounds(&entity.morph)),
            };
            // Shaders move vertices of foliage and water beyond their mesh.
            let bounds = match material.surface {
                Surface::Water => bounds.expanded(material.water.wave_height * 2.0),
                _ => bounds.expanded(material.sway.max(0.0)),
            };
            if material.fade_distance > 0.0 {
                let placed = bounds.transformed(world);
                if eye.clamp(placed.min, placed.max).distance(eye) > material.fade_distance {
                    continue;
                }
            }
            let handedness = palette
                .as_ref()
                .and_then(|p| p.first().copied())
                .unwrap_or(world);
            let key = (
                material.surface,
                entity.material,
                mesh_id,
                handedness.determinant() < 0.0,
            );
            let blended = material.transparent || material.surface == Surface::Water;

            let casts = entity.cast_shadow
                && !blended
                && !traced.is_some_and(|t| t.covers(scene, entity))
                && light_view
                    .as_ref()
                    .is_some_and(|l| l.intersects(bounds, world));
            let seen = view.intersects(bounds, world);
            if !casts && !seen {
                continue;
            }
            let mut instance = Instance {
                world,
                first_joint: -1.0,
                first_morph: (list.morphs.len() / 2) as f32,
                morph_count: 0.0,
            };
            for (target, weight) in mesh.active_morphs(&entity.morph) {
                list.morphs.extend_from_slice(&[target as f32, weight]);
                instance.morph_count += 1.0;
            }
            if let Some(palette) = palette {
                instance.first_joint = (list.joints.len() / 16) as f32;
                for matrix in palette {
                    list.joints.extend_from_slice(&matrix.to_cols_array());
                }
            }
            if casts {
                shadow.entry(key).or_default().push(instance);
            }
            if !seen {
                continue;
            }
            if blended {
                let center = world.transform_point3(bounds.center());
                transparent.push(((center - eye).dot(forward), key, instance));
            } else {
                opaque.entry(key).or_default().push(instance);
            }
        }

        for (key, instances) in shadow {
            let batch = list.push_batch(key, &instances);
            list.shadow.push(batch);
        }
        for (key, instances) in opaque {
            let batch = list.push_batch(key, &instances);
            list.opaque.push(batch);
        }
        // Water first, since it lies under whatever else is see-through.
        transparent.sort_by(|a, b| {
            let water = |k: &BatchKey| k.0 == Surface::Water;
            water(&b.1)
                .cmp(&water(&a.1))
                .then_with(|| b.0.total_cmp(&a.0))
        });
        for (_, key, instance) in transparent {
            let batch = list.push_batch(key, &[instance]);
            list.transparent.push(batch);
        }
        // Distance to the lit volume, so large lights are not dropped too early.
        let relevance = |(p, l): &(Vec3, PointLight)| p.distance(eye) - l.range;
        list.point_lights
            .sort_by(|a, b| relevance(a).total_cmp(&relevance(b)));
        list.point_lights.truncate(MAX_POINT_LIGHTS);
        list
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geometry::Geometry;
    use crate::material::Material;

    #[test]
    fn batches_instances_culls_and_sorts_transparency() {
        let mut scene = Scene::new();
        scene.camera.position = Vec3::ZERO;
        scene.camera.rotation = glam::Quat::IDENTITY;
        let mesh = scene.meshes.insert(Geometry::cuboid(1.0, 1.0, 1.0));
        let glass = scene.materials.insert(Material {
            transparent: true,
            ..Material::default()
        });
        let mut spawn = |z: f32, material: Option<u32>| {
            let id = scene.spawn();
            scene.set_mesh(id, Some(mesh)).unwrap();
            scene.set_material(id, material).unwrap();
            scene.set_position(id, Vec3::new(0.0, 0.0, z)).unwrap();
        };
        spawn(-5.0, None);
        spawn(-6.0, None);
        spawn(5.0, None); // behind the camera
        spawn(-3.0, Some(glass));
        spawn(-9.0, Some(glass));
        scene.update_world_transforms(1.0);

        let list = RenderList::build(&scene, scene.camera.view_projection(1.0), None, None);
        assert_eq!(list.opaque.len(), 1);
        assert_eq!(list.opaque[0].instance_count, 2);
        assert!(list.shadow.is_empty());
        let depths: Vec<f32> = list
            .transparent
            .iter()
            .map(|b| list.instances[b.first_instance as usize * FLOATS_PER_INSTANCE + 14])
            .collect();
        assert_eq!(depths, vec![-9.0, -3.0]);
        assert_eq!(list.instances.len(), 4 * FLOATS_PER_INSTANCE);
    }
}
