//! Z-interface Bingham gravity-current face-flux evaluation in SIMD ([`F64x2`])
//! and single-face scalar form for [`crate::LavaFlow`].

use simbiguity_math::float::abs;
use simbiguity_math::F64x2;

use crate::active_box::ActiveBox;
use crate::bingham::{self, H_DRY};
use crate::solver_flux::record_face_flux;
use crate::LavaFlow;

/// Borrowed adjacent-row slices for Z-interface face-flux evaluation.
#[cfg(not(target_arch = "wasm32"))]
struct ZFaceRows<'a> {
    th_b: &'a [f64],
    th_f: &'a [f64],
    eta_b: &'a [f64],
    eta_f: &'a [f64],
    mu_b: &'a [f64],
    mu_f: &'a [f64],
    tau_b: &'a [f64],
    tau_f: &'a [f64],
    fz_r: &'a mut [f64],
    out_b: &'a mut [f64],
    out_f: &'a mut [f64],
    vz_b: &'a mut [f64],
    vz_f: &'a mut [f64],
    spd_b: &'a mut [f64],
    spd_f: &'a mut [f64],
}

/// Records one Z-directed face flux into row slices.
#[cfg(not(target_arch = "wasm32"))]
#[allow(clippy::too_many_arguments)]
#[inline(always)]
fn record_z_face_one(
    k: usize,
    q: f64,
    s: f64,
    de: f64,
    dh: f64,
    fh: f64,
    inv_dx: f64,
    is_b: bool,
    rows: &mut ZFaceRows<'_>,
    max_face_rate: &mut f64,
    any_flux: &mut bool,
) {
    if dh <= H_DRY || abs(de) <= 1.0e-15 {
        rows.fz_r[k] = 0.0;
        return;
    }
    rows.fz_r[k] = q;
    if q != 0.0 {
        *any_flux = true;
        let abs_q = abs(q);
        let face_rate = abs_q * inv_dx / abs(de).max(1.0e-6);
        if face_rate > *max_face_rate {
            *max_face_rate = face_rate;
        }
        let hv = 0.5 * (q / fh);
        rows.vz_b[k] += hv;
        rows.vz_f[k] += hv;
        if is_b {
            rows.out_b[k] += abs_q * inv_dx;
            if s > rows.spd_b[k] {
                rows.spd_b[k] = s;
            }
        } else {
            rows.out_f[k] += abs_q * inv_dx;
            if s > rows.spd_f[k] {
                rows.spd_f[k] = s;
            }
        }
    }
}

/// Evaluates two adjacent Z-directed faces `[ix, ix + 1]` between `row` and
/// `next_row` using [`F64x2`] row slices.
#[cfg(not(target_arch = "wasm32"))]
#[allow(clippy::too_many_arguments)]
#[cfg_attr(not(target_arch = "wasm32"), inline(always))]
#[cfg_attr(target_arch = "wasm32", inline(never))]
fn eval_z_face_pair_simd(
    ix: usize,
    inv_dx: f64,
    inv_dx_v: F64x2,
    q_inv_dx_v: F64x2,
    rho: f64,
    h_dry_v: F64x2,
    rows: &mut ZFaceRows<'_>,
    max_face_rate: &mut f64,
    any_flux: &mut bool,
) {
    let hb = F64x2::from_array([rows.th_b[ix], rows.th_b[ix + 1]]);
    let hf = F64x2::from_array([rows.th_f[ix], rows.th_f[ix + 1]]);
    if !(hb.gt(h_dry_v) | hf.gt(h_dry_v)).any() {
        rows.fz_r[ix] = 0.0;
        rows.fz_r[ix + 1] = 0.0;
        return;
    }
    let d_eta = F64x2::from_array([rows.eta_f[ix], rows.eta_f[ix + 1]])
        - F64x2::from_array([rows.eta_b[ix], rows.eta_b[ix + 1]]);
    let [de0, de1] = d_eta.to_array();
    let b0 = de0 < 0.0;
    let b1 = de1 < 0.0;
    let dh0 = if b0 { rows.th_b[ix] } else { rows.th_f[ix] };
    let dh1 = if b1 {
        rows.th_b[ix + 1]
    } else {
        rows.th_f[ix + 1]
    };
    let fh0 = (0.5 * (rows.th_b[ix] + rows.th_f[ix])).min(dh0);
    let fh1 = (0.5 * (rows.th_b[ix + 1] + rows.th_f[ix + 1])).min(dh1);
    let rho_g = rho * bingham::GRAVITY;
    let ty0 = if b0 { rows.tau_b[ix] } else { rows.tau_f[ix] };
    let ty1 = if b1 {
        rows.tau_b[ix + 1]
    } else {
        rows.tau_f[ix + 1]
    };
    let active0 = dh0 > H_DRY && abs(de0) > 1.0e-15 && rho_g * fh0 > ty0;
    let active1 = dh1 > H_DRY && abs(de1) > 1.0e-15 && rho_g * fh1 > ty1;
    if !active0 && !active1 {
        rows.fz_r[ix] = 0.0;
        rows.fz_r[ix + 1] = 0.0;
        return;
    }

    let grad_n = d_eta * inv_dx_v;
    let eb_r = F64x2::from_array([rows.eta_b[ix + 1], rows.eta_b[ix + 2]]);
    let eb_l = F64x2::from_array([rows.eta_b[ix - 1], rows.eta_b[ix]]);
    let ef_r = F64x2::from_array([rows.eta_f[ix + 1], rows.eta_f[ix + 2]]);
    let ef_l = F64x2::from_array([rows.eta_f[ix - 1], rows.eta_f[ix]]);
    let grad_t = ((eb_r - eb_l) + (ef_r - ef_l)) * q_inv_dx_v;

    let m0 = if b0 { rows.mu_b[ix] } else { rows.mu_f[ix] };
    let m1 = if b1 {
        rows.mu_b[ix + 1]
    } else {
        rows.mu_f[ix + 1]
    };
    let (q_v, spd_v) = bingham::face_bingham_flux_x2(
        grad_n,
        grad_t,
        F64x2::new(fh0, fh1),
        rho,
        F64x2::new(m0, m1),
        F64x2::new(ty0, ty1),
    );
    if !q_v.ne(F64x2::splat(0.0)).any() {
        rows.fz_r[ix] = 0.0;
        rows.fz_r[ix + 1] = 0.0;
        return;
    }
    let [q0, q1] = q_v.to_array();
    let [s0, s1] = spd_v.to_array();
    #[cfg(not(target_arch = "wasm32"))]
    if active0 && active1 && q0 != 0.0 && q1 != 0.0 {
        *any_flux = true;
        rows.fz_r[ix] = q0;
        rows.fz_r[ix + 1] = q1;
        let abs_q_inv = q_v.abs() * inv_dx_v;
        let [aq0, aq1] = abs_q_inv.to_array();
        if b0 {
            rows.out_b[ix] += aq0;
            rows.spd_b[ix] = rows.spd_b[ix].max(s0);
        } else {
            rows.out_f[ix] += aq0;
            rows.spd_f[ix] = rows.spd_f[ix].max(s0);
        }
        if b1 {
            rows.out_b[ix + 1] += aq1;
            rows.spd_b[ix + 1] = rows.spd_b[ix + 1].max(s1);
        } else {
            rows.out_f[ix + 1] += aq1;
            rows.spd_f[ix + 1] = rows.spd_f[ix + 1].max(s1);
        }
        let rates = abs_q_inv / d_eta.abs().max(F64x2::splat(1.0e-6));
        let [r0, r1] = rates.to_array();
        *max_face_rate = (*max_face_rate).max(r0).max(r1);
        let [hv0, hv1] = ((q_v / F64x2::new(fh0, fh1)) * F64x2::splat(0.5)).to_array();
        rows.vz_b[ix] += hv0;
        rows.vz_f[ix] += hv0;
        rows.vz_b[ix + 1] += hv1;
        rows.vz_f[ix + 1] += hv1;
        return;
    }

    record_z_face_one(
        ix,
        q0,
        s0,
        de0,
        dh0,
        fh0,
        inv_dx,
        b0,
        rows,
        max_face_rate,
        any_flux,
    );
    record_z_face_one(
        ix + 1,
        q1,
        s1,
        de1,
        dh1,
        fh1,
        inv_dx,
        b1,
        rows,
        max_face_rate,
        any_flux,
    );
}

impl LavaFlow {
    /// Evaluates one scalar Z-directed face between `row` and `next_row` at `ix`.
    #[allow(clippy::too_many_arguments)]
    #[cfg_attr(not(target_arch = "wasm32"), inline(always))]
    #[cfg_attr(target_arch = "wasm32", inline(never))]
    pub(crate) fn eval_z_face_scalar(
        &mut self,
        row: usize,
        next_row: usize,
        ix: usize,
        w: usize,
        inv_dx: f64,
        rho: f64,
        max_face_rate: &mut f64,
        any_flux: &mut bool,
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
            any_flux,
        );
    }

    /// Evaluates two adjacent Z-directed faces `[ix, ix + 1]` on `wasm32`
    /// reusing [`record_face_flux`] to avoid duplicating scalar face-recording code.
    #[cfg(target_arch = "wasm32")]
    #[allow(clippy::too_many_arguments)]
    #[inline(always)]
    fn eval_z_face_pair_wasm(
        &mut self,
        row: usize,
        next_row: usize,
        ix: usize,
        w: usize,
        inv_dx: f64,
        inv_dx_v: F64x2,
        q_inv_dx_v: F64x2,
        rho: f64,
        h_dry_v: F64x2,
        max_face_rate: &mut f64,
        any_flux: &mut bool,
    ) {
        let th_b = &self.state.thickness[row..row + w];
        let th_f = &self.state.thickness[next_row..next_row + w];
        let hb = F64x2::from_array([th_b[ix], th_b[ix + 1]]);
        let hf = F64x2::from_array([th_f[ix], th_f[ix + 1]]);
        if !(hb.gt(h_dry_v) | hf.gt(h_dry_v)).any() {
            self.flux_z[row + ix] = 0.0;
            self.flux_z[row + ix + 1] = 0.0;
            return;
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
            row + ix + 1,
            next_row + ix + 1,
            &mut self.flux_z[row + ix + 1],
            &mut self.outflow_rate,
            &mut self.state.vz,
            &mut self.speed_buf,
            max_face_rate,
            any_flux,
        );
    }

    /// Evaluates Bingham fluxes across active Z-directed interior faces
    /// touching `wb` using row slices and [`F64x2`], returning
    /// `(peak_diffusive_face_rate, any_nonzero_flux)`.
    #[cfg_attr(target_arch = "wasm32", inline(never))]
    pub(crate) fn compute_z_face_fluxes(&mut self, inv_dx: f64, wb: ActiveBox) -> (f64, bool) {
        let w = self.state.width;
        let h_rows = self.state.height;
        let fz0 = wb.min_z.saturating_sub(1);
        let fz1 = wb.max_z.min(h_rows - 2);
        let rho = self.params.density;
        let h_dry_v = F64x2::splat(H_DRY);
        let inv_dx_v = F64x2::splat(inv_dx);
        let q_inv_dx_v = F64x2::splat(0.25 * inv_dx);
        let mut max_face_rate = 0.0_f64;
        let mut any_flux = false;

        for iz in fz0..=fz1 {
            let span = self.wet_rows[iz].union(self.wet_rows[iz + 1]);
            if span.is_empty() {
                continue;
            }
            let row = iz * w;
            let next_row = row + w;
            let ix_lo = span.min_x.max(1);
            let ix_hi = span.max_x.min(w - 2);

            if span.min_x == 0 {
                self.eval_z_face_scalar(
                    row,
                    next_row,
                    0,
                    w,
                    inv_dx,
                    rho,
                    &mut max_face_rate,
                    &mut any_flux,
                );
            }
            if ix_lo <= ix_hi {
                let ix_end = ix_hi + 1;
                let mut ix = ix_lo;
                #[cfg(target_arch = "wasm32")]
                while ix + 2 <= ix_end {
                    self.eval_z_face_pair_wasm(
                        row,
                        next_row,
                        ix,
                        w,
                        inv_dx,
                        inv_dx_v,
                        q_inv_dx_v,
                        rho,
                        h_dry_v,
                        &mut max_face_rate,
                        &mut any_flux,
                    );
                    ix += 2;
                }
                #[cfg(not(target_arch = "wasm32"))]
                {
                    let (out_lo, out_hi) = self.outflow_rate.split_at_mut(next_row);
                    let (vz_lo, vz_hi) = self.state.vz.split_at_mut(next_row);
                    let (spd_lo, spd_hi) = self.speed_buf.split_at_mut(next_row);
                    let mut rows = ZFaceRows {
                        th_b: &self.state.thickness[row..row + w],
                        th_f: &self.state.thickness[next_row..next_row + w],
                        eta_b: &self.eta[row..row + w],
                        eta_f: &self.eta[next_row..next_row + w],
                        mu_b: &self.mu_buf[row..row + w],
                        mu_f: &self.mu_buf[next_row..next_row + w],
                        tau_b: &self.tau_buf[row..row + w],
                        tau_f: &self.tau_buf[next_row..next_row + w],
                        fz_r: &mut self.flux_z[row..row + w],
                        out_b: &mut out_lo[row..row + w],
                        out_f: &mut out_hi[..w],
                        vz_b: &mut vz_lo[row..row + w],
                        vz_f: &mut vz_hi[..w],
                        spd_b: &mut spd_lo[row..row + w],
                        spd_f: &mut spd_hi[..w],
                    };

                    while ix + 2 <= ix_end {
                        eval_z_face_pair_simd(
                            ix,
                            inv_dx,
                            inv_dx_v,
                            q_inv_dx_v,
                            rho,
                            h_dry_v,
                            &mut rows,
                            &mut max_face_rate,
                            &mut any_flux,
                        );
                        ix += 2;
                    }
                }
                if ix < ix_end {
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
            if span.max_x == w - 1 {
                self.eval_z_face_scalar(
                    row,
                    next_row,
                    w - 1,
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
}
