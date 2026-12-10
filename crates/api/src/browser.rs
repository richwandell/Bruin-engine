//! The few calls that take or return something only a browser has. A host
//! without one offers its own versions of these.

use wasm_bindgen::prelude::*;
use web_sys::ImageBitmap;

use crate::helpers::trim_lines;
use crate::{error, sampling, Engine, Error, ModelData, TextureSource};

#[wasm_bindgen]
impl ModelData {
    /// `buffers` holds the contents of each of [`model_buffer_uris`].
    #[wasm_bindgen(constructor)]
    pub fn new(file: &[u8], buffers: Vec<js_sys::Uint8Array>) -> Result<ModelData, Error> {
        console_error_panic_hook::set_once();
        let buffers: Vec<Vec<u8>> = buffers.iter().map(|b| b.to_vec()).collect();
        ModelData::from_buffers(file, &buffers)
    }
}

#[wasm_bindgen]
impl Engine {
    pub fn create_texture_from_bitmap(
        &mut self,
        bitmap: ImageBitmap,
        nearest: bool,
        wrap_s: u8,
        wrap_t: u8,
        srgb: bool,
    ) -> Result<u32, Error> {
        self.renderer
            .create_texture(
                TextureSource::Bitmap(bitmap),
                sampling(nearest, wrap_s, wrap_t, srgb),
            )
            .map_err(error)
    }

    /// The image a texture was made from, if it was made from one.
    pub fn texture_bitmap(&self, texture: u32) -> Result<Option<ImageBitmap>, Error> {
        Ok(match self.source(texture)? {
            TextureSource::Bitmap(bitmap) => Some(bitmap.clone()),
            TextureSource::Pixels { .. } => None,
        })
    }
}

/// The kept lines, each as its number of points followed by them. `keep(x, z)`
/// is asked about the middle of every piece, and what it throws is passed on.
#[wasm_bindgen]
pub fn trim_outline(
    polygon: &[f64],
    cutters: &[f64],
    cutter_lengths: &[u32],
    keep: &js_sys::Function,
) -> Result<Vec<f64>, JsValue> {
    let mut thrown = None;
    let lines = trim_lines(polygon, cutters, cutter_lengths, |x, z| {
        if thrown.is_some() {
            return false;
        }
        match keep.call2(&JsValue::NULL, &x.into(), &z.into()) {
            Ok(answer) => answer.is_truthy(),
            Err(error) => {
                thrown = Some(error);
                false
            }
        }
    });
    match thrown {
        Some(error) => Err(error),
        None => Ok(lines),
    }
}
