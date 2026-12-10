//! Screen effects. The scene is drawn into offscreen targets, one holding the
//! finished color and one the high range light that should bloom. The bloom is
//! made by shrinking that light level by level and adding the levels back up,
//! and a last pass puts everything on the screen.

use crate::ffi::*;
use crate::passes::{bind, Gpu, COMPOSITE_VIEW, DOWN_VIEW, UP_VIEW};
use crate::texture::{self, CLAMP};
use crate::uniforms;
use bruin_api::PostSettings;

/// The most times the glow is halved.
const LEVELS: usize = 6;
/// For light: high range in four bytes a pixel.
const GLOW_FORMAT: bgfx_texture_format_t = BGFX_TEXTURE_FORMAT_RG11B10F;

/// Whether the device can draw into `format` with the given capability.
fn can(format: bgfx_texture_format_t, capability: u64) -> bool {
    // SAFETY: the capabilities are set while bgfx runs.
    let formats = unsafe { (*bgfx_get_caps()).formats };
    u64::from(formats[format as usize]) & capability != 0
}

pub fn supported() -> bool {
    can(GLOW_FORMAT, K_CAPS_FORMAT_TEXTURE_FRAMEBUFFER)
}

/// A texture that can be rendered into, with the buffer that does so.
struct Image {
    // The buffer goes before its texture.
    buffer: FrameBuffer,
    texture: Texture,
    width: u32,
    height: u32,
}

fn target(width: u32, height: u32, format: bgfx_texture_format_t, flags: u64) -> Option<Texture> {
    texture::create(width, height, false, 1, format, flags, std::ptr::null())
}

fn buffer_of(textures: &[bgfx_texture_handle_t]) -> Option<FrameBuffer> {
    // SAFETY: the caller keeps the textures as long as the buffer.
    let buffer = unsafe {
        bgfx_create_frame_buffer_from_handles(textures.len() as u8, textures.as_ptr(), false)
    };
    (buffer.idx != NONE).then_some(FrameBuffer(buffer))
}

impl Image {
    fn new(width: u32, height: u32) -> Option<Self> {
        let texture = target(width, height, GLOW_FORMAT, K_TEXTURE_RT | CLAMP)?;
        Some(Self {
            buffer: buffer_of(&[texture.0])?,
            texture,
            width,
            height,
        })
    }
}

pub struct Targets {
    width: u32,
    height: u32,
    /// What the scene is drawn into: its color, glow and depth, multisampled
    /// where antialiasing and resolved when read.
    pub scene: FrameBuffer,
    color: Texture,
    glow: Texture,
    _depth: Texture,
    /// The glow at half size, quarter size, and so on.
    levels: Vec<Image>,
}

impl Targets {
    pub fn new(width: u32, height: u32, antialias: bool) -> Option<Self> {
        let samples = antialias
            && can(GLOW_FORMAT, K_CAPS_FORMAT_TEXTURE_FRAMEBUFFER_MSAA)
            && can(
                BGFX_TEXTURE_FORMAT_RGBA8,
                K_CAPS_FORMAT_TEXTURE_FRAMEBUFFER_MSAA,
            );
        let drawn = if samples {
            K_TEXTURE_RT_MSAA_X4
        } else {
            K_TEXTURE_RT
        };
        let color = target(width, height, BGFX_TEXTURE_FORMAT_RGBA8, drawn | CLAMP)?;
        let glow = target(width, height, GLOW_FORMAT, drawn | CLAMP)?;
        let depth = target(
            width,
            height,
            BGFX_TEXTURE_FORMAT_D24,
            drawn | K_TEXTURE_RT_WRITE_ONLY,
        )?;
        let scene = buffer_of(&[color.0, glow.0, depth.0])?;
        let mut levels = Vec::new();
        let (mut w, mut h) = (width, height);
        while levels.len() < LEVELS && (levels.is_empty() || w.min(h) >= 4) {
            (w, h) = ((w / 2).max(1), (h / 2).max(1));
            levels.push(Image::new(w, h)?);
        }
        Some(Self {
            width,
            height,
            scene,
            color,
            glow,
            _depth: depth,
            levels,
        })
    }

    pub fn fits(&self, size: (u32, u32)) -> bool {
        (self.width, self.height) == size
    }
}

/// Runs `program` over the screen, or over `into`, as view `view`.
fn cover(
    gpu: &Gpu,
    view: bgfx_view_id_t,
    program: &Program,
    into: Option<&FrameBuffer>,
    (width, height): (u32, u32),
    state: u64,
) {
    // SAFETY: handles owned by `gpu` and its targets, which outlive the frame.
    unsafe {
        let buffer = into.map_or(bgfx_frame_buffer_handle_t { idx: NONE }, |b| b.0);
        bgfx_set_view_frame_buffer(view, buffer);
        bgfx_set_view_rect(view, 0, 0, width as u16, height as u16, 0.0, 1.0);
        bgfx_set_vertex_buffer(0, gpu.triangle.0, 0, u32::MAX);
        bgfx_set_state(state, 0);
        bgfx_submit(view, program.0, 0, DISCARD_ALL);
    }
}

/// Makes the bloom from what was drawn and puts the result on the screen.
pub fn finish(gpu: &Gpu, targets: &Targets, settings: PostSettings) {
    let u = &gpu.uniforms;
    let bloom = settings.bloom_strength > 0.0;
    // The levels were summed, so share the strength between them.
    let strength = if bloom {
        settings.bloom_strength / targets.levels.len() as f32
    } else {
        0.0
    };
    let values = |width: u32, height: u32| {
        uniforms::set(
            &u.post,
            &[
                [
                    1.0 / width as f32,
                    1.0 / height as f32,
                    strength,
                    settings.saturation,
                ],
                [settings.contrast, settings.vignette, 0.0, 0.0],
            ],
        );
    };

    if bloom {
        let mut source = (&targets.glow, targets.width, targets.height);
        for (i, level) in targets.levels.iter().enumerate() {
            values(source.1, source.2);
            bind(0, &u.s_source, source.0);
            cover(
                gpu,
                DOWN_VIEW + i as u16,
                &gpu.programs.bloom_down,
                Some(&level.buffer),
                (level.width, level.height),
                K_STATE_WRITE_RGB,
            );
            source = (&level.texture, level.width, level.height);
        }
        // Back up again, each level adding onto the larger one.
        for (i, pair) in targets.levels.windows(2).rev().enumerate() {
            let [larger, smaller] = pair else { continue };
            values(smaller.width, smaller.height);
            bind(0, &u.s_source, &smaller.texture);
            cover(
                gpu,
                UP_VIEW + i as u16,
                &gpu.programs.bloom_up,
                Some(&larger.buffer),
                (larger.width, larger.height),
                K_STATE_WRITE_RGB | K_BLEND_SUM,
            );
        }
    }

    values(targets.width, targets.height);
    bind(0, &u.s_source, &targets.color);
    bind(1, &u.s_bloom, &targets.levels[0].texture);
    // Nothing has cleared the screen, so this writes its alpha too.
    cover(
        gpu,
        COMPOSITE_VIEW,
        &gpu.programs.composite,
        None,
        (targets.width, targets.height),
        K_STATE_WRITE_RGB | K_STATE_WRITE_A,
    );
}
