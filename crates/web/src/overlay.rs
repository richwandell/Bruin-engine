//! Draws the interface over the finished frame, from the list `bruin-core`
//! gathers. This is all a renderer has to do to show it.

use crate::gl;
use bruin_core::ui::{Ui, ATLAS_SIZE, FLOATS_PER_ITEM};
use web_sys::{
    WebGl2RenderingContext as Gl, WebGlBuffer, WebGlProgram, WebGlTexture, WebGlUniformLocation,
    WebGlVertexArrayObject,
};

const ATTRIBUTES: u32 = 5;

pub struct Overlay {
    program: WebGlProgram,
    size: Option<WebGlUniformLocation>,
    encode: Option<WebGlUniformLocation>,
    array: WebGlVertexArrayObject,
    buffer: WebGlBuffer,
    atlas: WebGlTexture,
    /// The version of the glyph atlas that has been uploaded.
    uploaded: u32,
}

impl Overlay {
    pub fn new(gl: &Gl) -> Result<Self, String> {
        let program = gl::program(
            gl,
            concat!("#version 300 es\n", include_str!("shaders/ui.vert")),
            concat!(
                "#version 300 es\nprecision highp float;\n",
                include_str!("shaders/ui.frag")
            ),
        )?;
        let array = gl
            .create_vertex_array()
            .ok_or("could not create vertex array")?;
        let buffer = gl.create_buffer().ok_or("could not create buffer")?;
        gl.bind_vertex_array(Some(&array));
        for attribute in 0..ATTRIBUTES {
            gl.enable_vertex_attrib_array(attribute);
            gl.vertex_attrib_divisor(attribute, 1);
        }
        gl.bind_vertex_array(None);

        let atlas = gl.create_texture().ok_or("could not create texture")?;
        gl.active_texture(Gl::TEXTURE1);
        gl.bind_texture(Gl::TEXTURE_2D, Some(&atlas));
        for (name, value) in [
            (Gl::TEXTURE_MIN_FILTER, Gl::LINEAR),
            (Gl::TEXTURE_MAG_FILTER, Gl::LINEAR),
            (Gl::TEXTURE_WRAP_S, Gl::CLAMP_TO_EDGE),
            (Gl::TEXTURE_WRAP_T, Gl::CLAMP_TO_EDGE),
        ] {
            gl.tex_parameteri(Gl::TEXTURE_2D, name, value as i32);
        }
        gl.active_texture(Gl::TEXTURE0);

        gl.use_program(Some(&program));
        gl.uniform1i(gl.get_uniform_location(&program, "u_image").as_ref(), 0);
        gl.uniform1i(gl.get_uniform_location(&program, "u_atlas").as_ref(), 1);
        Ok(Self {
            size: gl.get_uniform_location(&program, "u_size"),
            encode: gl.get_uniform_location(&program, "u_encode"),
            program,
            array,
            buffer,
            atlas,
            uploaded: 0,
        })
    }

    /// `image` binds a batch's texture to unit 0 and says if it is sampled as
    /// linear light.
    pub fn draw(
        &mut self,
        gl: &Gl,
        ui: &Ui,
        width: u32,
        height: u32,
        image: impl Fn(Option<u32>) -> bool,
    ) {
        if ui.batches().is_empty() {
            return;
        }
        gl.bind_framebuffer(Gl::FRAMEBUFFER, None);
        gl.viewport(0, 0, width as i32, height as i32);
        gl.use_program(Some(&self.program));
        let scale = ui.scale();
        gl.uniform2f(
            self.size.as_ref(),
            width as f32 / scale,
            height as f32 / scale,
        );

        gl.active_texture(Gl::TEXTURE1);
        gl.bind_texture(Gl::TEXTURE_2D, Some(&self.atlas));
        if self.uploaded != ui.atlas_version() {
            gl.pixel_storei(Gl::UNPACK_ALIGNMENT, 1);
            let size = ATLAS_SIZE as i32;
            // One that fails leaves text unseen, which beats stopping the game.
            let _ = gl.tex_image_2d_with_i32_and_i32_and_i32_and_format_and_type_and_opt_u8_array(
                Gl::TEXTURE_2D,
                0,
                Gl::R8 as i32,
                size,
                size,
                0,
                Gl::RED,
                Gl::UNSIGNED_BYTE,
                Some(ui.atlas()),
            );
            self.uploaded = ui.atlas_version();
        }

        gl.bind_vertex_array(Some(&self.array));
        gl.bind_buffer(Gl::ARRAY_BUFFER, Some(&self.buffer));
        gl.buffer_data_with_u8_array(
            Gl::ARRAY_BUFFER,
            bytemuck::cast_slice(ui.items()),
            Gl::DYNAMIC_DRAW,
        );
        gl.disable(Gl::DEPTH_TEST);
        gl.disable(Gl::CULL_FACE);
        gl.enable(Gl::BLEND);
        // The canvas stays opaque whatever is drawn on it.
        gl.blend_func_separate(
            Gl::SRC_ALPHA,
            Gl::ONE_MINUS_SRC_ALPHA,
            Gl::ONE,
            Gl::ONE_MINUS_SRC_ALPHA,
        );
        let stride = (FLOATS_PER_ITEM * 4) as i32;
        for batch in ui.batches() {
            gl.active_texture(Gl::TEXTURE0);
            let linear = image(batch.texture);
            gl.uniform1i(self.encode.as_ref(), i32::from(linear));
            // WebGL has no way to start at an instance, so the pointers move.
            for attribute in 0..ATTRIBUTES {
                let offset = batch.first as i32 * stride + attribute as i32 * 16;
                gl.vertex_attrib_pointer_with_i32(attribute, 4, Gl::FLOAT, false, stride, offset);
            }
            gl.draw_arrays_instanced(Gl::TRIANGLE_STRIP, 0, 4, batch.count as i32);
        }
        gl.bind_vertex_array(None);
        gl.disable(Gl::BLEND);
        gl.enable(Gl::CULL_FACE);
        gl.enable(Gl::DEPTH_TEST);
    }
}
