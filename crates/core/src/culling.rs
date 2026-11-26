use crate::geometry::Aabb;
use glam::{Mat4, Vec4};

/// The six clip planes of a view-projection matrix, with inward normals.
pub struct Frustum {
    planes: [Vec4; 6],
}

impl Frustum {
    pub fn new(view_projection: Mat4) -> Self {
        let m = view_projection.transpose();
        let (x, y, z, w) = (m.x_axis, m.y_axis, m.z_axis, m.w_axis);
        Self {
            planes: [w + x, w - x, w + y, w - y, w + z, w - z],
        }
    }

    /// Conservative test of a local space box placed in the world by `world`.
    pub fn intersects(&self, bounds: Aabb, world: Mat4) -> bool {
        let world_bounds = bounds.transformed(world);
        let (center, extent) = (world_bounds.center(), world_bounds.half_extents());
        self.planes.iter().all(|plane| {
            let normal = plane.truncate();
            normal.dot(center) + plane.w + normal.abs().dot(extent) >= 0.0
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::camera::Camera;
    use glam::{Quat, Vec3};

    #[test]
    fn culls_boxes_outside_the_view() {
        let camera = Camera {
            position: Vec3::ZERO,
            rotation: Quat::IDENTITY,
            ..Camera::default()
        };
        let frustum = Frustum::new(camera.view_projection(1.0));
        let unit = Aabb {
            min: Vec3::splat(-0.5),
            max: Vec3::splat(0.5),
        };
        let at = |x: f32, z: f32| Mat4::from_translation(Vec3::new(x, 0.0, z));
        assert!(frustum.intersects(unit, at(0.0, -5.0)));
        assert!(!frustum.intersects(unit, at(0.0, 5.0)));
        assert!(!frustum.intersects(unit, at(50.0, -5.0)));
        // Straddling the edge counts as visible.
        assert!(frustum.intersects(unit, at(3.0, -5.0)));
        assert!(!frustum.intersects(unit, at(0.0, -2000.0)));
    }
}
