//! Bindings for the parts of the core that need no engine: colors, headings,
//! random numbers, flat shapes, the mesh builder and the menu cursor.
//!
//! Points cross as flat `x, z` pairs. Several outlines cross as all their
//! points followed, separately, by how many each one has.

use bruin_core::color;
use bruin_core::glam::{DVec2, DVec3};
use bruin_core::input;
use bruin_core::math;
use bruin_core::mesh_builder;
use bruin_core::outline;
use wasm_bindgen::prelude::*;

use crate::error;

fn points(flat: &[f64]) -> Vec<DVec2> {
    flat.as_chunks::<2>()
        .0
        .iter()
        .map(|&p| DVec2::from_array(p))
        .collect()
}

fn outlines(flat: &[f64], lengths: &[u32]) -> Vec<Vec<DVec2>> {
    let mut rest = points(flat);
    lengths
        .iter()
        .map(|&length| {
            let tail = rest.split_off((length as usize).min(rest.len()));
            std::mem::replace(&mut rest, tail)
        })
        .collect()
}

fn vector(v: &[f64]) -> DVec3 {
    let at = |i| v.get(i).copied().unwrap_or(0.0);
    DVec3::new(at(0), at(1), at(2))
}

// ----- colors and numbers --------------------------------------------------

/// sRGB components of `"#rgb"` or `"#rrggbb"`, or nothing.
#[wasm_bindgen]
pub fn parse_hex_color(text: &str) -> Option<Vec<f64>> {
    color::parse_hex(text).map(Vec::from)
}

/// sRGB components of `0xrrggbb`.
#[wasm_bindgen]
pub fn color_from_number(value: f64) -> Vec<f64> {
    color::from_hex(math::seed_from(value)).to_vec()
}

#[wasm_bindgen]
pub fn heading(dx: f64, dz: f64) -> f64 {
    math::heading(dx, dz)
}

#[wasm_bindgen]
pub fn turn_between(a: f64, b: f64) -> f64 {
    math::turn_between(a, b)
}

#[wasm_bindgen]
pub fn turn_toward(from: f64, to: f64, step: f64) -> f64 {
    math::turn_toward(from, to, step)
}

#[wasm_bindgen]
pub struct Random(math::Random);

#[wasm_bindgen]
impl Random {
    #[wasm_bindgen(constructor)]
    pub fn new(seed: f64) -> Random {
        Random(math::Random::new(math::seed_from(seed)))
    }

    pub fn next_unit(&mut self) -> f64 {
        self.0.next_unit()
    }
}

// ----- flat shapes ---------------------------------------------------------

#[wasm_bindgen]
pub fn inside_polygon(polygon: &[f64], x: f64, z: f64) -> bool {
    outline::inside(&points(polygon), DVec2::new(x, z))
}

/// `[min x, min z, max x, max z]`
#[wasm_bindgen]
pub fn polygon_bounds(polygon: &[f64]) -> Vec<f64> {
    let b = outline::bounds(&points(polygon));
    [b.min.to_array(), b.max.to_array()].concat()
}

#[wasm_bindgen]
pub fn polygon_area(polygon: &[f64]) -> f64 {
    outline::area(&points(polygon))
}

#[wasm_bindgen]
pub fn average_point(of: &[f64]) -> Vec<f64> {
    outline::average(&points(of)).to_array().to_vec()
}

#[wasm_bindgen]
pub fn segment_distance(x: f64, z: f64, ax: f64, az: f64, bx: f64, bz: f64) -> f64 {
    outline::segment_distance(DVec2::new(x, z), DVec2::new(ax, az), DVec2::new(bx, bz))
}

#[wasm_bindgen]
pub fn line_distance(line: &[f64], x: f64, z: f64, closed: bool) -> f64 {
    outline::line_distance(&points(line), DVec2::new(x, z), closed)
}

#[wasm_bindgen]
pub fn points_along(line: &[f64], spacing: f64) -> Result<Vec<f64>, JsError> {
    let found = outline::along(&points(line), spacing)
        .ok_or_else(|| error("The spacing along a line must be positive"))?;
    Ok(found.iter().flat_map(|p| p.to_array()).collect())
}

/// `[x, z, axis x, axis z, half length, half width]`
#[wasm_bindgen]
pub fn oriented_box(polygon: &[f64]) -> Vec<f64> {
    let b = outline::oriented_box(&points(polygon));
    vec![
        b.center.x,
        b.center.y,
        b.axis.x,
        b.axis.y,
        b.half_length,
        b.half_width,
    ]
}

/// The kept lines, each as its number of points followed by them. `keep(x, z)`
/// is asked about the middle of every piece, and what it throws is passed on.
#[wasm_bindgen]
pub fn trim_outline(
    polygon: &[f64],
    cutters: &[f64],
    cutter_lengths: &[u32],
    keep: &js_sys::Function,
) -> Result<Vec<f64>, JsValue> {
    let mut thrown = None;
    let lines = outline::trim(
        &points(polygon),
        &outlines(cutters, cutter_lengths),
        |middle| {
            if thrown.is_some() {
                return false;
            }
            match keep.call2(&JsValue::NULL, &middle.x.into(), &middle.y.into()) {
                Ok(answer) => answer.is_truthy(),
                Err(error) => {
                    thrown = Some(error);
                    false
                }
            }
        },
    );
    if let Some(error) = thrown {
        return Err(error);
    }
    let mut out = Vec::new();
    for line in lines {
        out.push(line.len() as f64);
        out.extend(line.iter().flat_map(|p| p.to_array()));
    }
    Ok(out)
}

/// Polygons kept on this side, so that asking about many points is quick.
#[wasm_bindgen]
pub struct PolygonSet(outline::PolygonSet);

#[wasm_bindgen]
impl PolygonSet {
    #[wasm_bindgen(constructor)]
    pub fn new(flat: &[f64], lengths: &[u32]) -> PolygonSet {
        PolygonSet(outline::PolygonSet::new(outlines(flat, lengths)))
    }

    pub fn contains(&self, x: f64, z: f64) -> bool {
        self.0.contains(DVec2::new(x, z))
    }
}

/// Lines kept on this side. `radii` has one for each, or is empty.
#[wasm_bindgen]
pub struct LineSet(outline::LineSet);

#[wasm_bindgen]
impl LineSet {
    #[wasm_bindgen(constructor)]
    pub fn new(flat: &[f64], lengths: &[u32], radii: &[f64], closed: bool) -> LineSet {
        let lines = outlines(flat, lengths)
            .into_iter()
            .enumerate()
            .map(|(i, line)| (line, radii.get(i).copied().unwrap_or(0.0)));
        LineSet(outline::LineSet::new(lines, closed))
    }

    pub fn distance(&self, x: f64, z: f64) -> f64 {
        self.0.distance(DVec2::new(x, z))
    }
}

// ----- mesh builder --------------------------------------------------------

/// Colors are sRGB triples and positions `x, y, z` triples.
#[wasm_bindgen]
#[derive(Default)]
pub struct MeshBuilder(pub(crate) mesh_builder::MeshBuilder);

#[wasm_bindgen]
impl MeshBuilder {
    #[wasm_bindgen(constructor)]
    pub fn new() -> MeshBuilder {
        MeshBuilder::default()
    }

    pub fn face(&mut self, corners: &[f64], color: &[f64], bend: f64) -> Result<(), JsError> {
        let corners: Vec<DVec3> = corners
            .as_chunks::<3>()
            .0
            .iter()
            .map(|&p| DVec3::from_array(p))
            .collect();
        if !self.0.face(&corners, vector(color), bend) {
            return Err(error("A face needs at least three corners"));
        }
        Ok(())
    }

    pub fn cuboid(&mut self, center: &[f64], size: &[f64], color: &[f64], yaw: f64, bend: f64) {
        self.0
            .cuboid(vector(center), vector(size), vector(color), yaw, bend);
    }

    #[allow(clippy::too_many_arguments)]
    pub fn rod(
        &mut self,
        from: &[f64],
        to: &[f64],
        from_radius: f64,
        to_radius: f64,
        color: &[f64],
        segments: u32,
        bend: f64,
    ) {
        self.0.rod(
            vector(from),
            vector(to),
            from_radius,
            to_radius,
            vector(color),
            segments,
            bend,
        );
    }

    pub fn blob(
        &mut self,
        center: &[f64],
        radii: &[f64],
        color: &[f64],
        bend: f64,
        seed: f64,
        lumps: f64,
    ) {
        self.0.blob(
            vector(center),
            vector(radii),
            vector(color),
            bend,
            math::seed_from(seed),
            lumps,
        );
    }

    pub fn positions(&self) -> Vec<f32> {
        self.0.positions.clone()
    }

    pub fn normals(&self) -> Vec<f32> {
        self.0.normals.clone()
    }

    pub fn colors(&self) -> Vec<f32> {
        self.0.colors.clone()
    }

    pub fn indices(&self) -> Vec<u32> {
        self.0.indices.clone()
    }
}

// ----- menus ---------------------------------------------------------------

#[wasm_bindgen]
#[derive(Default)]
pub struct MenuCursor(input::MenuCursor);

#[wasm_bindgen]
impl MenuCursor {
    #[wasm_bindgen(constructor)]
    pub fn new() -> MenuCursor {
        MenuCursor::default()
    }

    pub fn flick(&mut self, y: f64) -> i32 {
        self.0.flick(y)
    }
}

#[wasm_bindgen]
pub fn menu_key_step(code: &str) -> i32 {
    input::MenuCursor::key_step(code)
}

/// The item to focus, or -1 with none. A `focused` below 0 is nothing focused.
#[wasm_bindgen]
pub fn menu_next(focused: i32, step: i32, count: u32) -> i32 {
    let focused = usize::try_from(focused).ok();
    input::MenuCursor::next(focused, step, count as usize).map_or(-1, |i| i as i32)
}
