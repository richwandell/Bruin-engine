//! Keeps the ray traced scene, built by `bruin_core::tracing`, in textures for
//! the shaders.

use crate::texture::DataTexture;
use bruin_core::scene::Scene;
use bruin_core::tracing::TraceScene;

/// Texels in a row of a data texture. Must match `tracing.sh`.
const WIDTH: u32 = 2048;

pub struct Tracer {
    pub scene: TraceScene,
    /// Nodes over instances, instances, nodes over triangles, triangles.
    pub textures: [DataTexture; 4],
    /// The `geometry_version` held by the last two textures.
    uploaded: Option<u64>,
}

impl Tracer {
    pub fn new() -> Option<Self> {
        let texture = || DataTexture::new(WIDTH, 4);
        Some(Self {
            scene: TraceScene::default(),
            textures: [texture()?, texture()?, texture()?, texture()?],
            uploaded: None,
        })
    }

    /// Rebuilds what changed since the last frame and uploads it. The scene's
    /// world transforms must be up to date.
    pub fn update(&mut self, scene: &Scene) {
        self.scene.update(scene);
        self.textures[0].upload(&self.scene.scene_nodes);
        self.textures[1].upload(&self.scene.instances);
        if self.uploaded != Some(self.scene.geometry_version) {
            self.textures[2].upload(&self.scene.mesh_nodes);
            self.textures[3].upload(&self.scene.triangles);
            self.uploaded = Some(self.scene.geometry_version);
        }
    }
}
