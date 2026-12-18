//! Studio showcase views (`Seeds`, `OpenProps`, `StudioSeeds`) for the
//! flagship period room demo.

use std::vec::Vec;

use simbiguity_geometry::Transform;
use simbiguity_math::{Quat, Vec3};
use simbiguity_physics::MeshCollider;
use simbiguity_props::dimensions::CHEST_HEIGHT;
use simbiguity_props::room::RoomSpec;
use simbiguity_props::{clutter, furniture, room, Imperfection};
use simbiguity_render::{IesProfile, LightSource, Look, MaterialCache, Mesh, Scene};

use super::layout::{place_prop, PresetFixtures};
use super::lighting::PresetLightingCache;
use super::{FlagshipPreset, FlagshipRoom, FlagshipViewMode};

fn place_open_props_showcase(
    scene: &mut Scene,
    cache: &mut MaterialCache,
    colliders: &mut Vec<MeshCollider>,
    seed: u64,
) -> usize {
    let mut count = 0usize;
    if let Ok(chest) = furniture::chest_of_drawers(seed + 102) {
        let open = chest.to_prop_with_offsets(&[0.0, 0.0, 0.21, 0.08]);
        let tf = Transform {
            position: Vec3::new(-0.36, 0.0, -0.35),
            rotation: Quat::from_axis_angle(Vec3::Y, 0.28),
            ..Transform::IDENTITY
        };
        place_prop(scene, cache, colliders, &open, &tf, true, true);
        count += 1;
    }
    if let Ok(wb) = clutter::writing_box(seed + 105) {
        let open = wb.to_prop_open(1.38);
        let tf = Transform {
            position: Vec3::new(-0.28, CHEST_HEIGHT, -0.32),
            rotation: Quat::from_axis_angle(Vec3::Y, 0.22),
            ..Transform::IDENTITY
        };
        place_prop(scene, cache, colliders, &open, &tf, false, false);
        count += 1;
    }
    if let Ok(cs) = clutter::candlestick(seed + 104) {
        let tf = Transform::from_position(Vec3::new(-0.66, CHEST_HEIGHT, -0.44));
        place_prop(
            scene,
            cache,
            colliders,
            &cs.to_prop_lit(),
            &tf,
            false,
            false,
        );
        count += 1;
    }
    if let Ok(pw) = clutter::pocket_watch(seed + 106) {
        let tf = Transform::from_position(Vec3::new(-0.02, CHEST_HEIGHT, -0.22));
        place_prop(scene, cache, colliders, &pw.to_prop(), &tf, false, false);
        count += 1;
    }
    if let Ok(fp) = room::fireplace(seed + 103) {
        let tf = Transform {
            position: Vec3::new(0.76, 0.0, -0.58),
            rotation: Quat::from_axis_angle(Vec3::Y, -0.32),
            ..Transform::IDENTITY
        };
        place_prop(scene, cache, colliders, &fp.to_prop(), &tf, true, true);
        count += 1;
    }
    count
}

fn place_studio_seeds_showcase(
    scene: &mut Scene,
    cache: &mut MaterialCache,
    colliders: &mut Vec<MeshCollider>,
    seeds: [u64; 3],
) -> usize {
    let mut count = 0usize;
    let xs = [-1.08, 0.0, 1.08];
    for (i, (&s, &x)) in seeds.iter().zip(&xs).enumerate() {
        let yaw = match i {
            0 => 0.16,
            1 => 0.0,
            _ => -0.16,
        };
        if let Ok(es) = furniture::easel(s) {
            let tf = Transform {
                position: Vec3::new(x, 0.0, -0.55),
                rotation: Quat::from_axis_angle(Vec3::Y, yaw),
                ..Transform::IDENTITY
            };
            place_prop(scene, cache, colliders, &es, &tf, true, true);
            count += 1;
        }
        if let Ok(wb) = clutter::writing_box(s) {
            let tf = Transform {
                position: Vec3::new(x, 0.0, 0.35),
                rotation: Quat::from_axis_angle(Vec3::Y, yaw),
                ..Transform::IDENTITY
            };
            place_prop(
                scene,
                cache,
                colliders,
                &wb.to_prop_open(0.95),
                &tf,
                false,
                false,
            );
            count += 1;
        }
    }
    count
}

fn place_chair_seeds_showcase(
    scene: &mut Scene,
    cache: &mut MaterialCache,
    colliders: &mut Vec<MeshCollider>,
    seeds: [u64; 3],
) -> usize {
    let mut count = 0usize;
    let xs = [-0.92, 0.0, 0.92];
    for (i, (&s, &x)) in seeds.iter().zip(&xs).enumerate() {
        let ch = furniture::chair(s);
        let imp = Imperfection::from_seed(s, 0.14, 0.015, 0.0);
        let base_yaw = match i {
            0 => 0.30,
            1 => 0.14,
            _ => -0.22,
        };
        let tf = Transform {
            position: Vec3::new(x + imp.offset_xz[0], 0.0, -0.15 + imp.offset_xz[1]),
            rotation: Quat::from_axis_angle(Vec3::Y, base_yaw + imp.yaw),
            ..Transform::IDENTITY
        };
        place_prop(scene, cache, colliders, &ch, &tf, true, true);
        count += 1;
    }
    count
}

/// Builds one of the studio showcase views (`Seeds`, `OpenProps`, `StudioSeeds`).
pub fn build_showcase(mode: FlagshipViewMode, seed: u64) -> FlagshipRoom {
    let mut scene = Scene::new();
    let mut cache = MaterialCache::progressive();
    let mut colliders = Vec::new();
    let shade_ies = scene.add_ies_profile(IesProfile::drum_shade());

    let room_spec = RoomSpec {
        size: Vec3::new(4.6, 2.8, 3.8),
        openings: Vec::new(),
        floor_material: "oak",
        wall_material: "lime-plaster",
        ceiling_material: "lime-plaster",
        trim_material: "pine",
        skirting: true,
        picture_rail: false,
        cornice: true,
    };
    if let Ok(shell) = room::room_shell(&room_spec, seed) {
        place_prop(
            &mut scene,
            &mut cache,
            &mut colliders,
            &shell,
            &Transform::IDENTITY,
            true,
            true,
        );
    }

    let seeds = [seed, seed.wrapping_add(101), seed.wrapping_add(202)];
    let prop_count = match mode {
        FlagshipViewMode::OpenProps => {
            place_open_props_showcase(&mut scene, &mut cache, &mut colliders, seed)
        }
        FlagshipViewMode::StudioSeeds => {
            place_studio_seeds_showcase(&mut scene, &mut cache, &mut colliders, seeds)
        }
        _ => place_chair_seeds_showcase(&mut scene, &mut cache, &mut colliders, seeds),
    };

    scene.lights.push(
        LightSource::sphere(
            Vec3::new(0.6, 2.45, 0.8),
            0.08,
            1_800.0,
            8.0,
            [1.0, 0.95, 0.88],
        )
        .with_ies(shade_ies, -Vec3::Y),
    );
    scene.lights.push(LightSource::rect(
        Vec3::new(-1.8, 1.8, 1.0),
        Vec3::Z,
        Vec3::Y,
        1.2,
        1.0,
        650.0,
        8.0,
        [0.86, 0.92, 1.0],
    ));
    scene.ambient_lux = 45.0;
    scene.ev100 = 5.4;
    scene.clear = [0.06, 0.06, 0.07, 1.0];
    Look::realistic()
        .with_render_scale(0.85)
        .apply_to_scene(&mut scene);

    let triangle_count = scene.meshes.iter().map(Mesh::triangle_count).sum();
    FlagshipRoom {
        scene,
        colliders,
        cloth: None,
        cloth_mesh: None,
        prop_count,
        triangle_count,
        preset: FlagshipPreset::Noon,
        mode,
        seed,
        sky_node: None,
        time_s: 0.0,
        vertex_buf: Vec::new(),
        shade_ies,
        preset_fixtures: PresetFixtures::default(),
        lighting_cache: PresetLightingCache::default(),
        base_lights: Vec::new(),
        base_ambient_lux: 0.0,
        base_ev100: 5.4,
        parked_baked: None,
        uvs_packed_res: None,
        refl_dirty_faces: 0,
    }
}

/// Builds the 3-seed prop showcase: three turned-leg chairs generated from
/// `seed`, `seed + 101`, and `seed + 202` standing side by side on oak
/// floorboards so subtle seeded variations (wood, rake, turned legs, linen tone)
/// are immediately visible.
pub fn build_seed_showcase(seed: u64) -> FlagshipRoom {
    build_showcase(FlagshipViewMode::Seeds, seed)
}
