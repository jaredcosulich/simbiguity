//! Optimized portable 128-bit `F64x2` fused outflow limiter, flux divergence,
//! surface mass balance, calving, and next-substep surface update for
//! [`crate::Glacier`].

use simbiguity_math::F64x2;

use crate::balance::MassBalanceParams;
use crate::glacier::Glacier;
use crate::params::Boundary;
use crate::sia::SECONDS_PER_YEAR;

#[inline]
fn compute_outflow_limiter_fast(out_s: &[f64], th_s: &[f64], sc_s: &mut [f64], dt_over_dx: f64) {
    let n = sc_s.len();
    let dtdx_v = F64x2::splat(dt_over_dx);
    let zero = F64x2::splat(0.0);
    let one = F64x2::splat(1.0);
    let mut i = 0usize;
    while i + 2 <= n {
        let out = F64x2::from_array([out_s[i], out_s[i + 1]]);
        let h = F64x2::from_array([th_s[i], th_s[i + 1]]);
        let out_dh = out * dtdx_v;
        let lim = out_dh.gt(h) & out_dh.gt(zero);
        if !lim.any() {
            sc_s[i] = 1.0;
            sc_s[i + 1] = 1.0;
        } else {
            let nz = lim & h.gt(zero);
            let val = if nz.any() {
                let safe = F64x2::select(nz, out_dh, one);
                F64x2::select(lim, F64x2::select(nz, h / safe, zero), one)
            } else {
                F64x2::select(lim, zero, one)
            };
            let [s0, s1] = val.to_array();
            sc_s[i] = s0;
            sc_s[i + 1] = s1;
        }
        i += 2;
    }
    if i < n {
        let out_dh = out_s[i] * dt_over_dx;
        let h_i = th_s[i];
        sc_s[i] = if out_dh > h_i && out_dh > 0.0 {
            if h_i > 0.0 {
                h_i / out_dh
            } else {
                0.0
            }
        } else {
            1.0
        };
    }
}

#[inline]
fn scale_fz_row_fast(
    fz_r: &[f64],
    sc_r: &[f64],
    sc1: &[f64],
    fz_curr: &mut [f64],
    dt_over_dx: f64,
) {
    let w = fz_curr.len();
    let dtdx_v = F64x2::splat(dt_over_dx);
    let zero = F64x2::splat(0.0);
    let mut k = 0usize;
    while k + 2 <= w {
        let f = F64x2::from_array([fz_r[k], fz_r[k + 1]]);
        let s0 = F64x2::from_array([sc_r[k], sc_r[k + 1]]);
        let s1 = F64x2::from_array([sc1[k], sc1[k + 1]]);
        let s = F64x2::select(f.gt(zero), s0, s1);
        let [d0, d1] = (f * s * dtdx_v).to_array();
        fz_curr[k] = d0;
        fz_curr[k + 1] = d1;
        k += 2;
    }
    if k < w {
        let f = fz_r[k];
        let s = if f > 0.0 { sc_r[k] } else { sc1[k] };
        fz_curr[k] = f * s * dt_over_dx;
    }
}

#[inline]
#[allow(clippy::too_many_arguments)]
fn update_open_row_fast(
    iz: usize,
    h_rows: usize,
    dt_over_dx: f64,
    fx_r: &[f64],
    sc_r: &[f64],
    bed_r: &[f64],
    th_r: &mut [f64],
    sf_r: &mut [f64],
    fz_prev: &[f64],
    fz_curr: &[f64],
    calved_dh_sum: &mut f64,
) {
    let w = th_r.len();
    let x_stride = w - 1;
    let mut fx_left_s = 0.0_f64;
    for ix in 0..w {
        let mut h = th_r[ix] + fx_left_s;
        if ix < x_stride {
            let f_r = fx_r[ix];
            let s = if f_r > 0.0 { sc_r[ix] } else { sc_r[ix + 1] };
            let fx_right_s = f_r * s * dt_over_dx;
            h -= fx_right_s;
            fx_left_s = fx_right_s;
        }
        if iz > 0 {
            h += fz_prev[ix];
        }
        if iz + 1 < h_rows {
            h -= fz_curr[ix];
        }
        if h > 0.0 {
            *calved_dh_sum += h;
            th_r[ix] = 0.0;
        } else {
            th_r[ix] = h;
        }
        sf_r[ix] = bed_r[ix] + th_r[ix];
    }
}

#[inline]
#[allow(clippy::too_many_arguments)]
fn apply_edge_cell_update_fast(
    bal: MassBalanceParams,
    sub_dt: f64,
    open_ends: bool,
    mut h: f64,
    iz: usize,
    h_rows: usize,
    ix: usize,
    bed_r: &[f64],
    th_r: &mut [f64],
    sf_r: &mut [f64],
    fz_prev: &[f64],
    fz_curr: &[f64],
    realized_dh_sum: &mut f64,
    calved_dh_sum: &mut f64,
) {
    if iz > 0 {
        h += fz_prev[ix];
    }
    if iz + 1 < h_rows {
        h -= fz_curr[ix];
    }
    if open_ends {
        if h > 0.0 {
            *calved_dh_sum += h;
            th_r[ix] = 0.0;
        } else {
            th_r[ix] = h;
        }
    } else {
        let h_cur = h.max(0.0);
        let dh_bal = bal.balance_rate_m_per_s(sf_r[ix]) * sub_dt;
        let (h_next, r) = if h_cur + dh_bal <= 0.0 {
            (0.0, -h_cur)
        } else {
            (h_cur + dh_bal, dh_bal)
        };
        th_r[ix] = h_next;
        *realized_dh_sum += r;
    }
    sf_r[ix] = bed_r[ix] + th_r[ix];
}

#[inline]
#[allow(clippy::too_many_arguments)]
fn apply_interior_row_fast(
    bal: MassBalanceParams,
    sub_dt: f64,
    dt_over_dx: f64,
    iz: usize,
    h_rows: usize,
    fx_r: &[f64],
    sc_r: &[f64],
    bed_r: &[f64],
    th_r: &mut [f64],
    sf_r: &mut [f64],
    fz_prev: &[f64],
    fz_curr: &[f64],
    mut fx_left_s: f64,
    realized_dh_sum: &mut f64,
) -> f64 {
    let w = th_r.len();
    let zero = F64x2::splat(0.0);
    let dtdx_v = F64x2::splat(dt_over_dx);
    let dt_v = F64x2::splat(sub_dt);
    let uniform_rate = bal.uniform_balance_m_per_yr.map(|u| u / SECONDS_PER_YEAR);
    let ela_v = F64x2::splat(bal.effective_ela());
    let grad_v = F64x2::splat(bal.gradient_per_year);
    let precip_v = F64x2::splat(bal.precip_scale);
    let max_acc_v = F64x2::splat(bal.max_accumulation_m_per_yr);
    let min_abl_v = F64x2::splat(bal.min_ablation_m_per_yr);
    let sec_yr_v = F64x2::splat(SECONDS_PER_YEAR);

    let mut ix = 1usize;
    while ix + 2 < w {
        let f_r = F64x2::from_array([fx_r[ix], fx_r[ix + 1]]);
        let s0 = F64x2::from_array([sc_r[ix], sc_r[ix + 1]]);
        let s1 = F64x2::from_array([sc_r[ix + 1], sc_r[ix + 2]]);
        let fx_right = f_r * F64x2::select(f_r.gt(zero), s0, s1) * dtdx_v;
        let [fr0, fr1] = fx_right.to_array();
        let fx_left = F64x2::new(fx_left_s, fr0);
        fx_left_s = fr1;

        let mut h = F64x2::from_array([th_r[ix], th_r[ix + 1]]) + fx_left - fx_right;
        if iz > 0 {
            h += F64x2::from_array([fz_prev[ix], fz_prev[ix + 1]]);
        }
        if iz + 1 < h_rows {
            h -= F64x2::from_array([fz_curr[ix], fz_curr[ix + 1]]);
        }
        let h_cur = h.max(zero);
        let sf = F64x2::from_array([sf_r[ix], sf_r[ix + 1]]);
        let b_rate = if let Some(u) = uniform_rate {
            F64x2::splat(u)
        } else {
            let raw = grad_v * (sf - ela_v);
            let scaled = F64x2::select(raw.gt(zero), raw * precip_v, raw);
            scaled.clamp(min_abl_v, max_acc_v) / sec_yr_v
        };
        let dh_bal = b_rate * dt_v;
        let sum_h = h_cur + dh_bal;
        let depleted = sum_h.le(zero);
        let [hn0, hn1] = F64x2::select(depleted, zero, sum_h).to_array();
        let [r0, r1] = F64x2::select(depleted, -h_cur, dh_bal).to_array();
        th_r[ix] = hn0;
        th_r[ix + 1] = hn1;
        sf_r[ix] = bed_r[ix] + hn0;
        sf_r[ix + 1] = bed_r[ix + 1] + hn1;
        *realized_dh_sum += r0;
        *realized_dh_sum += r1;
        ix += 2;
    }
    if ix < w - 1 {
        let f_r = fx_r[ix];
        let s = if f_r > 0.0 { sc_r[ix] } else { sc_r[ix + 1] };
        let fx_right_s = f_r * s * dt_over_dx;
        let mut h = th_r[ix] + fx_left_s - fx_right_s;
        fx_left_s = fx_right_s;
        if iz > 0 {
            h += fz_prev[ix];
        }
        if iz + 1 < h_rows {
            h -= fz_curr[ix];
        }
        let h_cur = h.max(0.0);
        let dh_bal = bal.balance_rate_m_per_s(sf_r[ix]) * sub_dt;
        let (h_next, r) = if h_cur + dh_bal <= 0.0 {
            (0.0, -h_cur)
        } else {
            (h_cur + dh_bal, dh_bal)
        };
        th_r[ix] = h_next;
        sf_r[ix] = bed_r[ix] + h_next;
        *realized_dh_sum += r;
    }
    fx_left_s
}

impl Glacier {
    /// Portable branch-free 128-bit `F64x2` fused limiter, on-the-fly flux
    /// scaling, exact-order divergence, mass balance + calving, and next-substep
    /// surface update (used on WebAssembly `simd128`, aarch64 NEON, and x86_64
    /// CPUs without AVX2 or with non-quadratic sliding / uniform mass balance).
    pub(crate) fn apply_limiter_fluxes_balance_and_surface_fast(&mut self, sub_dt: f64) {
        let w = self.state.width;
        let h_rows = self.state.height;
        let n = w * h_rows;
        let x_stride = w - 1;
        let dt_over_dx = sub_dt / self.state.cell_size;

        compute_outflow_limiter_fast(
            &self.outflow[..n],
            &self.state.thickness[..n],
            &mut self.scale[..n],
            dt_over_dx,
        );

        let cell_area = self.state.cell_size * self.state.cell_size;
        let mut realized_dh_sum = 0.0_f64;
        let mut calved_dh_sum = 0.0_f64;
        let bal = self.params.balance;
        let open_all = self.boundary == Boundary::Open;
        let open_ends = self.boundary != Boundary::Closed;

        let (fz_buf_a, fz_buf_b) = self.outflow[..2 * w].split_at_mut(w);
        let mut even_is_curr = true;

        for iz in 0..h_rows {
            let (fz_prev, fz_curr) = if even_is_curr {
                (&fz_buf_b[..], &mut fz_buf_a[..])
            } else {
                (&fz_buf_a[..], &mut fz_buf_b[..])
            };
            let row = iz * w;
            let f_row = iz * x_stride;
            let fx_r = &self.flux_x[f_row..f_row + x_stride];
            let sc_r = &self.scale[row..row + w];
            let bed_r = &self.state.bed[row..row + w];
            let th_r = &mut self.state.thickness[row..row + w];
            let sf_r = &mut self.surface[row..row + w];

            if iz + 1 < h_rows {
                scale_fz_row_fast(
                    &self.flux_z[row..row + w],
                    sc_r,
                    &self.scale[row + w..row + 2 * w],
                    fz_curr,
                    dt_over_dx,
                );
            }

            if open_all && (iz == 0 || iz + 1 == h_rows) {
                update_open_row_fast(
                    iz,
                    h_rows,
                    dt_over_dx,
                    fx_r,
                    sc_r,
                    bed_r,
                    th_r,
                    sf_r,
                    fz_prev,
                    fz_curr,
                    &mut calved_dh_sum,
                );
                even_is_curr = !even_is_curr;
                continue;
            }

            let fx0_raw = fx_r[0];
            let fx0_s = fx0_raw * (if fx0_raw > 0.0 { sc_r[0] } else { sc_r[1] }) * dt_over_dx;
            apply_edge_cell_update_fast(
                bal,
                sub_dt,
                open_ends,
                th_r[0] - fx0_s,
                iz,
                h_rows,
                0,
                bed_r,
                th_r,
                sf_r,
                fz_prev,
                fz_curr,
                &mut realized_dh_sum,
                &mut calved_dh_sum,
            );

            let fx_last_s = apply_interior_row_fast(
                bal,
                sub_dt,
                dt_over_dx,
                iz,
                h_rows,
                fx_r,
                sc_r,
                bed_r,
                th_r,
                sf_r,
                fz_prev,
                fz_curr,
                fx0_s,
                &mut realized_dh_sum,
            );

            apply_edge_cell_update_fast(
                bal,
                sub_dt,
                open_ends,
                th_r[w - 1] + fx_last_s,
                iz,
                h_rows,
                w - 1,
                bed_r,
                th_r,
                sf_r,
                fz_prev,
                fz_curr,
                &mut realized_dh_sum,
                &mut calved_dh_sum,
            );

            even_is_curr = !even_is_curr;
        }

        self.state.cumulative_mass_balance_m3 += realized_dh_sum * cell_area;
        self.state.calving_outflow_volume_m3 += calved_dh_sum * cell_area;
    }
}
