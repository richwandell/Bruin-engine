//! The browser build: the bgfx renderer drawing into a canvas, joined to the
//! calls in `bruin-api`.

mod canvas;

use bruin_api::{Engine, Error};
use bruin_render::BgfxRenderer;
use wasm_bindgen::prelude::*;
use web_sys::HtmlCanvasElement;

/// An engine drawing into `canvas`.
#[wasm_bindgen]
pub fn create_engine(canvas: HtmlCanvasElement, antialias: bool) -> Result<Engine, Error> {
    console_error_panic_hook::set_once();
    let surface = Box::new(canvas::Canvas::new(canvas));
    let renderer = BgfxRenderer::new(surface, antialias).map_err(Error::new)?;
    Ok(Engine::with_renderer(Box::new(renderer)))
}
