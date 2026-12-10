//! Scene files (`*.scene.json`): a level as data. A file names the textures,
//! materials, meshes and models it uses, then lists a tree of entities that
//! draw them, with lights, physics, the camera and the environment.
//!
//! [`parse`] checks a whole file and says exactly what is wrong with it. The
//! host fetches the textures and models and makes the materials, as only a
//! browser can decode its images, then [`Scene::instantiate_scene`] builds the
//! entities. References are relative to the scene file.
//!
//! Scene files are untrusted input: every failure must be an `Err`, never a
//! panic.
//!
//! [`Scene::export_scene`] goes the other way, writing what is in a scene as a
//! file.

use crate::animation::PlayOptions;
use crate::camera::Projection;
use crate::color::{linear_from_srgb, parse_hex, srgb_to_linear};
use crate::environment::{Environment, Fog, PointLight, Sky};
use crate::geometry::Geometry;
use crate::model::check_uri;
use crate::physics::{BodyKind, BodyOptions, Shape};
use crate::scene::{Scene, SceneError};
use glam::{EulerRot, Quat, Vec2, Vec3};
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::rc::Rc;

pub const FORMAT: &str = "bruin-scene";
pub const VERSION: u32 = 1;
/// Upper bounds, so that a corrupt or hostile file cannot exhaust memory.
const MAX_BYTES: usize = 64 * 1024 * 1024;
const MAX_ENTITIES: usize = 20_000;
const MAX_ASSETS: usize = 4_096;
/// Kept within what the JSON reader will nest.
const MAX_DEPTH: usize = 48;
const MAX_OUTLINE: usize = 4_096;

#[derive(Debug)]
pub struct SceneFileError(String);

impl fmt::Display for SceneFileError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "invalid scene file: {}", self.0)
    }
}

impl std::error::Error for SceneFileError {}

type Result<T> = std::result::Result<T, SceneFileError>;

/// An error about the part of the file at `path`.
fn at<T>(path: &str, message: impl fmt::Display) -> Result<T> {
    Err(SceneFileError(format!("{path}: {message}")))
}

mod export;
pub use export::{Export, ExportOptions, TextureState};

// ----- the file as written ----------------------------------------------------

#[derive(Deserialize)]
struct Header {
    format: Option<Value>,
    version: Option<Value>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Document {
    format: String,
    version: u32,
    #[serde(default, rename = "name")]
    _name: Option<String>,
    environment: Option<EnvironmentSpec>,
    post_processing: Option<PostSpec>,
    camera: Option<CameraSpec>,
    #[serde(default)]
    textures: BTreeMap<String, TextureSpec>,
    #[serde(default)]
    materials: BTreeMap<String, Map<String, Value>>,
    #[serde(default)]
    meshes: BTreeMap<String, MeshSpec>,
    #[serde(default)]
    models: BTreeMap<String, String>,
    #[serde(default)]
    entities: Vec<EntitySpec>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct EnvironmentSpec {
    background: Option<Value>,
    sky: Option<SkySpec>,
    sun: Option<SunSpec>,
    ambient: Option<AmbientSpec>,
    fog: Option<FogSpec>,
    wind: Option<WindSpec>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SkySpec {
    top: Option<Value>,
    horizon: Option<Value>,
    clouds: Option<f32>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct SunSpec {
    direction: Option<[f32; 3]>,
    color: Option<Value>,
    intensity: Option<f32>,
    shadows: Option<bool>,
    shadow_extent: Option<f32>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct AmbientSpec {
    sky: Option<Value>,
    ground: Option<Value>,
    intensity: Option<f32>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct FogSpec {
    color: Option<Value>,
    near: f32,
    far: f32,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct WindSpec {
    direction: Option<[f32; 2]>,
    strength: Option<f32>,
}

#[derive(Deserialize, Serialize, Clone)]
#[serde(deny_unknown_fields)]
struct PostSpec {
    #[serde(skip_serializing_if = "Option::is_none")]
    bloom: Option<BloomSpec>,
    #[serde(skip_serializing_if = "Option::is_none")]
    saturation: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    contrast: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    vignette: Option<f32>,
}

#[derive(Deserialize, Serialize, Clone)]
#[serde(deny_unknown_fields)]
struct BloomSpec {
    #[serde(skip_serializing_if = "Option::is_none")]
    strength: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    threshold: Option<f32>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CameraSpec {
    position: Option<[f32; 3]>,
    target: Option<[f32; 3]>,
    degrees: Option<[f32; 3]>,
    rotation: Option<[f32; 4]>,
    /// Vertical, in degrees.
    fov: Option<f32>,
    near: Option<f32>,
    far: Option<f32>,
    orthographic: Option<OrthographicSpec>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct OrthographicSpec {
    height: f32,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct TextureSpec {
    src: String,
    filter: Option<String>,
    wrap: Option<Value>,
    color_space: Option<String>,
}

#[derive(Deserialize, Clone)]
#[serde(
    tag = "type",
    deny_unknown_fields,
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
enum MeshSpec {
    Box {
        width: Option<f32>,
        height: Option<f32>,
        depth: Option<f32>,
    },
    Plane {
        width: Option<f32>,
        depth: Option<f32>,
    },
    Sphere {
        radius: Option<f32>,
        segments: Option<u32>,
        rings: Option<u32>,
    },
    Cylinder {
        radius_top: Option<f32>,
        radius_bottom: Option<f32>,
        height: Option<f32>,
        segments: Option<u32>,
    },
    Torus {
        radius: Option<f32>,
        tube: Option<f32>,
        segments: Option<u32>,
        tube_segments: Option<u32>,
    },
    Prism {
        points: Vec<[f32; 2]>,
        height: Option<f32>,
        closed: Option<bool>,
        caps: Option<bool>,
    },
    /// Vertices and triangles as they are, as `createMesh` takes them.
    Data {
        positions: Vec<f32>,
        #[serde(default)]
        normals: Vec<f32>,
        #[serde(default)]
        uvs: Vec<f32>,
        /// Red, green, blue and alpha for each vertex.
        #[serde(default)]
        colors: Vec<f32>,
        color_space: Option<String>,
        #[serde(default)]
        indices: Vec<u32>,
    },
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct EntitySpec {
    #[serde(default)]
    name: String,
    position: Option<[f32; 3]>,
    degrees: Option<[f32; 3]>,
    rotation: Option<[f32; 4]>,
    scale: Option<Value>,
    visible: Option<bool>,
    cast_shadow: Option<bool>,
    mesh: Option<String>,
    material: Option<String>,
    model: Option<String>,
    animation: Option<AnimationSpec>,
    #[serde(default)]
    morphs: BTreeMap<String, f32>,
    light: Option<LightSpec>,
    body: Option<BodySpec>,
    collider: Option<String>,
    #[serde(default)]
    children: Vec<EntitySpec>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct AnimationSpec {
    clip: String,
    speed: Option<f32>,
    #[serde(rename = "loop")]
    looping: Option<bool>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct LightSpec {
    color: Option<Value>,
    intensity: Option<f32>,
    range: Option<f32>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct BodySpec {
    #[serde(rename = "type")]
    kind: Option<String>,
    shape: ShapeSpec,
    mass: Option<f32>,
    restitution: Option<f32>,
    friction: Option<f32>,
    gravity_scale: Option<f32>,
    sensor: Option<bool>,
    lock_rotation: Option<bool>,
    ccd: Option<bool>,
    linear_damping: Option<f32>,
    angular_damping: Option<f32>,
}

#[derive(Deserialize)]
#[serde(tag = "type", deny_unknown_fields, rename_all = "camelCase")]
enum ShapeSpec {
    Sphere { radius: f32 },
    Box { size: [f32; 3] },
    Capsule { radius: f32, height: f32 },
    Cylinder { radius: f32, height: f32 },
    ConvexHull { mesh: String },
    Mesh { mesh: String },
}

// ----- the file as checked ----------------------------------------------------

/// A body whose mesh shape, if it has one, is still an index into the meshes.
struct NodeBody {
    options: BodyOptions,
}

struct Node {
    /// Where it is in the file, for messages.
    path: String,
    /// Index of the parent, which always comes earlier.
    parent: Option<usize>,
    name: String,
    position: Vec3,
    rotation: Quat,
    scale: Vec3,
    visible: bool,
    cast_shadow: bool,
    mesh: Option<usize>,
    material: Option<usize>,
    model: Option<usize>,
    animation: Option<(String, f32, bool)>,
    morphs: Vec<(String, f32)>,
    light: Option<PointLight>,
    body: Option<NodeBody>,
    collider: Option<usize>,
}

struct CameraSettings {
    position: Option<Vec3>,
    target: Option<Vec3>,
    rotation: Option<Quat>,
    projection: Option<Projection>,
}

#[derive(Serialize, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct TextureDescription {
    /// A relative or `data:` URI.
    pub src: String,
    /// `"linear"` or `"nearest"`.
    pub filter: &'static str,
    pub wrap: [&'static str; 2],
    /// `"srgb"` or `"linear"`.
    pub color_space: &'static str,
}

/// What the host has to prepare before the scene can be built.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Description<'a> {
    textures: &'a [TextureDescription],
    /// Material options as the SDK takes them, with each texture given as an
    /// index into `textures`.
    materials: &'a [Map<String, Value>],
    /// Relative or `data:` URIs.
    models: &'a [String],
    mesh_count: usize,
    post_processing: Value,
    has_environment: bool,
    has_camera: bool,
}

/// A checked scene file.
pub struct SceneFile {
    environment: Option<Environment>,
    post: Option<PostSpec>,
    camera: Option<CameraSettings>,
    textures: Vec<TextureDescription>,
    materials: Vec<Map<String, Value>>,
    meshes: Vec<Geometry>,
    models: Vec<String>,
    /// Parents before their children, in the file's order.
    nodes: Vec<Node>,
}

// ----- checking ---------------------------------------------------------------

fn finite<const N: usize>(values: [f32; N], path: &str) -> Result<[f32; N]> {
    if values.iter().all(|v| v.is_finite()) {
        Ok(values)
    } else {
        at(path, "must be finite numbers")
    }
}

/// A number of at least 0.
fn amount(value: Option<f32>, usual: f32, path: &str) -> Result<f32> {
    let value = value.unwrap_or(usual);
    if value.is_finite() && value >= 0.0 {
        Ok(value)
    } else {
        at(path, "must be 0 or more")
    }
}

/// A number above 0.
fn positive(value: Option<f32>, usual: f32, path: &str) -> Result<f32> {
    let value = value.unwrap_or(usual);
    if value.is_finite() && value > 0.0 {
        Ok(value)
    } else {
        at(path, "must be above 0")
    }
}

/// sRGB components of `"#rrggbb"`, `"#rgb"` or `[r, g, b]` from 0 to 1.
fn color(value: &Value, path: &str) -> Result<Vec3> {
    let parts = match value {
        Value::String(text) => parse_hex(text).map(|c| c.map(|v| v as f32)),
        Value::Array(list) if list.len() == 3 => {
            let channel = |v: &Value| v.as_f64().filter(|v| (0.0..=1.0).contains(v));
            let parts: Vec<f64> = list.iter().filter_map(channel).collect();
            <[f64; 3]>::try_from(parts)
                .ok()
                .map(|c| c.map(|v| v as f32))
        }
        _ => None,
    };
    match parts {
        Some(parts) => Ok(Vec3::from_array(parts)),
        None => at(
            path,
            "must be a color such as \"#8fbf5a\" or [r, g, b] from 0 to 1",
        ),
    }
}

fn optional_color(value: &Option<Value>, usual: Vec3, path: &str) -> Result<Vec3> {
    value.as_ref().map_or(Ok(usual), |v| color(v, path))
}

/// A turn given as degrees (yaw, then pitch, then roll, as `setEuler` applies
/// them) or as a quaternion.
fn orientation(
    degrees: Option<[f32; 3]>,
    rotation: Option<[f32; 4]>,
    path: &str,
) -> Result<Option<Quat>> {
    match (degrees, rotation) {
        (Some(_), Some(_)) => at(path, "give degrees or rotation, not both"),
        (Some(d), None) => {
            let [x, y, z] = finite(d, &format!("{path}.degrees"))?.map(f32::to_radians);
            Ok(Some(Quat::from_euler(EulerRot::YXZ, y, x, z)))
        }
        (None, Some(q)) => {
            let q = Quat::from_array(finite(q, &format!("{path}.rotation"))?);
            if q.length_squared() < 1e-12 {
                return at(&format!("{path}.rotation"), "is not a rotation");
            }
            Ok(Some(q.normalize()))
        }
        (None, None) => Ok(None),
    }
}

fn environment(spec: EnvironmentSpec) -> Result<Environment> {
    let mut out = Environment::default();
    let linear = |c: Vec3| linear_from_srgb(c.x, c.y, c.z);
    if let Some(value) = &spec.background {
        out.background = color(value, "environment.background")?;
    }
    if let Some(sky) = spec.sky {
        let usual = Sky::default();
        out.sky = Some(Sky {
            top: optional_color(&sky.top, usual.top, "environment.sky.top")?,
            horizon: optional_color(&sky.horizon, usual.horizon, "environment.sky.horizon")?,
            clouds: amount(sky.clouds, usual.clouds, "environment.sky.clouds")?.min(1.0),
        });
    }
    if let Some(sun) = spec.sun {
        if let Some(direction) = sun.direction {
            let direction = Vec3::from_array(finite(direction, "environment.sun.direction")?);
            match direction.try_normalize() {
                Some(direction) => out.sun.direction = direction,
                None => return at("environment.sun.direction", "must not be zero"),
            }
        }
        if let Some(value) = &sun.color {
            out.sun.color = linear(color(value, "environment.sun.color")?);
        }
        out.sun.intensity = amount(
            sun.intensity,
            out.sun.intensity,
            "environment.sun.intensity",
        )?;
        out.sun.cast_shadows = sun.shadows.unwrap_or(out.sun.cast_shadows);
        out.sun.shadow_extent = positive(
            sun.shadow_extent,
            out.sun.shadow_extent,
            "environment.sun.shadowExtent",
        )?;
    }
    if let Some(ambient) = spec.ambient {
        if let Some(value) = &ambient.sky {
            out.ambient.sky = linear(color(value, "environment.ambient.sky")?);
        }
        if let Some(value) = &ambient.ground {
            out.ambient.ground = linear(color(value, "environment.ambient.ground")?);
        }
        let path = "environment.ambient.intensity";
        out.ambient.intensity = amount(ambient.intensity, out.ambient.intensity, path)?;
    }
    if let Some(fog) = spec.fog {
        let near = amount(Some(fog.near), 0.0, "environment.fog.near")?;
        let far = positive(Some(fog.far), 0.0, "environment.fog.far")?;
        if far <= near {
            return at("environment.fog.far", "must be beyond near");
        }
        let color = fog
            .color
            .map(|v| color(&v, "environment.fog.color"))
            .transpose()?;
        out.fog = Some(Fog { color, near, far });
    }
    if let Some(wind) = spec.wind {
        if let Some(direction) = wind.direction {
            let direction = Vec2::from_array(finite(direction, "environment.wind.direction")?);
            if direction.try_normalize().is_none() {
                return at("environment.wind.direction", "must not be zero");
            }
            out.wind.direction = direction;
        }
        out.wind.strength = amount(
            wind.strength,
            out.wind.strength,
            "environment.wind.strength",
        )?;
    }
    Ok(out)
}

fn check_post(post: &PostSpec) -> Result<()> {
    let bloom = post.bloom.as_ref();
    for (value, name) in [
        (bloom.and_then(|b| b.strength), "bloom.strength"),
        (bloom.and_then(|b| b.threshold), "bloom.threshold"),
        (post.saturation, "saturation"),
        (post.contrast, "contrast"),
        (post.vignette, "vignette"),
    ] {
        amount(value, 0.0, &format!("postProcessing.{name}"))?;
    }
    Ok(())
}

fn camera(spec: CameraSpec) -> Result<CameraSettings> {
    let vector = |value: Option<[f32; 3]>, path: &str| {
        value
            .map(|v| finite(v, path).map(Vec3::from_array))
            .transpose()
    };
    let position = vector(spec.position, "camera.position")?;
    let target = vector(spec.target, "camera.target")?;
    let rotation = orientation(spec.degrees, spec.rotation, "camera")?;
    if target.is_some() && rotation.is_some() {
        return at("camera", "give a target or a rotation, not both");
    }
    let lens = spec.fov.is_some() || spec.near.is_some() || spec.far.is_some();
    let near = positive(spec.near, 0.1, "camera.near")?;
    let far = positive(spec.far, 1000.0, "camera.far")?;
    if far <= near {
        return at("camera.far", "must be beyond near");
    }
    let projection = match spec.orthographic {
        Some(_) if spec.fov.is_some() => return at("camera", "give fov or orthographic, not both"),
        Some(o) => Some(Projection::Orthographic {
            height: positive(Some(o.height), 1.0, "camera.orthographic.height")?,
            near,
            far,
        }),
        None if lens => {
            let fov = positive(spec.fov, 60.0, "camera.fov")?;
            if fov >= 180.0 {
                return at("camera.fov", "must be below 180 degrees");
            }
            Some(Projection::Perspective {
                fov_y: fov.to_radians(),
                near,
                far,
            })
        }
        None => None,
    };
    Ok(CameraSettings {
        position,
        target,
        rotation,
        projection,
    })
}

fn mesh(spec: &MeshSpec, path: &str) -> Result<Geometry> {
    let size =
        |v: Option<f32>, usual: f32, name: &str| positive(v, usual, &format!("{path}.{name}"));
    let count = |v: Option<u32>, usual: u32, least: u32, name: &str| {
        let v = v.unwrap_or(usual);
        if (least..=512).contains(&v) {
            Ok(v)
        } else {
            at(
                &format!("{path}.{name}"),
                format_args!("must be from {least} to 512"),
            )
        }
    };
    Ok(match spec {
        MeshSpec::Box {
            width,
            height,
            depth,
        } => Geometry::cuboid(
            size(*width, 1.0, "width")?,
            size(*height, 1.0, "height")?,
            size(*depth, 1.0, "depth")?,
        ),
        MeshSpec::Plane { width, depth } => {
            Geometry::plane(size(*width, 10.0, "width")?, size(*depth, 10.0, "depth")?)
        }
        MeshSpec::Sphere {
            radius,
            segments,
            rings,
        } => Geometry::sphere(
            size(*radius, 0.5, "radius")?,
            count(*segments, 32, 3, "segments")?,
            count(*rings, 16, 2, "rings")?,
        ),
        MeshSpec::Cylinder {
            radius_top,
            radius_bottom,
            height,
            segments,
        } => {
            let top = amount(*radius_top, 0.5, &format!("{path}.radiusTop"))?;
            let bottom = amount(*radius_bottom, 0.5, &format!("{path}.radiusBottom"))?;
            if top == 0.0 && bottom == 0.0 {
                return at(path, "a cylinder needs a radius at one end");
            }
            Geometry::cylinder(
                top,
                bottom,
                size(*height, 1.0, "height")?,
                count(*segments, 32, 3, "segments")?,
            )
        }
        MeshSpec::Torus {
            radius,
            tube,
            segments,
            tube_segments,
        } => Geometry::torus(
            size(*radius, 0.5, "radius")?,
            size(*tube, 0.15, "tube")?,
            count(*segments, 48, 3, "segments")?,
            count(*tube_segments, 16, 3, "tubeSegments")?,
        ),
        MeshSpec::Prism {
            points,
            height,
            closed,
            caps,
        } => {
            if points.len() > MAX_OUTLINE {
                return at(&format!("{path}.points"), "has too many points");
            }
            let points: Vec<Vec2> = points.iter().copied().map(Vec2::from_array).collect();
            let height = size(*height, 1.0, "height")?;
            let (closed, caps) = (closed.unwrap_or(true), caps.unwrap_or(true));
            match Geometry::prism(&points, height, closed, caps) {
                Ok(geometry) => geometry,
                Err(error) => return at(path, error),
            }
        }
        MeshSpec::Data {
            positions,
            normals,
            uvs,
            colors,
            color_space,
            indices,
        } => {
            let linear = match color_space.as_deref() {
                None | Some("srgb") => false,
                Some("linear") => true,
                Some(_) => {
                    return at(
                        &format!("{path}.colorSpace"),
                        "must be \"srgb\" or \"linear\"",
                    )
                }
            };
            let converted = (!linear && !colors.is_empty()).then(|| {
                let channel = |(i, &c): (usize, &f32)| {
                    // Alpha is never gamma encoded.
                    if i % 4 == 3 {
                        c
                    } else {
                        srgb_to_linear(c)
                    }
                };
                colors.iter().enumerate().map(channel).collect::<Vec<_>>()
            });
            let colors = converted.as_deref().unwrap_or(colors);
            match Geometry::from_buffers(positions, normals, uvs, colors, indices) {
                Ok(geometry) => geometry,
                Err(error) => return at(path, error),
            }
        }
    })
}

/// How a material option is checked.
enum Kind {
    Color,
    Amount,
    Flag,
    Repeat,
    Water,
    /// A texture of data rather than of a picture.
    Texture {
        linear: bool,
    },
}

const MATERIAL: [(&str, Kind); 21] = [
    ("color", Kind::Color),
    ("opacity", Kind::Amount),
    ("emissive", Kind::Color),
    ("emissiveIntensity", Kind::Amount),
    ("metallic", Kind::Amount),
    ("roughness", Kind::Amount),
    ("unlit", Kind::Flag),
    ("doubleSided", Kind::Flag),
    ("transparent", Kind::Flag),
    ("texture", Kind::Texture { linear: false }),
    ("textureRepeat", Kind::Repeat),
    ("metallicRoughnessTexture", Kind::Texture { linear: true }),
    ("normalTexture", Kind::Texture { linear: true }),
    ("normalScale", Kind::Amount),
    ("occlusionTexture", Kind::Texture { linear: true }),
    ("occlusionStrength", Kind::Amount),
    ("emissiveTexture", Kind::Texture { linear: false }),
    ("alphaCutoff", Kind::Amount),
    ("fadeDistance", Kind::Amount),
    ("sway", Kind::Amount),
    ("water", Kind::Water),
];

/// Checks the settings of a water material.
fn water(value: &Value, path: &str) -> Result<()> {
    let Some(settings) = value.as_object() else {
        return at(path, "must be an object");
    };
    for (name, value) in settings {
        let path = format!("{path}.{name}");
        match name.as_str() {
            "shallow" | "deep" => {
                color(value, &path)?;
            }
            "waveHeight" | "foam" => {
                let number = value.as_f64().map(|v| v as f32).unwrap_or(f32::NAN);
                amount(Some(number), 0.0, &path)?;
            }
            _ => {
                return at(
                    &path,
                    "is not a water option. Options are: shallow, deep, waveHeight, foam",
                )
            }
        }
    }
    Ok(())
}

/// Names in order, and where each is.
fn indexed<T>(map: &BTreeMap<String, T>, path: &str) -> Result<BTreeMap<String, usize>> {
    if map.len() > MAX_ASSETS {
        return at(path, "has too many entries");
    }
    Ok(map.keys().cloned().zip(0..).collect())
}

/// What to say about a name that nothing has.
fn unknown<'a>(what: &str, name: &str, known: impl Iterator<Item = &'a str>) -> String {
    let known: Vec<_> = known.map(|k| format!("\"{k}\"")).collect();
    let known = if known.is_empty() {
        "none".into()
    } else {
        known.join(", ")
    };
    format!("there is no {what} \"{name}\". There are: {known}")
}

fn find(map: &BTreeMap<String, usize>, name: &str, what: &str, path: &str) -> Result<usize> {
    match map.get(name) {
        Some(&index) => Ok(index),
        None => at(path, unknown(what, name, map.keys().map(String::as_str))),
    }
}

fn reference(uri: &str, path: &str) -> Result<()> {
    if uri.is_empty() {
        return at(path, "is empty");
    }
    check_uri(uri).or_else(|e| at(path, e))
}

/// Checks a material's options, replacing texture names by indices and noting
/// whether each texture holds a picture or data.
fn material(
    mut options: Map<String, Value>,
    textures: &BTreeMap<String, usize>,
    used_as: &mut [Option<bool>],
    path: &str,
) -> Result<Map<String, Value>> {
    for (name, value) in &mut options {
        let path = format!("{path}.{name}");
        let Some((_, kind)) = MATERIAL.iter().find(|(known, _)| known == name) else {
            let known: Vec<_> = MATERIAL.iter().map(|(name, _)| *name).collect();
            return at(
                &path,
                format_args!(
                    "is not a material option. Options are: {}",
                    known.join(", ")
                ),
            );
        };
        match kind {
            Kind::Color => {
                color(value, &path)?;
            }
            Kind::Amount => {
                let number = value.as_f64().map(|v| v as f32).unwrap_or(f32::NAN);
                amount(Some(number), 0.0, &path)?;
            }
            Kind::Flag => {
                if !value.is_boolean() {
                    return at(&path, "must be true or false");
                }
            }
            Kind::Water => water(value, &path)?,
            Kind::Repeat => {
                let pair = value.as_array().filter(|a| a.len() == 2);
                if !pair.is_some_and(|a| a.iter().all(Value::is_number)) {
                    return at(&path, "must be [u, v]");
                }
            }
            Kind::Texture { linear } => {
                let Some(texture) = value.as_str() else {
                    return at(&path, "must name a texture");
                };
                let index = find(textures, texture, "texture", &path)?;
                if used_as[index]
                    .replace(*linear)
                    .is_some_and(|was| was != *linear)
                {
                    return at(
                        &path,
                        format_args!(
                            "\"{texture}\" is used both as a picture and as data: list it twice"
                        ),
                    );
                }
                *value = json!(index);
            }
        }
    }
    Ok(options)
}

fn texture(spec: TextureSpec, used_as: Option<bool>, path: &str) -> Result<TextureDescription> {
    reference(&spec.src, &format!("{path}.src"))?;
    let filter = match spec.filter.as_deref() {
        None | Some("linear") => "linear",
        Some("nearest") => "nearest",
        Some(_) => {
            return at(
                &format!("{path}.filter"),
                "must be \"linear\" or \"nearest\"",
            )
        }
    };
    let mode = |value: &Value| match value.as_str() {
        Some("repeat") => Some("repeat"),
        Some("clamp") => Some("clamp"),
        Some("mirror") => Some("mirror"),
        _ => None,
    };
    let wrap = match &spec.wrap {
        None => Some(["repeat"; 2]),
        Some(Value::Array(pair)) if pair.len() == 2 => {
            mode(&pair[0]).zip(mode(&pair[1])).map(|(u, v)| [u, v])
        }
        Some(value) => mode(value).map(|m| [m; 2]),
    };
    let Some(wrap) = wrap else {
        return at(
            &format!("{path}.wrap"),
            "must be \"repeat\", \"clamp\" or \"mirror\", or two of them",
        );
    };
    let declared = match spec.color_space.as_deref() {
        None => None,
        Some("srgb") => Some(false),
        Some("linear") => Some(true),
        Some(_) => {
            return at(
                &format!("{path}.colorSpace"),
                "must be \"srgb\" or \"linear\"",
            )
        }
    };
    if used_as == Some(true) && declared == Some(false) {
        return at(
            &format!("{path}.colorSpace"),
            "must be \"linear\", since a material uses it as data",
        );
    }
    let linear = declared.or(used_as).unwrap_or(false);
    Ok(TextureDescription {
        src: spec.src,
        filter,
        wrap,
        color_space: if linear { "linear" } else { "srgb" },
    })
}

/// The names assets go by, for resolving the entities' references.
struct Names {
    meshes: BTreeMap<String, usize>,
    materials: BTreeMap<String, usize>,
    models: BTreeMap<String, usize>,
}

fn body(spec: BodySpec, names: &Names, path: &str) -> Result<NodeBody> {
    let kind = match spec.kind.as_deref() {
        None | Some("dynamic") => BodyKind::Dynamic,
        Some("static") => BodyKind::Static,
        Some("kinematic") => BodyKind::Kinematic,
        Some(_) => {
            return at(
                &format!("{path}.type"),
                "must be \"static\", \"dynamic\" or \"kinematic\"",
            )
        }
    };
    let shape_path = format!("{path}.shape");
    let size = |v: f32, name: &str| positive(Some(v), 1.0, &format!("{shape_path}.{name}"));
    // A mesh shape holds the mesh's index until the scene is built.
    let index = |name: &str| {
        find(&names.meshes, name, "mesh", &format!("{shape_path}.mesh")).map(|i| i as u32)
    };
    let shape = match spec.shape {
        ShapeSpec::Sphere { radius } => Shape::Sphere {
            radius: size(radius, "radius")?,
        },
        ShapeSpec::Box { size: s } => Shape::Box {
            half_extents: Vec3::new(
                size(s[0], "size")?,
                size(s[1], "size")?,
                size(s[2], "size")?,
            ) * 0.5,
        },
        ShapeSpec::Capsule { radius, height } => Shape::Capsule {
            radius: size(radius, "radius")?,
            height: size(height, "height")?,
        },
        ShapeSpec::Cylinder { radius, height } => Shape::Cylinder {
            radius: size(radius, "radius")?,
            height: size(height, "height")?,
        },
        ShapeSpec::ConvexHull { mesh } => Shape::Hull {
            mesh: index(&mesh)?,
        },
        ShapeSpec::Mesh { mesh } => {
            if kind == BodyKind::Dynamic {
                return at(&shape_path, "a dynamic body cannot have a mesh shape");
            }
            Shape::Mesh {
                mesh: index(&mesh)?,
            }
        }
    };
    let mut options = BodyOptions::new(kind, shape);
    let field = |name: &str| format!("{path}.{name}");
    options.mass = positive(spec.mass, options.mass, &field("mass"))?;
    options.restitution = amount(spec.restitution, options.restitution, &field("restitution"))?;
    options.friction = amount(spec.friction, options.friction, &field("friction"))?;
    let gravity = spec.gravity_scale.unwrap_or(options.gravity_scale);
    options.gravity_scale = finite([gravity], &field("gravityScale"))?[0];
    options.sensor = spec.sensor.unwrap_or(options.sensor);
    options.lock_rotation = spec.lock_rotation.unwrap_or(options.lock_rotation);
    options.ccd = spec.ccd.unwrap_or(options.ccd);
    let linear = &field("linearDamping");
    options.linear_damping = amount(spec.linear_damping, 0.0, linear)?;
    let angular = &field("angularDamping");
    options.angular_damping = amount(spec.angular_damping, 0.0, angular)?;
    Ok(NodeBody { options })
}

fn node(spec: EntitySpec, parent: Option<usize>, names: &Names, path: &str) -> Result<Node> {
    let field = |name: &str| format!("{path}.{name}");
    let position = finite(spec.position.unwrap_or_default(), &field("position"))?;
    let scale = match &spec.scale {
        None => Some([1.0; 3]),
        Some(Value::Number(n)) => n.as_f64().map(|n| [n as f32; 3]),
        Some(Value::Array(list)) if list.len() == 3 => {
            let parts: Vec<f32> = list
                .iter()
                .filter_map(|v| v.as_f64())
                .map(|v| v as f32)
                .collect();
            parts.try_into().ok()
        }
        Some(_) => None,
    };
    let Some(scale) = scale else {
        return at(&field("scale"), "must be a number or [x, y, z]");
    };
    let scale = finite(scale, &field("scale"))?;
    let named = |value: &Option<String>, map, what: &str, name: &str| {
        value
            .as_ref()
            .map(|v| find(map, v, what, &field(name)))
            .transpose()
    };
    let mesh = named(&spec.mesh, &names.meshes, "mesh", "mesh")?;
    let material = named(&spec.material, &names.materials, "material", "material")?;
    let model = named(&spec.model, &names.models, "model", "model")?;
    let collider = named(&spec.collider, &names.meshes, "mesh", "collider")?;
    if mesh.is_some() && model.is_some() {
        return at(path, "an entity draws a mesh or a model, not both");
    }
    if material.is_some() && mesh.is_none() {
        return at(&field("material"), "needs a mesh to cover");
    }
    if model.is_none() && (spec.animation.is_some() || !spec.morphs.is_empty()) {
        return at(path, "only an entity with a model has animation or morphs");
    }
    let animation = match spec.animation {
        None => None,
        Some(a) => {
            let speed = a.speed.unwrap_or(1.0);
            finite([speed], &field("animation.speed"))?;
            Some((a.clip, speed, a.looping.unwrap_or(true)))
        }
    };
    for (name, weight) in &spec.morphs {
        finite([*weight], &field(&format!("morphs.{name}")))?;
    }
    let light = match spec.light {
        None => None,
        Some(l) => {
            let c = optional_color(&l.color, Vec3::ONE, &field("light.color"))?;
            Some(PointLight {
                color: linear_from_srgb(c.x, c.y, c.z),
                intensity: amount(l.intensity, 8.0, &field("light.intensity"))?,
                range: positive(l.range, 10.0, &field("light.range"))?,
            })
        }
    };
    let body = spec
        .body
        .map(|b| body(b, names, &field("body")))
        .transpose()?;
    if body.is_some() && parent.is_some() {
        return at(
            &field("body"),
            "only an entity at the top level can have a body",
        );
    }
    Ok(Node {
        path: path.to_string(),
        parent,
        name: spec.name,
        position: Vec3::from_array(position),
        rotation: orientation(spec.degrees, spec.rotation, path)?.unwrap_or_default(),
        scale: Vec3::from_array(scale),
        visible: spec.visible.unwrap_or(true),
        cast_shadow: spec.cast_shadow.unwrap_or(true),
        mesh,
        material,
        model,
        animation,
        morphs: spec.morphs.into_iter().collect(),
        light,
        body,
        collider,
    })
}

/// Reads and checks a scene file.
pub fn parse(file: &[u8]) -> Result<SceneFile> {
    if file.len() > MAX_BYTES {
        return Err(SceneFileError("the file is too large".into()));
    }
    // The format is looked at first, so that another kind of JSON gets a
    // plain answer rather than a complaint about its first field.
    let value: Value = match serde_json::from_slice::<Header>(file) {
        Ok(header) => json!({ "format": header.format, "version": header.version }),
        Err(e) if e.is_data() => Value::Null,
        Err(e) => return Err(SceneFileError(format!("not JSON ({e})"))),
    };
    if value.get("format").and_then(Value::as_str) != Some(FORMAT) {
        return at("format", format_args!("must be \"{FORMAT}\""));
    }
    if value.get("version").and_then(Value::as_u64) != Some(u64::from(VERSION)) {
        return at(
            "version",
            format_args!("only version {VERSION} is supported"),
        );
    }
    // Read again from the text, which gives the line and column of mistakes.
    let document: Document =
        serde_json::from_slice(file).map_err(|e| SceneFileError(e.to_string()))?;
    debug_assert_eq!(
        (document.format.as_str(), document.version),
        (FORMAT, VERSION)
    );

    let names = Names {
        meshes: indexed(&document.meshes, "meshes")?,
        materials: indexed(&document.materials, "materials")?,
        models: indexed(&document.models, "models")?,
    };
    let texture_names = indexed(&document.textures, "textures")?;
    let mut used_as = vec![None; texture_names.len()];
    let materials = document
        .materials
        .into_iter()
        .map(|(name, options)| {
            let path = format!("materials.{name}");
            material(options, &texture_names, &mut used_as, &path)
        })
        .collect::<Result<Vec<_>>>()?;
    let textures = document
        .textures
        .into_iter()
        .zip(used_as)
        .map(|((name, spec), used)| texture(spec, used, &format!("textures.{name}")))
        .collect::<Result<Vec<_>>>()?;
    let meshes = document
        .meshes
        .iter()
        .map(|(name, spec)| mesh(spec, &format!("meshes.{name}")))
        .collect::<Result<Vec<_>>>()?;
    let models = document
        .models
        .into_iter()
        .map(|(name, uri)| reference(&uri, &format!("models.{name}")).map(|()| uri))
        .collect::<Result<Vec<_>>>()?;

    // Flattened without recursion: parents first, in the file's order.
    let mut nodes = Vec::new();
    let mut pending: Vec<(EntitySpec, Option<usize>, String, usize)> = document
        .entities
        .into_iter()
        .enumerate()
        .rev()
        .map(|(i, e)| (e, None, format!("entities[{i}]"), 1))
        .collect();
    while let Some((mut spec, parent, path, depth)) = pending.pop() {
        if nodes.len() >= MAX_ENTITIES {
            return at(&path, "the scene has too many entities");
        }
        if depth > MAX_DEPTH {
            return at(&path, "entities are nested too deeply");
        }
        let children = std::mem::take(&mut spec.children);
        let index = nodes.len();
        nodes.push(node(spec, parent, &names, &path)?);
        pending.extend(children.into_iter().enumerate().rev().map(|(i, child)| {
            let path = format!("{path}.children[{i}]");
            (child, Some(index), path, depth + 1)
        }));
    }

    if let Some(post) = &document.post_processing {
        check_post(post)?;
    }
    Ok(SceneFile {
        environment: document.environment.map(environment).transpose()?,
        post: document.post_processing,
        camera: document.camera.map(camera).transpose()?,
        textures,
        materials,
        meshes,
        models,
        nodes,
    })
}

impl SceneFile {
    /// What the host has to prepare, as JSON.
    pub fn description(&self) -> serde_json::Result<String> {
        serde_json::to_string(&Description {
            textures: &self.textures,
            materials: &self.materials,
            models: &self.models,
            mesh_count: self.meshes.len(),
            post_processing: serde_json::to_value(&self.post)?,
            has_environment: self.environment.is_some(),
            has_camera: self.camera.is_some(),
        })
    }

    pub fn mesh(&self, index: usize) -> Option<&Geometry> {
        self.meshes.get(index)
    }
}

// ----- building ---------------------------------------------------------------

/// What instances of a loaded scene are made from.
pub struct SceneAsset {
    file: Rc<SceneFile>,
    meshes: Vec<u32>,
    materials: Vec<u32>,
    /// Model assets, in the order of the file's models.
    models: Vec<u32>,
}

/// An entity made for a scene, and what it draws.
#[derive(Clone, Copy, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SceneEntity {
    pub entity: u32,
    pub mesh: Option<u32>,
    pub material: Option<u32>,
    pub visible: bool,
    pub cast_shadow: bool,
}

/// A model placed by a scene.
#[derive(Clone, Copy, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SceneModel {
    /// The entity its parts hang from.
    pub entity: u32,
    /// Index into the file's models.
    pub model: usize,
    pub animator: Option<u32>,
}

#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SceneInstance {
    /// The entity for each of the file's entities, in the file's order, parents
    /// before their children.
    pub nodes: Vec<u32>,
    /// Those among them that have no parent in the file.
    pub roots: Vec<u32>,
    /// Every entity made, models' parts included, parents first.
    pub spawned: Vec<SceneEntity>,
    pub models: Vec<SceneModel>,
}

const MISSING: SceneError = SceneError::BadShape("the scene refers to a part that does not exist");

impl Scene {
    /// Registers a scene file whose meshes, materials and models are already in
    /// the scene, each list in the order of the description's. Checks that the
    /// animations and morph targets it asks for are in its models.
    pub fn add_scene_asset(
        &mut self,
        file: Rc<SceneFile>,
        meshes: Vec<u32>,
        materials: Vec<u32>,
        models: Vec<u32>,
    ) -> Result<u32> {
        if meshes.len() != file.meshes.len()
            || materials.len() != file.materials.len()
            || models.len() != file.models.len()
        {
            return Err(SceneFileError("parts of the scene are missing".into()));
        }
        for node in &file.nodes {
            let Some(model) = node.model else { continue };
            let Some(asset) = self.models.get(models[model]) else {
                return at(&node.path, "its model has been destroyed");
            };
            let path = &node.path;
            let targets: BTreeSet<&str> = asset
                .meshes()
                .iter()
                .filter_map(|&m| self.meshes.get(m))
                .flat_map(|mesh| mesh.morphs.iter().map(|t| t.name.as_str()))
                .collect();
            for (name, _) in &node.morphs {
                if !targets.contains(name.as_str()) {
                    let path = format!("{path}.morphs");
                    return at(
                        &path,
                        unknown("morph target", name, targets.iter().copied()),
                    );
                }
            }
            if let Some((clip, ..)) = &node.animation {
                let clips: Vec<&str> = asset
                    .clips()
                    .iter()
                    .filter_map(|&c| self.clips.get(c))
                    .map(|c| c.name.as_str())
                    .collect();
                if !clips.contains(&clip.as_str()) {
                    let path = format!("{path}.animation.clip");
                    return at(&path, unknown("animation", clip, clips.into_iter()));
                }
            }
        }
        Ok(self.scenes.insert(SceneAsset {
            file,
            meshes,
            materials,
            models,
        }))
    }

    /// Builds the scene's entities, under `parent` if one is given. With
    /// `settings` the file's environment and camera replace the current ones. On
    /// failure no entity is left behind.
    pub fn instantiate_scene(
        &mut self,
        asset: u32,
        parent: Option<u32>,
        settings: bool,
    ) -> std::result::Result<SceneInstance, SceneError> {
        let found = self.scenes.get(asset).ok_or(MISSING)?;
        let file = found.file.clone();
        let ids = (
            found.meshes.clone(),
            found.materials.clone(),
            found.models.clone(),
        );
        if let Some(parent) = parent {
            self.entity(parent)?;
            if file.nodes.iter().any(|n| n.body.is_some()) {
                return Err(SceneError::ParentedBody);
            }
        }
        let mut instance = SceneInstance::default();
        if let Err(error) = self.build(&file, &ids, parent, &mut instance) {
            for &root in instance.roots.iter().rev() {
                let _ = self.despawn(root);
            }
            return Err(error);
        }
        if settings {
            self.apply_settings(&file);
        }
        Ok(instance)
    }

    fn apply_settings(&mut self, file: &SceneFile) {
        if let Some(environment) = file.environment {
            let interactor = self.environment.interactor;
            self.environment = environment;
            self.environment.interactor = interactor;
        }
        if let Some(settings) = &file.camera {
            let camera = &mut self.camera;
            camera.position = settings.position.unwrap_or(camera.position);
            if let Some(rotation) = settings.rotation {
                camera.rotation = rotation;
            }
            if let Some(target) = settings.target {
                camera.look_at(target, Vec3::Y);
            }
            camera.projection = settings.projection.unwrap_or(camera.projection);
        }
    }

    fn build(
        &mut self,
        file: &SceneFile,
        (meshes, materials, models): &(Vec<u32>, Vec<u32>, Vec<u32>),
        parent: Option<u32>,
        instance: &mut SceneInstance,
    ) -> std::result::Result<(), SceneError> {
        let get = |list: &[u32], index: usize| list.get(index).copied().ok_or(MISSING);
        for node in &file.nodes {
            let entity = self.spawn();
            instance.nodes.push(entity);
            if node.parent.is_none() {
                instance.roots.push(entity);
            }
            let above = match node.parent {
                Some(index) => Some(get(&instance.nodes, index)?),
                None => parent,
            };
            if let Some(above) = above {
                self.set_parent(entity, Some(above))?;
            }
            let target = self.entity_mut(entity)?;
            target.name.clone_from(&node.name);
            target.transform.position = node.position;
            target.transform.rotation = node.rotation;
            target.transform.scale = node.scale;
            target.visible = node.visible;
            target.cast_shadow = node.cast_shadow;
            target.light = node.light;
            let mesh = node.mesh.map(|i| get(meshes, i)).transpose()?;
            let material = node.material.map(|i| get(materials, i)).transpose()?;
            self.set_mesh(entity, mesh)?;
            self.set_material(entity, material)?;
            instance.spawned.push(SceneEntity {
                entity,
                mesh,
                material,
                visible: node.visible,
                cast_shadow: node.cast_shadow,
            });
            if let Some(model) = node.model {
                let made = self.instantiate_model(get(models, model)?, entity, node.cast_shadow)?;
                instance
                    .spawned
                    .extend(made.spawned.iter().map(|s| SceneEntity {
                        entity: s.entity,
                        mesh: s.mesh,
                        material: s.material,
                        visible: true,
                        cast_shadow: node.cast_shadow,
                    }));
                instance.models.push(SceneModel {
                    entity,
                    model,
                    animator: made.animator,
                });
                for (name, weight) in &node.morphs {
                    self.set_morph(entity, name, *weight)?;
                }
                if let Some((clip, speed, looping)) = &node.animation {
                    let animator = made.animator.ok_or(MISSING)?;
                    let index = self.clip_named(animator, clip).ok_or(MISSING)?;
                    let options = PlayOptions {
                        looping: *looping,
                        speed: *speed,
                        fade: 0.0,
                        restart: true,
                    };
                    self.play(animator, index, options)?;
                }
            }
        }
        // Physics takes the transforms as they now are, so it comes last.
        for (node, &entity) in file.nodes.iter().zip(&instance.nodes) {
            if let Some(body) = &node.body {
                let mut options = body.options;
                if let Shape::Hull { mesh } | Shape::Mesh { mesh } = &mut options.shape {
                    *mesh = get(meshes, *mesh as usize)?;
                }
                self.set_body(entity, options)?;
            }
            if let Some(mesh) = node.collider {
                self.set_collider(entity, Some(get(meshes, mesh)?))?;
            }
        }
        Ok(())
    }

    /// Where the clip called `name` is among an animator's.
    fn clip_named(&self, animator: u32, name: &str) -> Option<usize> {
        let clips = self.animator(animator).ok()?.clips();
        clips
            .iter()
            .position(|&c| self.clips.get(c).is_some_and(|c| c.name == name))
    }
}

#[cfg(test)]
mod tests;
