//! The scene graph: entities with parent/child transforms and the resources
//! they refer to.

use crate::animation::{Animator, Clip};
use crate::arena::Arena;
use crate::camera::{look_rotation, Camera, Follow};
use crate::environment::{Environment, PointLight};
use crate::face::{FaceCapture, HeadOverride, Performance};
use crate::geometry::{Aabb, Geometry};
use crate::hand::{FingerOverride, Hand};
use crate::ik::{Constraint, Override};
use crate::instance::ModelAsset;
use crate::material::Material;
use crate::navigation::NavGrid;
use crate::particles::ParticleSystem;
use crate::physics::Physics;
use crate::scene_file::SceneAsset;
use crate::skin::{Skin, SkinBinding};
use glam::{Mat4, Quat, Vec3};
use std::fmt;
use std::rc::Rc;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SceneError {
    NoSuchEntity(u32),
    NoSuchMesh(u32),
    NoSuchMaterial(u32),
    NoBody(u32),
    NoCharacter(u32),
    BadShape(&'static str),
    NoSuchSkin(u32),
    NoSuchClip(u32),
    NoSuchAnimator(u32),
    NoSuchConstraint(u32),
    NoSuchCapture(u32),
    NoSuchPerformance(u32),
    NoShapes(u32),
    NoSuchHand(u32),
    JointCount,
    ShortChain(u32),
    ParentCycle,
    ParentedBody,
}

impl fmt::Display for SceneError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoSuchEntity(id) => write!(f, "entity {id} does not exist (was it destroyed?)"),
            Self::NoSuchMesh(id) => write!(f, "mesh {id} does not exist"),
            Self::NoSuchMaterial(id) => write!(f, "material {id} does not exist"),
            Self::NoBody(id) => write!(f, "entity {id} has no physics body"),
            Self::NoCharacter(id) => write!(f, "entity {id} has no character controller"),
            Self::BadShape(why) => write!(f, "{why}"),
            Self::NoSuchSkin(id) => write!(f, "skin {id} does not exist"),
            Self::NoSuchClip(id) => {
                write!(
                    f,
                    "animation clip {id} does not exist (was its model destroyed?)"
                )
            }
            Self::NoSuchAnimator(id) => write!(f, "animator {id} does not exist"),
            Self::NoSuchConstraint(id) => {
                write!(
                    f,
                    "IK constraint {id} does not exist (was its bone destroyed?)"
                )
            }
            Self::NoSuchCapture(id) => {
                write!(f, "face capture {id} does not exist (was it destroyed?)")
            }
            Self::NoSuchPerformance(id) => write!(f, "face performance {id} is over"),
            Self::NoShapes(id) => write!(
                f,
                "entity {id} has no morph targets to perform with, and nothing to turn"
            ),
            Self::NoSuchHand(id) => {
                write!(f, "hand {id} does not exist (was its bone destroyed?)")
            }
            Self::JointCount => write!(f, "a skin needs exactly one entity per joint"),
            Self::ShortChain(id) => write!(
                f,
                "limb IK needs entity {id} to have a parent and a grandparent"
            ),
            Self::ParentCycle => write!(f, "an entity cannot be a descendant of itself"),
            Self::ParentedBody => {
                write!(
                    f,
                    "physics bodies and characters need an entity of their own, without a parent"
                )
            }
        }
    }
}

impl std::error::Error for SceneError {}

#[derive(Clone, Copy, Debug)]
pub struct Transform {
    pub position: Vec3,
    pub rotation: Quat,
    pub scale: Vec3,
}

impl Default for Transform {
    fn default() -> Self {
        Self {
            position: Vec3::ZERO,
            rotation: Quat::IDENTITY,
            scale: Vec3::ONE,
        }
    }
}

impl Transform {
    pub fn matrix(&self) -> Mat4 {
        Mat4::from_scale_rotation_translation(self.scale, self.rotation, self.position)
    }
}

pub struct Entity {
    pub transform: Transform,
    parent: Option<u32>,
    children: Vec<u32>,
    pub mesh: Option<u32>,
    /// `None` uses the default material.
    pub material: Option<u32>,
    pub visible: bool,
    pub cast_shadow: bool,
    pub light: Option<PointLight>,
    pub(crate) skin: Option<SkinBinding>,
    /// The weight of each of its mesh's morph targets.
    pub(crate) morph: Vec<f32>,
    /// For finding it again. Need not be unique.
    pub name: String,
    /// Whether a copy of a model hangs from it.
    pub model_root: bool,
    /// Counts up as entities are spawned.
    serial: u64,
    world: Mat4,
    world_visible: bool,
}

impl Default for Entity {
    fn default() -> Self {
        Self {
            transform: Transform::default(),
            parent: None,
            children: Vec::new(),
            mesh: None,
            material: None,
            visible: true,
            cast_shadow: true,
            light: None,
            skin: None,
            morph: Vec::new(),
            name: String::new(),
            model_root: false,
            serial: 0,
            world: Mat4::IDENTITY,
            world_visible: true,
        }
    }
}

impl Entity {
    /// Counts up as entities are spawned.
    pub(crate) fn serial(&self) -> u64 {
        self.serial
    }

    pub fn parent(&self) -> Option<u32> {
        self.parent
    }

    /// In the order they were attached.
    pub fn children(&self) -> &[u32] {
        &self.children
    }

    /// World matrix as of the last [`Scene::update_world_transforms`].
    pub fn world(&self) -> Mat4 {
        self.world
    }

    /// Visibility including all ancestors, as of the last update.
    pub fn world_visible(&self) -> bool {
        self.world_visible
    }
}

#[derive(Default)]
pub struct Scene {
    pub entities: Arena<Entity>,
    pub meshes: Arena<Geometry>,
    pub materials: Arena<Material>,
    pub skins: Arena<Skin>,
    pub clips: Arena<Clip>,
    pub animators: Arena<Animator>,
    pub constraints: Arena<Constraint>,
    pub physics: Physics,
    pub navigations: Arena<NavGrid>,
    pub particles: Arena<ParticleSystem>,
    pub models: Arena<ModelAsset>,
    pub scenes: Arena<SceneAsset>,
    pub follows: Arena<Follow>,
    /// Loaded face captures, which performances share.
    pub captures: Arena<Rc<FaceCapture>>,
    pub performances: Arena<Performance>,
    pub hands: Arena<Hand>,
    spawned: u64,
    /// Seconds simulated, which drives wind and waves.
    pub time: f64,
    /// Bone rotations that IK changed in the last solve.
    pub(crate) ik_overrides: Vec<Override>,
    /// Heads that performances turned in the last step.
    pub(crate) face_overrides: Vec<HeadOverride>,
    /// Finger joints that hands turned in the last step.
    pub(crate) finger_overrides: Vec<FingerOverride>,
    pub default_material: Material,
    pub camera: Camera,
    pub environment: Environment,
}

impl Scene {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn entity(&self, id: u32) -> Result<&Entity, SceneError> {
        self.entities.get(id).ok_or(SceneError::NoSuchEntity(id))
    }

    pub fn entity_mut(&mut self, id: u32) -> Result<&mut Entity, SceneError> {
        self.entities
            .get_mut(id)
            .ok_or(SceneError::NoSuchEntity(id))
    }

    pub fn spawn(&mut self) -> u32 {
        self.spawned += 1;
        self.entities.insert(Entity {
            serial: self.spawned,
            ..Entity::default()
        })
    }

    /// With `within`, the nearest descendant of that entity with this name,
    /// searching level by level. Without it, the earliest spawned entity of all
    /// with the name.
    pub fn find(&self, within: Option<u32>, name: &str) -> Option<u32> {
        let Some(root) = within else {
            return self
                .entities
                .iter()
                .filter(|(_, e)| e.name == name)
                .min_by_key(|(_, e)| e.serial)
                .map(|(id, _)| id);
        };
        let mut queue = self.entities.get(root)?.children.clone();
        let mut next = 0;
        while let Some(&id) = queue.get(next) {
            let entity = self.entities.get(id)?;
            if entity.name == name {
                return Some(id);
            }
            queue.extend_from_slice(&entity.children);
            next += 1;
        }
        None
    }

    /// The model instance an entity belongs to: itself or its nearest ancestor
    /// that is the root of one.
    pub fn model_root_of(&self, id: u32) -> Option<u32> {
        let mut next = Some(id);
        while let Some(current) = next {
            let entity = self.entities.get(current)?;
            if entity.model_root {
                return Some(current);
            }
            next = entity.parent;
        }
        None
    }

    pub fn update_particles(&mut self, dt: f32) {
        for id in self.particles.handles() {
            if let Some(system) = self.particles.get_mut(id) {
                system.update(dt);
            }
        }
    }

    /// Removes an entity and all of its descendants, returning their ids.
    pub fn despawn(&mut self, id: u32) -> Result<Vec<u32>, SceneError> {
        self.entity(id)?;
        self.detach(id);
        let mut removed = Vec::new();
        let mut stack = vec![id];
        while let Some(next) = stack.pop() {
            if let Some(entity) = self.entities.remove(next) {
                stack.extend(entity.children);
                self.physics.remove_body(next);
                self.physics.remove_solid(next);
                self.physics.remove_character(next);
                removed.push(next);
            }
        }
        self.drop_orphans();
        Ok(removed)
    }

    /// Removes animators, constraints, performances and hands whose entities
    /// are gone.
    fn drop_orphans(&mut self) {
        for id in self.hands.handles() {
            if self
                .hands
                .get(id)
                .is_some_and(|h| !self.entities.contains(h.root))
            {
                self.hands.remove(id);
            }
        }
        for id in self.performances.handles() {
            if self
                .performances
                .get(id)
                .is_some_and(|p| !self.entities.contains(p.entity))
            {
                self.performances.remove(id);
            }
        }
        for id in self.animators.handles() {
            if self
                .animators
                .get(id)
                .is_some_and(|a| !self.entities.contains(a.root))
            {
                self.animators.remove(id);
            }
        }
        for id in self.constraints.handles() {
            if self
                .constraints
                .get(id)
                .is_some_and(|c| !self.entities.contains(c.bone))
            {
                self.constraints.remove(id);
            }
        }
    }

    fn detach(&mut self, id: u32) {
        let parent = self.entities.get_mut(id).and_then(|e| e.parent.take());
        if let Some(parent) = parent.and_then(|p| self.entities.get_mut(p)) {
            parent.children.retain(|&c| c != id);
        }
    }

    /// Re-parents an entity. Its local transform is left unchanged.
    pub fn set_parent(&mut self, id: u32, parent: Option<u32>) -> Result<(), SceneError> {
        self.entity(id)?;
        if let Some(parent) = parent {
            if self.physics.moves(id) {
                return Err(SceneError::ParentedBody);
            }
            let mut ancestor = Some(parent);
            while let Some(a) = ancestor {
                if a == id {
                    return Err(SceneError::ParentCycle);
                }
                ancestor = self.entity(a)?.parent;
            }
        }
        self.detach(id);
        if let Some(parent) = parent {
            self.entity_mut(parent)?.children.push(id);
            self.entity_mut(id)?.parent = Some(parent);
        }
        Ok(())
    }

    /// Moves an entity. For a body or character this teleports it.
    pub fn set_position(&mut self, id: u32, position: Vec3) -> Result<(), SceneError> {
        self.entity_mut(id)?.transform.position = position;
        Ok(())
    }

    /// Also sets its morph weights to the ones the mesh starts with, unless the
    /// mesh does not change.
    pub fn set_mesh(&mut self, id: u32, mesh: Option<u32>) -> Result<(), SceneError> {
        let defaults = match mesh {
            Some(mesh) => self
                .meshes
                .get(mesh)
                .ok_or(SceneError::NoSuchMesh(mesh))?
                .morph_defaults
                .clone(),
            None => Vec::new(),
        };
        let entity = self.entity_mut(id)?;
        if entity.mesh != mesh {
            entity.mesh = mesh;
            entity.morph = defaults;
        }
        Ok(())
    }

    pub fn set_material(&mut self, id: u32, material: Option<u32>) -> Result<(), SceneError> {
        if let Some(material) = material {
            if !self.materials.contains(material) {
                return Err(SceneError::NoSuchMaterial(material));
            }
        }
        self.entity_mut(id)?.material = material;
        Ok(())
    }

    pub fn remove_mesh(&mut self, mesh: u32) -> Result<(), SceneError> {
        self.meshes
            .remove(mesh)
            .ok_or(SceneError::NoSuchMesh(mesh))?;
        // Colliders keep their own copy of the triangles.
        self.physics.forget_mesh(mesh);
        for (_, entity) in self.entities.iter_mut() {
            if entity.mesh == Some(mesh) {
                entity.mesh = None;
                entity.morph.clear();
            }
        }
        Ok(())
    }

    pub fn remove_material(&mut self, material: u32) -> Result<(), SceneError> {
        self.materials
            .remove(material)
            .ok_or(SceneError::NoSuchMaterial(material))?;
        for (_, entity) in self.entities.iter_mut() {
            if entity.material == Some(material) {
                entity.material = None;
            }
        }
        Ok(())
    }

    /// Whether `id` is `ancestor` or one of its descendants.
    pub fn is_within(&self, id: u32, ancestor: u32) -> bool {
        let mut next = Some(id);
        while let Some(current) = next {
            if current == ancestor {
                return true;
            }
            next = self.entities.get(current).and_then(|e| e.parent);
        }
        false
    }

    /// Current world matrix, computed from the ancestor chain.
    pub fn world_matrix(&self, id: u32) -> Result<Mat4, SceneError> {
        let entity = self.entity(id)?;
        let mut matrix = entity.transform.matrix();
        let mut parent = entity.parent;
        while let Some(p) = parent {
            let e = self.entity(p)?;
            matrix = e.transform.matrix() * matrix;
            parent = e.parent;
        }
        Ok(matrix)
    }

    /// Rotates an entity so its -Z axis faces a world space point.
    pub fn look_at(&mut self, id: u32, target: Vec3, up: Vec3) -> Result<(), SceneError> {
        let parent_world = match self.entity(id)?.parent {
            Some(p) => self.world_matrix(p)?,
            None => Mat4::IDENTITY,
        };
        let world_position = parent_world.transform_point3(self.entity(id)?.transform.position);
        let Some(world_rotation) = look_rotation(target - world_position, up) else {
            return Ok(());
        };
        let (_, parent_rotation, _) = parent_world.to_scale_rotation_translation();
        self.entity_mut(id)?.transform.rotation =
            (parent_rotation.inverse() * world_rotation).normalize();
        Ok(())
    }

    /// Recomputes cached world matrices and visibility. `alpha` in `0..=1`
    /// blends bodies and characters between their last two simulation steps;
    /// pass 1 for the exact current state.
    /// The world space box around everything an entity and its descendants
    /// draw, in their current shapes, hidden ones included. `None` if they draw
    /// nothing. Call [`Scene::update_world_transforms`] first.
    pub fn bounds(&self, id: u32) -> Result<Option<Aabb>, SceneError> {
        self.entity(id)?;
        let mut pending = vec![id];
        let mut found: Option<Aabb> = None;
        while let Some(at) = pending.pop() {
            let entity = self.entity(at)?;
            pending.extend_from_slice(entity.children());
            let Some(mesh) = entity.mesh.and_then(|m| self.meshes.get(m)) else {
                continue;
            };
            let placed = match self.joint_matrices(entity) {
                Some(palette) => mesh.skinned_bounds(&palette),
                None => mesh.morphed_bounds(&entity.morph).transformed(entity.world),
            };
            found = Some(found.map_or(placed, |b| b.union(placed)));
        }
        Ok(found)
    }

    pub fn update_world_transforms(&mut self, alpha: f32) {
        let mut stack: Vec<(u32, Mat4, bool)> = self
            .entities
            .iter()
            .filter(|(_, e)| e.parent.is_none())
            .map(|(id, _)| (id, Mat4::IDENTITY, true))
            .collect();
        while let Some((id, parent_world, parent_visible)) = stack.pop() {
            let Some(entity) = self.entities.get_mut(id) else {
                continue;
            };
            let mut local = entity.transform;
            (local.position, local.rotation) =
                self.physics
                    .interpolated(id, local.position, local.rotation, alpha);
            entity.world = parent_world * local.matrix();
            entity.world_visible = parent_visible && entity.visible;
            let (world, visible) = (entity.world, entity.world_visible);
            stack.extend(entity.children.iter().map(|&c| (c, world, visible)));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn transforms_and_visibility_are_inherited() {
        let mut scene = Scene::new();
        let parent = scene.spawn();
        let child = scene.spawn();
        scene.set_parent(child, Some(parent)).unwrap();
        scene.entity_mut(parent).unwrap().transform = Transform {
            position: Vec3::new(10.0, 0.0, 0.0),
            rotation: Quat::from_rotation_y(std::f32::consts::FRAC_PI_2),
            scale: Vec3::splat(2.0),
        };
        scene
            .set_position(child, Vec3::new(0.0, 0.0, -1.0))
            .unwrap();
        scene.entity_mut(parent).unwrap().visible = false;
        scene.update_world_transforms(1.0);
        let child = scene.entity(child).unwrap();
        let p = child.world().transform_point3(Vec3::ZERO);
        assert!(p.abs_diff_eq(Vec3::new(8.0, 0.0, 0.0), 1e-5), "{p}");
        assert!(!child.world_visible());
    }

    #[test]
    fn names_are_found_nearest_first_or_earliest_spawned() {
        let mut scene = Scene::new();
        let named = |scene: &mut Scene, name: &str, parent| {
            let id = scene.spawn();
            scene.entity_mut(id).unwrap().name = name.into();
            scene.set_parent(id, parent).unwrap();
            id
        };
        let spare = named(&mut scene, "spare", None);
        let root = named(&mut scene, "wheel", None);
        let arm = named(&mut scene, "arm", Some(root));
        let deep = named(&mut scene, "wheel", Some(arm));
        let near = named(&mut scene, "wheel", Some(root));
        assert_eq!(scene.find(Some(root), "wheel"), Some(near));
        assert_eq!(scene.find(Some(arm), "wheel"), Some(deep));
        assert_eq!(scene.find(Some(near), "wheel"), None);
        // A later entity in a reused slot does not count as earlier.
        scene.despawn(spare).unwrap();
        named(&mut scene, "wheel", None);
        assert_eq!(scene.find(None, "wheel"), Some(root));
        assert_eq!(scene.find(None, "missing"), None);
    }

    #[test]
    fn cycles_are_rejected() {
        let mut scene = Scene::new();
        let a = scene.spawn();
        let b = scene.spawn();
        scene.set_parent(b, Some(a)).unwrap();
        assert_eq!(scene.set_parent(a, Some(b)), Err(SceneError::ParentCycle));
        assert_eq!(scene.set_parent(a, Some(a)), Err(SceneError::ParentCycle));
    }

    #[test]
    fn despawn_removes_descendants_and_unlinks_from_parent() {
        let mut scene = Scene::new();
        let [root, mid, leaf] = [scene.spawn(), scene.spawn(), scene.spawn()];
        scene.set_parent(mid, Some(root)).unwrap();
        scene.set_parent(leaf, Some(mid)).unwrap();
        let mut removed = scene.despawn(mid).unwrap();
        removed.sort_unstable();
        let mut expected = vec![mid, leaf];
        expected.sort_unstable();
        assert_eq!(removed, expected);
        assert!(scene.entity(root).unwrap().children.is_empty());
        assert_eq!(scene.despawn(mid), Err(SceneError::NoSuchEntity(mid)));
    }

    #[test]
    fn removing_a_resource_clears_references() {
        let mut scene = Scene::new();
        let mesh = scene.meshes.insert(Geometry::plane(1.0, 1.0));
        let entity = scene.spawn();
        scene.set_mesh(entity, Some(mesh)).unwrap();
        scene.remove_mesh(mesh).unwrap();
        assert_eq!(scene.entity(entity).unwrap().mesh, None);
        assert_eq!(
            scene.set_mesh(entity, Some(mesh)),
            Err(SceneError::NoSuchMesh(mesh))
        );
    }

    #[test]
    fn look_at_accounts_for_parent_rotation() {
        let mut scene = Scene::new();
        let parent = scene.spawn();
        let child = scene.spawn();
        scene.set_parent(child, Some(parent)).unwrap();
        scene.entity_mut(parent).unwrap().transform.rotation = Quat::from_rotation_y(1.0);
        scene
            .look_at(child, Vec3::new(5.0, 0.0, 0.0), Vec3::Y)
            .unwrap();
        let forward = scene
            .world_matrix(child)
            .unwrap()
            .transform_vector3(Vec3::NEG_Z);
        assert!(forward.abs_diff_eq(Vec3::X, 1e-5), "{forward}");
    }
}
