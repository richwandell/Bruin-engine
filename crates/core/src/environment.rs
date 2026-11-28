use crate::camera::{look_rotation, orthographic, Camera};
use crate::color::{from_hex, linear_from_srgb};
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
    /// `None` matches the sky's horizon, or else the background.
    pub color: Option<Vec3>,
    pub near: f32,
    pub far: f32,
}

/// Moves foliage, water waves and clouds.
#[derive(Clone, Copy, Debug)]
pub struct Wind {
    /// The way it blows over the ground, as world `(x, z)`, of any length.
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

impl Default for Sky {
    fn default() -> Self {
        let srgb = |hex| Vec3::from_array(from_hex(hex).map(|c| c as f32));
        Self {
            top: srgb(0x3f7fd9),
            horizon: srgb(0xbfe3f5),
            clouds: 0.5,
        }
    }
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
            background: Vec3::new(20.0, 23.0, 31.0) / 255.0,
            sun: Sun {
                direction: Vec3::new(-0.4, -1.0, -0.3).normalize(),
                color: Vec3::ONE,
                intensity: 1.0,
                cast_shadows: true,
                shadow_extent: 25.0,
            },
            ambient: Ambient {
                // #bfd1f2 and #594d40
                sky: linear_from_srgb(191.0 / 255.0, 209.0 / 255.0, 242.0 / 255.0),
                ground: linear_from_srgb(89.0 / 255.0, 77.0 / 255.0, 64.0 / 255.0),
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

impl Wind {
    /// The way it blows, as a unit vector.
    pub fn heading(&self) -> Vec2 {
        self.direction.try_normalize().unwrap_or(Vec2::X)
    }
}

impl Environment {
    /// The color the fog actually has, in sRGB.
    pub fn fog_color(&self) -> Vec3 {
        let own = self.fog.and_then(|f| f.color);
        own.or(self.sky.map(|s| s.horizon))
            .unwrap_or(self.background)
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uncolored_fog_follows_the_horizon_then_the_background() {
        let mut env = Environment {
            background: Vec3::X,
            fog: Some(Fog {
                color: None,
                near: 1.0,
                far: 2.0,
            }),
            ..Environment::default()
        };
        assert_eq!(env.fog_color(), Vec3::X);
        env.sky = Some(Sky::default());
        assert_eq!(env.fog_color(), Sky::default().horizon);
        env.fog.as_mut().unwrap().color = Some(Vec3::Z);
        assert_eq!(env.fog_color(), Vec3::Z);
    }

    #[test]
    fn wind_has_a_unit_heading() {
        let mut wind = Environment::default().wind;
        wind.direction = Vec2::new(3.0, 4.0);
        assert!(wind.heading().abs_diff_eq(Vec2::new(0.6, 0.8), 1e-6));
        wind.direction = Vec2::ZERO;
        assert_eq!(wind.heading(), Vec2::X);
    }
}
