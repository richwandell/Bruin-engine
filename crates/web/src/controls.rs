//! Bindings for what a player drives: keyboard, mouse, gamepad, the frame clock
//! and follow cameras. The state lives in the core; the host reports events.

use bruin_core::camera::Follow;
use bruin_core::glam::{DVec2, Vec3};
use bruin_core::input::PadSummary;
use wasm_bindgen::prelude::*;

use crate::{error, Engine};

#[wasm_bindgen]
impl Engine {
    // ----- keyboard and mouse ----------------------------------------------

    pub fn key(&mut self, code: String, down: bool) {
        self.keyboard.keys.set(code, down);
    }

    pub fn release_keys(&mut self) {
        self.keyboard.keys.release_all();
    }

    /// The pointer is at `(x, y)` with the buttons in the mask `held`.
    pub fn pointer(&mut self, x: f64, y: f64, held: u32) {
        self.keyboard.pointer(DVec2::new(x, y), held);
    }

    pub fn pointer_moved(&mut self, dx: f64, dy: f64) {
        self.keyboard.delta += DVec2::new(dx, dy);
    }

    pub fn release_mouse(&mut self) {
        self.keyboard.mouse.release_all();
    }

    pub fn release_input(&mut self) {
        self.keyboard.release_all();
    }

    pub fn scroll(&mut self, amount: f64, in_lines: bool) {
        self.keyboard.scroll(amount, in_lines);
    }

    /// `state`: 0 held, 1 pressed this frame, 2 released this frame.
    pub fn key_state(&self, code: &str, state: u8) -> bool {
        let keys = &self.keyboard.keys;
        match state {
            0 => keys.is_down(code),
            1 => keys.was_pressed(code),
            _ => keys.was_released(code),
        }
    }

    pub fn key_axis(&self, negative: Vec<String>, positive: Vec<String>) -> i32 {
        self.keyboard.axis(&negative, &positive)
    }

    pub fn mouse_button_state(&self, button: u8, state: u8) -> bool {
        let mouse = &self.keyboard.mouse;
        match state {
            0 => mouse.is_down(&button),
            1 => mouse.was_pressed(&button),
            _ => mouse.was_released(&button),
        }
    }

    /// `[x, y, moved x, moved y, wheel]`
    pub fn mouse_state(&self) -> Vec<f64> {
        let k = &self.keyboard;
        vec![k.position.x, k.position.y, k.delta.x, k.delta.y, k.wheel]
    }

    pub fn end_key_frame(&mut self) {
        self.keyboard.end_frame();
    }

    // ----- gamepad -----------------------------------------------------------

    /// Whether the pads have yet to be read this frame.
    pub fn pad_needs_read(&self) -> bool {
        self.gamepad.needs_read()
    }

    /// Which of the connected pads to read, as a position in these lists, or -1.
    pub fn pad_choose(&self, indices: &[u32], held: &[u8], standard: &[u8]) -> i32 {
        let pads: Vec<PadSummary> = indices
            .iter()
            .zip(held.iter().zip(standard))
            .map(|(&index, (&held, &standard))| PadSummary {
                index,
                held: held != 0,
                standard: standard != 0,
            })
            .collect();
        self.gamepad.choose(&pads).map_or(-1, |i| i as i32)
    }

    /// The chosen pad's state. An `index` below 0 means there is no pad.
    pub fn pad_read(&mut self, index: i32, values: &[f64], down: &[u8], axes: &[f64]) {
        let analog: Vec<(f64, bool)> = values
            .iter()
            .zip(down)
            .map(|(&value, &down)| (value, down != 0))
            .collect();
        self.gamepad.read(u32::try_from(index).ok(), &analog, axes);
    }

    pub fn pad_button_state(&self, button: u8, state: u8) -> bool {
        let buttons = self.gamepad.buttons();
        match state {
            0 => buttons.is_down(&button),
            1 => buttons.was_pressed(&button),
            _ => buttons.was_released(&button),
        }
    }

    pub fn pad_dead_zone(&self) -> f64 {
        self.gamepad.dead_zone()
    }

    pub fn set_pad_dead_zone(&mut self, value: f64) {
        self.gamepad.set_dead_zone(value);
    }

    pub fn pad_stick(&self, first_axis: u32) -> Vec<f64> {
        self.gamepad.stick(first_axis as usize).to_array().to_vec()
    }

    pub fn pad_trigger(&self, button: u8) -> f64 {
        self.gamepad.trigger(usize::from(button))
    }

    pub fn end_pad_frame(&mut self) {
        self.gamepad.end_frame();
    }

    // ----- the frame clock ---------------------------------------------------

    pub fn reset_clock(&mut self) {
        self.clock = Default::default();
    }

    /// `[dt, time, index]` of the frame at `now` milliseconds.
    pub fn tick_clock(&mut self, now: f64) -> Vec<f64> {
        let frame = self.clock.tick(now);
        vec![frame.dt, frame.time, f64::from(frame.index)]
    }

    // ----- follow cameras ----------------------------------------------------

    pub fn create_follow(&mut self) -> u32 {
        self.scene.follows.insert(Follow::default())
    }

    fn follow(&mut self, id: u32) -> Result<&mut Follow, JsError> {
        self.scene
            .follows
            .get_mut(id)
            .ok_or_else(|| error("the follow camera has been destroyed"))
    }

    /// `[offset x, y, z, lead, smoothing, zoom]`
    pub fn follow_settings(&mut self, id: u32) -> Result<Vec<f32>, JsError> {
        let f = self.follow(id)?;
        Ok([
            f.offset.to_array().as_slice(),
            &[f.lead, f.smoothing, f.zoom],
        ]
        .concat())
    }

    pub fn set_follow_settings(&mut self, id: u32, settings: &[f32]) -> Result<(), JsError> {
        let &[x, y, z, lead, smoothing, zoom] = settings else {
            return Err(error("follow camera settings need six numbers"));
        };
        // Smoothing alone may be infinite.
        if ![x, y, z, lead, zoom].iter().all(|v| v.is_finite()) || smoothing.is_nan() {
            return Err(error("follow camera settings must be numbers"));
        }
        let f = self.follow(id)?;
        f.offset = Vec3::new(x, y, z);
        (f.lead, f.smoothing, f.zoom) = (lead, smoothing, zoom);
        Ok(())
    }

    pub fn follow_focus(&mut self, id: u32) -> Result<Vec<f32>, JsError> {
        Ok(self.follow(id)?.focus().to_array().to_vec())
    }

    pub fn shake_follow(&mut self, id: u32, amount: f32) -> Result<(), JsError> {
        self.follow(id)?.shake(amount);
        Ok(())
    }

    pub fn snap_follow(&mut self, id: u32, x: f32, y: f32, z: f32) -> Result<(), JsError> {
        let mut follow = *self.follow(id)?;
        follow.snap(&mut self.scene.camera, Vec3::new(x, y, z));
        *self.follow(id)? = follow;
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    pub fn update_follow(
        &mut self,
        id: u32,
        dt: f32,
        x: f32,
        y: f32,
        z: f32,
        vx: f32,
        vy: f32,
        vz: f32,
    ) -> Result<(), JsError> {
        let mut follow = *self.follow(id)?;
        follow.update(
            &mut self.scene.camera,
            dt,
            Vec3::new(x, y, z),
            Vec3::new(vx, vy, vz),
        );
        *self.follow(id)? = follow;
        Ok(())
    }

    pub fn destroy_follow(&mut self, id: u32) {
        self.scene.follows.remove(id);
    }
}
