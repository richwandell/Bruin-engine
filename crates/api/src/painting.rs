//! Painting, as TypeScript calls it: [`bruin_core::paint`] with its choices
//! given as numbers.

use bruin_core::paint::{self, Align, Baseline, Cap, Join};
use wasm_bindgen::prelude::*;

use crate::{error, Engine, Error};

/// A picture being painted, to make textures from.
#[wasm_bindgen]
pub struct Painting(pub(crate) paint::Painting);

#[wasm_bindgen]
impl Painting {
    #[wasm_bindgen(constructor)]
    pub fn new(width: u32, height: u32) -> Result<Painting, Error> {
        paint::Painting::new(width, height).map(Self).map_err(error)
    }

    pub fn width(&self) -> u32 {
        self.0.width()
    }

    pub fn height(&self) -> u32 {
        self.0.height()
    }

    pub fn save(&mut self) {
        self.0.save();
    }

    pub fn restore(&mut self) {
        self.0.restore();
    }

    /// The fill color, or with `stroke` the line color.
    pub fn color(&mut self, stroke: bool, text: &str) -> Result<(), Error> {
        self.0.set_color(stroke, text).map_err(error)
    }

    pub fn gradient(
        &mut self,
        stroke: bool,
        line: &[f32],
        offsets: &[f32],
        colors: Vec<String>,
    ) -> Result<(), Error> {
        self.0
            .set_gradient(stroke, line, offsets, &colors)
            .map_err(error)
    }

    /// `cap` is butt, round, square; `join` is miter, round, bevel.
    pub fn line(&mut self, width: f32, cap: u8, join: u8) {
        let cap = match cap {
            1 => Cap::Round,
            2 => Cap::Square,
            _ => Cap::Butt,
        };
        let join = match join {
            1 => Join::Round,
            2 => Join::Bevel,
            _ => Join::Miter,
        };
        self.0.set_line(width, cap, join);
    }

    pub fn dash(&mut self, lengths: &[f32]) {
        self.0.set_dash(lengths);
    }

    pub fn shadow(&mut self, color: &str, blur: f32, x: f32, y: f32) -> Result<(), Error> {
        self.0.set_shadow(color, blur, [x, y]).map_err(error)
    }

    /// `align` is left, center, right; `baseline` is alphabetic, top, middle,
    /// bottom.
    pub fn text_placing(&mut self, align: u8, baseline: u8) {
        let align = match align {
            1 => Align::Center,
            2 => Align::Right,
            _ => Align::Left,
        };
        let baseline = match baseline {
            1 => Baseline::Top,
            2 => Baseline::Middle,
            3 => Baseline::Bottom,
            _ => Baseline::Alphabetic,
        };
        self.0.set_text_placing(align, baseline);
    }

    /// A font the engine has loaded, at a size in pixels.
    pub fn font(&mut self, engine: &Engine, font: u32, size: f32) -> Result<(), Error> {
        let font = engine
            .ui
            .font(font)
            .ok_or_else(|| error("that font has been destroyed"))?;
        self.0.set_font(font, size);
        Ok(())
    }

    pub fn translate(&mut self, x: f32, y: f32) {
        self.0.translate(x, y);
    }

    pub fn scale(&mut self, x: f32, y: f32) {
        self.0.scale(x, y);
    }

    pub fn rotate(&mut self, angle: f32) {
        self.0.rotate(angle);
    }

    #[allow(clippy::too_many_arguments)]
    pub fn set_transform(&mut self, a: f32, b: f32, c: f32, d: f32, e: f32, f: f32) {
        self.0.set_transform([a, b, c, d, e, f]);
    }

    pub fn begin_path(&mut self) {
        self.0.begin_path();
    }

    pub fn move_to(&mut self, x: f32, y: f32) {
        self.0.move_to(x, y);
    }

    pub fn line_to(&mut self, x: f32, y: f32) {
        self.0.line_to(x, y);
    }

    pub fn close_path(&mut self) {
        self.0.close_path();
    }

    pub fn arc(&mut self, x: f32, y: f32, radius: f32, start: f32, end: f32, counter: bool) {
        self.0.arc(x, y, radius, start, end, counter);
    }

    pub fn fill(&mut self) {
        self.0.fill();
    }

    pub fn stroke(&mut self) {
        self.0.stroke();
    }

    pub fn clip(&mut self) {
        self.0.clip();
    }

    pub fn fill_rect(&mut self, x: f32, y: f32, width: f32, height: f32) {
        self.0.fill_rect(x, y, width, height);
    }

    pub fn stroke_rect(&mut self, x: f32, y: f32, width: f32, height: f32) {
        self.0.stroke_rect(x, y, width, height);
    }

    pub fn clear_rect(&mut self, x: f32, y: f32, width: f32, height: f32) {
        self.0.clear_rect(x, y, width, height);
    }

    pub fn measure_text(&self, text: &str) -> Result<f32, Error> {
        self.0.measure_text(text).map_err(error)
    }

    pub fn fill_text(&mut self, text: &str, x: f32, y: f32) -> Result<(), Error> {
        self.0.fill_text(text, x, y).map_err(error)
    }

    /// Draws part of another painting, never of this one.
    #[allow(clippy::too_many_arguments)]
    pub fn draw(
        &mut self,
        source: &Painting,
        sx: f32,
        sy: f32,
        sw: f32,
        sh: f32,
        x: f32,
        y: f32,
        width: f32,
        height: f32,
    ) {
        self.0
            .draw_painting(&source.0, [sx, sy, sw, sh], [x, y, width, height]);
    }

    pub fn put_pixels(
        &mut self,
        data: &[u8],
        width: u32,
        height: u32,
        x: i32,
        y: i32,
    ) -> Result<(), Error> {
        self.0.put_pixels(data, width, height, x, y).map_err(error)
    }

    pub fn pixels(&self) -> Vec<u8> {
        self.0.pixels()
    }
}
