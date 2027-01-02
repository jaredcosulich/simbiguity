//! Shared confined-aquifer test harness and backward-Euler stepping helpers
//! for the Theis pumping (`tests/theis.rs`) and Theis recovery
//! (`tests/theis_recovery.rs`) integration benchmarks.

use simbiguity_groundwater::{Aquifer, AquiferConfig, AquiferMode, Well, WellId};

pub const GRID_N: usize = 251;
pub const GRID_MID: usize = GRID_N / 2;
pub const DX_M: f64 = 2.0;
const CONDUCTIVITY_M_S: f64 = 1.0e-4;
const THICKNESS_M: f64 = 20.0;
pub const TRANSMISSIVITY_M2_S: f64 = CONDUCTIVITY_M_S * THICKNESS_M; // 2e-3 m^2/s
pub const STORATIVITY: f64 = 1.0e-2;
pub const PUMPING_Q_M3_S: f64 = 0.01;
pub const INITIAL_HEAD_M: f64 = 50.0;

/// Constructs a homogeneous confined `n × n` aquifer at uniform `initial_head_m`
/// with fixed perimeter heads and a single central pumping well of rate `q_m3_s`,
/// returning both the aquifer and the central well's [`WellId`].
pub fn confined_theis_aquifer(
    n: usize,
    dx: f64,
    storativity: f64,
    initial_head_m: f64,
    q_m3_s: f64,
) -> (Aquifer, WellId) {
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
    let well_id = aq
        .add_well(Well::new(mid, mid, q_m3_s, 0.15).expect("central well"))
        .expect("add central well");
    (aq, well_id)
}

/// Computes the 4-point cardinal ring-averaged drawdown `initial_head_m - h(r)`
/// at cell offset `d` (`r = d * dx`) from `(center, center)`.
pub fn cardinal_ring_drawdown(aq: &Aquifer, center: usize, d: usize, initial_head_m: f64) -> f64 {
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
pub fn geometric_schedule(dt0_s: f64, growth: f64, targets_s: &[f64]) -> Vec<f64> {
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

/// Advances `aq` through `steps`, tracking cumulative elapsed time and invoking
/// `on_hit` whenever a step lands on a time in `targets_s`.
pub fn run_schedule_to_targets<F>(aq: &mut Aquifer, steps: &[f64], targets_s: &[f64], mut on_hit: F)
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
