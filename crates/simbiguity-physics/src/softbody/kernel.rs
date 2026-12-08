//! Pure 3×3 matrix algebra, graph colouring, cyclic Jacobi eigensolver and
//! zero-at-rest stable neo-Hookean XPBD constraint projection.

use alloc::vec;
use alloc::vec::Vec;

use simbiguity_math::float::{abs, sqrt};
use simbiguity_math::vec::Vec3;

/// A 3×3 matrix stored by its three column vectors `[c0, c1, c2]`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Mat3 {
    pub(crate) c0: Vec3,
    pub(crate) c1: Vec3,
    pub(crate) c2: Vec3,
}

impl Mat3 {
    #[inline]
    pub(crate) const fn from_cols(c0: Vec3, c1: Vec3, c2: Vec3) -> Self {
        Self { c0, c1, c2 }
    }

    #[inline]
    pub(crate) fn det(self) -> f64 {
        self.c0.dot(self.c1.cross(self.c2))
    }

    #[inline]
    pub(crate) fn inverse(self) -> Option<Self> {
        let r0 = self.c1.cross(self.c2);
        let r1 = self.c2.cross(self.c0);
        let r2 = self.c0.cross(self.c1);
        let d = self.c0.dot(r0);
        if !d.is_finite() || abs(d) <= 1e-24 {
            return None;
        }
        let inv = 1.0 / d;
        Some(Self {
            c0: Vec3::new(r0.x * inv, r1.x * inv, r2.x * inv),
            c1: Vec3::new(r0.y * inv, r1.y * inv, r2.y * inv),
            c2: Vec3::new(r0.z * inv, r1.z * inv, r2.z * inv),
        })
    }

    #[inline]
    pub(crate) fn mul_vec(self, v: Vec3) -> Vec3 {
        self.c0 * v.x + self.c1 * v.y + self.c2 * v.z
    }

    #[inline]
    pub(crate) fn mul(self, rhs: Self) -> Self {
        Self {
            c0: self.mul_vec(rhs.c0),
            c1: self.mul_vec(rhs.c1),
            c2: self.mul_vec(rhs.c2),
        }
    }

    #[inline]
    pub(crate) fn frobenius_sq(self) -> f64 {
        self.c0.length_squared() + self.c1.length_squared() + self.c2.length_squared()
    }

    /// Computes symmetric `selfᵀ · self` as `[s00, s11, s22, s01, s02, s12]`.
    #[inline]
    pub(crate) fn transpose_self_mul(self) -> [f64; 6] {
        [
            self.c0.dot(self.c0),
            self.c1.dot(self.c1),
            self.c2.dot(self.c2),
            self.c0.dot(self.c1),
            self.c0.dot(self.c2),
            self.c1.dot(self.c2),
        ]
    }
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
    q: Mat3,
    vol: f64,
    mu: f64,
    lam: f64,
    inv_h2: f64,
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
    let ds = Mat3::from_cols(positions[i1] - p0, positions[i2] - p0, positions[i3] - p0);
    let f = ds.mul(q);

    // Cofactor matrix P_H = ∂J/∂F = [f1×f2, f2×f0, f0×f1] and J = det(F).
    let ph0 = f.c1.cross(f.c2);
    let ph1 = f.c2.cross(f.c0);
    let ph2 = f.c0.cross(f.c1);
    let j = f.c0.dot(ph0);

    // Zero-at-rest deviatoric constraint C_D = √(‖F‖_F² + J² − 4J).
    let phi_d = (f.frobenius_sq() + j * j - 4.0 * j).max(0.0);
    let c_d = sqrt(phi_d);
    let has_dev = c_d > 1e-12;
    let (gd0, gd1, gd2, gd3) = if has_dev {
        let inv_cd = 1.0 / c_d;
        let jm2 = j - 2.0;
        let pd0 = (f.c0 + ph0 * jm2) * inv_cd;
        let pd1 = (f.c1 + ph1 * jm2) * inv_cd;
        let pd2 = (f.c2 + ph2 * jm2) * inv_cd;
        let g1 = pd0 * q.c0.x + pd1 * q.c1.x + pd2 * q.c2.x;
        let g2 = pd0 * q.c0.y + pd1 * q.c1.y + pd2 * q.c2.y;
        let g3 = pd0 * q.c0.z + pd1 * q.c1.z + pd2 * q.c2.z;
        (-(g1 + g2 + g3), g1, g2, g3)
    } else {
        (Vec3::ZERO, Vec3::ZERO, Vec3::ZERO, Vec3::ZERO)
    };

    // Zero-at-rest hydrostatic constraint C_H = J − 1.
    let c_h = j - 1.0;
    let has_hyd = lam > 0.0;
    let (gh0, gh1, gh2, gh3) = if has_hyd {
        let g1 = ph0 * q.c0.x + ph1 * q.c1.x + ph2 * q.c2.x;
        let g2 = ph0 * q.c0.y + ph1 * q.c1.y + ph2 * q.c2.y;
        let g3 = ph0 * q.c0.z + ph1 * q.c1.z + ph2 * q.c2.z;
        (-(g1 + g2 + g3), g1, g2, g3)
    } else {
        (Vec3::ZERO, Vec3::ZERO, Vec3::ZERO, Vec3::ZERO)
    };

    if has_dev && has_hyd {
        let alpha_d = inv_h2 / (mu * vol);
        let alpha_h = inv_h2 / (lam * vol);
        let a_dd = w0 * gd0.length_squared()
            + w1 * gd1.length_squared()
            + w2 * gd2.length_squared()
            + w3 * gd3.length_squared()
            + alpha_d;
        let a_hh = w0 * gh0.length_squared()
            + w1 * gh1.length_squared()
            + w2 * gh2.length_squared()
            + w3 * gh3.length_squared()
            + alpha_h;
        let a_dh = w0 * gd0.dot(gh0) + w1 * gd1.dot(gh1) + w2 * gd2.dot(gh2) + w3 * gd3.dot(gh3);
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
        positions[i0] += (gd0 * dl_d + gh0 * dl_h) * w0;
        positions[i1] += (gd1 * dl_d + gh1 * dl_h) * w1;
        positions[i2] += (gd2 * dl_d + gh2 * dl_h) * w2;
        positions[i3] += (gd3 * dl_d + gh3 * dl_h) * w3;
    } else if has_dev {
        let alpha_d = inv_h2 / (mu * vol);
        let denom = w0 * gd0.length_squared()
            + w1 * gd1.length_squared()
            + w2 * gd2.length_squared()
            + w3 * gd3.length_squared()
            + alpha_d;
        if denom <= 1e-30 {
            return;
        }
        let dl_d = (-c_d - alpha_d * *lambda_dev) / denom;
        *lambda_dev += dl_d;
        positions[i0] += gd0 * (dl_d * w0);
        positions[i1] += gd1 * (dl_d * w1);
        positions[i2] += gd2 * (dl_d * w2);
        positions[i3] += gd3 * (dl_d * w3);
    } else if has_hyd {
        let alpha_h = inv_h2 / (lam * vol);
        let denom = w0 * gh0.length_squared()
            + w1 * gh1.length_squared()
            + w2 * gh2.length_squared()
            + w3 * gh3.length_squared()
            + alpha_h;
        if denom <= 1e-30 {
            return;
        }
        let dl_h = (-c_h - alpha_h * *lambda_hyd) / denom;
        *lambda_hyd += dl_h;
        positions[i0] += gh0 * (dl_h * w0);
        positions[i1] += gh1 * (dl_h * w1);
        positions[i2] += gh2 * (dl_h * w2);
        positions[i3] += gh3 * (dl_h * w3);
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
                1.0 / (tau + sqrt(1.0 + tau * tau))
            } else {
                -1.0 / (-tau + sqrt(1.0 + tau * tau))
            };
            let c = 1.0 / sqrt(1.0 + t * t);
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
