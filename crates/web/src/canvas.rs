//! The canvas as something the bgfx renderer can draw into.

use bruin_render::Surface;
use std::ffi::c_void;
use wasm_bindgen::{JsCast, JsValue};
use web_sys::{HtmlCanvasElement, ImageBitmap, OffscreenCanvas, WebGl2RenderingContext as Gl};

/// What Emscripten knows the canvas by. The wrapper `build-wasm.mjs` writes
/// registers the element under this name.
const TARGET: &std::ffi::CStr = c"!bruin";

pub struct Canvas {
    canvas: HtmlCanvasElement,
    /// A context of its own for reading images, so as not to disturb bgfx's.
    reader: Option<Gl>,
}

impl Canvas {
    pub fn new(canvas: HtmlCanvasElement) -> Self {
        Self {
            canvas,
            reader: None,
        }
    }
}

fn webgl2(context: Result<Option<js_sys::Object>, JsValue>) -> Option<Gl> {
    context.ok().flatten().and_then(|c| c.dyn_into::<Gl>().ok())
}

impl Surface for Canvas {
    fn window(&self) -> *mut c_void {
        TARGET.as_ptr().cast_mut().cast()
    }

    fn size(&self) -> (u32, u32) {
        (self.canvas.width(), self.canvas.height())
    }

    fn set_size(&mut self, width: u32, height: u32) {
        self.canvas.set_width(width);
        self.canvas.set_height(height);
    }

    fn lost(&self) -> bool {
        // The context bgfx made: asking again returns the same one.
        webgl2(self.canvas.get_context("webgl2")).is_none_or(|gl| gl.is_context_lost())
    }

    /// Uploads the image to a texture and reads that back, which keeps colors
    /// exact where they are see-through; a 2D canvas would not.
    fn pixels(&mut self, bitmap: &ImageBitmap) -> Result<(u32, u32, Vec<u8>), String> {
        let failed = || "the image could not be read".to_string();
        if self.reader.as_ref().is_none_or(Gl::is_context_lost) {
            let canvas = OffscreenCanvas::new(1, 1).map_err(|_| failed())?;
            self.reader = webgl2(canvas.get_context("webgl2"));
        }
        let gl = self.reader.as_ref().ok_or_else(failed)?;
        let (width, height) = (bitmap.width(), bitmap.height());
        let texture = gl.create_texture().ok_or_else(failed)?;
        let framebuffer = gl.create_framebuffer().ok_or_else(failed)?;
        gl.bind_texture(Gl::TEXTURE_2D, Some(&texture));
        let uploaded = gl.tex_image_2d_with_u32_and_u32_and_image_bitmap(
            Gl::TEXTURE_2D,
            0,
            Gl::RGBA as i32,
            Gl::RGBA,
            Gl::UNSIGNED_BYTE,
            bitmap,
        );
        gl.bind_framebuffer(Gl::FRAMEBUFFER, Some(&framebuffer));
        gl.framebuffer_texture_2d(
            Gl::FRAMEBUFFER,
            Gl::COLOR_ATTACHMENT0,
            Gl::TEXTURE_2D,
            Some(&texture),
            0,
        );
        let mut data = vec![0; width as usize * height as usize * 4];
        let read = gl.read_pixels_with_opt_u8_array(
            0,
            0,
            width as i32,
            height as i32,
            Gl::RGBA,
            Gl::UNSIGNED_BYTE,
            Some(&mut data),
        );
        gl.delete_framebuffer(Some(&framebuffer));
        gl.delete_texture(Some(&texture));
        if uploaded.is_err() || read.is_err() {
            return Err(failed());
        }
        Ok((width, height, data))
    }
}
