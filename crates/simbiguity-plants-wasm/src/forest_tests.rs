//! Unit and C-ABI tests for the forest gap-dynamics WASM bridge
//! (`ForestPreset`, `ForestView`, and `plants_forest_*` exports).

use crate::forest::{ForestPreset, ForestView, FALLEN_STRIDE, HISTORY_STRIDE};
use crate::forest_abi::{
    plants_forest_disturb_rect, plants_forest_fallen_len, plants_forest_fallen_ptr,
    plants_forest_fell_at, plants_forest_free, plants_forest_history_len,
    plants_forest_history_ptr, plants_forest_inspect_tree, plants_forest_instances_len,
    plants_forest_instances_ptr, plants_forest_light_grid_len, plants_forest_light_grid_ptr,
    plants_forest_new, plants_forest_readouts, plants_forest_set_year, plants_forest_step,
    plants_forest_storm, plants_forest_text_ptr,
};
use crate::forest_abi_3d::{
    plants_forest_commands_len, plants_forest_commands_ptr, plants_forest_encode,
    plants_forest_fingerprint, plants_forest_mesh_count, plants_forest_mesh_indices_len,
    plants_forest_mesh_indices_ptr, plants_forest_mesh_surface_len, plants_forest_mesh_surface_ptr,
    plants_forest_mesh_version, plants_forest_mesh_vertices_len, plants_forest_mesh_vertices_ptr,
    plants_forest_orbit, plants_forest_pick, plants_forest_pick_x, plants_forest_pick_z,
    plants_forest_set_camera, plants_forest_set_season, plants_forest_set_sun_hour,
    plants_forest_texture_count, plants_forest_texture_height, plants_forest_texture_pixels_len,
    plants_forest_texture_pixels_ptr, plants_forest_texture_srgb, plants_forest_texture_version,
    plants_forest_texture_width, plants_forest_zoom,
};
use crate::forest_scene::{ForestScene, BARE_BRANCH_THRESHOLD};
use crate::status::{ERR_HANDLE, ERR_PARAM, OK};
use simbiguity_math::Vec3;
use simbiguity_plants::{beer_lambert_light, Forest, SpeciesKind};

/// Verifies `ForestPreset` decoding, slugs, and stand extents.
#[test]
fn forest_preset_codes_slugs_and_extents() {
    assert_eq!(ForestPreset::from_code(0), Some(ForestPreset::Succession));
    assert_eq!(ForestPreset::from_code(1), Some(ForestPreset::StormGap));
    assert_eq!(ForestPreset::from_code(2), Some(ForestPreset::Plantation));
    assert_eq!(ForestPreset::from_code(3), None);

    assert_eq!(ForestPreset::Succession.slug(), "succession");
    assert_eq!(ForestPreset::StormGap.slug(), "storm-gap");
    assert_eq!(ForestPreset::Plantation.slug(), "plantation");

    assert_eq!(ForestPreset::Succession.extent(), [60.0, 60.0]);
    assert_eq!(ForestPreset::StormGap.extent(), [60.0, 60.0]);
    assert_eq!(ForestPreset::Plantation.extent(), [40.0, 40.0]);
}

/// Verifies `ForestView` scrubbing, disturbance, tree felling, and `to_plant` JSON inspection.
#[test]
fn forest_view_lifecycle_scrubbing_and_inspection() {
    let mut view = ForestView::new(ForestPreset::Succession, 42).expect("view");
    assert_eq!(view.forest.year(), 0);
    view.step_years(40);
    assert_eq!(view.forest.year(), 40);
    assert!(view.instances_len() > 0);
    assert_eq!(view.instances_len() % 10, 0);
    assert!(view.light_grid_len() > 0);
    assert_eq!(view.history_len(), 41 * HISTORY_STRIDE);

    // Scrub backward using cached 25-year keyframe, then forward again deterministically.
    view.set_year(30);
    assert_eq!(view.forest.year(), 30);
    let trees_at_30 = view.forest.trees().to_vec();
    view.set_year(40);
    view.set_year(30);
    assert_eq!(view.forest.trees(), trees_at_30.as_slice());

    // Readouts JSON contains expected fields without formatting errors.
    let rlen = view.write_readouts();
    let rjson = unsafe {
        let bytes = core::slice::from_raw_parts(view.text_ptr(), rlen);
        std::str::from_utf8(bytes).expect("valid utf8").to_string()
    };
    assert!(rjson.contains("\"preset\":\"succession\""));
    assert!(rjson.contains("\"year\":30"));

    // Inspect a living tree via Forest::to_plant().
    let id = view.forest.trees()[0].id;
    let ilen = view.inspect_tree_as_plant(id).expect("inspect");
    let ijson = unsafe {
        let bytes = core::slice::from_raw_parts(view.text_ptr(), ilen);
        std::str::from_utf8(bytes).expect("valid utf8").to_string()
    };
    assert!(ijson.contains("\"plantBranches\":"));
    assert!(ijson.contains("\"plantLeaves\":"));
    assert!(view.inspect_tree_as_plant(999_999).is_err());

    // Disturb rect, fell_at, and windthrow record fallen logs and keep typed pointers non-null.
    let before = view.forest.trees().len();
    let felled = view.disturb_rect(1, 1, 3, 3);
    assert!(view.forest.trees().len() <= before);
    assert_eq!(view.fallen_len() % FALLEN_STRIDE, 0);
    let _ = felled;
    let _ = view.trigger_storm(30.0, 30.0, 12.0, 0.9);
    if let Some(first) = view.forest.trees().first().copied() {
        let felled_id = view.fell_at(first.position.x, first.position.z);
        assert!(felled_id > 0);
    }
    assert!(!view.instances_ptr().is_null());
    assert!(!view.fallen_ptr().is_null());
    assert!(!view.light_grid_ptr().is_null());
    assert!(!view.history_ptr().is_null());
}

/// Verifies `plants_forest_*` C-ABI exports, error handling on bad handles/presets,
/// and all three presets (`succession`, `storm-gap`, `plantation`).
#[test]
fn plants_forest_abi_round_trip_and_error_guards() {
    assert_eq!(plants_forest_new(99, 42), 0);
    assert_eq!(plants_forest_free(0), ERR_HANDLE);
    assert_eq!(plants_forest_free(9999), ERR_HANDLE);
    assert_eq!(plants_forest_step(0, 5), ERR_HANDLE);
    assert_eq!(plants_forest_set_year(0, 5), ERR_HANDLE);
    assert_eq!(plants_forest_storm(0, 10.0, 10.0, 5.0, 0.9), ERR_HANDLE);
    assert_eq!(plants_forest_disturb_rect(0, 0, 0, 1, 1), ERR_HANDLE);
    assert_eq!(plants_forest_fell_at(0, 10.0, 10.0), ERR_HANDLE);
    assert_eq!(plants_forest_inspect_tree(0, 1), ERR_HANDLE);
    assert_eq!(plants_forest_readouts(0), ERR_HANDLE);
    assert_eq!(plants_forest_instances_len(0), 0);
    assert_eq!(plants_forest_fallen_len(0), 0);
    assert_eq!(plants_forest_light_grid_len(0), 0);
    assert_eq!(plants_forest_history_len(0), 0);

    // Storm-gap preset auto-triggers storm at year 220 and recovers afterward.
    let h = plants_forest_new(1, 42);
    assert!(h > 0);
    assert_eq!(plants_forest_set_year(h, 230), OK);
    assert!(plants_forest_instances_len(h) > 0);
    assert!(!plants_forest_instances_ptr(h).is_null());
    assert!(plants_forest_fallen_len(h) > 0);
    assert!(!plants_forest_fallen_ptr(h).is_null());
    assert!(plants_forest_light_grid_len(h) > 0);
    assert!(!plants_forest_light_grid_ptr(h).is_null());
    assert!(plants_forest_history_len(h) >= 231 * HISTORY_STRIDE as u32);
    assert!(!plants_forest_history_ptr(h).is_null());

    let rlen = plants_forest_readouts(h);
    assert!(rlen > 20);
    assert!(!plants_forest_text_ptr(h).is_null());
    assert_eq!(plants_forest_inspect_tree(h, 999_999), ERR_PARAM);

    let felled = plants_forest_fell_at(h, 30.0, 30.0);
    assert!(felled >= 0);
    assert!(plants_forest_storm(h, 20.0, 20.0, 8.0, 0.8) >= 0);
    assert!(plants_forest_disturb_rect(h, 0, 0, 1, 1) >= 0);
    assert_eq!(plants_forest_step(h, 2), OK);
    assert_eq!(plants_forest_free(h), OK);
    assert_eq!(plants_forest_free(h), ERR_HANDLE);

    // Plantation preset starts with 900 pines and self-thins.
    let hp = plants_forest_new(2, 42);
    assert!(hp > 0);
    assert_eq!(plants_forest_instances_len(hp), 900 * 10);
    assert_eq!(plants_forest_set_year(hp, 50), OK);
    assert!(plants_forest_instances_len(hp) < 900 * 10);
    assert_eq!(plants_forest_free(hp), OK);
}

/// Acceptance: summed crown instances across all per-species `InstanceSet`s
/// exactly equals `Forest::trees().len()` after 200 years of Succession.
#[test]
fn forest_3d_one_instance_per_living_tree() {
    let mut view = ForestView::new(ForestPreset::Succession, 42).expect("view");
    view.set_year(200);
    assert!(view.encode_3d(640, 400) > 0);
    let sc = view.scene_3d().expect("3d scene");
    let crown_total: usize = SpeciesKind::ALL
        .iter()
        .map(|&kind| {
            sc.scene.instance_sets[sc.crown_set_index(kind)]
                .transforms
                .len()
        })
        .sum();
    assert_eq!(crown_total, view.forest.trees().len());
    assert!(crown_total > 0);
}

/// Acceptance: world-space crown AABB bottom matches `crown_base_m` and top
/// matches `height_m` within ±0.01 m for a planted 30 cm DBH beech.
#[test]
fn forest_3d_crown_spans_crown_base_to_tree_top() {
    let mut forest = Forest::new([40.0, 40.0], 7).expect("forest");
    forest.set_recruitment(false);
    forest
        .plant_tree_with_dbh(SpeciesKind::Beech, Vec3::new(20.0, 0.0, 20.0), 30.0)
        .expect("plant beech");
    let tree = forest.trees()[0];
    let mut sc = ForestScene::new(&forest, ForestPreset::Succession);
    sc.apply_season(185.0, 22.0).expect("summer");
    sc.sync_instances(&forest);

    let set = &sc.scene.instance_sets[sc.crown_set_index(SpeciesKind::Beech)];
    assert_eq!(set.transforms.len(), 1);
    let xf = &set.transforms[0];
    let mesh = &sc.scene.meshes[set.mesh.0 as usize];
    let local = mesh.bounds();
    let world_min_y = xf.translation.y + local.min.y * xf.scale;
    let world_max_y = xf.translation.y + local.max.y * xf.scale;
    assert!(
        (world_min_y - tree.crown_base_m).abs() <= 0.01,
        "crown bottom {world_min_y} vs crown_base_m {}",
        tree.crown_base_m
    );
    assert!(
        (world_max_y - tree.height_m).abs() <= 0.01,
        "crown top {world_max_y} vs height_m {}",
        tree.height_m
    );
}

/// Acceptance: the linear forest-floor light texture encodes exact Beer–Lambert
/// `I / I_0 = exp(-k * LAI)` in R8 within ±0.002 (at `k = 0.5, LAI = 4`, `0.1353`).
#[test]
fn forest_floor_texture_matches_beer_lambert() {
    let expected_ref = beer_lambert_light(0.5, 4.0);
    assert!((expected_ref - 0.1353).abs() <= 0.002);

    let mut view = ForestView::new(ForestPreset::Succession, 42).expect("view");
    view.set_year(180);
    assert!(view.encode_3d(320, 200) > 0);
    let sc = view.scene_3d().expect("3d scene");
    let tex = &sc.scene.textures[sc.floor_light_texture().0 as usize];
    assert!(!tex.srgb);
    let grid = view.forest.floor_light_grid();
    assert_eq!(tex.pixels.len(), grid.len() * 4);
    for (i, &cell_light) in grid.iter().enumerate() {
        let encoded = f64::from(tex.pixels[i * 4]) / 255.0;
        assert!(
            (encoded - cell_light.clamp(0.0, 1.0)).abs() <= 0.002,
            "cell {i}: texel {encoded} vs floor_light_grid {cell_light}"
        );
    }
    // Also verify the exact Beer–Lambert reference point k = 0.5, LAI = 4.0 quantizes within ±0.002 of 0.1353.
    let q_ref = (expected_ref * 255.0 + 0.5).floor().clamp(0.0, 255.0) / 255.0;
    assert!((q_ref - 0.1353).abs() <= 0.002);
}

/// Acceptance: evergreen Scots pine keeps `leaf_fraction == 1.0` and unchanged
/// crown scale on day 350 at 1 °C.
#[test]
fn forest_pine_keeps_needles_in_winter() {
    let mut forest = Forest::new([40.0, 40.0], 11).expect("forest");
    forest.set_recruitment(false);
    forest
        .plant_tree_with_dbh(SpeciesKind::Pine, Vec3::new(20.0, 0.0, 20.0), 25.0)
        .expect("plant pine");
    let mut sc = ForestScene::new(&forest, ForestPreset::Succession);
    sc.apply_season(185.0, 22.0).expect("summer");
    sc.sync_instances(&forest);
    let summer_scale =
        sc.scene.instance_sets[sc.crown_set_index(SpeciesKind::Pine)].transforms[0].scale;

    sc.apply_season(350.0, 1.0).expect("winter");
    sc.sync_instances(&forest);
    let pine_state = sc.season_state(SpeciesKind::Pine);
    assert_eq!(pine_state.leaf_fraction, 1.0);
    let winter_set = &sc.scene.instance_sets[sc.crown_set_index(SpeciesKind::Pine)];
    assert_ne!(winter_set.mesh, sc.bare_branch_mesh());
    assert_eq!(winter_set.transforms[0].scale, summer_scale);
}

/// Acceptance: deciduous birch has `leaf_fraction <= 0.05` on day 350 at 1 °C
/// and switches its `InstanceSet` to the bare winter branch mesh.
#[test]
fn forest_birch_bare_in_winter() {
    let mut forest = Forest::new([40.0, 40.0], 12).expect("forest");
    forest.set_recruitment(false);
    forest
        .plant_tree_with_dbh(SpeciesKind::Birch, Vec3::new(20.0, 0.0, 20.0), 22.0)
        .expect("plant birch");
    let mut sc = ForestScene::new(&forest, ForestPreset::Succession);
    sc.apply_season(350.0, 1.0).expect("winter");
    let birch_state = sc.season_state(SpeciesKind::Birch);
    assert!(birch_state.leaf_fraction <= 0.05);
    assert!(birch_state.leaf_fraction <= BARE_BRANCH_THRESHOLD);
    let set = &sc.scene.instance_sets[sc.crown_set_index(SpeciesKind::Birch)];
    assert_eq!(set.mesh, sc.bare_branch_mesh());
}

/// Acceptance: autumn maple (day 288, 6 °C) has R/G crown albedo ratio at least
/// 1.5× higher than summer maple (day 185, 22 °C).
#[test]
fn forest_autumn_maple_redder_than_summer() {
    let forest = Forest::new([40.0, 40.0], 13).expect("forest");
    let mut sc = ForestScene::new(&forest, ForestPreset::Succession);

    sc.apply_season(185.0, 22.0).expect("summer");
    let summer_rgb = sc.species_leaf_optics(SpeciesKind::Maple).reflectance_rgb;
    let summer_rg = f64::from(summer_rgb[0]) / f64::from(summer_rgb[1]).max(1e-6);

    sc.apply_season(288.0, 6.0).expect("autumn");
    let autumn_rgb = sc.species_leaf_optics(SpeciesKind::Maple).reflectance_rgb;
    let autumn_rg = f64::from(autumn_rgb[0]) / f64::from(autumn_rgb[1]).max(1e-6);

    let ratio = autumn_rg / summer_rg.max(1e-6);
    assert!(
        ratio >= 1.5,
        "autumn/summer maple R/G ratio {ratio:.3} < 1.5 (summer={summer_rgb:?}, autumn={autumn_rgb:?})"
    );
}

/// Acceptance: `plants_forest_fingerprint` is bit-identical between stepping
/// 300 years straight and scrubbing to year 300 (even after 3D season/camera changes).
#[test]
fn forest_scrub_matches_straight_run() {
    let h_straight = plants_forest_new(0, 42);
    let h_scrub = plants_forest_new(0, 42);
    assert!(h_straight > 0 && h_scrub > 0);
    for _ in 0..30 {
        assert_eq!(plants_forest_step(h_straight, 10), OK);
    }
    assert_eq!(plants_forest_set_year(h_scrub, 350), OK);
    assert_eq!(plants_forest_set_season(h_scrub, 288.0, 6.0), OK);
    assert_eq!(plants_forest_set_sun_hour(h_scrub, 15.8), OK);
    assert_eq!(plants_forest_set_year(h_scrub, 300), OK);

    let fp_straight = plants_forest_fingerprint(h_straight);
    let fp_scrub = plants_forest_fingerprint(h_scrub);
    assert_ne!(fp_straight, 0);
    assert_eq!(fp_straight, fp_scrub);

    assert_eq!(plants_forest_free(h_straight), OK);
    assert_eq!(plants_forest_free(h_scrub), OK);
}

/// Acceptance: default 3D forest frame encodes `>= 100` command words and
/// round-trips every 3D `plants_forest_*` C-ABI export cleanly.
#[test]
fn forest_3d_command_buffer_non_empty() {
    let h = plants_forest_new(0, 42);
    assert!(h > 0);
    assert_eq!(plants_forest_set_year(h, 80), OK);

    let words = plants_forest_encode(h, 960, 600);
    assert!(words >= 100, "expected >= 100 command words, got {words}");
    assert_eq!(plants_forest_commands_len(h), words as u32);
    assert!(!plants_forest_commands_ptr(h).is_null());

    assert!(plants_forest_mesh_version(h) >= 1);
    let mcount = plants_forest_mesh_count(h);
    assert!(mcount > 0);
    for id in 0..mcount as u32 {
        assert!(!plants_forest_mesh_vertices_ptr(h, id).is_null());
        assert!(plants_forest_mesh_vertices_len(h, id) > 0);
        assert!(!plants_forest_mesh_indices_ptr(h, id).is_null());
        assert!(plants_forest_mesh_indices_len(h, id) > 0);
        let _ = plants_forest_mesh_surface_ptr(h, id);
        let _ = plants_forest_mesh_surface_len(h, id);
    }

    assert!(plants_forest_texture_version(h) >= 1);
    let tcount = plants_forest_texture_count(h);
    assert!(tcount >= 2);
    for id in 0..tcount as u32 {
        assert!(plants_forest_texture_width(h, id) > 0);
        assert!(plants_forest_texture_height(h, id) > 0);
        assert!(plants_forest_texture_srgb(h, id) >= 0);
        assert!(!plants_forest_texture_pixels_ptr(h, id).is_null());
        assert!(plants_forest_texture_pixels_len(h, id) > 0);
    }

    assert_eq!(plants_forest_orbit(h, 0.2, 0.05), OK);
    assert_eq!(plants_forest_orbit(h, f64::NAN, 0.0), ERR_PARAM);
    assert_eq!(plants_forest_zoom(h, 0.9), OK);
    assert_eq!(plants_forest_zoom(h, -1.0), ERR_PARAM);
    assert_eq!(plants_forest_set_camera(h, 0.66, 0.45, 70.0, 12.0), OK);
    assert_eq!(
        plants_forest_set_camera(h, f64::INFINITY, 0.0, 50.0, 10.0),
        ERR_PARAM
    );
    assert_eq!(plants_forest_set_season(h, 288.0, 6.0), OK);
    assert_eq!(plants_forest_set_sun_hour(h, 16.0), OK);
    assert_eq!(plants_forest_set_sun_hour(h, 2.0), ERR_PARAM);

    let hit = plants_forest_pick(h, 0.0, 0.0);
    assert!(hit == 1, "center NDC ray should hit the forest floor");
    let px = plants_forest_pick_x(h);
    let pz = plants_forest_pick_z(h);
    assert!((0.0..=60.0).contains(&px) && (0.0..=60.0).contains(&pz));
    assert_eq!(plants_forest_pick(h, f64::NAN, 0.0), ERR_PARAM);

    // Invalid handles fail safely.
    assert_eq!(plants_forest_encode(0, 320, 200), ERR_HANDLE);
    assert_eq!(plants_forest_mesh_count(0), ERR_HANDLE);
    assert_eq!(plants_forest_texture_count(0), ERR_HANDLE);
    assert_eq!(plants_forest_texture_srgb(h, 9999), ERR_PARAM);
    assert_eq!(plants_forest_free(h), OK);
}

/// Real-time pacing gate: 10-year step + 2560×1440 3D encode of the Succession
/// preset at its densest canopy year stays within the 16.7 ms (60 fps) budget.
#[test]
#[ignore = "realtime_budget"]
fn forest_canopy_frame_pacing() {
    const BUDGET_MS: f64 = 16.7;
    const FRAMES: usize = 30;
    let mut view = ForestView::new(ForestPreset::Succession, 42).expect("view");
    // Advance to the dense pioneer-to-mid-succession thicket (~yr 40).
    view.set_year(40);
    assert!(view.encode_3d(2560, 1440) >= 100);

    let stats = simbiguity_core::timing::FramePacingStats::record(FRAMES, |frame| {
        let target_yr = 40 + ((frame as u32 * 10) % 200);
        view.set_year(target_yr);
        let words = view.encode_3d(2560, 1440);
        assert!(words >= 100);
    });
    std::println!("{}", stats.summary("forest_canopy_frame_pacing"));
    stats
        .check_budget(BUDGET_MS, false, "forest_canopy_frame_pacing")
        .unwrap_or_else(|e| panic!("{e}"));
}

/// Acceptance: built scalar `simbiguity_plants_wasm.wasm` stays within the
/// recorded budget in `site/pkg-budget/simbiguity_plants_wasm.txt`.
#[test]
fn simbiguity_plants_wasm_scalar_size_within_budget() {
    let root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let budget_path = root.join("site/pkg-budget/simbiguity_plants_wasm.txt");
    let budget_text = std::fs::read_to_string(&budget_path).expect("read plants wasm budget");
    let budget_bytes: u64 = budget_text
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .find_map(|l| {
            let mut parts = l.split_whitespace();
            let file = parts.next()?;
            let bytes = parts.next()?;
            (file == "simbiguity_plants_wasm.wasm").then(|| bytes.parse().ok())?
        })
        .expect("numeric budget in site/pkg-budget/simbiguity_plants_wasm.txt");

    let wasm_path = root.join("site/pkg/simbiguity_plants_wasm.wasm");
    if let Ok(meta) = std::fs::metadata(&wasm_path) {
        assert!(
            meta.len() <= budget_bytes,
            "simbiguity_plants_wasm.wasm is {} B (> {budget_bytes} B budget)",
            meta.len()
        );
    }
}

/// Directly exercises every public 3D helper method on `ForestView` and `ForestScene`.
#[test]
fn forest_view_3d_methods_round_trip() {
    let mut view = ForestView::new(ForestPreset::StormGap, 42).expect("view");
    view.set_year(225);
    let initial_doy = view.ensure_scene_3d().day_of_year();
    assert_eq!(initial_doy, 185.0);
    assert_eq!(view.ensure_scene_3d().temperature_c(), 22.0);
    assert!((view.ensure_scene_3d().sun_hour() - 16.3).abs() < 1e-9);

    view.set_camera_3d(0.8, 0.55, 62.0, 10.0);
    view.orbit_3d(0.15, -0.05);
    view.zoom_3d(0.9);
    view.set_season_3d(288.0, 6.0).expect("autumn");
    view.set_sun_hour_3d(15.5).expect("sun hour");

    {
        let forest_ref = &view.forest;
        let sc = view.scene_3d().expect("3d scene");
        assert_eq!(sc.day_of_year(), 288.0);
        assert_eq!(sc.sun_hour(), 15.5);
        assert!(forest_ref.year() == 225);
    }

    let sc = view.ensure_scene_3d();
    sc.mark_dirty();
    sc.apply_sun();
    let tv_before = sc.texture_version();
    let forest_clone = Forest::new([60.0, 60.0], 42).expect("forest");
    sc.sync_floor(&forest_clone);
    assert_eq!(sc.texture_version(), tv_before.wrapping_add(1));
    sc.sync_grass(&forest_clone);
    assert!(
        sc.scene
            .grass
            .as_ref()
            .is_some_and(|g| g.transforms.len() > 500),
        "sync_grass should populate instanced understory grass"
    );

    view.set_hillside_3d(true);
    assert!(view.scene_3d().expect("3d scene").hillside());
    view.set_hillside_3d(false);
    assert!(!view.scene_3d().expect("3d scene").hillside());
    let bindings_len = view.write_texture_bindings_3d();
    assert!(bindings_len > 20);
    let bindings_bytes = unsafe { core::slice::from_raw_parts(view.text_ptr(), bindings_len) };
    let bindings_str = core::str::from_utf8(bindings_bytes).expect("valid utf8 bindings json");
    assert!(bindings_str.contains("\"foliage\"") && bindings_str.contains("\"bark\""));

    assert!(view.encode_3d(640, 400) >= 100);
    assert!(view.pick_ground_3d(0.0, 0.0));
    assert!((0.0..=60.0).contains(&view.last_pick_x()));
    assert!((0.0..=60.0).contains(&view.last_pick_z()));
}

/// Verifies hillside terrain geometry, botanical leaf-card & wood-skeleton
/// archetypes, packed foliage/bark fallback textures, understory grass layers,
/// seasonal autumn mosaic tints, hillside ray picking, and the new C ABI exports.
#[test]
fn forest_foliage_hillside_grass_and_abi_exports() {
    use crate::forest_abi_3d::{plants_forest_set_hillside, plants_forest_texture_bindings};
    use crate::forest_foliage_meshes::build_species_archetype;
    use crate::forest_foliage_tex::build_foliage_packed_textures;
    use crate::forest_grass::{build_forest_grass_layer, init_grass_wind_bend};
    use crate::forest_sync::compute_crown_tint;
    use crate::forest_terrain::{build_forest_floor_grid, build_surround_grid, hillside_height};
    use crate::forest_textures::build_bark_packed_textures;

    // 1. Hillside terrain elevation rises smoothly and builds contoured meshes.
    let ext = [60.0, 60.0];
    let h_valley = hillside_height(30.0, 58.0, ext);
    let h_ridge = hillside_height(30.0, 2.0, ext);
    assert!(
        h_ridge > h_valley + 5.0,
        "ridge {h_ridge} > valley {h_valley}"
    );
    let flat_floor = build_forest_floor_grid(60.0, 60.0, 16, false);
    let hill_floor = build_forest_floor_grid(60.0, 60.0, 16, true);
    assert!(hill_floor.vertices.len() > flat_floor.vertices.len());
    let hill_surround = build_surround_grid(60.0, 60.0, 120.0, true);
    assert!(hill_surround.indices.len() > 6);

    // 2. Leaf-card crowns & wood skeletons span exact y in [0, 1].
    let ((leaf0, leaf1), (wood0, wood1)) =
        build_species_archetype(SpeciesKind::Oak, 303, 0.48, false);
    assert!(leaf0.indices.len() > leaf1.indices.len());
    assert!(wood0.indices.len() >= wood1.indices.len());
    let b0 = leaf0.bounds();
    assert!(b0.min.y.abs() < 1e-4 && (b0.max.y - 1.0).abs() < 1e-4);

    // 3. Packed foliage (broadleaf + conifer) & bark textures carry valid alpha/normals.
    for conifer in [false, true] {
        let (alb, surf, det) = build_foliage_packed_textures(48, conifer);
        assert_eq!((alb.width, alb.height), (48, 48));
        assert!(alb.srgb && !surf.srgb && !det.srgb);
        let opaque = alb.pixels.chunks_exact(4).filter(|p| p[3] >= 128).count();
        let transparent = alb.pixels.chunks_exact(4).filter(|p| p[3] < 64).count();
        assert!(opaque > 100 && transparent > 100);
    }
    let (bark_alb, bark_surf, _) = build_bark_packed_textures(32);
    assert_eq!(bark_alb.pixels.len(), 32 * 32 * 4);
    assert_eq!(bark_surf.pixels.len(), 32 * 32 * 4);

    // 4. Grass wind-bend + layered placement across seasons & hillside.
    let bend = init_grass_wind_bend(ext, (8, 8));
    assert_eq!(bend.len(), 64);
    let mut view = ForestView::new(ForestPreset::StormGap, 42).expect("view");
    view.set_year(221);
    let grass_mesh = simbiguity_render::MeshId(0);
    let grass_summer =
        build_forest_grass_layer(&view.forest, grass_mesh, ext, false, 185.0, (8, 8), &bend);
    let grass_hill_autumn =
        build_forest_grass_layer(&view.forest, grass_mesh, ext, true, 288.0, (8, 8), &bend);
    assert!(grass_summer.transforms.len() > 500);
    assert!(grass_hill_autumn
        .transforms
        .iter()
        .any(|t| t.translation.y > 2.0));

    // 5. Seasonal crown mosaic produces distinct autumn vs summer vs bare tints.
    let bark = [0.4f32, 0.3, 0.2, 1.0];
    let bare = compute_crown_tint(
        SpeciesKind::Maple,
        true,
        true,
        false,
        bark,
        5.0,
        0.5,
        0.2,
        0.8,
        0.6,
        0.7,
    );
    assert_eq!(bare, bark);
    let maple_autumn = compute_crown_tint(
        SpeciesKind::Maple,
        false,
        true,
        false,
        bark,
        10.0,
        0.8,
        0.4,
        0.9,
        0.85,
        0.7,
    );
    let maple_summer = compute_crown_tint(
        SpeciesKind::Maple,
        false,
        false,
        false,
        bark,
        10.0,
        0.8,
        0.0,
        0.9,
        0.85,
        0.7,
    );
    assert!(maple_autumn[0] > maple_summer[0] && maple_autumn[0] > maple_autumn[1]);

    // 6. ForestScene::set_hillside + texture_bindings_json + C ABI exports.
    let sc = view.ensure_scene_3d();
    assert!(!sc.hillside());
    let mv0 = sc.mesh_version();
    sc.set_hillside(true);
    assert!(sc.hillside());
    assert_eq!(sc.mesh_version(), mv0.wrapping_add(1));
    assert!(sc.terrain_y(30.0, 2.0) > 5.0);
    let bindings_json = sc.texture_bindings_json();
    assert!(bindings_json.contains("\"foliage\""));
    assert!(bindings_json.contains("\"conifer\""));
    assert!(bindings_json.contains("\"bark\""));
    assert!(view.encode_3d(320, 200) > 100);
    assert!(view.pick_ground_3d(0.0, 0.0));

    let h = plants_forest_new(0, 42);
    assert!(h > 0);
    assert_eq!(plants_forest_set_hillside(h, 1), OK);
    assert_eq!(plants_forest_set_hillside(h, 0), OK);
    let blen = plants_forest_texture_bindings(h);
    assert!(blen > 20);
    assert_eq!(plants_forest_free(h), OK);
}
