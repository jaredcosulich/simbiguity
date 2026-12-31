//! Von Mises plastic yield and volume-preserving rest-shape flow for
//! tetrahedral soft bodies (Müller & Gross 2004; O'Brien et al. 2002).

use simbiguity_math::float::{exp, ln};
use simbiguity_math::vec::Vec3;

use super::kernel::symmetric_eigen_3x3;
use super::mat3::Mat3;
use super::TetSolveData;
use crate::xpbd::cloth_sqrt;

/// √6, used in the von Mises equivalent stress `σ_vm = √6 · μ · ‖e_dev‖`.
const SQRT_6: f64 = 2.449_489_742_783_178;
/// √(2/3), converting deviatoric strain norm to uniaxial equivalent plastic strain.
const SQRT_2_3: f64 = 0.816_496_580_927_726;

/// Evaluates von Mises stress per tetrahedron and flows excess deviatoric
/// strain permanently into `tet.q` (`Q ← Q · ΔF_p⁻¹`). Returns `true` if any
/// tetrahedron's rest-shape matrix `Q` changed.
pub(crate) fn apply_plasticity(
    tet_cache: &mut [TetSolveData],
    positions: &[Vec3],
    plastic_strains: &mut [f64],
    max_p: f64,
    mu: f64,
    sigma_y: f64,
) -> bool {
    let mut yielded = false;
    let yield_dev_strain = sigma_y / (SQRT_6 * mu);
    // Conservative rotation-invariant pre-check on ||dev(C_e)||² before running 3×3 Jacobi.
    // For C_e = F_eᵀ F_e, ||dev(C_e)|| ≈ 2 ||e_dev|| near identity; a 0.25 factor keeps
    // a wide safety margin even under large compressive strains.
    let fast_thresh_sq = (0.25 * yield_dev_strain) * (0.25 * yield_dev_strain);
    for tet in tet_cache {
        let ti = tet.orig_idx as usize;
        let remaining = (max_p - plastic_strains[ti]).max(0.0);
        if remaining <= 0.0 {
            continue;
        }
        let t = tet.t;
        let p0 = positions[t[0] as usize];
        let ds = Mat3::from_cols(
            positions[t[1] as usize] - p0,
            positions[t[2] as usize] - p0,
            positions[t[3] as usize] - p0,
        );
        let q = tet.q;
        let f_e = ds.mul(q);
        let c_e = f_e.transpose_self_mul();
        let mean_c = (c_e[0] + c_e[1] + c_e[2]) / 3.0;
        let dc0 = c_e[0] - mean_c;
        let dc1 = c_e[1] - mean_c;
        let dc2 = c_e[2] - mean_c;
        let dev_c_sq = dc0 * dc0
            + dc1 * dc1
            + dc2 * dc2
            + 2.0 * (c_e[3] * c_e[3] + c_e[4] * c_e[4] + c_e[5] * c_e[5]);
        if dev_c_sq < fast_thresh_sq && mean_c > 0.5 {
            continue;
        }
        let (eigs, v) = symmetric_eigen_3x3(c_e);
        let e = [
            0.5 * ln(eigs[0].max(1e-12)),
            0.5 * ln(eigs[1].max(1e-12)),
            0.5 * ln(eigs[2].max(1e-12)),
        ];
        let e_mean = (e[0] + e[1] + e[2]) / 3.0;
        let ed = [e[0] - e_mean, e[1] - e_mean, e[2] - e_mean];
        let ed_norm = cloth_sqrt(ed[0] * ed[0] + ed[1] * ed[1] + ed[2] * ed[2]);
        let sigma_vm = SQRT_6 * mu * ed_norm;
        if sigma_vm <= sigma_y || ed_norm <= 1e-15 {
            continue;
        }
        let flow_frac = 1.0 - sigma_y / sigma_vm;
        let d_eq = SQRT_2_3 * flow_frac * ed_norm;
        let ratio = if d_eq > remaining {
            remaining / d_eq
        } else {
            1.0
        };
        let actual = flow_frac * ratio;
        plastic_strains[ti] += d_eq * ratio;

        let inv_d = [
            exp(-actual * ed[0]),
            exp(-actual * ed[1]),
            exp(-actual * ed[2]),
        ];
        tet.q = q.mul(plastic_flow_inv(v, inv_d));
        yielded = true;
    }
    yielded
}

/// Computes the volume-preserving inverse plastic increment `ΔF_p⁻¹ = V · diag(inv_d) · Vᵀ`.
#[inline(always)]
fn plastic_flow_inv(v: Mat3, inv_d: [f64; 3]) -> Mat3 {
    let v_scaled = Mat3::from_cols(v.c0 * inv_d[0], v.c1 * inv_d[1], v.c2 * inv_d[2]);
    Mat3::from_cols(
        v_scaled.c0 * v.c0.x + v_scaled.c1 * v.c1.x + v_scaled.c2 * v.c2.x,
        v_scaled.c0 * v.c0.y + v_scaled.c1 * v.c1.y + v_scaled.c2 * v.c2.y,
        v_scaled.c0 * v.c0.z + v_scaled.c1 * v.c1.z + v_scaled.c2 * v.c2.z,
    )
}

#[cfg(test)]
mod tests {
    use super::plastic_flow_inv;
    use crate::softbody::mat3::Mat3;
    use simbiguity_math::vec::Vec3;

    /// Verifies `plastic_flow_inv` preserves determinant 1 for isochoric principal stretches.
    #[test]
    fn plastic_flow_inv_is_volume_preserving() {
        let s = core::f64::consts::FRAC_1_SQRT_2;
        let rot = Mat3::from_cols(
            Vec3::new(s, s, 0.0),
            Vec3::new(-s, s, 0.0),
            Vec3::new(0.0, 0.0, 1.0),
        );
        let df_inv = plastic_flow_inv(rot, [1.25, 0.8, 1.0]);
        assert!((df_inv.det() - 1.0).abs() < 1e-12);
    }
}
