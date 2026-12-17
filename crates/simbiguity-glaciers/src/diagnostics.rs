//! Diagnostic surface-velocity, basal-sliding, abrasion, and mass-balance field
//! updates for [`crate::Glacier`].

use simbiguity_math::float::sqrt;
use simbiguity_math::stencil::{gradient_2d, map_slice, zip2_slice, Halo};
use simbiguity_math::F64x2;

use crate::glacier::Glacier;
use crate::sia::{sin_slope, slab_surface_velocity, GLEN_N, GRAVITY, H_DRY, ICE_DENSITY};
use crate::sliding::{abrasion_rate, basal_sliding_speed};

impl Glacier {
    pub(crate) fn refresh_mass_balance_field(&mut self) {
        let n = self.state.bed.len();
        let bal = self.params.balance;
        zip2_slice(
            &self.state.bed[..n],
            &self.state.thickness[..n],
            &mut self.state.mass_balance[..n],
            |b, h| bal.balance_rate_m_per_s_x2(b + h),
            |b, h| bal.balance_rate_m_per_s(b + h),
        );
    }

    pub(crate) fn refresh_diagnostics(&mut self) {
        if !simbiguity_math::stencil::HAS_HW_SIMD {
            self.refresh_diagnostics_scalar();
            return;
        }
        let w = self.state.width;
        let h_rows = self.state.height;
        let n = w * h_rows;
        let inv_dx = 1.0 / self.state.cell_size;
        let a = self.params.effective_rate_factor_a();
        let sliding = self.params.sliding;
        let bal = self.params.balance;

        zip2_slice(
            &self.state.bed[..n],
            &self.state.thickness[..n],
            &mut self.surface[..n],
            |b, h| b + h,
            |b, h| b + h,
        );
        map_slice(
            &self.surface[..n],
            &mut self.state.mass_balance[..n],
            |s| bal.balance_rate_m_per_s_x2(s),
            |s| bal.balance_rate_m_per_s(s),
        );

        gradient_2d(
            &self.surface[..n],
            &mut self.outflow[..n],
            &mut self.scale[..n],
            w,
            h_rows,
            inv_dx,
            Halo::CLAMP,
        );

        let thick = &self.state.thickness[..n];
        let gx_s = &self.outflow[..n];
        let gz_s = &self.scale[..n];
        let svx = &mut self.state.surface_vx[..n];
        let svz = &mut self.state.surface_vz[..n];
        let bsl = &mut self.state.basal_sliding[..n];
        let abr = &mut self.state.abrasion_rate[..n];

        let zero = F64x2::splat(0.0);
        let one = F64x2::splat(1.0);
        let h_dry_v = F64x2::splat(H_DRY);
        let rg_v = F64x2::splat(ICE_DENSITY * GRAVITY);
        let def_coeff = F64x2::splat(2.0 * a / (GLEN_N + 1.0));
        let fast_slide_m2 = (sliding.weertman_m - 2.0).abs() < 1e-12;
        let slide_c = F64x2::splat(sliding.sliding_coeff);
        let abr_c = F64x2::splat(sliding.abrasion_coeff);

        let mut i = 0;
        while i + 2 <= n {
            let th = F64x2::from_array([thick[i], thick[i + 1]]);
            let dsx = F64x2::from_array([gx_s[i], gx_s[i + 1]]);
            let dsz = F64x2::from_array([gz_s[i], gz_s[i + 1]]);
            let g2 = dsx * dsx + dsz * dsz;
            let active = th.gt(h_dry_v) & g2.gt(zero);
            if !active.any() {
                svx[i] = 0.0;
                svx[i + 1] = 0.0;
                svz[i] = 0.0;
                svz[i + 1] = 0.0;
                bsl[i] = 0.0;
                bsl[i + 1] = 0.0;
                abr[i] = 0.0;
                abr[i + 1] = 0.0;
                i += 2;
                continue;
            }
            let safe_g2 = F64x2::select(active, g2, one);
            let grad = safe_g2.sqrt();
            let sin_a = F64x2::select(active, grad / (one + grad * grad).sqrt(), zero);

            let rg_s = rg_v * sin_a;
            let h2 = th * th;
            let h4 = h2 * h2;
            let u_def = F64x2::select(
                active & sin_a.gt(zero) & F64x2::splat(a).gt(zero),
                def_coeff * (rg_s * rg_s * rg_s) * h4,
                zero,
            );
            let u_slide = if sliding.sliding_coeff <= 0.0 {
                zero
            } else if fast_slide_m2 {
                let tau = rg_v * th * sin_a;
                F64x2::select(active & sin_a.gt(zero), slide_c * tau * tau, zero)
            } else {
                let [t0, t1] = th.to_array();
                let [s0, s1] = sin_a.to_array();
                F64x2::new(
                    basal_sliding_speed(t0, s0, &sliding),
                    basal_sliding_speed(t1, s1, &sliding),
                )
            };
            let u_surf = u_def + u_slide;
            let inv_grad = one / grad;
            let vx_v = F64x2::select(active, -u_surf * dsx * inv_grad, zero);
            let vz_v = F64x2::select(active, -u_surf * dsz * inv_grad, zero);
            let sl_v = F64x2::select(active, u_slide, zero);
            let ab_v = F64x2::select(active & sl_v.gt(zero) & abr_c.gt(zero), abr_c * sl_v, zero);

            let [vx0, vx1] = vx_v.to_array();
            let [vz0, vz1] = vz_v.to_array();
            let [sl0, sl1] = sl_v.to_array();
            let [ab0, ab1] = ab_v.to_array();
            svx[i] = vx0;
            svx[i + 1] = vx1;
            svz[i] = vz0;
            svz[i + 1] = vz1;
            bsl[i] = sl0;
            bsl[i + 1] = sl1;
            abr[i] = ab0;
            abr[i + 1] = ab1;
            i += 2;
        }
        if i < n {
            let th = thick[i];
            let dsx = gx_s[i];
            let dsz = gz_s[i];
            let grad_sq = dsx * dsx + dsz * dsz;
            if th <= H_DRY || grad_sq <= 0.0 {
                svx[i] = 0.0;
                svz[i] = 0.0;
                bsl[i] = 0.0;
                abr[i] = 0.0;
            } else {
                let grad = sqrt(grad_sq);
                let sin_a = sin_slope(grad);
                let u_def = slab_surface_velocity(th, sin_a, a);
                let u_slide = basal_sliding_speed(th, sin_a, &sliding);
                let u_surf = u_def + u_slide;
                let inv_grad = 1.0 / grad;
                svx[i] = -u_surf * dsx * inv_grad;
                svz[i] = -u_surf * dsz * inv_grad;
                bsl[i] = u_slide;
                abr[i] = abrasion_rate(u_slide, &sliding);
            }
        }
    }

    pub(crate) fn refresh_diagnostics_scalar(&mut self) {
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
}
