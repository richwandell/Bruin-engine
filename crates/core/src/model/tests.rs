use super::*;
use serde_json::{json, Value};

const F32: u32 = 5126;
const U16: u32 = 5123;
const U8: u32 = 5121;

fn bytes(floats: &[f32]) -> Vec<u8> {
    floats.iter().flat_map(|f| f.to_le_bytes()).collect()
}

fn shorts(values: &[u16]) -> Vec<u8> {
    values.iter().flat_map(|v| v.to_le_bytes()).collect()
}

/// Packs JSON and a binary chunk into a `.glb`.
fn glb(document: &Value, bin: &[u8]) -> Vec<u8> {
    let mut json = document.to_string().into_bytes();
    json.resize(json.len().next_multiple_of(4), b' ');
    let mut bin = bin.to_vec();
    bin.resize(bin.len().next_multiple_of(4), 0);
    let total = 12 + 8 + json.len() + 8 + bin.len();

    let mut out = b"glTF".to_vec();
    out.extend(2u32.to_le_bytes());
    out.extend((total as u32).to_le_bytes());
    out.extend((json.len() as u32).to_le_bytes());
    out.extend(b"JSON");
    out.extend(json);
    out.extend((bin.len() as u32).to_le_bytes());
    out.extend(b"BIN\0");
    out.extend(bin);
    out
}

const TRIANGLE: [f32; 9] = [0., 0., 0., 1., 0., 0., 0., 1., 0.];

/// One indexed triangle on one node.
fn triangle() -> (Value, Vec<u8>) {
    let mut bin = bytes(&TRIANGLE);
    bin.extend(shorts(&[0, 1, 2]));
    let document = json!({
        "asset": { "version": "2.0" },
        "scene": 0,
        "scenes": [{ "nodes": [0] }],
        "nodes": [{ "name": "tri", "mesh": 0 }],
        "meshes": [{ "primitives": [{ "attributes": { "POSITION": 0 }, "indices": 1 }] }],
        "buffers": [{ "byteLength": 42 }],
        "bufferViews": [
            { "buffer": 0, "byteOffset": 0, "byteLength": 36 },
            { "buffer": 0, "byteOffset": 36, "byteLength": 6 }
        ],
        "accessors": [
            { "bufferView": 0, "componentType": F32, "count": 3, "type": "VEC3",
              "min": [0, 0, 0], "max": [1, 1, 0] },
            { "bufferView": 1, "componentType": U16, "count": 3, "type": "SCALAR" }
        ]
    });
    (document, bin)
}

/// Applies `change` to the triangle and returns the resulting error message.
fn broken(change: impl FnOnce(&mut Value)) -> String {
    let (mut document, bin) = triangle();
    change(&mut document);
    load(&glb(&document, &bin), &[]).unwrap_err().to_string()
}

#[test]
fn loads_a_binary_model() {
    let (document, bin) = triangle();
    let model = load(&glb(&document, &bin), &[]).unwrap();
    let d = &model.description;
    assert_eq!(model.meshes.len(), 1);
    assert_eq!(model.meshes[0].indices, vec![0, 1, 2]);
    assert_eq!(model.meshes[0].normals, vec![Vec3::Z; 3]);
    assert_eq!(d.roots, vec![0]);
    assert_eq!(d.nodes[0].name, "tri");
    assert_eq!(d.bounds, [[0., 0., 0.], [1., 1., 0.]]);
    assert!(d.warnings.is_empty(), "{:?}", d.warnings);
    // The specification's default material is fully metallic and rough.
    assert_eq!(d.materials.len(), 1);
    assert_eq!(
        (d.materials[0].metallic, d.materials[0].roughness),
        (1., 1.)
    );
}

#[test]
fn loads_json_with_external_buffers() {
    let (mut document, bin) = triangle();
    document["buffers"][0]["uri"] = json!("data.bin");
    let file = document.to_string().into_bytes();
    assert_eq!(buffer_uris(&file).unwrap(), vec!["data.bin"]);
    assert_eq!(
        load(&file, std::slice::from_ref(&bin))
            .unwrap()
            .meshes
            .len(),
        1
    );
    assert!(load(&file, &[])
        .unwrap_err()
        .to_string()
        .contains("data.bin"));
    let short = load(&file, &[bin[..20].to_vec()]).unwrap_err();
    assert!(short.to_string().contains("shorter"), "{short}");
}

#[test]
fn builds_the_node_tree_with_matrices_and_bounds() {
    let (mut document, bin) = triangle();
    // Parent: translate by (10, 0, 0). Child: matrix that mirrors X, scales by 2.
    document["nodes"] = json!([
        { "name": "parent", "translation": [10, 0, 0], "children": [1] },
        { "name": "child", "mesh": 0,
          "matrix": [-2, 0, 0, 0,  0, 2, 0, 0,  0, 0, 2, 0,  0, 5, 0, 1] },
        { "name": "unused", "mesh": 0 }
    ]);
    let model = load(&glb(&document, &bin), &[]).unwrap();
    let d = &model.description;
    assert_eq!(d.nodes.len(), 2, "nodes outside the scene are skipped");
    assert_eq!(d.nodes[0].children, vec![1]);
    let child = &d.nodes[1];
    assert_eq!(child.translation, [0., 5., 0.]);
    assert_eq!(child.scale, [-2., 2., 2.]);
    assert_eq!(child.rotation, [0., 0., 0., 1.]);
    assert_eq!(d.bounds, [[8., 5., 0.], [10., 7., 0.]]);
}

#[test]
fn shares_meshes_and_materials_between_nodes() {
    let (mut document, bin) = triangle();
    document["scenes"][0]["nodes"] = json!([0, 1]);
    document["nodes"] = json!([{ "mesh": 0 }, { "mesh": 0 }]);
    let model = load(&glb(&document, &bin), &[]).unwrap();
    assert_eq!(model.meshes.len(), 1);
    assert_eq!(model.description.materials.len(), 1);
    assert_eq!(model.description.nodes[1].primitives[0].mesh, 0);
}

#[test]
fn reads_interleaved_normalized_and_colored_vertices() {
    // Per vertex: position (12 bytes), uv as u16 (4), color as 4 × u8 (4).
    let mut bin = Vec::new();
    for (i, p) in TRIANGLE.chunks(3).enumerate() {
        bin.extend(bytes(p));
        bin.extend(shorts(&[65535, 0]));
        bin.extend([255, 0, (i * 51) as u8, 255]);
    }
    let (mut document, _) = triangle();
    document["buffers"][0]["byteLength"] = json!(60);
    document["bufferViews"] = json!([{ "buffer": 0, "byteLength": 60, "byteStride": 20 }]);
    document["meshes"][0]["primitives"][0] = json!({
        "attributes": { "POSITION": 0, "TEXCOORD_0": 1, "COLOR_0": 2, "_CUSTOM": 0 }
    });
    document["accessors"] = json!([
        { "bufferView": 0, "componentType": F32, "count": 3, "type": "VEC3",
          "min": [0, 0, 0], "max": [1, 1, 0] },
        { "bufferView": 0, "byteOffset": 12, "componentType": U16, "normalized": true,
          "count": 3, "type": "VEC2" },
        { "bufferView": 0, "byteOffset": 16, "componentType": U8, "normalized": true,
          "count": 3, "type": "VEC4" }
    ]);
    let model = load(&glb(&document, &bin), &[]).unwrap();
    let mesh = &model.meshes[0];
    assert_eq!(mesh.positions[1], Vec3::X);
    assert_eq!(mesh.uvs[2].to_array(), [1., 0.]);
    assert_eq!(mesh.colors[2].to_array(), [1., 0., 0.4, 1.]);
}

#[test]
fn applies_sparse_overrides() {
    let (mut document, mut bin) = triangle();
    bin.resize(44, 0);
    bin.extend(shorts(&[1, 0])); // sparse index 1, plus padding
    bin.extend(bytes(&[7., 0., 0.]));
    document["buffers"][0]["byteLength"] = json!(60);
    document["bufferViews"].as_array_mut().unwrap().extend([
        json!({ "buffer": 0, "byteOffset": 44, "byteLength": 2 }),
        json!({ "buffer": 0, "byteOffset": 48, "byteLength": 12 }),
    ]);
    document["accessors"][0]["sparse"] = json!({
        "count": 1,
        "indices": { "bufferView": 2, "componentType": U16 },
        "values": { "bufferView": 3 }
    });
    let model = load(&glb(&document, &bin), &[]).unwrap();
    assert_eq!(model.meshes[0].positions[1], Vec3::new(7., 0., 0.));
    assert_eq!(model.meshes[0].positions[2], Vec3::Y);

    bin[44] = 3; // out of range
    let error = load(&glb(&document, &bin), &[]).unwrap_err();
    assert!(error.to_string().contains("sparse index"), "{error}");
}

#[test]
fn converts_strips_and_fans() {
    use gltf::mesh::Mode;
    let strip = triangle_list(Mode::TriangleStrip, vec![0, 1, 2, 3]).unwrap();
    assert_eq!(strip, vec![0, 1, 2, 1, 3, 2]);
    let fan = triangle_list(Mode::TriangleFan, vec![0, 1, 2, 3]).unwrap();
    assert_eq!(fan, vec![1, 2, 0, 2, 3, 0]);
    assert_eq!(triangle_list(Mode::TriangleStrip, vec![0, 1]), Some(vec![]));
    assert_eq!(triangle_list(Mode::Lines, vec![0, 1]), None);
}

#[test]
fn describes_materials_textures_and_images() {
    let (mut document, mut bin) = triangle();
    bin.resize(44, 0);
    bin.extend([1, 2, 3, 4]); // stands in for an encoded image
    document["buffers"][0]["byteLength"] = json!(48);
    document["bufferViews"]
        .as_array_mut()
        .unwrap()
        .push(json!({ "buffer": 0, "byteOffset": 44, "byteLength": 4 }));
    document["images"] = json!([
        { "bufferView": 2, "mimeType": "image/png" },
        { "uri": "wood.png" }
    ]);
    document["samplers"] = json!([{ "magFilter": 9728, "wrapS": 33071, "wrapT": 33648 }]);
    document["textures"] = json!([{ "source": 0, "sampler": 0 }, { "source": 1 }]);
    document["materials"] = json!([{
        "pbrMetallicRoughness": {
            "baseColorFactor": [1, 0.2158605, 0, 0.5],
            "metallicFactor": 0.25,
            "baseColorTexture": { "index": 0 }
        },
        "normalTexture": { "index": 1, "scale": 0.5 },
        "occlusionTexture": { "index": 1, "texCoord": 1 },
        "emissiveFactor": [1, 1, 1],
        "alphaMode": "MASK",
        "doubleSided": true,
        "extensions": {
            "KHR_materials_unlit": {},
            "KHR_materials_emissive_strength": { "emissiveStrength": 4 }
        }
    }]);
    document["extensionsUsed"] = json!([
        "KHR_materials_unlit",
        "KHR_materials_emissive_strength",
        "KHR_texture_transform"
    ]);
    document["meshes"][0]["primitives"][0]["material"] = json!(0);

    let model = load(&glb(&document, &bin), &[]).unwrap();
    let d = &model.description;
    let m = &d.materials[0];
    assert!((m.color[1] - 0.502).abs() < 0.002, "{:?}", m.color);
    // Masked materials keep the factor's alpha for the cut-off test.
    assert_eq!(
        (m.opacity, m.alpha_cutoff, m.transparent),
        (0.5, 0.5, false)
    );
    assert_eq!((m.metallic, m.roughness), (0.25, 1.0));
    assert_eq!((m.base_color_texture, m.normal_texture), (Some(0), Some(1)));
    assert_eq!((m.normal_scale, m.occlusion_texture), (0.5, None));
    assert_eq!(m.emissive_intensity, 4.0);
    assert!(m.unlit && m.double_sided);
    assert_eq!(d.textures[0].wrap_s, Wrap::Clamp);
    assert_eq!(d.textures[0].wrap_t, Wrap::Mirror);
    assert!(d.textures[0].nearest && !d.textures[1].nearest);
    assert_eq!(model.images, vec![Some(vec![1, 2, 3, 4]), None]);
    assert_eq!(d.images[1].uri.as_deref(), Some("wood.png"));
    assert_eq!(d.warnings.len(), 2, "{:?}", d.warnings);
    // The host reads this as JSON.
    let json = serde_json::to_value(d).unwrap();
    assert_eq!(json["materials"][0]["baseColorTexture"], json!(0));
    assert_eq!(json["textures"][0]["wrapT"], json!("mirror"));
}

#[test]
fn rejects_broken_files_with_messages() {
    let cases = [
        (
            broken(|d| d["extensionsRequired"] = json!(["KHR_draco_mesh_compression"])),
            "KHR_draco",
        ),
        (
            broken(|d| d["meshes"][0]["primitives"][0]["attributes"]["POSITION"] = json!(9)),
            "POSITION",
        ),
        (
            broken(|d| d["meshes"][0]["primitives"][0]["indices"] = json!(9)),
            "indices",
        ),
        (
            broken(|d| d["accessors"][0]["count"] = json!(4)),
            "exceeds its bufferView",
        ),
        (
            broken(|d| d["accessors"][0]["count"] = json!(u64::MAX)),
            "too large",
        ),
        (
            broken(|d| d["accessors"][0]["byteOffset"] = json!(u64::MAX)),
            "exceeds",
        ),
        (
            broken(|d| d["bufferViews"][0]["byteLength"] = json!(999)),
            "exceeds its buffer",
        ),
        (
            broken(|d| d["bufferViews"][0]["byteStride"] = json!(4)),
            "stride",
        ),
        (
            broken(|d| d["buffers"][0]["byteLength"] = json!(999)),
            "shorter",
        ),
        (
            broken(|d| d["accessors"][0]["componentType"] = json!(U16)),
            "POSITION",
        ),
        (
            broken(|d| d["accessors"][1]["componentType"] = json!(F32)),
            "indices",
        ),
        (broken(|d| d["images"] = json!([{}])), "image"),
        (
            broken(|d| d["nodes"][0]["children"] = json!([0])),
            "not a tree",
        ),
        (
            broken(|d| d["nodes"][0]["translation"] = json!([1e39, 0, 0])),
            "not finite",
        ),
    ];
    for (message, expected) in cases {
        assert!(
            message.contains(expected),
            "expected {expected:?} in {message:?}"
        );
    }
    assert!(load(b"<!doctype html>", &[]).is_err());
    assert!(load(b"", &[]).is_err());
    assert!(load(b"glTF\x02\0\0\0\x01\0\0\0", &[]).is_err());
}

/// The triangle skinned to two joints, with one animation moving the second.
fn rigged() -> (Value, Vec<u8>) {
    let (mut document, mut bin) = triangle();
    bin.resize(44, 0);
    // 44: joints. Vertex 2 follows joint 1; unused influences hold junk.
    bin.extend([0, 9, 9, 9, 0, 9, 9, 9, 1, 9, 9, 9]);
    // 56: weights.
    for _ in 0..3 {
        bin.extend(bytes(&[2., 0., 0., 0.]));
    }
    // 104: inverse bind matrices; the second joint binds 1 unit up.
    bin.extend(bytes(&Mat4::IDENTITY.to_cols_array()));
    bin.extend(bytes(
        &Mat4::from_translation(Vec3::new(0., -1., 0.)).to_cols_array(),
    ));
    // 232: key times, then 240: translations.
    bin.extend(bytes(&[0., 2.]));
    bin.extend(bytes(&[0., 1., 0., 4., 1., 0.]));

    document["buffers"][0]["byteLength"] = json!(264);
    document["bufferViews"].as_array_mut().unwrap().extend(
        [(44, 12), (56, 48), (104, 128), (232, 8), (240, 24)].map(
            |(offset, length)| json!({ "buffer": 0, "byteOffset": offset, "byteLength": length }),
        ),
    );
    document["accessors"].as_array_mut().unwrap().extend([
        json!({ "bufferView": 2, "componentType": U8, "count": 3, "type": "VEC4" }),
        json!({ "bufferView": 3, "componentType": F32, "count": 3, "type": "VEC4" }),
        json!({ "bufferView": 4, "componentType": F32, "count": 2, "type": "MAT4" }),
        json!({ "bufferView": 5, "componentType": F32, "count": 2, "type": "SCALAR" }),
        json!({ "bufferView": 6, "componentType": F32, "count": 2, "type": "VEC3" }),
    ]);
    document["meshes"][0]["primitives"][0]["attributes"] =
        json!({ "POSITION": 0, "JOINTS_0": 2, "WEIGHTS_0": 3 });
    // The mesh node's own translation must not affect a skinned mesh.
    document["nodes"] = json!([
        { "mesh": 0, "skin": 0, "translation": [100, 0, 0] },
        { "name": "root", "children": [2] },
        { "name": "tip", "translation": [0, 1, 0] }
    ]);
    document["scenes"][0]["nodes"] = json!([0, 1]);
    document["skins"] = json!([{ "joints": [1, 2], "inverseBindMatrices": 4 }]);
    document["animations"] = json!([{
        "name": "slide",
        "samplers": [{ "input": 5, "output": 6 }],
        "channels": [
            { "sampler": 0, "target": { "node": 2, "path": "translation" } },
            { "sampler": 0, "target": { "node": 99, "path": "translation" } },
            { "sampler": 0, "target": { "node": 2, "path": "pointer" } }
        ]
    }]);
    (document, bin)
}

#[test]
fn loads_skins_and_animations() {
    let (document, bin) = rigged();
    let model = load(&glb(&document, &bin), &[]).unwrap();
    let d = &model.description;
    assert!(d.warnings.is_empty(), "{:?}", d.warnings);
    assert_eq!(d.nodes[0].skin, Some(0));
    assert_eq!(d.skins[0].joints, vec![1, 2]);
    assert_eq!(model.skins[0].len(), 2);
    let mesh = &model.meshes[0];
    assert_eq!(mesh.joints[2], [1, 0, 0, 0]);
    assert_eq!(mesh.weights[2], [1., 0., 0., 0.]);
    assert_eq!(mesh.joint_count(), 2);
    // Bounds come from the pose, not from the mesh node.
    assert_eq!(d.bounds, [[0., 0., 0.], [1., 1., 0.]]);

    assert_eq!(d.animations[0].name, "slide");
    let clip = &model.clips[0];
    assert_eq!((clip.duration, clip.channels.len()), (2.0, 1));
    assert_eq!(clip.channels[0].node, 2);
    assert_eq!(clip.channels[0].sample(1.0).x, 2.0);
}

#[test]
fn names_clips_uniquely_and_reads_integer_rotations() {
    let (mut document, mut bin) = rigged();
    bin.extend(
        [0i16, 0, 0, 32767, 0, -32767, 0, 0]
            .iter()
            .flat_map(|v| v.to_le_bytes()),
    );
    document["buffers"][0]["byteLength"] = json!(280);
    document["bufferViews"]
        .as_array_mut()
        .unwrap()
        .push(json!({ "buffer": 0, "byteOffset": 264, "byteLength": 16 }));
    document["accessors"].as_array_mut().unwrap().push(
        json!({ "bufferView": 7, "componentType": 5122, "normalized": true,
                "count": 2, "type": "VEC4" }),
    );
    let turn = json!({
        "samplers": [{ "input": 5, "output": 7, "interpolation": "STEP" }],
        "channels": [{ "sampler": 0, "target": { "node": 1, "path": "rotation" } }]
    });
    let animations = document["animations"].as_array_mut().unwrap();
    for name in ["slide", ""] {
        let mut copy = turn.clone();
        copy["name"] = json!(name);
        animations.push(copy);
    }
    let model = load(&glb(&document, &bin), &[]).unwrap();
    let names: Vec<_> = model.clips.iter().map(|c| c.name.as_str()).collect();
    assert_eq!(names, ["slide", "slide (2)", "Animation 3"]);
    assert_eq!(model.clips[1].channels[0].sample(2.0).y, -1.0);
}

#[test]
fn rejects_broken_rigs() {
    let broken = |change: &dyn Fn(&mut Value)| {
        let (mut document, bin) = rigged();
        change(&mut document);
        load(&glb(&document, &bin), &[]).unwrap_err().to_string()
    };
    let cases = [
        (
            broken(&|d| d["skins"][0]["joints"] = json!([1])),
            "does not have",
        ),
        (
            broken(&|d| d["accessors"][4]["count"] = json!(1)),
            "inverse bind",
        ),
        (
            broken(&|d| d["accessors"][2]["componentType"] = json!(F32)),
            "JOINTS_0",
        ),
        (
            broken(&|d| d["accessors"][2]["count"] = json!(2)),
            "counts differ",
        ),
        (
            broken(&|d| d["accessors"][6]["count"] = json!(1)),
            "keyframes",
        ),
        (
            broken(&|d| d["accessors"][5]["type"] = json!("VEC2")),
            "times",
        ),
        (
            broken(&|d| d["skins"][0]["joints"] = json!([1, 50])),
            "joints",
        ),
        (
            broken(&|d| d["animations"][0]["channels"][0]["sampler"] = json!(7)),
            "sampler",
        ),
    ];
    for (message, expected) in cases {
        assert!(
            message.contains(expected),
            "expected {expected:?} in {message:?}"
        );
    }
}

#[test]
fn ignores_skins_whose_joints_are_outside_the_scene() {
    let (mut document, bin) = rigged();
    document["scenes"][0]["nodes"] = json!([0]);
    let model = load(&glb(&document, &bin), &[]).unwrap();
    assert_eq!(model.description.nodes[0].skin, None);
    assert!(model.clips.is_empty());
    assert_eq!(model.description.warnings.len(), 1);
}

/// The triangle with two morph targets: one named and given every vertex, one
/// that changes a single vertex through a sparse accessor.
fn shaped() -> (Value, Vec<u8>) {
    let (mut document, mut bin) = triangle();
    bin.resize(44, 0);
    // 44: how the first target moves each vertex, then its normals.
    bin.extend(bytes(&[0., 0., 1., 0., 0., 1., 0., 0., 1.]));
    bin.extend(bytes(&[0.; 9]));
    // 116: the second target's one index, then at 120 its movement.
    bin.extend(shorts(&[2, 0]));
    bin.extend(bytes(&[0., 3., 0.]));
    document["buffers"][0]["byteLength"] = json!(132);
    document["bufferViews"].as_array_mut().unwrap().extend(
        [(44, 36), (80, 36), (116, 2), (120, 12)].map(
            |(offset, length)| json!({ "buffer": 0, "byteOffset": offset, "byteLength": length }),
        ),
    );
    document["accessors"].as_array_mut().unwrap().extend([
        json!({ "bufferView": 2, "componentType": F32, "count": 3, "type": "VEC3" }),
        json!({ "bufferView": 3, "componentType": F32, "count": 3, "type": "VEC3" }),
        json!({ "componentType": F32, "count": 3, "type": "VEC3", "sparse": {
            "count": 1,
            "indices": { "bufferView": 4, "componentType": U16 },
            "values": { "bufferView": 5 }
        } }),
    ]);
    document["meshes"][0] = json!({
        "primitives": [{
            "attributes": { "POSITION": 0 },
            "indices": 1,
            "targets": [{ "POSITION": 2, "NORMAL": 3 }, { "POSITION": 4 }]
        }],
        "weights": [0.25, 0.0],
        "extras": { "targetNames": ["jawOpen"] }
    });
    (document, bin)
}

#[test]
fn loads_morph_targets() {
    let (document, bin) = shaped();
    let model = load(&glb(&document, &bin), &[]).unwrap();
    assert!(model.description.warnings.is_empty());
    // Without normals in the primitive, the mesh gets face normals and its
    // vertices are split, targets and all.
    let mesh = &model.meshes[0];
    assert_eq!(mesh.morph_defaults, vec![0.25, 0.0]);
    let names: Vec<_> = mesh.morphs.iter().map(|t| t.name.as_str()).collect();
    assert_eq!(names, ["jawOpen", "1"]);
    assert_eq!(mesh.morphs[0].positions, vec![Vec3::Z; 3]);
    assert_eq!(mesh.morphs[1].positions[0], Vec3::ZERO);
    assert_eq!(mesh.morphs[1].positions[2], Vec3::new(0., 3., 0.));
    assert!(mesh.morphs[0].normals.is_empty());
    assert!(model.description.nodes[0].weights.is_empty());

    // With normals, the targets keep theirs, and a node may set other weights.
    let (mut document, bin) = shaped();
    document["meshes"][0]["primitives"][0]["attributes"]["NORMAL"] = json!(3);
    document["nodes"][0]["weights"] = json!([1.0, 0.5]);
    let model = load(&glb(&document, &bin), &[]).unwrap();
    assert_eq!(model.meshes[0].morphs[0].normals.len(), 3);
    assert_eq!(model.description.nodes[0].weights, vec![1.0, 0.5]);
}

#[test]
fn rejects_broken_morph_targets() {
    let broken = |change: fn(&mut Value)| {
        let (mut document, bin) = shaped();
        change(&mut document);
        load(&glb(&document, &bin), &[]).unwrap_err().to_string()
    };
    let target = |d: &mut Value| d["accessors"][2]["count"] = json!(2);
    assert!(broken(target).contains("counts differ"));
    let kind = |d: &mut Value| d["accessors"][2]["type"] = json!("VEC2");
    assert!(broken(kind).contains("wrong type"));
    let index =
        |d: &mut Value| d["meshes"][0]["primitives"][0]["targets"][0]["POSITION"] = json!(99);
    assert!(broken(index).contains("out of range"));
    let many = |d: &mut Value| {
        let one = d["meshes"][0]["primitives"][0]["targets"][1].clone();
        d["meshes"][0]["primitives"][0]["targets"] = json!(vec![one; 257]);
    };
    assert!(broken(many).contains("too many morph targets"));
}

/// Damaged input must produce `Ok` or `Err`, never a panic.
#[test]
fn never_panics_on_damaged_files() {
    for (document, bin) in [triangle(), rigged(), shaped()] {
        damage(document, bin);
    }
}

fn damage(document: Value, bin: Vec<u8>) {
    let file = glb(&document, &bin);
    for length in 0..file.len() {
        let _ = load(&file[..length], &[]);
    }
    for position in 0..file.len() {
        for value in [0, 1, 9, b'9', b'-', 0x7f, 0xff] {
            let mut damaged = file.clone();
            damaged[position] = value;
            let _ = load(&damaged, &[]);
        }
    }
    // Hostile numbers in every numeric field.
    fn numbers(value: &mut Value, target: &mut usize, replacement: &Value) -> bool {
        match value {
            Value::Number(_) if *target == 0 => {
                *value = replacement.clone();
                true
            }
            Value::Number(_) => {
                *target -= 1;
                false
            }
            Value::Array(a) => a.iter_mut().any(|v| numbers(v, target, replacement)),
            Value::Object(o) => o.values_mut().any(|v| numbers(v, target, replacement)),
            _ => false,
        }
    }
    for replacement in [
        json!(0),
        json!(1),
        json!(1000),
        json!(u32::MAX),
        json!(u64::MAX),
        json!(-1),
        json!(1e300),
    ] {
        for n in 0.. {
            let mut mutated = document.clone();
            let mut target = n;
            if !numbers(&mut mutated, &mut target, &replacement) {
                break;
            }
            let _ = load(&glb(&mutated, &bin), &[]);
        }
    }
}

#[test]
fn only_relative_and_data_references_are_followed() {
    for fine in [
        "tree.bin",
        "textures/a b.png",
        "../up.png",
        "/rooted.bin",
        "DATA:image/png;base64,AA==",
    ] {
        assert!(check_uri(fine).is_ok(), "{fine}");
    }
    for bad in [
        "http://example.com/a.bin",
        "https:a",
        "file:///etc/passwd",
        "C:\\a.bin",
        "javascript:alert(1)",
        "//example.com/a",
        "\\\\server\\share",
        "/\\example.com",
    ] {
        assert!(check_uri(bad).is_err(), "{bad}");
    }
}
