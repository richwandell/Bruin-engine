//! The browser build: a renderer, joined to the calls in `bruin-api`. The
//! `bgfx` feature picks the bgfx renderer, which is taking over from the WebGL2
//! one.

#[cfg(feature = "bgfx")]
mod canvas;
#[cfg(not(feature = "bgfx"))]
mod gl;
#[cfg(not(feature = "bgfx"))]
mod overlay;
#[cfg(not(feature = "bgfx"))]
mod post;
#[cfg(not(feature = "bgfx"))]
mod renderer;
#[cfg(not(feature = "bgfx"))]
mod tracer;

use bruin_api::{Engine, Error, Renderer};
use wasm_bindgen::prelude::*;
use web_sys::HtmlCanvasElement;

#[cfg(not(feature = "bgfx"))]
fn renderer(canvas: HtmlCanvasElement, antialias: bool) -> Result<Box<dyn Renderer>, String> {
    Ok(Box::new(renderer::WebGlRenderer::new(canvas, antialias)?))
}

#[cfg(feature = "bgfx")]
fn renderer(canvas: HtmlCanvasElement, antialias: bool) -> Result<Box<dyn Renderer>, String> {
    let surface = Box::new(canvas::Canvas::new(canvas));
    Ok(Box::new(bruin_render::BgfxRenderer::new(
        surface, antialias,
    )?))
}

/// An engine drawing into `canvas`.
#[wasm_bindgen]
pub fn create_engine(canvas: HtmlCanvasElement, antialias: bool) -> Result<Engine, Error> {
    console_error_panic_hook::set_once();
    let renderer = renderer(canvas, antialias).map_err(Error::new)?;
    Ok(Engine::with_renderer(renderer))
}
