//! Transient Theis (1935) and Cooper–Jacob (1946) well drawdown benchmarks
//! for `simbiguity-groundwater`, validating `exponential_integral_e1`,
//! `theis_drawdown`, and `Aquifer::step_transient` against analytical laws.

use std::f64::consts::PI;

use simbiguity_groundwater::{
    exponential_integral_e1, theis_drawdown, Aquifer, AquiferConfig, AquiferMode, GroundwaterError,
    Well,
};

const GRID_N: usize = 251;
const GRID_MID: usize = GRID_N / 2;
const DX_M: f64 = 2.0;
const CONDUCTIVITY_M_S: f64 = 1.0e-4;
const THICKNESS_M: f64 = 20.0;
const TRANSMISSIVITY_M2_S: f64 = CONDUCTIVITY_M_S * THICKNESS_M; // 2e-3 m^2/s
const STORATIVITY: f64 = 1.0e-2;
const PUMPING_Q_M3_S: f64 = 0.01;
const INITIAL_HEAD_M: f64 = 50.0;

/// Constructs a homogeneous confined `n × n` aquifer at uniform `initial_head_m`
/// with fixed perimeter heads and a single central pumping well of rate `q_m3_s`.
fn confined_theis_aquifer(
    n: usize,
    dx: f64,
    storativity: f64,
    initial_head_m: f64,
    q_m3_s: f64,
) -> Aquifer {
    let mut cfg = AquiferConfig::new(
        n,
        n,
        dx,
        AquiferMode::Confined {
            thickness_m: THICKNESS_M,
        },
        CONDUCTIVITY_M_S,
    );
    cfg.initial_head_m = initial_head_m;
    cfg.storativity = storativity;
    let mut aq = Aquifer::new(cfg).expect("confined Theis aquifer constructs");
    for r in 0..n {
        for c in 0..n {
            if r == 0 || r == n - 1 || c == 0 || c == n - 1 {
                aq.set_fixed_head(c, r, Some(initial_head_m))
                    .expect("perimeter fixed head");
            }
        }
    }
    let mid = n / 2;
    aq.add_well(Well::new(mid, mid, q_m3_s, 0.15).expect("central well"))
        .expect("add central well");
    aq
}

/// Computes the 4-point cardinal ring-averaged drawdown `initial_head_m - h(r)`
/// at cell offset `d` (`r = d * dx`) from `(center, center)`.
fn cardinal_ring_drawdown(aq: &Aquifer, center: usize, d: usize, initial_head_m: f64) -> f64 {
    let avg_head = 0.25
        * (aq.head_at(center + d, center).unwrap()
            + aq.head_at(center - d, center).unwrap()
            + aq.head_at(center, center + d).unwrap()
            + aq.head_at(center, center - d).unwrap());
    initial_head_m - avg_head
}

/// Builds a geometrically growing backward-Euler step schedule starting at
/// `dt0_s` with per-step factor `growth` that lands exactly on every ascending
/// checkpoint in `targets_s`.
fn geometric_schedule(dt0_s: f64, growth: f64, targets_s: &[f64]) -> Vec<f64> {
    let mut steps = Vec::new();
    let mut t = 0.0;
    let mut dt = dt0_s;
    for &target in targets_s {
        while t + 1.0e-9 < target {
            let rem = target - t;
            let step = if rem <= dt * (1.0 + 1.0e-9) { rem } else { dt };
            steps.push(step);
            t += step;
            dt *= growth;
        }
    }
    steps
}

/// Advances `aq` through `steps`, recording the cumulative elapsed time and
/// calling `on_checkpoint` whenever a step lands on a time in `targets_s`.
fn run_schedule_to_targets<F>(aq: &mut Aquifer, steps: &[f64], targets_s: &[f64], mut on_hit: F)
where
    F: FnMut(usize, f64, &Aquifer),
{
    let mut t = 0.0;
    let mut next_target = 0;
    for &dt in steps {
        aq.step_transient(dt).expect("transient step succeeds");
        t += dt;
        if next_target < targets_s.len() && (t - targets_s[next_target]).abs() <= 1.0e-6 {
            on_hit(next_target, t, aq);
            next_target += 1;
        }
    }
    assert_eq!(
        next_target,
        targets_s.len(),
        "schedule must hit every target time"
    );
}

/// Verifies `exponential_integral_e1` against Abramowitz & Stegun / Theis
/// tabulated values (including `W(0.01) = 4.0379` within 1e-5 relative error
/// and `W(1) = 0.21938`), checks continuity across the `u = 1` power-series /
/// continued-fraction switch, confirms `theis_drawdown` matches the large-time
/// Cooper–Jacob asymptote, and validates error rejection on non-positive inputs.
#[test]
fn exponential_integral_e1_matches_tables() {
    // Required benchmark: W(0.01) = 4.0379 within 1e-5 relative error.
    let w_001 = exponential_integral_e1(0.01).expect("W(0.01)");
    let expected_001 = 4.037_929_576_538_113;
    let rel_001 = (w_001 - expected_001).abs() / expected_001;
    assert!(
        rel_001 <= 1.0e-12,
        "W(0.01) = {w_001:.15} vs {expected_001:.15} (rel {rel_001:.3e})"
    );
    assert!(
        (w_001 - 4.0379).abs() / 4.0379 <= 1.0e-5,
        "W(0.01) = {w_001:.6} must match 4.0379 within 1e-5 rel"
    );

    // Tabulated Abramowitz & Stegun 5.1 values across both numerical branches.
    let table = [
        (1.0e-4, 8.633_224_704_574_703),
        (0.1, 1.822_923_958_419_390_6),
        (0.5, 0.559_773_594_776_160_8),
        (1.0, 0.219_383_934_395_520_3),
        (2.0, 0.048_900_510_708_061_12),
        (5.0, 0.001_148_295_591_275_325_7),
        (10.0, 4.156_968_929_685_324e-6),
    ];
    for (u, expected) in table {
        let got = exponential_integral_e1(u).expect("valid u");
        let rel = (got - expected).abs() / expected;
        assert!(
            rel <= 1.0e-12,
            "W({u}) = {got:.15e} vs {expected:.15e} (rel {rel:.3e})"
        );
    }
    let w_1 = exponential_integral_e1(1.0).expect("W(1)");
    assert!((w_1 - 0.21938).abs() / 0.21938 <= 2.0e-5);

    // Continuity across the u = 1 power-series / continued-fraction seam.
    let w_below = exponential_integral_e1(1.0 - 1.0e-9).expect("u < 1");
    let w_above = exponential_integral_e1(1.0 + 1.0e-9).expect("u > 1");
    assert!(
        (w_below - w_above).abs() <= 1.0e-8,
        "seam jump across u = 1: {w_below:.15} vs {w_above:.15}"
    );

    // Very large u underflows cleanly to 0.0 without NaN or panic.
    assert_eq!(exponential_integral_e1(800.0).expect("u = 800"), 0.0);

    // Large-time Cooper–Jacob limit: s(r, 10t) - s(r, t) -> ln(10) * Q / (4*pi*T).
    let s1 = theis_drawdown(
        PUMPING_Q_M3_S,
        TRANSMISSIVITY_M2_S,
        STORATIVITY,
        10.0,
        1.0e6,
    )
    .expect("late t1");
    let s2 = theis_drawdown(
        PUMPING_Q_M3_S,
        TRANSMISSIVITY_M2_S,
        STORATIVITY,
        10.0,
        1.0e7,
    )
    .expect("late t2");
    let cj_slope = 10.0_f64.ln() * PUMPING_Q_M3_S / (4.0 * PI * TRANSMISSIVITY_M2_S);
    assert!(
        ((s2 - s1) - cj_slope).abs() / cj_slope <= 1.0e-4,
        "large-t decade slope {:.6} vs Cooper-Jacob {cj_slope:.6}",
        s2 - s1
    );

    // Zero pumping gives zero drawdown; injection gives negative drawdown.
    assert_eq!(
        theis_drawdown(0.0, TRANSMISSIVITY_M2_S, STORATIVITY, 10.0, 1000.0).unwrap(),
        0.0
    );
    assert!(
        theis_drawdown(
            -PUMPING_Q_M3_S,
            TRANSMISSIVITY_M2_S,
            STORATIVITY,
            10.0,
            1000.0
        )
        .unwrap()
            < 0.0
    );

    // Invalid parameters are rejected with GroundwaterError::InvalidParameter.
    for bad in [0.0, -1.0, f64::NAN, f64::INFINITY] {
        assert!(matches!(
            exponential_integral_e1(bad),
            Err(GroundwaterError::InvalidParameter { .. })
        ));
    }
    assert!(matches!(
        theis_drawdown(f64::NAN, TRANSMISSIVITY_M2_S, STORATIVITY, 10.0, 1000.0),
        Err(GroundwaterError::InvalidParameter { .. })
    ));
    assert!(matches!(
        theis_drawdown(PUMPING_Q_M3_S, 0.0, STORATIVITY, 10.0, 1000.0),
        Err(GroundwaterError::InvalidParameter { .. })
    ));
    assert!(matches!(
        theis_drawdown(PUMPING_Q_M3_S, TRANSMISSIVITY_M2_S, -1.0, 10.0, 1000.0),
        Err(GroundwaterError::InvalidParameter { .. })
    ));
    assert!(matches!(
        theis_drawdown(
            PUMPING_Q_M3_S,
            TRANSMISSIVITY_M2_S,
            STORATIVITY,
            0.0,
            1000.0
        ),
        Err(GroundwaterError::InvalidParameter { .. })
    ));
    assert!(matches!(
        theis_drawdown(PUMPING_Q_M3_S, TRANSMISSIVITY_M2_S, STORATIVITY, 10.0, 0.0),
        Err(GroundwaterError::InvalidParameter { .. })
    ));
}

/// 2D confined finite-volume aquifer (251×251, 2 m cells, `T = 2e-3 m²/s`,
/// `S = 1e-2`, `Q = 0.01 m³/s`) stepped transiently from rest with geometrically
/// growing backward-Euler steps up to 6 hours (boundary `u ≈ 3.6 >= 3`):
/// ring-averaged drawdown at `r = 10, 50, 100 m` across three observation times
/// matches `theis_drawdown` within `±3%` relative error.
#[test]
fn grid_well_matches_theis() {
    let mut aq = confined_theis_aquifer(GRID_N, DX_M, STORATIVITY, INITIAL_HEAD_M, PUMPING_Q_M3_S);
    let targets = [7_200.0, 14_400.0, 21_600.0]; // 2 h, 4 h, 6 h
    let radii_cells: [(usize, f64); 3] = [(5, 10.0), (25, 50.0), (50, 100.0)];

    // At t = 21,600 s (6 h), u_boundary = 250^2 * 1e-2 / (4 * 2e-3 * 21600) = 3.62 >= 3,
    // so the cone of depression must not have reached the outer boundary.
    let steps = geometric_schedule(5.0, 1.04, &targets);
    let mut max_rel_err = 0.0_f64;
    let mut final_near_boundary_drawdown = 0.0_f64;
    run_schedule_to_targets(&mut aq, &steps, &targets, |idx, t, aquifer| {
        for &(d_cells, r_m) in &radii_cells {
            let sim_s = cardinal_ring_drawdown(aquifer, GRID_MID, d_cells, INITIAL_HEAD_M);
            let exact_s = theis_drawdown(PUMPING_Q_M3_S, TRANSMISSIVITY_M2_S, STORATIVITY, r_m, t)
                .expect("Theis drawdown");
            let rel = (sim_s - exact_s).abs() / exact_s;
            max_rel_err = max_rel_err.max(rel);
            assert!(
                rel <= 0.03,
                "t={t:.0}s r={r_m:.0}m: sim drawdown {sim_s:.5} m vs Theis {exact_s:.5} m (rel {:.2}% > 3%)",
                rel * 100.0
            );
        }
        if idx == targets.len() - 1 {
            final_near_boundary_drawdown =
                cardinal_ring_drawdown(aquifer, GRID_MID, GRID_MID - 1, INITIAL_HEAD_M);
        }
    });
    assert!(
        final_near_boundary_drawdown < 1.0e-2,
        "near-boundary drawdown {final_near_boundary_drawdown:.5} m should remain negligible (< 0.01 m) at 6 h"
    );
    assert!(max_rel_err <= 0.03);
}

/// Late-time drawdown at `r = 10 m` (where `u < 0.025`, well inside the
/// Cooper–Jacob straight-line regime while the outer boundary remains
/// undisturbed at `u_boundary >= 3.1`): drawdown gained per tenfold increase in
/// time matches `ln(10) · Q / (4πT) ≈ 0.9163 m/decade` within `±2%`.
#[test]
fn late_drawdown_follows_cooper_jacob_slope() {
    let mut aq = confined_theis_aquifer(GRID_N, DX_M, STORATIVITY, INITIAL_HEAD_M, PUMPING_Q_M3_S);
    let t1 = 6_000.0; // u(10 m) = 0.0208
    let t2 = 24_000.0; // u(10 m) = 0.0052, u(250 m) = 3.255 >= 3.0
    let targets = [t1, t2];
    let steps = geometric_schedule(5.0, 1.04, &targets);

    let mut drawdowns = [0.0; 2];
    run_schedule_to_targets(&mut aq, &steps, &targets, |idx, _t, aquifer| {
        drawdowns[idx] = cardinal_ring_drawdown(aquifer, GRID_MID, 5, INITIAL_HEAD_M);
    });

    let decades = (t2 / t1).log10();
    let slope_per_decade = (drawdowns[1] - drawdowns[0]) / decades;
    let expected = 0.9163;
    let exact_cj = 10.0_f64.ln() * PUMPING_Q_M3_S / (4.0 * PI * TRANSMISSIVITY_M2_S);
    let rel = (slope_per_decade - expected).abs() / expected;
    let rel_exact = (slope_per_decade - exact_cj).abs() / exact_cj;
    assert!(
        rel <= 0.02 && rel_exact <= 0.02,
        "Cooper-Jacob slope {slope_per_decade:.5} m/decade vs expected {expected:.4} / exact {exact_cj:.5} (rel {:.2}% > 2%)",
        rel * 100.0
    );
}

/// Backward-Euler temporal convergence: halving every time step in the
/// transient Theis run reduces the drawdown error against the analytical Theis
/// curve by at least `1.5×` (first-order convergence approaching `2×`), cleanly
/// separating temporal discretization error from spatial grid error.
#[test]
fn theis_error_shrinks_when_steps_halve() {
    let target_t = 14_400.0; // 4 h
    let coarse_steps = geometric_schedule(60.0, 1.25, &[target_t]);
    let fine_steps: Vec<f64> = coarse_steps
        .iter()
        .flat_map(|&dt| [0.5 * dt, 0.5 * dt])
        .collect();

    let run_err = |steps: &[f64]| -> f64 {
        let mut aq =
            confined_theis_aquifer(GRID_N, DX_M, STORATIVITY, INITIAL_HEAD_M, PUMPING_Q_M3_S);
        let mut sim_s = 0.0;
        run_schedule_to_targets(&mut aq, steps, &[target_t], |_idx, _t, aquifer| {
            // Measure at r = 100 m (50 cells) where spatial error is negligible
            // and temporal truncation error dominates.
            sim_s = cardinal_ring_drawdown(aquifer, GRID_MID, 50, INITIAL_HEAD_M);
        });
        let exact_s = theis_drawdown(
            PUMPING_Q_M3_S,
            TRANSMISSIVITY_M2_S,
            STORATIVITY,
            100.0,
            target_t,
        )
        .expect("Theis drawdown");
        (sim_s - exact_s).abs()
    };

    let err_coarse = run_err(&coarse_steps);
    let err_fine = run_err(&fine_steps);
    let ratio = err_coarse / err_fine;
    assert!(
        ratio >= 1.5,
        "halving time steps must cut error by >= 1.5x: coarse={err_coarse:.6e}, fine={err_fine:.6e}, ratio={ratio:.3}"
    );
}
