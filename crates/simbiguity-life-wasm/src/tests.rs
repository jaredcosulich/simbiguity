use std::string::String;

use crate::charts::{auto_bounds, phase_bounds};
use crate::cross::build_cross_report;
use crate::readouts::{
    format_gamete, write_cross_json, write_cycles_json, write_garden_json, CrossReport,
};
use crate::status::{ERR_HANDLE, ERR_PARAM, OK};
use crate::{
    life_abi_version, life_commands_len, life_commands_ptr, life_draw, life_free, life_labels_len,
    life_labels_ptr, life_last_error_len, life_last_error_ptr, life_mesh_count,
    life_mesh_indices_len, life_mesh_indices_ptr, life_mesh_vertices_len, life_mesh_vertices_ptr,
    life_new, life_readouts, life_run_season, life_set_cross, life_set_cycles, life_set_garden,
    life_step, life_text_ptr, SceneKind, ABI_VERSION,
};
use simbiguity_life::{Allele, Garden, Gene, LotkaVolterra, Phenotype, TraitExpression};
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
