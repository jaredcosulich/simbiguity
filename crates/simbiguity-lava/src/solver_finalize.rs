//! Per-cell conservative advection, cooling, crust growth, and active-row
//! tracking for [`crate::LavaFlow`].

use simbiguity_math::float::clamp_f64;
use simbiguity_math::F64x2;

use crate::active_box::{ActiveBox, RowSpan};
use crate::bingham::H_DRY;
use crate::cooling::cool_and_grow_crust;
#[cfg(not(target_arch = "wasm32"))]
use crate::cooling::{cool_and_grow_crust_x2, open_crust_fraction_x2, open_crust_fraction_x4};
use crate::rheology::LavaParams;
use crate::LavaFlow;

#[allow(clippy::too_many_arguments)]
#[cfg_attr(not(target_arch = "wasm32"), inline(always))]
#[cfg_attr(target_arch = "wasm32", inline(never))]
pub(crate) fn finalize_cell_scalar(
    thick: &mut f64,
    temp: &mut f64,
    crust: &mut f64,
    dh: f64,
    d_ht: f64,
    d_hc: f64,
    spd: f64,
    dt_sub: f64,
    params: &LavaParams,
) {
    let h_old = *thick;
    let h_new = h_old + dh;
    if h_new <= H_DRY {
        *thick = h_new.max(0.0);
        *temp = params.ambient_temp;
        *crust = 0.0;
    } else {
        let ht_old = if h_old > H_DRY { h_old * *temp } else { 0.0 };
        let hc_old = if h_old > H_DRY { *crust } else { 0.0 };
        let t_adv = ((ht_old + d_ht) / h_new).max(params.ambient_temp);
        let c_adv = clamp_f64(hc_old + d_hc, 0.0, h_new);
        let (t_new, c_new) = cool_and_grow_crust(t_adv, h_new, c_adv, spd, dt_sub, params);
        *thick = h_new;
        *temp = t_new;
        *crust = c_new;
    }
}

#[cfg(not(target_arch = "wasm32"))]
#[allow(clippy::too_many_arguments)]
#[inline(always)]
fn advect_pair(
    h_old: F64x2,
    h_new: F64x2,
    temp_old: F64x2,
    crust_old: F64x2,
    d_ht: F64x2,
    d_hc: F64x2,
    h_dry_v: F64x2,
    amb_v: F64x2,
    zero: F64x2,
) -> (F64x2, F64x2) {
    let was_wet = h_old.gt(h_dry_v);
    let ht_old = F64x2::select(was_wet, h_old * temp_old, zero);
    let hc_old = F64x2::select(was_wet, crust_old, zero);
    let t_adv = ((ht_old + d_ht) / h_new).max(amb_v);
    let c_adv = (hc_old + d_hc).max(zero).min(h_new);
    (t_adv, c_adv)
}

#[cfg(not(target_arch = "wasm32"))]
#[allow(clippy::too_many_arguments)]
#[inline(always)]
fn write_cooled_pair(
    i: usize,
    h_new: F64x2,
    t_adv: F64x2,
    c_adv: F64x2,
    f_open: F64x2,
    thick: &mut [f64],
    temp: &mut [f64],
    crust: &mut [f64],
    spd: &[f64],
    dt_sub: f64,
    params: &LavaParams,
) {
    let (tn, cn) = cool_and_grow_crust_x2(
        t_adv,
        h_new,
        c_adv,
        f_open,
        F64x2::from_array([spd[i], spd[i + 1]]),
        dt_sub,
        params,
    );
    let [hn0, hn1] = h_new.to_array();
    let [tn0, tn1] = tn.to_array();
    let [cn0, cn1] = cn.to_array();
    thick[i] = hn0;
    thick[i + 1] = hn1;
    temp[i] = tn0;
    temp[i + 1] = tn1;
    crust[i] = cn0;
    crust[i + 1] = cn1;
}

/// Attempts to finalize 4 consecutive wet cells starting at `i` using
/// 4-lane overlapped `open_crust_fraction_x4` and two `cool_and_grow_crust_x2`
/// calls. Returns `true` when all 4 cells were wet and updated.
#[cfg(not(target_arch = "wasm32"))]
#[allow(clippy::too_many_arguments)]
#[inline(always)]
fn try_finalize_quad_simd(
    i: usize,
    h_old0: F64x2,
    h_new0: F64x2,
    t_adv0: F64x2,
    c_adv0: F64x2,
    thick: &mut [f64],
    temp: &mut [f64],
    crust: &mut [f64],
    dh: &[f64],
    d_ht: &[f64],
    d_hc: &[f64],
    spd: &[f64],
    dt_sub: f64,
    h_dry_v: F64x2,
    amb_v: F64x2,
    zero: F64x2,
    params: &LavaParams,
) -> bool {
    let _ = h_old0;
    let i2 = i + 2;
    let h_old1 = F64x2::from_array([thick[i2], thick[i2 + 1]]);
    let h_new1 = h_old1 + F64x2::from_array([dh[i2], dh[i2 + 1]]);
    if !h_new1.gt(h_dry_v).all() {
        return false;
    }
    let (t_adv1, c_adv1) = advect_pair(
        h_old1,
        h_new1,
        F64x2::from_array([temp[i2], temp[i2 + 1]]),
        F64x2::from_array([crust[i2], crust[i2 + 1]]),
        F64x2::from_array([d_ht[i2], d_ht[i2 + 1]]),
        F64x2::from_array([d_hc[i2], d_hc[i2 + 1]]),
        h_dry_v,
        amb_v,
        zero,
    );
    let [ca0, ca1] = c_adv0.to_array();
    let [ca2, ca3] = c_adv1.to_array();
    let [fo0, fo1, fo2, fo3] = open_crust_fraction_x4(ca0, ca1, ca2, ca3);
    let (tn0_v, cn0_v) = cool_and_grow_crust_x2(
        t_adv0,
        h_new0,
        c_adv0,
        F64x2::new(fo0, fo1),
        F64x2::from_array([spd[i], spd[i + 1]]),
        dt_sub,
        params,
    );
    let (tn1_v, cn1_v) = cool_and_grow_crust_x2(
        t_adv1,
        h_new1,
        c_adv1,
        F64x2::new(fo2, fo3),
        F64x2::from_array([spd[i2], spd[i2 + 1]]),
        dt_sub,
        params,
    );
    let [hn0, hn1] = h_new0.to_array();
    let [hn2, hn3] = h_new1.to_array();
    let [tn0, tn1] = tn0_v.to_array();
    let [tn2, tn3] = tn1_v.to_array();
    let [cn0, cn1] = cn0_v.to_array();
    let [cn2, cn3] = cn1_v.to_array();
    thick[i] = hn0;
    thick[i + 1] = hn1;
    thick[i2] = hn2;
    thick[i2 + 1] = hn3;
    temp[i] = tn0;
    temp[i + 1] = tn1;
    temp[i2] = tn2;
    temp[i2 + 1] = tn3;
    crust[i] = cn0;
    crust[i + 1] = cn1;
    crust[i2] = cn2;
    crust[i2 + 1] = cn3;
    true
}

#[allow(clippy::too_many_arguments)]
#[cfg_attr(not(target_arch = "wasm32"), inline(always))]
#[cfg_attr(target_arch = "wasm32", inline(never))]
fn finalize_cell_and_track(
    k: usize,
    ix: usize,
    thick: &mut [f64],
    temp: &mut [f64],
    crust: &mut [f64],
    dh: &[f64],
    d_ht: &[f64],
    d_hc: &[f64],
    spd: &[f64],
    dt_sub: f64,
    params: &LavaParams,
    rx0: &mut usize,
    rx1: &mut usize,
) {
    finalize_cell_scalar(
        &mut thick[k],
        &mut temp[k],
        &mut crust[k],
        dh[k],
        d_ht[k],
        d_hc[k],
        spd[k],
        dt_sub,
        params,
    );
    if thick[k] > H_DRY {
        *rx0 = (*rx0).min(ix);
        *rx1 = (*rx1).max(ix);
    }
}

/// Finalizes a wet pair (or 4-cell quad when `ix + 4 <= x_end`) on native
/// targets, returning the number of cells consumed (`2` or `4`).
#[cfg(not(target_arch = "wasm32"))]
#[allow(clippy::too_many_arguments)]
#[inline(always)]
fn finalize_wet_pair_or_quad(
    i: usize,
    ix: usize,
    x_end: usize,
    h_old: F64x2,
    h_new: F64x2,
    thick: &mut [f64],
    temp: &mut [f64],
    crust: &mut [f64],
    dh: &[f64],
    d_ht: &[f64],
    d_hc: &[f64],
    spd: &[f64],
    dt_sub: f64,
    h_dry_v: F64x2,
    amb_v: F64x2,
    zero: F64x2,
    params: &LavaParams,
) -> usize {
    let (t_adv0, c_adv0) = advect_pair(
        h_old,
        h_new,
        F64x2::from_array([temp[i], temp[i + 1]]),
        F64x2::from_array([crust[i], crust[i + 1]]),
        F64x2::from_array([d_ht[i], d_ht[i + 1]]),
        F64x2::from_array([d_hc[i], d_hc[i + 1]]),
        h_dry_v,
        amb_v,
        zero,
    );
    if ix + 4 <= x_end
        && try_finalize_quad_simd(
            i, h_old, h_new, t_adv0, c_adv0, thick, temp, crust, dh, d_ht, d_hc, spd, dt_sub,
            h_dry_v, amb_v, zero, params,
        )
    {
        return 4;
    }
    let [ca0, ca1] = c_adv0.to_array();
    let (fo0, fo1) = open_crust_fraction_x2(ca0, ca1);
    write_cooled_pair(
        i,
        h_new,
        t_adv0,
        c_adv0,
        F64x2::new(fo0, fo1),
        thick,
        temp,
        crust,
        spd,
        dt_sub,
        params,
    );
    2
}

impl LavaFlow {
    /// Finalizes conservative height/temperature/crust updates across `fin_rows`
    /// using 4-cell overlapped SIMD cooling when 4 consecutive cells are wet,
    /// returning the updated wet bounding box.
    #[cfg_attr(target_arch = "wasm32", inline(never))]
    pub(crate) fn finalize_substep_cells(
        &mut self,
        dt_sub: f64,
        fin_box: ActiveBox,
    ) -> Option<ActiveBox> {
        let w = self.state.width;
        let params = self.params;
        let h_dry_v = F64x2::splat(H_DRY);
        let zero = F64x2::splat(0.0);
        let amb = params.ambient_temp;
        #[cfg(not(target_arch = "wasm32"))]
        let amb_v = F64x2::splat(amb);
        #[cfg(not(target_arch = "wasm32"))]
        let cool_simd = params.cooling_enabled && dt_sub > 0.0;

        let thick = &mut self.state.thickness;
        let temp = &mut self.state.temperature;
        let crust = &mut self.state.crust;
        let dh = &self.dh;
        let d_ht = &self.d_ht;
        let d_hc = &self.d_hc;
        let spd = &self.speed_buf;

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
            let x_end = span.max_x + 1;
            let mut rx0 = usize::MAX;
            let mut rx1 = 0usize;
            let mut ix = span.min_x;

            while ix + 2 <= x_end {
                let i = row + ix;
                let h_old = F64x2::from_array([thick[i], thick[i + 1]]);
                let h_new = h_old + F64x2::from_array([dh[i], dh[i + 1]]);
                let wet_m = h_new.gt(h_dry_v);
                if !wet_m.any() {
                    let [hn0, hn1] = h_new.max(zero).to_array();
                    thick[i] = hn0;
                    thick[i + 1] = hn1;
                    temp[i] = amb;
                    temp[i + 1] = amb;
                    crust[i] = 0.0;
                    crust[i + 1] = 0.0;
                    ix += 2;
                    continue;
                }
                #[cfg(not(target_arch = "wasm32"))]
                if wet_m.all() && cool_simd {
                    let step = finalize_wet_pair_or_quad(
                        i, ix, x_end, h_old, h_new, thick, temp, crust, dh, d_ht, d_hc, spd,
                        dt_sub, h_dry_v, amb_v, zero, &params,
                    );
                    rx0 = rx0.min(ix);
                    rx1 = rx1.max(ix + step - 1);
                    ix += step;
                    continue;
                }
                for off in 0..2 {
                    finalize_cell_and_track(
                        i + off,
                        ix + off,
                        thick,
                        temp,
                        crust,
                        dh,
                        d_ht,
                        d_hc,
                        spd,
                        dt_sub,
                        &params,
                        &mut rx0,
                        &mut rx1,
                    );
                }
                ix += 2;
            }
            if ix < x_end {
                finalize_cell_and_track(
                    row + ix,
                    ix,
                    thick,
                    temp,
                    crust,
                    dh,
                    d_ht,
                    d_hc,
                    spd,
                    dt_sub,
                    &params,
                    &mut rx0,
                    &mut rx1,
                );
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
