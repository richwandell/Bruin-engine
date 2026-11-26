//! Skeletal skinning: meshes deformed by a hierarchy of joint entities.

use crate::scene::{Entity, Scene, SceneError};
use glam::Mat4;

pub struct Skin {
    /// For each joint, the transform from mesh space into the joint's space in
    /// the bind pose.
    pub inverse_bind: Vec<Mat4>,
}

pub(crate) struct SkinBinding {
    skin: u32,
    joints: Vec<u32>,
}

impl Scene {
    /// Makes an entity's mesh follow the `joints` entities.
    pub fn set_skin(&mut self, id: u32, skin: u32, joints: &[u32]) -> Result<(), SceneError> {
        let expected = self
            .skins
            .get(skin)
            .ok_or(SceneError::NoSuchSkin(skin))?
            .inverse_bind
            .len();
        if joints.len() != expected {
            return Err(SceneError::JointCount);
        }
        for &joint in joints {
            self.entity(joint)?;
        }
        self.entity_mut(id)?.skin = Some(SkinBinding {
            skin,
            joints: joints.to_vec(),
        });
        Ok(())
    }

    pub fn remove_skin(&mut self, skin: u32) -> Result<(), SceneError> {
        self.skins
            .remove(skin)
            .ok_or(SceneError::NoSuchSkin(skin))?;
        for (_, entity) in self.entities.iter_mut() {
            if entity.skin.as_ref().is_some_and(|s| s.skin == skin) {
                entity.skin = None;
            }
        }
        Ok(())
    }

    /// The world space matrix of each joint of a skinned entity, as of the last
    /// [`Scene::update_world_transforms`]. `None` if the entity's mesh is not
    /// skinned, or its skin cannot drive it.
    pub fn joint_matrices(&self, entity: &Entity) -> Option<Vec<Mat4>> {
        let binding = entity.skin.as_ref()?;
        let skin = self.skins.get(binding.skin)?;
        let needed = self.meshes.get(entity.mesh?)?.joint_count();
        if needed == 0 || needed > binding.joints.len() {
            return None;
        }
        Some(
            binding
                .joints
                .iter()
                .zip(&skin.inverse_bind)
                .map(|(&joint, &inverse_bind)| {
                    // A destroyed joint leaves its vertices in the bind pose.
                    self.entities
                        .get(joint)
                        .map_or(Mat4::IDENTITY, |j| j.world() * inverse_bind)
                })
                .collect(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geometry::Geometry;
    use crate::raycast::{raycast, Ray};
    use crate::render_list::RenderList;
    use glam::Vec3;

    /// A triangle whose three vertices all follow one joint.
    fn skinned_triangle(scene: &mut Scene) -> (u32, u32) {
        let positions = [-1., -1., 0., 1., -1., 0., 0., 1., 0.];
        let geometry = Geometry::from_buffers(&positions, &[], &[], &[], &[])
            .unwrap()
            .with_skinning(vec![[0, 0, 0, 0]; 3], vec![[2.0, 0.0, 0.0, 0.0]; 3])
            .unwrap();
        assert_eq!(geometry.weights[0], [1.0, 0.0, 0.0, 0.0], "normalized");
        let mesh = scene.meshes.insert(geometry);
        let skin = scene.skins.insert(Skin {
            inverse_bind: vec![Mat4::IDENTITY],
        });
        let entity = scene.spawn();
        let joint = scene.spawn();
        scene.set_mesh(entity, Some(mesh)).unwrap();
        scene.set_skin(entity, skin, &[joint]).unwrap();
        (entity, joint)
    }

    #[test]
    fn joints_place_the_mesh_for_culling_and_raycasts() {
        let mut scene = Scene::new();
        scene.camera.position = Vec3::new(0.0, 0.0, 5.0);
        scene.camera.rotation = Default::default();
        let (entity, joint) = skinned_triangle(&mut scene);
        // The mesh entity's own transform must be ignored.
        scene
            .set_position(entity, Vec3::new(500.0, 0.0, 0.0))
            .unwrap();
        scene.set_position(joint, Vec3::new(2.0, 0.0, 0.0)).unwrap();
        scene.update_world_transforms(1.0);

        let list = RenderList::build(&scene, scene.camera.view_projection(1.0), None, None);
        assert_eq!(list.opaque.len(), 1);
        assert_eq!(list.joints.len(), 16);
        assert_eq!(list.instances[16], 0.0, "first joint");
        assert_eq!(list.instances[12], 0.0, "world matrix is the identity");

        let ray = Ray::new(Vec3::new(2.0, 0.0, 5.0), Vec3::NEG_Z);
        let hit = raycast(&scene, ray, 100.0, None).unwrap();
        assert_eq!(hit.entity, entity);
        assert!(hit.normal.abs_diff_eq(Vec3::Z, 1e-5));
        let miss = Ray::new(Vec3::new(0.0, 0.0, 5.0), Vec3::new(-0.5, 0.0, -1.0));
        assert!(raycast(&scene, miss, 100.0, None).is_none());

        scene
            .set_position(joint, Vec3::new(500.0, 0.0, 0.0))
            .unwrap();
        scene.update_world_transforms(1.0);
        let list = RenderList::build(&scene, scene.camera.view_projection(1.0), None, None);
        assert!(
            list.opaque.is_empty(),
            "culled once the pose leaves the view"
        );
        assert!(list.joints.is_empty());
    }

    #[test]
    fn skins_are_validated_and_removable() {
        let mut scene = Scene::new();
        let (entity, joint) = skinned_triangle(&mut scene);
        let skin = scene.skins.handles()[0];
        assert_eq!(
            scene.set_skin(entity, skin, &[joint, joint]),
            Err(SceneError::JointCount)
        );
        scene.remove_skin(skin).unwrap();
        scene.update_world_transforms(1.0);
        assert!(scene
            .joint_matrices(scene.entity(entity).unwrap())
            .is_none());
    }
}
