//! The interface drawn over the 3D view: boxes, images and text, gathered each
//! frame into one list of quads that any renderer can draw with one shader.
//!
//! Positions are in logical pixels from the top left. [`Ui::set_scale`] says how
//! many device pixels each is, so that text is rasterized sharp. Glyphs are kept
//! in an atlas, which the renderer uploads when [`Ui::atlas_version`] changes.
//!
//! Each quad is [`FLOATS_PER_ITEM`] numbers: its rectangle (x, y, width,
//! height), its texture rectangle (two corners), a color, a second color, and
//! `[corner radius, extra, 0, kind]`. See `ui.frag` for what the kinds draw.

mod menu;
pub use menu::{Document, MenuError, MenuEvent, MenuInput, NodeChange};

use crate::arena::Arena;
use std::collections::HashMap;
use std::fmt;
use std::rc::Rc;

pub const FLOATS_PER_ITEM: usize = 20;
pub const ATLAS_SIZE: usize = 1024;
/// Kinds of quad: a filled box, whose `extra` is the gradient's angle; a border,
/// whose `extra` is its width; a soft shadow, whose `extra` is its blur; part of
/// an image, whose `extra` is how far it is turned; and a glyph from the atlas.
const FILL: f32 = 0.0;
const RING: f32 = 1.0;
const SHADOW: f32 = 2.0;
const IMAGE: f32 = 3.0;
const GLYPH: f32 = 4.0;
/// So that a runaway loop cannot take all memory.
const MAX_ITEMS: usize = 100_000;
const MAX_TEXT: usize = 20_000;

/// sRGB color with alpha, each from 0 to 1.
pub type Color = [f32; 4];

#[derive(Debug, PartialEq, Eq)]
pub struct UiError(pub &'static str);

impl fmt::Display for UiError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.0)
    }
}

impl std::error::Error for UiError {}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Shadow {
    pub color: Color,
    /// How far it softens.
    pub blur: f32,
    pub x: f32,
    pub y: f32,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct BoxStyle {
    pub color: Color,
    /// A color to blend to, and the way: 0 is downward, a quarter turn rightward.
    pub gradient: Option<(Color, f32)>,
    pub radius: f32,
    /// Width and color, drawn inside the edge.
    pub border: Option<(f32, Color)>,
    pub shadow: Option<Shadow>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Align {
    #[default]
    Left,
    Center,
    Right,
}

#[derive(Clone, Copy, Debug)]
pub struct TextStyle {
    pub font: u32,
    pub size: f32,
    pub color: Color,
    pub align: Align,
    /// Lines are broken between words to fit in this.
    pub max_width: Option<f32>,
    /// As a multiple of the size.
    pub line_height: f32,
    /// Its `blur` is not used.
    pub shadow: Option<Shadow>,
}

/// Quads that can be drawn together.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Batch {
    /// The image its images come from, if it has any.
    pub texture: Option<u32>,
    pub first: u32,
    pub count: u32,
}

/// A glyph's place in the atlas, and from the pen on the baseline.
#[derive(Clone, Copy)]
struct Glyph {
    x: usize,
    y: usize,
    width: usize,
    height: usize,
    left: f32,
    top: f32,
}

/// A line of text as measured: its characters with where each begins.
struct Line {
    glyphs: Vec<(char, f32)>,
    width: f32,
}

pub struct Ui {
    items: Vec<f32>,
    batches: Vec<Batch>,
    fonts: Arena<Rc<LoadedFont>>,
    /// By font, character and size in quarter pixels.
    glyphs: HashMap<(u32, char, u32), Glyph>,
    atlas: Vec<u8>,
    version: u32,
    /// Where the next glyph goes, and how tall its row is.
    cursor: (usize, usize),
    row: usize,
    full: bool,
    scale: f32,
    menus: Arena<menu::Menu>,
    /// The menus showing, bottom first.
    shown: Vec<u32>,
    /// The stick, across and up and down.
    cursors: [crate::input::MenuCursor; 2],
    over_button: bool,
}

/// A font as it is read for measuring and rasterizing, with the file it came
/// from, which painting needs for the letters' outlines.
pub struct LoadedFont {
    raster: fontdue::Font,
    pub bytes: Vec<u8>,
}

impl std::ops::Deref for LoadedFont {
    type Target = fontdue::Font;

    fn deref(&self) -> &fontdue::Font {
        &self.raster
    }
}

impl Default for Ui {
    fn default() -> Self {
        Self {
            items: Vec::new(),
            batches: Vec::new(),
            fonts: Arena::default(),
            glyphs: HashMap::new(),
            atlas: vec![0; ATLAS_SIZE * ATLAS_SIZE],
            version: 1,
            cursor: (1, 1),
            row: 0,
            full: false,
            scale: 1.0,
            menus: Arena::default(),
            shown: Vec::new(),
            cursors: Default::default(),
            over_button: false,
        }
    }
}

fn finite(values: &[f32]) -> Result<(), UiError> {
    if values.iter().all(|v| v.is_finite()) {
        Ok(())
    } else {
        Err(UiError("interface sizes and colors must be finite"))
    }
}

fn checked(rect: Rect) -> Result<Rect, UiError> {
    finite(&[rect.x, rect.y, rect.width, rect.height])?;
    Ok(Rect {
        width: rect.width.max(0.0),
        height: rect.height.max(0.0),
        ..rect
    })
}

impl Ui {
    /// Device pixels to a logical one.
    pub fn set_scale(&mut self, scale: f32) {
        if scale.is_finite() && scale > 0.0 {
            self.scale = scale.clamp(0.25, 8.0);
        }
    }

    pub fn scale(&self) -> f32 {
        self.scale
    }

    pub fn add_font(&mut self, bytes: &[u8]) -> Result<u32, UiError> {
        let font = fontdue::Font::from_bytes(bytes, fontdue::FontSettings::default())
            .map_err(|_| UiError("this is not a font the engine can read (TTF or OTF)"))?;
        Ok(self.fonts.insert(Rc::new(LoadedFont {
            raster: font,
            bytes: bytes.to_vec(),
        })))
    }

    /// A loaded font, to paint with. It stays usable if removed from here.
    pub fn font(&self, id: u32) -> Option<Rc<LoadedFont>> {
        self.fonts.get(id).cloned()
    }

    pub fn remove_font(&mut self, id: u32) -> Result<(), UiError> {
        self.fonts
            .remove(id)
            .ok_or(UiError("the font does not exist (was it destroyed?)"))?;
        self.glyphs.retain(|key, _| key.0 != id);
        Ok(())
    }

    pub fn items(&self) -> &[f32] {
        &self.items
    }

    pub fn batches(&self) -> &[Batch] {
        &self.batches
    }

    /// One byte a pixel, [`ATLAS_SIZE`] square.
    pub fn atlas(&self) -> &[u8] {
        &self.atlas
    }

    pub fn atlas_version(&self) -> u32 {
        self.version
    }

    /// Forgets what has been drawn, once it is on screen.
    pub fn clear(&mut self) {
        self.items.clear();
        self.batches.clear();
        if self.full {
            self.glyphs.clear();
            self.atlas.fill(0);
            (self.cursor, self.row, self.full) = ((1, 1), 0, false);
            self.version = self.version.wrapping_add(1);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn push(
        &mut self,
        texture: Option<u32>,
        rect: Rect,
        uv: [f32; 4],
        color: Color,
        second: Color,
        radius: f32,
        extra: f32,
        kind: f32,
    ) {
        if self.items.len() >= MAX_ITEMS * FLOATS_PER_ITEM {
            return;
        }
        let at = (self.items.len() / FLOATS_PER_ITEM) as u32;
        self.items.extend([rect.x, rect.y, rect.width, rect.height]);
        self.items.extend(uv);
        self.items.extend(color);
        self.items.extend(second);
        self.items.extend([radius, extra, 0.0, kind]);
        // Anything but an image can join any batch, since it samples no image.
        match self.batches.last_mut() {
            Some(batch)
                if texture.is_none() || batch.texture.is_none_or(|t| Some(t) == texture) =>
            {
                batch.texture = batch.texture.or(texture);
                batch.count += 1;
            }
            _ => self.batches.push(Batch {
                texture,
                first: at,
                count: 1,
            }),
        }
    }

    /// Draws a box, with its shadow below it and its border on it.
    pub fn rect(&mut self, rect: Rect, style: &BoxStyle) -> Result<(), UiError> {
        let rect = checked(rect)?;
        let (end, angle) = style.gradient.unwrap_or((style.color, 0.0));
        finite(&style.color)?;
        finite(&end)?;
        finite(&[style.radius, angle])?;
        let radius = style.radius.clamp(0.0, rect.width.min(rect.height) / 2.0);
        if let Some(shadow) = style.shadow {
            finite(&shadow.color)?;
            finite(&[shadow.blur, shadow.x, shadow.y])?;
            let blur = shadow.blur.max(0.0);
            let spread = Rect {
                x: rect.x + shadow.x - blur,
                y: rect.y + shadow.y - blur,
                width: rect.width + blur * 2.0,
                height: rect.height + blur * 2.0,
            };
            self.push(
                None,
                spread,
                [0.0; 4],
                shadow.color,
                shadow.color,
                radius,
                blur,
                SHADOW,
            );
        }
        if style.color[3] > 0.0 || end[3] > 0.0 {
            self.push(None, rect, [0.0; 4], style.color, end, radius, angle, FILL);
        }
        if let Some((width, color)) = style.border {
            finite(&[width])?;
            finite(&color)?;
            if width > 0.0 {
                self.push(None, rect, [0.0; 4], color, color, radius, width, RING);
            }
        }
        Ok(())
    }

    /// Draws a texture, or the part of it from `uv`'s first corner to its
    /// second, tinted and with rounded corners, turned `angle` radians
    /// clockwise about its middle.
    pub fn image(
        &mut self,
        texture: u32,
        rect: Rect,
        uv: [f32; 4],
        tint: Color,
        radius: f32,
        angle: f32,
    ) -> Result<(), UiError> {
        let rect = checked(rect)?;
        finite(&uv)?;
        finite(&tint)?;
        finite(&[radius, angle])?;
        let radius = radius.clamp(0.0, rect.width.min(rect.height) / 2.0);
        self.push(Some(texture), rect, uv, tint, tint, radius, angle, IMAGE);
        Ok(())
    }

    /// Breaks text into lines, in device pixels.
    fn lines(&self, text: &str, style: &TextStyle) -> Result<(Vec<Line>, f32), UiError> {
        let font = self
            .fonts
            .get(style.font)
            .ok_or(UiError("the font does not exist (was it destroyed?)"))?;
        finite(&[style.size, style.line_height])?;
        finite(&style.color)?;
        finite(&[style.max_width.unwrap_or(0.0)])?;
        if text.len() > MAX_TEXT {
            return Err(UiError("that is too much text to draw at once"));
        }
        let size = (style.size * self.scale).clamp(1.0, 400.0);
        let limit = style.max_width.map_or(f32::INFINITY, |w| w * self.scale);

        let place = |word: &str, line: &mut Line| {
            let mut previous = line.glyphs.last().map(|g| g.0);
            for c in word.chars() {
                if let Some(before) = previous {
                    line.width += font.horizontal_kern(before, c, size).unwrap_or(0.0);
                }
                line.glyphs.push((c, line.width));
                line.width += font.metrics(c, size).advance_width;
                previous = Some(c);
            }
        };
        let empty = || Line {
            glyphs: Vec::new(),
            width: 0.0,
        };
        let mut lines = Vec::new();
        for paragraph in text.split('\n') {
            let mut line = empty();
            for word in paragraph.split_inclusive(' ') {
                let mut longer = Line {
                    glyphs: line.glyphs.clone(),
                    width: line.width,
                };
                place(word.trim_end_matches(' '), &mut longer);
                // A word too long for any line is left to stick out.
                if longer.width > limit && !line.glyphs.is_empty() {
                    lines.push(line);
                    line = empty();
                }
                place(word, &mut line);
            }
            lines.push(line);
        }
        // Spaces at the end of a line do not count toward its width.
        for line in &mut lines {
            while line.glyphs.last().is_some_and(|g| g.0 == ' ') {
                line.width = line.glyphs.pop().map_or(line.width, |g| g.1);
            }
        }
        Ok((lines, size))
    }

    /// The width and height text takes, in logical pixels.
    pub fn measure(&self, text: &str, style: &TextStyle) -> Result<(f32, f32), UiError> {
        let (lines, size) = self.lines(text, style)?;
        let width = lines.iter().fold(0.0f32, |w, l| w.max(l.width));
        let height = lines.len() as f32 * size * style.line_height;
        Ok((width / self.scale, height / self.scale))
    }

    fn glyph(&mut self, font: u32, c: char, size: f32) -> Option<Glyph> {
        let quarters = (size * 4.0).round() as u32;
        if let Some(&glyph) = self.glyphs.get(&(font, c, quarters)) {
            return Some(glyph);
        }
        let (metrics, bitmap) = self.fonts.get(font)?.rasterize(c, quarters as f32 / 4.0);
        let (width, height) = (metrics.width, metrics.height);
        if self.cursor.0 + width + 1 > ATLAS_SIZE {
            self.cursor = (1, self.cursor.1 + self.row + 1);
            self.row = 0;
        }
        if width + 2 > ATLAS_SIZE || self.cursor.1 + height + 1 > ATLAS_SIZE {
            // Emptied after this frame, whose glyphs are still in use.
            self.full = true;
            return None;
        }
        let (x, y) = self.cursor;
        if width > 0 {
            for (row, pixels) in bitmap.chunks(width).enumerate() {
                let at = (y + row) * ATLAS_SIZE + x;
                self.atlas[at..at + width].copy_from_slice(pixels);
            }
            self.version = self.version.wrapping_add(1);
        }
        self.cursor.0 += width + 1;
        self.row = self.row.max(height);
        let glyph = Glyph {
            x,
            y,
            width,
            height,
            left: metrics.xmin as f32,
            top: metrics.ymin as f32 + height as f32,
        };
        self.glyphs.insert((font, c, quarters), glyph);
        Some(glyph)
    }

    /// Draws text whose first line starts at `y`. `x` is its left edge, middle
    /// or right edge, as the style aligns it. Returns its width and height.
    pub fn text(
        &mut self,
        text: &str,
        x: f32,
        y: f32,
        style: &TextStyle,
    ) -> Result<(f32, f32), UiError> {
        finite(&[x, y])?;
        if let Some(shadow) = style.shadow {
            finite(&shadow.color)?;
            finite(&[shadow.x, shadow.y])?;
        }
        let (lines, size) = self.lines(text, style)?;
        let metrics = self
            .fonts
            .get(style.font)
            .and_then(|f| f.horizontal_line_metrics(size));
        let (ascent, descent) =
            metrics.map_or((size * 0.8, -size * 0.2), |m| (m.ascent, m.descent));
        let scale = self.scale;
        let line_height = size * style.line_height;
        let above = (line_height - (ascent - descent)) / 2.0 + ascent;
        let width = lines.iter().fold(0.0f32, |w, l| w.max(l.width));
        let height = lines.len() as f32 * line_height;

        // All of the shadow goes beneath all of the text.
        let passes = style
            .shadow
            .map(|s| (s.x * scale, s.y * scale, s.color))
            .into_iter()
            .chain([(0.0, 0.0, style.color)]);
        for (across, down, color) in passes {
            for (number, line) in lines.iter().enumerate() {
                let start = x * scale
                    - match style.align {
                        Align::Left => 0.0,
                        Align::Center => line.width / 2.0,
                        Align::Right => line.width,
                    };
                let baseline = (y * scale + number as f32 * line_height + above).round();
                for &(c, offset) in &line.glyphs {
                    let Some(glyph) = self.glyph(style.font, c, size) else {
                        continue;
                    };
                    if glyph.width == 0 {
                        continue;
                    }
                    // On whole device pixels, so that it stays sharp.
                    let left = (start + offset).round() + glyph.left + across;
                    let top = baseline - glyph.top + down;
                    let rect = Rect {
                        x: left / scale,
                        y: top / scale,
                        width: glyph.width as f32 / scale,
                        height: glyph.height as f32 / scale,
                    };
                    let texel = |v: usize| v as f32 / ATLAS_SIZE as f32;
                    let uv = [
                        texel(glyph.x),
                        texel(glyph.y),
                        texel(glyph.x + glyph.width),
                        texel(glyph.y + glyph.height),
                    ];
                    self.push(None, rect, uv, color, color, 0.0, 0.0, GLYPH);
                }
            }
        }
        Ok((width / scale, height / scale))
    }
}

#[cfg(test)]
mod tests;
