//! Local per-cell ODE reaction kernels and RK4 steppers for spatial populations.

use alloc::vec::Vec;

use crate::garden::{GardenParams, EXTINCTION_THRESHOLD};
use crate::populations::LotkaVolterraParams;

use super::dynamics::{LocalDynamics, RosenzweigMacArthurParams};
use super::habitat::HabitatCell;

/// Maximum internal RK4 substep used when matching the point [`crate::LotkaVolterra`]
/// model with zero diffusion and zero advection.
const POINT_LV_MAX_SUBSTEP_DT: f64 = 0.005;

/// Maximum internal RK4 substep used when matching the point [`crate::Garden`]
/// model with zero diffusion and zero advection.
const POINT_GARDEN_MAX_SUBSTEP_DT: f64 = 0.05;

/// Maximum reaction substep when spatial transport is active.
pub(crate) const SPATIAL_MAX_REACTION_DT: f64 = 0.05;

/// Pure local reaction path (when `D = 0`, `advection = 0`, `noise = 0`).
/// Uses the exact same RK4 substepping as [`crate::LotkaVolterra`] and
/// [`crate::Garden`] so every cell matches the point model to machine precision.
pub(crate) fn step_reaction_only(
    dynamics: LocalDynamics,
    densities: &mut [Vec<f64>],
    habitat: &[HabitatCell],
    refuge: &[bool],
    dt: f64,
) {
    let max_dt = match dynamics {
        LocalDynamics::DiffusionOnly => return,
        LocalDynamics::LotkaVolterra(_) => POINT_LV_MAX_SUBSTEP_DT,
        LocalDynamics::Garden(_) => POINT_GARDEN_MAX_SUBSTEP_DT,
        LocalDynamics::Logistic { .. } | LocalDynamics::RosenzweigMacArthur(_) => {
            SPATIAL_MAX_REACTION_DT
        }
    };
    let substeps = ((dt / max_dt) as usize).saturating_add(1);
    let h = dt / (substeps as f64);
    if matches!(dynamics, LocalDynamics::Garden(_)) {
        for field in densities.iter_mut() {
            for val in field.iter_mut() {
                *val = absorb_garden_extinction(*val);
            }
        }
    }
    for _ in 0..substeps {
        apply_reaction_substep(dynamics, densities, habitat, refuge, h);
        if matches!(dynamics, LocalDynamics::Garden(_)) {
            for field in densities.iter_mut() {
                for val in field.iter_mut() {
                    *val = absorb_garden_extinction(*val);
                }
            }
        }
    }
}

/// Applies one local RK4 reaction substep `h` across every non-barrier cell.
pub(crate) fn apply_reaction_substep(
    dynamics: LocalDynamics,
    densities: &mut [Vec<f64>],
    habitat: &[HabitatCell],
    refuge: &[bool],
    h: f64,
) {
    match dynamics {
        LocalDynamics::DiffusionOnly => {}
        LocalDynamics::Logistic { growth_rate } => {
            apply_logistic_substep(&mut densities[0], habitat, growth_rate, h);
        }
        LocalDynamics::LotkaVolterra(params) => {
            let (first, rest) = densities.split_at_mut(1);
            apply_lv_substep(&mut first[0], &mut rest[0], habitat, refuge, params, h);
        }
        LocalDynamics::RosenzweigMacArthur(params) => {
            let (first, rest) = densities.split_at_mut(1);
            apply_rm_substep(&mut first[0], &mut rest[0], habitat, refuge, params, h);
        }
        LocalDynamics::Garden(params) => {
            let (s0, rest) = densities.split_at_mut(1);
            let (s1, s2) = rest.split_at_mut(1);
            apply_garden_substep(
                &mut s0[0], &mut s1[0], &mut s2[0], habitat, refuge, params, h,
            );
        }
    }
}

fn apply_logistic_substep(prey: &mut [f64], habitat: &[HabitatCell], growth_rate: f64, h: f64) {
    for i in 0..prey.len() {
        let k = habitat[i].carrying_capacity;
        let u = prey[i];
        if u <= 0.0 || habitat[i].is_barrier() {
            continue;
        }
        if k <= 0.0 {
            let decay = (1.0 - growth_rate * h).max(0.0);
            prey[i] = u * decay;
            continue;
        }
        let inv_k = 1.0 / k;
        let k1 = growth_rate * u * (1.0 - u * inv_k);
        let u2 = (u + 0.5 * h * k1).max(0.0);
        let k2 = growth_rate * u2 * (1.0 - u2 * inv_k);
        let u3 = (u + 0.5 * h * k2).max(0.0);
        let k3 = growth_rate * u3 * (1.0 - u3 * inv_k);
        let u4 = (u + h * k3).max(0.0);
        let k4 = growth_rate * u4 * (1.0 - u4 * inv_k);
        prey[i] = (u + (h / 6.0) * (k1 + 2.0 * k2 + 2.0 * k3 + k4)).max(0.0);
    }
}

fn apply_lv_substep(
    prey: &mut [f64],
    pred: &mut [f64],
    habitat: &[HabitatCell],
    refuge: &[bool],
    params: LotkaVolterraParams,
    h: f64,
) {
    for i in 0..prey.len() {
        if habitat[i].is_barrier() {
            continue;
        }
        let x = prey[i];
        let y = pred[i];
        if x == 0.0 && y == 0.0 {
            continue;
        }
        let (nx, ny) = if refuge[i] {
            let no_pred = LotkaVolterraParams {
                beta: 0.0,
                delta: 0.0,
                ..params
            };
            lv_rk4(&no_pred, x, y, h)
        } else {
            lv_rk4(&params, x, y, h)
        };
        prey[i] = nx.max(0.0);
        pred[i] = ny.max(0.0);
    }
}

fn apply_rm_substep(
    prey: &mut [f64],
    pred: &mut [f64],
    habitat: &[HabitatCell],
    refuge: &[bool],
    params: RosenzweigMacArthurParams,
    h: f64,
) {
    for i in 0..prey.len() {
        if habitat[i].is_barrier() {
            continue;
        }
        let u = prey[i];
        let v = pred[i];
        if u == 0.0 && v == 0.0 {
            continue;
        }
        let k = habitat[i].carrying_capacity;
        let (nu, nv) = rm_rk4(&params, u, v, k, h, refuge[i]);
        prey[i] = nu.max(0.0);
        pred[i] = if refuge[i] { 0.0 } else { nv.max(0.0) };
    }
}

fn apply_garden_substep(
    a_field: &mut [f64],
    l_field: &mut [f64],
    b_field: &mut [f64],
    habitat: &[HabitatCell],
    refuge: &[bool],
    params: GardenParams,
    h: f64,
) {
    for i in 0..a_field.len() {
        if habitat[i].is_barrier() {
            continue;
        }
        let mut p = params;
        if habitat[i].carrying_capacity > 0.0 {
            p.aphid_capacity = habitat[i].carrying_capacity;
        }
        let (na, nl, nb) = garden_rk4(&p, a_field[i], l_field[i], b_field[i], h, refuge[i]);
        a_field[i] = na.max(0.0);
        l_field[i] = if refuge[i] { 0.0 } else { nl.max(0.0) };
        b_field[i] = if refuge[i] { 0.0 } else { nb.max(0.0) };
    }
}

#[inline(always)]
fn rk4_2d<F: Fn(f64, f64) -> (f64, f64)>(x: f64, y: f64, h: f64, deriv: F) -> (f64, f64) {
    let (k1x, k1y) = deriv(x, y);
    let (k2x, k2y) = deriv(x + 0.5 * h * k1x, y + 0.5 * h * k1y);
    let (k3x, k3y) = deriv(x + 0.5 * h * k2x, y + 0.5 * h * k2y);
    let (k4x, k4y) = deriv(x + h * k3x, y + h * k3y);
    (
        x + (h / 6.0) * (k1x + 2.0 * k2x + 2.0 * k3x + k4x),
        y + (h / 6.0) * (k1y + 2.0 * k2y + 2.0 * k3y + k4y),
    )
}

#[inline]
fn lv_rk4(p: &LotkaVolterraParams, x: f64, y: f64, h: f64) -> (f64, f64) {
    rk4_2d(x, y, h, |ux, uy| {
        (
            p.alpha * ux - p.beta * ux * uy,
            p.delta * ux * uy - p.gamma * uy,
        )
    })
}

#[inline]
fn rm_rk4(
    p: &RosenzweigMacArthurParams,
    u: f64,
    v: f64,
    k: f64,
    h: f64,
    is_refuge: bool,
) -> (f64, f64) {
    let has_k = k > 0.0;
    let inv_k = if has_k { 1.0 / k } else { 0.0 };
    rk4_2d(u, v, h, |uu, vv| {
        let uu = uu.max(0.0);
        let vv = vv.max(0.0);
        let growth = if has_k {
            p.prey_growth * uu * (1.0 - uu * inv_k)
        } else {
            -p.prey_growth * uu
        };
        if is_refuge {
            return (growth, -p.predator_mortality * vv);
        }
        let eat = (p.predation_rate * uu * vv) / (p.half_saturation + uu);
        (growth - eat, p.conversion * eat - p.predator_mortality * vv)
    })
}

#[inline]
fn absorb_garden_extinction(pop: f64) -> f64 {
    if pop < EXTINCTION_THRESHOLD {
        0.0
    } else {
        pop
    }
}

fn garden_deriv(p: &GardenParams, a: f64, l: f64, b: f64, is_refuge: bool) -> (f64, f64, f64) {
    let a = a.max(0.0);
    let l = l.max(0.0);
    let b = b.max(0.0);
    let predation_al = if is_refuge {
        0.0
    } else {
        p.ladybird_predation * a * l
    };
    let da = if a == 0.0 {
        0.0
    } else {
        p.aphid_growth_rate * a * (1.0 - a / p.aphid_capacity) - predation_al
    };
    let dl = if l == 0.0 {
        0.0
    } else {
        let gain = if is_refuge {
            0.0
        } else {
            p.ladybird_conversion * a * l
        };
        gain - p.ladybird_mortality * l - p.bird_predation * l * b
    };
    let db = if b == 0.0 {
        0.0
    } else {
        p.bird_conversion * l * b - p.bird_mortality * b
    };
    (da, dl, db)
}

fn garden_rk4(
    p: &GardenParams,
    a: f64,
    l: f64,
    b: f64,
    h: f64,
    is_refuge: bool,
) -> (f64, f64, f64) {
    let (k1a, k1l, k1b) = garden_deriv(p, a, l, b, is_refuge);
    let (k2a, k2l, k2b) = garden_deriv(
        p,
        a + 0.5 * h * k1a,
        l + 0.5 * h * k1l,
        b + 0.5 * h * k1b,
        is_refuge,
    );
    let (k3a, k3l, k3b) = garden_deriv(
        p,
        a + 0.5 * h * k2a,
        l + 0.5 * h * k2l,
        b + 0.5 * h * k2b,
        is_refuge,
    );
    let (k4a, k4l, k4b) = garden_deriv(p, a + h * k3a, l + h * k3l, b + h * k3b, is_refuge);
    let na = if a == 0.0 {
        0.0
    } else {
        a + (h / 6.0) * (k1a + 2.0 * k2a + 2.0 * k3a + k4a)
    };
    let nl = if l == 0.0 {
        0.0
    } else {
        l + (h / 6.0) * (k1l + 2.0 * k2l + 2.0 * k3l + k4l)
    };
    let nb = if b == 0.0 {
        0.0
    } else {
        b + (h / 6.0) * (k1b + 2.0 * k2b + 2.0 * k3b + k4b)
    };
    (na, nl, nb)
}
