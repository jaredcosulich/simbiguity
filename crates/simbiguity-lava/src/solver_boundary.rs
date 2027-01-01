//! Open-boundary downslope drainage for [`crate::LavaFlow`].

use simbiguity_math::float::clamp_f64;

use crate::active_box::ActiveBox;
use crate::bingham::{bingham_flux, sin_slope, H_DRY};
use crate::LavaFlow;

impl LavaFlow {
    #[cfg_attr(target_arch = "wasm32", inline(never))]
    fn drain_open_edge(
        &mut self,
        edge_idx: usize,
        inner_idx: usize,
        inv_dx: f64,
        scale: f64,
        cell_area: f64,
    ) {
        let h_e = self.state.thickness[edge_idx];
        if h_e <= H_DRY {
            return;
        }
        let bed_drop = self.state.bed[inner_idx] - self.state.bed[edge_idx];
        if bed_drop <= 0.0 {
            return;
        }
        let sin_a = sin_slope(bed_drop * inv_dx);
        let q = bingham_flux(
            self.params.density,
            h_e,
            self.mu_buf[edge_idx],
            self.tau_buf[edge_idx],
            sin_a,
        );
        if q <= 0.0 {
            return;
        }
        let max_drain = (h_e + self.dh[edge_idx]).max(0.0) * 0.5;
        let drain_h = (q * scale).min(max_drain);
        if drain_h > 0.0 {
            let c_frac = clamp_f64(self.state.crust[edge_idx] / h_e, 0.0, 1.0);
            self.dh[edge_idx] -= drain_h;
            self.d_ht[edge_idx] -= drain_h * self.state.temperature[edge_idx];
            self.d_hc[edge_idx] -= drain_h * c_frac;
            self.state.outflow_volume_m3 += drain_h * cell_area;
        }
    }

    #[cfg_attr(target_arch = "wasm32", inline(never))]
    pub(crate) fn apply_open_boundaries(
        &mut self,
        dt_sub: f64,
        inv_dx: f64,
        cell_area: f64,
        wb: ActiveBox,
    ) {
        let w = self.state.width;
        let h_rows = self.state.height;
        let scale = dt_sub * inv_dx;

        if wb.min_x == 0 || wb.max_x == w - 1 {
            for iz in wb.min_z..=wb.max_z {
                let row = iz * w;
                if wb.min_x == 0 {
                    self.drain_open_edge(row, row + 1, inv_dx, scale, cell_area);
                }
                if wb.max_x == w - 1 {
                    self.drain_open_edge(row + w - 1, row + w - 2, inv_dx, scale, cell_area);
                }
            }
        }
        if wb.min_z == 0 || wb.max_z == h_rows - 1 {
            let ix_lo = wb.min_x.max(1);
            let ix_hi = wb.max_x.min(w - 2);
            if ix_lo <= ix_hi {
                for ix in ix_lo..=ix_hi {
                    if wb.min_z == 0 {
                        self.drain_open_edge(ix, w + ix, inv_dx, scale, cell_area);
                    }
                    if wb.max_z == h_rows - 1 {
                        self.drain_open_edge(
                            (h_rows - 1) * w + ix,
                            (h_rows - 2) * w + ix,
                            inv_dx,
                            scale,
                            cell_area,
                        );
                    }
                }
            }
        }
    }
}
