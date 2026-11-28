//! Scalar helpers games lean on: headings on the ground and repeatable random
//! numbers.
//!
//! Headings are radians about +Y, where 0 faces +Z as glTF models do.

/// The heading that faces along `(dx, dz)`.
pub fn heading(dx: f64, dz: f64) -> f64 {
    dx.atan2(dz)
}

/// The short way round from heading `a` to heading `b`, in `-PI..=PI`.
pub fn turn_between(a: f64, b: f64) -> f64 {
    let turn = b - a;
    turn.sin().atan2(turn.cos())
}

/// Turns heading `from` the short way toward `to`, by at most `step`.
pub fn turn_toward(from: f64, to: f64, step: f64) -> f64 {
    // Not `clamp`, which panics on a step that is negative or not a number.
    from + turn_between(from, to).max(-step).min(step)
}

/// A seed from any number, keeping its whole part modulo 2³².
pub fn seed_from(value: f64) -> u32 {
    if value.is_finite() {
        value.trunc().rem_euclid(4_294_967_296.0) as u32
    } else {
        0
    }
}

/// A small repeatable generator (Mulberry32): the same seed gives the same
/// numbers on every platform, so that a generated level comes out the same.
#[derive(Clone, Copy, Debug)]
pub struct Random {
    state: u32,
}

impl Random {
    pub fn new(seed: u32) -> Self {
        Self { state: seed }
    }

    /// Uniform in `0..1`.
    pub fn next_unit(&mut self) -> f64 {
        self.state = self.state.wrapping_add(0x6d2b_79f5);
        let mut t = self.state;
        t = (t ^ (t >> 15)).wrapping_mul(t | 1);
        t ^= t.wrapping_add((t ^ (t >> 7)).wrapping_mul(t | 61));
        f64::from(t ^ (t >> 14)) / 4_294_967_296.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f64::consts::PI;

    #[test]
    fn headings_turn_the_short_way_and_no_further_than_asked() {
        assert!(heading(0.0, 1.0).abs() < 1e-12);
        assert!((heading(1.0, 0.0) - PI / 2.0).abs() < 1e-12);
        assert!((turn_between(3.0, -3.0) - (2.0 * PI - 6.0)).abs() < 1e-12);
        assert_eq!(turn_toward(0.0, 1.0, 0.25), 0.25);
        assert!((turn_toward(0.0, -0.1, 0.25) + 0.1).abs() < 1e-12);
        assert!((turn_toward(3.0, -3.0, 0.1) - 3.1).abs() < 1e-12);
        // Nonsense does not panic.
        turn_toward(0.0, 1.0, -1.0);
        turn_toward(0.0, 1.0, f64::NAN);
    }

    #[test]
    fn a_seed_repeats_its_numbers_below_one() {
        let take = |seed| {
            let mut random = Random::new(seed);
            (0..200).map(|_| random.next_unit()).collect::<Vec<_>>()
        };
        assert_eq!(take(7), take(7));
        assert_ne!(take(7), take(8));
        assert!(take(7).iter().all(|v| (0.0..1.0).contains(v)));
    }

    #[test]
    fn the_sequence_is_mulberry32() {
        // From the reference implementation in JavaScript.
        let mut random = Random::new(0);
        assert!((random.next_unit() - 0.26642920868471265).abs() < 1e-15);
        assert!((random.next_unit() - 0.0003297457005828619).abs() < 1e-15);
    }

    #[test]
    fn seeds_wrap_like_unsigned_integers() {
        assert_eq!(seed_from(-1.0), u32::MAX);
        assert_eq!(seed_from(4_294_967_297.9), 1);
        assert_eq!(seed_from(f64::NAN), 0);
    }
}
