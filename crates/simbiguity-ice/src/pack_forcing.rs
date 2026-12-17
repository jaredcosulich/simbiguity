//! Free-drift velocity field and open-lead refreezing kernels for [`IcePack`].

use simbiguity_math::float::{abs, sin_cos, sqrt};
use simbiguity_math::simd::F64x2;

use crate::growth::{ICE_CONDUCTIVITY, ICE_DENSITY, LATENT_HEAT_FUSION};
use crate::pack::IcePack;
use crate::pack_state::PackForcing;
use crate::water::freezing_point;

#[cfg_attr(not(target_arch = "wasm32"), inline(always))]
fn refreeze_cell_scalar(
    conc: &mut f64,
    vol: &mut f64,
    thick: &mut f64,
    a_close: f64,
    dh_lead: f64,
) {
    let open = 1.0 - *conc;
    if open > 1e-4 {
        let da = (open * a_close).min(open);
        let dv = da * dh_lead;
        let a_new = (*conc + da).min(1.0);
        let v_new = *vol + dv;
        *conc = a_new;
        *vol = v_new;
        *thick = if a_new > 1e-9 { v_new / a_new } else { 0.0 };
    }
}

impl IcePack {
    pub(crate) fn compute_drift_velocities(&mut self, forcing: PackForcing) -> f64 {
        let w = self.state.width;
        let h = self.state.height;
        let wf = self.wind_factor();
        let rad = self.params.ekman_angle_deg * (core::f64::consts::PI / 180.0);
        let (sin_e, cos_e) = sin_cos(rad);
        let half_w = 0.5 * ((w.saturating_sub(1)).max(1) as f64);

        let wf_v = F64x2::splat(wf);
        let sin_e_v = F64x2::splat(sin_e);
        let cos_e_v = F64x2::splat(cos_e);
        let half_w_v = F64x2::splat(half_w);
        let wind_u_v = F64x2::splat(forcing.wind_u);
        let wind_div_v = F64x2::splat(forcing.wind_divergence_x);
        let wv_sin_e = forcing.wind_v * sin_e;
        let wv_cos_e = forcing.wind_v * cos_e;
        let wv_sin_e_v = F64x2::splat(wv_sin_e);
        let wv_cos_e_v = F64x2::splat(wv_cos_e);
        let simd_len = w & !1;

        let mut max_spd_v = F64x2::splat(0.0);
        let mut max_speed = 0.0_f64;

        // Open-ocean fast path: velocity depends only on `x`, so compute row 0
        // once in `F64x2` and broadcast to rows `1..h`.
        if !self.has_land {
            {
                let vu_r = &mut self.vel_u[..w];
                let vv_r = &mut self.vel_v[..w];
                let mut x = 0;
                while x < simd_len {
                    let xv = F64x2::new(x as f64, (x + 1) as f64);
                    let xn = (xv - half_w_v) / half_w_v;
                    let wu = wind_u_v + wind_div_v * xn;
                    let ui = wf_v * (wu * cos_e_v + wv_sin_e_v);
                    let vi = wf_v * (-wu * sin_e_v + wv_cos_e_v);
                    let [u0, u1] = ui.to_array();
                    let [v0, v1] = vi.to_array();
                    vu_r[x] = u0;
                    vu_r[x + 1] = u1;
                    vv_r[x] = v0;
                    vv_r[x + 1] = v1;
                    max_spd_v = max_spd_v.max(ui.abs() + vi.abs());
                    x += 2;
                }
                if simd_len < w {
                    let k = simd_len;
                    let xn = ((k as f64) - half_w) / half_w;
                    let wu = forcing.wind_u + forcing.wind_divergence_x * xn;
                    let ui = wf * (wu * cos_e + wv_sin_e);
                    let vi = wf * (-wu * sin_e + wv_cos_e);
                    vu_r[k] = ui;
                    vv_r[k] = vi;
                    max_speed = abs(ui) + abs(vi);
                }
            }
            for y in 1..h {
                let row = y * w;
                self.vel_u.copy_within(0..w, row);
                self.vel_v.copy_within(0..w, row);
            }
            let [m0, m1] = max_spd_v.to_array();
            return max_speed.max(m0).max(m1);
        }

        for y in 0..h {
            let row = y * w;
            let land_r = &self.state.land[row..row + w];
            let vu_r = &mut self.vel_u[row..row + w];
            let vv_r = &mut self.vel_v[row..row + w];

            let mut x = 0;
            while x < simd_len {
                if !land_r[x] && !land_r[x + 1] {
                    let xv = F64x2::new(x as f64, (x + 1) as f64);
                    let xn = (xv - half_w_v) / half_w_v;
                    let wu = wind_u_v + wind_div_v * xn;
                    let ui = wf_v * (wu * cos_e_v + wv_sin_e_v);
                    let vi = wf_v * (-wu * sin_e_v + wv_cos_e_v);
                    let [u0, u1] = ui.to_array();
                    let [v0, v1] = vi.to_array();
                    vu_r[x] = u0;
                    vu_r[x + 1] = u1;
                    vv_r[x] = v0;
                    vv_r[x + 1] = v1;
                    max_spd_v = max_spd_v.max(ui.abs() + vi.abs());
                } else {
                    for k in x..(x + 2) {
                        if land_r[k] {
                            vu_r[k] = 0.0;
                            vv_r[k] = 0.0;
                        } else {
                            let xn = ((k as f64) - half_w) / half_w;
                            let wu = forcing.wind_u + forcing.wind_divergence_x * xn;
                            let ui = wf * (wu * cos_e + wv_sin_e);
                            let vi = wf * (-wu * sin_e + wv_cos_e);
                            vu_r[k] = ui;
                            vv_r[k] = vi;
                            let spd = abs(ui) + abs(vi);
                            if spd > max_speed {
                                max_speed = spd;
                            }
                        }
                    }
                }
                x += 2;
            }

            if simd_len < w {
                let k = simd_len;
                if land_r[k] {
                    vu_r[k] = 0.0;
                    vv_r[k] = 0.0;
                } else {
                    let xn = ((k as f64) - half_w) / half_w;
                    let wu = forcing.wind_u + forcing.wind_divergence_x * xn;
                    let ui = wf * (wu * cos_e + wv_sin_e);
                    let vi = wf * (-wu * sin_e + wv_cos_e);
                    vu_r[k] = ui;
                    vv_r[k] = vi;
                    let spd = abs(ui) + abs(vi);
                    if spd > max_speed {
                        max_speed = spd;
                    }
                }
            }
        }
        let [m0, m1] = max_spd_v.to_array();
        max_speed.max(m0).max(m1)
    }

    pub(crate) fn compute_drift_velocities_scalar(&mut self, forcing: PackForcing) -> f64 {
        let w = self.state.width;
        let h = self.state.height;
        let wf = self.wind_factor();
        let rad = self.params.ekman_angle_deg * (core::f64::consts::PI / 180.0);
        let (sin_e, cos_e) = sin_cos(rad);
        let half_w = 0.5 * ((w.saturating_sub(1)).max(1) as f64);

        let mut max_speed = 0.0_f64;
        for y in 0..h {
            let row = y * w;
            for x in 0..w {
                let idx = row + x;
                if self.state.land[idx] {
                    self.vel_u[idx] = 0.0;
                    self.vel_v[idx] = 0.0;
                    continue;
                }
                let xn = ((x as f64) - half_w) / half_w;
                let wu = forcing.wind_u + forcing.wind_divergence_x * xn;
                let wv = forcing.wind_v;
                let ui = wf * (wu * cos_e + wv * sin_e);
                let vi = wf * (-wu * sin_e + wv * cos_e);
                self.vel_u[idx] = ui;
                self.vel_v[idx] = vi;
                let spd = abs(ui) + abs(vi);
                if spd > max_speed {
                    max_speed = spd;
                }
            }
        }
        max_speed
    }

    pub(crate) fn refreeze_open_leads(&mut self, dt_s: f64, air_temp_c: f64) {
        let tf = freezing_point(self.params.salinity_psu, 0.0);
        if air_temp_c >= tf {
            return;
        }
        let delta_t = tf - air_temp_c;
        let dh_lead =
            sqrt(2.0 * ICE_CONDUCTIVITY * delta_t * dt_s / (ICE_DENSITY * LATENT_HEAT_FUSION));
        let a_close = (0.12 * dt_s / 86_400.0 * (delta_t / 15.0)).clamp(0.0, 0.25);

        let n = self.state.volume.len();
        let simd_n = n & !1;
        let zero = F64x2::splat(0.0);
        let one = F64x2::splat(1.0);
        let open_eps = F64x2::splat(1e-4);
        let eps_v = F64x2::splat(1e-9);
        let a_close_v = F64x2::splat(a_close);
        let dh_lead_v = F64x2::splat(dh_lead);

        let has_land = self.has_land;
        let land = &self.state.land;
        let conc = &mut self.state.concentration;
        let vol = &mut self.state.volume;
        let thick = &mut self.state.thickness;

        let mut i = 0;
        while i < simd_n {
            if !has_land || (!land[i] && !land[i + 1]) {
                let c = F64x2::from_array([conc[i], conc[i + 1]]);
                let open = one - c;
                let is_open = open.gt(open_eps);
                if is_open.any() {
                    let v = F64x2::from_array([vol[i], vol[i + 1]]);
                    let h = F64x2::from_array([thick[i], thick[i + 1]]);
                    let da = (open * a_close_v).min(open);
                    let dv = da * dh_lead_v;
                    let a_new = (c + da).min(one);
                    let v_new = v + dv;
                    let h_new = F64x2::select(a_new.gt(eps_v), v_new / a_new, zero);
                    let [c0, c1] = F64x2::select(is_open, a_new, c).to_array();
                    let [v0, v1] = F64x2::select(is_open, v_new, v).to_array();
                    let [h0, h1] = F64x2::select(is_open, h_new, h).to_array();
                    conc[i] = c0;
                    conc[i + 1] = c1;
                    vol[i] = v0;
                    vol[i + 1] = v1;
                    thick[i] = h0;
                    thick[i + 1] = h1;
                }
            } else {
                for k in i..(i + 2) {
                    if !land[k] {
                        refreeze_cell_scalar(
                            &mut conc[k],
                            &mut vol[k],
                            &mut thick[k],
                            a_close,
                            dh_lead,
                        );
                    }
                }
            }
            i += 2;
        }

        if simd_n < n && (!has_land || !land[simd_n]) {
            refreeze_cell_scalar(
                &mut conc[simd_n],
                &mut vol[simd_n],
                &mut thick[simd_n],
                a_close,
                dh_lead,
            );
        }
    }

    pub(crate) fn refreeze_open_leads_scalar(&mut self, dt_s: f64, air_temp_c: f64) {
        let tf = freezing_point(self.params.salinity_psu, 0.0);
        if air_temp_c >= tf {
            return;
        }
        let delta_t = tf - air_temp_c;
        let dh_lead =
            sqrt(2.0 * ICE_CONDUCTIVITY * delta_t * dt_s / (ICE_DENSITY * LATENT_HEAT_FUSION));
        let a_close = (0.12 * dt_s / 86_400.0 * (delta_t / 15.0)).clamp(0.0, 0.25);
        for i in 0..self.state.volume.len() {
            if !self.state.land[i] {
                refreeze_cell_scalar(
                    &mut self.state.concentration[i],
                    &mut self.state.volume[i],
                    &mut self.state.thickness[i],
                    a_close,
                    dh_lead,
                );
            }
        }
    }
}
