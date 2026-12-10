//! bgfx's C API, and what makes it safe to hold onto.

#[allow(
    non_camel_case_types,
    non_snake_case,
    non_upper_case_globals,
    dead_code,
    unused_imports
)]
mod bindings {
    include!(concat!(env!("OUT_DIR"), "/bgfx.rs"));
}

pub use bindings::*;

/// The handle that means none.
pub const NONE: u16 = u16::MAX;
/// Use the sampling a texture was made with.
pub const OWN_SAMPLING: u32 = u32::MAX;
/// Everything set up for a draw is forgotten once it is submitted.
pub const DISCARD_ALL: u8 = 0xff;

/// A copy of `data` that bgfx frees when it has used it.
pub fn memory<T: bytemuck::NoUninit>(data: &[T]) -> *const bgfx_memory_t {
    let bytes: &[u8] = bytemuck::cast_slice(data);
    // SAFETY: bgfx copies the bytes before this returns.
    unsafe { bgfx_copy(bytes.as_ptr().cast(), bytes.len() as u32) }
}

/// Declares a handle that destroys what it names when it is dropped.
macro_rules! owned {
    ($name:ident, $handle:ident, $destroy:ident) => {
        pub struct $name(pub $handle);

        impl Drop for $name {
            fn drop(&mut self) {
                if self.0.idx != $crate::ffi::NONE {
                    // SAFETY: the handle was made by bgfx and is dropped once.
                    unsafe { $destroy(self.0) }
                }
            }
        }
    };
}

owned!(
    VertexBuffer,
    bgfx_vertex_buffer_handle_t,
    bgfx_destroy_vertex_buffer
);
owned!(
    IndexBuffer,
    bgfx_index_buffer_handle_t,
    bgfx_destroy_index_buffer
);
owned!(Texture, bgfx_texture_handle_t, bgfx_destroy_texture);
owned!(Uniform, bgfx_uniform_handle_t, bgfx_destroy_uniform);
owned!(Program, bgfx_program_handle_t, bgfx_destroy_program);
owned!(
    FrameBuffer,
    bgfx_frame_buffer_handle_t,
    bgfx_destroy_frame_buffer
);
