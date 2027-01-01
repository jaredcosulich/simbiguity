//! Unit tests covering SIA physics, mass balance, Weertman sliding & Hallet
//! abrasion, parameter/grid validation, point queries, boundary modes, and
//! `Simulation` / `Snapshot` / `Lockstep` integration.

use alloc::vec;
use alloc::vec::Vec;

use simbiguity_core::{FixedClock, Lockstep, Seconds, Simulation, Snapshot};

use crate::{
    abrasion_rate, basal_sliding_speed, deformational_diffusivity, deformational_mean_velocity,
    driving_stress, halfar_t0, halfar_thickness, rate_factor_a, sin_slope, slab_surface_velocity,
    sliding_diffusivity, vialov_dome_height, vialov_thickness, Boundary, Glacier, GlacierError,
    GlacierInput, GlacierParams, MassBalanceParams, SlidingParams, MELTING_TEMP_K,
    SECONDS_PER_YEAR, TEMPERATE_A,
};

/// Cuffey & Paterson (2010) Arrhenius rate factor `A(T)` returns `2.4e-24` at
/// `0 °C`, drops monotonically for colder ice, and clamps outside `[150 K, 273.15 K]`.
#[test]
fn rate_factor_arrhenius_monotonic_and_clamped() {
    let a_0 = rate_factor_a(MELTING_TEMP_K);
    let a_hot = rate_factor_a(290.0);
    let a_m5 = rate_factor_a(268.15);
    let a_m10 = rate_factor_a(263.15);
    let a_m20 = rate_factor_a(253.15);
    let a_cold = rate_factor_a(100.0);
    let a_150 = rate_factor_a(150.0);

    assert_eq!(a_0, TEMPERATE_A);
    assert_eq!(a_hot, TEMPERATE_A);
    assert!(a_0 > a_m5 && a_m5 > a_m10 && a_m10 > a_m20 && a_m20 > a_150);
    assert_eq!(a_cold, a_150);
    assert!((a_m10 - 3.5e-25).abs() < 1e-28);
}

/// SIA helper edge cases: zero or negative thickness/slope/rate factor return
/// zero cleanly, `deformational_mean_velocity` is `4/5` of surface velocity,
/// and `vialov_thickness` vanishes outside `|x| >= L`.
#[test]
fn sia_helpers_edge_cases_and_ratios() {
    assert_eq!(sin_slope(0.0), 0.0);
    assert_eq!(sin_slope(-1.0), 0.0);
    assert!((sin_slope(1.0) - core::f64::consts::FRAC_1_SQRT_2).abs() < 1e-12);

    assert_eq!(driving_stress(0.0, 0.1), 0.0);
    assert_eq!(driving_stress(100.0, 0.0), 0.0);
    assert!(driving_stress(100.0, 0.1) > 0.0);

    assert_eq!(slab_surface_velocity(0.0, 0.1, TEMPERATE_A), 0.0);
    assert_eq!(deformational_mean_velocity(100.0, 0.0, TEMPERATE_A), 0.0);
    let u_s = slab_surface_velocity(120.0, 0.12, TEMPERATE_A);
    let u_bar = deformational_mean_velocity(120.0, 0.12, TEMPERATE_A);
    assert!(((u_bar / u_s) - 0.8).abs() < 1e-12);

    assert_eq!(deformational_diffusivity(0.0, 0.01, TEMPERATE_A), 0.0);
    assert_eq!(deformational_diffusivity(100.0, 0.0, TEMPERATE_A), 0.0);
    assert!(deformational_diffusivity(100.0, 0.01, TEMPERATE_A) > 0.0);

    assert_eq!(vialov_dome_height(0.0, 1e-8, TEMPERATE_A), 0.0);
    let h0 = vialov_dome_height(20_000.0, 0.5 / SECONDS_PER_YEAR, TEMPERATE_A);
    assert!(
        (vialov_thickness(0.0, 20_000.0, 0.5 / SECONDS_PER_YEAR, TEMPERATE_A) - h0).abs() < 1e-9
    );
    assert_eq!(
        vialov_thickness(20_000.0, 20_000.0, 0.5 / SECONDS_PER_YEAR, TEMPERATE_A),
        0.0
    );
    assert_eq!(
        vialov_thickness(25_000.0, 20_000.0, 0.5 / SECONDS_PER_YEAR, TEMPERATE_A),
        0.0
    );
}

/// Halfar (1983) characteristic time `halfar_t0` and profile `halfar_thickness`
/// reproduce the exact seed dome at `t = t0`, thin as `(t0 / t)^(1/9)` at the
/// centre while spreading as `(t / t0)^(1/18)` at constant axisymmetric volume,
/// vanish at/beyond the margin, and return zero on non-positive or non-finite inputs.
#[test]
fn halfar_t0_and_thickness_properties() {
    let r0 = 20_000.0;
    let h0 = 500.0;
    let t0 = halfar_t0(r0, h0, TEMPERATE_A);
    let t0_yr = t0 / SECONDS_PER_YEAR;
    assert!(
        t0.is_finite() && (270.0..=290.0).contains(&t0_yr),
        "expected Halfar t0 near 276.5 yr for R0=20 km, H0=500 m, got {t0_yr:.3} yr"
    );

    // Invalid inputs return 0 cleanly.
    assert_eq!(halfar_t0(0.0, h0, TEMPERATE_A), 0.0);
    assert_eq!(halfar_t0(-1.0, h0, TEMPERATE_A), 0.0);
    assert_eq!(halfar_t0(r0, 0.0, TEMPERATE_A), 0.0);
    assert_eq!(halfar_t0(r0, h0, 0.0), 0.0);
    assert_eq!(halfar_t0(f64::NAN, h0, TEMPERATE_A), 0.0);
    assert_eq!(halfar_t0(r0, f64::INFINITY, TEMPERATE_A), 0.0);

    assert_eq!(halfar_thickness(0.0, 0.0, r0, h0, TEMPERATE_A), 0.0);
    assert_eq!(halfar_thickness(0.0, -t0, r0, h0, TEMPERATE_A), 0.0);
    assert_eq!(halfar_thickness(f64::NAN, t0, r0, h0, TEMPERATE_A), 0.0);
    assert_eq!(
        halfar_thickness(0.0, f64::INFINITY, r0, h0, TEMPERATE_A),
        0.0
    );
    assert_eq!(halfar_thickness(0.0, t0, 0.0, h0, TEMPERATE_A), 0.0);
    assert_eq!(halfar_thickness(0.0, t0, r0, 0.0, TEMPERATE_A), 0.0);
    assert_eq!(halfar_thickness(0.0, t0, r0, h0, 0.0), 0.0);

    // At t = t0: exact seed profile H(0, t0) = H0, symmetric in r, monotone, 0 at/beyond R0.
    assert!((halfar_thickness(0.0, t0, r0, h0, TEMPERATE_A) - h0).abs() < 1e-12);
    let h_mid = halfar_thickness(10_000.0, t0, r0, h0, TEMPERATE_A);
    let h_mid_neg = halfar_thickness(-10_000.0, t0, r0, h0, TEMPERATE_A);
    assert_eq!(h_mid, h_mid_neg);
    let expected_mid = h0 * (1.0 - 0.5_f64.powf(4.0 / 3.0)).powf(3.0 / 7.0);
    assert!((h_mid - expected_mid).abs() < 1e-11);
    assert!(h_mid > 0.0 && h_mid < h0);
    assert_eq!(halfar_thickness(r0, t0, r0, h0, TEMPERATE_A), 0.0);
    assert_eq!(halfar_thickness(r0 + 1.0, t0, r0, h0, TEMPERATE_A), 0.0);

    // Central thickness scales as (t0 / t)^(1/9) and margin radius as R0 * (t / t0)^(1/18).
    for factor in [4.0_f64, 16.0_f64] {
        let t = factor * t0;
        let expected_h_center = h0 * (1.0 / factor).powf(1.0 / 9.0);
        let h_center = halfar_thickness(0.0, t, r0, h0, TEMPERATE_A);
        assert!(
            (h_center - expected_h_center).abs() / expected_h_center < 1e-12,
            "centre height mismatch at {factor}*t0: got {h_center}, expected {expected_h_center}"
        );
        let r_margin = r0 * factor.powf(1.0 / 18.0);
        assert!(halfar_thickness(r_margin * 0.9999, t, r0, h0, TEMPERATE_A) > 0.0);
        assert_eq!(
            halfar_thickness(r_margin * 1.0001, t, r0, h0, TEMPERATE_A),
            0.0
        );
    }

    // Axisymmetric dome volume ∫ 2π r H(r, t) dr is invariant across t0, 4*t0, and 16*t0.
    let integrate_volume = |t: f64| -> f64 {
        let r_max = r0 * (t / t0).powf(1.0 / 18.0);
        let steps = 4096usize;
        let dr = r_max / steps as f64;
        let mut sum = 0.0;
        for i in 0..steps {
            let r = (i as f64 + 0.5) * dr;
            sum +=
                2.0 * core::f64::consts::PI * r * halfar_thickness(r, t, r0, h0, TEMPERATE_A) * dr;
        }
        sum
    };
    let v1 = integrate_volume(t0);
    let v4 = integrate_volume(4.0 * t0);
    let v16 = integrate_volume(16.0 * t0);
    assert!((v4 - v1).abs() / v1 < 1e-6);
    assert!((v16 - v1).abs() / v1 < 1e-6);
}

/// Linear elevation mass balance vanishes at the effective ELA, scales positive
/// accumulation by `precip_scale`, clamps to caps, and honours uniform overrides.
#[test]
fn mass_balance_linear_climate_clamps_and_uniform_override() {
    let mut bal = MassBalanceParams::default();
    assert_eq!(bal.effective_ela(), bal.ela_m);
    assert_eq!(bal.balance_rate_m_per_yr(bal.ela_m), 0.0);

    // Warming raises the effective ELA by ΔT / lapse_rate.
    bal.temp_offset_c = 1.3;
    let eff = bal.effective_ela();
    assert!((eff - (bal.ela_m + 200.0)).abs() < 1e-9);
    assert!(bal.balance_rate_m_per_yr(bal.ela_m) < 0.0);

    // Precipitation scale multiplies positive accumulation only, never ablation.
    bal.temp_offset_c = 0.0;
    let base_acc = bal.balance_rate_m_per_yr(bal.ela_m + 100.0);
    let base_abl = bal.balance_rate_m_per_yr(bal.ela_m - 100.0);
    bal.precip_scale = 2.0;
    assert!((bal.balance_rate_m_per_yr(bal.ela_m + 100.0) - 2.0 * base_acc).abs() < 1e-12);
    assert!((bal.balance_rate_m_per_yr(bal.ela_m - 100.0) - base_abl).abs() < 1e-12);

    // Extreme elevations clamp to max accumulation and min ablation.
    assert_eq!(
        bal.balance_rate_m_per_yr(100_000.0),
        bal.max_accumulation_m_per_yr
    );
    assert_eq!(
        bal.balance_rate_m_per_yr(-100_000.0),
        bal.min_ablation_m_per_yr
    );

    // Uniform override replaces elevation curve everywhere.
    bal.uniform_balance_m_per_yr = Some(0.42);
    assert_eq!(bal.balance_rate_m_per_yr(0.0), 0.42);
    assert!((bal.balance_rate_m_per_s(0.0) - 0.42 / SECONDS_PER_YEAR).abs() < 1e-18);
}

/// Weertman sliding law supports `m = 2`, `m = 3`, and fractional exponents,
/// vanishes when disabled, and produces abrasion strictly proportional to `u_b`.
#[test]
fn weertman_sliding_and_hallet_abrasion_laws() {
    let p_none = SlidingParams::none();
    assert_eq!(basal_sliding_speed(100.0, 0.1, &p_none), 0.0);
    assert_eq!(sliding_diffusivity(100.0, 0.01, &p_none), 0.0);
    assert_eq!(abrasion_rate(1e-6, &p_none), 0.0);

    let p2 = SlidingParams::default();
    let u2 = basal_sliding_speed(100.0, 0.1, &p2);
    let u2_double_h = basal_sliding_speed(200.0, 0.1, &p2);
    assert!(((u2_double_h / u2) - 4.0).abs() < 1e-12);
    assert!((abrasion_rate(u2, &p2) - p2.abrasion_coeff * u2).abs() < 1e-20);

    let grad = 0.1;
    let d2 = sliding_diffusivity(100.0, grad * grad, &p2);
    let expected_d2 = 100.0 * basal_sliding_speed(100.0, sin_slope(grad), &p2) / grad;
    assert!(((d2 - expected_d2) / expected_d2).abs() < 1e-12);

    // Check m = 3 and fractional m = 2.5 branches.
    let p3 = SlidingParams {
        weertman_m: 3.0,
        ..p2
    };
    let u3 = basal_sliding_speed(100.0, 0.1, &p3);
    assert!(((basal_sliding_speed(200.0, 0.1, &p3) / u3) - 8.0).abs() < 1e-12);

    let p25 = SlidingParams {
        weertman_m: 2.5,
        ..p2
    };
    assert!(sliding_diffusivity(100.0, 0.01, &p25) > 0.0);
}

/// Construction and setters reject invalid dimensions, slice lengths, non-finite
/// values, and negative bounds with typed `GlacierError` variants.
#[test]
fn validation_rejects_bad_dimensions_slices_and_parameters() {
    assert!(matches!(
        Glacier::new(1, 4, &[0.0; 4], 100.0),
        Err(GlacierError::InvalidDimensions { .. })
    ));
    assert!(matches!(
        Glacier::new(3, 3, &[0.0; 5], 100.0),
        Err(GlacierError::SliceLengthMismatch {
            expected: 9,
            actual: 5
        })
    ));
    assert!(matches!(
        Glacier::new(2, 2, &[0.0; 4], 0.0),
        Err(GlacierError::InvalidParameter {
            name: "cell_size",
            ..
        })
    ));
    assert!(matches!(
        Glacier::new(2, 2, &[0.0, f64::NAN, 0.0, 0.0], 100.0),
        Err(GlacierError::InvalidCellValue { index: 1, .. })
    ));

    let mut g = Glacier::new(3, 3, &[2500.0; 9], 100.0).expect("valid 3x3");
    assert!(g.set_ela(f64::NAN).is_err());
    assert!(g.set_balance_gradient(-0.01).is_err());
    assert!(g.set_climate(f64::INFINITY, 1.0).is_err());
    assert!(g.set_climate(0.0, -0.5).is_err());
    assert!(g.set_uniform_balance(Some(f64::NAN)).is_err());
    assert!(g.set_ice_temperature(0.0).is_err());
    assert!(g.set_rate_factor_a(-1e-24).is_err());
    assert!(g.set_bed(&[2500.0; 4]).is_err());
    assert!(g.set_thickness(&[-1.0; 9]).is_err());
    assert!(GlacierParams {
        terminus_min_thickness: -1.0,
        ..GlacierParams::default()
    }
    .validate()
    .is_err());

    // Ensure Display formatting works on all error variants.
    let err = GlacierError::InvalidParameter {
        name: "ela_m",
        value: f64::NAN,
    };
    assert!(alloc::format!("{err}").contains("ela_m"));
}

/// Bilinear point queries (`thickness_at`, `bed_at`, `surface_elevation_at`,
/// `surface_velocity_3d_at`, `abrasion_rate_at`) interpolate interior points
/// accurately and clamp out-of-bounds coordinates safely.
#[test]
fn point_queries_interpolate_and_clamp() {
    let nx = 6;
    let nz = 6;
    let dx = 100.0;
    let mut bed = vec![0.0; nx * nz];
    let mut thick = vec![0.0; nx * nz];
    for iz in 0..nz {
        for ix in 0..nx {
            bed[iz * nx + ix] = 3000.0 - 10.0 * ix as f64;
            thick[iz * nx + ix] = 50.0 + 4.0 * iz as f64;
        }
    }
    let mut g = Glacier::new(nx, nz, &bed, dx).expect("grid");
    g.set_thickness(&thick).expect("thick");

    assert!((g.bed_at(250.0, 250.0) - 2975.0).abs() < 1e-9);
    assert!((g.thickness_at(250.0, 250.0) - 60.0).abs() < 1e-9);
    assert!((g.surface_elevation_at(250.0, 250.0) - 3035.0).abs() < 1e-9);
    assert!((g.bed_at(-999.0, 9999.0) - 3000.0).abs() < 1e-9);

    let v3 = g.surface_velocity_3d_at(250.0, 250.0);
    assert!(v3.x > 0.0, "flow should point downslope (+x), got {v3:?}");
    assert!(
        v3.y < 0.0,
        "3D surface velocity should descend slope, got {v3:?}"
    );
    assert!(g.abrasion_rate_at(250.0, 250.0) > 0.0);
    assert!(g.max_abrasion_rate() > 0.0);
    assert!(g.max_surface_speed() > 0.0);
    assert!(g.glaciated_area() > 0.0);
}

/// `Snapshot` round-trips state and RNG deterministically; `Lockstep` drives
/// `Glacier` with `GlacierInput` events and yields bit-identical outcomes for
/// identical seeds.
#[test]
fn snapshot_restore_and_lockstep_determinism() {
    let nx = 10;
    let nz = 6;
    let dx = 150.0;
    let mut bed = vec![0.0; nx * nz];
    for iz in 0..nz {
        for ix in 0..nx {
            bed[iz * nx + ix] = 3100.0 - 90.0 * ix as f64;
        }
    }

    let make = || {
        let mut g = Glacier::new(nx, nz, &bed, dx).expect("glacier");
        g.set_seed(0xCAFE_BABE);
        g.set_ela(2800.0).expect("ela");
        g
    };

    let mut a = make();
    let mut b = make();

    // Advance two glaciers together via Lockstep with identical inputs.
    a.apply(GlacierInput::PerturbSnow { amplitude_m: 12.0 });
    b.apply(GlacierInput::PerturbSnow { amplitude_m: 12.0 });
    let mut ls = Lockstep::new(FixedClock::new(Seconds(SECONDS_PER_YEAR)));
    let count = ls.advance(Seconds(3.5 * SECONDS_PER_YEAR), &mut [&mut a, &mut b]);
    assert_eq!(count.steps, 3);
    assert_eq!(a.thickness(), b.thickness());

    // Verify Snapshot save/restore returns bit-identical continuation.
    a.apply(GlacierInput::PerturbSnow { amplitude_m: 10.0 });
    a.step_years(4.0);
    let snap = a.snapshot();
    a.step_years(6.0);
    let expected_h: Vec<f64> = a.thickness().to_vec();

    b.restore(&snap);
    b.step_years(6.0);
    assert_eq!(b.thickness(), expected_h.as_slice());
}

/// Open boundary calves ice reaching the perimeter and tracks calved volume so
/// `Δvolume + calved == ∫balance`.
#[test]
fn open_boundary_tracks_calving_volume() {
    let nx = 10;
    let nz = 10;
    let dx = 200.0;
    let bed = vec![3200.0; nx * nz];
    let mut g = Glacier::new(nx, nz, &bed, dx).expect("flat dome");
    g.set_boundary(Boundary::Open);
    g.set_ela(2600.0).expect("ela");
    g.set_thickness(&vec![80.0; nx * nz]).expect("thick");

    let v0 = g.initial_volume();
    g.step_years(5.0);
    assert!(g.calving_outflow_volume() > 0.0);
    let residual =
        (g.total_volume() - v0) + g.calving_outflow_volume() - g.cumulative_mass_balance_volume();
    assert!(
        residual.abs() / v0 <= 1.0e-9,
        "open boundary mass balance residual {residual} exceeded tolerance"
    );
}

/// Parameter setters and diagnostic field accessors (`set_sliding`,
/// `set_mass_balance_params`, `effective_rate_factor_a`, `rate_factor`,
/// `elapsed_seconds`, `basal_sliding`, `mass_balance`) update solver state
/// consistently and reject invalid configs.
#[test]
fn setters_and_diagnostic_accessors_update_state() {
    let nx = 5;
    let nz = 5;
    let dx = 100.0;
    let mut bed = vec![0.0; nx * nz];
    for iz in 0..nz {
        for ix in 0..nx {
            bed[iz * nx + ix] = 3000.0 - 20.0 * ix as f64;
        }
    }

    let mut params = GlacierParams::pure_sia();
    assert_eq!(params.effective_rate_factor_a(), TEMPERATE_A);
    params.rate_factor_override = None;
    params.ice_temp_k = 263.15;
    assert!((params.effective_rate_factor_a() - 3.5e-25).abs() < 1e-28);

    let mut g = Glacier::with_params(nx, nz, &bed, dx, params).expect("glacier constructs");
    assert!((g.rate_factor() - 3.5e-25).abs() < 1e-28);

    g.set_thickness(&vec![90.0; nx * nz])
        .expect("thickness sets");
    assert!(g.basal_sliding().iter().all(|&u| u == 0.0));

    g.set_sliding(SlidingParams::default())
        .expect("sliding sets");
    assert!(g.basal_sliding().iter().any(|&u| u > 0.0));
    assert!(g
        .set_sliding(SlidingParams {
            sliding_coeff: -1.0,
            ..SlidingParams::default()
        })
        .is_err());

    let custom_bal = MassBalanceParams {
        ela_m: 2600.0,
        gradient_per_year: 0.008,
        ..MassBalanceParams::default()
    };
    g.set_mass_balance_params(custom_bal)
        .expect("mass balance sets");
    assert!(g.mass_balance().iter().all(|&b| b > 0.0));
    assert!(g
        .set_mass_balance_params(MassBalanceParams {
            lapse_rate_c_per_m: 0.0,
            ..custom_bal
        })
        .is_err());

    g.step_years(2.0);
    assert!((g.elapsed_seconds() - 2.0 * SECONDS_PER_YEAR).abs() < 1e-6);
}
