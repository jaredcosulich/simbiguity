//! Scalar reference flux limiter, conservative thickness update, surface mass
//! balance, and open-boundary calving for [`crate::Glacier`].

use crate::glacier::Glacier;

impl Glacier {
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
