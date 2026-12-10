//! Hands: one standard hand that any model's finger bones map onto, posed by how
//! far each joint bends, and able to close round what it holds.
//!
//! The standard hand is a thumb and four fingers of three joints each. A model
//! may have fewer of either. Its bones are found by name below the hand bone,
//! ending in the digit and the joint's number, as `Index1` or
//! `mixamorig:RightHandThumb3`; a bone numbered 4 marks where the finger ends.
//!
//! [`measure_hand`] reads a pose from the 21 points a hand tracker finds.
//!
//! A pose says how bent each joint is, from 0 (as the model rests) to 1, so it
//! means the same on any hand. Like IK, it is applied after animation and
//! undone by [`Scene::restore_hands`] before the next step.

use crate::scene::{Scene, SceneError};
use glam::{Mat4, Quat, Vec3};

pub const DIGITS: [&str; 5] = ["thumb", "index", "middle", "ring", "little"];
const JOINTS: usize = 3;
/// The bend of a joint at 1, in radians: the knuckle, then the middle and the
/// end joint.
const FINGER_BEND: [f32; JOINTS] = [1.5, 1.75, 1.35];
const THUMB_BEND: [f32; JOINTS] = [0.9, 1.0, 1.3];
/// Points tried along each bone when closing a finger on something.
const SAMPLES: usize = 8;
/// How finely a grip is found, as a share of the full bend.
const STEP: f32 = 0.01;

/// How one digit is held.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct DigitPose {
    /// Each joint from the knuckle out, 0 straight to 1 fully bent.
    pub curl: [f32; JOINTS],
    /// Sideways at the knuckle, in radians, away from the middle of the hand.
    pub spread: f32,
}

pub type HandPose = [DigitPose; 5];

/// The points of a tracked hand, in MediaPipe's order: the wrist, then four
/// from the base to the tip of each digit, the thumb first.
pub const LANDMARKS: usize = 21;

/// The pose a tracked hand is in, from its points in any right handed space of
/// even scale. With `neutral`, the pose of the performer's open hand, bends are
/// counted from there.
pub fn measure_hand(
    points: &[Vec3],
    right: bool,
    neutral: Option<&HandPose>,
) -> Result<HandPose, SceneError> {
    let bad = || SceneError::BadShape("a tracked hand needs 21 points that make a hand shape");
    if points.len() != LANDMARKS || !points.iter().all(|p| p.is_finite()) {
        return Err(bad());
    }
    let wrist = points[0];
    let knuckles = (points[5] + points[9] + points[13] + points[17]) / 4.0;
    let forward = (knuckles - wrist).try_normalize().ok_or_else(bad)?;
    let across = points[5] - points[17];
    let across = (across - forward * across.dot(forward))
        .try_normalize()
        .ok_or_else(bad)?;
    let palm = if right {
        across.cross(forward)
    } else {
        forward.cross(across)
    };
    let between = |a: Vec3, b: Vec3| a.angle_between(b);
    let bone = |from: usize, to: usize| (points[to] - points[from]).try_normalize();
    let share = |angle: f32, full: f32| (angle / full).clamp(0.0, 1.0);

    let mut pose = HandPose::default();
    // The thumb closes by swinging in toward the index finger and the palm.
    let (base, first) = (bone(1, 2).ok_or_else(bad)?, bone(0, 5).ok_or_else(bad)?);
    let (second, third) = (bone(2, 3).ok_or_else(bad)?, bone(3, 4).ok_or_else(bad)?);
    let rise = base.dot(palm).clamp(-1.0, 1.0).asin();
    let swung = 0.75 - between(base, first) + (rise - 0.2).max(0.0);
    pose[0].curl = [
        share(swung, THUMB_BEND[0]),
        share(between(base, second), THUMB_BEND[1]),
        share(between(second, third), THUMB_BEND[2]),
    ];
    for (which, digit) in pose.iter_mut().enumerate().skip(1) {
        let start = 1 + which * 4;
        let meta = points[start] - wrist;
        let flat = (meta - palm * meta.dot(palm))
            .try_normalize()
            .ok_or_else(bad)?;
        let proximal = bone(start, start + 1).ok_or_else(bad)?;
        let middle = bone(start + 1, start + 2).ok_or_else(bad)?;
        let end = bone(start + 2, start + 3).ok_or_else(bad)?;
        let knuckle = proximal.dot(palm).atan2(proximal.dot(flat));
        let outward = if which <= 2 { across } else { -across };
        let side = (outward - flat * outward.dot(flat))
            .try_normalize()
            .ok_or_else(bad)?;
        // A bent finger points out of the palm's plane, where sideways cannot
        // be told, so the spread fades with the bend.
        digit.spread =
            proximal.dot(side).atan2(proximal.dot(flat)) * (1.0 - knuckle.max(0.0)).clamp(0.0, 1.0);
        digit.curl = [
            (knuckle / FINGER_BEND[0]).clamp(-0.3, 1.0),
            share(between(proximal, middle), FINGER_BEND[1]),
            share(between(middle, end), FINGER_BEND[2]),
        ];
    }
    if let Some(neutral) = neutral {
        for (digit, rest) in pose.iter_mut().zip(neutral) {
            digit.curl = std::array::from_fn(|i| {
                let from = rest.curl[i].clamp(0.0, 0.9);
                ((digit.curl[i] - from) / (1.0 - from)).clamp(-0.3, 1.0)
            });
            digit.spread -= rest.spread;
        }
    }
    Ok(pose)
}

/// A straight part of what is held, which fingers close round.
#[derive(Clone, Copy, Debug)]
pub struct Handle {
    /// Its two ends, in the held entity's space: `from` goes by the little
    /// finger and `to` by the thumb, so a can is held upright.
    pub from: Vec3,
    pub to: Vec3,
    pub radius: f32,
    /// A side of the object to turn the way the fingers point, such as a
    /// nozzle's.
    pub front: Option<Vec3>,
}

#[derive(Debug)]
struct Joint {
    entity: u32,
    position: Vec3,
    rest: Quat,
    /// About which it bends and spreads, in its own space.
    bend: Vec3,
    side: Vec3,
}

#[derive(Debug)]
struct Digit {
    which: usize,
    joints: Vec<Joint>,
    /// Where the digit ends, in the last joint's space.
    tip: Vec3,
}

#[derive(Debug)]
pub struct Hand {
    /// The hand bone.
    pub root: u32,
    digits: Vec<Digit>,
    /// The middle of the finger knuckles, and the ways the hand faces, in the
    /// hand bone's space.
    knuckles: Vec3,
    forward: Vec3,
    /// From the little finger's side toward the thumb's.
    across: Vec3,
    palm: Vec3,
    /// Half a finger's width, in the hand bone's units.
    pub thickness: f32,
    from: HandPose,
    to: HandPose,
    now: HandPose,
    /// How far from the animation toward the pose, 0 to 1.
    weight: f32,
    weight_from: f32,
    weight_to: f32,
    /// How far through the change, and how long it takes.
    progress: f32,
    duration: f32,
}

/// A rotation a hand replaced.
pub(crate) struct FingerOverride {
    entity: u32,
    original: Quat,
    worn: Quat,
}

/// The digit and joint a bone's name ends in.
fn digit_of(name: &str) -> Option<(usize, usize)> {
    let name = name.to_ascii_lowercase();
    let stem = name.trim_end_matches(|c: char| c.is_ascii_digit());
    let number: usize = name[stem.len()..].parse().ok()?;
    let stem = stem.trim_end_matches(['_', '.', '-', ' ']);
    let digit = DIGITS
        .iter()
        .position(|d| stem.ends_with(d))
        .or_else(|| stem.ends_with("pinky").then_some(4))?;
    (1..=JOINTS + 1)
        .contains(&number)
        .then_some((digit, number))
}

/// The shortest distance from a point to a segment.
fn distance(point: Vec3, a: Vec3, b: Vec3) -> f32 {
    let along = b - a;
    let share = ((point - a).dot(along) / along.length_squared().max(1e-12)).clamp(0.0, 1.0);
    point.distance(a + along * share)
}

impl Digit {
    fn bends(&self) -> [f32; JOINTS] {
        if self.which == 0 {
            THUMB_BEND
        } else {
            FINGER_BEND
        }
    }

    /// The curl of each of this digit's joints under a pose. A digit with fewer
    /// joints bends its last by what the missing ones would have.
    fn curls(&self, pose: &DigitPose) -> impl Iterator<Item = f32> + '_ {
        let curl = pose.curl;
        let count = self.joints.len();
        (0..count).map(move |i| {
            if i + 1 < count {
                curl[i]
            } else {
                let rest = &curl[i..];
                rest.iter().sum::<f32>() / rest.len() as f32
            }
        })
    }

    /// Each joint's rotation in its own space.
    fn rotations(&self, pose: &DigitPose) -> Vec<Quat> {
        let bends = self.bends();
        self.curls(pose)
            .enumerate()
            .map(|(i, curl)| {
                let joint = &self.joints[i];
                let bend = Quat::from_axis_angle(joint.bend, curl * bends[i]);
                let spread = if i == 0 {
                    Quat::from_axis_angle(joint.side, pose.spread)
                } else {
                    Quat::IDENTITY
                };
                (joint.rest * spread * bend).normalize()
            })
            .collect()
    }

    /// Where the knuckle, the joints and the tip are, in the hand bone's space.
    fn points(&self, pose: &DigitPose) -> Vec<Vec3> {
        let mut matrix = Mat4::IDENTITY;
        let mut points = Vec::with_capacity(self.joints.len() + 1);
        for (joint, rotation) in self.joints.iter().zip(self.rotations(pose)) {
            matrix *= Mat4::from_rotation_translation(rotation, joint.position);
            points.push(matrix.w_axis.truncate());
        }
        points.push(matrix.transform_point3(self.tip));
        points
    }
}

impl Hand {
    /// The names of the digits the model has.
    pub fn digits(&self) -> impl Iterator<Item = &'static str> + '_ {
        self.digits.iter().map(|d| DIGITS[d.which])
    }

    /// The pose as it is now.
    pub fn pose(&self) -> &HandPose {
        &self.now
    }

    /// The pose it is going to.
    pub fn target(&self) -> &HandPose {
        &self.to
    }

    pub fn weight(&self) -> f32 {
        self.weight
    }

    fn head(&mut self, to: HandPose, weight: f32, duration: f32) {
        // A hand the animation had starts from the model's rest.
        self.from = if self.weight > 0.0 {
            self.now
        } else {
            HandPose::default()
        };
        self.weight_from = self.weight;
        self.to = to;
        self.weight_to = weight;
        self.progress = 0.0;
        self.duration = duration;
        self.advance(0.0);
    }

    fn advance(&mut self, dt: f32) {
        self.progress = if self.duration > 0.0 {
            (self.progress + dt / self.duration).min(1.0)
        } else {
            1.0
        };
        let share = self.progress * self.progress * (3.0 - 2.0 * self.progress);
        let mix = |a: f32, b: f32| a + (b - a) * share;
        for (i, digit) in self.now.iter_mut().enumerate() {
            let (a, b) = (self.from[i], self.to[i]);
            digit.curl = std::array::from_fn(|j| mix(a.curl[j], b.curl[j]));
            digit.spread = mix(a.spread, b.spread);
        }
        self.weight = mix(self.weight_from, self.weight_to);
    }

    /// The pose in which every digit has closed until it meets the handle, whose
    /// ends are in the hand bone's space.
    fn closed_on(&self, from: Vec3, to: Vec3, radius: f32) -> HandPose {
        let mut pose = self.to;
        let reach = radius + self.thickness;
        for digit in &self.digits {
            let mut mine = DigitPose {
                spread: pose[digit.which].spread,
                ..DigitPose::default()
            };
            // How far each point is from touching: below 0, it is inside.
            let gaps = |pose: &DigitPose, first: usize| -> Vec<f32> {
                let points = digit.points(pose);
                points[first..]
                    .windows(2)
                    .flat_map(|w| {
                        (1..=SAMPLES).map(|s| {
                            let p = w[0].lerp(w[1], s as f32 / SAMPLES as f32);
                            distance(p, from, to) - reach
                        })
                    })
                    .collect()
            };
            for joint in 0..digit.joints.len() {
                let before = gaps(&mine, joint);
                let mut curl = 0.0;
                while curl < 1.0 {
                    let next = (curl + STEP).min(1.0);
                    let mut tried = mine;
                    set_curl(&mut tried, joint, digit.joints.len(), next);
                    // Stop on meeting it, or on going further into it.
                    let blocked = gaps(&tried, joint)
                        .iter()
                        .zip(&before)
                        .any(|(&gap, &was)| gap < 0.0 && gap < was.min(0.0) - 1e-5);
                    if blocked {
                        break;
                    }
                    curl = next;
                    mine = tried;
                }
            }
            pose[digit.which] = mine;
        }
        pose
    }
}

/// Bends one joint, with the ones a shorter digit lacks following its last.
fn set_curl(pose: &mut DigitPose, joint: usize, count: usize, curl: f32) {
    if joint + 1 < count {
        pose.curl[joint] = curl;
    } else {
        pose.curl[joint..].fill(curl);
    }
}

impl Scene {
    /// Sets up the hand whose bone is `root`, from the finger bones below it.
    /// `right` says which hand it is, or the bone's name does. `thickness` is
    /// half a finger's width, by default a share of the finger bones' length.
    pub fn add_hand(
        &mut self,
        root: u32,
        right: Option<bool>,
        thickness: Option<f32>,
    ) -> Result<u32, SceneError> {
        let name = self.entity(root)?.name.to_ascii_lowercase();
        let right = match right {
            Some(right) => right,
            None if name.contains("right") => true,
            None if name.contains("left") => false,
            None => {
                return Err(SceneError::BadShape(
                    "say whether this is a left or a right hand",
                ))
            }
        };
        // Joint entities by digit and number, with their place in the hand.
        let mut found: [[Option<(u32, Mat4)>; JOINTS + 1]; 5] = Default::default();
        let mut pending: Vec<(u32, Mat4)> = vec![(root, Mat4::IDENTITY)];
        while let Some((id, matrix)) = pending.pop() {
            for &child in self.entity(id)?.children() {
                let entity = self.entity(child)?;
                let placed = matrix * entity.transform.matrix();
                if let Some((digit, number)) = digit_of(&entity.name) {
                    found[digit][number - 1].get_or_insert((child, placed));
                }
                pending.push((child, placed));
            }
        }
        let position = |m: Mat4| m.w_axis.truncate();
        let bases: Vec<Vec3> = found[1..]
            .iter()
            .filter_map(|d| d[0].map(|(_, m)| position(m)))
            .collect();
        if bases.len() < 2 {
            return Err(SceneError::BadShape(
                "a hand needs bones for at least two fingers, such as Index1 and Middle1",
            ));
        }
        let knuckles = bases.iter().sum::<Vec3>() / bases.len() as f32;
        let flat = || SceneError::BadShape("the finger bones do not make a hand shape");
        let forward = knuckles.try_normalize().ok_or_else(flat)?;
        // The index is first and the little finger last.
        let across = bases[0] - bases[bases.len() - 1];
        let across = (across - forward * across.dot(forward))
            .try_normalize()
            .ok_or_else(flat)?;
        let palm = if right {
            across.cross(forward)
        } else {
            forward.cross(across)
        };

        let mut digits = Vec::new();
        let mut length = 0.0;
        let mut bones = 0;
        for (which, slots) in found.iter().enumerate() {
            let chain: Vec<(u32, Mat4)> = slots[..JOINTS].iter().map_while(|slot| *slot).collect();
            if chain.is_empty() {
                continue;
            }
            for (i, &(id, _)) in chain.iter().enumerate().skip(1) {
                if self.entity(id)?.parent() != Some(chain[i - 1].0) {
                    return Err(SceneError::BadShape(
                        "each finger bone must be the child of the one before it",
                    ));
                }
            }
            let last = chain.len() - 1;
            // Where the last bone ends: a marker, or as far again as the one
            // before it reached, along the same line.
            let end = match slots.get(chain.len()).copied().flatten() {
                Some((_, m)) => position(m),
                None => {
                    let here = position(chain[last].1);
                    let back = if last > 0 {
                        position(chain[last - 1].1)
                    } else {
                        Vec3::ZERO
                    };
                    here + (here - back) * if last > 0 { 0.8 } else { 0.6 }
                }
            };
            let mut joints = Vec::new();
            for (i, &(id, matrix)) in chain.iter().enumerate() {
                let here = position(matrix);
                let next = chain.get(i + 1).map_or(end, |&(_, m)| position(m));
                let along = (next - here).try_normalize().ok_or_else(flat)?;
                // Fingers bend into the palm; the thumb, across to meet them.
                let toward = if which == 0 {
                    knuckles + palm * knuckles.length() * 0.6 - position(chain[0].1)
                } else {
                    palm
                };
                let bend = along.cross(toward).try_normalize().ok_or_else(flat)?;
                // Spreading swings away from the middle of the hand.
                let outward = if which <= 2 { across } else { -across };
                let side = along.cross(outward).try_normalize().ok_or_else(flat)?;
                let (_, turned, _) = matrix.to_scale_rotation_translation();
                let entity = self.entity(id)?;
                joints.push(Joint {
                    entity: id,
                    position: entity.transform.position,
                    rest: entity.transform.rotation,
                    bend: (turned.inverse() * bend).normalize(),
                    side: (turned.inverse() * side).normalize(),
                });
                length += here.distance(next);
                bones += 1;
            }
            let tip = chain[last].1.inverse().transform_point3(end);
            digits.push(Digit { which, joints, tip });
        }
        let thickness = match thickness {
            Some(t) if t.is_finite() && t >= 0.0 => t,
            Some(_) => return Err(SceneError::BadShape("a thickness must be 0 or more")),
            None => 0.3 * length / bones as f32,
        };
        Ok(self.hands.insert(Hand {
            root,
            digits,
            knuckles,
            forward,
            across,
            palm,
            thickness,
            from: HandPose::default(),
            to: HandPose::default(),
            now: HandPose::default(),
            weight: 0.0,
            weight_from: 0.0,
            weight_to: 0.0,
            progress: 1.0,
            duration: 0.0,
        }))
    }

    pub fn hand(&self, id: u32) -> Result<&Hand, SceneError> {
        self.hands.get(id).ok_or(SceneError::NoSuchHand(id))
    }

    fn hand_mut(&mut self, id: u32) -> Result<&mut Hand, SceneError> {
        self.hands.get_mut(id).ok_or(SceneError::NoSuchHand(id))
    }

    pub fn remove_hand(&mut self, id: u32) -> Result<(), SceneError> {
        self.hands
            .remove(id)
            .map(drop)
            .ok_or(SceneError::NoSuchHand(id))
    }

    /// Moves the digits given to new poses over `duration` seconds, leaving the
    /// others as they are.
    pub fn pose_hand(
        &mut self,
        id: u32,
        digits: &[(usize, DigitPose)],
        duration: f32,
    ) -> Result<(), SceneError> {
        let fine = digits.iter().all(|(which, d)| {
            *which < DIGITS.len() && d.spread.is_finite() && d.curl.iter().all(|c| c.is_finite())
        });
        if !fine || !duration.is_finite() {
            return Err(SceneError::BadShape("a hand pose must be finite numbers"));
        }
        let hand = self.hand_mut(id)?;
        let mut to = hand.to;
        for &(which, mut digit) in digits {
            digit.curl = digit.curl.map(|c| c.clamp(-0.5, 1.2));
            to[which] = digit;
        }
        hand.head(to, 1.0, duration);
        Ok(())
    }

    /// Lets the animation have the hand again, over `duration` seconds.
    pub fn relax_hand(&mut self, id: u32, duration: f32) -> Result<(), SceneError> {
        let duration = if duration.is_finite() { duration } else { 0.0 };
        let hand = self.hand_mut(id)?;
        let to = hand.to;
        hand.head(to, 0.0, duration);
        Ok(())
    }

    /// Closes the hand round a handle of `object`. With `place`, the object is
    /// first made a child of the hand bone, with its handle lying in the palm.
    pub fn grip_hand(
        &mut self,
        id: u32,
        object: u32,
        handle: Handle,
        place: bool,
        duration: f32,
    ) -> Result<(), SceneError> {
        let finite = handle.from.is_finite()
            && handle.to.is_finite()
            && handle.radius.is_finite()
            && handle.front.is_none_or(Vec3::is_finite)
            && duration.is_finite();
        let axis = handle.to - handle.from;
        if !finite || handle.radius < 0.0 || axis.length_squared() < 1e-12 {
            return Err(SceneError::BadShape(
                "a handle needs two different ends and a radius of 0 or more",
            ));
        }
        let (root, knuckles, forward, across, palm, thickness) = {
            let hand = self.hand(id)?;
            (
                hand.root,
                hand.knuckles,
                hand.forward,
                hand.across,
                hand.palm,
                hand.thickness,
            )
        };
        self.entity(object)?;
        let world = self.world_matrix(root)?;
        if world.determinant().abs() < 1e-12 {
            return Err(SceneError::BadShape("the hand has no size"));
        }
        let (hand_scale, ..) = world.to_scale_rotation_translation();
        let (object_scale, ..) = self.world_matrix(object)?.to_scale_rotation_translation();
        // How big the object's units are in the hand's.
        let ratio = object_scale.x / hand_scale.x;
        let radius = handle.radius * ratio;
        if place {
            if object == root || self.is_within(root, object) {
                return Err(SceneError::ParentCycle);
            }
            self.set_parent(object, Some(root))?;
            let mut turn = Quat::from_rotation_arc(axis.normalize(), across);
            if let Some(front) = handle.front {
                // Turned about the handle until the front faces the fingers' way.
                let flat = |v: Vec3| (v - across * v.dot(across)).try_normalize();
                if let (Some(has), Some(wants)) = (flat(turn * front), flat(forward)) {
                    turn = Quat::from_rotation_arc(has, wants) * turn;
                }
            }
            // Against the palm, just short of the knuckles.
            let middle = knuckles * 0.85 + palm * (radius + thickness);
            let scale = object_scale / hand_scale;
            let held = (handle.from + handle.to) * 0.5;
            let target = self.entity_mut(object)?;
            target.transform.scale = scale;
            target.transform.rotation = turn;
            target.transform.position = middle - turn * (scale * held);
        }
        let into = world.inverse() * self.world_matrix(object)?;
        let from = into.transform_point3(handle.from);
        let to = into.transform_point3(handle.to);
        let hand = self.hand_mut(id)?;
        let pose = hand.closed_on(from, to, radius);
        hand.head(pose, 1.0, duration);
        Ok(())
    }

    /// Puts back the rotations hands replaced, except any the game has changed
    /// since.
    pub fn restore_hands(&mut self) {
        for o in std::mem::take(&mut self.finger_overrides) {
            if let Some(entity) = self.entities.get_mut(o.entity) {
                if entity.transform.rotation == o.worn {
                    entity.transform.rotation = o.original;
                }
            }
        }
    }

    /// Advances every hand and wears its pose, after animation.
    pub fn animate_hands(&mut self, dt: f32) {
        let dt = if dt.is_finite() { dt.max(0.0) } else { 0.0 };
        for id in self.hands.handles() {
            let Some(hand) = self.hands.get_mut(id) else {
                continue;
            };
            hand.advance(dt);
            let weight = hand.weight;
            if weight <= 0.0 {
                continue;
            }
            for digit in &hand.digits {
                let rotations = digit.rotations(&hand.now[digit.which]);
                for (joint, rotation) in digit.joints.iter().zip(rotations) {
                    let Some(entity) = self.entities.get_mut(joint.entity) else {
                        continue;
                    };
                    let original = entity.transform.rotation;
                    let worn = original.slerp(rotation, weight);
                    entity.transform.rotation = worn;
                    self.finger_overrides.push(FingerOverride {
                        entity: joint.entity,
                        original,
                        worn,
                    });
                }
            }
        }
    }
}

#[cfg(test)]
mod tests;
