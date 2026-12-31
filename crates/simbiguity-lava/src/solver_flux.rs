//! X- and Z-interface Bingham gravity-current face-flux evaluation in SIMD
//! ([`F64x2`]) and bit-identical scalar forms for [`crate::LavaFlow`].

use simbiguity_math::float::{abs, clamp_f64};
use simbiguity_math::F64x2;

use crate::bingham::{self, bingham_flux, sin_slope, H_DRY};
use crate::LavaFlow;

#[allow(clippy::too_many_arguments)]
#[cfg_attr(not(target_arch = "wasm32"), inline(always))]
fn record_face_flux(
    q: f64,
    speed: f64,
    d_eta: f64,
    donor_h: f64,
    face_h: f64,
    inv_dx: f64,
    don: usize,
    i_a: usize,
    i_b: usize,
    flux_slot: &mut f64,
    outflow_rate: &mut [f64],
    vel: &mut [f64],
    speed_buf: &mut [f64],
    max_face_rate: &mut f64,
) {
    if donor_h <= H_DRY || abs(d_eta) <= 1.0e-15 {
        *flux_slot = 0.0;
        return;
    }
    *flux_slot = q;
    if q != 0.0 {
        let abs_q = abs(q);
        outflow_rate[don] += abs_q * inv_dx;
        let face_rate = abs_q * inv_dx / abs(d_eta).max(1.0e-6);
        if face_rate > *max_face_rate {
            *max_face_rate = face_rate;
        }
        let v_face = q / face_h;
        vel[i_a] += 0.5 * v_face;
        vel[i_b] += 0.5 * v_face;
        if speed > speed_buf[don] {
            speed_buf[don] = speed;
        }
    }
}

impl LavaFlow {
    /// Evaluates Bingham fluxes across all X-directed interior faces using
    /// row slices and [`F64x2`], returning the peak diffusive face rate.
    pub(crate) fn compute_x_face_fluxes(&mut self, inv_dx: f64) -> f64 {
        let w = self.state.width;
        let h_rows = self.state.height;
        let x_stride = w - 1;
        let rho = self.params.density;
        let h_dry_v = F64x2::splat(H_DRY);
        let inv_dx_v = F64x2::splat(inv_dx);
        let mut max_face_rate = 0.0_f64;

        let thick = &self.state.thickness;
        let eta = &self.eta;
        let mu = &self.mu_buf;
        let tau = &self.tau_buf;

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
            let inv_dz_v = F64x2::splat(inv_dz_span);

            let th_r = &thick[row..row + w];
            let eta_c = &eta[row..row + w];
            let eta_p = &eta[row_prev..row_prev + w];
            let eta_n = &eta[row_next..row_next + w];
            let mu_r = &mu[row..row + w];
            let tau_r = &tau[row..row + w];
            let fx_r = &mut self.flux_x[f_row..f_row + x_stride];
            let out_r = &mut self.outflow_rate[row..row + w];
            let vx_r = &mut self.state.vx[row..row + w];
            let spd_r = &mut self.speed_buf[row..row + w];

            let mut ix = 0;
            while ix + 2 <= x_stride {
                let hl = F64x2::from_array([th_r[ix], th_r[ix + 1]]);
                let hr = F64x2::from_array([th_r[ix + 1], th_r[ix + 2]]);
                if !(hl.gt(h_dry_v) | hr.gt(h_dry_v)).any() {
                    fx_r[ix] = 0.0;
                    fx_r[ix + 1] = 0.0;
                    ix += 2;
                    continue;
                }
                let d_eta = F64x2::from_array([eta_c[ix + 1], eta_c[ix + 2]])
                    - F64x2::from_array([eta_c[ix], eta_c[ix + 1]]);
                let [de0, de1] = d_eta.to_array();
                let don0 = if de0 < 0.0 { ix } else { ix + 1 };
                let don1 = if de1 < 0.0 { ix + 1 } else { ix + 2 };
                let dh0 = th_r[don0];
                let dh1 = th_r[don1];
                let fh0 = (0.5 * (th_r[ix] + th_r[ix + 1])).min(dh0);
                let fh1 = (0.5 * (th_r[ix + 1] + th_r[ix + 2])).min(dh1);

                let grad_n = d_eta * inv_dx_v;
                let en0 = F64x2::from_array([eta_n[ix], eta_n[ix + 1]]);
                let ep0 = F64x2::from_array([eta_p[ix], eta_p[ix + 1]]);
                let en1 = F64x2::from_array([eta_n[ix + 1], eta_n[ix + 2]]);
                let ep1 = F64x2::from_array([eta_p[ix + 1], eta_p[ix + 2]]);
                let grad_t = ((en0 - ep0) + (en1 - ep1)) * inv_dz_v;

                let (q_v, spd_v) = bingham::face_bingham_flux_x2(
                    grad_n,
                    grad_t,
                    F64x2::new(fh0, fh1),
                    rho,
                    F64x2::new(mu_r[don0], mu_r[don1]),
                    F64x2::new(tau_r[don0], tau_r[don1]),
                );
                let [q0, q1] = q_v.to_array();
                let [s0, s1] = spd_v.to_array();

                record_face_flux(
                    q0,
                    s0,
                    de0,
                    dh0,
                    fh0,
                    inv_dx,
                    don0,
                    ix,
                    ix + 1,
                    &mut fx_r[ix],
                    out_r,
                    vx_r,
                    spd_r,
                    &mut max_face_rate,
                );
                record_face_flux(
                    q1,
                    s1,
                    de1,
                    dh1,
                    fh1,
                    inv_dx,
                    don1,
                    ix + 1,
                    ix + 2,
                    &mut fx_r[ix + 1],
                    out_r,
                    vx_r,
                    spd_r,
                    &mut max_face_rate,
                );
                ix += 2;
            }

            if ix < x_stride {
                let hl = th_r[ix];
                let hr = th_r[ix + 1];
                if hl <= H_DRY && hr <= H_DRY {
                    fx_r[ix] = 0.0;
                } else {
                    let d_eta = eta_c[ix + 1] - eta_c[ix];
                    let (don, donor_h) = if d_eta < 0.0 { (ix, hl) } else { (ix + 1, hr) };
                    if donor_h <= H_DRY || abs(d_eta) <= 1.0e-15 {
                        fx_r[ix] = 0.0;
                    } else {
                        let face_h = (0.5 * (hl + hr)).min(donor_h);
                        let grad_n = d_eta * inv_dx;
                        let grad_t = ((eta_n[ix] - eta_p[ix]) + (eta_n[ix + 1] - eta_p[ix + 1]))
                            * inv_dz_span;
                        let (q_x, speed) = bingham::face_bingham_flux(
                            grad_n, grad_t, face_h, rho, mu_r[don], tau_r[don],
                        );
                        record_face_flux(
                            q_x,
                            speed,
                            d_eta,
                            donor_h,
                            face_h,
                            inv_dx,
                            don,
                            ix,
                            ix + 1,
                            &mut fx_r[ix],
                            out_r,
                            vx_r,
                            spd_r,
                            &mut max_face_rate,
                        );
                    }
                }
            }
        }
        max_face_rate
    }

    pub(crate) fn compute_x_face_fluxes_scalar(&mut self, inv_dx: f64) -> f64 {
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
                let face_h = (0.5 * (hl + hr)).min(donor_h);
                let grad_n = d_eta * inv_dx;
                let grad_t = ((self.eta[row_next + ix] - self.eta[row_prev + ix])
                    + (self.eta[row_next + ix + 1] - self.eta[row_prev + ix + 1]))
                    * inv_dz_span;
                let (q_x, speed) = bingham::face_bingham_flux(
                    grad_n,
                    grad_t,
                    face_h,
                    rho,
                    self.mu_buf[donor],
                    self.tau_buf[donor],
                );
                record_face_flux(
                    q_x,
                    speed,
                    d_eta,
                    donor_h,
                    face_h,
                    inv_dx,
                    donor,
                    il,
                    ir,
                    &mut self.flux_x[f_row + ix],
                    &mut self.outflow_rate,
                    &mut self.state.vx,
                    &mut self.speed_buf,
                    &mut max_face_rate,
                );
            }
        }
        max_face_rate
    }

    #[allow(clippy::too_many_arguments)]
    #[cfg_attr(not(target_arch = "wasm32"), inline(always))]
    fn eval_z_face_scalar(
        &mut self,
        row: usize,
        next_row: usize,
        ix: usize,
        w: usize,
        inv_dx: f64,
        rho: f64,
        max_face_rate: &mut f64,
    ) {
        let ib = row + ix;
        let ifront = next_row + ix;
        let hb = self.state.thickness[ib];
        let hf = self.state.thickness[ifront];
        if hb <= H_DRY && hf <= H_DRY {
            self.flux_z[ib] = 0.0;
            return;
        }
        let d_eta = self.eta[ifront] - self.eta[ib];
        let (donor, donor_h) = if d_eta < 0.0 { (ib, hb) } else { (ifront, hf) };
        if donor_h <= H_DRY || abs(d_eta) <= 1.0e-15 {
            self.flux_z[ib] = 0.0;
            return;
        }
        let face_h = (0.5 * (hb + hf)).min(donor_h);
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
            face_h,
            rho,
            self.mu_buf[donor],
            self.tau_buf[donor],
        );
        record_face_flux(
            q_z,
            speed,
            d_eta,
            donor_h,
            face_h,
            inv_dx,
            donor,
            ib,
            ifront,
            &mut self.flux_z[ib],
            &mut self.outflow_rate,
            &mut self.state.vz,
            &mut self.speed_buf,
            max_face_rate,
        );
    }

    /// Evaluates Bingham fluxes across all Z-directed interior faces using
    /// row slices and [`F64x2`], returning the peak diffusive face rate.
    pub(crate) fn compute_z_face_fluxes(&mut self, inv_dx: f64) -> f64 {
        let w = self.state.width;
        let h_rows = self.state.height;
        let rho = self.params.density;
        let h_dry_v = F64x2::splat(H_DRY);
        let inv_dx_v = F64x2::splat(inv_dx);
        let q_inv_dx_v = F64x2::splat(0.25 * inv_dx);
        let mut max_face_rate = 0.0_f64;
        let simd_len = (w - 2) & !1;

        for iz in 0..(h_rows - 1) {
            let row = iz * w;
            let next_row = row + w;

            self.eval_z_face_scalar(row, next_row, 0, w, inv_dx, rho, &mut max_face_rate);

            let mut off = 0;
            while off + 2 <= simd_len {
                let ix = 1 + off;
                let th_b = &self.state.thickness[row..row + w];
                let th_f = &self.state.thickness[next_row..next_row + w];
                let hb = F64x2::from_array([th_b[ix], th_b[ix + 1]]);
                let hf = F64x2::from_array([th_f[ix], th_f[ix + 1]]);
                if !(hb.gt(h_dry_v) | hf.gt(h_dry_v)).any() {
                    self.flux_z[row + ix] = 0.0;
                    self.flux_z[row + ix + 1] = 0.0;
                    off += 2;
                    continue;
                }
                let eta_b = &self.eta[row..row + w];
                let eta_f = &self.eta[next_row..next_row + w];
                let d_eta = F64x2::from_array([eta_f[ix], eta_f[ix + 1]])
                    - F64x2::from_array([eta_b[ix], eta_b[ix + 1]]);
                let [de0, de1] = d_eta.to_array();
                let b0 = de0 < 0.0;
                let b1 = de1 < 0.0;
                let dh0 = if b0 { th_b[ix] } else { th_f[ix] };
                let dh1 = if b1 { th_b[ix + 1] } else { th_f[ix + 1] };
                let fh0 = (0.5 * (th_b[ix] + th_f[ix])).min(dh0);
                let fh1 = (0.5 * (th_b[ix + 1] + th_f[ix + 1])).min(dh1);
                let don0 = if b0 { row + ix } else { next_row + ix };
                let don1 = if b1 { row + ix + 1 } else { next_row + ix + 1 };

                let grad_n = d_eta * inv_dx_v;
                let eb_r = F64x2::from_array([eta_b[ix + 1], eta_b[ix + 2]]);
                let eb_l = F64x2::from_array([eta_b[ix - 1], eta_b[ix]]);
                let ef_r = F64x2::from_array([eta_f[ix + 1], eta_f[ix + 2]]);
                let ef_l = F64x2::from_array([eta_f[ix - 1], eta_f[ix]]);
                let grad_t = ((eb_r - eb_l) + (ef_r - ef_l)) * q_inv_dx_v;

                let (q_v, spd_v) = bingham::face_bingham_flux_x2(
                    grad_n,
                    grad_t,
                    F64x2::new(fh0, fh1),
                    rho,
                    F64x2::new(self.mu_buf[don0], self.mu_buf[don1]),
                    F64x2::new(self.tau_buf[don0], self.tau_buf[don1]),
                );
                let [q0, q1] = q_v.to_array();
                let [s0, s1] = spd_v.to_array();

                record_face_flux(
                    q0,
                    s0,
                    de0,
                    dh0,
                    fh0,
                    inv_dx,
                    don0,
                    row + ix,
                    next_row + ix,
                    &mut self.flux_z[row + ix],
                    &mut self.outflow_rate,
                    &mut self.state.vz,
                    &mut self.speed_buf,
                    &mut max_face_rate,
                );
                record_face_flux(
                    q1,
                    s1,
                    de1,
                    dh1,
                    fh1,
                    inv_dx,
                    don1,
                    row + ix + 1,
                    next_row + ix + 1,
                    &mut self.flux_z[row + ix + 1],
                    &mut self.outflow_rate,
                    &mut self.state.vz,
                    &mut self.speed_buf,
                    &mut max_face_rate,
                );
                off += 2;
            }

            for ix in (1 + simd_len)..w {
                self.eval_z_face_scalar(row, next_row, ix, w, inv_dx, rho, &mut max_face_rate);
            }
        }
        max_face_rate
    }

    pub(crate) fn compute_z_face_fluxes_scalar(&mut self, inv_dx: f64) -> f64 {
        let w = self.state.width;
        let h_rows = self.state.height;
        let rho = self.params.density;
        let mut max_face_rate = 0.0_f64;

        for iz in 0..(h_rows - 1) {
            let row = iz * w;
            let next_row = row + w;
            for ix in 0..w {
                self.eval_z_face_scalar(row, next_row, ix, w, inv_dx, rho, &mut max_face_rate);
            }
        }
        max_face_rate
    }

    pub(crate) fn apply_open_boundaries(&mut self, dt_sub: f64, inv_dx: f64, cell_area: f64) {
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
