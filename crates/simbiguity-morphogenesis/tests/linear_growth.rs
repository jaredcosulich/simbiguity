//! Single-mode linear growth-rate verification for `simbiguity-morphogenesis`.
//!
//! Pins the simulated PDE stepper (`Pattern::step_dt` / `step_adi`) directly to
//! Turing linear stability theory (`growth_rate_at`) on doubly periodic planes:
//!
//! - Exact agreement (`<= 1e-9` relative error) with the closed-form discrete
//!   amplification factor `ρ(G)` across Schnakenberg, Gray–Scott, and
//!   Gierer–Meinhardt kinetics for both growing and decaying modes.
//! - Agreement within `1%` against the continuous dispersion relation `Re λ(k)`
//!   and oscillatory frequency `Im λ(k)` once `dx` and `dt` are refined.
//! - Observed convergence order `2 ± 0.15` in `dx` (5-point Laplacian) and
//!   `1 ± 0.1` in `dt` (delta-form ADI with explicit reaction).

mod linear_growth_support;

use core::f64::consts::TAU;

use linear_growth_support::spectral::amplification_delta;
use linear_growth_support::{
    discrete_amplification, find_zero_crossings, half_cycle_peak_envelope, measure_mode_growth,
    observed_orders, ols_slope, record_x_mode_u_trace, rel_err, seed_x_mode, ModeProbe,
};
use simbiguity_morphogenesis::{
    fastest_wavenumber, growth_rate_at, presets, unstable_band, Domain, Pattern,
};

/// Verifies that the discrete amplification helper's `ln ρ(G) / dt` and
/// `arg(μ) / dt` converge to `growth_rate_at(k)` within `1e-6` as `dx, dt -> 0`,
/// establishing the helper as a trustworthy discrete reference.
#[test]
fn discrete_amplification_converges_to_dispersion_relation() {
    let models = [
        presets::leopard_model(),
        presets::zebra_model(),
        presets::gierer_meinhardt_spots_model(),
    ];
    let (dx, dt) = (1e-4, 1e-7);
    for model in models {
        for k in [0.1, 0.5, 1.2] {
            let pt = growth_rate_at(&model, k);
            let disc = discrete_amplification(&model, k, 0.0, dx, dx, dt);
            let rate = disc.log_radius / dt;
            let err_re = (rate - pt.growth_rate).abs() / pt.growth_rate.abs().max(1.0);
            assert!(
                err_re < 1e-6,
                "discrete Re λ limit mismatch at k={k}: got {rate:.9}, want {:.9} (err={err_re:.3e})",
                pt.growth_rate
            );
            let freq = disc.angle / dt;
            let err_im = (freq - pt.frequency).abs() / pt.frequency.abs().max(1.0);
            assert!(
                err_im < 1e-6,
                "discrete Im λ limit mismatch at k={k}: got {freq:.9}, want {:.9} (err={err_im:.3e})",
                pt.frequency
            );
        }
    }
}

/// Single-mode leopard growth on the demo grid (`64 × 64`, `dx = 1`, `dt = 0.05`,
/// `m = 5`, 40 steps) matches the exact discrete amplification factor `ρ(G)` to
/// `<= 1e-9` relative error.
#[test]
fn single_mode_growth_matches_discrete_amplification() {
    let m = measure_mode_growth(presets::leopard_model(), ModeProbe::demo(5, 0.05));
    assert!(m.discrete.radius > 1.0, "m=5 must be unstable");
    let err = rel_err(m.measured_rho, m.discrete.radius);
    assert!(
        err <= 1e-9,
        "leopard m=5 discrete relative error {err:.3e} > 1e-9 (measured={:.12}, rho={:.12})",
        m.measured_rho,
        m.discrete.radius
    );
}

/// Same physical domain refined to `256 × 256` (`dx = 0.25`, `dt = 0.005`): the
/// measured continuous growth rate `Re λ` matches `growth_rate_at(k)` within `1%`.
#[test]
fn single_mode_growth_matches_dispersion_relation() {
    let model = presets::leopard_model();
    let probe = ModeProbe {
        width: 256,
        height: 256,
        dx: 0.25,
        dt: 0.005,
        ..ModeProbe::demo(5, 0.005)
    };
    let m = measure_mode_growth(model, probe);
    let pt = growth_rate_at(&model, m.wavenumber);
    assert!(pt.growth_rate > 0.0);
    let err = rel_err(m.measured_rate, pt.growth_rate);
    assert!(
        err <= 0.01,
        "leopard m=5 continuous Re λ relative error {err:.4} > 0.01 (measured={:.6}, theory={:.6})",
        m.measured_rate,
        pt.growth_rate
    );
}

/// Out-of-band modes (`m = 1` below `k_min`, `m = 16` above `k_max`) decay at
/// `Re λ < 0`: exact to `<= 1e-9` vs `ρ(G)` on the `64 × 64` demo grid and
/// within `1%` vs `growth_rate_at(k)` on a refined grid.
#[test]
fn out_of_band_modes_decay_at_dispersion_rate() {
    let model = presets::leopard_model();
    let (k_min, k_max) = unstable_band(&model).expect("leopard has unstable band");

    for mode_m in [1usize, 16usize] {
        let demo = measure_mode_growth(model, ModeProbe::demo(mode_m, 0.05));
        assert!(demo.wavenumber < k_min || demo.wavenumber > k_max);
        assert!(demo.discrete.radius < 1.0, "m={mode_m} must decay");
        let disc_err = rel_err(demo.measured_rho, demo.discrete.radius);
        assert!(
            disc_err <= 1e-9,
            "out-of-band m={mode_m} discrete relative error {disc_err:.3e} > 1e-9"
        );

        let refined = measure_mode_growth(
            model,
            ModeProbe {
                width: 512,
                height: 8,
                dx: 0.125,
                dt: 0.002,
                mode_m,
                steps: 60,
                eps: 1e-7,
            },
        );
        let pt = growth_rate_at(&model, refined.wavenumber);
        assert!(pt.growth_rate < 0.0 && refined.measured_rate < 0.0);
        let cont_err = rel_err(refined.measured_rate, pt.growth_rate);
        assert!(
            cont_err <= 0.01,
            "out-of-band m={mode_m} continuous decay relative error {cont_err:.4} > 0.01"
        );
    }
}

/// Halving `dx` at fixed tiny `dt` yields second-order convergence (`2 ± 0.15`)
/// from the 5-point Laplacian; halving `dt` at fine `dx` yields first-order
/// convergence (`1 ± 0.1`) from delta-form ADI with explicit reaction.
#[test]
fn linear_growth_converges_second_order_in_dx_first_in_dt() {
    let model = presets::leopard_model();

    let ref_dx = growth_rate_at(&model, TAU * 7.0 / 64.0).growth_rate;
    let dx_errs: Vec<f64> = [(64usize, 1.0_f64), (128, 0.5), (256, 0.25)]
        .iter()
        .map(|&(width, dx)| {
            let probe = ModeProbe {
                width,
                height: 4,
                dx,
                dt: 2e-5,
                mode_m: 7,
                steps: 50,
                eps: 1e-6,
            };
            (measure_mode_growth(model, probe).measured_rate - ref_dx).abs()
        })
        .collect();
    let p_orders = observed_orders(&dx_errs);
    assert!(
        p_orders.iter().all(|&p| (p - 2.0).abs() <= 0.15),
        "expected spatial order 2.0 ± 0.15, got {p_orders:?} (errs={dx_errs:?})"
    );

    let ref_dt = growth_rate_at(&model, TAU * 5.0 / 64.0).growth_rate;
    let dt_errs: Vec<f64> = [(0.04_f64, 20usize), (0.02, 40), (0.01, 80)]
        .iter()
        .map(|&(dt, steps)| {
            let probe = ModeProbe {
                width: 256,
                height: 4,
                dx: 0.25,
                dt,
                mode_m: 5,
                steps,
                eps: 1e-7,
            };
            (measure_mode_growth(model, probe).measured_rate - ref_dt).abs()
        })
        .collect();
    let q_orders = observed_orders(&dt_errs);
    assert!(
        q_orders.iter().all(|&q| (q - 1.0).abs() <= 0.10),
        "expected temporal order 1.0 ± 0.10, got {q_orders:?} (errs={dt_errs:?})"
    );
}

/// For a wavenumber in the oscillatory band (`disc < 0`, `frequency > 0`), the
/// damped-cosine envelope rate matches `tr/2` (`growth_rate`) and the
/// zero-crossing period matches `2π / frequency`, both within `1%`.
#[test]
fn oscillatory_mode_period_matches_imaginary_part() {
    let model = presets::leopard_model();
    let (width, height, dx, mode_m, dt, steps) =
        (128usize, 4usize, 0.5, 1usize, 0.002, 11_000usize);
    let k = TAU * (mode_m as f64) / ((width as f64) * dx);
    let pt = growth_rate_at(&model, k);
    assert!(pt.frequency > 0.0 && pt.growth_rate < 0.0);

    let domain = Domain::plane(width, height, dx).expect("valid plane");
    let mut pat = Pattern::new(model, domain, 42).expect("valid pattern");
    let disc = discrete_amplification(&model, k, 0.0, dx, dx, dt);
    assert!(disc.oscillatory);
    seed_x_mode(&mut pat, mode_m, 1e-7, disc.eig_re);

    let trace = record_x_mode_u_trace(&mut pat, mode_m, dt, steps);
    let crossings = find_zero_crossings(&trace, dt);
    assert!(crossings.len() >= 5, "expected >= 5 zero crossings");
    let half_periods: Vec<f64> = crossings.windows(2).map(|w| w[1] - w[0]).collect();
    let measured_period = 2.0 * half_periods.iter().sum::<f64>() / (half_periods.len() as f64);
    let period_err = rel_err(measured_period, TAU / pt.frequency);
    assert!(
        period_err <= 0.01,
        "oscillatory period relative error {period_err:.4} > 0.01"
    );

    let (peak_ts, peak_log_amps) = half_cycle_peak_envelope(&trace, &crossings, dt);
    assert!(peak_ts.len() >= 4, "expected >= 4 half-cycle peaks");
    let env_err = rel_err(ols_slope(&peak_ts, &peak_log_amps), pt.growth_rate);
    assert!(
        env_err <= 0.01,
        "oscillatory envelope rate relative error {env_err:.4} > 0.01"
    );
}

/// Gray–Scott (`zebra_model`) and Gierer–Meinhardt (`gierer_meinhardt_spots_model`)
/// both reproduce their closed-form discrete amplification factor `ρ(G)` to
/// `<= 1e-9` relative error at one unstable (`ρ > 1`) and one stable (`ρ < 1`)
/// wavenumber each.
#[test]
fn all_models_match_discrete_amplification() {
    let gs = presets::zebra_model();
    let gm = presets::gierer_meinhardt_spots_model();
    let gm_k_peak = fastest_wavenumber(&gm).expect("Gierer-Meinhardt has fastest wavenumber");
    let (_, gm_k_max) = unstable_band(&gm).expect("Gierer-Meinhardt has unstable band");
    let gm_unstable_m = (gm_k_peak * 64.0 / TAU).round().max(1.0) as usize;
    let gm_stable_m = ((gm_k_max * 64.0 / TAU).ceil() as usize + 4).min(24);

    let cases = [
        ("Gray-Scott (zebra)", gs, 0.5_f64, 6usize, 16usize),
        (
            "Gierer-Meinhardt (spots)",
            gm,
            0.05_f64,
            gm_unstable_m,
            gm_stable_m,
        ),
    ];

    for (name, model, dt, m_unstable, m_stable) in cases {
        let growing = measure_mode_growth(model, ModeProbe::demo(m_unstable, dt));
        assert!(
            growing.discrete.radius > 1.0,
            "{name} m={m_unstable} should grow"
        );
        let err_grow = rel_err(growing.measured_rho, growing.discrete.radius);
        assert!(
            err_grow <= 1e-9,
            "{name} unstable m={m_unstable} relative error {err_grow:.3e} > 1e-9"
        );

        let decaying = measure_mode_growth(model, ModeProbe::demo(m_stable, dt));
        assert!(
            decaying.discrete.radius < 1.0,
            "{name} m={m_stable} should decay"
        );
        let err_decay = rel_err(decaying.measured_rho, decaying.discrete.radius);
        assert!(
            err_decay <= 1e-9,
            "{name} stable m={m_stable} relative error {err_decay:.3e} > 1e-9"
        );
    }
}

/// Advisory benchmark recording the continuous dispersion error on the `64 × 64`
/// demo grid (`dx = 1`, `dt = 0.05`, leopard `m = 5`), expected around 2–3%
/// from the 5-point modified wavenumber and ADI time-splitting.
#[test]
fn demo_grid_growth_rate_error() {
    let model = presets::leopard_model();
    let m = measure_mode_growth(model, ModeProbe::demo(5, 0.05));
    let pt = growth_rate_at(&model, m.wavenumber);
    let err = rel_err(m.measured_rate, pt.growth_rate);
    assert!(
        err <= 0.03,
        "demo-grid (dx=1, dt=0.05) continuous growth-rate error {err:.4} > 0.03 (measured={:.6}, theory={:.6})",
        m.measured_rate,
        pt.growth_rate
    );
}

/// Verifies `DiscreteMode::modal_norm` scales by exactly `radius` under one
/// application of `G = I + ΔG` for both oscillatory (`m = 1`) and real
/// (`m = 5`) eigenmodes, and that `log_radius` agrees with `radius.ln()`.
#[test]
fn modal_norm_is_g_invariant_for_real_and_complex_modes() {
    let model = presets::leopard_model();
    for mode_m in [1usize, 5usize] {
        let k = TAU * (mode_m as f64) / 64.0;
        let dg = amplification_delta(&model, k, 0.0, 1.0, 1.0, 0.05);
        let g = [[1.0 + dg[0][0], dg[0][1]], [dg[1][0], 1.0 + dg[1][1]]];
        let mode = discrete_amplification(&model, k, 0.0, 1.0, 1.0, 0.05);
        let (u0, v0) = mode.eig_re;
        let u1 = g[0][0] * u0 + g[0][1] * v0;
        let v1 = g[1][0] * u0 + g[1][1] * v0;
        let ratio = mode.modal_norm(u1, v1) / mode.modal_norm(u0, v0);
        assert!(
            rel_err(ratio, mode.radius) < 1e-13,
            "mode m={mode_m} G-invariance error: ratio={ratio:.15}, radius={:.15}",
            mode.radius
        );
        assert!((mode.log_radius - mode.radius.ln()).abs() < 1e-14);
    }
}

/// Verifies `ols_slope`, `rel_err`, and `observed_orders` on exact linear and
/// halving-error ladders plus the single-point edge case.
#[test]
fn regression_and_order_helpers_match_exact_values() {
    assert!((ols_slope(&[0.0, 1.0, 2.0, 3.0], &[5.0, 7.5, 10.0, 12.5]) - 2.5).abs() < 1e-14);
    assert!((rel_err(1.01, 1.0) - 0.01).abs() < 1e-15);
    assert_eq!(observed_orders(&[4.0, 1.0, 0.25]), vec![2.0, 2.0]);
    assert_eq!(observed_orders(&[2.0, 1.0, 0.5]), vec![1.0, 1.0]);
    assert!(observed_orders(&[1.0]).is_empty());
}

/// Synthetic damped cosine recovers its exact oscillation period and decay
/// envelope from zero crossings and half-cycle peaks, and rejects trivial
/// constant-sign or short traces cleanly.
#[test]
fn zero_crossings_and_peak_envelope_recover_damped_cosine() {
    assert!(find_zero_crossings(&[], 0.1).is_empty());
    assert!(find_zero_crossings(&[1.0, 2.0, 3.0], 0.1).is_empty());
    let (empty_ts, empty_amps) = half_cycle_peak_envelope(&[1.0, -1.0], &[0.05], 0.1);
    assert!(empty_ts.is_empty() && empty_amps.is_empty());

    let (gamma, omega, dt, steps) = (-0.25_f64, 1.2_f64, 0.002, 10_000usize);
    let trace: Vec<f64> = (0..=steps)
        .map(|i| {
            let t = (i as f64) * dt;
            (gamma * t).exp() * (omega * t).cos()
        })
        .collect();
    let crossings = find_zero_crossings(&trace, dt);
    assert!(crossings.len() >= 6);
    let half_periods: Vec<f64> = crossings.windows(2).map(|w| w[1] - w[0]).collect();
    let measured_period = 2.0 * half_periods.iter().sum::<f64>() / (half_periods.len() as f64);
    assert!(rel_err(measured_period, TAU / omega) < 1e-4);

    let (peak_ts, peak_log_amps) = half_cycle_peak_envelope(&trace, &crossings, dt);
    assert!(peak_ts.len() >= 5);
    assert!(rel_err(ols_slope(&peak_ts, &peak_log_amps), gamma) < 1e-3);
}
