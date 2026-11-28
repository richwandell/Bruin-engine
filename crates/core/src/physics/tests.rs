use super::*;
use crate::character::Character;
use crate::geometry::Geometry;
use crate::scene::Scene;

fn add(scene: &mut Scene, position: Vec3, options: BodyOptions) -> u32 {
    let id = scene.spawn();
    scene.set_position(id, position).unwrap();
    scene.set_body(id, options).unwrap();
    id
}

fn ball(radius: f32) -> BodyOptions {
    BodyOptions::new(BodyKind::Dynamic, Shape::Sphere { radius })
}

fn cube(kind: BodyKind, size: f32) -> BodyOptions {
    let half_extents = Vec3::splat(size / 2.0);
    BodyOptions::new(kind, Shape::Box { half_extents })
}

fn floor(scene: &mut Scene) -> u32 {
    let half_extents = Vec3::new(40.0, 0.5, 40.0);
    let options = BodyOptions::new(BodyKind::Static, Shape::Box { half_extents });
    add(scene, Vec3::new(0.0, -0.5, 0.0), options)
}

/// A solid mesh placed in the world.
fn solid(scene: &mut Scene, geometry: Geometry, position: Vec3, rotation: Quat) -> u32 {
    let mesh = scene.meshes.insert(geometry);
    let id = scene.spawn();
    let t = &mut scene.entity_mut(id).unwrap().transform;
    t.position = position;
    t.rotation = rotation;
    scene.set_collider(id, Some(mesh)).unwrap();
    id
}

fn ground(scene: &mut Scene) -> u32 {
    solid(
        scene,
        Geometry::plane(100.0, 100.0),
        Vec3::ZERO,
        Quat::IDENTITY,
    )
}

fn run(scene: &mut Scene, seconds: f32) -> Vec<CollisionEvent> {
    (0..(seconds * 60.0).round() as u32)
        .flat_map(|_| scene.step_physics(1.0 / 60.0))
        .collect()
}

fn position(scene: &Scene, id: u32) -> Vec3 {
    scene.entity(id).unwrap().transform.position
}

fn pair(a: u32, b: u32, started: bool) -> CollisionEvent {
    CollisionEvent {
        a: a.min(b),
        b: a.max(b),
        started,
    }
}

#[test]
fn sphere_comes_to_rest_on_floor() {
    let mut scene = Scene::new();
    let floor = floor(&mut scene);
    let id = add(&mut scene, Vec3::new(0.0, 3.0, 0.0), ball(0.5));
    let events = run(&mut scene, 3.0);
    let y = position(&scene, id).y;
    assert!((y - 0.5).abs() < 0.01, "{y}");
    assert_eq!(events, vec![pair(floor, id, true)]);
}

#[test]
fn stacked_boxes_stay_stacked() {
    let mut scene = Scene::new();
    floor(&mut scene);
    let boxes: Vec<u32> = (0..5)
        .map(|i| {
            let at = Vec3::new(0.0, 0.5 + i as f32, 0.0);
            add(&mut scene, at, cube(BodyKind::Dynamic, 1.0))
        })
        .collect();
    run(&mut scene, 5.0);
    for (i, &id) in boxes.iter().enumerate() {
        let p = position(&scene, id);
        let expected = Vec3::new(0.0, 0.5 + i as f32, 0.0);
        assert!(p.distance(expected) < 0.06, "box {i}: {p}");
    }
}

#[test]
fn boxes_tip_over_and_balls_roll() {
    let mut scene = Scene::new();
    floor(&mut scene);
    // Dropped on one edge, a box ends up flat on a face.
    let tilted = add(
        &mut scene,
        Vec3::new(0.0, 2.0, 0.0),
        cube(BodyKind::Dynamic, 1.0),
    );
    scene.entity_mut(tilted).unwrap().transform.rotation = Quat::from_rotation_z(0.5);
    let mut rolling = ball(0.5);
    rolling.friction = 0.8;
    let sphere = add(&mut scene, Vec3::new(0.0, 0.5, 5.0), rolling);
    scene
        .set_velocity(sphere, Vec3::new(3.0, 0.0, 0.0))
        .unwrap();
    run(&mut scene, 2.0);

    let up = scene.entity(tilted).unwrap().transform.rotation * Vec3::Y;
    assert!(up.abs().max_element() > 0.999, "not flat: {up}");
    assert!((position(&scene, tilted).y - 0.5).abs() < 0.02);
    // Friction turns sliding into spinning about the -Z axis.
    let spin = scene.angular_velocity(sphere).unwrap();
    assert!(spin.z < -2.0, "{spin}");
}

#[test]
fn locked_bodies_stay_upright() {
    let mut scene = Scene::new();
    floor(&mut scene);
    let mut options = cube(BodyKind::Dynamic, 1.0);
    options.lock_rotation = true;
    let id = add(&mut scene, Vec3::new(0.0, 2.0, 0.0), options);
    scene
        .apply_impulse(id, Vec3::X * 2.0, Some(Vec3::new(0.0, 2.4, 0.0)))
        .unwrap();
    run(&mut scene, 1.0);
    assert_eq!(scene.entity(id).unwrap().transform.rotation, Quat::IDENTITY);
}

#[test]
fn impulses_off_center_spin_bodies() {
    let mut scene = Scene::new();
    let mut options = cube(BodyKind::Dynamic, 1.0);
    options.gravity_scale = 0.0;
    options.mass = 2.0;
    let id = add(&mut scene, Vec3::ZERO, options);
    scene
        .apply_impulse(id, Vec3::X * 4.0, Some(Vec3::new(0.0, 0.5, 0.0)))
        .unwrap();
    assert!((scene.velocity(id).unwrap().x - 2.0).abs() < 1e-4);
    assert!(scene.angular_velocity(id).unwrap().z < -1.0);
    scene.apply_torque_impulse(id, Vec3::Z * 100.0).unwrap();
    assert!(scene.angular_velocity(id).unwrap().z > 1.0);
}

#[test]
fn fast_bodies_do_not_pass_through_thin_walls() {
    let mut scene = Scene::new();
    solid(
        &mut scene,
        Geometry::plane(10.0, 10.0),
        Vec3::new(5.0, 0.0, 0.0),
        Quat::from_rotation_z(std::f32::consts::FRAC_PI_2),
    );
    let mut options = ball(0.1);
    options.gravity_scale = 0.0;
    let bullet = add(&mut scene, Vec3::ZERO, options);
    scene.set_velocity(bullet, Vec3::X * 300.0).unwrap();
    run(&mut scene, 0.5);
    assert!(position(&scene, bullet).x < 5.0);
}

#[test]
fn restitution_makes_bodies_bounce() {
    let mut scene = Scene::new();
    floor(&mut scene);
    let mut options = ball(0.5);
    options.restitution = 0.8;
    let id = add(&mut scene, Vec3::new(0.0, 4.0, 0.0), options);
    let mut bounced = false;
    for _ in 0..120 {
        scene.step_physics(1.0 / 60.0);
        bounced |= scene.velocity(id).unwrap().y > 4.0;
    }
    assert!(bounced);
}

#[test]
fn friction_stops_sliding_boxes() {
    let mut scene = Scene::new();
    floor(&mut scene);
    let id = add(
        &mut scene,
        Vec3::new(0.0, 0.5, 0.0),
        cube(BodyKind::Dynamic, 1.0),
    );
    scene.set_velocity(id, Vec3::new(3.0, 0.0, 0.0)).unwrap();
    run(&mut scene, 2.0);
    assert!(scene.velocity(id).unwrap().length() < 0.02);
}

#[test]
fn every_shape_rests_on_a_mesh() {
    let mut scene = Scene::new();
    ground(&mut scene);
    let hull = scene.meshes.insert(Geometry::cuboid(1.0, 1.0, 1.0));
    let shapes = [
        Shape::Capsule {
            radius: 0.3,
            height: 1.0,
        },
        Shape::Cylinder {
            radius: 0.5,
            height: 1.0,
        },
        Shape::Hull { mesh: hull },
        Shape::Box {
            half_extents: Vec3::splat(0.5),
        },
    ];
    let ids: Vec<u32> = shapes
        .iter()
        .enumerate()
        .map(|(i, &shape)| {
            let options = BodyOptions::new(BodyKind::Dynamic, shape);
            add(&mut scene, Vec3::new(i as f32 * 3.0, 0.6, 0.0), options)
        })
        .collect();
    run(&mut scene, 2.0);
    for id in ids {
        let y = position(&scene, id).y;
        assert!((y - 0.5).abs() < 0.03, "{y}");
    }
}

#[test]
fn sensors_report_without_blocking() {
    let mut scene = Scene::new();
    let mut options = BodyOptions::new(BodyKind::Static, Shape::Sphere { radius: 0.5 });
    options.sensor = true;
    let sensor = add(&mut scene, Vec3::ZERO, options);
    let id = add(&mut scene, Vec3::new(0.0, 2.0, 0.0), ball(0.25));
    let events = run(&mut scene, 2.0);
    assert_eq!(
        events,
        vec![pair(sensor, id, true), pair(sensor, id, false)]
    );
    assert!(position(&scene, id).y < -5.0);
}

#[test]
fn destroyed_bodies_end_their_contacts() {
    let mut scene = Scene::new();
    let floor = floor(&mut scene);
    let id = add(&mut scene, Vec3::new(0.0, 0.5, 0.0), ball(0.5));
    run(&mut scene, 0.5);
    scene.despawn(id).unwrap();
    assert_eq!(run(&mut scene, 0.1), vec![pair(floor, id, false)]);
    assert!(run(&mut scene, 0.1).is_empty());
}

#[test]
fn teleporting_moves_bodies_and_wakes_what_they_leave() {
    let mut scene = Scene::new();
    let floor = floor(&mut scene);
    let id = add(&mut scene, Vec3::new(0.0, 0.5, 0.0), ball(0.5));
    run(&mut scene, 4.0); // long enough to fall asleep
    scene
        .set_position(floor, Vec3::new(0.0, -3.5, 0.0))
        .unwrap();
    run(&mut scene, 2.0);
    assert!((position(&scene, id).y + 2.5).abs() < 0.02);
    scene.set_position(id, Vec3::new(2.0, 5.0, 0.0)).unwrap();
    scene.step_physics(1.0 / 60.0);
    let p = position(&scene, id);
    assert!((p.x - 2.0).abs() < 1e-3 && (p.y - 5.0).abs() < 0.01, "{p}");
}

#[test]
fn moving_solids_carry_bodies() {
    let mut scene = Scene::new();
    let platform = solid(
        &mut scene,
        Geometry::cuboid(4.0, 0.5, 4.0),
        Vec3::new(0.0, -0.25, 0.0),
        Quat::IDENTITY,
    );
    let id = add(
        &mut scene,
        Vec3::new(0.0, 0.5, 0.0),
        cube(BodyKind::Dynamic, 1.0),
    );
    run(&mut scene, 0.5);
    for i in 1..=180 {
        let to = Vec3::new(i as f32 * 0.02, -0.25 + i as f32 * 0.01, 0.0);
        scene.set_position(platform, to).unwrap();
        scene.step_physics(1.0 / 60.0);
    }
    let p = position(&scene, id);
    assert!((p.x - 3.6).abs() < 0.15 && (p.y - 2.3).abs() < 0.1, "{p}");
}

#[test]
fn kinematic_bodies_push() {
    let mut scene = Scene::new();
    floor(&mut scene);
    let pusher = add(
        &mut scene,
        Vec3::new(-3.0, 0.5, 0.0),
        cube(BodyKind::Kinematic, 1.0),
    );
    let id = add(
        &mut scene,
        Vec3::new(0.0, 0.5, 0.0),
        cube(BodyKind::Dynamic, 1.0),
    );
    scene.set_velocity(pusher, Vec3::X * 2.0).unwrap();
    run(&mut scene, 2.0);
    assert!((position(&scene, pusher).x - 1.0).abs() < 0.03);
    assert!(position(&scene, id).x > 1.9);
}

#[test]
fn rejects_impossible_bodies() {
    let mut scene = Scene::new();
    let parent = scene.spawn();
    let child = scene.spawn();
    scene.set_parent(child, Some(parent)).unwrap();
    assert_eq!(
        scene.set_body(child, ball(1.0)),
        Err(SceneError::ParentedBody)
    );
    scene.set_body(parent, ball(1.0)).unwrap();
    let other = scene.spawn();
    assert_eq!(
        scene.set_parent(parent, Some(other)),
        Err(SceneError::ParentedBody)
    );
    assert!(matches!(
        scene.set_body(other, ball(-1.0)),
        Err(SceneError::BadShape(_))
    ));
    let mesh = scene.meshes.insert(Geometry::plane(1.0, 1.0));
    let options = BodyOptions::new(BodyKind::Dynamic, Shape::Mesh { mesh });
    assert!(matches!(
        scene.set_body(other, options),
        Err(SceneError::BadShape(_))
    ));
    assert!(!scene.has_body(other));
    assert_eq!(scene.velocity(other), Err(SceneError::NoBody(other)));
}

// ----- characters -------------------------------------------------------------

fn hero(scene: &mut Scene, position: Vec3) -> u32 {
    let id = scene.spawn();
    scene.set_position(id, position).unwrap();
    scene.add_character(id, Character::new(0.3, 1.0)).unwrap();
    id
}

fn walk(scene: &mut Scene, id: u32, velocity: Vec3, seconds: f32) -> Vec3 {
    for _ in 0..(seconds * 60.0).round() as u32 {
        let c = scene.character_mut(id).unwrap();
        c.velocity.x = velocity.x;
        c.velocity.z = velocity.z;
        scene.step_physics(1.0 / 60.0);
    }
    position(scene, id)
}

#[test]
fn characters_fall_and_stand_on_the_ground() {
    let mut scene = Scene::new();
    let ground = ground(&mut scene);
    let id = hero(&mut scene, Vec3::new(0.0, 4.0, 0.0));
    let p = walk(&mut scene, id, Vec3::ZERO, 2.0);
    assert!(p.y.abs() < 0.03, "{p}");
    let c = scene.character(id).unwrap();
    assert!(c.grounded && c.ground == Some(ground));
}

#[test]
fn characters_do_not_fall_through_at_high_speed() {
    let mut scene = Scene::new();
    ground(&mut scene);
    let id = hero(&mut scene, Vec3::new(0.0, 3.0, 0.0));
    scene.character_mut(id).unwrap().velocity.y = -80.0;
    run(&mut scene, 0.3);
    assert!(position(&scene, id).y > -0.05);
}

#[test]
fn walls_stop_characters_and_allow_sliding_along() {
    let mut scene = Scene::new();
    ground(&mut scene);
    solid(
        &mut scene,
        Geometry::cuboid(1.0, 4.0, 20.0),
        Vec3::new(3.0, 2.0, 0.0),
        Quat::IDENTITY,
    );
    let id = hero(&mut scene, Vec3::ZERO);
    let p = walk(&mut scene, id, Vec3::new(4.0, 0.0, 2.0), 2.0);
    assert!((p.x - 2.18).abs() < 0.06, "{p}");
    assert!(p.z > 3.0 && p.y.abs() < 0.05, "{p}");
}

#[test]
fn characters_climb_gentle_slopes_and_follow_them_down() {
    let mut scene = Scene::new();
    ground(&mut scene);
    solid(
        &mut scene,
        Geometry::plane(12.0, 6.0),
        Vec3::new(7.0, 2.4, 0.0),
        Quat::from_rotation_z(25f32.to_radians()),
    );
    let id = hero(&mut scene, Vec3::ZERO);
    let up = walk(&mut scene, id, Vec3::new(4.0, 0.0, 0.0), 2.0);
    assert!(up.y > 2.0, "{up}");
    assert!(scene.character(id).unwrap().grounded);
    for frame in 0..40 {
        walk(&mut scene, id, Vec3::new(-4.0, 0.0, 0.0), 1.0 / 60.0);
        assert!(scene.character(id).unwrap().grounded, "frame {frame}");
    }
    let still = walk(&mut scene, id, Vec3::ZERO, 0.3);
    let later = walk(&mut scene, id, Vec3::ZERO, 2.0);
    assert!(still.distance(later) < 0.03, "{still} {later}");
}

#[test]
fn characters_cannot_climb_steep_slopes_and_slide_off() {
    let mut scene = Scene::new();
    ground(&mut scene);
    solid(
        &mut scene,
        Geometry::plane(12.0, 6.0),
        Vec3::new(6.0, 4.5, 0.0),
        Quat::from_rotation_z(70f32.to_radians()),
    );
    let id = hero(&mut scene, Vec3::ZERO);
    let p = walk(&mut scene, id, Vec3::new(4.0, 0.0, 0.0), 2.0);
    assert!(p.y < 0.6, "climbed to {p}");
    scene.set_position(id, Vec3::new(6.0, 7.0, 0.0)).unwrap();
    let p = walk(&mut scene, id, Vec3::ZERO, 3.0);
    assert!(p.y < 0.6, "stuck at {p}");
}

#[test]
fn characters_jump_and_bump_into_ceilings() {
    let mut scene = Scene::new();
    scene.physics.set_gravity(Vec3::new(0.0, -20.0, 0.0));
    ground(&mut scene);
    solid(
        &mut scene,
        Geometry::cuboid(4.0, 0.5, 4.0),
        Vec3::new(0.0, 2.25, 0.0),
        Quat::IDENTITY,
    );
    let id = hero(&mut scene, Vec3::ZERO);
    walk(&mut scene, id, Vec3::ZERO, 0.2);
    scene.character_mut(id).unwrap().velocity.y = 12.0;
    let mut highest: f32 = 0.0;
    for _ in 0..90 {
        highest = highest.max(walk(&mut scene, id, Vec3::ZERO, 1.0 / 60.0).y);
    }
    assert!(highest > 0.7 && highest < 1.05, "{highest}");
    assert!(scene.character(id).unwrap().grounded);
}

#[test]
fn characters_step_up_kerbs_but_not_walls() {
    let mut scene = Scene::new();
    ground(&mut scene);
    for (x, height) in [(2.0, 0.18), (5.0, 0.9)] {
        solid(
            &mut scene,
            Geometry::cuboid(1.0, height, 4.0),
            Vec3::new(x, height / 2.0, 0.0),
            Quat::IDENTITY,
        );
    }
    let id = hero(&mut scene, Vec3::ZERO);
    let p = walk(&mut scene, id, Vec3::new(2.0, 0.0, 0.0), 4.0);
    assert!(p.x > 3.0 && p.x < 4.3 && p.y < 0.3, "{p}");
}

#[test]
fn characters_ride_moving_platforms() {
    let mut scene = Scene::new();
    let platform = solid(
        &mut scene,
        Geometry::cuboid(3.0, 0.5, 3.0),
        Vec3::new(0.0, -0.25, 0.0),
        Quat::IDENTITY,
    );
    let id = hero(&mut scene, Vec3::new(0.0, 0.1, 0.0));
    walk(&mut scene, id, Vec3::ZERO, 0.5);
    for i in 1..=120 {
        let to = Vec3::new(i as f32 * 0.05, -0.25 + i as f32 * 0.03, 0.0);
        scene.set_position(platform, to).unwrap();
        walk(&mut scene, id, Vec3::ZERO, 1.0 / 60.0);
    }
    let p = position(&scene, id);
    assert!((p.x - 6.0).abs() < 0.1 && (p.y - 3.6).abs() < 0.1, "{p}");
}

#[test]
fn characters_fall_off_ledges() {
    let mut scene = Scene::new();
    solid(
        &mut scene,
        Geometry::cuboid(4.0, 6.0, 4.0),
        Vec3::new(0.0, -3.0, 0.0),
        Quat::IDENTITY,
    );
    let id = hero(&mut scene, Vec3::new(0.0, 0.1, 0.0));
    let p = walk(&mut scene, id, Vec3::new(4.0, 0.0, 0.0), 1.5);
    assert!(p.y < -2.0 && p.x > 2.2, "{p}");
}

#[test]
fn characters_push_crates_and_trigger_sensors() {
    let mut scene = Scene::new();
    ground(&mut scene);
    let crate_id = add(
        &mut scene,
        Vec3::new(1.5, 0.35, 0.0),
        cube(BodyKind::Dynamic, 0.7),
    );
    let mut options = cube(BodyKind::Static, 1.0);
    options.sensor = true;
    let zone = add(&mut scene, Vec3::new(-2.0, 0.5, 0.0), options);
    let id = hero(&mut scene, Vec3::ZERO);
    walk(&mut scene, id, Vec3::new(2.5, 0.0, 0.0), 2.0);
    let pushed = position(&scene, crate_id).x;
    assert!(pushed > 2.5, "crate at {pushed}");
    assert!(position(&scene, id).x < pushed);

    scene.set_position(id, Vec3::new(-2.0, 0.0, 0.0)).unwrap();
    let events = run(&mut scene, 0.2);
    assert!(events.contains(&pair(zone, id, true)), "{events:?}");
}

#[test]
fn colliders_and_bodies_can_be_raycast() {
    let mut scene = Scene::new();
    let ground = ground(&mut scene);
    // Found immediately, before any step has run.
    let ray = Ray::new(Vec3::new(1.0, 5.0, 1.0), Vec3::NEG_Y);
    let hit = scene.raycast_colliders(ray, 100.0, None).unwrap();
    assert!((hit.distance - 5.0).abs() < 1e-3 && hit.normal.abs_diff_eq(Vec3::Y, 1e-4));
    let block = add(
        &mut scene,
        Vec3::new(1.0, 2.0, 1.0),
        cube(BodyKind::Static, 1.0),
    );
    assert_eq!(
        scene.raycast_colliders(ray, 100.0, None).unwrap().entity,
        block
    );
    assert_eq!(
        scene
            .raycast_colliders(ray, 100.0, Some(block))
            .unwrap()
            .entity,
        ground
    );
    scene
        .set_position(ground, Vec3::new(0.0, -2.0, 0.0))
        .unwrap();
    let hit = scene.raycast_colliders(ray, 100.0, Some(block)).unwrap();
    assert!((hit.distance - 7.0).abs() < 1e-3);
    scene.despawn(ground).unwrap();
    scene.despawn(block).unwrap();
    assert!(scene.raycast_colliders(ray, 100.0, None).is_none());
}

#[test]
fn every_solid_along_a_ray_is_found_nearest_first() {
    let mut scene = Scene::new();
    let ground = ground(&mut scene);
    let at = |y| Vec3::new(1.0, y, 1.0);
    let high = add(&mut scene, at(6.0), cube(BodyKind::Static, 1.0));
    // A mesh, which the ray passes through twice but should report once.
    let mesh = solid(
        &mut scene,
        Geometry::cuboid(1.0, 1.0, 1.0),
        at(3.0),
        Quat::IDENTITY,
    );
    let mut sensor = cube(BodyKind::Static, 1.0);
    sensor.sensor = true;
    add(&mut scene, at(8.0), sensor);
    let ray = Ray::new(at(10.0), Vec3::NEG_Y);
    let found = |max, ignore| -> Vec<u32> {
        let hits = scene.raycast_colliders_all(ray, max, ignore);
        assert!(hits.windows(2).all(|w| w[0].distance <= w[1].distance));
        hits.iter().map(|h| h.entity).collect()
    };
    assert_eq!(found(100.0, None), [high, mesh, ground]);
    assert_eq!(found(100.0, Some(high)), [mesh, ground]);
    assert_eq!(found(7.0, None), [high, mesh]);
    assert!(found(1.0, None).is_empty());
}

#[test]
fn colliders_follow_scale_and_parents() {
    let mut scene = Scene::new();
    let mesh = scene.meshes.insert(Geometry::cuboid(1.0, 1.0, 1.0));
    let parent = scene.spawn();
    let child = scene.spawn();
    scene.set_parent(child, Some(parent)).unwrap();
    scene.set_collider(child, Some(mesh)).unwrap();
    let top = |scene: &Scene| {
        let ray = Ray::new(Vec3::new(0.0, 20.0, 0.0), Vec3::NEG_Y);
        scene.raycast_colliders(ray, 100.0, None).unwrap().point.y
    };
    assert!((top(&scene) - 0.5).abs() < 1e-3);
    // Growing the parent rebuilds the shape at the next step.
    scene.entity_mut(parent).unwrap().transform.scale = Vec3::splat(4.0);
    let id = add(&mut scene, Vec3::new(1.5, 3.0, 0.0), ball(0.25));
    run(&mut scene, 2.0);
    assert!((position(&scene, id).y - 2.25).abs() < 0.03);
    assert!((top(&scene) - 2.0).abs() < 1e-3);
}

#[test]
fn characters_ride_platforms_that_bob_turn_and_stop() {
    let mut scene = Scene::new();
    let platform = solid(
        &mut scene,
        Geometry::cuboid(4.0, 0.3, 4.0),
        Vec3::new(0.0, -0.15, 0.0),
        Quat::IDENTITY,
    );
    let id = hero(&mut scene, Vec3::new(1.0, 0.05, 0.0));
    walk(&mut scene, id, Vec3::ZERO, 0.5);
    // Uneven frame times, drifting, rising and falling, and slowly turning.
    let mut time = 0.0f32;
    for i in 0..900 {
        let dt = [1.0 / 60.0, 1.0 / 144.0, 1.0 / 90.0][i % 3];
        time += dt;
        let t = &mut scene.entity_mut(platform).unwrap().transform;
        t.position = Vec3::new(
            (time * 0.9).sin() * 6.0,
            -0.15 + (time * 2.0).sin() * 0.3,
            0.0,
        );
        t.rotation = Quat::from_rotation_y(time * 0.2);
        scene.step_physics(dt);
    }
    // Where the spot it started on has been carried to.
    run(&mut scene, 0.2);
    let local = scene
        .world_matrix(platform)
        .unwrap()
        .inverse()
        .transform_point3(position(&scene, id));
    assert!(
        local.distance(Vec3::new(1.0, 0.15, 0.0)) < 0.15,
        "slipped to {local}"
    );
    assert!(scene.character(id).unwrap().grounded);
}

#[test]
fn characters_stand_on_domes_and_know_it() {
    let mut scene = Scene::new();
    ground(&mut scene);
    let dome = solid(
        &mut scene,
        Geometry::sphere(1.5, 28, 14),
        Vec3::new(0.0, 0.5, 0.0),
        Quat::IDENTITY,
    );
    // Dropped from a height, dead center and off to one side.
    for x in [0.0, 0.4] {
        let id = hero(&mut scene, Vec3::new(x, 4.0, 0.0));
        let mut stood = false;
        for _ in 0..90 {
            scene.step_physics(1.0 / 60.0);
            let c = scene.character(id).unwrap();
            stood |= c.grounded && c.ground == Some(dome);
        }
        assert!(stood, "x = {x}: {}", position(&scene, id));
        scene.despawn(id).unwrap();
    }
}

#[test]
fn characters_ride_kinematic_bodies() {
    let mut scene = Scene::new();
    let half_extents = Vec3::new(2.0, 0.25, 2.0);
    let options = BodyOptions::new(BodyKind::Kinematic, Shape::Box { half_extents });
    let platform = add(&mut scene, Vec3::new(0.0, -0.25, 0.0), options);
    let id = hero(&mut scene, Vec3::new(0.0, 0.05, 0.0));
    walk(&mut scene, id, Vec3::ZERO, 0.5);
    scene
        .set_velocity(platform, Vec3::new(2.0, 1.0, 0.0))
        .unwrap();
    run(&mut scene, 2.0);
    let apart = position(&scene, id) - position(&scene, platform);
    assert!(apart.distance(Vec3::new(0.0, 0.25, 0.0)) < 0.1, "{apart}");
}
