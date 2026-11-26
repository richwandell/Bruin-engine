//! Wind driven water waves. The renderer displaces vertices with the same
//! parameters that [`surface_height`] evaluates on the CPU, so that things can
//! float exactly on what is drawn.

use crate::environment::Wind;
use glam::{Vec2, Vec3};
use std::f32::consts::TAU;

pub const WAVE_COUNT: usize = 4;

/// A Gerstner wave.
#[derive(Clone, Copy, Debug)]
pub struct Wave {
    pub direction: Vec2,
    /// Radians per world unit.
    pub number: f32,
    pub amplitude: f32,
    /// Phase at the current time, in radians.
    pub phase: f32,
}

/// The waves for the current wind. `height` is roughly the distance from the
/// calm surface to the highest crest in a strong wind.
pub fn waves(wind: Wind, height: f32, time: f64) -> [Wave; WAVE_COUNT] {
    // (angle from the wind, wavelength, share of the height)
    const SHAPES: [(f32, f32, f32); WAVE_COUNT] = [
        (0.0, 17.0, 0.48),
        (0.55, 9.0, 0.28),
        (-0.75, 5.2, 0.16),
        (1.6, 2.9, 0.08),
    ];
    let heading = wind.direction.y.atan2(wind.direction.x);
    let strength = 0.3 + 0.7 * wind.strength.clamp(0.0, 2.0);
    SHAPES.map(|(angle, length, share)| {
        let number = TAU / length;
        // Deep water waves travel faster the longer they are.
        let speed = (9.81 * number).sqrt();
        Wave {
            direction: Vec2::from_angle(heading + angle),
            number,
            amplitude: height * share * strength,
            // Reduced in double precision so long sessions stay smooth.
            phase: (speed as f64 * time).rem_euclid(std::f64::consts::TAU) as f32,
        }
    })
}

/// How a point of the calm surface at `rest` is displaced.
pub fn displacement(waves: &[Wave], rest: Vec2) -> Vec3 {
    let mut offset = Vec3::ZERO;
    for wave in waves {
        let angle = wave.number * wave.direction.dot(rest) - wave.phase;
        let (sin, cos) = angle.sin_cos();
        // Crests sharpen as points crowd toward them.
        let pull = wave.direction * (wave.amplitude * 0.6 * cos);
        offset += Vec3::new(pull.x, wave.amplitude * sin, pull.y);
    }
    offset
}

/// Height of the surface above the calm level at a world position.
pub fn surface_height(waves: &[Wave], at: Vec2) -> f32 {
    // Find which point of the calm surface is displaced to `at`.
    let mut rest = at;
    for _ in 0..4 {
        let offset = displacement(waves, rest);
        rest = at - Vec2::new(offset.x, offset.z);
    }
    displacement(waves, rest).y
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wind(strength: f32) -> Wind {
        Wind {
            direction: Vec2::new(0.8, 0.6),
            strength,
        }
    }

    #[test]
    fn height_matches_the_displaced_surface() {
        let waves = waves(wind(1.0), 0.6, 12.3);
        for i in 0..40 {
            let rest = Vec2::new(i as f32 * 1.3, i as f32 * -0.7);
            let offset = displacement(&waves, rest);
            let at = rest + Vec2::new(offset.x, offset.z);
            assert!((surface_height(&waves, at) - offset.y).abs() < 0.02, "{i}");
        }
    }

    #[test]
    fn stronger_wind_makes_bigger_waves_that_move() {
        let total = |strength, height| {
            waves(wind(strength), height, 0.0)
                .iter()
                .map(|w| w.amplitude)
                .sum::<f32>()
        };
        assert!(total(1.0, 0.5) > total(0.2, 0.5) * 1.8);
        assert_eq!(total(1.0, 0.0), 0.0);
        let at = |t| surface_height(&waves(wind(1.0), 0.6, t), Vec2::ZERO);
        assert!((at(0.0) - at(0.7)).abs() > 0.01);
    }
}
