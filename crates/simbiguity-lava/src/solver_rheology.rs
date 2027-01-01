//! Vectorized per-cell rheology (`effective_viscosity` + `yield_stress`)
//! evaluation using 2-lane, 4-lane, and 8-lane bit-exact `exp` helpers.

#[cfg(not(target_arch = "wasm32"))]
use core::f64::consts::LN_10;

#[cfg(not(target_arch = "wasm32"))]
use simbiguity_math::float::{clamp_f64, sqrt};
#[cfg(not(target_arch = "wasm32"))]
use simbiguity_math::F64x2;

#[cfg(not(target_arch = "wasm32"))]
use crate::fast_exp::{exp_x2, exp_x4, exp_x8};
#[cfg(not(target_arch = "wasm32"))]
use crate::rheology::{crystal_fraction, MAX_YIELD_STRESS_PA};
use crate::rheology::{effective_viscosity, yield_stress, LavaParams, MAX_VISCOSITY_PA_S};

/// Precomputed `(mu, tau_y)` pair for solidified cells (`temp <= solidus_temp`)
/// so cooling levées skip repeated scalar `exp(yield_stress_exp)` calls.
#[inline(always)]
pub(crate) fn solid_rheology(params: &LavaParams) -> (f64, f64) {
    let mu = params.fixed_viscosity.unwrap_or(MAX_VISCOSITY_PA_S);
    let tau = yield_stress(params.solidus_temp, params);
    (mu, tau)
}

/// Evaluates `(mu, tau)` for one wet cell, fast-pathing solidified cells
/// (`t <= solidus_temp`) and pairing the VFT and yield-stress exponentials into
/// one `exp_x2` call in the mushy cooling regime.
#[inline(always)]
pub(crate) fn eval_cell_rheology(
    t: f64,
    params: &LavaParams,
    solid_mu: f64,
    solid_tau: f64,
    mu: &mut f64,
    tau: &mut f64,
) {
    if t <= params.solidus_temp {
        *mu = solid_mu;
        *tau = solid_tau;
        return;
    }
    #[cfg(target_arch = "wasm32")]
    {
        *mu = effective_viscosity(t, params);
        *tau = yield_stress(t, params);
        return;
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        if params.fixed_viscosity.is_some() || params.fixed_yield_stress.is_some() {
            *mu = effective_viscosity(t, params);
            *tau = yield_stress(t, params);
            return;
        }
        let phi = crystal_fraction(t, params);
        let rel = phi / params.max_crystal_fraction;
        let rel_c = clamp_f64(rel, 0.0, 1.0);
        if rel < 0.995 && t.is_finite() && t > params.vft_c + 1.0 {
            let log10_mu = params.vft_a + params.vft_b / (t - params.vft_c);
            if log10_mu < 12.0 && rel_c > 0.0 {
                let (e_mu, e_tau) = exp_x2(log10_mu * LN_10, params.yield_stress_exp * rel_c);
                let mu_melt = clamp_f64(e_mu, 1.0e-3, MAX_VISCOSITY_PA_S);
                let one_minus = 1.0 - rel;
                let susp = 1.0 / (one_minus * one_minus * sqrt(one_minus));
                *mu = clamp_f64(mu_melt * susp, 1.0e-3, MAX_VISCOSITY_PA_S);
                let rel3 = rel_c * rel_c * rel_c;
                *tau = clamp_f64(
                    params.base_yield_stress + params.yield_stress_scale * rel3 * e_tau,
                    0.0,
                    MAX_YIELD_STRESS_PA,
                );
                return;
            }
        }
        *mu = effective_viscosity(t, params);
        *tau = yield_stress(t, params);
    }
}

/// Evaluates `(mu, tau)` for two adjacent wet cells `[i, i + 1]` using `exp_x4`.
#[cfg(not(target_arch = "wasm32"))]
#[allow(clippy::too_many_arguments)]
#[inline(always)]
pub(crate) fn eval_cell_rheology_pair(
    t0: f64,
    t1: f64,
    params: &LavaParams,
    solid_mu: f64,
    solid_tau: f64,
    mu: &mut [f64],
    tau: &mut [f64],
    i: usize,
) {
    if t0 <= params.solidus_temp && t1 <= params.solidus_temp {
        mu[i] = solid_mu;
        mu[i + 1] = solid_mu;
        tau[i] = solid_tau;
        tau[i + 1] = solid_tau;
        return;
    }
    #[cfg(not(target_arch = "wasm32"))]
    if params.fixed_viscosity.is_none() && params.fixed_yield_stress.is_none() {
        let tv = F64x2::new(t0, t1);
        let t_liq = F64x2::splat(params.liquidus_temp);
        let t_sol = F64x2::splat(params.solidus_temp);
        if (tv.lt(t_liq) & tv.gt(t_sol)).all() {
            let zero = F64x2::splat(0.0);
            let one = F64x2::splat(1.0);
            let span = F64x2::splat(params.liquidus_temp - params.solidus_temp);
            let max_phi = F64x2::splat(params.max_crystal_fraction);
            let u = ((t_liq - tv) / span).max(zero).min(one);
            let phi = max_phi * (u * u * (F64x2::splat(3.0) - F64x2::splat(2.0) * u));
            let rel = phi / max_phi;
            let [rel0, rel1] = rel.to_array();
            if rel0 < 0.995
                && rel1 < 0.995
                && rel0 > 0.0
                && rel1 > 0.0
                && t0 > params.vft_c + 1.0
                && t1 > params.vft_c + 1.0
            {
                let lm = F64x2::splat(params.vft_a)
                    + F64x2::splat(params.vft_b) / (tv - F64x2::splat(params.vft_c));
                let [lm0, lm1] = lm.to_array();
                if lm0 < 12.0 && lm1 < 12.0 {
                    let [e_mu0, e_tau0, e_mu1, e_tau1] = exp_x4(
                        lm0 * LN_10,
                        params.yield_stress_exp * rel0,
                        lm1 * LN_10,
                        params.yield_stress_exp * rel1,
                    );
                    let om = one - rel;
                    let sq = om.sqrt();
                    let susp = one / (om * om * sq);
                    let mm = F64x2::new(e_mu0, e_mu1)
                        .max(F64x2::splat(1.0e-3))
                        .min(F64x2::splat(MAX_VISCOSITY_PA_S));
                    let mu_v = (mm * susp)
                        .max(F64x2::splat(1.0e-3))
                        .min(F64x2::splat(MAX_VISCOSITY_PA_S));
                    let rel3 = rel * rel * rel;
                    let tau_v = (F64x2::splat(params.base_yield_stress)
                        + F64x2::splat(params.yield_stress_scale)
                            * rel3
                            * F64x2::new(e_tau0, e_tau1))
                    .max(zero)
                    .min(F64x2::splat(MAX_YIELD_STRESS_PA));
                    let [m0, m1] = mu_v.to_array();
                    let [ty0, ty1] = tau_v.to_array();
                    mu[i] = m0;
                    mu[i + 1] = m1;
                    tau[i] = ty0;
                    tau[i + 1] = ty1;
                    return;
                }
            }
        }
    }
    eval_cell_rheology(t0, params, solid_mu, solid_tau, &mut mu[i], &mut tau[i]);
    eval_cell_rheology(
        t1,
        params,
        solid_mu,
        solid_tau,
        &mut mu[i + 1],
        &mut tau[i + 1],
    );
}

/// Evaluates `(mu, tau)` for four adjacent wet cells `[i..i+4]` using `exp_x8`.
#[cfg(not(target_arch = "wasm32"))]
#[allow(clippy::too_many_arguments)]
#[cfg_attr(not(target_arch = "wasm32"), inline(always))]
#[cfg_attr(target_arch = "wasm32", inline(never))]
pub(crate) fn eval_cell_rheology_quad(
    temp: &[f64],
    params: &LavaParams,
    solid_mu: f64,
    solid_tau: f64,
    mu: &mut [f64],
    tau: &mut [f64],
    i: usize,
) {
    if params.fixed_viscosity.is_none() && params.fixed_yield_stress.is_none() {
        let tv0 = F64x2::new(temp[i], temp[i + 1]);
        let tv1 = F64x2::new(temp[i + 2], temp[i + 3]);
        let t_liq = F64x2::splat(params.liquidus_temp);
        let t_sol = F64x2::splat(params.solidus_temp);
        let vft_lo = F64x2::splat(params.vft_c + 1.0);
        if (tv0.lt(t_liq) & tv0.gt(t_sol) & tv0.gt(vft_lo)).all()
            && (tv1.lt(t_liq) & tv1.gt(t_sol) & tv1.gt(vft_lo)).all()
        {
            let zero = F64x2::splat(0.0);
            let one = F64x2::splat(1.0);
            let span = F64x2::splat(params.liquidus_temp - params.solidus_temp);
            let max_phi = F64x2::splat(params.max_crystal_fraction);
            let c3 = F64x2::splat(3.0);
            let c2 = F64x2::splat(2.0);
            let u0 = ((t_liq - tv0) / span).max(zero).min(one);
            let u1 = ((t_liq - tv1) / span).max(zero).min(one);
            let rel0 = (max_phi * (u0 * u0 * (c3 - c2 * u0))) / max_phi;
            let rel1 = (max_phi * (u1 * u1 * (c3 - c2 * u1))) / max_phi;
            let c995 = F64x2::splat(0.995);
            if (rel0.lt(c995) & rel0.gt(zero)).all() && (rel1.lt(c995) & rel1.gt(zero)).all() {
                let va = F64x2::splat(params.vft_a);
                let vb = F64x2::splat(params.vft_b);
                let vc = F64x2::splat(params.vft_c);
                let lm0 = va + vb / (tv0 - vc);
                let lm1 = va + vb / (tv1 - vc);
                let c12 = F64x2::splat(12.0);
                if lm0.lt(c12).all() && lm1.lt(c12).all() {
                    let [l0, l1] = (lm0 * F64x2::splat(LN_10)).to_array();
                    let [l2, l3] = (lm1 * F64x2::splat(LN_10)).to_array();
                    let ye = F64x2::splat(params.yield_stress_exp);
                    let [y0, y1] = (ye * rel0).to_array();
                    let [y2, y3] = (ye * rel1).to_array();
                    let e = exp_x8([l0, y0, l1, y1, l2, y2, l3, y3]);
                    let lo_mu = F64x2::splat(1.0e-3);
                    let hi_mu = F64x2::splat(MAX_VISCOSITY_PA_S);
                    let base_ty = F64x2::splat(params.base_yield_stress);
                    let scale_ty = F64x2::splat(params.yield_stress_scale);
                    let hi_ty = F64x2::splat(MAX_YIELD_STRESS_PA);

                    let om0 = one - rel0;
                    let om1 = one - rel1;
                    let mu0 = (F64x2::new(e[0], e[2]).max(lo_mu).min(hi_mu)
                        * (one / (om0 * om0 * om0.sqrt())))
                    .max(lo_mu)
                    .min(hi_mu);
                    let mu1 = (F64x2::new(e[4], e[6]).max(lo_mu).min(hi_mu)
                        * (one / (om1 * om1 * om1.sqrt())))
                    .max(lo_mu)
                    .min(hi_mu);
                    let ty0 = (base_ty + scale_ty * (rel0 * rel0 * rel0) * F64x2::new(e[1], e[3]))
                        .max(zero)
                        .min(hi_ty);
                    let ty1 = (base_ty + scale_ty * (rel1 * rel1 * rel1) * F64x2::new(e[5], e[7]))
                        .max(zero)
                        .min(hi_ty);
                    let [m0, m1] = mu0.to_array();
                    let [m2, m3] = mu1.to_array();
                    let [t0, t1] = ty0.to_array();
                    let [t2, t3] = ty1.to_array();
                    mu[i] = m0;
                    mu[i + 1] = m1;
                    mu[i + 2] = m2;
                    mu[i + 3] = m3;
                    tau[i] = t0;
                    tau[i + 1] = t1;
                    tau[i + 2] = t2;
                    tau[i + 3] = t3;
                    return;
                }
            }
        }
    }
    eval_cell_rheology_pair(
        temp[i],
        temp[i + 1],
        params,
        solid_mu,
        solid_tau,
        mu,
        tau,
        i,
    );
    eval_cell_rheology_pair(
        temp[i + 2],
        temp[i + 3],
        params,
        solid_mu,
        solid_tau,
        mu,
        tau,
        i + 2,
    );
}
