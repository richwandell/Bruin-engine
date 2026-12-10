//! Draws the interface over the finished frame, from the list `bruin-core`
//! gathers. This is all a renderer has to do to show it.

use crate::ffi::*;
use crate::passes::{bind, UI_VIEW};
use crate::texture::{self, CLAMP};
use crate::uniforms::{self, Uniforms};
use bruin_core::ui::{Ui, ATLAS_SIZE, FLOATS_PER_ITEM};

pub struct Overlay {
    atlas: Texture,
    /// The version of the glyph atlas that has been uploaded.
    uploaded: u32,
}

impl Overlay {
    pub fn new() -> Option<Self> {
        let size = ATLAS_SIZE as u32;
        Some(Self {
            atlas: texture::create(
                size,
                size,
                false,
                1,
                BGFX_TEXTURE_FORMAT_R8,
                CLAMP,
                std::ptr::null(),
            )?,
            uploaded: 0,
        })
    }

    /// Brings the atlas up to date, and sets up the view.
    pub fn upload(&mut self, ui: &Ui) {
        if ui.batches().is_empty() {
            return;
        }
        if self.uploaded != ui.atlas_version() {
            let size = ATLAS_SIZE as u16;
            // SAFETY: the atlas is `size` by `size` bytes.
            unsafe {
                bgfx_update_texture_2d(
                    self.atlas.0,
                    0,
                    0,
                    0,
                    0,
                    size,
                    size,
                    memory(ui.atlas()),
                    u16::MAX,
                );
            }
            self.uploaded = ui.atlas_version();
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn draw(
        &self,
        ui: &Ui,
        first: u32,
        count: u32,
        (width, height): (u32, u32),
        u: &Uniforms,
        image: &Texture,
        encode: bool,
        quad: &VertexBuffer,
        program: &Program,
    ) {
        let stride = (FLOATS_PER_ITEM * 4) as u16;
        let from = first as usize * FLOATS_PER_ITEM;
        let items = &ui.items()[from..from + count as usize * FLOATS_PER_ITEM];
        let scale = ui.scale();
        uniforms::set(
            &u.ui,
            &[[
                width as f32 / scale,
                height as f32 / scale,
                f32::from(u8::from(encode)),
                0.0,
            ]],
        );
        bind(0, &u.s_image, image);
        bind(1, &u.s_atlas, &self.atlas);
        // SAFETY: the instance buffer holds `count` of `stride` bytes.
        unsafe {
            bgfx_set_view_frame_buffer(UI_VIEW, bgfx_frame_buffer_handle_t { idx: NONE });
            bgfx_set_view_mode(UI_VIEW, BGFX_VIEW_MODE_SEQUENTIAL);
            bgfx_set_view_rect(UI_VIEW, 0, 0, width as u16, height as u16, 0.0, 1.0);
            if bgfx_get_avail_instance_data_buffer(count, stride) < count {
                return;
            }
            let mut buffer: bgfx_instance_data_buffer_t = std::mem::zeroed();
            bgfx_alloc_instance_data_buffer(&mut buffer, count, stride);
            std::ptr::copy_nonoverlapping(
                items.as_ptr().cast::<u8>(),
                buffer.data,
                std::mem::size_of_val(items),
            );
            bgfx_set_vertex_buffer(0, quad.0, 0, u32::MAX);
            bgfx_set_instance_data_buffer(&buffer, 0, count);
            bgfx_set_state(K_STATE_WRITE_RGB | K_STATE_PT_TRISTRIP | K_BLEND_ALPHA, 0);
            bgfx_submit(UI_VIEW, program.0, 0, DISCARD_ALL);
        }
    }
}
