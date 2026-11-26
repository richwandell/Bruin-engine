//! The low level wasm API. Game code should use the TypeScript SDK in `sdk/`,
//! which wraps these handle based calls in objects.
//!
//! Colors are sRGB in `0..=1`, angles are radians, quaternions are `x, y, z, w`.

mod gl;
mod post;
mod renderer;
mod tracer;

use engine_core::animation::PlayOptions;
use engine_core::camera::Projection;
use engine_core::character::Character;
use engine_core::color::{linear_from_srgb, srgb_to_linear};
use engine_core::environment::{Fog, PointLight, Sky};
use engine_core::geometry::Geometry;
use engine_core::glam::{EulerRot, Quat, Vec2, Vec3, Vec4};
use engine_core::ik::{Kind, Target};
use engine_core::material::{Material, Surface, TextureSlot};
use engine_core::model::{self, Model};
use engine_core::physics::{BodyKind, BodyOptions, Shape};
use engine_core::raycast::{raycast, Ray, RayHit};
use engine_core::scene::Scene;
use engine_core::skin::Skin;
use engine_core::water;
use renderer::{Renderer, Sampling, TextureSource, Wrap};
use wasm_bindgen::prelude::*;
use web_sys::{HtmlCanvasElement, ImageBitmap};

/// `[entity, distance, point, normal]`
fn encode_hit(hit: RayHit) -> Vec<f64> {
    let mut out = vec![f64::from(hit.entity), f64::from(hit.distance)];
    out.extend(hit.point.to_array().map(f64::from));
    out.extend(hit.normal.to_array().map(f64::from));
    out
}

fn error(message: impl std::fmt::Display) -> JsError {
    JsError::new(&message.to_string())
}

/// `wrap` codes: 0 repeat, 1 clamp, 2 mirror.
fn sampling(nearest: bool, wrap_s: u8, wrap_t: u8, srgb: bool) -> Sampling {
    let wrap = |code| match code {
        1 => Wrap::Clamp,
        2 => Wrap::Mirror,
        _ => Wrap::Repeat,
    };
    Sampling {
        nearest,
        wrap_s: wrap(wrap_s),
        wrap_t: wrap(wrap_t),
        srgb,
    }
}

/// The URIs of the external buffers a model file refers to.
#[wasm_bindgen]
pub fn model_buffer_uris(file: &[u8]) -> Result<Vec<String>, JsError> {
    model::buffer_uris(file).map_err(error)
}

/// A parsed glTF model, not yet part of any engine.
#[wasm_bindgen]
pub struct ModelData(Model);

#[wasm_bindgen]
impl ModelData {
    /// `buffers` holds the contents of each of [`model_buffer_uris`].
    #[wasm_bindgen(constructor)]
    pub fn new(file: &[u8], buffers: Vec<js_sys::Uint8Array>) -> Result<ModelData, JsError> {
        console_error_panic_hook::set_once();
        let buffers: Vec<Vec<u8>> = buffers.iter().map(|b| b.to_vec()).collect();
        model::load(file, &buffers).map(ModelData).map_err(error)
    }

    /// Materials, textures and nodes as JSON.
    pub fn description(&self) -> Result<String, JsError> {
        serde_json::to_string(&self.0.description).map_err(error)
    }

    /// The encoded bytes of an image stored inside the model.
    pub fn image(&self, index: usize) -> Result<Vec<u8>, JsError> {
        self.0
            .images
            .get(index)
            .cloned()
            .flatten()
            .ok_or_else(|| error(format!("image {index} is not embedded in the model")))
    }
}

#[wasm_bindgen]
pub struct Engine {
    scene: Scene,
    renderer: Renderer,
    /// `[animator, clip]` pairs not yet collected by [`Engine::take_finished`].
    finished: Vec<u32>,
}

#[wasm_bindgen]
impl Engine {
    #[wasm_bindgen(constructor)]
    pub fn new(canvas: HtmlCanvasElement, antialias: bool) -> Result<Engine, JsError> {
        console_error_panic_hook::set_once();
        Ok(Engine {
            scene: Scene::new(),
            renderer: Renderer::new(canvas, antialias).map_err(error)?,
            finished: Vec::new(),
        })
    }

    // ----- frame -----------------------------------------------------------

    /// Advances animation, physics, characters and inverse kinematics, in
    /// that order. Returns `[a, b, started]` collision triples.
    pub fn step(&mut self, dt: f32) -> Vec<u32> {
        self.scene.restore_ik();
        for (animator, clip) in self.scene.animate(dt) {
            self.finished.extend([animator, clip as u32]);
        }
        let events = self.scene.step_physics(dt);
        if dt.is_finite() && dt > 0.0 {
            self.scene.time += f64::from(dt);
        }
        self.scene.solve_ik();
        events
            .into_iter()
            .flat_map(|e| [e.a, e.b, e.started as u32])
            .collect()
    }

    /// `[animator, clip]` pairs for one-shot clips that have ended.
    pub fn take_finished(&mut self) -> Vec<u32> {
        std::mem::take(&mut self.finished)
    }

    /// Whether `step(dt)` would simulate anything.
    pub fn will_simulate(&self, dt: f32) -> bool {
        self.scene.physics.will_simulate(dt)
    }

    pub fn render(&mut self) {
        let alpha = self.scene.physics.alpha();
        self.scene.update_world_transforms(alpha);
        self.renderer.render(&self.scene);
    }

    pub fn resize(&mut self, width: u32, height: u32) {
        self.renderer.resize(width, height);
    }

    pub fn restore_context(&mut self) -> Result<(), JsError> {
        self.renderer.restore().map_err(error)
    }

    /// Whether rigid geometry casts the sun's shadows by ray tracing.
    pub fn set_ray_traced_shadows(&mut self, enabled: bool) {
        self.renderer.set_ray_traced_shadows(enabled);
    }

    /// Turns post-processing on, or off with `enabled` false. Fails if the
    /// device does not support it.
    pub fn set_post_processing(
        &mut self,
        enabled: bool,
        bloom_strength: f32,
        bloom_threshold: f32,
        saturation: f32,
        contrast: f32,
        vignette: f32,
    ) -> Result<(), JsError> {
        let values = [
            bloom_strength,
            bloom_threshold,
            saturation,
            contrast,
            vignette,
        ];
        if values.iter().any(|v| !v.is_finite()) {
            return Err(error("post-processing settings must be finite numbers"));
        }
        let settings = enabled.then(|| post::Settings {
            bloom_strength: bloom_strength.max(0.0),
            bloom_threshold: bloom_threshold.max(0.0),
            saturation: saturation.max(0.0),
            contrast: contrast.max(0.0),
            vignette: vignette.clamp(0.0, 1.0),
        });
        self.renderer.set_post_processing(settings).map_err(error)
    }

    /// `[draw calls, triangles, entities, traced instances, traced triangles]`
    /// for the last frame.
    pub fn stats(&self) -> Vec<u32> {
        vec![
            self.renderer.stats.draw_calls,
            self.renderer.stats.triangles,
            self.scene.entities.len() as u32,
            self.renderer.stats.traced_instances,
            self.renderer.stats.traced_triangles,
        ]
    }

    // ----- meshes ----------------------------------------------------------

    pub fn create_cuboid(&mut self, width: f32, height: f32, depth: f32) -> u32 {
        self.add_mesh(Geometry::cuboid(width, height, depth))
    }

    pub fn create_plane(&mut self, width: f32, depth: f32) -> u32 {
        self.add_mesh(Geometry::plane(width, depth))
    }

    pub fn create_sphere(&mut self, radius: f32, segments: u32, rings: u32) -> u32 {
        self.add_mesh(Geometry::sphere(radius, segments, rings))
    }

    pub fn create_cylinder(
        &mut self,
        radius_top: f32,
        radius_bottom: f32,
        height: f32,
        segments: u32,
    ) -> u32 {
        self.add_mesh(Geometry::cylinder(
            radius_top,
            radius_bottom,
            height,
            segments,
        ))
    }

    pub fn create_torus(
        &mut self,
        radius: f32,
        tube: f32,
        segments: u32,
        tube_segments: u32,
    ) -> u32 {
        self.add_mesh(Geometry::torus(radius, tube, segments, tube_segments))
    }

    /// `colors` is RGBA per vertex, sRGB unless `linear_colors`.
    pub fn create_mesh(
        &mut self,
        positions: &[f32],
        normals: &[f32],
        uvs: &[f32],
        colors: &[f32],
        indices: &[u32],
        linear_colors: bool,
    ) -> Result<u32, JsError> {
        let colors: Vec<f32> = colors
            .iter()
            .enumerate()
            .map(|(i, &c)| {
                // Alpha is never gamma encoded.
                if linear_colors || i % 4 == 3 {
                    c
                } else {
                    srgb_to_linear(c)
                }
            })
            .collect();
        let geometry =
            Geometry::from_buffers(positions, normals, uvs, &colors, indices).map_err(error)?;
        Ok(self.add_mesh(geometry))
    }

    /// Adds one of a parsed model's meshes to the engine.
    pub fn create_model_mesh(&mut self, model: &ModelData, index: usize) -> Result<u32, JsError> {
        let geometry = model
            .0
            .meshes
            .get(index)
            .ok_or_else(|| error(format!("the model has no mesh {index}")))?;
        Ok(self.add_mesh(geometry.clone()))
    }

    pub fn destroy_mesh(&mut self, mesh: u32) -> Result<(), JsError> {
        self.scene.remove_mesh(mesh)?;
        self.renderer.remove_mesh(mesh);
        Ok(())
    }

    // ----- skins and animation ---------------------------------------------

    pub fn create_model_skin(&mut self, model: &ModelData, index: usize) -> Result<u32, JsError> {
        let inverse_bind = model
            .0
            .skins
            .get(index)
            .ok_or_else(|| error(format!("the model has no skin {index}")))?
            .clone();
        Ok(self.scene.skins.insert(Skin { inverse_bind }))
    }

    pub fn destroy_skin(&mut self, skin: u32) -> Result<(), JsError> {
        Ok(self.scene.remove_skin(skin)?)
    }

    /// Makes an entity's mesh follow one entity per joint of the skin.
    pub fn set_skin(&mut self, id: u32, skin: u32, joints: &[u32]) -> Result<(), JsError> {
        Ok(self.scene.set_skin(id, skin, joints)?)
    }

    pub fn create_model_clip(&mut self, model: &ModelData, index: usize) -> Result<u32, JsError> {
        let clip = model
            .0
            .clips
            .get(index)
            .ok_or_else(|| error(format!("the model has no animation {index}")))?
            .clone();
        Ok(self.scene.clips.insert(clip))
    }

    pub fn destroy_clip(&mut self, clip: u32) -> Result<(), JsError> {
        Ok(self.scene.remove_clip(clip)?)
    }

    pub fn clip_duration(&self, clip: u32) -> Result<f32, JsError> {
        let clip = self.scene.clips.get(clip);
        Ok(clip
            .ok_or_else(|| error("the animation clip has been destroyed"))?
            .duration)
    }

    /// `targets` are the entities the clips' channels refer to by node index.
    pub fn create_animator(
        &mut self,
        root: u32,
        targets: &[u32],
        clips: &[u32],
    ) -> Result<u32, JsError> {
        Ok(self.scene.create_animator(root, targets, clips)?)
    }

    pub fn play_animation(
        &mut self,
        animator: u32,
        clip: usize,
        looping: bool,
        speed: f32,
        fade: f32,
        restart: bool,
    ) -> Result<(), JsError> {
        if !speed.is_finite() {
            return Err(error("animation speed must be a finite number"));
        }
        let options = PlayOptions {
            looping,
            speed,
            fade,
            restart,
        };
        Ok(self.scene.play(animator, clip, options)?)
    }

    pub fn stop_animation(&mut self, animator: u32, fade: f32) -> Result<(), JsError> {
        self.scene.animator_mut(animator)?.stop(fade);
        Ok(())
    }

    /// The index of the current clip, or -1.
    pub fn current_animation(&self, animator: u32) -> Result<i32, JsError> {
        let current = self.scene.animator(animator)?.current();
        Ok(current.map_or(-1, |c| c as i32))
    }

    pub fn animation_time(&self, animator: u32) -> Result<f32, JsError> {
        Ok(self.scene.animator(animator)?.time())
    }

    pub fn set_animation_time(&mut self, animator: u32, time: f32) -> Result<(), JsError> {
        Ok(self.scene.set_animation_time(animator, time)?)
    }

    pub fn animation_paused(&self, animator: u32) -> Result<bool, JsError> {
        Ok(self.scene.animator(animator)?.paused)
    }

    pub fn set_animation_paused(&mut self, animator: u32, paused: bool) -> Result<(), JsError> {
        self.scene.animator_mut(animator)?.paused = paused;
        Ok(())
    }

    // ----- inverse kinematics ----------------------------------------------

    pub fn create_limb_ik(&mut self, bone: u32) -> Result<u32, JsError> {
        Ok(self.scene.add_limb_ik(bone)?)
    }

    /// The direction `(x, y, z)`, in the space of the `reference` entity (0 for
    /// the world), is the way the bone currently faces.
    pub fn create_aim_ik(
        &mut self,
        bone: u32,
        reference: u32,
        x: f32,
        y: f32,
        z: f32,
    ) -> Result<u32, JsError> {
        let mut forward = Vec3::new(x, y, z);
        if reference != 0 {
            forward = self
                .scene
                .world_matrix(reference)?
                .transform_vector3(forward);
        }
        let forward = forward
            .try_normalize()
            .ok_or_else(|| error("the forward direction cannot be zero"))?;
        Ok(self.scene.add_aim_ik(bone, forward)?)
    }

    pub fn has_ik(&self, id: u32) -> bool {
        self.scene.constraints.contains(id)
    }

    pub fn destroy_ik(&mut self, id: u32) {
        self.scene.constraints.remove(id);
    }

    pub fn set_ik_point(&mut self, id: u32, x: f32, y: f32, z: f32) -> Result<(), JsError> {
        self.scene.constraint_mut(id)?.target = Target::Point(Vec3::new(x, y, z));
        Ok(())
    }

    pub fn set_ik_entity(&mut self, id: u32, entity: u32) -> Result<(), JsError> {
        self.scene.entity(entity)?;
        self.scene.constraint_mut(id)?.target = Target::Entity(entity);
        Ok(())
    }

    pub fn set_ik_weight(&mut self, id: u32, weight: f32) -> Result<(), JsError> {
        self.scene.constraint_mut(id)?.weight = weight;
        Ok(())
    }

    pub fn set_ik_pole(&mut self, id: u32, x: f32, y: f32, z: f32) -> Result<(), JsError> {
        match &mut self.scene.constraint_mut(id)?.kind {
            Kind::Limb { pole } => *pole = Some(Vec3::new(x, y, z)),
            Kind::Aim { .. } => return Err(error("only limb IK has a pole")),
        }
        Ok(())
    }

    pub fn clear_ik_pole(&mut self, id: u32) -> Result<(), JsError> {
        if let Kind::Limb { pole } = &mut self.scene.constraint_mut(id)?.kind {
            *pole = None;
        }
        Ok(())
    }

    pub fn set_ik_max_angle(&mut self, id: u32, angle: f32) -> Result<(), JsError> {
        match &mut self.scene.constraint_mut(id)?.kind {
            Kind::Aim { max_angle, .. } => *max_angle = angle,
            Kind::Limb { .. } => return Err(error("only aim IK has a maximum angle")),
        }
        Ok(())
    }

    // ----- textures --------------------------------------------------------

    #[allow(clippy::too_many_arguments)]
    pub fn create_texture_from_pixels(
        &mut self,
        width: u32,
        height: u32,
        data: Vec<u8>,
        nearest: bool,
        wrap_s: u8,
        wrap_t: u8,
        srgb: bool,
    ) -> Result<u32, JsError> {
        let expected = width as u64 * height as u64 * 4;
        if expected == 0 || data.len() as u64 != expected {
            return Err(error(format!(
                "a {width}x{height} RGBA texture needs {expected} bytes, got {}",
                data.len()
            )));
        }
        let source = TextureSource::Pixels {
            width,
            height,
            data,
        };
        self.renderer
            .create_texture(source, sampling(nearest, wrap_s, wrap_t, srgb))
            .map_err(error)
    }

    pub fn create_texture_from_bitmap(
        &mut self,
        bitmap: ImageBitmap,
        nearest: bool,
        wrap_s: u8,
        wrap_t: u8,
        srgb: bool,
    ) -> Result<u32, JsError> {
        self.renderer
            .create_texture(
                TextureSource::Bitmap(bitmap),
                sampling(nearest, wrap_s, wrap_t, srgb),
            )
            .map_err(error)
    }

    pub fn destroy_texture(&mut self, texture: u32) -> Result<(), JsError> {
        if !self.renderer.remove_texture(texture) {
            return Err(error(format!("texture {texture} does not exist")));
        }
        for (_, material) in self.scene.materials.iter_mut() {
            material.forget_texture(texture);
        }
        Ok(())
    }

    // ----- materials -------------------------------------------------------

    pub fn create_material(&mut self) -> u32 {
        self.scene.materials.insert(Material::default())
    }

    pub fn set_material_color(
        &mut self,
        id: u32,
        r: f32,
        g: f32,
        b: f32,
        a: f32,
    ) -> Result<(), JsError> {
        self.material(id)?.color = linear_from_srgb(r, g, b).extend(a);
        Ok(())
    }

    /// `intensity` scales the color, and may exceed 1.
    pub fn set_material_emissive(
        &mut self,
        id: u32,
        r: f32,
        g: f32,
        b: f32,
        intensity: f32,
    ) -> Result<(), JsError> {
        self.material(id)?.emissive = linear_from_srgb(r, g, b) * intensity;
        Ok(())
    }

    pub fn set_material_surface(
        &mut self,
        id: u32,
        metallic: f32,
        roughness: f32,
    ) -> Result<(), JsError> {
        let m = self.material(id)?;
        m.metallic = metallic;
        m.roughness = roughness;
        Ok(())
    }

    pub fn set_material_flags(
        &mut self,
        id: u32,
        unlit: bool,
        double_sided: bool,
        transparent: bool,
    ) -> Result<(), JsError> {
        let m = self.material(id)?;
        m.unlit = unlit;
        m.double_sided = double_sided;
        m.transparent = transparent;
        Ok(())
    }

    /// `slot`: 0 base color, 1 metallic-roughness, 2 normal, 3 occlusion,
    /// 4 emissive. A `texture` of 0 empties the slot.
    pub fn set_material_texture(
        &mut self,
        id: u32,
        slot: usize,
        texture: u32,
    ) -> Result<(), JsError> {
        if texture != 0 && !self.renderer.has_texture(texture) {
            return Err(error(format!("texture {texture} does not exist")));
        }
        let slot = *TextureSlot::ALL
            .get(slot)
            .ok_or_else(|| error("unknown texture slot"))?;
        self.material(id)?.textures[slot as usize] = (texture != 0).then_some(texture);
        Ok(())
    }

    pub fn set_material_maps(
        &mut self,
        id: u32,
        uv_scale_x: f32,
        uv_scale_y: f32,
        normal_scale: f32,
        occlusion_strength: f32,
        alpha_cutoff: f32,
    ) -> Result<(), JsError> {
        let m = self.material(id)?;
        m.uv_scale = Vec2::new(uv_scale_x, uv_scale_y);
        m.normal_scale = normal_scale;
        m.occlusion_strength = occlusion_strength;
        m.alpha_cutoff = alpha_cutoff;
        Ok(())
    }

    pub fn set_material_foliage(
        &mut self,
        id: u32,
        sway: f32,
        fade_distance: f32,
    ) -> Result<(), JsError> {
        let m = self.material(id)?;
        m.sway = sway;
        m.fade_distance = fade_distance;
        Ok(())
    }

    /// Turns a material into terrain. `layers` holds four texture ids (0 for
    /// none) for grass, rock, sand and dirt, and `surfaces` either nothing or
    /// their normal and roughness maps. Ground within `wet_reach` above
    /// `wet_level` looks wet.
    pub fn set_material_terrain(
        &mut self,
        id: u32,
        layers: &[u32],
        surfaces: &[u32],
        scale: f32,
        wet_level: f32,
        wet_reach: f32,
    ) -> Result<(), JsError> {
        if layers.len() != 4 || !(surfaces.is_empty() || surfaces.len() == 4) {
            return Err(error("terrain needs four layers"));
        }
        if let Some(&missing) = layers
            .iter()
            .chain(surfaces)
            .find(|&&t| t != 0 && !self.renderer.has_texture(t))
        {
            return Err(error(format!("texture {missing} does not exist")));
        }
        let m = self.material(id)?;
        m.surface = Surface::Terrain;
        for (slot, &texture) in m.layers.iter_mut().zip(layers) {
            *slot = (texture != 0).then_some(texture);
        }
        for (i, slot) in m.surface_maps.iter_mut().enumerate() {
            *slot = surfaces.get(i).copied().filter(|&t| t != 0);
        }
        m.layer_scale = scale;
        m.wet = Vec2::new(wet_level, wet_reach.max(0.0));
        Ok(())
    }

    /// Turns a material into water. Colors are sRGB.
    #[allow(clippy::too_many_arguments)]
    pub fn set_material_water(
        &mut self,
        id: u32,
        shallow_r: f32,
        shallow_g: f32,
        shallow_b: f32,
        deep_r: f32,
        deep_g: f32,
        deep_b: f32,
        wave_height: f32,
        foam: f32,
    ) -> Result<(), JsError> {
        let m = self.material(id)?;
        m.surface = Surface::Water;
        m.water.shallow = linear_from_srgb(shallow_r, shallow_g, shallow_b);
        m.water.deep = linear_from_srgb(deep_r, deep_g, deep_b);
        m.water.wave_height = wave_height.max(0.0);
        m.water.foam = foam;
        Ok(())
    }

    /// How far a water material's surface currently is above its calm level at
    /// a world position, in deep water.
    pub fn water_height(&self, material: u32, x: f32, z: f32) -> Result<f32, JsError> {
        let m = self
            .scene
            .materials
            .get(material)
            .ok_or_else(|| error(format!("material {material} does not exist")))?;
        let waves = water::waves(
            self.scene.environment.wind,
            m.water.wave_height,
            self.scene.time,
        );
        Ok(water::surface_height(&waves, Vec2::new(x, z)))
    }

    pub fn destroy_material(&mut self, id: u32) -> Result<(), JsError> {
        Ok(self.scene.remove_material(id)?)
    }

    // ----- entities --------------------------------------------------------

    pub fn spawn(&mut self) -> u32 {
        self.scene.spawn()
    }

    /// Destroys an entity and its descendants, returning every removed id.
    pub fn despawn(&mut self, id: u32) -> Result<Vec<u32>, JsError> {
        Ok(self.scene.despawn(id)?)
    }

    pub fn is_alive(&self, id: u32) -> bool {
        self.scene.entities.contains(id)
    }

    pub fn set_position(&mut self, id: u32, x: f32, y: f32, z: f32) -> Result<(), JsError> {
        Ok(self.scene.set_position(id, Vec3::new(x, y, z))?)
    }

    pub fn position(&self, id: u32) -> Result<Vec<f32>, JsError> {
        Ok(self
            .scene
            .entity(id)?
            .transform
            .position
            .to_array()
            .to_vec())
    }

    pub fn world_position(&self, id: u32) -> Result<Vec<f32>, JsError> {
        let matrix = self.scene.world_matrix(id)?;
        Ok(matrix.w_axis.truncate().to_array().to_vec())
    }

    pub fn set_rotation(&mut self, id: u32, x: f32, y: f32, z: f32, w: f32) -> Result<(), JsError> {
        let rotation = Quat::from_xyzw(x, y, z, w);
        if rotation.length_squared() < 1e-12 {
            return Err(error("a rotation quaternion cannot be zero"));
        }
        self.scene.entity_mut(id)?.transform.rotation = rotation.normalize();
        Ok(())
    }

    /// Yaw (Y), then pitch (X), then roll (Z).
    pub fn set_euler(&mut self, id: u32, x: f32, y: f32, z: f32) -> Result<(), JsError> {
        self.scene.entity_mut(id)?.transform.rotation = Quat::from_euler(EulerRot::YXZ, y, x, z);
        Ok(())
    }

    /// Applies a rotation about an axis in the parent's space.
    pub fn rotate(&mut self, id: u32, x: f32, y: f32, z: f32, angle: f32) -> Result<(), JsError> {
        if let Some(axis) = Vec3::new(x, y, z).try_normalize() {
            let transform = &mut self.scene.entity_mut(id)?.transform;
            transform.rotation =
                (Quat::from_axis_angle(axis, angle) * transform.rotation).normalize();
        }
        Ok(())
    }

    pub fn rotation(&self, id: u32) -> Result<Vec<f32>, JsError> {
        Ok(self
            .scene
            .entity(id)?
            .transform
            .rotation
            .to_array()
            .to_vec())
    }

    pub fn set_scale(&mut self, id: u32, x: f32, y: f32, z: f32) -> Result<(), JsError> {
        self.scene.entity_mut(id)?.transform.scale = Vec3::new(x, y, z);
        Ok(())
    }

    pub fn scale(&self, id: u32) -> Result<Vec<f32>, JsError> {
        Ok(self.scene.entity(id)?.transform.scale.to_array().to_vec())
    }

    pub fn look_at(&mut self, id: u32, x: f32, y: f32, z: f32) -> Result<(), JsError> {
        Ok(self.scene.look_at(id, Vec3::new(x, y, z), Vec3::Y)?)
    }

    /// A `parent` of 0 detaches the entity.
    pub fn set_parent(&mut self, id: u32, parent: u32) -> Result<(), JsError> {
        Ok(self.scene.set_parent(id, (parent != 0).then_some(parent))?)
    }

    /// A `mesh` of 0 removes the mesh.
    pub fn set_mesh(&mut self, id: u32, mesh: u32) -> Result<(), JsError> {
        Ok(self.scene.set_mesh(id, (mesh != 0).then_some(mesh))?)
    }

    /// A `material` of 0 restores the default material.
    pub fn set_material(&mut self, id: u32, material: u32) -> Result<(), JsError> {
        Ok(self
            .scene
            .set_material(id, (material != 0).then_some(material))?)
    }

    pub fn set_visible(&mut self, id: u32, visible: bool) -> Result<(), JsError> {
        self.scene.entity_mut(id)?.visible = visible;
        Ok(())
    }

    pub fn set_cast_shadow(&mut self, id: u32, cast: bool) -> Result<(), JsError> {
        self.scene.entity_mut(id)?.cast_shadow = cast;
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    pub fn set_point_light(
        &mut self,
        id: u32,
        r: f32,
        g: f32,
        b: f32,
        intensity: f32,
        range: f32,
    ) -> Result<(), JsError> {
        self.scene.entity_mut(id)?.light = Some(PointLight {
            color: linear_from_srgb(r, g, b),
            intensity,
            range,
        });
        Ok(())
    }

    pub fn remove_point_light(&mut self, id: u32) -> Result<(), JsError> {
        self.scene.entity_mut(id)?.light = None;
        Ok(())
    }

    // ----- camera ----------------------------------------------------------

    pub fn set_perspective(&mut self, fov_y: f32, near: f32, far: f32) {
        self.scene.camera.projection = Projection::Perspective { fov_y, near, far };
    }

    pub fn set_orthographic(&mut self, height: f32, near: f32, far: f32) {
        self.scene.camera.projection = Projection::Orthographic { height, near, far };
    }

    pub fn set_camera_position(&mut self, x: f32, y: f32, z: f32) {
        self.scene.camera.position = Vec3::new(x, y, z);
    }

    pub fn camera_position(&self) -> Vec<f32> {
        self.scene.camera.position.to_array().to_vec()
    }

    pub fn set_camera_euler(&mut self, x: f32, y: f32, z: f32) {
        self.scene.camera.rotation = Quat::from_euler(EulerRot::YXZ, y, x, z);
    }

    pub fn camera_look_at(&mut self, x: f32, y: f32, z: f32) {
        self.scene.camera.look_at(Vec3::new(x, y, z), Vec3::Y);
    }

    pub fn camera_forward(&self) -> Vec<f32> {
        self.scene.camera.forward().to_array().to_vec()
    }

    /// `[origin, direction]` of the ray through normalized device coordinates.
    pub fn camera_ray(&self, ndc_x: f32, ndc_y: f32) -> Vec<f32> {
        let ray = self
            .scene
            .camera
            .ray_from_ndc(Vec2::new(ndc_x, ndc_y), self.renderer.aspect());
        [ray.origin.to_array(), ray.direction.to_array()].concat()
    }

    // ----- environment -----------------------------------------------------

    pub fn set_background(&mut self, r: f32, g: f32, b: f32) {
        self.scene.environment.background = Vec3::new(r, g, b);
    }

    pub fn set_sun_direction(&mut self, x: f32, y: f32, z: f32) {
        if let Some(direction) = Vec3::new(x, y, z).try_normalize() {
            self.scene.environment.sun.direction = direction;
        }
    }

    pub fn set_sun_light(&mut self, r: f32, g: f32, b: f32, intensity: f32) {
        let sun = &mut self.scene.environment.sun;
        sun.color = linear_from_srgb(r, g, b);
        sun.intensity = intensity;
    }

    pub fn set_sun_shadows(&mut self, enabled: bool, extent: f32) {
        let sun = &mut self.scene.environment.sun;
        sun.cast_shadows = enabled;
        sun.shadow_extent = extent;
    }

    #[allow(clippy::too_many_arguments)]
    pub fn set_ambient(
        &mut self,
        sky_r: f32,
        sky_g: f32,
        sky_b: f32,
        ground_r: f32,
        ground_g: f32,
        ground_b: f32,
        intensity: f32,
    ) {
        let ambient = &mut self.scene.environment.ambient;
        ambient.sky = linear_from_srgb(sky_r, sky_g, sky_b);
        ambient.ground = linear_from_srgb(ground_r, ground_g, ground_b);
        ambient.intensity = intensity;
    }

    pub fn set_fog(&mut self, r: f32, g: f32, b: f32, near: f32, far: f32) {
        self.scene.environment.fog = Some(Fog {
            color: Vec3::new(r, g, b),
            near,
            far,
        });
    }

    pub fn clear_fog(&mut self) {
        self.scene.environment.fog = None;
    }

    /// Seconds simulated so far.
    pub fn time(&self) -> f64 {
        self.scene.time
    }

    pub fn set_wind(&mut self, x: f32, z: f32, strength: f32) {
        let wind = &mut self.scene.environment.wind;
        if let Some(direction) = Vec2::new(x, z).try_normalize() {
            wind.direction = direction;
        }
        wind.strength = strength.max(0.0);
    }

    #[allow(clippy::too_many_arguments)]
    pub fn set_sky(
        &mut self,
        top_r: f32,
        top_g: f32,
        top_b: f32,
        horizon_r: f32,
        horizon_g: f32,
        horizon_b: f32,
        clouds: f32,
    ) {
        self.scene.environment.sky = Some(Sky {
            top: Vec3::new(top_r, top_g, top_b),
            horizon: Vec3::new(horizon_r, horizon_g, horizon_b),
            clouds: clouds.clamp(0.0, 1.0),
        });
    }

    pub fn clear_sky(&mut self) {
        self.scene.environment.sky = None;
    }

    /// Foliage bends away from this sphere. A radius of 0 turns it off.
    pub fn set_interactor(&mut self, x: f32, y: f32, z: f32, radius: f32) {
        self.scene.environment.interactor = Vec4::new(x, y, z, radius.max(0.0));
    }

    // ----- collision and characters ----------------------------------------

    /// A `mesh` of 0 removes the collider.
    pub fn set_collider(&mut self, id: u32, mesh: u32) -> Result<(), JsError> {
        Ok(self.scene.set_collider(id, (mesh != 0).then_some(mesh))?)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn create_character(
        &mut self,
        id: u32,
        radius: f32,
        height: f32,
        max_slope: f32,
        snap_distance: f32,
        step_height: f32,
        mass: f32,
    ) -> Result<(), JsError> {
        let mut character = Character::new(radius, height);
        character.max_slope = max_slope;
        character.snap_distance = snap_distance;
        character.step_height = step_height;
        character.mass = mass;
        Ok(self.scene.add_character(id, character)?)
    }

    pub fn remove_character(&mut self, id: u32) {
        self.scene.remove_character(id);
    }

    /// `[velocity, grounded, ground normal, ground entity or 0, gravity scale]`
    pub fn character_state(&self, id: u32) -> Result<Vec<f64>, JsError> {
        let c = self.scene.character(id)?;
        let mut out: Vec<f64> = c.velocity.to_array().map(f64::from).to_vec();
        out.push(f64::from(u8::from(c.grounded)));
        out.extend(c.ground_normal.to_array().map(f64::from));
        out.push(f64::from(c.ground.unwrap_or(0)));
        out.push(f64::from(c.gravity_scale));
        Ok(out)
    }

    pub fn set_character_velocity(
        &mut self,
        id: u32,
        x: f32,
        y: f32,
        z: f32,
    ) -> Result<(), JsError> {
        self.scene.character_mut(id)?.velocity = Vec3::new(x, y, z);
        Ok(())
    }

    pub fn set_character_gravity_scale(&mut self, id: u32, scale: f32) -> Result<(), JsError> {
        self.scene.character_mut(id)?.gravity_scale = scale;
        Ok(())
    }

    /// Like [`Engine::raycast`], but against colliders only.
    #[allow(clippy::too_many_arguments)]
    pub fn raycast_colliders(
        &self,
        ox: f32,
        oy: f32,
        oz: f32,
        dx: f32,
        dy: f32,
        dz: f32,
        max_distance: f32,
        ignore: u32,
    ) -> Vec<f64> {
        let ray = Ray::new(Vec3::new(ox, oy, oz), Vec3::new(dx, dy, dz));
        let ignore = (ignore != 0).then_some(ignore);
        let hit = self.scene.raycast_colliders(ray, max_distance, ignore);
        hit.map_or_else(Vec::new, encode_hit)
    }

    // ----- physics ---------------------------------------------------------

    pub fn set_gravity(&mut self, x: f32, y: f32, z: f32) {
        self.scene.physics.set_gravity(Vec3::new(x, y, z));
    }

    /// `kind`: 0 static, 1 dynamic, 2 kinematic. `shape`: 0 sphere (radius
    /// `x`), 1 box (half extents), 2 capsule and 3 cylinder (radius `x`, height
    /// `y`), 4 convex hull and 5 triangle mesh (of `mesh`).
    #[allow(clippy::too_many_arguments)]
    pub fn add_body(
        &mut self,
        id: u32,
        kind: u8,
        shape: u8,
        x: f32,
        y: f32,
        z: f32,
        mesh: u32,
        mass: f32,
        restitution: f32,
        friction: f32,
        gravity_scale: f32,
        sensor: bool,
        lock_rotation: bool,
        ccd: bool,
        linear_damping: f32,
        angular_damping: f32,
    ) -> Result<(), JsError> {
        let kind = match kind {
            0 => BodyKind::Static,
            1 => BodyKind::Dynamic,
            2 => BodyKind::Kinematic,
            _ => return Err(error("unknown body kind")),
        };
        let shape = match shape {
            0 => Shape::Sphere { radius: x },
            1 => Shape::Box {
                half_extents: Vec3::new(x, y, z),
            },
            2 => Shape::Capsule {
                radius: x,
                height: y,
            },
            3 => Shape::Cylinder {
                radius: x,
                height: y,
            },
            4 => Shape::Hull { mesh },
            5 => Shape::Mesh { mesh },
            _ => return Err(error("unknown body shape")),
        };
        let mut options = BodyOptions::new(kind, shape);
        options.mass = mass;
        options.restitution = restitution;
        options.friction = friction;
        options.gravity_scale = gravity_scale;
        options.sensor = sensor;
        options.lock_rotation = lock_rotation;
        options.ccd = ccd;
        options.linear_damping = linear_damping;
        options.angular_damping = angular_damping;
        Ok(self.scene.set_body(id, options)?)
    }

    pub fn remove_body(&mut self, id: u32) -> Result<(), JsError> {
        Ok(self.scene.remove_body(id)?)
    }

    pub fn has_body(&self, id: u32) -> Result<bool, JsError> {
        self.scene.entity(id)?;
        Ok(self.scene.has_body(id))
    }

    pub fn set_velocity(&mut self, id: u32, x: f32, y: f32, z: f32) -> Result<(), JsError> {
        Ok(self.scene.set_velocity(id, Vec3::new(x, y, z))?)
    }

    pub fn velocity(&self, id: u32) -> Result<Vec<f32>, JsError> {
        Ok(self.scene.velocity(id)?.to_array().to_vec())
    }

    pub fn set_angular_velocity(&mut self, id: u32, x: f32, y: f32, z: f32) -> Result<(), JsError> {
        Ok(self.scene.set_angular_velocity(id, Vec3::new(x, y, z))?)
    }

    pub fn angular_velocity(&self, id: u32) -> Result<Vec<f32>, JsError> {
        Ok(self.scene.angular_velocity(id)?.to_array().to_vec())
    }

    pub fn apply_impulse(&mut self, id: u32, x: f32, y: f32, z: f32) -> Result<(), JsError> {
        Ok(self.scene.apply_impulse(id, Vec3::new(x, y, z), None)?)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn apply_impulse_at(
        &mut self,
        id: u32,
        x: f32,
        y: f32,
        z: f32,
        px: f32,
        py: f32,
        pz: f32,
    ) -> Result<(), JsError> {
        let point = Vec3::new(px, py, pz);
        Ok(self
            .scene
            .apply_impulse(id, Vec3::new(x, y, z), Some(point))?)
    }

    pub fn apply_torque_impulse(&mut self, id: u32, x: f32, y: f32, z: f32) -> Result<(), JsError> {
        Ok(self.scene.apply_torque_impulse(id, Vec3::new(x, y, z))?)
    }

    // ----- queries ---------------------------------------------------------

    /// `[entity, distance, point, normal]`, or an empty array on a miss.
    /// An `ignore` of 0 ignores nothing.
    #[allow(clippy::too_many_arguments)]
    pub fn raycast(
        &mut self,
        ox: f32,
        oy: f32,
        oz: f32,
        dx: f32,
        dy: f32,
        dz: f32,
        max_distance: f32,
        ignore: u32,
    ) -> Vec<f64> {
        self.scene.update_world_transforms(1.0);
        let ray = Ray::new(Vec3::new(ox, oy, oz), Vec3::new(dx, dy, dz));
        let ignore = (ignore != 0).then_some(ignore);
        raycast(&self.scene, ray, max_distance, ignore).map_or_else(Vec::new, encode_hit)
    }
}

impl Engine {
    fn add_mesh(&mut self, geometry: Geometry) -> u32 {
        self.scene.meshes.insert(geometry)
    }

    fn material(&mut self, id: u32) -> Result<&mut Material, JsError> {
        self.scene
            .materials
            .get_mut(id)
            .ok_or_else(|| error(format!("material {id} does not exist")))
    }
}
