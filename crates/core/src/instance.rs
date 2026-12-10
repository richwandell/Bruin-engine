//! Placing copies of a loaded model in the scene: its tree of nodes becomes
//! entities that share the model's meshes, materials, skins and clips.

use crate::model::{Description, NodeDescription};
use crate::scene::{Scene, SceneError};
use glam::{Quat, Vec3};

/// What instances of one model are made from.
#[derive(Clone, Debug)]
pub struct ModelAsset {
    nodes: Vec<NodeDescription>,
    roots: Vec<usize>,
    /// The node indices of each skin's joints.
    joints: Vec<Vec<usize>>,
    meshes: Vec<u32>,
    skins: Vec<u32>,
    clips: Vec<u32>,
    materials: Vec<u32>,
}

/// An entity made for an instance, and what it draws.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Spawned {
    pub entity: u32,
    pub mesh: Option<u32>,
    pub material: Option<u32>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Instance {
    /// Every parent comes before its children.
    pub spawned: Vec<Spawned>,
    /// Present if the model is animated.
    pub animator: Option<u32>,
}

impl ModelAsset {
    pub(crate) fn meshes(&self) -> &[u32] {
        &self.meshes
    }

    pub(crate) fn clips(&self) -> &[u32] {
        &self.clips
    }
}

const MISSING: SceneError = SceneError::BadShape("the model refers to a part that does not exist");

impl Scene {
    /// Registers a model whose meshes, skins and clips are already in the
    /// scene, each list in the order of the description's.
    pub fn add_model_asset(
        &mut self,
        description: &Description,
        meshes: Vec<u32>,
        skins: Vec<u32>,
        clips: Vec<u32>,
    ) -> u32 {
        self.models.insert(ModelAsset {
            nodes: description.nodes.clone(),
            roots: description.roots.clone(),
            joints: description.skins.iter().map(|s| s.joints.clone()).collect(),
            meshes,
            skins,
            clips,
            materials: Vec::new(),
        })
    }

    /// Materials come later than the rest, since their textures take longer.
    pub fn set_model_materials(&mut self, asset: u32, materials: Vec<u32>) -> bool {
        let found = self.models.get_mut(asset);
        found.map(|a| a.materials = materials).is_some()
    }

    /// Fills `root`, which the game has already spawned, with a copy of the
    /// model. Nodes keep their names. On failure nothing new is left behind.
    pub fn instantiate_model(
        &mut self,
        asset: u32,
        root: u32,
        cast_shadow: bool,
    ) -> Result<Instance, SceneError> {
        self.entity_mut(root)?.model_root = true;
        let asset = self.models.get(asset).ok_or(MISSING)?.clone();
        let mut instance = Instance::default();
        match self.fill(&asset, root, cast_shadow, &mut instance) {
            Ok(()) => Ok(instance),
            Err(error) => {
                for made in instance.spawned.iter().rev() {
                    // Already gone if its parent went first.
                    let _ = self.despawn(made.entity);
                }
                Err(error)
            }
        }
    }

    fn child(&mut self, parent: u32, cast_shadow: bool) -> Result<u32, SceneError> {
        let entity = self.spawn();
        self.entity_mut(entity)?.cast_shadow = cast_shadow;
        self.set_parent(entity, Some(parent))?;
        Ok(entity)
    }

    fn fill(
        &mut self,
        asset: &ModelAsset,
        root: u32,
        cast_shadow: bool,
        instance: &mut Instance,
    ) -> Result<(), SceneError> {
        let mut entities = vec![None; asset.nodes.len()];
        let mut skinned = Vec::new();
        let mut pending: Vec<(usize, u32)> = asset.roots.iter().rev().map(|&n| (n, root)).collect();
        while let Some((index, parent)) = pending.pop() {
            let node = asset.nodes.get(index).ok_or(MISSING)?;
            let entity = self.child(parent, cast_shadow)?;
            let at = instance.spawned.len();
            instance.spawned.push(Spawned {
                entity,
                mesh: None,
                material: None,
            });
            let target = self.entity_mut(entity)?;
            target.name.clone_from(&node.name);
            target.transform.position = Vec3::from_array(node.translation);
            target.transform.rotation = Quat::from_array(node.rotation).normalize();
            target.transform.scale = Vec3::from_array(node.scale);
            entities[index] = Some(entity);
            for primitive in &node.primitives {
                // An entity draws one mesh, so further ones go on children.
                let (drawn, slot) = if node.primitives.len() == 1 {
                    (entity, at)
                } else {
                    let child = self.child(entity, cast_shadow)?;
                    instance.spawned.push(Spawned {
                        entity: child,
                        mesh: None,
                        material: None,
                    });
                    (child, instance.spawned.len() - 1)
                };
                let mesh = *asset.meshes.get(primitive.mesh).ok_or(MISSING)?;
                let material = *asset.materials.get(primitive.material).ok_or(MISSING)?;
                self.set_mesh(drawn, Some(mesh))?;
                // A node may start with weights other than its mesh's.
                let weights = &mut self.entity_mut(drawn)?.morph;
                for (weight, &own) in weights.iter_mut().zip(&node.weights) {
                    *weight = own;
                }
                self.set_material(drawn, Some(material))?;
                instance.spawned[slot].mesh = Some(mesh);
                instance.spawned[slot].material = Some(material);
                if let Some(skin) = node.skin {
                    skinned.push((drawn, skin));
                }
            }
            pending.extend(node.children.iter().rev().map(|&c| (c, entity)));
        }
        let at = |node: &usize| entities.get(*node).copied().flatten().ok_or(MISSING);
        // Joints may come after the meshes they drive, so bind them last.
        for (entity, skin) in skinned {
            let joints = asset.joints.get(skin).ok_or(MISSING)?;
            let joints = joints.iter().map(at).collect::<Result<Vec<_>, _>>()?;
            let id = *asset.skins.get(skin).ok_or(MISSING)?;
            self.set_skin(entity, id, &joints)?;
        }
        if !asset.clips.is_empty() {
            let targets = (0..asset.nodes.len())
                .map(|i| at(&i))
                .collect::<Result<Vec<_>, _>>()?;
            instance.animator = Some(self.create_animator(root, &targets, &asset.clips)?);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geometry::Geometry;
    use crate::material::Material;
    use crate::model::{PrimitiveDescription, SkinDescription};
    use crate::skin::Skin;
    use glam::Mat4;

    fn node(name: &str, children: &[usize], primitives: usize) -> NodeDescription {
        NodeDescription {
            name: name.into(),
            translation: [0.0, 1.0, 0.0],
            rotation: [0.0, 0.0, 0.0, 1.0],
            scale: [1.0; 3],
            children: children.to_vec(),
            primitives: (0..primitives)
                .map(|material| PrimitiveDescription { mesh: 0, material })
                .collect(),
            skin: None,
            weights: Vec::new(),
        }
    }

    fn description(nodes: Vec<NodeDescription>) -> Description {
        Description {
            mesh_count: 1,
            materials: Vec::new(),
            textures: Vec::new(),
            images: Vec::new(),
            nodes,
            roots: vec![0],
            skins: vec![SkinDescription { joints: vec![2] }],
            animations: Vec::new(),
            bounds: [[0.0; 3]; 2],
            warnings: Vec::new(),
        }
    }

    fn setup(scene: &mut Scene, description: &Description) -> (u32, u32, [u32; 2]) {
        let mesh = scene.meshes.insert(Geometry::plane(1.0, 1.0));
        let skin = scene.skins.insert(Skin {
            inverse_bind: vec![Mat4::IDENTITY],
        });
        let asset = scene.add_model_asset(description, vec![mesh], vec![skin], Vec::new());
        let materials = [0; 2].map(|_| scene.materials.insert(Material::default()));
        assert!(scene.set_model_materials(asset, materials.to_vec()));
        (asset, mesh, materials)
    }

    #[test]
    fn nodes_become_named_entities_with_their_meshes() {
        let mut parts = vec![
            node("Body", &[1, 2], 0),
            node("Wheel", &[], 2),
            node("Bone", &[], 1),
        ];
        parts[2].skin = Some(0);
        let description = description(parts);
        let mut scene = Scene::new();
        let (asset, mesh, materials) = setup(&mut scene, &description);
        let root = scene.spawn();
        let instance = scene.instantiate_model(asset, root, false).unwrap();

        let body = scene.find(Some(root), "Body").unwrap();
        let wheel = scene.find(Some(root), "Wheel").unwrap();
        assert_eq!(scene.entity(body).unwrap().parent(), Some(root));
        assert_eq!(scene.entity(wheel).unwrap().parent(), Some(body));
        // Two primitives hang as children, in order.
        let drawn: Vec<_> = instance
            .spawned
            .iter()
            .filter(|s| s.mesh == Some(mesh))
            .collect();
        assert_eq!(drawn.len(), 3);
        assert_eq!(drawn[0].material, Some(materials[0]));
        assert_eq!(drawn[1].material, Some(materials[1]));
        assert_eq!(scene.entity(wheel).unwrap().children().len(), 2);
        let bone = scene.find(Some(root), "Bone").unwrap();
        assert!(scene.entity(bone).unwrap().skin.is_some());
        assert!(!scene.entity(bone).unwrap().cast_shadow);
        assert!(scene.entity(root).unwrap().model_root);
        assert_eq!(scene.model_root_of(wheel), Some(root));
        assert_eq!(instance.animator, None);
    }

    #[test]
    fn a_failed_instance_leaves_nothing_behind() {
        let description = description(vec![node("A", &[1], 0), node("B", &[], 1)]);
        let mut scene = Scene::new();
        let (asset, _, materials) = setup(&mut scene, &description);
        scene.remove_material(materials[0]).unwrap();
        let root = scene.spawn();
        assert!(scene.instantiate_model(asset, root, true).is_err());
        assert!(scene.entity(root).unwrap().children().is_empty());
        assert_eq!(scene.entities.iter().count(), 1);
        assert!(scene.instantiate_model(999, root, true).is_err());
    }
}
