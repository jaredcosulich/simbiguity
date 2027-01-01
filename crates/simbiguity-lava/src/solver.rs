//! Adaptive explicit finite-volume solver orchestration, field preparation,
//! and CFL substep selection for [`crate::LavaFlow`].

use simbiguity_math::stencil::zip2_slice;
use simbiguity_math::F64x2;

use crate::active_box::{ActiveBox, RowSpan};
use crate::bingham::H_DRY;
use crate::solver_rheology::{eval_cell_rheology, solid_rheology};
#[cfg(not(target_arch = "wasm32"))]
use crate::solver_rheology::{eval_cell_rheology_pair, eval_cell_rheology_quad};
use crate::state::Boundary;
use crate::LavaFlow;

/// Diffusive CFL safety number (`<= 0.25` for 2D explicit monotonicity).
pub(crate) const DIFFUSION_CFL: f64 = 0.22;

#[cfg_attr(not(target_arch = "wasm32"), inline(always))]
#[cfg_attr(target_arch = "wasm32", inline(never))]
fn zero_span(buf: &mut [f64], lo: usize, hi: usize) {
    buf[lo..hi].fill(0.0);
}

impl LavaFlow {
    #[cfg_attr(target_arch = "wasm32", inline(never))]
    fn sync_dry_ambient_temps(&mut self) {
        let amb = self.params.ambient_temp;
        for (h, t) in self
            .state
            .thickness
            .iter()
            .zip(self.state.temperature.iter_mut())
        {
            if *h <= H_DRY {
                *t = amb;
            }
        }
        self.sync_dry_ambient = false;
    }

    /// Computes `(fin_box, prep_box)` and per-row spans (`self.fin_rows`,
    /// `self.prep_rows`) for a substep starting from wet box `wb`.
    #[cfg_attr(target_arch = "wasm32", inline(never))]
    fn compute_substep_boxes(&mut self, wb: ActiveBox) -> (ActiveBox, ActiveBox) {
        let w = self.state.width;
        let h = self.state.height;
        let mut fin_box = wb.expand(w, h);
        for v in &self.vents {
            if v.effusion_rate > 0.0 {
                fin_box.min_x = fin_box.min_x.min(v.x);
                fin_box.max_x = fin_box.max_x.max(v.x);
                fin_box.min_z = fin_box.min_z.min(v.z);
                fin_box.max_z = fin_box.max_z.max(v.z);
            }
        }
        let prep_box = match self.touched_box {
            Some(tb) => fin_box.union(tb),
            None => fin_box,
        };
        for iz in prep_box.min_z..=prep_box.max_z {
            let mut fspan = RowSpan::EMPTY;
            if iz >= fin_box.min_z && iz <= fin_box.max_z {
                fspan = self.wet_rows[iz].expand_x(w);
                if iz > 0 {
                    fspan = fspan.union(self.wet_rows[iz - 1]);
                }
                if iz + 1 < h {
                    fspan = fspan.union(self.wet_rows[iz + 1]);
                }
            }
            self.fin_rows[iz] = fspan;
        }
        for v in &self.vents {
            if v.effusion_rate > 0.0 {
                self.fin_rows[v.z].include(v.x);
            }
        }
        for iz in prep_box.min_z..=prep_box.max_z {
            self.prep_rows[iz] = self.fin_rows[iz].union(self.touched_rows[iz]);
        }
        (fin_box, prep_box)
    }

    /// Advances the Bingham gravity-current and thermal fields by one adaptive
    /// explicit substep up to `max_dt`, restricting sweeps to the active wet
    /// per-row spans plus a one-cell halo (grown by active vents).
    pub(crate) fn substep_impl<const USE_SIMD: bool>(&mut self, max_dt: f64) -> f64 {
        let dx = self.state.cell_size;
        let inv_dx = 1.0 / dx;
        let cell_area = dx * dx;

        let Some(wb) = self.wet_box else {
            if let Some(tb) = self.touched_box.take() {
                for iz in tb.min_z..=tb.max_z {
                    self.prep_rows[iz] = self.touched_rows[iz];
                    self.touched_rows[iz] = RowSpan::EMPTY;
                }
                let _ = if USE_SIMD {
                    self.prepare_substep_fields(tb)
                } else {
                    self.prepare_substep_fields_scalar(tb)
                };
            }
            self.apply_vents_and_cool(max_dt, cell_area);
            return max_dt;
        };

        let (fin_box, prep_box) = self.compute_substep_boxes(wb);
        let any_wet = if USE_SIMD {
            self.prepare_substep_fields(prep_box)
        } else {
            self.prepare_substep_fields_scalar(prep_box)
        };
        if !any_wet {
            for iz in prep_box.min_z..=prep_box.max_z {
                self.wet_rows[iz] = RowSpan::EMPTY;
                self.touched_rows[iz] = RowSpan::EMPTY;
            }
            self.wet_box = None;
            self.touched_box = None;
            self.apply_vents_and_cool(max_dt, cell_area);
            return max_dt;
        }
        if self.sync_dry_ambient {
            self.sync_dry_ambient_temps();
        }

        let ((max_x, any_x), (max_z, any_z)) = if USE_SIMD {
            (
                self.compute_x_face_fluxes(inv_dx, wb),
                self.compute_z_face_fluxes(inv_dx, wb),
            )
        } else {
            (
                self.compute_x_face_fluxes_scalar(inv_dx, wb),
                self.compute_z_face_fluxes_scalar(inv_dx, wb),
            )
        };
        let dt_sub = if any_x || any_z {
            if USE_SIMD {
                self.choose_substep_dt(max_dt, max_x.max(max_z), wb)
            } else {
                self.choose_substep_dt_scalar(max_dt, max_x.max(max_z), wb)
            }
        } else {
            max_dt
        };
        let scale = dt_sub * inv_dx;

        if any_x {
            if USE_SIMD {
                self.accumulate_x_face_updates(scale, wb);
            } else {
                self.accumulate_x_face_updates_scalar(scale, wb);
            }
        }
        if any_z {
            if USE_SIMD {
                self.accumulate_z_face_updates(scale, wb);
            } else {
                self.accumulate_z_face_updates_scalar(scale, wb);
            }
        }

        if self.boundary == Boundary::Open {
            self.apply_open_boundaries(dt_sub, inv_dx, cell_area, wb);
        }
        self.apply_vents_into_deltas(dt_sub, cell_area);
        let next_wet = if USE_SIMD {
            self.finalize_substep_cells(dt_sub, fin_box)
        } else {
            self.finalize_substep_cells_scalar(dt_sub, fin_box)
        };
        for iz in prep_box.min_z..=prep_box.max_z {
            self.touched_rows[iz] = if iz >= fin_box.min_z && iz <= fin_box.max_z {
                self.fin_rows[iz]
            } else {
                RowSpan::EMPTY
            };
        }
        self.wet_box = next_wet;
        self.touched_box = Some(fin_box);

        dt_sub
    }

    /// Computes free-surface `eta`, resets scratch accumulators, evaluates
    /// per-cell rheology with [`F64x2`] dry-pair skipping across `prep_rows`,
    /// and returns `true` if any cell is wet.
    #[cfg_attr(target_arch = "wasm32", inline(never))]
    pub(crate) fn prepare_substep_fields(&mut self, prep_box: ActiveBox) -> bool {
        let w = self.state.width;
        let params = self.params;
        let (solid_mu, solid_tau) = solid_rheology(&params);
        let h_dry_v = F64x2::splat(H_DRY);
        let mut any_wet = false;

        for iz in prep_box.min_z..=prep_box.max_z {
            let span = self.prep_rows[iz];
            if span.is_empty() {
                continue;
            }
            let lo = iz * w + span.min_x;
            let hi = iz * w + span.max_x + 1;
            zip2_slice(
                &self.state.bed[lo..hi],
                &self.state.thickness[lo..hi],
                &mut self.eta[lo..hi],
                |b, h| b + h,
                |b, h| b + h,
            );
            zero_span(&mut self.outflow_rate, lo, hi);
            zero_span(&mut self.dh, lo, hi);
            zero_span(&mut self.d_ht, lo, hi);
            zero_span(&mut self.d_hc, lo, hi);
            zero_span(&mut self.state.vx, lo, hi);
            zero_span(&mut self.state.vz, lo, hi);
            zero_span(&mut self.speed_buf, lo, hi);
            let wspan = self.wet_rows[iz];
            if wspan.is_empty() {
                continue;
            }
            let wlo = iz * w + wspan.min_x;
            let whi = iz * w + wspan.max_x + 1;
            let thick = &self.state.thickness;
            let temp = &self.state.temperature;
            let mu = &mut self.mu_buf;
            let tau = &mut self.tau_buf;
            let mut i = wlo;
            while i + 2 <= whi {
                let tv = F64x2::from_array([thick[i], thick[i + 1]]);
                let m = tv.gt(h_dry_v);
                if m.any() {
                    any_wet = true;
                    #[cfg(target_arch = "wasm32")]
                    for k in i..(i + 2) {
                        if thick[k] > H_DRY {
                            eval_cell_rheology(
                                temp[k],
                                &params,
                                solid_mu,
                                solid_tau,
                                &mut mu[k],
                                &mut tau[k],
                            );
                        }
                    }
                    #[cfg(not(target_arch = "wasm32"))]
                    if m.all() {
                        if i + 4 <= whi
                            && F64x2::from_array([thick[i + 2], thick[i + 3]])
                                .gt(h_dry_v)
                                .all()
                        {
                            eval_cell_rheology_quad(temp, &params, solid_mu, solid_tau, mu, tau, i);
                            i += 4;
                            continue;
                        }
                        eval_cell_rheology_pair(
                            temp[i],
                            temp[i + 1],
                            &params,
                            solid_mu,
                            solid_tau,
                            mu,
                            tau,
                            i,
                        );
                    } else if thick[i] > H_DRY {
                        eval_cell_rheology(
                            temp[i],
                            &params,
                            solid_mu,
                            solid_tau,
                            &mut mu[i],
                            &mut tau[i],
                        );
                    } else {
                        eval_cell_rheology(
                            temp[i + 1],
                            &params,
                            solid_mu,
                            solid_tau,
                            &mut mu[i + 1],
                            &mut tau[i + 1],
                        );
                    }
                }
                i += 2;
            }
            if i < whi && thick[i] > H_DRY {
                any_wet = true;
                eval_cell_rheology(
                    temp[i],
                    &params,
                    solid_mu,
                    solid_tau,
                    &mut mu[i],
                    &mut tau[i],
                );
            }
        }
        any_wet
    }

    /// Selects a stable adaptive substep over `wb` using [`F64x2`] lane-wise
    /// minima, overwriting `outflow_rate` on active wet rows with precomputed
    /// `crust_frac = clamp(crust / max(h, H_DRY), 0, 1)` for `accumulate_*`.
    #[cfg_attr(target_arch = "wasm32", inline(never))]
    pub(crate) fn choose_substep_dt(
        &mut self,
        max_dt: f64,
        max_face_rate: f64,
        wb: ActiveBox,
    ) -> f64 {
        let w = self.state.width;
        let mut dt_sub = max_dt;
        if max_face_rate > 0.0 {
            let cfl_dt = DIFFUSION_CFL / max_face_rate;
            if cfl_dt < dt_sub {
                dt_sub = cfl_dt;
            }
        }
        let out = &mut self.outflow_rate;
        let thick = &self.state.thickness;
        let crust = &self.state.crust;
        let zero = F64x2::splat(0.0);
        let one = F64x2::splat(1.0);
        let h_dry_v = F64x2::splat(H_DRY);
        let c45 = F64x2::splat(0.45);
        let mut dt_v = F64x2::splat(dt_sub);
        let mut dt_tail = dt_sub;

        for iz in wb.min_z..=wb.max_z {
            let span = self.wet_rows[iz];
            if span.is_empty() {
                continue;
            }
            let row = iz * w;
            let mut i = row + span.min_x;
            let end = row + span.max_x + 1;
            while i + 2 <= end {
                let or = F64x2::from_array([out[i], out[i + 1]]);
                let hv = F64x2::from_array([thick[i], thick[i + 1]]);
                let m = or.gt(zero);
                if m.any() {
                    let safe_or = F64x2::select(m, or, one);
                    let pos_dt = c45 * hv / safe_or;
                    dt_v = dt_v.min(F64x2::select(m, pos_dt, dt_v));
                }
                let cv = F64x2::from_array([crust[i], crust[i + 1]]);
                let [cf0, cf1] = (cv / hv.max(h_dry_v)).max(zero).min(one).to_array();
                out[i] = cf0;
                out[i + 1] = cf1;
                i += 2;
            }
            if i < end {
                if out[i] > 0.0 {
                    let pos_dt = 0.45 * thick[i] / out[i];
                    if pos_dt < dt_tail {
                        dt_tail = pos_dt;
                    }
                }
                out[i] = (crust[i] / thick[i].max(H_DRY)).clamp(0.0, 1.0);
            }
        }
        let [d0, d1] = dt_v.to_array();
        dt_sub = if d0 < d1 { d0 } else { d1 };
        if dt_tail < dt_sub {
            dt_sub = dt_tail;
        }
        dt_sub.max(1.0e-6).min(max_dt)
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
