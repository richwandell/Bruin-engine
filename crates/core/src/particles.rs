//! Short lived specks for smoke, spray, sparks and the like. The game emits
//! them in bursts; they fly, change size and color, and expire on their own.

use glam::{Vec3, Vec4};

/// The most a single system holds.
pub const MAX_PARTICLES: usize = 20_000;
/// `[x, y, z, size, r, g, b, a]` per particle.
pub const FLOATS_PER_PARTICLE: usize = 8;

#[derive(Clone, Copy, Debug)]
pub struct ParticleSettings {
    /// When full, new particles replace the oldest.
    pub capacity: usize,
    /// Acceleration on every particle. Smoke rises with a positive Y.
    pub gravity: Vec3,
    /// How quickly motion dies away, per second.
    pub drag: f32,
    /// Adds its light to what is behind, as fire does, instead of covering it.
    pub additive: bool,
    /// How much of its light blooms when post-processing is on.
    pub glow: f32,
}

impl Default for ParticleSettings {
    fn default() -> Self {
        Self {
            capacity: 500,
            gravity: Vec3::ZERO,
            drag: 0.0,
            additive: false,
            glow: 0.0,
        }
    }
}

/// A group of particles emitted together.
#[derive(Clone, Copy, Debug)]
pub struct Burst {
    pub position: Vec3,
    /// How far from `position` they may start.
    pub jitter: f32,
    pub velocity: Vec3,
    /// Extra speed in a random direction, up to this much.
    pub spread: f32,
    pub count: u32,
    /// Shortest and longest lifetime in seconds.
    pub life: [f32; 2],
    /// Diameter at birth and at death.
    pub size: [f32; 2],
    /// Linear color and opacity at birth and at death.
    pub color: [Vec4; 2],
}

#[derive(Clone, Copy, Debug)]
struct Particle {
    position: Vec3,
    velocity: Vec3,
    age: f32,
    life: f32,
    size: [f32; 2],
    color: [Vec4; 2],
}

#[derive(Clone, Debug)]
pub struct ParticleSystem {
    pub settings: ParticleSettings,
    particles: Vec<Particle>,
    /// Where the next particle goes once the system is full.
    next: usize,
    seed: u32,
}

impl ParticleSystem {
    pub fn new(mut settings: ParticleSettings) -> Self {
        settings.capacity = settings.capacity.clamp(1, MAX_PARTICLES);
        if !settings.gravity.is_finite() {
            settings.gravity = Vec3::ZERO;
        }
        let positive = |v: f32| if v.is_finite() { v.max(0.0) } else { 0.0 };
        settings.drag = positive(settings.drag);
        settings.glow = positive(settings.glow);
        Self {
            settings,
            particles: Vec::new(),
            next: 0,
            seed: 0x9e37_79b9,
        }
    }

    pub fn len(&self) -> usize {
        self.particles.len()
    }

    pub fn is_empty(&self) -> bool {
        self.particles.is_empty()
    }

    pub fn clear(&mut self) {
        self.particles.clear();
        self.next = 0;
    }

    /// Uniform in `0..1`.
    fn random(&mut self) -> f32 {
        // Xorshift: enough for scattering specks.
        self.seed ^= self.seed << 13;
        self.seed ^= self.seed >> 17;
        self.seed ^= self.seed << 5;
        (self.seed >> 8) as f32 / (1u32 << 24) as f32
    }

    /// A point spread evenly through the unit ball.
    fn scatter(&mut self) -> Vec3 {
        for _ in 0..16 {
            let v = Vec3::new(self.random(), self.random(), self.random()) * 2.0 - 1.0;
            if v.length_squared() <= 1.0 {
                return v;
            }
        }
        Vec3::ZERO
    }

    /// Ignored if any value is not a number.
    pub fn emit(&mut self, burst: Burst) {
        let scalars = [burst.jitter, burst.spread];
        let finite = burst.position.is_finite()
            && burst.velocity.is_finite()
            && burst.color.iter().all(|c| c.is_finite())
            && scalars
                .iter()
                .chain(&burst.life)
                .chain(&burst.size)
                .all(|v| v.is_finite());
        if !finite {
            return;
        }
        for _ in 0..(burst.count as usize).min(self.settings.capacity) {
            let life = burst.life[0] + (burst.life[1] - burst.life[0]) * self.random();
            if life <= 0.0 {
                continue;
            }
            let particle = Particle {
                position: burst.position + self.scatter() * burst.jitter,
                velocity: burst.velocity + self.scatter() * burst.spread,
                age: 0.0,
                life,
                size: burst.size.map(|s| s.max(0.0)),
                color: burst.color,
            };
            if self.particles.len() < self.settings.capacity {
                self.particles.push(particle);
            } else {
                self.next %= self.particles.len();
                self.particles[self.next] = particle;
                self.next += 1;
            }
        }
    }

    pub fn update(&mut self, dt: f32) {
        if !dt.is_finite() || dt <= 0.0 {
            return;
        }
        let ParticleSettings { gravity, drag, .. } = self.settings;
        let keep = (-drag * dt).exp();
        for p in &mut self.particles {
            p.age += dt;
            p.velocity = (p.velocity + gravity * dt) * keep;
            p.position += p.velocity * dt;
        }
        self.particles.retain(|p| p.age < p.life);
    }

    /// Appends each particle as it looks now, the farthest along `forward`
    /// first, so that nearer ones are drawn over them.
    pub fn instances(&self, forward: Vec3, out: &mut Vec<f32>) {
        let mut order: Vec<&Particle> = self.particles.iter().collect();
        if !self.settings.additive {
            order.sort_by(|a, b| b.position.dot(forward).total_cmp(&a.position.dot(forward)));
        }
        out.reserve(order.len() * FLOATS_PER_PARTICLE);
        for p in order {
            let t = (p.age / p.life).clamp(0.0, 1.0);
            out.extend(p.position.to_array());
            out.push(p.size[0] + (p.size[1] - p.size[0]) * t);
            out.extend(p.color[0].lerp(p.color[1], t).to_array());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn burst() -> Burst {
        Burst {
            position: Vec3::ZERO,
            jitter: 0.0,
            velocity: Vec3::X,
            spread: 0.0,
            count: 1,
            life: [1.0, 1.0],
            size: [1.0, 3.0],
            color: [Vec4::ONE, Vec4::new(1.0, 0.0, 0.0, 0.0)],
        }
    }

    fn drawn(system: &ParticleSystem) -> Vec<f32> {
        let mut out = Vec::new();
        system.instances(Vec3::NEG_Z, &mut out);
        out
    }

    #[test]
    fn particles_fly_change_and_expire() {
        let mut system = ParticleSystem::new(ParticleSettings::default());
        system.emit(burst());
        system.update(0.5);
        let out = drawn(&system);
        assert_eq!(out.len(), FLOATS_PER_PARTICLE);
        assert_eq!(&out[..4], &[0.5, 0.0, 0.0, 2.0]);
        assert_eq!(&out[4..], &[1.0, 0.5, 0.5, 0.5]);
        system.update(0.6);
        assert!(system.is_empty());
    }

    #[test]
    fn gravity_and_drag_bend_the_path() {
        let settings = ParticleSettings {
            gravity: Vec3::new(0.0, -10.0, 0.0),
            drag: 2.0,
            ..ParticleSettings::default()
        };
        let mut system = ParticleSystem::new(settings);
        system.emit(burst());
        system.update(0.25);
        let out = drawn(&system);
        assert!(out[0] < 0.25 && out[0] > 0.0 && out[1] < 0.0, "{out:?}");
    }

    #[test]
    fn a_full_system_replaces_old_particles() {
        let settings = ParticleSettings {
            capacity: 10,
            ..ParticleSettings::default()
        };
        let mut system = ParticleSystem::new(settings);
        system.emit(Burst {
            count: 8,
            ..burst()
        });
        system.emit(Burst {
            count: 5,
            position: Vec3::Y,
            velocity: Vec3::ZERO,
            ..burst()
        });
        assert_eq!(system.len(), 10);
        let new = drawn(&system)
            .chunks(FLOATS_PER_PARTICLE)
            .filter(|p| p[1] == 1.0)
            .count();
        assert_eq!(new, 5);
    }

    #[test]
    fn scatter_stays_within_bounds_and_bad_input_is_ignored() {
        let mut system = ParticleSystem::new(ParticleSettings::default());
        system.emit(Burst {
            count: 200,
            jitter: 0.5,
            velocity: Vec3::ZERO,
            ..burst()
        });
        for p in drawn(&system).chunks(FLOATS_PER_PARTICLE) {
            assert!(Vec3::new(p[0], p[1], p[2]).length() <= 0.5 + 1e-5);
        }
        system.clear();
        system.emit(Burst {
            spread: f32::NAN,
            ..burst()
        });
        system.update(f32::NAN);
        assert!(system.is_empty());
    }

    #[test]
    fn covering_particles_are_ordered_back_to_front() {
        let mut system = ParticleSystem::new(ParticleSettings::default());
        for z in [-1.0, -5.0, -3.0] {
            system.emit(Burst {
                position: Vec3::new(0.0, 0.0, z),
                velocity: Vec3::ZERO,
                ..burst()
            });
        }
        let depths: Vec<f32> = drawn(&system)
            .chunks(FLOATS_PER_PARTICLE)
            .map(|p| p[2])
            .collect();
        assert_eq!(depths, [-5.0, -3.0, -1.0]);
    }
}
