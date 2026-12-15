//! Native C-ABI smoke tests for `simbiguity-quakes-wasm`.

use simbiguity_quakes_wasm::{
    quakes_abi_version, quakes_blocks_count, quakes_drag_driver, quakes_fingerprint,
    quakes_grid_height, quakes_grid_width, quakes_hist_bins, quakes_history_len,
    quakes_last_error_len, quakes_new, quakes_readouts_len, quakes_seismogram_samples,
    quakes_set_params, quakes_set_station, quakes_stations_count, quakes_step,
    quakes_trigger_quake, ABI_VERSION,
};

/// Exercises all four WASM bridge scenes, interactive mutations, and invalid-input errors.
#[test]
fn all_four_scenes_step_and_validate_inputs() {
    assert_eq!(quakes_abi_version(), ABI_VERSION);
    assert_eq!(quakes_readouts_len(), 24);
    assert_eq!(quakes_seismogram_samples(), 240);

    // Unknown scene returns -1 with non-empty error string.
    assert_eq!(quakes_new(99, 0.0, 0.0, 42), -1);
    assert!(quakes_last_error_len() > 0);

    // Scene 0: single block + drag + params.
    assert_eq!(quakes_new(0, 1.0, 0.28, 42), 0);
    assert_eq!(quakes_blocks_count(), 1);
    assert_eq!(quakes_step(40, 0.05), 0);
    assert_eq!(quakes_history_len(), 40);
    assert_eq!(quakes_drag_driver(0.2, 0), 0);
    assert_eq!(quakes_set_params(0.35, 0.9, 4.5), 0);
    assert_ne!(quakes_fingerprint(), 0);

    // Scene 0: 12-block Burridge-Knopoff chain.
    assert_eq!(quakes_new(0, 12.0, 0.18, 42), 0);
    assert_eq!(quakes_blocks_count(), 12);
    assert_eq!(quakes_step(20, 1.0 / 30.0), 0);

    // Scene 1: OFC fault + stress injection.
    assert_eq!(quakes_new(1, 0.22, 500.0, 42), 0);
    assert_eq!(quakes_grid_width(), 36);
    assert_eq!(quakes_grid_height(), 36);
    assert_eq!(quakes_hist_bins(), 24);
    assert_eq!(quakes_trigger_quake(18.0, 18.0, 0.0), 0);
    assert_eq!(quakes_step(3, 1.0 / 30.0), 0);

    // Scene 2: Triangulate + station drag + epicentre click.
    assert_eq!(quakes_new(2, 6.0, 0.0, 42), 0);
    assert_eq!(quakes_stations_count(), 3);
    assert_eq!(quakes_set_station(0, -60.0, 50.0), 0);
    assert_eq!(quakes_set_station(9, 0.0, 0.0), -1);
    assert_eq!(quakes_trigger_quake(10.0, -15.0, 6.4), 0);
    assert_eq!(quakes_step(20, 0.25), 0);

    // Scene 3: Waves attenuation.
    assert_eq!(quakes_new(3, 6.2, 0.0, 42), 0);
    assert_eq!(quakes_stations_count(), 4);
    assert_eq!(quakes_set_params(7.0, 6.0, 3.5), 0);
    assert_eq!(quakes_step(20, 0.25), 0);
}
