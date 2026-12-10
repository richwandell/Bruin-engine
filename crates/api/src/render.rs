//! What the engine asks of whatever draws it.

use bruin_core::scene::Scene;
use bruin_core::ui::Ui;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Wrap {
    Repeat,
    Clamp,
    Mirror,
}

#[derive(Clone, Copy)]
pub struct Sampling {
    pub nearest: bool,
    pub wrap_s: Wrap,
    pub wrap_t: Wrap,
    /// Color data that must be converted to linear light when sampled.
    pub srgb: bool,
}

pub enum TextureSource {
    Pixels {
        width: u32,
        height: u32,
        data: Vec<u8>,
    },
    /// An image the browser decoded. Only a browser can make one.
    Bitmap(web_sys::ImageBitmap),
}

/// Post-processing, while it is on.
#[derive(Clone, Copy)]
pub struct PostSettings {
    pub bloom_strength: f32,
    pub bloom_threshold: f32,
    pub saturation: f32,
    pub contrast: f32,
    pub vignette: f32,
}

/// What the last frame took to draw.
#[derive(Clone, Copy, Default)]
pub struct Stats {
    pub draw_calls: u32,
    pub triangles: u32,
    /// What rays could hit, when ray tracing.
    pub traced_instances: u32,
    pub traced_triangles: u32,
}

/// Draws a scene. Meshes are read from the scene when first drawn; textures are
/// created here, and their handles are what materials refer to.
pub trait Renderer {
    /// Draws the scene as its world transforms stand.
    fn render(&mut self, scene: &Scene);
    /// Draws the interface over the finished frame.
    fn draw_ui(&mut self, ui: &Ui);
    /// Called once the frame is complete, for a renderer that shows it itself.
    fn present(&mut self) {}
    /// Sets the size of the picture in pixels.
    fn resize(&mut self, width: u32, height: u32);
    /// The picture's width divided by its height.
    fn aspect(&self) -> f32;
    /// Told as soon as the device is lost, before it comes back.
    fn context_lost(&mut self) {}
    /// Rebuilds every GPU object after the device was lost.
    fn restore(&mut self) -> Result<(), String>;
    fn set_ray_traced_shadows(&mut self, enabled: bool);
    /// Turns post-processing on with these settings, or off with `None`. Fails
    /// if the device cannot render to the textures it needs.
    fn set_post_processing(&mut self, settings: Option<PostSettings>) -> Result<(), String>;
    fn stats(&self) -> Stats;
    /// A texture's picture and how it is sampled.
    fn texture(&self, id: u32) -> Option<(&TextureSource, Sampling)>;
    fn has_texture(&self, id: u32) -> bool;
    fn create_texture(&mut self, source: TextureSource, sampling: Sampling) -> Result<u32, String>;
    /// Returns whether there was such a texture.
    fn remove_texture(&mut self, id: u32) -> bool;
    /// Frees what was kept for a mesh that has left the scene.
    fn remove_mesh(&mut self, id: u32);
}
