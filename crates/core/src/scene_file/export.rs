//! Writing what is in a scene as a scene file: the reverse of loading one.
//!
//! Meshes are written as their vertices, since a mesh does not remember how it
//! was made. Textures are listed for the host to save beside the file, as only
//! it holds their pictures. The file is checked by reading it back before it is
//! returned.

use super::{parse, SceneFileError, FORMAT, MAX_DEPTH, VERSION};
use crate::camera::Projection;
use crate::color::linear_to_srgb;
use crate::geometry::Geometry;
use crate::material::{Material, Surface, TextureSlot};
use crate::scene::{Entity, Scene};
use glam::{Quat, Vec3};
use serde_json::{json, Map, Value};
use std::collections::{BTreeMap, BTreeSet, HashMap};

/// How a texture is sampled, which only the renderer knows.
#[derive(Clone, Copy, Debug)]
pub struct TextureState {
    pub nearest: bool,
    /// `"repeat"`, `"clamp"` or `"mirror"` for u and v.
    pub wrap: [&'static str; 2],
    pub srgb: bool,
}

pub struct ExportOptions<'a> {
    pub name: Option<&'a str>,
    /// The entities to save, each with its descendants. Empty saves all.
    pub roots: &'a [u32],
    /// Where the host will save the textures, relative to the scene file.
    pub texture_folder: &'a str,
    /// Whether to save the camera.
    pub camera: bool,
    /// The file's `postProcessing`, which the scene does not hold.
    pub post_processing: Option<Value>,
    pub texture: &'a dyn Fn(u32) -> Option<TextureState>,
}

#[derive(Debug)]
pub struct Export {
    /// The scene file's text.
    pub scene: String,
    /// Each texture to save, as its handle and its path beside the file.
    pub textures: Vec<(u32, String)>,
    /// What the file leaves out.
    pub warnings: Vec<String>,
}

type Result<T> = std::result::Result<T, SceneFileError>;

fn refused<T>(message: impl Into<String>) -> Result<T> {
    Err(SceneFileError(message.into()))
}

/// A whole number without a decimal point.
fn plain(value: f64) -> Value {
    if value.fract() == 0.0 && value.abs() < 1e15 {
        json!(value as i64)
    } else {
        json!(value)
    }
}

/// A number in the fewest digits that read back as exactly it. A texture repeat
/// of 1/276, say, needs them all.
fn number(value: f32) -> Value {
    // Not a number is left for the check of the finished file to refuse.
    plain(value.to_string().parse().unwrap_or(f64::NAN))
}

fn numbers(values: impl IntoIterator<Item = f32>) -> Value {
    Value::Array(values.into_iter().map(number).collect())
}

/// Numbers to five decimal places, for those that need no more: colors, whose
/// conversion leaves noise in the last digits, and the directions of normals.
fn rounded(values: impl IntoIterator<Item = f32>) -> Value {
    let round = |v: f32| plain((f64::from(v) * 1e5).round() / 1e5);
    Value::Array(values.into_iter().map(round).collect())
}

/// An sRGB color, as `"#rrggbb"` where that says it exactly.
fn color(srgb: Vec3) -> Value {
    let parts = srgb.clamp(Vec3::ZERO, Vec3::ONE).to_array();
    let bytes = parts.map(|c| (c * 255.0).round());
    if parts
        .iter()
        .zip(bytes)
        .all(|(c, b)| (c * 255.0 - b).abs() < 0.01)
    {
        let [r, g, b] = bytes.map(|b| b as u8);
        json!(format!("#{r:02x}{g:02x}{b:02x}"))
    } else {
        rounded(parts)
    }
}

/// A color stored as linear light.
fn light_color(linear: Vec3) -> Value {
    color(Vec3::from_array(
        linear.to_array().map(|c| linear_to_srgb(c.max(0.0))),
    ))
}

/// Names for one kind of asset, each used once.
#[derive(Default)]
struct Named {
    /// By the handle in the scene.
    names: HashMap<u32, String>,
    used: BTreeSet<String>,
    entries: BTreeMap<String, Value>,
}

impl Named {
    /// A new name that begins like `wanted`.
    fn claim(&mut self, wanted: &str, usual: &str) -> String {
        let mut base = String::new();
        for c in wanted.chars().flat_map(char::to_lowercase) {
            if c.is_ascii_alphanumeric() {
                base.push(c);
            } else if !base.is_empty() && !base.ends_with('-') {
                base.push('-');
            }
        }
        base.truncate(40);
        let base = base.trim_end_matches('-');
        let base = if base.is_empty() { usual } else { base };
        let mut name = base.to_string();
        let mut count = 1;
        while !self.used.insert(name.clone()) {
            count += 1;
            name = format!("{base}-{count}");
        }
        name
    }
}

struct Writer<'a, 'b> {
    scene: &'a Scene,
    options: &'a ExportOptions<'b>,
    meshes: Named,
    materials: Named,
    textures: Named,
    saved: Vec<(u32, String)>,
    bodies: usize,
}

fn mesh_data(mesh: &Geometry) -> Value {
    let mut out = Map::new();
    out.insert("type".into(), json!("data"));
    let positions = numbers(mesh.positions.iter().flat_map(|v| v.to_array()));
    out.insert("positions".into(), positions);
    let normals = rounded(mesh.normals.iter().flat_map(|v| v.to_array()));
    out.insert("normals".into(), normals);
    if mesh.uvs.iter().any(|uv| uv.length_squared() > 0.0) {
        let uvs = numbers(mesh.uvs.iter().flat_map(|v| v.to_array()));
        out.insert("uvs".into(), uvs);
    }
    if !mesh.colors.is_empty() {
        let colors = numbers(mesh.colors.iter().flat_map(|v| v.to_array()));
        out.insert("colors".into(), colors);
        out.insert("colorSpace".into(), json!("linear"));
    }
    out.insert("indices".into(), json!(mesh.indices));
    Value::Object(out)
}

impl Writer<'_, '_> {
    /// `wanted` names a texture that has not been saved yet.
    fn texture(&mut self, id: u32, wanted: &str, linear_use: bool) -> Option<String> {
        if let Some(name) = self.textures.names.get(&id) {
            return Some(name.clone());
        }
        let state = (self.options.texture)(id)?;
        let name = self.textures.claim(wanted, "texture");
        let folder = self.options.texture_folder.trim_end_matches('/');
        let path = if folder.is_empty() {
            format!("{name}.png")
        } else {
            format!("{folder}/{name}.png")
        };
        let mut entry = Map::new();
        entry.insert("src".into(), json!(path));
        if state.nearest {
            entry.insert("filter".into(), json!("nearest"));
        }
        let [u, v] = state.wrap;
        if u != v {
            entry.insert("wrap".into(), json!([u, v]));
        } else if u != "repeat" {
            entry.insert("wrap".into(), json!(u));
        }
        // A reader infers this from how materials use the texture.
        if state.srgb == linear_use {
            let space = if state.srgb { "srgb" } else { "linear" };
            entry.insert("colorSpace".into(), json!(space));
        }
        self.textures.entries.insert(name.clone(), entry.into());
        self.textures.names.insert(id, name.clone());
        self.saved.push((id, path));
        Some(name)
    }

    /// `called` is the material's name, which its textures take theirs from.
    fn material(&mut self, m: &Material, called: &str) -> Result<Value> {
        let usual = Material::default();
        let mut out = Map::new();
        let mut set = |name: &str, value: Value| {
            out.insert(name.into(), value);
        };
        if m.surface == Surface::Terrain {
            return refused("terrain materials cannot be saved in scene files yet");
        }
        let rgb = m.color.truncate();
        if rgb != Vec3::ONE {
            set("color", light_color(rgb));
        }
        if m.color.w != 1.0 {
            set("opacity", number(m.color.w));
        }
        if m.transparent != (m.color.w < 1.0) {
            set("transparent", json!(m.transparent));
        }
        let strongest = m.emissive.max_element();
        if strongest > 0.0 {
            // Brighter than white is told by the intensity.
            let intensity = strongest.max(1.0);
            set("emissive", light_color(m.emissive / intensity));
            if intensity != 1.0 {
                set("emissiveIntensity", number(intensity));
            }
        }
        for (name, value, usual) in [
            ("metallic", m.metallic, usual.metallic),
            ("roughness", m.roughness, usual.roughness),
            ("normalScale", m.normal_scale, usual.normal_scale),
            (
                "occlusionStrength",
                m.occlusion_strength,
                usual.occlusion_strength,
            ),
            ("alphaCutoff", m.alpha_cutoff, usual.alpha_cutoff),
            ("sway", m.sway, usual.sway),
            ("fadeDistance", m.fade_distance, usual.fade_distance),
        ] {
            if value != usual {
                set(name, number(value));
            }
        }
        if m.unlit {
            set("unlit", json!(true));
        }
        if m.double_sided {
            set("doubleSided", json!(true));
        }
        if m.uv_scale != usual.uv_scale {
            set("textureRepeat", numbers(m.uv_scale.to_array()));
        }
        if m.surface == Surface::Water {
            set(
                "water",
                json!({
                    "shallow": light_color(m.water.shallow),
                    "deep": light_color(m.water.deep),
                    "waveHeight": number(m.water.wave_height),
                    "foam": number(m.water.foam),
                }),
            );
        }
        for slot in TextureSlot::ALL {
            let (option, suffix, linear) = match slot {
                TextureSlot::BaseColor => ("texture", "", false),
                TextureSlot::MetallicRoughness => ("metallicRoughnessTexture", "-roughness", true),
                TextureSlot::Normal => ("normalTexture", "-normal", true),
                TextureSlot::Occlusion => ("occlusionTexture", "-occlusion", true),
                TextureSlot::Emissive => ("emissiveTexture", "-glow", false),
            };
            let Some(id) = m.texture(slot) else { continue };
            if let Some(name) = self.texture(id, &format!("{called}{suffix}"), linear) {
                out.insert(option.into(), json!(name));
            }
        }
        Ok(out.into())
    }

    /// `near` is the name of the closest named entity, for naming assets.
    fn entity(&mut self, id: u32, near: &str, depth: usize) -> Result<Value> {
        let scene = self.scene;
        let Ok(entity) = scene.entity(id) else {
            return refused(format!("entity {id} does not exist"));
        };
        let near = if entity.name.is_empty() {
            near
        } else {
            &entity.name
        };
        if depth > MAX_DEPTH {
            return refused(format!("\"{near}\" is nested too deeply"));
        }
        let mut out = self.placed(entity);
        if let Some((mesh_id, mesh)) = entity.mesh.and_then(|id| Some((id, scene.meshes.get(id)?)))
        {
            if entity.skin.is_some() || !mesh.joints.is_empty() || !mesh.morphs.is_empty() {
                return refused(format!(
                    "\"{near}\" draws a skinned or morphing mesh, which cannot be saved: \
                     leave it out of the roots and add it as a model"
                ));
            }
            let name = match self.meshes.names.get(&mesh_id) {
                Some(name) => name.clone(),
                None => {
                    let name = self.meshes.claim(near, "mesh");
                    self.meshes.entries.insert(name.clone(), mesh_data(mesh));
                    self.meshes.names.insert(mesh_id, name.clone());
                    name
                }
            };
            out.insert("mesh".into(), json!(name));
            if let Some((material_id, material)) = entity
                .material
                .and_then(|id| Some((id, scene.materials.get(id)?)))
            {
                let name = match self.materials.names.get(&material_id) {
                    Some(name) => name.clone(),
                    None => {
                        let name = self.materials.claim(near, "material");
                        let entry = self.material(material, &name)?;
                        self.materials.entries.insert(name.clone(), entry);
                        self.materials.names.insert(material_id, name.clone());
                        name
                    }
                };
                out.insert("material".into(), json!(name));
            }
        }
        if scene.physics.holds(id) {
            self.bodies += 1;
        }
        let mut children = Vec::new();
        for &child in entity.children() {
            children.push(self.entity(child, near, depth + 1)?);
        }
        if !children.is_empty() {
            out.insert("children".into(), children.into());
        }
        Ok(out.into())
    }

    /// Everything about an entity but its assets and children.
    fn placed(&self, entity: &Entity) -> Map<String, Value> {
        let mut out = Map::new();
        if !entity.name.is_empty() {
            out.insert("name".into(), json!(entity.name));
        }
        let t = entity.transform;
        if t.position != Vec3::ZERO {
            out.insert("position".into(), numbers(t.position.to_array()));
        }
        if t.rotation != Quat::IDENTITY {
            out.insert("rotation".into(), numbers(t.rotation.to_array()));
        }
        if t.scale != Vec3::ONE {
            let uniform = t.scale.x == t.scale.y && t.scale.y == t.scale.z;
            let scale = if uniform {
                number(t.scale.x)
            } else {
                numbers(t.scale.to_array())
            };
            out.insert("scale".into(), scale);
        }
        if !entity.visible {
            out.insert("visible".into(), json!(false));
        }
        if !entity.cast_shadow {
            out.insert("castShadow".into(), json!(false));
        }
        if let Some(light) = entity.light {
            out.insert(
                "light".into(),
                json!({
                    "color": light_color(light.color),
                    "intensity": number(light.intensity),
                    "range": number(light.range),
                }),
            );
        }
        out
    }

    fn environment(&self) -> Value {
        let e = &self.scene.environment;
        let mut out = json!({
            "background": color(e.background),
            "sun": {
                "direction": numbers(e.sun.direction.to_array()),
                "color": light_color(e.sun.color),
                "intensity": number(e.sun.intensity),
                "shadows": e.sun.cast_shadows,
                "shadowExtent": number(e.sun.shadow_extent),
            },
            "ambient": {
                "sky": light_color(e.ambient.sky),
                "ground": light_color(e.ambient.ground),
                "intensity": number(e.ambient.intensity),
            },
            "wind": { "strength": number(e.wind.strength) },
        });
        // A calm may have no direction at all, which a file cannot say.
        if e.wind.direction.try_normalize().is_some() {
            out["wind"]["direction"] = numbers(e.wind.direction.to_array());
        }
        if let Some(sky) = e.sky {
            out["sky"] = json!({
                "top": color(sky.top),
                "horizon": color(sky.horizon),
                "clouds": number(sky.clouds),
            });
        }
        if let Some(fog) = e.fog {
            out["fog"] = json!({ "near": number(fog.near), "far": number(fog.far) });
            if let Some(own) = fog.color {
                out["fog"]["color"] = color(own);
            }
        }
        out
    }

    fn camera(&self) -> Value {
        let camera = &self.scene.camera;
        let mut out = json!({
            "position": numbers(camera.position.to_array()),
            "rotation": numbers(camera.rotation.to_array()),
        });
        let (near, far) = match camera.projection {
            Projection::Perspective { fov_y, near, far } => {
                out["fov"] = number(fov_y.to_degrees());
                (near, far)
            }
            Projection::Orthographic { height, near, far } => {
                out["orthographic"] = json!({ "height": number(height) });
                (near, far)
            }
        };
        // A file's near distance is above 0; an orthographic view's need not be.
        if near > 0.0 {
            out["near"] = number(near);
        }
        out["far"] = number(far);
        out
    }
}

/// JSON with short values on one line and long lists of numbers kept together,
/// so that a file stays readable.
fn write(value: &Value, indent: usize, out: &mut String) {
    let short = |text: &str| text.len() + indent * 2 <= 100;
    let flat = match value {
        Value::Array(list) => list.iter().all(|v| !v.is_object() && !v.is_array()),
        Value::Object(_) => false,
        _ => true,
    };
    let inline = value.to_string();
    if flat || short(&inline) {
        out.push_str(&inline);
        return;
    }
    let (open, close, items): (char, char, Vec<(Option<&String>, &Value)>) = match value {
        Value::Object(map) => ('{', '}', map.iter().map(|(k, v)| (Some(k), v)).collect()),
        Value::Array(list) => ('[', ']', list.iter().map(|v| (None, v)).collect()),
        _ => unreachable!("other values are flat"),
    };
    out.push(open);
    for (i, (key, item)) in items.iter().enumerate() {
        out.push_str(if i == 0 { "\n" } else { ",\n" });
        out.extend(std::iter::repeat_n(' ', indent * 2 + 2));
        if let Some(key) = key {
            out.push_str(&Value::from(key.as_str()).to_string());
            out.push_str(": ");
        }
        write(item, indent + 1, out);
    }
    out.push('\n');
    out.extend(std::iter::repeat_n(' ', indent * 2));
    out.push(close);
}

impl Scene {
    /// Writes entities, with what they draw, the environment and the camera, as
    /// a scene file. Physics, particles, animation and the like are not saved.
    pub fn export_scene(&self, options: ExportOptions) -> Result<Export> {
        let folder = options.texture_folder;
        let plain = |c: char| c.is_ascii_alphanumeric() || "-_./".contains(c);
        if !folder.chars().all(plain) || folder.starts_with('/') {
            return refused("a texture folder must be a plain relative path");
        }
        let roots = if options.roots.is_empty() {
            let mut all: Vec<u32> = self
                .entities
                .iter()
                .filter(|(_, e)| e.parent().is_none())
                .map(|(id, _)| id)
                .collect();
            all.sort_by_key(|&id| self.entities.get(id).map(Entity::serial));
            all
        } else {
            // One inside another is saved there, once.
            let chosen: BTreeSet<u32> = options.roots.iter().copied().collect();
            let mut seen = BTreeSet::new();
            let mut roots = Vec::new();
            for &id in options.roots {
                let Ok(entity) = self.entity(id) else {
                    return refused(format!("entity {id} does not exist"));
                };
                let within = entity
                    .parent()
                    .is_some_and(|p| chosen.iter().any(|&other| self.is_within(p, other)));
                if !within && seen.insert(id) {
                    roots.push(id);
                }
            }
            roots
        };
        let mut writer = Writer {
            scene: self,
            options: &options,
            meshes: Named::default(),
            materials: Named::default(),
            textures: Named::default(),
            saved: Vec::new(),
            bodies: 0,
        };
        let entities = roots
            .iter()
            .map(|&id| writer.entity(id, "", 1))
            .collect::<Result<Vec<_>>>()?;

        let mut out = format!("{{\n  \"format\": \"{FORMAT}\",\n  \"version\": {VERSION}");
        let mut section = |name: &str, value: Value| {
            out.push_str(&format!(",\n  \"{name}\": "));
            write(&value, 1, &mut out);
        };
        if let Some(name) = options.name {
            section("name", json!(name));
        }
        section("environment", writer.environment());
        if let Some(post) = &options.post_processing {
            section("postProcessing", post.clone());
        }
        if options.camera {
            section("camera", writer.camera());
        }
        for (name, assets) in [
            ("textures", &writer.textures),
            ("materials", &writer.materials),
            ("meshes", &writer.meshes),
        ] {
            if !assets.entries.is_empty() {
                section(name, json!(assets.entries));
            }
        }
        section("entities", entities.into());
        out.push_str("\n}\n");
        // Never hand out a file that could not be loaded.
        parse(out.as_bytes())?;

        let mut warnings = Vec::new();
        if writer.bodies > 0 {
            warnings.push(format!(
                "physics is not saved: {} entities have bodies, colliders or characters",
                writer.bodies
            ));
        }
        if !self.particles.handles().is_empty() {
            warnings.push("particles are not saved".into());
        }
        Ok(Export {
            scene: out,
            textures: writer.saved,
            warnings,
        })
    }
}
