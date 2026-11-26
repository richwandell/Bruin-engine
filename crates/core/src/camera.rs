use crate::raycast::Ray;
use glam::{Mat3, Mat4, Quat, Vec2, Vec3};

/// Rotation that points an object's local -Z axis along `forward`, keeping +Y
/// as close to `up` as possible. Returns `None` if `forward` is zero.
pub fn look_rotation(forward: Vec3, up: Vec3) -> Option<Quat> {
    let forward = forward.try_normalize()?;
    let right = forward.cross(up).try_normalize().unwrap_or_else(|| {
        // Looking straight along `up`: any perpendicular axis will do.
        let fallback = if forward.x.abs() < 0.9 {
            Vec3::X
        } else {
            Vec3::Z
        };
        forward.cross(fallback.cross(forward)).normalize()
    });
    let true_up = right.cross(forward);
    Some(Quat::from_mat3(&Mat3::from_cols(right, true_up, -forward)).normalize())
}

#[derive(Clone, Copy, Debug)]
pub enum Projection {
    /// `fov_y` is in radians.
    Perspective { fov_y: f32, near: f32, far: f32 },
    /// `height` is the vertical size of the view volume in world units.
    Orthographic { height: f32, near: f32, far: f32 },
}

#[derive(Clone, Copy, Debug)]
pub struct Camera {
    pub position: Vec3,
    pub rotation: Quat,
    pub projection: Projection,
}

impl Default for Camera {
    fn default() -> Self {
        let position = Vec3::new(0.0, 4.0, 10.0);
        Self {
            position,
            rotation: look_rotation(-position, Vec3::Y).unwrap_or(Quat::IDENTITY),
            projection: Projection::Perspective {
                fov_y: 60f32.to_radians(),
                near: 0.1,
                far: 1000.0,
            },
        }
    }
}

impl Camera {
    pub fn forward(&self) -> Vec3 {
        self.rotation * Vec3::NEG_Z
    }

    pub fn look_at(&mut self, target: Vec3, up: Vec3) {
        if let Some(rotation) = look_rotation(target - self.position, up) {
            self.rotation = rotation;
        }
    }

    pub fn view_matrix(&self) -> Mat4 {
        Mat4::from_rotation_translation(self.rotation, self.position).inverse()
    }

    pub fn projection_matrix(&self, aspect: f32) -> Mat4 {
        match self.projection {
            Projection::Perspective { fov_y, near, far } => {
                let f = 1.0 / (fov_y * 0.5).tan();
                let range = 1.0 / (near - far);
                Mat4::from_cols_array(&[
                    f / aspect,
                    0.0,
                    0.0,
                    0.0,
                    0.0,
                    f,
                    0.0,
                    0.0,
                    0.0,
                    0.0,
                    (far + near) * range,
                    -1.0,
                    0.0,
                    0.0,
                    2.0 * far * near * range,
                    0.0,
                ])
            }
            Projection::Orthographic { height, near, far } => {
                let y = height * 0.5;
                orthographic(-y * aspect, y * aspect, -y, y, near, far)
            }
        }
    }

    pub fn view_projection(&self, aspect: f32) -> Mat4 {
        self.projection_matrix(aspect) * self.view_matrix()
    }

    /// World space ray through a point in normalized device coordinates
    /// (`-1..1`, +Y up).
    pub fn ray_from_ndc(&self, ndc: Vec2, aspect: f32) -> Ray {
        let inverse = self.view_projection(aspect).inverse();
        let near = inverse.project_point3(ndc.extend(-1.0));
        // A mid depth point avoids the precision loss of the far plane.
        let mid = inverse.project_point3(ndc.extend(0.0));
        Ray::new(near, mid - near)
    }
}

/// OpenGL style orthographic projection (clip space Z in `-1..1`).
pub fn orthographic(l: f32, r: f32, b: f32, t: f32, near: f32, far: f32) -> Mat4 {
    let (w, h, d) = (r - l, t - b, far - near);
    Mat4::from_cols_array(&[
        2.0 / w,
        0.0,
        0.0,
        0.0,
        0.0,
        2.0 / h,
        0.0,
        0.0,
        0.0,
        0.0,
        -2.0 / d,
        0.0,
        -(r + l) / w,
        -(t + b) / h,
        -(far + near) / d,
        1.0,
    ])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn look_rotation_points_negative_z_at_target() {
        for dir in [Vec3::X, Vec3::NEG_Y, Vec3::Y, Vec3::new(1.0, 2.0, -3.0)] {
            let q = look_rotation(dir, Vec3::Y).unwrap();
            assert!(
                (q * Vec3::NEG_Z).abs_diff_eq(dir.normalize(), 1e-5),
                "{dir}"
            );
        }
        assert!(look_rotation(Vec3::ZERO, Vec3::Y).is_none());
    }

    #[test]
    fn center_ray_goes_forward() {
        let mut camera = Camera {
            position: Vec3::new(3.0, 4.0, 5.0),
            ..Camera::default()
        };
        camera.look_at(Vec3::ZERO, Vec3::Y);
        let ray = camera.ray_from_ndc(Vec2::ZERO, 1.5);
        assert!(ray.direction.abs_diff_eq(camera.forward(), 1e-3));
    }

    #[test]
    fn projection_maps_near_and_far_to_clip_range() {
        let mut camera = Camera {
            position: Vec3::ZERO,
            rotation: Quat::IDENTITY,
            ..Camera::default()
        };
        for projection in [
            Projection::Perspective {
                fov_y: 1.0,
                near: 1.0,
                far: 10.0,
            },
            Projection::Orthographic {
                height: 5.0,
                near: 1.0,
                far: 10.0,
            },
        ] {
            camera.projection = projection;
            let m = camera.view_projection(1.0);
            assert!((m.project_point3(Vec3::new(0.0, 0.0, -1.0)).z + 1.0).abs() < 1e-5);
            assert!((m.project_point3(Vec3::new(0.0, 0.0, -10.0)).z - 1.0).abs() < 1e-5);
        }
    }
}
