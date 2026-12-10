//! Everything the shaders take by name, and the packing of the frame's and the
//! material's values. The order must match `frame.sh` and `material.sh`.

use crate::ffi::*;
use bruin_core::camera::Projection;
use bruin_core::material::{Material, Surface};
use bruin_core::render_list::{RenderList, MAX_POINT_LIGHTS};
use bruin_core::scene::Scene;
use bruin_core::water::{self, WAVE_COUNT};
use std::ffi::CStr;

pub type Vec4s<const N: usize> = [[f32; 4]; N];

fn uniform(name: &CStr, kind: bgfx_uniform_type_t, count: u16) -> Uniform {
    // SAFETY: the name is a C string, copied by bgfx.
    Uniform(unsafe { bgfx_create_uniform(name.as_ptr(), kind, count) })
}

macro_rules! uniforms {
    (values { $($value:ident: $name:literal, $kind:ident, $count:expr;)* } samplers { $($sampler:ident),* }) => {
        pub struct Uniforms {
            $(pub $value: Uniform,)*
            $(pub $sampler: Uniform,)*
        }

        impl Uniforms {
            pub fn new() -> Self {
                Self {
                    $($value: uniform($name, $kind, $count),)*
                    $($sampler: uniform(
                        // The literal ends in a zero byte and has no other.
                        CStr::from_bytes_with_nul(concat!(stringify!($sampler), "\0").as_bytes()).unwrap(),
                        BGFX_UNIFORM_TYPE_SAMPLER,
                        1,
                    ),)*
                }
            }
        }
    };
}

uniforms!(
    values {
        frame: c"u_frame", BGFX_UNIFORM_TYPE_VEC4, 13;
        material: c"u_material", BGFX_UNIFORM_TYPE_VEC4, 13;
        point_position_range: c"u_point_position_range", BGFX_UNIFORM_TYPE_VEC4, MAX_POINT_LIGHTS as u16;
        point_color: c"u_point_color", BGFX_UNIFORM_TYPE_VEC4, MAX_POINT_LIGHTS as u16;
        shadow_matrix: c"u_shadow_matrix", BGFX_UNIFORM_TYPE_MAT4, 1;
        particle: c"u_particle", BGFX_UNIFORM_TYPE_VEC4, 3;
        post: c"u_post", BGFX_UNIFORM_TYPE_VEC4, 2;
        ui: c"u_ui", BGFX_UNIFORM_TYPE_VEC4, 1;
    }
    samplers {
        s_texture, s_shadow_map, s_metallic_roughness_map, s_normal_map, s_occlusion_map,
        s_emissive_map, s_joints, s_scene_nodes, s_scene_instances, s_mesh_nodes,
        s_mesh_triangles, s_layer0, s_layer1, s_layer2, s_layer3, s_surface0, s_surface1,
        s_surface2, s_surface3, s_morph_deltas, s_morph_pairs, s_image, s_atlas, s_source,
        s_bloom
    }
);

/// Sets a `vec4` array for the next draw.
pub fn set<const N: usize>(uniform: &Uniform, values: &Vec4s<N>) {
    // SAFETY: bgfx copies `N` values, no more than the uniform holds.
    unsafe { bgfx_set_uniform(uniform.0, values.as_ptr().cast(), N as u16) }
}

/// What every program needs to know about the frame.
pub struct Frame {
    values: Vec4s<13>,
    positions: Vec4s<MAX_POINT_LIGHTS>,
    colors: Vec4s<MAX_POINT_LIGHTS>,
    shadow_matrix: [f32; 16],
}

/// What of the frame is not in the scene.
pub struct FrameSetup {
    pub shadow_matrix: Option<bruin_core::glam::Mat4>,
    /// The nodes over the instances, if rays are cast.
    pub trace_end: Option<usize>,
    pub bloom_threshold: f32,
    pub flip_v: bool,
    pub shadow_map_size: u32,
}

impl Frame {
    pub fn new(scene: &Scene, list: &RenderList, setup: &FrameSetup) -> Self {
        let env = &scene.environment;
        let camera = &scene.camera;
        let mut values = [[0.0; 4]; 13];
        let mut put = |at: usize, v: bruin_core::glam::Vec3, w: f32| {
            values[at] = [v.x, v.y, v.z, w];
        };
        let flag = |on: bool| f32::from(u8::from(on));
        let sun = &env.sun;
        let ambient = &env.ambient;
        // Without a sky, water reflects the plain background.
        let (top, horizon, clouds) = env
            .sky
            .map_or((env.background, env.background, 0.0), |sky| {
                (sky.top, sky.horizon, sky.clouds)
            });
        let orthographic = matches!(camera.projection, Projection::Orthographic { .. });

        put(0, camera.position, flag(orthographic));
        put(1, camera.forward(), list.point_lights.len() as f32);
        put(
            2,
            sun.direction.normalize_or_zero(),
            flag(setup.shadow_matrix.is_some()),
        );
        put(
            3,
            sun.color * sun.intensity,
            flag(setup.trace_end.is_some()),
        );
        put(
            4,
            bruin_core::glam::Vec3::new(1.0, 0.93, 0.75) * sun.intensity.min(1.0),
            setup.trace_end.unwrap_or(0) as f32,
        );
        let texel = sun.shadow_extent * 2.0 / setup.shadow_map_size as f32;
        put(5, ambient.sky * ambient.intensity, texel * 1.5);
        put(6, ambient.ground * ambient.intensity, setup.bloom_threshold);
        put(9, env.fog_color(), flag(env.fog.is_some()));
        put(11, top, 0.0);
        put(12, horizon, 0.0);

        // Wrapped hourly, which keeps single precision phases smooth.
        let time = scene.time.rem_euclid(3600.0) as f32;
        let wind = env.wind;
        values[7] = [wind.heading().x, wind.heading().y, wind.strength, time];
        values[8] = env.interactor.to_array();
        let (near, far) = env.fog.map_or((0.0, 1.0), |fog| (fog.near, fog.far));
        values[10] = [near, far.max(near + 1e-3), clouds, flag(setup.flip_v)];

        let mut positions = [[0.0; 4]; MAX_POINT_LIGHTS];
        let mut colors = [[0.0; 4]; MAX_POINT_LIGHTS];
        for (i, (position, light)) in list.point_lights.iter().enumerate() {
            let c = light.color * light.intensity;
            positions[i] = [position.x, position.y, position.z, light.range.max(1e-3)];
            colors[i] = [c.x, c.y, c.z, 0.0];
        }
        Self {
            values,
            positions,
            colors,
            shadow_matrix: setup.shadow_matrix.unwrap_or_default().to_cols_array(),
        }
    }

    /// Sets the frame's uniforms for the next draw.
    pub fn set(&self, u: &Uniforms) {
        set(&u.frame, &self.values);
        set(&u.point_position_range, &self.positions);
        set(&u.point_color, &self.colors);
        // SAFETY: sixteen floats for one matrix.
        unsafe {
            bgfx_set_uniform(u.shadow_matrix.0, self.shadow_matrix.as_ptr().cast(), 1);
        }
    }
}

/// A material's values.
pub fn material(m: &Material, scene: &Scene) -> Vec4s<13> {
    let mut v = [[0.0; 4]; 13];
    let flag = |on: bool| f32::from(u8::from(on));
    let three = |c: bruin_core::glam::Vec3, w: f32| [c.x, c.y, c.z, w];
    v[0] = m.color.to_array();
    v[2][3] = m.sway;
    match m.surface {
        Surface::Standard => {
            v[1] = three(m.emissive, m.metallic);
            v[2] = [m.roughness, flag(m.unlit), m.alpha_cutoff, m.sway];
            v[3] = [
                m.fade_distance,
                flag(
                    m.texture(bruin_core::material::TextureSlot::Normal)
                        .is_some(),
                ),
                m.normal_scale,
                m.occlusion_strength,
            ];
            v[4] = [m.uv_scale.x, m.uv_scale.y, 0.0, 0.0];
        }
        Surface::Terrain => {
            v[3][2] = m.normal_scale;
            let mapped = m.surface_maps.iter().all(Option::is_some);
            v[4] = [1.0, 1.0, m.layer_scale, flag(mapped)];
            v[5] = [m.wet.x, m.wet.y, 0.0, 0.0];
        }
        Surface::Water => {
            v[5][2] = m.water.foam;
            v[6] = three(m.water.shallow, 0.0);
            v[7] = three(m.water.deep, 0.0);
            let waves = water::waves(scene.environment.wind, m.water.wave_height, scene.time);
            for (i, w) in waves.iter().enumerate().take(WAVE_COUNT) {
                v[8 + i] = [w.direction.x, w.direction.y, w.number, w.amplitude];
                v[12][i] = w.phase;
            }
        }
    }
    v
}
