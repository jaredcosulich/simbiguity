//! 2-wide `F64x2` SIMD neo-Hookean XPBD constraint projection kernel.
//!
//! Tetrahedra inside the same graph-colour batch are mutually vertex-disjoint,
//! so projecting consecutive pairs side by side in `F64x2` lanes produces
//! bit-identical results to sequential [`super::kernel::project_neo_hookean_tet`]
//! calls on every target (x86_64 SSE2, aarch64 NEON, and wasm32 SIMD).

use simbiguity_math::simd::Mask64x2;
use simbiguity_math::vec::Vec3;
use simbiguity_math::F64x2;

use super::color_batches::{unpack_mat3, TetPair};
use super::kernel::project_neo_hookean_tet;
use crate::vec_inline::Vec3x2;

/// IEEE-754 correctly rounded 2-lane `f64` square root.
///
/// Uses WebAssembly's native `f64.sqrt` on scalar `wasm32` (`-simd128` + `std`)
/// to match [`crate::xpbd::cloth_sqrt`] without invoking software sqrt.
#[inline(always)]
fn sqrt_x2(v: F64x2) -> F64x2 {
    #[cfg(all(
        target_arch = "wasm32",
        not(target_feature = "simd128"),
        feature = "std"
    ))]
    {
        let [a, b] = v.to_array();
        F64x2::new(a.sqrt(), b.sqrt())
    }
    #[cfg(not(all(
        target_arch = "wasm32",
        not(target_feature = "simd128"),
        feature = "std"
    )))]
    {
        v.sqrt()
    }
}

/// Converts 2-lane stress columns `(p0, p1, p2) = ∂C/∂F` into vertex gradients
/// via `P · Qᵀ` in exact scalar evaluation order.
#[inline(always)]
fn tet_gradients_x2(
    p0: Vec3x2,
    p1: Vec3x2,
    p2: Vec3x2,
    q: &[F64x2; 9],
) -> (Vec3x2, Vec3x2, Vec3x2, Vec3x2) {
    let g1 = p0.scale(q[0]).add(p1.scale(q[3])).add(p2.scale(q[6]));
    let g2 = p0.scale(q[1]).add(p1.scale(q[4])).add(p2.scale(q[7]));
    let g3 = p0.scale(q[2]).add(p1.scale(q[5])).add(p2.scale(q[8]));
    (g1.add(g2).add(g3).neg(), g1, g2, g3)
}

/// Scatters updated 2-lane vertex positions back into `positions`, honouring
/// the active-lane mask `ok`.
#[cfg_attr(target_arch = "wasm32", inline(never))]
#[cfg_attr(not(target_arch = "wasm32"), inline(always))]
fn scatter_tet_pair(
    ok: Mask64x2,
    np: &[Vec3x2; 4],
    t0: &[u32; 4],
    t1: &[u32; 4],
    positions: &mut [Vec3],
) {
    if ok.all() {
        for k in 0..4 {
            let (a, b) = np[k].unpack();
            positions[t0[k] as usize] = a;
            positions[t1[k] as usize] = b;
        }
    } else {
        let [ok0, ok1] = ok.to_bools();
        if ok0 {
            for k in 0..4 {
                positions[t0[k] as usize] = np[k].lane(0);
            }
        }
        if ok1 {
            for k in 0..4 {
                positions[t1[k] as usize] = np[k].lane(1);
            }
        }
    }
}

/// Applies a single-constraint 2-lane XPBD position update (e.g. hydrostatic-only
/// in freefall or deviatoric-only when `ν = 0`).
#[cfg_attr(target_arch = "wasm32", inline(never))]
#[cfg_attr(not(target_arch = "wasm32"), inline(always))]
#[allow(clippy::too_many_arguments)]
fn apply_single_constraint_x2<const USE_LAMBDA: bool>(
    c: F64x2,
    alpha: F64x2,
    g: &(Vec3x2, Vec3x2, Vec3x2, Vec3x2),
    w: &[F64x2; 4],
    t0: &[u32; 4],
    t1: &[u32; 4],
    p: &[Vec3x2; 4],
    positions: &mut [Vec3],
    lambda: &mut F64x2,
) {
    let denom = (((w[0] * g.0.len_sq() + w[1] * g.1.len_sq()) + w[2] * g.2.len_sq())
        + w[3] * g.3.len_sq())
        + alpha;
    let ok = denom.gt(F64x2::splat(1e-30));
    if !ok.any() {
        return;
    }
    let rhs = if USE_LAMBDA { -c - alpha * *lambda } else { -c };
    let dl = rhs / denom;
    let np = [
        p[0].add(g.0.scale(dl * w[0])),
        p[1].add(g.1.scale(dl * w[1])),
        p[2].add(g.2.scale(dl * w[2])),
        p[3].add(g.3.scale(dl * w[3])),
    ];
    if USE_LAMBDA {
        *lambda = if ok.all() {
            *lambda + dl
        } else {
            F64x2::select(ok, *lambda + dl, *lambda)
        };
    }
    scatter_tet_pair(ok, &np, t0, t1, positions);
}

/// Solves the coupled 2×2 deviatoric + hydrostatic XPBD system in `F64x2` lanes
/// when both tetrahedra have `C_D > 1e-12` and `has_hyd` is true.
#[cfg_attr(target_arch = "wasm32", inline(never))]
#[cfg_attr(not(target_arch = "wasm32"), inline(always))]
#[allow(clippy::too_many_arguments)]
fn apply_coupled_constraint_x2<const USE_LAMBDA: bool>(
    pair: &TetPair,
    f: &[Vec3x2; 3],
    ph: &[Vec3x2; 3],
    j: F64x2,
    c_d: F64x2,
    w: &[F64x2; 4],
    p: &[Vec3x2; 4],
    positions: &mut [Vec3],
    lambda_dev: &mut F64x2,
    lambda_hyd: &mut F64x2,
) {
    let zero = F64x2::splat(0.0);
    let one = F64x2::splat(1.0);
    let inv_cd = one / c_d;
    let jm2 = j - F64x2::splat(2.0);
    let pd0 = f[0].add(ph[0].scale(jm2)).scale(inv_cd);
    let pd1 = f[1].add(ph[1].scale(jm2)).scale(inv_cd);
    let pd2 = f[2].add(ph[2].scale(jm2)).scale(inv_cd);
    let (gd0, gd1, gd2, gd3) = tet_gradients_x2(pd0, pd1, pd2, &pair.q);
    let (gh0, gh1, gh2, gh3) = tet_gradients_x2(ph[0], ph[1], ph[2], &pair.q);

    let c_h = j - one;
    let a_dd = (((w[0] * gd0.len_sq() + w[1] * gd1.len_sq()) + w[2] * gd2.len_sq())
        + w[3] * gd3.len_sq())
        + pair.alpha_d;
    let a_hh = (((w[0] * gh0.len_sq() + w[1] * gh1.len_sq()) + w[2] * gh2.len_sq())
        + w[3] * gh3.len_sq())
        + pair.alpha_h;
    let a_dh = ((w[0] * gd0.dot_zero(gh0, zero) + w[1] * gd1.dot_zero(gh1, zero))
        + w[2] * gd2.dot_zero(gh2, zero))
        + w[3] * gd3.dot_zero(gh3, zero);
    let r_d = if USE_LAMBDA {
        -c_d - pair.alpha_d * *lambda_dev
    } else {
        -c_d
    };
    let r_h = if USE_LAMBDA {
        -c_h - pair.alpha_h * *lambda_hyd
    } else {
        -c_h
    };
    let det = a_dd * a_hh - a_dh * a_dh;
    let det_ok = det.abs().gt(F64x2::splat(1e-30));
    if !det_ok.any() {
        return;
    }
    let inv_det = one / det;
    let dl_d = (a_hh * r_d - a_dh * r_h) * inv_det;
    let dl_h = (a_dd * r_h - a_dh * r_d) * inv_det;

    let np = [
        p[0].add(gd0.scale(dl_d).add(gh0.scale(dl_h)).scale(w[0])),
        p[1].add(gd1.scale(dl_d).add(gh1.scale(dl_h)).scale(w[1])),
        p[2].add(gd2.scale(dl_d).add(gh2.scale(dl_h)).scale(w[2])),
        p[3].add(gd3.scale(dl_d).add(gh3.scale(dl_h)).scale(w[3])),
    ];
    if USE_LAMBDA {
        if det_ok.all() {
            *lambda_dev += dl_d;
            *lambda_hyd += dl_h;
        } else {
            *lambda_dev = F64x2::select(det_ok, *lambda_dev + dl_d, *lambda_dev);
            *lambda_hyd = F64x2::select(det_ok, *lambda_hyd + dl_h, *lambda_hyd);
        }
    }
    scatter_tet_pair(det_ok, &np, &pair.t0, &pair.t1, positions);
}

/// Scalar lane-by-lane fallback for rare mixed-branch pairs (e.g. one pinned
/// tet paired with a free tet, or one rest tet paired with a deformed tet).
#[cold]
#[inline(never)]
fn project_pair_scalar_fallback<const USE_LAMBDA: bool>(
    pair: &TetPair,
    has_hyd: bool,
    positions: &mut [Vec3],
    inv_mass: &[f64],
    lambda_dev: &mut F64x2,
    lambda_hyd: &mut F64x2,
) {
    let [mut ld0, mut ld1] = if USE_LAMBDA {
        lambda_dev.to_array()
    } else {
        [0.0, 0.0]
    };
    let [mut lh0, mut lh1] = if USE_LAMBDA {
        lambda_hyd.to_array()
    } else {
        [0.0, 0.0]
    };
    project_neo_hookean_tet(
        pair.t0,
        &unpack_mat3(&pair.q, 0),
        pair.alpha_d.lane(0),
        pair.alpha_h.lane(0),
        has_hyd,
        positions,
        inv_mass,
        &mut ld0,
        &mut lh0,
    );
    project_neo_hookean_tet(
        pair.t1,
        &unpack_mat3(&pair.q, 1),
        pair.alpha_d.lane(1),
        pair.alpha_h.lane(1),
        has_hyd,
        positions,
        inv_mass,
        &mut ld1,
        &mut lh1,
    );
    if USE_LAMBDA {
        *lambda_dev = F64x2::new(ld0, ld1);
        *lambda_hyd = F64x2::new(lh0, lh1);
    }
}

/// Projects two vertex-disjoint tetrahedra simultaneously in `F64x2` lanes,
/// bit-identical to two sequential [`project_neo_hookean_tet`] calls.
#[cfg_attr(target_arch = "wasm32", inline(never))]
#[cfg_attr(not(target_arch = "wasm32"), inline)]
pub(crate) fn project_neo_hookean_pair<const USE_LAMBDA: bool>(
    pair: &TetPair,
    has_hyd: bool,
    positions: &mut [Vec3],
    inv_mass: &[f64],
    lambda_dev: &mut F64x2,
    lambda_hyd: &mut F64x2,
) {
    let a0 = pair.t0[0] as usize;
    let a1 = pair.t0[1] as usize;
    let a2 = pair.t0[2] as usize;
    let a3 = pair.t0[3] as usize;
    let b0 = pair.t1[0] as usize;
    let b1 = pair.t1[1] as usize;
    let b2 = pair.t1[2] as usize;
    let b3 = pair.t1[3] as usize;

    let w = [
        F64x2::new(inv_mass[a0], inv_mass[b0]),
        F64x2::new(inv_mass[a1], inv_mass[b1]),
        F64x2::new(inv_mass[a2], inv_mass[b2]),
        F64x2::new(inv_mass[a3], inv_mass[b3]),
    ];
    let zero = F64x2::splat(0.0);
    let w_active = (((w[0] + w[1]) + w[2]) + w[3]).gt(zero);
    if !w_active.any() {
        return;
    }
    if !w_active.all() {
        project_pair_scalar_fallback::<USE_LAMBDA>(
            pair, has_hyd, positions, inv_mass, lambda_dev, lambda_hyd,
        );
        return;
    }

    let p = [
        Vec3x2::new(positions[a0], positions[b0]),
        Vec3x2::new(positions[a1], positions[b1]),
        Vec3x2::new(positions[a2], positions[b2]),
        Vec3x2::new(positions[a3], positions[b3]),
    ];

    let ds0 = p[1].sub(p[0]);
    let ds1 = p[2].sub(p[0]);
    let ds2 = p[3].sub(p[0]);
    let q = &pair.q;

    let f = [
        ds0.scale(q[0]).add(ds1.scale(q[1])).add(ds2.scale(q[2])),
        ds0.scale(q[3]).add(ds1.scale(q[4])).add(ds2.scale(q[5])),
        ds0.scale(q[6]).add(ds1.scale(q[7])).add(ds2.scale(q[8])),
    ];
    let ph = [f[1].cross(f[2]), f[2].cross(f[0]), f[0].cross(f[1])];
    let j = f[0].dot_zero(ph[0], zero);

    let frob = (f[0].len_sq() + f[1].len_sq()) + f[2].len_sq();
    let phi_d = ((frob + j * j) - F64x2::splat(4.0) * j).max(zero);
    let c_d = sqrt_x2(phi_d);
    let has_dev = c_d.gt(F64x2::splat(1e-12));

    if has_hyd {
        if has_dev.all() {
            apply_coupled_constraint_x2::<USE_LAMBDA>(
                pair, &f, &ph, j, c_d, &w, &p, positions, lambda_dev, lambda_hyd,
            );
        } else if !has_dev.any() {
            let c_h = j - F64x2::splat(1.0);
            let gh = tet_gradients_x2(ph[0], ph[1], ph[2], q);
            apply_single_constraint_x2::<USE_LAMBDA>(
                c_h,
                pair.alpha_h,
                &gh,
                &w,
                &pair.t0,
                &pair.t1,
                &p,
                positions,
                lambda_hyd,
            );
        } else {
            project_pair_scalar_fallback::<USE_LAMBDA>(
                pair, has_hyd, positions, inv_mass, lambda_dev, lambda_hyd,
            );
        }
    } else if has_dev.all() {
        let inv_cd = F64x2::splat(1.0) / c_d;
        let jm2 = j - F64x2::splat(2.0);
        let pd0 = f[0].add(ph[0].scale(jm2)).scale(inv_cd);
        let pd1 = f[1].add(ph[1].scale(jm2)).scale(inv_cd);
        let pd2 = f[2].add(ph[2].scale(jm2)).scale(inv_cd);
        let gd = tet_gradients_x2(pd0, pd1, pd2, q);
        apply_single_constraint_x2::<USE_LAMBDA>(
            c_d,
            pair.alpha_d,
            &gd,
            &w,
            &pair.t0,
            &pair.t1,
            &p,
            positions,
            lambda_dev,
        );
    } else if has_dev.any() {
        project_pair_scalar_fallback::<USE_LAMBDA>(
            pair, has_hyd, positions, inv_mass, lambda_dev, lambda_hyd,
        );
    }
}
