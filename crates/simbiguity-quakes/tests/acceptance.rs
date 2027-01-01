//! Physical acceptance tests for `simbiguity-quakes`, proving every row of the
//! plan's acceptance table and every `proves` entry in `capabilities.toml`:
//!
//! 1. `moment_magnitude_of_1e18`: Hanks–Kanamori `Mw(1e18 N·m) = 5.933 ± 1e-3`.
//! 2. `s_minus_p_time_at_100_km`: crustal `t_S - t_P` at 100 km (`Vp = 6, Vs = 3.5`)
//!    equals `11.905 s ± 1e-3`.
//! 3. `single_block_stick_slip_period`: `simulated ÷ (2(Fs - Fd)/(k * v)) = 1.0 ± 1e-6`.
//! 4. `ofc_conservative_stress_conserved`: at `alpha = 0.25` with periodic boundaries,
//!    total stress minus cumulative tectonic drive is conserved to `<= 1e-12`.
//! 5. `aki_b_value_of_gr_sample`: Aki MLE *b*-value on 10,000 seeded Gutenberg–Richter
//!    magnitudes recovers `1.0 ± 0.05`.
//! 6. `ofc_shows_power_law`: OFC fault (`alpha = 0.20`, open boundaries) exhibits a
//!    log–log power-law avalanche distribution linear over at least two decades.
//! 7. `fault_36x36_ofc_step`: game-scale `36×36` OFC fault step + 64 `shaking_at`
//!    queries within a `2.0 ms` real-time frame budget (`#[ignore = "realtime_budget"]`).

use simbiguity_core::timing::{
    check_ratio_budget, measure_interleaved_ratio, reference_work_loop, FramePacingStats,
};
use simbiguity_core::{FixedClock, Lockstep, Rng, Seconds, Simulation, Snapshot};
use simbiguity_math::{Vec2, Vec3};
use simbiguity_quakes::{
    aki_b_value, aki_b_value_estimate, arrival_times, arrival_times_for_distance,
    epicentre_from_sp, ground_shaking_at, log_linear_fit, magnitude_histogram, moment_magnitude,
    peak_ground_velocity, peak_ground_velocity_with_depth, response_spectrum,
    sample_gutenberg_richter, seismic_moment, seismic_moment_from_magnitude,
    velocity_weakening_friction, BkConfig, BkInput, Building, BuildingRow, BuildingRowInput,
    BurridgeKnopoff, Fault, FaultInput, OfcBoundary, OfcConfig, OfcFault, OfcInput, QuakeEvent,
    QuakesError, SdofOscillator, SingleBlock, SingleBlockConfig, SingleBlockInput,
    StationSpObservation, WaveModel,
};

/// Hanks & Kanamori (1979) moment magnitude `Mw = (2/3)(log10 M0 - 9.1)` returns
/// `5.933 ± 1e-3` for `M0 = 1e18 N·m`, and round-trips cleanly with
/// `seismic_moment_from_magnitude` and `seismic_moment`.
#[test]
fn moment_magnitude_of_1e18() {
    let mw = moment_magnitude(1.0e18).expect("moment magnitude of 1e18");
    assert!(
        (mw - 5.933_333_333_333).abs() <= 1e-3,
        "expected 5.933 ± 1e-3, got {mw:.6}"
    );
    assert!(
        (mw - 5.933).abs() <= 1e-3,
        "expected within ±1e-3 of 5.933, got {mw:.6}"
    );

    // Round-trip inverse relation M0 = 10^(1.5 Mw + 9.1).
    let m0_back = seismic_moment_from_magnitude(mw).expect("inverse moment");
    assert!((m0_back / 1.0e18 - 1.0).abs() <= 1e-12);

    // Aki seismic moment M0 = mu * A * D.
    let m0 = seismic_moment(3.0e10, 1.0e8, 0.5).expect("seismic moment");
    assert!((m0 - 1.5e18).abs() <= 1.0);

    // Reject invalid inputs.
    assert!(matches!(
        moment_magnitude(0.0),
        Err(QuakesError::NonPositiveParameter { .. })
    ));
    assert!(matches!(
        moment_magnitude(-1.0e16),
        Err(QuakesError::NonPositiveParameter { .. })
    ));
    assert!(matches!(
        moment_magnitude(f64::NAN),
        Err(QuakesError::NonFiniteParameter { .. })
    ));
}

/// With `Vp = 6.0 km/s` and `Vs = 3.5 km/s`, the S−P lag at 100 km equals
/// `100/3.5 - 100/6.0 = 11.90476 s` (`11.905 s ± 1e-3`).
#[test]
fn s_minus_p_time_at_100_km() {
    let model = WaveModel::new(6.0, 3.5).expect("crustal model");
    let arr = arrival_times_for_distance(100.0, model).expect("100 km arrivals");
    assert!(
        (arr.s_minus_p_s - 11.905).abs() <= 1e-3,
        "expected 11.905 s ± 1e-3, got {:.6} s",
        arr.s_minus_p_s
    );
    assert!((arr.p_arrival_s - 100.0 / 6.0).abs() <= 1e-12);
    assert!((arr.s_arrival_s - 100.0 / 3.5).abs() <= 1e-12);

    // 3D coordinates 100 km apart match scalar distance exactly.
    let arr3 = arrival_times(Vec3::new(0.0, 0.0, 0.0), Vec3::new(60.0, 80.0, 0.0), model)
        .expect("3D arrivals");
    assert!((arr3.s_minus_p_s - arr.s_minus_p_s).abs() <= 1e-12);

    // Invalid wave speeds rejected.
    assert!(matches!(
        WaveModel::new(3.5, 6.0),
        Err(QuakesError::InvalidWaveSpeeds)
    ));
}

/// Single spring-block stick-slip reproduces the exact analytical stick period
/// `T = 2(Fs - Fd) / (k * v)` with `simulated ÷ theory = 1.0 ± 1e-6`, both in
/// the inertial regime (`mass > 0`) and in the quasi-static limit (`mass = 0`).
#[test]
fn single_block_stick_slip_period() {
    // 1. Exact inertial stick-slip oscillator (mass > 0).
    let cfg = SingleBlockConfig {
        stiffness: 4.0,
        mass: 0.25,
        static_friction: 2.4,
        dynamic_friction: 1.0,
        driver_velocity: 0.28,
        ..SingleBlockConfig::default()
    };
    let mut block = SingleBlock::new(cfg).expect("single block");
    let theory = block.theoretical_stick_period();
    assert!(block.theoretical_slip_duration() > 0.0);
    let expected =
        2.0 * (cfg.static_friction - cfg.dynamic_friction) / (cfg.stiffness * cfg.driver_velocity);
    assert!((theory - expected).abs() <= 1e-12);

    for _ in 0..400 {
        block.step(Seconds(0.05));
    }
    let st = block.state();
    assert!(
        st.slip_count >= 3,
        "expected multiple slips, got {}",
        st.slip_count
    );
    let measured = st
        .last_stick_duration_s
        .expect("measured stick duration after 2+ slips");
    let ratio = measured / theory;
    assert!(
        (ratio - 1.0).abs() <= 1e-6,
        "expected inertial stick period ratio 1.0 ± 1e-6, got {ratio:.12} (measured={measured}, theory={theory})"
    );

    // 2. Quasi-static limit (mass = 0): full recurrence period equals 2(Fs - Fd)/(k * v).
    let qs_cfg = SingleBlockConfig {
        stiffness: 5.0,
        mass: 0.0,
        static_friction: 3.0,
        dynamic_friction: 1.0,
        driver_velocity: 0.4,
        ..SingleBlockConfig::default()
    };
    let mut qs = SingleBlock::new(qs_cfg).expect("quasi-static block");
    for _ in 0..250 {
        qs.step(Seconds(0.04));
    }
    let full_period = qs.state().last_period_s.expect("full period");
    let qs_ratio = full_period / qs.theoretical_stick_period();
    assert!(
        (qs_ratio - 1.0).abs() <= 1e-6,
        "expected quasi-static period ratio 1.0 ± 1e-6, got {qs_ratio:.12}"
    );
}

/// On an `OfcFault` with `alpha = 0.25` and `OfcBoundary::Periodic`, every
/// toppling transfers `4 * 0.25 = 1.0` of its released stress to neighbours, so
/// `(total_stress - initial_total_stress) - cumulative_drive_stress == 0` to `<= 1e-12`.
#[test]
fn ofc_conservative_stress_conserved() {
    let cfg = OfcConfig {
        width: 12,
        height: 12,
        alpha: 0.25,
        threshold: 1.0,
        boundary: OfcBoundary::Periodic,
        max_relaxation_waves: 2_000,
        ..OfcConfig::default()
    };
    // Keep total stress strictly below N * threshold so every conservative avalanche terminates naturally.
    let mut rng = Rng::new(42);
    let init: Vec<f64> = (0..144).map(|_| rng.next_f64() * 0.4).collect();
    let mut fault = OfcFault::from_stresses(cfg, &init).expect("conservative OFC fault");
    let initial_stress = fault.total_stress();

    for _ in 0..3 {
        let ev = fault.next_event().expect("avalanche event");
        assert!(ev.rupture_cells >= 1);
    }
    fault.apply(OfcInput::AddCellStress {
        x: 6,
        y: 6,
        delta: 1.5,
    });
    fault.apply(OfcInput::AddCellStress {
        x: 0,
        y: 11,
        delta: 1.2,
    });
    for _ in 0..3 {
        fault.step(Seconds(0.01));
    }

    let drift = (fault.total_stress() - initial_stress) - fault.state().cumulative_drive_stress;
    assert!(
        drift.abs() <= 1e-12,
        "expected conservative OFC stress drift <= 1e-12, got {drift:.3e}"
    );
}

/// Aki's (1965) maximum-likelihood estimator recovers `b = 1.0 ± 0.05` on
/// 10,000 seeded Gutenberg–Richter magnitudes drawn with `b = 1.0`.
#[test]
fn aki_b_value_of_gr_sample() {
    let mut rng = Rng::new(2026);
    let m_min = 3.0;
    let mut mags = Vec::with_capacity(10_000);
    for _ in 0..10_000 {
        mags.push(sample_gutenberg_richter(&mut rng, 1.0, m_min).expect("sample GR"));
    }

    let b = aki_b_value(&mags, m_min).expect("aki b-value");
    assert!(
        (b - 1.0).abs() <= 0.05,
        "expected Aki b-value 1.0 ± 0.05 on 10,000 samples, got {b:.5}"
    );

    let est = aki_b_value_estimate(&mags, m_min, 0.0).expect("aki estimate");
    assert_eq!(est.count, 10_000);
    assert!(est.std_error > 0.0 && est.std_error < 0.03);
}

/// A 2D Olami–Feder–Christensen fault with open boundaries (`alpha = 0.20`)
/// self-organizes into a power-law frequency–size distribution whose log–log
/// cumulative histogram is linear (`R² >= 0.96`) across at least 2.0 decades of
/// avalanche size (and produces a realistic Gutenberg–Richter magnitude slope).
#[test]
fn ofc_shows_power_law() {
    let cfg = OfcConfig {
        width: 36,
        height: 36,
        alpha: 0.20,
        threshold: 1.0,
        boundary: OfcBoundary::Open,
        max_catalog_events: 40_000,
        ..OfcConfig::default()
    };
    let mut fault = OfcFault::new(cfg, 42).expect("SOC OFC fault");

    // Burn-in past the uniform initial transient into the self-organized critical state.
    for _ in 0..25_000 {
        let _ = fault.next_event();
    }
    fault.clear_catalog();

    // Collect a large stationary catalogue.
    for _ in 0..25_000 {
        let _ = fault.next_event();
    }

    let sizes: Vec<u32> = fault.events().iter().map(|e| e.rupture_cells).collect();
    let max_size = sizes.iter().copied().max().unwrap_or(0);
    assert!(
        max_size >= 150,
        "expected avalanches spanning >2 decades of size, max_size={max_size}"
    );

    // Log-spaced cumulative avalanche-size thresholds spanning 2+ decades (s = 1..=100+).
    let mut xs = Vec::new();
    let mut ys = Vec::new();
    let thresholds = [1u32, 2, 3, 5, 8, 12, 20, 32, 50, 80, 125];
    for &s_min in &thresholds {
        let count = sizes.iter().filter(|&&s| s >= s_min).count();
        if count >= 15 {
            xs.push((s_min as f64).log10());
            ys.push(count as f64);
        }
    }
    let fit = log_linear_fit(&xs, &ys).expect("log-log power-law fit");
    assert!(
        fit.span >= 2.0,
        "expected power-law fit over >= 2.0 decades of avalanche size, got {:.3} decades",
        fit.span
    );
    assert!(
        fit.r_squared >= 0.96,
        "expected linear log-log power law (R^2 >= 0.96), got R^2={:.4}, slope={:.3}",
        fit.r_squared,
        fit.slope
    );
    assert!(
        fit.slope < -0.5 && fit.slope > -2.0,
        "expected physical power-law exponent in (-2.0, -0.5), got {:.3}",
        fit.slope
    );

    // Also verify Gutenberg-Richter magnitude histogram & Aki b-value are well-behaved.
    let mags: Vec<f64> = fault.events().iter().map(|e| e.magnitude).collect();
    let hist = magnitude_histogram(&mags, 3.9, 0.12, 20).expect("magnitude histogram");
    assert_eq!(hist.len(), 20);
    let b = aki_b_value(&mags, 4.12).expect("OFC Aki b-value");
    assert!(
        b > 0.6 && b < 1.8,
        "expected realistic OFC Gutenberg-Richter b-value near 1.0, got {b:.3}"
    );
}

/// Verifies multi-station S−P epicentre triangulation, Joyner–Boore (1981)
/// peak-ground-velocity attenuation, causal ground shaking, Burridge–Knopoff
/// chains, `Fault` facade, `Snapshot::restore` bit-exactness, and `Lockstep`.
#[test]
fn triangulation_attenuation_chain_and_determinism() {
    let model = WaveModel::CRUSTAL_DEFAULT;

    // 1. Epicentre triangulation from 3 non-collinear stations recovers exact (x, y).
    let true_epi = Vec2::new(23.5, -17.25);
    let stations = [
        Vec2::new(-72.0, 56.0),
        Vec2::new(82.0, 48.0),
        Vec2::new(-24.0, -78.0),
    ];
    let obs: Vec<StationSpObservation> = stations
        .iter()
        .map(|&st| {
            let arr = arrival_times(
                Vec3::new(true_epi.x, true_epi.y, 0.0),
                Vec3::new(st.x, st.y, 0.0),
                model,
            )
            .unwrap();
            StationSpObservation {
                station_km: st,
                s_minus_p_s: arr.s_minus_p_s,
                p_arrival_s: Some(10.0 + arr.p_arrival_s),
            }
        })
        .collect();
    let est = epicentre_from_sp(&obs, model).expect("triangulate epicentre");
    assert!((est.epicentre_km.x - true_epi.x).abs() <= 1e-6);
    assert!((est.epicentre_km.y - true_epi.y).abs() <= 1e-6);
    assert!(est.rms_residual_km <= 1e-6);
    assert!((est.origin_time_s.unwrap() - 10.0).abs() <= 1e-6);

    // 2. Joyner-Boore PGV decays strictly with distance and rises with magnitude.
    let pgv_10 = peak_ground_velocity(6.2, 10.0).unwrap();
    let pgv_10_deep = peak_ground_velocity_with_depth(6.2, 10.0, 8.0).unwrap();
    assert!(pgv_10 > pgv_10_deep && pgv_10_deep > 0.0);
    assert!((model.sp_distance_factor_km_s() - (6.0 * 3.5) / 2.5).abs() <= 1e-12);
    let pgv_40 = peak_ground_velocity(6.2, 40.0).unwrap();
    let pgv_100 = peak_ground_velocity(6.2, 100.0).unwrap();
    let pgv_200 = peak_ground_velocity(6.2, 200.0).unwrap();
    assert!(pgv_10 > pgv_40 && pgv_40 > pgv_100 && pgv_100 > pgv_200 && pgv_200 > 0.0);
    assert!(peak_ground_velocity(7.2, 40.0).unwrap() > pgv_40 * 2.5);

    // 3. Causal ground shaking: zero before P arrival, non-zero after S arrival.
    let ev = QuakeEvent {
        id: 1,
        time_s: 0.0,
        epicentre_km: Vec3::new(0.0, 0.0, 0.0),
        seismic_moment_nm: seismic_moment_from_magnitude(6.2).unwrap(),
        magnitude: 6.2,
        rupture_cells: 1,
        total_slip_m: 1.0,
    };
    let st_100 = Vec3::new(100.0, 0.0, 0.0);
    let before_p = ground_shaking_at(&ev, st_100, 10.0, model);
    assert_eq!(before_p.amplitude_m_s, 0.0);
    let during_s = ground_shaking_at(&ev, st_100, 31.0, model);
    assert!(during_s.s_envelope_m_s > 0.0);

    // 4. Burridge-Knopoff velocity-weakening friction & chain cascades.
    assert!(velocity_weakening_friction(0.0, 2.2, 0.85, 0.45) > 2.199);
    assert!(velocity_weakening_friction(10.0, 2.2, 0.85, 0.45) < 1.0);
    let mut bk = BurridgeKnopoff::new(BkConfig::default(), 42).unwrap();
    bk.apply(BkInput::PullDriver(0.5));
    for _ in 0..300 {
        bk.step(Seconds(1.0 / 30.0));
    }
    assert!(bk.state().total_events > 0);
    assert!(bk.slip_velocity_at(0.5) >= 0.0);

    // 5. Fault facade + Snapshot/restore bit-exactness + Lockstep stepping.
    let mut f1 = Fault::ofc(OfcConfig::default(), 77)
        .unwrap()
        .with_wave_model(WaveModel::new(6.2, 3.6).unwrap())
        .unwrap();
    assert!((f1.wave_model().vp_km_s - 6.2).abs() <= 1e-12);
    let mut f2 = Fault::ofc(OfcConfig::default(), 77)
        .unwrap()
        .with_wave_model(WaveModel::new(6.2, 3.6).unwrap())
        .unwrap();
    let mut f_bk = Fault::burridge_knopoff(BkConfig::default(), 99).unwrap();
    f_bk.step(Seconds(0.05));
    assert!(f_bk.time_s() > 0.0);

    // Exercise direct OFC point query and relax_avalanche.
    let mut ofc_direct = OfcFault::new(OfcConfig::default(), 13).unwrap();
    assert!(ofc_direct.stress_at(3.0, 3.0) >= 0.0);
    assert!(ofc_direct.relax_avalanche().is_none());
    for _ in 0..10 {
        f1.step(Seconds(0.05));
        f2.step(Seconds(0.05));
    }
    let snap = f1.snapshot();
    for _ in 0..10 {
        f1.step(Seconds(0.05));
        f2.step(Seconds(0.05));
    }
    assert_eq!(f1.state(), f2.state());
    f1.restore(&snap);
    for _ in 0..10 {
        f1.step(Seconds(0.05));
    }
    assert_eq!(f1.state(), f2.state());

    // Lockstep with single-block fault and OFC fault together.
    let mut fb = Fault::single_block(SingleBlockConfig::default()).unwrap();
    fb.apply(FaultInput::SingleBlock(SingleBlockInput::PullDriver(0.1)));
    for _ in 0..5 {
        f1.apply(FaultInput::Ofc(OfcInput::TriggerNextEvent));
    }
    let _b_res = f1.b_value(3.0);
    let mut lockstep = Lockstep::new(FixedClock::new(Seconds(1.0 / 30.0)));
    let res = lockstep.advance(Seconds(0.1), &mut [&mut fb, &mut f1]);
    assert_eq!(res.steps, 3);
    let _shake = f1.shaking_at(Vec3::new(10.0, 10.0, 0.0), f1.time_s());
}

/// Real-time advisory budget: stepping a game-scale `36×36` OFC fault with 64
/// `shaking_at` ground-motion queries per frame stays `<= 2.0 ms` per frame
/// (raw per-step p99 and max via `FramePacingStats::record`, no averaging).
#[test]
#[ignore = "realtime_budget"]
fn fault_36x36_ofc_step() {
    const BUDGET_MS: f64 = 2.0;
    const FRAMES: usize = 120;

    let cfg = OfcConfig {
        width: 36,
        height: 36,
        alpha: 0.20,
        loading_rate: 0.02,
        boundary: OfcBoundary::Open,
        ..OfcConfig::default()
    };
    let mut fault = Fault::ofc(cfg, 42).expect("build 36x36 OFC fault");
    let dt = Seconds(1.0 / 60.0);

    // Warm up into active seismicity before sampling individual frames.
    for _ in 0..10 {
        fault.apply(FaultInput::Ofc(OfcInput::TriggerNextEvent));
    }
    for _ in 0..5 {
        fault.step(dt);
    }

    let query_pts: Vec<Vec3> = (0..64)
        .map(|i| Vec3::new((i % 8) as f64 * 12.0, (i / 8) as f64 * 12.0, 0.0))
        .collect();

    let stats = FramePacingStats::record(FRAMES, |_frame| {
        fault.step(dt);
        let t = fault.time_s();
        let mut accum = 0.0;
        for &pt in &query_pts {
            accum += fault.shaking_at(pt, t).amplitude_m_s;
        }
        std::hint::black_box(accum);
    });
    std::println!("{}", stats.summary("fault_36x36_ofc_step"));
    stats
        .check_budget(BUDGET_MS, true, "fault_36x36_ofc_step")
        .unwrap_or_else(|e| panic!("{e}"));
}

/// Undamped SDOF free vibration with `m = 1 kg, k = 4π² N/m` oscillates at
/// `T = 2π√(m/k) = 1.0 ± 1e-3 s`, measured from interpolated zero crossings.
#[test]
fn sdof_free_vibration_period_matches_two_pi_root_m_over_k() {
    let k = 4.0 * core::f64::consts::PI * core::f64::consts::PI;
    let mut osc = SdofOscillator::from_mass_stiffness(1.0, k, 0.0)
        .expect("valid undamped SDOF oscillator")
        .with_initial_state(1.0, 0.0);
    assert!((osc.stiffness_per_mass() - k).abs() <= 1e-10);
    assert_eq!(osc.damping_per_mass(), 0.0);

    // Reject invalid parameters cleanly.
    assert!(matches!(
        SdofOscillator::new(0.0, 0.05),
        Err(QuakesError::NonPositiveParameter { .. })
    ));
    assert!(matches!(
        SdofOscillator::new(1.0, -0.01),
        Err(QuakesError::InvalidDamping)
    ));
    assert!(matches!(
        SdofOscillator::new(1.0, 1.0),
        Err(QuakesError::InvalidDamping)
    ));

    let dt = 0.002;
    let mut crossings = Vec::new();
    let mut prev_u = osc.u;
    let mut t = 0.0;
    for _ in 0..3_000 {
        osc.step_newmark(dt, 0.0);
        if let Some(t_cross) = upward_zero_crossing_time(t, dt, prev_u, osc.u) {
            crossings.push(t_cross);
        }
        prev_u = osc.u;
        t += dt;
    }
    assert!(crossings.len() >= 5);
    let measured_period = mean_crossing_period(&crossings);
    assert!(
        (measured_period - 1.0).abs() <= 1e-3,
        "expected T = 1.0 ± 1e-3 s, got {measured_period:.6} s"
    );
}

/// Undamped Newmark average-acceleration (`γ = 1/2, β = 1/4`) conserves
/// mechanical energy over 1000 full periods at `dt = T/50` to within `±1e-9`.
#[test]
fn sdof_undamped_newmark_conserves_energy() {
    let mut osc = SdofOscillator::new(1.0, 0.0)
        .expect("undamped SDOF")
        .with_initial_state(0.75, 0.25);
    let e0 = osc.energy_per_mass();
    let dt = 1.0 / 50.0;
    let mut max_rel_err = 0.0_f64;
    for _ in 0..50_000 {
        osc.step_newmark(dt, 0.0);
        let rel = ((osc.energy_per_mass() - e0) / e0).abs();
        if rel > max_rel_err {
            max_rel_err = rel;
        }
    }
    assert!(
        max_rel_err <= 1e-9,
        "expected relative energy drift <= 1e-9 over 1000 periods, got {max_rel_err:.3e}"
    );
}

/// Under harmonic base acceleration at `ω = ω_n` with `ζ = 0.05`, the steady-state
/// dynamic amplification factor `ω_n² · |u|_peak / a_0` converges to `1 / (2ζ) = 10.0 ± 0.3`.
#[test]
fn sdof_resonant_amplification_is_one_over_two_zeta() {
    let zeta = 0.05;
    let period = 1.0;
    let mut osc = SdofOscillator::new(period, zeta).expect("damped SDOF");
    let omega_n = osc.omega_n();
    let a0 = 1.0;
    let dt = 0.002;
    let total_steps = 30_000; // 60 periods so transient exp(-zeta*omega*t) < 1e-8
    let mut steady_peak = 0.0_f64;
    for step in 1..=total_steps {
        let t = step as f64 * dt;
        let ag = a0 * (omega_n * t).sin();
        osc.step_newmark(dt, ag);
        if step > 25_000 {
            steady_peak = steady_peak.max(osc.u.abs());
        }
    }
    let daf = (omega_n * omega_n * steady_peak) / a0;
    assert!(
        (daf - 10.0).abs() <= 0.3,
        "expected resonant DAF = 10.0 ± 0.3, got {daf:.4}"
    );
}

struct FreeVibrationElongation {
    recurrence_period_ratio: f64,
    crossing_period_ratio: f64,
    peak_displacement: f64,
    min_envelope_amplitude: f64,
    max_envelope_amplitude: f64,
}

fn newmark_period_elongation_closed_form(r: f64) -> f64 {
    let pi_r = core::f64::consts::PI * r;
    pi_r / pi_r.atan()
}

fn step_load_overshoot_closed_form(zeta: f64) -> f64 {
    1.0 + (-core::f64::consts::PI * zeta / (1.0 - zeta * zeta).sqrt()).exp()
}

fn half_sine_peak_closed_form() -> f64 {
    core::f64::consts::FRAC_PI_2
}

fn discrete_envelope_amplitude(prev_u: f64, curr_u: f64, cos_theta: f64, sin2_theta: f64) -> f64 {
    let amp_sq =
        (prev_u * prev_u + curr_u * curr_u - 2.0 * prev_u * curr_u * cos_theta) / sin2_theta;
    amp_sq.max(0.0).sqrt()
}

fn upward_zero_crossing_time(t_prev: f64, dt: f64, prev_u: f64, curr_u: f64) -> Option<f64> {
    if prev_u <= 0.0 && curr_u > 0.0 {
        let frac = -prev_u / (curr_u - prev_u);
        Some(t_prev + frac * dt)
    } else {
        None
    }
}

fn recurrence_period_sample(prev_prev_u: f64, prev_u: f64, curr_u: f64, dt: f64) -> Option<f64> {
    if prev_u.abs() < 0.5 {
        return None;
    }
    let cos_theta = (curr_u + prev_prev_u) / (2.0 * prev_u);
    let theta = cos_theta.acos();
    Some(core::f64::consts::TAU * dt / theta)
}

fn mean_crossing_period(crossings: &[f64]) -> f64 {
    assert!(crossings.len() >= 2, "need at least two crossings");
    (crossings[crossings.len() - 1] - crossings[0]) / (crossings.len() - 1) as f64
}

fn run_undamped_newmark_free_vibration(r: f64) -> FreeVibrationElongation {
    let period_s = 1.0;
    let dt = r * period_s;
    let total_steps = (400.0 / dt).round() as usize;
    let mut osc = SdofOscillator::new(period_s, 0.0)
        .expect("undamped SDOF")
        .with_initial_state(1.0, 0.0);

    let theta_exact = 2.0 * (core::f64::consts::PI * r).atan();
    let cos_theta = theta_exact.cos();
    let sin2_theta = 1.0 - cos_theta * cos_theta;

    let mut prev_u = osc.u;
    let mut prev_prev_u = prev_u;
    let mut peak_displacement = osc.u.abs();
    let mut min_envelope = f64::INFINITY;
    let mut max_envelope = 0.0_f64;
    let mut crossings = Vec::new();
    let mut recurrence_sum = 0.0_f64;
    let mut recurrence_count = 0usize;

    for step in 1..=total_steps {
        let t_prev = (step - 1) as f64 * dt;
        osc.step_newmark(dt, 0.0);
        let curr_u = osc.u;

        peak_displacement = peak_displacement.max(curr_u.abs());

        let amp = discrete_envelope_amplitude(prev_u, curr_u, cos_theta, sin2_theta);
        min_envelope = min_envelope.min(amp);
        max_envelope = max_envelope.max(amp);

        if let Some(t_cross) = upward_zero_crossing_time(t_prev, dt, prev_u, curr_u) {
            crossings.push(t_cross);
        }
        if step >= 2 {
            if let Some(t_bar) = recurrence_period_sample(prev_prev_u, prev_u, curr_u, dt) {
                recurrence_sum += t_bar;
                recurrence_count += 1;
            }
        }

        prev_prev_u = prev_u;
        prev_u = curr_u;
    }

    assert!(recurrence_count > 0, "expected well-conditioned steps");
    assert!(crossings.len() >= 10, "expected multiple zero crossings");

    FreeVibrationElongation {
        recurrence_period_ratio: (recurrence_sum / recurrence_count as f64) / period_s,
        crossing_period_ratio: mean_crossing_period(&crossings) / period_s,
        peak_displacement,
        min_envelope_amplitude: min_envelope,
        max_envelope_amplitude: max_envelope,
    }
}

fn assert_newmark_recurrence_period_elongation(r: f64, table_expected: f64, rel_tol: f64) {
    let closed_form = newmark_period_elongation_closed_form(r);
    assert!(
        (closed_form - table_expected).abs() <= 1e-6,
        "closed form πr/atan(πr) at r={r} is {closed_form:.9}, expected table value {table_expected:.6} ± 1e-6"
    );

    let stats = run_undamped_newmark_free_vibration(r);
    let rel_err = (stats.recurrence_period_ratio - closed_form).abs() / closed_form;
    assert!(
        rel_err <= rel_tol,
        "r={r}: recurrence T̄/T = {:.12}, closed form = {closed_form:.12}, rel_err = {rel_err:.3e} > {rel_tol:.1e}",
        stats.recurrence_period_ratio
    );
}

fn assert_newmark_crossing_period_elongation(r: f64, table_expected: f64, rel_tol: f64) {
    let closed_form = newmark_period_elongation_closed_form(r);
    assert!(
        (closed_form - table_expected).abs() <= 1e-6,
        "closed form πr/atan(πr) at r={r} is {closed_form:.9}, expected table value {table_expected:.6} ± 1e-6"
    );

    let stats = run_undamped_newmark_free_vibration(r);
    let rel_err = (stats.crossing_period_ratio - closed_form).abs() / closed_form;
    assert!(
        rel_err <= rel_tol,
        "r={r}: crossing T̄/T = {:.9}, closed form = {closed_form:.9}, rel_err = {rel_err:.3e} > {rel_tol:.1e}",
        stats.crossing_period_ratio
    );
}

fn measure_step_load_overshoot(steps_per_period: usize) -> f64 {
    let period_s = 1.0;
    let zeta = 0.05;
    let a0 = 1.0;
    let dt = period_s / steps_per_period as f64;
    let total_steps = (5.0 / dt).round() as usize;

    let mut osc = SdofOscillator::new(period_s, zeta).expect("damped SDOF");
    let mut peak_u = 0.0_f64;
    for _ in 0..total_steps {
        osc.step_newmark(dt, -a0);
        peak_u = peak_u.max(osc.u.abs());
    }
    osc.stiffness_per_mass() * peak_u / a0
}

fn measure_half_sine_pulse_peak(steps_per_period: usize) -> f64 {
    let period_s = 1.0;
    let t_d = 0.5 * period_s;
    let a0 = 1.0;
    let dt = period_s / steps_per_period as f64;
    let total_steps = (3.0 / dt).round() as usize;

    let mut osc = SdofOscillator::new(period_s, 0.0).expect("undamped SDOF");
    let mut peak_u = 0.0_f64;
    for step in 1..=total_steps {
        let t = step as f64 * dt;
        let ag = if t <= t_d {
            -a0 * (core::f64::consts::PI * t / t_d).sin()
        } else {
            0.0
        };
        osc.step_newmark(dt, ag);
        peak_u = peak_u.max(osc.u.abs());
    }
    osc.stiffness_per_mass() * peak_u / a0
}

fn assert_second_order_convergence(
    label: &str,
    expected: f64,
    min_ratio: f64,
    measure: impl Fn(usize) -> f64,
) {
    let err_100 = (measure(100) - expected).abs();
    let err_200 = (measure(200) - expected).abs();
    let err_400 = (measure(400) - expected).abs();

    assert!(
        err_200 > 0.0 && err_400 > 0.0,
        "{label}: expected positive finite discretization errors"
    );
    let ratio_1 = err_100 / err_200;
    let ratio_2 = err_200 / err_400;
    assert!(
        ratio_1 >= min_ratio && ratio_2 >= min_ratio,
        "{label}: expected >= {min_ratio}x error reduction per halving, got ratios {ratio_1:.3} and {ratio_2:.3} (errs: {err_100:.3e}, {err_200:.3e}, {err_400:.3e})"
    );
}

/// Undamped Newmark period elongation from the exact 3-term recurrence at `r = 0.05`:
/// `T̄ / T = πr / atan(πr) = 1.008171` (Chopra §5.4).
#[test]
fn newmark_recurrence_period_elongation_r005() {
    assert_newmark_recurrence_period_elongation(0.05, 1.008_171, 1e-9);
}

/// Undamped Newmark period elongation from the exact 3-term recurrence at `r = 0.10`:
/// `T̄ / T = πr / atan(πr) = 1.032075` (Chopra §5.4).
#[test]
fn newmark_recurrence_period_elongation_r010() {
    assert_newmark_recurrence_period_elongation(0.10, 1.032_075, 1e-9);
}

/// Undamped Newmark period elongation from the exact 3-term recurrence at `r = 0.20`:
/// `T̄ / T = πr / atan(πr) = 1.120033` (Chopra §5.4).
#[test]
fn newmark_recurrence_period_elongation_r020() {
    assert_newmark_recurrence_period_elongation(0.20, 1.120_033, 1e-9);
}

/// Undamped Newmark period elongation from the exact 3-term recurrence at `r = 0.50`:
/// `T̄ / T = πr / atan(πr) = 1.564718` (Chopra §5.4).
#[test]
fn newmark_recurrence_period_elongation_r050() {
    assert_newmark_recurrence_period_elongation(0.50, 1.564_718, 1e-9);
}

/// Undamped Newmark period elongation from interpolated zero crossings over 400 s at `r = 0.05`.
#[test]
fn newmark_crossing_period_elongation_r005() {
    assert_newmark_crossing_period_elongation(0.05, 1.008_171, 5e-6);
}

/// Undamped Newmark period elongation from interpolated zero crossings over 400 s at `r = 0.10`.
#[test]
fn newmark_crossing_period_elongation_r010() {
    assert_newmark_crossing_period_elongation(0.10, 1.032_075, 5e-6);
}

/// Undamped Newmark period elongation from interpolated zero crossings over 400 s at `r = 0.20`.
#[test]
fn newmark_crossing_period_elongation_r020() {
    assert_newmark_crossing_period_elongation(0.20, 1.120_033, 1e-4);
}

/// Undamped Newmark period elongation from interpolated zero crossings over 400 s at `r = 0.50`.
#[test]
fn newmark_crossing_period_elongation_r050() {
    assert_newmark_crossing_period_elongation(0.50, 1.564_718, 1e-4);
}

/// Undamped Newmark average acceleration (`γ = 1/2, β = 1/4`) introduces zero
/// numerical damping: peak displacement and position-only envelope amplitude
/// stay `1.0 ± 1e-9` across all tested step ratios `r ∈ {0.05, 0.1, 0.2, 0.5}`.
#[test]
fn newmark_undamped_peak_displacement_stays_one() {
    for r in [0.05, 0.10, 0.20, 0.50] {
        let stats = run_undamped_newmark_free_vibration(r);
        assert!(
            (stats.peak_displacement - 1.0).abs() <= 1e-9,
            "r={r}: peak displacement = {:.12}, expected 1.0 ± 1e-9",
            stats.peak_displacement
        );
        assert!(
            (stats.min_envelope_amplitude - 1.0).abs() <= 1e-9
                && (stats.max_envelope_amplitude - 1.0).abs() <= 1e-9,
            "r={r}: position-only envelope [{:.12}, {:.12}] drifted outside 1.0 ± 1e-9",
            stats.min_envelope_amplitude,
            stats.max_envelope_amplitude
        );
    }
}

/// Damped SDOF response to a suddenly applied constant base load (`a_g = -1 m/s²`,
/// `T = 1 s`, `ζ = 0.05`) peaks at `u_max / u_st = 1 + exp(-πζ / √(1 - ζ²)) = 1.854468`
/// within `4e-4` at `Δt = T / 200` (Chopra §4.3).
#[test]
fn sdof_step_load_overshoot_matches_one_plus_exp_minus_pi_zeta() {
    let expected = step_load_overshoot_closed_form(0.05);
    assert!(
        (expected - 1.854_468).abs() <= 1e-6,
        "closed form step overshoot is {expected:.9}, expected 1.854468 ± 1e-6"
    );

    let measured = measure_step_load_overshoot(200);
    let err = (measured - expected).abs();
    assert!(
        err <= 4e-4,
        "step-load overshoot at dt=T/200: measured={measured:.6}, expected={expected:.6}, abs_err={err:.3e} > 4e-4"
    );
}

/// Step-load peak error converges at second order: each halving of `Δt` across
/// `T/100 → T/200 → T/400` shrinks the absolute error by at least `3.5×`.
#[test]
fn sdof_step_load_overshoot_converges_at_second_order() {
    assert_second_order_convergence(
        "step-load overshoot",
        step_load_overshoot_closed_form(0.05),
        3.5,
        measure_step_load_overshoot,
    );
}

/// Undamped SDOF response to a half-cycle sine pulse of duration `t_d = T / 2`
/// peaks at `u_max / u_st0 = π / 2 = 1.570796` within `8e-4` at `Δt = T / 200`
/// (Chopra §4.8).
#[test]
fn sdof_half_sine_pulse_peak_is_pi_over_two_at_td_half_tn() {
    let expected = half_sine_peak_closed_form();
    #[allow(clippy::approx_constant)]
    let table_value = 1.570_796;
    assert!(
        (expected - table_value).abs() <= 1e-6,
        "closed form half-sine peak is {expected:.9}, expected 1.570796 ± 1e-6"
    );

    let measured = measure_half_sine_pulse_peak(200);
    let err = (measured - expected).abs();
    assert!(
        err <= 8e-4,
        "half-sine peak at dt=T/200: measured={measured:.6}, expected={expected:.6}, abs_err={err:.3e} > 8e-4"
    );
}

/// Half-sine pulse peak error converges at second order: each halving of `Δt`
/// across `T/100 → T/200 → T/400` shrinks the absolute error by at least `3.5×`.
#[test]
fn sdof_half_sine_pulse_peak_converges_at_second_order() {
    assert_second_order_convergence(
        "half-sine pulse peak",
        half_sine_peak_closed_form(),
        3.5,
        measure_half_sine_pulse_peak,
    );
}

/// Verifies the extracted Newmark acceptance helpers directly on exact analytical
/// sequences and edge cases (non-crossing, exact-zero crossing, near-zero skip
/// in recurrence recovery, damped vs undamped discrete envelope amplitude).
#[test]
fn newmark_helper_invariants_and_edge_cases() {
    assert!(upward_zero_crossing_time(1.0, 0.1, 0.2, 0.4).is_none());
    assert!(upward_zero_crossing_time(1.0, 0.1, 0.2, -0.4).is_none());
    assert_eq!(upward_zero_crossing_time(1.0, 0.1, 0.0, 0.5), Some(1.0));
    let mid = upward_zero_crossing_time(2.0, 0.2, -0.25, 0.75).expect("crossing");
    assert!((mid - 2.05).abs() <= 1e-12);
    assert!((mean_crossing_period(&[0.5, 1.5, 2.5, 3.5]) - 1.0).abs() <= 1e-12);

    let theta = 2.0 * (core::f64::consts::PI * 0.1).atan();
    let cos_t = theta.cos();
    let sin2_t = 1.0 - cos_t * cos_t;
    let exact_env = discrete_envelope_amplitude(theta.cos(), (2.0 * theta).cos(), cos_t, sin2_t);
    assert!((exact_env - 1.0).abs() <= 1e-12);
    let damped_env = discrete_envelope_amplitude(
        0.95 * theta.cos(),
        0.90 * (2.0 * theta).cos(),
        cos_t,
        sin2_t,
    );
    assert!(damped_env < 0.97);

    assert!(recurrence_period_sample(1.0, 0.49, -1.0, 0.1).is_none());
    let rec_period = recurrence_period_sample(1.0, cos_t, (2.0 * theta).cos(), 0.1)
        .expect("well-conditioned recurrence sample");
    assert!((rec_period - newmark_period_elongation_closed_form(0.1)).abs() <= 1e-12);
    assert!((step_load_overshoot_closed_form(0.0) - 2.0).abs() <= 1e-12);
}

/// Code rule of thumb: a 6-storey building has natural period `T_n = 0.1 * 6 = 0.6 ± 1e-12 s`
/// and rejects invalid storey counts (`0` or `> 200`).
#[test]
fn building_period_rule_of_thumb() {
    let b6 = Building::new(6, Vec3::new(15.0, 0.0, 0.0)).expect("6-storey building");
    assert!((b6.natural_period_s() - 0.6).abs() <= 1e-12);
    assert!((b6.height_m() - 18.0).abs() <= 1e-12);

    let mut b_custom =
        Building::with_damping(4, Vec3::new(10.0, 0.0, 0.0), 0.08).expect("custom damping");
    b_custom.step_accel(0.01, Vec2::new(2.0, -1.0));
    let drift_vec = b_custom.roof_drift_vec_m();
    assert!(drift_vec.x.abs() > 0.0 && drift_vec.y.abs() > 0.0);
    assert!(b_custom.drift_ratio() > 0.0);

    assert!(matches!(
        Building::new(0, Vec3::ZERO),
        Err(QuakesError::InvalidStoreys)
    ));
    assert!(matches!(
        Building::new(201, Vec3::ZERO),
        Err(QuakesError::InvalidStoreys)
    ));
    assert!(matches!(
        Building::new(6, Vec3::new(f64::NAN, 0.0, 0.0)),
        Err(QuakesError::NonFiniteParameter { .. })
    ));
}

/// At 15 km from an M6.0 earthquake (`WaveModel::CRUSTAL_DEFAULT`, S-wave
/// carrier `1.6 Hz ⇒ T = 0.625 s`), the 6-storey mid-rise (`T_6 = 0.60 s`)
/// develops a peak drift ratio at least `1.5×` larger than both the 2-storey
/// house (`T_2 = 0.20 s`) and 20-storey tower (`T_20 = 2.0 s`).
#[test]
fn mid_rise_sways_most_under_s_wave() {
    let model = WaveModel::CRUSTAL_DEFAULT;
    let ev = QuakeEvent {
        id: 1,
        time_s: 0.0,
        epicentre_km: Vec3::new(0.0, 0.0, -10.0),
        seismic_moment_nm: seismic_moment_from_magnitude(6.0).expect("M6 moment"),
        magnitude: 6.0,
        rupture_cells: 1,
        total_slip_m: 1.0,
    };
    let pos = Vec3::new(15.0, 0.0, 0.0);
    let mut row = BuildingRow::new(vec![
        Building::new(2, pos).unwrap(),
        Building::new(6, pos).unwrap(),
        Building::new(20, pos).unwrap(),
    ]);

    let dt = 0.005;
    let events = [ev];
    for step in 1..=3_200 {
        let t = step as f64 * dt;
        row.step_with_events(Seconds(dt), &events, t, model);
    }

    let b = row.buildings();
    let d2 = b[0].peak_drift_ratio;
    let d6 = b[1].peak_drift_ratio;
    let d20 = b[2].peak_drift_ratio;
    let ratio = d6 / d2.max(d20);
    assert!(
        ratio >= 1.5,
        "expected 6-storey peak drift ratio >= 1.5x max(2-st, 20-st), got {ratio:.3}x (d2={d2:.5}, d6={d6:.5}, d20={d20:.5})"
    );
}

/// Elastic pseudo-acceleration response spectrum `S_a(T)` of the synthetic M6.0
/// ground acceleration record at 15 km peaks near the S-wave carrier period
/// `T = 1 / 1.6 Hz = 0.625 ± 0.15 s`.
#[test]
fn response_spectrum_peaks_near_s_carrier_period() {
    let model = WaveModel::CRUSTAL_DEFAULT;
    let ev = QuakeEvent {
        id: 1,
        time_s: 0.0,
        epicentre_km: Vec3::new(0.0, 0.0, -10.0),
        seismic_moment_nm: seismic_moment_from_magnitude(6.0).expect("M6 moment"),
        magnitude: 6.0,
        rupture_cells: 1,
        total_slip_m: 1.0,
    };
    let pos = Vec3::new(15.0, 0.0, 0.0);
    let dt = 0.005;
    let n = 3_200;
    let mut accel = Vec::with_capacity(n);
    let mut prev_v = 0.0;
    for step in 1..=n {
        let t = step as f64 * dt;
        let gm = ground_shaking_at(&ev, pos, t, model);
        let cur_v = gm.velocity_m_s.y; // transverse S-wave component
        accel.push((cur_v - prev_v) / dt);
        prev_v = cur_v;
    }

    let periods: Vec<f64> = (1..=60).map(|i| 0.10 + i as f64 * 0.04).collect();
    let sa = response_spectrum(&periods, 0.05, &accel, dt).expect("response spectrum");
    assert_eq!(sa.len(), periods.len());

    let (peak_idx, _) = sa
        .iter()
        .enumerate()
        .max_by(|(_, a), (_, b)| a.total_cmp(b))
        .expect("non-empty spectrum");
    let peak_period = periods[peak_idx];
    assert!(
        (peak_period - 0.625).abs() <= 0.15,
        "expected S_a(T) peak near 0.625 ± 0.15 s, got {peak_period:.3} s"
    );

    // Reject invalid spectrum parameters.
    assert!(matches!(
        response_spectrum(&periods, 1.0, &accel, dt),
        Err(QuakesError::InvalidDamping)
    ));
    assert!(matches!(
        response_spectrum(&periods, 0.05, &[f64::NAN], dt),
        Err(QuakesError::NonFiniteParameter { .. })
    ));
}

/// Saving and restoring a [`BuildingRow`] snapshot replays bit-identically,
/// and stepping with `Fault` + `BuildingRowInput` is deterministic.
#[test]
fn building_row_deterministic_snapshot() {
    let mut row_a = BuildingRow::valley_town(Vec2::new(-10.0, 0.0)).expect("valley town");
    let mut row_b = row_a.clone();
    assert_eq!(row_a.buildings().len(), 30);

    let mut fault = Fault::ofc(OfcConfig::default(), 42).expect("ofc fault");
    fault.apply(FaultInput::Ofc(OfcInput::TriggerNextEvent));
    for _ in 0..20 {
        row_a.step_with_fault(Seconds(0.02), &fault);
        row_b.step_with_fault(Seconds(0.02), &fault);
    }
    assert_eq!(row_a.state(), row_b.state());

    let snap = row_a.snapshot();
    row_a.apply(BuildingRowInput::SetUniformAcceleration(Vec2::new(
        1.5, -0.8,
    )));
    row_b.apply(BuildingRowInput::SetUniformAcceleration(Vec2::new(
        1.5, -0.8,
    )));
    for _ in 0..30 {
        row_a.step(Seconds(0.02));
        row_b.step(Seconds(0.02));
    }
    assert_eq!(row_a.state(), row_b.state());

    // Restore snapshot and replay the exact same inputs -> bit-identical state.
    row_a.restore(&snap);
    row_a.apply(BuildingRowInput::SetUniformAcceleration(Vec2::new(
        1.5, -0.8,
    )));
    for _ in 0..30 {
        row_a.step(Seconds(0.02));
    }
    assert_eq!(row_a.state(), row_b.state());
    assert!(row_a.time_s() > 0.0);

    // Exercise SetGroundVelocity and Reset inputs.
    row_a.apply(BuildingRowInput::SetGroundVelocity {
        index: 0,
        velocity_m_s: Vec2::new(0.4, 0.1),
    });
    row_a.step(Seconds(0.02));
    assert!(row_a.buildings()[0].roof_drift_m().abs() > 0.0);
    row_a.apply(BuildingRowInput::Reset);
    assert_eq!(row_a.buildings()[0].roof_drift_m(), 0.0);
    row_a.buildings_mut()[0].step_accel(0.01, Vec2::new(1.0, 0.0));
    assert!(row_a.buildings()[0].roof_drift_m().abs() > 0.0);
}

/// Same-run interleaved-ratio regression guard for 100 steps of the 30-building
/// valley town (`BuildingRow::step_with_events`) against a fixed reference loop
/// (`<= 1.5x`).
#[test]
#[ignore = "same_run_ratio"]
fn building_row_100_step() {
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

    // Warm up caches.
    for s in 1..=20 {
        row.step_with_events(Seconds(0.02), &events, s as f64 * 0.02, model);
    }

    const REF_ITERS: u32 = 300_000;
    const MAX_RATIO: f64 = 1.5;
    let measurement = measure_interleaved_ratio(
        7,
        || {
            row.reset();
            for s in 1..=100 {
                row.step_with_events(Seconds(0.02), &events, 4.0 + s as f64 * 0.02, model);
            }
            std::hint::black_box(row.buildings()[4].peak_drift_ratio);
        },
        || {
            let _ = reference_work_loop(REF_ITERS);
        },
    );
    if let Err(msg) = check_ratio_budget(
        &measurement,
        MAX_RATIO,
        cfg!(not(coverage)),
        "building_row_100_step",
    ) {
        panic!("{msg}");
    }
}
