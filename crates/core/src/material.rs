use glam::{Vec2, Vec3, Vec4};

/// The texture maps a material can use, matching glTF's metallic-roughness model.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextureSlot {
    /// sRGB, multiplied with the color.
    BaseColor,
    /// Linear: roughness in green, metallic in blue.
    MetallicRoughness,
    /// Linear tangent space normals.
    Normal,
    /// Linear ambient occlusion in red.
    Occlusion,
    /// sRGB, multiplied with the emissive color.
    Emissive,
}

impl TextureSlot {
    pub const ALL: [TextureSlot; 5] = [
        TextureSlot::BaseColor,
        TextureSlot::MetallicRoughness,
        TextureSlot::Normal,
        TextureSlot::Occlusion,
        TextureSlot::Emissive,
    ];
}

/// Which shader draws a material.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub enum Surface {
    #[default]
    Standard,
    /// Four tiling layers blended by vertex color: grass, rock, sand, dirt.
    Terrain,
    /// Waves, reflections and shore foam. Vertex red is depth / 8.
    Water,
}

/// How water looks. Colors are linear.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Water {
    pub shallow: Vec3,
    pub deep: Vec3,
    pub wave_height: f32,
    /// `0..=1`
    pub foam: f32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Material {
    pub surface: Surface,
    /// How far vertices bend in the wind, scaled by vertex alpha. Makes the
    /// material foliage: opaque, with both sides lit alike.
    pub sway: f32,
    /// Fades out and stops being drawn beyond this distance. 0 is unlimited.
    pub fade_distance: f32,
    /// Terrain layer textures.
    pub layers: [Option<u32>; 4],
    /// Terrain texture repeats per world unit.
    pub layer_scale: f32,
    /// Linear maps for each terrain layer: a tangent space normal in red,
    /// green and blue, and roughness in alpha. Used when all four are present.
    pub surface_maps: [Option<u32>; 4],
    /// A water level around which terrain looks wet, as `(level, reach)`. A
    /// reach of 0 is dry everywhere.
    pub wet: Vec2,
    pub water: Water,
    /// Linear RGB plus alpha.
    pub color: Vec4,
    /// Linear RGB, added on top of lighting. May exceed 1.
    pub emissive: Vec3,
    pub metallic: f32,
    pub roughness: f32,
    /// Ignore all lighting and output the color as is.
    pub unlit: bool,
    pub double_sided: bool,
    /// Alpha blended and drawn back to front after opaque geometry.
    pub transparent: bool,
    /// Pixels with less alpha than this are discarded. 0 disables the test.
    pub alpha_cutoff: f32,
    /// Handles of textures owned by the renderer, indexed by [`TextureSlot`].
    pub textures: [Option<u32>; TextureSlot::ALL.len()],
    pub normal_scale: f32,
    /// How strongly the occlusion map darkens ambient light, `0..=1`.
    pub occlusion_strength: f32,
    pub uv_scale: Vec2,
}

impl Default for Material {
    fn default() -> Self {
        Self {
            surface: Surface::Standard,
            sway: 0.0,
            fade_distance: 0.0,
            layers: [None; 4],
            layer_scale: 0.25,
            surface_maps: [None; 4],
            wet: Vec2::ZERO,
            water: Water {
                shallow: Vec3::new(0.05, 0.42, 0.42),
                deep: Vec3::new(0.004, 0.07, 0.17),
                wave_height: 0.35,
                foam: 0.8,
            },
            color: Vec4::ONE,
            emissive: Vec3::ZERO,
            metallic: 0.0,
            roughness: 0.6,
            unlit: false,
            double_sided: false,
            transparent: false,
            alpha_cutoff: 0.0,
            textures: [None; TextureSlot::ALL.len()],
            normal_scale: 1.0,
            occlusion_strength: 1.0,
            uv_scale: Vec2::ONE,
        }
    }
}

impl Material {
    pub fn texture(&self, slot: TextureSlot) -> Option<u32> {
        self.textures[slot as usize]
    }

    /// Removes a destroyed texture from every slot using it.
    pub fn forget_texture(&mut self, texture: u32) {
        let terrain = self.layers.iter_mut().chain(&mut self.surface_maps);
        for slot in self.textures.iter_mut().chain(terrain) {
            if *slot == Some(texture) {
                *slot = None;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_destroyed_texture_leaves_every_slot() {
        let mut material = Material {
            layers: [Some(1), Some(2), Some(3), Some(4)],
            surface_maps: [Some(5), Some(2), Some(7), Some(8)],
            ..Material::default()
        };
        material.textures[TextureSlot::Normal as usize] = Some(2);
        material.forget_texture(2);
        assert_eq!(material.layers, [Some(1), None, Some(3), Some(4)]);
        assert_eq!(material.surface_maps, [Some(5), None, Some(7), Some(8)]);
        assert_eq!(material.texture(TextureSlot::Normal), None);
    }
}
