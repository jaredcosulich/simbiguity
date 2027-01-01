//! X-interface Bingham gravity-current face-flux evaluation in SIMD ([`F64x2`])
//! and single-face scalar form, plus shared face-flux recording for [`crate::LavaFlow`].

use simbiguity_math::float::abs;
use simbiguity_math::F64x2;

use crate::active_box::ActiveBox;
use crate::bingham::{self, H_DRY};
use crate::LavaFlow;

#[allow(clippy::too_many_arguments)]
#[cfg_attr(not(target_arch = "wasm32"), inline(always))]
#[cfg_attr(target_arch = "wasm32", inline(never))]
pub(crate) fn record_face_flux(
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
    any_flux: &mut bool,
) {
    if donor_h <= H_DRY || abs(d_eta) <= 1.0e-15 {
        *flux_slot = 0.0;
        return;
    }
    *flux_slot = q;
    if q != 0.0 {
        *any_flux = true;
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

/// Evaluates two adjacent X-directed faces `[ix, ix + 1]` in one row using [`F64x2`].
#[allow(clippy::too_many_arguments)]
#[inline(always)]
fn eval_x_face_pair_simd(
    ix: usize,
    inv_dx: f64,
    inv_dx_v: F64x2,
    inv_dz_v: F64x2,
    rho: f64,
    h_dry_v: F64x2,
    th_r: &[f64],
    eta_c: &[f64],
    eta_p: &[f64],
    eta_n: &[f64],
    mu_r: &[f64],
    tau_r: &[f64],
    fx_r: &mut [f64],
    out_r: &mut [f64],
    vx_r: &mut [f64],
    spd_r: &mut [f64],
    max_face_rate: &mut f64,
    any_flux: &mut bool,
) {
    let hl = F64x2::from_array([th_r[ix], th_r[ix + 1]]);
    let hr = F64x2::from_array([th_r[ix + 1], th_r[ix + 2]]);
    if !(hl.gt(h_dry_v) | hr.gt(h_dry_v)).any() {
        fx_r[ix] = 0.0;
        fx_r[ix + 1] = 0.0;
        return;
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
    let ty0 = tau_r[don0];
    let ty1 = tau_r[don1];
    #[cfg(not(target_arch = "wasm32"))]
    let (active0, active1) = {
        let rho_g = rho * bingham::GRAVITY;
        let a0 = dh0 > H_DRY && abs(de0) > 1.0e-15 && rho_g * fh0 > ty0;
        let a1 = dh1 > H_DRY && abs(de1) > 1.0e-15 && rho_g * fh1 > ty1;
        if !a0 && !a1 {
            fx_r[ix] = 0.0;
            fx_r[ix + 1] = 0.0;
            return;
        }
        (a0, a1)
    };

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
        F64x2::new(ty0, ty1),
    );
    #[cfg(not(target_arch = "wasm32"))]
    if !q_v.ne(F64x2::splat(0.0)).any() {
        fx_r[ix] = 0.0;
        fx_r[ix + 1] = 0.0;
        return;
    }
    let [q0, q1] = q_v.to_array();
    let [s0, s1] = spd_v.to_array();
    #[cfg(not(target_arch = "wasm32"))]
    if active0 && active1 && q0 != 0.0 && q1 != 0.0 {
        *any_flux = true;
        fx_r[ix] = q0;
        fx_r[ix + 1] = q1;
        let abs_q = q_v.abs();
        let abs_q_inv = abs_q * inv_dx_v;
        let [aq0, aq1] = abs_q_inv.to_array();
        out_r[don0] += aq0;
        out_r[don1] += aq1;
        let rates = abs_q_inv / d_eta.abs().max(F64x2::splat(1.0e-6));
        let [r0, r1] = rates.to_array();
        if r0 > *max_face_rate {
            *max_face_rate = r0;
        }
        if r1 > *max_face_rate {
            *max_face_rate = r1;
        }
        let v_faces = (q_v / F64x2::new(fh0, fh1)) * F64x2::splat(0.5);
        let [hv0, hv1] = v_faces.to_array();
        vx_r[ix] += hv0;
        vx_r[ix + 1] += hv0;
        vx_r[ix + 1] += hv1;
        vx_r[ix + 2] += hv1;
        if s0 > spd_r[don0] {
            spd_r[don0] = s0;
        }
        if s1 > spd_r[don1] {
            spd_r[don1] = s1;
        }
        return;
    }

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
        max_face_rate,
        any_flux,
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
        max_face_rate,
        any_flux,
    );
}

impl LavaFlow {
    /// Evaluates one scalar X-directed face at `(row, ix)`.
    #[allow(clippy::too_many_arguments)]
    #[cfg_attr(not(target_arch = "wasm32"), inline(always))]
    #[cfg_attr(target_arch = "wasm32", inline(never))]
    pub(crate) fn eval_x_face_scalar(
        &mut self,
        row: usize,
        f_row: usize,
        row_prev: usize,
        row_next: usize,
        ix: usize,
        inv_dx: f64,
        inv_dz_span: f64,
        rho: f64,
        max_face_rate: &mut f64,
        any_flux: &mut bool,
    ) {
        let il = row + ix;
        let ir = il + 1;
        let hl = self.state.thickness[il];
        let hr = self.state.thickness[ir];
        if hl <= H_DRY && hr <= H_DRY {
            self.flux_x[f_row + ix] = 0.0;
            return;
        }
        let d_eta = self.eta[ir] - self.eta[il];
        let (donor, donor_h) = if d_eta < 0.0 { (il, hl) } else { (ir, hr) };
        if donor_h <= H_DRY || abs(d_eta) <= 1.0e-15 {
            self.flux_x[f_row + ix] = 0.0;
            return;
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
            max_face_rate,
            any_flux,
        );
    }

    /// Evaluates Bingham fluxes across active X-directed interior faces
    /// touching `wb` using row slices and [`F64x2`], returning
    /// `(peak_diffusive_face_rate, any_nonzero_flux)`.
    #[cfg_attr(target_arch = "wasm32", inline(never))]
    pub(crate) fn compute_x_face_fluxes(&mut self, inv_dx: f64, wb: ActiveBox) -> (f64, bool) {
        let w = self.state.width;
        let h_rows = self.state.height;
        let x_stride = w - 1;
        let rho = self.params.density;
        let h_dry_v = F64x2::splat(H_DRY);
        let inv_dx_v = F64x2::splat(inv_dx);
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
            let inv_dz_v = F64x2::splat(inv_dz_span);

            let mut ix = fx0;
            {
                let th_r = &self.state.thickness[row..row + w];
                let eta_c = &self.eta[row..row + w];
                let eta_p = &self.eta[row_prev..row_prev + w];
                let eta_n = &self.eta[row_next..row_next + w];
                let mu_r = &self.mu_buf[row..row + w];
                let tau_r = &self.tau_buf[row..row + w];
                let fx_r = &mut self.flux_x[f_row..f_row + x_stride];
                let out_r = &mut self.outflow_rate[row..row + w];
                let vx_r = &mut self.state.vx[row..row + w];
                let spd_r = &mut self.speed_buf[row..row + w];

                while ix + 2 <= fx_end {
                    eval_x_face_pair_simd(
                        ix,
                        inv_dx,
                        inv_dx_v,
                        inv_dz_v,
                        rho,
                        h_dry_v,
                        th_r,
                        eta_c,
                        eta_p,
                        eta_n,
                        mu_r,
                        tau_r,
                        fx_r,
                        out_r,
                        vx_r,
                        spd_r,
                        &mut max_face_rate,
                        &mut any_flux,
                    );
                    ix += 2;
                }
            }
            if ix < fx_end {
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
}
