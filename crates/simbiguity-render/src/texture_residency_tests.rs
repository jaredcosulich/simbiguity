//! Unit and acceptance tests for deterministic screen-space texture residency
//! planning (`texel_need`, `tier_for_need`, `mip_chain_texels`, `tier_bytes`,
//! `ResidencyBudget`, 30-frame demotion hysteresis, and GPU memory budgeting).

use alloc::vec;

use simbiguity_math::{Mat4, Vec3};

use crate::mesh::Mesh;
use crate::scanned_material::{MaterialSource, TextureBinding};
use crate::scene::{Maps, Material, Scene, Texture, TextureId};
use crate::texture_recipe::TextureRecipe;
use crate::texture_residency::{
    mip_chain_texels, texel_need, tier_bytes, tier_for_need, ResidencyBudget, TextureResidency,
    DEFAULT_DESKTOP_BUDGET_BYTES, DEFAULT_DETAIL_SIZE, DEFAULT_MOBILE_BUDGET_BYTES,
    DEMOTION_HYSTERESIS_FRAMES, MAX_TIER, MIN_TIER,
};

const FLAGSHIP_FOV_Y: f64 = 58.0 * core::f64::consts::PI / 180.0;
const FLAGSHIP_HEIGHT_PX: u32 = 1800;

fn solid_tex(rgba: [u8; 4], srgb: bool) -> Texture {
    Texture {
        width: 1,
        height: 1,
        pixels: rgba.to_vec(),
        srgb,
    }
}

fn add_box_binding(
    scene: &mut Scene,
    center: Vec3,
    half_extents: Vec3,
    scanned_id: &'static str,
    tile_metres: f64,
    max_tier: u32,
) -> TextureBinding {
    let albedo = scene.add_texture(solid_tex([200, 180, 160, 255], true));
    let surface = scene.add_texture(solid_tex([128, 128, 128, 255], false));
    let detail = scene.add_texture(solid_tex([128, 128, 128, 255], false));
    let mesh = scene.add_mesh(Mesh::cuboid(half_extents * 2.0));
    let mut mat = Material::pbr([1.0, 1.0, 1.0], 0.5, 0.0);
    mat.maps = Maps {
        albedo: Some(albedo),
        metal_rough: Some(surface),
        normal: Some(detail),
        ..Maps::NONE
    };
    scene.add_node(mesh, Mat4::translation(center), mat);
    TextureBinding {
        albedo,
        surface,
        detail,
        source: MaterialSource::Scanned(scanned_id),
        recipe: TextureRecipe::Floorboards,
        seed: 1,
        initial_size: MIN_TIER,
        target_size: max_tier,
        max_tier,
        tile_metres,
    }
}

/// Required acceptance test (`texel_need_wood_floor_at_standing_height == 2029 ± 1`):
/// Worked example: wood floor (`tile_metres = 2.0`) at `d = 1.6 m`, `fov_y = 58°`
/// (`tan 29° = 0.55430905`), `H = 1800 px`:
/// `need = 2.0 * 1800 / (2 * 1.6 * 0.55430905) = 2029.55` → requests tier `2048`.
#[test]
fn texel_need_wood_floor_at_standing_height() {
    let need = texel_need(2.0, 1.6, FLAGSHIP_FOV_Y, FLAGSHIP_HEIGHT_PX);
    assert!(
        (need - 2029.0).abs() <= 1.0,
        "expected 2029 ± 1 texels, got {need:.3}"
    );
    assert_eq!(tier_for_need(need, MAX_TIER), 2048);

    // Also verify through `TextureResidency::step` with a floor AABB 1.6 m below the eye.
    let mut scene = Scene::default();
    let b = add_box_binding(
        &mut scene,
        Vec3::new(0.0, -0.5, 0.0),
        Vec3::new(3.0, 0.5, 3.0),
        "wood-floor",
        2.0,
        2048,
    );
    let mut planner = TextureResidency::new();
    let tiers = planner.step(
        &scene,
        Vec3::new(0.0, 1.6, 0.0),
        FLAGSHIP_FOV_Y,
        FLAGSHIP_HEIGHT_PX,
        &[b],
        &ResidencyBudget::desktop(),
    );
    assert_eq!(tiers, &[2048]);
}

/// Required acceptance test (`texel_need_wood_floor_at_four_metres == 812 ± 1`):
/// Worked example: wood floor (`tile_metres = 2.0`) at `d = 4.0 m`, `fov_y = 58°`,
/// `H = 1800 px`:
/// `need = 2.0 * 1800 / (2 * 4.0 * 0.55430905) = 811.82` → requests tier `1024`.
/// At `d = 10.0 m`: `need = 324.73` → requests tier `512`.
#[test]
fn texel_need_wood_floor_at_four_metres() {
    let need_4m = texel_need(2.0, 4.0, FLAGSHIP_FOV_Y, FLAGSHIP_HEIGHT_PX);
    assert!(
        (need_4m - 812.0).abs() <= 1.0,
        "expected 812 ± 1 texels at 4 m, got {need_4m:.3}"
    );
    assert_eq!(tier_for_need(need_4m, MAX_TIER), 1024);

    let need_10m = texel_need(2.0, 10.0, FLAGSHIP_FOV_Y, FLAGSHIP_HEIGHT_PX);
    assert!((need_10m - 325.0).abs() <= 1.0);
    assert_eq!(tier_for_need(need_10m, MAX_TIER), 512);
}

/// Worked example: fabric (`tile_metres = 0.25`) at `d = 1.0 m`, `fov_y = 58°`,
/// `H = 1800 px`: `need = 0.25 * 1800 / (2 * 1.0 * 0.55430905) = 405.91` →
/// requests tier `512` (never needs 2048 in practice).
#[test]
fn fabric_close_up_needs_only_512() {
    let need = texel_need(0.25, 1.0, FLAGSHIP_FOV_Y, FLAGSHIP_HEIGHT_PX);
    assert!(
        (need - 406.0).abs() <= 1.0,
        "expected 406 ± 1 texels for fabric at 1 m, got {need:.3}"
    );
    assert_eq!(tier_for_need(need, 1024), 512);
}

/// Required acceptance test (`budget_demotes_smallest_need_first == 23_330_768`):
/// Worked example: three 2K-capable materials placed so all three want tier 2048
/// with distinct needs (bindings 0 and 1 closer than binding 2). Under a 24 MiB
/// (`25,165,824 B`) compressed budget:
/// - `[2048, 2048, 2048]` = `33,816,528 B` > 24 MiB
/// - demote smallest need (binding 2) to `1024`: `25,427,920 B` > 24 MiB
/// - demote binding 2 to `512`: `2 * 11,272,176 + 786,416 = 23,330,768 B` ≤ 24 MiB.
#[test]
fn budget_demotes_smallest_need_first() {
    let mut scene = Scene::default();
    let b0 = add_box_binding(
        &mut scene,
        Vec3::new(0.0, 0.0, -1.5),
        Vec3::new(0.5, 0.5, 0.5),
        "wood-floor",
        2.0,
        2048,
    );
    let b1 = add_box_binding(
        &mut scene,
        Vec3::new(0.0, 0.0, -1.8),
        Vec3::new(0.5, 0.5, 0.5),
        "plaster",
        2.0,
        2048,
    );
    let b2 = add_box_binding(
        &mut scene,
        Vec3::new(0.0, 0.0, -2.5),
        Vec3::new(0.5, 0.5, 0.5),
        "stone",
        2.0,
        2048,
    );
    let bindings = [b0, b1, b2];
    let budget = ResidencyBudget::new(24 * 1024 * 1024, 4);

    let mut planner = TextureResidency::new();
    let tiers = planner.step(
        &scene,
        Vec3::ZERO,
        FLAGSHIP_FOV_Y,
        FLAGSHIP_HEIGHT_PX,
        &bindings,
        &budget,
    );
    assert_eq!(tiers, &[2048, 2048, 512]);
    assert_eq!(planner.settled_target_bytes(), 23_330_768);

    // Tie-break check: equal distances/needs demote ascending binding index (index 0 first).
    let mut tie_scene = Scene::default();
    let t0 = add_box_binding(
        &mut tie_scene,
        Vec3::new(0.0, 0.0, -1.5),
        Vec3::new(0.5, 0.5, 0.5),
        "wood-floor",
        2.0,
        2048,
    );
    let t1 = add_box_binding(
        &mut tie_scene,
        Vec3::new(0.0, 0.0, -1.5),
        Vec3::new(0.5, 0.5, 0.5),
        "plaster",
        2.0,
        2048,
    );
    let t2 = add_box_binding(
        &mut tie_scene,
        Vec3::new(0.0, 0.0, -1.5),
        Vec3::new(0.5, 0.5, 0.5),
        "stone",
        2.0,
        2048,
    );
    let mut tie_planner = TextureResidency::new();
    let tie_tiers = tie_planner.step(
        &tie_scene,
        Vec3::ZERO,
        FLAGSHIP_FOV_Y,
        FLAGSHIP_HEIGHT_PX,
        &[t0, t1, t2],
        &budget,
    );
    assert_eq!(tie_tiers, &[512, 2048, 2048]);
}

/// Worked example: voluntary demotion requires `DEMOTION_HYSTERESIS_FRAMES` (30)
/// consecutive low-need frames (`need <= tier / 2`). Stepping away from `d = 1.6 m`
/// (tier `2048`) to `d = 4.0 m` (`need = 812 <= 1024`) keeps tier `2048` for 29
/// frames and drops to `1024` on frame 30; brief return resets the counter.
#[test]
fn demotion_waits_thirty_frames() {
    let mut scene = Scene::default();
    let b = add_box_binding(
        &mut scene,
        Vec3::new(0.0, -0.5, 0.0),
        Vec3::new(3.0, 0.5, 3.0),
        "wood-floor",
        2.0,
        2048,
    );
    let bindings = [b];
    let budget = ResidencyBudget::desktop();
    let mut planner = TextureResidency::new();

    // Frame 0: close-up promotes immediately to 2048.
    assert_eq!(
        planner.step(
            &scene,
            Vec3::new(0.0, 1.6, 0.0),
            FLAGSHIP_FOV_Y,
            FLAGSHIP_HEIGHT_PX,
            &bindings,
            &budget,
        ),
        &[2048]
    );

    // 29 consecutive frames at 4 m (need = 812 <= 1024) stay at 2048.
    for frame in 1..DEMOTION_HYSTERESIS_FRAMES {
        let tiers = planner.step(
            &scene,
            Vec3::new(0.0, 4.0, 0.0),
            FLAGSHIP_FOV_Y,
            FLAGSHIP_HEIGHT_PX,
            &bindings,
            &budget,
        );
        assert_eq!(tiers, &[2048], "demoted early on low-need frame {frame}");
    }

    // Frame 30 triggers demotion to 1024.
    assert_eq!(
        planner.step(
            &scene,
            Vec3::new(0.0, 4.0, 0.0),
            FLAGSHIP_FOV_Y,
            FLAGSHIP_HEIGHT_PX,
            &bindings,
            &budget,
        ),
        &[1024]
    );
}

/// Required acceptance test (`same_camera_path_gives_identical_tiers == 0`):
/// Replaying one camera path through two independent `TextureResidency` planners
/// produces zero differing tier entries across every frame (frame-driven, zero
/// wall-clock dependence).
#[test]
fn same_camera_path_gives_identical_tiers() {
    let mut scene = Scene::default();
    let b0 = add_box_binding(
        &mut scene,
        Vec3::new(0.0, -0.5, 0.0),
        Vec3::new(3.0, 0.5, 3.0),
        "wood-floor",
        2.0,
        2048,
    );
    let b1 = add_box_binding(
        &mut scene,
        Vec3::new(0.0, 1.5, -3.5),
        Vec3::new(3.0, 1.5, 0.2),
        "plaster",
        2.0,
        2048,
    );
    let proc_binding = TextureBinding {
        albedo: TextureId(99),
        surface: TextureId(100),
        detail: TextureId(101),
        source: MaterialSource::Procedural(TextureRecipe::Oak),
        recipe: TextureRecipe::Oak,
        seed: 7,
        initial_size: 64,
        target_size: 1024,
        max_tier: 512,
        tile_metres: 1.0,
    };
    let bindings = [b0, b1, proc_binding];
    let budget = ResidencyBudget::desktop();

    let path = vec![
        Vec3::new(0.0, 5.0, 4.0),
        Vec3::new(0.0, 1.6, 0.0),
        Vec3::new(0.0, 1.6, -2.0),
        Vec3::new(0.0, 4.5, 2.0),
        Vec3::new(0.0, 4.5, 2.0),
        Vec3::new(0.0, 1.4, -1.0),
    ];

    let mut p1 = TextureResidency::new();
    let mut p2 = TextureResidency::new();
    let mut diffs = 0usize;
    for &eye in &path {
        let t1 = p1
            .step(
                &scene,
                eye,
                FLAGSHIP_FOV_Y,
                FLAGSHIP_HEIGHT_PX,
                &bindings,
                &budget,
            )
            .to_vec();
        let t2 = p2
            .step(
                &scene,
                eye,
                FLAGSHIP_FOV_Y,
                FLAGSHIP_HEIGHT_PX,
                &bindings,
                &budget,
            )
            .to_vec();
        assert_eq!(t1[2], 0, "procedural binding must report tier 0");
        for (a, b) in t1.iter().zip(t2.iter()) {
            if a != b {
                diffs += 1;
            }
        }
    }
    assert_eq!(diffs, 0);
    assert_eq!(p1.requested_tiers(), p2.requested_tiers());
}

/// Worked unit checks for `mip_chain_texels`, `tier_bytes`, `ResidencyBudget`
/// presets, and degenerate edge inputs to `texel_need` / `tier_for_need`.
#[test]
fn mip_chain_texels_tier_bytes_and_edge_cases_match_spec() {
    assert_eq!(mip_chain_texels(0), 0);
    assert_eq!(mip_chain_texels(2), 4);
    assert_eq!(mip_chain_texels(256), 87_376);
    assert_eq!(mip_chain_texels(512), 349_520);
    assert_eq!(mip_chain_texels(1024), 1_398_096);
    assert_eq!(mip_chain_texels(2048), 5_592_400);

    let desk = ResidencyBudget::desktop();
    assert_eq!(desk.bytes, DEFAULT_DESKTOP_BUDGET_BYTES);
    assert_eq!(ResidencyBudget::mobile().bytes, DEFAULT_MOBILE_BUDGET_BYTES);
    assert_eq!(ResidencyBudget::new(1000, 0).bytes_per_texel_x4, 4);
    assert_eq!(
        ResidencyBudget::desktop_rgba8_fallback().bytes_per_texel_x4,
        16
    );
    assert_eq!(
        ResidencyBudget::mobile_rgba8_fallback().bytes_per_texel_x4,
        16
    );

    assert_eq!(tier_bytes(0, DEFAULT_DETAIL_SIZE, &desk), 0);
    assert_eq!(tier_bytes(512, DEFAULT_DETAIL_SIZE, &desk), 786_416);
    assert_eq!(tier_bytes(1024, DEFAULT_DETAIL_SIZE, &desk), 2_883_568);
    assert_eq!(tier_bytes(2048, DEFAULT_DETAIL_SIZE, &desk), 11_272_176);
    assert_eq!(
        tier_bytes(
            1024,
            DEFAULT_DETAIL_SIZE,
            &ResidencyBudget::desktop_rgba8_fallback()
        ),
        2_883_568 * 4
    );

    assert_eq!(texel_need(0.0, 1.0, FLAGSHIP_FOV_Y, 1800), 0.0);
    assert_eq!(texel_need(2.0, 1.0, 0.0, 1800), 0.0);
    assert_eq!(texel_need(2.0, 1.0, FLAGSHIP_FOV_Y, 0), 0.0);
    assert_eq!(texel_need(f64::NAN, 1.0, FLAGSHIP_FOV_Y, 1800), 0.0);
    assert_eq!(tier_for_need(f64::NAN, 2048), MIN_TIER);
    assert_eq!(tier_for_need(10.0, 2048), MIN_TIER);
    assert_eq!(tier_for_need(99_999.0, 1024), 1024);
}
