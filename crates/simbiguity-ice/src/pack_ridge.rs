//! Thorndike/Hibler pressure-ridging kernels and scalar advection reference
//! twin for [`IcePack`].

use simbiguity_math::simd::F64x2;

use crate::pack::IcePack;

#[cfg_attr(not(target_arch = "wasm32"), inline(always))]
pub(crate) fn ridge_cell_scalar(
    v_raw: f64,
    a_in: f64,
    ridge_scale_m1: f64,
    vol: &mut f64,
    conc: &mut f64,
    thick: &mut f64,
    ridge: &mut f64,
) {
    let v = v_raw.max(0.0);
    let a_raw = a_in.max(0.0);
    let prev_h = *thick;
    if a_raw > 1.0 {
        let excess_a = a_raw - 1.0;
        let h_new = v;
        let ridge_gain = (h_new - prev_h)
            .max(0.0)
            .max(excess_a * prev_h * ridge_scale_m1 * 0.25);
        *vol = v;
        *conc = 1.0;
        *thick = h_new;
        *ridge = (*ridge + ridge_gain).min(h_new);
    } else {
        *vol = v;
        *conc = a_raw;
        *thick = if a_raw > 1e-9 { v / a_raw } else { 0.0 };
    }
}

#[allow(clippy::too_many_arguments)]
#[cfg_attr(not(target_arch = "wasm32"), inline(always))]
pub(crate) fn ridge_pair_simd(
    v_raw: F64x2,
    a_in: F64x2,
    i: usize,
    ridge_scale_m1: F64x2,
    vol: &mut [f64],
    conc: &mut [f64],
    thick: &mut [f64],
    ridge: &mut [f64],
) {
    let zero = F64x2::splat(0.0);
    let one = F64x2::splat(1.0);
    let quarter = F64x2::splat(0.25);
    let eps_v = F64x2::splat(1e-9);

    let v = v_raw.max(zero);
    let a_raw = a_in.max(zero);
    let prev_h = F64x2::from_array([thick[i], thick[i + 1]]);
    let prev_r = F64x2::from_array([ridge[i], ridge[i + 1]]);

    let is_ridge = a_raw.gt(one);
    let excess_a = a_raw - one;
    let ridge_gain = (v - prev_h)
        .max(zero)
        .max(excess_a * prev_h * ridge_scale_m1 * quarter);
    let ridge_new = (prev_r + ridge_gain).min(v);
    let h_open = F64x2::select(a_raw.gt(eps_v), v / a_raw, zero);

    let [v0, v1] = v.to_array();
    let [c0, c1] = F64x2::select(is_ridge, one, a_raw).to_array();
    let [h0, h1] = F64x2::select(is_ridge, v, h_open).to_array();
    let [r0, r1] = F64x2::select(is_ridge, ridge_new, prev_r).to_array();
    vol[i] = v0;
    vol[i + 1] = v1;
    conc[i] = c0;
    conc[i + 1] = c1;
    thick[i] = h0;
    thick[i + 1] = h1;
    ridge[i] = r0;
    ridge[i + 1] = r1;
}

impl IcePack {
    pub(crate) fn advect_and_ridge_substep_scalar(&mut self, inv_dx: f64, ridge_vol_scale: f64) {
        let w = self.state.width;
        let h = self.state.height;
        self.next_vol.copy_from_slice(&self.state.volume);
        self.next_area.copy_from_slice(&self.state.concentration);

        for y in 0..h {
            let row = y * w;
            for x in 0..(w - 1) {
                let l = row + x;
                let r = l + 1;
                if self.state.land[l] || self.state.land[r] {
                    continue;
                }
                let cfl = (0.5 * (self.vel_u[l] + self.vel_u[r]) * inv_dx).clamp(-0.45, 0.45);
                let (fv, fa) = if cfl >= 0.0 {
                    (
                        cfl * self.state.volume[l],
                        cfl * self.state.concentration[l],
                    )
                } else {
                    (
                        cfl * self.state.volume[r],
                        cfl * self.state.concentration[r],
                    )
                };
                self.next_vol[l] -= fv;
                self.next_vol[r] += fv;
                self.next_area[l] -= fa;
                self.next_area[r] += fa;
            }
        }

        for y in 0..(h - 1) {
            let row = y * w;
            let next_row = row + w;
            for x in 0..w {
                let b = row + x;
                let t = next_row + x;
                if self.state.land[b] || self.state.land[t] {
                    continue;
                }
                let cfl = (0.5 * (self.vel_v[b] + self.vel_v[t]) * inv_dx).clamp(-0.45, 0.45);
                let (fv, fa) = if cfl >= 0.0 {
                    (
                        cfl * self.state.volume[b],
                        cfl * self.state.concentration[b],
                    )
                } else {
                    (
                        cfl * self.state.volume[t],
                        cfl * self.state.concentration[t],
                    )
                };
                self.next_vol[b] -= fv;
                self.next_vol[t] += fv;
                self.next_area[b] -= fa;
                self.next_area[t] += fa;
            }
        }

        let ridge_m1 = ridge_vol_scale - 1.0;
        for i in 0..self.state.volume.len() {
            if !self.state.land[i] {
                ridge_cell_scalar(
                    self.next_vol[i],
                    self.next_area[i],
                    ridge_m1,
                    &mut self.state.volume[i],
                    &mut self.state.concentration[i],
                    &mut self.state.thickness[i],
                    &mut self.state.ridge_thickness[i],
                );
            }
        }
    }
}
