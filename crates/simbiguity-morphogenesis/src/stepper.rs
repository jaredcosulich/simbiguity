//! Alternating-direction implicit (ADI) finite-difference stepping kernels
//! for flat periodic planes and conservative surfaces of revolution (cylinders
//! and tapering tails).
//!
//! Each step solves the delta-form factored implicit system
//! `(I - dt · D · L_x)(I - dt · D · L_y) Δc = dt · (R(u, v) - 2r c + D (L_x + L_y) c)`
//! in `O(W · H)` time via exact 1D Thomas and Sherman–Morrison cyclic-Thomas
//! sweeps. Writing the update in delta form makes the solver unconditionally
//! stable for arbitrary diffusion stiffness while keeping homogeneous steady
//! states bit-exact (`Δc = 0`).

use alloc::vec;
use alloc::vec::Vec;

use crate::domain::DomainKind;
use crate::pattern::Pattern;
use crate::tridiag::{CyclicTridiagFactor, TridiagFactor};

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
    /// plane into `u_next` and `v_next`.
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

        let u = &self.u;
        let v = &self.v;
        let u_rhs = &mut self.u_next;
        let v_rhs = &mut self.v_next;
        let model = self.model;

        for y in 0..h {
            let row = y * w;
            let row_up = (if y == 0 { h - 1 } else { y - 1 }) * w;
            let row_dn = (if y + 1 == h { 0 } else { y + 1 }) * w;
            for x in 0..w {
                let xl = if x == 0 { w - 1 } else { x - 1 };
                let xr = if x + 1 == w { 0 } else { x + 1 };
                let i = row + x;
                let uc = u[i];
                let vc = v[i];
                let lap_u = du_x * (u[row + xl] + u[row + xr] - 2.0 * uc)
                    + du_y * (u[row_up + x] + u[row_dn + x] - 2.0 * uc);
                let lap_v = dv_x * (v[row + xl] + v[row + xr] - 2.0 * vc)
                    + dv_y * (v[row_up + x] + v[row_dn + x] - 2.0 * vc);
                let (ru, rv) = model.react(uc, vc);
                u_rhs[i] = dt * (ru - dilution * uc + lap_u);
                v_rhs[i] = dt * (rv - dilution * vc + lap_v);
            }
        }
    }

    /// Evaluates the explicit delta-form right-hand side on a cylinder or
    /// tapering tail using the conservative Laplace–Beltrami stencil.
    fn compute_delta_rhs_revolution(&mut self, dt: f64, dilution: f64, d_u: f64, d_v: f64) {
        let w = self.domain.width;
        let h = self.domain.height;
        let u = &self.u;
        let v = &self.v;
        let r_left = &self.r_left;
        let r_right = &self.r_right;
        let inv_dy2_col = &self.inv_dy2_col;
        let u_rhs = &mut self.u_next;
        let v_rhs = &mut self.v_next;
        let model = self.model;

        for y in 0..h {
            let row = y * w;
            let row_up = (if y == 0 { h - 1 } else { y - 1 }) * w;
            let row_dn = (if y + 1 == h { 0 } else { y + 1 }) * w;
            for x in 0..w {
                let i = row + x;
                let uc = u[i];
                let vc = v[i];
                let xl = if x == 0 { 0 } else { x - 1 };
                let xr = if x + 1 == w { w - 1 } else { x + 1 };
                let rl = r_left[x];
                let rr = r_right[x];
                let idy2 = inv_dy2_col[x];
                let lap_u = rr * (u[row + xr] - uc) - rl * (uc - u[row + xl])
                    + idy2 * (u[row_up + x] + u[row_dn + x] - 2.0 * uc);
                let lap_v = rr * (v[row + xr] - vc) - rl * (vc - v[row + xl])
                    + idy2 * (v[row_up + x] + v[row_dn + x] - 2.0 * vc);
                let (ru, rv) = model.react(uc, vc);
                u_rhs[i] = dt * (ru - dilution * uc + d_u * lap_u);
                v_rhs[i] = dt * (rv - dilution * vc + d_v * lap_v);
            }
        }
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

/// Applies `(I - alpha_x L_x)^{-1}` across all rows and `(I - alpha_y L_y)^{-1}`
/// across all columns of one doubly-periodic plane field.
fn sweep_plane_species(
    delta: &mut [f64],
    w: usize,
    h: usize,
    alpha_x: f64,
    alpha_y: f64,
    col_scratch: &mut [f64],
) {
    let fx = CyclicTridiagFactor::new(w, alpha_x);
    for row in delta.chunks_exact_mut(w) {
        fx.solve_in_place(row);
    }
    let fy = CyclicTridiagFactor::new(h, alpha_y);
    fy.solve_columns_row_major(delta, w, col_scratch);
}

/// Applies the zero-flux axial Thomas sweep and per-column periodic
/// circumferential sweep to one surface-of-revolution field.
#[allow(clippy::too_many_arguments)]
fn sweep_revolution_species(
    delta: &mut [f64],
    w: usize,
    h: usize,
    dt_d: f64,
    r_left: &[f64],
    r_right: &[f64],
    inv_dy2_col: &[f64],
    col_buf: &mut [f64],
) {
    let mut sub = Vec::with_capacity(w);
    let mut diag = Vec::with_capacity(w);
    let mut sup = Vec::with_capacity(w);
    for x in 0..w {
        let sl = dt_d * r_left[x];
        let sr = dt_d * r_right[x];
        sub.push(-sl);
        diag.push(1.0 + sl + sr);
        sup.push(-sr);
    }
    let fx = TridiagFactor::new(sub, &diag, &sup);
    for row in delta.chunks_exact_mut(w) {
        fx.solve_in_place(row);
    }
    for (x, &idy2) in inv_dy2_col.iter().enumerate().take(w) {
        let fy = CyclicTridiagFactor::new(h, dt_d * idy2);
        for (y, slot) in col_buf.iter_mut().enumerate().take(h) {
            *slot = delta[y * w + x];
        }
        fy.solve_in_place(col_buf);
        for (y, &val) in col_buf.iter().enumerate().take(h) {
            delta[y * w + x] = val;
        }
    }
}

/// Converts solved deltas in `next` into updated concentrations `curr[i] + next[i]`.
#[inline]
fn apply_delta_into(curr: &[f64], next: &mut [f64]) {
    for (dst, &src) in next.iter_mut().zip(curr) {
        *dst += src;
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
