//! Acceptance and unit tests for per-light path-traced baking, linear mixing,
//! relighting parity, flagship room FLIP score, and `.sbbake` asset size budget.

use std::fs;

use simbiguity_math::{Mat4, Vec3};
use simbiguity_reference::{
    flip, render_live, render_reference_cached, DEFAULT_HEIGHT, DEFAULT_WIDTH,
};
use simbiguity_render::scene::{LightSource, Material, Scene};
use simbiguity_render::{
    bake_scene, bake_scene_combined, prepare_scene_for_bake, BakeConfig, BakedLight, Mesh,
    OrbitCamera,
};
use simbiguity_render_wasm::flagship::FlagshipView;
use simbiguity_render_wasm::flagship_scene::{FlagshipPreset, FlagshipViewMode, DEFAULT_SEED};

use crate::{bake, repo_root};

fn two_light_box_room(lamp1_lumens: f64, lamp2_lumens: f64) -> (Scene, OrbitCamera) {
    let mut scene = Scene::new();
    let white = Material::pbr([0.74, 0.72, 0.68], 0.85, 0.0);
    let red = Material::pbr([0.70, 0.18, 0.14], 0.85, 0.0);
    let blue = Material::pbr([0.16, 0.28, 0.68], 0.85, 0.0);
    let brass = Material::pbr([0.85, 0.68, 0.30], 0.30, 0.9);

    let floor_m = scene.add_mesh(Mesh::cuboid(Vec3::new(3.2, 0.1, 3.2)));
    let wall_x = scene.add_mesh(Mesh::cuboid(Vec3::new(0.1, 2.4, 3.2)));
    let wall_z = scene.add_mesh(Mesh::cuboid(Vec3::new(3.2, 2.4, 0.1)));
    let table_m = scene.add_mesh(Mesh::cuboid(Vec3::new(0.9, 0.6, 0.7)));
    let sphere_m = scene.add_mesh(Mesh::sphere(0.22, 16, 10));

    scene.add_node(
        floor_m,
        Mat4::translation(Vec3::new(0.0, -0.05, 0.0)),
        white,
    );
    scene.add_node(floor_m, Mat4::translation(Vec3::new(0.0, 2.45, 0.0)), white);
    scene.add_node(wall_x, Mat4::translation(Vec3::new(-1.65, 1.2, 0.0)), red);
    scene.add_node(wall_x, Mat4::translation(Vec3::new(1.65, 1.2, 0.0)), blue);
    scene.add_node(wall_z, Mat4::translation(Vec3::new(0.0, 1.2, -1.65)), white);
    scene.add_node(wall_z, Mat4::translation(Vec3::new(0.0, 1.2, 1.65)), white);
    scene.add_node(
        table_m,
        Mat4::translation(Vec3::new(-0.35, 0.3, -0.4)),
        white,
    );
    scene.add_node(
        sphere_m,
        Mat4::translation(Vec3::new(0.45, 0.22, -0.2)),
        brass,
    );

    scene.lights.push(LightSource::Point {
        position: Vec3::new(-0.55, 2.0, 0.15),
        lumens: lamp1_lumens,
        color: [1.0, 0.85, 0.65],
        range: 0.0,
    });
    scene.lights.push(LightSource::Point {
        position: Vec3::new(0.60, 1.7, -0.35),
        lumens: lamp2_lumens,
        color: [0.65, 0.82, 1.0],
        range: 0.0,
    });
    scene.ambient_lux = 0.0;
    scene.ev100 = 4.2;

    let camera = OrbitCamera {
        target: Vec3::new(0.0, 0.9, -0.2),
        distance: 1.55,
        yaw: 0.15,
        pitch: 0.12,
        ..OrbitCamera::default()
    };
    (scene, camera)
}

fn linearity_bake_config() -> BakeConfig {
    BakeConfig {
        atlas_resolution: 96,
        atlas_padding: 2,
        samples_per_texel: 32,
        max_bounces: 4,
        refl_inner: 8,
        refl_mips: 2,
        refl_samples: 16,
        vol_spacing: 1.2,
        vol_rays: 32,
        seed: 0xBA4E_1234,
        include_sky_channel: false,
    }
}

/// Required acceptance test (`bakes_add_linearly <= 0.01` FLIP): the sum of
/// independently baked per-light channels matches a single combined bake with
/// all lights active at the same intensities within 0.01 FLIP.
#[test]
fn bakes_add_linearly() {
    let cfg = linearity_bake_config();
    let (mut per_light_scene, cam) = two_light_box_room(900.0, 650.0);
    let (per_light_bake, _) = bake_scene(&mut per_light_scene, cfg);
    assert_eq!(per_light_bake.light_count, 2);
    per_light_scene.baked_light = Some(per_light_bake);
    let (img_sum, _) = render_live(&per_light_scene, &cam, 96, 64);

    let (mut combined_scene, _) = two_light_box_room(900.0, 650.0);
    let (combined_bake, _) = bake_scene_combined(&mut combined_scene, cfg);
    assert_eq!(combined_bake.light_count, 1);
    combined_scene.baked_light = Some(combined_bake);
    let (img_combined, _) = render_live(&combined_scene, &cam, 96, 64);

    let (score, _) = flip(&img_combined, &img_sum);
    let expected = 0.0;
    assert!(
        (score - expected).abs() <= 0.01,
        "per-light sum vs combined bake FLIP {score:.4} differed from expected {expected} by more than 0.01 required tolerance"
    );
}

/// Target acceptance test (`relight_matches_rebake <= 0.02` FLIP): dimming one
/// lamp to 30% via live per-light mixing weights matches a fresh bake traced
/// directly at 30% lamp intensity within 0.02 FLIP.
#[test]
fn relight_matches_rebake() {
    let _heavy = crate::acceptance_tests::tests::shared_heavy_cpu();
    let cfg = linearity_bake_config();
    let (mut relit_scene, cam) = two_light_box_room(900.0, 650.0);
    let (mut relit_bake, _) = bake_scene(&mut relit_scene, cfg);

    // Dim lamp 0 to 30% live (both direct light intensity and baked channel weight).
    if let LightSource::Point { lumens, .. } = &mut relit_scene.lights[0] {
        *lumens *= 0.30;
    }
    relit_bake.set_intensity_scale(0, 0.30);
    relit_scene.baked_light = Some(relit_bake);
    let (img_relit, _) = render_live(&relit_scene, &cam, 96, 64);

    let (mut rebake_scene, _) = two_light_box_room(900.0 * 0.30, 650.0);
    let (rebake, _) = bake_scene(&mut rebake_scene, cfg);
    rebake_scene.baked_light = Some(rebake);
    let (img_rebake, _) = render_live(&rebake_scene, &cam, 96, 64);

    let (score, _) = flip(&img_rebake, &img_relit);
    assert!(
        score <= 0.02,
        "live relight at 30% vs fresh rebake FLIP {score:.4} exceeded 0.02 target"
    );
}

/// Target acceptance test (`flagship_room_baked_flip_vs_reference <= 0.05`):
/// renders the flagship period room with its shipped `.sbbake` asset and scores
/// it against the converged 256-spp path-traced reference.
#[test]
fn flagship_room_baked_flip_vs_reference() {
    let _heavy = crate::acceptance_tests::tests::shared_heavy_cpu();
    let root = repo_root();
    let bake_path = root.join("site/demos/flagship-room/ref/flagship-room-noon.sbbake");
    let bytes = fs::read(&bake_path)
        .unwrap_or_else(|e| panic!("failed to read {}: {e}", bake_path.display()));
    let baked = BakedLight::from_bytes(&bytes).expect("noon .sbbake must decode");

    let mut view =
        FlagshipView::new_for_bake(FlagshipPreset::Noon, FlagshipViewMode::Room, DEFAULT_SEED);
    let ref_cache = root.join("target/bake-ref-cache");
    let reference = render_reference_cached(
        &view.room.scene,
        &view.camera,
        DEFAULT_WIDTH,
        DEFAULT_HEIGHT,
        256,
        Some(ref_cache.as_path()),
    );

    prepare_scene_for_bake(&mut view.room.scene, baked.atlas_config());
    view.room.scene.baked_light = Some(baked);
    let (baked_img, _) = render_live(
        &view.room.scene,
        &view.camera,
        DEFAULT_WIDTH,
        DEFAULT_HEIGHT,
    );

    let (score, _) = flip(&reference, &baked_img);
    assert!(
        score <= 0.05,
        "flagship room baked FLIP {score:.4} exceeded 0.05 target vs reference"
    );
}

/// Advisory acceptance test (`flagship_bake_size <= 24 MB`): verifies both
/// shipped flagship room `.sbbake` assets decode cleanly and stay well within
/// the 24 MB compressed size budget.
#[test]
fn flagship_bake_size() {
    const MAX_BYTES: usize = 24 * 1024 * 1024;
    let ref_dir = repo_root().join("site/demos/flagship-room/ref");
    for name in [
        "flagship-room-noon.sbbake",
        "flagship-room-lamplight.sbbake",
    ] {
        let path = ref_dir.join(name);
        let bytes = fs::read(&path)
            .unwrap_or_else(|e| panic!("missing bake asset {}: {e}", path.display()));
        assert!(
            !bytes.is_empty() && bytes.len() <= MAX_BYTES,
            "{name} size {} bytes exceeds 24 MB budget",
            bytes.len()
        );
        let decoded = BakedLight::from_bytes(&bytes)
            .unwrap_or_else(|e| panic!("{name} failed to decode: {e}"));
        assert!(decoded.light_count >= 1);
    }
}

/// `xtask bake` CLI validation rejects missing demo, unknown demo, unknown
/// preset, and unknown option flags with clear errors.
#[test]
fn bake_cli_rejects_unknown_demo_and_preset() {
    let root = repo_root();
    assert!(bake::run(&root, &[]).is_err());
    assert!(bake::run(&root, &[String::from("unknown-demo")]).is_err());
    assert!(bake::run(
        &root,
        &[
            String::from("flagship-room"),
            String::from("--preset"),
            String::from("bogus"),
        ]
    )
    .is_err());
    assert!(bake::run(
        &root,
        &[String::from("flagship-room"), String::from("--nope")]
    )
    .is_err());
}
