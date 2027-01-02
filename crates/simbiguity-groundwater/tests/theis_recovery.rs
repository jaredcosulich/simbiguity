//! Theis (1935) superposition recovery benchmarks for `simbiguity-groundwater`,
//! validating mid-run well shut-off (`Aquifer::set_well_rate`) and transient
//! residual drawdown `s'(r, t) = (Q / 4πT) * [W(u) - W(u')]` against exact
//! analytical superposition, the far-field post-shut-off deepening ratio, and
//! the late-time Theis recovery line.

mod support;

use std::f64::consts::PI;
use std::sync::OnceLock;

use simbiguity_groundwater::{theis_drawdown, Aquifer};
use support::{
    cardinal_ring_drawdown, confined_theis_aquifer, geometric_schedule, run_schedule_to_targets,
    DX_M, GRID_MID, GRID_N, INITIAL_HEAD_M, PUMPING_Q_M3_S, STORATIVITY, TRANSMISSIVITY_M2_S,
};

const PUMP_DURATION_S: f64 = 4.0 * 3600.0; // 14,400 s (4 h)
const RECOVERY_1H_S: f64 = 3600.0; // t = 5 h, t' = 1 h
const RECOVERY_2H_S: f64 = 2.0 * 3600.0; // t = 6 h, t' = 2 h
const T_5H_S: f64 = PUMP_DURATION_S + RECOVERY_1H_S; // 18,000 s
const T_6H_S: f64 = PUMP_DURATION_S + RECOVERY_2H_S; // 21,600 s

const CELL_OFFSET_10M: usize = 5;
const CELL_OFFSET_50M: usize = 25;
const CELL_OFFSET_100M: usize = 50;

/// Recorded ring-averaged drawdowns (m) from a single 4 h pumping + 2 h
/// shut-off recovery run on the 251×251 confined Theis aquifer.
#[derive(Debug, Clone, Copy)]
struct RecoveryRecord {
    s_100m_at_4h: f64,
    s_10m_at_5h: f64,
    s_100m_at_5h: f64,
    s_10m_at_6h: f64,
    s_50m_at_6h: f64,
    s_100m_at_6h: f64,
    boundary_drawdown_at_6h: f64,
}

/// Samples the cardinal ring-averaged drawdown at cell `offset` from the
/// central well on the standard 251×251 Theis recovery grid.
fn sample_ring_drawdown(aq: &Aquifer, offset: usize) -> f64 {
    cardinal_ring_drawdown(aq, GRID_MID, offset, INITIAL_HEAD_M)
}

/// Exact Theis (1935) superposition residual drawdown after pumping at rate
/// `q_m3_s` for duration `t_p_s` and shutting off:
/// `s'(r, t) = s(r, t) - s(r, t - t_p)`.
fn theis_residual_drawdown(r_m: f64, t_s: f64, t_p_s: f64) -> f64 {
    let s_total = theis_drawdown(PUMPING_Q_M3_S, TRANSMISSIVITY_M2_S, STORATIVITY, r_m, t_s)
        .expect("Theis drawdown at t");
    let s_recovery = theis_drawdown(
        PUMPING_Q_M3_S,
        TRANSMISSIVITY_M2_S,
        STORATIVITY,
        r_m,
        t_s - t_p_s,
    )
    .expect("Theis drawdown at t - t_p");
    s_total - s_recovery
}

/// Large-time Theis recovery line approximation:
/// `s'(r, t) ≈ (Q / 4πT) * ln(t / (t - t_p))`.
fn theis_recovery_line_drawdown(t_s: f64, t_p_s: f64) -> f64 {
    let t_prime = t_s - t_p_s;
    (PUMPING_Q_M3_S / (4.0 * PI * TRANSMISSIVITY_M2_S)) * (t_s / t_prime).ln()
}

/// Verifies that the analytic Theis superposition residual drawdown matches the
/// tabulated benchmark `expected_m` (within `1e-5 m`) and that the simulated
/// drawdown `sim_s` agrees with the analytic value within `rel_tol`.
fn assert_residual_drawdown_matches(
    label: &str,
    r_m: f64,
    t_s: f64,
    expected_m: f64,
    sim_s: f64,
    rel_tol: f64,
) {
    let exact = theis_residual_drawdown(r_m, t_s, PUMP_DURATION_S);
    assert!(
        (exact - expected_m).abs() <= 1.0e-5,
        "analytic {label} = {exact:.6} m must match {expected_m:.6} m"
    );
    let rel = (sim_s - exact).abs() / exact;
    assert!(
        rel <= rel_tol,
        "{label}: sim residual drawdown {sim_s:.6} m vs Theis {exact:.6} m (rel {:.2}% > {:.2}%)",
        rel * 100.0,
        rel_tol * 100.0
    );
}

/// Advances a shut-off aquifer across the 1 h and 2 h recovery checkpoints
/// (`t = 5 h` and `t = 6 h`) on a restarted geometric schedule and records
/// ring-averaged residual drawdowns at `r = 10, 50, 100 m` plus the boundary.
fn run_recovery_phase(aq: &mut Aquifer, s_100m_at_4h: f64) -> RecoveryRecord {
    let recovery_targets = [RECOVERY_1H_S, RECOVERY_2H_S];
    let recovery_steps = geometric_schedule(5.0, 1.04, &recovery_targets);
    let mut rec = RecoveryRecord {
        s_100m_at_4h,
        s_10m_at_5h: 0.0,
        s_100m_at_5h: 0.0,
        s_10m_at_6h: 0.0,
        s_50m_at_6h: 0.0,
        s_100m_at_6h: 0.0,
        boundary_drawdown_at_6h: 0.0,
    };

    run_schedule_to_targets(
        aq,
        &recovery_steps,
        &recovery_targets,
        |idx, _t_prime, aquifer| {
            if idx == 0 {
                rec.s_10m_at_5h = sample_ring_drawdown(aquifer, CELL_OFFSET_10M);
                rec.s_100m_at_5h = sample_ring_drawdown(aquifer, CELL_OFFSET_100M);
            } else {
                rec.s_10m_at_6h = sample_ring_drawdown(aquifer, CELL_OFFSET_10M);
                rec.s_50m_at_6h = sample_ring_drawdown(aquifer, CELL_OFFSET_50M);
                rec.s_100m_at_6h = sample_ring_drawdown(aquifer, CELL_OFFSET_100M);
                rec.boundary_drawdown_at_6h = sample_ring_drawdown(aquifer, GRID_MID - 1);
            }
        },
    );
    rec
}

/// Runs the 251×251 confined aquifer through 4 h of pumping on a geometric
/// backward-Euler schedule (`dt0 = 5 s`, `growth = 1.04`), switches the well
/// rate to `0.0` via `Aquifer::set_well_rate`, and collects recovery snapshots.
fn run_recovery_simulation() -> RecoveryRecord {
    let (mut aq, well_id) =
        confined_theis_aquifer(GRID_N, DX_M, STORATIVITY, INITIAL_HEAD_M, PUMPING_Q_M3_S);

    let pump_targets = [PUMP_DURATION_S];
    let pump_steps = geometric_schedule(5.0, 1.04, &pump_targets);
    let mut s_100m_at_4h = 0.0;
    run_schedule_to_targets(&mut aq, &pump_steps, &pump_targets, |_idx, _t, aquifer| {
        s_100m_at_4h = sample_ring_drawdown(aquifer, CELL_OFFSET_100M);
    });

    aq.set_well_rate(well_id, 0.0)
        .expect("shut off central well at t = 4 h");

    run_recovery_phase(&mut aq, s_100m_at_4h)
}

fn shared_recovery_record() -> &'static RecoveryRecord {
    static RECORD: OnceLock<RecoveryRecord> = OnceLock::new();
    RECORD.get_or_init(run_recovery_simulation)
}

/// Near the well (`r = 10 m`), residual drawdown after 4 h of pumping and
/// shut-off matches exact Theis superposition `0.629437 m` at `t = 5 h` and
/// `0.432545 m` at `t = 6 h` within `±3%`.
#[test]
fn residual_drawdown_near_the_well_matches_theis_superposition() {
    let rec = shared_recovery_record();

    assert_residual_drawdown_matches("r=10m t=5h", 10.0, T_5H_S, 0.629_437, rec.s_10m_at_5h, 0.03);
    assert_residual_drawdown_matches("r=10m t=6h", 10.0, T_6H_S, 0.432_545, rec.s_10m_at_6h, 0.03);
    assert!(
        rec.boundary_drawdown_at_6h < 1.0e-2,
        "near-boundary drawdown {:.6} m should remain negligible (< 0.01 m) at 6 h",
        rec.boundary_drawdown_at_6h
    );
}

/// At `r = 50 m`, residual drawdown 2 h after shut-off (`t = 6 h`) matches
/// exact Theis superposition `0.337046 m` within `±3%`.
#[test]
fn residual_drawdown_at_fifty_metres_matches_theis_superposition() {
    let rec = shared_recovery_record();
    assert_residual_drawdown_matches("r=50m t=6h", 50.0, T_6H_S, 0.337_046, rec.s_50m_at_6h, 0.03);
}

/// Far from the well (`r = 100 m`), residual drawdown matches exact Theis
/// superposition `0.147426 m` at `t = 5 h` and `0.160565 m` at `t = 6 h`
/// within `±3%`.
#[test]
fn residual_drawdown_at_one_hundred_metres_matches_theis_superposition() {
    let rec = shared_recovery_record();

    assert_residual_drawdown_matches(
        "r=100m t=5h",
        100.0,
        T_5H_S,
        0.147_426,
        rec.s_100m_at_5h,
        0.03,
    );
    assert_residual_drawdown_matches(
        "r=100m t=6h",
        100.0,
        T_6H_S,
        0.160_565,
        rec.s_100m_at_6h,
        0.03,
    );
}

/// At `r = 100 m`, the outward-propagating cone of depression continues to
/// deepen for hours after shut-off, reaching `s'(100 m, 6 h) / s(100 m, 4 h)
/// = 1.4668` (`0.160565 / 0.109465`) within `±3%`.
#[test]
fn far_drawdown_keeps_deepening_after_shut_off() {
    let rec = shared_recovery_record();

    let exact_4h = theis_drawdown(
        PUMPING_Q_M3_S,
        TRANSMISSIVITY_M2_S,
        STORATIVITY,
        100.0,
        PUMP_DURATION_S,
    )
    .expect("Theis drawdown at 4 h");
    let exact_6h = theis_residual_drawdown(100.0, T_6H_S, PUMP_DURATION_S);
    let expected_ratio = exact_6h / exact_4h;
    assert!(
        (expected_ratio - 1.4668).abs() <= 1.0e-4,
        "analytic deepening ratio {expected_ratio:.6} must match 1.4668"
    );

    assert!(
        rec.s_100m_at_6h > rec.s_100m_at_5h && rec.s_100m_at_5h > rec.s_100m_at_4h,
        "drawdown at 100 m must keep deepening after shut-off: 4h={:.6}, 5h={:.6}, 6h={:.6}",
        rec.s_100m_at_4h,
        rec.s_100m_at_5h,
        rec.s_100m_at_6h
    );

    let sim_ratio = rec.s_100m_at_6h / rec.s_100m_at_4h;
    let rel = (sim_ratio - expected_ratio).abs() / expected_ratio;
    assert!(
        rel <= 0.03,
        "deepening ratio s'(100m, 6h)/s(100m, 4h) = {sim_ratio:.5} vs {expected_ratio:.5} (rel {:.2}% > 3%)",
        rel * 100.0
    );
}

/// Near the well (`r = 10 m, t = 6 h, t' = 2 h`), simulated residual drawdown
/// agrees with the late-time Theis recovery line
/// `(Q / 4πT) * ln(t / t') = 0.437124 m` within `±3%`.
#[test]
fn near_well_recovery_follows_the_theis_recovery_line() {
    let rec = shared_recovery_record();

    let recovery_line = theis_recovery_line_drawdown(T_6H_S, PUMP_DURATION_S);
    assert!(
        (recovery_line - 0.437_124).abs() <= 1.0e-5,
        "Theis recovery line {recovery_line:.6} m must match 0.437124 m"
    );

    let rel = (rec.s_10m_at_6h - recovery_line).abs() / recovery_line;
    assert!(
        rel <= 0.03,
        "r=10m t=6h: sim residual drawdown {:.6} m vs Theis recovery line {recovery_line:.6} m (rel {:.2}% > 3%)",
        rec.s_10m_at_6h,
        rel * 100.0
    );
}

/// An aquifer whose well is added at `Q = 0.01 m³/s` and switched to `0.0` via
/// `Aquifer::set_well_rate` before the first step shows zero drawdown
/// (`<= 1e-12 m`) at every cell after 1 h and matches an aquifer whose well was
/// never switched on, across both the MGCG (`251×251`) and SparseLU (`21×21`)
/// solver paths.
#[test]
fn a_well_switched_to_zero_matches_a_well_never_switched_on() {
    let targets = [RECOVERY_1H_S]; // 1 h = 3,600 s
    let steps = geometric_schedule(5.0, 1.04, &targets);

    for n in [21_usize, GRID_N] {
        let (mut aq_switched, well_id) =
            confined_theis_aquifer(n, DX_M, STORATIVITY, INITIAL_HEAD_M, PUMPING_Q_M3_S);
        aq_switched
            .set_well_rate(well_id, 0.0)
            .expect("switch well rate to zero before stepping");

        let (mut aq_never_on, _) =
            confined_theis_aquifer(n, DX_M, STORATIVITY, INITIAL_HEAD_M, 0.0);

        run_schedule_to_targets(&mut aq_switched, &steps, &targets, |_idx, _t, _aq| {});
        run_schedule_to_targets(&mut aq_never_on, &steps, &targets, |_idx, _t, _aq| {});

        let mut max_drawdown = 0.0_f64;
        let mut max_diff = 0.0_f64;
        for (&h_sw, &h_zero) in aq_switched.heads().iter().zip(aq_never_on.heads().iter()) {
            max_drawdown = max_drawdown.max((INITIAL_HEAD_M - h_sw).abs());
            max_diff = max_diff.max((h_sw - h_zero).abs());
        }
        assert!(
            max_drawdown <= 1.0e-12,
            "{n}×{n}: switched-to-zero well left max drawdown {max_drawdown:.3e} m (> 1e-12 m)"
        );
        assert!(
            max_diff <= 1.0e-12,
            "{n}×{n}: switched-to-zero well differed from never-on well by {max_diff:.3e} m (> 1e-12 m)"
        );
    }
}
