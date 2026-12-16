//! Native C-ABI and 3D scene tests for `simbiguity-quakes-wasm`.

use simbiguity_core::timing::FramePacingStats;
use simbiguity_core::{Seconds, Simulation};
use simbiguity_math::{Vec2, Vec3};
use simbiguity_quakes::{
    seismic_moment_from_magnitude, BuildingRow, OfcConfig, OfcFault, QuakeEvent, WaveModel,
};
use simbiguity_quakes_wasm::{
    quakes_abi_version, quakes_blocks_count, quakes_buildings_len, quakes_buildings_ptr,
    quakes_commands_len, quakes_commands_ptr, quakes_drag_driver, quakes_encode,
    quakes_fingerprint, quakes_grid_height, quakes_grid_width, quakes_hist_bins,
    quakes_history_len, quakes_last_error_len, quakes_mesh_count, quakes_mesh_indices_len,
    quakes_mesh_indices_ptr, quakes_mesh_surface_len, quakes_mesh_surface_ptr, quakes_mesh_version,
    quakes_mesh_vertices_len, quakes_mesh_vertices_ptr, quakes_new, quakes_orbit, quakes_pick,
    quakes_pick_x, quakes_pick_y, quakes_readouts_len, quakes_seismogram_samples,
    quakes_set_camera, quakes_set_params, quakes_set_station, quakes_set_time_scale,
    quakes_set_visual_gain, quakes_stations_count, quakes_step, quakes_texture_count,
    quakes_texture_height, quakes_texture_pixels_len, quakes_texture_pixels_ptr,
    quakes_texture_srgb, quakes_texture_version, quakes_texture_width, quakes_trigger_quake,
    quakes_zoom, quantize_stress_u16, surface_ring_radius_km, valley_elevation, valley_heightfield,
    QuakesView3d, ABI_VERSION, BENCH_TERRAIN_GRID,
};

/// Exercises all five WASM bridge scenes, 3D FFI exports, interactive mutations,
/// and invalid-input errors.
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

    // Scene 4: 3D Valley Town + camera/pick/mesh/texture exports.
    assert_eq!(quakes_new(4, 6.0, 10.0, 42), 0);
    assert_eq!(quakes_set_time_scale(0.5), 0);
    assert_eq!(quakes_set_time_scale(-1.0), -1);
    assert_eq!(quakes_set_visual_gain(12.0), 0);
    assert_eq!(quakes_set_visual_gain(0.0), -1);
    assert_eq!(quakes_step(20, 0.20), 0);
    assert_eq!(quakes_buildings_len(), 30 * 5);
    assert!(!quakes_buildings_ptr().is_null());

    let words = quakes_encode(640, 480);
    assert!(words >= 100);
    assert_eq!(quakes_commands_len(), words as usize);
    assert!(!quakes_commands_ptr().is_null());
    assert!(quakes_mesh_count() > 30);
    assert!(quakes_mesh_version() > 0);
    assert!(quakes_mesh_vertices_len(0) > 0);
    assert!(!quakes_mesh_vertices_ptr(0).is_null());
    assert!(quakes_mesh_indices_len(0) > 0);
    assert!(!quakes_mesh_indices_ptr(0).is_null());
    assert!(quakes_mesh_surface_len(0) > 0);
    assert!(!quakes_mesh_surface_ptr(0).is_null());

    assert!(quakes_texture_count() >= 6);
    assert!(quakes_texture_version() > 0);
    assert!(quakes_texture_width(0) > 0);
    assert!(quakes_texture_height(0) > 0);
    assert_eq!(quakes_texture_srgb(0), 1);
    assert!(quakes_texture_pixels_len(0) > 0);
    assert!(!quakes_texture_pixels_ptr(0).is_null());

    assert_eq!(quakes_orbit(0.1, 0.05), 0);
    assert_eq!(quakes_orbit(f64::NAN, 0.0), -1);
    assert_eq!(quakes_zoom(0.95), 0);
    assert_eq!(quakes_zoom(0.0), -1);
    assert_eq!(quakes_set_camera(3.0, -0.5, 0.0, 0.42, 0.40, 42.0), 0);
    assert_eq!(quakes_set_camera(0.0, 0.0, 0.0, 0.0, 0.0, -1.0), -1);

    let hit = quakes_pick(0.0, 0.0);
    assert_eq!(hit, 1);
    assert!(quakes_pick_x().is_finite());
    assert!(quakes_pick_y().is_finite());
    assert_eq!(quakes_pick(f64::NAN, 0.0), -1);

    // Heightfield helper sanity.
    let hf = valley_heightfield();
    assert!(valley_elevation(0.0, 0.0) >= 0.0);
    assert_eq!(hf.0(0.0, 0.0), valley_elevation(0.0, 0.0));
}

/// Acceptance: surface P- and S-wave ring arrival times at a 20 km station from
/// a surface source match `20/3.5 - 20/6.0 = 2.381 ± 0.01 s`.
#[test]
fn s_ring_reaches_20_km_station_after_p_ring() {
    let model = WaveModel::CRUSTAL_DEFAULT; // Vp = 6.0, Vs = 3.5 km/s
    let station_km = 20.0;
    let depth_km = 0.0;

    // Scan finely at 0.001 s to find the exact step each surface ring reaches 20 km.
    let dt = 0.001;
    let mut t_p = None;
    let mut t_s = None;
    for step in 1..=10_000 {
        let t = step as f64 * dt;
        if t_p.is_none() {
            if let Some(rp) = surface_ring_radius_km(model.vp_km_s * t, depth_km) {
                if rp >= station_km {
                    t_p = Some(t);
                }
            }
        }
        if t_s.is_none() {
            if let Some(rs) = surface_ring_radius_km(model.vs_km_s * t, depth_km) {
                if rs >= station_km {
                    t_s = Some(t);
                }
            }
        }
        if t_p.is_some() && t_s.is_some() {
            break;
        }
    }
    let tp = t_p.expect("P-ring reaches 20 km");
    let ts = t_s.expect("S-ring reaches 20 km");
    let lag = ts - tp;
    assert!(
        (lag - 2.381).abs() <= 0.01,
        "expected S-P ring lag 2.381 ± 0.01 s at 20 km, got {lag:.4} s (t_p={tp:.4}, t_s={ts:.4})"
    );
}

/// Acceptance: every OFC fault stress texel stored in `QuakesView3d` matches
/// `OfcState::stress[i] / threshold` within `±1/65535`.
#[test]
fn fault_texture_matches_ofc_stress() {
    let cfg = OfcConfig {
        width: 16,
        height: 16,
        alpha: 0.21,
        ..OfcConfig::default()
    };
    let mut fault = OfcFault::new(cfg, 42).expect("ofc fault");
    for _ in 0..200 {
        let _ = fault.next_event();
    }
    let st = fault.state();
    let flash = vec![0.0_f32; st.stress.len()];
    let mut view = QuakesView3d::new();
    view.sync_fault(st, fault.config().threshold, &flash);
    assert_eq!(view.fault_grid_dims(), (16, 16));

    let threshold = fault.config().threshold;
    let tol = 1.0 / 65535.0;
    for (i, &s) in st.stress.iter().enumerate() {
        let expected = (s / threshold).clamp(0.0, 1.0);
        let got = view.fault_stress_texel(i).expect("stress texel present");
        let err = (got - expected).abs();
        assert!(
            err <= tol + 1e-12,
            "cell {i}: texel {got:.6} differs from normalized stress {expected:.6} by {err:.3e}"
        );
    }
}

/// Acceptance: encoding the default Town frame produces at least 100 command words.
#[test]
fn quakes_3d_command_buffer_non_empty() {
    assert_eq!(quakes_new(4, 6.0, 10.0, 42), 0);
    assert_eq!(quakes_step(16, 0.15), 0);
    let words = quakes_encode(840, 560);
    assert!(
        words >= 100,
        "expected >= 100 encoded command words for default Town frame, got {words}"
    );
}

/// Directly exercises `QuakesView3d` camera, ray-pick, command-buffer, triangulate,
/// block-sync, and 16-bit stress quantization methods.
#[test]
fn quakes_view3d_methods_work_directly() {
    assert_eq!(quantize_stress_u16(0.5, 1.0), 32768);
    assert_eq!(quantize_stress_u16(f64::NAN, 1.0), 0);

    let cam = QuakesView3d::default_town_camera();
    assert!(cam.distance > 10.0);

    let mut view = QuakesView3d::new();
    let words = view.encode(640, 480);
    assert_eq!(view.commands_len(), words);
    assert!(words >= 100);
    assert!(view.pick_surface_km(0.0, 0.0).is_some());
    assert!(view.pick_surface_km(f64::NAN, 0.0).is_none());

    let stations = [
        Vec2::new(-72.0, 56.0),
        Vec2::new(82.0, 48.0),
        Vec2::new(-24.0, -78.0),
    ];
    view.configure_for_scene(2);
    view.sync_triangulate(&stations, &[80.0, 90.0, 70.0], &[true, true, false]);
    view.configure_for_scene(0);
    view.sync_blocks(&[0.5, 0.2, 2.1, 2.4, 1.0], 1.2);
}

/// Acceptance (real-time budget): Town preset at 2560×1440 with 128×128 terrain
/// heave + 30 Newmark-β buildings during an M6.5 S-wave crossing stays within
/// `p99 <= 16.7 ms` per frame.
#[test]
#[ignore = "realtime_budget"]
fn quakes_town_frame_pacing() {
    const BUDGET_MS: f64 = 16.7;
    const FRAMES: usize = 60;

    let model = WaveModel::CRUSTAL_DEFAULT;
    let ev = QuakeEvent {
        id: 1,
        time_s: 0.0,
        epicentre_km: Vec3::new(-10.0, 0.0, -10.0),
        seismic_moment_nm: seismic_moment_from_magnitude(6.5).expect("M6.5 moment"),
        magnitude: 6.5,
        rupture_cells: 1,
        total_slip_m: 1.0,
    };
    let events = [ev];
    let mut row = BuildingRow::valley_town(Vec2::new(-10.0, 0.0)).expect("valley town");
    let mut view = QuakesView3d::with_grid(BENCH_TERRAIN_GRID);
    view.configure_for_scene(4);

    // Advance to active S-wave crossing over the 15 km mid-rise town (~5.2 s).
    let mut sim_t = 0.0;
    for _ in 0..260 {
        sim_t += 0.02;
        row.step_with_events(Seconds(0.02), &events, sim_t, model);
    }
    view.sync_waves(&events, sim_t, &model);
    view.sync_buildings(&row);
    let _ = view.encode(2560, 1440);

    let stats = FramePacingStats::record(FRAMES, |_| {
        sim_t += 1.0 / 60.0;
        row.step_with_events(Seconds(1.0 / 60.0), &events, sim_t, model);
        view.sync_waves(&events, sim_t, &model);
        view.sync_buildings(&row);
        let words = view.encode(2560, 1440);
        std::hint::black_box(words);
    });
    std::println!("{}", stats.summary("quakes_town_frame_pacing"));
    stats
        .check_budget(BUDGET_MS, true, "quakes_town_frame_pacing")
        .unwrap_or_else(|e| panic!("{e}"));
}
