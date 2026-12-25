//! Deterministic coarse-to-fine grid fitter for matching simbiguity's isotropic
//! GGX + Lambert [`Material`] to a `6 × 17 × 3` in-plane measured BRDF table.

use core::f64::consts::PI;

use simbiguity_math::{float, Vec3};
use simbiguity_render::brdf::{ggx_d, visibility, DIELECTRIC_F0, MIN_ROUGHNESS};
use simbiguity_render::scene::Material;

use crate::ground_truth::measured_brdf::{in_plane_dir, LOG_RMSE_EPS};
use crate::measured_brdf_data::{MEASURED_THETA_I_COUNT, MEASURED_THETA_O_COUNT};

/// Precomputed per-grid-point geometric scalars `(n·v, n·l, n·h, (1 − v·h)⁵)`
/// for fast, exact channel-separable GGX fitting.
struct GridGeom {
    n_dot_v: [[f64; MEASURED_THETA_O_COUNT]; MEASURED_THETA_I_COUNT],
    n_dot_l: [[f64; MEASURED_THETA_O_COUNT]; MEASURED_THETA_I_COUNT],
    n_dot_h: [[f64; MEASURED_THETA_O_COUNT]; MEASURED_THETA_I_COUNT],
    x5: [[f64; MEASURED_THETA_O_COUNT]; MEASURED_THETA_I_COUNT],
}

impl GridGeom {
    fn new(
        theta_i_deg: &[f64; MEASURED_THETA_I_COUNT],
        theta_o_deg: &[f64; MEASURED_THETA_O_COUNT],
    ) -> Self {
        let n = Vec3::Z;
        let v_dirs: [Vec3; MEASURED_THETA_O_COUNT] = theta_o_deg.map(in_plane_dir);
        let mut g = Self {
            n_dot_v: [[0.0; MEASURED_THETA_O_COUNT]; MEASURED_THETA_I_COUNT],
            n_dot_l: [[0.0; MEASURED_THETA_O_COUNT]; MEASURED_THETA_I_COUNT],
            n_dot_h: [[0.0; MEASURED_THETA_O_COUNT]; MEASURED_THETA_I_COUNT],
            x5: [[0.0; MEASURED_THETA_O_COUNT]; MEASURED_THETA_I_COUNT],
        };
        for (ii, &ti) in theta_i_deg.iter().enumerate() {
            let l = in_plane_dir(ti);
            let nl = n.dot(l).clamp(0.0, 1.0);
            for (io, &v) in v_dirs.iter().enumerate() {
                let nv = n.dot(v).clamp(0.0, 1.0);
                let (nh, vh) = match (v + l).normalize() {
                    Some(h) => (n.dot(h).clamp(0.0, 1.0), v.dot(h).clamp(0.0, 1.0)),
                    None => (0.0, 0.0),
                };
                let x = (1.0 - vh).clamp(0.0, 1.0);
                g.n_dot_v[ii][io] = nv;
                g.n_dot_l[ii][io] = nl;
                g.n_dot_h[ii][io] = nh;
                g.x5[ii][io] = x * x * x * x * x;
            }
        }
        g
    }
}

/// Evaluates channel `k`'s log-space sum of squared errors for a single scalar
/// base colour `c` given precomputed `dv` (`D * V`), `x5`, `metallic`, and
/// precomputed `target_ln[ii][io] = ln(meas[ii][io][k] + LOG_RMSE_EPS)`.
#[inline]
fn channel_sse(
    c: f64,
    metallic: f64,
    dv: &[[f64; MEASURED_THETA_O_COUNT]; MEASURED_THETA_I_COUNT],
    x5: &[[f64; MEASURED_THETA_O_COUNT]; MEASURED_THETA_I_COUNT],
    target_ln: &[[f64; MEASURED_THETA_O_COUNT]; MEASURED_THETA_I_COUNT],
) -> f64 {
    let f0 = DIELECTRIC_F0 * (1.0 - metallic) + c * metallic;
    let diffuse = c * (1.0 - metallic) / PI;
    let mut sse = 0.0_f64;
    for ii in 0..MEASURED_THETA_I_COUNT {
        for io in 0..MEASURED_THETA_O_COUNT {
            let f = f0 + (1.0 - f0) * x5[ii][io];
            let val = (1.0 - f) * diffuse + dv[ii][io] * f;
            let err = float::ln(val.max(0.0) + LOG_RMSE_EPS) - target_ln[ii][io];
            sse += err * err;
        }
    }
    sse
}

/// Deterministic coarse-to-fine 1D grid search for optimal channel base
/// colour `c ∈ [0.0, 1.0]`.
fn fit_channel_color(
    metallic: f64,
    dv: &[[f64; MEASURED_THETA_O_COUNT]; MEASURED_THETA_I_COUNT],
    x5: &[[f64; MEASURED_THETA_O_COUNT]; MEASURED_THETA_I_COUNT],
    target_ln: &[[f64; MEASURED_THETA_O_COUNT]; MEASURED_THETA_I_COUNT],
) -> (f64, f64) {
    let mut lo = 0.0_f64;
    let mut hi = 1.0_f64;
    let mut best_c = 0.5_f64;
    let mut best_sse = f64::INFINITY;
    for steps in [10usize, 10, 10, 10] {
        let step = (hi - lo) / steps as f64;
        for s in 0..=steps {
            let c = (lo + step * s as f64).clamp(0.0, 1.0);
            let sse = channel_sse(c, metallic, dv, x5, target_ln);
            if sse < best_sse {
                best_sse = sse;
                best_c = c;
            }
        }
        lo = (best_c - step).max(0.0);
        hi = (best_c + step).min(1.0);
    }
    (best_c, best_sse)
}

/// Evaluates optimal `[r, g, b]` and total log-space SSE for a candidate
/// `(roughness, metallic)` pair.
fn eval_rm_candidate(
    roughness: f64,
    metallic: f64,
    geom: &GridGeom,
    target_ln: &[[[f64; MEASURED_THETA_O_COUNT]; MEASURED_THETA_I_COUNT]; 3],
) -> ([f64; 3], f64) {
    let r = roughness.clamp(MIN_ROUGHNESS, 1.0);
    let a = r * r;
    let mut dv = [[0.0_f64; MEASURED_THETA_O_COUNT]; MEASURED_THETA_I_COUNT];
    for (ii, dv_row) in dv.iter_mut().enumerate() {
        for (io, dv_cell) in dv_row.iter_mut().enumerate() {
            let nv = geom.n_dot_v[ii][io];
            let nl = geom.n_dot_l[ii][io];
            let nh = geom.n_dot_h[ii][io];
            *dv_cell = if nv > 0.0 && nl > 0.0 {
                ggx_d(nh, a) * visibility(nv, nl, a)
            } else {
                0.0
            };
        }
    }
    let mut color = [0.0; 3];
    let mut total_sse = 0.0;
    for k in 0..3 {
        let (c, sse) = fit_channel_color(metallic, &dv, &geom.x5, &target_ln[k]);
        color[k] = c;
        total_sse += sse;
    }
    (color, total_sse)
}

/// Fits a PBR [`Material`] (`base_color`, `roughness`, `metallic`) to a measured
/// `6 × 17 × 3` in-plane BRDF table via a deterministic multi-level
/// coarse-to-fine grid search minimising log-space RMSE.
pub fn fit_ggx_material(
    theta_i_deg: &[f64; MEASURED_THETA_I_COUNT],
    theta_o_deg: &[f64; MEASURED_THETA_O_COUNT],
    rgb: &[[[f64; 3]; MEASURED_THETA_O_COUNT]; MEASURED_THETA_I_COUNT],
) -> Material {
    let geom = GridGeom::new(theta_i_deg, theta_o_deg);
    let mut target_ln = [[[0.0_f64; MEASURED_THETA_O_COUNT]; MEASURED_THETA_I_COUNT]; 3];
    for ii in 0..MEASURED_THETA_I_COUNT {
        for io in 0..MEASURED_THETA_O_COUNT {
            for k in 0..3 {
                target_ln[k][ii][io] = float::ln(rgb[ii][io][k].max(0.0) + LOG_RMSE_EPS);
            }
        }
    }

    let mut r_lo = MIN_ROUGHNESS;
    let mut r_hi = 1.0_f64;
    let mut m_lo = 0.0_f64;
    let mut m_hi = 1.0_f64;

    let mut best_r = 0.5_f64;
    let mut best_m = 0.0_f64;
    let mut best_color = [0.5_f64; 3];
    let mut best_sse = f64::INFINITY;

    for (r_steps, m_steps) in [(16usize, 10usize), (10, 8), (10, 8), (10, 8)] {
        let r_step = (r_hi - r_lo) / r_steps as f64;
        let m_step = (m_hi - m_lo) / m_steps as f64;
        for ri in 0..=r_steps {
            let r = (r_lo + r_step * ri as f64).clamp(MIN_ROUGHNESS, 1.0);
            for mi in 0..=m_steps {
                let m = (m_lo + m_step * mi as f64).clamp(0.0, 1.0);
                let (color, sse) = eval_rm_candidate(r, m, &geom, &target_ln);
                if sse < best_sse {
                    best_sse = sse;
                    best_r = r;
                    best_m = m;
                    best_color = color;
                }
            }
        }
        r_lo = (best_r - r_step).max(MIN_ROUGHNESS);
        r_hi = (best_r + r_step).min(1.0);
        m_lo = (best_m - m_step).max(0.0);
        m_hi = (best_m + m_step).min(1.0);
    }

    Material::pbr(
        [
            best_color[0] as f32,
            best_color[1] as f32,
            best_color[2] as f32,
        ],
        best_r as f32,
        best_m as f32,
    )
}
