//! Adaptive explicit finite-volume solver steps for [`crate::LavaFlow`].

use simbiguity_math::float::clamp_f64;
use simbiguity_math::stencil::zip2_slice;
use simbiguity_math::F64x2;

use crate::bingham::H_DRY;
use crate::cooling::cool_and_grow_crust;
use crate::rheology::{effective_viscosity, yield_stress, LavaParams};
use crate::state::Boundary;
use crate::LavaFlow;

/// Diffusive CFL safety number (`<= 0.25` for 2D explicit monotonicity).
const DIFFUSION_CFL: f64 = 0.22;

#[allow(clippy::too_many_arguments)]
#[cfg_attr(not(target_arch = "wasm32"), inline(always))]
fn finalize_cell_scalar(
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

impl LavaFlow {
    /// Advances the Bingham gravity-current and thermal fields by one adaptive
    /// explicit substep up to `max_dt`, returning the actual `dt_sub` taken.
    pub(crate) fn substep_impl<const USE_SIMD: bool>(&mut self, max_dt: f64) -> f64 {
        let dx = self.state.cell_size;
        let inv_dx = 1.0 / dx;
        let cell_area = dx * dx;

        let any_wet = if USE_SIMD {
            self.prepare_substep_fields()
        } else {
            self.prepare_substep_fields_scalar()
        };
        if !any_wet {
            self.apply_vents_and_cool(max_dt, cell_area);
            return max_dt;
        }

        let (max_x, max_z) = if USE_SIMD {
            (
                self.compute_x_face_fluxes(inv_dx),
                self.compute_z_face_fluxes(inv_dx),
            )
        } else {
            (
                self.compute_x_face_fluxes_scalar(inv_dx),
                self.compute_z_face_fluxes_scalar(inv_dx),
            )
        };
        let dt_sub = if USE_SIMD {
            self.choose_substep_dt(max_dt, max_x.max(max_z))
        } else {
            self.choose_substep_dt_scalar(max_dt, max_x.max(max_z))
        };
        let scale = dt_sub * inv_dx;

        if USE_SIMD {
            self.accumulate_x_face_updates(scale);
            self.accumulate_z_face_updates(scale);
        } else {
            self.accumulate_x_face_updates_scalar(scale);
            self.accumulate_z_face_updates_scalar(scale);
        }

        if self.boundary == Boundary::Open {
            self.apply_open_boundaries(dt_sub, inv_dx, cell_area);
        }
        self.apply_vents_into_deltas(dt_sub, cell_area);
        if USE_SIMD {
            self.finalize_substep_cells(dt_sub);
        } else {
            self.finalize_substep_cells_scalar(dt_sub);
        }

        dt_sub
    }

    /// Computes free-surface `eta`, resets scratch accumulators, evaluates
    /// per-cell rheology with [`F64x2`] dry-pair skipping, and returns `true`
    /// if any cell is wet.
    fn prepare_substep_fields(&mut self) -> bool {
        let n = self.state.width * self.state.height;
        let params = self.params;
        zip2_slice(
            &self.state.bed[..n],
            &self.state.thickness[..n],
            &mut self.eta[..n],
            |b, h| b + h,
            |b, h| b + h,
        );
        self.outflow_rate[..n].fill(0.0);
        self.dh[..n].fill(0.0);
        self.d_ht[..n].fill(0.0);
        self.d_hc[..n].fill(0.0);
        self.state.vx[..n].fill(0.0);
        self.state.vz[..n].fill(0.0);
        self.speed_buf[..n].fill(0.0);

        let thick = &self.state.thickness[..n];
        let temp = &self.state.temperature[..n];
        let mu = &mut self.mu_buf[..n];
        let tau = &mut self.tau_buf[..n];
        let h_dry_v = F64x2::splat(H_DRY);

        let mut any_wet = false;
        let mut i = 0;
        while i + 2 <= n {
            let tv = F64x2::from_array([thick[i], thick[i + 1]]);
            if tv.gt(h_dry_v).any() {
                for k in i..(i + 2) {
                    if thick[k] > H_DRY {
                        any_wet = true;
                        let t = temp[k];
                        mu[k] = effective_viscosity(t, &params);
                        tau[k] = yield_stress(t, &params);
                    }
                }
            }
            i += 2;
        }
        if i < n && thick[i] > H_DRY {
            any_wet = true;
            let t = temp[i];
            mu[i] = effective_viscosity(t, &params);
            tau[i] = yield_stress(t, &params);
        }
        any_wet
    }

    fn prepare_substep_fields_scalar(&mut self) -> bool {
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

    /// Selects a stable adaptive substep using [`F64x2`] lane-wise minima.
    fn choose_substep_dt(&self, max_dt: f64, max_face_rate: f64) -> f64 {
        let n = self.state.width * self.state.height;
        let mut dt_sub = max_dt;
        if max_face_rate > 0.0 {
            let cfl_dt = DIFFUSION_CFL / max_face_rate;
            if cfl_dt < dt_sub {
                dt_sub = cfl_dt;
            }
        }
        let out = &self.outflow_rate[..n];
        let thick = &self.state.thickness[..n];
        let zero = F64x2::splat(0.0);
        let one = F64x2::splat(1.0);
        let c45 = F64x2::splat(0.45);
        let mut dt_v = F64x2::splat(dt_sub);
        let mut i = 0;
        while i + 2 <= n {
            let or = F64x2::from_array([out[i], out[i + 1]]);
            let m = or.gt(zero);
            if m.any() {
                let safe_or = F64x2::select(m, or, one);
                let pos_dt = c45 * F64x2::from_array([thick[i], thick[i + 1]]) / safe_or;
                dt_v = dt_v.min(F64x2::select(m, pos_dt, dt_v));
            }
            i += 2;
        }
        let [d0, d1] = dt_v.to_array();
        dt_sub = if d0 < d1 { d0 } else { d1 };
        if i < n && out[i] > 0.0 {
            let pos_dt = 0.45 * thick[i] / out[i];
            if pos_dt < dt_sub {
                dt_sub = pos_dt;
            }
        }
        dt_sub.max(1.0e-6).min(max_dt)
    }

    fn choose_substep_dt_scalar(&self, max_dt: f64, max_face_rate: f64) -> f64 {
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

    fn accumulate_x_face_updates(&mut self, scale: f64) {
        let w = self.state.width;
        let h_rows = self.state.height;
        let x_stride = w - 1;
        let zero = F64x2::splat(0.0);

        for iz in 0..h_rows {
            let row = iz * w;
            let f_row = iz * x_stride;
            let mut ix = 0;
            while ix + 2 <= x_stride {
                let q0 = self.flux_x[f_row + ix];
                let q1 = self.flux_x[f_row + ix + 1];
                if F64x2::new(q0, q1).ne(zero).any() {
                    if q0 != 0.0 {
                        let il = row + ix;
                        self.transfer_face_deltas(il, il + 1, q0 * scale);
                    }
                    if q1 != 0.0 {
                        let il = row + ix + 1;
                        self.transfer_face_deltas(il, il + 1, q1 * scale);
                    }
                }
                ix += 2;
            }
            if ix < x_stride {
                let q_x = self.flux_x[f_row + ix];
                if q_x != 0.0 {
                    let il = row + ix;
                    self.transfer_face_deltas(il, il + 1, q_x * scale);
                }
            }
        }
    }

    fn accumulate_x_face_updates_scalar(&mut self, scale: f64) {
        let w = self.state.width;
        let h_rows = self.state.height;
        let x_stride = w - 1;
        for iz in 0..h_rows {
            let row = iz * w;
            let f_row = iz * x_stride;
            for ix in 0..x_stride {
                let q_x = self.flux_x[f_row + ix];
                if q_x != 0.0 {
                    let il = row + ix;
                    self.transfer_face_deltas(il, il + 1, q_x * scale);
                }
            }
        }
    }

    fn accumulate_z_face_updates(&mut self, scale: f64) {
        let w = self.state.width;
        let h_rows = self.state.height;
        let zero = F64x2::splat(0.0);

        for iz in 0..(h_rows - 1) {
            let row = iz * w;
            let next_row = row + w;
            let mut ix = 0;
            while ix + 2 <= w {
                let q0 = self.flux_z[row + ix];
                let q1 = self.flux_z[row + ix + 1];
                if F64x2::new(q0, q1).ne(zero).any() {
                    if q0 != 0.0 {
                        self.transfer_face_deltas(row + ix, next_row + ix, q0 * scale);
                    }
                    if q1 != 0.0 {
                        self.transfer_face_deltas(row + ix + 1, next_row + ix + 1, q1 * scale);
                    }
                }
                ix += 2;
            }
            if ix < w {
                let q_z = self.flux_z[row + ix];
                if q_z != 0.0 {
                    self.transfer_face_deltas(row + ix, next_row + ix, q_z * scale);
                }
            }
        }
    }

    fn accumulate_z_face_updates_scalar(&mut self, scale: f64) {
        let w = self.state.width;
        let h_rows = self.state.height;
        for iz in 0..(h_rows - 1) {
            let row = iz * w;
            let next_row = row + w;
            for ix in 0..w {
                let q_z = self.flux_z[row + ix];
                if q_z != 0.0 {
                    self.transfer_face_deltas(row + ix, next_row + ix, q_z * scale);
                }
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

    fn finalize_substep_cells(&mut self, dt_sub: f64) {
        let n = self.state.width * self.state.height;
        let params = self.params;
        let h_dry_v = F64x2::splat(H_DRY);
        let zero = F64x2::splat(0.0);
        let amb = params.ambient_temp;

        let thick = &mut self.state.thickness[..n];
        let temp = &mut self.state.temperature[..n];
        let crust = &mut self.state.crust[..n];
        let dh = &self.dh[..n];
        let d_ht = &self.d_ht[..n];
        let d_hc = &self.d_hc[..n];
        let spd = &self.speed_buf[..n];

        let mut i = 0;
        while i + 2 <= n {
            let h_old = F64x2::from_array([thick[i], thick[i + 1]]);
            let h_new = h_old + F64x2::from_array([dh[i], dh[i + 1]]);
            if !h_new.gt(h_dry_v).any() {
                let [hn0, hn1] = h_new.max(zero).to_array();
                thick[i] = hn0;
                thick[i + 1] = hn1;
                temp[i] = amb;
                temp[i + 1] = amb;
                crust[i] = 0.0;
                crust[i + 1] = 0.0;
                i += 2;
                continue;
            }
            for k in i..(i + 2) {
                finalize_cell_scalar(
                    &mut thick[k],
                    &mut temp[k],
                    &mut crust[k],
                    dh[k],
                    d_ht[k],
                    d_hc[k],
                    spd[k],
                    dt_sub,
                    &params,
                );
            }
            i += 2;
        }
        if i < n {
            finalize_cell_scalar(
                &mut thick[i],
                &mut temp[i],
                &mut crust[i],
                dh[i],
                d_ht[i],
                d_hc[i],
                spd[i],
                dt_sub,
                &params,
            );
        }
    }

    fn finalize_substep_cells_scalar(&mut self, dt_sub: f64) {
        let n = self.state.width * self.state.height;
        let params = self.params;
        for i in 0..n {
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
        }
    }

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
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use alloc::vec::Vec;
    use simbiguity_core::{Seconds, Simulation};

    use crate::{LavaFlow, LavaKind};

    /// Verifies `LavaFlow::step_scalar` produces bit-identical thickness,
    /// temperature, crust, and velocity fields to `Simulation::step`.
    #[test]
    fn step_scalar_matches_step_bit_for_bit() {
        let (w, h) = (17, 13);
        let bed: Vec<f64> = (0..w * h).map(|i| 0.2 * (w - (i % w)) as f64).collect();
        let mut simd = LavaFlow::new(w, h, &bed, 5.0, LavaKind::Basalt).expect("lava");
        simd.set_vent(3, 6, 15.0, 1440.0).expect("vent");
        let mut scalar = simd.clone();
        for _ in 0..6 {
            simd.step(Seconds(1.0));
            scalar.step_scalar(Seconds(1.0));
        }
        assert_eq!(simd, scalar);
    }
}
