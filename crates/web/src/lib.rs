//! The low level wasm API. Game code should use the TypeScript SDK in `sdk/`,
//! which wraps these handle based calls in objects.
//!
//! Colors are sRGB in `0..=1`, angles are radians, quaternions are `x, y, z, w`.

mod controls;
mod gl;
mod helpers;
mod overlay;
mod post;
mod renderer;
mod tracer;

use bruin_core::animation::PlayOptions;
use bruin_core::camera::Projection;
use bruin_core::character::Character;
use bruin_core::clock::FrameClock;
use bruin_core::color::{linear_from_srgb, srgb_to_linear};
use bruin_core::environment::{Fog, PointLight, Sky};
use bruin_core::face::{FaceCapture, FaceOptions, Frame};
use bruin_core::geometry::Geometry;
use bruin_core::glam::{EulerRot, Quat, Vec2, Vec3, Vec4};
use bruin_core::hand::{self, DigitPose, HandPose, Handle};
use bruin_core::ik::{Kind, Target};
use bruin_core::input::{Gamepad, Keyboard};
use bruin_core::material::{Material, Surface, TextureSlot};
use bruin_core::model::{self, Model};
use bruin_core::navigation::{NavGrid, NavOptions};
use bruin_core::particles::{Burst, ParticleSettings, ParticleSystem};
use bruin_core::physics::{BodyKind, BodyOptions, Shape};
use bruin_core::raycast::{raycast, Ray, RayHit};
use bruin_core::scene::Scene;
use bruin_core::scene_file::{self, ExportOptions, SceneFile, TextureState};
use bruin_core::skin::Skin;
use bruin_core::ui::{Align, BoxStyle, Document, NodeChange, Rect, Shadow, TextStyle, Ui};
use bruin_core::water;
use renderer::{Renderer, Sampling, TextureSource, Wrap};
use std::rc::Rc;
use wasm_bindgen::prelude::*;
use web_sys::{HtmlCanvasElement, ImageBitmap};

/// `[entity, distance, point, normal]`
fn encode_hit(hit: RayHit) -> Vec<f64> {
    let mut out = vec![f64::from(hit.entity), f64::from(hit.distance)];
    out.extend(hit.point.to_array().map(f64::from));
    out.extend(hit.normal.to_array().map(f64::from));
    out
}

/// Three numbers, if three were given.
fn triple(values: Option<Vec<f32>>) -> Option<Vec3> {
    match values.as_deref() {
        Some(&[x, y, z]) => Some(Vec3::new(x, y, z)),
        _ => None,
    }
}

/// A checked `*.ui.json` file, which menus are made from.
#[wasm_bindgen]
pub struct UiDocument(Rc<Document>);

#[wasm_bindgen]
impl UiDocument {
    #[wasm_bindgen(constructor)]
    pub fn new(file: &[u8]) -> Result<UiDocument, JsError> {
        Ok(Self(Rc::new(Document::parse(file).map_err(error)?)))
    }

    /// The images to load, as URIs relative to the file.
    pub fn images(&self) -> Vec<String> {
        self.0.images().to_vec()
    }
}

/// A color or other four numbers.
fn rgba(values: &[f32]) -> Result<[f32; 4], JsError> {
    values
        .try_into()
        .map_err(|_| error("expected four numbers"))
}

/// `r, g, b, a`, then blur, x and y.
fn drop_shadow(values: &[f32]) -> Result<Shadow, JsError> {
    match values {
        &[r, g, b, a, blur, x, y] => Ok(Shadow {
            color: [r, g, b, a],
            blur,
            x,
            y,
        }),
        _ => Err(error("a shadow needs a color, a blur and an offset")),
    }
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

/// A checked scene file, not yet part of any engine.
#[wasm_bindgen]
pub struct SceneData(std::rc::Rc<SceneFile>);

#[wasm_bindgen]
impl SceneData {
    #[wasm_bindgen(constructor)]
    pub fn new(file: &[u8]) -> Result<SceneData, JsError> {
        console_error_panic_hook::set_once();
        let file = scene_file::parse(file).map_err(error)?;
        Ok(SceneData(std::rc::Rc::new(file)))
    }

    /// The textures, materials and models to prepare, as JSON.
    pub fn description(&self) -> Result<String, JsError> {
        self.0.description().map_err(error)
    }
}

/// Whether a model's reference to another file may be followed.
#[wasm_bindgen]
pub fn check_model_uri(uri: &str) -> Result<(), JsError> {
    model::check_uri(uri).map_err(error)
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
    /// What is to be drawn over the next frame.
    ui: Ui,
    /// `[animator, clip]` pairs not yet collected by [`Engine::take_finished`].
    finished: Vec<u32>,
    /// Face performances not yet collected by [`Engine::take_face_finished`].
    faces_finished: Vec<u32>,
    keyboard: Keyboard,
    gamepad: Gamepad,
    clock: FrameClock,
}

#[wasm_bindgen]
impl Engine {
    #[wasm_bindgen(constructor)]
    pub fn new(canvas: HtmlCanvasElement, antialias: bool) -> Result<Engine, JsError> {
        console_error_panic_hook::set_once();
        Ok(Engine {
            scene: Scene::new(),
            renderer: Renderer::new(canvas, antialias).map_err(error)?,
            ui: Ui::default(),
            finished: Vec::new(),
            faces_finished: Vec::new(),
            keyboard: Keyboard::default(),
            gamepad: Gamepad::default(),
            clock: FrameClock::default(),
        })
    }

    // ----- frame -----------------------------------------------------------

    /// Advances animation, physics, characters and inverse kinematics, in
    /// that order. Returns `[a, b, started]` collision triples.
    pub fn step(&mut self, dt: f32) -> Vec<u32> {
        self.scene.restore_hands();
        self.scene.restore_ik();
        self.scene.restore_faces();
        for (animator, clip) in self.scene.animate(dt) {
            self.finished.extend([animator, clip as u32]);
        }
        let events = self.scene.step_physics(dt);
        self.scene.update_particles(dt);
        if dt.is_finite() && dt > 0.0 {
            self.scene.time += f64::from(dt);
        }
        let faces = self.scene.animate_faces(dt);
        self.faces_finished.extend(faces);
        self.scene.solve_ik();
        self.scene.animate_hands(dt);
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
        self.renderer.draw_ui(&self.ui);
        self.ui.clear();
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

    /// `points` are `x, z` pairs. See `Geometry::prism`.
    pub fn create_prism(
        &mut self,
        points: &[f32],
        height: f32,
        closed: bool,
        caps: bool,
    ) -> Result<u32, JsError> {
        if !points.len().is_multiple_of(2) {
            return Err(error("prism points are x and z pairs"));
        }
        let points: Vec<Vec2> = points
            .as_chunks::<2>()
            .0
            .iter()
            .map(|&p| Vec2::from_array(p))
            .collect();
        let geometry = Geometry::prism(&points, height, closed, caps).map_err(error)?;
        Ok(self.add_mesh(geometry))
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

    /// A mesh from what a `MeshBuilder` has gathered.
    pub fn create_built_mesh(&mut self, builder: &helpers::MeshBuilder) -> Result<u32, JsError> {
        let geometry = builder.0.geometry().map_err(error)?;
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

    /// Adds one of a scene file's meshes to the engine.
    pub fn create_scene_mesh(&mut self, file: &SceneData, index: usize) -> Result<u32, JsError> {
        let geometry = file
            .0
            .mesh(index)
            .ok_or_else(|| error(format!("the scene has no mesh {index}")))?;
        Ok(self.add_mesh(geometry.clone()))
    }

    /// Registers a scene whose parts are in the engine, in the file's order.
    pub fn create_scene_asset(
        &mut self,
        file: &SceneData,
        meshes: Vec<u32>,
        materials: Vec<u32>,
        models: Vec<u32>,
    ) -> Result<u32, JsError> {
        self.scene
            .add_scene_asset(file.0.clone(), meshes, materials, models)
            .map_err(error)
    }

    pub fn destroy_scene_asset(&mut self, asset: u32) {
        self.scene.scenes.remove(asset);
    }

    /// Builds a scene's entities and reports what was made, as JSON. A
    /// `parent` of 0 is none.
    pub fn instantiate_scene(
        &mut self,
        asset: u32,
        parent: u32,
        settings: bool,
    ) -> Result<String, JsError> {
        let parent = (parent != 0).then_some(parent);
        let instance = self.scene.instantiate_scene(asset, parent, settings)?;
        serde_json::to_string(&instance).map_err(error)
    }

    /// Writes entities (all of them if `roots` is empty), the environment and
    /// the camera as a scene file. Returns JSON: the file's text, the textures
    /// to save beside it as `[handle, path]`, and warnings.
    pub fn export_scene(
        &self,
        roots: Vec<u32>,
        name: Option<String>,
        texture_folder: &str,
        camera: bool,
        post_processing: Option<String>,
    ) -> Result<String, JsError> {
        let post_processing = post_processing
            .map(|text| serde_json::from_str(&text))
            .transpose()
            .map_err(error)?;
        let name_of = |wrap| match wrap {
            Wrap::Repeat => "repeat",
            Wrap::Clamp => "clamp",
            Wrap::Mirror => "mirror",
        };
        let texture = |id| {
            self.renderer.texture(id).map(|(_, s)| TextureState {
                nearest: s.nearest,
                wrap: [name_of(s.wrap_s), name_of(s.wrap_t)],
                srgb: s.srgb,
            })
        };
        let saved = self
            .scene
            .export_scene(ExportOptions {
                name: name.as_deref(),
                roots: &roots,
                texture_folder,
                camera,
                post_processing,
                texture: &texture,
            })
            .map_err(error)?;
        Ok(serde_json::json!({
            "scene": saved.scene,
            "textures": saved.textures,
            "warnings": saved.warnings,
        })
        .to_string())
    }

    /// `[min x, y, z, max x, y, z]` of what an entity and its descendants draw,
    /// or nothing.
    pub fn entity_bounds(&mut self, id: u32) -> Result<Vec<f32>, JsError> {
        self.scene.update_world_transforms(1.0);
        let bounds = self.scene.bounds(id)?;
        Ok(bounds.map_or_else(Vec::new, |b| [b.min.to_array(), b.max.to_array()].concat()))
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

    // ----- model instances -------------------------------------------------

    /// Registers a model's parts, each list in the order the model has them.
    pub fn create_model_asset(
        &mut self,
        model: &ModelData,
        meshes: Vec<u32>,
        skins: Vec<u32>,
        clips: Vec<u32>,
    ) -> u32 {
        self.scene
            .add_model_asset(&model.0.description, meshes, skins, clips)
    }

    pub fn set_model_materials(&mut self, asset: u32, materials: Vec<u32>) -> Result<(), JsError> {
        if !self.scene.set_model_materials(asset, materials) {
            return Err(error("the model has been destroyed"));
        }
        Ok(())
    }

    /// The names of the morph targets on an entity and its descendants.
    pub fn morph_names(&self, id: u32) -> Result<Vec<String>, JsError> {
        Ok(self.scene.morph_names(id)?)
    }

    /// Sets the weight of every target called `name` on an entity and its
    /// descendants, and returns how many there were.
    pub fn set_morph(&mut self, id: u32, name: &str, weight: f32) -> Result<u32, JsError> {
        Ok(self.scene.set_morph(id, name, weight)? as u32)
    }

    /// The weight of the first target called `name`.
    pub fn morph(&self, id: u32, name: &str) -> Result<Option<f32>, JsError> {
        Ok(self.scene.morph(id, name)?)
    }

    // ----- face performances ---------------------------------------------

    /// Reads a face capture file.
    pub fn load_face_capture(&mut self, file: &[u8]) -> Result<u32, JsError> {
        let capture = FaceCapture::parse(file).map_err(error)?;
        Ok(self.scene.add_face_capture(capture))
    }

    /// What a capture holds, as JSON.
    pub fn face_capture_info(&self, id: u32) -> Result<String, JsError> {
        let capture = self.scene.face_capture(id)?;
        Ok(serde_json::json!({
            "duration": capture.duration(),
            "frames": capture.frames(),
            "shapes": capture.shapes(),
            "calibrated": capture.calibrated(),
            "source": capture.source(),
            "audio": capture.audio().map(|a| serde_json::json!({
                "file": a.file,
                "offset": a.offset,
            })),
        })
        .to_string())
    }

    pub fn destroy_face_capture(&mut self, id: u32) -> Result<(), JsError> {
        Ok(self.scene.remove_face_capture(id)?)
    }

    /// Starts a performance. A `turn` of 0 turns nothing.
    #[allow(clippy::too_many_arguments)]
    pub fn play_face(
        &mut self,
        entity: u32,
        capture: u32,
        looping: bool,
        speed: f32,
        fade: f32,
        mirror: bool,
        gain: f32,
        turn: u32,
        pivot: Option<Vec<f32>>,
    ) -> Result<u32, JsError> {
        let options = FaceOptions {
            looping,
            speed,
            fade,
            mirror,
            gain,
            turn: (turn != 0).then_some(turn),
            pivot: triple(pivot),
        };
        Ok(self.scene.play_face(entity, capture, options)?)
    }

    /// Wears one moment of a live face.
    #[allow(clippy::too_many_arguments)]
    pub fn pose_face(
        &mut self,
        entity: u32,
        shapes: Vec<String>,
        weights: Vec<f32>,
        neutral: Option<Vec<f32>>,
        head: Option<Vec<f32>>,
        neutral_head: Option<Vec<f32>>,
        mirror: bool,
        gain: f32,
        turn: u32,
        pivot: Option<Vec<f32>>,
    ) -> Result<u32, JsError> {
        let frame = Frame {
            t: 0.0,
            weights,
            head,
        };
        let face = FaceCapture::new(
            shapes,
            neutral,
            neutral_head.as_deref(),
            vec![frame],
            String::new(),
        )
        .map_err(error)?;
        let options = FaceOptions {
            mirror,
            gain,
            turn: (turn != 0).then_some(turn),
            pivot: triple(pivot),
            ..FaceOptions::default()
        };
        Ok(self.scene.pose_face(entity, face, options)?)
    }

    /// The performance an entity is giving, or 0.
    pub fn face_of(&self, entity: u32) -> u32 {
        self.scene.face_of(entity).unwrap_or(0)
    }

    /// `[time, duration, speed, looping, paused, mirror, gain]` of a
    /// performance, or nothing once it is over.
    pub fn face_state(&self, id: u32) -> Vec<f32> {
        let Ok(p) = self.scene.face(id) else {
            return Vec::new();
        };
        let flag = |on: bool| f32::from(u8::from(on));
        vec![
            p.time,
            p.duration(),
            p.speed,
            flag(p.looping),
            flag(p.paused),
            flag(p.settings.mirror),
            p.settings.gain,
        ]
    }

    pub fn set_face_time(&mut self, id: u32, seconds: f32) -> Result<(), JsError> {
        Ok(self.scene.seek_face(id, seconds)?)
    }

    pub fn set_face_speed(&mut self, id: u32, speed: f32) -> Result<(), JsError> {
        Ok(self.scene.set_face_speed(id, speed)?)
    }

    pub fn set_face_loop(&mut self, id: u32, looping: bool) -> Result<(), JsError> {
        self.scene.face_mut(id)?.looping = looping;
        Ok(())
    }

    pub fn set_face_paused(&mut self, id: u32, paused: bool) -> Result<(), JsError> {
        self.scene.face_mut(id)?.paused = paused;
        Ok(())
    }

    pub fn set_face_mirror(&mut self, id: u32, mirror: bool) -> Result<(), JsError> {
        self.scene.face_mut(id)?.settings.mirror = mirror;
        Ok(())
    }

    pub fn set_face_gain(&mut self, id: u32, gain: f32) -> Result<(), JsError> {
        Ok(self.scene.set_face_gain(id, gain)?)
    }

    /// A `turn` of 0 turns nothing.
    pub fn set_face_turn(
        &mut self,
        id: u32,
        turn: u32,
        pivot: Option<Vec<f32>>,
    ) -> Result<(), JsError> {
        let turn = (turn != 0).then_some(turn);
        Ok(self.scene.set_face_turn(id, turn, triple(pivot))?)
    }

    pub fn stop_face(&mut self, id: u32, fade: f32) -> Result<(), JsError> {
        Ok(self.scene.stop_face(id, fade)?)
    }

    // ----- interface -----------------------------------------------------

    /// Device pixels to a logical one, for what is drawn next.
    pub fn ui_set_scale(&mut self, scale: f32) {
        self.ui.set_scale(scale);
    }

    pub fn ui_add_font(&mut self, bytes: &[u8]) -> Result<u32, JsError> {
        self.ui.add_font(bytes).map_err(error)
    }

    pub fn ui_remove_font(&mut self, font: u32) -> Result<(), JsError> {
        self.ui.remove_font(font).map_err(error)
    }

    /// `color`, `end` and the colors in `border` and `shadow` are `r, g, b, a`.
    /// `border` is a width then a color; `shadow` a color, blur, x and y.
    #[allow(clippy::too_many_arguments)]
    pub fn ui_box(
        &mut self,
        x: f32,
        y: f32,
        width: f32,
        height: f32,
        color: &[f32],
        end: Option<Vec<f32>>,
        angle: f32,
        radius: f32,
        border: Option<Vec<f32>>,
        shadow: Option<Vec<f32>>,
    ) -> Result<(), JsError> {
        let style = BoxStyle {
            color: rgba(color)?,
            gradient: end.map(|c| rgba(&c)).transpose()?.map(|c| (c, angle)),
            radius,
            border: match border.as_deref() {
                None => None,
                Some([width, color @ ..]) => Some((*width, rgba(color)?)),
                Some(_) => return Err(error("a border needs a width and a color")),
            },
            shadow: shadow.map(|s| drop_shadow(&s)).transpose()?,
        };
        let rect = Rect {
            x,
            y,
            width,
            height,
        };
        self.ui.rect(rect, &style).map_err(error)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn ui_image(
        &mut self,
        texture: u32,
        x: f32,
        y: f32,
        width: f32,
        height: f32,
        source: &[f32],
        tint: &[f32],
        radius: f32,
        angle: f32,
    ) -> Result<(), JsError> {
        if !self.renderer.has_texture(texture) {
            return Err(error(format!("texture {texture} does not exist")));
        }
        let rect = Rect {
            x,
            y,
            width,
            height,
        };
        self.ui
            .image(texture, rect, rgba(source)?, rgba(tint)?, radius, angle)
            .map_err(error)
    }

    /// Draws text, or only measures it if `x` is not given. Returns its width
    /// and height. `align` is 0 left, 1 center or 2 right.
    #[allow(clippy::too_many_arguments)]
    pub fn ui_text(
        &mut self,
        text: &str,
        x: Option<f32>,
        y: f32,
        font: u32,
        size: f32,
        color: &[f32],
        align: u8,
        max_width: Option<f32>,
        line_height: f32,
        shadow: Option<Vec<f32>>,
    ) -> Result<Vec<f32>, JsError> {
        let style = TextStyle {
            font,
            size,
            color: rgba(color)?,
            align: match align {
                1 => Align::Center,
                2 => Align::Right,
                _ => Align::Left,
            },
            max_width,
            line_height,
            shadow: shadow.map(|s| drop_shadow(&s)).transpose()?,
        };
        let (width, height) = match x {
            Some(x) => self.ui.text(text, x, y, &style),
            None => self.ui.measure(text, &style),
        }
        .map_err(error)?;
        Ok(vec![width, height])
    }

    /// `textures` are the document's images in order; `fonts` are the regular,
    /// bold and black ones.
    pub fn ui_add_menu(
        &mut self,
        document: &UiDocument,
        textures: Vec<u32>,
        fonts: &[u32],
    ) -> Result<u32, JsError> {
        if let Some(missing) = textures.iter().find(|&&t| !self.renderer.has_texture(t)) {
            return Err(error(format!("texture {missing} does not exist")));
        }
        let fonts = fonts
            .try_into()
            .map_err(|_| error("expected three fonts"))?;
        self.ui
            .add_menu(document.0.clone(), textures, fonts)
            .map_err(error)
    }

    pub fn ui_show_menu(&mut self, menu: u32, show: bool) -> Result<(), JsError> {
        if show {
            self.ui.show_menu(menu).map_err(error)
        } else {
            self.ui.hide_menu(menu).map_err(error)
        }
    }

    pub fn ui_menu_shown(&self, menu: u32) -> bool {
        self.ui.menu_shown(menu)
    }

    pub fn ui_remove_menu(&mut self, menu: u32) -> Result<(), JsError> {
        self.ui.remove_menu(menu).map_err(error)
    }

    pub fn ui_set_menu_node(
        &mut self,
        menu: u32,
        node: &str,
        text: Option<String>,
        value: Option<f32>,
        visible: Option<bool>,
        style: Option<String>,
    ) -> Result<(), JsError> {
        let change = NodeChange {
            text,
            value,
            visible,
            style,
        };
        self.ui.set_menu_node(menu, node, change).map_err(error)
    }

    /// `[x, y, width, height]`, or nothing if the node was not drawn.
    pub fn ui_menu_rect(&mut self, menu: u32, node: &str) -> Result<Option<Vec<f32>>, JsError> {
        let rect = self.ui.menu_rect(menu, node).map_err(error)?;
        Ok(rect.map(|r| vec![r.x, r.y, r.width, r.height]))
    }

    pub fn ui_menu_focus(&self, menu: u32) -> Option<String> {
        self.ui.menu_focus(menu).map(String::from)
    }

    pub fn ui_focus_menu(&mut self, menu: u32, node: &str) -> Result<(), JsError> {
        self.ui.focus_menu(menu, node).map_err(error)
    }

    /// Draws the shown menus and gives them this frame's input. Returns four
    /// strings for each thing that happened: the menu, `"press"` or
    /// `"cancel"`, the action and the button's id.
    pub fn ui_update_menus(&mut self, width: f32, height: f32) -> Vec<String> {
        self.ui
            .update_menus(width, height, &self.keyboard, &self.gamepad)
            .into_iter()
            .flat_map(|e| {
                let kind = if e.cancel { "cancel" } else { "press" };
                [e.menu.to_string(), kind.into(), e.action, e.id]
            })
            .collect()
    }

    pub fn ui_over_button(&self) -> bool {
        self.ui.over_button()
    }

    // ----- hands ---------------------------------------------------------

    /// Sets up the hand whose bone is `root`. `side` is 0 for left, 1 for
    /// right, or anything else to go by the bone's name.
    pub fn create_hand(
        &mut self,
        root: u32,
        side: i32,
        thickness: Option<f32>,
    ) -> Result<u32, JsError> {
        let right = match side {
            0 => Some(false),
            1 => Some(true),
            _ => None,
        };
        Ok(self.scene.add_hand(root, right, thickness)?)
    }

    /// Reads a pose from a tracked hand's 21 points, as `[curl, curl, curl,
    /// spread]` for each digit. `neutral`, if not empty, is the open hand's.
    pub fn measure_hand(
        &self,
        points: &[f32],
        right: bool,
        neutral: &[f32],
    ) -> Result<Vec<f32>, JsError> {
        let (points, rest) = points.as_chunks::<3>();
        if !rest.is_empty() {
            return Err(error("a tracked hand's points need three numbers each"));
        }
        let points: Vec<Vec3> = points.iter().map(|&p| Vec3::from_array(p)).collect();
        let neutral: Option<HandPose> = match neutral.len() {
            0 => None,
            20 => Some(std::array::from_fn(|i| DigitPose {
                curl: [neutral[i * 4], neutral[i * 4 + 1], neutral[i * 4 + 2]],
                spread: neutral[i * 4 + 3],
            })),
            _ => return Err(error("a neutral hand needs four numbers a digit")),
        };
        let pose = hand::measure_hand(&points, right, neutral.as_ref())?;
        let digits = pose.iter();
        Ok(digits
            .flat_map(|d| [d.curl[0], d.curl[1], d.curl[2], d.spread])
            .collect())
    }

    /// The names of the digits a hand has.
    pub fn hand_digits(&self, id: u32) -> Result<Vec<String>, JsError> {
        Ok(self.scene.hand(id)?.digits().map(String::from).collect())
    }

    /// Moves digits, numbered from the thumb, to `[curl, curl, curl, spread]`
    /// each.
    pub fn pose_hand(
        &mut self,
        id: u32,
        digits: &[u32],
        values: &[f32],
        duration: f32,
    ) -> Result<(), JsError> {
        if values.len() != digits.len() * 4 {
            return Err(error("a hand pose needs four numbers a digit"));
        }
        let poses: Vec<(usize, DigitPose)> = digits
            .iter()
            .zip(values.as_chunks::<4>().0)
            .map(|(&which, &[a, b, c, spread])| {
                let pose = DigitPose {
                    curl: [a, b, c],
                    spread,
                };
                (which as usize, pose)
            })
            .collect();
        Ok(self.scene.pose_hand(id, &poses, duration)?)
    }

    pub fn relax_hand(&mut self, id: u32, duration: f32) -> Result<(), JsError> {
        Ok(self.scene.relax_hand(id, duration)?)
    }

    /// Closes a hand round a handle of `object`, first putting the object in it
    /// if `place` is set.
    #[allow(clippy::too_many_arguments)]
    pub fn grip_hand(
        &mut self,
        id: u32,
        object: u32,
        from: Vec<f32>,
        to: Vec<f32>,
        radius: f32,
        front: Option<Vec<f32>>,
        place: bool,
        duration: f32,
    ) -> Result<(), JsError> {
        let (Some(from), Some(to)) = (triple(Some(from)), triple(Some(to))) else {
            return Err(error("a handle's ends must have three numbers"));
        };
        let handle = Handle {
            from,
            to,
            radius,
            front: triple(front),
        };
        Ok(self.scene.grip_hand(id, object, handle, place, duration)?)
    }

    /// `[weight]`, then `[curl, curl, curl, spread]` for each of the five digits
    /// as they are now.
    pub fn hand_state(&self, id: u32) -> Result<Vec<f32>, JsError> {
        let hand = self.scene.hand(id)?;
        let mut out = vec![hand.weight()];
        for digit in hand.pose() {
            out.extend(digit.curl);
            out.push(digit.spread);
        }
        Ok(out)
    }

    pub fn destroy_hand(&mut self, id: u32) -> Result<(), JsError> {
        Ok(self.scene.remove_hand(id)?)
    }

    /// The performances that have reached their ends.
    pub fn take_face_finished(&mut self) -> Vec<u32> {
        std::mem::take(&mut self.faces_finished)
    }

    /// Fills `root` with a copy of the model. Returns the animator, or 0, then
    /// `[entity, mesh or 0, material or 0]` for each entity made, parents first.
    pub fn instantiate_model(
        &mut self,
        asset: u32,
        root: u32,
        cast_shadow: bool,
    ) -> Result<Vec<u32>, JsError> {
        let instance = self.scene.instantiate_model(asset, root, cast_shadow)?;
        let mut out = vec![instance.animator.unwrap_or(0)];
        for made in instance.spawned {
            out.extend([
                made.entity,
                made.mesh.unwrap_or(0),
                made.material.unwrap_or(0),
            ]);
        }
        Ok(out)
    }

    pub fn destroy_model_asset(&mut self, asset: u32) {
        self.scene.models.remove(asset);
    }

    // ----- inverse kinematics ----------------------------------------------

    pub fn create_limb_ik(&mut self, bone: u32) -> Result<u32, JsError> {
        Ok(self.scene.add_limb_ik(bone)?)
    }

    /// `forward` is the way the bone faces now, empty for the usual front. It
    /// is in the space of `reference` (0 for the world) if `has_reference`.
    pub fn create_aim_ik(
        &mut self,
        bone: u32,
        has_reference: bool,
        reference: u32,
        forward: &[f32],
    ) -> Result<u32, JsError> {
        let reference = has_reference.then(|| (reference != 0).then_some(reference));
        let forward = match *forward {
            [x, y, z] => Some(Vec3::new(x, y, z)),
            _ => None,
        };
        Ok(self.scene.add_aim_ik_facing(bone, reference, forward)?)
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

    /// `[width, height]` of a texture.
    pub fn texture_size(&self, texture: u32) -> Result<Vec<u32>, JsError> {
        Ok(match self.source(texture)? {
            TextureSource::Pixels { width, height, .. } => vec![*width, *height],
            TextureSource::Bitmap(bitmap) => vec![bitmap.width(), bitmap.height()],
        })
    }

    /// The image a texture was made from, if it was made from one.
    pub fn texture_bitmap(&self, texture: u32) -> Result<Option<ImageBitmap>, JsError> {
        Ok(match self.source(texture)? {
            TextureSource::Bitmap(bitmap) => Some(bitmap.clone()),
            TextureSource::Pixels { .. } => None,
        })
    }

    /// The pixels a texture was made from, if it was made from them.
    pub fn texture_pixels(&self, texture: u32) -> Result<Option<Vec<u8>>, JsError> {
        Ok(match self.source(texture)? {
            TextureSource::Pixels { data, .. } => Some(data.clone()),
            TextureSource::Bitmap(_) => None,
        })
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

    pub fn set_entity_name(&mut self, id: u32, name: String) -> Result<(), JsError> {
        self.scene.entity_mut(id)?.name = name;
        Ok(())
    }

    pub fn entity_name(&self, id: u32) -> Result<String, JsError> {
        Ok(self.scene.entity(id)?.name.clone())
    }

    /// 0 for none.
    pub fn parent(&self, id: u32) -> Result<u32, JsError> {
        Ok(self.scene.entity(id)?.parent().unwrap_or(0))
    }

    pub fn children(&self, id: u32) -> Result<Vec<u32>, JsError> {
        Ok(self.scene.entity(id)?.children().to_vec())
    }

    /// A descendant of `within` by name, or with 0 any entity. 0 if none.
    pub fn find_entity(&self, within: u32, name: &str) -> u32 {
        let within = (within != 0).then_some(within);
        self.scene.find(within, name).unwrap_or(0)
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

    pub fn visible(&self, id: u32) -> Result<bool, JsError> {
        Ok(self.scene.entity(id)?.visible)
    }

    pub fn cast_shadow(&self, id: u32) -> Result<bool, JsError> {
        Ok(self.scene.entity(id)?.cast_shadow)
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

    /// `[ndc x, ndc y, depth]` of a world point, or nothing if it is behind
    /// the camera.
    pub fn camera_project(&self, x: f32, y: f32, z: f32) -> Vec<f32> {
        self.scene
            .camera
            .project(Vec3::new(x, y, z), self.renderer.aspect())
            .map_or_else(Vec::new, |(ndc, depth)| vec![ndc.x, ndc.y, depth])
    }

    // ----- navigation ------------------------------------------------------

    /// `bounds` is `[min x, y, z, max x, y, z]`, and `seed` is empty or a
    /// point that all kept ground must be reachable from.
    #[allow(clippy::too_many_arguments)]
    pub fn create_navigation(
        &mut self,
        bounds: &[f32],
        cell_size: f32,
        radius: f32,
        height: f32,
        step_height: f32,
        max_slope: f32,
        seed: &[f32],
    ) -> Result<u32, JsError> {
        let &[a, b, c, d, e, f] = bounds else {
            return Err(error("navigation bounds need six numbers"));
        };
        // Colliders are placed by their entities' world transforms.
        let alpha = self.scene.physics.alpha();
        self.scene.update_world_transforms(alpha);
        let grid = NavGrid::build(
            &self.scene,
            NavOptions {
                min: Vec3::new(a, b, c),
                max: Vec3::new(d, e, f),
                cell_size,
                radius,
                height,
                step_height,
                max_slope,
                reachable_from: (seed.len() == 3).then(|| Vec3::new(seed[0], seed[1], seed[2])),
            },
        )
        .map_err(error)?;
        Ok(self.scene.navigations.insert(grid))
    }

    fn navigation(&mut self, id: u32) -> Result<&mut NavGrid, JsError> {
        self.scene
            .navigations
            .get_mut(id)
            .ok_or_else(|| error("the navigation grid has been destroyed"))
    }

    /// The corners of a way between two points as `x, y, z` triples, empty if
    /// there is none.
    #[allow(clippy::too_many_arguments)]
    pub fn navigation_path(
        &mut self,
        id: u32,
        from_x: f32,
        from_y: f32,
        from_z: f32,
        to_x: f32,
        to_y: f32,
        to_z: f32,
        reach: f32,
    ) -> Result<Vec<f32>, JsError> {
        let from = Vec3::new(from_x, from_y, from_z);
        let to = Vec3::new(to_x, to_y, to_z);
        let path = self.navigation(id)?.find_path(from, to, reach);
        Ok(path
            .unwrap_or_default()
            .iter()
            .flat_map(|p| p.to_array())
            .collect())
    }

    pub fn navigation_nearest(
        &mut self,
        id: u32,
        x: f32,
        y: f32,
        z: f32,
        reach: f32,
    ) -> Result<Vec<f32>, JsError> {
        let point = self.navigation(id)?.nearest(Vec3::new(x, y, z), reach);
        Ok(point.map_or_else(Vec::new, |p| p.to_array().to_vec()))
    }

    #[allow(clippy::too_many_arguments)]
    pub fn navigation_clear(
        &mut self,
        id: u32,
        from_x: f32,
        from_y: f32,
        from_z: f32,
        to_x: f32,
        to_y: f32,
        to_z: f32,
    ) -> Result<bool, JsError> {
        Ok(self.navigation(id)?.is_clear(
            Vec3::new(from_x, from_y, from_z),
            Vec3::new(to_x, to_y, to_z),
        ))
    }

    pub fn destroy_navigation(&mut self, id: u32) {
        self.scene.navigations.remove(id);
    }

    // ----- particles -------------------------------------------------------

    #[allow(clippy::too_many_arguments)]
    pub fn create_particles(
        &mut self,
        capacity: u32,
        gravity_x: f32,
        gravity_y: f32,
        gravity_z: f32,
        drag: f32,
        additive: bool,
        glow: f32,
    ) -> u32 {
        self.scene
            .particles
            .insert(ParticleSystem::new(ParticleSettings {
                capacity: capacity as usize,
                gravity: Vec3::new(gravity_x, gravity_y, gravity_z),
                drag,
                additive,
                glow,
            }))
    }

    fn particles(&mut self, id: u32) -> Result<&mut ParticleSystem, JsError> {
        self.scene
            .particles
            .get_mut(id)
            .ok_or_else(|| error("the particles have been destroyed"))
    }

    /// `burst` is position (3), velocity (3), spread, jitter, count, life (2),
    /// size (2), and the sRGB colors with opacity at birth and death (4 each).
    pub fn emit_particles(&mut self, id: u32, burst: &[f32]) -> Result<(), JsError> {
        let Ok(v) = <&[f32; 21]>::try_from(burst) else {
            return Err(error("a particle burst needs 21 numbers"));
        };
        let color = |i: usize| linear_from_srgb(v[i], v[i + 1], v[i + 2]).extend(v[i + 3]);
        self.particles(id)?.emit(Burst {
            position: Vec3::new(v[0], v[1], v[2]),
            velocity: Vec3::new(v[3], v[4], v[5]),
            spread: v[6],
            jitter: v[7],
            count: v[8].max(0.0) as u32,
            life: [v[9], v[10]],
            size: [v[11], v[12]],
            color: [color(13), color(17)],
        });
        Ok(())
    }

    pub fn particle_count(&mut self, id: u32) -> Result<u32, JsError> {
        Ok(self.particles(id)?.len() as u32)
    }

    pub fn clear_particles(&mut self, id: u32) -> Result<(), JsError> {
        self.particles(id)?.clear();
        Ok(())
    }

    pub fn destroy_particles(&mut self, id: u32) {
        self.scene.particles.remove(id);
    }

    // ----- environment -----------------------------------------------------

    pub fn set_background(&mut self, r: f32, g: f32, b: f32) {
        self.scene.environment.background = Vec3::new(r, g, b);
    }

    /// Changes whichever of the sun's properties are given. A zero direction is
    /// ignored.
    pub fn set_sun(
        &mut self,
        color: Option<Vec<f32>>,
        intensity: Option<f32>,
        direction: Option<Vec<f32>>,
        shadows: Option<bool>,
        shadow_extent: Option<f32>,
    ) {
        let sun = &mut self.scene.environment.sun;
        if let Some(color) = triple(color) {
            sun.color = linear_from_srgb(color.x, color.y, color.z);
        }
        sun.intensity = intensity.unwrap_or(sun.intensity);
        if let Some(direction) = triple(direction).and_then(Vec3::try_normalize) {
            sun.direction = direction;
        }
        sun.cast_shadows = shadows.unwrap_or(sun.cast_shadows);
        sun.shadow_extent = shadow_extent.unwrap_or(sun.shadow_extent);
    }

    pub fn set_ambient(
        &mut self,
        sky: Option<Vec<f32>>,
        ground: Option<Vec<f32>>,
        intensity: Option<f32>,
    ) {
        let ambient = &mut self.scene.environment.ambient;
        let linear = |c: Vec3| linear_from_srgb(c.x, c.y, c.z);
        ambient.sky = triple(sky).map_or(ambient.sky, linear);
        ambient.ground = triple(ground).map_or(ambient.ground, linear);
        ambient.intensity = intensity.unwrap_or(ambient.intensity);
    }

    /// Without a color the fog matches the sky's horizon, or the background.
    pub fn set_fog(&mut self, color: Option<Vec<f32>>, near: f32, far: f32) {
        self.scene.environment.fog = Some(Fog {
            color: triple(color),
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

    /// `direction` is `x, z`. A zero direction is ignored.
    pub fn set_wind(&mut self, direction: Option<Vec<f32>>, strength: Option<f32>) {
        let wind = &mut self.scene.environment.wind;
        if let Some(&[x, z]) = direction.as_deref() {
            let direction = Vec2::new(x, z);
            if direction.try_normalize().is_some() {
                wind.direction = direction;
            }
        }
        wind.strength = strength.map_or(wind.strength, |s| s.max(0.0));
    }

    /// `[direction x, direction z, strength]`
    pub fn wind(&self) -> Vec<f32> {
        let wind = self.scene.environment.wind;
        vec![wind.direction.x, wind.direction.y, wind.strength]
    }

    /// A sky with whatever is given, and the usual look for the rest.
    pub fn set_sky(
        &mut self,
        top: Option<Vec<f32>>,
        horizon: Option<Vec<f32>>,
        clouds: Option<f32>,
    ) {
        let usual = Sky::default();
        self.scene.environment.sky = Some(Sky {
            top: triple(top).unwrap_or(usual.top),
            horizon: triple(horizon).unwrap_or(usual.horizon),
            clouds: clouds.unwrap_or(usual.clouds).clamp(0.0, 1.0),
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

    /// Every hit along the ray, nearest first, eight numbers each.
    #[allow(clippy::too_many_arguments)]
    pub fn raycast_colliders_all(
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
        let hits = self.scene.raycast_colliders_all(ray, max_distance, ignore);
        hits.into_iter().flat_map(encode_hit).collect()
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
    fn source(&self, texture: u32) -> Result<&TextureSource, JsError> {
        self.renderer
            .texture(texture)
            .map(|(source, _)| source)
            .ok_or_else(|| error(format!("texture {texture} does not exist")))
    }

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
