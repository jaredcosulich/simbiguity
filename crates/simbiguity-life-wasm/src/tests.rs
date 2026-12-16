use std::string::String;

use crate::charts::{auto_bounds, phase_bounds};
use crate::cross::build_cross_report;
use crate::daisyworld_readouts::{daisyworld_status, sweep_viable_summary, write_daisyworld_json};
use crate::readouts::{
    format_gamete, write_cross_json, write_cycles_json, write_garden_json, CrossReport,
};
use crate::status::{ERR_HANDLE, ERR_PARAM, OK};
use crate::{
    life_abi_version, life_commands_len, life_commands_ptr, life_draw, life_free, life_labels_len,
    life_labels_ptr, life_last_error_len, life_last_error_ptr, life_mesh_count,
    life_mesh_indices_len, life_mesh_indices_ptr, life_mesh_vertices_len, life_mesh_vertices_ptr,
    life_new, life_readouts, life_run_season, life_set_cross, life_set_cycles, life_set_daisyworld,
    life_set_garden, life_set_spatial, life_spatial_action, life_spatial_rgba_len,
    life_spatial_rgba_ptr, life_step, life_text_ptr, SceneKind, ABI_VERSION,
};
use simbiguity_life::{
    Allele, Daisyworld, DaisyworldSweepPoint, Garden, Gene, LotkaVolterra, Phenotype,
    TraitExpression,
};
use simbiguity_plot::Series;

fn read_text(ptr: *const u8, len: usize) -> String {
    assert!(!ptr.is_null());
    let slice = unsafe { std::slice::from_raw_parts(ptr, len) };
    String::from_utf8(slice.to_vec()).unwrap()
}

/// The life WASM FFI bridge validates ABI version, handle lifecycle, error
/// buffers, mesh/label output buffers, and Lotka-Volterra JSON readouts end to
/// end.
#[test]
fn ffi_lifecycle_and_error_paths() {
    assert_eq!(life_abi_version(), ABI_VERSION);
    assert_eq!(life_new(99, 1), 0);
    let err = read_text(life_last_error_ptr(), life_last_error_len() as usize);
    assert!(err.contains("scene kind"));

    assert_eq!(life_free(0), ERR_HANDLE);
    assert_eq!(life_step(0, 0.1), ERR_HANDLE);
    assert_eq!(life_run_season(9999, 10.0), ERR_HANDLE);

    let h = life_new(0, 42);
    assert!(h > 0);
    assert_eq!(life_step(h, -1.0), ERR_PARAM);
    assert_eq!(life_step(h, 0.0), OK);
    assert_eq!(life_step(h, 0.2), OK);
    assert_eq!(life_run_season(h, 0.0), ERR_PARAM);
    assert_eq!(life_set_cycles(h, -1.0, 2.0, 1.1, 0.4, 0.1, 0.4), ERR_PARAM);
    assert_eq!(life_set_cycles(h, 4.0, 2.75, 1.1, 0.4, 0.1, 0.4), OK);
    assert_eq!(life_draw(h, 2, 300.0, 200.0), ERR_PARAM);
    assert_eq!(life_draw(h, 0, 0.0, 200.0), ERR_PARAM);

    assert_eq!(life_draw(h, 0, 320.0, 200.0), OK);
    assert!(life_mesh_count(h) > 0);
    assert!(!life_mesh_vertices_ptr(h, 0).is_null());
    assert!(life_mesh_vertices_len(h, 0) > 0);
    assert!(!life_mesh_indices_ptr(h, 0).is_null());
    assert!(life_mesh_indices_len(h, 0) > 0);
    assert_eq!(life_mesh_vertices_len(h, 999), 0);
    assert_eq!(life_mesh_indices_len(h, 999), 0);
    assert!(!life_commands_ptr(h).is_null());
    assert!(life_commands_len(h) > 0);
    assert!(!life_labels_ptr(h).is_null());
    assert!(life_labels_len(h) > 0);

    assert_eq!(life_draw(h, 1, 320.0, 200.0), OK);
    let len = life_readouts(h);
    assert!(len > 0);
    let json = read_text(life_text_ptr(h), len as usize);
    assert!(json.contains("\"scene\":\"cycles\""));
    assert!(json.contains("\"eq_prey\":4.000"));

    assert_eq!(life_free(h), OK);
    assert_eq!(life_free(h), ERR_HANDLE);
}

/// The Garden WASM scene renders balanced and collapsed 90-day seasons and
/// reports accurate extinction flags and status text in its JSON readouts.
#[test]
fn garden_scene_balanced_and_collapsed_charts_and_readouts() {
    let h = life_new(1, 42);
    assert!(h > 0);
    assert_eq!(life_draw(h, 0, 320.0, 200.0), OK);
    assert_eq!(life_draw(h, 1, 320.0, 200.0), OK);
    let len = life_readouts(h);
    let balanced = read_text(life_text_ptr(h), len as usize);
    assert!(balanced.contains("\"all_alive\":true"));
    assert!(balanced.contains("Thriving balance"));

    assert_eq!(life_set_garden(h, -5.0, 10.0, 2.0), ERR_PARAM);
    assert_eq!(life_set_garden(h, 520.0, 4.0, 28.0), OK);
    let len2 = life_readouts(h);
    let collapsed = read_text(life_text_ptr(h), len2 as usize);
    assert!(collapsed.contains("\"ladybirds_extinct\":true"));
    assert!(collapsed.contains("Collapsed"));

    assert_eq!(life_free(h), OK);
}

/// The Vines and Mendel WASM scenes exercise all cross modes, emit Punnett
/// square JSON, and reproduce Mendel's historical 7324-pea chi-squared readout.
#[test]
fn vines_and_mendel_scenes_cover_all_cross_modes() {
    let hv = life_new(2, 42);
    assert!(hv > 0);
    assert_eq!(life_step(hv, 0.5), OK);
    assert_eq!(life_set_cross(hv, 0, 1, 1, 20, 42), OK);
    assert_eq!(life_draw(hv, 0, 320.0, 200.0), OK);
    assert_eq!(life_draw(hv, 1, 320.0, 200.0), OK);
    let len = life_readouts(hv);
    let vines_json = read_text(life_text_ptr(hv), len as usize);
    assert!(vines_json.contains("\"scene\":\"vines\""));
    assert!(vines_json.contains("\"punnett_cells\""));
    assert!(vines_json.contains("cerulean blue"));
    assert_eq!(life_free(hv), OK);

    let hm = life_new(3, 42);
    assert!(hm > 0);
    assert_eq!(life_draw(hm, 0, 320.0, 200.0), OK);
    assert_eq!(life_draw(hm, 1, 320.0, 200.0), OK);
    let len_hist = life_readouts(hm);
    let hist_json = read_text(life_text_ptr(hm), len_hist as usize);
    assert!(hist_json.contains("\"total\":7324"));
    assert!(hist_json.contains("\"chi_squared\":0.263"));

    // Monohybrid seeded (AA x AA single-category path) and dihybrid (mode 2).
    assert_eq!(life_set_cross(hm, 1, 0, 0, 20, 99), OK);
    assert_eq!(life_set_cross(hm, 1, 2, 1, 200, 99), OK);
    assert_eq!(life_set_cross(hm, 2, 1, 1, 400, 99), OK);
    assert_eq!(life_set_cross(hm, 2, 0, 2, 20, 99), OK);
    assert_eq!(life_set_cross(hm, 2, 3, 4, 20, 99), OK);
    let len_di = life_readouts(hm);
    let di_json = read_text(life_text_ptr(hm), len_di as usize);
    assert!(di_json.contains("\"cross_mode\":2"));
    assert_eq!(life_free(hm), OK);
}

/// Phenotype tone classification, garden extinction status messages, JSON
/// serializers, and empty/populated chart auto-bounds cover every branch.
#[test]
fn readout_tones_status_branches_and_chart_bounds() {
    assert_eq!(SceneKind::Cycles.slug(), "cycles");
    assert_eq!(SceneKind::Garden.slug(), "garden");
    assert_eq!(SceneKind::Vines.slug(), "vines");
    assert_eq!(SceneKind::Mendel.slug(), "mendel");

    let genes = [Gene::mendel_seed_shape(), Gene::mendel_seed_colour()];
    assert_eq!(
        format_gamete(&[Allele::Dominant, Allele::Recessive], &genes),
        "Ry"
    );

    assert_eq!(
        CrossReport::tone_for(&Phenotype {
            traits: std::vec![TraitExpression::Dominant]
        }),
        "dominant"
    );
    assert_eq!(
        CrossReport::tone_for(&Phenotype {
            traits: std::vec![TraitExpression::Intermediate]
        }),
        "intermediate"
    );
    assert_eq!(
        CrossReport::tone_for(&Phenotype {
            traits: std::vec![TraitExpression::Recessive]
        }),
        "recessive"
    );
    assert_eq!(
        CrossReport::tone_for(&Phenotype {
            traits: std::vec![TraitExpression::Dominant, TraitExpression::Dominant]
        }),
        "dom-dom"
    );
    assert_eq!(
        CrossReport::tone_for(&Phenotype {
            traits: std::vec![TraitExpression::Dominant, TraitExpression::Recessive]
        }),
        "dom-rec"
    );
    assert_eq!(
        CrossReport::tone_for(&Phenotype {
            traits: std::vec![TraitExpression::Recessive, TraitExpression::Dominant]
        }),
        "rec-dom"
    );
    assert_eq!(
        CrossReport::tone_for(&Phenotype {
            traits: std::vec![TraitExpression::Recessive, TraitExpression::Recessive]
        }),
        "recessive"
    );

    let mut out = String::new();
    let g_no_aphids = Garden::conservatory(0.0, 10.0, 2.0).unwrap();
    write_garden_json(&mut out, &g_no_aphids, (0.0, 10.0, 2.0), 0.0);
    assert!(out.contains("aphids driven extinct"));

    let g_no_lady = Garden::conservatory(400.0, 0.0, 2.0).unwrap();
    write_garden_json(&mut out, &g_no_lady, (400.0, 0.0, 2.0), 400.0);
    assert!(out.contains("ladybirds driven extinct"));

    let g_no_birds = Garden::conservatory(400.0, 20.0, 0.0).unwrap();
    write_garden_json(&mut out, &g_no_birds, (400.0, 20.0, 0.0), 400.0);
    assert!(out.contains("birds departed"));

    let g_stressed = Garden::conservatory(600.0, 35.0, 4.0).unwrap();
    write_garden_json(&mut out, &g_stressed, (600.0, 35.0, 4.0), 1800.0);
    assert!(out.contains("Stressed"));

    let lv = LotkaVolterra::classic(6.0, 1.8).unwrap();
    write_cycles_json(&mut out, &lv, lv.invariant());
    assert!(out.contains("\"scene\":\"cycles\""));

    let report = build_cross_report(0, 1, 1, 20, 42).unwrap();
    write_cross_json(&mut out, "vines", &report);
    assert!(out.contains("\"scene\":\"vines\""));

    let empty = Series::new(8);
    assert_eq!(auto_bounds(&[&empty], 10.0, 5.0), (0.0, 10.0, 0.0, 5.0));
    let mut s = Series::new(8);
    s.push(1.0, 2.0);
    s.push(5.0, 8.0);
    let pb = phase_bounds(&s, 2.0, 3.0);
    assert!(pb.1 > 5.0 && pb.3 > 8.0);
}

/// The Daisyworld WASM scene exposes `SceneKind::Daisyworld`, `life_set_daisyworld`,
/// temperature and coverage plots, lifeless vs living readouts, and status labels.
#[test]
fn daisyworld_scene_charts_readouts_and_errors() {
    assert_eq!(SceneKind::from_code(4), Some(SceneKind::Daisyworld));
    assert_eq!(SceneKind::from_code(5), Some(SceneKind::Spatial));
    assert_eq!(SceneKind::from_code(6), None);
    assert_eq!(SceneKind::Daisyworld.slug(), "daisyworld");
    assert_eq!(SceneKind::Spatial.slug(), "spatial");

    let h = life_new(4, 42);
    assert!(h > 0);

    // Living planet at L = 1.0: both charts build meshes and readouts report regulation.
    assert_eq!(life_set_daisyworld(h, 1.0, 0), OK);
    assert_eq!(life_step(h, 1.0), OK);
    assert_eq!(life_draw(h, 0, 420.0, 220.0), OK);
    assert!(life_mesh_count(h) > 0);
    assert_eq!(life_draw(h, 1, 420.0, 220.0), OK);
    assert!(life_mesh_count(h) > 0);
    assert_eq!(life_draw(h, 2, 420.0, 220.0), ERR_PARAM);

    let len = life_readouts(h);
    assert!(len > 0);
    let json = read_text(life_text_ptr(h), len as usize);
    assert!(json.contains("\"scene\":\"daisyworld\""));
    assert!(json.contains("\"lifeless\":false"));
    assert!(json.contains("Self-regulating mix"));

    // Lifeless planet baseline
    assert_eq!(life_set_daisyworld(h, 1.0, 1), OK);
    assert_eq!(life_draw(h, 0, 420.0, 220.0), OK);
    let len_bare = life_readouts(h);
    let bare_json = read_text(life_text_ptr(h), len_bare as usize);
    assert!(bare_json.contains("\"lifeless\":true"));
    assert!(bare_json.contains("Lifeless bare planet"));

    // Collapse at high luminosity and invalid negative luminosity
    assert_eq!(life_set_daisyworld(h, 1.75, 0), OK);
    let len_hot = life_readouts(h);
    let hot_json = read_text(life_text_ptr(h), len_hot as usize);
    assert!(hot_json.contains("Thermal collapse"));

    assert_eq!(life_set_daisyworld(h, -0.5, 0), ERR_PARAM);
    assert_eq!(life_set_daisyworld(h, f64::NAN, 0), ERR_PARAM);
    assert_eq!(life_free(h), OK);

    // Direct helper tests for daisyworld_readouts
    let empty_summary = sweep_viable_summary(&[]);
    assert_eq!(empty_summary.spread_k, 0.0);
    let sample_sweep = [
        DaisyworldSweepPoint {
            luminosity: 0.75,
            planet_temp_c: 20.0,
            bare_temp_c: 5.0,
            black_coverage: 0.4,
            white_coverage: 0.0,
            total_coverage: 0.4,
            planetary_albedo: 0.4,
        },
        DaisyworldSweepPoint {
            luminosity: 1.25,
            planet_temp_c: 23.5,
            bare_temp_c: 42.0,
            black_coverage: 0.1,
            white_coverage: 0.5,
            total_coverage: 0.6,
            planetary_albedo: 0.6,
        },
    ];
    let summary = sweep_viable_summary(&sample_sweep);
    assert!((summary.viable_l_min - 0.75).abs() < 1e-12);
    assert!((summary.viable_l_max - 1.25).abs() < 1e-12);
    assert!((summary.spread_k - 3.5).abs() < 1e-12);

    assert!(daisyworld_status(true, 0.0, 0.0, 0.0, 26.0).contains("Lifeless"));
    assert!(daisyworld_status(false, 0.0, 0.0, 0.0, -10.0).contains("Too cold"));
    assert!(daisyworld_status(false, 0.0, 0.0, 0.0, 55.0).contains("Thermal collapse"));
    assert!(daisyworld_status(false, 0.5, 0.25, 0.25, 25.0).contains("Self-regulating"));
    assert!(daisyworld_status(false, 0.4, 0.39, 0.01, 10.0).contains("Black daisies"));
    assert!(daisyworld_status(false, 0.4, 0.01, 0.39, 38.0).contains("White daisies"));

    let mut out = String::new();
    let world = Daisyworld::classic();
    write_daisyworld_json(&mut out, &world, &sample_sweep, false);
    assert!(out.contains("\"scene\":\"daisyworld\""));
    assert!(out.contains("\"sweep_temp_spread_k\":3.50"));
}

/// The Spatial Landscape WASM scene exercises all four presets (invasion, spirals,
/// refuge, migration), interactive brush tools, RGBA texture output, charts,
/// readouts, and error paths.
#[test]
fn spatial_scene_presets_brush_charts_and_readouts() {
    let h = life_new(5, 42);
    assert!(h > 0);
    assert_eq!(life_spatial_rgba_len(h), 64 * 64 * 4);
    assert!(!life_spatial_rgba_ptr(h).is_null());

    // Preset 0: invasion wave
    assert_eq!(life_set_spatial(h, 0, 0.25, 0.0, 0), OK);
    assert_eq!(life_step(h, 0.5), OK);
    assert_eq!(life_draw(h, 0, 320.0, 200.0), OK);
    assert!(life_mesh_count(h) > 0);
    assert_eq!(life_draw(h, 1, 320.0, 200.0), OK);
    assert_eq!(life_draw(h, 2, 320.0, 200.0), ERR_PARAM);
    let len0 = life_readouts(h);
    let json0 = read_text(life_text_ptr(h), len0 as usize);
    assert!(json0.contains("\"scene\":\"spatial\""));
    assert!(json0.contains("\"preset\":\"invasion\""));

    // Preset 1: spirals & patches + stochastic toggle
    assert_eq!(life_set_spatial(h, 1, 0.16, 0.0, 1), OK);
    assert_eq!(life_draw(h, 1, 320.0, 200.0), OK);
    let len1 = life_readouts(h);
    let json1 = read_text(life_text_ptr(h), len1 as usize);
    assert!(json1.contains("\"preset\":\"spirals\""));
    assert!(json1.contains("\"stochastic\":true"));

    // Preset 2: refuge rescue + brush actions (rabbits, foxes, paint refuge, erase refuge)
    assert_eq!(life_set_spatial(h, 2, 0.18, 0.0, 0), OK);
    assert_eq!(life_spatial_action(h, 0, 0.25, 0.25, 0.1), OK);
    assert_eq!(life_spatial_action(h, 1, 0.75, 0.75, 0.1), OK);
    assert_eq!(life_spatial_action(h, 2, 0.5, 0.5, 0.12), OK);
    assert_eq!(life_spatial_action(h, 3, 0.5, 0.5, 0.06), OK);
    assert_eq!(life_spatial_action(h, 9, 0.5, 0.5, 0.1), ERR_PARAM);
    assert_eq!(life_spatial_action(h, 0, f64::NAN, 0.5, 0.1), ERR_PARAM);

    // Preset 3: seasonal migration
    assert_eq!(life_set_spatial(h, 3, 0.15, 2.2, 0), OK);
    assert_eq!(life_step(h, 1.0), OK);
    assert_eq!(life_draw(h, 1, 320.0, 200.0), OK);
    let len3 = life_readouts(h);
    let json3 = read_text(life_text_ptr(h), len3 as usize);
    assert!(json3.contains("\"preset\":\"migration\""));

    // Parameter validation
    assert_eq!(life_set_spatial(h, 9, 0.2, 0.0, 0), ERR_PARAM);
    assert_eq!(life_set_spatial(h, 0, -0.1, 0.0, 0), ERR_PARAM);
    assert_eq!(life_set_spatial(h, 0, 0.2, -0.1, 0), ERR_PARAM);
    assert_eq!(life_free(h), OK);
}
