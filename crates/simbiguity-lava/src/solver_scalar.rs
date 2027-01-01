//! Bit-identical scalar reference solver passes backing [`crate::LavaFlow::step_scalar`].

use crate::active_box::{ActiveBox, RowSpan};
use crate::bingham::H_DRY;
use crate::solver::DIFFUSION_CFL;
use crate::solver_finalize::finalize_cell_scalar;
use crate::solver_rheology::{eval_cell_rheology, solid_rheology};
use crate::LavaFlow;

impl LavaFlow {
    #[cfg_attr(target_arch = "wasm32", inline(never))]
    pub(crate) fn prepare_substep_fields_scalar(&mut self, prep_box: ActiveBox) -> bool {
        let w = self.state.width;
        let params = self.params;
        let (solid_mu, solid_tau) = solid_rheology(&params);
        let mut any_wet = false;
        for iz in prep_box.min_z..=prep_box.max_z {
            let span = self.prep_rows[iz];
            if span.is_empty() {
                continue;
            }
            let lo = iz * w + span.min_x;
            let hi = iz * w + span.max_x + 1;
            for i in lo..hi {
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
                    eval_cell_rheology(
                        self.state.temperature[i],
                        &params,
                        solid_mu,
                        solid_tau,
                        &mut self.mu_buf[i],
                        &mut self.tau_buf[i],
                    );
                }
            }
        }
        any_wet
    }

    #[cfg_attr(target_arch = "wasm32", inline(never))]
    pub(crate) fn choose_substep_dt_scalar(
        &mut self,
        max_dt: f64,
        max_face_rate: f64,
        wb: ActiveBox,
    ) -> f64 {
        let w = self.state.width;
        let mut dt_sub = max_dt;
        if max_face_rate > 0.0 {
            let cfl_dt = DIFFUSION_CFL / max_face_rate;
            if cfl_dt < dt_sub {
                dt_sub = cfl_dt;
            }
        }
        for iz in wb.min_z..=wb.max_z {
            let span = self.wet_rows[iz];
            if span.is_empty() {
                continue;
            }
            let lo = iz * w + span.min_x;
            let hi = iz * w + span.max_x + 1;
            for i in lo..hi {
                let out_r = self.outflow_rate[i];
                if out_r > 0.0 {
                    let pos_dt = 0.45 * self.state.thickness[i] / out_r;
                    if pos_dt < dt_sub {
                        dt_sub = pos_dt;
                    }
                }
                self.outflow_rate[i] =
                    (self.state.crust[i] / self.state.thickness[i].max(H_DRY)).clamp(0.0, 1.0);
            }
        }
        dt_sub.max(1.0e-6).min(max_dt)
    }

    #[cfg_attr(target_arch = "wasm32", inline(never))]
    pub(crate) fn compute_x_face_fluxes_scalar(
        &mut self,
        inv_dx: f64,
        wb: ActiveBox,
    ) -> (f64, bool) {
        let w = self.state.width;
        let h_rows = self.state.height;
        let x_stride = w - 1;
        let rho = self.params.density;
        let mut max_face_rate = 0.0_f64;
        let mut any_flux = false;

        for iz in wb.min_z..=wb.max_z {
            let span = self.wet_rows[iz];
            if span.is_empty() {
                continue;
            }
            let fx0 = span.min_x.saturating_sub(1);
            let fx_end = span.max_x.min(w - 2) + 1;
            let row = iz * w;
            let f_row = iz * x_stride;
            let row_prev = iz.saturating_sub(1) * w;
            let row_next = (iz + 1).min(h_rows - 1) * w;
            let inv_dz_span = if iz == 0 || iz + 1 == h_rows {
                0.5 * inv_dx
            } else {
                0.25 * inv_dx
            };
            for ix in fx0..fx_end {
                self.eval_x_face_scalar(
                    row,
                    f_row,
                    row_prev,
                    row_next,
                    ix,
                    inv_dx,
                    inv_dz_span,
                    rho,
                    &mut max_face_rate,
                    &mut any_flux,
                );
            }
        }
        (max_face_rate, any_flux)
    }

    #[cfg_attr(target_arch = "wasm32", inline(never))]
    pub(crate) fn compute_z_face_fluxes_scalar(
        &mut self,
        inv_dx: f64,
        wb: ActiveBox,
    ) -> (f64, bool) {
        let w = self.state.width;
        let h_rows = self.state.height;
        let fz0 = wb.min_z.saturating_sub(1);
        let fz1 = wb.max_z.min(h_rows - 2);
        let rho = self.params.density;
        let mut max_face_rate = 0.0_f64;
        let mut any_flux = false;

        for iz in fz0..=fz1 {
            let span = self.wet_rows[iz].union(self.wet_rows[iz + 1]);
            if span.is_empty() {
                continue;
            }
            let row = iz * w;
            let next_row = row + w;
            for ix in span.min_x..=span.max_x {
                self.eval_z_face_scalar(
                    row,
                    next_row,
                    ix,
                    w,
                    inv_dx,
                    rho,
                    &mut max_face_rate,
                    &mut any_flux,
                );
            }
        }
        (max_face_rate, any_flux)
    }

    #[cfg_attr(target_arch = "wasm32", inline(never))]
    pub(crate) fn accumulate_x_face_updates_scalar(&mut self, scale: f64, wb: ActiveBox) {
        let w = self.state.width;
        let x_stride = w - 1;
        for iz in wb.min_z..=wb.max_z {
            let span = self.wet_rows[iz];
            if span.is_empty() {
                continue;
            }
            let fx0 = span.min_x.saturating_sub(1);
            let fx_end = span.max_x.min(w - 2) + 1;
            let row = iz * w;
            let f_row = iz * x_stride;
            for ix in fx0..fx_end {
                let q_x = self.flux_x[f_row + ix];
                if q_x != 0.0 {
                    let il = row + ix;
                    self.transfer_face_deltas_precomp(il, il + 1, q_x * scale);
                }
            }
        }
    }

    #[cfg_attr(target_arch = "wasm32", inline(never))]
    pub(crate) fn accumulate_z_face_updates_scalar(&mut self, scale: f64, wb: ActiveBox) {
        let w = self.state.width;
        let h_rows = self.state.height;
        let fz0 = wb.min_z.saturating_sub(1);
        let fz1 = wb.max_z.min(h_rows - 2);
        for iz in fz0..=fz1 {
            let span = self.wet_rows[iz].union(self.wet_rows[iz + 1]);
            if span.is_empty() {
                continue;
            }
            let row = iz * w;
            let next_row = row + w;
            for ix in span.min_x..=span.max_x {
                let q_z = self.flux_z[row + ix];
                if q_z != 0.0 {
                    self.transfer_face_deltas_precomp(row + ix, next_row + ix, q_z * scale);
                }
            }
        }
    }

    #[cfg_attr(target_arch = "wasm32", inline(never))]
    pub(crate) fn finalize_substep_cells_scalar(
        &mut self,
        dt_sub: f64,
        fin_box: ActiveBox,
    ) -> Option<ActiveBox> {
        let w = self.state.width;
        let params = self.params;
        let mut nx0 = usize::MAX;
        let mut nx1 = 0usize;
        let mut nz0 = usize::MAX;
        let mut nz1 = 0usize;

        for iz in fin_box.min_z..=fin_box.max_z {
            let span = self.fin_rows[iz];
            if span.is_empty() {
                self.wet_rows[iz] = RowSpan::EMPTY;
                continue;
            }
            let row = iz * w;
            let mut rx0 = usize::MAX;
            let mut rx1 = 0usize;
            for ix in span.min_x..=span.max_x {
                let i = row + ix;
                finalize_cell_scalar(
                    &mut self.state.thickness[i],
                    &mut self.state.temperature[i],
                    &mut self.state.crust[i],
                    self.dh[i],
                    self.d_ht[i],
                    self.d_hc[i],
                    self.speed_buf[i],
                    dt_sub,
                    &params,
                );
                if self.state.thickness[i] > H_DRY {
                    rx0 = rx0.min(ix);
                    rx1 = rx1.max(ix);
                }
            }
            if rx0 <= rx1 {
                self.wet_rows[iz] = RowSpan {
                    min_x: rx0,
                    max_x: rx1,
                };
                nx0 = nx0.min(rx0);
                nx1 = nx1.max(rx1);
                nz0 = nz0.min(iz);
                nz1 = iz;
            } else {
                self.wet_rows[iz] = RowSpan::EMPTY;
            }
        }
        ActiveBox::from_bounds(nx0, nx1, nz0, nz1)
    }
}
