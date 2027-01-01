//! Full-grid reference solver matching pre-optimization behavior, used by
//! parity tests and same-run boot benchmarks to prove active-region substeps
//! match full-grid sweeps bit for bit.

use simbiguity_core::Seconds;
use simbiguity_math::stencil::zip2_slice;
use simbiguity_math::F64x2;

use crate::active_box::{ActiveBox, RowSpan};
use crate::bingham::H_DRY;
use crate::rheology::{effective_viscosity, yield_stress};
use crate::solver_finalize::finalize_cell_scalar;
use crate::state::Boundary;
use crate::{LavaFlow, MAX_SUBSTEPS_PER_STEP};

impl LavaFlow {
    /// Full-grid reference twin of [`simbiguity_core::Simulation::step`] that
    /// sweeps every cell and face on every substep using the pre-change
    /// scalar-exp rheology and cooling helpers. Compiled only for tests and
    /// the `full-grid-ref` feature.
    #[doc(hidden)]
    pub fn step_full_grid_reference(&mut self, dt: Seconds) {
        let total_dt = dt.get();
        if !(total_dt.is_finite() && total_dt > 0.0) {
            self.state.substeps_last_step = 0;
            return;
        }
        let mut remaining = total_dt;
        let mut substeps = 0usize;
        while remaining > 1.0e-12 && substeps < MAX_SUBSTEPS_PER_STEP {
            let taken =
                self.substep_full_grid_impl::<{ simbiguity_math::stencil::HAS_HW_SIMD }>(remaining);
            remaining -= taken;
            substeps += 1;
        }
        self.state.time += total_dt - remaining.max(0.0);
        self.state.substeps_last_step = substeps;
    }

    /// Reference pre-change full-grid field preparation (full grid + scalar
    /// `effective_viscosity`/`yield_stress`).
    fn prepare_substep_fields_ref(&mut self) -> bool {
        let n = self.state.width * self.state.height;
        let params = self.params;
        let h_dry_v = F64x2::splat(H_DRY);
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

        let mut any_wet = false;
        let mut i = 0;
        while i + 2 <= n {
            let tv = F64x2::from_array([self.state.thickness[i], self.state.thickness[i + 1]]);
            if tv.gt(h_dry_v).any() {
                for k in i..(i + 2) {
                    if self.state.thickness[k] > H_DRY {
                        any_wet = true;
                        let t = self.state.temperature[k];
                        self.mu_buf[k] = effective_viscosity(t, &params);
                        self.tau_buf[k] = yield_stress(t, &params);
                    }
                }
            }
            i += 2;
        }
        if i < n && self.state.thickness[i] > H_DRY {
            any_wet = true;
            let t = self.state.temperature[i];
            self.mu_buf[i] = effective_viscosity(t, &params);
            self.tau_buf[i] = yield_stress(t, &params);
        }
        any_wet
    }

    /// Reference pre-change full-grid cell finalization (full grid + scalar
    /// `cool_and_grow_crust`).
    fn finalize_substep_cells_ref(&mut self, dt_sub: f64) {
        let n = self.state.width * self.state.height;
        let params = self.params;
        let h_dry_v = F64x2::splat(H_DRY);
        let zero = F64x2::splat(0.0);
        let amb = params.ambient_temp;

        let thick = &mut self.state.thickness;
        let temp = &mut self.state.temperature;
        let crust = &mut self.state.crust;
        let dh = &self.dh;
        let d_ht = &self.d_ht;
        let d_hc = &self.d_hc;
        let spd = &self.speed_buf;

        let mut i = 0;
        while i + 2 <= n {
            let h_new =
                F64x2::from_array([thick[i], thick[i + 1]]) + F64x2::from_array([dh[i], dh[i + 1]]);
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

    /// Reference full-grid substep sweeping every cell and face on the grid.
    pub(crate) fn substep_full_grid_impl<const USE_SIMD: bool>(&mut self, max_dt: f64) -> f64 {
        let w = self.state.width;
        let h_rows = self.state.height;
        let dx = self.state.cell_size;
        let inv_dx = 1.0 / dx;
        let cell_area = dx * dx;
        let full = ActiveBox::full(w, h_rows);
        let full_row = RowSpan::full(w);
        self.wet_rows.fill(full_row);

        let any_wet = self.prepare_substep_fields_ref();
        if !any_wet {
            self.wet_box = None;
            self.touched_box = None;
            self.wet_rows.fill(RowSpan::EMPTY);
            self.touched_rows.fill(RowSpan::EMPTY);
            self.apply_vents_and_cool(max_dt, cell_area);
            return max_dt;
        }
        self.sync_dry_ambient = false;

        let ((max_x, _), (max_z, _)) = if USE_SIMD {
            (
                self.compute_x_face_fluxes(inv_dx, full),
                self.compute_z_face_fluxes(inv_dx, full),
            )
        } else {
            (
                self.compute_x_face_fluxes_scalar(inv_dx, full),
                self.compute_z_face_fluxes_scalar(inv_dx, full),
            )
        };
        let dt_sub = if USE_SIMD {
            self.choose_substep_dt(max_dt, max_x.max(max_z), full)
        } else {
            self.choose_substep_dt_scalar(max_dt, max_x.max(max_z), full)
        };
        let scale = dt_sub * inv_dx;

        let w = self.state.width;
        let x_stride = w - 1;
        for iz in 0..h_rows {
            let row = iz * w;
            let f_row = iz * x_stride;
            for ix in 0..x_stride {
                let q_x = self.flux_x[f_row + ix];
                if q_x != 0.0 {
                    self.transfer_face_deltas(row + ix, row + ix + 1, q_x * scale);
                }
            }
        }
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

        if self.boundary == Boundary::Open {
            self.apply_open_boundaries(dt_sub, inv_dx, cell_area, full);
        }
        self.apply_vents_into_deltas(dt_sub, cell_area);
        self.finalize_substep_cells_ref(dt_sub);
        self.wet_box = Some(full);
        self.touched_box = Some(full);
        self.touched_rows.fill(full_row);

        dt_sub
    }
}
