//! Adaptive explicit finite-volume solver steps for [`crate::LavaFlow`].

use simbiguity_math::float::{abs, clamp_f64};

use crate::bingham::{self, bingham_flux, sin_slope, H_DRY};
use crate::cooling::cool_and_grow_crust;
use crate::rheology::{effective_viscosity, yield_stress};
use crate::state::Boundary;
use crate::LavaFlow;

/// Diffusive CFL safety number (`<= 0.25` for 2D explicit monotonicity).
const DIFFUSION_CFL: f64 = 0.22;

impl LavaFlow {
    /// Advances the Bingham gravity-current and thermal fields by one adaptive
    /// explicit substep up to `max_dt`, returning the actual `dt_sub` taken.
    pub(crate) fn substep(&mut self, max_dt: f64) -> f64 {
        let dx = self.state.cell_size;
        let inv_dx = 1.0 / dx;
        let cell_area = dx * dx;

        if !self.prepare_substep_fields() {
            self.apply_vents_and_cool(max_dt, cell_area);
            return max_dt;
        }

        let max_x = self.compute_x_face_fluxes(inv_dx);
        let max_z = self.compute_z_face_fluxes(inv_dx);
        let dt_sub = self.choose_substep_dt(max_dt, max_x.max(max_z));
        let scale = dt_sub * inv_dx;

        self.accumulate_x_face_updates(scale);
        self.accumulate_z_face_updates(scale);

        if self.boundary == Boundary::Open {
            self.apply_open_boundaries(dt_sub, inv_dx, cell_area);
        }
        self.apply_vents_into_deltas(dt_sub, cell_area);
        self.finalize_substep_cells(dt_sub);

        dt_sub
    }

    /// Computes free-surface `eta`, resets scratch accumulators, evaluates
    /// per-cell rheology, and returns `true` if any cell is wet.
    fn prepare_substep_fields(&mut self) -> bool {
        let n = self.state.width * self.state.height;
        let params = self.params;
        let mut any_wet = false;
        for i in 0..n {
            let th = self.state.thickness[i];
            self.eta[i] = self.state.bed[i] + th;
            self.outflow_rate[i] = 0.0;
            self.dh[i] = 0.0;
            self.d_ht[i] = 0.0;
            self.d_hc[i] = 0.0;
            self.state.vx[i] = 0.0;
            self.state.vz[i] = 0.0;
            self.speed_buf[i] = 0.0;
            if th > H_DRY {
                any_wet = true;
                let t = self.state.temperature[i];
                self.mu_buf[i] = effective_viscosity(t, &params);
                self.tau_buf[i] = yield_stress(t, &params);
            }
        }
        any_wet
    }

    /// Evaluates Bingham fluxes across all X-directed interior faces, returning
    /// the peak diffusive face rate for CFL step sizing.
    fn compute_x_face_fluxes(&mut self, inv_dx: f64) -> f64 {
        let w = self.state.width;
        let h_rows = self.state.height;
        let x_stride = w - 1;
        let rho = self.params.density;
        let mut max_face_rate = 0.0_f64;

        for iz in 0..h_rows {
            let row = iz * w;
            let f_row = iz * x_stride;
            let row_prev = iz.saturating_sub(1) * w;
            let row_next = (iz + 1).min(h_rows - 1) * w;
            let inv_dz_span = if iz == 0 || iz + 1 == h_rows {
                0.5 * inv_dx
            } else {
                0.25 * inv_dx
            };

            for ix in 0..x_stride {
                let il = row + ix;
                let ir = il + 1;
                let hl = self.state.thickness[il];
                let hr = self.state.thickness[ir];
                if hl <= H_DRY && hr <= H_DRY {
                    self.flux_x[f_row + ix] = 0.0;
                    continue;
                }
                let d_eta = self.eta[ir] - self.eta[il];
                let (donor, donor_h) = if d_eta < 0.0 { (il, hl) } else { (ir, hr) };
                if donor_h <= H_DRY || abs(d_eta) <= 1.0e-15 {
                    self.flux_x[f_row + ix] = 0.0;
                    continue;
                }
                let grad_n = d_eta * inv_dx;
                let grad_t = ((self.eta[row_next + ix] - self.eta[row_prev + ix])
                    + (self.eta[row_next + ix + 1] - self.eta[row_prev + ix + 1]))
                    * inv_dz_span;

                let (q_x, speed) = bingham::face_bingham_flux(
                    grad_n,
                    grad_t,
                    donor_h,
                    rho,
                    self.mu_buf[donor],
                    self.tau_buf[donor],
                );
                self.flux_x[f_row + ix] = q_x;
                if q_x != 0.0 {
                    let abs_q = abs(q_x);
                    self.outflow_rate[donor] += abs_q * inv_dx;
                    let face_rate = abs_q * inv_dx / abs(d_eta).max(1.0e-6);
                    if face_rate > max_face_rate {
                        max_face_rate = face_rate;
                    }
                    let vx_face = q_x / donor_h;
                    self.state.vx[il] += 0.5 * vx_face;
                    self.state.vx[ir] += 0.5 * vx_face;
                    if speed > self.speed_buf[donor] {
                        self.speed_buf[donor] = speed;
                    }
                }
            }
        }
        max_face_rate
    }

    /// Evaluates Bingham fluxes across all Z-directed interior faces, returning
    /// the peak diffusive face rate for CFL step sizing.
    fn compute_z_face_fluxes(&mut self, inv_dx: f64) -> f64 {
        let w = self.state.width;
        let h_rows = self.state.height;
        let rho = self.params.density;
        let mut max_face_rate = 0.0_f64;

        for iz in 0..(h_rows - 1) {
            let row = iz * w;
            let next_row = row + w;
            for ix in 0..w {
                let ib = row + ix;
                let ifront = next_row + ix;
                let hb = self.state.thickness[ib];
                let hf = self.state.thickness[ifront];
                if hb <= H_DRY && hf <= H_DRY {
                    self.flux_z[ib] = 0.0;
                    continue;
                }
                let d_eta = self.eta[ifront] - self.eta[ib];
                let (donor, donor_h) = if d_eta < 0.0 { (ib, hb) } else { (ifront, hf) };
                if donor_h <= H_DRY || abs(d_eta) <= 1.0e-15 {
                    self.flux_z[ib] = 0.0;
                    continue;
                }
                let grad_n = d_eta * inv_dx;
                let ixl = ix.saturating_sub(1);
                let ixr = (ix + 1).min(w - 1);
                let inv_dx_span = if ix == 0 || ix + 1 == w {
                    0.5 * inv_dx
                } else {
                    0.25 * inv_dx
                };
                let grad_t = ((self.eta[row + ixr] - self.eta[row + ixl])
                    + (self.eta[next_row + ixr] - self.eta[next_row + ixl]))
                    * inv_dx_span;

                let (q_z, speed) = bingham::face_bingham_flux(
                    grad_n,
                    grad_t,
                    donor_h,
                    rho,
                    self.mu_buf[donor],
                    self.tau_buf[donor],
                );
                self.flux_z[ib] = q_z;
                if q_z != 0.0 {
                    let abs_q = abs(q_z);
                    self.outflow_rate[donor] += abs_q * inv_dx;
                    let face_rate = abs_q * inv_dx / abs(d_eta).max(1.0e-6);
                    if face_rate > max_face_rate {
                        max_face_rate = face_rate;
                    }
                    let vz_face = q_z / donor_h;
                    self.state.vz[ib] += 0.5 * vz_face;
                    self.state.vz[ifront] += 0.5 * vz_face;
                    if speed > self.speed_buf[donor] {
                        self.speed_buf[donor] = speed;
                    }
                }
            }
        }
        max_face_rate
    }

    /// Selects a stable adaptive substep satisfying diffusive monotonicity and
    /// strict donor positivity without clipping fluxes.
    fn choose_substep_dt(&self, max_dt: f64, max_face_rate: f64) -> f64 {
        let n = self.state.width * self.state.height;
        let mut dt_sub = max_dt;
        if max_face_rate > 0.0 {
            let cfl_dt = DIFFUSION_CFL / max_face_rate;
            if cfl_dt < dt_sub {
                dt_sub = cfl_dt;
            }
        }
        for i in 0..n {
            let out_r = self.outflow_rate[i];
            if out_r > 0.0 {
                let pos_dt = 0.45 * self.state.thickness[i] / out_r;
                if pos_dt < dt_sub {
                    dt_sub = pos_dt;
                }
            }
        }
        dt_sub.max(1.0e-6).min(max_dt)
    }

    /// Accumulates conservative thickness, upwind enthalpy, and crust-volume
    /// transfers across X-directed faces.
    fn accumulate_x_face_updates(&mut self, scale: f64) {
        let w = self.state.width;
        let h_rows = self.state.height;
        let x_stride = w - 1;
        for iz in 0..h_rows {
            let row = iz * w;
            let f_row = iz * x_stride;
            for ix in 0..x_stride {
                let q_x = self.flux_x[f_row + ix];
                if q_x == 0.0 {
                    continue;
                }
                let il = row + ix;
                let ir = il + 1;
                self.transfer_face_deltas(il, ir, q_x * scale);
            }
        }
    }

    /// Accumulates conservative thickness, upwind enthalpy, and crust-volume
    /// transfers across Z-directed faces.
    fn accumulate_z_face_updates(&mut self, scale: f64) {
        let w = self.state.width;
        let h_rows = self.state.height;
        for iz in 0..(h_rows - 1) {
            let row = iz * w;
            let next_row = row + w;
            for ix in 0..w {
                let q_z = self.flux_z[row + ix];
                if q_z == 0.0 {
                    continue;
                }
                self.transfer_face_deltas(row + ix, next_row + ix, q_z * scale);
            }
        }
    }

    #[inline]
    fn transfer_face_deltas(&mut self, left: usize, right: usize, d_h: f64) {
        let donor = if d_h > 0.0 { left } else { right };
        let t_d = self.state.temperature[donor];
        let c_frac = clamp_f64(
            self.state.crust[donor] / self.state.thickness[donor].max(H_DRY),
            0.0,
            1.0,
        );
        self.dh[left] -= d_h;
        self.dh[right] += d_h;
        let d_ht = d_h * t_d;
        self.d_ht[left] -= d_ht;
        self.d_ht[right] += d_ht;
        let d_hc = d_h * c_frac;
        self.d_hc[left] -= d_hc;
        self.d_hc[right] += d_hc;
    }

    /// Injects active vents into `dh`/`d_ht` accumulators and tracks input volume.
    fn apply_vents_into_deltas(&mut self, dt_sub: f64, cell_area: f64) {
        let w = self.state.width;
        for v in &self.vents {
            if v.effusion_rate > 0.0 {
                let idx = v.z * w + v.x;
                let dv = v.effusion_rate * dt_sub;
                let dh_v = dv / cell_area;
                self.dh[idx] += dh_v;
                self.d_ht[idx] += dh_v * v.temperature;
                self.state.vent_input_volume_m3 += dv;
            }
        }
    }

    /// Updates `(h, T, crust)` for every cell and applies radiative/conductive cooling.
    fn finalize_substep_cells(&mut self, dt_sub: f64) {
        let n = self.state.width * self.state.height;
        let params = self.params;
        for i in 0..n {
            let h_old = self.state.thickness[i];
            let h_new = h_old + self.dh[i];
            if h_new <= H_DRY {
                self.state.thickness[i] = h_new.max(0.0);
                self.state.temperature[i] = params.ambient_temp;
                self.state.crust[i] = 0.0;
                continue;
            }
            let ht_old = if h_old > H_DRY {
                h_old * self.state.temperature[i]
            } else {
                0.0
            };
            let hc_old = if h_old > H_DRY {
                self.state.crust[i]
            } else {
                0.0
            };
            let t_adv = ((ht_old + self.d_ht[i]) / h_new).max(params.ambient_temp);
            let c_adv = clamp_f64(hc_old + self.d_hc[i], 0.0, h_new);
            let spd = self.speed_buf[i];
            let (t_new, c_new) = cool_and_grow_crust(t_adv, h_new, c_adv, spd, dt_sub, &params);
            self.state.thickness[i] = h_new;
            self.state.temperature[i] = t_new;
            self.state.crust[i] = c_new;
        }
    }

    /// Fast path when the entire grid starts dry: injects vents and cools them directly.
    fn apply_vents_and_cool(&mut self, dt_sub: f64, cell_area: f64) {
        let w = self.state.width;
        let params = self.params;
        for v in &self.vents {
            if v.effusion_rate > 0.0 {
                let idx = v.z * w + v.x;
                let dv = v.effusion_rate * dt_sub;
                let dh_v = dv / cell_area;
                let h_old = self.state.thickness[idx];
                let h_new = h_old + dh_v;
                let t_adv = if h_old > H_DRY {
                    (h_old * self.state.temperature[idx] + dh_v * v.temperature) / h_new
                } else {
                    v.temperature
                };
                let (t_new, c_new) =
                    cool_and_grow_crust(t_adv, h_new, self.state.crust[idx], 0.0, dt_sub, &params);
                self.state.thickness[idx] = h_new;
                self.state.temperature[idx] = t_new;
                self.state.crust[idx] = c_new;
                self.state.vent_input_volume_m3 += dv;
            }
        }
    }

    /// Drains wet perimeter cells down outward-sloping beds when [`Boundary::Open`].
    fn apply_open_boundaries(&mut self, dt_sub: f64, inv_dx: f64, cell_area: f64) {
        let w = self.state.width;
        let h_rows = self.state.height;
        let rho = self.params.density;
        let scale = dt_sub * inv_dx;

        let mut drain_edge = |edge_idx: usize, inner_idx: usize| {
            let h_e = self.state.thickness[edge_idx];
            if h_e <= H_DRY {
                return;
            }
            let bed_drop = self.state.bed[inner_idx] - self.state.bed[edge_idx];
            if bed_drop <= 0.0 {
                return;
            }
            let sin_a = sin_slope(bed_drop * inv_dx);
            let q = bingham_flux(
                rho,
                h_e,
                self.mu_buf[edge_idx],
                self.tau_buf[edge_idx],
                sin_a,
            );
            if q <= 0.0 {
                return;
            }
            let max_drain = (h_e + self.dh[edge_idx]).max(0.0) * 0.5;
            let drain_h = (q * scale).min(max_drain);
            if drain_h > 0.0 {
                let c_frac = clamp_f64(self.state.crust[edge_idx] / h_e, 0.0, 1.0);
                self.dh[edge_idx] -= drain_h;
                self.d_ht[edge_idx] -= drain_h * self.state.temperature[edge_idx];
                self.d_hc[edge_idx] -= drain_h * c_frac;
                self.state.outflow_volume_m3 += drain_h * cell_area;
            }
        };

        for iz in 0..h_rows {
            let row = iz * w;
            drain_edge(row, row + 1);
            drain_edge(row + w - 1, row + w - 2);
        }
        for ix in 1..(w - 1) {
            drain_edge(ix, w + ix);
            drain_edge((h_rows - 1) * w + ix, (h_rows - 2) * w + ix);
        }
    }
}
