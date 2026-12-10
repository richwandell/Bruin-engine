use super::*;

use crate::geometry::{Geometry, MorphTarget};
use serde_json::{json, Value};
use std::f32::consts::FRAC_PI_2;

/// A head matrix turned by `angle` about an axis, as the tracker gives it:
/// column by column, with a position that does not matter.
fn matrix(axis: Vec3, angle: f32) -> Vec<f32> {
    let turn = Mat3::from_axis_angle(axis, angle);
    let mut out = Vec::new();
    for column in [turn.x_axis, turn.y_axis, turn.z_axis] {
        out.extend([column.x, column.y, column.z, 0.0]);
    }
    out.extend([5.0, 6.0, -60.0, 1.0]);
    out
}

fn document() -> Value {
    json!({
        "format": FORMAT,
        "version": 1,
        "createdAt": "2026-01-02T00:00:00.000Z",
        "source": "a test",
        "shapes": ["jawOpen", "eyeBlinkLeft", "mouthSmileLeft"],
        "neutral": [0.2, 0.0, 0.0],
        "neutralHead": null,
        "frames": [
            { "t": 0, "weights": [0.2, 0.0, 0.0], "head": null },
            { "t": 1, "weights": [1.0, 0.5, 0.4], "head": null },
            { "t": 3, "weights": [0.2, 0.0, 0.0], "head": null },
        ],
    })
}

fn capture(value: &Value) -> Result<FaceCapture, FaceError> {
    FaceCapture::parse(value.to_string().as_bytes())
}

/// A capture of the shape "jawOpen" going from 0 to 1 in a second.
fn rising() -> FaceCapture {
    let frame = |t: f32, w: f32| Frame {
        t,
        weights: vec![w],
        head: None,
    };
    let frames = vec![frame(0.0, 0.0), frame(1.0, 1.0)];
    FaceCapture::new(vec!["jawOpen".into()], None, None, frames, String::new()).unwrap()
}

fn live(shape: &str, weight: f32) -> FaceCapture {
    let frame = Frame {
        t: 0.0,
        weights: vec![weight],
        head: None,
    };
    FaceCapture::new(vec![shape.into()], None, None, vec![frame], String::new()).unwrap()
}

/// A capture whose head turns by `angle` about `axis` from a relaxed pose.
fn nodding(axis: Vec3, angle: f32) -> FaceCapture {
    let frame = |t: f32, angle: f32| Frame {
        t,
        weights: vec![],
        head: Some(matrix(axis, angle)),
    };
    let rest = matrix(axis, 0.0);
    let frames = vec![frame(0.0, 0.0), frame(1.0, angle)];
    FaceCapture::new(vec![], None, Some(&rest), frames, String::new()).unwrap()
}

/// A scene with one entity whose mesh has these targets.
fn performer(targets: &[&str]) -> (Scene, u32) {
    let mut scene = Scene::new();
    let plane = Geometry::plane(1.0, 1.0);
    let morphs = targets
        .iter()
        .map(|name| MorphTarget {
            name: (*name).into(),
            positions: vec![Vec3::Y; plane.positions.len()],
            normals: Vec::new(),
        })
        .collect();
    let mesh = scene
        .meshes
        .insert(plane.with_morphs(morphs, Vec::new()).unwrap());
    let entity = scene.spawn();
    scene.set_mesh(entity, Some(mesh)).unwrap();
    (scene, entity)
}

fn weight(scene: &Scene, entity: u32, name: &str) -> f32 {
    scene.morph(entity, name).unwrap().unwrap()
}

fn near(actual: f32, expected: f32) {
    assert!(
        (actual - expected).abs() < 1e-5,
        "{actual} is not {expected}"
    );
}

const ONCE: FaceOptions = FaceOptions {
    looping: false,
    speed: 1.0,
    fade: 0.0,
    mirror: false,
    gain: 1.0,
    turn: None,
    pivot: None,
};

#[test]
fn a_capture_is_read() {
    let read = capture(&document()).unwrap();
    assert_eq!(read.shapes()[0], "jawOpen");
    assert_eq!((read.frames(), read.duration()), (3, 3.0));
    assert!(read.calibrated());
    assert_eq!(read.source(), "a test");
    let mut plain = document();
    plain["neutral"] = Value::Null;
    assert!(!capture(&plain).unwrap().calibrated());
}

#[test]
fn bad_captures_are_refused_without_panicking() {
    let broken = |change: &dyn Fn(&mut Value), why: &str| {
        let mut value = document();
        change(&mut value);
        let error = capture(&value).unwrap_err().to_string();
        assert!(error.contains(why), "{error} does not say {why}");
    };
    broken(&|v| v["format"] = json!("bruin-scene"), "format must be");
    broken(&|v| v["version"] = json!(2), "only version 1");
    broken(&|v| v["frames"] = json!([]), "no frames");
    broken(&|v| v["shapes"] = json!(["a", "a", "b"]), "listed twice");
    broken(&|v| v["neutral"] = json!([0.0]), "neutral");
    broken(
        &|v| v["frames"][1]["weights"] = json!([1.0]),
        "frames[1].weights",
    );
    broken(&|v| v["frames"][2]["t"] = json!(0.5), "frames[2].t");
    broken(&|v| v["frames"][0]["t"] = json!(-1), "frames[0].t");
    broken(&|v| v["frames"][0]["t"] = json!(1e39), "frames[0].t");
    broken(&|v| v["frames"][0]["head"] = json!([1, 0, 0]), "16 finite");
    broken(&|v| v["neutralHead"] = json!([]), "16 finite");
    broken(
        &|v| v["shapes"] = json!(vec!["x"; MAX_SHAPES + 1]),
        "more than 256",
    );
    let text = document().to_string();
    for end in 0..text.len() {
        assert!(FaceCapture::parse(&text.as_bytes()[..end]).is_err());
    }
    for text in ["", "null", "[]", "7", "{}"] {
        assert!(FaceCapture::parse(text.as_bytes()).is_err(), "{text}");
    }
}

#[test]
fn weights_are_blended_and_measured_from_the_relaxed_face() {
    let read = capture(&document()).unwrap();
    let plain = FaceSettings::default();
    let jaw = |time| read.weight(time, "jawOpen", plain).unwrap();
    for (time, expected) in [
        (-1.0, 0.0),
        (0.0, 0.0),
        (0.5, 0.5),
        (1.0, 1.0),
        (2.0, 0.5),
        (9.0, 0.0),
    ] {
        near(jaw(time), expected);
    }
    // Blinks are boosted, since they are rarely reported in full.
    near(read.weight(1.0, "eyeBlinkLeft", plain).unwrap(), 0.675);
    near(read.weight(1.0, "mouthSmileLeft", plain).unwrap(), 0.4);
    assert_eq!(read.weight(1.0, "mouthSmileRight", plain), None);
    assert_eq!(read.weight(1.0, "tongueOut", plain), None);

    // In a mirror the model's right follows the performer's left.
    let mirrored = FaceSettings {
        mirror: true,
        gain: 2.0,
    };
    near(read.weight(1.0, "mouthSmileRight", mirrored).unwrap(), 0.8);
    near(read.weight(1.0, "eyeBlinkRight", mirrored).unwrap(), 1.0);
    assert_eq!(read.weight(1.0, "mouthSmileLeft", mirrored), None);
}

#[test]
fn a_corrective_follows_its_shape() {
    let read = capture(&document()).unwrap();
    let plain = FaceSettings::default();
    let half = |time| read.weight(time, "mouthSmileLeft_half", plain).unwrap();
    near(half(0.0), 0.0);
    near(half(1.0), 4.0 * 0.4 * 0.6);
    assert_eq!(read.weight(1.0, "mouthSmileRight_half", plain), None);
}

#[test]
fn head_turns_are_measured_from_the_relaxed_head() {
    for axis in [Vec3::X, Vec3::Y, Vec3::Z] {
        for angle in [0.4, -1.2, 3.0] {
            let turn = nodding(axis, angle).head_turn(1.0, false);
            assert!(
                turn.dot(Quat::from_axis_angle(axis, angle)).abs() > 1.0 - 1e-5,
                "{axis} {angle}: {turn}"
            );
        }
    }
    // Turning toward the performer's left moves the nose toward +X.
    let turned = nodding(Vec3::Y, 0.4);
    let nose = turned.head_turn(1.0, false) * Vec3::Z;
    assert!(nose.abs_diff_eq(Vec3::new(0.4f32.sin(), 0.0, 0.4f32.cos()), 1e-5));
    let reflected = turned.head_turn(1.0, true) * Vec3::Z;
    assert!(reflected.abs_diff_eq(Vec3::new(-nose.x, nose.y, nose.z), 1e-5));
    // A nod is the same in a mirror.
    let nod = nodding(Vec3::X, 0.3);
    assert!(nod
        .head_turn(1.0, true)
        .abs_diff_eq(nod.head_turn(1.0, false), 1e-6));
    // Halfway through, halfway turned.
    let half = turned.head_turn(0.5, false);
    assert!(half.dot(Quat::from_rotation_y(0.2)).abs() > 1.0 - 1e-5);
    // No head seen, or a matrix that is no rotation, is no turn.
    assert_eq!(rising().head_turn(0.5, false), Quat::IDENTITY);
    assert_eq!(rotation(&[0.0; 16]).unwrap(), None);
}

#[test]
fn a_performance_plays_once_and_leaves_the_face_as_it_was() {
    let (mut scene, face) = performer(&["jawOpen", "eyeBlinkLeft"]);
    scene.set_morph(face, "jawOpen", 0.25).unwrap();
    scene.set_morph(face, "eyeBlinkLeft", 0.1).unwrap();
    let id = scene.add_face_capture(rising());
    let playing = scene.play_face(face, id, ONCE).unwrap();
    assert_eq!(scene.face_of(face), Some(playing));
    near(weight(&scene, face, "jawOpen"), 0.0);
    assert!(scene.animate_faces(0.25).is_empty());
    near(weight(&scene, face, "jawOpen"), 0.25);
    // A shape the capture lacks is left alone.
    near(weight(&scene, face, "eyeBlinkLeft"), 0.1);
    assert_eq!(scene.animate_faces(1.0), vec![playing]);
    // Going back after the end plays on.
    scene.seek_face(playing, 0.5).unwrap();
    scene.animate_faces(0.0);
    near(weight(&scene, face, "jawOpen"), 0.5);
    assert_eq!(scene.animate_faces(1.0), vec![playing]);
    // The last frame is shown before it goes.
    near(weight(&scene, face, "jawOpen"), 1.0);
    assert!(scene.animate_faces(0.1).is_empty());
    near(weight(&scene, face, "jawOpen"), 0.25);
    assert!(scene.face(playing).is_err());
    assert_eq!(scene.face_of(face), None);
}

#[test]
fn a_performance_eases_in_and_out() {
    let (mut scene, face) = performer(&["jawOpen"]);
    scene.set_morph(face, "jawOpen", 0.8).unwrap();
    let id = scene.add_face_capture(live("jawOpen", 0.2));
    let options = FaceOptions { fade: 1.0, ..ONCE };
    let playing = scene.play_face(
        face,
        id,
        FaceOptions {
            looping: true,
            ..options
        },
    );
    let playing = playing.unwrap();
    near(weight(&scene, face, "jawOpen"), 0.8);
    scene.animate_faces(0.5);
    near(weight(&scene, face, "jawOpen"), 0.5);
    scene.animate_faces(0.5);
    near(weight(&scene, face, "jawOpen"), 0.2);
    scene.stop_face(playing, 2.0).unwrap();
    scene.animate_faces(1.0);
    near(weight(&scene, face, "jawOpen"), 0.5);
    scene.animate_faces(1.0);
    near(weight(&scene, face, "jawOpen"), 0.8);
    assert!(scene.face(playing).is_err());
}

#[test]
fn looping_pausing_speed_and_seeking() {
    let (mut scene, face) = performer(&["jawOpen"]);
    let id = scene.add_face_capture(rising());
    let playing = scene
        .play_face(
            face,
            id,
            FaceOptions {
                looping: true,
                ..ONCE
            },
        )
        .unwrap();
    assert!(scene.animate_faces(1.25).is_empty());
    near(weight(&scene, face, "jawOpen"), 0.25);
    scene.face_mut(playing).unwrap().paused = true;
    scene.animate_faces(0.5);
    near(weight(&scene, face, "jawOpen"), 0.25);
    let p = scene.face_mut(playing).unwrap();
    (p.paused, p.speed) = (false, 2.0);
    scene.animate_faces(0.25);
    near(weight(&scene, face, "jawOpen"), 0.75);
    scene.seek_face(playing, 0.1).unwrap();
    near(weight(&scene, face, "jawOpen"), 0.1);
    assert!(scene.seek_face(playing, f32::NAN).is_err());
    // Stopping works while paused.
    let paused = scene.face_mut(playing).unwrap();
    paused.paused = true;
    scene.stop_face(playing, 1.0).unwrap();
    scene.animate_faces(0.5);
    near(weight(&scene, face, "jawOpen"), 0.05);
    assert!(scene.face(playing).is_ok());
    scene.animate_faces(0.5);
    assert!(scene.face(playing).is_err());
    let playing = scene
        .play_face(
            face,
            id,
            FaceOptions {
                looping: true,
                ..ONCE
            },
        )
        .unwrap();
    scene.seek_face(playing, 0.1).unwrap();
    // Changed settings show without waiting for time to pass.
    scene.face_mut(playing).unwrap().settings.gain = 3.0;
    scene.animate_faces(0.0);
    near(weight(&scene, face, "jawOpen"), 0.3);

    let backward = FaceOptions {
        speed: -1.0,
        ..ONCE
    };
    let playing = scene.play_face(face, id, backward).unwrap();
    near(weight(&scene, face, "jawOpen"), 1.0);
    scene.animate_faces(0.5);
    near(weight(&scene, face, "jawOpen"), 0.5);
    assert_eq!(scene.animate_faces(0.6), vec![playing]);
}

#[test]
fn a_new_performance_takes_over_from_the_old() {
    let (mut scene, face) = performer(&["jawOpen", "eyeBlinkLeft"]);
    scene.set_morph(face, "eyeBlinkLeft", 0.1).unwrap();
    let blink = scene.add_face_capture(live("eyeBlinkLeft", 0.4));
    let jaw = scene.add_face_capture(live("jawOpen", 0.6));
    let looping = FaceOptions {
        looping: true,
        ..ONCE
    };
    let first = scene.play_face(face, blink, looping).unwrap();
    near(weight(&scene, face, "eyeBlinkLeft"), 0.54);
    let eased = FaceOptions {
        fade: 1.0,
        ..looping
    };
    let second = scene.play_face(face, jaw, eased).unwrap();
    assert!(scene.face(first).is_err());
    near(weight(&scene, face, "eyeBlinkLeft"), 0.54);
    scene.animate_faces(0.5);
    near(weight(&scene, face, "jawOpen"), 0.3);
    // What only the old one drove goes back to how it was before either.
    near(weight(&scene, face, "eyeBlinkLeft"), 0.32);
    scene.stop_face(second, 0.0).unwrap();
    near(weight(&scene, face, "jawOpen"), 0.0);
    near(weight(&scene, face, "eyeBlinkLeft"), 0.1);
}

#[test]
fn a_live_face_is_worn_at_once_and_kept() {
    let (mut scene, face) = performer(&["jawOpen"]);
    let first = scene.pose_face(face, live("jawOpen", 0.5), ONCE).unwrap();
    near(weight(&scene, face, "jawOpen"), 0.5);
    assert!(scene.animate_faces(10.0).is_empty());
    near(weight(&scene, face, "jawOpen"), 0.5);
    let next = scene.pose_face(face, live("jawOpen", 0.9), ONCE).unwrap();
    assert_eq!(first, next);
    near(weight(&scene, face, "jawOpen"), 0.9);
    scene.stop_face(next, 0.0).unwrap();
    near(weight(&scene, face, "jawOpen"), 0.0);
}

#[test]
fn a_bone_turns_about_the_models_axes_without_piling_up() {
    let mut scene = Scene::new();
    let character = scene.spawn();
    scene.entity_mut(character).unwrap().model_root = true;
    // The character faces +X, and the bone's own axes lie another way.
    scene.entity_mut(character).unwrap().transform.rotation = Quat::from_rotation_y(FRAC_PI_2);
    let neck = scene.spawn();
    scene.set_parent(neck, Some(character)).unwrap();
    let rest = Quat::from_rotation_z(FRAC_PI_2);
    scene.entity_mut(neck).unwrap().transform.rotation = rest;
    let id = scene.add_face_capture(nodding(Vec3::X, 0.5));
    let options = FaceOptions {
        turn: Some(neck),
        ..ONCE
    };
    let playing = scene.play_face(character, id, options).unwrap();
    let rotation = |scene: &Scene| scene.entity(neck).unwrap().transform.rotation;
    let world = |scene: &Scene| scene.world_rotation(Some(neck));
    let before = world(&scene);
    scene.seek_face(playing, 1.0).unwrap();
    for _ in 0..5 {
        scene.restore_faces();
        scene.animate_faces(0.0);
    }
    // A nod about the character's own left to right axis, which is -Z here.
    let expected = Quat::from_axis_angle(Vec3::NEG_Z, 0.5) * before;
    assert!(world(&scene).dot(expected).abs() > 1.0 - 1e-5);
    scene.restore_faces();
    assert_eq!(rotation(&scene), rest);
    // A change the game makes in between is kept.
    scene.animate_faces(0.0);
    scene.entity_mut(neck).unwrap().transform.rotation = Quat::IDENTITY;
    scene.restore_faces();
    assert_eq!(rotation(&scene), Quat::IDENTITY);
}

#[test]
fn a_whole_head_turns_about_its_neck() {
    let (mut scene, head) = performer(&["jawOpen"]);
    scene.entity_mut(head).unwrap().model_root = true;
    scene.set_position(head, Vec3::new(2.0, 1.0, 0.0)).unwrap();
    scene.entity_mut(head).unwrap().transform.scale = Vec3::splat(2.0);
    let id = scene.add_face_capture(nodding(Vec3::Y, 1.0));
    let options = FaceOptions {
        turn: Some(head),
        ..ONCE
    };
    // The plane's back edge is half a unit behind it.
    let neck = Vec3::new(0.0, 0.0, -0.5);
    let before = scene.world_matrix(head).unwrap().transform_point3(neck);
    let playing = scene.play_face(head, id, options).unwrap();
    scene.seek_face(playing, 1.0).unwrap();
    scene.animate_faces(0.0);
    let world = scene.world_matrix(head).unwrap();
    assert!(world.transform_point3(neck).abs_diff_eq(before, 1e-5));
    assert!(!world
        .transform_point3(Vec3::ZERO)
        .abs_diff_eq(Vec3::new(2.0, 1.0, 0.0), 0.1));
    // Stopping puts it back at the next step.
    scene.stop_face(playing, 0.0).unwrap();
    scene.restore_faces();
    let transform = scene.entity(head).unwrap().transform;
    assert_eq!(transform.position, Vec3::new(2.0, 1.0, 0.0));
    assert_eq!(transform.rotation, Quat::IDENTITY);
    // Choosing no part leaves it still.
    let playing = scene.play_face(head, id, options).unwrap();
    scene.set_face_turn(playing, None, None).unwrap();
    scene.seek_face(playing, 1.0).unwrap();
    scene.animate_faces(0.0);
    assert_eq!(
        scene.entity(head).unwrap().transform.rotation,
        Quat::IDENTITY
    );
}

#[test]
fn what_is_gone_is_let_go() {
    let (mut scene, face) = performer(&["jawOpen"]);
    let id = scene.add_face_capture(rising());
    let playing = scene.play_face(face, id, ONCE).unwrap();
    // A destroyed capture carries on where it is being performed.
    scene.remove_face_capture(id).unwrap();
    scene.animate_faces(0.5);
    near(weight(&scene, face, "jawOpen"), 0.5);
    assert_eq!(
        scene.play_face(face, id, ONCE),
        Err(SceneError::NoSuchCapture(id))
    );
    scene.despawn(face).unwrap();
    assert_eq!(
        scene.face(playing).err(),
        Some(SceneError::NoSuchPerformance(playing))
    );
    assert!(scene.animate_faces(0.5).is_empty());
}

#[test]
fn what_cannot_perform_is_refused() {
    let (mut scene, face) = performer(&["jawOpen"]);
    let id = scene.add_face_capture(rising());
    let plain = scene.spawn();
    assert_eq!(
        scene.play_face(plain, id, ONCE),
        Err(SceneError::NoShapes(plain))
    );
    // But something with no shapes may still turn.
    let turning = FaceOptions {
        turn: Some(plain),
        ..ONCE
    };
    assert!(scene.play_face(plain, id, turning).is_ok());
    for options in [
        FaceOptions {
            speed: f32::NAN,
            ..ONCE
        },
        FaceOptions { fade: -1.0, ..ONCE },
        FaceOptions {
            gain: f32::INFINITY,
            ..ONCE
        },
        FaceOptions {
            turn: Some(999),
            ..ONCE
        },
        FaceOptions {
            turn: Some(face),
            pivot: Some(Vec3::NAN),
            ..ONCE
        },
    ] {
        assert!(scene.play_face(face, id, options).is_err(), "{options:?}");
    }
    assert!(scene.play_face(999, id, ONCE).is_err());
}

#[test]
fn a_capture_may_name_its_sound() {
    assert_eq!(capture(&document()).unwrap().audio(), None);
    let mut spoken = document();
    spoken["audio"] = json!({ "file": "face-1.m4a", "offset": -0.04 });
    let read = capture(&spoken).unwrap();
    let audio = read.audio().unwrap();
    assert_eq!((audio.file.as_str(), audio.offset), ("face-1.m4a", -0.04));
    for (audio, why) in [
        (json!({ "file": "a.m4a" }), "offset"),
        (json!({ "file": "a.m4a", "offset": 1e39 }), "audio.offset"),
        (json!({ "file": "", "offset": 0 }), "audio.file is empty"),
        (
            json!({ "file": "https://example.com/a.m4a", "offset": 0 }),
            "audio.file",
        ),
    ] {
        let mut broken = document();
        broken["audio"] = audio;
        let error = capture(&broken).unwrap_err().to_string();
        assert!(error.contains(why), "{error} does not say {why}");
    }
}
