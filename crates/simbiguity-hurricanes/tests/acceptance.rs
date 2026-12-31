//! Acceptance tests pinning every quantitative value from the Hurricanes plan.

use simbiguity_core::timing::FramePacingStats;
use simbiguity_core::{Seconds, Simulation, Snapshot};
use simbiguity_hurricanes::{
    atkinson_holliday_vmax_kt, coriolis_parameter, hydrostatic_warm_core_pressure_drop,
    inertial_period_s, inverse_barometer, kaplan_demaria_decay, potential_intensity, wind_setup,
    HollandVortex, Storm, StormConfig, StormEnvironment,
};
use simbiguity_math::Vec2;

/// Plan acceptance value (required): f = 2 Ω sin(45°) = 1.0313e-4 s⁻¹ ± 1e-8;
/// inertial period = 2π / |f| ≈ 16.92 h.
#[test]
fn coriolis_parameter_at_45n() {
    let f = coriolis_parameter(45.0);
    assert!(
        (f - 1.0313e-4).abs() <= 1e-8,
        "expected 1.0313e-4 ± 1e-8 s^-1, got {f:.8e}"
    );
    let t_h = inertial_period_s(45.0).expect("non-zero f at 45N") / 3600.0;
    assert!(
        (t_h - 16.92).abs() <= 0.02,
        "expected 16.92 h, got {t_h:.4}"
    );
}

/// Plan acceptance value (required): cyclostrophic Holland V_max = √(B Δp / (ρ e))
/// = 48.98 m/s ± 0.01 for B = 1.5, Δp = 50 hPa, ρ = 1.15 kg/m³.
#[test]
fn holland_cyclostrophic_vmax() {
    let v = HollandVortex::new(950.0, 1000.0, 40_000.0, 1.5, 20.0).expect("valid vortex");
    let vmax = v.cyclostrophic_vmax();
    assert!(
        (vmax - 48.98).abs() <= 0.01,
        "expected 48.98 ± 0.01 m/s, got {vmax:.4}"
    );
}

/// Plan acceptance value (required): Holland gradient wind at R_m = 40 km,
/// φ = 20° N (f = 4.988e-5 s⁻¹), B = 1.5, Δp = 50 hPa is 47.99 m/s ± 0.01.
#[test]
fn holland_gradient_wind_at_rmax_20n() {
    let v = HollandVortex::new(950.0, 1000.0, 40_000.0, 1.5, 20.0).expect("valid vortex");
    let vg = v.gradient_wind_at(40_000.0);
    assert!(
        (vg - 47.99).abs() <= 0.01,
        "expected 47.99 ± 0.01 m/s, got {vg:.4}"
    );
}

/// Plan acceptance value (required): same storm at r = 2 R_m = 80 km gives
/// 38.29 m/s ± 0.01.
#[test]
fn holland_gradient_wind_at_two_rmax() {
    let v = HollandVortex::new(950.0, 1000.0, 40_000.0, 1.5, 20.0).expect("valid vortex");
    let vg = v.gradient_wind_at(80_000.0);
    assert!(
        (vg - 38.29).abs() <= 0.01,
        "expected 38.29 ± 0.01 m/s, got {vg:.4}"
    );
}

/// Plan acceptance value (required): Holland pressure at R_m is p_c + Δp / e
/// = 968.39 hPa ± 0.01 for p_c = 950 hPa, Δp = 50 hPa.
#[test]
fn holland_pressure_at_rmax() {
    let v = HollandVortex::new(950.0, 1000.0, 40_000.0, 1.5, 20.0).expect("valid vortex");
    let p = v.pressure_at(40_000.0);
    assert!(
        (p - 968.39).abs() <= 0.01,
        "expected 968.39 ± 0.01 hPa, got {p:.4}"
    );
}

/// Plan acceptance value (required): V(0.1 R_m) / V(R_m) <= 0.1 inside the calm eye.
#[test]
fn eye_is_calm() {
    let v = HollandVortex::new(950.0, 1000.0, 40_000.0, 1.5, 20.0).expect("valid vortex");
    let v_eye = v.gradient_wind_at(0.1 * v.rmax_m);
    let v_max = v.gradient_wind_at(v.rmax_m);
    let ratio = v_eye / v_max;
    assert!(
        ratio <= 0.1,
        "expected V(0.1 R_m)/V(R_m) <= 0.1, got {ratio:.6}"
    );
}

/// Plan acceptance value (required): hydrostatic warm-core pressure drop across
/// a 1000–200 hPa column warmed from T̄ = 260 K to 265 K with fixed 200 hPa height
/// is 29.9 hPa ± 0.2.
#[test]
fn warm_core_lowers_surface_pressure() {
    let dp = hydrostatic_warm_core_pressure_drop(1000.0, 200.0, 260.0, 5.0).expect("valid column");
    assert!(
        (dp - 29.9).abs() <= 0.2,
        "expected 29.9 ± 0.2 hPa, got {dp:.4}"
    );
}

/// Plan acceptance value (required): Emanuel potential intensity = 73.48 m/s ± 0.01
/// for C_k/C_d = 0.9, T_s = 300 K, T_o = 200 K, Δk = 12 000 J/kg.
#[test]
fn emanuel_potential_intensity() {
    let pi = potential_intensity(0.9, 300.0, 200.0, 12_000.0).expect("valid PI");
    assert!(
        (pi - 73.48).abs() <= 0.01,
        "expected 73.48 ± 0.01 m/s, got {pi:.4}"
    );
}

/// Plan acceptance value (required): Atkinson & Holliday (1977) wind speed at
/// p_c = 950 hPa is 6.7 · (1010 − 950)^0.644 = 93.58 kt ± 0.01.
#[test]
fn atkinson_holliday_950_hpa() {
    let kt = atkinson_holliday_vmax_kt(950.0);
    assert!(
        (kt - 93.58).abs() <= 0.01,
        "expected 93.58 ± 0.01 kt, got {kt:.4}"
    );
}

/// Plan acceptance value (required): Kaplan & DeMaria (1995) decay 24 h inland
/// from V_0 = 100 kt gives 33.17 kt ± 0.01.
#[test]
fn kaplan_demaria_24h_inland() {
    let kt = kaplan_demaria_decay(100.0, 24.0);
    assert!(
        (kt - 33.17).abs() <= 0.01,
        "expected 33.17 ± 0.01 kt, got {kt:.4}"
    );
}

/// Plan acceptance value (required): static inverse barometer for Δp = 50 hPa
/// is 0.497 m ± 0.001 (ρ_w = 1025, g = 9.81).
#[test]
fn inverse_barometer_50_hpa() {
    let eta = inverse_barometer(50.0);
    assert!(
        (eta - 0.497).abs() <= 0.001,
        "expected 0.497 ± 0.001 m, got {eta:.6}"
    );
}

/// Plan acceptance value (required): steady shelf wind setup for U = 50 m/s
/// (τ = 1.2 · 2.5e-3 · 50² = 7.5 Pa), L = 100 km, h = 20 m is 3.73 m ± 0.01.
#[test]
fn wind_setup_on_shelf() {
    let eta = wind_setup(50.0, 100_000.0, 20.0);
    assert!(
        (eta - 3.73).abs() <= 0.01,
        "expected 3.73 ± 0.01 m, got {eta:.4}"
    );
}

/// Plan acceptance value (required): Southern Hemisphere storm (φ = -20°) spins
/// clockwise (negative relative vorticity at R_m), opposite Northern Hemisphere.
#[test]
fn southern_hemisphere_spins_clockwise() {
    let sh = HollandVortex::new(950.0, 1010.0, 40_000.0, 1.5, -20.0).expect("SH vortex");
    let nh = HollandVortex::new(950.0, 1010.0, 40_000.0, 1.5, 20.0).expect("NH vortex");
    let zeta_sh = sh.relative_vorticity_at(40_000.0, 0.0, Vec2::ZERO, 100.0);
    let zeta_nh = nh.relative_vorticity_at(40_000.0, 0.0, Vec2::ZERO, 100.0);
    assert!(
        zeta_sh < 0.0,
        "expected negative relative vorticity in SH, got {zeta_sh}"
    );
    assert!(
        zeta_nh > 0.0,
        "expected positive relative vorticity in NH, got {zeta_nh}"
    );
}

/// Plan acceptance value (target): over constant 29 °C SST, V_max relaxes to
/// within ±5% of Emanuel potential intensity after 5 e-folding times.
#[test]
fn storm_intensifies_toward_pi_over_warm_sea() {
    let config = StormConfig {
        grid_width: 32,
        grid_height: 32,
        initial_vmax_m_s: 25.0,
        intensification_tau_h: 24.0,
        ..StormConfig::default()
    };
    let env = StormEnvironment {
        sst_k: 302.15, // 29 °C
        outflow_k: 200.0,
        enthalpy_disequilibrium_j_kg: 10_500.0,
        steering_m_s: Vec2::ZERO,
        over_land: false,
    };
    let mut storm = Storm::new(config, env, 7).expect("storm");
    // Advance 5 * 24 h = 120 h in 1-hour steps.
    for _ in 0..120 {
        storm.step(Seconds(3600.0));
    }
    let ratio = storm.state().vmax_m_s / storm.state().potential_intensity_m_s;
    assert!(
        (ratio - 1.0).abs() <= 0.05,
        "expected V_max/PI within ±5% of 1.0 after 5 tau, got {ratio:.4}"
    );
}

/// Plan acceptance value (required): snapshot restore and deterministic replay
/// produce zero difference in the 64-bit FNV-1a fingerprint.
#[test]
fn storm_snapshot_bit_exact() {
    let config = StormConfig {
        grid_width: 48,
        grid_height: 48,
        ..StormConfig::default()
    };
    let env = StormEnvironment::default();
    let mut storm = Storm::new(config, env, 2026).expect("storm");
    for _ in 0..5 {
        storm.step(Seconds(1800.0));
    }
    let snap = storm.snapshot();
    for _ in 0..10 {
        storm.step(Seconds(1800.0));
    }
    let fp_first = storm.fingerprint();

    storm.restore(&snap);
    for _ in 0..10 {
        storm.step(Seconds(1800.0));
    }
    let fp_replay = storm.fingerprint();
    assert_eq!(fp_first ^ fp_replay, 0, "snapshot replay must be bit-exact");
}

/// Plan acceptance value (target): 600 fixed steps of a seeded storm produce
/// zero differing field bits between the SIMD and scalar grid evaluators across
/// all six 2D grids (`wind_u`, `wind_v`, `wind_speed`, `pressure_hpa`,
/// `rain_rate_mm_h`, `cloud_coverage`) and reproduce identical digests on replay.
#[test]
fn storm_fields_bit_identical_after_600_steps() {
    const STEPS: usize = 600;
    let config = StormConfig {
        grid_width: 64,
        grid_height: 64,
        ..StormConfig::default()
    };
    let env = StormEnvironment::default();
    let mut simd = Storm::new(config, env, 2026).expect("simd storm");
    let mut scalar = Storm::new(config, env, 2026).expect("scalar storm");
    let dt = Seconds(600.0);

    for _ in 0..STEPS {
        simd.try_step(dt).expect("simd step");
        scalar.try_step_scalar(dt).expect("scalar step");
    }

    let mut differing_bits = 0usize;
    for (a, b) in [
        (simd.wind_u(), scalar.wind_u()),
        (simd.wind_v(), scalar.wind_v()),
        (simd.wind_speed(), scalar.wind_speed()),
        (simd.pressure_hpa(), scalar.pressure_hpa()),
        (simd.rain_rate_mm_h(), scalar.rain_rate_mm_h()),
        (simd.cloud_coverage(), scalar.cloud_coverage()),
    ] {
        assert_eq!(a.len(), b.len());
        for (&x, &y) in a.iter().zip(b.iter()) {
            differing_bits += (x.to_bits() ^ y.to_bits()).count_ones() as usize;
        }
    }
    assert_eq!(
        differing_bits, 0,
        "expected 0 differing field bits after {STEPS} steps, got {differing_bits}"
    );
    assert_eq!(
        simd, scalar,
        "scalar state must match SIMD state bit-for-bit"
    );
    assert_eq!(simd.fingerprint(), scalar.fingerprint());

    // Independent deterministic rerun produces the exact same 600-step fingerprint.
    let mut replay = Storm::new(config, env, 2026).expect("replay storm");
    for _ in 0..STEPS {
        replay.try_step(dt).expect("replay step");
    }
    assert_eq!(
        simd.fingerprint() ^ replay.fingerprint(),
        0,
        "600-step rerun must be bit-identical"
    );
}

/// Plan acceptance value (target): 120 consecutive 256×256 steps updating wind,
/// pressure, rain-rate, and spiral cloud-coverage grids hold <= 2.0 ms at p99
/// (raw per-step timing via `FramePacingStats::record`, no averaging).
#[test]
#[ignore = "realtime_budget"]
fn storm_256x256_step() {
    const FRAMES: usize = 120;
    const BUDGET_MS: f64 = 2.0;

    let config = StormConfig {
        grid_width: 256,
        grid_height: 256,
        ..StormConfig::default()
    };
    let env = StormEnvironment::default();
    let mut storm = Storm::new(config, env, 42).expect("256x256 storm");
    // Warm up caches.
    storm.step(Seconds(600.0));

    let stats = FramePacingStats::record(FRAMES, |_frame| {
        storm.step(Seconds(600.0));
        std::hint::black_box(storm.cloud_coverage()[0]);
    });
    std::println!("{}", stats.summary("storm_256x256_step"));
    stats
        .check_budget(BUDGET_MS, true, "storm_256x256_step")
        .unwrap_or_else(|e| panic!("{e}"));
}
