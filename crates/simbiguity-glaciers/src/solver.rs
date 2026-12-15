//! Conservative staggered-grid Shallow-Ice Approximation (SIA) finite-volume
//! solver and diagnostic field updates for [`crate::Glacier`].

use simbiguity_math::float::sqrt;

use crate::glacier::Glacier;
use crate::params::Boundary;
use crate::sia::{deformational_diffusivity, sin_slope, slab_surface_velocity, H_DRY};
use crate::sliding::{abrasion_rate, basal_sliding_speed, sliding_diffusivity};

/// Safety factor on the explicit 2D diffusion stability limit (`Δt ≤ cfl·Δx²/D`).
const DIFFUSION_CFL: f64 = 0.18;

impl Glacier {
    #[inline]
    pub(crate) fn is_open_boundary_cell(&self, ix: usize, iz: usize) -> bool {
        let w = self.state.width;
        let h = self.state.height;
        match self.boundary {
            Boundary::Closed => false,
            Boundary::Open => ix == 0 || ix + 1 == w || iz == 0 || iz + 1 == h,
            Boundary::OpenEnds => ix == 0 || ix + 1 == w,
        }
    }

    pub(crate) fn refresh_mass_balance_field(&mut self) {
        let n = self.state.bed.len();
        for i in 0..n {
            let s = self.state.bed[i] + self.state.thickness[i];
            self.state.mass_balance[i] = self.params.balance.balance_rate_m_per_s(s);
        }
    }

    pub(crate) fn refresh_diagnostics(&mut self) {
        let w = self.state.width;
        let h_rows = self.state.height;
        let n = w * h_rows;
        let inv_dx = 1.0 / self.state.cell_size;
        let a = self.params.effective_rate_factor_a();
        let sliding = self.params.sliding;

        for i in 0..n {
            let s = self.state.bed[i] + self.state.thickness[i];
            self.surface[i] = s;
            self.state.mass_balance[i] = self.params.balance.balance_rate_m_per_s(s);
        }

        for iz in 0..h_rows {
            let row = iz * w;
            let row_prev = iz.saturating_sub(1) * w;
            let row_next = (iz + 1).min(h_rows - 1) * w;
            let z_span = if iz > 0 && iz + 1 < h_rows { 2.0 } else { 1.0 };

            for ix in 0..w {
                let idx = row + ix;
                let thick = self.state.thickness[idx];
                if thick <= H_DRY {
                    self.state.surface_vx[idx] = 0.0;
                    self.state.surface_vz[idx] = 0.0;
                    self.state.basal_sliding[idx] = 0.0;
                    self.state.abrasion_rate[idx] = 0.0;
                    continue;
                }

                let ix_prev = ix.saturating_sub(1);
                let ix_next = (ix + 1).min(w - 1);
                let x_span = if ix > 0 && ix + 1 < w { 2.0 } else { 1.0 };

                let ds_dx =
                    (self.surface[row + ix_next] - self.surface[row + ix_prev]) * (inv_dx / x_span);
                let ds_dz =
                    (self.surface[row_next + ix] - self.surface[row_prev + ix]) * (inv_dx / z_span);

                let grad_sq = ds_dx * ds_dx + ds_dz * ds_dz;
                if grad_sq <= 0.0 {
                    self.state.surface_vx[idx] = 0.0;
                    self.state.surface_vz[idx] = 0.0;
                    self.state.basal_sliding[idx] = 0.0;
                    self.state.abrasion_rate[idx] = 0.0;
                    continue;
                }

                let grad = sqrt(grad_sq);
                let sin_a = sin_slope(grad);
                let u_def = slab_surface_velocity(thick, sin_a, a);
                let u_slide = basal_sliding_speed(thick, sin_a, &sliding);
                let u_surf = u_def + u_slide;

                let inv_grad = 1.0 / grad;
                self.state.surface_vx[idx] = -u_surf * ds_dx * inv_grad;
                self.state.surface_vz[idx] = -u_surf * ds_dz * inv_grad;
                self.state.basal_sliding[idx] = u_slide;
                self.state.abrasion_rate[idx] = abrasion_rate(u_slide, &sliding);
            }
        }
    }

    pub(crate) fn run_substep(&mut self, max_dt: f64) -> f64 {
        let dx = self.state.cell_size;
        let n = self.state.width * self.state.height;
        for i in 0..n {
            self.surface[i] = self.state.bed[i] + self.state.thickness[i];
        }

        let max_diffusivity = self.compute_face_fluxes();
        let sub_dt = if max_diffusivity > 0.0 {
            let cfl_dt = DIFFUSION_CFL * dx * dx / max_diffusivity;
            cfl_dt.min(max_dt)
        } else {
            max_dt
        };

        self.apply_flux_limiter_and_update(sub_dt);
        self.apply_mass_balance_and_calving(sub_dt);
        sub_dt
    }

    /// Evaluates Mahaffy staggered-grid diffusivities and interior face fluxes,
    /// returning the peak diffusivity (`m²/s`) for adaptive CFL substepping.
    fn compute_face_fluxes(&mut self) -> f64 {
        let w = self.state.width;
        let h_rows = self.state.height;
        let inv_dx = 1.0 / self.state.cell_size;
        let a = self.params.effective_rate_factor_a();
        let sliding = self.params.sliding;
        let has_sliding = sliding.sliding_coeff > 0.0;

        let mut max_diffusivity = 0.0_f64;

        // X-directed interior faces between (ix, iz) and (ix + 1, iz).
        let x_stride = w - 1;
        for iz in 0..h_rows {
            let row = iz * w;
            let f_row = iz * x_stride;
            let row_prev = iz.saturating_sub(1) * w;
            let row_next = (iz + 1).min(h_rows - 1) * w;
            let z_scale = if iz > 0 && iz + 1 < h_rows {
                0.25 * inv_dx
            } else {
                0.5 * inv_dx
            };

            for ix in 0..x_stride {
                let i0 = row + ix;
                let i1 = i0 + 1;
                let h0 = self.state.thickness[i0];
                let h1 = self.state.thickness[i1];
                if h0 <= H_DRY && h1 <= H_DRY {
                    self.flux_x[f_row + ix] = 0.0;
                    continue;
                }
                let hf = 0.5 * (h0 + h1);
                let sx = (self.surface[i1] - self.surface[i0]) * inv_dx;
                let sz = ((self.surface[row_next + ix] - self.surface[row_prev + ix])
                    + (self.surface[row_next + ix + 1] - self.surface[row_prev + ix + 1]))
                    * z_scale;
                let g2 = sx * sx + sz * sz;
                let mut d = deformational_diffusivity(hf, g2, a);
                if has_sliding {
                    d += sliding_diffusivity(hf, g2, &sliding);
                }
                if d > max_diffusivity {
                    max_diffusivity = d;
                }
                self.flux_x[f_row + ix] = -d * sx;
            }
        }

        // Z-directed interior faces between (ix, iz) and (ix, iz + 1).
        for iz in 0..(h_rows - 1) {
            let row0 = iz * w;
            let row1 = row0 + w;
            for ix in 0..w {
                let i0 = row0 + ix;
                let i1 = row1 + ix;
                let h0 = self.state.thickness[i0];
                let h1 = self.state.thickness[i1];
                if h0 <= H_DRY && h1 <= H_DRY {
                    self.flux_z[row0 + ix] = 0.0;
                    continue;
                }
                let hf = 0.5 * (h0 + h1);
                let sz = (self.surface[i1] - self.surface[i0]) * inv_dx;
                let ix_prev = ix.saturating_sub(1);
                let ix_next = (ix + 1).min(w - 1);
                let x_scale = if ix > 0 && ix + 1 < w {
                    0.25 * inv_dx
                } else {
                    0.5 * inv_dx
                };
                let sx = ((self.surface[row0 + ix_next] - self.surface[row0 + ix_prev])
                    + (self.surface[row1 + ix_next] - self.surface[row1 + ix_prev]))
                    * x_scale;
                let g2 = sx * sx + sz * sz;
                let mut d = deformational_diffusivity(hf, g2, a);
                if has_sliding {
                    d += sliding_diffusivity(hf, g2, &sliding);
                }
                if d > max_diffusivity {
                    max_diffusivity = d;
                }
                self.flux_z[row0 + ix] = -d * sz;
            }
        }

        max_diffusivity
    }

    /// Applies a positive-preserving outgoing flux limiter and conservatively
    /// updates ice thickness across all interior faces.
    fn apply_flux_limiter_and_update(&mut self, sub_dt: f64) {
        let w = self.state.width;
        let h_rows = self.state.height;
        let n = w * h_rows;
        let x_stride = w - 1;
        let dt_over_dx = sub_dt / self.state.cell_size;

        self.outflow.fill(0.0);
        for iz in 0..h_rows {
            let row = iz * w;
            let f_row = iz * x_stride;
            for ix in 0..x_stride {
                let fx = self.flux_x[f_row + ix];
                if fx > 0.0 {
                    self.outflow[row + ix] += fx;
                } else if fx < 0.0 {
                    self.outflow[row + ix + 1] -= fx;
                }
            }
        }
        for iz in 0..(h_rows - 1) {
            let row0 = iz * w;
            let row1 = row0 + w;
            for ix in 0..w {
                let fz = self.flux_z[row0 + ix];
                if fz > 0.0 {
                    self.outflow[row0 + ix] += fz;
                } else if fz < 0.0 {
                    self.outflow[row1 + ix] -= fz;
                }
            }
        }

        for i in 0..n {
            let out_dh = self.outflow[i] * dt_over_dx;
            let h_i = self.state.thickness[i];
            self.scale[i] = if out_dh > h_i && out_dh > 0.0 {
                h_i / out_dh
            } else {
                1.0
            };
        }

        for iz in 0..h_rows {
            let row = iz * w;
            let f_row = iz * x_stride;
            for ix in 0..x_stride {
                let fx = self.flux_x[f_row + ix];
                if fx > 0.0 {
                    let i0 = row + ix;
                    let i1 = i0 + 1;
                    let dh = fx * self.scale[i0] * dt_over_dx;
                    self.state.thickness[i0] -= dh;
                    self.state.thickness[i1] += dh;
                } else if fx < 0.0 {
                    let i0 = row + ix;
                    let i1 = i0 + 1;
                    let dh = (-fx) * self.scale[i1] * dt_over_dx;
                    self.state.thickness[i1] -= dh;
                    self.state.thickness[i0] += dh;
                }
            }
        }
        for iz in 0..(h_rows - 1) {
            let row0 = iz * w;
            let row1 = row0 + w;
            for ix in 0..w {
                let fz = self.flux_z[row0 + ix];
                if fz > 0.0 {
                    let i0 = row0 + ix;
                    let i1 = row1 + ix;
                    let dh = fz * self.scale[i0] * dt_over_dx;
                    self.state.thickness[i0] -= dh;
                    self.state.thickness[i1] += dh;
                } else if fz < 0.0 {
                    let i0 = row0 + ix;
                    let i1 = row1 + ix;
                    let dh = (-fz) * self.scale[i1] * dt_over_dx;
                    self.state.thickness[i1] -= dh;
                    self.state.thickness[i0] += dh;
                }
            }
        }
    }

    /// Applies exact surface mass balance and open-boundary calving, updating
    /// cumulative volume accounting.
    fn apply_mass_balance_and_calving(&mut self, sub_dt: f64) {
        let w = self.state.width;
        let h_rows = self.state.height;
        let cell_area = self.state.cell_size * self.state.cell_size;
        let mut realized_dh_sum = 0.0_f64;
        let mut calved_dh_sum = 0.0_f64;
        let bal = self.params.balance;

        for iz in 0..h_rows {
            let row = iz * w;
            for ix in 0..w {
                let idx = row + ix;
                if self.is_open_boundary_cell(ix, iz) {
                    let lost = self.state.thickness[idx];
                    if lost > 0.0 {
                        calved_dh_sum += lost;
                        self.state.thickness[idx] = 0.0;
                    }
                    continue;
                }
                let h_cur = self.state.thickness[idx].max(0.0);
                let b_rate = bal.balance_rate_m_per_s(self.surface[idx]);
                let dh_bal = b_rate * sub_dt;
                let (h_next, realized) = if h_cur + dh_bal <= 0.0 {
                    (0.0, -h_cur)
                } else {
                    (h_cur + dh_bal, dh_bal)
                };
                self.state.thickness[idx] = h_next;
                realized_dh_sum += realized;
            }
        }

        self.state.cumulative_mass_balance_m3 += realized_dh_sum * cell_area;
        self.state.calving_outflow_volume_m3 += calved_dh_sum * cell_area;
    }
}
