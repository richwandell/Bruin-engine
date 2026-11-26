//! Keeps the ray traced scene, built by `engine_core::tracing`, in textures for
//! the shaders.

use crate::renderer::Uniforms;
use engine_core::scene::Scene;
use engine_core::tracing::{TraceScene, NODE_FLOATS};
use web_sys::{WebGl2RenderingContext as Gl, WebGlTexture};

/// Floats in a row of a data texture: 2048 texels of four. Must match `read`
/// in `tracing.glsl`.
const ROW: usize = 2048 * 4;
/// The first of the four texture units used; the renderer's others are below.
const FIRST_UNIT: u32 = 7;

#[derive(Default)]
pub struct Tracer {
    pub scene: TraceScene,
    /// Nodes over instances, instances, nodes over triangles, triangles.
    textures: [Option<WebGlTexture>; 4],
    /// The `geometry_version` held by the last two textures.
    uploaded: Option<u64>,
}

impl Tracer {
    /// Forgets the textures of a lost context, so that they are made again.
    pub fn lost(&mut self) {
        self.textures = Default::default();
        self.uploaded = None;
    }

    pub fn release(&mut self, gl: &Gl) {
        for texture in &self.textures {
            gl.delete_texture(texture.as_ref());
        }
        self.lost();
    }

    /// Rebuilds what changed since the last frame and uploads it. The scene's
    /// world transforms must be up to date.
    pub fn update(&mut self, gl: &Gl, scene: &Scene) {
        self.scene.update(scene);
        upload(gl, &mut self.textures[0], 0, &self.scene.scene_nodes);
        upload(gl, &mut self.textures[1], 1, &self.scene.instances);
        if self.uploaded != Some(self.scene.geometry_version) {
            upload(gl, &mut self.textures[2], 2, &self.scene.mesh_nodes);
            upload(gl, &mut self.textures[3], 3, &self.scene.triangles);
            self.uploaded = Some(self.scene.geometry_version);
        }
        gl.active_texture(Gl::TEXTURE0);
    }

    /// Binds the textures and points the current program at them.
    pub fn set_uniforms(&self, gl: &Gl, u: &Uniforms) {
        let samplers = [
            &u.scene_nodes,
            &u.scene_instances,
            &u.mesh_nodes,
            &u.mesh_triangles,
        ];
        for ((unit, sampler), texture) in (FIRST_UNIT..).zip(samplers).zip(&self.textures) {
            gl.active_texture(Gl::TEXTURE0 + unit);
            gl.bind_texture(Gl::TEXTURE_2D, texture.as_ref());
            gl.uniform1i(sampler.as_ref(), unit as i32);
        }
        gl.active_texture(Gl::TEXTURE0);
        let nodes = self.scene.scene_nodes.len() / NODE_FLOATS;
        gl.uniform1i(u.trace_end.as_ref(), nodes as i32);
    }
}

/// Replaces a texture's contents with `data`, padded to whole rows.
fn upload(gl: &Gl, texture: &mut Option<WebGlTexture>, slot: u32, data: &[f32]) {
    gl.active_texture(Gl::TEXTURE0 + FIRST_UNIT + slot);
    if texture.is_none() {
        *texture = gl.create_texture();
        gl.bind_texture(Gl::TEXTURE_2D, texture.as_ref());
        // Float textures cannot be filtered, and are read with texelFetch.
        for parameter in [Gl::TEXTURE_MIN_FILTER, Gl::TEXTURE_MAG_FILTER] {
            gl.tex_parameteri(Gl::TEXTURE_2D, parameter, Gl::NEAREST as i32);
        }
    }
    gl.bind_texture(Gl::TEXTURE_2D, texture.as_ref());
    let rows = data.len().div_ceil(ROW).max(1);
    let array = js_sys::Float32Array::new_with_length((rows * ROW) as u32);
    array.subarray(0, data.len() as u32).copy_from(data);
    // A failure leaves stale shadows, which is better than stopping the game.
    let _ = gl.tex_image_2d_with_i32_and_i32_and_i32_and_format_and_type_and_opt_array_buffer_view(
        Gl::TEXTURE_2D,
        0,
        Gl::RGBA32F as i32,
        (ROW / 4) as i32,
        rows as i32,
        0,
        Gl::RGBA,
        Gl::FLOAT,
        Some(&array),
    );
}
