//! Painting pictures, for textures a game makes itself: the ground from a map,
//! signs, a radar. It works as the browser's 2D canvas does, with the same
//! names, and paints the same pixels in every build.
//!
//! As on a canvas, points are placed by the transform in force when they are
//! added to a path, line widths are scaled by the transform in force when the
//! path is stroked, and shadows are in pixels whatever the transform.

use crate::color::parse_css;
use crate::ui::LoadedFont;
use std::rc::Rc;
use tiny_skia::{
    BlendMode, Color, FillRule, FilterQuality, GradientStop, LineCap, LineJoin, LinearGradient,
    Mask, Paint, Path, PathBuilder, Pattern, Pixmap, PixmapPaint, Point, RadialGradient, Rect,
    Shader, SpreadMode, Stroke, StrokeDash, Transform,
};

/// The largest side of a painting, which a GPU texture can also take.
pub const MAX_SIDE: u32 = 8192;
const MAX_STOPS: usize = 64;

#[derive(Debug, PartialEq, Eq)]
pub struct PaintError(pub &'static str);

impl std::fmt::Display for PaintError {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str(self.0)
    }
}

impl std::error::Error for PaintError {}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Align {
    Left,
    Center,
    Right,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Baseline {
    Alphabetic,
    Top,
    Middle,
    Bottom,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Cap {
    Butt,
    Round,
    Square,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Join {
    Miter,
    Round,
    Bevel,
}

#[derive(Clone)]
enum Style {
    Color([f32; 4]),
    /// `circles` is empty for a straight gradient from `from` to `to`.
    Gradient {
        from: [f32; 2],
        to: [f32; 2],
        radii: Option<[f32; 2]>,
        stops: Vec<(f32, [f32; 4])>,
    },
}

#[derive(Clone)]
struct State {
    transform: Transform,
    fill: Style,
    stroke: Style,
    width: f32,
    cap: Cap,
    join: Join,
    dash: Vec<f32>,
    shadow: [f32; 4],
    blur: f32,
    offset: [f32; 2],
    clip: Option<Mask>,
    font: Option<Rc<LoadedFont>>,
    size: f32,
    align: Align,
    baseline: Baseline,
}

/// One step of a path, in the painting's pixels.
#[derive(Clone, Copy)]
enum Step {
    Move(Point),
    Line(Point),
    Quad(Point, Point),
    Cubic(Point, Point, Point),
    Close,
}

pub struct Painting {
    pixmap: Pixmap,
    state: State,
    saved: Vec<State>,
    path: Vec<Step>,
    /// Where the path has got to, in pixels.
    at: Option<Point>,
}

fn finite(values: &[f32]) -> bool {
    values.iter().all(|v| v.is_finite())
}

fn color(rgba: [f32; 4]) -> Color {
    let [r, g, b, a] = rgba.map(|c| c.clamp(0.0, 1.0));
    Color::from_rgba(r, g, b, a).unwrap_or(Color::TRANSPARENT)
}

fn css(text: &str) -> Result<[f32; 4], PaintError> {
    parse_css(text).ok_or(PaintError(
        "a color is not one painting knows: use #rrggbb, rgb(), rgba() or hsl()",
    ))
}

fn mapped(transform: Transform, x: f32, y: f32) -> Point {
    let mut point = [Point::from_xy(x, y)];
    transform.map_points(&mut point);
    point[0]
}

/// A path of the steps, with every point passed through `transform`.
fn build(steps: &[Step], transform: Transform) -> Option<Path> {
    let mut path = PathBuilder::new();
    let at = |p: Point| mapped(transform, p.x, p.y);
    for step in steps {
        match *step {
            Step::Move(p) => {
                let p = at(p);
                path.move_to(p.x, p.y);
            }
            Step::Line(p) => {
                let p = at(p);
                path.line_to(p.x, p.y);
            }
            Step::Quad(a, p) => {
                let (a, p) = (at(a), at(p));
                path.quad_to(a.x, a.y, p.x, p.y);
            }
            Step::Cubic(a, b, p) => {
                let (a, b, p) = (at(a), at(b), at(p));
                path.cubic_to(a.x, a.y, b.x, b.y, p.x, p.y);
            }
            Step::Close => path.close(),
        }
    }
    path.finish()
}

impl Style {
    /// `None` where a canvas paints nothing, as for a gradient with no length.
    fn shader(&self, transform: Transform) -> Option<Shader<'static>> {
        let Style::Gradient {
            from,
            to,
            radii,
            stops,
        } = self
        else {
            let Style::Color(rgba) = self else {
                unreachable!()
            };
            return Some(Shader::SolidColor(color(*rgba)));
        };
        let from = Point::from_xy(from[0], from[1]);
        let to = Point::from_xy(to[0], to[1]);
        match radii {
            None => {
                let stops = stops
                    .iter()
                    .map(|&(at, rgba)| GradientStop::new(at, color(rgba)))
                    .collect();
                LinearGradient::new(from, to, stops, SpreadMode::Pad, transform)
            }
            Some([inner, outer]) => {
                // Starts from the middle, so the inner circle's size moves
                // the stops outward.
                let stops = stops
                    .iter()
                    .map(|&(at, rgba)| {
                        let at = (inner + at.clamp(0.0, 1.0) * (outer - inner)) / outer;
                        GradientStop::new(at, color(rgba))
                    })
                    .collect();
                RadialGradient::new(from, 0.0, to, *outer, stops, SpreadMode::Pad, transform)
            }
        }
    }
}

/// Blurs one channel by averaging over `2 * radius + 1`, along rows then down
/// columns, with nothing beyond the edges.
fn box_blur(alpha: &mut [f32], width: usize, height: usize, radius: usize) {
    let mut line = vec![0.0; width.max(height)];
    let share = 1.0 / (2 * radius + 1) as f32;
    let mut pass = |alpha: &mut [f32], count: usize, length: usize, step: usize, next: usize| {
        for i in 0..count {
            let start = i * next;
            for (j, value) in line.iter_mut().enumerate().take(length) {
                *value = alpha[start + j * step];
            }
            let mut sum: f32 = line.iter().take((radius + 1).min(length)).sum();
            for j in 0..length {
                alpha[start + j * step] = sum * share;
                if j + radius + 1 < length {
                    sum += line[j + radius + 1];
                }
                if j >= radius {
                    sum -= line[j - radius];
                }
            }
        }
    };
    pass(alpha, height, width, 1, width);
    pass(alpha, width, height, width, 1);
}

impl Painting {
    pub fn new(width: u32, height: u32) -> Result<Self, PaintError> {
        let pixmap = (width <= MAX_SIDE && height <= MAX_SIDE)
            .then(|| Pixmap::new(width, height))
            .flatten()
            .ok_or(PaintError(
                "a painting is from 1 to 8192 pixels in each direction",
            ))?;
        Ok(Self {
            pixmap,
            state: State {
                transform: Transform::identity(),
                fill: Style::Color([0.0, 0.0, 0.0, 1.0]),
                stroke: Style::Color([0.0, 0.0, 0.0, 1.0]),
                width: 1.0,
                cap: Cap::Butt,
                join: Join::Miter,
                dash: Vec::new(),
                shadow: [0.0; 4],
                blur: 0.0,
                offset: [0.0; 2],
                clip: None,
                font: None,
                size: 10.0,
                align: Align::Left,
                baseline: Baseline::Alphabetic,
            },
            saved: Vec::new(),
            path: Vec::new(),
            at: None,
        })
    }

    pub fn width(&self) -> u32 {
        self.pixmap.width()
    }

    pub fn height(&self) -> u32 {
        self.pixmap.height()
    }

    // ----- state -----------------------------------------------------------

    pub fn save(&mut self) {
        self.saved.push(self.state.clone());
    }

    pub fn restore(&mut self) {
        if let Some(state) = self.saved.pop() {
            self.state = state;
        }
    }

    pub fn set_color(&mut self, stroke: bool, text: &str) -> Result<(), PaintError> {
        let style = Style::Color(css(text)?);
        *self.style(stroke) = style;
        Ok(())
    }

    /// `line` is `x0, y0, x1, y1` for a straight gradient, or
    /// `x0, y0, r0, x1, y1, r1` for one between circles about one middle.
    pub fn set_gradient(
        &mut self,
        stroke: bool,
        line: &[f32],
        offsets: &[f32],
        colors: &[String],
    ) -> Result<(), PaintError> {
        if !finite(line) || !finite(offsets) {
            return Err(PaintError("a gradient's numbers must be finite"));
        }
        if offsets.len() != colors.len() || offsets.len() > MAX_STOPS {
            return Err(PaintError("a gradient takes up to 64 colors, each placed"));
        }
        let mut stops = Vec::new();
        for (&at, text) in offsets.iter().zip(colors) {
            stops.push((at, css(text)?));
        }
        stops.sort_by(|a, b| a.0.total_cmp(&b.0));
        let (from, to, radii) = match *line {
            [x0, y0, x1, y1] => ([x0, y0], [x1, y1], None),
            [x0, y0, r0, x1, y1, r1] if x0 == x1 && y0 == y1 && r0 >= 0.0 && r1 > r0 => {
                ([x0, y0], [x1, y1], Some([r0, r1]))
            }
            _ => {
                return Err(PaintError(
                    "a radial gradient's circles must share a middle, the second the larger",
                ))
            }
        };
        *self.style(stroke) = Style::Gradient {
            from,
            to,
            radii,
            stops,
        };
        Ok(())
    }

    fn style(&mut self, stroke: bool) -> &mut Style {
        if stroke {
            &mut self.state.stroke
        } else {
            &mut self.state.fill
        }
    }

    pub fn set_line(&mut self, width: f32, cap: Cap, join: Join) {
        if width.is_finite() && width > 0.0 {
            self.state.width = width;
        }
        self.state.cap = cap;
        self.state.join = join;
    }

    /// Lengths of dash and gap in turn; none for a solid line.
    pub fn set_dash(&mut self, lengths: &[f32]) {
        if lengths.iter().all(|&v| v.is_finite() && v >= 0.0) {
            // An odd list is gone through twice.
            let times = 1 + lengths.len() % 2;
            self.state.dash = lengths.repeat(times);
        }
    }

    pub fn set_shadow(
        &mut self,
        text: &str,
        blur: f32,
        offset: [f32; 2],
    ) -> Result<(), PaintError> {
        self.state.shadow = css(text)?;
        if blur.is_finite() && blur >= 0.0 {
            self.state.blur = blur.min(256.0);
        }
        if finite(&offset) {
            self.state.offset = offset;
        }
        Ok(())
    }

    pub fn set_font(&mut self, font: Rc<LoadedFont>, size: f32) {
        if size.is_finite() && size > 0.0 {
            self.state.size = size.min(2048.0);
        }
        self.state.font = Some(font);
    }

    pub fn set_text_placing(&mut self, align: Align, baseline: Baseline) {
        self.state.align = align;
        self.state.baseline = baseline;
    }

    // ----- transform -------------------------------------------------------

    pub fn translate(&mut self, x: f32, y: f32) {
        if finite(&[x, y]) {
            self.state.transform = self.state.transform.pre_translate(x, y);
        }
    }

    pub fn scale(&mut self, x: f32, y: f32) {
        if finite(&[x, y]) {
            self.state.transform = self.state.transform.pre_scale(x, y);
        }
    }

    /// Clockwise, in radians.
    pub fn rotate(&mut self, angle: f32) {
        if angle.is_finite() {
            let turn = Transform::from_rotate(angle.to_degrees());
            self.state.transform = self.state.transform.pre_concat(turn);
        }
    }

    /// `[a, b, c, d, e, f]`, as the canvas names them.
    pub fn set_transform(&mut self, [a, b, c, d, e, f]: [f32; 6]) {
        if finite(&[a, b, c, d, e, f]) {
            self.state.transform = Transform::from_row(a, b, c, d, e, f);
        }
    }

    // ----- paths -----------------------------------------------------------

    pub fn begin_path(&mut self) {
        self.path.clear();
        self.at = None;
    }

    pub fn move_to(&mut self, x: f32, y: f32) {
        if finite(&[x, y]) {
            let point = mapped(self.state.transform, x, y);
            self.path.push(Step::Move(point));
            self.at = Some(point);
        }
    }

    pub fn line_to(&mut self, x: f32, y: f32) {
        if finite(&[x, y]) {
            let point = mapped(self.state.transform, x, y);
            self.path.push(match self.at {
                Some(_) => Step::Line(point),
                None => Step::Move(point),
            });
            self.at = Some(point);
        }
    }

    pub fn close_path(&mut self) {
        if self.at.is_some() {
            self.path.push(Step::Close);
        }
    }

    /// Part of a circle, from angle `start` to `end` in radians, joined to the
    /// path by a straight line.
    pub fn arc(&mut self, x: f32, y: f32, radius: f32, start: f32, end: f32, counter: bool) {
        use std::f32::consts::{FRAC_PI_2, TAU};
        if !finite(&[x, y, radius, start, end]) || radius < 0.0 {
            return;
        }
        let way = if counter { -1.0 } else { 1.0 };
        let mut sweep = (end - start) * way;
        sweep = if sweep >= TAU {
            TAU
        } else {
            sweep.rem_euclid(TAU)
        };
        let sweep = sweep * way;
        let on = |angle: f32| (x + radius * angle.cos(), y + radius * angle.sin());
        let (px, py) = on(start);
        self.line_to(px, py);
        // One curve for each quarter turn or less.
        let pieces = (sweep.abs() / FRAC_PI_2).ceil().max(1.0);
        let piece = sweep / pieces;
        let reach = 4.0 / 3.0 * (piece / 4.0).tan() * radius;
        let transform = self.state.transform;
        for i in 0..pieces as u32 {
            let from = start + piece * i as f32;
            let to = from + piece;
            let ((ax, ay), (bx, by)) = (on(from), on(to));
            let first = mapped(transform, ax - reach * from.sin(), ay + reach * from.cos());
            let second = mapped(transform, bx + reach * to.sin(), by - reach * to.cos());
            let last = mapped(transform, bx, by);
            self.path.push(Step::Cubic(first, second, last));
            self.at = Some(last);
        }
    }

    // ----- painting --------------------------------------------------------

    pub fn fill(&mut self) {
        if let Some(path) = build(&self.path, Transform::identity()) {
            self.fill_shape(&path);
        }
    }

    pub fn stroke(&mut self) {
        // The line's width is measured by the transform in force now.
        if let Some(back) = self.state.transform.invert() {
            if let Some(path) = build(&self.path, back) {
                self.stroke_shape(&path);
            }
        }
    }

    /// Paints only inside the path from here on, until restored.
    pub fn clip(&mut self) {
        let Some(path) = build(&self.path, Transform::identity()) else {
            // Nothing is inside an empty path.
            self.state.clip = Mask::new(self.width(), self.height());
            return;
        };
        match &mut self.state.clip {
            Some(mask) => {
                mask.intersect_path(&path, FillRule::Winding, true, Transform::identity());
            }
            None => {
                self.state.clip = Mask::new(self.width(), self.height()).map(|mut mask| {
                    mask.fill_path(&path, FillRule::Winding, true, Transform::identity());
                    mask
                });
            }
        }
    }

    fn rectangle(&self, x: f32, y: f32, width: f32, height: f32) -> Option<[Step; 5]> {
        if !finite(&[x, y, width, height]) || (width == 0.0 && height == 0.0) {
            return None;
        }
        let corner = |x, y| mapped(self.state.transform, x, y);
        Some([
            Step::Move(corner(x, y)),
            Step::Line(corner(x + width, y)),
            Step::Line(corner(x + width, y + height)),
            Step::Line(corner(x, y + height)),
            Step::Close,
        ])
    }

    pub fn fill_rect(&mut self, x: f32, y: f32, width: f32, height: f32) {
        let steps = self.rectangle(x, y, width, height);
        if let Some(path) = steps.and_then(|s| build(&s, Transform::identity())) {
            self.fill_shape(&path);
        }
    }

    pub fn stroke_rect(&mut self, x: f32, y: f32, width: f32, height: f32) {
        let steps = self.rectangle(x, y, width, height);
        if let (Some(steps), Some(back)) = (steps, self.state.transform.invert()) {
            if let Some(path) = build(&steps, back) {
                self.stroke_shape(&path);
            }
        }
    }

    pub fn clear_rect(&mut self, x: f32, y: f32, width: f32, height: f32) {
        let steps = self.rectangle(x, y, width, height);
        if let Some(path) = steps.and_then(|s| build(&s, Transform::identity())) {
            let paint = Paint {
                blend_mode: BlendMode::Clear,
                anti_alias: true,
                ..Paint::default()
            };
            self.pixmap.fill_path(
                &path,
                &paint,
                FillRule::Winding,
                Transform::identity(),
                self.state.clip.as_ref(),
            );
        }
    }

    /// Fills a path already in pixels with the fill style, under its shadow.
    fn fill_shape(&mut self, path: &Path) {
        let Some(shader) = self.state.fill.shader(self.state.transform) else {
            return;
        };
        let paint = Paint {
            shader,
            anti_alias: true,
            ..Paint::default()
        };
        self.fill_with(path, &paint);
    }

    fn fill_with(&mut self, path: &Path, paint: &Paint) {
        let bounds = path.bounds();
        self.shadow(bounds, 0.0, |layer, shift| {
            layer.fill_path(path, paint, FillRule::Winding, shift, None);
        });
        self.pixmap.fill_path(
            path,
            paint,
            FillRule::Winding,
            Transform::identity(),
            self.state.clip.as_ref(),
        );
    }

    /// Strokes a path given in the units of the current transform.
    fn stroke_shape(&mut self, path: &Path) {
        let transform = self.state.transform;
        // The gradient is in the same units as the path.
        let Some(shader) = self.state.stroke.shader(Transform::identity()) else {
            return;
        };
        let paint = Paint {
            shader,
            anti_alias: true,
            ..Paint::default()
        };
        let stroke = Stroke {
            width: self.state.width,
            miter_limit: 10.0,
            line_cap: match self.state.cap {
                Cap::Butt => LineCap::Butt,
                Cap::Round => LineCap::Round,
                Cap::Square => LineCap::Square,
            },
            line_join: match self.state.join {
                Join::Miter => LineJoin::Miter,
                Join::Round => LineJoin::Round,
                Join::Bevel => LineJoin::Bevel,
            },
            dash: StrokeDash::new(self.state.dash.clone(), 0.0),
        };
        if let Some(bounds) = path.bounds().transform(transform) {
            // How far the line can reach past its path, in pixels.
            let scale = [transform.sx, transform.ky, transform.kx, transform.sy]
                .map(f32::abs)
                .into_iter()
                .sum::<f32>();
            let reach = self.state.width * scale;
            self.shadow(bounds, reach, |layer, shift| {
                layer.stroke_path(path, &paint, &stroke, transform.post_concat(shift), None);
            });
        }
        self.pixmap
            .stroke_path(path, &paint, &stroke, transform, self.state.clip.as_ref());
    }

    /// Paints the shadow of what `draw` draws within `bounds` grown by `reach`.
    fn shadow(&mut self, bounds: Rect, reach: f32, draw: impl FnOnce(&mut Pixmap, Transform)) {
        let State {
            shadow: tint,
            blur,
            offset,
            ..
        } = self.state;
        if tint[3] <= 0.0 || (blur == 0.0 && offset == [0.0; 2]) {
            return;
        }
        // Three passes of a box blur come close to the canvas's soft edge,
        // whose spread is half the blur.
        let sigma = blur / 2.0;
        let radius = (((4.0 * sigma * sigma + 1.0).sqrt() - 1.0) / 2.0).round() as usize;
        let margin = (3 * radius) as f32 + 2.0;
        // Only what could land on the painting once offset.
        let left = (bounds.left() - reach - margin)
            .max(-margin - offset[0])
            .floor();
        let top = (bounds.top() - reach - margin)
            .max(-margin - offset[1])
            .floor();
        let right = (bounds.right() + reach + margin)
            .min(self.width() as f32 + margin - offset[0])
            .ceil();
        let bottom = (bounds.bottom() + reach + margin)
            .min(self.height() as f32 + margin - offset[1])
            .ceil();
        if right <= left || bottom <= top {
            return;
        }
        let (width, height) = ((right - left) as u32, (bottom - top) as u32);
        let Some(mut layer) = Pixmap::new(width, height) else {
            return;
        };
        draw(&mut layer, Transform::from_translate(-left, -top));
        let mut alpha: Vec<f32> = layer
            .pixels()
            .iter()
            .map(|p| f32::from(p.alpha()))
            .collect();
        if radius > 0 {
            for _ in 0..3 {
                box_blur(&mut alpha, width as usize, height as usize, radius);
            }
        }
        for (pixel, alpha) in layer
            .data_mut()
            .as_chunks_mut::<4>()
            .0
            .iter_mut()
            .zip(alpha)
        {
            let a = alpha * tint[3];
            let premultiplied = [tint[0] * a, tint[1] * a, tint[2] * a, a];
            for (byte, value) in pixel.iter_mut().zip(premultiplied) {
                *byte = value.round().clamp(0.0, 255.0) as u8;
            }
        }
        self.pixmap.draw_pixmap(
            (left + offset[0]).round() as i32,
            (top + offset[1]).round() as i32,
            layer.as_ref(),
            &PixmapPaint::default(),
            Transform::identity(),
            self.state.clip.as_ref(),
        );
    }

    // ----- text ------------------------------------------------------------

    /// The width text takes, in the units of the current transform.
    pub fn measure_text(&self, text: &str) -> Result<f32, PaintError> {
        let font = self.font()?;
        let mut width = 0.0;
        let mut previous = None;
        for c in text.chars() {
            if let Some(before) = previous {
                width += font
                    .horizontal_kern(before, c, self.state.size)
                    .unwrap_or(0.0);
            }
            width += font.metrics(c, self.state.size).advance_width;
            previous = Some(c);
        }
        Ok(width)
    }

    fn font(&self) -> Result<Rc<LoadedFont>, PaintError> {
        self.state
            .font
            .clone()
            .ok_or(PaintError("painting text needs a font: set one first"))
    }

    /// Fills one line of text, placed about `x, y` as aligned.
    pub fn fill_text(&mut self, text: &str, x: f32, y: f32) -> Result<(), PaintError> {
        let font = self.font()?;
        let width = self.measure_text(text)?;
        if !finite(&[x, y]) {
            return Ok(());
        }
        let face = ttf_parser::Face::parse(&font.bytes, 0)
            .map_err(|_| PaintError("the font's outlines cannot be read"))?;
        let size = self.state.size;
        let unit = size / f32::from(face.units_per_em());
        let up = f32::from(face.ascender());
        let down = -f32::from(face.descender());
        // The em square, split as the font splits its height.
        let above = size * up / (up + down).max(1.0);
        let baseline = y + match self.state.baseline {
            Baseline::Alphabetic => 0.0,
            Baseline::Top => above,
            Baseline::Middle => above - size / 2.0,
            Baseline::Bottom => above - size,
        };
        let mut pen = x - match self.state.align {
            Align::Left => 0.0,
            Align::Center => width / 2.0,
            Align::Right => width,
        };
        let mut letters = Letters {
            steps: Vec::new(),
            place: Transform::identity(),
        };
        let mut previous = None;
        for c in text.chars() {
            if let Some(before) = previous {
                pen += font.horizontal_kern(before, c, size).unwrap_or(0.0);
            }
            // Outlines count up from the baseline.
            letters.place = self
                .state
                .transform
                .pre_translate(pen, baseline)
                .pre_scale(unit, -unit);
            face.outline_glyph(face.glyph_index(c).unwrap_or_default(), &mut letters);
            pen += font.metrics(c, size).advance_width;
            previous = Some(c);
        }
        if let Some(path) = build(&letters.steps, Transform::identity()) {
            self.fill_shape(&path);
        }
        Ok(())
    }

    // ----- pictures --------------------------------------------------------

    /// Draws the part `from` (`x, y, width, height`) of another painting over
    /// the rectangle `to`.
    pub fn draw_painting(&mut self, source: &Painting, from: [f32; 4], to: [f32; 4]) {
        if !finite(&from) || !finite(&to) || from[2] <= 0.0 || from[3] <= 0.0 {
            return;
        }
        let (sx, sy) = (to[2] / from[2], to[3] / from[3]);
        // Cut out first, so scaling takes nothing from beside the part.
        let (left, top) = (from[0].floor().max(0.0), from[1].floor().max(0.0));
        let right = (from[0] + from[2]).ceil().min(source.width() as f32);
        let bottom = (from[1] + from[3]).ceil().min(source.height() as f32);
        let Some(part) =
            tiny_skia::IntRect::from_ltrb(left as i32, top as i32, right as i32, bottom as i32)
                .and_then(|rect| source.pixmap.as_ref().clone_rect(rect))
        else {
            return;
        };
        let place = self
            .state
            .transform
            .pre_translate(to[0] + (left - from[0]) * sx, to[1] + (top - from[1]) * sy)
            .pre_scale(sx, sy);
        let steps = self.rectangle(to[0], to[1], to[2], to[3]);
        let Some(path) = steps.and_then(|s| build(&s, Transform::identity())) else {
            return;
        };
        let paint = Paint {
            shader: Pattern::new(
                part.as_ref(),
                SpreadMode::Pad,
                FilterQuality::Bilinear,
                1.0,
                place,
            ),
            anti_alias: true,
            ..Paint::default()
        };
        self.fill_with(&path, &paint);
    }

    /// Replaces pixels with RGBA ones, not premultiplied, ignoring the
    /// transform and the clip.
    pub fn put_pixels(
        &mut self,
        data: &[u8],
        width: u32,
        height: u32,
        x: i32,
        y: i32,
    ) -> Result<(), PaintError> {
        if data.len() as u64 != u64::from(width) * u64::from(height) * 4 {
            return Err(PaintError("pixels are four bytes each, width by height"));
        }
        let (across, down) = (i64::from(self.width()), i64::from(self.height()));
        let target = self.pixmap.pixels_mut();
        for (i, rgba) in data.as_chunks::<4>().0.iter().enumerate() {
            let at = i64::from(x) + (i as u64 % u64::from(width.max(1))) as i64;
            let line = i64::from(y) + (i as u64 / u64::from(width.max(1))) as i64;
            if (0..across).contains(&at) && (0..down).contains(&line) {
                let color = tiny_skia::ColorU8::from_rgba(rgba[0], rgba[1], rgba[2], rgba[3]);
                target[(line * across + at) as usize] = color.premultiply();
            }
        }
        Ok(())
    }

    /// The picture as RGBA, not premultiplied, top row first.
    pub fn pixels(&self) -> Vec<u8> {
        self.pixmap
            .pixels()
            .iter()
            .flat_map(|p| {
                let c = p.demultiply();
                [c.red(), c.green(), c.blue(), c.alpha()]
            })
            .collect()
    }
}

/// Gathers glyph outlines as path steps in the painting's pixels.
struct Letters {
    steps: Vec<Step>,
    place: Transform,
}

impl ttf_parser::OutlineBuilder for Letters {
    fn move_to(&mut self, x: f32, y: f32) {
        self.steps.push(Step::Move(mapped(self.place, x, y)));
    }

    fn line_to(&mut self, x: f32, y: f32) {
        self.steps.push(Step::Line(mapped(self.place, x, y)));
    }

    fn quad_to(&mut self, x1: f32, y1: f32, x: f32, y: f32) {
        let control = mapped(self.place, x1, y1);
        self.steps
            .push(Step::Quad(control, mapped(self.place, x, y)));
    }

    fn curve_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32) {
        let first = mapped(self.place, x1, y1);
        let second = mapped(self.place, x2, y2);
        self.steps
            .push(Step::Cubic(first, second, mapped(self.place, x, y)));
    }

    fn close(&mut self) {
        self.steps.push(Step::Close);
    }
}

#[cfg(test)]
mod tests;
