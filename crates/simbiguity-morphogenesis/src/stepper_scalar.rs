//! Scalar reference twin ADI stepping kernels for [`Pattern`], bit-identical
//! to [`crate::stepper`] for determinism verification and SIMD-vs-scalar benchmarks.

use alloc::vec;
use alloc::vec::Vec;

use simbiguity_math::float;

use crate::domain::DomainKind;
use crate::pattern::{Pattern, PatternState};
use crate::tridiag::{CyclicTridiagFactor, TridiagFactor};
use crate::MorphogenesisError;

impl Pattern {
    /// Scalar reference twin of [`Self::step_dt`], bit-identical to the SIMD
    /// ADI implementation for determinism tests and SIMD-vs-scalar benchmarks.
    pub fn step_dt_scalar(&mut self, dt: f64) -> Result<(), MorphogenesisError> {
        if !dt.is_finite() || dt < 0.0 {
            return Err(MorphogenesisError::InvalidTimeStep { dt });
        }
        if dt == 0.0 {
            return Ok(());
        }
        let growth = self.domain.growth_rate;
        let dilution = if growth > 0.0 { 2.0 * growth } else { 0.0 };

        self.step_adi_scalar(dt, dilution);

        core::mem::swap(&mut self.u, &mut self.u_next);
        core::mem::swap(&mut self.v, &mut self.v_next);

        if growth > 0.0 {
            self.scale *= float::exp(growth * dt);
            if !matches!(self.domain.kind, DomainKind::Plane { .. }) {
                self.rebuild_metric_cache();
            }
        }
        self.elapsed += dt;
        self.refresh_state_scalar();
        Ok(())
    }

    fn step_adi_scalar(&mut self, dt: f64, dilution: f64) {
        let (d_u, d_v) = self.model.diffusions();
        match self.domain.kind {
            DomainKind::Plane { .. } => {
                self.compute_delta_rhs_plane_scalar(dt, dilution, d_u, d_v);
                self.adi_sweep_plane_scalar(dt, d_u, d_v);
            }
            DomainKind::Cylinder { .. } | DomainKind::TaperedCylinder { .. } => {
                self.compute_delta_rhs_revolution_scalar(dt, dilution, d_u, d_v);
                self.adi_sweep_revolution_scalar(dt, d_u, d_v);
            }
        }
        for (dst, &src) in self.u_next.iter_mut().zip(&self.u) {
            *dst += src;
        }
        for (dst, &src) in self.v_next.iter_mut().zip(&self.v) {
            *dst += src;
        }
    }

    fn refresh_state_scalar(&mut self) {
        let field = self.activator_field();
        let mut min_v = f64::INFINITY;
        let mut max_v = f64::NEG_INFINITY;
        let mut sum = 0.0_f64;
        for &val in field {
            if val < min_v {
                min_v = val;
            }
            if val > max_v {
                max_v = val;
            }
            sum += val;
        }
        let mean = if field.is_empty() {
            0.0
        } else {
            sum / (field.len() as f64)
        };
        let contrast = if min_v.is_finite() && max_v.is_finite() {
            max_v - min_v
        } else {
            0.0
        };
        self.state = PatternState {
            elapsed: self.elapsed,
            scale: self.scale,
            min_activator: min_v,
            max_activator: max_v,
            contrast,
            mean_activator: mean,
        };
    }

    fn compute_delta_rhs_plane_scalar(&mut self, dt: f64, dilution: f64, d_u: f64, d_v: f64) {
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

    fn compute_delta_rhs_revolution_scalar(&mut self, dt: f64, dilution: f64, d_u: f64, d_v: f64) {
        let w = self.domain.width;
        let h = self.domain.height;
        let u = &self.u;
        let v = &self.v;
        let u_rhs = &mut self.u_next;
        let v_rhs = &mut self.v_next;
        let r_left = &self.r_left;
        let r_right = &self.r_right;
        let inv_dy2_col = &self.inv_dy2_col;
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

    fn adi_sweep_plane_scalar(&mut self, dt: f64, d_u: f64, d_v: f64) {
        let w = self.domain.width;
        let h = self.domain.height;
        let dx = self.domain.dx(self.scale);
        let dy = self.domain.dy_at_col(0, self.scale);
        let inv_dx2 = 1.0 / (dx * dx);
        let inv_dy2 = 1.0 / (dy * dy);
        let mut col_scratch = vec![0.0; w];
        for (delta, d) in [(&mut self.u_next, d_u), (&mut self.v_next, d_v)] {
            let fx = CyclicTridiagFactor::new(w, dt * d * inv_dx2);
            for row in delta.chunks_exact_mut(w) {
                fx.solve_in_place(row);
            }
            let fy = CyclicTridiagFactor::new(h, dt * d * inv_dy2);
            fy.solve_columns_row_major_scalar(delta, w, &mut col_scratch);
        }
    }

    fn adi_sweep_revolution_scalar(&mut self, dt: f64, d_u: f64, d_v: f64) {
        let w = self.domain.width;
        let h = self.domain.height;
        let mut col_buf = vec![0.0; h];
        for (delta, d) in [(&mut self.u_next, d_u), (&mut self.v_next, d_v)] {
            let dt_d = dt * d;
            let mut sub = Vec::with_capacity(w);
            let mut diag = Vec::with_capacity(w);
            let mut sup = Vec::with_capacity(w);
            for x in 0..w {
                let sl = dt_d * self.r_left[x];
                let sr = dt_d * self.r_right[x];
                sub.push(-sl);
                diag.push(1.0 + sl + sr);
                sup.push(-sr);
            }
            let fx = TridiagFactor::new(sub, &diag, &sup);
            for row in delta.chunks_exact_mut(w) {
                fx.solve_in_place(row);
            }
            for (x, &idy2) in self.inv_dy2_col.iter().enumerate().take(w) {
                let fy = CyclicTridiagFactor::new(h, dt_d * idy2);
                for (y, slot) in col_buf.iter_mut().enumerate().take(h) {
                    *slot = delta[y * w + x];
                }
                fy.solve_in_place(&mut col_buf);
                for (y, &val) in col_buf.iter().enumerate().take(h) {
                    delta[y * w + x] = val;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use simbiguity_core::Simulation;
    use simbiguity_math::F64x2;

    use crate::{presets, Domain, GiererMeinhardt, GrayScott, Pattern, Schnakenberg};

    /// Verifies `react_x2` on `GrayScott`, `Schnakenberg`, and `GiererMeinhardt`
    /// matches scalar `react` bit-for-bit on both lanes.
    #[test]
    fn model_react_x2_matches_scalar_bit_for_bit() {
        let u = F64x2::new(0.42, 0.87);
        let v = F64x2::new(0.31, 0.19);
        let gs = GrayScott {
            d_u: 0.16,
            d_v: 0.08,
            feed: 0.036,
            kill: 0.065,
        };
        let (ru, rv) = gs.react_x2(u, v);
        let (s0u, s0v) = gs.react(0.42, 0.31);
        let (s1u, s1v) = gs.react(0.87, 0.19);
        assert_eq!(
            ru.to_array().map(f64::to_bits),
            [s0u.to_bits(), s1u.to_bits()]
        );
        assert_eq!(
            rv.to_array().map(f64::to_bits),
            [s0v.to_bits(), s1v.to_bits()]
        );

        let sc = Schnakenberg {
            d_u: 1.0,
            d_v: 10.0,
            a: 0.1,
            b: 0.9,
            gamma: 1.0,
        };
        let (ru, rv) = sc.react_x2(u, v);
        let (s0u, s0v) = sc.react(0.42, 0.31);
        let (s1u, s1v) = sc.react(0.87, 0.19);
        assert_eq!(
            ru.to_array().map(f64::to_bits),
            [s0u.to_bits(), s1u.to_bits()]
        );
        assert_eq!(
            rv.to_array().map(f64::to_bits),
            [s0v.to_bits(), s1v.to_bits()]
        );

        let gm = GiererMeinhardt {
            d_u: 0.02,
            d_v: 0.5,
            rho_0: 0.01,
            mu_u: 0.03,
            mu_v: 0.06,
            kappa: 0.2,
            gamma: 1.0,
        };
        let (ru, rv) = gm.react_x2(u, v);
        let (s0u, s0v) = gm.react(0.42, 0.31);
        let (s1u, s1v) = gm.react(0.87, 0.19);
        assert_eq!(
            ru.to_array().map(f64::to_bits),
            [s0u.to_bits(), s1u.to_bits()]
        );
        assert_eq!(
            rv.to_array().map(f64::to_bits),
            [s0v.to_bits(), s1v.to_bits()]
        );
    }

    /// Verifies `Pattern::step_dt_scalar` matches `Pattern::step_dt` bit-for-bit
    /// on both doubly periodic planes and tapered surfaces of revolution.
    #[test]
    fn pattern_step_dt_scalar_matches_simd_bit_for_bit() {
        let domains = [
            Domain::plane(17, 13, 1.0).expect("plane"),
            Domain::tapered_cylinder(15, 11, 24.0, 5.0, 2.0).expect("tail"),
        ];
        for domain in domains {
            let mut simd = Pattern::new(presets::mitosis_model(), domain, 42).expect("pattern");
            simd.seed_spot(0.5, 0.5, 0.15);
            let mut scalar = simd.clone();
            for _ in 0..4 {
                simd.step_dt(0.5).expect("simd");
                scalar.step_dt_scalar(0.5).expect("scalar");
            }
            assert_eq!(simd.u_field(), scalar.u_field());
            assert_eq!(simd.v_field(), scalar.v_field());
            assert_eq!(simd.state(), scalar.state());
        }
    }
}
