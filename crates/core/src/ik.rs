//! Inverse kinematics, applied on top of animation.
//!
//! Each frame [`Scene::restore_ik`] undoes the previous solve, the scene is
//! animated and simulated, then [`Scene::solve_ik`] adjusts the bones again, so
//! that corrections never accumulate.

use crate::scene::{Scene, SceneError};
use glam::{Mat4, Quat, Vec3};

#[derive(Clone, Copy, Debug)]
pub enum Target {
    /// A world space position.
    Point(Vec3),
    /// Follows an entity.
    Entity(u32),
}

#[derive(Clone, Copy, Debug)]
pub enum Kind {
    /// Bends the two bones above `bone` (an arm or a leg) so that `bone` (the
    /// hand or foot) reaches the target.
    Limb {
        /// A world space point the elbow or knee bends toward. Without one, the
        /// animated pose decides.
        pole: Option<Vec3>,
    },
    /// Turns `bone` so that a direction fixed to it points at the target.
    Aim {
        /// In the bone's own space.
        axis: Vec3,
        /// The most it may turn away from the animated pose, in radians.
        max_angle: f32,
    },
}

#[derive(Clone, Copy, Debug)]
pub struct Constraint {
    /// The constraint is removed along with this entity.
    pub bone: u32,
    pub kind: Kind,
    pub target: Target,
    /// 0 has no effect, 1 applies the full correction.
    pub weight: f32,
}

/// A rotation that IK replaced.
pub(crate) struct Override {
    entity: u32,
    original: Quat,
    solved: Quat,
}

impl Scene {
    pub fn add_limb_ik(&mut self, bone: u32) -> Result<u32, SceneError> {
        let parent = self.entity(bone)?.parent();
        parent
            .and_then(|p| self.entities.get(p)?.parent())
            .ok_or(SceneError::ShortChain(bone))?;
        let target = Target::Point(self.world_matrix(bone)?.w_axis.truncate());
        Ok(self.constraints.insert(Constraint {
            bone,
            kind: Kind::Limb { pole: None },
            target,
            weight: 1.0,
        }))
    }

    /// `forward` is the world space direction the bone currently faces.
    /// Aim IK with the usual meaning of its options. `forward` is the way the
    /// bone faces now, in the space of `reference` (`Some(None)` is the world).
    /// By default that space is the model the bone belongs to, or the bone
    /// itself, and the direction is a glTF model's front (+Z), or an ordinary
    /// entity's (-Z).
    pub fn add_aim_ik_facing(
        &mut self,
        bone: u32,
        reference: Option<Option<u32>>,
        forward: Option<Vec3>,
    ) -> Result<u32, SceneError> {
        let model = self.model_root_of(bone);
        let space = reference.unwrap_or_else(|| Some(model.unwrap_or(bone)));
        let front = if model.is_some() {
            Vec3::Z
        } else {
            Vec3::NEG_Z
        };
        let mut direction = forward.unwrap_or(front);
        if let Some(space) = space {
            direction = self.world_matrix(space)?.transform_vector3(direction);
        }
        let direction = direction
            .try_normalize()
            .ok_or(SceneError::BadShape("the forward direction cannot be zero"))?;
        self.add_aim_ik(bone, direction)
    }

    pub fn add_aim_ik(&mut self, bone: u32, forward: Vec3) -> Result<u32, SceneError> {
        let world = self.world_matrix(bone)?;
        let axis = if world.determinant().abs() > 1e-12 {
            world
                .inverse()
                .transform_vector3(forward)
                .try_normalize()
                .unwrap_or(Vec3::Z)
        } else {
            Vec3::Z
        };
        let target = Target::Point(world.w_axis.truncate() + forward);
        Ok(self.constraints.insert(Constraint {
            bone,
            kind: Kind::Aim {
                axis,
                max_angle: std::f32::consts::FRAC_PI_2,
            },
            target,
            weight: 1.0,
        }))
    }

    pub fn constraint_mut(&mut self, id: u32) -> Result<&mut Constraint, SceneError> {
        self.constraints
            .get_mut(id)
            .ok_or(SceneError::NoSuchConstraint(id))
    }

    /// Puts back the rotations the last solve replaced, except any the game has
    /// changed since.
    pub fn restore_ik(&mut self) {
        for o in std::mem::take(&mut self.ik_overrides) {
            if let Some(entity) = self.entities.get_mut(o.entity) {
                if entity.transform.rotation == o.solved {
                    entity.transform.rotation = o.original;
                }
            }
        }
    }

    pub fn solve_ik(&mut self) {
        for id in self.constraints.handles() {
            let Some(&constraint) = self.constraints.get(id) else {
                continue;
            };
            let target = match constraint.target {
                Target::Point(p) => p,
                Target::Entity(e) => match self.world_matrix(e) {
                    Ok(m) => m.w_axis.truncate(),
                    Err(_) => continue,
                },
            };
            let weight = constraint.weight.clamp(0.0, 1.0);
            if weight <= 0.0 || !target.is_finite() {
                continue;
            }
            match constraint.kind {
                Kind::Limb { pole } => self.solve_limb(constraint.bone, target, pole, weight),
                Kind::Aim { axis, max_angle } => {
                    self.solve_aim(constraint.bone, target, axis, max_angle, weight)
                }
            };
        }
    }

    /// The transform from world space into the space of an entity's parent.
    fn parent_inverse(&self, id: u32) -> Option<Mat4> {
        let world = match self.entities.get(id)?.parent() {
            Some(parent) => self.world_matrix(parent).ok()?,
            None => Mat4::IDENTITY,
        };
        (world.determinant().abs() > 1e-12).then(|| world.inverse())
    }

    fn override_rotation(&mut self, id: u32, solved: Quat) {
        if !solved.is_finite() {
            return;
        }
        let Some(entity) = self.entities.get_mut(id) else {
            return;
        };
        let original = entity.transform.rotation;
        let solved = solved.normalize();
        entity.transform.rotation = solved;
        match self.ik_overrides.iter_mut().find(|o| o.entity == id) {
            Some(o) => o.solved = solved,
            None => self.ik_overrides.push(Override {
                entity: id,
                original,
                solved,
            }),
        }
    }

    /// Analytic two bone solve, done in the space of the upper bone's parent.
    fn solve_limb(
        &mut self,
        end: u32,
        target: Vec3,
        pole: Option<Vec3>,
        weight: f32,
    ) -> Option<()> {
        let end_entity = self.entities.get(end)?;
        let mid_id = end_entity.parent()?;
        let mid = self.entities.get(mid_id)?;
        let upper_id = mid.parent()?;
        let upper = self.entities.get(upper_id)?;
        let to_parent = self.parent_inverse(upper_id)?;

        let upper_matrix = upper.transform.matrix();
        let mid_matrix = upper_matrix * mid.transform.matrix();
        let (upper_rotation, mid_rotation) = (upper.transform.rotation, mid.transform.rotation);
        // Shoulder, elbow and hand.
        let a = upper.transform.position;
        let b = mid_matrix.w_axis.truncate();
        let c = mid_matrix.transform_point3(end_entity.transform.position);
        let goal = to_parent.transform_point3(target);

        let (near, far) = (a.distance(b), b.distance(c));
        if near < 1e-6 || far < 1e-6 {
            return None;
        }
        // Stay just short of fully straight or folded, which are singular.
        let margin = (near + far) * 1e-4;
        let reach = a
            .distance(goal)
            .clamp((near - far).abs() + margin, near + far - margin);
        let direction = (goal - a)
            .try_normalize()
            .or_else(|| (c - a).try_normalize())?;

        // The side of the target line that the elbow stays on.
        let side_of = |point: Vec3| {
            let offset = point - a;
            let side = offset - direction * offset.dot(direction);
            (side.length() > near * 1e-3).then(|| side.normalize())
        };
        let side = pole
            .and_then(|p| side_of(to_parent.transform_point3(p)))
            .or_else(|| side_of(b))
            .unwrap_or_else(|| direction.any_orthonormal_vector());

        let cos =
            ((near * near + reach * reach - far * far) / (2.0 * near * reach)).clamp(-1.0, 1.0);
        let new_b = a + (direction * cos + side * (1.0 - cos * cos).sqrt()) * near;
        let new_c = a + direction * reach;

        let swing = Quat::from_rotation_arc((b - a).normalize(), (new_b - a).try_normalize()?);
        let swung_c = a + swing * (c - a);
        // Where the elbow lands, allowing for rounding in the swing.
        let elbow = a + swing * (b - a);
        let bend = Quat::from_rotation_arc(
            (swung_c - elbow).try_normalize()?,
            (new_c - elbow).try_normalize()?,
        );

        let new_upper = (swing * upper_rotation).normalize();
        let new_mid = new_upper.inverse() * bend * new_upper * mid_rotation;
        self.override_rotation(upper_id, upper_rotation.slerp(new_upper, weight));
        self.override_rotation(mid_id, mid_rotation.slerp(new_mid.normalize(), weight));
        Some(())
    }

    fn solve_aim(
        &mut self,
        bone: u32,
        target: Vec3,
        axis: Vec3,
        max_angle: f32,
        weight: f32,
    ) -> Option<()> {
        let transform = self.entities.get(bone)?.transform;
        let goal = self.parent_inverse(bone)?.transform_point3(target);
        let wanted = (goal - transform.position).try_normalize()?;
        let current = (transform.rotation * axis).try_normalize()?;
        let (turn_axis, angle) = Quat::from_rotation_arc(current, wanted).to_axis_angle();
        let angle = angle.min(max_angle.max(0.0)) * weight;
        let turn = Quat::from_axis_angle(turn_axis, angle);
        self.override_rotation(bone, turn * transform.rotation);
        Some(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An arm hanging from a rotated, scaled parent, with a slightly bent elbow.
    fn arm() -> (Scene, [u32; 4]) {
        let mut scene = Scene::new();
        let ids = [scene.spawn(), scene.spawn(), scene.spawn(), scene.spawn()];
        for pair in ids.windows(2) {
            scene.set_parent(pair[1], Some(pair[0])).unwrap();
        }
        let [body, upper, lower, hand] = ids;
        let t = &mut scene.entity_mut(body).unwrap().transform;
        t.position = Vec3::new(1.0, 2.0, 3.0);
        t.rotation = Quat::from_rotation_y(0.7);
        t.scale = Vec3::splat(2.0);
        scene.set_position(upper, Vec3::new(0.2, 1.0, 0.0)).unwrap();
        scene
            .set_position(lower, Vec3::new(0.0, -0.5, 0.05))
            .unwrap();
        scene
            .set_position(hand, Vec3::new(0.0, -0.4, -0.05))
            .unwrap();
        (scene, ids)
    }

    fn position(scene: &Scene, id: u32) -> Vec3 {
        scene.world_matrix(id).unwrap().w_axis.truncate()
    }

    fn rotations(scene: &Scene, ids: &[u32]) -> Vec<Quat> {
        ids.iter()
            .map(|&i| scene.entity(i).unwrap().transform.rotation)
            .collect()
    }

    #[test]
    fn limbs_reach_their_targets_keeping_bone_lengths() {
        let (mut scene, [_, upper, lower, hand]) = arm();
        let shoulder = position(&scene, upper);
        let lengths = |s: &Scene| {
            (
                position(s, upper).distance(position(s, lower)),
                position(s, lower).distance(position(s, hand)),
            )
        };
        let before = lengths(&scene);
        let ik = scene.add_limb_ik(hand).unwrap();
        for offset in [
            Vec3::new(1.0, -0.5, 0.5),
            Vec3::new(-0.3, 1.2, 0.2),
            Vec3::new(0.0, 0.0, 1.5),
            Vec3::new(0.0, -0.5, 0.0),
        ] {
            scene.constraint_mut(ik).unwrap().target = Target::Point(shoulder + offset);
            scene.restore_ik();
            scene.solve_ik();
            let reached = position(&scene, hand);
            assert!(
                reached.distance(shoulder + offset) < 0.01,
                "{offset}: {reached}"
            );
            let after = lengths(&scene);
            assert!((after.0 - before.0).abs() < 1e-4 && (after.1 - before.1).abs() < 1e-4);
        }
    }

    #[test]
    fn unreachable_targets_straighten_the_limb_toward_them() {
        let (mut scene, [_, upper, _, hand]) = arm();
        let shoulder = position(&scene, upper);
        let length = {
            let lower = scene.entity(hand).unwrap().parent().unwrap();
            shoulder.distance(position(&scene, lower))
                + position(&scene, lower).distance(position(&scene, hand))
        };
        let ik = scene.add_limb_ik(hand).unwrap();
        scene.constraint_mut(ik).unwrap().target = Target::Point(shoulder + Vec3::X * 100.0);
        scene.solve_ik();
        let reached = position(&scene, hand);
        assert!(
            reached.distance(shoulder + Vec3::X * length) < 0.01,
            "{reached}"
        );
    }

    #[test]
    fn the_pole_chooses_where_the_elbow_goes() {
        let (mut scene, [_, upper, lower, hand]) = arm();
        let shoulder = position(&scene, upper);
        let ik = scene.add_limb_ik(hand).unwrap();
        for pole in [Vec3::Z, Vec3::NEG_Z] {
            let c = scene.constraint_mut(ik).unwrap();
            c.target = Target::Point(shoulder + Vec3::new(0.0, -1.2, 0.0));
            c.kind = Kind::Limb {
                pole: Some(shoulder + pole * 3.0),
            };
            scene.restore_ik();
            scene.solve_ik();
            let elbow = position(&scene, lower) - shoulder;
            assert!(elbow.dot(pole) > 0.3, "{pole}: {elbow}");
        }
    }

    #[test]
    fn corrections_do_not_accumulate_and_are_undone() {
        let (mut scene, [_, upper, lower, hand]) = arm();
        let original = rotations(&scene, &[upper, lower]);
        let ik = scene.add_limb_ik(hand).unwrap();
        let c = scene.constraint_mut(ik).unwrap();
        c.target = Target::Point(Vec3::new(3.0, 3.0, 3.0));
        c.weight = 0.5;
        scene.solve_ik();
        let first = rotations(&scene, &[upper, lower]);
        assert_ne!(first, original);
        for _ in 0..5 {
            scene.restore_ik();
            scene.solve_ik();
        }
        for (a, b) in first.iter().zip(rotations(&scene, &[upper, lower])) {
            assert!(a.angle_between(b) < 1e-3);
        }
        scene.constraints.remove(ik);
        scene.restore_ik();
        assert_eq!(rotations(&scene, &[upper, lower]), original);
    }

    #[test]
    fn aiming_turns_toward_the_target_within_its_limit() {
        let mut scene = Scene::new();
        let head = scene.spawn();
        scene.entity_mut(head).unwrap().transform.rotation = Quat::from_rotation_x(0.3);
        let ik = scene.add_aim_ik(head, Vec3::Z).unwrap();
        let facing = |s: &Scene| {
            // The axis that faced +Z when the constraint was made.
            s.world_matrix(head)
                .unwrap()
                .transform_vector3(Quat::from_rotation_x(-0.3) * Vec3::Z)
        };
        scene.constraint_mut(ik).unwrap().target = Target::Point(Vec3::new(5.0, 0.0, 5.0));
        scene.solve_ik();
        assert!(facing(&scene).angle_between(Vec3::new(1.0, 0.0, 1.0)) < 1e-3);

        let c = scene.constraint_mut(ik).unwrap();
        c.kind = Kind::Aim {
            axis: match c.kind {
                Kind::Aim { axis, .. } => axis,
                Kind::Limb { .. } => unreachable!(),
            },
            max_angle: 0.25,
        };
        scene.restore_ik();
        scene.solve_ik();
        assert!((facing(&scene).angle_between(Vec3::Z) - 0.25).abs() < 1e-3);
    }

    #[test]
    fn constraints_need_a_chain_and_die_with_their_bone() {
        let (mut scene, [body, upper, _, hand]) = arm();
        assert_eq!(scene.add_limb_ik(upper), Err(SceneError::ShortChain(upper)));
        let ik = scene.add_limb_ik(hand).unwrap();
        scene.despawn(body).unwrap();
        assert!(scene.constraint_mut(ik).is_err());
        scene.restore_ik();
        scene.solve_ik();
    }
}
