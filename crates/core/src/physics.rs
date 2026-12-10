//! Physics, simulated by [Rapier](https://rapier.rs).
//!
//! Three kinds of thing live in one Rapier world and interact with each other:
//! rigid bodies, solid meshes ("colliders") and characters. The scene's entity
//! transforms are the public state: whatever the game changes is pushed into
//! Rapier before a step, and the results are written back after it.

use crate::character::{Character, Mover};
use crate::geometry::Geometry;
use crate::raycast::{Ray, RayHit};
use crate::scene::{Scene, SceneError};
use glam::{Mat4, Quat, Vec3};
use rapier3d::pipeline::PhysicsWorld as RapierWorld;
use rapier3d::prelude as rapier;
use rapier3d::prelude::{
    ActiveCollisionTypes, ActiveEvents, CoefficientCombineRule, ColliderBuilder, ColliderHandle,
    Pose, RigidBodyBuilder, RigidBodyHandle, RigidBodyType, SharedShape, TriMeshFlags,
};
use std::collections::{BTreeMap, HashMap};
use std::sync::mpsc;

/// Enough to cover a 0.1 second frame at the default step.
const MAX_SUBSTEPS: u32 = 12;
const DEFAULT_STEP: f32 = 1.0 / 120.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BodyKind {
    /// Never moves by itself.
    Static,
    /// Moved by gravity, forces and collisions.
    Dynamic,
    /// Moves by its velocity only and pushes dynamic bodies.
    Kinematic,
}

/// Dimensions are in world units: the entity's scale is not applied to the
/// primitive shapes. Mesh based shapes do include it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Shape {
    Sphere {
        radius: f32,
    },
    Box {
        half_extents: Vec3,
    },
    /// Upright along Y. `height` includes both round ends.
    Capsule {
        radius: f32,
        height: f32,
    },
    /// Upright along Y.
    Cylinder {
        radius: f32,
        height: f32,
    },
    /// The convex hull of a mesh.
    Hull {
        mesh: u32,
    },
    /// The exact triangles of a mesh. Not available to dynamic bodies.
    Mesh {
        mesh: u32,
    },
}

#[derive(Clone, Copy, Debug)]
pub struct BodyOptions {
    pub kind: BodyKind,
    pub shape: Shape,
    pub mass: f32,
    pub restitution: f32,
    pub friction: f32,
    pub gravity_scale: f32,
    /// Reports collisions but never pushes or gets pushed.
    pub sensor: bool,
    /// Keeps a dynamic body upright.
    pub lock_rotation: bool,
    /// Stops fast bodies from passing through thin things.
    pub ccd: bool,
    pub linear_damping: f32,
    pub angular_damping: f32,
}

impl BodyOptions {
    pub fn new(kind: BodyKind, shape: Shape) -> Self {
        Self {
            kind,
            shape,
            mass: 1.0,
            restitution: 0.0,
            friction: 0.5,
            gravity_scale: 1.0,
            sensor: false,
            lock_rotation: false,
            ccd: true,
            linear_damping: 0.0,
            angular_damping: 0.0,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CollisionEvent {
    pub a: u32,
    pub b: u32,
    /// `true` when the pair starts touching, `false` when it separates.
    pub started: bool,
}

pub(crate) struct Body {
    pub(crate) handle: RigidBodyHandle,
    pub(crate) collider: ColliderHandle,
    /// Position and rotation before and after the last step, for rendering.
    previous: (Vec3, Quat),
    current: (Vec3, Quat),
}

/// A solid mesh attached to an entity.
pub(crate) struct Solid {
    pub(crate) collider: ColliderHandle,
    /// Solids that move get a kinematic body, so that they carry and push.
    carrier: Option<RigidBodyHandle>,
    mesh: u32,
    /// The entity's world matrix as last handed to Rapier.
    matrix: Mat4,
    /// Where it was and where it is going during the current frame.
    from: Pose,
    to: Pose,
}

pub struct Physics {
    pub(crate) world: RapierWorld,
    pub fixed_step: f32,
    accumulator: f32,
    pub(crate) bodies: BTreeMap<u32, Body>,
    pub(crate) solids: BTreeMap<u32, Solid>,
    pub(crate) characters: BTreeMap<u32, Mover>,
    /// The entity behind each Rapier collider, including removed ones that
    /// still have events to report.
    pub(crate) owners: HashMap<ColliderHandle, u32>,
    retired: Vec<ColliderHandle>,
    /// Always empty. See `move_character`.
    pub(crate) no_bodies: rapier::RigidBodySet,
    /// Collision trees for meshes, by mesh and scale.
    meshes: HashMap<(u32, [u32; 3]), SharedShape>,
}

impl Default for Physics {
    fn default() -> Self {
        let mut world = RapierWorld::new();
        world.integration_parameters.dt = DEFAULT_STEP;
        Self {
            world,
            fixed_step: DEFAULT_STEP,
            accumulator: 0.0,
            bodies: BTreeMap::new(),
            solids: BTreeMap::new(),
            characters: BTreeMap::new(),
            owners: HashMap::new(),
            retired: Vec::new(),
            no_bodies: rapier::RigidBodySet::new(),
            meshes: HashMap::new(),
        }
    }
}

impl Physics {
    /// Whether an entity has a body, a collider or a character controller.
    pub(crate) fn holds(&self, id: u32) -> bool {
        self.bodies.contains_key(&id)
            || self.solids.contains_key(&id)
            || self.characters.contains_key(&id)
    }

    pub fn gravity(&self) -> Vec3 {
        self.world.gravity
    }

    pub fn set_gravity(&mut self, gravity: Vec3) {
        if gravity.is_finite() && gravity != self.world.gravity {
            self.world.gravity = gravity;
            // Resting bodies must notice that down has changed.
            self.world.wake_up_all(true);
        }
    }

    /// Fraction of a fixed step that has accumulated but not been simulated.
    pub fn alpha(&self) -> f32 {
        (self.accumulator / self.fixed_step).clamp(0.0, 1.0)
    }

    /// Whether `step(dt)` would simulate at least one fixed step.
    pub fn will_simulate(&self, dt: f32) -> bool {
        dt.is_finite() && dt > 0.0 && self.accumulator + dt >= self.fixed_step
    }

    /// Whether the entity is moved by physics, and so cannot have a parent.
    pub(crate) fn moves(&self, id: u32) -> bool {
        self.bodies.contains_key(&id) || self.characters.contains_key(&id)
    }

    /// Where to draw a body or character between two steps, unless the game
    /// has just moved it.
    pub(crate) fn interpolated(
        &self,
        id: u32,
        position: Vec3,
        rotation: Quat,
        alpha: f32,
    ) -> (Vec3, Quat) {
        if let Some(body) = self.bodies.get(&id) {
            if body.current == (position, rotation) {
                return (
                    body.previous.0.lerp(position, alpha),
                    body.previous.1.slerp(rotation, alpha),
                );
            }
        }
        if let Some(mover) = self.characters.get(&id) {
            if mover.current == position {
                return (mover.previous.lerp(position, alpha), rotation);
            }
        }
        (position, rotation)
    }

    /// Where something riding on an entity at `position` ends up after one
    /// step, which covers the part of the frame from `from` to `to`.
    pub(crate) fn carry(&self, id: u32, position: Vec3, from: f32, to: f32) -> Option<Vec3> {
        let (before, after) = if let Some(solid) = self.solids.get(&id) {
            (
                solid.from.lerp(&solid.to, from),
                solid.from.lerp(&solid.to, to),
            )
        } else {
            let body = self.bodies.get(&id)?;
            let pose = |(translation, rotation)| Pose {
                translation,
                rotation,
                ..Pose::IDENTITY
            };
            (pose(body.previous), pose(body.current))
        };
        (before != after).then(|| after.transform_point(before.inverse_transform_point(position)))
    }

    fn forget_collider(&mut self, handle: ColliderHandle) {
        self.retired.push(handle);
    }

    pub(crate) fn remove_body(&mut self, id: u32) {
        if let Some(body) = self.bodies.remove(&id) {
            self.forget_collider(body.collider);
            self.world.remove_body(body.handle);
        }
    }

    pub(crate) fn remove_solid(&mut self, id: u32) {
        if let Some(solid) = self.solids.remove(&id) {
            self.forget_collider(solid.collider);
            self.world.remove_collider(solid.collider);
            if let Some(carrier) = solid.carrier {
                self.world.remove_body(carrier);
            }
        }
    }

    pub(crate) fn remove_character(&mut self, id: u32) {
        if let Some(mover) = self.characters.remove(&id) {
            self.forget_collider(mover.collider);
            self.world.remove_body(mover.body);
        }
    }

    /// Forgets the cached shapes of a destroyed mesh.
    pub(crate) fn forget_mesh(&mut self, mesh: u32) {
        self.meshes.retain(|&(m, _), _| m != mesh);
    }

    /// The triangles of a mesh, scaled, as a Rapier shape.
    fn mesh_shape(
        &mut self,
        mesh: u32,
        geometry: &Geometry,
        scale: Vec3,
    ) -> Result<SharedShape, SceneError> {
        let key = (mesh, scale.to_array().map(f32::to_bits));
        if let Some(shape) = self.meshes.get(&key) {
            return Ok(shape.clone());
        }
        let vertices: Vec<Vec3> = geometry.positions.iter().map(|&p| p * scale).collect();
        // A mirroring scale turns triangles inside out unless they are flipped.
        let mirrored = scale.x * scale.y * scale.z < 0.0;
        let indices: Vec<[u32; 3]> = geometry
            .indices
            .as_chunks::<3>()
            .0
            .iter()
            .filter(|t| {
                let [a, b, c] = t.map(|i| vertices[i as usize]);
                (b - a).cross(c - a).length_squared() > 1e-14
            })
            .map(|&[a, b, c]| if mirrored { [a, c, b] } else { [a, b, c] })
            .collect();
        // Fixing internal edges stops things catching on the seams between
        // triangles as they slide over flat ground.
        let shape = SharedShape::trimesh_with_flags(
            vertices,
            indices,
            TriMeshFlags::FIX_INTERNAL_EDGES_TWO_SIDED,
        )
        .map_err(|_| SceneError::BadShape("the mesh has no usable triangles"))?;
        self.meshes.insert(key, shape.clone());
        Ok(shape)
    }
}

/// The position, rotation and scale of a world matrix, if it has any volume.
pub(crate) fn split(matrix: Mat4) -> Option<(Pose, Vec3)> {
    if !matrix.is_finite() || matrix.determinant().abs() < 1e-12 {
        return None;
    }
    let (scale, rotation, translation) = matrix.to_scale_rotation_translation();
    Some((
        Pose {
            translation,
            rotation: rotation.normalize(),
            ..Pose::IDENTITY
        },
        scale,
    ))
}

fn positive(values: &[f32]) -> bool {
    values.iter().all(|v| v.is_finite() && *v > 0.0)
}

/// Sensors should hear about everything that moves.
fn active_types() -> ActiveCollisionTypes {
    ActiveCollisionTypes::default()
        | ActiveCollisionTypes::KINEMATIC_FIXED
        | ActiveCollisionTypes::KINEMATIC_KINEMATIC
}

impl Scene {
    /// Gives an entity a rigid body, replacing any it already has.
    pub fn set_body(&mut self, id: u32, options: BodyOptions) -> Result<(), SceneError> {
        let entity = self.entity(id)?;
        if entity.parent().is_some() || self.physics.characters.contains_key(&id) {
            return Err(SceneError::ParentedBody);
        }
        let transform = entity.transform;
        if options.mass.is_nan() || options.mass <= 0.0 {
            return Err(SceneError::BadShape("body mass must be positive"));
        }
        let size = || SceneError::BadShape("body dimensions must be positive");
        let shape = match options.shape {
            Shape::Sphere { radius } => positive(&[radius]).then(|| SharedShape::ball(radius)),
            Shape::Box { half_extents: h } => {
                positive(&h.to_array()).then(|| SharedShape::cuboid(h.x, h.y, h.z))
            }
            Shape::Capsule { radius, height } => positive(&[radius, height])
                .then(|| SharedShape::capsule_y((height * 0.5 - radius).max(0.0), radius)),
            Shape::Cylinder { radius, height } => {
                positive(&[radius, height]).then(|| SharedShape::cylinder(height * 0.5, radius))
            }
            Shape::Hull { mesh } => {
                let geometry = self.meshes.get(mesh).ok_or(SceneError::NoSuchMesh(mesh))?;
                let points: Vec<Vec3> = geometry
                    .positions
                    .iter()
                    .map(|&p| p * transform.scale)
                    .collect();
                let hull = SharedShape::convex_hull(&points)
                    .ok_or(SceneError::BadShape("the mesh has no convex hull"))?;
                Some(hull)
            }
            Shape::Mesh { mesh } => {
                if options.kind == BodyKind::Dynamic {
                    return Err(SceneError::BadShape(
                        "a dynamic body cannot be a triangle mesh; use a convex hull",
                    ));
                }
                let geometry = self.meshes.get(mesh).ok_or(SceneError::NoSuchMesh(mesh))?;
                Some(self.physics.mesh_shape(mesh, geometry, transform.scale)?)
            }
        }
        .ok_or_else(size)?;

        self.physics.remove_body(id);
        let builder = match options.kind {
            BodyKind::Static => RigidBodyBuilder::fixed(),
            BodyKind::Dynamic => RigidBodyBuilder::dynamic(),
            BodyKind::Kinematic => RigidBodyBuilder::kinematic_velocity_based(),
        };
        let pose = Pose {
            translation: transform.position,
            rotation: transform.rotation,
            ..Pose::IDENTITY
        };
        let mut builder = builder
            .pose(pose)
            .gravity_scale(options.gravity_scale)
            .linear_damping(options.linear_damping.max(0.0))
            .angular_damping(options.angular_damping.max(0.0))
            .ccd_enabled(options.ccd && options.kind == BodyKind::Dynamic);
        if options.lock_rotation {
            builder = builder.lock_rotations();
        }
        let handle = self.physics.world.insert_body(builder);
        let collider = ColliderBuilder::new(shape)
            .mass(options.mass)
            .friction(options.friction.max(0.0))
            .restitution(options.restitution.max(0.0))
            // The bouncier of two things decides.
            .restitution_combine_rule(CoefficientCombineRule::Max)
            .sensor(options.sensor)
            .active_events(ActiveEvents::COLLISION_EVENTS)
            .active_collision_types(active_types());
        let collider = self.physics.world.insert_collider(collider, Some(handle));
        self.physics.owners.insert(collider, id);
        let state = (transform.position, transform.rotation);
        self.physics.bodies.insert(
            id,
            Body {
                handle,
                collider,
                previous: state,
                current: state,
            },
        );
        Ok(())
    }

    pub fn remove_body(&mut self, id: u32) -> Result<(), SceneError> {
        self.entity(id)?;
        self.physics.remove_body(id);
        Ok(())
    }

    pub fn has_body(&self, id: u32) -> bool {
        self.physics.bodies.contains_key(&id)
    }

    fn body(&self, id: u32) -> Result<&rapier::RigidBody, SceneError> {
        let body = self.physics.bodies.get(&id);
        body.and_then(|b| self.physics.world.bodies.get(b.handle))
            .ok_or(SceneError::NoBody(id))
    }

    fn body_mut(&mut self, id: u32) -> Result<&mut rapier::RigidBody, SceneError> {
        // Moves the game has made must land before forces act on them.
        self.sync_body(id);
        let handle = self.physics.bodies.get(&id).map(|b| b.handle);
        handle
            .and_then(|h| self.physics.world.bodies.get_mut(h))
            .ok_or(SceneError::NoBody(id))
    }

    pub fn velocity(&self, id: u32) -> Result<Vec3, SceneError> {
        Ok(self.body(id)?.linvel())
    }

    pub fn set_velocity(&mut self, id: u32, velocity: Vec3) -> Result<(), SceneError> {
        let body = self.body_mut(id)?;
        if velocity.is_finite() {
            body.set_linvel(velocity, true);
        }
        Ok(())
    }

    /// Radians per second about each world axis.
    pub fn angular_velocity(&self, id: u32) -> Result<Vec3, SceneError> {
        Ok(self.body(id)?.angvel())
    }

    pub fn set_angular_velocity(&mut self, id: u32, velocity: Vec3) -> Result<(), SceneError> {
        let body = self.body_mut(id)?;
        if velocity.is_finite() {
            body.set_angvel(velocity, true);
        }
        Ok(())
    }

    /// Instantly changes a dynamic body's motion. Applied at `point` (world
    /// space) it also sets the body spinning.
    pub fn apply_impulse(
        &mut self,
        id: u32,
        impulse: Vec3,
        point: Option<Vec3>,
    ) -> Result<(), SceneError> {
        let body = self.body_mut(id)?;
        if impulse.is_finite() {
            match point.filter(|p| p.is_finite()) {
                Some(point) => body.apply_impulse_at_point(impulse, point, true),
                None => body.apply_impulse(impulse, true),
            }
        }
        Ok(())
    }

    pub fn apply_torque_impulse(&mut self, id: u32, impulse: Vec3) -> Result<(), SceneError> {
        let body = self.body_mut(id)?;
        if impulse.is_finite() {
            body.apply_torque_impulse(impulse, true);
        }
        Ok(())
    }

    /// Makes an entity solid, using the triangles of `mesh` placed by the
    /// entity's world transform. `None` removes the collider.
    pub fn set_collider(&mut self, id: u32, mesh: Option<u32>) -> Result<(), SceneError> {
        self.entity(id)?;
        let Some(mesh) = mesh else {
            self.physics.remove_solid(id);
            return Ok(());
        };
        let matrix = self.world_matrix(id)?;
        let geometry = self.meshes.get(mesh).ok_or(SceneError::NoSuchMesh(mesh))?;
        let (pose, scale) = split(matrix).ok_or(SceneError::BadShape(
            "a collider cannot be scaled to nothing",
        ))?;
        let shape = self.physics.mesh_shape(mesh, geometry, scale)?;
        self.physics.remove_solid(id);
        let collider = ColliderBuilder::new(shape)
            .position(pose)
            .friction(0.7)
            .active_collision_types(active_types());
        let collider = self.physics.world.insert_collider(collider, None);
        self.physics.owners.insert(collider, id);
        self.physics.solids.insert(
            id,
            Solid {
                collider,
                carrier: None,
                mesh,
                matrix,
                from: pose,
                to: pose,
            },
        );
        Ok(())
    }

    /// Pushes a body's transform into Rapier if the game has changed it.
    fn sync_body(&mut self, id: u32) {
        let (Some(entry), Some(entity)) = (self.physics.bodies.get_mut(&id), self.entities.get(id))
        else {
            return;
        };
        let state = (entity.transform.position, entity.transform.rotation);
        if state == entry.current || !state.0.is_finite() {
            return;
        }
        entry.previous = state;
        entry.current = state;
        let pose = Pose {
            translation: state.0,
            rotation: state.1,
            ..Pose::IDENTITY
        };
        let handle = entry.handle;
        if let Some(body) = self.physics.world.bodies.get_mut(handle) {
            let fixed = body.body_type() == RigidBodyType::Fixed;
            body.set_position(pose, true);
            if fixed {
                // Whatever rested against it has to look again.
                self.physics.world.wake_up_all(true);
            }
        }
    }

    /// Finds the solids that have moved and works out where they are going.
    fn sync_solids(&mut self) {
        let ids: Vec<u32> = self.physics.solids.keys().copied().collect();
        for id in ids {
            let Ok(matrix) = self.world_matrix(id) else {
                continue;
            };
            let Some(solid) = self.physics.solids.get_mut(&id) else {
                continue;
            };
            solid.from = solid.to;
            if matrix == solid.matrix {
                continue;
            }
            let Some((pose, scale)) = split(matrix) else {
                continue;
            };
            let old_scale = split(solid.matrix).map(|(_, s)| s);
            solid.matrix = matrix;
            solid.to = pose;
            let (collider, mesh, carrier) = (solid.collider, solid.mesh, solid.carrier);
            // Allow for rounding when only the position or rotation changed.
            if old_scale.is_none_or(|old| !old.abs_diff_eq(scale, 1e-4)) {
                let shape = self
                    .meshes
                    .get(mesh)
                    .and_then(|g| self.physics.mesh_shape(mesh, g, scale).ok());
                if let (Some(shape), Some(c)) =
                    (shape, self.physics.world.colliders.get_mut(collider))
                {
                    c.set_shape(shape);
                }
            }
            if carrier.is_none() {
                let from = solid_pose(&self.physics, collider);
                let world = &mut self.physics.world;
                let body =
                    world.insert_body(RigidBodyBuilder::kinematic_position_based().pose(from));
                world
                    .colliders
                    .set_parent(collider, Some(body), &mut world.bodies);
                if let Some(c) = world.colliders.get_mut(collider) {
                    c.set_position_wrt_parent(Pose::IDENTITY);
                }
                if let Some(solid) = self.physics.solids.get_mut(&id) {
                    solid.carrier = Some(body);
                    solid.from = from;
                }
            }
        }
    }

    /// Advances physics by `dt` seconds in fixed size steps.
    pub fn step_physics(&mut self, dt: f32) -> Vec<CollisionEvent> {
        let mut events = Vec::new();
        if !dt.is_finite() || dt <= 0.0 {
            return events;
        }
        // Drop time rather than spiral when the host stalls.
        let h = self.physics.fixed_step;
        self.physics.accumulator = (self.physics.accumulator + dt).min(h * MAX_SUBSTEPS as f32);
        let steps = (self.physics.accumulator / h) as u32;
        if steps == 0 {
            return events;
        }
        self.physics.accumulator -= steps as f32 * h;
        self.physics.world.integration_parameters.dt = h;

        let ids: Vec<u32> = self.physics.bodies.keys().copied().collect();
        for id in ids {
            self.sync_body(id);
        }
        self.sync_solids();
        self.sync_characters();

        let (collisions, received) = mpsc::channel();
        let (forces, _) = mpsc::channel();
        let (tears, _) = mpsc::channel();
        let collector = rapier::ChannelEventCollector::new(collisions, forces, tears);

        for step in 1..=steps {
            // Spread each solid's movement evenly over the steps, so that it
            // has a steady velocity.
            let t = step as f32 / steps as f32;
            let poses: Vec<(RigidBodyHandle, Pose)> = self
                .physics
                .solids
                .values()
                .filter(|s| s.from != s.to)
                .filter_map(|s| Some((s.carrier?, s.from.lerp(&s.to, t))))
                .collect();
            for (handle, pose) in poses {
                if let Some(body) = self.physics.world.bodies.get_mut(handle) {
                    body.set_next_kinematic_position(pose);
                }
            }

            self.physics.world.step_with_events(&(), &collector);

            self.read_bodies();
            self.move_characters(h, (step - 1) as f32 / steps as f32, t);

            for event in received.try_iter() {
                let owner = |c| self.physics.owners.get(&c).copied();
                if let (Some(a), Some(b)) = (owner(event.collider1()), owner(event.collider2())) {
                    events.push(CollisionEvent {
                        a: a.min(b),
                        b: a.max(b),
                        started: event.started(),
                    });
                }
            }
            for handle in std::mem::take(&mut self.physics.retired) {
                self.physics.owners.remove(&handle);
            }
        }
        for solid in self.physics.solids.values_mut() {
            solid.from = solid.to;
        }
        events
    }

    /// Writes where the bodies ended up back to their entities.
    fn read_bodies(&mut self) {
        for (&id, entry) in &mut self.physics.bodies {
            let (Some(body), Some(entity)) = (
                self.physics.world.bodies.get(entry.handle),
                self.entities.get_mut(id),
            ) else {
                continue;
            };
            let pose = body.position();
            entry.previous = entry.current;
            if body.body_type() == RigidBodyType::Fixed || body.is_sleeping() {
                continue;
            }
            entry.current = (pose.translation, pose.rotation);
            entity.transform.position = pose.translation;
            entity.transform.rotation = pose.rotation;
        }
    }

    /// The nearest solid surface along a ray: colliders and bodies, but not
    /// sensors or characters.
    pub fn raycast_colliders(
        &self,
        ray: Ray,
        max_distance: f32,
        ignore: Option<u32>,
    ) -> Option<RayHit> {
        let mut best = None;
        self.cast_at_colliders(ray, max_distance, ignore, |hit| {
            best = Some(hit);
            // Only something nearer matters from now on.
            hit.distance
        });
        best
    }

    /// Every solid surface along a ray, nearest first: the first place it meets
    /// each collider or body, again leaving out sensors and characters.
    pub fn raycast_colliders_all(
        &self,
        ray: Ray,
        max_distance: f32,
        ignore: Option<u32>,
    ) -> Vec<RayHit> {
        let mut hits = Vec::new();
        self.cast_at_colliders(ray, max_distance, ignore, |hit| {
            hits.push(hit);
            max_distance
        });
        hits.sort_by(|a, b| a.distance.total_cmp(&b.distance));
        hits
    }

    /// Casts a ray at each solid thing in turn. `found` is told of every hit and
    /// answers how far away the next one may be.
    fn cast_at_colliders(
        &self,
        ray: Ray,
        max_distance: f32,
        ignore: Option<u32>,
        mut found: impl FnMut(RayHit) -> f32,
    ) {
        if ray.direction == Vec3::ZERO {
            return;
        }
        let query = rapier::Ray::new(ray.origin, ray.direction);
        let mut limit = max_distance;
        let solids = self.physics.solids.iter().map(|(&id, s)| (id, s.collider));
        let bodies = self.physics.bodies.iter().map(|(&id, b)| (id, b.collider));
        for (id, handle) in solids.chain(bodies) {
            let Some(collider) = self.physics.world.colliders.get(handle) else {
                continue;
            };
            if Some(id) == ignore || collider.is_sensor() {
                continue;
            }
            // Taken from the entity, which may have moved since the last step.
            let Some((pose, _)) = self.world_matrix(id).ok().and_then(split) else {
                continue;
            };
            let shape = collider.shape();
            if !crate::raycast::hits_aabb(
                ray.origin,
                ray.direction,
                aabb(shape.compute_aabb(&pose)),
                limit,
            ) {
                continue;
            }
            let hit = rapier::RayCast::cast_ray_and_get_normal(shape, &pose, &query, limit, true);
            if let Some(hit) = hit {
                let mut normal = hit.normal.normalize_or_zero();
                if normal.dot(ray.direction) > 0.0 {
                    normal = -normal;
                }
                limit = found(RayHit {
                    entity: id,
                    distance: hit.time_of_impact,
                    point: ray.origin + ray.direction * hit.time_of_impact,
                    normal,
                });
            }
        }
    }

    pub fn character(&self, id: u32) -> Result<&Character, SceneError> {
        self.physics
            .characters
            .get(&id)
            .map(|m| &m.character)
            .ok_or(SceneError::NoCharacter(id))
    }

    pub fn character_mut(&mut self, id: u32) -> Result<&mut Character, SceneError> {
        self.physics
            .characters
            .get_mut(&id)
            .map(|m| &mut m.character)
            .ok_or(SceneError::NoCharacter(id))
    }
}

fn solid_pose(physics: &Physics, collider: ColliderHandle) -> Pose {
    physics
        .world
        .colliders
        .get(collider)
        .map_or(Pose::IDENTITY, |c| *c.position())
}

fn aabb(a: rapier::Aabb) -> crate::geometry::Aabb {
    crate::geometry::Aabb {
        min: a.mins,
        max: a.maxs,
    }
}

#[cfg(test)]
mod tests;
