//! Morph targets, such as a face's shapes: each entity holds a weight for every
//! target of its mesh. Targets are found by name over an entity and its
//! descendants, so that one name moves every part of a model.

use crate::scene::{Scene, SceneError};

impl Scene {
    /// The entity and its descendants.
    pub(crate) fn subtree(&self, id: u32) -> Result<Vec<u32>, SceneError> {
        self.entity(id)?;
        let mut found = vec![id];
        let mut next = 0;
        while let Some(&at) = found.get(next) {
            found.extend_from_slice(self.entity(at)?.children());
            next += 1;
        }
        Ok(found)
    }

    /// Where the target called `name` is, as an entity and a target of its mesh.
    fn targets(&self, id: u32, name: &str) -> Result<Vec<(u32, usize)>, SceneError> {
        let mut found = Vec::new();
        for at in self.subtree(id)? {
            let Some(mesh) = self.entity(at)?.mesh.and_then(|m| self.meshes.get(m)) else {
                continue;
            };
            let named = mesh.morphs.iter().enumerate();
            found.extend(named.filter(|(_, t)| t.name == name).map(|(i, _)| (at, i)));
        }
        Ok(found)
    }

    /// The names of the morph targets on an entity and its descendants, each
    /// once, in the order they are first found.
    pub fn morph_names(&self, id: u32) -> Result<Vec<String>, SceneError> {
        let mut names: Vec<String> = Vec::new();
        for at in self.subtree(id)? {
            let Some(mesh) = self.entity(at)?.mesh.and_then(|m| self.meshes.get(m)) else {
                continue;
            };
            for target in &mesh.morphs {
                if !names.contains(&target.name) {
                    names.push(target.name.clone());
                }
            }
        }
        Ok(names)
    }

    /// Sets every target called `name` on an entity and its descendants, and
    /// returns how many there were. Weights are usually from 0 to 1, but any
    /// finite number is allowed.
    pub fn set_morph(&mut self, id: u32, name: &str, weight: f32) -> Result<usize, SceneError> {
        if !weight.is_finite() {
            return Err(SceneError::BadShape("a morph weight must be finite"));
        }
        let found = self.targets(id, name)?;
        for &(at, index) in &found {
            if let Some(slot) = self.entity_mut(at)?.morph.get_mut(index) {
                *slot = weight;
            }
        }
        Ok(found.len())
    }

    /// The weight of the first target called `name`, if there is one.
    pub fn morph(&self, id: u32, name: &str) -> Result<Option<f32>, SceneError> {
        let found = self.targets(id, name)?;
        Ok(match found.first() {
            Some(&(at, index)) => self.entity(at)?.morph.get(index).copied(),
            None => None,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use crate::geometry::{Geometry, GeometryError, MorphTarget};
    use crate::raycast::{raycast, Ray};
    use crate::render_list::{RenderList, FLOATS_PER_INSTANCE};
    use glam::{Quat, Vec3};

    /// A unit plane with a target that lifts it and one that widens it.
    fn shaped(defaults: Vec<f32>) -> Geometry {
        let plane = Geometry::plane(1.0, 1.0);
        let lift = MorphTarget {
            name: "lift".into(),
            positions: vec![Vec3::Y * 2.0; plane.positions.len()],
            normals: Vec::new(),
        };
        let widen = MorphTarget {
            name: "widen".into(),
            positions: plane
                .positions
                .iter()
                .map(|p| Vec3::new(p.x, 0.0, 0.0))
                .collect(),
            normals: vec![Vec3::ZERO; plane.positions.len()],
        };
        plane.with_morphs(vec![lift, widen], defaults).unwrap()
    }

    #[test]
    fn targets_move_vertices_and_bounds() {
        let mesh = shaped(vec![0.5]);
        assert_eq!(mesh.morph_defaults, vec![0.5, 0.0]);
        let moved = mesh.morphed_positions(&[0.5, -1.0]);
        for (moved, rest) in moved.iter().zip(&mesh.positions) {
            assert!(moved.abs_diff_eq(Vec3::new(0.0, 1.0, rest.z), 1e-6));
        }
        let bounds = mesh.morphed_bounds(&[0.5, 1.0]);
        for p in mesh.morphed_positions(&[0.5, 1.0]).iter() {
            assert!(p.cmpge(bounds.min).all() && p.cmple(bounds.max).all());
        }
        assert!(mesh.morph_reach(&[0.5, 0.0]) >= 1.0);
        assert_eq!(mesh.morphed_bounds(&[0.0, 0.0]), mesh.bounds);
        assert!(matches!(
            mesh.morphed_positions(&[0.0, 0.0]),
            std::borrow::Cow::Borrowed(_)
        ));
    }

    #[test]
    fn bad_targets_are_refused() {
        let plane = || Geometry::plane(1.0, 1.0);
        let target = |positions: Vec<Vec3>| MorphTarget {
            name: "a".into(),
            positions,
            normals: Vec::new(),
        };
        let short = plane().with_morphs(vec![target(vec![Vec3::ZERO])], Vec::new());
        assert!(matches!(short, Err(GeometryError::BadLength(_))));
        let nan = plane().with_morphs(vec![target(vec![Vec3::NAN; 4])], Vec::new());
        assert!(matches!(nan, Err(GeometryError::NotFinite)));
        let many = vec![target(vec![Vec3::ZERO; 4]); 257];
        let many = plane().with_morphs(many, Vec::new());
        assert!(matches!(many, Err(GeometryError::TooManyTargets)));
    }

    #[test]
    fn one_name_moves_every_part_of_a_tree() {
        let mut scene = Scene::new();
        let mesh = scene.meshes.insert(shaped(vec![0.25]));
        let plain = scene.meshes.insert(Geometry::plane(1.0, 1.0));
        let root = scene.spawn();
        let [a, b, c] = [mesh, mesh, plain].map(|mesh| {
            let id = scene.spawn();
            scene.set_parent(id, Some(root)).unwrap();
            scene.set_mesh(id, Some(mesh)).unwrap();
            id
        });
        assert_eq!(scene.morph_names(root).unwrap(), ["lift", "widen"]);
        assert!(scene.morph_names(c).unwrap().is_empty());
        assert_eq!(scene.morph(root, "lift").unwrap(), Some(0.25));
        assert_eq!(scene.set_morph(root, "lift", 1.0).unwrap(), 2);
        assert_eq!(scene.morph(b, "lift").unwrap(), Some(1.0));
        assert_eq!(scene.set_morph(a, "widen", 0.5).unwrap(), 1);
        assert_eq!(scene.morph(b, "widen").unwrap(), Some(0.0));
        assert_eq!(scene.set_morph(root, "none", 1.0).unwrap(), 0);
        assert_eq!(scene.morph(root, "none").unwrap(), None);
        assert!(scene.set_morph(root, "lift", f32::NAN).is_err());
        assert!(scene.set_morph(999, "lift", 1.0).is_err());
        // Setting the same mesh again keeps the weights; another starts afresh.
        scene.set_mesh(a, Some(mesh)).unwrap();
        assert_eq!(scene.morph(a, "lift").unwrap(), Some(1.0));
        scene.set_mesh(a, Some(plain)).unwrap();
        assert_eq!(scene.morph(a, "lift").unwrap(), None);
        scene.remove_mesh(mesh).unwrap();
        assert!(scene.morph_names(root).unwrap().is_empty());
    }

    #[test]
    fn morphed_meshes_are_drawn_and_picked_where_they_are() {
        let mut scene = Scene::new();
        scene.camera.position = Vec3::new(0.0, 5.0, 8.0);
        scene.camera.rotation = Quat::from_rotation_x(-0.5);
        let mesh = scene.meshes.insert(shaped(Vec::new()));
        let [still, lifted] = [-1.0, 1.0].map(|x| {
            let id = scene.spawn();
            scene.set_mesh(id, Some(mesh)).unwrap();
            scene.set_position(id, Vec3::new(x, 0.0, 0.0)).unwrap();
            id
        });
        scene.set_morph(lifted, "lift", 1.0).unwrap();
        scene.update_world_transforms(1.0);

        let down = |x: f32| Ray::new(Vec3::new(x, 10.0, 0.0), Vec3::NEG_Y);
        let hit = raycast(&scene, down(1.0), 100.0, None).unwrap();
        assert_eq!(hit.entity, lifted);
        assert!((hit.distance - 8.0).abs() < 1e-5);
        let hit = raycast(&scene, down(-1.0), 100.0, None).unwrap();
        assert_eq!((hit.entity, hit.distance.round()), (still, 10.0));

        let list = RenderList::build(&scene, scene.camera.view_projection(1.0), None, None);
        assert_eq!(list.opaque.len(), 1);
        assert_eq!(list.opaque[0].instance_count, 2);
        // The only pair in use is target 0 at full weight.
        assert_eq!(list.morphs, [0.0, 1.0]);
        let counts: Vec<f32> = list
            .instances
            .chunks(FLOATS_PER_INSTANCE)
            .map(|i| i[18])
            .collect();
        assert_eq!(counts.iter().sum::<f32>(), 1.0);
    }
}
