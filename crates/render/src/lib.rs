//! The bgfx renderer. CPU side data lives in the scene; what is on the GPU is a
//! cache that can be thrown away and made again, as after a lost context.
//!
//! One program has one bgfx, so there can be one `BgfxRenderer` at a time.

#[cfg(not(target_os = "emscripten"))]
mod capture;
mod ffi;
mod mesh;
mod overlay;
mod passes;
mod post;
mod texture;
mod tracer;
mod uniforms;

mod shaders {
    include!(concat!(env!("OUT_DIR"), "/shaders.rs"));
}

#[cfg(not(target_os = "emscripten"))]
pub use capture::{request_screenshot, take_screenshot, Screenshot};

use bruin_api::{PostSettings, Renderer, Sampling, Stats, TextureSource};
use bruin_core::arena::Arena;
use bruin_core::scene::Scene;
use bruin_core::ui::Ui;
use ffi::*;
use passes::Gpu;
use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, Ordering};
use web_sys::ImageBitmap;

/// What the renderer draws into, which differs between a browser and a window.
pub trait Surface {
    /// bgfx's name for it: a native window handle, or on the web a pointer to a
    /// canvas selector. It must stay valid while the surface does.
    fn window(&self) -> *mut c_void;
    /// The size of the picture in pixels.
    fn size(&self) -> (u32, u32);
    fn set_size(&mut self, width: u32, height: u32);
    /// The size and RGBA pixels, not premultiplied, of an image the browser
    /// decoded.
    fn pixels(&mut self, bitmap: &ImageBitmap) -> Result<(u32, u32, Vec<u8>), String>;
    /// Whether the GPU has been taken away, so that nothing can be done with it.
    fn lost(&self) -> bool;
}

/// bgfx, running. Shuts it down when dropped.
struct Device;

static RUNNING: AtomicBool = AtomicBool::new(false);

impl Device {
    fn new(window: *mut c_void, width: u32, height: u32, flags: u32) -> Result<Self, String> {
        if RUNNING.swap(true, Ordering::SeqCst) {
            return Err("only one engine can draw at a time: destroy the other first".into());
        }
        // SAFETY: the structure is filled in by `bgfx_init_ctor` before use, and
        // `window` stays valid as `Surface` promises.
        let started = unsafe {
            // Called before `init`, this keeps rendering on this thread.
            #[cfg(target_os = "macos")]
            bgfx_render_frame(0);
            let mut init: bgfx_init_t = std::mem::zeroed();
            bgfx_init_ctor(&mut init);
            init.swapChain = swap_chain(window, width, height);
            init.reset = flags;
            #[cfg(not(target_os = "emscripten"))]
            {
                init.callback = capture::callbacks();
            }
            // Instances, particles and the interface all pass through here.
            init.limits.minTransientVbSize = 32 << 20;
            bgfx_init(&init)
        };
        if started {
            Ok(Self)
        } else {
            RUNNING.store(false, Ordering::SeqCst);
            Err("WebGL2 is not available on this canvas".into())
        }
    }
}

impl Drop for Device {
    fn drop(&mut self) {
        // SAFETY: made by `new`, and everything created since has been dropped.
        unsafe { bgfx_shutdown() }
        RUNNING.store(false, Ordering::SeqCst);
    }
}

fn swap_chain(window: *mut c_void, width: u32, height: u32) -> bgfx_swap_chain_t {
    // SAFETY: bgfx's own defaults, with where and how large filled in.
    unsafe {
        let mut init: bgfx_init_t = std::mem::zeroed();
        bgfx_init_ctor(&mut init);
        let mut chain = init.swapChain;
        chain.nwh = window;
        chain.width = width.max(1);
        chain.height = height.max(1);
        chain
    }
}

struct Picture {
    /// Retained so the texture can be uploaded again after a lost context.
    source: TextureSource,
    sampling: Sampling,
}

pub struct BgfxRenderer {
    // Dropped in this order: what was made, then bgfx, then where it drew.
    gpu: Option<Gpu>,
    device: Option<Device>,
    surface: Box<dyn Surface>,
    textures: Arena<Picture>,
    flags: u32,
    /// The size the back buffer was last made.
    size: (u32, u32),
    antialias: bool,
    ray_tracing: bool,
    post: Option<PostSettings>,
    stats: Stats,
}

impl BgfxRenderer {
    pub fn new(surface: Box<dyn Surface>, antialias: bool) -> Result<Self, String> {
        let mut flags = (K_RESET_MAXANISOTROPY | K_RESET_VSYNC) as u32;
        if antialias {
            flags |= K_RESET_MSAA_X4 as u32;
        }
        let (width, height) = surface.size();
        let device = Device::new(surface.window(), width, height, flags)?;
        Ok(Self {
            gpu: Some(Gpu::new()?),
            device: Some(device),
            surface,
            textures: Arena::new(),
            flags,
            size: (width, height),
            antialias,
            ray_tracing: false,
            post: None,
            stats: Stats::default(),
        })
    }

    /// Uploads a retained picture as texture `id`.
    fn upload(&mut self, id: u32) -> Result<(), String> {
        let (Some(gpu), Some(picture)) = (&mut self.gpu, self.textures.get(id)) else {
            return Ok(());
        };
        let made = match &picture.source {
            TextureSource::Pixels {
                width,
                height,
                data,
            } => texture_from(*width, *height, data, picture.sampling),
            TextureSource::Bitmap(bitmap) => {
                // Checked first, so that a huge image is not read back in vain.
                check_size(bitmap.width(), bitmap.height())?;
                let (width, height, data) = self.surface.pixels(bitmap)?;
                texture_from(width, height, &data, picture.sampling)
            }
        };
        gpu.textures.insert(id, made?);
        Ok(())
    }
}

fn check_size(width: u32, height: u32) -> Result<(), String> {
    // SAFETY: the capabilities are set while bgfx runs.
    let limit = unsafe { (*bgfx_get_caps()).limits.maxTextureSize };
    if width > limit || height > limit {
        return Err(format!(
            "a {width}x{height} texture exceeds this device's limit of {limit}"
        ));
    }
    Ok(())
}

fn texture_from(
    width: u32,
    height: u32,
    data: &[u8],
    sampling: Sampling,
) -> Result<ffi::Texture, String> {
    check_size(width, height)?;
    let levels = texture::with_mips(width, height, data, sampling.srgb);
    texture::create(
        width,
        height,
        width > 1 || height > 1,
        1,
        BGFX_TEXTURE_FORMAT_RGBA8,
        texture::sampling_flags(sampling),
        memory(&levels),
    )
    .ok_or_else(|| "texture upload failed".into())
}

impl Renderer for BgfxRenderer {
    fn set_ray_traced_shadows(&mut self, enabled: bool) {
        self.ray_tracing = enabled;
        if let Some(gpu) = &mut self.gpu {
            if !enabled {
                gpu.tracer = None;
            }
        }
    }

    fn set_post_processing(&mut self, settings: Option<PostSettings>) -> Result<(), String> {
        if settings.is_some() && !post::supported() {
            return Err("post-processing needs float render targets".into());
        }
        self.post = settings;
        if let (None, Some(gpu)) = (settings, &mut self.gpu) {
            gpu.targets = None;
        }
        Ok(())
    }

    fn resize(&mut self, width: u32, height: u32) {
        self.surface.set_size(width.max(1), height.max(1));
    }

    fn aspect(&self) -> f32 {
        let (width, height) = self.surface.size();
        width.max(1) as f32 / height.max(1) as f32
    }

    fn texture(&self, id: u32) -> Option<(&TextureSource, Sampling)> {
        self.textures.get(id).map(|p| (&p.source, p.sampling))
    }

    fn has_texture(&self, id: u32) -> bool {
        self.textures.contains(id)
    }

    fn create_texture(&mut self, source: TextureSource, sampling: Sampling) -> Result<u32, String> {
        let id = self.textures.insert(Picture { source, sampling });
        if !self.surface.lost() {
            if let Err(error) = self.upload(id) {
                self.textures.remove(id);
                return Err(error);
            }
        }
        Ok(id)
    }

    fn remove_texture(&mut self, id: u32) -> bool {
        if let Some(gpu) = &mut self.gpu {
            gpu.textures.remove(&id);
        }
        self.textures.remove(id).is_some()
    }

    fn remove_mesh(&mut self, id: u32) {
        if let Some(gpu) = &mut self.gpu {
            gpu.meshes.remove(&id);
        }
    }

    /// bgfx cannot carry on with a restored context, so it is shut down while
    /// the old one is still lost, when freeing its objects does nothing, and
    /// started again once there is a new one.
    fn context_lost(&mut self) {
        self.gpu = None;
        self.device = None;
    }

    fn restore(&mut self) -> Result<(), String> {
        self.gpu = None;
        self.device = None;
        let (width, height) = self.surface.size();
        self.device = Some(Device::new(
            self.surface.window(),
            width,
            height,
            self.flags,
        )?);
        self.size = (width, height);
        self.gpu = Some(Gpu::new()?);
        let ids: Vec<u32> = self.textures.iter().map(|(id, _)| id).collect();
        for id in ids {
            self.upload(id)?;
        }
        Ok(())
    }

    fn render(&mut self, scene: &Scene) {
        if self.surface.lost() {
            return;
        }
        let size = self.surface.size();
        if size != self.size {
            self.size = size;
            let chain = swap_chain(self.surface.window(), size.0, size.1);
            // SAFETY: bgfx is running and `chain` describes the same surface.
            unsafe { bgfx_reset(self.flags, &chain) }
        }
        let aspect = self.aspect();
        let Some(gpu) = &mut self.gpu else { return };
        self.stats = gpu.draw_scene(
            scene,
            &passes::View {
                width: size.0.max(1),
                height: size.1.max(1),
                aspect,
                antialias: self.antialias,
                ray_tracing: self.ray_tracing,
                post: self.post,
            },
        );
    }

    fn draw_ui(&mut self, ui: &Ui) {
        if self.surface.lost() {
            return;
        }
        let (width, height) = self.surface.size();
        let textures = &self.textures;
        if let Some(gpu) = &mut self.gpu {
            gpu.draw_ui(ui, width.max(1), height.max(1), |id| {
                textures.get(id).is_some_and(|p| p.sampling.srgb)
            });
        }
    }

    fn present(&mut self) {
        if !self.surface.lost() && self.gpu.is_some() {
            // SAFETY: bgfx is running.
            unsafe {
                bgfx_frame(0);
            }
        }
    }

    fn stats(&self) -> Stats {
        self.stats
    }
}
