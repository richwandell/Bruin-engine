use crate::math::Random;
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

    /// Where a world point appears, in normalized device coordinates (`-1..1`,
    /// +Y up), and how far in front of the camera it is. `None` if it is level
    /// with the camera or behind it.
    pub fn project(&self, point: Vec3, aspect: f32) -> Option<(Vec2, f32)> {
        let depth = (point - self.position).dot(self.forward());
        if !point.is_finite() || depth <= 1e-4 {
            return None;
        }
        let clip = self.view_projection(aspect) * point.extend(1.0);
        Some((Vec2::new(clip.x, clip.y) / clip.w, depth))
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

/// A camera that glides after something from a fixed angle, as in top down and
/// three quarter view games.
#[derive(Clone, Copy, Debug)]
pub struct Follow {
    /// Where the camera sits, measured from what it looks at.
    pub offset: Vec3,
    /// Look this many seconds ahead of a moving target.
    pub lead: f32,
    /// How quickly it catches up, per second. Infinite is at once.
    pub smoothing: f32,
    /// Scales the offset: above 1 is farther away.
    pub zoom: f32,
    focus: Vec3,
    shake: f32,
    noise: Random,
}

impl Default for Follow {
    fn default() -> Self {
        Self {
            offset: Vec3::new(0.0, 10.0, 10.0),
            lead: 0.0,
            smoothing: 5.0,
            zoom: 1.0,
            focus: Vec3::ZERO,
            shake: 0.0,
            noise: Random::new(0x5eed),
        }
    }
}

impl Follow {
    /// What it is looking at now.
    pub fn focus(&self) -> Vec3 {
        self.focus
    }

    /// Jolts the view by about `amount` units, dying away within half a second.
    pub fn shake(&mut self, amount: f32) {
        if amount.is_finite() {
            self.shake = self.shake.max(amount);
        }
    }

    /// Jumps straight to a target, as after a respawn or a cut.
    pub fn snap(&mut self, camera: &mut Camera, target: Vec3) {
        if target.is_finite() {
            self.focus = target;
            self.shake = 0.0;
            self.place(camera);
        }
    }

    /// Moves a frame of `dt` seconds toward a target moving at `velocity`.
    pub fn update(&mut self, camera: &mut Camera, dt: f32, target: Vec3, velocity: Vec3) {
        let goal = target + velocity * self.lead;
        if dt > 0.0 && dt.is_finite() && goal.is_finite() {
            let share = 1.0 - (-self.smoothing * dt).exp();
            if share.is_finite() {
                self.focus = self.focus.lerp(goal, share.clamp(0.0, 1.0));
            }
            self.shake *= (-7.0 * dt).exp();
        }
        self.place(camera);
    }

    fn place(&mut self, camera: &mut Camera) {
        let jolt =
            Vec3::from_array([0; 3].map(|_| (self.noise.next_unit() as f32 - 0.5) * self.shake));
        let position = self.focus + self.offset * self.zoom + jolt;
        if position.is_finite() {
            camera.position = position;
            camera.look_at(self.focus, Vec3::Y);
        }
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
    fn projecting_undoes_the_ray_through_a_point() {
        let mut camera = Camera {
            position: Vec3::new(3.0, 4.0, 5.0),
            ..Camera::default()
        };
        camera.look_at(Vec3::ZERO, Vec3::Y);
        let ndc = Vec2::new(0.4, -0.3);
        let ray = camera.ray_from_ndc(ndc, 1.5);
        let (seen, depth) = camera
            .project(ray.origin + ray.direction * 7.0, 1.5)
            .unwrap();
        assert!(seen.abs_diff_eq(ndc, 1e-4), "{seen}");
        assert!(depth > 1.0 && depth < 7.2);
        assert!(camera
            .project(camera.position - camera.forward(), 1.5)
            .is_none());
    }

    #[test]
    fn a_follow_camera_glides_leads_and_settles_after_a_shake() {
        let mut camera = Camera::default();
        let mut follow = Follow {
            offset: Vec3::new(0.0, 8.0, 6.0),
            lead: 0.5,
            smoothing: 4.0,
            ..Follow::default()
        };
        follow.snap(&mut camera, Vec3::new(10.0, 1.0, 20.0));
        assert_eq!(camera.position, Vec3::new(10.0, 9.0, 26.0));
        assert!(camera
            .forward()
            .abs_diff_eq(Vec3::new(0.0, -0.8, -0.6), 1e-5));

        let goal = Vec3::new(20.0, 1.0, 20.0);
        follow.update(&mut camera, 0.25, goal, Vec3::ZERO);
        assert!((follow.focus().x - (20.0 - 10.0 * (-1.0f32).exp())).abs() < 1e-4);
        let moving = Vec3::new(4.0, 0.0, 0.0);
        for _ in 0..200 {
            follow.update(&mut camera, 0.05, goal, moving);
        }
        assert!(follow.focus().abs_diff_eq(Vec3::new(22.0, 1.0, 20.0), 1e-4));

        // A frame of no time changes only the zoom.
        follow.zoom = 2.0;
        follow.update(&mut camera, 0.0, Vec3::ZERO, Vec3::ZERO);
        let rest = Vec3::new(22.0, 17.0, 32.0);
        assert!(camera.position.abs_diff_eq(rest, 1e-4));
        follow.shake(5.0);
        follow.update(&mut camera, 0.016, goal, moving);
        let jolted = camera.position.distance(rest);
        assert!(jolted > 0.01 && jolted < 5.0, "{jolted}");
        for _ in 0..200 {
            follow.update(&mut camera, 0.05, goal, moving);
        }
        assert!(camera.position.abs_diff_eq(rest, 1e-2));

        follow.smoothing = f32::INFINITY;
        follow.update(&mut camera, 0.01, Vec3::ZERO, Vec3::ZERO);
        assert_eq!(follow.focus(), Vec3::ZERO);
        follow.update(&mut camera, 0.01, Vec3::NAN, Vec3::ZERO);
        follow.snap(&mut camera, Vec3::NAN);
        assert!(camera.position.is_finite());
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
