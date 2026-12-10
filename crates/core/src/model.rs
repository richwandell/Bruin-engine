//! glTF 2.0 import (`.glb` and `.gltf`).
//!
//! This produces meshes plus a serializable description of materials, textures
//! and the node tree. Fetching external files and decoding images is left to the
//! host, which in a browser does both natively.
//!
//! Model files are untrusted input: every failure must be an `Err`, never a
//! panic, because a panic would leave the wasm engine unusable.

use crate::animation::{Channel, Clip, Interpolation, Property};
use crate::color::linear_to_srgb;
use crate::geometry::{Aabb, Geometry, MorphTarget, MAX_MORPH_TARGETS};
use glam::{Mat3, Mat4, Quat, Vec3};
use gltf::accessor::{DataType, Dimensions};
use gltf::json;
use gltf::json::validation::Checked;
use serde::Serialize;
use std::collections::{BTreeSet, HashMap};
use std::fmt;

/// Upper bound on the elements in one accessor, so that a corrupt count cannot
/// exhaust memory.
const MAX_ELEMENTS: usize = 10_000_000;
/// Upper bound on the vertices plus indices of a whole model, since many
/// primitives may share one large accessor.
const MAX_TOTAL_ELEMENTS: usize = 20_000_000;

const SUPPORTED_EXTENSIONS: [&str; 2] = ["KHR_materials_unlit", "KHR_materials_emissive_strength"];

#[derive(Debug)]
pub struct ModelError(String);

impl fmt::Display for ModelError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "invalid glTF model: {}", self.0)
    }
}

impl std::error::Error for ModelError {}

fn error(message: impl Into<String>) -> ModelError {
    ModelError(message.into())
}

type Result<T> = std::result::Result<T, ModelError>;

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MaterialDescription {
    /// sRGB.
    pub color: [f32; 3],
    pub opacity: f32,
    /// sRGB.
    pub emissive: [f32; 3],
    pub emissive_intensity: f32,
    pub metallic: f32,
    pub roughness: f32,
    pub unlit: bool,
    pub double_sided: bool,
    pub transparent: bool,
    /// 0 disables cut-out transparency.
    pub alpha_cutoff: f32,
    /// Texture indices.
    pub base_color_texture: Option<usize>,
    pub metallic_roughness_texture: Option<usize>,
    pub normal_texture: Option<usize>,
    pub normal_scale: f32,
    pub occlusion_texture: Option<usize>,
    pub occlusion_strength: f32,
    pub emissive_texture: Option<usize>,
}

#[derive(Debug, Serialize, PartialEq, Eq, Clone, Copy)]
#[serde(rename_all = "camelCase")]
pub enum Wrap {
    Repeat,
    Clamp,
    Mirror,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TextureDescription {
    pub image: usize,
    pub nearest: bool,
    pub wrap_s: Wrap,
    pub wrap_t: Wrap,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ImageDescription {
    /// A relative or `data:` URI. `None` means the bytes are in
    /// [`Model::images`].
    pub uri: Option<String>,
    pub mime_type: Option<String>,
}

#[derive(Debug, Serialize, Clone, Copy)]
#[serde(rename_all = "camelCase")]
pub struct PrimitiveDescription {
    /// Index into [`Model::meshes`].
    pub mesh: usize,
    /// Index into [`Description::materials`].
    pub material: usize,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NodeDescription {
    pub name: String,
    pub translation: [f32; 3],
    pub rotation: [f32; 4],
    pub scale: [f32; 3],
    pub children: Vec<usize>,
    pub primitives: Vec<PrimitiveDescription>,
    /// Index into [`Description::skins`].
    pub skin: Option<usize>,
    /// Morph target weights that replace the mesh's own, or empty.
    pub weights: Vec<f32>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SkinDescription {
    /// Node indices.
    pub joints: Vec<usize>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AnimationDescription {
    /// Unique within the model.
    pub name: String,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Description {
    pub mesh_count: usize,
    pub materials: Vec<MaterialDescription>,
    pub textures: Vec<TextureDescription>,
    pub images: Vec<ImageDescription>,
    /// Only the nodes reachable from the scene, in no particular order.
    pub nodes: Vec<NodeDescription>,
    pub roots: Vec<usize>,
    pub skins: Vec<SkinDescription>,
    /// Parallel to [`Model::clips`], whose channels refer to node indices.
    pub animations: Vec<AnimationDescription>,
    /// World space `[min, max]` of all geometry, in the file's pose.
    pub bounds: [[f32; 3]; 2],
    /// Parts of the file that were skipped.
    pub warnings: Vec<String>,
}

#[derive(Debug)]
pub struct Model {
    pub meshes: Vec<Geometry>,
    /// Bytes of each image stored inside the model, parallel to
    /// [`Description::images`].
    pub images: Vec<Option<Vec<u8>>>,
    /// Inverse bind matrices, parallel to [`Description::skins`].
    pub skins: Vec<Vec<Mat4>>,
    pub clips: Vec<Clip>,
    pub description: Description,
}

fn parse(file: &[u8]) -> Result<(json::Root, Option<Vec<u8>>)> {
    let (mut root, blob): (json::Root, _) = if file.starts_with(b"glTF") {
        // The parser assumes at least a complete header.
        let declared = file
            .get(8..12)
            .map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]));
        if declared.is_none_or(|length| length < 12) {
            return Err(error("truncated GLB header"));
        }
        let glb = gltf::binary::Glb::from_slice(file).map_err(|e| error(e.to_string()))?;
        let root = json::deserialize::from_slice(&glb.json).map_err(|e| error(e.to_string()))?;
        (root, glb.bin.map(|b| b.into_owned()))
    } else {
        let root = json::deserialize::from_slice(file)
            .map_err(|e| error(format!("not a .gltf or .glb file ({e})")))?;
        (root, None)
    };

    if let Some(extension) = root
        .extensions_required
        .iter()
        .find(|e| !SUPPORTED_EXTENSIONS.contains(&e.as_str()))
    {
        return Err(error(format!(
            "it requires the extension {extension}, which is not supported"
        )));
    }
    // The library's validator indexes with these before checking them, and its
    // image accessor assumes a source is present.
    for primitive in root.meshes.iter().flat_map(|m| &m.primitives) {
        for (semantic, accessor) in &primitive.attributes {
            if matches!(semantic, Checked::Valid(gltf::Semantic::Positions))
                && accessor.value() >= root.accessors.len()
            {
                return Err(error("a POSITION accessor index is out of range"));
            }
        }
    }
    for image in &root.images {
        match (&image.uri, &image.buffer_view, &image.mime_type) {
            (Some(_), None, _) | (None, Some(_), Some(_)) => {}
            _ => return Err(error("an image needs a uri, or a bufferView and mimeType")),
        }
    }
    // Likewise the accessors of morph targets.
    for primitive in root.meshes.iter().flat_map(|m| &m.primitives) {
        for target in primitive.targets.iter().flatten() {
            if [&target.positions, &target.normals, &target.tangents]
                .into_iter()
                .flatten()
                .any(|accessor| accessor.value() >= root.accessors.len())
            {
                return Err(error("a morph target accessor index is out of range"));
            }
        }
    }
    // The validator does not check animation targets at all. Channels it cannot
    // be trusted with are dropped.
    let node_count = root.nodes.len();
    for animation in &mut root.animations {
        animation.channels.retain(|c| {
            c.target.node.value() < node_count && matches!(c.target.path, Checked::Valid(_))
        });
    }
    Ok((root, blob))
}

fn document(file: &[u8]) -> Result<(gltf::Document, Option<Vec<u8>>)> {
    let (root, blob) = parse(file)?;
    let document = gltf::Document::from_json(root).map_err(|e| error(e.to_string()))?;
    Ok((document, blob))
}

/// URIs of the buffers the host has to fetch and pass to [`load`], in order.
pub fn buffer_uris(file: &[u8]) -> Result<Vec<String>> {
    let (document, _) = document(file)?;
    Ok(document
        .buffers()
        .filter_map(|b| match b.source() {
            gltf::buffer::Source::Uri(uri) => Some(uri.to_string()),
            gltf::buffer::Source::Bin => None,
        })
        .collect())
}

/// Whether a file's reference to another may be followed. Models may only use
/// `data:` URIs and paths relative to themselves, never other hosts or schemes.
pub fn check_uri(uri: &str) -> Result<()> {
    let data = uri
        .get(..5)
        .is_some_and(|s| s.eq_ignore_ascii_case("data:"));
    let scheme = uri.split_once(':').is_some_and(|(s, _)| {
        s.starts_with(|c: char| c.is_ascii_alphabetic())
            && s.chars()
                .all(|c| c.is_ascii_alphanumeric() || "+.-".contains(c))
    });
    let mut start = uri.chars();
    let slash = |c: Option<char>| matches!(c, Some('/' | '\\'));
    // Two leading slashes name another host.
    let host = slash(start.next()) && slash(start.next());
    if data || !(scheme || host) {
        return Ok(());
    }
    Err(error(format!(
        "it refers to \"{uri}\"; only relative and data: URIs are loaded"
    )))
}

/// The bytes behind a document's buffers, with bounds checked access.
struct Buffers<'a>(Vec<&'a [u8]>);

impl<'a> Buffers<'a> {
    fn view(&self, view: &gltf::buffer::View) -> Result<&'a [u8]> {
        let buffer = self
            .0
            .get(view.buffer().index())
            .ok_or_else(|| error("missing buffer"))?;
        view.offset()
            .checked_add(view.length())
            .and_then(|end| buffer.get(view.offset()..end))
            .ok_or_else(|| error("a bufferView exceeds its buffer"))
    }
}

/// `count` elements of `size` bytes, `stride` apart, checked to fit.
struct Elements<'a> {
    bytes: &'a [u8],
    stride: usize,
    size: usize,
}

impl<'a> Elements<'a> {
    fn new(
        bytes: &'a [u8],
        offset: usize,
        stride: usize,
        size: usize,
        count: usize,
    ) -> Result<Self> {
        let out_of_range = || error("an accessor exceeds its bufferView");
        if stride < size {
            return Err(error("a bufferView stride is smaller than its elements"));
        }
        let needed = match count {
            0 => 0,
            _ => (count - 1)
                .checked_mul(stride)
                .and_then(|n| n.checked_add(size))
                .ok_or_else(out_of_range)?,
        };
        let bytes = offset
            .checked_add(needed)
            .and_then(|end| bytes.get(offset..end))
            .ok_or_else(out_of_range)?;
        Ok(Self {
            bytes,
            stride,
            size,
        })
    }

    /// `index` must be below the count given to `new`.
    fn get(&self, index: usize) -> &'a [u8] {
        &self.bytes[index * self.stride..][..self.size]
    }
}

fn read_unsigned(bytes: &[u8]) -> u32 {
    bytes.iter().rev().fold(0, |acc, &b| (acc << 8) | b as u32)
}

/// Reads every component of an accessor, applying sparse overrides. `convert`
/// receives the little endian bytes of one component.
fn read_accessor<T: Copy + Default>(
    buffers: &Buffers,
    accessor: &gltf::Accessor,
    convert: impl Fn(&[u8]) -> T,
) -> Result<Vec<T>> {
    let count = accessor.count();
    if count > MAX_ELEMENTS {
        return Err(error("an accessor is too large"));
    }
    let width = accessor.dimensions().multiplicity();
    let component = accessor.data_type().size();
    let size = width * component;
    let mut out = vec![T::default(); count * width];
    let mut write = |index: usize, element: &[u8]| {
        for (slot, bytes) in out[index * width..][..width]
            .iter_mut()
            .zip(element.chunks_exact(component))
        {
            *slot = convert(bytes);
        }
    };

    if let Some(view) = accessor.view() {
        let stride = view.stride().unwrap_or(size);
        let elements = Elements::new(buffers.view(&view)?, accessor.offset(), stride, size, count)?;
        for i in 0..count {
            write(i, elements.get(i));
        }
    }

    if let Some(sparse) = accessor.sparse() {
        let changes = sparse.count();
        if changes > count {
            return Err(error("a sparse accessor has too many entries"));
        }
        let indices = sparse.indices();
        let index_size = indices.index_type().size();
        let index_elements = Elements::new(
            buffers.view(&indices.view())?,
            indices.offset(),
            index_size,
            index_size,
            changes,
        )?;
        let values = sparse.values();
        let value_elements = Elements::new(
            buffers.view(&values.view())?,
            values.offset(),
            size,
            size,
            changes,
        )?;
        for k in 0..changes {
            let index = read_unsigned(index_elements.get(k)) as usize;
            if index >= count {
                return Err(error("a sparse index is out of range"));
            }
            write(index, value_elements.get(k));
        }
    }
    Ok(out)
}

fn float(b: &[u8]) -> f32 {
    f32::from_le_bytes([b[0], b[1], b[2], b[3]])
}

/// Reads a float vertex attribute, or a normalized unsigned one if allowed.
fn read_floats(
    buffers: &Buffers,
    accessor: &gltf::Accessor,
    allowed: &[Dimensions],
    integers: bool,
    what: &str,
) -> Result<Vec<f32>> {
    if !allowed.contains(&accessor.dimensions()) {
        return Err(error(format!("{what} has the wrong type")));
    }
    match accessor.data_type() {
        DataType::F32 => read_accessor(buffers, accessor, float),
        DataType::U8 if integers && accessor.normalized() => {
            read_accessor(buffers, accessor, |b| b[0] as f32 / 255.0)
        }
        DataType::U16 if integers && accessor.normalized() => {
            read_accessor(buffers, accessor, |b| read_unsigned(b) as f32 / 65535.0)
        }
        _ => Err(error(format!("{what} has an unsupported component type"))),
    }
}

/// Rotation keyframes, which may be stored as normalized integers.
fn read_rotations(buffers: &Buffers, accessor: &gltf::Accessor) -> Result<Vec<f32>> {
    let signed = accessor.dimensions() == Dimensions::Vec4 && accessor.normalized();
    match accessor.data_type() {
        DataType::I8 if signed => {
            read_accessor(buffers, accessor, |b| (b[0] as i8 as f32 / 127.0).max(-1.0))
        }
        DataType::I16 if signed => read_accessor(buffers, accessor, |b| {
            (i16::from_le_bytes([b[0], b[1]]) as f32 / 32767.0).max(-1.0)
        }),
        _ => read_floats(
            buffers,
            accessor,
            &[Dimensions::Vec4],
            true,
            "an animated rotation",
        ),
    }
}

/// Four joint indices per vertex.
fn read_joints(buffers: &Buffers, accessor: &gltf::Accessor) -> Result<Vec<u16>> {
    let unsigned = matches!(accessor.data_type(), DataType::U8 | DataType::U16);
    if accessor.dimensions() != Dimensions::Vec4 || !unsigned {
        return Err(error("JOINTS_0 must be unsigned byte or short vectors"));
    }
    read_accessor(buffers, accessor, |b| read_unsigned(b) as u16)
}

fn read_indices(buffers: &Buffers, accessor: &gltf::Accessor) -> Result<Vec<u32>> {
    let unsigned = matches!(
        accessor.data_type(),
        DataType::U8 | DataType::U16 | DataType::U32
    );
    if accessor.dimensions() != Dimensions::Scalar || !unsigned {
        return Err(error("indices must be unsigned integer scalars"));
    }
    read_accessor(buffers, accessor, read_unsigned)
}

/// Converts strips and fans to a plain triangle list.
fn triangle_list(mode: gltf::mesh::Mode, indices: Vec<u32>) -> Option<Vec<u32>> {
    use gltf::mesh::Mode;
    let triangles = indices.len().saturating_sub(2);
    match mode {
        Mode::Triangles => Some(indices),
        Mode::TriangleStrip => Some(
            (0..triangles)
                .flat_map(|i| {
                    // Every other triangle is flipped to keep the winding.
                    let odd = i % 2;
                    [indices[i], indices[i + 1 + odd], indices[i + 2 - odd]]
                })
                .collect(),
        ),
        Mode::TriangleFan => Some(
            (0..triangles)
                .flat_map(|i| [indices[i + 1], indices[i + 2], indices[0]])
                .collect(),
        ),
        Mode::Points | Mode::Lines | Mode::LineLoop | Mode::LineStrip => None,
    }
}

/// Splits shared vertices so that each triangle gets its own face normal, as the
/// specification requires for meshes without normals.
fn expand<T: Copy>(values: &[T], width: usize, indices: &[u32]) -> Result<Vec<T>> {
    if values.is_empty() {
        return Ok(Vec::new());
    }
    let mut out = Vec::with_capacity(indices.len() * width);
    for &i in indices {
        let element = (i as usize)
            .checked_mul(width)
            .and_then(|start| values.get(start..start + width))
            .ok_or_else(|| error("a vertex index is out of range"))?;
        out.extend_from_slice(element);
    }
    Ok(out)
}

/// The names Blender and others give a mesh's morph targets, if any.
fn target_names(mesh: &gltf::Mesh) -> Vec<String> {
    #[derive(Default, serde::Deserialize)]
    struct Extras {
        #[serde(default, rename = "targetNames")]
        names: Vec<String>,
    }
    mesh.extras()
        .as_ref()
        .and_then(|raw| serde_json::from_str::<Extras>(raw.get()).ok())
        .unwrap_or_default()
        .names
}

/// A primitive's morph targets, as read from the file.
fn load_morphs(
    buffers: &Buffers,
    mesh: &gltf::Mesh,
    primitive: &gltf::Primitive,
    vertex_count: usize,
) -> Result<Vec<MorphTarget>> {
    let count = primitive.morph_targets().len();
    if count > MAX_MORPH_TARGETS {
        return Err(error("a mesh has too many morph targets"));
    }
    if count.saturating_mul(vertex_count) > MAX_ELEMENTS {
        return Err(error("a mesh has too much morph target data"));
    }
    let names = target_names(mesh);
    let vectors = |accessor: Option<gltf::Accessor>, what: &str| match accessor {
        None => Ok(Vec::new()),
        Some(a) if a.count() != vertex_count => {
            Err(error(format!("{what} and POSITION counts differ")))
        }
        Some(a) => {
            let values = read_floats(buffers, &a, &[Dimensions::Vec3], false, what)?;
            Ok(values
                .as_chunks()
                .0
                .iter()
                .copied()
                .map(Vec3::from_array)
                .collect())
        }
    };
    primitive
        .morph_targets()
        .enumerate()
        .map(|(i, target)| {
            let mut positions = vectors(target.positions(), "a morph target's POSITION")?;
            // A target may change only the normals.
            positions.resize(vertex_count, Vec3::ZERO);
            Ok(MorphTarget {
                name: names.get(i).cloned().unwrap_or_else(|| i.to_string()),
                positions,
                normals: vectors(target.normals(), "a morph target's NORMAL")?,
            })
        })
        .collect()
}

fn load_primitive(
    buffers: &Buffers,
    mesh: &gltf::Mesh,
    primitive: &gltf::Primitive,
    warnings: &mut BTreeSet<String>,
) -> Result<Option<Geometry>> {
    use gltf::Semantic;
    let Some(position_accessor) = primitive.get(&Semantic::Positions) else {
        return Ok(None);
    };
    let vertex_count = position_accessor.count();
    let attribute =
        |semantic: Semantic, allowed: &[Dimensions], integers: bool, what: &str| match primitive
            .get(&semantic)
        {
            None => Ok(Vec::new()),
            Some(a) if a.count() != vertex_count => {
                Err(error(format!("{what} and POSITION counts differ")))
            }
            Some(a) => read_floats(buffers, &a, allowed, integers, what),
        };

    let positions = read_floats(
        buffers,
        &position_accessor,
        &[Dimensions::Vec3],
        false,
        "POSITION",
    )?;
    let mut normals = attribute(Semantic::Normals, &[Dimensions::Vec3], false, "NORMAL")?;
    let mut uvs = attribute(
        Semantic::TexCoords(0),
        &[Dimensions::Vec2],
        true,
        "TEXCOORD_0",
    )?;
    let mut colors = attribute(
        Semantic::Colors(0),
        &[Dimensions::Vec3, Dimensions::Vec4],
        true,
        "COLOR_0",
    )?;
    // Opaque alpha for RGB vertex colors.
    if colors.len() == vertex_count * 3 {
        colors = colors
            .as_chunks::<3>()
            .0
            .iter()
            .flat_map(|c| [c[0], c[1], c[2], 1.0])
            .collect();
    }

    let (mut joints, mut weights) = (Vec::new(), Vec::new());
    let influences = (
        primitive.get(&Semantic::Joints(0)),
        primitive.get(&Semantic::Weights(0)),
    );
    if let (Some(j), Some(w)) = influences {
        if j.count() != vertex_count || w.count() != vertex_count {
            return Err(error("JOINTS_0, WEIGHTS_0 and POSITION counts differ"));
        }
        joints = read_joints(buffers, &j)?;
        weights = read_floats(buffers, &w, &[Dimensions::Vec4], true, "WEIGHTS_0")?;
    }
    if primitive.get(&Semantic::Joints(1)).is_some() {
        warnings.insert("only four joints per vertex are used".into());
    }

    let indices = match primitive.indices() {
        Some(accessor) => read_indices(buffers, &accessor)?,
        None => (0..vertex_count as u32).collect(),
    };
    let Some(mut indices) = triangle_list(primitive.mode(), indices) else {
        warnings.insert("points and lines are not supported".into());
        return Ok(None);
    };
    if indices.is_empty() || vertex_count == 0 {
        return Ok(None);
    }

    let mut positions = positions;
    let mut morphs = load_morphs(buffers, mesh, primitive, vertex_count)?;
    if normals.is_empty() {
        if indices.len() > MAX_ELEMENTS {
            return Err(error("a mesh is too large"));
        }
        positions = expand(&positions, 3, &indices)?;
        uvs = expand(&uvs, 2, &indices)?;
        colors = expand(&colors, 4, &indices)?;
        joints = expand(&joints, 4, &indices)?;
        weights = expand(&weights, 4, &indices)?;
        for target in &mut morphs {
            target.positions = expand(&target.positions, 1, &indices)?;
            // Face normals are computed for the mesh, and are not morphed.
            target.normals = Vec::new();
        }
        indices = (0..indices.len() as u32).collect();
        // Computed per face, since no vertex is shared any more.
        normals = Vec::new();
    }
    let invalid = |e: crate::geometry::GeometryError| error(e.to_string());
    let mut geometry =
        Geometry::from_buffers(&positions, &normals, &uvs, &colors, &indices).map_err(invalid)?;
    if !joints.is_empty() {
        geometry = geometry
            .with_skinning(
                joints.as_chunks().0.to_vec(),
                weights.as_chunks().0.to_vec(),
            )
            .map_err(invalid)?;
    }
    if !morphs.is_empty() {
        let defaults = mesh.weights().unwrap_or_default().to_vec();
        geometry = geometry.with_morphs(morphs, defaults).map_err(invalid)?;
    }
    Ok(Some(geometry))
}

/// The inverse bind matrices of a skin with `joints` joints.
fn load_inverse_binds(buffers: &Buffers, skin: &gltf::Skin, joints: usize) -> Result<Vec<Mat4>> {
    let Some(accessor) = skin.inverse_bind_matrices() else {
        return Ok(vec![Mat4::IDENTITY; joints]);
    };
    if accessor.dimensions() != Dimensions::Mat4
        || accessor.data_type() != DataType::F32
        || accessor.count() < joints
        || accessor.count() > u16::MAX as usize + 1
    {
        return Err(error("a skin has invalid inverse bind matrices"));
    }
    let values = read_accessor(buffers, &accessor, float)?;
    if values.iter().any(|v| !v.is_finite()) {
        return Err(error("an inverse bind matrix is not finite"));
    }
    Ok(values
        .as_chunks::<16>()
        .0
        .iter()
        .take(joints)
        .map(Mat4::from_cols_array)
        .collect())
}

/// Reads the animations, with channels renumbered to the described nodes.
fn load_clips(
    buffers: &Buffers,
    document: &gltf::Document,
    node_indices: &HashMap<usize, usize>,
    total_elements: &mut usize,
    warnings: &mut BTreeSet<String>,
) -> Result<Vec<Clip>> {
    use gltf::animation::Interpolation as Source;
    let mut clips: Vec<Clip> = Vec::new();
    let mut names = BTreeSet::new();
    for animation in document.animations() {
        let mut channels = Vec::new();
        for channel in animation.channels() {
            let target = channel.target();
            let Some(&node) = node_indices.get(&target.node().index()) else {
                continue;
            };
            let property = match target.property() {
                gltf::animation::Property::Translation => Property::Translation,
                gltf::animation::Property::Rotation => Property::Rotation,
                gltf::animation::Property::Scale => Property::Scale,
                gltf::animation::Property::MorphTargetWeights => {
                    warnings.insert("morph target animation is not supported".into());
                    continue;
                }
            };
            let sampler = channel.sampler();
            let input = sampler.input();
            if input.dimensions() != Dimensions::Scalar {
                return Err(error("animation times must be scalars"));
            }
            let times = read_floats(
                buffers,
                &input,
                &[Dimensions::Scalar],
                false,
                "animation times",
            )?;
            let output = sampler.output();
            let values = match property {
                Property::Rotation => read_rotations(buffers, &output)?,
                _ => read_floats(
                    buffers,
                    &output,
                    &[Dimensions::Vec3],
                    false,
                    "an animated translation or scale",
                )?,
            };
            *total_elements += times.len() + values.len() / property.width();
            if *total_elements > MAX_TOTAL_ELEMENTS {
                return Err(error("the model has too much animation data"));
            }
            let interpolation = match sampler.interpolation() {
                Source::Step => Interpolation::Step,
                Source::Linear => Interpolation::Linear,
                Source::CubicSpline => Interpolation::CubicSpline,
            };
            channels.push(
                Channel::new(node, property, interpolation, times, values)
                    .ok_or_else(|| error("an animation has invalid keyframes"))?,
            );
        }
        if channels.is_empty() {
            continue;
        }
        let base = match animation.name() {
            Some(name) if !name.is_empty() => name.to_string(),
            _ => format!("Animation {}", animation.index() + 1),
        };
        let mut name = base.clone();
        let mut copy = 2;
        while !names.insert(name.clone()) {
            name = format!("{base} ({copy})");
            copy += 1;
        }
        clips.push(Clip::new(name, channels));
    }
    Ok(clips)
}

fn finite<const N: usize>(values: [f32; N], what: &str) -> Result<[f32; N]> {
    if values.iter().all(|v| v.is_finite()) {
        Ok(values)
    } else {
        Err(error(format!("{what} is not finite")))
    }
}

/// Translation, rotation and scale of a node.
fn node_transform(node: &gltf::Node) -> Result<(Vec3, Quat, Vec3)> {
    let (translation, rotation, scale) = match node.transform() {
        gltf::scene::Transform::Decomposed {
            translation,
            rotation,
            scale,
        } => (
            Vec3::from_array(translation),
            Quat::from_array(rotation),
            Vec3::from_array(scale),
        ),
        gltf::scene::Transform::Matrix { matrix } => {
            let m = Mat4::from_cols_array_2d(&matrix);
            let basis = Mat3::from_mat4(m);
            let mut scale = Vec3::new(
                basis.x_axis.length(),
                basis.y_axis.length(),
                basis.z_axis.length(),
            );
            // A mirrored basis is expressed as one negative scale.
            if basis.determinant() < 0.0 {
                scale.x = -scale.x;
            }
            // A collapsed axis leaves the rotation undefined.
            let rotation = if scale.abs().min_element() > 1e-8 {
                Quat::from_mat3(&Mat3::from_cols(
                    basis.x_axis / scale.x,
                    basis.y_axis / scale.y,
                    basis.z_axis / scale.z,
                ))
            } else {
                Quat::IDENTITY
            };
            (m.w_axis.truncate(), rotation, scale)
        }
    };
    finite(translation.to_array(), "a node translation")?;
    finite(scale.to_array(), "a node scale")?;
    finite(rotation.to_array(), "a node rotation")?;
    let rotation = if rotation.length_squared() > 1e-12 {
        rotation.normalize()
    } else {
        Quat::IDENTITY
    };
    Ok((translation, rotation, scale))
}

fn describe_material(
    material: &gltf::Material,
    warnings: &mut BTreeSet<String>,
) -> MaterialDescription {
    use gltf::material::AlphaMode;
    let pbr = material.pbr_metallic_roughness();
    let [r, g, b, a] = pbr.base_color_factor();
    let srgb = |c: f32| linear_to_srgb(c.clamp(0.0, 1.0));
    let mode = material.alpha_mode();

    let mut texture = |index: usize, uv_set: u32| {
        if uv_set == 0 {
            Some(index)
        } else {
            warnings.insert("textures using a second UV set are skipped".into());
            None
        }
    };
    let base_color_texture = pbr
        .base_color_texture()
        .and_then(|t| texture(t.texture().index(), t.tex_coord()));
    let metallic_roughness_texture = pbr
        .metallic_roughness_texture()
        .and_then(|t| texture(t.texture().index(), t.tex_coord()));
    let normal = material.normal_texture();
    let normal_texture = normal
        .as_ref()
        .and_then(|t| texture(t.texture().index(), t.tex_coord()));
    let occlusion = material.occlusion_texture();
    let occlusion_texture = occlusion
        .as_ref()
        .and_then(|t| texture(t.texture().index(), t.tex_coord()));
    let emissive_texture = material
        .emissive_texture()
        .and_then(|t| texture(t.texture().index(), t.tex_coord()));

    MaterialDescription {
        color: [srgb(r), srgb(g), srgb(b)],
        opacity: if mode == AlphaMode::Opaque { 1.0 } else { a },
        emissive: material.emissive_factor().map(srgb),
        emissive_intensity: material.emissive_strength().unwrap_or(1.0),
        metallic: pbr.metallic_factor(),
        roughness: pbr.roughness_factor(),
        unlit: material.unlit(),
        double_sided: material.double_sided(),
        transparent: mode == AlphaMode::Blend,
        alpha_cutoff: if mode == AlphaMode::Mask {
            material.alpha_cutoff().unwrap_or(0.5)
        } else {
            0.0
        },
        base_color_texture,
        metallic_roughness_texture,
        normal_texture,
        normal_scale: normal.map_or(1.0, |t| t.scale()),
        occlusion_texture,
        occlusion_strength: occlusion.map_or(1.0, |t| t.strength()),
        emissive_texture,
    }
}

fn describe_texture(texture: &gltf::Texture) -> TextureDescription {
    use gltf::texture::{MagFilter, WrappingMode};
    let sampler = texture.sampler();
    let wrap = |mode| match mode {
        WrappingMode::Repeat => Wrap::Repeat,
        WrappingMode::ClampToEdge => Wrap::Clamp,
        WrappingMode::MirroredRepeat => Wrap::Mirror,
    };
    TextureDescription {
        image: texture.source().index(),
        nearest: sampler.mag_filter() == Some(MagFilter::Nearest),
        wrap_s: wrap(sampler.wrap_s()),
        wrap_t: wrap(sampler.wrap_t()),
    }
}

/// Parses a model. `external` holds the contents of each URI from
/// [`buffer_uris`], in the same order.
pub fn load(file: &[u8], external: &[Vec<u8>]) -> Result<Model> {
    let (document, blob) = document(file)?;
    let mut warnings = BTreeSet::new();

    let mut external = external.iter();
    let mut buffers = Vec::new();
    for buffer in document.buffers() {
        let bytes = match buffer.source() {
            gltf::buffer::Source::Bin => blob
                .as_deref()
                .ok_or_else(|| error("the binary chunk is missing"))?,
            gltf::buffer::Source::Uri(uri) => external
                .next()
                .ok_or_else(|| error(format!("buffer \"{uri}\" was not provided")))?
                .as_slice(),
        };
        if bytes.len() < buffer.length() {
            return Err(error("a buffer is shorter than its declared length"));
        }
        buffers.push(&bytes[..buffer.length()]);
    }
    let buffers = Buffers(buffers);

    for extension in document.extensions_used() {
        if !SUPPORTED_EXTENSIONS.contains(&extension) {
            warnings.insert(format!("the extension {extension} is ignored"));
        }
    }
    let scene = document
        .default_scene()
        .or_else(|| document.scenes().next());
    let roots: Vec<gltf::Node> = match &scene {
        Some(scene) => scene.nodes().collect(),
        None => {
            let children: BTreeSet<usize> = document
                .nodes()
                .flat_map(|n| n.children().map(|c| c.index()))
                .collect();
            document
                .nodes()
                .filter(|n| !children.contains(&n.index()))
                .collect()
        }
    };

    let mut meshes = Vec::new();
    let mut materials = Vec::new();
    // `None` records a primitive that produced no geometry.
    let mut loaded_primitives: HashMap<(usize, usize), Option<usize>> = HashMap::new();
    let mut loaded_materials: HashMap<Option<usize>, usize> = HashMap::new();
    let mut total_elements = 0usize;

    let mut nodes: Vec<NodeDescription> = Vec::new();
    let mut root_indices = Vec::new();
    let mut visited = BTreeSet::new();
    // Document node index to described node index.
    let mut node_indices = HashMap::new();
    let mut worlds = Vec::new();
    // The skin each described node asks for, in document terms.
    let mut wanted_skins = Vec::new();
    // (node, parent's index in `nodes`, parent's world matrix). Iterative, so
    // that a deep tree cannot overflow the stack.
    let mut stack: Vec<(gltf::Node, Option<usize>, Mat4)> = roots
        .into_iter()
        .rev()
        .map(|n| (n, None, Mat4::IDENTITY))
        .collect();

    while let Some((node, parent, parent_world)) = stack.pop() {
        if !visited.insert(node.index()) {
            return Err(error("the node graph is not a tree"));
        }
        let (translation, rotation, scale) = node_transform(&node)?;
        let world =
            parent_world * Mat4::from_scale_rotation_translation(scale, rotation, translation);

        let mut primitives = Vec::new();
        if let Some(mesh) = node.mesh() {
            for primitive in mesh.primitives() {
                let key = (mesh.index(), primitive.index());
                let index = match loaded_primitives.get(&key) {
                    Some(&index) => index,
                    None => {
                        let geometry = load_primitive(&buffers, &mesh, &primitive, &mut warnings)?;
                        let index = geometry.map(|g| {
                            total_elements +=
                                g.positions.len() * (1 + g.morphs.len()) + g.indices.len();
                            meshes.push(g);
                            meshes.len() - 1
                        });
                        if total_elements > MAX_TOTAL_ELEMENTS {
                            return Err(error("the model has too much geometry"));
                        }
                        loaded_primitives.insert(key, index);
                        index
                    }
                };
                let Some(index) = index else { continue };

                let source = primitive.material();
                let material = *loaded_materials.entry(source.index()).or_insert_with(|| {
                    materials.push(describe_material(&source, &mut warnings));
                    materials.len() - 1
                });
                primitives.push(PrimitiveDescription {
                    mesh: index,
                    material,
                });
            }
        }

        let weights = node.weights().unwrap_or_default().to_vec();
        if !weights.iter().all(|w| w.is_finite()) {
            return Err(error("a morph weight is not finite"));
        }
        let this = nodes.len();
        match parent {
            Some(parent) => nodes[parent].children.push(this),
            None => root_indices.push(this),
        }
        nodes.push(NodeDescription {
            name: node.name().unwrap_or_default().to_string(),
            translation: translation.to_array(),
            rotation: rotation.to_array(),
            scale: scale.to_array(),
            children: Vec::new(),
            primitives,
            skin: None,
            weights,
        });
        node_indices.insert(node.index(), this);
        worlds.push(world);
        wanted_skins.push(node.skin().map(|s| s.index()));
        let children: Vec<_> = node.children().collect();
        stack.extend(children.into_iter().rev().map(|c| (c, Some(this), world)));
    }

    let mut skins = Vec::new();
    let mut skin_descriptions: Vec<SkinDescription> = Vec::new();
    // `None` records a skin that cannot be used.
    let mut loaded_skins: HashMap<usize, Option<usize>> = HashMap::new();
    for skin in document.skins() {
        if !wanted_skins.contains(&Some(skin.index())) {
            continue;
        }
        let joints: Option<Vec<usize>> = skin
            .joints()
            .map(|j| node_indices.get(&j.index()).copied())
            .collect();
        let index = match joints {
            Some(joints) if !joints.is_empty() => {
                total_elements += joints.len();
                if total_elements > MAX_TOTAL_ELEMENTS {
                    return Err(error("the model has too many joints"));
                }
                skins.push(load_inverse_binds(&buffers, &skin, joints.len())?);
                skin_descriptions.push(SkinDescription { joints });
                Some(skins.len() - 1)
            }
            _ => {
                warnings.insert("a skin with joints outside the scene is ignored".into());
                None
            }
        };
        loaded_skins.insert(skin.index(), index);
    }

    let mut bounds: Option<Aabb> = None;
    for (index, node) in nodes.iter_mut().enumerate() {
        node.skin = wanted_skins[index]
            .filter(|_| !node.primitives.is_empty())
            .and_then(|s| loaded_skins.get(&s).copied().flatten());
        let palette: Option<Vec<Mat4>> = node.skin.map(|s| {
            skin_descriptions[s]
                .joints
                .iter()
                .zip(&skins[s])
                .map(|(&joint, &inverse_bind)| worlds[joint] * inverse_bind)
                .collect()
        });
        for primitive in &node.primitives {
            let mesh = &meshes[primitive.mesh];
            let placed = match &palette {
                Some(palette) if mesh.joint_count() > 0 => {
                    if mesh.joint_count() > palette.len() {
                        return Err(error("a vertex uses a joint that its skin does not have"));
                    }
                    mesh.skinned_bounds(palette)
                }
                _ => mesh.bounds.transformed(worlds[index]),
            };
            bounds = Some(bounds.map_or(placed, |b| b.union(placed)));
        }
    }
    let (min, max) = bounds.map_or((Vec3::ZERO, Vec3::ZERO), |b| (b.min, b.max));

    let clips = load_clips(
        &buffers,
        &document,
        &node_indices,
        &mut total_elements,
        &mut warnings,
    )?;
    let bounds = [
        finite(min.to_array(), "the model's size")?,
        finite(max.to_array(), "the model's size")?,
    ];

    let mut images = Vec::new();
    let mut image_descriptions = Vec::new();
    for image in document.images() {
        match image.source() {
            gltf::image::Source::View { view, mime_type } => {
                images.push(Some(buffers.view(&view)?.to_vec()));
                image_descriptions.push(ImageDescription {
                    uri: None,
                    mime_type: Some(mime_type.to_string()),
                });
            }
            gltf::image::Source::Uri { uri, mime_type } => {
                images.push(None);
                image_descriptions.push(ImageDescription {
                    uri: Some(uri.to_string()),
                    mime_type: mime_type.map(str::to_string),
                });
            }
        }
    }

    Ok(Model {
        description: Description {
            mesh_count: meshes.len(),
            materials,
            textures: document.textures().map(|t| describe_texture(&t)).collect(),
            images: image_descriptions,
            nodes,
            roots: root_indices,
            skins: skin_descriptions,
            animations: clips
                .iter()
                .map(|c| AnimationDescription {
                    name: c.name.clone(),
                })
                .collect(),
            bounds,
            warnings: warnings.into_iter().collect(),
        },
        skins,
        clips,
        meshes,
        images,
    })
}

#[cfg(test)]
mod tests;
