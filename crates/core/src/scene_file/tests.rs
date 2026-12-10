use super::*;
use crate::animation::Clip;
use crate::material::Material;
use crate::model::{Description as ModelDescription, NodeDescription, PrimitiveDescription};
use glam::Vec3;

/// A scene using a bit of everything.
fn full() -> Value {
    json!({
        "format": "bruin-scene",
        "version": 1,
        "name": "yard",
        "environment": {
            "background": "#102030",
            "sky": { "top": [0, 0.5, 1], "clouds": 2 },
            "sun": { "direction": [0, -2, 0], "intensity": 3, "shadows": false },
            "ambient": { "intensity": 0.25 },
            "fog": { "near": 5, "far": 50 },
            "wind": { "strength": 0 }
        },
        "postProcessing": { "bloom": { "strength": 0.5 }, "vignette": 0.25 },
        "camera": { "position": [0, 5, 10], "target": [0, 0, 0], "fov": 45 },
        "textures": {
            "bumps": { "src": "bumps.png", "filter": "nearest" },
            "paint": { "src": "textures/paint.png", "wrap": ["clamp", "mirror"] }
        },
        "materials": {
            "red": { "color": "#f00", "texture": "paint", "normalTexture": "bumps" }
        },
        "meshes": {
            "ball": { "type": "sphere", "radius": 1 },
            "floor": { "type": "plane", "width": 20, "depth": 20 }
        },
        "models": { "head": "models/head.glb" },
        "entities": [
            { "name": "Floor", "mesh": "floor", "material": "red", "collider": "floor" },
            { "name": "Ball", "mesh": "ball", "position": [0, 3, 0],
              "body": { "shape": { "type": "convexHull", "mesh": "ball" }, "mass": 2 } },
            { "name": "Group", "position": [1, 0, 0], "degrees": [0, 90, 0], "scale": 2,
              "children": [
                  { "name": "Lamp", "position": [0, 0, 1],
                    "light": { "color": "#fff", "range": 4 } },
                  { "name": "Head", "model": "head", "morphs": { "smile": 0.5 },
                    "animation": { "clip": "Nod", "speed": 2 }, "castShadow": false }
              ] }
        ]
    })
}

fn read(value: &Value) -> Result<SceneFile> {
    parse(value.to_string().as_bytes())
}

/// The message from parsing the full scene with one change.
fn broken(change: impl FnOnce(&mut Value)) -> String {
    let mut value = full();
    change(&mut value);
    match read(&value) {
        Ok(_) => panic!("it was accepted"),
        Err(error) => error.to_string(),
    }
}

#[test]
fn describes_what_the_host_has_to_prepare() {
    let file = read(&full()).unwrap();
    let described: Value = serde_json::from_str(&file.description().unwrap()).unwrap();
    assert_eq!(described["meshCount"], 2);
    assert_eq!(described["models"], json!(["models/head.glb"]));
    // How a texture is used decides its color space.
    assert_eq!(
        described["textures"][0],
        json!({ "src": "bumps.png", "filter": "nearest", "wrap": ["repeat", "repeat"],
                "colorSpace": "linear" })
    );
    assert_eq!(described["textures"][1]["colorSpace"], "srgb");
    assert_eq!(described["textures"][1]["wrap"], json!(["clamp", "mirror"]));
    assert_eq!(
        described["materials"][0],
        json!({ "color": "#f00", "texture": 1, "normalTexture": 0 })
    );
    assert_eq!(
        described["postProcessing"],
        json!({ "bloom": { "strength": 0.5 }, "vignette": 0.25 })
    );
    assert_eq!(described["hasCamera"], true);
}

#[test]
fn an_empty_scene_is_allowed() {
    let file = read(&json!({ "format": "bruin-scene", "version": 1 })).unwrap();
    let mut scene = Scene::new();
    let before = scene.environment.background;
    let asset = scene
        .add_scene_asset(Rc::new(file), vec![], vec![], vec![])
        .unwrap();
    let instance = scene.instantiate_scene(asset, None, true).unwrap();
    assert!(instance.nodes.is_empty());
    assert_eq!(scene.environment.background, before);
}

#[test]
fn says_what_is_wrong_and_where() {
    for (bytes, message) in [
        (&b"hello"[..], "not JSON"),
        (b"{}", "format: must be \"bruin-scene\""),
        (
            br#"{"format":"bruin-scene","version":2}"#,
            "version: only version 1",
        ),
        (
            br#"{"format":"bruin-scene","version":1,"entitys":[]}"#,
            "unknown field `entitys`",
        ),
    ] {
        let error = parse(bytes).err().unwrap().to_string();
        assert!(error.contains(message), "{error}");
    }
    type Change = fn(&mut Value);
    let cases: [(Change, &str); 22] = [
        (
            |v| v["entities"][0]["colour"] = json!(1),
            "unknown field `colour`",
        ),
        (
            |v| v["entities"][0]["mesh"] = json!("nope"),
            "entities[0].mesh: there is no mesh \"nope\". There are: \"ball\", \"floor\"",
        ),
        (
            |v| v["entities"][0]["model"] = json!("head"),
            "a mesh or a model, not both",
        ),
        (|v| v["entities"][1]["position"] = json!([0, 1]), "length 2"),
        (
            |v| v["entities"][1]["scale"] = json!("big"),
            "entities[1].scale",
        ),
        (
            |v| v["entities"][2]["rotation"] = json!([0, 0, 0, 1]),
            "degrees or rotation, not both",
        ),
        (
            |v| v["entities"][2]["children"][0]["light"]["range"] = json!(0),
            "entities[2].children[0].light.range: must be above 0",
        ),
        (
            |v| {
                v["entities"][2]["children"][0]["body"] =
                    json!({ "shape": { "type": "sphere", "radius": 1 } })
            },
            "only an entity at the top level",
        ),
        (
            |v| v["entities"][2]["children"][0]["morphs"] = json!({ "a": 1 }),
            "only an entity with a model",
        ),
        (
            |v| v["entities"][1]["body"]["shape"] = json!({ "type": "mesh", "mesh": "ball" }),
            "dynamic body cannot have a mesh shape",
        ),
        (
            |v| v["materials"]["red"]["color"] = json!("red"),
            "materials.red.color: must be a color",
        ),
        (
            |v| v["materials"]["red"]["shiny"] = json!(true),
            "materials.red.shiny: is not a material option",
        ),
        (
            |v| v["materials"]["red"]["texture"] = json!("bumps"),
            "used both as a picture and as data",
        ),
        (
            |v| v["textures"]["bumps"]["colorSpace"] = json!("srgb"),
            "textures.bumps.colorSpace",
        ),
        (
            |v| v["textures"]["paint"]["src"] = json!("https://example.com/a.png"),
            "textures.paint.src",
        ),
        (
            |v| v["models"]["head"] = json!("file:///etc/passwd"),
            "only relative and data: URIs",
        ),
        (
            |v| v["meshes"]["ball"]["segments"] = json!(100000),
            "meshes.ball.segments: must be from 3 to 512",
        ),
        (
            |v| v["meshes"]["ball"] = json!({ "type": "blob" }),
            "unknown variant `blob`",
        ),
        (
            |v| v["environment"]["fog"]["far"] = json!(1),
            "environment.fog.far: must be beyond near",
        ),
        (
            |v| v["environment"]["sun"]["direction"] = json!([0, 0, 0]),
            "must not be zero",
        ),
        (
            |v| v["camera"]["degrees"] = json!([0, 0, 0]),
            "a target or a rotation, not both",
        ),
        (
            |v| v["postProcessing"]["contrast"] = json!(-1),
            "postProcessing.contrast",
        ),
    ];
    for (change, message) in cases {
        let error = broken(change);
        assert!(error.contains(message), "{error}\n  wanted: {message}");
    }
}

#[test]
fn limits_how_deep_and_how_many() {
    let mut deep = json!({});
    for _ in 0..MAX_DEPTH {
        deep = json!({ "children": [deep] });
    }
    let scene = json!({ "format": "bruin-scene", "version": 1, "entities": [deep] });
    assert!(read(&scene)
        .err()
        .unwrap()
        .to_string()
        .contains("too deeply"));
    let many = vec![json!({}); MAX_ENTITIES + 1];
    let scene = json!({ "format": "bruin-scene", "version": 1, "entities": many });
    assert!(read(&scene)
        .err()
        .unwrap()
        .to_string()
        .contains("too many entities"));
}

/// Damaged input must produce `Ok` or `Err`, never a panic.
#[test]
fn never_panics_on_damaged_files() {
    let file = full().to_string().into_bytes();
    for length in 0..file.len() {
        let _ = parse(&file[..length]);
    }
    for position in 0..file.len() {
        for value in [0, b'0', b'9', b'-', b'"', b'[', b'{', b'}', b'e', 0xff] {
            let mut damaged = file.clone();
            damaged[position] = value;
            let _ = parse(&damaged);
        }
    }
}

/// A scene with the full file's meshes, materials and a stand-in model with one
/// morph target and one clip.
fn loaded() -> (Scene, u32, Vec<u32>) {
    let file = read(&full()).unwrap();
    let mut scene = Scene::new();
    let meshes: Vec<u32> = (0..2)
        .map(|i| scene.meshes.insert(file.mesh(i).unwrap().clone()))
        .collect();
    let materials = vec![scene.materials.insert(Material::default())];
    let mut shaped = Geometry::plane(1.0, 1.0);
    let smile = crate::geometry::MorphTarget {
        name: "smile".into(),
        positions: vec![Vec3::Y; 4],
        normals: Vec::new(),
    };
    shaped = shaped.with_morphs(vec![smile], Vec::new()).unwrap();
    let mesh = scene.meshes.insert(shaped);
    let clip = scene.clips.insert(Clip::new("Nod".into(), Vec::new()));
    let description = ModelDescription {
        mesh_count: 1,
        materials: Vec::new(),
        textures: Vec::new(),
        images: Vec::new(),
        nodes: vec![NodeDescription {
            name: "Face".into(),
            translation: [0.0; 3],
            rotation: [0.0, 0.0, 0.0, 1.0],
            scale: [1.0; 3],
            children: Vec::new(),
            primitives: vec![PrimitiveDescription {
                mesh: 0,
                material: 0,
            }],
            skin: None,
            weights: Vec::new(),
        }],
        roots: vec![0],
        skins: Vec::new(),
        animations: Vec::new(),
        bounds: [[0.0; 3]; 2],
        warnings: Vec::new(),
    };
    let model = scene.add_model_asset(&description, vec![mesh], Vec::new(), vec![clip]);
    let skin = scene.materials.insert(Material::default());
    assert!(scene.set_model_materials(model, vec![skin]));
    let asset = scene
        .add_scene_asset(Rc::new(file), meshes.clone(), materials, vec![model])
        .unwrap();
    (scene, asset, meshes)
}

#[test]
fn builds_the_entities_with_physics_models_and_settings() {
    let (mut scene, asset, meshes) = loaded();
    let instance = scene.instantiate_scene(asset, None, true).unwrap();
    scene.update_world_transforms(1.0);
    let [floor, ball, group, lamp, head] = instance.nodes[..] else {
        panic!("{:?}", instance.nodes);
    };
    assert_eq!(instance.roots, [floor, ball, group]);
    // Every file entity, then the model's part under the head.
    assert_eq!(instance.spawned.len(), 6);
    assert_eq!(instance.spawned[0].mesh, Some(meshes[1]));
    assert!(instance.spawned[0].material.is_some());
    assert_eq!(scene.entity(lamp).unwrap().parent(), Some(group));
    let placed = scene.entity(lamp).unwrap().world().w_axis.truncate();
    // Scaled by 2 and turned a quarter about Y: +Z goes to +X.
    assert!(
        placed.abs_diff_eq(Vec3::new(3.0, 0.0, 0.0), 1e-5),
        "{placed}"
    );
    assert_eq!(scene.entity(lamp).unwrap().light.unwrap().range, 4.0);
    assert_eq!(scene.morph(head, "smile").unwrap(), Some(0.5));
    assert!(!scene.entity(head).unwrap().cast_shadow);
    let model = instance.models[0];
    assert_eq!((model.entity, model.model), (head, 0));
    let animator = scene.animator(model.animator.unwrap()).unwrap();
    assert_eq!(animator.current(), Some(0));
    assert!(scene.has_body(ball));

    let bounds = scene.bounds(group).unwrap().unwrap();
    // Half a unit of the shape, in a group scaled by 2.
    assert!((bounds.max.y - 1.0).abs() < 1e-5, "{bounds:?}");
    assert!(scene.bounds(lamp).unwrap().is_none());

    assert_eq!(scene.camera.position, Vec3::new(0.0, 5.0, 10.0));
    assert!(scene.camera.forward().y < 0.0);
    assert!(!scene.environment.sun.cast_shadows);
    assert_eq!(scene.environment.sky.unwrap().clouds, 1.0);
    assert_eq!(scene.environment.fog.unwrap().far, 50.0);
}

#[test]
fn can_be_placed_without_its_settings_and_more_than_once() {
    let (mut scene, asset, _) = loaded();
    let camera = scene.camera.position;
    let first = scene.instantiate_scene(asset, None, false).unwrap();
    let second = scene.instantiate_scene(asset, None, false).unwrap();
    assert_eq!(scene.camera.position, camera);
    assert_ne!(first.nodes, second.nodes);
    // A body cannot have a parent, so this one cannot be hung anywhere, and
    // nothing is left behind.
    let parent = scene.spawn();
    let before = scene.entities.iter().count();
    assert_eq!(
        scene.instantiate_scene(asset, Some(parent), true).err(),
        Some(SceneError::ParentedBody)
    );
    assert_eq!(scene.entities.iter().count(), before);
}

#[test]
fn a_failed_build_leaves_nothing_behind() {
    let (mut scene, asset, meshes) = loaded();
    scene.remove_mesh(meshes[0]).unwrap();
    assert!(scene.instantiate_scene(asset, None, true).is_err());
    assert_eq!(scene.entities.iter().count(), 0);
    assert!(scene.instantiate_scene(999, None, true).is_err());
}

#[test]
fn asks_the_models_for_what_the_file_names() {
    for (change, message) in [
        (
            json!({ "morphs": { "frown": 1 } }),
            "entities[0].morphs: there is no morph target \"frown\"",
        ),
        (
            json!({ "animation": { "clip": "Run" } }),
            "entities[0].animation.clip: there is no animation \"Run\". There are: none",
        ),
    ] {
        let mut entity = change;
        entity["model"] = json!("m");
        let value = json!({ "format": "bruin-scene", "version": 1,
            "models": { "m": "m.glb" }, "entities": [entity] });
        let mut scene = Scene::new();
        let empty = ModelDescription {
            mesh_count: 0,
            materials: Vec::new(),
            textures: Vec::new(),
            images: Vec::new(),
            nodes: Vec::new(),
            roots: Vec::new(),
            skins: Vec::new(),
            animations: Vec::new(),
            bounds: [[0.0; 3]; 2],
            warnings: Vec::new(),
        };
        let model = scene.add_model_asset(&empty, vec![], vec![], vec![]);
        let file = Rc::new(read(&value).unwrap());
        let error = scene
            .add_scene_asset(file, vec![], vec![], vec![model])
            .err()
            .unwrap()
            .to_string();
        assert!(error.contains(message), "{error}");
    }
}

/// A file of one mesh and one material, drawn once.
fn single(mesh: Value, material: Value) -> Value {
    json!({
        "format": "bruin-scene",
        "version": 1,
        "meshes": { "m": mesh },
        "materials": { "p": material },
        "entities": [{ "mesh": "m", "material": "p" }]
    })
}

#[test]
fn meshes_can_be_given_as_their_vertices() {
    let triangle = json!({
        "type": "data",
        "positions": [0, 0, 0, 1, 0, 0, 0, 1, 0],
        "colors": [0.5, 0.5, 0.5, 0.5, 1, 1, 1, 1, 0, 0, 0, 1]
    });
    let file = read(&single(triangle.clone(), json!({}))).unwrap();
    let mesh = file.mesh(0).unwrap();
    assert_eq!(mesh.indices, [0, 1, 2]);
    assert_eq!(mesh.normals[0], Vec3::Z);
    // Colors are sRGB unless said otherwise, and alpha is as it is.
    assert!((mesh.colors[0].x - 0.214).abs() < 1e-3);
    assert_eq!(mesh.colors[0].w, 0.5);
    let mut linear = triangle.clone();
    linear["colorSpace"] = json!("linear");
    let file = read(&single(linear, json!({}))).unwrap();
    assert_eq!(file.mesh(0).unwrap().colors[0].x, 0.5);

    for (field, value, why) in [
        ("positions", json!([]), "meshes.m"),
        ("positions", json!([0, 0]), "meshes.m"),
        (
            "positions",
            json!([1e39, 0, 0, 0, 0, 0, 0, 0, 0]),
            "meshes.m",
        ),
        ("normals", json!([0, 0, 1]), "meshes.m"),
        ("indices", json!([0, 1, 3]), "meshes.m"),
        ("indices", json!([0, 1]), "meshes.m"),
        ("indices", json!([-1, 0, 1]), "invalid"),
        ("colorSpace", json!("p3"), "colorSpace"),
    ] {
        let mut mesh = triangle.clone();
        mesh[field] = value;
        let error = read(&single(mesh, json!({}))).err().expect(field);
        assert!(error.to_string().contains(why), "{field}: {error}");
    }
}

#[test]
fn materials_can_be_water_or_sway() {
    let plane = json!({ "type": "plane" });
    let water = json!({ "water": { "shallow": "#fff", "waveHeight": 0.1 }, "sway": 0.2 });
    assert!(read(&single(plane.clone(), water)).is_ok());
    for (material, why) in [
        (
            json!({ "water": true }),
            "materials.p.water: must be an object",
        ),
        (json!({ "water": { "deep": 7 } }), "materials.p.water.deep"),
        (json!({ "water": { "foam": -1 } }), "materials.p.water.foam"),
        (json!({ "water": { "depth": 1 } }), "is not a water option"),
        (json!({ "sway": "much" }), "materials.p.sway"),
    ] {
        let error = read(&single(plane.clone(), material)).err().expect(why);
        assert!(error.to_string().contains(why), "{error}");
    }
}

// ----- saving -----------------------------------------------------------------

fn state(id: u32) -> Option<TextureState> {
    Some(TextureState {
        nearest: id == 7,
        wrap: if id == 7 {
            ["clamp", "clamp"]
        } else {
            ["repeat", "repeat"]
        },
        srgb: id != 8,
    })
}

fn options(roots: &[u32]) -> ExportOptions<'_> {
    ExportOptions {
        name: Some("Saved"),
        roots,
        texture_folder: "pictures",
        camera: true,
        post_processing: Some(json!({ "vignette": 0.25 })),
        texture: &state,
    }
}

/// A town in small: shared and colored meshes, every sort of material setting,
/// lights, a tree of entities and the settings around them.
fn built() -> Scene {
    let mut scene = Scene::new();
    let mut colored =
        Geometry::prism(&[Vec2::ZERO, Vec2::X, Vec2::new(1.0, 1.0)], 2.0, true, true).unwrap();
    colored.colors = vec![glam::Vec4::new(0.1, 0.2, 0.3, 0.4); colored.positions.len()];
    let colored = scene.meshes.insert(colored);
    let ground = scene.meshes.insert(Geometry::plane(4.0, 4.0));
    let mut paint = Material {
        color: linear_from_srgb(1.0, 0.5, 0.0).extend(0.5),
        transparent: true,
        emissive: linear_from_srgb(0.2, 0.4, 0.8) * 3.0,
        roughness: 0.9,
        sway: 0.1,
        uv_scale: Vec2::new(2.0, 3.0),
        double_sided: true,
        ..Material::default()
    };
    paint.textures[0] = Some(7);
    paint.textures[2] = Some(8);
    paint.textures[4] = Some(7);
    let paint = scene.materials.insert(paint);
    let mut river = Material {
        surface: crate::material::Surface::Water,
        ..Material::default()
    };
    river.water.wave_height = 0.07;
    let river = scene.materials.insert(river);

    let group = scene.spawn();
    scene.entity_mut(group).unwrap().name = "Old Trees!".into();
    for x in 0..2 {
        let tree = scene.spawn();
        scene.set_parent(tree, Some(group)).unwrap();
        scene.set_mesh(tree, Some(colored)).unwrap();
        scene.set_material(tree, Some(paint)).unwrap();
        scene
            .set_position(tree, Vec3::new(x as f32, 0.0, -1.5))
            .unwrap();
        let t = &mut scene.entity_mut(tree).unwrap().transform;
        t.rotation = Quat::from_rotation_y(0.75);
        t.scale = Vec3::new(1.0, 2.0, 1.0);
    }
    let water = scene.spawn();
    scene.set_mesh(water, Some(ground)).unwrap();
    scene.set_material(water, Some(river)).unwrap();
    let entity = scene.entity_mut(water).unwrap();
    (entity.visible, entity.cast_shadow) = (false, false);
    let lamp = scene.spawn();
    scene.entity_mut(lamp).unwrap().light = Some(PointLight {
        color: linear_from_srgb(1.0, 0.75, 0.5),
        intensity: 9.0,
        range: 11.0,
    });
    scene.environment.sky = Some(Sky::default());
    scene.environment.fog = Some(Fog {
        color: Some(Vec3::new(0.5, 0.25, 0.5)),
        near: 55.0,
        far: 150.0,
    });
    scene.environment.sun.intensity = 1.45;
    scene.camera.position = Vec3::new(0.0, 14.0, 11.3);
    scene.camera.look_at(Vec3::ZERO, Vec3::Y);
    scene
}

/// Loads a saved scene into an empty one, standing handles in for textures.
fn reload(text: &str) -> (Scene, SceneInstance) {
    let file = Rc::new(parse(text.as_bytes()).unwrap());
    let mut scene = Scene::new();
    let meshes = (0..)
        .map_while(|i| file.mesh(i).cloned())
        .map(|g| scene.meshes.insert(g))
        .collect();
    let described: Value = serde_json::from_str(&file.description().unwrap()).unwrap();
    let materials = (0..described["materials"].as_array().unwrap().len())
        .map(|_| scene.materials.insert(Material::default()))
        .collect();
    let asset = scene
        .add_scene_asset(file, meshes, materials, vec![])
        .unwrap();
    let instance = scene.instantiate_scene(asset, None, true).unwrap();
    (scene, instance)
}

/// Whether two files say the same, give or take what turning a number to linear
/// light and back, or setting a rotation's length to 1, does to its last digit.
fn alike(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Array(a), Value::Array(b)) => {
            a.len() == b.len() && a.iter().zip(b).all(|(a, b)| alike(a, b))
        }
        (Value::Object(a), Value::Object(b)) => {
            a.len() == b.len() && a.iter().all(|(k, a)| b.get(k).is_some_and(|b| alike(a, b)))
        }
        (Value::Number(a), Value::Number(b)) => a
            .as_f64()
            .zip(b.as_f64())
            .is_some_and(|(a, b)| (a - b).abs() < 1e-4),
        _ => a == b,
    }
}

fn loaded_materials(text: &str) -> Value {
    serde_json::from_str::<Value>(text).unwrap()["materials"].clone()
}

#[test]
fn what_is_saved_loads_as_it_was() {
    let scene = built();
    let saved = scene.export_scene(options(&[])).unwrap();
    assert!(saved.warnings.is_empty());
    assert_eq!(
        saved.textures,
        [
            (7, "pictures/old-trees.png".to_string()),
            (8, "pictures/old-trees-normal.png".to_string())
        ]
    );
    let file: Value = serde_json::from_str(&saved.scene).unwrap();
    assert_eq!(file["name"], "Saved");
    // Assets are named after the entities that draw them, each saved once.
    assert_eq!(
        file["meshes"]
            .as_object()
            .unwrap()
            .keys()
            .collect::<Vec<_>>(),
        ["mesh", "old-trees"]
    );
    assert_eq!(
        file["textures"]["old-trees"],
        json!({ "src": "pictures/old-trees.png", "filter": "nearest", "wrap": "clamp" })
    );
    assert_eq!(
        file["textures"]["old-trees-normal"],
        json!({ "src": "pictures/old-trees-normal.png" })
    );
    let paint = &file["materials"]["old-trees"];
    // Half is no whole number of 255ths, so it stays as numbers.
    assert_eq!(paint["color"], json!([1, 0.5, 0]));
    assert_eq!(
        file["materials"]["material"]["water"]["deep"]
            .as_array()
            .map(Vec::len),
        Some(3)
    );
    assert_eq!(paint["opacity"], 0.5);
    assert_eq!(file["environment"]["sky"]["top"], "#3f7fd9");
    assert_eq!(paint["emissive"].as_array().unwrap().len(), 3);
    assert_eq!(paint["normalTexture"], "old-trees-normal");
    assert_eq!(paint["textureRepeat"], json!([2, 3]));
    assert_eq!(paint["transparent"], Value::Null, "implied by the opacity");
    assert_eq!(file["materials"]["material"]["water"]["waveHeight"], 0.07);
    assert_eq!(file["postProcessing"], json!({ "vignette": 0.25 }));
    assert_eq!(file["entities"].as_array().unwrap().len(), 3);

    let (mut loaded, instance) = reload(&saved.scene);
    assert_eq!(instance.nodes.len(), 5);
    let near = |a: Vec3, b: Vec3| assert!(a.abs_diff_eq(b, 1e-4), "{a} is not {b}");
    let tree = loaded.entity(instance.nodes[2]).unwrap();
    near(tree.transform.position, Vec3::new(1.0, 0.0, -1.5));
    near(tree.transform.scale, Vec3::new(1.0, 2.0, 1.0));
    assert!(tree
        .transform
        .rotation
        .abs_diff_eq(Quat::from_rotation_y(0.75), 1e-4));
    let mesh = loaded.meshes.get(tree.mesh.unwrap()).unwrap();
    assert_eq!(mesh.colors[0], glam::Vec4::new(0.1, 0.2, 0.3, 0.4));
    // Numbers read back exactly, however small.
    let paint = loaded_materials(&saved.scene);
    assert_eq!(paint["old-trees"]["textureRepeat"], json!([2, 3]));
    let fine = [1.0f32 / 276.0, 1.0 / 426.0];
    let mut exact = built();
    let id = exact.materials.handles()[0];
    exact.materials.get_mut(id).unwrap().uv_scale = Vec2::from_array(fine);
    let written = loaded_materials(&exact.export_scene(options(&[])).unwrap().scene);
    let repeat = &written["old-trees"]["textureRepeat"];
    assert_eq!([0, 1].map(|i| repeat[i].as_f64().unwrap() as f32), fine);
    let water = loaded.entity(instance.nodes[3]).unwrap();
    assert!(!water.visible && !water.cast_shadow);
    let light = loaded.entity(instance.nodes[4]).unwrap().light.unwrap();
    near(light.color, linear_from_srgb(1.0, 0.75, 0.5));
    let (was, is) = (scene.environment, loaded.environment);
    near(is.background, was.background);
    near(is.sun.direction, was.sun.direction);
    near(is.ambient.sky, was.ambient.sky);
    near(is.sky.unwrap().horizon, was.sky.unwrap().horizon);
    near(
        is.fog.unwrap().color.unwrap(),
        was.fog.unwrap().color.unwrap(),
    );
    near(loaded.camera.position, scene.camera.position);
    near(loaded.camera.forward(), scene.camera.forward());
    // Saving what was loaded changes nothing but the textures it lacks.
    loaded.update_world_transforms(1.0);
    let again = loaded.export_scene(options(&[])).unwrap();
    let again: Value = serde_json::from_str(&again.scene).unwrap();
    for section in ["entities", "meshes", "environment", "camera"] {
        assert!(
            alike(&again[section], &file[section]),
            "{section} changed: {} from {}",
            again[section],
            file[section]
        );
    }
}

#[test]
fn only_what_is_chosen_is_saved_once() {
    let scene = built();
    let group = scene.find(None, "Old Trees!").unwrap();
    let child = scene.entity(group).unwrap().children()[0];
    let saved = scene.export_scene(options(&[child, group, group])).unwrap();
    let file: Value = serde_json::from_str(&saved.scene).unwrap();
    assert_eq!(file["entities"].as_array().unwrap().len(), 1);
    assert_eq!(file["entities"][0]["children"].as_array().unwrap().len(), 2);
    assert!(file["materials"]["material"].is_null());
}

#[test]
fn saving_says_what_it_cannot_do() {
    let mut scene = built();
    let refused = |scene: &Scene, options: ExportOptions| {
        scene.export_scene(options).unwrap_err().to_string()
    };
    assert!(refused(&scene, options(&[999])).contains("does not exist"));
    for folder in ["/root", "a b", "x\\y"] {
        let options = ExportOptions {
            texture_folder: folder,
            ..options(&[])
        };
        assert!(refused(&scene, options).contains("plain relative path"));
    }
    let group = scene.find(None, "Old Trees!").unwrap();
    scene
        .set_collider(group, scene.meshes.handles().first().copied())
        .unwrap();
    let saved = scene.export_scene(options(&[])).unwrap();
    assert!(saved.warnings[0].contains("physics is not saved: 1"));

    let material = scene.materials.handles()[0];
    scene.materials.get_mut(material).unwrap().surface = crate::material::Surface::Terrain;
    assert!(refused(&scene, options(&[])).contains("terrain"));

    let mut morphing = Scene::new();
    let plane = Geometry::plane(1.0, 1.0);
    let target = crate::geometry::MorphTarget {
        name: "a".into(),
        positions: vec![Vec3::Y; plane.positions.len()],
        normals: Vec::new(),
    };
    let mesh = morphing
        .meshes
        .insert(plane.with_morphs(vec![target], Vec::new()).unwrap());
    let face = morphing.spawn();
    morphing.set_mesh(face, Some(mesh)).unwrap();
    assert!(refused(&morphing, options(&[])).contains("morphing mesh"));
}
