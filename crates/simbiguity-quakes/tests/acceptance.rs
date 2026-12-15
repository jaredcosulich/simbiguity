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

use simbiguity_core::timing::FramePacingStats;
use simbiguity_core::{FixedClock, Lockstep, Rng, Seconds, Simulation, Snapshot};
use simbiguity_math::{Vec2, Vec3};
use simbiguity_quakes::{
    aki_b_value, aki_b_value_estimate, arrival_times, arrival_times_for_distance,
    epicentre_from_sp, ground_shaking_at, log_linear_fit, magnitude_histogram, moment_magnitude,
    peak_ground_velocity, peak_ground_velocity_with_depth, sample_gutenberg_richter,
    seismic_moment, seismic_moment_from_magnitude, velocity_weakening_friction, BkConfig, BkInput,
    BurridgeKnopoff, Fault, FaultInput, OfcBoundary, OfcConfig, OfcFault, OfcInput, QuakeEvent,
    QuakesError, SingleBlock, SingleBlockConfig, SingleBlockInput, StationSpObservation, WaveModel,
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
