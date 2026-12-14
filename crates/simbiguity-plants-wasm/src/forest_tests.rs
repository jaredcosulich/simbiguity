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
use crate::status::{ERR_HANDLE, ERR_PARAM, OK};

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
