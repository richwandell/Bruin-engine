//! Keyframe animation of entity transforms, with cross-fading between clips.

use crate::scene::{Scene, SceneError, Transform};
use glam::{Quat, Vec3, Vec4};
use std::collections::BTreeSet;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Property {
    Translation,
    Rotation,
    Scale,
}

impl Property {
    pub fn width(self) -> usize {
        match self {
            Property::Rotation => 4,
            Property::Translation | Property::Scale => 3,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Interpolation {
    Step,
    Linear,
    /// Each key stores an in-tangent, a value and an out-tangent.
    CubicSpline,
}

/// The keyframes of one property of one node.
#[derive(Clone, Debug)]
pub struct Channel {
    /// Which of the animator's targets this drives.
    pub node: usize,
    pub property: Property,
    interpolation: Interpolation,
    times: Vec<f32>,
    values: Vec<f32>,
}

impl Channel {
    /// `None` unless there is at least one key, times are finite and increasing,
    /// and there are the right number of finite values.
    pub fn new(
        node: usize,
        property: Property,
        interpolation: Interpolation,
        times: Vec<f32>,
        values: Vec<f32>,
    ) -> Option<Self> {
        let per_key = match interpolation {
            Interpolation::CubicSpline => 3,
            _ => 1,
        };
        let valid = !times.is_empty()
            && times.iter().all(|t| t.is_finite() && *t >= 0.0)
            && times.windows(2).all(|w| w[0] <= w[1])
            && values.len() == times.len() * property.width() * per_key
            && values.iter().all(|v| v.is_finite());
        valid.then_some(Self {
            node,
            property,
            interpolation,
            times,
            values,
        })
    }

    /// The value at `time`, held constant before the first and after the last
    /// key. Rotations are unit quaternions; `w` is zero for vectors.
    pub fn sample(&self, time: f32) -> Vec4 {
        let width = self.property.width();
        let cubic = self.interpolation == Interpolation::CubicSpline;
        // `part`: 0 in-tangent, 1 value, 2 out-tangent.
        let element = |key: usize, part: usize| {
            let index = if cubic { key * 3 + part } else { key };
            let mut out = [0.0; 4];
            out[..width].copy_from_slice(&self.values[index * width..][..width]);
            Vec4::from_array(out)
        };
        let finish = |v: Vec4| match self.property {
            Property::Rotation => v.try_normalize().unwrap_or(Vec4::W),
            _ => v,
        };

        let next = self.times.partition_point(|&t| t <= time);
        if next == 0 {
            return finish(element(0, 1));
        }
        if next == self.times.len() {
            return finish(element(next - 1, 1));
        }
        let key = next - 1;
        let span = self.times[next] - self.times[key];
        let t = (time - self.times[key]) / span;
        let (from, to) = (element(key, 1), element(next, 1));
        match self.interpolation {
            Interpolation::Step => finish(from),
            Interpolation::Linear if self.property == Property::Rotation => {
                let q = |v: Vec4| Quat::from_vec4(finish(v));
                Vec4::from(q(from).slerp(q(to), t))
            }
            Interpolation::Linear => from.lerp(to, t),
            Interpolation::CubicSpline => {
                let (t2, t3) = (t * t, t * t * t);
                finish(
                    from * (2.0 * t3 - 3.0 * t2 + 1.0)
                        + element(key, 2) * (span * (t3 - 2.0 * t2 + t))
                        + to * (-2.0 * t3 + 3.0 * t2)
                        + element(next, 0) * (span * (t3 - t2)),
                )
            }
        }
    }
}

#[derive(Clone, Debug)]
pub struct Clip {
    pub name: String,
    /// Seconds: the time of the last key.
    pub duration: f32,
    pub channels: Vec<Channel>,
}

impl Clip {
    pub fn new(name: String, channels: Vec<Channel>) -> Self {
        let duration = channels
            .iter()
            .filter_map(|c| c.times.last().copied())
            .fold(0.0, f32::max);
        Self {
            name,
            duration,
            channels,
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct PlayOptions {
    pub looping: bool,
    /// Negative plays backwards.
    pub speed: f32,
    /// Seconds to cross-fade from whatever is playing.
    pub fade: f32,
    /// Start over even if this clip is already playing.
    pub restart: bool,
}

impl Default for PlayOptions {
    fn default() -> Self {
        Self {
            looping: true,
            speed: 1.0,
            fade: 0.2,
            restart: false,
        }
    }
}

struct Layer {
    /// Index into the animator's clips.
    clip: usize,
    time: f32,
    speed: f32,
    looping: bool,
    finished: bool,
    weight: f32,
    /// 1 for the current clip, 0 for one fading out.
    goal: f32,
    /// Weight change per second.
    rate: f32,
}

struct Target {
    entity: u32,
    /// The pose restored when nothing animates a property.
    rest: Transform,
}

/// Plays clips on one instance of a node hierarchy.
pub struct Animator {
    /// The animator is removed along with this entity.
    pub root: u32,
    targets: Vec<Target>,
    clips: Vec<u32>,
    layers: Vec<Layer>,
    /// Properties written by the last update.
    written: BTreeSet<(usize, Property)>,
    pub paused: bool,
}

fn rest_value(rest: &Transform, property: Property) -> Vec4 {
    match property {
        Property::Translation => rest.position.extend(0.0),
        Property::Rotation => Vec4::from(rest.rotation),
        Property::Scale => rest.scale.extend(0.0),
    }
}

fn write(transform: &mut Transform, property: Property, value: Vec4) {
    match property {
        Property::Translation => transform.position = value.truncate(),
        Property::Rotation => {
            transform.rotation = Quat::from_vec4(value.try_normalize().unwrap_or(Vec4::W));
        }
        Property::Scale => transform.scale = Vec3::new(value.x, value.y, value.z),
    }
}

impl Animator {
    fn current_layer(&self) -> Option<&Layer> {
        self.layers.iter().find(|l| l.goal > 0.0)
    }

    /// The handles of the clips it can play.
    pub fn clips(&self) -> &[u32] {
        &self.clips
    }

    /// Index of the clip being played or faded to.
    pub fn current(&self) -> Option<usize> {
        self.current_layer().map(|l| l.clip)
    }

    /// Playback position of the current clip.
    pub fn time(&self) -> f32 {
        self.current_layer().map_or(0.0, |l| l.time)
    }

    /// Fades the current clip out, back to the rest pose.
    pub fn stop(&mut self, fade: f32) {
        if fade > 0.0 {
            for layer in &mut self.layers {
                layer.goal = 0.0;
                layer.rate = 1.0 / fade;
            }
        } else {
            self.layers.clear();
        }
    }
}

impl Scene {
    /// Creates an animator whose channels refer to `targets` by index. The
    /// targets' current transforms become the rest pose.
    pub fn create_animator(
        &mut self,
        root: u32,
        targets: &[u32],
        clips: &[u32],
    ) -> Result<u32, SceneError> {
        self.entity(root)?;
        let targets = targets
            .iter()
            .map(|&entity| {
                Ok(Target {
                    entity,
                    rest: self.entity(entity)?.transform,
                })
            })
            .collect::<Result<_, SceneError>>()?;
        if let Some(&missing) = clips.iter().find(|&&c| !self.clips.contains(c)) {
            return Err(SceneError::NoSuchClip(missing));
        }
        Ok(self.animators.insert(Animator {
            root,
            targets,
            clips: clips.to_vec(),
            layers: Vec::new(),
            written: BTreeSet::new(),
            paused: false,
        }))
    }

    pub fn animator(&self, id: u32) -> Result<&Animator, SceneError> {
        self.animators.get(id).ok_or(SceneError::NoSuchAnimator(id))
    }

    pub fn animator_mut(&mut self, id: u32) -> Result<&mut Animator, SceneError> {
        self.animators
            .get_mut(id)
            .ok_or(SceneError::NoSuchAnimator(id))
    }

    /// Starts the animator's clip number `clip`, cross-fading from the current
    /// one. Playing the clip that is already playing only updates its speed and
    /// looping, so it is safe to call every frame.
    pub fn play(&mut self, id: u32, clip: usize, options: PlayOptions) -> Result<(), SceneError> {
        let animator = self.animator(id)?;
        let handle = *animator
            .clips
            .get(clip)
            .ok_or(SceneError::NoSuchClip(clip as u32))?;
        let duration = self
            .clips
            .get(handle)
            .ok_or(SceneError::NoSuchClip(handle))?
            .duration;
        let animator = self.animator_mut(id)?;
        let start = if options.speed < 0.0 { duration } else { 0.0 };

        // With nothing playing there is nothing to blend from but the rest
        // pose, which is rarely wanted.
        let immediate = options.fade <= 0.0 || animator.layers.is_empty();
        let rate = if immediate { 0.0 } else { 1.0 / options.fade };
        for layer in &mut animator.layers {
            if layer.clip != clip {
                layer.goal = 0.0;
                layer.rate = rate;
            }
        }
        if immediate {
            animator.layers.retain(|l| l.clip == clip);
        }
        let weight = if immediate { 1.0 } else { 0.0 };
        match animator.layers.iter_mut().find(|l| l.clip == clip) {
            Some(layer) => {
                if options.restart || layer.finished {
                    layer.time = start;
                    layer.finished = false;
                }
                layer.speed = options.speed;
                layer.looping = options.looping;
                if layer.goal == 0.0 {
                    layer.goal = 1.0;
                    layer.rate = rate;
                }
                if immediate {
                    layer.weight = 1.0;
                }
            }
            None => animator.layers.push(Layer {
                clip,
                time: start,
                speed: options.speed,
                looping: options.looping,
                finished: false,
                weight,
                goal: 1.0,
                rate,
            }),
        }
        Ok(())
    }

    /// Moves the current clip to `time` seconds.
    pub fn set_animation_time(&mut self, id: u32, time: f32) -> Result<(), SceneError> {
        let animator = self.animator_mut(id)?;
        if let Some(layer) = animator.layers.iter_mut().find(|l| l.goal > 0.0) {
            if time.is_finite() {
                layer.time = time.max(0.0);
                layer.finished = false;
            }
        }
        Ok(())
    }

    pub fn remove_clip(&mut self, clip: u32) -> Result<(), SceneError> {
        self.clips
            .remove(clip)
            .ok_or(SceneError::NoSuchClip(clip))?;
        for (_, animator) in self.animators.iter_mut() {
            let clips = &animator.clips;
            animator.layers.retain(|l| clips[l.clip] != clip);
        }
        Ok(())
    }

    /// Advances every animator and poses its targets. Returns `(animator, clip)`
    /// for each clip that reached its end without looping.
    pub fn animate(&mut self, dt: f32) -> Vec<(u32, usize)> {
        let dt = if dt.is_finite() { dt.max(0.0) } else { 0.0 };
        let mut finished = Vec::new();
        for id in self.animators.handles() {
            let Some(animator) = self.animators.get_mut(id) else {
                continue;
            };
            let dt = if animator.paused { 0.0 } else { dt };

            for layer in &mut animator.layers {
                let step = layer.rate * dt;
                layer.weight = if layer.goal > layer.weight {
                    (layer.weight + step).min(layer.goal)
                } else {
                    (layer.weight - step).max(layer.goal)
                };
                let Some(clip) = self.clips.get(animator.clips[layer.clip]) else {
                    continue;
                };
                let duration = clip.duration;
                let time = layer.time + dt * layer.speed;
                if layer.looping && duration > 0.0 {
                    // Landing exactly on the end stays there, so that a clip can
                    // be posed at its last frame.
                    layer.time = if (0.0..=duration).contains(&time) {
                        time
                    } else {
                        time.rem_euclid(duration)
                    };
                } else {
                    layer.time = time.clamp(0.0, duration);
                    let ended = if layer.speed < 0.0 {
                        time <= 0.0
                    } else {
                        time >= duration
                    };
                    if !layer.looping && !layer.finished && ended && dt > 0.0 {
                        layer.finished = true;
                        if layer.goal > 0.0 {
                            finished.push((id, layer.clip));
                        }
                    }
                }
            }
            animator.layers.retain(|l| l.goal > 0.0 || l.weight > 0.0);

            self.pose(id);
        }
        finished
    }

    /// Blends the layers of one animator into its targets' transforms.
    fn pose(&mut self, id: u32) {
        let Some(animator) = self.animators.get_mut(id) else {
            return;
        };
        let total: f32 = animator.layers.iter().map(|l| l.weight).sum();
        let normalize = if total > 1.0 { 1.0 / total } else { 1.0 };

        // Weighted sum and total weight per (node, property).
        let mut blended = std::collections::BTreeMap::<(usize, Property), (Vec4, f32)>::new();
        for layer in &animator.layers {
            let Some(clip) = self.clips.get(animator.clips[layer.clip]) else {
                continue;
            };
            let weight = layer.weight * normalize;
            for channel in &clip.channels {
                if channel.node >= animator.targets.len() {
                    continue;
                }
                let mut value = channel.sample(layer.time);
                let (sum, total) = blended
                    .entry((channel.node, channel.property))
                    .or_insert((Vec4::ZERO, 0.0));
                // q and -q are the same rotation; blend the nearer one.
                if channel.property == Property::Rotation && sum.dot(value) < 0.0 {
                    value = -value;
                }
                *sum += value * weight;
                *total += weight;
            }
        }

        let mut written = BTreeSet::new();
        for (key @ (node, property), (mut sum, weight)) in blended {
            let target = &animator.targets[node];
            // Whatever weight is missing comes from the rest pose.
            let remaining = 1.0 - weight;
            if remaining > 1e-4 {
                let mut rest = rest_value(&target.rest, property);
                if property == Property::Rotation && sum.dot(rest) < 0.0 {
                    rest = -rest;
                }
                sum += rest * remaining;
            }
            if let Some(entity) = self.entities.get_mut(target.entity) {
                write(&mut entity.transform, property, sum);
            }
            written.insert(key);
        }
        // Anything no longer animated returns to rest, once.
        for &(node, property) in animator.written.difference(&written) {
            let target = &animator.targets[node];
            if let Some(entity) = self.entities.get_mut(target.entity) {
                write(
                    &mut entity.transform,
                    property,
                    rest_value(&target.rest, property),
                );
            }
        }
        animator.written = written;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn slide(name: &str, to: f32) -> Clip {
        let channel = Channel::new(
            0,
            Property::Translation,
            Interpolation::Linear,
            vec![0.0, 1.0],
            vec![0.0, 0.0, 0.0, to, 0.0, 0.0],
        )
        .unwrap();
        Clip::new(name.into(), vec![channel])
    }

    /// One node at x = 100 at rest, with clips sliding x to 10 and to 20.
    fn setup() -> (Scene, u32, u32) {
        let mut scene = Scene::new();
        let node = scene.spawn();
        scene
            .set_position(node, Vec3::new(100.0, 0.0, 0.0))
            .unwrap();
        let clips = [
            scene.clips.insert(slide("a", 10.0)),
            scene.clips.insert(slide("b", 20.0)),
        ];
        let animator = scene.create_animator(node, &[node], &clips).unwrap();
        (scene, node, animator)
    }

    fn x(scene: &Scene, node: u32) -> f32 {
        scene.entity(node).unwrap().transform.position.x
    }

    fn near(a: f32, b: f32) {
        assert!((a - b).abs() < 1e-4, "{a} != {b}");
    }

    #[test]
    fn samples_each_interpolation() {
        let channel = |interpolation, values: Vec<f32>| {
            Channel::new(
                0,
                Property::Translation,
                interpolation,
                vec![1.0, 3.0],
                values,
            )
            .unwrap()
        };
        let ends = vec![0.0, 0.0, 0.0, 4.0, 0.0, 0.0];
        let linear = channel(Interpolation::Linear, ends.clone());
        near(linear.sample(0.0).x, 0.0);
        near(linear.sample(1.5).x, 1.0);
        near(linear.sample(9.0).x, 4.0);
        near(channel(Interpolation::Step, ends).sample(2.9).x, 0.0);
        // Values 0 and 4 with zero tangents is a smooth step.
        let mut keys = vec![0.0; 18];
        keys[12] = 4.0;
        let cubic = channel(Interpolation::CubicSpline, keys);
        near(cubic.sample(2.0).x, 2.0);
        near(cubic.sample(1.5).x, 4.0 * (3.0 * 0.0625 - 2.0 * 0.015625));
    }

    #[test]
    fn rotations_take_the_short_way() {
        let a = Quat::from_rotation_y(0.2);
        let b = -Quat::from_rotation_y(0.6);
        let channel = Channel::new(
            0,
            Property::Rotation,
            Interpolation::Linear,
            vec![0.0, 1.0],
            [a.to_array(), b.to_array()].concat(),
        )
        .unwrap();
        let middle = Quat::from_vec4(channel.sample(0.5));
        assert!(middle.angle_between(Quat::from_rotation_y(0.4)) < 1e-3);
    }

    #[test]
    fn rejects_malformed_channels() {
        let make = |times: Vec<f32>, values: Vec<f32>| {
            Channel::new(0, Property::Scale, Interpolation::Linear, times, values)
        };
        assert!(make(vec![], vec![]).is_none());
        assert!(make(vec![1.0, 0.0], vec![0.0; 6]).is_none());
        assert!(make(vec![0.0], vec![0.0; 4]).is_none());
        assert!(make(vec![0.0], vec![f32::NAN; 3]).is_none());
    }

    #[test]
    fn loops_and_changes_speed_without_restarting() {
        let (mut scene, node, animator) = setup();
        scene.play(animator, 0, PlayOptions::default()).unwrap();
        scene.animate(0.5);
        near(x(&scene, node), 5.0);
        let faster = PlayOptions {
            speed: 2.0,
            ..PlayOptions::default()
        };
        scene.play(animator, 0, faster).unwrap();
        scene.animate(0.5);
        near(x(&scene, node), 5.0); // 0.5 + 1.0 wraps around to 0.5
    }

    #[test]
    fn cross_fades_between_clips_and_back_to_rest() {
        let (mut scene, node, animator) = setup();
        scene.play(animator, 0, PlayOptions::default()).unwrap();
        scene.animate(0.25);
        near(x(&scene, node), 2.5); // the first clip starts at full weight
        let fade = PlayOptions {
            fade: 1.0,
            ..PlayOptions::default()
        };
        scene.play(animator, 1, fade).unwrap();
        scene.animate(0.5);
        // Half of clip a at t = 0.75, half of clip b at t = 0.5.
        near(x(&scene, node), 0.5 * 7.5 + 0.5 * 10.0);
        scene.animate(0.5);
        near(x(&scene, node), 20.0);

        scene.animator_mut(animator).unwrap().stop(1.0);
        scene.animate(0.5);
        near(x(&scene, node), 0.5 * 10.0 + 0.5 * 100.0);
        scene.animate(0.5);
        near(x(&scene, node), 100.0);
        assert_eq!(scene.animator(animator).unwrap().current(), None);
        // At rest, the entity can be moved freely again.
        scene.set_position(node, Vec3::ZERO).unwrap();
        scene.animate(0.5);
        near(x(&scene, node), 0.0);
    }

    #[test]
    fn one_shot_clips_report_their_end_once_and_hold() {
        let (mut scene, node, animator) = setup();
        let once = PlayOptions {
            looping: false,
            ..PlayOptions::default()
        };
        scene.play(animator, 0, once).unwrap();
        assert!(scene.animate(0.75).is_empty());
        assert_eq!(scene.animate(0.75), vec![(animator, 0)]);
        assert!(scene.animate(0.75).is_empty());
        near(x(&scene, node), 10.0);
        // Playing a finished clip again starts it over.
        scene.play(animator, 0, once).unwrap();
        scene.animate(0.25);
        near(x(&scene, node), 2.5);
    }

    #[test]
    fn pausing_seeking_and_removal() {
        let (mut scene, node, animator) = setup();
        scene.play(animator, 0, PlayOptions::default()).unwrap();
        scene.animator_mut(animator).unwrap().paused = true;
        scene.set_animation_time(animator, 1.0).unwrap();
        scene.animate(0.5);
        near(x(&scene, node), 10.0);

        let clip = scene.clips.handles()[0];
        scene.remove_clip(clip).unwrap();
        scene.animate(0.5);
        near(x(&scene, node), 100.0);
        assert_eq!(
            scene.play(animator, 0, PlayOptions::default()),
            Err(SceneError::NoSuchClip(clip))
        );
        scene.despawn(node).unwrap();
        assert!(scene.animator(animator).is_err());
    }
}
