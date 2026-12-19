//! Scalar RK4 integrators for spatial local ODEs and an interleaved 2×[`F64x2`]
//! uniform-habitat Rosenzweig–MacArthur fast path.

#[cfg(not(target_arch = "wasm32"))]
use simbiguity_math::simd::F64x2;

use crate::garden::{GardenParams, EXTINCTION_THRESHOLD};
use crate::populations::LotkaVolterraParams;

use super::dynamics::RosenzweigMacArthurParams;
use super::habitat::HabitatCell;

#[cfg(not(target_arch = "wasm32"))]
#[derive(Clone, Copy)]
struct RmSimdConsts {
    zero: F64x2,
    one: F64x2,
    two: F64x2,
    inv_k: F64x2,
    r_v: F64x2,
    a_v: F64x2,
    b_v: F64x2,
    e_v: F64x2,
    m_v: F64x2,
    h_v: F64x2,
    h_half_v: F64x2,
    h_sixth_v: F64x2,
}

#[cfg(not(target_arch = "wasm32"))]
#[inline(always)]
fn rm_deriv_x2(uu: F64x2, vv: F64x2, c: &RmSimdConsts) -> (F64x2, F64x2) {
    let uc = uu.max(c.zero);
    let vc = vv.max(c.zero);
    let growth = c.r_v * uc * (c.one - uc * c.inv_k);
    let eat = (c.a_v * uc * vc) / (c.b_v + uc);
    (growth - eat, c.e_v * eat - c.m_v * vc)
}

#[cfg(not(target_arch = "wasm32"))]
#[inline(always)]
fn rm_rk4_quad_x2(prey: &mut [f64], pred: &mut [f64], i: usize, c: &RmSimdConsts) {
    let ua = F64x2::from_array([prey[i], prey[i + 1]]);
    let va = F64x2::from_array([pred[i], pred[i + 1]]);
    let ub = F64x2::from_array([prey[i + 2], prey[i + 3]]);
    let vb = F64x2::from_array([pred[i + 2], pred[i + 3]]);

    let (k1ua, k1va) = rm_deriv_x2(ua, va, c);
    let (k1ub, k1vb) = rm_deriv_x2(ub, vb, c);

    let (k2ua, k2va) = rm_deriv_x2(ua + c.h_half_v * k1ua, va + c.h_half_v * k1va, c);
    let (k2ub, k2vb) = rm_deriv_x2(ub + c.h_half_v * k1ub, vb + c.h_half_v * k1vb, c);

    let (k3ua, k3va) = rm_deriv_x2(ua + c.h_half_v * k2ua, va + c.h_half_v * k2va, c);
    let (k3ub, k3vb) = rm_deriv_x2(ub + c.h_half_v * k2ub, vb + c.h_half_v * k2vb, c);

    let (k4ua, k4va) = rm_deriv_x2(ua + c.h_v * k3ua, va + c.h_v * k3va, c);
    let (k4ub, k4vb) = rm_deriv_x2(ub + c.h_v * k3ub, vb + c.h_v * k3vb, c);

    let [u0, u1] = (ua + c.h_sixth_v * (k1ua + c.two * k2ua + c.two * k3ua + k4ua))
        .max(c.zero)
        .to_array();
    let [v0, v1] = (va + c.h_sixth_v * (k1va + c.two * k2va + c.two * k3va + k4va))
        .max(c.zero)
        .to_array();
    let [u2, u3] = (ub + c.h_sixth_v * (k1ub + c.two * k2ub + c.two * k3ub + k4ub))
        .max(c.zero)
        .to_array();
    let [v2, v3] = (vb + c.h_sixth_v * (k1vb + c.two * k2vb + c.two * k3vb + k4vb))
        .max(c.zero)
        .to_array();
    prey[i] = u0;
    prey[i + 1] = u1;
    prey[i + 2] = u2;
    prey[i + 3] = u3;
    pred[i] = v0;
    pred[i + 1] = v1;
    pred[i + 2] = v2;
    pred[i + 3] = v3;
}

#[cfg(not(target_arch = "wasm32"))]
#[inline(always)]
fn rm_rk4_pair_x2(prey: &mut [f64], pred: &mut [f64], i: usize, c: &RmSimdConsts) {
    let ua = F64x2::from_array([prey[i], prey[i + 1]]);
    let va = F64x2::from_array([pred[i], pred[i + 1]]);
    let (k1u, k1v) = rm_deriv_x2(ua, va, c);
    let (k2u, k2v) = rm_deriv_x2(ua + c.h_half_v * k1u, va + c.h_half_v * k1v, c);
    let (k3u, k3v) = rm_deriv_x2(ua + c.h_half_v * k2u, va + c.h_half_v * k2v, c);
    let (k4u, k4v) = rm_deriv_x2(ua + c.h_v * k3u, va + c.h_v * k3v, c);
    let [u0, u1] = (ua + c.h_sixth_v * (k1u + c.two * k2u + c.two * k3u + k4u))
        .max(c.zero)
        .to_array();
    let [v0, v1] = (va + c.h_sixth_v * (k1v + c.two * k2v + c.two * k3v + k4v))
        .max(c.zero)
        .to_array();
    prey[i] = u0;
    prey[i + 1] = u1;
    pred[i] = v0;
    pred[i + 1] = v1;
}

/// Interleaved 2×[`F64x2`] RK4 fast path for uniform open-habitat grids without
/// barriers or refuges. Hoists `1.0 / k` once outside the loop and overlaps two
/// independent `divpd` chains across every RK4 stage while matching scalar
/// `rm_rk4` bit-for-bit.
#[cfg(not(target_arch = "wasm32"))]
#[inline(always)]
pub(crate) fn apply_rm_uniform_simd(
    prey: &mut [f64],
    pred: &mut [f64],
    k: f64,
    params: RosenzweigMacArthurParams,
    h: f64,
) {
    let n = prey.len();
    let c = RmSimdConsts {
        zero: F64x2::splat(0.0),
        one: F64x2::splat(1.0),
        two: F64x2::splat(2.0),
        inv_k: F64x2::splat(1.0 / k),
        r_v: F64x2::splat(params.prey_growth),
        a_v: F64x2::splat(params.predation_rate),
        b_v: F64x2::splat(params.half_saturation),
        e_v: F64x2::splat(params.conversion),
        m_v: F64x2::splat(params.predator_mortality),
        h_v: F64x2::splat(h),
        h_half_v: F64x2::splat(0.5 * h),
        h_sixth_v: F64x2::splat(h / 6.0),
    };

    let mut i = 0;
    while i + 4 <= n {
        rm_rk4_quad_x2(prey, pred, i, &c);
        i += 4;
    }
    while i + 2 <= n {
        rm_rk4_pair_x2(prey, pred, i, &c);
        i += 2;
    }
    if i < n {
        let (nu, nv) = rm_rk4(&params, prey[i], pred[i], k, h, false);
        prey[i] = nu.max(0.0);
        pred[i] = nv.max(0.0);
    }
}

pub(crate) fn apply_garden_substep(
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

#[cfg_attr(not(target_arch = "wasm32"), inline(always))]
pub(crate) fn rk4_2d<F: Fn(f64, f64) -> (f64, f64)>(
    x: f64,
    y: f64,
    h: f64,
    deriv: F,
) -> (f64, f64) {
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
pub(crate) fn lv_rk4(p: &LotkaVolterraParams, x: f64, y: f64, h: f64) -> (f64, f64) {
    rk4_2d(x, y, h, |ux, uy| {
        (
            p.alpha * ux - p.beta * ux * uy,
            p.delta * ux * uy - p.gamma * uy,
        )
    })
}

#[inline]
pub(crate) fn rm_rk4(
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
pub(crate) fn absorb_garden_extinction(pop: f64) -> f64 {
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
