//! Stateful 2D coastal surf-zone simulation (`SurfZone`) implementing
//! [`simbiguity_core::Simulation`] and [`simbiguity_core::Snapshot`].

use alloc::vec;
use alloc::vec::Vec;
use core::f64::consts::PI;

use simbiguity_core::{Rng, Seconds, Simulation};

pub use crate::bathymetry::{planar_beach, sandbar_rip_beach};
use crate::breaking::{classify_breaker, iribarren_from_period};
use crate::circulation::step_circulation;
use crate::error::SurfError;
use crate::surface::{
    update_instantaneous_surface, update_instantaneous_surface_scalar, update_wetness_only,
};
use crate::tracers::{advect_tracer, advect_tracer_scalar};
use crate::types::validate_params;
pub use crate::types::{
    SurfInput, SurfParams, SurfSnapshot, SurfState, DEFAULT_BOTTOM_FRICTION, DEFAULT_SEED,
};
use crate::wave_field::compute_wave_field;
use crate::wave_forcing::{update_wave_forcing, WaveCache};

/// Deterministic 2D coastal surf-zone hydrodynamics engine.
#[derive(Debug, Clone)]
pub struct SurfZone {
    pub(crate) params: SurfParams,
    pub(crate) time: f64,
    pub(crate) rng: Rng,
    pub(crate) group_phase_a: f64,
    pub(crate) group_phase_b: f64,
    pub(crate) bed: Vec<f64>,
    pub(crate) max_depth: f64,
    pub(crate) offshore_setdown: f64,
    // Precomputed linear/breaking wave field (updated when swell or bathymetry changes).
    pub(crate) wave_height: Vec<f64>,
    pub(crate) wavenumber_field: Vec<f64>,
    pub(crate) ray_angle: Vec<f64>,
    pub(crate) phase: Vec<f64>,
    pub(crate) breaker_intensity: Vec<f64>,
    pub(crate) curl_amount: Vec<f64>,
    pub(crate) force_x: Vec<f64>,
    pub(crate) force_z: Vec<f64>,
    pub(crate) wave_cache: WaveCache,
    // Time-evolving hydrodynamic & tracer fields.
    pub(crate) setup: Vec<f64>,
    pub(crate) vel_x: Vec<f64>,
    pub(crate) vel_z: Vec<f64>,
    pub(crate) surface_elevation: Vec<f64>,
    pub(crate) foam: Vec<f64>,
    pub(crate) dye: Vec<f64>,
    pub(crate) wetness: Vec<f64>,
    // Scratch buffers to keep `step()` allocation-free.
    pub(crate) scratch_a: Vec<f64>,
    pub(crate) scratch_b: Vec<f64>,
    // Precomputed per-row packed `(wet_end | (interior_end << 16))` column bounds for circulation.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) circ_row_bounds: Vec<u32>,
    // True once any non-zero dye has been injected and not yet cleared.
    pub(crate) dye_active: bool,
    // Cached summary state.
    pub(crate) summary: SurfState,
}

#[inline(never)]
pub(crate) fn zero_f64_vec(n: usize) -> Vec<f64> {
    vec![0.0; n]
}

impl SurfZone {
    /// Builds a new [`SurfZone`] over an explicit `width × height` row-major
    /// `bed` bathymetry (`m`, negative underwater, positive on dry beach).
    pub fn new(params: SurfParams, bed: Vec<f64>) -> Result<Self, SurfError> {
        let len = validate_params(&params)?;
        if bed.len() != len {
            return Err(SurfError::SliceLengthMismatch {
                expected: len,
                actual: bed.len(),
            });
        }
        for (i, &b) in bed.iter().enumerate() {
            if !b.is_finite() {
                return Err(SurfError::InvalidCellValue { index: i, value: b });
            }
        }

        let mut rng = Rng::new(params.seed);
        let group_phase_a = rng.next_f64() * 2.0 * PI;
        let group_phase_b = rng.next_f64() * 2.0 * PI;

        let xi0 = iribarren_from_period(
            params.beach_slope,
            params.offshore_height,
            params.wave_period,
        );
        let breaker_type = classify_breaker(xi0);

        let mut sim = Self {
            params,
            time: 0.0,
            rng,
            group_phase_a,
            group_phase_b,
            bed,
            max_depth: 1.0,
            offshore_setdown: 0.0,
            wave_height: zero_f64_vec(len),
            wavenumber_field: zero_f64_vec(len),
            ray_angle: zero_f64_vec(len),
            phase: zero_f64_vec(len),
            breaker_intensity: zero_f64_vec(len),
            curl_amount: zero_f64_vec(len),
            force_x: zero_f64_vec(len),
            force_z: zero_f64_vec(len),
            wave_cache: WaveCache::new(len, params.height),
            setup: zero_f64_vec(len),
            vel_x: zero_f64_vec(len),
            vel_z: zero_f64_vec(len),
            surface_elevation: zero_f64_vec(len),
            foam: zero_f64_vec(len),
            dye: zero_f64_vec(len),
            wetness: zero_f64_vec(len),
            scratch_a: zero_f64_vec(len),
            scratch_b: zero_f64_vec(len),
            #[cfg(not(target_arch = "wasm32"))]
            circ_row_bounds: vec![params.width as u32; params.height],
            dye_active: false,
            summary: SurfState {
                time: 0.0,
                iribarren: xi0,
                breaker_type,
                breaking_depth: 0.0,
                breaking_height: 0.0,
                max_setup: 0.0,
                max_rip_speed: 0.0,
                max_longshore_speed: 0.0,
                mean_foam: 0.0,
            },
        };
        sim.recompute_wave_field();
        sim.update_surface_zero();
        sim.refresh_summary();
        Ok(sim)
    }

    /// Convenience constructor on a planar sloping beach.
    pub fn planar(params: SurfParams) -> Result<Self, SurfError> {
        let _ = validate_params(&params)?;
        let bed = planar_beach(
            params.width,
            params.height,
            params.cell_size,
            params.beach_slope,
            0.78,
        );
        Self::new(params, bed)
    }

    /// Convenience constructor on a sandbar beach with a central rip channel.
    pub fn with_sandbar_rip(
        params: SurfParams,
        bar_height_m: f64,
        gap_half_width_m: f64,
    ) -> Result<Self, SurfError> {
        let _ = validate_params(&params)?;
        let bed = sandbar_rip_beach(
            params.width,
            params.height,
            params.cell_size,
            params.beach_slope,
            bar_height_m,
            gap_half_width_m,
        );
        Self::new(params, bed)
    }

    /// Recomputes wave shoaling, Snell refraction, McCowan / Battjes–Janssen
    /// breaking, and Longuet-Higgins & Stewart radiation-stress forcing across
    /// the bathymetry grid.
    pub fn recompute_wave_field(&mut self) {
        compute_wave_field(self);
    }

    pub(crate) fn update_surface_zero(&mut self) {
        if simbiguity_math::stencil::HAS_HW_SIMD {
            update_instantaneous_surface(self, 0.0);
        } else {
            update_instantaneous_surface_scalar(self, 0.0);
        }
    }

    #[inline(always)]
    fn advect_tracers<const USE_SIMD: bool>(&mut self, dt_clamped: f64) {
        if USE_SIMD {
            advect_tracer(
                self.params.width,
                self.params.height,
                self.params.cell_size,
                dt_clamped,
                0.22,
                0.16,
                0.16,
                &self.bed,
                &self.vel_x,
                &self.vel_z,
                &self.wave_height,
                Some(&self.breaker_intensity),
                0.52,
                &mut self.foam,
                &mut self.scratch_a,
            );
            if self.dye_active {
                advect_tracer(
                    self.params.width,
                    self.params.height,
                    self.params.cell_size,
                    dt_clamped,
                    0.015,
                    0.09,
                    0.0,
                    &self.bed,
                    &self.vel_x,
                    &self.vel_z,
                    &self.wave_height,
                    None,
                    0.0,
                    &mut self.dye,
                    &mut self.scratch_a,
                );
            }
        } else {
            advect_tracer_scalar(
                self.params.width,
                self.params.height,
                self.params.cell_size,
                dt_clamped,
                0.22,
                0.16,
                0.16,
                &self.bed,
                &self.vel_x,
                &self.vel_z,
                &self.wave_height,
                Some(&self.breaker_intensity),
                0.52,
                &mut self.foam,
                &mut self.scratch_a,
            );
            if self.dye_active {
                advect_tracer_scalar(
                    self.params.width,
                    self.params.height,
                    self.params.cell_size,
                    dt_clamped,
                    0.015,
                    0.09,
                    0.0,
                    &self.bed,
                    &self.vel_x,
                    &self.vel_z,
                    &self.wave_height,
                    None,
                    0.0,
                    &mut self.dye,
                    &mut self.scratch_a,
                );
            }
        }
    }

    #[inline(never)]
    fn step_impl<const USE_SIMD: bool>(&mut self, dt: Seconds, warmup_only: bool) {
        let dt_s = dt.0;
        if !(dt_s.is_finite() && dt_s > 0.0) {
            return;
        }
        let dt_clamped = dt_s.min(0.25);
        self.time += dt_clamped;

        step_circulation::<USE_SIMD>(
            self.params.width,
            self.params.height,
            self.params.cell_size,
            dt_clamped,
            self.params.bottom_friction,
            self.max_depth,
            self.offshore_setdown,
            &self.bed,
            &self.wave_height,
            &self.force_x,
            &self.force_z,
            #[cfg(not(target_arch = "wasm32"))]
            &self.circ_row_bounds,
            &mut self.setup,
            &mut self.vel_x,
            &mut self.vel_z,
            &mut self.scratch_a,
            &mut self.scratch_b,
        );

        update_wave_forcing::<USE_SIMD>(self);

        if warmup_only {
            update_wetness_only(self, dt_clamped);
        } else if USE_SIMD {
            update_instantaneous_surface(self, dt_clamped);
        } else {
            update_instantaneous_surface_scalar(self, dt_clamped);
        }

        self.advect_tracers::<USE_SIMD>(dt_clamped);

        if !warmup_only {
            self.refresh_summary();
        }
    }

    /// Warm-up step advancing circulation, dry-beach swash wetness, foam, and
    /// active dye identically to [`Simulation::step`] while skipping unused
    /// intermediate wet-cell surface cosines and summary scans.
    ///
    /// Call [`Simulation::step`] on the final warm-up step to populate
    /// `surface_elevation` and `summary` bit-identically.
    pub fn step_warmup(&mut self, dt: Seconds) {
        self.step_impl::<{ simbiguity_math::stencil::HAS_HW_SIMD }>(dt, true);
    }

    /// Scalar reference twin of [`Self::step_warmup`].
    pub fn step_warmup_scalar(&mut self, dt: Seconds) {
        self.step_impl::<false>(dt, true);
    }

    /// Scalar reference twin of [`Simulation::step`] that produces bit-identical
    /// fields without SIMD stencil paths.
    pub fn step_scalar(&mut self, dt: Seconds) {
        self.step_impl::<false>(dt, false);
    }
}

impl Simulation for SurfZone {
    type State = SurfState;
    type Input = SurfInput;

    fn step(&mut self, dt: Seconds) {
        self.step_impl::<{ simbiguity_math::stencil::HAS_HW_SIMD }>(dt, false);
    }

    fn apply(&mut self, input: Self::Input) {
        match input {
            SurfInput::SetSwell {
                offshore_height,
                wave_period,
                offshore_angle_rad,
            } => {
                let _ = self.set_swell(offshore_height, wave_period, offshore_angle_rad);
            }
            SurfInput::InjectDye {
                x_m,
                z_m,
                radius_m,
                amount,
            } => {
                self.inject_dye(x_m, z_m, radius_m, amount);
            }
            SurfInput::ClearDye => {
                self.dye.fill(0.0);
                self.dye_active = false;
            }
        }
    }

    fn state(&self) -> &Self::State {
        &self.summary
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use simbiguity_core::Snapshot;

    /// Verifies that the SIMD surf-zone step matches the scalar reference twin
    /// bit-for-bit across all hydrodynamic, elevation, tracer, and wetness fields.
    #[test]
    fn surf_step_scalar_matches_step_bit_for_bit() {
        let params = SurfParams {
            width: 25,
            height: 17,
            ..SurfParams::default()
        };
        let mut sim_simd = SurfZone::with_sandbar_rip(params, 0.9, 10.0).expect("valid surf zone");
        sim_simd.inject_dye(45.0, 20.0, 8.0, 1.0);
        let mut sim_scalar = sim_simd.clone();

        for _ in 0..4 {
            sim_simd.step(Seconds(0.15));
            sim_scalar.step_scalar(Seconds(0.15));
        }

        let snap_simd = sim_simd.snapshot();
        let snap_scalar = sim_scalar.snapshot();
        for (a, b) in snap_simd.setup.iter().zip(snap_scalar.setup.iter()) {
            assert_eq!(a.to_bits(), b.to_bits());
        }
        for (a, b) in snap_simd.vel_x.iter().zip(snap_scalar.vel_x.iter()) {
            assert_eq!(a.to_bits(), b.to_bits());
        }
        for (a, b) in snap_simd.vel_z.iter().zip(snap_scalar.vel_z.iter()) {
            assert_eq!(a.to_bits(), b.to_bits());
        }
        for (a, b) in snap_simd
            .surface_elevation
            .iter()
            .zip(snap_scalar.surface_elevation.iter())
        {
            assert_eq!(a.to_bits(), b.to_bits());
        }
        for (a, b) in snap_simd.foam.iter().zip(snap_scalar.foam.iter()) {
            assert_eq!(a.to_bits(), b.to_bits());
        }
        for (a, b) in snap_simd.dye.iter().zip(snap_scalar.dye.iter()) {
            assert_eq!(a.to_bits(), b.to_bits());
        }
        for (a, b) in snap_simd.wetness.iter().zip(snap_scalar.wetness.iter()) {
            assert_eq!(a.to_bits(), b.to_bits());
        }
    }

    /// Verifies `step_warmup` and `step_warmup_scalar` followed by a final `step`
    /// match full `step` / `step_scalar` bit-for-bit across every hydrodynamic,
    /// surface, tracer, wetness, and summary field.
    #[test]
    fn surf_step_warmup_matches_full_step_bit_for_bit() {
        let params = SurfParams {
            width: 25,
            height: 17,
            ..SurfParams::default()
        };
        let mut sim_full = SurfZone::with_sandbar_rip(params, 0.9, 10.0).expect("valid surf zone");
        let mut sim_warm = sim_full.clone();
        let mut sim_warm_scalar = sim_full.clone();

        for idx in 0..6 {
            sim_full.step(Seconds(0.2));
            if idx < 5 {
                sim_warm.step_warmup(Seconds(0.2));
                sim_warm_scalar.step_warmup_scalar(Seconds(0.2));
            } else {
                sim_warm.step(Seconds(0.2));
                sim_warm_scalar.step_scalar(Seconds(0.2));
            }
            if idx == 3 {
                sim_full.inject_dye(45.0, 20.0, 8.0, 1.0);
                sim_warm.inject_dye(45.0, 20.0, 8.0, 1.0);
                sim_warm_scalar.inject_dye(45.0, 20.0, 8.0, 1.0);
            }
        }

        let snap_full = sim_full.snapshot();
        let snap_warm = sim_warm.snapshot();
        let snap_scalar = sim_warm_scalar.snapshot();
        for (a, b, c) in snap_full
            .surface_elevation
            .iter()
            .zip(snap_warm.surface_elevation.iter())
            .zip(snap_scalar.surface_elevation.iter())
            .map(|((a, b), c)| (a, b, c))
        {
            assert_eq!(a.to_bits(), b.to_bits());
            assert_eq!(a.to_bits(), c.to_bits());
        }
        for (a, b, c) in snap_full
            .wetness
            .iter()
            .zip(snap_warm.wetness.iter())
            .zip(snap_scalar.wetness.iter())
            .map(|((a, b), c)| (a, b, c))
        {
            assert_eq!(a.to_bits(), b.to_bits());
            assert_eq!(a.to_bits(), c.to_bits());
        }
        assert_eq!(sim_full.state(), sim_warm.state());
        assert_eq!(sim_full.state(), sim_warm_scalar.state());
    }
}
