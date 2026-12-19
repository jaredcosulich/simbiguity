//! Local per-cell ODE reaction kernels and SIMD/scalar dispatch for spatial populations.

use alloc::vec::Vec;

use simbiguity_math::simd::F64x2;

use crate::populations::LotkaVolterraParams;

use super::dynamics::{LocalDynamics, RosenzweigMacArthurParams};
use super::habitat::HabitatCell;
#[cfg(not(target_arch = "wasm32"))]
use super::reactions_rk4::apply_rm_uniform_simd;
use super::reactions_rk4::{absorb_garden_extinction, apply_garden_substep, lv_rk4, rm_rk4};

/// Maximum internal RK4 substep used when matching the point [`crate::LotkaVolterra`]
/// model with zero diffusion and zero advection.
const POINT_LV_MAX_SUBSTEP_DT: f64 = 0.005;

/// Maximum internal RK4 substep used when matching the point [`crate::Garden`]
/// model with zero diffusion and zero advection.
const POINT_GARDEN_MAX_SUBSTEP_DT: f64 = 0.05;

/// Maximum reaction substep when spatial transport is active.
pub(crate) const SPATIAL_MAX_REACTION_DT: f64 = 0.05;

/// Pure local reaction path (when `D = 0`, `advection = 0`, `noise = 0`).
pub(crate) fn step_reaction_only<const USE_SIMD: bool>(
    dynamics: LocalDynamics,
    densities: &mut [Vec<f64>],
    habitat: &[HabitatCell],
    refuge: &[bool],
    uniform_open_k: Option<f64>,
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
        apply_reaction_substep::<USE_SIMD>(dynamics, densities, habitat, refuge, uniform_open_k, h);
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
pub(crate) fn apply_reaction_substep<const USE_SIMD: bool>(
    dynamics: LocalDynamics,
    densities: &mut [Vec<f64>],
    habitat: &[HabitatCell],
    refuge: &[bool],
    uniform_open_k: Option<f64>,
    h: f64,
) {
    match dynamics {
        LocalDynamics::DiffusionOnly => {}
        LocalDynamics::Logistic { growth_rate } => {
            if USE_SIMD {
                apply_logistic_substep(&mut densities[0], habitat, growth_rate, h);
            } else {
                apply_logistic_substep_scalar(&mut densities[0], habitat, growth_rate, h);
            }
        }
        LocalDynamics::LotkaVolterra(params) => {
            let (first, rest) = densities.split_at_mut(1);
            if USE_SIMD {
                apply_lv_substep(&mut first[0], &mut rest[0], habitat, refuge, params, h);
            } else {
                apply_lv_substep_scalar(&mut first[0], &mut rest[0], habitat, refuge, params, h);
            }
        }
        LocalDynamics::RosenzweigMacArthur(params) => {
            let (first, rest) = densities.split_at_mut(1);
            if USE_SIMD {
                #[cfg(not(target_arch = "wasm32"))]
                if let Some(k) = uniform_open_k {
                    apply_rm_uniform_simd(&mut first[0], &mut rest[0], k, params, h);
                    return;
                }
                #[cfg(target_arch = "wasm32")]
                let _ = uniform_open_k;
                apply_rm_substep(&mut first[0], &mut rest[0], habitat, refuge, params, h);
            } else {
                apply_rm_substep_scalar(&mut first[0], &mut rest[0], habitat, refuge, params, h);
            }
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
    let n = prey.len();
    let simd_n = n & !1;
    let zero = F64x2::splat(0.0);
    let one = F64x2::splat(1.0);
    let two = F64x2::splat(2.0);
    let r_v = F64x2::splat(growth_rate);
    let h_v = F64x2::splat(h);
    let h_half_v = F64x2::splat(0.5 * h);
    let h_sixth_v = F64x2::splat(h / 6.0);

    let mut i = 0;
    while i < simd_n {
        let h0 = habitat[i];
        let h1 = habitat[i + 1];
        let u0 = prey[i];
        let u1 = prey[i + 1];
        if !h0.is_barrier()
            && !h1.is_barrier()
            && h0.carrying_capacity > 0.0
            && h1.carrying_capacity > 0.0
            && u0 > 0.0
            && u1 > 0.0
        {
            let u = F64x2::new(u0, u1);
            let inv_k = one / F64x2::new(h0.carrying_capacity, h1.carrying_capacity);
            let k1 = r_v * u * (one - u * inv_k);
            let u2 = (u + h_half_v * k1).max(zero);
            let k2 = r_v * u2 * (one - u2 * inv_k);
            let u3 = (u + h_half_v * k2).max(zero);
            let k3 = r_v * u3 * (one - u3 * inv_k);
            let u4 = (u + h_v * k3).max(zero);
            let k4 = r_v * u4 * (one - u4 * inv_k);
            let [o0, o1] = (u + h_sixth_v * (k1 + two * k2 + two * k3 + k4))
                .max(zero)
                .to_array();
            prey[i] = o0;
            prey[i + 1] = o1;
        } else {
            apply_logistic_substep_scalar(&mut prey[i..i + 2], &habitat[i..i + 2], growth_rate, h);
        }
        i += 2;
    }
    if simd_n < n {
        apply_logistic_substep_scalar(&mut prey[simd_n..], &habitat[simd_n..], growth_rate, h);
    }
}

fn apply_logistic_substep_scalar(
    prey: &mut [f64],
    habitat: &[HabitatCell],
    growth_rate: f64,
    h: f64,
) {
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
    let n = prey.len();
    let simd_n = n & !1;
    let zero = F64x2::splat(0.0);
    let two = F64x2::splat(2.0);
    let alpha = F64x2::splat(params.alpha);
    let beta = F64x2::splat(params.beta);
    let delta = F64x2::splat(params.delta);
    let gamma = F64x2::splat(params.gamma);
    let h_v = F64x2::splat(h);
    let h_half_v = F64x2::splat(0.5 * h);
    let h_sixth_v = F64x2::splat(h / 6.0);

    let deriv = |ux: F64x2, uy: F64x2| -> (F64x2, F64x2) {
        (alpha * ux - beta * ux * uy, delta * ux * uy - gamma * uy)
    };

    let mut i = 0;
    while i < simd_n {
        if !habitat[i].is_barrier() && !habitat[i + 1].is_barrier() && !refuge[i] && !refuge[i + 1]
        {
            let x = F64x2::from_array([prey[i], prey[i + 1]]);
            let y = F64x2::from_array([pred[i], pred[i + 1]]);
            let (k1x, k1y) = deriv(x, y);
            let (k2x, k2y) = deriv(x + h_half_v * k1x, y + h_half_v * k1y);
            let (k3x, k3y) = deriv(x + h_half_v * k2x, y + h_half_v * k2y);
            let (k4x, k4y) = deriv(x + h_v * k3x, y + h_v * k3y);
            let [nx0, nx1] = (x + h_sixth_v * (k1x + two * k2x + two * k3x + k4x))
                .max(zero)
                .to_array();
            let [ny0, ny1] = (y + h_sixth_v * (k1y + two * k2y + two * k3y + k4y))
                .max(zero)
                .to_array();
            prey[i] = nx0;
            prey[i + 1] = nx1;
            pred[i] = ny0;
            pred[i + 1] = ny1;
        } else {
            apply_lv_substep_scalar(
                &mut prey[i..i + 2],
                &mut pred[i..i + 2],
                &habitat[i..i + 2],
                &refuge[i..i + 2],
                params,
                h,
            );
        }
        i += 2;
    }
    if simd_n < n {
        apply_lv_substep_scalar(
            &mut prey[simd_n..],
            &mut pred[simd_n..],
            &habitat[simd_n..],
            &refuge[simd_n..],
            params,
            h,
        );
    }
}

fn apply_lv_substep_scalar(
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
    let n = prey.len();
    let simd_n = n & !1;
    let zero = F64x2::splat(0.0);
    let one = F64x2::splat(1.0);
    let two = F64x2::splat(2.0);
    let r_v = F64x2::splat(params.prey_growth);
    let a_v = F64x2::splat(params.predation_rate);
    let b_v = F64x2::splat(params.half_saturation);
    let e_v = F64x2::splat(params.conversion);
    let m_v = F64x2::splat(params.predator_mortality);
    let h_v = F64x2::splat(h);
    let h_half_v = F64x2::splat(0.5 * h);
    let h_sixth_v = F64x2::splat(h / 6.0);

    let mut i = 0;
    while i < simd_n {
        let h0 = habitat[i];
        let h1 = habitat[i + 1];
        if !refuge[i]
            && !refuge[i + 1]
            && !h0.is_barrier()
            && !h1.is_barrier()
            && h0.carrying_capacity > 0.0
            && h1.carrying_capacity > 0.0
        {
            let u0 = F64x2::from_array([prey[i], prey[i + 1]]);
            let v0 = F64x2::from_array([pred[i], pred[i + 1]]);
            let inv_k = one / F64x2::new(h0.carrying_capacity, h1.carrying_capacity);
            let eval = |uu: F64x2, vv: F64x2| {
                let uc = uu.max(zero);
                let vc = vv.max(zero);
                let growth = r_v * uc * (one - uc * inv_k);
                let eat = (a_v * uc * vc) / (b_v + uc);
                (growth - eat, e_v * eat - m_v * vc)
            };
            let (k1u, k1v) = eval(u0, v0);
            let (k2u, k2v) = eval(u0 + h_half_v * k1u, v0 + h_half_v * k1v);
            let (k3u, k3v) = eval(u0 + h_half_v * k2u, v0 + h_half_v * k2v);
            let (k4u, k4v) = eval(u0 + h_v * k3u, v0 + h_v * k3v);
            let [u_a, u_b] = (u0 + h_sixth_v * (k1u + two * k2u + two * k3u + k4u))
                .max(zero)
                .to_array();
            let [v_a, v_b] = (v0 + h_sixth_v * (k1v + two * k2v + two * k3v + k4v))
                .max(zero)
                .to_array();
            prey[i] = u_a;
            prey[i + 1] = u_b;
            pred[i] = v_a;
            pred[i + 1] = v_b;
        } else {
            apply_rm_substep_scalar(
                &mut prey[i..i + 2],
                &mut pred[i..i + 2],
                &habitat[i..i + 2],
                &refuge[i..i + 2],
                params,
                h,
            );
        }
        i += 2;
    }
    if simd_n < n {
        apply_rm_substep_scalar(
            &mut prey[simd_n..],
            &mut pred[simd_n..],
            &habitat[simd_n..],
            &refuge[simd_n..],
            params,
            h,
        );
    }
}

fn apply_rm_substep_scalar(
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

#[cfg(test)]
mod tests {
    use super::{apply_lv_substep_scalar, lv_rk4, HabitatCell, LotkaVolterraParams};

    /// Verifies `apply_lv_substep_scalar` and `lv_rk4` preserve barrier and empty
    /// cells, disable predation inside refuges, and match direct RK4 integration
    /// on open cells.
    #[test]
    fn apply_lv_substep_scalar_handles_open_refuge_barrier_and_empty_cells() {
        let params = LotkaVolterraParams {
            alpha: 1.0,
            beta: 0.4,
            delta: 0.2,
            gamma: 0.6,
        };
        let mut prey = [2.0, 2.0, 1.5, 0.0];
        let mut pred = [1.0, 1.0, 0.8, 0.0];
        let habitat = [
            HabitatCell::uniform(10.0),
            HabitatCell::uniform(10.0),
            HabitatCell::barrier(),
            HabitatCell::uniform(10.0),
        ];
        let refuge = [false, true, false, false];
        let h = 0.05;

        apply_lv_substep_scalar(&mut prey, &mut pred, &habitat, &refuge, params, h);

        let (ex, ey) = lv_rk4(&params, 2.0, 1.0, h);
        assert!((prey[0] - ex).abs() < 1e-12);
        assert!((pred[0] - ey).abs() < 1e-12);
        assert!(prey[1] > prey[0]);
        assert!(pred[1] < pred[0]);
        assert_eq!(prey[2], 1.5);
        assert_eq!(pred[2], 0.8);
        assert_eq!(prey[3], 0.0);
        assert_eq!(pred[3], 0.0);
    }
}
