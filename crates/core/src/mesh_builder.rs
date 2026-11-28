//! Gathers many simple solids, each its own color, into one mesh, which then
//! draws in a single call: scenery, props and stand-in models.

use crate::color::srgb_to_linear;
use crate::geometry::{Geometry, GeometryError};
use crate::math::Random;
use glam::{DVec3, Vec4};
use std::f64::consts::{PI, TAU};

/// Sides around the roundest rod.
const MAX_SEGMENTS: u32 = 512;

/// `bend` is how far vertices move in a material with `sway`, from 0 at a root
/// to 1 at a tip. It is the color's alpha, so 1 elsewhere keeps them opaque.
#[derive(Clone, Debug, Default)]
pub struct MeshBuilder {
    /// `x, y, z` per vertex.
    pub positions: Vec<f32>,
    pub normals: Vec<f32>,
    /// sRGB and alpha per vertex.
    pub colors: Vec<f32>,
    pub indices: Vec<u32>,
}

impl MeshBuilder {
    fn count(&self) -> u32 {
        (self.positions.len() / 3) as u32
    }

    fn vertex(&mut self, position: DVec3, normal: DVec3, color: DVec3, bend: f64) -> u32 {
        self.positions.extend(position.as_vec3().to_array());
        self.normals.extend(normal.as_vec3().to_array());
        self.colors.extend(color.as_vec3().to_array());
        self.colors.push(bend as f32);
        self.count() - 1
    }

    /// A flat face with its corners counter-clockwise as seen from the front.
    /// False, adding nothing, if there are fewer than three.
    pub fn face(&mut self, corners: &[DVec3], color: DVec3, bend: f64) -> bool {
        let &[a, b, c, ..] = corners else {
            return false;
        };
        let normal = (b - a).cross(c - a).normalize_or_zero();
        let ids: Vec<u32> = corners
            .iter()
            .map(|&p| self.vertex(p, normal, color, bend))
            .collect();
        for pair in ids[1..].windows(2) {
            self.indices.extend([ids[0], pair[0], pair[1]]);
        }
        true
    }

    /// A box of `size` along its own axes, turned by `yaw` radians about Y.
    pub fn cuboid(&mut self, center: DVec3, size: DVec3, color: DVec3, yaw: f64, bend: f64) {
        let (sin, cos) = yaw.sin_cos();
        // A corner, from its signs along the box's axes.
        let at = |[x, y, z]: [i8; 3]| {
            let [x, y, z] = [x, y, z].map(f64::from);
            center
                + DVec3::new(
                    x * size.x * cos + z * size.z * sin,
                    y * size.y,
                    -x * size.x * sin + z * size.z * cos,
                ) * 0.5
        };
        const FACES: [[[i8; 3]; 4]; 6] = [
            [[1, -1, 1], [1, -1, -1], [1, 1, -1], [1, 1, 1]],
            [[-1, -1, -1], [-1, -1, 1], [-1, 1, 1], [-1, 1, -1]],
            [[-1, 1, 1], [1, 1, 1], [1, 1, -1], [-1, 1, -1]],
            [[-1, -1, -1], [1, -1, -1], [1, -1, 1], [-1, -1, 1]],
            [[-1, -1, 1], [1, -1, 1], [1, 1, 1], [-1, 1, 1]],
            [[1, -1, -1], [-1, -1, -1], [-1, 1, -1], [1, 1, -1]],
        ];
        for face in FACES {
            self.face(&face.map(at), color, bend);
        }
    }

    /// A round bar between two points, with a radius at each end. A radius of 0
    /// makes that end a point; other ends are closed.
    #[allow(clippy::too_many_arguments)]
    pub fn rod(
        &mut self,
        from: DVec3,
        to: DVec3,
        from_radius: f64,
        to_radius: f64,
        color: DVec3,
        segments: u32,
        bend: f64,
    ) {
        let sides = segments.clamp(3, MAX_SEGMENTS);
        let axis = (to - from).normalize_or_zero();
        let upright = axis.y.abs() > 0.9;
        let side = axis
            .cross(if upright { DVec3::X } else { DVec3::Y })
            .normalize_or_zero();
        let other = axis.cross(side);
        let outward = |i: u32| {
            let angle = f64::from(i) / f64::from(sides) * TAU;
            side * angle.cos() + other * angle.sin()
        };
        let first = self.count();
        for i in 0..=sides {
            let out = outward(i);
            self.vertex(from + out * from_radius, out, color, bend);
            self.vertex(to + out * to_radius, out, color, bend);
        }
        for i in 0..sides {
            let a = first + i * 2;
            self.indices.extend([a, a + 2, a + 1, a + 1, a + 2, a + 3]);
        }
        for (end, radius, facing_back) in [(from, from_radius, true), (to, to_radius, false)] {
            if radius <= 1e-4 {
                continue;
            }
            let mut rim: Vec<DVec3> = (0..sides).map(|i| end + outward(i) * radius).collect();
            if facing_back {
                rim.reverse();
            }
            self.face(&rim, color, bend);
        }
    }

    /// A lumpy ball, shaded darker underneath. `lumps` is how uneven it is, as
    /// a share of the radius, and the same seed gives the same shape.
    pub fn blob(
        &mut self,
        center: DVec3,
        radii: DVec3,
        color: DVec3,
        bend: f64,
        seed: u32,
        lumps: f64,
    ) {
        const SEGMENTS: usize = 9;
        const RINGS: usize = 6;
        let mut roll = Random::new(seed);
        let swell: Vec<f64> = (0..(RINGS + 1) * SEGMENTS)
            .map(|_| 1.0 + (roll.next_unit() - 0.5) * 2.0 * lumps)
            .collect();
        let first = self.count();
        for i in 0..=RINGS {
            let phi = i as f64 / RINGS as f64 * PI;
            for j in 0..=SEGMENTS {
                let theta = j as f64 / SEGMENTS as f64 * TAU;
                let normal =
                    DVec3::new(phi.sin() * theta.cos(), phi.cos(), -phi.sin() * theta.sin());
                // The poles are single points, so all vertices there swell alike.
                let k = if i == 0 || i == RINGS {
                    1.0
                } else {
                    swell[i * SEGMENTS + j % SEGMENTS]
                };
                let shade = 0.72 + 0.34 * (normal.y * 0.5 + 0.5) + (k - 1.0) * 0.5;
                let shaded = (color * shade).min(DVec3::ONE);
                self.vertex(center + normal * radii * k, normal, shaded, bend);
            }
        }
        let row = SEGMENTS as u32 + 1;
        for i in 0..RINGS as u32 {
            for j in 0..SEGMENTS as u32 {
                let a = first + i * row + j;
                if i != 0 {
                    self.indices.extend([a, a + row, a + 1]);
                }
                if i != RINGS as u32 - 1 {
                    self.indices.extend([a + 1, a + row, a + row + 1]);
                }
            }
        }
    }

    /// The gathered solids as a mesh, with linear vertex colors.
    pub fn geometry(&self) -> Result<Geometry, GeometryError> {
        let mut geometry = Geometry::from_buffers(
            &self.positions,
            &self.normals,
            &[],
            &self.colors,
            &self.indices,
        )?;
        for color in &mut geometry.colors {
            let [r, g, b, a] = color.to_array();
            *color = Vec4::new(srgb_to_linear(r), srgb_to_linear(g), srgb_to_linear(b), a);
        }
        Ok(geometry)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The volume enclosed: positive when every face looks outward.
    fn volume(b: &MeshBuilder) -> f32 {
        b.geometry()
            .unwrap()
            .triangles()
            .map(|[a, b, c]| a.dot(b.cross(c)) / 6.0)
            .sum()
    }

    #[test]
    fn built_solids_are_closed_and_face_outward() {
        let mut b = MeshBuilder::default();
        let size = DVec3::new(2.0, 3.0, 4.0);
        b.cuboid(DVec3::new(1.0, 2.0, 3.0), size, DVec3::ONE, 0.7, 1.0);
        assert!((volume(&b) - 24.0).abs() < 1e-3);

        // A square rod two long with corners one from its middle.
        let mut rod = MeshBuilder::default();
        rod.rod(DVec3::ZERO, DVec3::Y * 2.0, 1.0, 1.0, DVec3::ONE, 4, 1.0);
        assert!((volume(&rod) - 4.0).abs() < 1e-4);
        let mut cone = MeshBuilder::default();
        cone.rod(DVec3::ZERO, DVec3::X * 3.0, 1.0, 0.0, DVec3::ONE, 4, 1.0);
        assert!((volume(&cone) - 2.0).abs() < 1e-4);

        let mut ball = MeshBuilder::default();
        ball.blob(DVec3::ZERO, DVec3::splat(2.0), DVec3::ONE, 1.0, 1, 0.0);
        assert!(volume(&ball) > 22.0 && volume(&ball) < 34.0);
    }

    #[test]
    fn colors_keep_their_bend_and_become_linear() {
        let mut b = MeshBuilder::default();
        assert!(b.face(
            &[DVec3::ZERO, DVec3::X, DVec3::Y],
            DVec3::new(0.5, 1.0, 0.0),
            0.25,
        ));
        assert_eq!(&b.colors[..4], &[0.5, 1.0, 0.0, 0.25]);
        let color = b.geometry().unwrap().colors[0];
        assert!((color.x - srgb_to_linear(0.5)).abs() < 1e-6 && color.w == 0.25);
    }

    #[test]
    fn too_few_corners_and_bad_numbers_are_refused() {
        let mut b = MeshBuilder::default();
        assert!(!b.face(&[DVec3::ZERO, DVec3::X], DVec3::ONE, 1.0));
        assert!(b.geometry().is_err());
        b.cuboid(DVec3::NAN, DVec3::ONE, DVec3::ONE, 0.0, 1.0);
        assert!(b.geometry().is_err());
    }
}
