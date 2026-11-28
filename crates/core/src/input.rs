//! Keyboard, mouse and gamepad state. The host reports what happens; this keeps
//! what is held, what changed this frame, and the rules for reading sticks,
//! triggers and menus.
//!
//! "Pressed" and "released" are true until the end of the frame of the change.

use glam::DVec2;
use std::borrow::Borrow;
use std::collections::BTreeSet;

/// Which buttons are held, and which changed this frame.
#[derive(Clone, Debug)]
pub struct Buttons<T> {
    down: BTreeSet<T>,
    pressed: BTreeSet<T>,
    released: BTreeSet<T>,
}

impl<T> Default for Buttons<T> {
    fn default() -> Self {
        Self {
            down: BTreeSet::new(),
            pressed: BTreeSet::new(),
            released: BTreeSet::new(),
        }
    }
}

impl<T: Ord + Clone> Buttons<T> {
    pub fn set(&mut self, button: T, is_down: bool) {
        if is_down == self.down.contains(&button) {
            return;
        }
        if is_down {
            self.down.insert(button.clone());
            self.pressed.insert(button);
        } else {
            self.down.remove(&button);
            self.released.insert(button);
        }
    }

    pub fn release_all(&mut self) {
        self.released.append(&mut self.down);
    }

    pub fn end_frame(&mut self) {
        self.pressed.clear();
        self.released.clear();
    }

    pub fn is_down<Q: Ord + ?Sized>(&self, button: &Q) -> bool
    where
        T: Borrow<Q>,
    {
        self.down.contains(button)
    }

    pub fn was_pressed<Q: Ord + ?Sized>(&self, button: &Q) -> bool
    where
        T: Borrow<Q>,
    {
        self.pressed.contains(button)
    }

    pub fn was_released<Q: Ord + ?Sized>(&self, button: &Q) -> bool
    where
        T: Borrow<Q>,
    {
        self.released.contains(button)
    }
}

/// The bit in a pointer's button mask for each button number: left, middle,
/// right, back and forward, as browsers and most platforms report them.
const BUTTON_BITS: [u32; 5] = [1, 4, 2, 8, 16];
/// Pixels of scrolling in one line, for hosts that report lines.
const LINE_HEIGHT: f64 = 16.0;

/// Keys, named by their position on the keyboard (`"KeyW"`, `"Space"`), and the
/// mouse, whose buttons are 0 (left), 1 (middle) and 2 (right).
#[derive(Clone, Debug, Default)]
pub struct Keyboard {
    pub keys: Buttons<String>,
    pub mouse: Buttons<u8>,
    /// Relative to the view's top left.
    pub position: DVec2,
    /// Movement since the frame began.
    pub delta: DVec2,
    /// Scroll since the frame began, in pixels. Positive is toward the user.
    pub wheel: f64,
}

impl Keyboard {
    pub fn pointer(&mut self, position: DVec2, held: u32) {
        self.position = position;
        for (button, bit) in BUTTON_BITS.iter().enumerate() {
            self.mouse.set(button as u8, held & bit != 0);
        }
    }

    pub fn scroll(&mut self, amount: f64, in_lines: bool) {
        if amount.is_finite() {
            self.wheel += amount * if in_lines { LINE_HEIGHT } else { 1.0 };
        }
    }

    /// -1, 0 or 1 from two sets of keys.
    pub fn axis(&self, negative: &[String], positive: &[String]) -> i32 {
        let held =
            |codes: &[String]| i32::from(codes.iter().any(|c| self.keys.is_down(c.as_str())));
        held(positive) - held(negative)
    }

    /// Lets go of everything, as when the window loses focus.
    pub fn release_all(&mut self) {
        self.keys.release_all();
        self.mouse.release_all();
    }

    pub fn end_frame(&mut self) {
        self.keys.end_frame();
        self.mouse.end_frame();
        self.delta = DVec2::ZERO;
        self.wheel = 0.0;
    }
}

/// Buttons on a pad in the "standard" layout.
pub const PAD_BUTTONS: usize = 17;
const MAX_DEAD_ZONE: f64 = 0.95;

/// A connected pad, as far as choosing between them goes.
#[derive(Clone, Copy, Debug)]
pub struct PadSummary {
    pub index: u32,
    /// Whether any button is held.
    pub held: bool,
    /// Whether its buttons are known to be in the standard layout.
    pub standard: bool,
}

/// The one gamepad the game listens to, chosen from those connected as the one
/// last used.
#[derive(Clone, Debug)]
pub struct Gamepad {
    index: Option<u32>,
    buttons: Buttons<u8>,
    /// How far each button is pushed, `0..=1`, and whether it counts as down.
    analog: Vec<(f64, bool)>,
    axes: Vec<f64>,
    dead_zone: f64,
    /// Whether the pads have been read since the frame began.
    current: bool,
}

impl Default for Gamepad {
    fn default() -> Self {
        Self {
            index: None,
            buttons: Buttons::default(),
            analog: Vec::new(),
            axes: Vec::new(),
            dead_zone: 0.15,
            current: false,
        }
    }
}

impl Gamepad {
    /// The pad being followed, if any.
    pub fn index(&self) -> Option<u32> {
        self.index
    }

    pub fn needs_read(&self) -> bool {
        !self.current
    }

    /// Which of the connected pads to follow, as a position in the list: the
    /// same as before while it is in use, or else whichever has a button held.
    pub fn choose(&self, pads: &[PadSummary]) -> Option<usize> {
        let last = pads.iter().position(|p| Some(p.index) == self.index);
        if let Some(same) = last.filter(|&i| pads[i].held) {
            return Some(same);
        }
        pads.iter()
            .position(|p| p.held)
            .or(last)
            .or_else(|| pads.iter().position(|p| p.standard))
            .or((!pads.is_empty()).then_some(0))
    }

    /// Takes in the chosen pad's state, or `None` when there is no pad.
    /// `analog` holds each button's value and whether it is down.
    pub fn read(&mut self, index: Option<u32>, analog: &[(f64, bool)], axes: &[f64]) {
        self.current = true;
        if index != self.index {
            self.buttons.release_all();
        }
        self.index = index;
        self.analog = analog.to_vec();
        self.axes = axes.to_vec();
        for button in 0..PAD_BUTTONS {
            let down = analog.get(button).is_some_and(|b| b.1);
            self.buttons.set(button as u8, down);
        }
    }

    pub fn buttons(&self) -> &Buttons<u8> {
        &self.buttons
    }

    pub fn dead_zone(&self) -> f64 {
        self.dead_zone
    }

    /// How far a stick must move from the middle to count.
    pub fn set_dead_zone(&mut self, value: f64) {
        if !value.is_nan() {
            self.dead_zone = value.clamp(0.0, MAX_DEAD_ZONE);
        }
    }

    /// The stick whose axes start at `first`: +X right and +Y down, at most 1
    /// long, and zero within the dead zone.
    pub fn stick(&self, first: usize) -> DVec2 {
        let axis = |i| self.axes.get(i).copied().unwrap_or(0.0);
        let stick = DVec2::new(axis(first), axis(first + 1));
        let length = stick.length();
        // The dead zone is round, so that diagonals are not cut off sooner.
        if length.is_nan() || length <= self.dead_zone {
            return DVec2::ZERO;
        }
        let scaled = ((length - self.dead_zone) / (1.0 - self.dead_zone)).min(1.0);
        stick * (scaled / length)
    }

    /// How far a trigger is pulled, `0..=1`.
    pub fn trigger(&self, button: usize) -> f64 {
        let Some(&(value, down)) = self.analog.get(button) else {
            return 0.0;
        };
        // Chrome on macOS cannot read a DualShock 3's trigger pressure, and
        // reports exactly halfway whether or not it is touched. A real reading
        // practically never lands exactly there, so go by whether it is down.
        if value == 0.5 {
            return f64::from(u8::from(down));
        }
        if value.is_nan() {
            0.0
        } else {
            value.clamp(0.0, 1.0)
        }
    }

    pub fn end_frame(&mut self) {
        self.buttons.end_frame();
        self.current = false;
    }
}

/// How far a stick must be pushed to move through a menu.
const MENU_PUSH: f64 = 0.6;

/// Moving through a list of menu items with keys, a pad or a stick.
#[derive(Clone, Copy, Debug, Default)]
pub struct MenuCursor {
    /// Which way the stick was last pushed, so that it moves once a push.
    pushed: i32,
}

impl MenuCursor {
    /// The step a stick asks for this frame: ±1 as it is pushed, else 0.
    pub fn flick(&mut self, y: f64) -> i32 {
        let pushed = if y > MENU_PUSH {
            1
        } else if y < -MENU_PUSH {
            -1
        } else {
            0
        };
        let step = if pushed == self.pushed { 0 } else { pushed };
        self.pushed = pushed;
        step
    }

    /// The step a key asks for: up and down, with arrows or WASD.
    pub fn key_step(code: &str) -> i32 {
        match code {
            "ArrowUp" | "KeyW" => -1,
            "ArrowDown" | "KeyS" => 1,
            _ => 0,
        }
    }

    /// Where `step` leads from the focused item, wrapping around. With nothing
    /// focused it goes to the first or last. `None` if there are no items.
    pub fn next(focused: Option<usize>, step: i32, count: usize) -> Option<usize> {
        if count == 0 {
            return None;
        }
        let at = match focused {
            Some(at) => at as i64 + i64::from(step),
            None if step > 0 => 0,
            None => count as i64 - 1,
        };
        Some(at.rem_euclid(count as i64) as usize)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn presses_and_releases_last_one_frame() {
        let mut keys = Keyboard::default();
        keys.keys.set("KeyW".into(), true);
        keys.keys.set("KeyW".into(), true);
        assert!(keys.keys.is_down("KeyW") && keys.keys.was_pressed("KeyW"));
        keys.end_frame();
        assert!(keys.keys.is_down("KeyW") && !keys.keys.was_pressed("KeyW"));
        keys.release_all();
        assert!(!keys.keys.is_down("KeyW") && keys.keys.was_released("KeyW"));
        keys.end_frame();
        assert!(!keys.keys.was_released("KeyW"));
    }

    #[test]
    fn the_mouse_and_keys_add_up() {
        let mut input = Keyboard::default();
        // Left and right together.
        input.pointer(DVec2::new(3.0, 4.0), 1 | 2);
        assert!(input.mouse.is_down(&0) && input.mouse.is_down(&2) && !input.mouse.is_down(&1));
        input.scroll(2.0, true);
        input.scroll(-1.0, false);
        assert_eq!(input.wheel, 31.0);
        let codes = |list: &[&str]| list.iter().map(|&s| s.to_owned()).collect::<Vec<_>>();
        input.keys.set("ArrowRight".into(), true);
        let (left, right) = (codes(&["KeyA"]), codes(&["KeyD", "ArrowRight"]));
        assert_eq!(input.axis(&left, &right), 1);
        assert_eq!(input.axis(&right, &left), -1);
        input.end_frame();
        assert_eq!((input.wheel, input.delta), (0.0, DVec2::ZERO));
    }

    fn pad(index: u32, held: bool, standard: bool) -> PadSummary {
        PadSummary {
            index,
            held,
            standard,
        }
    }

    #[test]
    fn the_pad_last_used_is_followed() {
        let mut gamepad = Gamepad::default();
        assert_eq!(gamepad.choose(&[]), None);
        assert_eq!(gamepad.choose(&[pad(0, false, false)]), Some(0));
        assert_eq!(
            gamepad.choose(&[pad(0, false, false), pad(1, false, true)]),
            Some(1)
        );
        gamepad.read(Some(1), &[(1.0, true)], &[]);
        assert!(gamepad.buttons().was_pressed(&0));
        // It stays while nothing else is pressed, then moves.
        assert_eq!(
            gamepad.choose(&[pad(0, false, true), pad(1, false, true)]),
            Some(1)
        );
        assert_eq!(
            gamepad.choose(&[pad(0, true, true), pad(1, false, true)]),
            Some(0)
        );
        assert_eq!(
            gamepad.choose(&[pad(0, true, true), pad(1, true, true)]),
            Some(1)
        );
        gamepad.end_frame();
        gamepad.read(None, &[], &[]);
        assert!(gamepad.buttons().was_released(&0));
        assert!(!gamepad.needs_read());
    }

    #[test]
    fn sticks_have_a_round_dead_zone_and_triggers_a_quirk() {
        let mut gamepad = Gamepad::default();
        gamepad.read(
            Some(0),
            &[(0.5, false), (0.5, true), (0.3, false), (2.0, true)],
            &[0.1, 0.05, 1.0, 1.0],
        );
        assert_eq!(gamepad.stick(0), DVec2::ZERO);
        assert!((gamepad.stick(2).length() - 1.0).abs() < 1e-12);
        assert_eq!(gamepad.stick(4), DVec2::ZERO);
        let triggers = [0, 1, 2, 3, 4].map(|i| gamepad.trigger(i));
        assert_eq!(triggers, [0.0, 1.0, 0.3, 1.0, 0.0]);
        gamepad.set_dead_zone(5.0);
        assert_eq!(gamepad.dead_zone(), MAX_DEAD_ZONE);
        gamepad.set_dead_zone(f64::NAN);
        assert_eq!(gamepad.dead_zone(), MAX_DEAD_ZONE);
    }

    #[test]
    fn menus_wrap_and_a_held_stick_moves_once() {
        let mut cursor = MenuCursor::default();
        let steps = [0.0, 0.9, 1.0, 0.0, -0.7, 0.8].map(|y| cursor.flick(y));
        assert_eq!(steps, [0, 1, 0, 0, -1, 1]);
        assert_eq!(MenuCursor::next(Some(2), 1, 3), Some(0));
        assert_eq!(MenuCursor::next(Some(0), -1, 3), Some(2));
        assert_eq!(MenuCursor::next(None, 1, 3), Some(0));
        assert_eq!(MenuCursor::next(None, -1, 3), Some(2));
        assert_eq!(MenuCursor::next(None, 1, 0), None);
        assert_eq!(MenuCursor::key_step("KeyS"), 1);
        assert_eq!(MenuCursor::key_step("KeyQ"), 0);
    }
}
