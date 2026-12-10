//! The calls work with no browser, which is what a native host relies on.

use super::*;
use bruin_core::scene::Scene;
use bruin_core::ui::Ui;

/// Draws nothing and holds no textures.
struct NoRenderer;

impl Renderer for NoRenderer {
    fn render(&mut self, _: &Scene) {}
    fn draw_ui(&mut self, _: &Ui) {}
    fn resize(&mut self, _: u32, _: u32) {}
    fn aspect(&self) -> f32 {
        1.0
    }
    fn restore(&mut self) -> Result<(), String> {
        Ok(())
    }
    fn set_ray_traced_shadows(&mut self, _: bool) {}
    fn set_post_processing(&mut self, _: Option<PostSettings>) -> Result<(), String> {
        Err("not on this device".into())
    }
    fn stats(&self) -> Stats {
        Stats::default()
    }
    fn texture(&self, _: u32) -> Option<(&TextureSource, Sampling)> {
        None
    }
    fn has_texture(&self, _: u32) -> bool {
        false
    }
    fn create_texture(&mut self, _: TextureSource, _: Sampling) -> Result<u32, String> {
        Ok(1)
    }
    fn remove_texture(&mut self, _: u32) -> bool {
        false
    }
    fn remove_mesh(&mut self, _: u32) {}
}

#[test]
fn a_frame_runs_without_a_browser() {
    let mut engine = Engine::with_renderer(Box::new(NoRenderer));
    assert!(engine.step(1.0 / 60.0).is_empty());
    engine.render();
}

#[test]
fn a_bad_call_is_a_message_rather_than_a_panic() {
    let mut engine = Engine::with_renderer(Box::new(NoRenderer));
    let error = engine.destroy_texture(7).unwrap_err();
    assert_eq!(error.message(), "texture 7 does not exist");
}
