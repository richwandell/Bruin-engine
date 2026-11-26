use super::*;
use crate::camera::Camera;
use crate::material::Material;
use crate::raycast::{raycast, Ray};
use crate::render_list::RenderList;
use crate::scene::Transform;
use glam::{Quat, Vec2};

/// A repeatable value in `-1..1`.
fn noise(i: u32) -> f32 {
    let h = i
        .wrapping_mul(2_654_435_761)
        .rotate_left(13)
        .wrapping_mul(1_274_126_177);
    (h >> 8) as f32 / (1 << 23) as f32 - 1.0
}

fn scattered(i: u32, scale: f32) -> Vec3 {
    Vec3::new(noise(i * 3), noise(i * 3 + 1), noise(i * 3 + 2)) * scale
}

fn place(scene: &mut Scene, mesh: u32, transform: Transform) -> u32 {
    let id = scene.spawn();
    scene.set_mesh(id, Some(mesh)).unwrap();
    scene.entity_mut(id).unwrap().transform = transform;
    id
}

/// Meshes of several kinds, rotated, stretched and mirrored.
fn crowd() -> (Scene, Vec<u32>) {
    let mut scene = Scene::new();
    let meshes = vec![
        scene.meshes.insert(Geometry::cuboid(1.0, 2.0, 0.5)),
        scene.meshes.insert(Geometry::sphere(0.8, 20, 12)),
        scene.meshes.insert(Geometry::torus(1.0, 0.3, 24, 10)),
        scene.meshes.insert(Geometry::plane(3.0, 3.0)),
    ];
    for i in 0..80 {
        let mut scale = Vec3::ONE + scattered(i + 500, 0.6);
        if i % 7 == 0 {
            scale.x = -scale.x;
        }
        place(
            &mut scene,
            meshes[i as usize % meshes.len()],
            Transform {
                position: scattered(i, 12.0),
                rotation: Quat::from_scaled_axis(scattered(i + 900, 3.0)),
                scale,
            },
        );
    }
    scene.update_world_transforms(1.0);
    (scene, meshes)
}

/// Compares the arrays against testing every triangle, and returns how many
/// rays hit.
fn agrees(scene: &Scene, traced: &TraceScene, rays: u32) -> u32 {
    let mut hits = 0;
    for i in 0..rays {
        let origin = scattered(i + 2000, 18.0);
        let ray = Ray::new(origin, scattered(i + 7000, 10.0) - origin);
        let expected = raycast(scene, ray, f32::INFINITY, None).is_some();
        assert_eq!(
            traced.occluded(ray.origin, ray.direction),
            expected,
            "ray {i} from {origin} toward {}",
            ray.direction
        );
        hits += u32::from(expected);
    }
    hits
}

#[test]
fn rays_agree_with_testing_every_triangle() {
    let (scene, _) = crowd();
    let mut traced = TraceScene::new();
    traced.update(&scene);
    assert_eq!(traced.entities, 80);
    // None of them is wide enough, next to the whole scene, to be split.
    assert_eq!(traced.instance_count(), 80);
    let hits = agrees(&scene, &traced, 3000);
    // The check means something only if there is a mix.
    assert!((300..2700).contains(&hits), "{hits} hits");
    // Rays straight along an axis have infinite inverse directions.
    for direction in [Vec3::X, Vec3::Y, Vec3::NEG_Z] {
        for i in 0..200 {
            let origin = scattered(i + 4000, 14.0);
            let expected = raycast(&scene, Ray::new(origin, direction), f32::INFINITY, None);
            assert_eq!(traced.occluded(origin, direction), expected.is_some());
        }
    }
}

#[test]
fn meshes_are_shared_and_destroyed_ones_removed() {
    let (mut scene, meshes) = crowd();
    let mut traced = TraceScene::new();
    traced.update(&scene);
    let held: usize = meshes
        .iter()
        .map(|&m| scene.meshes.get(m).unwrap().indices.len() / 3)
        .sum();
    assert_eq!(traced.triangles.len() / TRIANGLE_FLOATS, held);

    let version = traced.geometry_version;
    traced.update(&scene);
    assert_eq!(traced.geometry_version, version, "nothing changed");

    // Removing the first and third forces the others to move down.
    let gone = scene.meshes.get(meshes[0]).unwrap().indices.len() / 3
        + scene.meshes.get(meshes[2]).unwrap().indices.len() / 3;
    scene.remove_mesh(meshes[0]).unwrap();
    scene.remove_mesh(meshes[2]).unwrap();
    traced.update(&scene);
    assert!(traced.geometry_version > version);
    assert_eq!(traced.triangles.len() / TRIANGLE_FLOATS, held - gone);
    assert_eq!(traced.entities, 40);
    assert!(agrees(&scene, &traced, 1500) > 100);

    // And a new mesh goes on the end of what is left.
    let cone = scene.meshes.insert(Geometry::cylinder(0.0, 2.0, 3.0, 16));
    place(&mut scene, cone, Transform::default());
    scene.update_world_transforms(1.0);
    traced.update(&scene);
    assert!(agrees(&scene, &traced, 1500) > 100);
}

#[test]
fn only_rigid_solid_casters_are_traced_and_the_rest_stay_in_the_shadow_map() {
    let mut scene = Scene::new();
    scene.camera = Camera {
        position: Vec3::new(0.0, 0.0, 10.0),
        rotation: Quat::IDENTITY,
        ..Camera::default()
    };
    let mesh = scene.meshes.insert(Geometry::cuboid(1.0, 1.0, 1.0));
    let mut material = |change: fn(&mut Material)| {
        let mut m = Material::default();
        change(&mut m);
        scene.materials.insert(m)
    };
    let kinds = [
        material(|_| {}),
        material(|m| m.surface = Surface::Terrain),
        material(|m| m.sway = 0.3),
        material(|m| m.alpha_cutoff = 0.5),
        material(|m| m.fade_distance = 100.0),
        material(|m| m.uv_scale = Vec2::splat(2.0)),
        material(|m| m.transparent = true),
        material(|m| m.surface = Surface::Water),
    ];
    let ids: Vec<u32> = kinds
        .iter()
        .map(|&m| {
            let id = place(&mut scene, mesh, Transform::default());
            scene.set_material(id, Some(m)).unwrap();
            id
        })
        .collect();
    let hidden = place(&mut scene, mesh, Transform::default());
    scene.entity_mut(hidden).unwrap().visible = false;
    let shadowless = place(&mut scene, mesh, Transform::default());
    scene.entity_mut(shadowless).unwrap().cast_shadow = false;
    let flattened = place(&mut scene, mesh, Transform::default());
    scene.entity_mut(flattened).unwrap().transform.scale = Vec3::new(1.0, 0.0, 1.0);
    scene.update_world_transforms(1.0);

    let mut traced = TraceScene::new();
    traced.update(&scene);
    let covered: Vec<bool> = ids
        .iter()
        .map(|&id| traced.covers(&scene, scene.entity(id).unwrap()))
        .collect();
    assert_eq!(
        covered,
        [true, true, false, false, false, true, false, false]
    );
    assert_eq!(traced.entities, 3);
    assert_eq!(traced.instanced_triangles, 36);

    let sun = scene.environment.sun.shadow_matrix(&scene.camera, 1024);
    let view = scene.camera.view_projection(1.0);
    let casters = |tracer| -> u32 {
        RenderList::build(&scene, view, Some(sun), tracer)
            .shadow
            .iter()
            .map(|b| b.instance_count)
            .sum()
    };
    // The shadow map keeps the swaying, cut-out and fading ones, and the
    // flattened one that rays cannot be transformed into.
    assert_eq!(casters(None), 7);
    assert_eq!(casters(Some(&traced)), 4);
}

#[test]
fn a_big_mesh_is_split_into_parts_that_cover_it_once() {
    let mut scene = Scene::new();
    let mesh = scene.meshes.insert(Geometry::torus(10.0, 1.0, 128, 64));
    place(&mut scene, mesh, Transform::default());
    scene.update_world_transforms(1.0);
    let mut traced = TraceScene::new();
    traced.update(&scene);
    assert_eq!(traced.instance_count(), MAX_PARTS);
    assert_eq!(traced.entities, 1);

    // The leaves of all the parts hold every triangle exactly once.
    let mut held = vec![0u32; traced.triangles.len() / TRIANGLE_FLOATS];
    for instance in traced.instances.as_chunks::<INSTANCE_FLOATS>().0 {
        for node in instance[12] as usize..instance[13] as usize {
            let leaf = traced.mesh_nodes[node * NODE_FLOATS + 7] as usize;
            for t in leaf / 8..leaf / 8 + leaf % 8 {
                held[t] += 1;
            }
        }
    }
    assert!(held.iter().all(|&n| n == 1));
    assert!(agrees(&scene, &traced, 400) > 0);

    // Beside something far bigger it is no longer worth splitting.
    let ground = scene.meshes.insert(Geometry::plane(500.0, 500.0));
    place(&mut scene, ground, Transform::default());
    scene.update_world_transforms(1.0);
    traced.update(&scene);
    assert_eq!(traced.instance_count(), 2);
}

#[test]
fn an_empty_scene_blocks_nothing() {
    let mut traced = TraceScene::new();
    traced.update(&Scene::new());
    assert_eq!(traced.instance_count(), 0);
    assert!(!traced.occluded(Vec3::ZERO, Vec3::Y));
}
