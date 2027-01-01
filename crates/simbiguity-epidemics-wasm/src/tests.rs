use std::slice;

use crate::scene::{NetworkKind, SceneKind};
use crate::status::{ERR_HANDLE, ERR_PARAM, OK};
use crate::{
    epidemics_abi_version, epidemics_cmp_statuses_ptr, epidemics_edge_count, epidemics_edges_ptr,
    epidemics_ensemble_ptr, epidemics_ensemble_runs, epidemics_ensemble_stride, epidemics_free,
    epidemics_history_len, epidemics_history_ptr, epidemics_history_stride,
    epidemics_last_error_len, epidemics_last_error_ptr, epidemics_new, epidemics_node_count,
    epidemics_node_positions_ptr, epidemics_readouts_len, epidemics_readouts_ptr,
    epidemics_statuses_ptr, epidemics_step, epidemics_toggle_person, ABI_VERSION,
};

fn last_error_str() -> String {
    let len = epidemics_last_error_len() as usize;
    let ptr = epidemics_last_error_ptr();
    let bytes = unsafe { slice::from_raw_parts(ptr, len) };
    String::from_utf8_lossy(bytes).into_owned()
}

/// All 21 C-ABI exports construct scenes, step deterministically, expose valid
/// typed buffers, handle interactive toggles, and report errors on bad inputs.
#[test]
fn wasm_abi_scenes_buffers_toggles_and_errors() {
    assert_eq!(epidemics_abi_version(), ABI_VERSION);
    assert_eq!(epidemics_history_stride(), 8);
    assert_eq!(epidemics_readouts_len(), 24);
    assert_eq!(epidemics_ensemble_runs(), 12);
    assert_eq!(epidemics_ensemble_stride(), 80);

    // Enum decoders
    assert_eq!(SceneKind::from_code(0), SceneKind::WellMixed);
    assert_eq!(SceneKind::from_code(1), SceneKind::Fizzle);
    assert_eq!(SceneKind::from_code(2), SceneKind::Vaccination);
    assert_eq!(SceneKind::from_code(3), SceneKind::Distancing);
    assert_eq!(NetworkKind::from_code(0), NetworkKind::ErdosRenyi);
    assert_eq!(NetworkKind::from_code(1), NetworkKind::ScaleFree);
    assert_eq!(NetworkKind::from_code(2), NetworkKind::SmallWorld);

    // Invalid handles fail cleanly
    assert_eq!(epidemics_free(0), ERR_HANDLE);
    assert!(!last_error_str().is_empty());
    assert_eq!(epidemics_step(99999, 0.25, 1), ERR_HANDLE);
    assert_eq!(epidemics_node_count(0), 0);

    // Parameter validation failures return handle 0 with a message
    assert_eq!(epidemics_new(0, 0, -1.0, 0.0, 1, 1.0, 0.0, 7), 0);
    assert!(last_error_str().contains("r0"));
    assert_eq!(epidemics_new(0, 0, 2.5, 1.2, 1, 1.0, 0.0, 7), 0);
    assert!(last_error_str().contains("vax_cov"));
    assert_eq!(epidemics_new(0, 0, 2.5, 0.0, 1, 0.0, 0.0, 7), 0);
    assert!(last_error_str().contains("dist_scale"));
    assert_eq!(epidemics_new(0, 0, 2.5, 0.0, 1, 1.0, 1.5, 7), 0);
    assert!(last_error_str().contains("iso_rate"));

    // Exercise all 4 scenes & all 3 network topologies
    for &(scene, net, strat, vax, dist, iso) in &[
        (0u32, 0u32, 1u32, 0.1, 1.0, 0.0),
        (1, 0, 0, 0.0, 1.0, 0.0),
        (2, 1, 1, 0.2, 1.0, 0.0),
        (2, 1, 2, 0.2, 1.0, 0.0),
        (2, 1, 0, 0.2, 1.0, 0.0),
        (3, 2, 1, 0.0, 0.55, 0.2),
    ] {
        let h = epidemics_new(scene, net, 2.5, vax, strat, dist, iso, 12);
        assert!(h >= 1, "scene {scene} should construct");
        let n = epidemics_node_count(h);
        assert!(n == 100 || n == 150);
        assert!(epidemics_edge_count(h) > 0);
        assert!(!epidemics_node_positions_ptr(h).is_null());
        assert!(!epidemics_edges_ptr(h).is_null());
        assert!(!epidemics_statuses_ptr(h).is_null());
        assert!(!epidemics_cmp_statuses_ptr(h).is_null());
        assert!(!epidemics_ensemble_ptr(h).is_null());

        assert_eq!(epidemics_step(h, -0.5, 1), ERR_PARAM);
        assert_eq!(epidemics_step(h, 0.25, 12), OK);
        assert_eq!(epidemics_history_len(h), 13);
        assert!(!epidemics_history_ptr(h).is_null());

        let readouts = unsafe {
            slice::from_raw_parts(epidemics_readouts_ptr(h), epidemics_readouts_len() as usize)
        };
        assert!((readouts[0] - 3.0).abs() < 1e-9);
        assert!((readouts[1] - 2.5).abs() < 1e-9);

        // Toggle actions: vaccinate (0), infect (1), isolate (2), out-of-bounds error
        assert_eq!(epidemics_toggle_person(h, 1, 0), OK);
        assert_eq!(epidemics_toggle_person(h, 2, 1), OK);
        assert_eq!(epidemics_toggle_person(h, 2, 2), OK);
        assert_eq!(epidemics_toggle_person(h, 9999, 0), ERR_PARAM);

        assert_eq!(epidemics_free(h), OK);
        assert_eq!(epidemics_free(h), ERR_HANDLE);
    }
}

/// At load on the default 150-person scene (5 initial cases, `S / N = 145 / 150`),
/// the network `effective_r()` readout (index 11) equals `r0 * (S / N)` across
/// Erdős–Rényi, scale-free, and small-world contact topologies.
#[test]
fn wasm_scene_effective_r_at_load_matches_r0_times_susceptible_fraction() {
    let r0 = 2.5;
    let expected = r0 * (145.0 / 150.0);
    for network_code in [0u32, 1, 2] {
        let h = epidemics_new(0, network_code, r0, 0.0, 1, 1.0, 0.0, 12);
        assert!(h >= 1, "network_code {network_code} should construct");
        assert_eq!(epidemics_node_count(h), 150);
        let readouts = unsafe {
            slice::from_raw_parts(epidemics_readouts_ptr(h), epidemics_readouts_len() as usize)
        };
        assert!(
            (readouts[11] - expected).abs() <= 1e-9,
            "network_code={network_code}: readout effective_r = {:.12}, expected {expected:.12}",
            readouts[11]
        );
        assert_eq!(epidemics_free(h), OK);
    }
}
