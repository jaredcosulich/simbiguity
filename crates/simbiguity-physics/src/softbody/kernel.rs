//! Graph colouring, cyclic Jacobi eigensolver and zero-at-rest stable
//! neo-Hookean XPBD constraint projection.

use alloc::vec;
use alloc::vec::Vec;

use simbiguity_math::float::abs;
use simbiguity_math::vec::Vec3;

use super::mat3::Mat3;
use crate::vec_inline::{add, cross, dot, scale, sub};
use crate::xpbd::cloth_sqrt;

/// Converts stress columns `(p0, p1, p2) = ∂C/∂F` into the four vertex
/// gradients `∇_{x₀..x₃} C` via `P · Qᵀ`.
#[inline(always)]
fn tet_gradients(p0: Vec3, p1: Vec3, p2: Vec3, q: &Mat3) -> (Vec3, Vec3, Vec3, Vec3) {
    let g1 = add(add(scale(p0, q.c0.x), scale(p1, q.c1.x)), scale(p2, q.c2.x));
    let g2 = add(add(scale(p0, q.c0.y), scale(p1, q.c1.y)), scale(p2, q.c2.y));
    let g3 = add(add(scale(p0, q.c0.z), scale(p1, q.c1.z)), scale(p2, q.c2.z));
    let sum = add(add(g1, g2), g3);
    (Vec3::new(-sum.x, -sum.y, -sum.z), g1, g2, g3)
}

/// Applies a single-constraint XPBD position update for one tetrahedron.
#[inline(always)]
#[allow(clippy::too_many_arguments)]
fn apply_single_constraint(
    c: f64,
    alpha: f64,
    g: (Vec3, Vec3, Vec3, Vec3),
    w: [f64; 4],
    idx: [usize; 4],
    p: [Vec3; 4],
    positions: &mut [Vec3],
    lambda: &mut f64,
) {
    let denom = w[0] * dot(g.0, g.0)
        + w[1] * dot(g.1, g.1)
        + w[2] * dot(g.2, g.2)
        + w[3] * dot(g.3, g.3)
        + alpha;
    if denom <= 1e-30 {
        return;
    }
    let dl = (-c - alpha * *lambda) / denom;
    *lambda += dl;
    positions[idx[0]] = add(p[0], scale(g.0, dl * w[0]));
    positions[idx[1]] = add(p[1], scale(g.1, dl * w[1]));
    positions[idx[2]] = add(p[2], scale(g.2, dl * w[2]));
    positions[idx[3]] = add(p[3], scale(g.3, dl * w[3]));
}

/// Zero-at-rest coupled XPBD projection of the stable neo-Hookean deviatoric
/// (`C_D = √(‖F‖_F² + J² − 4J)`) and hydrostatic (`C_H = J − 1`) constraints.
///
/// The combined energy `½ μ C_D² + ½ λ C_H²` is algebraically identical to
/// Smith et al. (2018) / Macklin & Müller (2021) stable neo-Hookean energy,
/// while vanishing identically at every rigid rotation (`C_D = C_H = 0`) so
/// arbitrarily stiff metals (`E ~ 200 GPa`, `α → 0`) remain unconditionally
/// stable without pre-stress cancellation blow-ups.
#[allow(clippy::too_many_arguments)]
pub(crate) fn project_neo_hookean_tet(
    t: [u32; 4],
    q: &Mat3,
    alpha_d: f64,
    alpha_h: f64,
    has_hyd: bool,
    positions: &mut [Vec3],
    inv_mass: &[f64],
    lambda_dev: &mut f64,
    lambda_hyd: &mut f64,
) {
    let i0 = t[0] as usize;
    let i1 = t[1] as usize;
    let i2 = t[2] as usize;
    let i3 = t[3] as usize;
    let w0 = inv_mass[i0];
    let w1 = inv_mass[i1];
    let w2 = inv_mass[i2];
    let w3 = inv_mass[i3];
    if w0 + w1 + w2 + w3 <= 0.0 {
        return;
    }

    let p0 = positions[i0];
    let p1 = positions[i1];
    let p2 = positions[i2];
    let p3 = positions[i3];
    let ds = Mat3::from_cols(sub(p1, p0), sub(p2, p0), sub(p3, p0));
    let f = ds.mul(*q);

    // Cofactor matrix P_H = ∂J/∂F = [f1×f2, f2×f0, f0×f1] and J = det(F).
    let ph0 = cross(f.c1, f.c2);
    let ph1 = cross(f.c2, f.c0);
    let ph2 = cross(f.c0, f.c1);
    let j = dot(f.c0, ph0);

    // Zero-at-rest deviatoric constraint C_D = √(‖F‖_F² + J² − 4J).
    let phi_d = (f.frobenius_sq() + j * j - 4.0 * j).max(0.0);
    let c_d = cloth_sqrt(phi_d);
    let has_dev = c_d > 1e-12;
    let gd = if has_dev {
        let inv_cd = 1.0 / c_d;
        let jm2 = j - 2.0;
        let pd0 = scale(add(f.c0, scale(ph0, jm2)), inv_cd);
        let pd1 = scale(add(f.c1, scale(ph1, jm2)), inv_cd);
        let pd2 = scale(add(f.c2, scale(ph2, jm2)), inv_cd);
        tet_gradients(pd0, pd1, pd2, q)
    } else {
        (Vec3::ZERO, Vec3::ZERO, Vec3::ZERO, Vec3::ZERO)
    };

    // Zero-at-rest hydrostatic constraint C_H = J − 1.
    let c_h = j - 1.0;
    let gh = if has_hyd {
        tet_gradients(ph0, ph1, ph2, q)
    } else {
        (Vec3::ZERO, Vec3::ZERO, Vec3::ZERO, Vec3::ZERO)
    };

    if has_dev && has_hyd {
        let (gd0, gd1, gd2, gd3) = gd;
        let (gh0, gh1, gh2, gh3) = gh;
        let a_dd = w0 * dot(gd0, gd0)
            + w1 * dot(gd1, gd1)
            + w2 * dot(gd2, gd2)
            + w3 * dot(gd3, gd3)
            + alpha_d;
        let a_hh = w0 * dot(gh0, gh0)
            + w1 * dot(gh1, gh1)
            + w2 * dot(gh2, gh2)
            + w3 * dot(gh3, gh3)
            + alpha_h;
        let a_dh =
            w0 * dot(gd0, gh0) + w1 * dot(gd1, gh1) + w2 * dot(gd2, gh2) + w3 * dot(gd3, gh3);
        let r_d = -c_d - alpha_d * *lambda_dev;
        let r_h = -c_h - alpha_h * *lambda_hyd;
        let det = a_dd * a_hh - a_dh * a_dh;
        if abs(det) <= 1e-30 {
            return;
        }
        let inv_det = 1.0 / det;
        let dl_d = (a_hh * r_d - a_dh * r_h) * inv_det;
        let dl_h = (a_dd * r_h - a_dh * r_d) * inv_det;
        *lambda_dev += dl_d;
        *lambda_hyd += dl_h;
        positions[i0] = add(p0, scale(add(scale(gd0, dl_d), scale(gh0, dl_h)), w0));
        positions[i1] = add(p1, scale(add(scale(gd1, dl_d), scale(gh1, dl_h)), w1));
        positions[i2] = add(p2, scale(add(scale(gd2, dl_d), scale(gh2, dl_h)), w2));
        positions[i3] = add(p3, scale(add(scale(gd3, dl_d), scale(gh3, dl_h)), w3));
    } else if has_dev {
        apply_single_constraint(
            c_d,
            alpha_d,
            gd,
            [w0, w1, w2, w3],
            [i0, i1, i2, i3],
            [p0, p1, p2, p3],
            positions,
            lambda_dev,
        );
    } else if has_hyd {
        apply_single_constraint(
            c_h,
            alpha_h,
            gh,
            [w0, w1, w2, w3],
            [i0, i1, i2, i3],
            [p0, p1, p2, p3],
            positions,
            lambda_hyd,
        );
    }
}

/// Deterministic greedy graph colouring of tetrahedra so no two tets in the
/// same colour batch share a vertex.
pub(crate) fn graph_color_tets(n_verts: usize, tets: &[[u32; 4]]) -> (Vec<usize>, Vec<usize>) {
    let mut vert_colors: Vec<Vec<u16>> = vec![Vec::new(); n_verts];
    let mut tet_color = vec![0u16; tets.len()];
    let mut max_color = 0usize;

    for (ti, t) in tets.iter().enumerate() {
        let mut c = 0u16;
        loop {
            let used = t.iter().any(|&v| vert_colors[v as usize].contains(&c));
            if !used {
                break;
            }
            c += 1;
        }
        tet_color[ti] = c;
        if usize::from(c) + 1 > max_color {
            max_color = usize::from(c) + 1;
        }
        for &v in t {
            vert_colors[v as usize].push(c);
        }
    }

    let mut counts = vec![0usize; max_color];
    for &c in &tet_color {
        counts[usize::from(c)] += 1;
    }
    let mut offsets = Vec::with_capacity(max_color + 1);
    let mut running = 0usize;
    offsets.push(0);
    for &cnt in &counts {
        running += cnt;
        offsets.push(running);
    }

    let mut cursor = offsets[..max_color].to_vec();
    let mut order = vec![0usize; tets.len()];
    for (ti, &c) in tet_color.iter().enumerate() {
        let idx = usize::from(c);
        order[cursor[idx]] = ti;
        cursor[idx] += 1;
    }

    (order, offsets)
}

/// Cyclic Jacobi eigendecomposition of a 3×3 symmetric matrix given as
/// `[s00, s11, s22, s01, s02, s12]`. Returns `(eigenvalues, V)` such that
/// `S = V · diag(eigenvalues) · Vᵀ`.
pub(crate) fn symmetric_eigen_3x3(s: [f64; 6]) -> ([f64; 3], Mat3) {
    let mut a = [[s[0], s[3], s[4]], [s[3], s[1], s[5]], [s[4], s[5], s[2]]];
    let mut v = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];

    for _ in 0..16 {
        let off = abs(a[0][1]).max(abs(a[0][2])).max(abs(a[1][2]));
        if off <= 1e-14 {
            break;
        }
        for (p, q) in [(0, 1), (0, 2), (1, 2)] {
            let apq = a[p][q];
            if abs(apq) <= 1e-15 {
                continue;
            }
            let tau = (a[q][q] - a[p][p]) / (2.0 * apq);
            let t = if tau >= 0.0 {
                1.0 / (tau + cloth_sqrt(1.0 + tau * tau))
            } else {
                -1.0 / (-tau + cloth_sqrt(1.0 + tau * tau))
            };
            let c = 1.0 / cloth_sqrt(1.0 + t * t);
            let sn = t * c;

            let app = a[p][p];
            let aqq = a[q][q];
            a[p][p] = app - t * apq;
            a[q][q] = aqq + t * apq;
            a[p][q] = 0.0;
            a[q][p] = 0.0;

            let r = 3 - p - q;
            let arp = a[r][p];
            let arq = a[r][q];
            a[r][p] = c * arp - sn * arq;
            a[p][r] = a[r][p];
            a[r][q] = sn * arp + c * arq;
            a[q][r] = a[r][q];

            for row in &mut v {
                let vp = row[p];
                let vq = row[q];
                row[p] = c * vp - sn * vq;
                row[q] = sn * vp + c * vq;
            }
        }
    }

    let vecs = Mat3::from_cols(
        Vec3::new(v[0][0], v[1][0], v[2][0]),
        Vec3::new(v[0][1], v[1][1], v[2][1]),
        Vec3::new(v[0][2], v[1][2], v[2][2]),
    );
    ([a[0][0], a[1][1], a[2][2]], vecs)
}
