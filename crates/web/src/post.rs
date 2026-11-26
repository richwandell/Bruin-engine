//! Screen effects. The scene is drawn into offscreen targets, one holding the
//! finished color and one the high range light that should bloom. The bloom is
//! made by shrinking that light level by level and adding the levels back up,
//! and a last pass puts everything on the canvas.

use crate::gl::{self, uniforms};
use engine_core::glam::Vec3;
use web_sys::{
    WebGl2RenderingContext as Gl, WebGlFramebuffer, WebGlProgram, WebGlRenderbuffer, WebGlTexture,
};

/// The most times the glow is halved.
const LEVELS: usize = 6;
const MAX_SAMPLES: i32 = 4;
/// For light: high range in four bytes a pixel. It has no alpha, which blending
/// into it does not need.
const GLOW_FORMAT: u32 = Gl::R11F_G11F_B10F;

#[derive(Clone, Copy)]
pub struct Settings {
    pub bloom_strength: f32,
    pub bloom_threshold: f32,
    pub saturation: f32,
    pub contrast: f32,
    pub vignette: f32,
}

uniforms!(PostUniforms {
    source,
    bloom,
    strength,
    saturation,
    contrast,
    vignette,
});

struct Pass {
    program: WebGlProgram,
    u: PostUniforms,
}

impl Pass {
    fn new(gl: &Gl, fragment: &str) -> Result<Self, String> {
        let vertex = concat!("#version 300 es\n", include_str!("shaders/post.vert"));
        let fragment = format!("#version 300 es\nprecision highp float;\n{fragment}");
        let program = gl::program(gl, vertex, &fragment)?;
        let u = PostUniforms::new(gl, &program);
        Ok(Self { program, u })
    }
}

/// A texture that can be rendered into.
struct Image {
    texture: WebGlTexture,
    framebuffer: WebGlFramebuffer,
    width: i32,
    height: i32,
}

impl Image {
    fn new(gl: &Gl, format: u32, width: i32, height: i32) -> Result<Self, String> {
        let texture = gl.create_texture().ok_or("could not create texture")?;
        gl.active_texture(Gl::TEXTURE0);
        gl.bind_texture(Gl::TEXTURE_2D, Some(&texture));
        gl.tex_storage_2d(Gl::TEXTURE_2D, 1, format, width, height);
        for (parameter, value) in [
            (Gl::TEXTURE_MIN_FILTER, Gl::LINEAR),
            (Gl::TEXTURE_MAG_FILTER, Gl::LINEAR),
            (Gl::TEXTURE_WRAP_S, Gl::CLAMP_TO_EDGE),
            (Gl::TEXTURE_WRAP_T, Gl::CLAMP_TO_EDGE),
        ] {
            gl.tex_parameteri(Gl::TEXTURE_2D, parameter, value as i32);
        }
        let framebuffer = gl
            .create_framebuffer()
            .ok_or("could not create framebuffer")?;
        gl.bind_framebuffer(Gl::FRAMEBUFFER, Some(&framebuffer));
        gl.framebuffer_texture_2d(
            Gl::FRAMEBUFFER,
            Gl::COLOR_ATTACHMENT0,
            Gl::TEXTURE_2D,
            Some(&texture),
            0,
        );
        complete(gl)?;
        Ok(Self {
            texture,
            framebuffer,
            width,
            height,
        })
    }

    fn delete(&self, gl: &Gl) {
        gl.delete_framebuffer(Some(&self.framebuffer));
        gl.delete_texture(Some(&self.texture));
    }
}

fn complete(gl: &Gl) -> Result<(), String> {
    let status = gl.check_framebuffer_status(Gl::FRAMEBUFFER);
    if status == Gl::FRAMEBUFFER_COMPLETE {
        Ok(())
    } else {
        Err(format!("a render target is incomplete: {status:#x}"))
    }
}

struct Targets {
    width: i32,
    height: i32,
    /// The multisampled framebuffer the scene is drawn into, and its color,
    /// glow and depth buffers.
    framebuffer: WebGlFramebuffer,
    buffers: Vec<WebGlRenderbuffer>,
    color: Image,
    glow: Image,
    /// The glow at half size, quarter size, and so on.
    levels: Vec<Image>,
}

impl Targets {
    fn new(gl: &Gl, width: i32, height: i32, samples: i32) -> Result<Self, String> {
        let framebuffer = gl
            .create_framebuffer()
            .ok_or("could not create framebuffer")?;
        gl.bind_framebuffer(Gl::FRAMEBUFFER, Some(&framebuffer));
        let mut buffers = Vec::new();
        for (attachment, format) in [
            (Gl::COLOR_ATTACHMENT0, Gl::RGBA8),
            (Gl::COLOR_ATTACHMENT1, GLOW_FORMAT),
            (Gl::DEPTH_ATTACHMENT, Gl::DEPTH_COMPONENT24),
        ] {
            let buffer = gl
                .create_renderbuffer()
                .ok_or("could not create renderbuffer")?;
            gl.bind_renderbuffer(Gl::RENDERBUFFER, Some(&buffer));
            gl.renderbuffer_storage_multisample(Gl::RENDERBUFFER, samples, format, width, height);
            gl.framebuffer_renderbuffer(
                Gl::FRAMEBUFFER,
                attachment,
                Gl::RENDERBUFFER,
                Some(&buffer),
            );
            buffers.push(buffer);
        }
        draw_to_both(gl);
        complete(gl)?;
        let color = Image::new(gl, Gl::RGBA8, width, height)?;
        let glow = Image::new(gl, GLOW_FORMAT, width, height)?;
        let mut levels = Vec::new();
        let (mut w, mut h) = (width, height);
        while levels.len() < LEVELS && (levels.is_empty() || w.min(h) >= 4) {
            (w, h) = ((w / 2).max(1), (h / 2).max(1));
            levels.push(Image::new(gl, GLOW_FORMAT, w, h)?);
        }
        gl.bind_framebuffer(Gl::FRAMEBUFFER, None);
        Ok(Self {
            width,
            height,
            framebuffer,
            buffers,
            color,
            glow,
            levels,
        })
    }

    fn delete(&self, gl: &Gl) {
        gl.delete_framebuffer(Some(&self.framebuffer));
        for buffer in &self.buffers {
            gl.delete_renderbuffer(Some(buffer));
        }
        for image in [&self.color, &self.glow].into_iter().chain(&self.levels) {
            image.delete(gl);
        }
    }
}

fn draw_to_both(gl: &Gl) {
    gl.draw_buffers(&js_sys::Array::of2(
        &Gl::COLOR_ATTACHMENT0.into(),
        &Gl::COLOR_ATTACHMENT1.into(),
    ));
}

pub struct Post {
    pub settings: Settings,
    samples: i32,
    shrink: Pass,
    spread: Pass,
    composite: Pass,
    targets: Option<Targets>,
}

impl Post {
    pub fn new(gl: &Gl, settings: Settings, antialias: bool) -> Result<Self, String> {
        // Rendering into float textures is an extension, if a very common one.
        if !matches!(gl.get_extension("EXT_color_buffer_float"), Ok(Some(_))) {
            return Err("post-processing needs EXT_color_buffer_float".into());
        }
        let supported = gl
            .get_internalformat_parameter(Gl::RENDERBUFFER, GLOW_FORMAT, Gl::SAMPLES)
            .ok()
            .map(|list| js_sys::Int32Array::new(&list))
            // Listed from the most to the fewest.
            .filter(|list| list.length() > 0)
            .map_or(0, |list| list.get_index(0));
        Ok(Self {
            settings,
            samples: if antialias {
                supported.min(MAX_SAMPLES)
            } else {
                0
            },
            shrink: Pass::new(gl, include_str!("shaders/bloom_down.frag"))?,
            spread: Pass::new(gl, include_str!("shaders/bloom_up.frag"))?,
            composite: Pass::new(gl, include_str!("shaders/composite.frag"))?,
            targets: None,
        })
    }

    pub fn release(&mut self, gl: &Gl) {
        if let Some(targets) = self.targets.take() {
            targets.delete(gl);
        }
        for pass in [&self.shrink, &self.spread, &self.composite] {
            gl.delete_program(Some(&pass.program));
        }
    }

    /// Makes targets the size of the canvas. Returns whether there are any.
    pub fn prepare(&mut self, gl: &Gl) -> bool {
        let (width, height) = (gl.drawing_buffer_width(), gl.drawing_buffer_height());
        let fits = |t: &Targets| t.width == width && t.height == height;
        if !self.targets.as_ref().is_some_and(fits) {
            if let Some(old) = self.targets.take() {
                old.delete(gl);
            }
            self.targets = Targets::new(gl, width, height, self.samples).ok();
        }
        self.targets.is_some()
    }

    /// Binds and clears the targets that the scene is drawn into.
    pub fn begin(&self, gl: &Gl, background: Vec3) {
        let Some(targets) = &self.targets else { return };
        gl.bind_framebuffer(Gl::FRAMEBUFFER, Some(&targets.framebuffer));
        let color = [background.x, background.y, background.z, 1.0];
        gl.clear_bufferfv_with_f32_array(Gl::COLOR, 0, &color);
        gl.clear_bufferfv_with_f32_array(Gl::COLOR, 1, &[0.0; 4]);
        gl.clear(Gl::DEPTH_BUFFER_BIT);
    }

    /// Makes the bloom from what was drawn and puts the result on the canvas.
    pub fn finish(&self, gl: &Gl) {
        let Some(targets) = &self.targets else { return };
        self.resolve(gl, targets);

        gl.disable(Gl::DEPTH_TEST);
        gl.disable(Gl::CULL_FACE);
        gl.disable(Gl::BLEND);
        gl.bind_vertex_array(None);

        let bloom = self.settings.bloom_strength > 0.0;
        if bloom {
            gl.use_program(Some(&self.shrink.program));
            gl.uniform1i(self.shrink.u.source.as_ref(), 0);
            let mut source = &targets.glow;
            for level in &targets.levels {
                cover(gl, source, level);
                source = level;
            }
            // Back up again, each level adding onto the larger one.
            gl.use_program(Some(&self.spread.program));
            gl.uniform1i(self.spread.u.source.as_ref(), 0);
            gl.enable(Gl::BLEND);
            gl.blend_func(Gl::ONE, Gl::ONE);
            for pair in targets.levels.windows(2).rev() {
                cover(gl, &pair[1], &pair[0]);
            }
            gl.disable(Gl::BLEND);
        }

        gl.bind_framebuffer(Gl::FRAMEBUFFER, None);
        gl.viewport(0, 0, targets.width, targets.height);
        let Pass { program, u } = &self.composite;
        gl.use_program(Some(program));
        gl.active_texture(Gl::TEXTURE1);
        gl.bind_texture(Gl::TEXTURE_2D, Some(&targets.levels[0].texture));
        gl.active_texture(Gl::TEXTURE0);
        gl.bind_texture(Gl::TEXTURE_2D, Some(&targets.color.texture));
        gl.uniform1i(u.source.as_ref(), 0);
        gl.uniform1i(u.bloom.as_ref(), 1);
        // The levels were summed, so share the strength between them.
        let strength = if bloom {
            self.settings.bloom_strength / targets.levels.len() as f32
        } else {
            0.0
        };
        gl.uniform1f(u.strength.as_ref(), strength);
        gl.uniform1f(u.saturation.as_ref(), self.settings.saturation);
        gl.uniform1f(u.contrast.as_ref(), self.settings.contrast);
        gl.uniform1f(u.vignette.as_ref(), self.settings.vignette);
        gl.draw_arrays(Gl::TRIANGLES, 0, 3);
    }

    /// Averages the samples of both scene buffers into textures.
    fn resolve(&self, gl: &Gl, targets: &Targets) {
        gl.bind_framebuffer(Gl::READ_FRAMEBUFFER, Some(&targets.framebuffer));
        for (attachment, image) in [
            (Gl::COLOR_ATTACHMENT0, &targets.color),
            (Gl::COLOR_ATTACHMENT1, &targets.glow),
        ] {
            gl.read_buffer(attachment);
            gl.bind_framebuffer(Gl::DRAW_FRAMEBUFFER, Some(&image.framebuffer));
            let (w, h) = (targets.width, targets.height);
            gl.blit_framebuffer(0, 0, w, h, 0, 0, w, h, Gl::COLOR_BUFFER_BIT, Gl::NEAREST);
        }
        // The samples are not needed again, which spares tiled GPUs writing
        // them out to memory.
        let _ = gl.invalidate_framebuffer(
            Gl::READ_FRAMEBUFFER,
            &js_sys::Array::of3(
                &Gl::COLOR_ATTACHMENT0.into(),
                &Gl::COLOR_ATTACHMENT1.into(),
                &Gl::DEPTH_ATTACHMENT.into(),
            ),
        );
        gl.bind_framebuffer(Gl::FRAMEBUFFER, None);
    }
}

/// Fills `target` by running the current program over `source`.
fn cover(gl: &Gl, source: &Image, target: &Image) {
    gl.bind_framebuffer(Gl::FRAMEBUFFER, Some(&target.framebuffer));
    gl.viewport(0, 0, target.width, target.height);
    gl.active_texture(Gl::TEXTURE0);
    gl.bind_texture(Gl::TEXTURE_2D, Some(&source.texture));
    gl.draw_arrays(Gl::TRIANGLES, 0, 3);
}
