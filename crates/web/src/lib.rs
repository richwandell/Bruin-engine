//! The browser build: a WebGL2 renderer, joined to the calls in `bruin-api`.

mod gl;
mod overlay;
mod post;
mod renderer;
mod tracer;

use bruin_api::{Engine, Error};
use wasm_bindgen::prelude::*;
use web_sys::HtmlCanvasElement;

/// An engine drawing into `canvas`.
#[wasm_bindgen]
pub fn create_engine(canvas: HtmlCanvasElement, antialias: bool) -> Result<Engine, Error> {
    console_error_panic_hook::set_once();
    let renderer = renderer::WebGlRenderer::new(canvas, antialias).map_err(Error::new)?;
    Ok(Engine::with_renderer(Box::new(renderer)))
}
