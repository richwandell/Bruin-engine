//! What is on the GPU, and how a frame is drawn with it: the shadow map, then
//! opaque batches, the sky, transparent objects back to front and particles.

use crate::ffi::*;
use crate::mesh::{self, GpuMesh};
use crate::overlay::Overlay;
use crate::post::{self, Targets};
use crate::shaders;
use crate::texture::{self, DataTexture, CLAMP};
use crate::tracer::Tracer;
use crate::uniforms::{self, Frame, FrameSetup, Uniforms};
use bruin_api::{PostSettings, Stats};
use bruin_core::geometry::Geometry;
use bruin_core::glam::{Mat4, Vec3};
use bruin_core::material::{Material, Surface, TextureSlot};
use bruin_core::particles::FLOATS_PER_PARTICLE;
use bruin_core::render_list::{Batch, RenderList, FLOATS_PER_INSTANCE};
use bruin_core::scene::Scene;
use bruin_core::ui::Ui;
use std::collections::hash_map::Entry;
use std::collections::HashMap;

pub const SHADOW_VIEW: bgfx_view_id_t = 0;
pub const SCENE_VIEW: bgfx_view_id_t = 1;
/// The bloom's passes take the views from here.
pub const DOWN_VIEW: bgfx_view_id_t = 2;
pub const UP_VIEW: bgfx_view_id_t = 8;
pub const COMPOSITE_VIEW: bgfx_view_id_t = 14;
pub const UI_VIEW: bgfx_view_id_t = 15;

const SHADOW_MAP_SIZE: u32 = 2048;
/// bgfx wants instance data in whole vec4s.
const INSTANCE_STRIDE: u16 = 80;

/// How the frame is to be drawn.
pub struct View {
    pub width: u32,
    pub height: u32,
    pub aspect: f32,
    pub antialias: bool,
    pub ray_tracing: bool,
    pub post: Option<PostSettings>,
}

pub struct Programs {
    pub standard: Program,
    pub terrain: Program,
    pub water: Program,
    pub sky: Program,
    pub shadow: Program,
    pub particle: Program,
    pub bloom_down: Program,
    pub bloom_up: Program,
    pub composite: Program,
    pub ui: Program,
}

fn program(vertex: &[u8], fragment: &[u8]) -> Result<Program, String> {
    // SAFETY: the bytes are a compiled shader, copied by bgfx.
    let program = unsafe {
        bgfx_create_program(
            bgfx_create_shader(memory(vertex)),
            bgfx_create_shader(memory(fragment)),
            true,
        )
    };
    if program.idx == NONE {
        Err("a shader program could not be made".into())
    } else {
        Ok(Program(program))
    }
}

impl Programs {
    fn new() -> Result<Self, String> {
        use shaders::*;
        Ok(Self {
            standard: program(VS_MESH, FS_STANDARD)?,
            terrain: program(VS_MESH, FS_TERRAIN)?,
            water: program(VS_WATER, FS_WATER)?,
            sky: program(VS_SKY, FS_SKY)?,
            shadow: program(VS_SHADOW, FS_SHADOW)?,
            particle: program(VS_PARTICLE, FS_PARTICLE)?,
            bloom_down: program(VS_SCREEN, FS_BLOOM_DOWN)?,
            bloom_up: program(VS_SCREEN, FS_BLOOM_UP)?,
            composite: program(VS_SCREEN, FS_COMPOSITE)?,
            ui: program(VS_UI, FS_UI)?,
        })
    }
}

/// Everything made through bgfx, except the textures of the interface's atlas.
pub struct Gpu {
    pub programs: Programs,
    pub uniforms: Uniforms,
    pub meshes: HashMap<u32, GpuMesh>,
    pub textures: HashMap<u32, Texture>,
    pub tracer: Option<Tracer>,
    /// The offscreen targets, while post-processing.
    pub targets: Option<Targets>,
    pub overlay: Overlay,
    /// One triangle covering the screen.
    pub triangle: VertexBuffer,
    /// The corners of a square, as a strip.
    pub quad: VertexBuffer,
    white: Texture,
    /// Bound where rays are not cast, so that the samplers have a texture.
    no_data: Texture,
    /// Bound where a mesh has no morph targets, likewise.
    no_morphs: Texture,
    joints: DataTexture,
    morph_pairs: DataTexture,
    // The frame buffer goes before the texture it draws into.
    shadow_buffer: FrameBuffer,
    shadow_map: Texture,
}

fn corners(points: &[[f32; 2]]) -> Result<VertexBuffer, String> {
    let layout = mesh::layout(&[(BGFX_ATTRIB_POSITION, 2, BGFX_ATTRIB_TYPE_FLOAT, false)]);
    // SAFETY: the data matches the layout.
    let buffer = unsafe { bgfx_create_vertex_buffer(memory(points), &layout, 0) };
    if buffer.idx == NONE {
        Err("could not create buffer".into())
    } else {
        Ok(VertexBuffer(buffer))
    }
}

/// The projection for the device's range of depth. The engine's runs -1..1, as
/// OpenGL's; Metal's and Direct3D's run 0..1.
fn device_depth(projection: Mat4) -> Mat4 {
    // SAFETY: the capabilities are set while bgfx runs.
    if unsafe { (*bgfx_get_caps()).homogeneousDepth } {
        return projection;
    }
    let mut half = Mat4::IDENTITY;
    half.z_axis.z = 0.5;
    half.w_axis.z = 0.5;
    half * projection
}

fn set_transform(view: bgfx_view_id_t, camera: Mat4, projection: Mat4) {
    let (camera, projection) = (
        camera.to_cols_array(),
        device_depth(projection).to_cols_array(),
    );
    // SAFETY: two matrices of sixteen floats, which bgfx copies.
    unsafe {
        bgfx_set_view_transform(view, camera.as_ptr().cast(), projection.as_ptr().cast());
    }
}

fn material<'a>(scene: &'a Scene, batch: &Batch) -> &'a Material {
    batch
        .material
        .and_then(|id| scene.materials.get(id))
        .unwrap_or(&scene.default_material)
}

/// The batch's instances, in memory that lasts this frame.
fn instances(list: &RenderList, batch: &Batch) -> Option<bgfx_instance_data_buffer_t> {
    let count = batch.instance_count;
    // SAFETY: the buffer is only written within the size asked for.
    unsafe {
        if count == 0 || bgfx_get_avail_instance_data_buffer(count, INSTANCE_STRIDE) < count {
            return None;
        }
        let mut buffer: bgfx_instance_data_buffer_t = std::mem::zeroed();
        bgfx_alloc_instance_data_buffer(&mut buffer, count, INSTANCE_STRIDE);
        let stride = INSTANCE_STRIDE as usize;
        std::ptr::write_bytes(buffer.data, 0, count as usize * stride);
        for i in 0..count as usize {
            let from = (batch.first_instance as usize + i) * FLOATS_PER_INSTANCE;
            let values = &list.instances[from..from + FLOATS_PER_INSTANCE];
            std::ptr::copy_nonoverlapping(
                values.as_ptr().cast::<u8>(),
                buffer.data.add(i * stride),
                std::mem::size_of_val(values),
            );
        }
        Some(buffer)
    }
}

/// Which side of a triangle is its front, and whether the back is drawn.
fn facing(mirrored: bool, double_sided: bool) -> u64 {
    let front = if mirrored { 0 } else { K_STATE_FRONT_CCW };
    // With the front set, this culls the back.
    let cull = if double_sided { 0 } else { K_STATE_CULL_CCW };
    front | cull
}

impl Gpu {
    pub fn new() -> Result<Self, String> {
        let failed = || "could not create texture".to_string();
        let white = texture::create(
            1,
            1,
            false,
            1,
            BGFX_TEXTURE_FORMAT_RGBA8,
            K_TEXTURE_SRGB,
            memory(&[255u8; 4]),
        )
        .ok_or_else(failed)?;
        let no_data = texture::create(
            1,
            1,
            false,
            1,
            BGFX_TEXTURE_FORMAT_RGBA32F,
            texture::NEAREST,
            memory(&[0.0f32; 4]),
        )
        .ok_or_else(failed)?;
        let shadow_map = texture::create(
            SHADOW_MAP_SIZE,
            SHADOW_MAP_SIZE,
            false,
            1,
            BGFX_TEXTURE_FORMAT_D24,
            K_TEXTURE_RT | CLAMP | K_SAMPLER_COMPARE_LEQUAL,
            std::ptr::null(),
        )
        .ok_or_else(failed)?;
        // SAFETY: one attachment, which this struct keeps alive.
        let shadow_buffer =
            unsafe { bgfx_create_frame_buffer_from_handles(1, &shadow_map.0, false) };
        if shadow_buffer.idx == NONE {
            return Err("the shadow framebuffer is incomplete".into());
        }
        Ok(Self {
            programs: Programs::new()?,
            uniforms: Uniforms::new(),
            meshes: HashMap::new(),
            textures: HashMap::new(),
            tracer: None,
            targets: None,
            overlay: Overlay::new().ok_or_else(failed)?,
            triangle: corners(&[[-1.0, -1.0], [3.0, -1.0], [-1.0, 3.0]])?,
            quad: corners(&[[-1.0, -1.0], [1.0, -1.0], [-1.0, 1.0], [1.0, 1.0]])?,
            white,
            no_data,
            no_morphs: mesh::morph_texture(2, &[Vec::new()]).ok_or_else(failed)?,
            joints: DataTexture::new(1024, 4).ok_or_else(failed)?,
            morph_pairs: DataTexture::new(1024, 2).ok_or_else(failed)?,
            shadow_buffer: FrameBuffer(shadow_buffer),
            shadow_map,
        })
    }

    /// Call `scene.update_world_transforms` before this.
    pub fn draw_scene(&mut self, scene: &Scene, view: &View) -> Stats {
        let mut stats = Stats::default();
        let environment = &scene.environment;
        let camera = &scene.camera;
        let projection = camera.projection_matrix(view.aspect);
        let view_projection = camera.view_projection(view.aspect);
        let shadow_matrix = (environment.sun.cast_shadows && environment.sun.intensity > 0.0)
            .then(|| environment.sun.shadow_matrix(camera, SHADOW_MAP_SIZE));

        // Rays only serve the sun's shadows, so skip the work without those.
        let casting = view.ray_tracing && shadow_matrix.is_some();
        if casting && self.tracer.is_none() {
            self.tracer = Tracer::new();
        }
        let traced = match &mut self.tracer {
            Some(tracer) if casting => {
                tracer.update(scene);
                stats.traced_instances = tracer.scene.entities as u32;
                stats.traced_triangles = tracer.scene.instanced_triangles as u32;
                Some(&tracer.scene)
            }
            _ => None,
        };
        let trace_end = traced.map(|t| t.scene_nodes.len() / bruin_core::tracing::NODE_FLOATS);
        let list = RenderList::build(scene, view_projection, shadow_matrix, traced);

        // Upload meshes on first use.
        for batch in list
            .shadow
            .iter()
            .chain(&list.opaque)
            .chain(&list.transparent)
        {
            if let Entry::Vacant(slot) = self.meshes.entry(batch.mesh) {
                let made = scene
                    .meshes
                    .get(batch.mesh)
                    .and_then(|g: &Geometry| GpuMesh::new(g));
                if let Some(mesh) = made {
                    slot.insert(mesh);
                }
            }
        }
        self.joints.upload(&list.joints);
        self.morph_pairs.upload(&list.morphs);

        // The targets are dropped if they cannot be made, so that the scene is
        // still drawn.
        let size = (view.width, view.height);
        match view.post {
            Some(_) => {
                if !self.targets.as_ref().is_some_and(|t| t.fits(size)) {
                    self.targets = Targets::new(size.0, size.1, view.antialias);
                }
            }
            None => self.targets = None,
        }

        // SAFETY: bgfx's `caps` are set while it runs.
        let flip_v = !unsafe { (*bgfx_get_caps()).originBottomLeft };
        let setup = FrameSetup {
            shadow_matrix,
            trace_end,
            bloom_threshold: view.post.map_or(0.0, |p| p.bloom_threshold),
            flip_v,
            shadow_map_size: SHADOW_MAP_SIZE,
        };
        let frame = Frame::new(scene, &list, &setup);

        if let Some(matrix) = shadow_matrix {
            self.shadow_pass(scene, &list, matrix, &frame, &mut stats);
        }

        // SAFETY: the view's settings name handles this struct owns.
        unsafe {
            let background = environment.background;
            let flags = (K_CLEAR_COLOR | K_CLEAR_DEPTH) as u16;
            match &self.targets {
                Some(targets) => {
                    let first = [background.x, background.y, background.z, 1.0];
                    bgfx_set_palette_color(0, first.as_ptr());
                    bgfx_set_palette_color(1, [0.0f32; 4].as_ptr());
                    bgfx_set_view_clear_mrt(
                        SCENE_VIEW, flags, 1.0, 0, 0, 1, 255, 255, 255, 255, 255, 255,
                    );
                    bgfx_set_view_frame_buffer(SCENE_VIEW, targets.scene.0);
                }
                None => {
                    let byte = |v: f32| (v.clamp(0.0, 1.0) * 255.0 + 0.5) as u32;
                    let color = byte(background.x) << 24
                        | byte(background.y) << 16
                        | byte(background.z) << 8
                        | 0xff;
                    bgfx_set_view_clear(SCENE_VIEW, flags, color, 1.0, 0);
                    bgfx_set_view_frame_buffer(
                        SCENE_VIEW,
                        bgfx_frame_buffer_handle_t { idx: NONE },
                    );
                }
            }
            bgfx_set_view_mode(SCENE_VIEW, BGFX_VIEW_MODE_SEQUENTIAL);
            bgfx_set_view_rect(
                SCENE_VIEW,
                0,
                0,
                view.width as u16,
                view.height as u16,
                0.0,
                1.0,
            );
            set_transform(SCENE_VIEW, camera.view_matrix(), projection);
            bgfx_touch(SCENE_VIEW);
        }

        for batch in &list.opaque {
            self.draw_batch(scene, &list, batch, &frame, K_STATE_WRITE_Z, &mut stats);
        }
        if environment.sky.is_some() {
            self.draw_sky(&frame);
            stats.draw_calls += 1;
        }
        for batch in &list.transparent {
            self.draw_batch(scene, &list, batch, &frame, K_BLEND_ALPHA, &mut stats);
        }
        self.draw_particles(scene, &frame, &mut stats);

        if let (Some(targets), Some(settings)) = (&self.targets, view.post) {
            post::finish(self, targets, settings);
        }
        stats
    }

    fn shadow_pass(
        &self,
        scene: &Scene,
        list: &RenderList,
        matrix: Mat4,
        frame: &Frame,
        stats: &mut Stats,
    ) {
        let u = &self.uniforms;
        // SAFETY: handles owned by `self`, which outlive the frame.
        unsafe {
            bgfx_set_view_frame_buffer(SHADOW_VIEW, self.shadow_buffer.0);
            bgfx_set_view_clear(SHADOW_VIEW, K_CLEAR_DEPTH as u16, 0, 1.0, 0);
            let size = SHADOW_MAP_SIZE as u16;
            bgfx_set_view_rect(SHADOW_VIEW, 0, 0, size, size, 0.0, 1.0);
            // The same wind and joints as the view, but seen from the sun.
            set_transform(SHADOW_VIEW, Mat4::IDENTITY, matrix);
            bgfx_touch(SHADOW_VIEW);
        }
        for batch in &list.shadow {
            let Some(mesh) = self.meshes.get(&batch.mesh) else {
                continue;
            };
            let Some(buffer) = instances(list, batch) else {
                continue;
            };
            let m = material(scene, batch);
            frame.set(u);
            uniforms::set(&u.material, &uniforms::material(m, scene));
            self.bind(0, &u.s_texture, m.texture(TextureSlot::BaseColor));
            self.bind_deforms(mesh);
            let state = K_STATE_WRITE_Z
                | K_STATE_DEPTH_TEST_LEQUAL
                | facing(batch.mirrored, m.double_sided);
            self.submit_mesh(SHADOW_VIEW, &self.programs.shadow, mesh, &buffer, state);
            stats.draw_calls += 1;
        }
    }

    fn submit_mesh(
        &self,
        view: bgfx_view_id_t,
        program: &Program,
        mesh: &GpuMesh,
        buffer: &bgfx_instance_data_buffer_t,
        state: u64,
    ) {
        // SAFETY: handles owned by `self`, which outlive the frame.
        unsafe {
            bgfx_set_vertex_buffer(0, mesh.vertices.0, 0, u32::MAX);
            bgfx_set_index_buffer(mesh.indices.0, 0, u32::MAX);
            bgfx_set_instance_data_buffer(buffer, 0, buffer.num);
            bgfx_set_state(state, 0);
            bgfx_submit(view, program.0, 0, DISCARD_ALL);
        }
    }

    /// Binds a game's texture, or white, to a stage.
    fn bind(&self, stage: u8, sampler: &Uniform, texture: Option<u32>) {
        let texture = texture
            .and_then(|id| self.textures.get(&id))
            .unwrap_or(&self.white);
        bind(stage, sampler, texture);
    }

    /// What the mesh vertex shaders read.
    fn bind_deforms(&self, mesh: &GpuMesh) {
        let u = &self.uniforms;
        bind(6, &u.s_joints, &self.joints.texture);
        bind(
            14,
            &u.s_morph_deltas,
            mesh.morphs.as_ref().unwrap_or(&self.no_morphs),
        );
        bind(15, &u.s_morph_pairs, &self.morph_pairs.texture);
    }

    /// What lit surfaces read to find the sun's shadows.
    fn bind_shadows(&self) {
        let u = &self.uniforms;
        bind(1, &u.s_shadow_map, &self.shadow_map);
        let samplers = [
            &u.s_scene_nodes,
            &u.s_scene_instances,
            &u.s_mesh_nodes,
            &u.s_mesh_triangles,
        ];
        for (i, sampler) in samplers.into_iter().enumerate() {
            let texture = self
                .tracer
                .as_ref()
                .map_or(&self.no_data, |t| &t.textures[i].texture);
            bind(7 + i as u8, sampler, texture);
        }
    }

    fn draw_batch(
        &self,
        scene: &Scene,
        list: &RenderList,
        batch: &Batch,
        frame: &Frame,
        blending: u64,
        stats: &mut Stats,
    ) {
        let Some(mesh) = self.meshes.get(&batch.mesh) else {
            return;
        };
        let Some(buffer) = instances(list, batch) else {
            return;
        };
        let m = material(scene, batch);
        let u = &self.uniforms;
        let mut double_sided = m.double_sided;
        frame.set(u);
        uniforms::set(&u.material, &uniforms::material(m, scene));
        self.bind_shadows();
        let program = match m.surface {
            Surface::Standard => {
                for (stage, sampler, slot) in [
                    (0, &u.s_texture, TextureSlot::BaseColor),
                    (
                        2,
                        &u.s_metallic_roughness_map,
                        TextureSlot::MetallicRoughness,
                    ),
                    (3, &u.s_normal_map, TextureSlot::Normal),
                    (4, &u.s_occlusion_map, TextureSlot::Occlusion),
                    (5, &u.s_emissive_map, TextureSlot::Emissive),
                ] {
                    self.bind(stage, sampler, m.texture(slot));
                }
                self.bind_deforms(mesh);
                &self.programs.standard
            }
            Surface::Terrain => {
                // The layers and their maps take stages terrain does not need.
                let layers = [&u.s_layer0, &u.s_layer1, &u.s_layer2, &u.s_layer3];
                for ((stage, sampler), texture) in
                    [0, 2, 3, 4].into_iter().zip(layers).zip(m.layers)
                {
                    self.bind(stage, sampler, texture);
                }
                let surfaces = [&u.s_surface0, &u.s_surface1, &u.s_surface2, &u.s_surface3];
                for ((stage, sampler), texture) in [5, 11, 12, 13]
                    .into_iter()
                    .zip(surfaces)
                    .zip(m.surface_maps)
                {
                    self.bind(stage, sampler, texture);
                }
                self.bind_deforms(mesh);
                &self.programs.terrain
            }
            Surface::Water => {
                // Also visible from below, when swimming.
                double_sided = true;
                &self.programs.water
            }
        };
        let state = K_STATE_WRITE_RGB
            | K_STATE_DEPTH_TEST_LEQUAL
            | K_STATE_MSAA
            | blending
            | facing(batch.mirrored, double_sided);
        self.submit_mesh(SCENE_VIEW, program, mesh, &buffer, state);
        stats.draw_calls += 1;
        stats.triangles += mesh.index_count / 3 * batch.instance_count;
    }

    /// Fills the pixels that nothing has been drawn on.
    fn draw_sky(&self, frame: &Frame) {
        frame.set(&self.uniforms);
        // SAFETY: handles owned by `self`.
        unsafe {
            bgfx_set_vertex_buffer(0, self.triangle.0, 0, u32::MAX);
            bgfx_set_state(
                K_STATE_WRITE_RGB | K_STATE_DEPTH_TEST_LEQUAL | K_STATE_MSAA,
                0,
            );
            bgfx_submit(SCENE_VIEW, self.programs.sky.0, 0, DISCARD_ALL);
        }
    }

    /// Draws over everything else, tested against depth but not writing it.
    fn draw_particles(&self, scene: &Scene, frame: &Frame, stats: &mut Stats) {
        let camera = &scene.camera;
        let u = &self.uniforms;
        let mut values = Vec::new();
        let stride = (FLOATS_PER_PARTICLE * 4) as u16;
        for (_, system) in scene.particles.iter() {
            if system.is_empty() {
                continue;
            }
            values.clear();
            system.instances(camera.forward(), &mut values);
            let count = system.len() as u32;
            let settings = &system.settings;
            let right = camera.rotation * Vec3::X;
            let up = camera.rotation * Vec3::Y;
            frame.set(u);
            uniforms::set(
                &u.particle,
                &[
                    [right.x, right.y, right.z, 0.0],
                    [up.x, up.y, up.z, 0.0],
                    [
                        settings.glow,
                        f32::from(u8::from(settings.additive)),
                        0.0,
                        0.0,
                    ],
                ],
            );
            self.bind_shadows();
            let blend = if settings.additive {
                K_BLEND_ADD
            } else {
                K_BLEND_ALPHA
            };
            // SAFETY: the instance buffer holds `count` of `stride` bytes.
            unsafe {
                if bgfx_get_avail_instance_data_buffer(count, stride) < count {
                    continue;
                }
                let mut buffer: bgfx_instance_data_buffer_t = std::mem::zeroed();
                bgfx_alloc_instance_data_buffer(&mut buffer, count, stride);
                std::ptr::copy_nonoverlapping(
                    values.as_ptr().cast::<u8>(),
                    buffer.data,
                    std::mem::size_of_val(values.as_slice()),
                );
                bgfx_set_vertex_buffer(0, self.quad.0, 0, u32::MAX);
                bgfx_set_instance_data_buffer(&buffer, 0, count);
                bgfx_set_state(
                    K_STATE_WRITE_RGB
                        | K_STATE_DEPTH_TEST_LEQUAL
                        | K_STATE_MSAA
                        | K_STATE_PT_TRISTRIP
                        | blend,
                    0,
                );
                bgfx_submit(SCENE_VIEW, self.programs.particle.0, 0, DISCARD_ALL);
            }
            stats.draw_calls += 1;
            stats.triangles += count * 2;
        }
    }

    /// `linear` says whether a texture is sampled as linear light.
    pub fn draw_ui(&mut self, ui: &Ui, width: u32, height: u32, linear: impl Fn(u32) -> bool) {
        self.overlay.upload(ui);
        for batch in ui.batches() {
            let texture = batch
                .texture
                .and_then(|id| self.textures.get(&id))
                .unwrap_or(&self.white);
            let encode = batch
                .texture
                .is_none_or(|id| !self.textures.contains_key(&id) || linear(id));
            self.overlay.draw(
                ui,
                batch.first,
                batch.count,
                (width, height),
                &self.uniforms,
                texture,
                encode,
                &self.quad,
                &self.programs.ui,
            );
        }
    }
}

pub fn bind(stage: u8, sampler: &Uniform, texture: &Texture) {
    // SAFETY: both handles are owned and outlive the frame.
    unsafe { bgfx_set_texture(stage, sampler.0, texture.0, OWN_SAMPLING) }
}
