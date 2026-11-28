//! Turns a host's frame timestamps into game time.

/// The longest step given out, so that a stall does not send everything flying.
const MAX_STEP: f64 = 0.1;

#[derive(Clone, Copy, Debug, Default)]
pub struct FrameClock {
    last: Option<f64>,
    time: f64,
    index: u32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Frame {
    /// Seconds since the previous frame: 0 on the first.
    pub dt: f64,
    /// The sum of every `dt` so far.
    pub time: f64,
    /// Counts from 0.
    pub index: u32,
}

impl FrameClock {
    /// The frame at `now`, in milliseconds on any steadily rising clock.
    pub fn tick(&mut self, now: f64) -> Frame {
        let elapsed = self.last.map_or(0.0, |last| (now - last) / 1000.0);
        let dt = if elapsed.is_nan() {
            0.0
        } else {
            elapsed.clamp(0.0, MAX_STEP)
        };
        if now.is_finite() {
            self.last = Some(now);
        }
        self.time += dt;
        let frame = Frame {
            dt,
            time: self.time,
            index: self.index,
        };
        self.index = self.index.wrapping_add(1);
        frame
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn steps_are_measured_and_capped() {
        let mut clock = FrameClock::default();
        let first = clock.tick(5000.0);
        assert_eq!((first.dt, first.time, first.index), (0.0, 0.0, 0));
        assert!((clock.tick(5020.0).dt - 0.02).abs() < 1e-12);
        assert_eq!(clock.tick(9000.0).dt, 0.1);
        assert_eq!(clock.tick(8000.0).dt, 0.0);
        let last = clock.tick(f64::NAN);
        assert_eq!((last.dt, last.index), (0.0, 4));
        assert!((last.time - 0.12).abs() < 1e-12);
    }
}
