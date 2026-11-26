//! Platform game characters, moved by Rapier's kinematic character controller:
//! they walk up gentle slopes, slide off steep ones, stop at walls, step over
//! kerbs, ride moving platforms and push loose objects.

use crate::scene::{Scene, SceneError};
use glam::Vec3;
use rapier3d::control::{CharacterAutostep, CharacterLength, KinematicCharacterController};
use rapier3d::parry::query::ShapeCastOptions;
use rapier3d::prelude::{
    ActiveCollisionTypes, ActiveEvents, ColliderBuilder, ColliderHandle, Pose, QueryFilter,
    QueryPipeline, RigidBodyBuilder, RigidBodyHandle, SharedShape,
};

/// The gap kept between a character and its surroundings.
const OFFSET: f32 = 0.02;
const MAX_FALL_SPEED: f32 = 90.0;

/// A vertical capsule whose lowest point is the entity's position.
#[derive(Clone, Copy, Debug)]
pub struct Character {
    pub radius: f32,
    pub height: f32,
    /// Steepest walkable slope, in radians.
    pub max_slope: f32,
    /// How far down it follows the ground when walking off a rise.
    pub snap_distance: f32,
    /// The tallest obstacle it steps up onto without jumping.
    pub step_height: f32,
    /// Decides how hard it shoves dynamic bodies.
    pub mass: f32,
    /// Set the horizontal part to walk; set `y` to jump.
    pub velocity: Vec3,
    pub gravity_scale: f32,
    pub grounded: bool,
    pub ground_normal: Vec3,
    /// The entity being stood on.
    pub ground: Option<u32>,
}

impl Character {
    pub fn new(radius: f32, height: f32) -> Self {
        Self {
            radius,
            height: height.max(radius * 2.0),
            max_slope: 50f32.to_radians(),
            snap_distance: radius,
            step_height: radius * 0.8,
            mass: 4.0,
            velocity: Vec3::ZERO,
            gravity_scale: 1.0,
            grounded: false,
            ground_normal: Vec3::Y,
            ground: None,
        }
    }

    /// From the feet to the middle of the capsule.
    fn center(&self) -> Vec3 {
        Vec3::Y * (self.height * 0.5 + OFFSET)
    }

    fn shape(&self) -> SharedShape {
        SharedShape::capsule_y((self.height * 0.5 - self.radius).max(0.0), self.radius)
    }
}

/// A character and its presence in the physics world.
pub(crate) struct Mover {
    pub(crate) character: Character,
    /// Lets bodies and sensors feel the character.
    pub(crate) body: RigidBodyHandle,
    pub(crate) collider: ColliderHandle,
    /// Feet positions before and after the last step.
    pub(crate) previous: Vec3,
    pub(crate) current: Vec3,
}

impl Scene {
    pub fn add_character(&mut self, id: u32, character: Character) -> Result<(), SceneError> {
        let entity = self.entity(id)?;
        if entity.parent().is_some() || self.physics.bodies.contains_key(&id) {
            return Err(SceneError::ParentedBody);
        }
        let valid = [character.radius, character.height, character.mass]
            .iter()
            .all(|v| v.is_finite() && *v > 0.0);
        if !valid {
            return Err(SceneError::BadShape(
                "a character needs a positive radius, height and mass",
            ));
        }
        let position = entity.transform.position;
        self.physics.remove_character(id);
        let world = &mut self.physics.world;
        let body = world.insert_body(
            RigidBodyBuilder::kinematic_position_based().translation(position + character.center()),
        );
        let collider = ColliderBuilder::new(character.shape())
            .active_events(ActiveEvents::COLLISION_EVENTS)
            .active_collision_types(
                ActiveCollisionTypes::default() | ActiveCollisionTypes::KINEMATIC_FIXED,
            );
        let collider = world.insert_collider(collider, Some(body));
        self.physics.owners.insert(collider, id);
        self.physics.characters.insert(
            id,
            Mover {
                character,
                body,
                collider,
                previous: position,
                current: position,
            },
        );
        Ok(())
    }

    pub fn remove_character(&mut self, id: u32) {
        self.physics.remove_character(id);
    }

    /// Takes note of characters that the game has teleported.
    pub(crate) fn sync_characters(&mut self) {
        for (&id, mover) in &mut self.physics.characters {
            let Some(entity) = self.entities.get(id) else {
                continue;
            };
            let position = entity.transform.position;
            if position == mover.current || !position.is_finite() {
                continue;
            }
            mover.previous = position;
            mover.current = position;
            mover.character.grounded = false;
            mover.character.ground = None;
            if let Some(body) = self.physics.world.bodies.get_mut(mover.body) {
                let center = position + mover.character.center();
                body.set_translation(center, true);
                body.set_next_kinematic_translation(center);
            }
        }
    }

    /// Moves every character through one step of `h` seconds, which covers the
    /// part of the frame from `from` to `to`, both in `0..=1`.
    pub(crate) fn move_characters(&mut self, h: f32, from: f32, to: f32) {
        let ids: Vec<u32> = self.physics.characters.keys().copied().collect();
        for id in ids {
            self.move_character(id, h, from, to);
        }
    }

    fn move_character(&mut self, id: u32, h: f32, from: f32, to: f32) -> Option<()> {
        let gravity = self.physics.world.gravity;
        let mover = self.physics.characters.get(&id)?;
        let (mut c, body) = (mover.character, mover.body);
        let mut position = mover.current;
        if !c.velocity.is_finite() {
            c.velocity = Vec3::ZERO;
        }

        // Ride whatever is underfoot, following its every turn and rise.
        if let Some(ground) = c.ground.filter(|_| c.grounded) {
            if let Some(carried) = self.physics.carry(ground, position, from, to) {
                position = carried;
            }
        }

        c.velocity += gravity * c.gravity_scale * h;
        let rising = c.velocity.y > 0.01;
        let shape = c.shape();
        let controller = KinematicCharacterController {
            offset: CharacterLength::Absolute(OFFSET),
            max_slope_climb_angle: c.max_slope,
            min_slope_slide_angle: c.max_slope,
            snap_to_ground: (!rising && c.snap_distance > 0.0)
                .then_some(CharacterLength::Absolute(c.snap_distance)),
            autostep: (c.grounded && c.step_height > 0.0).then_some(CharacterAutostep {
                max_height: CharacterLength::Absolute(c.step_height),
                min_width: CharacterLength::Absolute(c.radius * 0.5),
                include_dynamic_bodies: false,
            }),
            ..KinematicCharacterController::default()
        };
        let pose = Pose::from_translation(position + c.center());
        let desired = c.velocity * h;
        let filter = QueryFilter::new()
            .exclude_rigid_body(body)
            .exclude_sensors();

        let world = &mut self.physics.world;
        // Rapier's own handling of moving platforms lets riders slip. Showing
        // the controller no bodies turns it off, in favor of the carry above.
        let queries = QueryPipeline {
            bodies: &self.physics.no_bodies,
            ..world.query_pipeline_with_filter(filter)
        };
        let mut collisions = Vec::new();
        let movement = controller.move_shape(h, &queries, &*shape, &pose, desired, |collision| {
            collisions.push(collision)
        });
        position += movement.translation;

        // Shove whatever loose things were in the way.
        let dispatcher = world.narrow_phase.query_dispatcher();
        let mut queries = world.broad_phase.as_query_pipeline_mut(
            dispatcher,
            &mut world.bodies,
            &mut world.colliders,
            filter,
        );
        controller.solve_character_collision_impulses(
            h,
            &mut queries,
            &*shape,
            c.mass,
            &collisions,
        );

        // Stop moving into whatever was hit.
        for collision in &collisions {
            let normal = collision.hit.normal1;
            if normal.y < -0.3 {
                c.velocity.y = c.velocity.y.min(0.0);
            } else if normal.y < c.max_slope.cos() {
                let flat = Vec3::new(normal.x, 0.0, normal.z).normalize_or_zero();
                c.velocity -= flat * c.velocity.dot(flat).min(0.0);
            }
        }

        c.grounded = false;
        c.ground = None;
        c.ground_normal = Vec3::Y;
        // Landing exactly on a point of a mesh can stop the fall without the
        // controller reporting ground.
        let stopped = desired.y < -1e-6 && movement.translation.y > desired.y * 0.5;
        if (movement.grounded || stopped) && !rising {
            // The controller counts any surface below as ground, however steep,
            // and does not say which it is, so look.
            let queries = world.query_pipeline_with_filter(filter);
            let feet = position + c.center();
            let walkable = c.max_slope.cos() - 1e-3;
            let beneath = queries.cast_shape(
                &Pose::from_translation(feet),
                Vec3::NEG_Y,
                &*shape,
                ShapeCastOptions {
                    max_time_of_impact: c.snap_distance + OFFSET * 4.0,
                    ..ShapeCastOptions::default()
                },
            );
            let mut support = beneath.map(|(collider, hit)| (collider, hit.normal1));
            // On the lip of a ledge the capsule touches an edge, whose normal
            // leans; what is directly below the middle then decides.
            if support.is_none_or(|(_, normal)| normal.y < walkable) {
                let reach = c.height * 0.5 + c.snap_distance + OFFSET * 4.0;
                let ray = rapier3d::prelude::Ray::new(feet, Vec3::NEG_Y);
                if let Some((collider, hit)) = queries.cast_ray_and_get_normal(&ray, reach, true) {
                    support = Some((collider, hit.normal));
                }
            }
            if let Some((collider, normal)) = support.filter(|(_, n)| n.y >= walkable) {
                c.grounded = true;
                c.ground = self.physics.owners.get(&collider).copied();
                c.ground_normal = normal;
            }
        }
        if c.grounded {
            c.velocity.y = 0.0;
        } else if !rising {
            // Speed keeps building while sliding down a slope, but not without
            // limit, and not while wedged where it cannot fall at all.
            let wedged = movement.translation.y > -1e-5;
            let fastest = if wedged { -2.0 } else { -MAX_FALL_SPEED };
            c.velocity.y = c.velocity.y.max(fastest);
        }

        let mover = self.physics.characters.get_mut(&id)?;
        mover.character = c;
        mover.previous = mover.current;
        mover.current = position;
        if let Some(body) = self.physics.world.bodies.get_mut(body) {
            body.set_next_kinematic_translation(position + c.center());
        }
        self.entities.get_mut(id)?.transform.position = position;
        Some(())
    }
}
