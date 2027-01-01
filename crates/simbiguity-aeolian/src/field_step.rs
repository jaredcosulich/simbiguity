//! Time-stepping (`advance` / `advance_scalar`), shadow/summary refresh, and
//! [`Simulation`] / [`Snapshot`] implementations for [`DuneField`].

use simbiguity_core::{Seconds, Simulation, Snapshot};
use simbiguity_math::float::{floor, tan};

use crate::avalanche::relax_repose_scalar;
#[cfg(not(target_arch = "wasm32"))]
use crate::avalanche_flat::{relax_repose_flat, relax_repose_flat_scalar};
use crate::field::DuneField;
use crate::slope::{max_slope_deg_flat, max_slope_deg_flat_scalar};
use crate::transport::{saltation_hop_cells, threshold_friction_velocity, volumetric_flux};
use crate::werner::{
    compute_shadow_zone, compute_shadow_zone_flat_x, relax_repose, step_slab_transport,
    step_slab_transport_flat_x_uniform, step_slab_transport_flat_x_uniform_scalar,
};
use crate::werner_flat_x::FlatXStepResult;
use crate::{AeolianInput, AeolianSnapshot, AeolianState};

impl DuneField {
    /// Advances the dune heightfield by `dt` seconds.
    ///
    /// When `max_u_star < threshold_friction_velocity`, strictly zero transport
    /// occurs and all heights remain bit-identical. Large time steps are
    /// automatically sub-stepped so no single slab hop strips more than a
    /// quarter cell thickness, keeping migration smooth and mass-conserved.
    pub fn advance(&mut self, dt: f64) {
        self.advance_steps_impl::<{ simbiguity_math::stencil::HAS_HW_SIMD }>(1, dt);
    }

    /// Scalar reference twin of [`DuneField::advance`] that produces
    /// bit-identical heightfields without SIMD stencil paths.
    pub fn advance_scalar(&mut self, dt: f64) {
        self.advance_steps_impl::<false>(1, dt);
    }

    /// Runs `count` consecutive [`Self::advance`] calls of `dt` seconds each,
    /// deferring readout summary scans (`total_volume_m3`, `max_height_m`,
    /// `max_slope_deg`) to the final step while producing bit-identical heights,
    /// shadow masks, RNG state, and summary fields.
    pub fn advance_steps(&mut self, count: usize, dt: f64) {
        self.advance_steps_impl::<{ simbiguity_math::stencil::HAS_HW_SIMD }>(count, dt);
    }

    /// Scalar reference twin of [`DuneField::advance_steps`].
    pub fn advance_steps_scalar(&mut self, count: usize, dt: f64) {
        self.advance_steps_impl::<false>(count, dt);
    }

    fn advance_steps_impl<const USE_SIMD: bool>(&mut self, count: usize, dt: f64) {
        if count == 0 || !dt.is_finite() || dt <= 0.0 {
            return;
        }
        for _ in 0..count {
            self.state.elapsed_s += dt;
        }

        let u_t = threshold_friction_velocity(&self.material);
        if self.max_u_star < u_t || u_t <= 0.0 {
            self.state.mean_flux_kg_m_s = 0.0;
            return;
        }

        let max_qv = volumetric_flux(&self.material, self.max_u_star);
        let max_hop = saltation_hop_cells(&self.material, self.max_u_star).max(1) as f64;
        let max_slab_one = (max_qv * dt * self.material.p_deposit_bed) / (max_hop * self.cell_size);
        let slab_limit = 0.25 * self.cell_size;
        let substeps = if max_slab_one > slab_limit {
            ((floor(max_slab_one / slab_limit) as usize) + 1).min(32)
        } else {
            1
        };
        let sub_dt = dt / substeps as f64;
        let total_substeps = count * substeps;

        if !self.has_bedrock && !self.has_obstacles && self.wind_dir.y.abs() <= 1e-12 {
            if let Some(us) = self.uniform_u_star {
                self.advance_flat_x_uniform::<USE_SIMD>(total_substeps, sub_dt, us);
                return;
            }
        }
        self.advance_general::<USE_SIMD>(total_substeps, sub_dt);
    }

    fn advance_flat_x_uniform<const USE_SIMD: bool>(
        &mut self,
        substeps: usize,
        sub_dt: f64,
        us: f64,
    ) {
        let tan_repose = tan(self.material.angle_of_repose_deg.to_radians());
        let mut cur_tan_bound = tan(self.state.max_slope_deg.to_radians());
        let mut any_step_moved = false;
        let mut last_flux = 0.0;
        let mut last_vol_sum = 0.0;
        let mut last_max_h = 0.0;
        let mut last_slope_deg: Option<f64> = None;
        let mut relaxed_since_stats = false;

        for sub in 0..substeps {
            let is_last = sub + 1 == substeps;
            let will_relax = cur_tan_bound >= tan_repose - 1e-4;
            let compute_shadow_and_slope = !will_relax;
            let res = self.step_flat_x_with_mode::<USE_SIMD>(sub_dt, us, compute_shadow_and_slope);
            last_flux = res.mean_flux;

            if res.moved {
                any_step_moved = true;
                last_vol_sum = res.vol_sum;
                last_max_h = res.max_h;
                last_slope_deg = res.max_slope_deg;
                relaxed_since_stats = false;
                cur_tan_bound += (2.0 * res.max_abs_delta) / self.cell_size;
                if cur_tan_bound >= tan_repose - 1e-4 {
                    let avalanched = self.relax_flat_with_mode::<USE_SIMD>(true);
                    if avalanched || !compute_shadow_and_slope {
                        relaxed_since_stats = true;
                        last_slope_deg = None;
                        if is_last {
                            let exact_deg = self.flat_slope_with_mode::<USE_SIMD>();
                            cur_tan_bound = tan(exact_deg.to_radians());
                            last_slope_deg = Some(exact_deg);
                        } else {
                            // Keep a conservative upper bound equal to tan_repose so the
                            // next substep still runs relax_repose (a pure no-op on any
                            // cell already at or below repose) without an intermediate
                            // full-grid D8 slope scan.
                            cur_tan_bound = tan_repose;
                        }
                    } else if is_last && last_slope_deg.is_none() {
                        let exact_deg = self.flat_slope_with_mode::<USE_SIMD>();
                        cur_tan_bound = tan(exact_deg.to_radians());
                        last_slope_deg = Some(exact_deg);
                    } else {
                        cur_tan_bound = tan_repose;
                    }
                    self.recompute_shadows();
                } else if let Some(shadowed) = res.shadowed_count {
                    self.state.shadowed_fraction = shadowed as f64 / (self.nx * self.nz) as f64;
                } else {
                    self.recompute_shadows();
                }
            }
        }

        if any_step_moved {
            if relaxed_since_stats {
                last_vol_sum = self.sand.iter().copied().sum();
                last_max_h = self.sand.iter().copied().fold(0.0_f64, f64::max);
            }
            self.state.total_volume_m3 = last_vol_sum * (self.cell_size * self.cell_size);
            self.state.max_height_m = last_max_h;
            self.state.max_slope_deg =
                last_slope_deg.unwrap_or_else(|| self.flat_slope_with_mode::<USE_SIMD>());
        }
        self.state.mean_flux_kg_m_s = last_flux;
    }

    fn advance_general<const USE_SIMD: bool>(&mut self, substeps: usize, sub_dt: f64) {
        let mut last_flux = 0.0;
        for _ in 0..substeps {
            let (mean_flux, moved) = step_slab_transport(
                self.nx,
                self.nz,
                self.cell_size,
                self.wind_dir.x,
                self.wind_dir.y,
                sub_dt,
                &self.material,
                self.boundary,
                &self.u_star,
                &self.bedrock,
                &self.obstacles,
                &self.in_shadow,
                &mut self.sand,
                &mut self.delta_buf,
                &mut self.active_cells,
                &mut self.in_active,
                &mut self.rng,
            );
            last_flux = mean_flux;
            if moved {
                self.relax_with_mode::<USE_SIMD>(false);
                self.recompute_shadows();
            }
        }
        self.refresh_summary(last_flux);
    }

    fn step_flat_x_with_mode<const USE_SIMD: bool>(
        &mut self,
        sub_dt: f64,
        us: f64,
        compute_shadow_and_slope: bool,
    ) -> FlatXStepResult {
        if USE_SIMD {
            step_slab_transport_flat_x_uniform(
                self.nx,
                self.nz,
                self.cell_size,
                self.wind_dir.x,
                sub_dt,
                us,
                &self.material,
                self.boundary,
                compute_shadow_and_slope,
                &mut self.in_shadow,
                &mut self.sand,
                &mut self.delta_buf,
                &mut self.shadow_buf,
                &mut self.rng,
            )
        } else {
            step_slab_transport_flat_x_uniform_scalar(
                self.nx,
                self.nz,
                self.cell_size,
                self.wind_dir.x,
                sub_dt,
                us,
                &self.material,
                self.boundary,
                compute_shadow_and_slope,
                &mut self.in_shadow,
                &mut self.sand,
                &mut self.delta_buf,
                &mut self.shadow_buf,
                &mut self.rng,
            )
        }
    }

    fn relax_flat_with_mode<const USE_SIMD: bool>(&mut self, seed_all: bool) -> bool {
        #[cfg(not(target_arch = "wasm32"))]
        {
            if USE_SIMD {
                relax_repose_flat(
                    self.nx,
                    self.nz,
                    self.cell_size,
                    self.material.angle_of_repose_deg,
                    self.boundary,
                    &mut self.sand,
                    &mut self.active_cells,
                    &mut self.next_active,
                    &mut self.in_active,
                    seed_all,
                )
            } else {
                relax_repose_flat_scalar(
                    self.nx,
                    self.nz,
                    self.cell_size,
                    self.material.angle_of_repose_deg,
                    self.boundary,
                    &mut self.sand,
                    &mut self.active_cells,
                    &mut self.next_active,
                    &mut self.in_active,
                    seed_all,
                )
            }
        }
        // `avalanche_flat` adds ~9 KB to `simbiguity_aeolian_wasm.wasm` (226.6 KB > 221.5 KB budget),
        // so wasm32 reuses the general repose solver while still using `advance_steps` and fast splash.
        #[cfg(target_arch = "wasm32")]
        {
            self.relax_with_mode::<USE_SIMD>(seed_all);
            true
        }
    }

    fn relax_with_mode<const USE_SIMD: bool>(&mut self, seed_all: bool) {
        if USE_SIMD {
            relax_repose(
                self.nx,
                self.nz,
                self.cell_size,
                self.material.angle_of_repose_deg,
                self.boundary,
                &self.bedrock,
                &mut self.sand,
                &mut self.active_cells,
                &mut self.next_active,
                &mut self.in_active,
                seed_all,
            );
        } else {
            relax_repose_scalar(
                self.nx,
                self.nz,
                self.cell_size,
                self.material.angle_of_repose_deg,
                self.boundary,
                &self.bedrock,
                &mut self.sand,
                &mut self.active_cells,
                &mut self.next_active,
                &mut self.in_active,
                seed_all,
            );
        }
    }

    fn flat_slope_with_mode<const USE_SIMD: bool>(&self) -> f64 {
        if USE_SIMD {
            max_slope_deg_flat(self.nx, self.nz, self.cell_size, self.boundary, &self.sand)
        } else {
            max_slope_deg_flat_scalar(self.nx, self.nz, self.cell_size, self.boundary, &self.sand)
        }
    }

    pub(crate) fn recompute_shadows(&mut self) {
        let shadowed = if !self.has_bedrock
            && !self.has_obstacles
            && self.wind_dir.y.abs() <= 1e-12
            && self.wind_dir.x.abs() > 1e-12
        {
            compute_shadow_zone_flat_x(
                self.nx,
                self.nz,
                self.cell_size,
                self.wind_dir.x,
                self.boundary,
                &self.sand,
                &mut self.in_shadow,
            )
        } else {
            compute_shadow_zone(
                self.nx,
                self.nz,
                self.cell_size,
                self.wind_dir.x,
                self.wind_dir.y,
                self.boundary,
                &self.bedrock,
                &self.sand,
                &self.obstacles,
                &mut self.shadow_buf,
                &mut self.in_shadow,
            )
        };
        self.state.shadowed_fraction = shadowed as f64 / (self.nx * self.nz) as f64;
    }

    pub(crate) fn refresh_summary(&mut self, mean_flux_kg_m_s: f64) {
        let mut vol = 0.0;
        let mut max_h = f64::NEG_INFINITY;
        for i in 0..self.sand.len() {
            vol += self.sand[i];
            let h = self.bedrock[i] + self.sand[i];
            if h > max_h {
                max_h = h;
            }
        }
        self.state.total_volume_m3 = vol * (self.cell_size * self.cell_size);
        self.state.max_height_m = if max_h.is_finite() { max_h } else { 0.0 };
        self.state.max_slope_deg = self.max_slope_deg();
        self.state.mean_flux_kg_m_s = mean_flux_kg_m_s;
    }
}

impl Simulation for DuneField {
    type State = AeolianState;
    type Input = AeolianInput;

    fn step(&mut self, dt: Seconds) {
        self.advance(dt.get());
    }

    fn apply(&mut self, input: Self::Input) {
        match input {
            AeolianInput::SetUniformWind {
                u_star,
                wind_dir_xz,
            } => {
                let _ = self.set_uniform_friction_velocity(u_star);
                let _ = self.set_wind_direction(wind_dir_xz);
            }
            AeolianInput::SetWindField {
                u_star,
                wind_dir_xz,
            } => {
                let _ = self.set_friction_velocity(&u_star);
                let _ = self.set_wind_direction(wind_dir_xz);
            }
            AeolianInput::SetWindDirection(dir) => {
                let _ = self.set_wind_direction(dir);
            }
            AeolianInput::SetMaterial(mat) => {
                let _ = self.set_material(mat);
            }
        }
    }

    fn state(&self) -> &Self::State {
        &self.state
    }
}

impl Snapshot for DuneField {
    type Snapshot = AeolianSnapshot;

    fn snapshot(&self) -> Self::Snapshot {
        AeolianSnapshot {
            field: self.clone(),
        }
    }

    fn restore(&mut self, snapshot: &Self::Snapshot) {
        *self = snapshot.field.clone();
    }
}

#[cfg(test)]
mod tests {
    use alloc::vec;

    use super::*;
    use crate::transport::GrainMaterial;

    /// Verifies `DuneField::advance_scalar` produces bit-identical state and
    /// heightfields to `DuneField::advance` across multiple steps.
    #[test]
    fn advance_scalar_matches_advance_bit_for_bit() {
        let nx = 24;
        let nz = 12;
        let mut heights = vec![0.4; nx * nz];
        heights[5 * nx + 8] = 1.6;
        heights[6 * nx + 12] = 0.9;
        let mut simd =
            DuneField::new(nx, nz, &heights, 1.0, GrainMaterial::sand()).expect("valid dune field");
        simd.set_uniform_friction_velocity(0.45)
            .expect("valid u_star");
        let mut scalar = simd.clone();

        for _ in 0..4 {
            simd.advance(1.0);
            scalar.advance_scalar(1.0);
        }
        assert_eq!(simd.state(), scalar.state());
        assert_eq!(simd.in_shadow, scalar.in_shadow);
        assert_eq!(simd.rng, scalar.rng);
        for (a, b) in simd.sand_depths().iter().zip(scalar.sand_depths()) {
            assert_eq!(a.to_bits(), b.to_bits());
        }
    }

    /// Verifies `DuneField::advance_steps` and `advance_steps_scalar` produce
    /// bit-identical heights, shadow masks, RNG state, and summary readouts to
    /// calling `advance` in a loop, and treat zero/non-positive/NaN inputs as
    /// no-ops.
    #[test]
    fn advance_steps_matches_looped_advance_bit_for_bit() {
        let nx = 32;
        let nz = 16;
        let mut heights = vec![0.4; nx * nz];
        heights[5 * nx + 8] = 2.4;
        heights[8 * nx + 18] = 1.9;
        let mut batched =
            DuneField::new(nx, nz, &heights, 1.0, GrainMaterial::sand()).expect("valid dune field");
        batched
            .set_uniform_friction_velocity(0.48)
            .expect("valid u_star");
        let mut batched_scalar = batched.clone();
        let mut looped = batched.clone();

        // Edge cases: count = 0, dt <= 0, and NaN must be pure no-ops.
        batched.advance_steps(0, 3600.0);
        batched.advance_steps(4, 0.0);
        batched.advance_steps(4, -10.0);
        batched.advance_steps(4, f64::NAN);
        assert_eq!(batched.state(), looped.state());

        batched.advance_steps(6, 7_200.0);
        batched_scalar.advance_steps_scalar(6, 7_200.0);
        for _ in 0..6 {
            looped.advance(7_200.0);
        }

        assert_eq!(batched.state(), looped.state());
        assert_eq!(batched_scalar.state(), looped.state());
        assert_eq!(batched.in_shadow, looped.in_shadow);
        assert_eq!(batched_scalar.in_shadow, looped.in_shadow);
        assert_eq!(batched.rng, looped.rng);
        assert_eq!(batched_scalar.rng, looped.rng);
        for ((a, b), c) in batched
            .sand_depths()
            .iter()
            .zip(batched_scalar.sand_depths())
            .zip(looped.sand_depths())
        {
            assert_eq!(a.to_bits(), c.to_bits());
            assert_eq!(b.to_bits(), c.to_bits());
        }

        // Below threshold: elapsed_s accumulates while sand remains bit-identical.
        let mut quiet = batched.clone();
        quiet
            .set_uniform_friction_velocity(0.10)
            .expect("below threshold u_star");
        let before = quiet.sand_depths().to_vec();
        let t0 = quiet.state().elapsed_s;
        quiet.advance_steps(5, 100.0);
        assert_eq!(quiet.state().elapsed_s, t0 + 500.0);
        assert_eq!(quiet.state().mean_flux_kg_m_s, 0.0);
        assert_eq!(quiet.sand_depths(), before.as_slice());
    }
}
