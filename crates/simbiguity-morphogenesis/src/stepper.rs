//! Alternating-direction implicit (ADI) finite-difference SIMD stepping kernels
//! for flat periodic planes and conservative surfaces of revolution (cylinders
//! and tapering tails).
//!
//! Each step solves the delta-form factored implicit system
//! `(I - dt · D · L_x)(I - dt · D · L_y) Δc = dt · (R(u, v) - 2r c + D (L_x + L_y) c)`
//! in `O(W · H)` time via exact 1D Thomas and Sherman–Morrison cyclic-Thomas
//! sweeps, vectorized in 2-lane `F64x2` SIMD and bit-identical to the scalar
//! twin in [`crate::stepper_scalar`].

use alloc::vec;

use simbiguity_math::stencil::{for_each_zip2_stencil5_rows, Halo, HAS_HW_SIMD};
use simbiguity_math::F64x2;

use crate::domain::DomainKind;
#[cfg(not(target_arch = "wasm32"))]
use crate::models::Model;
use crate::pattern::Pattern;
use crate::tridiag::{sweep_plane_species, sweep_revolution_species};

#[cfg_attr(not(target_arch = "wasm32"), inline(always))]
#[allow(clippy::too_many_arguments)]
fn delta_rhs_plane_with_model<FR2, FR1>(
    u: &[f64],
    v: &[f64],
    u_rhs: &mut [f64],
    v_rhs: &mut [f64],
    w: usize,
    h: usize,
    dt: f64,
    dilution: f64,
    du_x: f64,
    du_y: f64,
    dv_x: f64,
    dv_y: f64,
    react_x2: FR2,
    react: FR1,
) where
    FR2: Fn(F64x2, F64x2) -> (F64x2, F64x2),
    FR1: Fn(f64, f64) -> (f64, f64),
{
    let dtv = F64x2::splat(dt);
    let dil_v = F64x2::splat(dilution);
    let two = F64x2::splat(2.0);
    let dux_v = F64x2::splat(du_x);
    let duy_v = F64x2::splat(du_y);
    let dvx_v = F64x2::splat(dv_x);
    let dvy_v = F64x2::splat(dv_y);

    for_each_zip2_stencil5_rows(
        u,
        v,
        u_rhs,
        v_rhs,
        w,
        h,
        Halo::PERIODIC,
        |[uc, ul, ur, uu, ud], [vc, vl, vr, vu, vd]| {
            let lap_u = dux_v * (ul + ur - two * uc) + duy_v * (uu + ud - two * uc);
            let lap_v = dvx_v * (vl + vr - two * vc) + dvy_v * (vu + vd - two * vc);
            let (ru, rv) = react_x2(uc, vc);
            (
                dtv * (ru - dil_v * uc + lap_u),
                dtv * (rv - dil_v * vc + lap_v),
            )
        },
        |[uc, ul, ur, uu, ud], [vc, vl, vr, vu, vd]| {
            let lap_u = du_x * (ul + ur - 2.0 * uc) + du_y * (uu + ud - 2.0 * uc);
            let lap_v = dv_x * (vl + vr - 2.0 * vc) + dv_y * (vu + vd - 2.0 * vc);
            let (ru, rv) = react(uc, vc);
            (
                dt * (ru - dilution * uc + lap_u),
                dt * (rv - dilution * vc + lap_v),
            )
        },
    );
}

#[derive(Clone, Copy)]
struct RevRow<'a> {
    u_cur: &'a [f64],
    u_up: &'a [f64],
    u_dn: &'a [f64],
    v_cur: &'a [f64],
    v_up: &'a [f64],
    v_dn: &'a [f64],
    r_left: &'a [f64],
    r_right: &'a [f64],
    inv_dy2_col: &'a [f64],
}

#[derive(Clone, Copy)]
struct RevScalars {
    dt: f64,
    dilution: f64,
    d_u: f64,
    d_v: f64,
}

#[cfg_attr(not(target_arch = "wasm32"), inline(always))]
fn step_revolution_cell_scalar<FR1>(
    x: usize,
    xl: usize,
    xr: usize,
    r: &RevRow<'_>,
    s: &RevScalars,
    react: &FR1,
) -> (f64, f64)
where
    FR1: Fn(f64, f64) -> (f64, f64),
{
    let uc = r.u_cur[x];
    let vc = r.v_cur[x];
    let rl = r.r_left[x];
    let rr = r.r_right[x];
    let idy2 = r.inv_dy2_col[x];
    let lap_u = rr * (r.u_cur[xr] - uc) - rl * (uc - r.u_cur[xl])
        + idy2 * (r.u_up[x] + r.u_dn[x] - 2.0 * uc);
    let lap_v = rr * (r.v_cur[xr] - vc) - rl * (vc - r.v_cur[xl])
        + idy2 * (r.v_up[x] + r.v_dn[x] - 2.0 * vc);
    let (ru, rv) = react(uc, vc);
    (
        s.dt * (ru - s.dilution * uc + s.d_u * lap_u),
        s.dt * (rv - s.dilution * vc + s.d_v * lap_v),
    )
}

#[cfg_attr(not(target_arch = "wasm32"), inline(always))]
#[allow(clippy::too_many_arguments)]
fn step_revolution_interior_row_simd<FR2>(
    simd_len: usize,
    r: &RevRow<'_>,
    un_row: &mut [f64],
    vn_row: &mut [f64],
    dtv: F64x2,
    dil_v: F64x2,
    duv: F64x2,
    dvv: F64x2,
    react_x2: &FR2,
) where
    FR2: Fn(F64x2, F64x2) -> (F64x2, F64x2),
{
    let ul_s = &r.u_cur[0..simd_len];
    let uc_s = &r.u_cur[1..1 + simd_len];
    let ur_s = &r.u_cur[2..2 + simd_len];
    let uu_s = &r.u_up[1..1 + simd_len];
    let ud_s = &r.u_dn[1..1 + simd_len];

    let vl_s = &r.v_cur[0..simd_len];
    let vc_s = &r.v_cur[1..1 + simd_len];
    let vr_s = &r.v_cur[2..2 + simd_len];
    let vu_s = &r.v_up[1..1 + simd_len];
    let vd_s = &r.v_dn[1..1 + simd_len];

    let rl_s = &r.r_left[1..1 + simd_len];
    let rr_s = &r.r_right[1..1 + simd_len];
    let idy_s = &r.inv_dy2_col[1..1 + simd_len];

    let un_s = &mut un_row[1..1 + simd_len];
    let vn_s = &mut vn_row[1..1 + simd_len];

    let mut i = 0;
    while i + 2 <= simd_len {
        let uc = F64x2::from_array([uc_s[i], uc_s[i + 1]]);
        let ul = F64x2::from_array([ul_s[i], ul_s[i + 1]]);
        let ur = F64x2::from_array([ur_s[i], ur_s[i + 1]]);
        let uu = F64x2::from_array([uu_s[i], uu_s[i + 1]]);
        let ud = F64x2::from_array([ud_s[i], ud_s[i + 1]]);

        let vc = F64x2::from_array([vc_s[i], vc_s[i + 1]]);
        let vl = F64x2::from_array([vl_s[i], vl_s[i + 1]]);
        let vr = F64x2::from_array([vr_s[i], vr_s[i + 1]]);
        let vu = F64x2::from_array([vu_s[i], vu_s[i + 1]]);
        let vd = F64x2::from_array([vd_s[i], vd_s[i + 1]]);

        let rl = F64x2::from_array([rl_s[i], rl_s[i + 1]]);
        let rr = F64x2::from_array([rr_s[i], rr_s[i + 1]]);
        let idy2 = F64x2::from_array([idy_s[i], idy_s[i + 1]]);

        let two = F64x2::splat(2.0);
        let lap_u = rr * (ur - uc) - rl * (uc - ul) + idy2 * (uu + ud - two * uc);
        let lap_v = rr * (vr - vc) - rl * (vc - vl) + idy2 * (vu + vd - two * vc);
        let (ru, rv) = react_x2(uc, vc);
        let [u0, u1] = (dtv * (ru - dil_v * uc + duv * lap_u)).to_array();
        let [v0, v1] = (dtv * (rv - dil_v * vc + dvv * lap_v)).to_array();
        un_s[i] = u0;
        un_s[i + 1] = u1;
        vn_s[i] = v0;
        vn_s[i + 1] = v1;
        i += 2;
    }
}

#[cfg_attr(not(target_arch = "wasm32"), inline(always))]
#[allow(clippy::too_many_arguments)]
fn step_revolution_with_model<FR2, FR1>(
    u: &[f64],
    v: &[f64],
    u_next: &mut [f64],
    v_next: &mut [f64],
    r_left: &[f64],
    r_right: &[f64],
    inv_dy2_col: &[f64],
    w: usize,
    h: usize,
    dt: f64,
    dilution: f64,
    d_u: f64,
    d_v: f64,
    react_x2: FR2,
    react: FR1,
) where
    FR2: Fn(F64x2, F64x2) -> (F64x2, F64x2),
    FR1: Fn(f64, f64) -> (f64, f64),
{
    let sc = RevScalars {
        dt,
        dilution,
        d_u,
        d_v,
    };
    let dtv = F64x2::splat(dt);
    let dil_v = F64x2::splat(dilution);
    let duv = F64x2::splat(d_u);
    let dvv = F64x2::splat(d_v);

    let inner = w.saturating_sub(2);
    let simd_len = inner & !1;
    let last = w - 1;

    for y in 0..h {
        let row = y * w;
        let row_up = (if y == 0 { h - 1 } else { y - 1 }) * w;
        let row_dn = (if y + 1 == h { 0 } else { y + 1 }) * w;

        let r = RevRow {
            u_cur: &u[row..row + w],
            u_up: &u[row_up..row_up + w],
            u_dn: &u[row_dn..row_dn + w],
            v_cur: &v[row..row + w],
            v_up: &v[row_up..row_up + w],
            v_dn: &v[row_dn..row_dn + w],
            r_left,
            r_right,
            inv_dy2_col,
        };
        let un_row = &mut u_next[row..row + w];
        let vn_row = &mut v_next[row..row + w];

        if w == 1 {
            let (un, vn) = step_revolution_cell_scalar(0, 0, 0, &r, &sc, &react);
            un_row[0] = un;
            vn_row[0] = vn;
            continue;
        }

        let (un0, vn0) = step_revolution_cell_scalar(0, 0, 1, &r, &sc, &react);
        un_row[0] = un0;
        vn_row[0] = vn0;

        if HAS_HW_SIMD && simd_len > 0 {
            step_revolution_interior_row_simd(
                simd_len, &r, un_row, vn_row, dtv, dil_v, duv, dvv, &react_x2,
            );
            if simd_len < inner {
                let x = 1 + simd_len;
                let (un, vn) = step_revolution_cell_scalar(x, x - 1, x + 1, &r, &sc, &react);
                un_row[x] = un;
                vn_row[x] = vn;
            }
        } else {
            for x in 1..last {
                let (un, vn) = step_revolution_cell_scalar(x, x - 1, x + 1, &r, &sc, &react);
                un_row[x] = un;
                vn_row[x] = vn;
            }
        }

        let (unl, vnl) = step_revolution_cell_scalar(last, last - 1, last, &r, &sc, &react);
        un_row[last] = unl;
        vn_row[last] = vnl;
    }
}

impl Pattern {
    pub(crate) fn rebuild_metric_cache(&mut self) {
        let w = self.domain.width;
        let dx = self.domain.dx(self.scale);
        let inv_dx2 = 1.0 / (dx * dx);
        for x in 0..w {
            let dy = self.domain.dy_at_col(x, self.scale);
            self.inv_dy2_col[x] = 1.0 / (dy * dy);
            let r_c = self.domain.radius_at_col(x, self.scale);
            let r_l = if x == 0 {
                0.0
            } else {
                0.5 * (self.domain.radius_at_col(x - 1, self.scale) + r_c) / r_c
            };
            let r_r = if x + 1 == w {
                0.0
            } else {
                0.5 * (self.domain.radius_at_col(x + 1, self.scale) + r_c) / r_c
            };
            self.r_left[x] = r_l * inv_dx2;
            self.r_right[x] = r_r * inv_dx2;
        }
    }

    /// Advances `(u, v)` by one unconditionally stable delta-form ADI step of
    /// duration `dt`, writing the updated concentrations into `u_next` and
    /// `v_next`.
    pub(crate) fn step_adi(&mut self, dt: f64, dilution: f64) {
        let (d_u, d_v) = self.model.diffusions();
        match self.domain.kind {
            DomainKind::Plane { .. } => {
                self.compute_delta_rhs_plane(dt, dilution, d_u, d_v);
                self.adi_sweep_plane(dt, d_u, d_v);
            }
            DomainKind::Cylinder { .. } | DomainKind::TaperedCylinder { .. } => {
                self.compute_delta_rhs_revolution(dt, dilution, d_u, d_v);
                self.adi_sweep_revolution(dt, d_u, d_v);
            }
        }
        apply_delta_into(&self.u, &mut self.u_next);
        apply_delta_into(&self.v, &mut self.v_next);
    }

    /// Evaluates the explicit delta-form right-hand side
    /// `dt * (R(u, v) - dilution * c + D * (L_x + L_y) c)` on a doubly periodic
    /// plane into `u_next` and `v_next` using SIMD 5-point stencils.
    fn compute_delta_rhs_plane(&mut self, dt: f64, dilution: f64, d_u: f64, d_v: f64) {
        let w = self.domain.width;
        let h = self.domain.height;
        let dx = self.domain.dx(self.scale);
        let dy = self.domain.dy_at_col(0, self.scale);
        let inv_dx2 = 1.0 / (dx * dx);
        let inv_dy2 = 1.0 / (dy * dy);
        let du_x = d_u * inv_dx2;
        let du_y = d_u * inv_dy2;
        let dv_x = d_v * inv_dx2;
        let dv_y = d_v * inv_dy2;

        macro_rules! run_plane {
            ($m:expr) => {
                delta_rhs_plane_with_model(
                    &self.u,
                    &self.v,
                    &mut self.u_next,
                    &mut self.v_next,
                    w,
                    h,
                    dt,
                    dilution,
                    du_x,
                    du_y,
                    dv_x,
                    dv_y,
                    |u, v| $m.react_x2(u, v),
                    |u, v| $m.react(u, v),
                )
            };
        }
        #[cfg(target_arch = "wasm32")]
        {
            let m = self.model;
            run_plane!(m);
        }
        #[cfg(not(target_arch = "wasm32"))]
        match self.model {
            Model::GrayScott(m) => run_plane!(m),
            Model::Schnakenberg(m) => run_plane!(m),
            Model::GiererMeinhardt(m) => run_plane!(m),
        }
    }

    /// Evaluates the explicit delta-form right-hand side on a cylinder or
    /// tapering tail using the conservative Laplace–Beltrami SIMD stencil.
    fn compute_delta_rhs_revolution(&mut self, dt: f64, dilution: f64, d_u: f64, d_v: f64) {
        let w = self.domain.width;
        let h = self.domain.height;
        let m = self.model;

        step_revolution_with_model(
            &self.u,
            &self.v,
            &mut self.u_next,
            &mut self.v_next,
            &self.r_left,
            &self.r_right,
            &self.inv_dy2_col,
            w,
            h,
            dt,
            dilution,
            d_u,
            d_v,
            |u, v| m.react_x2(u, v),
            |u, v| m.react(u, v),
        );
    }

    /// Runs the separable periodic X and Y implicit sweeps on a flat plane
    /// for both species.
    fn adi_sweep_plane(&mut self, dt: f64, d_u: f64, d_v: f64) {
        let w = self.domain.width;
        let h = self.domain.height;
        let dx = self.domain.dx(self.scale);
        let dy = self.domain.dy_at_col(0, self.scale);
        let inv_dx2 = 1.0 / (dx * dx);
        let inv_dy2 = 1.0 / (dy * dy);

        let mut col_scratch = vec![0.0; w];
        sweep_plane_species(
            &mut self.u_next,
            w,
            h,
            dt * d_u * inv_dx2,
            dt * d_u * inv_dy2,
            &mut col_scratch,
        );
        sweep_plane_species(
            &mut self.v_next,
            w,
            h,
            dt * d_v * inv_dx2,
            dt * d_v * inv_dy2,
            &mut col_scratch,
        );
    }

    /// Runs the Neumann axial X sweep and periodic circumferential Y sweep on
    /// a cylinder or tapering tail for both species.
    fn adi_sweep_revolution(&mut self, dt: f64, d_u: f64, d_v: f64) {
        let w = self.domain.width;
        let h = self.domain.height;
        let mut col_buf = vec![0.0; h];
        sweep_revolution_species(
            &mut self.u_next,
            w,
            h,
            dt * d_u,
            &self.r_left,
            &self.r_right,
            &self.inv_dy2_col,
            &mut col_buf,
        );
        sweep_revolution_species(
            &mut self.v_next,
            w,
            h,
            dt * d_v,
            &self.r_left,
            &self.r_right,
            &self.inv_dy2_col,
            &mut col_buf,
        );
    }
}

/// Converts solved deltas in `next` into updated concentrations `curr[i] + next[i]`.
#[inline]
fn apply_delta_into(curr: &[f64], next: &mut [f64]) {
    if !HAS_HW_SIMD {
        for (dst, &src) in next.iter_mut().zip(curr) {
            *dst += src;
        }
        return;
    }
    let n = curr.len().min(next.len());
    let simd_len = n & !1;
    let mut i = 0;
    while i + 2 <= simd_len {
        let c = F64x2::new(curr[i], curr[i + 1]);
        let d = F64x2::new(next[i], next[i + 1]);
        let [a, b] = (d + c).to_array();
        next[i] = a;
        next[i + 1] = b;
        i += 2;
    }
    if simd_len < n {
        next[simd_len] += curr[simd_len];
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{presets, Domain};

    /// Verifies that delta-form ADI remains unconditionally stable at a step
    /// 20× larger than the explicit diffusion CFL limit without producing NaN
    /// or unbounded oscillations.
    #[test]
    fn adi_remains_stable_far_above_explicit_cfl_limit() {
        let model = presets::leopard_model();
        let domain = Domain::plane(32, 32, 1.0).expect("valid plane");
        let mut pat = Pattern::new(model, domain, 42).expect("pattern");
        pat.seed_noise(0.05);
        // Explicit CFL for leopard (d_v = 20, dx = 1) is 0.42 / 40 = 0.0105.
        for _ in 0..20 {
            pat.step_dt(0.2).expect("large implicit step");
        }
        assert!(pat.u_field().iter().all(|v| v.is_finite() && *v > 0.0));
        assert!(pat.v_field().iter().all(|v| v.is_finite() && *v > 0.0));
    }

    /// Verifies that ADI on a tapering cylinder (asymmetric axial fluxes and
    /// varying circumference) conserves finite bounded solutions even far above
    /// the narrow tip's explicit CFL limit.
    #[test]
    fn adi_handles_asymmetric_tapered_cylinder_stably() {
        let model = presets::leopard_model();
        let domain = Domain::tapered_cylinder(36, 12, 36.0, 24.0, 4.5).expect("tail");
        let mut pat = Pattern::new(model, domain, 7).expect("pattern");
        pat.seed_noise(0.05);
        for _ in 0..40 {
            pat.step_dt(0.1).expect("tail implicit step");
        }
        assert!(pat.u_field().iter().all(|v| v.is_finite()));
        assert!(pat.v_field().iter().all(|v| v.is_finite()));
    }
}
