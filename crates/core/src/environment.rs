use crate::camera::{look_rotation, orthographic, Camera};
use crate::color::linear_from_srgb;
use glam::{Mat4, Vec2, Vec3, Vec4};

#[derive(Clone, Copy, Debug)]
pub struct PointLight {
    /// Linear RGB.
    pub color: Vec3,
    pub intensity: f32,
    /// Distance at which the light has faded out completely.
    pub range: f32,
}

/// The single directional light, which is the only one that casts shadows.
#[derive(Clone, Copy, Debug)]
pub struct Sun {
    /// The direction the light travels in (from the sun toward the scene).
    pub direction: Vec3,
    pub color: Vec3,
    pub intensity: f32,
    pub cast_shadows: bool,
    /// Half width of the square area around the view that receives shadows.
    pub shadow_extent: f32,
}

/// Hemisphere ambient light: `sky` from above, `ground` from below.
#[derive(Clone, Copy, Debug)]
pub struct Ambient {
    pub sky: Vec3,
    pub ground: Vec3,
    pub intensity: f32,
}

/// Linear distance fog. The color is sRGB because it is blended after tone
/// mapping, so that it can match the background exactly.
#[derive(Clone, Copy, Debug)]
pub struct Fog {
    pub color: Vec3,
    pub near: f32,
    pub far: f32,
}

/// Moves foliage, water waves and clouds.
#[derive(Clone, Copy, Debug)]
pub struct Wind {
    /// Unit direction over the ground, as world `(x, z)`.
    pub direction: Vec2,
    /// 0 is calm, 1 a good breeze.
    pub strength: f32,
}

/// A gradient sky with a sun disc and drifting clouds. Colors are sRGB.
#[derive(Clone, Copy, Debug)]
pub struct Sky {
    pub top: Vec3,
    pub horizon: Vec3,
    /// `0..=1`
    pub clouds: f32,
}

#[derive(Clone, Copy, Debug)]
pub struct Environment {
    /// sRGB clear color.
    pub background: Vec3,
    pub sun: Sun,
    pub ambient: Ambient,
    pub fog: Option<Fog>,
    /// Replaces the flat background when set.
    pub sky: Option<Sky>,
    pub wind: Wind,
    /// A position and radius that foliage bends away from, or radius 0.
    pub interactor: Vec4,
}

impl Default for Environment {
    fn default() -> Self {
        Self {
            background: Vec3::new(0.08, 0.09, 0.12),
            sun: Sun {
                direction: Vec3::new(-0.4, -1.0, -0.3).normalize(),
                color: Vec3::ONE,
                intensity: 1.0,
                cast_shadows: true,
                shadow_extent: 25.0,
            },
            ambient: Ambient {
                sky: linear_from_srgb(0.75, 0.82, 0.95),
                ground: linear_from_srgb(0.35, 0.3, 0.25),
                intensity: 0.5,
            },
            fog: None,
            sky: None,
            wind: Wind {
                direction: Vec2::new(0.8, 0.6),
                strength: 0.5,
            },
            interactor: Vec4::ZERO,
        }
    }
}

impl Sun {
    /// Light space view-projection for the shadow map, centered in front of the
    /// camera. The center is snapped to whole shadow texels so that shadow
    /// edges do not shimmer while the camera moves.
    pub fn shadow_matrix(&self, camera: &Camera, map_size: u32) -> Mat4 {
        let extent = self.shadow_extent.max(0.1);
        let focus = camera.position + camera.forward() * extent * 0.75;
        let direction = self.direction.try_normalize().unwrap_or(Vec3::NEG_Y);
        let rotation = look_rotation(direction, Vec3::Y).unwrap_or_default();

        let texel = extent * 2.0 / map_size.max(1) as f32;
        let mut local = rotation.inverse() * focus;
        local.x = (local.x / texel).round() * texel;
        local.y = (local.y / texel).round() * texel;
        let center = rotation * local;

        let eye = center - direction * extent * 2.0;
        let view = Mat4::from_rotation_translation(rotation, eye).inverse();
        orthographic(-extent, extent, -extent, extent, 0.0, extent * 4.0) * view
    }
}
