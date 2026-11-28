//! Questions about flat shapes, such as a map's footprints, shores and roads,
//! for laying out levels. Points are on the ground as `(x, z)`, in double
//! precision so that large maps stay exact.

use glam::DVec2;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Bounds {
    pub min: DVec2,
    pub max: DVec2,
}

impl Bounds {
    fn contains(&self, p: DVec2) -> bool {
        p.cmpge(self.min).all() && p.cmple(self.max).all()
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct OrientedBox {
    pub center: DVec2,
    /// The direction of the longer side, as a unit vector.
    pub axis: DVec2,
    /// Half the longer side, along `axis`.
    pub half_length: f64,
    /// Half the shorter side.
    pub half_width: f64,
}

/// Each corner with the one before it, closing the loop.
fn sides(polygon: &[DVec2]) -> impl Iterator<Item = (DVec2, DVec2)> + '_ {
    let last = polygon.len().wrapping_sub(1);
    (0..polygon.len()).map(move |i| {
        let before = if i == 0 { last } else { i - 1 };
        (polygon[before], polygon[i])
    })
}

/// Whether a point lies inside a polygon, whichever way round its corners go.
pub fn inside(polygon: &[DVec2], p: DVec2) -> bool {
    let mut within = false;
    for (a, b) in sides(polygon) {
        if (a.y > p.y) != (b.y > p.y) && p.x < a.x + (b.x - a.x) * (p.y - a.y) / (b.y - a.y) {
            within = !within;
        }
    }
    within
}

/// The smallest upright box around some points: inside out if there are none.
pub fn bounds(points: &[DVec2]) -> Bounds {
    let empty = Bounds {
        min: DVec2::INFINITY,
        max: DVec2::NEG_INFINITY,
    };
    points.iter().fold(empty, |b, &p| Bounds {
        min: b.min.min(p),
        max: b.max.max(p),
    })
}

/// The area enclosed, which is never negative.
pub fn area(polygon: &[DVec2]) -> f64 {
    (sides(polygon).map(|(a, b)| a.perp_dot(b)).sum::<f64>() * 0.5).abs()
}

/// The average of some points, or the origin if there are none.
pub fn average(points: &[DVec2]) -> DVec2 {
    points.iter().sum::<DVec2>() / points.len().max(1) as f64
}

pub fn segment_distance(p: DVec2, a: DVec2, b: DVec2) -> f64 {
    let along = b - a;
    let length = along.length_squared();
    let t = (p - a).dot(along) / if length == 0.0 { 1.0 } else { length };
    p.distance(a + along * t.clamp(0.0, 1.0))
}

/// Distance to a line through some points, or with `closed` to the edge of the
/// polygon they make. Infinite if there are fewer than two.
pub fn line_distance(points: &[DVec2], p: DVec2, closed: bool) -> f64 {
    if points.len() < 2 {
        return f64::INFINITY;
    }
    sides(points)
        // The first side joins the last corner back to the first.
        .skip(usize::from(!closed))
        .map(|(a, b)| segment_distance(p, a, b))
        .fold(f64::INFINITY, f64::min)
}

/// The most points `along` will place, so that a tiny spacing cannot exhaust
/// memory.
const MAX_POINTS: usize = 1_000_000;

/// Points `spacing` apart along a line, starting half a space in. `None` if the
/// spacing is not positive.
pub fn along(points: &[DVec2], spacing: f64) -> Option<Vec<DVec2>> {
    if spacing.is_nan() || spacing <= 0.0 {
        return None;
    }
    let mut out = Vec::new();
    let mut next = spacing / 2.0;
    for pair in points.windows(2) {
        let length = pair[0].distance(pair[1]);
        while next < length && out.len() < MAX_POINTS {
            out.push(pair[0] + (pair[1] - pair[0]) * next / length);
            next += spacing;
        }
        next -= length;
    }
    Some(out)
}

/// The smallest rectangle around a polygon that lines up with one of its sides.
pub fn oriented_box(polygon: &[DVec2]) -> OrientedBox {
    let mut best = OrientedBox {
        center: DVec2::ZERO,
        axis: DVec2::X,
        half_length: 0.0,
        half_width: 0.0,
    };
    let mut smallest = f64::INFINITY;
    for i in 0..polygon.len() {
        let side = polygon[(i + 1) % polygon.len()] - polygon[i];
        let length = side.length();
        if length < 1e-6 || length.is_nan() {
            continue;
        }
        let u = side / length;
        // The polygon's extent along this side and across it.
        let turned: Vec<DVec2> = polygon
            .iter()
            .map(|p| DVec2::new(p.dot(u), u.perp_dot(*p)))
            .collect();
        let extent = bounds(&turned);
        let size = extent.max - extent.min;
        // Sides that tie, as opposite ones do, must not be told apart by
        // rounding, which differs between platforms: the first of them wins.
        if size.x * size.y >= smallest * (1.0 - 1e-9) {
            continue;
        }
        smallest = size.x * size.y;
        let middle = (extent.min + extent.max) * 0.5;
        let long = size.x >= size.y;
        best = OrientedBox {
            center: u * middle.x + u.perp() * middle.y,
            axis: if long { u } else { u.perp() },
            half_length: size.max_element() * 0.5,
            half_width: size.min_element() * 0.5,
        };
    }
    best
}

/// How far along `a`→`b`, in `0..=1`, it crosses the segment `c`→`d`.
fn crossing(a: DVec2, b: DVec2, c: DVec2, d: DVec2) -> Option<f64> {
    let (r, s) = (b - a, d - c);
    let turn = r.perp_dot(s);
    if turn.abs() < 1e-9 {
        return None;
    }
    let t = (c - a).perp_dot(s) / turn;
    let u = (c - a).perp_dot(r) / turn;
    ((0.0..=1.0).contains(&t) && (0.0..=1.0).contains(&u)).then_some(t)
}

/// The parts of a polygon's edge for which `keep` is true, as open lines. The
/// edge is cut exactly where it crosses any of `cutters`, and `keep` is asked
/// about the middle of each piece.
pub fn trim(
    polygon: &[DVec2],
    cutters: &[Vec<DVec2>],
    mut keep: impl FnMut(DVec2) -> bool,
) -> Vec<Vec<DVec2>> {
    let mut lines = Vec::new();
    let mut line: Vec<DVec2> = Vec::new();
    let mut finish = |line: &mut Vec<DVec2>| {
        if line.len() > 1 {
            lines.push(std::mem::take(line));
        }
        line.clear();
    };
    for i in 0..polygon.len() {
        let (a, b) = (polygon[i], polygon[(i + 1) % polygon.len()]);
        let mut cuts = vec![0.0, 1.0];
        for cutter in cutters {
            for (c, d) in sides(cutter) {
                cuts.extend(crossing(a, b, c, d));
            }
        }
        cuts.sort_by(f64::total_cmp);
        for pair in cuts.windows(2) {
            let (from, to) = (pair[0], pair[1]);
            if to - from < 1e-6 {
                continue;
            }
            let at = |t: f64| a + (b - a) * t;
            if !keep(at((from + to) * 0.5)) {
                finish(&mut line);
                continue;
            }
            if line.is_empty() {
                line.push(at(from));
            }
            line.push(at(to));
        }
    }
    finish(&mut line);
    lines
}

/// Several polygons prepared for asking about many points.
#[derive(Clone, Debug, Default)]
pub struct PolygonSet {
    polygons: Vec<(Bounds, Vec<DVec2>)>,
}

impl PolygonSet {
    pub fn new(polygons: impl IntoIterator<Item = Vec<DVec2>>) -> Self {
        Self {
            polygons: polygons.into_iter().map(|p| (bounds(&p), p)).collect(),
        }
    }

    /// Whether a point is inside any of them.
    pub fn contains(&self, p: DVec2) -> bool {
        self.polygons
            .iter()
            .any(|(b, polygon)| b.contains(p) && inside(polygon, p))
    }
}

/// Several lines prepared for asking how near they come to many points, such
/// as every road of a map.
#[derive(Clone, Debug, Default)]
pub struct LineSet {
    lines: Vec<(Bounds, f64, Vec<DVec2>)>,
    closed: bool,
}

impl LineSet {
    /// Each line comes with a radius, such as half a road's width, which is
    /// taken off the distance to it. `closed` joins each line's ends.
    pub fn new(lines: impl IntoIterator<Item = (Vec<DVec2>, f64)>, closed: bool) -> Self {
        Self {
            lines: lines
                .into_iter()
                .map(|(line, radius)| (bounds(&line), radius, line))
                .collect(),
            closed,
        }
    }

    /// The least distance to any line, less its radius. Infinite if there are
    /// none.
    pub fn distance(&self, p: DVec2) -> f64 {
        let mut best = f64::INFINITY;
        for (bounds, radius, line) in &self.lines {
            // No part of a line is nearer than the box around it.
            let outside = (bounds.min - p).max(p - bounds.max).max(DVec2::ZERO);
            if outside.length() - radius < best {
                best = best.min(line_distance(line, p, self.closed) - radius);
            }
        }
        best
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn points(list: &[(f64, f64)]) -> Vec<DVec2> {
        list.iter().map(|&(x, z)| DVec2::new(x, z)).collect()
    }

    fn p(x: f64, z: f64) -> DVec2 {
        DVec2::new(x, z)
    }

    fn square() -> Vec<DVec2> {
        points(&[(0.0, 0.0), (10.0, 0.0), (10.0, 10.0), (0.0, 10.0)])
    }

    /// An L shape, which has one corner turning inward.
    fn corner() -> Vec<DVec2> {
        points(&[
            (0.0, 0.0),
            (4.0, 0.0),
            (4.0, 2.0),
            (2.0, 2.0),
            (2.0, 4.0),
            (0.0, 4.0),
        ])
    }

    #[test]
    fn points_are_found_inside_polygons_either_way_round() {
        let mut shape = corner();
        for _ in 0..2 {
            assert!(inside(&shape, p(1.0, 3.0)));
            assert!(inside(&shape, p(3.0, 1.0)));
            assert!(!inside(&shape, p(3.0, 3.0)));
            assert!(!inside(&shape, p(-1.0, 1.0)));
            assert_eq!(area(&shape), 12.0);
            shape.reverse();
        }
        assert!(!inside(&[], p(0.0, 0.0)));
        let set = PolygonSet::new([square(), points(&[(20.0, 0.0), (30.0, 0.0), (25.0, 5.0)])]);
        assert!(set.contains(p(5.0, 5.0)) && set.contains(p(25.0, 2.0)));
        assert!(!set.contains(p(15.0, 5.0)));
    }

    #[test]
    fn bounds_middle_and_distances() {
        let b = bounds(&corner());
        assert_eq!((b.min, b.max), (p(0.0, 0.0), p(4.0, 4.0)));
        assert_eq!(average(&square()), p(5.0, 5.0));
        assert_eq!(average(&[]), DVec2::ZERO);
        assert_eq!(
            segment_distance(p(13.0, 4.0), p(0.0, 0.0), p(10.0, 0.0)),
            5.0
        );
        assert_eq!(segment_distance(p(3.0, 4.0), p(0.0, 0.0), p(0.0, 0.0)), 5.0);
        // The side from the last corner back counts only when closed.
        assert_eq!(line_distance(&square(), p(1.0, 5.0), false), 5.0);
        assert_eq!(line_distance(&square(), p(1.0, 5.0), true), 1.0);
        assert_eq!(
            line_distance(&[p(1.0, 1.0)], p(0.0, 0.0), true),
            f64::INFINITY
        );
    }

    #[test]
    fn points_are_spaced_around_corners() {
        let line = points(&[(0.0, 0.0), (5.0, 0.0), (5.0, 5.0)]);
        assert_eq!(along(&line, 4.0).unwrap(), [p(2.0, 0.0), p(5.0, 1.0)]);
        assert!(along(&line[..1], 1.0).unwrap().is_empty());
        for bad in [0.0, -1.0, f64::NAN] {
            assert!(along(&line, bad).is_none());
        }
    }

    #[test]
    fn the_oriented_box_hugs_a_turned_rectangle() {
        let turn = DVec2::from_angle(0.5);
        let rectangle: Vec<DVec2> = [(-4.0, -1.0), (4.0, -1.0), (4.0, 1.0), (-4.0, 1.0)]
            .map(|(x, z)| p(3.0, 7.0) + turn.rotate(p(x, z)))
            .to_vec();
        let found = oriented_box(&rectangle);
        assert!(found.center.abs_diff_eq(p(3.0, 7.0), 1e-9));
        assert!((found.half_length - 4.0).abs() < 1e-9);
        assert!((found.half_width - 1.0).abs() < 1e-9);
        assert!((found.axis.dot(turn).abs() - 1.0).abs() < 1e-9);
    }

    #[test]
    fn outlines_are_cut_exactly_where_they_cross() {
        let strip = points(&[(4.0, -1.0), (6.0, -1.0), (6.0, 11.0), (4.0, 11.0)]);
        let lines = trim(&square(), std::slice::from_ref(&strip), |m| {
            !inside(&strip, m)
        });
        let length: f64 = lines
            .iter()
            .flat_map(|l| l.windows(2).map(|w| w[0].distance(w[1])))
            .sum();
        assert!((length - 36.0).abs() < 1e-9, "{length}");
        assert!(lines.iter().flatten().any(|&q| q == p(4.0, 0.0)));
    }

    #[test]
    fn a_line_set_gives_the_nearest_of_its_lines() {
        let lines = [
            (square(), 0.0),
            (points(&[(20.0, 0.0), (30.0, 0.0)]), 2.0),
            (vec![p(5.0, 5.0)], 100.0),
        ];
        let set = LineSet::new(lines.clone(), true);
        for at in [p(1.0, 5.0), p(18.0, 3.0), p(25.0, -4.0), p(-9.0, 40.0)] {
            let each = lines
                .iter()
                .map(|(line, radius)| line_distance(line, at, true) - radius)
                .fold(f64::INFINITY, f64::min);
            assert_eq!(set.distance(at), each, "{at}");
        }
        assert_eq!(LineSet::default().distance(p(0.0, 0.0)), f64::INFINITY);
    }
}
