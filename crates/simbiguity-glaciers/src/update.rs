//! Positivity-preserving flux limiter, conservative thickness update, surface
//! mass balance, and open-boundary calving for [`crate::Glacier`].

use simbiguity_math::stencil::zip2_slice;
use simbiguity_math::F64x2;

use crate::glacier::Glacier;
use crate::params::Boundary;

impl Glacier {
    fn accumulate_outflow_simd(&mut self) {
        let w = self.state.width;
        let h_rows = self.state.height;
        let n = w * h_rows;
        let x_stride = w - 1;
        let zero = F64x2::splat(0.0);

        self.outflow[..n].fill(0.0);
        for iz in 0..h_rows {
            let row = iz * w;
            let f_row = iz * x_stride;
            let fx_r = &self.flux_x[f_row..f_row + x_stride];
            let out_r = &mut self.outflow[row..row + w];
            for ix in 0..x_stride {
                let fx = fx_r[ix];
                if fx > 0.0 {
                    out_r[ix] += fx;
                } else if fx < 0.0 {
                    out_r[ix + 1] -= fx;
                }
            }
        }
        for iz in 0..(h_rows - 1) {
            let row0 = iz * w;
            let fz_r = &self.flux_z[row0..row0 + w];
            let (out0, out1) = self.outflow[row0..row0 + 2 * w].split_at_mut(w);
            let mut ix = 0;
            while ix + 2 <= w {
                let fz = F64x2::from_array([fz_r[ix], fz_r[ix + 1]]);
                let pos = fz.gt(zero);
                let neg = fz.lt(zero);
                if pos.any() {
                    let o0 = F64x2::from_array([out0[ix], out0[ix + 1]]);
                    let [a0, a1] = F64x2::select(pos, o0 + fz, o0).to_array();
                    out0[ix] = a0;
                    out0[ix + 1] = a1;
                }
                if neg.any() {
                    let o1 = F64x2::from_array([out1[ix], out1[ix + 1]]);
                    let [b0, b1] = F64x2::select(neg, o1 - fz, o1).to_array();
                    out1[ix] = b0;
                    out1[ix + 1] = b1;
                }
                ix += 2;
            }
            if ix < w {
                let fz = fz_r[ix];
                if fz > 0.0 {
                    out0[ix] += fz;
                } else if fz < 0.0 {
                    out1[ix] -= fz;
                }
            }
        }
    }

    fn apply_scaled_fluxes_simd(&mut self, dt_over_dx: f64) {
        let w = self.state.width;
        let h_rows = self.state.height;
        let x_stride = w - 1;
        let dtdx_v = F64x2::splat(dt_over_dx);
        let zero = F64x2::splat(0.0);

        for iz in 0..h_rows {
            let row = iz * w;
            let f_row = iz * x_stride;
            let fx_r = &self.flux_x[f_row..f_row + x_stride];
            let sc_r = &self.scale[row..row + w];
            let th_r = &mut self.state.thickness[row..row + w];
            for ix in 0..x_stride {
                let fx = fx_r[ix];
                if fx > 0.0 {
                    let dh = fx * sc_r[ix] * dt_over_dx;
                    th_r[ix] -= dh;
                    th_r[ix + 1] += dh;
                } else if fx < 0.0 {
                    let dh = (-fx) * sc_r[ix + 1] * dt_over_dx;
                    th_r[ix + 1] -= dh;
                    th_r[ix] += dh;
                }
            }
        }
        for iz in 0..(h_rows - 1) {
            let row0 = iz * w;
            let fz_r = &self.flux_z[row0..row0 + w];
            let sc0 = &self.scale[row0..row0 + w];
            let sc1 = &self.scale[row0 + w..row0 + 2 * w];
            let (th0, th1) = self.state.thickness[row0..row0 + 2 * w].split_at_mut(w);
            let mut ix = 0;
            while ix + 2 <= w {
                let fz = F64x2::from_array([fz_r[ix], fz_r[ix + 1]]);
                let pos = fz.gt(zero);
                let neg = fz.lt(zero);
                if (pos | neg).any() {
                    let h0 = F64x2::from_array([th0[ix], th0[ix + 1]]);
                    let h1 = F64x2::from_array([th1[ix], th1[ix + 1]]);
                    let dh_pos = fz * F64x2::from_array([sc0[ix], sc0[ix + 1]]) * dtdx_v;
                    let dh_neg = (-fz) * F64x2::from_array([sc1[ix], sc1[ix + 1]]) * dtdx_v;
                    let n0 = F64x2::select(pos, h0 - dh_pos, F64x2::select(neg, h0 + dh_neg, h0));
                    let n1 = F64x2::select(pos, h1 + dh_pos, F64x2::select(neg, h1 - dh_neg, h1));
                    let [a0, a1] = n0.to_array();
                    let [b0, b1] = n1.to_array();
                    th0[ix] = a0;
                    th0[ix + 1] = a1;
                    th1[ix] = b0;
                    th1[ix + 1] = b1;
                }
                ix += 2;
            }
            if ix < w {
                let fz = fz_r[ix];
                if fz > 0.0 {
                    let dh = fz * sc0[ix] * dt_over_dx;
                    th0[ix] -= dh;
                    th1[ix] += dh;
                } else if fz < 0.0 {
                    let dh = (-fz) * sc1[ix] * dt_over_dx;
                    th1[ix] -= dh;
                    th0[ix] += dh;
                }
            }
        }
    }

    /// Applies a positive-preserving outgoing flux limiter and conservatively
    /// updates ice thickness across all interior faces using row slices and [`F64x2`].
    pub(crate) fn apply_flux_limiter_and_update(&mut self, sub_dt: f64) {
        let n = self.state.width * self.state.height;
        let dt_over_dx = sub_dt / self.state.cell_size;
        let dtdx_v = F64x2::splat(dt_over_dx);
        let zero = F64x2::splat(0.0);
        let one = F64x2::splat(1.0);

        self.accumulate_outflow_simd();
        zip2_slice(
            &self.outflow[..n],
            &self.state.thickness[..n],
            &mut self.scale[..n],
            |out, h| {
                let out_dh = out * dtdx_v;
                let lim = out_dh.gt(h) & out_dh.gt(zero);
                let safe = F64x2::select(lim, out_dh, one);
                F64x2::select(lim, h / safe, one)
            },
            |out, h| {
                let out_dh = out * dt_over_dx;
                if out_dh > h && out_dh > 0.0 {
                    h / out_dh
                } else {
                    1.0
                }
            },
        );
        self.apply_scaled_fluxes_simd(dt_over_dx);
    }

    pub(crate) fn apply_flux_limiter_and_update_scalar(&mut self, sub_dt: f64) {
        let w = self.state.width;
        let h_rows = self.state.height;
        let n = w * h_rows;
        let x_stride = w - 1;
        let dt_over_dx = sub_dt / self.state.cell_size;

        self.outflow.fill(0.0);
        for iz in 0..h_rows {
            let row = iz * w;
            let f_row = iz * x_stride;
            for ix in 0..x_stride {
                let fx = self.flux_x[f_row + ix];
                if fx > 0.0 {
                    self.outflow[row + ix] += fx;
                } else if fx < 0.0 {
                    self.outflow[row + ix + 1] -= fx;
                }
            }
        }
        for iz in 0..(h_rows - 1) {
            let row0 = iz * w;
            let row1 = row0 + w;
            for ix in 0..w {
                let fz = self.flux_z[row0 + ix];
                if fz > 0.0 {
                    self.outflow[row0 + ix] += fz;
                } else if fz < 0.0 {
                    self.outflow[row1 + ix] -= fz;
                }
            }
        }

        for i in 0..n {
            let out_dh = self.outflow[i] * dt_over_dx;
            let h_i = self.state.thickness[i];
            self.scale[i] = if out_dh > h_i && out_dh > 0.0 {
                h_i / out_dh
            } else {
                1.0
            };
        }

        for iz in 0..h_rows {
            let row = iz * w;
            let f_row = iz * x_stride;
            for ix in 0..x_stride {
                let fx = self.flux_x[f_row + ix];
                if fx > 0.0 {
                    let i0 = row + ix;
                    let dh = fx * self.scale[i0] * dt_over_dx;
                    self.state.thickness[i0] -= dh;
                    self.state.thickness[i0 + 1] += dh;
                } else if fx < 0.0 {
                    let i0 = row + ix;
                    let dh = (-fx) * self.scale[i0 + 1] * dt_over_dx;
                    self.state.thickness[i0 + 1] -= dh;
                    self.state.thickness[i0] += dh;
                }
            }
        }
        for iz in 0..(h_rows - 1) {
            let row0 = iz * w;
            let row1 = row0 + w;
            for ix in 0..w {
                let fz = self.flux_z[row0 + ix];
                if fz > 0.0 {
                    let i0 = row0 + ix;
                    let dh = fz * self.scale[i0] * dt_over_dx;
                    self.state.thickness[i0] -= dh;
                    self.state.thickness[row1 + ix] += dh;
                } else if fz < 0.0 {
                    let i1 = row1 + ix;
                    let dh = (-fz) * self.scale[i1] * dt_over_dx;
                    self.state.thickness[i1] -= dh;
                    self.state.thickness[row0 + ix] += dh;
                }
            }
        }
    }

    /// Applies exact surface mass balance and open-boundary calving using [`F64x2`].
    pub(crate) fn apply_mass_balance_and_calving(&mut self, sub_dt: f64) {
        let w = self.state.width;
        let h_rows = self.state.height;
        let cell_area = self.state.cell_size * self.state.cell_size;
        let mut realized_dh_sum = 0.0_f64;
        let mut calved_dh_sum = 0.0_f64;
        let bal = self.params.balance;
        let boundary = self.boundary;
        let dt_v = F64x2::splat(sub_dt);
        let zero = F64x2::splat(0.0);

        for iz in 0..h_rows {
            let row = iz * w;
            let th_r = &mut self.state.thickness[row..row + w];
            let sf_r = &self.surface[row..row + w];
            let open_row = boundary == Boundary::Open && (iz == 0 || iz + 1 == h_rows);
            if open_row {
                for th in th_r.iter_mut() {
                    let lost = *th;
                    if lost > 0.0 {
                        calved_dh_sum += lost;
                        *th = 0.0;
                    }
                }
                continue;
            }
            let open_ends = boundary != Boundary::Closed;
            let x_start = usize::from(open_ends);
            let x_end = if open_ends { w - 1 } else { w };

            if open_ends && th_r[0] > 0.0 {
                calved_dh_sum += th_r[0];
                th_r[0] = 0.0;
            }

            let mut ix = x_start;
            while ix + 2 <= x_end {
                let h_cur = F64x2::from_array([th_r[ix], th_r[ix + 1]]).max(zero);
                let b_rate =
                    bal.balance_rate_m_per_s_x2(F64x2::from_array([sf_r[ix], sf_r[ix + 1]]));
                let dh_bal = b_rate * dt_v;
                let sum_h = h_cur + dh_bal;
                let depleted = sum_h.le(zero);
                let h_next = F64x2::select(depleted, zero, sum_h);
                let realized = F64x2::select(depleted, -h_cur, dh_bal);
                let [hn0, hn1] = h_next.to_array();
                let [r0, r1] = realized.to_array();
                th_r[ix] = hn0;
                th_r[ix + 1] = hn1;
                realized_dh_sum += r0;
                realized_dh_sum += r1;
                ix += 2;
            }
            if ix < x_end {
                let h_cur = th_r[ix].max(0.0);
                let dh_bal = bal.balance_rate_m_per_s(sf_r[ix]) * sub_dt;
                let (h_next, realized) = if h_cur + dh_bal <= 0.0 {
                    (0.0, -h_cur)
                } else {
                    (h_cur + dh_bal, dh_bal)
                };
                th_r[ix] = h_next;
                realized_dh_sum += realized;
            }

            if open_ends && th_r[w - 1] > 0.0 {
                calved_dh_sum += th_r[w - 1];
                th_r[w - 1] = 0.0;
            }
        }

        self.state.cumulative_mass_balance_m3 += realized_dh_sum * cell_area;
        self.state.calving_outflow_volume_m3 += calved_dh_sum * cell_area;
    }

    pub(crate) fn apply_mass_balance_and_calving_scalar(&mut self, sub_dt: f64) {
        let w = self.state.width;
        let h_rows = self.state.height;
        let cell_area = self.state.cell_size * self.state.cell_size;
        let mut realized_dh_sum = 0.0_f64;
        let mut calved_dh_sum = 0.0_f64;
        let bal = self.params.balance;

        for iz in 0..h_rows {
            let row = iz * w;
            for ix in 0..w {
                let idx = row + ix;
                if self.is_open_boundary_cell(ix, iz) {
                    let lost = self.state.thickness[idx];
                    if lost > 0.0 {
                        calved_dh_sum += lost;
                        self.state.thickness[idx] = 0.0;
                    }
                    continue;
                }
                let h_cur = self.state.thickness[idx].max(0.0);
                let dh_bal = bal.balance_rate_m_per_s(self.surface[idx]) * sub_dt;
                let (h_next, realized) = if h_cur + dh_bal <= 0.0 {
                    (0.0, -h_cur)
                } else {
                    (h_cur + dh_bal, dh_bal)
                };
                self.state.thickness[idx] = h_next;
                realized_dh_sum += realized;
            }
        }

        self.state.cumulative_mass_balance_m3 += realized_dh_sum * cell_area;
        self.state.calving_outflow_volume_m3 += calved_dh_sum * cell_area;
    }
}
