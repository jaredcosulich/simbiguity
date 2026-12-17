//! Stateful 2D coastal surf-zone simulation (`SurfZone`) implementing
//! [`simbiguity_core::Simulation`] and [`simbiguity_core::Snapshot`].

use alloc::vec;
use alloc::vec::Vec;
use core::f64::consts::PI;

use simbiguity_core::{Rng, Seconds, Simulation, Snapshot};
use simbiguity_math::float::exp;

pub use crate::bathymetry::{planar_beach, sandbar_rip_beach};
use crate::breaking::{classify_breaker, iribarren_from_period};
use crate::circulation::step_circulation;
use crate::currents::MIN_CIRC_DEPTH;
use crate::error::SurfError;
use crate::surface::{update_instantaneous_surface, update_instantaneous_surface_scalar};
use crate::tracers::{advect_tracer, advect_tracer_scalar};
use crate::types::validate_params;
pub use crate::types::{
    SurfInput, SurfParams, SurfSnapshot, SurfState, DEFAULT_BOTTOM_FRICTION, DEFAULT_SEED,
};
use crate::wave_field::compute_wave_field;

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
    // Cached summary state.
    pub(crate) summary: SurfState,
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
            wave_height: vec![0.0; len],
            wavenumber_field: vec![0.0; len],
            ray_angle: vec![0.0; len],
            phase: vec![0.0; len],
            breaker_intensity: vec![0.0; len],
            curl_amount: vec![0.0; len],
            force_x: vec![0.0; len],
            force_z: vec![0.0; len],
            setup: vec![0.0; len],
            vel_x: vec![0.0; len],
            vel_z: vec![0.0; len],
            surface_elevation: vec![0.0; len],
            foam: vec![0.0; len],
            dye: vec![0.0; len],
            wetness: vec![0.0; len],
            scratch_a: vec![0.0; len],
            scratch_b: vec![0.0; len],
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

    fn refresh_summary(&mut self) {
        let mut max_setup = 0.0_f64;
        let mut max_rip = 0.0_f64;
        let mut max_long = 0.0_f64;
        let mut foam_sum = 0.0_f64;
        let mut wet_cnt = 0usize;

        for i in 0..self.bed.len() {
            if -self.bed[i] > MIN_CIRC_DEPTH {
                if self.setup[i] > max_setup {
                    max_setup = self.setup[i];
                }
                if -self.vel_x[i] > max_rip {
                    max_rip = -self.vel_x[i];
                }
                let av = self.vel_z[i].abs();
                if av > max_long {
                    max_long = av;
                }
                foam_sum += self.foam[i].clamp(0.0, 1.0);
                wet_cnt += 1;
            }
        }
        self.summary.time = self.time;
        self.summary.max_setup = max_setup;
        self.summary.max_rip_speed = max_rip;
        self.summary.max_longshore_speed = max_long;
        self.summary.mean_foam = if wet_cnt > 0 {
            foam_sum / (wet_cnt as f64)
        } else {
            0.0
        };
    }

    /// Injects a circular Gaussian dye patch at world coordinates `(x_m, z_m)`.
    pub fn inject_dye(&mut self, x_m: f64, z_m: f64, radius_m: f64, amount: f64) {
        if !(x_m.is_finite() && z_m.is_finite() && radius_m.is_finite() && amount.is_finite()) {
            return;
        }
        let r = radius_m.max(self.params.cell_size);
        let inv_2r2 = 0.5 / (r * r);
        let amt = amount.clamp(0.0, 1.5);
        let w = self.params.width;
        let h = self.params.height;
        let dx = self.params.cell_size;
        let lz = h as f64 * dx;

        for iz in 0..h {
            let z = (iz as f64 + 0.5) * dx;
            let mut dz = (z - z_m).abs();
            if dz > 0.5 * lz {
                dz = lz - dz;
            }
            let row = iz * w;
            for ix in 0..w {
                let idx = row + ix;
                if -self.bed[idx] <= 0.02 {
                    continue;
                }
                let x = (ix as f64 + 0.5) * dx;
                let dx_p = x - x_m;
                let g = exp(-(dx_p * dx_p + dz * dz) * inv_2r2);
                if g > 1e-3 {
                    self.dye[idx] = (self.dye[idx] + amt * g).clamp(0.0, 1.5);
                }
            }
        }
    }

    /// Updates offshore swell parameters and recomputes the wave field.
    pub fn set_swell(
        &mut self,
        offshore_height: f64,
        wave_period: f64,
        offshore_angle_rad: f64,
    ) -> Result<(), SurfError> {
        let mut next = self.params;
        next.offshore_height = offshore_height;
        next.wave_period = wave_period;
        next.offshore_angle_rad = offshore_angle_rad;
        let _ = validate_params(&next)?;
        self.params = next;
        self.recompute_wave_field();
        self.update_surface_zero();
        self.refresh_summary();
        Ok(())
    }

    /// Updates beach slope and rebuilds the planar or sandbar bathymetry.
    pub fn set_bathymetry(&mut self, beach_slope: f64, bed: Vec<f64>) -> Result<(), SurfError> {
        let len = self.params.width * self.params.height;
        if bed.len() != len {
            return Err(SurfError::SliceLengthMismatch {
                expected: len,
                actual: bed.len(),
            });
        }
        if !beach_slope.is_finite() || beach_slope <= 0.0 || beach_slope > 1.5 {
            return Err(SurfError::InvalidParameter {
                name: "beach_slope",
                value: beach_slope,
            });
        }
        for (i, &b) in bed.iter().enumerate() {
            if !b.is_finite() {
                return Err(SurfError::InvalidCellValue { index: i, value: b });
            }
        }
        self.params.beach_slope = beach_slope;
        self.bed = bed;
        self.recompute_wave_field();
        self.update_surface_zero();
        self.refresh_summary();
        Ok(())
    }

    fn update_surface_zero(&mut self) {
        if simbiguity_math::stencil::HAS_HW_SIMD {
            update_instantaneous_surface(self, 0.0);
        } else {
            update_instantaneous_surface_scalar(self, 0.0);
        }
    }

    fn step_impl<const USE_SIMD: bool>(&mut self, dt: Seconds) {
        let dt_s = dt.0;
        if !(dt_s.is_finite() && dt_s > 0.0) {
            return;
        }
        let dt_clamped = dt_s.min(0.25);
        self.time += dt_clamped;

        if USE_SIMD {
            step_circulation::<true>(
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
                &mut self.setup,
                &mut self.vel_x,
                &mut self.vel_z,
                &mut self.scratch_a,
                &mut self.scratch_b,
            );
            update_instantaneous_surface(self, dt_clamped);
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
        } else {
            step_circulation::<false>(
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
                &mut self.setup,
                &mut self.vel_x,
                &mut self.vel_z,
                &mut self.scratch_a,
                &mut self.scratch_b,
            );
            update_instantaneous_surface_scalar(self, dt_clamped);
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

        self.refresh_summary();
    }

    /// Scalar reference twin of [`Simulation::step`] that produces bit-identical
    /// fields without SIMD stencil paths.
    pub fn step_scalar(&mut self, dt: Seconds) {
        self.step_impl::<false>(dt);
    }
}

impl Simulation for SurfZone {
    type State = SurfState;
    type Input = SurfInput;

    fn step(&mut self, dt: Seconds) {
        self.step_impl::<{ simbiguity_math::stencil::HAS_HW_SIMD }>(dt);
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
            }
        }
    }

    fn state(&self) -> &Self::State {
        &self.summary
    }
}

impl Snapshot for SurfZone {
    type Snapshot = SurfSnapshot;

    fn snapshot(&self) -> Self::Snapshot {
        SurfSnapshot {
            params: self.params,
            time: self.time,
            rng: self.rng.clone(),
            bed: self.bed.clone(),
            setup: self.setup.clone(),
            vel_x: self.vel_x.clone(),
            vel_z: self.vel_z.clone(),
            surface_elevation: self.surface_elevation.clone(),
            foam: self.foam.clone(),
            dye: self.dye.clone(),
            wetness: self.wetness.clone(),
        }
    }

    fn restore(&mut self, snap: &Self::Snapshot) {
        self.params = snap.params;
        self.time = snap.time;
        self.rng = snap.rng.clone();
        self.bed = snap.bed.clone();
        self.setup = snap.setup.clone();
        self.vel_x = snap.vel_x.clone();
        self.vel_z = snap.vel_z.clone();
        self.surface_elevation = snap.surface_elevation.clone();
        self.foam = snap.foam.clone();
        self.dye = snap.dye.clone();
        self.wetness = snap.wetness.clone();
        self.recompute_wave_field();
        self.refresh_summary();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
}
