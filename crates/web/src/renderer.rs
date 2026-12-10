//! The WebGL2 renderer. CPU side data lives in the scene; everything here is a
//! cache of GPU objects that can be rebuilt after a lost context.

use crate::gl::{self, uniforms};
use crate::overlay::Overlay;
use crate::post::{Post, Settings};
use crate::tracer::Tracer;
use bruin_core::arena::Arena;
use bruin_core::camera::Projection;
use bruin_core::geometry::{Geometry, MorphTarget};
use bruin_core::glam::{Mat4, Vec3};
use bruin_core::material::{Material, Surface, TextureSlot};
use bruin_core::particles::FLOATS_PER_PARTICLE;
use bruin_core::render_list::{Batch, RenderList, FLOATS_PER_INSTANCE, MAX_POINT_LIGHTS};
use bruin_core::scene::Scene;
use bruin_core::ui::Ui;
use bruin_core::water::{self, WAVE_COUNT};
use std::collections::HashMap;
use web_sys::{
    HtmlCanvasElement, ImageBitmap, WebGl2RenderingContext as Gl, WebGlBuffer, WebGlFramebuffer,
    WebGlProgram, WebGlTexture, WebGlVertexArrayObject,
};

const SHADOW_MAP_SIZE: u32 = 2048;
const INSTANCE_ATTRIBUTE: u32 = 3;
const COLOR_ATTRIBUTE: u32 = 7;
const JOINTS_ATTRIBUTE: u32 = 8;
const WEIGHTS_ATTRIBUTE: u32 = 9;
const DEFORM_ATTRIBUTE: u32 = 10;
const SHADOW_UNIT: u32 = 1;
const JOINT_UNIT: u32 = 6;
const MORPH_DELTA_UNIT: u32 = 14;
const MORPH_PAIR_UNIT: u32 = 15;
/// Must match `common.vert.glsl`, as for both morph textures.
const MORPH_TEXTURE_WIDTH: usize = 1024;
/// Must match the layout in `common.vert.glsl`: four texels per matrix.
const JOINT_TEXTURE_WIDTH: usize = 1024;
/// `TEXTURE_MAX_ANISOTROPY_EXT`
const MAX_ANISOTROPY: u32 = 0x84FE;

macro_rules! vertex_shader {
    ($($file:literal),+) => {
        concat!("#version 300 es\n", $(include_str!(concat!("shaders/", $file))),+)
    };
}

macro_rules! fragment_shader {
    ($($file:literal),+) => {
        concat!(
            "#version 300 es\n",
            "precision highp float;\n",
            "precision highp int;\n",
            "precision highp sampler2DShadow;\n",
            $(include_str!(concat!("shaders/", $file))),+
        )
    };
}

// One set of names for every program; those a program lacks are simply unset.
uniforms!(pub(crate) Uniforms {
    // per frame
    view_proj,
    inverse_view_proj,
    joints,
    morph_deltas,
    morph_pairs,
    wind,
    interactor,
    camera_position,
    camera_forward,
    orthographic,
    sun_direction,
    sun_color,
    sun_disc,
    ambient_sky,
    ambient_ground,
    point_count,
    point_position_range,
    point_color,
    shadows,
    shadow_map,
    shadow_matrix,
    shadow_normal_bias,
    ray_shadows,
    trace_end,
    scene_nodes,
    scene_instances,
    mesh_nodes,
    mesh_triangles,
    fog,
    fog_color,
    fog_range,
    sky_top,
    sky_horizon,
    clouds,
    // per material
    uv_scale,
    color,
    alpha,
    emissive,
    metallic,
    roughness,
    unlit,
    alpha_cutoff,
    sway,
    fade_distance,
    texture,
    metallic_roughness_map,
    normal_map,
    occlusion_map,
    emissive_map,
    has_normal_map,
    normal_scale,
    occlusion_strength,
    layer0,
    layer1,
    layer2,
    layer3,
    layer_scale,
    has_surfaces,
    surface0,
    surface1,
    surface2,
    surface3,
    wet,
    waves,
    wave_phase,
    shallow,
    deep,
    foam,
    bloom_threshold,
    // particles
    camera_right,
    camera_up,
    glow,
    additive,
});

struct Program {
    program: WebGlProgram,
    u: Uniforms,
}

impl Program {
    fn new(gl: &Gl, vertex: &str, fragment: &str) -> Result<Self, String> {
        let program = gl::program(gl, vertex, fragment)?;
        let u = Uniforms::new(gl, &program);
        Ok(Self { program, u })
    }
}

/// The texture unit of each material map; unit 1 holds the shadow map.
fn unit(slot: TextureSlot) -> u32 {
    match slot {
        TextureSlot::BaseColor => 0,
        TextureSlot::MetallicRoughness => 2,
        TextureSlot::Normal => 3,
        TextureSlot::Occlusion => 4,
        TextureSlot::Emissive => 5,
    }
}

/// Terrain layers reuse units that terrain has no other use for.
const LAYER_UNITS: [u32; 4] = [0, 2, 3, 4];
/// And their normal and roughness maps take units that are otherwise free.
const SURFACE_UNITS: [u32; 4] = [5, 11, 12, 13];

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
    Bitmap(ImageBitmap),
}

pub struct Texture {
    /// Retained so the texture can be uploaded again after a lost context.
    source: TextureSource,
    sampling: Sampling,
    gpu: Option<WebGlTexture>,
}

struct GpuMesh {
    vao: WebGlVertexArrayObject,
    vertices: WebGlBuffer,
    indices: WebGlBuffer,
    colors: Option<WebGlBuffer>,
    /// Joint indices and weights of a skinned mesh.
    skinning: Option<[WebGlBuffer; 2]>,
    /// What each morph target adds, one layer of a texture array each.
    morphs: Option<WebGlTexture>,
    index_count: i32,
}

#[derive(Clone, Copy, Default)]
pub struct Stats {
    pub draw_calls: u32,
    pub triangles: u32,
    /// What rays could hit, when ray tracing.
    pub traced_instances: u32,
    pub traced_triangles: u32,
}

/// GPU objects that do not depend on the scene.
struct Resources {
    overlay: Overlay,
    standard: Program,
    terrain: Program,
    water: Program,
    sky: Program,
    shadow: Program,
    particle: Program,
    particle_array: WebGlVertexArrayObject,
    particle_buffer: WebGlBuffer,
    shadow_texture: WebGlTexture,
    shadow_framebuffer: WebGlFramebuffer,
    white_texture: WebGlTexture,
    instance_buffer: WebGlBuffer,
    joint_texture: WebGlTexture,
    morph_pair_texture: WebGlTexture,
    /// Bound where a mesh has no morph targets, so the sampler has a texture.
    no_morphs: WebGlTexture,
}

impl Resources {
    fn new(gl: &Gl) -> Result<Self, String> {
        let standard = Program::new(
            gl,
            vertex_shader!("noise.glsl", "common.vert.glsl", "mesh.vert"),
            fragment_shader!("noise.glsl", "tracing.glsl", "lighting.glsl", "mesh.frag"),
        )?;
        let terrain = Program::new(
            gl,
            vertex_shader!("noise.glsl", "common.vert.glsl", "mesh.vert"),
            fragment_shader!(
                "noise.glsl",
                "tracing.glsl",
                "lighting.glsl",
                "terrain.frag"
            ),
        )?;
        let water = Program::new(
            gl,
            vertex_shader!("water.vert"),
            fragment_shader!(
                "noise.glsl",
                "sky.glsl",
                "tracing.glsl",
                "lighting.glsl",
                "water.frag"
            ),
        )?;
        let sky = Program::new(
            gl,
            vertex_shader!("sky.vert"),
            fragment_shader!("noise.glsl", "sky.glsl", "sky.frag"),
        )?;
        let shadow = Program::new(
            gl,
            vertex_shader!("noise.glsl", "common.vert.glsl", "shadow.vert"),
            fragment_shader!("shadow.frag"),
        )?;

        let particle = Program::new(
            gl,
            vertex_shader!("particle.vert"),
            fragment_shader!(
                "noise.glsl",
                "tracing.glsl",
                "lighting.glsl",
                "particle.frag"
            ),
        )?;
        // Each instance is a position and size, then a color.
        let particle_array = gl
            .create_vertex_array()
            .ok_or("could not create vertex array")?;
        let particle_buffer = gl.create_buffer().ok_or("could not create buffer")?;
        gl.bind_vertex_array(Some(&particle_array));
        gl.bind_buffer(Gl::ARRAY_BUFFER, Some(&particle_buffer));
        let stride = (FLOATS_PER_PARTICLE * 4) as i32;
        for attribute in 0..2 {
            gl.enable_vertex_attrib_array(attribute);
            gl.vertex_attrib_pointer_with_i32(
                attribute,
                4,
                Gl::FLOAT,
                false,
                stride,
                attribute as i32 * 16,
            );
            gl.vertex_attrib_divisor(attribute, 1);
        }
        gl.bind_vertex_array(None);

        let shadow_texture = gl.create_texture().ok_or("could not create texture")?;
        gl.active_texture(Gl::TEXTURE0 + SHADOW_UNIT);
        gl.bind_texture(Gl::TEXTURE_2D, Some(&shadow_texture));
        let size = SHADOW_MAP_SIZE as i32;
        gl.tex_storage_2d(Gl::TEXTURE_2D, 1, Gl::DEPTH_COMPONENT24, size, size);
        for (parameter, value) in [
            (Gl::TEXTURE_MIN_FILTER, Gl::LINEAR),
            (Gl::TEXTURE_MAG_FILTER, Gl::LINEAR),
            (Gl::TEXTURE_WRAP_S, Gl::CLAMP_TO_EDGE),
            (Gl::TEXTURE_WRAP_T, Gl::CLAMP_TO_EDGE),
            (Gl::TEXTURE_COMPARE_MODE, Gl::COMPARE_REF_TO_TEXTURE),
            (Gl::TEXTURE_COMPARE_FUNC, Gl::LEQUAL),
        ] {
            gl.tex_parameteri(Gl::TEXTURE_2D, parameter, value as i32);
        }
        let shadow_framebuffer = gl
            .create_framebuffer()
            .ok_or("could not create framebuffer")?;
        gl.bind_framebuffer(Gl::FRAMEBUFFER, Some(&shadow_framebuffer));
        gl.framebuffer_texture_2d(
            Gl::FRAMEBUFFER,
            Gl::DEPTH_ATTACHMENT,
            Gl::TEXTURE_2D,
            Some(&shadow_texture),
            0,
        );
        gl.draw_buffers(&js_sys::Array::of1(&Gl::NONE.into()));
        gl.read_buffer(Gl::NONE);
        let status = gl.check_framebuffer_status(Gl::FRAMEBUFFER);
        gl.bind_framebuffer(Gl::FRAMEBUFFER, None);
        if status != Gl::FRAMEBUFFER_COMPLETE {
            return Err(format!("shadow framebuffer is incomplete: {status:#x}"));
        }

        let joint_texture = gl.create_texture().ok_or("could not create texture")?;
        gl.active_texture(Gl::TEXTURE0 + JOINT_UNIT);
        gl.bind_texture(Gl::TEXTURE_2D, Some(&joint_texture));
        // Float textures cannot be filtered, and are read with texelFetch.
        for parameter in [Gl::TEXTURE_MIN_FILTER, Gl::TEXTURE_MAG_FILTER] {
            gl.tex_parameteri(Gl::TEXTURE_2D, parameter, Gl::NEAREST as i32);
        }

        let morph_pair_texture = gl.create_texture().ok_or("could not create texture")?;
        gl.active_texture(Gl::TEXTURE0 + MORPH_PAIR_UNIT);
        gl.bind_texture(Gl::TEXTURE_2D, Some(&morph_pair_texture));
        for parameter in [Gl::TEXTURE_MIN_FILTER, Gl::TEXTURE_MAG_FILTER] {
            gl.tex_parameteri(Gl::TEXTURE_2D, parameter, Gl::NEAREST as i32);
        }
        upload_pairs(gl, &[]);
        let no_morphs = morph_texture(gl, 2, &[vec![0.0; 8]]).ok_or("could not create texture")?;

        gl.active_texture(Gl::TEXTURE0);
        let white_texture = upload_texture(
            gl,
            &TextureSource::Pixels {
                width: 1,
                height: 1,
                data: vec![255; 4],
            },
            Sampling {
                nearest: true,
                wrap_s: Wrap::Repeat,
                wrap_t: Wrap::Repeat,
                srgb: true,
            },
        )?;

        Ok(Self {
            standard,
            terrain,
            water,
            sky,
            shadow,
            overlay: Overlay::new(gl)?,
            particle,
            particle_array,
            particle_buffer,
            shadow_texture,
            shadow_framebuffer,
            white_texture,
            instance_buffer: gl.create_buffer().ok_or("could not create buffer")?,
            joint_texture,
            morph_pair_texture,
            no_morphs,
        })
    }
}

fn upload_texture(
    gl: &Gl,
    source: &TextureSource,
    sampling: Sampling,
) -> Result<WebGlTexture, String> {
    let (width, height) = match source {
        TextureSource::Pixels { width, height, .. } => (*width, *height),
        TextureSource::Bitmap(bitmap) => (bitmap.width(), bitmap.height()),
    };
    let limit = gl
        .get_parameter(Gl::MAX_TEXTURE_SIZE)
        .ok()
        .and_then(|v| v.as_f64())
        .unwrap_or(2048.0) as u32;
    if width > limit || height > limit {
        return Err(format!(
            "a {width}x{height} texture exceeds this device's limit of {limit}"
        ));
    }
    let format = if sampling.srgb {
        Gl::SRGB8_ALPHA8
    } else {
        Gl::RGBA8
    } as i32;
    let texture = gl.create_texture().ok_or("could not create texture")?;
    gl.active_texture(Gl::TEXTURE0);
    gl.bind_texture(Gl::TEXTURE_2D, Some(&texture));
    gl.pixel_storei(Gl::UNPACK_ALIGNMENT, 1);
    let result = match source {
        TextureSource::Pixels {
            width,
            height,
            data,
        } => gl.tex_image_2d_with_i32_and_i32_and_i32_and_format_and_type_and_opt_u8_array(
            Gl::TEXTURE_2D,
            0,
            format,
            *width as i32,
            *height as i32,
            0,
            Gl::RGBA,
            Gl::UNSIGNED_BYTE,
            Some(data),
        ),
        TextureSource::Bitmap(bitmap) => gl.tex_image_2d_with_u32_and_u32_and_image_bitmap(
            Gl::TEXTURE_2D,
            0,
            format,
            Gl::RGBA,
            Gl::UNSIGNED_BYTE,
            bitmap,
        ),
    };
    if result.is_err() {
        gl.delete_texture(Some(&texture));
        return Err("texture upload failed".into());
    }
    gl.generate_mipmap(Gl::TEXTURE_2D);
    let (min, mag) = if sampling.nearest {
        (Gl::NEAREST_MIPMAP_LINEAR, Gl::NEAREST)
    } else {
        (Gl::LINEAR_MIPMAP_LINEAR, Gl::LINEAR)
    };
    let wrap = |mode| match mode {
        Wrap::Repeat => Gl::REPEAT,
        Wrap::Clamp => Gl::CLAMP_TO_EDGE,
        Wrap::Mirror => Gl::MIRRORED_REPEAT,
    };
    for (parameter, value) in [
        (Gl::TEXTURE_MIN_FILTER, min),
        (Gl::TEXTURE_MAG_FILTER, mag),
        (Gl::TEXTURE_WRAP_S, wrap(sampling.wrap_s)),
        (Gl::TEXTURE_WRAP_T, wrap(sampling.wrap_t)),
    ] {
        gl.tex_parameteri(Gl::TEXTURE_2D, parameter, value as i32);
    }
    // Keeps ground textures sharp at shallow angles. Asking for the extension
    // enables it, which is needed again after a lost context.
    let anisotropy = gl.get_extension("EXT_texture_filter_anisotropic");
    if !sampling.nearest && matches!(anisotropy, Ok(Some(_))) {
        gl.tex_parameterf(Gl::TEXTURE_2D, MAX_ANISOTROPY, 8.0);
    }
    Ok(texture)
}

fn upload_mesh(gl: &Gl, geometry: &Geometry) -> Option<GpuMesh> {
    let vao = gl.create_vertex_array()?;
    let vertices = gl.create_buffer()?;
    let indices = gl.create_buffer()?;
    gl.bind_vertex_array(Some(&vao));

    gl.bind_buffer(Gl::ARRAY_BUFFER, Some(&vertices));
    gl.buffer_data_with_u8_array(
        Gl::ARRAY_BUFFER,
        bytemuck::cast_slice(&geometry.interleaved()),
        Gl::STATIC_DRAW,
    );
    let stride = 8 * 4;
    for (location, size, offset) in [(0, 3, 0), (1, 3, 12), (2, 2, 24)] {
        gl.enable_vertex_attrib_array(location);
        gl.vertex_attrib_pointer_with_i32(location, size, Gl::FLOAT, false, stride, offset);
    }
    for location in (INSTANCE_ATTRIBUTE..INSTANCE_ATTRIBUTE + 4).chain([DEFORM_ATTRIBUTE]) {
        gl.enable_vertex_attrib_array(location);
        gl.vertex_attrib_divisor(location, 1);
    }

    gl.bind_buffer(Gl::ELEMENT_ARRAY_BUFFER, Some(&indices));
    gl.buffer_data_with_u8_array(
        Gl::ELEMENT_ARRAY_BUFFER,
        bytemuck::cast_slice(&geometry.indices),
        Gl::STATIC_DRAW,
    );
    // Without this buffer the attribute stays disabled and reads as white.
    let mut colors = None;
    if !geometry.colors.is_empty() {
        let buffer = gl.create_buffer()?;
        gl.bind_buffer(Gl::ARRAY_BUFFER, Some(&buffer));
        let values: Vec<[f32; 4]> = geometry.colors.iter().map(|c| c.to_array()).collect();
        gl.buffer_data_with_u8_array(
            Gl::ARRAY_BUFFER,
            bytemuck::cast_slice(&values),
            Gl::STATIC_DRAW,
        );
        gl.enable_vertex_attrib_array(COLOR_ATTRIBUTE);
        gl.vertex_attrib_pointer_with_i32(COLOR_ATTRIBUTE, 4, Gl::FLOAT, false, 0, 0);
        colors = Some(buffer);
    }
    let mut skinning = None;
    if geometry.joint_count() > 0 {
        let buffers = [gl.create_buffer()?, gl.create_buffer()?];
        for (buffer, location, kind, data) in [
            (
                &buffers[0],
                JOINTS_ATTRIBUTE,
                Gl::UNSIGNED_SHORT,
                bytemuck::cast_slice::<_, u8>(&geometry.joints),
            ),
            (
                &buffers[1],
                WEIGHTS_ATTRIBUTE,
                Gl::FLOAT,
                bytemuck::cast_slice::<_, u8>(&geometry.weights),
            ),
        ] {
            gl.bind_buffer(Gl::ARRAY_BUFFER, Some(buffer));
            gl.buffer_data_with_u8_array(Gl::ARRAY_BUFFER, data, Gl::STATIC_DRAW);
            gl.enable_vertex_attrib_array(location);
            gl.vertex_attrib_pointer_with_i32(location, 4, kind, false, 0, 0);
        }
        skinning = Some(buffers);
    }
    gl.bind_vertex_array(None);

    // If this fails (a mesh too large for the device), it is drawn unmorphed.
    let morphs = (!geometry.morphs.is_empty())
        .then(|| {
            let layers: Vec<Vec<f32>> = geometry.morphs.iter().map(morph_texels).collect();
            morph_texture(gl, geometry.positions.len() * 2, &layers)
        })
        .flatten();

    Some(GpuMesh {
        vao,
        vertices,
        indices,
        colors,
        skinning,
        morphs,
        index_count: geometry.indices.len() as i32,
    })
}

/// A target as texels: for each vertex, its movement and its normal's.
fn morph_texels(target: &MorphTarget) -> Vec<f32> {
    let mut out = Vec::with_capacity(target.positions.len() * 8);
    for (i, p) in target.positions.iter().enumerate() {
        let n = target.normals.get(i).copied().unwrap_or_default();
        out.extend_from_slice(&[p.x, p.y, p.z, 0.0, n.x, n.y, n.z, 0.0]);
    }
    out
}

/// A texture array with one layer for each list of `texels` four-float texels.
/// Leaves it bound to the morph unit.
fn morph_texture(gl: &Gl, texels: usize, layers: &[Vec<f32>]) -> Option<WebGlTexture> {
    let rows = texels.div_ceil(MORPH_TEXTURE_WIDTH);
    let limit = |parameter: u32| {
        let value = gl.get_parameter(parameter).ok().and_then(|v| v.as_f64());
        value.unwrap_or(0.0) as usize
    };
    if rows > limit(Gl::MAX_TEXTURE_SIZE) || layers.len() > limit(Gl::MAX_ARRAY_TEXTURE_LAYERS) {
        return None;
    }
    let layer = rows * MORPH_TEXTURE_WIDTH * 4;
    let mut data = Vec::with_capacity(layer * layers.len());
    for values in layers {
        data.extend_from_slice(values);
        data.resize(data.len().next_multiple_of(layer), 0.0);
    }
    let texture = gl.create_texture()?;
    gl.active_texture(Gl::TEXTURE0 + MORPH_DELTA_UNIT);
    gl.bind_texture(Gl::TEXTURE_2D_ARRAY, Some(&texture));
    for parameter in [Gl::TEXTURE_MIN_FILTER, Gl::TEXTURE_MAG_FILTER] {
        gl.tex_parameteri(Gl::TEXTURE_2D_ARRAY, parameter, Gl::NEAREST as i32);
    }
    let result = gl.tex_image_3d_with_opt_array_buffer_view(
        Gl::TEXTURE_2D_ARRAY,
        0,
        Gl::RGBA32F as i32,
        MORPH_TEXTURE_WIDTH as i32,
        rows as i32,
        layers.len() as i32,
        0,
        Gl::RGBA,
        Gl::FLOAT,
        Some(&js_sys::Float32Array::from(data.as_slice())),
    );
    if result.is_err() {
        gl.delete_texture(Some(&texture));
        return None;
    }
    Some(texture)
}

/// Writes this frame's morph targets and weights into the pair texture, which
/// must be bound to the active unit.
fn upload_pairs(gl: &Gl, pairs: &[f32]) {
    let row = MORPH_TEXTURE_WIDTH * 2;
    let mut data = pairs.to_vec();
    data.resize(data.len().max(1).next_multiple_of(row), 0.0);
    // A failure here (more pairs than the device allows) leaves stale shapes,
    // which is better than stopping the game.
    let _ = gl.tex_image_2d_with_i32_and_i32_and_i32_and_format_and_type_and_opt_array_buffer_view(
        Gl::TEXTURE_2D,
        0,
        Gl::RG32F as i32,
        MORPH_TEXTURE_WIDTH as i32,
        (data.len() / row) as i32,
        0,
        Gl::RG,
        Gl::FLOAT,
        Some(&js_sys::Float32Array::from(data.as_slice())),
    );
}

fn uniform_vec3(gl: &Gl, location: &gl::Uniform, v: Vec3) {
    gl.uniform3f(location.as_ref(), v.x, v.y, v.z);
}

fn uniform_mat4(gl: &Gl, location: &gl::Uniform, m: Mat4) {
    gl.uniform_matrix4fv_with_f32_array(location.as_ref(), false, &m.to_cols_array());
}

/// What every program needs to know about the frame.
#[derive(Clone, Copy)]
struct Frame<'a> {
    scene: &'a Scene,
    list: &'a RenderList,
    view_projection: Mat4,
    shadow_matrix: Option<Mat4>,
    tracer: Option<&'a Tracer>,
    bloom_threshold: f32,
}

impl Frame<'_> {
    fn set_uniforms(&self, gl: &Gl, u: &Uniforms) {
        let env = &self.scene.environment;
        let camera = &self.scene.camera;

        uniform_mat4(gl, &u.view_proj, self.view_projection);
        uniform_mat4(gl, &u.inverse_view_proj, self.view_projection.inverse());
        gl.uniform1i(u.joints.as_ref(), JOINT_UNIT as i32);
        // Always set: samplers of different kinds may not share a unit.
        gl.uniform1i(u.morph_deltas.as_ref(), MORPH_DELTA_UNIT as i32);
        gl.uniform1i(u.morph_pairs.as_ref(), MORPH_PAIR_UNIT as i32);
        // Wrapped hourly, which keeps single precision phases smooth.
        let time = self.scene.time.rem_euclid(3600.0) as f32;
        let wind = env.wind;
        gl.uniform4f(
            u.wind.as_ref(),
            wind.heading().x,
            wind.heading().y,
            wind.strength,
            time,
        );
        let i = env.interactor;
        gl.uniform4f(u.interactor.as_ref(), i.x, i.y, i.z, i.w);

        uniform_vec3(gl, &u.camera_position, camera.position);
        uniform_vec3(gl, &u.camera_forward, camera.forward());
        gl.uniform1i(
            u.orthographic.as_ref(),
            matches!(camera.projection, Projection::Orthographic { .. }) as i32,
        );
        let sun = &env.sun;
        uniform_vec3(gl, &u.sun_direction, sun.direction.normalize_or_zero());
        uniform_vec3(gl, &u.sun_color, sun.color * sun.intensity);
        let disc = Vec3::new(1.0, 0.93, 0.75) * sun.intensity.min(1.0);
        uniform_vec3(gl, &u.sun_disc, disc);
        let ambient = &env.ambient;
        uniform_vec3(gl, &u.ambient_sky, ambient.sky * ambient.intensity);
        uniform_vec3(gl, &u.ambient_ground, ambient.ground * ambient.intensity);

        let mut positions = [0.0f32; MAX_POINT_LIGHTS * 4];
        let mut colors = [0.0f32; MAX_POINT_LIGHTS * 3];
        for (i, (position, light)) in self.list.point_lights.iter().enumerate() {
            positions[i * 4..i * 4 + 3].copy_from_slice(&position.to_array());
            positions[i * 4 + 3] = light.range.max(1e-3);
            colors[i * 3..i * 3 + 3].copy_from_slice(&(light.color * light.intensity).to_array());
        }
        gl.uniform1i(u.point_count.as_ref(), self.list.point_lights.len() as i32);
        gl.uniform4fv_with_f32_array(u.point_position_range.as_ref(), &positions);
        gl.uniform3fv_with_f32_array(u.point_color.as_ref(), &colors);

        gl.uniform1i(u.shadow_map.as_ref(), SHADOW_UNIT as i32);
        gl.uniform1i(u.shadows.as_ref(), self.shadow_matrix.is_some() as i32);
        if let Some(matrix) = self.shadow_matrix {
            uniform_mat4(gl, &u.shadow_matrix, matrix);
            let texel = sun.shadow_extent * 2.0 / SHADOW_MAP_SIZE as f32;
            gl.uniform1f(u.shadow_normal_bias.as_ref(), texel * 1.5);
        }

        gl.uniform1f(u.bloom_threshold.as_ref(), self.bloom_threshold);
        gl.uniform1i(u.ray_shadows.as_ref(), self.tracer.is_some() as i32);
        if let Some(tracer) = self.tracer {
            tracer.set_uniforms(gl, u);
        }

        gl.uniform1i(u.fog.as_ref(), env.fog.is_some() as i32);
        if let Some(fog) = env.fog {
            uniform_vec3(gl, &u.fog_color, env.fog_color());
            gl.uniform2f(u.fog_range.as_ref(), fog.near, fog.far.max(fog.near + 1e-3));
        }

        // Without a sky, water reflects the plain background.
        let (top, horizon, clouds) = env
            .sky
            .map_or((env.background, env.background, 0.0), |sky| {
                (sky.top, sky.horizon, sky.clouds)
            });
        uniform_vec3(gl, &u.sky_top, top);
        uniform_vec3(gl, &u.sky_horizon, horizon);
        gl.uniform1f(u.clouds.as_ref(), clouds);
    }
}

pub struct Renderer {
    canvas: HtmlCanvasElement,
    gl: Gl,
    resources: Resources,
    meshes: HashMap<u32, GpuMesh>,
    textures: Arena<Texture>,
    /// Present while ray traced shadows are on.
    tracer: Option<Tracer>,
    /// Present while post-processing is on.
    post: Option<Post>,
    antialias: bool,
    pub stats: Stats,
}

impl Renderer {
    pub fn new(canvas: HtmlCanvasElement, antialias: bool) -> Result<Self, String> {
        let gl = gl::context(&canvas, antialias)?;
        let resources = Resources::new(&gl)?;
        Ok(Self {
            canvas,
            gl,
            resources,
            meshes: HashMap::new(),
            textures: Arena::new(),
            tracer: None,
            post: None,
            antialias,
            stats: Stats::default(),
        })
    }

    pub fn set_ray_traced_shadows(&mut self, enabled: bool) {
        if enabled {
            self.tracer.get_or_insert_with(Tracer::default);
        } else if let Some(mut tracer) = self.tracer.take() {
            tracer.release(&self.gl);
        }
    }

    /// Turns post-processing on with these settings, or off with `None`. Fails
    /// if the device cannot render to the textures it needs.
    pub fn set_post_processing(&mut self, settings: Option<Settings>) -> Result<(), String> {
        match (settings, &mut self.post) {
            (Some(settings), Some(post)) => post.settings = settings,
            (Some(settings), None) => {
                self.post = Some(Post::new(&self.gl, settings, self.antialias)?);
            }
            (None, _) => {
                if let Some(mut post) = self.post.take() {
                    post.release(&self.gl);
                }
            }
        }
        Ok(())
    }

    pub fn resize(&self, width: u32, height: u32) {
        self.canvas.set_width(width.max(1));
        self.canvas.set_height(height.max(1));
    }

    pub fn aspect(&self) -> f32 {
        self.canvas.width().max(1) as f32 / self.canvas.height().max(1) as f32
    }

    /// A texture's picture and how it is sampled.
    pub fn texture(&self, id: u32) -> Option<(&TextureSource, Sampling)> {
        self.textures.get(id).map(|t| (&t.source, t.sampling))
    }

    pub fn has_texture(&self, id: u32) -> bool {
        self.textures.contains(id)
    }

    pub fn create_texture(
        &mut self,
        source: TextureSource,
        sampling: Sampling,
    ) -> Result<u32, String> {
        let gpu = if self.gl.is_context_lost() {
            None
        } else {
            Some(upload_texture(&self.gl, &source, sampling)?)
        };
        Ok(self.textures.insert(Texture {
            source,
            sampling,
            gpu,
        }))
    }

    pub fn remove_texture(&mut self, id: u32) -> bool {
        let Some(texture) = self.textures.remove(id) else {
            return false;
        };
        self.gl.delete_texture(texture.gpu.as_ref());
        true
    }

    pub fn remove_mesh(&mut self, id: u32) {
        if let Some(mesh) = self.meshes.remove(&id) {
            self.gl.delete_vertex_array(Some(&mesh.vao));
            self.gl.delete_buffer(Some(&mesh.vertices));
            self.gl.delete_buffer(Some(&mesh.indices));
            self.gl.delete_buffer(mesh.colors.as_ref());
            for buffer in mesh.skinning.iter().flatten() {
                self.gl.delete_buffer(Some(buffer));
            }
            self.gl.delete_texture(mesh.morphs.as_ref());
        }
    }

    /// Rebuilds every GPU object after `webglcontextrestored`.
    pub fn restore(&mut self) -> Result<(), String> {
        self.meshes.clear();
        if let Some(tracer) = &mut self.tracer {
            tracer.lost();
        }
        self.resources = Resources::new(&self.gl)?;
        if let Some(post) = self.post.take() {
            // Its objects went with the context.
            self.post = Some(Post::new(&self.gl, post.settings, self.antialias)?);
        }
        for (_, texture) in self.textures.iter_mut() {
            texture.gpu = Some(upload_texture(&self.gl, &texture.source, texture.sampling)?);
        }
        Ok(())
    }

    /// Binds a texture, or white, to a texture unit.
    fn bind(&self, unit: u32, texture: Option<u32>) {
        let texture = texture
            .and_then(|id| self.textures.get(id))
            .and_then(|t| t.gpu.as_ref())
            .unwrap_or(&self.resources.white_texture);
        self.gl.active_texture(Gl::TEXTURE0 + unit);
        self.gl.bind_texture(Gl::TEXTURE_2D, Some(texture));
    }

    /// Call `scene.update_world_transforms` before this.
    pub fn render(&mut self, scene: &Scene) {
        if self.gl.is_context_lost() {
            return;
        }
        let environment = &scene.environment;
        let view_projection = scene.camera.view_projection(self.aspect());
        let shadow_matrix =
            (environment.sun.cast_shadows && environment.sun.intensity > 0.0).then(|| {
                environment
                    .sun
                    .shadow_matrix(&scene.camera, SHADOW_MAP_SIZE)
            });
        self.stats = Stats::default();
        // Rays only serve the sun's shadows, so skip the work without those.
        let tracer = self.tracer.as_mut().filter(|_| shadow_matrix.is_some());
        let traced = tracer.map(|tracer| {
            tracer.update(&self.gl, scene);
            self.stats.traced_instances = tracer.scene.entities as u32;
            self.stats.traced_triangles = tracer.scene.instanced_triangles as u32;
            &tracer.scene
        });
        let list = RenderList::build(scene, view_projection, shadow_matrix, traced);

        // Upload meshes on first use.
        for batch in list
            .shadow
            .iter()
            .chain(&list.opaque)
            .chain(&list.transparent)
        {
            if !self.meshes.contains_key(&batch.mesh) {
                if let Some(mesh) = scene
                    .meshes
                    .get(batch.mesh)
                    .and_then(|g| upload_mesh(&self.gl, g))
                {
                    self.meshes.insert(batch.mesh, mesh);
                }
            }
        }

        self.upload_joints(&list.joints);
        let gl = &self.gl;
        gl.active_texture(Gl::TEXTURE0 + MORPH_PAIR_UNIT);
        gl.bind_texture(Gl::TEXTURE_2D, Some(&self.resources.morph_pair_texture));
        upload_pairs(gl, &list.morphs);
        gl.active_texture(Gl::TEXTURE0 + MORPH_DELTA_UNIT);
        gl.bind_texture(Gl::TEXTURE_2D_ARRAY, Some(&self.resources.no_morphs));
        gl.active_texture(Gl::TEXTURE0);
        gl.bind_buffer(Gl::ARRAY_BUFFER, Some(&self.resources.instance_buffer));
        gl.buffer_data_with_u8_array(
            Gl::ARRAY_BUFFER,
            bytemuck::cast_slice(&list.instances),
            Gl::DYNAMIC_DRAW,
        );

        gl.enable(Gl::DEPTH_TEST);
        gl.depth_func(Gl::LEQUAL);
        gl.depth_mask(true);
        gl.disable(Gl::BLEND);
        gl.cull_face(Gl::BACK);
        // Context wide value of the color attribute where no buffer is enabled.
        gl.vertex_attrib4f(COLOR_ATTRIBUTE, 1.0, 1.0, 1.0, 1.0);

        // Lent to the frame while the passes, which need the renderer, run.
        let tracer = self.tracer.take();
        // Likewise, and dropped if its targets cannot be made, so that the
        // scene is still drawn.
        let mut post = self.post.take();
        let offscreen = post.as_mut().is_some_and(|p| p.prepare(&self.gl));
        let frame = Frame {
            scene,
            list: &list,
            view_projection,
            shadow_matrix,
            tracer: tracer.as_ref().filter(|_| shadow_matrix.is_some()),
            bloom_threshold: post.as_ref().map_or(0.0, |p| p.settings.bloom_threshold),
        };
        if let Some(matrix) = shadow_matrix {
            self.shadow_pass(frame, matrix);
        }
        self.main_pass(frame, post.as_ref().filter(|_| offscreen));
        if let Some(post) = post.as_ref().filter(|_| offscreen) {
            post.finish(&self.gl);
        }
        self.tracer = tracer;
        self.post = post;
        self.gl.bind_vertex_array(None);
    }

    /// Draws the interface over what `render` drew.
    pub fn draw_ui(&mut self, ui: &Ui) {
        if self.gl.is_context_lost() {
            return;
        }
        let (width, height) = (self.canvas.width(), self.canvas.height());
        let Self {
            gl,
            textures,
            resources,
            ..
        } = self;
        let white = &resources.white_texture;
        resources.overlay.draw(gl, ui, width, height, |id| {
            let found = id.and_then(|id| textures.get(id));
            let texture = found.and_then(|t| t.gpu.as_ref()).unwrap_or(white);
            gl.bind_texture(Gl::TEXTURE_2D, Some(texture));
            found.is_some_and(|t| t.sampling.srgb)
        });
    }

    /// Writes this frame's joint matrices into the joint texture.
    fn upload_joints(&self, joints: &[f32]) {
        let gl = &self.gl;
        gl.active_texture(Gl::TEXTURE0 + JOINT_UNIT);
        gl.bind_texture(Gl::TEXTURE_2D, Some(&self.resources.joint_texture));
        if joints.is_empty() {
            return;
        }
        let row = JOINT_TEXTURE_WIDTH * 4;
        let mut data = joints.to_vec();
        data.resize(data.len().next_multiple_of(row), 0.0);
        // A failure here (more joints than the device allows) leaves skinned
        // meshes in a stale pose, which is better than stopping the game.
        let _ = gl
            .tex_image_2d_with_i32_and_i32_and_i32_and_format_and_type_and_opt_array_buffer_view(
                Gl::TEXTURE_2D,
                0,
                Gl::RGBA32F as i32,
                JOINT_TEXTURE_WIDTH as i32,
                (data.len() / row) as i32,
                0,
                Gl::RGBA,
                Gl::FLOAT,
                Some(&js_sys::Float32Array::from(data.as_slice())),
            );
    }

    fn shadow_pass(&mut self, frame: Frame, matrix: Mat4) {
        let gl = &self.gl;
        let program = &self.resources.shadow;
        let u = &program.u;
        // The map must not be bound for sampling while it is being written.
        gl.active_texture(Gl::TEXTURE0 + SHADOW_UNIT);
        gl.bind_texture(Gl::TEXTURE_2D, None);
        gl.active_texture(Gl::TEXTURE0);

        gl.bind_framebuffer(Gl::FRAMEBUFFER, Some(&self.resources.shadow_framebuffer));
        let size = SHADOW_MAP_SIZE as i32;
        gl.viewport(0, 0, size, size);
        gl.clear(Gl::DEPTH_BUFFER_BIT);
        gl.use_program(Some(&program.program));
        // The same wind and joints as the view, but seen from the sun.
        let from_sun = Frame {
            view_projection: matrix,
            shadow_matrix: None,
            tracer: None,
            ..frame
        };
        from_sun.set_uniforms(gl, u);
        gl.uniform1i(u.texture.as_ref(), 0);
        gl.enable(Gl::POLYGON_OFFSET_FILL);
        gl.polygon_offset(2.0, 4.0);

        let mut draw_calls = 0;
        for batch in &frame.list.shadow {
            let m = material(frame.scene, batch);
            gl.uniform1f(u.sway.as_ref(), m.sway);
            gl.uniform1f(u.alpha_cutoff.as_ref(), m.alpha_cutoff);
            if m.alpha_cutoff > 0.0 {
                gl.uniform1f(u.alpha.as_ref(), m.color.w);
                gl.uniform2f(u.uv_scale.as_ref(), m.uv_scale.x, m.uv_scale.y);
                self.bind(0, m.texture(TextureSlot::BaseColor));
            }
            if draw(gl, &self.meshes, batch, m.double_sided).is_some() {
                draw_calls += 1;
            }
        }
        gl.disable(Gl::POLYGON_OFFSET_FILL);
        gl.bind_framebuffer(Gl::FRAMEBUFFER, None);
        self.stats.draw_calls += draw_calls;
    }

    /// Draws the scene to the canvas, or to `post`'s targets.
    fn main_pass(&mut self, frame: Frame, post: Option<&Post>) {
        let gl = &self.gl;

        gl.viewport(0, 0, gl.drawing_buffer_width(), gl.drawing_buffer_height());
        let bg = frame.scene.environment.background;
        match post {
            Some(post) => post.begin(gl, bg),
            None => {
                gl.clear_color(bg.x, bg.y, bg.z, 1.0);
                gl.clear(Gl::COLOR_BUFFER_BIT | Gl::DEPTH_BUFFER_BIT);
            }
        }

        gl.active_texture(Gl::TEXTURE0 + SHADOW_UNIT);
        gl.bind_texture(Gl::TEXTURE_2D, Some(&self.resources.shadow_texture));

        let mut stats = self.stats;
        // Frame uniforms are set once for each program that gets used.
        let mut prepared = [false; 3];
        for batch in &frame.list.opaque {
            self.draw_batch(frame, batch, &mut prepared, &mut stats);
        }
        if frame.scene.environment.sky.is_some() {
            self.draw_sky(frame);
            stats.draw_calls += 1;
        }
        gl.enable(Gl::BLEND);
        gl.blend_func(Gl::SRC_ALPHA, Gl::ONE_MINUS_SRC_ALPHA);
        gl.depth_mask(false);
        for batch in &frame.list.transparent {
            self.draw_batch(frame, batch, &mut prepared, &mut stats);
        }
        self.draw_particles(frame, &mut stats);
        gl.depth_mask(true);
        gl.disable(Gl::BLEND);
        self.stats = stats;
    }

    /// Draws over everything else, tested against depth but not writing it.
    /// Expects blending to be on.
    fn draw_particles(&self, frame: Frame, stats: &mut Stats) {
        let gl = &self.gl;
        let camera = &frame.scene.camera;
        let program = &self.resources.particle;
        let u = &program.u;
        let mut instances = Vec::new();
        let mut ready = false;
        for (_, system) in frame.scene.particles.iter() {
            if system.is_empty() {
                continue;
            }
            instances.clear();
            system.instances(camera.forward(), &mut instances);
            if !ready {
                ready = true;
                gl.use_program(Some(&program.program));
                frame.set_uniforms(gl, u);
                uniform_vec3(gl, &u.camera_right, camera.rotation * Vec3::X);
                uniform_vec3(gl, &u.camera_up, camera.rotation * Vec3::Y);
                gl.disable(Gl::CULL_FACE);
                gl.bind_vertex_array(Some(&self.resources.particle_array));
                gl.bind_buffer(Gl::ARRAY_BUFFER, Some(&self.resources.particle_buffer));
            }
            gl.buffer_data_with_u8_array(
                Gl::ARRAY_BUFFER,
                bytemuck::cast_slice(&instances),
                Gl::DYNAMIC_DRAW,
            );
            let settings = &system.settings;
            let into = if settings.additive {
                Gl::ONE
            } else {
                Gl::ONE_MINUS_SRC_ALPHA
            };
            gl.blend_func(Gl::SRC_ALPHA, into);
            gl.uniform1i(u.additive.as_ref(), settings.additive as i32);
            gl.uniform1f(u.glow.as_ref(), settings.glow);
            gl.draw_arrays_instanced(Gl::TRIANGLE_STRIP, 0, 4, system.len() as i32);
            stats.draw_calls += 1;
            stats.triangles += system.len() as u32 * 2;
        }
        gl.bind_vertex_array(None);
    }

    /// Fills the pixels that nothing has been drawn on.
    fn draw_sky(&self, frame: Frame) {
        let gl = &self.gl;
        let program = &self.resources.sky;
        gl.use_program(Some(&program.program));
        frame.set_uniforms(gl, &program.u);
        gl.depth_mask(false);
        gl.disable(Gl::CULL_FACE);
        gl.bind_vertex_array(None);
        gl.draw_arrays(Gl::TRIANGLES, 0, 3);
        gl.depth_mask(true);
    }

    fn draw_batch(&self, frame: Frame, batch: &Batch, prepared: &mut [bool; 3], stats: &mut Stats) {
        let gl = &self.gl;
        let m = material(frame.scene, batch);
        let (program, index) = match m.surface {
            Surface::Standard => (&self.resources.standard, 0),
            Surface::Terrain => (&self.resources.terrain, 1),
            Surface::Water => (&self.resources.water, 2),
        };
        let u = &program.u;
        gl.use_program(Some(&program.program));
        if !prepared[index] {
            prepared[index] = true;
            frame.set_uniforms(gl, u);
        }

        gl.uniform4f(u.color.as_ref(), m.color.x, m.color.y, m.color.z, m.color.w);
        gl.uniform1f(u.sway.as_ref(), m.sway);
        let mut double_sided = m.double_sided;
        match m.surface {
            Surface::Standard => {
                uniform_vec3(gl, &u.emissive, m.emissive);
                gl.uniform1f(u.metallic.as_ref(), m.metallic);
                gl.uniform1f(u.roughness.as_ref(), m.roughness);
                gl.uniform1i(u.unlit.as_ref(), m.unlit as i32);
                gl.uniform2f(u.uv_scale.as_ref(), m.uv_scale.x, m.uv_scale.y);
                gl.uniform1f(u.alpha_cutoff.as_ref(), m.alpha_cutoff);
                gl.uniform1f(u.fade_distance.as_ref(), m.fade_distance);
                gl.uniform1i(
                    u.has_normal_map.as_ref(),
                    m.texture(TextureSlot::Normal).is_some() as i32,
                );
                gl.uniform1f(u.normal_scale.as_ref(), m.normal_scale);
                gl.uniform1f(u.occlusion_strength.as_ref(), m.occlusion_strength);
                for (location, slot) in [
                    (&u.texture, TextureSlot::BaseColor),
                    (&u.metallic_roughness_map, TextureSlot::MetallicRoughness),
                    (&u.normal_map, TextureSlot::Normal),
                    (&u.occlusion_map, TextureSlot::Occlusion),
                    (&u.emissive_map, TextureSlot::Emissive),
                ] {
                    gl.uniform1i(location.as_ref(), unit(slot) as i32);
                    self.bind(unit(slot), m.texture(slot));
                }
            }
            Surface::Terrain => {
                gl.uniform2f(u.uv_scale.as_ref(), 1.0, 1.0);
                gl.uniform1f(u.layer_scale.as_ref(), m.layer_scale);
                for ((location, unit), texture) in [&u.layer0, &u.layer1, &u.layer2, &u.layer3]
                    .into_iter()
                    .zip(LAYER_UNITS)
                    .zip(m.layers)
                {
                    gl.uniform1i(location.as_ref(), unit as i32);
                    self.bind(unit, texture);
                }
                for ((location, unit), texture) in
                    [&u.surface0, &u.surface1, &u.surface2, &u.surface3]
                        .into_iter()
                        .zip(SURFACE_UNITS)
                        .zip(m.surface_maps)
                {
                    gl.uniform1i(location.as_ref(), unit as i32);
                    self.bind(unit, texture);
                }
                let mapped = m.surface_maps.iter().all(Option::is_some);
                gl.uniform1i(u.has_surfaces.as_ref(), mapped as i32);
                gl.uniform1f(u.normal_scale.as_ref(), m.normal_scale);
                gl.uniform2f(u.wet.as_ref(), m.wet.x, m.wet.y);
            }
            Surface::Water => {
                let waves = water::waves(
                    frame.scene.environment.wind,
                    m.water.wave_height,
                    frame.scene.time,
                );
                let mut shapes = [0.0f32; WAVE_COUNT * 4];
                let mut phases = [0.0f32; WAVE_COUNT];
                for (i, w) in waves.iter().enumerate() {
                    shapes[i * 4..i * 4 + 4].copy_from_slice(&[
                        w.direction.x,
                        w.direction.y,
                        w.number,
                        w.amplitude,
                    ]);
                    phases[i] = w.phase;
                }
                gl.uniform4fv_with_f32_array(u.waves.as_ref(), &shapes);
                gl.uniform4fv_with_f32_array(u.wave_phase.as_ref(), &phases);
                uniform_vec3(gl, &u.shallow, m.water.shallow);
                uniform_vec3(gl, &u.deep, m.water.deep);
                gl.uniform1f(u.foam.as_ref(), m.water.foam);
                // Also visible from below, when swimming.
                double_sided = true;
            }
        }

        if let Some(triangles) = draw(gl, &self.meshes, batch, double_sided) {
            stats.draw_calls += 1;
            stats.triangles += triangles;
        }
    }
}

fn material<'a>(scene: &'a Scene, batch: &Batch) -> &'a Material {
    batch
        .material
        .and_then(|id| scene.materials.get(id))
        .unwrap_or(&scene.default_material)
}

/// Draws one instanced batch and returns the number of triangles drawn. The
/// instance buffer must be bound to `ARRAY_BUFFER`.
fn draw(gl: &Gl, meshes: &HashMap<u32, GpuMesh>, batch: &Batch, double_sided: bool) -> Option<u32> {
    let mesh = meshes.get(&batch.mesh)?;
    if double_sided {
        gl.disable(Gl::CULL_FACE);
    } else {
        gl.enable(Gl::CULL_FACE);
    }
    gl.front_face(if batch.mirrored { Gl::CW } else { Gl::CCW });
    gl.bind_vertex_array(Some(&mesh.vao));
    if let Some(morphs) = &mesh.morphs {
        gl.active_texture(Gl::TEXTURE0 + MORPH_DELTA_UNIT);
        gl.bind_texture(Gl::TEXTURE_2D_ARRAY, Some(morphs));
        gl.active_texture(Gl::TEXTURE0);
    }
    let stride = (FLOATS_PER_INSTANCE * 4) as i32;
    let base = batch.first_instance as i32 * stride;
    for column in 0..4 {
        gl.vertex_attrib_pointer_with_i32(
            INSTANCE_ATTRIBUTE + column,
            4,
            Gl::FLOAT,
            false,
            stride,
            base + column as i32 * 16,
        );
    }
    gl.vertex_attrib_pointer_with_i32(DEFORM_ATTRIBUTE, 3, Gl::FLOAT, false, stride, base + 16 * 4);
    gl.draw_elements_instanced_with_i32(
        Gl::TRIANGLES,
        mesh.index_count,
        Gl::UNSIGNED_INT,
        0,
        batch.instance_count as i32,
    );
    Some(mesh.index_count as u32 / 3 * batch.instance_count)
}
