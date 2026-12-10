use super::*;
use std::f32::consts::FRAC_PI_2;

/// A right hand lying flat: fingers along -X, thumb side +Z, palm down. Each
/// finger has three bones of 0.1 and starts 0.2 from the wrist.
fn hand(scene: &mut Scene, fingers: &[(&str, f32)]) -> u32 {
    let root = scene.spawn();
    scene.entity_mut(root).unwrap().name = "RightHand".into();
    let bone = |scene: &mut Scene, parent: u32, name: String, at: Vec3| {
        let id = scene.spawn();
        scene.set_parent(id, Some(parent)).unwrap();
        scene.entity_mut(id).unwrap().name = name;
        scene.set_position(id, at).unwrap();
        id
    };
    for &(finger, z) in fingers {
        let mut at = bone(scene, root, format!("{finger}1"), Vec3::new(-0.2, 0.0, z));
        for number in 2..=4 {
            let step = Vec3::new(-0.1, 0.0, 0.0);
            at = bone(scene, at, format!("{finger}{number}"), step);
        }
    }
    root
}

fn four(scene: &mut Scene) -> u32 {
    hand(
        scene,
        &[
            ("Index", 0.09),
            ("Middle", 0.03),
            ("Ring", -0.03),
            ("Little", -0.09),
        ],
    )
}

/// Where a finger's tip is, in the world.
fn tip(scene: &Scene, root: u32, finger: &str) -> Vec3 {
    let id = scene.find(Some(root), &format!("{finger}4")).unwrap();
    scene.world_matrix(id).unwrap().w_axis.truncate()
}

fn curled(amount: f32) -> DigitPose {
    DigitPose {
        curl: [amount; 3],
        spread: 0.0,
    }
}

#[test]
fn bones_are_known_by_the_ends_of_their_names() {
    assert_eq!(digit_of("Index1"), Some((1, 1)));
    assert_eq!(digit_of("mixamorig:RightHandThumb3"), Some((0, 3)));
    assert_eq!(digit_of("little_2"), Some((4, 2)));
    assert_eq!(digit_of("L_pinky.4"), Some((4, 4)));
    for name in ["Index", "Index5", "Index0", "Head1", "RightHand", ""] {
        assert_eq!(digit_of(name), None, "{name}");
    }
}

#[test]
fn fingers_bend_into_the_palm_and_are_put_back() {
    let mut scene = Scene::new();
    let root = four(&mut scene);
    let id = scene.add_hand(root, None, None).unwrap();
    assert_eq!(
        scene.hand(id).unwrap().digits().collect::<Vec<_>>(),
        ["index", "middle", "ring", "little"]
    );
    let straight = tip(&scene, root, "Index");
    assert!(straight.abs_diff_eq(Vec3::new(-0.5, 0.0, 0.09), 1e-5));
    scene.pose_hand(id, &[(1, curled(0.4))], 0.0).unwrap();
    scene.animate_hands(0.0);
    let bent = tip(&scene, root, "Index");
    assert!(bent.y < -0.1, "a right hand bends down here: {bent}");
    // A finger not posed stays as it was.
    assert!(tip(&scene, root, "Ring").y.abs() < 1e-6);
    // Stepping again does not bend it further.
    for _ in 0..3 {
        scene.restore_hands();
        scene.animate_hands(0.1);
    }
    assert!(tip(&scene, root, "Index").abs_diff_eq(bent, 1e-5));
    scene.restore_hands();
    assert!(tip(&scene, root, "Index").abs_diff_eq(straight, 1e-5));
}

#[test]
fn the_same_pose_bends_a_left_hand_into_its_own_palm() {
    let mut scene = Scene::new();
    let root = four(&mut scene);
    scene.entity_mut(root).unwrap().name = "Paw".into();
    assert!(scene.add_hand(root, None, None).is_err());
    let id = scene.add_hand(root, Some(false), None).unwrap();
    scene.pose_hand(id, &[(1, curled(0.4))], 0.0).unwrap();
    scene.animate_hands(0.0);
    // The same bones read as a left hand have the palm the other way up.
    assert!(tip(&scene, root, "Index").y > 0.1);
}

#[test]
fn poses_ease_in_and_out_and_spread() {
    let mut scene = Scene::new();
    let root = four(&mut scene);
    let id = scene.add_hand(root, None, None).unwrap();
    scene.pose_hand(id, &[(1, curled(1.0))], 1.0).unwrap();
    scene.animate_hands(0.5);
    let hand = scene.hand(id).unwrap();
    assert!((hand.weight() - 0.5).abs() < 1e-5);
    scene.restore_hands();
    scene.animate_hands(0.5);
    assert_eq!(scene.hand(id).unwrap().pose()[1], curled(1.0));
    scene.relax_hand(id, 0.0).unwrap();
    scene.restore_hands();
    scene.animate_hands(0.0);
    assert!(tip(&scene, root, "Index").y.abs() < 1e-6);

    let spread = DigitPose {
        spread: 0.2,
        ..DigitPose::default()
    };
    scene
        .pose_hand(id, &[(1, spread), (4, spread)], 0.0)
        .unwrap();
    scene.restore_hands();
    scene.animate_hands(0.0);
    assert!(tip(&scene, root, "Index").z > 0.12);
    assert!(tip(&scene, root, "Little").z < -0.12);
}

/// A handle across the palm, as an entity of its own with a bar along Y.
fn bar(scene: &mut Scene) -> (u32, Handle) {
    let object = scene.spawn();
    let handle = Handle {
        from: Vec3::new(0.0, -0.2, 0.0),
        to: Vec3::new(0.0, 0.2, 0.0),
        radius: 0.07,
        front: Some(Vec3::Z),
    };
    (object, handle)
}

#[test]
fn a_grip_closes_each_finger_until_it_meets_the_handle() {
    let mut scene = Scene::new();
    let root = four(&mut scene);
    // The hand is somewhere, turned some way and scaled: none of it matters.
    scene.set_position(root, Vec3::new(2.0, 1.0, -3.0)).unwrap();
    let t = &mut scene.entity_mut(root).unwrap().transform;
    (t.rotation, t.scale) = (Quat::from_rotation_z(FRAC_PI_2), Vec3::splat(2.0));
    let id = scene.add_hand(root, None, Some(0.025)).unwrap();
    let (object, mut handle) = bar(&mut scene);
    handle.radius = 0.14; // world units: 0.07 in the hand's
    handle.from *= 2.0;
    handle.to *= 2.0;
    scene.grip_hand(id, object, handle, true, 0.0).unwrap();
    scene.animate_hands(0.0);

    assert_eq!(scene.entity(object).unwrap().parent(), Some(root));
    let into = scene.world_matrix(root).unwrap().inverse() * scene.world_matrix(object).unwrap();
    let (from, to) = (
        into.transform_point3(handle.from),
        into.transform_point3(handle.to),
    );
    // The bar lies across the palm, below it, its top toward the thumb.
    assert!(((to - from).normalize()).abs_diff_eq(Vec3::Z, 1e-4));
    assert!((from.y + 0.095).abs() < 1e-5, "{from}");
    // Its front faces the way the fingers point.
    let front = into.transform_vector3(Vec3::Z).normalize();
    assert!(front.abs_diff_eq(Vec3::NEG_X, 1e-4), "{front}");

    let hand = scene.hand(id).unwrap();
    for finger in 1..5 {
        let curl = hand.pose()[finger].curl;
        assert!(curl[0] > 0.05 && curl[1] > 0.3, "{finger}: {curl:?}");
    }
    // No bone passes into the handle, and each finger reaches round to it.
    for finger in ["Index", "Middle", "Ring"] {
        let mut nearest = f32::MAX;
        let mut previous: Option<Vec3> = None;
        for number in 1..=4 {
            let bone = scene
                .find(Some(root), &format!("{finger}{number}"))
                .unwrap();
            let world = scene.world_matrix(bone).unwrap().w_axis.truncate();
            let here = scene
                .world_matrix(root)
                .unwrap()
                .inverse()
                .transform_point3(world);
            if let Some(previous) = previous {
                for s in 0..=16 {
                    let p: Vec3 = previous.lerp(here, s as f32 / 16.0);
                    nearest = nearest.min(distance(p, from, to) - 0.07 - 0.025);
                }
            }
            previous = Some(here);
        }
        assert!(nearest > -0.004 && nearest < 0.01, "{finger}: {nearest}");
    }

    // A fatter handle leaves the fingers more open.
    let slim = hand.pose()[2].curl.iter().sum::<f32>();
    handle.radius = 0.3;
    scene.grip_hand(id, object, handle, true, 0.0).unwrap();
    let fat = scene.hand(id).unwrap().pose()[2].curl.iter().sum::<f32>();
    assert!(fat < slim - 0.2, "{fat} against {slim}");
}

#[test]
fn a_free_finger_can_move_while_the_rest_hold_on() {
    let mut scene = Scene::new();
    let root = four(&mut scene);
    let id = scene.add_hand(root, None, None).unwrap();
    let (object, handle) = bar(&mut scene);
    scene.grip_hand(id, object, handle, true, 0.0).unwrap();
    let held = *scene.hand(id).unwrap().target();
    scene.pose_hand(id, &[(1, curled(0.0))], 0.0).unwrap();
    let now = scene.hand(id).unwrap().target();
    assert_eq!(now[1], curled(0.0));
    assert_eq!(now[2..], held[2..]);
}

#[test]
fn a_shorter_finger_and_a_thumb_work_too() {
    let mut scene = Scene::new();
    let root = four(&mut scene);
    // A thumb of one bone, out to the side, and no ring or little finger.
    let thumb = scene.spawn();
    scene.set_parent(thumb, Some(root)).unwrap();
    scene.entity_mut(thumb).unwrap().name = "Thumb1".into();
    scene
        .set_position(thumb, Vec3::new(-0.08, 0.0, 0.12))
        .unwrap();
    for finger in ["Ring1", "Little1"] {
        let id = scene.find(Some(root), finger).unwrap();
        scene.despawn(id).unwrap();
    }
    let id = scene.add_hand(root, None, None).unwrap();
    assert_eq!(
        scene.hand(id).unwrap().digits().collect::<Vec<_>>(),
        ["thumb", "index", "middle"]
    );
    scene.pose_hand(id, &[(0, curled(1.0))], 0.0).unwrap();
    scene.animate_hands(0.0);
    let turned = scene.entity(thumb).unwrap().transform.rotation;
    assert!(turned.angle_between(Quat::IDENTITY) > 0.5);
}

#[test]
fn what_is_not_a_hand_or_a_handle_is_refused() {
    let mut scene = Scene::new();
    let lone = scene.spawn();
    assert!(scene.add_hand(lone, Some(true), None).is_err());
    assert!(scene.add_hand(999, Some(true), None).is_err());
    let root = four(&mut scene);
    assert!(scene.add_hand(root, None, Some(-1.0)).is_err());
    let id = scene.add_hand(root, None, None).unwrap();
    let (object, handle) = bar(&mut scene);
    for broken in [
        Handle {
            to: handle.from,
            ..handle
        },
        Handle {
            radius: -1.0,
            ..handle
        },
        Handle {
            from: Vec3::NAN,
            ..handle
        },
    ] {
        assert!(scene.grip_hand(id, object, broken, true, 0.0).is_err());
    }
    assert!(scene.grip_hand(id, root, handle, true, 0.0).is_err());
    assert!(scene.pose_hand(id, &[(5, curled(0.0))], 0.0).is_err());
    assert!(scene.pose_hand(id, &[(1, curled(f32::NAN))], 0.0).is_err());
    // A hand goes when its bone does.
    scene.despawn(root).unwrap();
    assert!(scene.hand(id).is_err());
}

/// The points a tracker would report for a right hand held up, palm toward +Z,
/// with these bends (in radians) at each finger's three joints.
fn landmarks(bends: [[f32; 3]; 4]) -> Vec<Vec3> {
    let mut points = vec![Vec3::ZERO; LANDMARKS];
    // A thumb held out, straight, on the +X side.
    for (i, point) in points.iter_mut().enumerate().take(5).skip(1) {
        *point = Vec3::new(0.85, 0.52, 0.0) * (0.025 * i as f32);
    }
    for (finger, x) in [0.03, 0.01, -0.01, -0.03].into_iter().enumerate() {
        let start = 5 + finger * 4;
        let knuckle = Vec3::new(x, 0.09, 0.0);
        let along = knuckle.normalize();
        points[start] = knuckle;
        let mut turned = 0.0;
        for (joint, (bend, length)) in bends[finger].iter().zip([0.04, 0.025, 0.02]).enumerate() {
            turned += bend;
            let way = along * f32::cos(turned) + Vec3::Z * f32::sin(turned);
            points[start + joint + 1] = points[start + joint] + way * length;
        }
    }
    points
}

#[test]
fn a_tracked_hand_is_read_as_bends() {
    let bends = [
        [0.0; 3],
        [0.75, 0.875, 0.675],
        [1.5, 1.75, 1.35],
        [0.3, 0.0, 0.0],
    ];
    let pose = measure_hand(&landmarks(bends), true, None).unwrap();
    let near = |a: f32, b: f32| assert!((a - b).abs() < 0.01, "{a} is not {b}");
    for (digit, expected) in [
        (1, [0.0; 3]),
        (2, [0.5; 3]),
        (3, [1.0; 3]),
        (4, [0.2, 0.0, 0.0]),
    ] {
        for (&curl, wanted) in pose[digit].curl.iter().zip(expected) {
            near(curl, wanted);
        }
        near(pose[digit].spread, 0.0);
    }
    assert!(pose[0].curl.iter().all(|&c| c < 0.2), "{:?}", pose[0]);

    // Where the hand is, which way it faces and how big make no difference.
    let turn = Quat::from_euler(glam::EulerRot::XYZ, 0.7, -2.1, 0.4);
    let moved: Vec<Vec3> = landmarks(bends)
        .iter()
        .map(|&p| turn * p * 3.0 + Vec3::new(5.0, -2.0, 1.0))
        .collect();
    let other = measure_hand(&moved, true, None).unwrap();
    // A left hand is the mirror image, and reads the same.
    let mirrored: Vec<Vec3> = landmarks(bends)
        .iter()
        .map(|p| Vec3::new(-p.x, p.y, p.z))
        .collect();
    let left = measure_hand(&mirrored, false, None).unwrap();
    for digit in 0..5 {
        for joint in 0..3 {
            near(other[digit].curl[joint], pose[digit].curl[joint]);
            near(left[digit].curl[joint], pose[digit].curl[joint]);
        }
    }
}

#[test]
fn bends_are_counted_from_the_open_hand() {
    let eased = [[0.3; 3]; 4];
    let neutral = measure_hand(&landmarks(eased), true, None).unwrap();
    let same = measure_hand(&landmarks(eased), true, Some(&neutral)).unwrap();
    assert!(same.iter().all(|d| d.curl.iter().all(|c| c.abs() < 1e-4)));
    let full = [[1.5, 1.75, 1.35]; 4];
    let fist = measure_hand(&landmarks(full), true, Some(&neutral)).unwrap();
    assert!(fist[2].curl.iter().all(|&c| (c - 1.0).abs() < 0.01));
}

#[test]
fn points_that_are_no_hand_are_refused() {
    let mut points = landmarks([[0.0; 3]; 4]);
    assert!(measure_hand(&points[..20], true, None).is_err());
    assert!(measure_hand(&[Vec3::ZERO; LANDMARKS], true, None).is_err());
    points[7] = Vec3::NAN;
    assert!(measure_hand(&points, true, None).is_err());
}
