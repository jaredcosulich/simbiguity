use std::fs;

use simbiguity_waves::OceanParams;

use crate::gpu_sim_parity::{
    check_parity_acceptance, format_parity_report, parse_runner_summary, relative_mass_change,
    relative_rms, GpuSimParitySummary, OCEAN_1024_TARGET_MS, OCEAN_PARITY_MAX_REL_RMS,
    SHALLOW_WATER_MAX_REL_MASS_CHANGE, SMOKE3D_128_TARGET_MS, SMOKE3D_MAX_DIVERGENCE,
    SMOKE3D_MAX_REL_SMOKE_DRIFT, SMOKE3D_PARITY_MAX_REL_RMS, SMOKE3D_PLUME_RISE_MAX_REL_ERR,
};
use crate::gpu_sim_parity_fixtures::{
    build_ocean_initial_buffers, export_caustics_fixture, export_ocean_fixture,
    export_parity_fixtures, export_reaction_diffusion_fixture, export_shallow_water_fixture,
    export_smoke3d_fixture, export_wildfire_fixture, write_f32_bin,
};

fn passing_summary() -> GpuSimParitySummary {
    GpuSimParitySummary {
        ocean_rel_rms: 1.9e-4,
        ocean_1024_wall_ms: Some(0.82),
        ocean_1024_gpu_ms: Some(0.71),
        ocean_1024_software: false,
        sw_rel_mass_change: 4.7e-9,
        sw_rel_rms: 3.3e-3,
        rd_rel_rms: 4.9e-7,
        wildfire_rel_rms: 1.4e-7,
        caustics_rel_energy_err: 1.5e-6,
        caustics_rel_rms: 1.3e-2,
        smoke3d_rel_rms: 1.4e-5,
        smoke3d_replay_diff_bytes: 0,
        smoke3d_max_divergence: 2.0e-4,
        smoke3d_rel_smoke_drift: 1.0e-4,
        smoke3d_plume_rise_rel_err: 0.035,
        smoke3d_128_wall_ms: Some(4.2),
        smoke3d_128_gpu_ms: Some(3.8),
        smoke3d_128_software: false,
    }
}

/// Verifies relative_rms and relative_mass_change error math and invalid-input rejections.
#[test]
fn relative_rms_and_mass_change_compute_expected_errors_and_reject_invalid_inputs() {
    assert_eq!(relative_rms(&[2.0, 4.0], &[2.0, 4.0]).unwrap(), 0.0);
    let r = relative_rms(&[1.0, 2.0], &[1.1, 2.0]).unwrap();
    assert!(r > 0.0 && r < 0.1);
    assert!(relative_rms(&[], &[]).is_err());
    assert!(relative_rms(&[1.0], &[1.0, 2.0]).is_err());
    assert!(relative_rms(&[f64::NAN], &[1.0]).is_err());

    assert!((relative_mass_change(100.0, 100.005).unwrap() - 5e-5).abs() < 1e-12);
    assert!(relative_mass_change(0.0, 1.0).is_err());
    assert!(relative_mass_change(-5.0, 5.0).is_err());
}

/// Verifies check_parity_acceptance enforces ocean, shallow-water mass, RD, wildfire, and caustics limits.
#[test]
fn check_parity_acceptance_enforces_ocean_and_shallow_water_ceilings() {
    let ok = passing_summary();
    assert!(check_parity_acceptance(&ok).is_ok());

    let mut bad_ocean = ok.clone();
    bad_ocean.ocean_rel_rms = OCEAN_PARITY_MAX_REL_RMS * 1.5;
    assert!(check_parity_acceptance(&bad_ocean)
        .unwrap_err()
        .contains("gpu_ocean_matches_cpu"));

    let mut bad_mass = ok.clone();
    bad_mass.sw_rel_mass_change = SHALLOW_WATER_MAX_REL_MASS_CHANGE * 2.0;
    assert!(check_parity_acceptance(&bad_mass)
        .unwrap_err()
        .contains("gpu_shallow_water_conserves_mass"));

    let mut bad_rd = ok.clone();
    bad_rd.rd_rel_rms = 0.05;
    assert!(check_parity_acceptance(&bad_rd).is_err());

    let mut bad_wf = ok.clone();
    bad_wf.wildfire_rel_rms = 0.2;
    assert!(check_parity_acceptance(&bad_wf).is_err());

    let mut bad_ca = ok.clone();
    bad_ca.caustics_rel_energy_err = 0.1;
    assert!(check_parity_acceptance(&bad_ca).is_err());

    let mut bad_s3_rms = ok.clone();
    bad_s3_rms.smoke3d_rel_rms = SMOKE3D_PARITY_MAX_REL_RMS * 2.0;
    assert!(check_parity_acceptance(&bad_s3_rms)
        .unwrap_err()
        .contains("gpu_smoke3d_matches_cpu_laminar"));

    let mut bad_s3_replay = ok.clone();
    bad_s3_replay.smoke3d_replay_diff_bytes = 4;
    assert!(check_parity_acceptance(&bad_s3_replay)
        .unwrap_err()
        .contains("gpu_smoke3d_replay_bit_identical"));

    let mut bad_s3_div = ok.clone();
    bad_s3_div.smoke3d_max_divergence = SMOKE3D_MAX_DIVERGENCE * 2.0;
    assert!(check_parity_acceptance(&bad_s3_div)
        .unwrap_err()
        .contains("gpu_smoke3d_divergence_after_projection"));

    let mut bad_s3_drift = ok.clone();
    bad_s3_drift.smoke3d_rel_smoke_drift = SMOKE3D_MAX_REL_SMOKE_DRIFT * 2.0;
    assert!(check_parity_acceptance(&bad_s3_drift)
        .unwrap_err()
        .contains("gpu_smoke3d_closed_box_conserves_smoke"));

    let mut bad_s3_plume = ok;
    bad_s3_plume.smoke3d_plume_rise_rel_err = SMOKE3D_PLUME_RISE_MAX_REL_ERR * 1.5;
    assert!(check_parity_acceptance(&bad_s3_plume)
        .unwrap_err()
        .contains("gpu_smoke3d_plume_rise_matches_cpu_64"));
}

/// Verifies parse_runner_summary and format_parity_report round-trip JSON parity metrics and thresholds.
#[test]
fn parse_runner_summary_and_format_report_round_trip_json_metrics() {
    let json = r#"{
      "available": true,
      "value": {
        "ok": true,
        "software": true,
        "ocean": { "relRms": 0.00019 },
        "ocean1024": { "wallMsPerStep": 754.4, "gpuTimestampMs": 890.98 },
        "shallowWater": { "initialMass": 716.8, "finalMass": 716.800003, "relRms": 0.0033 },
        "reactionDiffusion": { "relRms": 0.00000048 },
        "wildfire": { "relRms": 0.00000014 },
        "caustics": { "relEnergyErr": 0.0000015, "relRms": 0.0129 },
        "smoke3d": {
          "laminarRelRms": 0.000014,
          "replayDiffBytes": 0,
          "maxDivergence": 0.0002,
          "closedBoxRelDrift": 0.0001,
          "plumeRiseRelErr": 0.035
        },
        "smoke3d128": { "wallMsPerStep": 4.2, "gpuTimestampMs": 3.8 }
      }
    }"#;
    let summary = parse_runner_summary(json).unwrap();
    assert!((summary.ocean_rel_rms - 1.9e-4).abs() < 1e-9);
    assert!(summary.ocean_1024_software);
    assert!(summary.sw_rel_mass_change <= SHALLOW_WATER_MAX_REL_MASS_CHANGE);
    assert!(check_parity_acceptance(&summary).is_ok());

    let report = format_parity_report(&summary);
    assert!(report.contains("gpu_ocean_matches_cpu"));
    assert!(report.contains("gpu_shallow_water_conserves_mass"));
    assert!(report.contains("gpu_ocean_1024_step_cost"));
    assert!(report.contains(&format!("{OCEAN_1024_TARGET_MS:.1}")));
    assert!(report.contains("gpu_smoke3d_matches_cpu_laminar"));
    assert!(report.contains(&format!("{SMOKE3D_128_TARGET_MS:.1}")));
}

/// Verifies Hermitian spectrum packing in build_ocean_initial_buffers and full manifest fixture export.
#[test]
fn build_ocean_initial_buffers_and_export_parity_fixtures_produce_all_reference_files() {
    let params = OceanParams::open_sea(9.5, 80.0, 180.0, 16, 42);
    let (h0, meta) = build_ocean_initial_buffers(params);
    assert_eq!(h0.len(), 16 * 16 * 4);
    assert_eq!(meta.len(), 16 * 16 * 4);
    // Verify Hermitian partner packing: entry (ix, iz) stores conj(h0(-ix, -iz)) in lanes 2..4.
    let idx = (3 * 16 + 5) * 4;
    let neg_idx = (13 * 16 + 11) * 4;
    assert!((h0[idx + 2] - h0[neg_idx]).abs() < 1e-6);
    assert!((h0[idx + 3] + h0[neg_idx + 1]).abs() < 1e-6);

    let out_dir = std::env::temp_dir().join(format!(
        "simbiguity-gpu-sim-parity-unit-{}",
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&out_dir);
    export_parity_fixtures(&out_dir).unwrap();
    let manifest = fs::read_to_string(out_dir.join("manifest.json")).unwrap();
    for name in [
        "ocean_h0.f32",
        "ocean_meta.f32",
        "ocean_cpu_heights.f32",
        "sw_init.f32",
        "sw_cpu_depth.f32",
        "rd_init.f32",
        "rd_cpu_v.f32",
        "wf_spread_env.f32",
        "wf_terrain_env.f32",
        "wf_state_init.f32",
        "wf_cpu_arrival.f32",
        "caustics_heights.f32",
        "caustics_cpu_irrad.f32",
        "smoke3d_candle24_params.f32",
        "smoke3d_candle24_cpu_smoke.f32",
        "smoke3d_closed_params.f32",
        "smoke3d_candle64_params.f32",
        "smoke3d_candle128_params.f32",
    ] {
        assert!(manifest.contains(name), "manifest missing {name}");
        assert!(
            fs::metadata(out_dir.join(name)).unwrap().len() > 0,
            "fixture {name} is empty"
        );
    }
    let _ = fs::remove_dir_all(&out_dir);
}

/// Verifies write_f32_bin round-tripping and each individual engine fixture exporter's binary output.
#[test]
fn write_f32_bin_and_individual_fixture_exporters_write_expected_binaries() {
    let out_dir = std::env::temp_dir().join(format!(
        "simbiguity-gpu-sim-fixture-parts-{}",
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&out_dir);
    fs::create_dir_all(&out_dir).unwrap();

    let bin_path = out_dir.join("sample.f32");
    let sample = [1.5_f32, -2.25_f32, 0.0_f32, 42.0_f32];
    write_f32_bin(&bin_path, &sample).unwrap();
    let raw = fs::read(&bin_path).unwrap();
    assert_eq!(raw.len(), sample.len() * 4);
    for (i, expected) in sample.iter().enumerate() {
        let got = f32::from_le_bytes(raw[i * 4..(i + 1) * 4].try_into().unwrap());
        assert_eq!(got, *expected);
    }

    let (oc_n, oc_steps, oc_dt, _params) = export_ocean_fixture(&out_dir).unwrap();
    assert_eq!(oc_n, 64);
    assert_eq!(oc_steps, 600);
    assert!((oc_dt - 1.0 / 60.0).abs() < 1e-12);
    assert_eq!(
        fs::metadata(out_dir.join("ocean_cpu_heights.f32"))
            .unwrap()
            .len(),
        (oc_n * oc_n * 4) as u64
    );

    let (sw_w, sw_h, sw_dx, sw_dt, sw_steps, sw_manning) =
        export_shallow_water_fixture(&out_dir).unwrap();
    assert_eq!((sw_w, sw_h, sw_steps), (32, 32, 60));
    assert_eq!(sw_dx, 1.0);
    assert_eq!(sw_dt, 0.02);
    assert_eq!(sw_manning, 0.03);
    assert_eq!(
        fs::metadata(out_dir.join("sw_cpu_depth.f32"))
            .unwrap()
            .len(),
        (sw_w * sw_h * 4) as u64
    );

    let (rd_w, rd_h, rd_steps, rd_dt) = export_reaction_diffusion_fixture(&out_dir).unwrap();
    assert_eq!((rd_w, rd_h, rd_steps), (64, 64, 200));
    assert_eq!(rd_dt, 0.02);
    assert_eq!(
        fs::metadata(out_dir.join("rd_cpu_v.f32")).unwrap().len(),
        (rd_w * rd_h * 4) as u64
    );

    let (wf_w, wf_h, wf_cell, wf_elapsed) = export_wildfire_fixture(&out_dir).unwrap();
    assert_eq!((wf_w, wf_h), (48, 48));
    assert_eq!(wf_cell, 6.0);
    assert_eq!(wf_elapsed, 80.0);
    assert_eq!(
        fs::metadata(out_dir.join("wf_cpu_arrival.f32"))
            .unwrap()
            .len(),
        (wf_w * wf_h * 4) as u64
    );

    let (ca_w, ca_h, ca_cell, ca_depth) = export_caustics_fixture(&out_dir).unwrap();
    assert_eq!((ca_w, ca_h), (64, 64));
    assert_eq!(ca_cell, 0.02);
    assert_eq!(ca_depth, 1.0);
    assert_eq!(
        fs::metadata(out_dir.join("caustics_cpu_irrad.f32"))
            .unwrap()
            .len(),
        (ca_w * ca_h * 4) as u64
    );

    let s3 = export_smoke3d_fixture(&out_dir).unwrap();
    assert_eq!(s3.laminar_steps, 15);
    assert_eq!(s3.replay_steps, 300);
    assert!(s3.cpu64_centroid_y > 0.15 && s3.cpu64_centroid_y < 0.70);
    assert_eq!(
        fs::metadata(out_dir.join("smoke3d_candle128_params.f32"))
            .unwrap()
            .len(),
        48 * 4
    );

    let _ = fs::remove_dir_all(&out_dir);
}

/// Verifies `gpu_sim_parity::run` rejects unknown flags and missing flag values,
/// and supports `--export-only` to write CPU reference fixtures without spawning Node.
#[test]
fn run_validates_args_and_exports_fixtures_only() {
    let root = crate::paths::repo_root();
    let bad = super::run(&root, &["--bogus".to_string()]);
    assert!(bad.is_err());
    let missing = super::run(&root, &["--export-only".to_string()]);
    assert!(missing.is_err());

    let out_dir = std::env::temp_dir().join(format!(
        "simbiguity-gpu-parity-run-test-{}",
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&out_dir);
    let args = vec![
        "--export-only".to_string(),
        out_dir.to_string_lossy().into_owned(),
    ];
    super::run(&root, &args).expect("export-only succeeds");
    assert!(out_dir.join("manifest.json").is_file());
    let _ = fs::remove_dir_all(&out_dir);
}
