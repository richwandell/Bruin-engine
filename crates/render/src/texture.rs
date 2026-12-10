//! Pictures, and the tables of floats that shaders read.

use crate::ffi::*;
use bruin_api::{Sampling, Wrap};

/// How a game's texture is sampled.
pub fn sampling_flags(sampling: Sampling) -> u64 {
    let mut flags = match sampling.wrap_s {
        Wrap::Repeat => 0,
        Wrap::Clamp => K_SAMPLER_U_CLAMP,
        Wrap::Mirror => K_SAMPLER_U_MIRROR,
    } | match sampling.wrap_t {
        Wrap::Repeat => 0,
        Wrap::Clamp => K_SAMPLER_V_CLAMP,
        Wrap::Mirror => K_SAMPLER_V_MIRROR,
    };
    flags |= if sampling.nearest {
        K_SAMPLER_MIN_POINT | K_SAMPLER_MAG_POINT
    } else {
        // Keeps ground textures sharp at shallow angles.
        K_SAMPLER_MIN_ANISOTROPIC | K_SAMPLER_MAG_ANISOTROPIC
    };
    if sampling.srgb {
        flags |= K_TEXTURE_SRGB;
    }
    flags
}

pub const CLAMP: u64 = K_SAMPLER_U_CLAMP | K_SAMPLER_V_CLAMP;
pub const NEAREST: u64 = CLAMP | K_SAMPLER_MIN_POINT | K_SAMPLER_MAG_POINT | K_SAMPLER_MIP_POINT;

/// A texture of `width` by `height` with the given flags and, if `data` is
/// given, those contents for good.
pub fn create(
    width: u32,
    height: u32,
    mips: bool,
    layers: u16,
    format: bgfx_texture_format_t,
    flags: u64,
    data: *const bgfx_memory_t,
) -> Option<Texture> {
    // SAFETY: `data` is null or was made by `memory` for these dimensions.
    let handle = unsafe {
        bgfx_create_texture_2d(
            width as u16,
            height as u16,
            mips,
            layers,
            format,
            flags,
            data,
            0,
        )
    };
    (handle.idx != NONE).then_some(Texture(handle))
}

/// An RGBA picture with every smaller level after it, each half the size.
pub fn with_mips(width: u32, height: u32, data: &[u8], srgb: bool) -> Vec<u8> {
    let to_linear: Vec<f32> = (0..256)
        .map(|v| {
            let v = v as f32 / 255.0;
            if srgb {
                bruin_core::color::srgb_to_linear(v)
            } else {
                v
            }
        })
        .collect();
    let encode = |v: f32| {
        let v = if !srgb {
            v
        } else if v <= 0.003_130_8 {
            v * 12.92
        } else {
            1.055 * v.powf(1.0 / 2.4) - 0.055
        };
        (v * 255.0 + 0.5).clamp(0.0, 255.0) as u8
    };
    let mut out = data.to_vec();
    let (mut w, mut h, mut from) = (width as usize, height as usize, 0);
    while w > 1 || h > 1 {
        let (next_w, next_h) = ((w / 2).max(1), (h / 2).max(1));
        let start = out.len();
        for y in 0..next_h {
            for x in 0..next_w {
                let rows = [(y * 2).min(h - 1), (y * 2 + 1).min(h - 1)];
                let columns = [(x * 2).min(w - 1), (x * 2 + 1).min(w - 1)];
                for channel in 0..4 {
                    let mut sum = 0.0;
                    for row in rows {
                        for column in columns {
                            let value = out[from + (row * w + column) * 4 + channel];
                            sum += if channel == 3 {
                                f32::from(value) / 255.0
                            } else {
                                to_linear[value as usize]
                            };
                        }
                    }
                    let mean = sum / 4.0;
                    out.push(if channel == 3 {
                        (mean * 255.0 + 0.5) as u8
                    } else {
                        encode(mean)
                    });
                }
            }
        }
        (w, h, from) = (next_w, next_h, start);
    }
    out
}

/// A float texture of a fixed width whose rows are rewritten as data changes,
/// and which is replaced by a taller one when the data outgrows it.
pub struct DataTexture {
    width: u32,
    /// Floats in a texel.
    channels: u32,
    rows: u32,
    pub texture: Texture,
}

impl DataTexture {
    /// `channels` is 4 or 2.
    pub fn new(width: u32, channels: u32) -> Option<Self> {
        Some(Self {
            width,
            channels,
            rows: 1,
            texture: Self::make(width, channels, 1)?,
        })
    }

    fn make(width: u32, channels: u32, rows: u32) -> Option<Texture> {
        let format = if channels == 4 {
            BGFX_TEXTURE_FORMAT_RGBA32F
        } else {
            BGFX_TEXTURE_FORMAT_RG32F
        };
        create(width, rows, false, 1, format, NEAREST, std::ptr::null())
    }

    /// Writes `data` from the first texel on. One too large for the device
    /// leaves what was there, which is better than stopping the game.
    pub fn upload(&mut self, data: &[f32]) {
        let row = (self.width * self.channels) as usize;
        let rows = data.len().div_ceil(row) as u32;
        // SAFETY: the capabilities are set while bgfx runs.
        let limit = unsafe { (*bgfx_get_caps()).limits.maxTextureSize };
        if rows == 0 || rows > limit {
            return;
        }
        if rows > self.rows {
            let grown = rows.next_power_of_two().min(limit);
            let Some(texture) = Self::make(self.width, self.channels, grown) else {
                return;
            };
            (self.texture, self.rows) = (texture, grown);
        }
        let mut padded = data.to_vec();
        padded.resize(rows as usize * row, 0.0);
        // SAFETY: the rows written are inside the texture.
        unsafe {
            bgfx_update_texture_2d(
                self.texture.0,
                0,
                0,
                0,
                0,
                self.width as u16,
                rows as u16,
                memory(&padded),
                u16::MAX,
            );
        }
    }
}
