//! A mesh on the GPU.

use crate::ffi::*;
use crate::texture::{self, NEAREST};
use bruin_core::geometry::{Geometry, MorphTarget};

/// Must match `mesh.sh`, as for the morph textures.
const MORPH_TEXTURE_WIDTH: u32 = 1024;

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct Vertex {
    position: [f32; 3],
    normal: [f32; 3],
    uv: [f32; 2],
    color: [f32; 4],
    joints: [i16; 4],
    weights: [f32; 4],
}

pub struct GpuMesh {
    pub vertices: VertexBuffer,
    pub indices: IndexBuffer,
    /// What each morph target adds, one layer of a texture array each.
    pub morphs: Option<Texture>,
    pub index_count: u32,
}

/// The layout of a vertex whose attributes are `(attribute, count, type, is an
/// integer)` in order.
pub fn layout(
    attributes: &[(bgfx_attrib_t, u8, bgfx_attrib_type_t, bool)],
) -> bgfx_vertex_layout_t {
    // SAFETY: bgfx fills the layout in.
    unsafe {
        let mut layout: bgfx_vertex_layout_t = std::mem::zeroed();
        bgfx_vertex_layout_begin(&mut layout, BGFX_RENDERER_TYPE_NOOP);
        for &(attribute, count, kind, as_int) in attributes {
            bgfx_vertex_layout_add(&mut layout, attribute, count, kind, false, as_int);
        }
        bgfx_vertex_layout_end(&mut layout);
        layout
    }
}

impl GpuMesh {
    pub fn new(geometry: &Geometry) -> Option<Self> {
        let float = BGFX_ATTRIB_TYPE_FLOAT;
        let layout = layout(&[
            (BGFX_ATTRIB_POSITION, 3, float, false),
            (BGFX_ATTRIB_NORMAL, 3, float, false),
            (BGFX_ATTRIB_TEXCOORD0, 2, float, false),
            (BGFX_ATTRIB_COLOR0, 4, float, false),
            (BGFX_ATTRIB_INDICES, 4, BGFX_ATTRIB_TYPE_INT16, true),
            (BGFX_ATTRIB_WEIGHT, 4, float, false),
        ]);
        let vertices: Vec<Vertex> = geometry
            .interleaved()
            .as_chunks::<8>()
            .0
            .iter()
            .enumerate()
            .map(|(i, &[x, y, z, nx, ny, nz, u, v])| Vertex {
                position: [x, y, z],
                normal: [nx, ny, nz],
                uv: [u, v],
                color: geometry.colors.get(i).map_or([1.0; 4], |c| c.to_array()),
                joints: geometry
                    .joints
                    .get(i)
                    .map_or([0; 4], |j| j.map(|j| j as i16)),
                weights: geometry.weights.get(i).copied().unwrap_or_default(),
            })
            .collect();
        if vertices.is_empty() || geometry.indices.is_empty() {
            return None;
        }
        // SAFETY: the data matches the layout and the index type.
        let (vertex_buffer, index_buffer) = unsafe {
            (
                bgfx_create_vertex_buffer(memory(&vertices), &layout, 0),
                bgfx_create_index_buffer(memory(&geometry.indices), K_BUFFER_INDEX32 as u16),
            )
        };
        let (vertices, indices) = (VertexBuffer(vertex_buffer), IndexBuffer(index_buffer));
        if vertices.0.idx == NONE || indices.0.idx == NONE {
            return None;
        }
        // If this fails (a mesh too large for the device), it is drawn unmorphed.
        let morphs = (!geometry.morphs.is_empty())
            .then(|| {
                let layers: Vec<Vec<f32>> = geometry.morphs.iter().map(morph_texels).collect();
                morph_texture(geometry.positions.len() * 2, &layers)
            })
            .flatten();
        Some(Self {
            vertices,
            indices,
            morphs,
            index_count: geometry.indices.len() as u32,
        })
    }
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
/// It always has at least two, since bgfx makes a single layer a plain texture,
/// which the shader's array sampler cannot read.
pub fn morph_texture(texels: usize, layers: &[Vec<f32>]) -> Option<Texture> {
    let rows = (texels as u32).div_ceil(MORPH_TEXTURE_WIDTH);
    let count = layers.len().max(2);
    // SAFETY: the capabilities are set while bgfx runs.
    let limits = unsafe { (*bgfx_get_caps()).limits };
    if rows > limits.maxTextureSize || count as u32 > limits.maxTextureLayers {
        return None;
    }
    let layer = (rows * MORPH_TEXTURE_WIDTH * 4) as usize;
    let mut data = vec![0.0f32; layer * count];
    for (values, into) in layers.iter().zip(data.chunks_exact_mut(layer)) {
        let length = values.len().min(layer);
        into[..length].copy_from_slice(&values[..length]);
    }
    texture::create(
        MORPH_TEXTURE_WIDTH,
        rows,
        false,
        count as u16,
        BGFX_TEXTURE_FORMAT_RGBA32F,
        NEAREST,
        memory(&data),
    )
}
