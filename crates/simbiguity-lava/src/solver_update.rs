//! Conservative flux accumulation and vent inflow for [`crate::LavaFlow`].

#[cfg(any(test, feature = "full-grid-ref"))]
use simbiguity_math::float::clamp_f64;
#[cfg(not(target_arch = "wasm32"))]
use simbiguity_math::F64x2;

use crate::active_box::ActiveBox;
use crate::bingham::H_DRY;
use crate::cooling::cool_and_grow_crust;
use crate::LavaFlow;

impl LavaFlow {
    #[cfg_attr(target_arch = "wasm32", inline(never))]
    pub(crate) fn accumulate_x_face_updates(&mut self, scale: f64, wb: ActiveBox) {
        let w = self.state.width;
        let x_stride = w - 1;
        #[cfg(not(target_arch = "wasm32"))]
        let zero = F64x2::splat(0.0);

        for iz in wb.min_z..=wb.max_z {
            let span = self.wet_rows[iz];
            if span.is_empty() {
                continue;
            }
            let fx0 = span.min_x.saturating_sub(1);
            let fx_end = span.max_x.min(w - 2) + 1;
            let row = iz * w;
            let f_row = iz * x_stride;
            #[cfg(target_arch = "wasm32")]
            for ix in fx0..fx_end {
                let q_x = self.flux_x[f_row + ix];
                if q_x != 0.0 {
                    let il = row + ix;
                    self.transfer_face_deltas_precomp(il, il + 1, q_x * scale);
                }
            }
            #[cfg(not(target_arch = "wasm32"))]
            {
                let mut ix = fx0;
                while ix + 2 <= fx_end {
                    let q0 = self.flux_x[f_row + ix];
                    let q1 = self.flux_x[f_row + ix + 1];
                    if F64x2::new(q0, q1).ne(zero).any() {
                        if q0 != 0.0 {
                            let il = row + ix;
                            self.transfer_face_deltas_precomp(il, il + 1, q0 * scale);
                        }
                        if q1 != 0.0 {
                            let il = row + ix + 1;
                            self.transfer_face_deltas_precomp(il, il + 1, q1 * scale);
                        }
                    }
                    ix += 2;
                }
                if ix < fx_end {
                    let q_x = self.flux_x[f_row + ix];
                    if q_x != 0.0 {
                        let il = row + ix;
                        self.transfer_face_deltas_precomp(il, il + 1, q_x * scale);
                    }
                }
            }
        }
    }

    #[cfg_attr(target_arch = "wasm32", inline(never))]
    pub(crate) fn accumulate_z_face_updates(&mut self, scale: f64, wb: ActiveBox) {
        let w = self.state.width;
        let h_rows = self.state.height;
        let fz0 = wb.min_z.saturating_sub(1);
        let fz1 = wb.max_z.min(h_rows - 2);
        #[cfg(not(target_arch = "wasm32"))]
        let zero = F64x2::splat(0.0);

        for iz in fz0..=fz1 {
            let span = self.wet_rows[iz].union(self.wet_rows[iz + 1]);
            if span.is_empty() {
                continue;
            }
            let row = iz * w;
            let next_row = row + w;
            let x_end = span.max_x + 1;
            #[cfg(target_arch = "wasm32")]
            for ix in span.min_x..x_end {
                let q_z = self.flux_z[row + ix];
                if q_z != 0.0 {
                    self.transfer_face_deltas_precomp(row + ix, next_row + ix, q_z * scale);
                }
            }
            #[cfg(not(target_arch = "wasm32"))]
            {
                let mut ix = span.min_x;
                while ix + 2 <= x_end {
                    let q0 = self.flux_z[row + ix];
                    let q1 = self.flux_z[row + ix + 1];
                    if F64x2::new(q0, q1).ne(zero).any() {
                        if q0 != 0.0 {
                            self.transfer_face_deltas_precomp(row + ix, next_row + ix, q0 * scale);
                        }
                        if q1 != 0.0 {
                            self.transfer_face_deltas_precomp(
                                row + ix + 1,
                                next_row + ix + 1,
                                q1 * scale,
                            );
                        }
                    }
                    ix += 2;
                }
                if ix < x_end {
                    let q_z = self.flux_z[row + ix];
                    if q_z != 0.0 {
                        self.transfer_face_deltas_precomp(row + ix, next_row + ix, q_z * scale);
                    }
                }
            }
        }
    }

    #[cfg_attr(not(target_arch = "wasm32"), inline(always))]
    #[cfg_attr(target_arch = "wasm32", inline(never))]
    pub(crate) fn transfer_face_deltas_precomp(&mut self, left: usize, right: usize, d_h: f64) {
        let donor = if d_h > 0.0 { left } else { right };
        let t_d = self.state.temperature[donor];
        let c_frac = self.outflow_rate[donor];
        self.dh[left] -= d_h;
        self.dh[right] += d_h;
        let d_ht = d_h * t_d;
        self.d_ht[left] -= d_ht;
        self.d_ht[right] += d_ht;
        let d_hc = d_h * c_frac;
        self.d_hc[left] -= d_hc;
        self.d_hc[right] += d_hc;
    }

    #[cfg(any(test, feature = "full-grid-ref"))]
    #[inline]
    pub(crate) fn transfer_face_deltas(&mut self, left: usize, right: usize, d_h: f64) {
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

    #[cfg_attr(target_arch = "wasm32", inline(never))]
    pub(crate) fn apply_vents_into_deltas(&mut self, dt_sub: f64, cell_area: f64) {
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

    #[cfg_attr(target_arch = "wasm32", inline(never))]
    pub(crate) fn apply_vents_and_cool(&mut self, dt_sub: f64, cell_area: f64) {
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
                if h_new > H_DRY {
                    ActiveBox::include_point(&mut self.wet_box, v.x, v.z);
                    self.wet_rows[v.z].include(v.x);
                }
            }
        }
    }
}
