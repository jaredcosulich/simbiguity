//! [`Glacier`] construction, configuration setters, and
//! [`simbiguity_core::Simulation`] / [`simbiguity_core::Snapshot`] traits.

use alloc::vec;
use alloc::vec::Vec;

use simbiguity_core::{Rng, Seconds, Simulation, Snapshot};

use crate::balance::MassBalanceParams;
use crate::error::GlacierError;
use crate::params::{Boundary, GlacierParams, DEFAULT_SEED};
use crate::sia::SECONDS_PER_YEAR;
use crate::sliding::SlidingParams;
use crate::state::{GlacierInput, GlacierSnapshot, GlacierState};

/// Maximum adaptive substeps allowed inside a single [`Glacier::step`] call.
const MAX_SUBSTEPS_PER_STEP: usize = 2048;

/// 2D shallow-ice glacier simulator over an arbitrary bedrock heightfield.
#[derive(Debug, Clone, PartialEq)]
pub struct Glacier {
    pub(crate) state: GlacierState,
    pub(crate) params: GlacierParams,
    pub(crate) boundary: Boundary,
    pub(crate) rng: Rng,
    // Pre-allocated scratch buffers so `step()` performs zero heap allocations.
    pub(crate) surface: Vec<f64>,
    pub(crate) flux_x: Vec<f64>,
    pub(crate) flux_z: Vec<f64>,
    pub(crate) outflow: Vec<f64>,
    pub(crate) scale: Vec<f64>,
}

impl Glacier {
    /// Creates a new ice-free `width × height` glacier simulation over bedrock
    /// elevations `bed` (row-major `iz * width + ix`, metres) with square grid
    /// spacing `cell_size` (metres) and default temperate valley parameters.
    ///
    /// Defaults to [`Boundary::Closed`], temperate ice (`273.15 K`), linear
    /// mass balance around `2800 m` ELA, Weertman basal sliding, and
    /// [`DEFAULT_SEED`].
    pub fn new(
        width: usize,
        height: usize,
        bed: &[f64],
        cell_size: f64,
    ) -> Result<Self, GlacierError> {
        Self::with_params(width, height, bed, cell_size, GlacierParams::default())
    }

    /// Creates a new `width × height` glacier simulation with custom
    /// [`GlacierParams`].
    pub fn with_params(
        width: usize,
        height: usize,
        bed: &[f64],
        cell_size: f64,
        params: GlacierParams,
    ) -> Result<Self, GlacierError> {
        if width < 2 || height < 2 {
            return Err(GlacierError::InvalidDimensions {
                reason: "width and height must both be >= 2",
            });
        }
        let n = width
            .checked_mul(height)
            .ok_or(GlacierError::InvalidDimensions {
                reason: "width * height overflows usize",
            })?;
        if bed.len() != n {
            return Err(GlacierError::SliceLengthMismatch {
                expected: n,
                actual: bed.len(),
            });
        }
        if !(cell_size.is_finite() && cell_size > 0.0) {
            return Err(GlacierError::InvalidParameter {
                name: "cell_size",
                value: cell_size,
            });
        }
        for (index, &b) in bed.iter().enumerate() {
            if !b.is_finite() {
                return Err(GlacierError::InvalidCellValue { index, value: b });
            }
        }
        params.validate()?;

        let x_faces = (width - 1) * height;
        let z_faces = width * (height - 1);

        let state = GlacierState {
            width,
            height,
            cell_size,
            time_s: 0.0,
            bed: bed.to_vec(),
            thickness: vec![0.0; n],
            surface_vx: vec![0.0; n],
            surface_vz: vec![0.0; n],
            basal_sliding: vec![0.0; n],
            abrasion_rate: vec![0.0; n],
            mass_balance: vec![0.0; n],
            initial_volume_m3: 0.0,
            cumulative_mass_balance_m3: 0.0,
            calving_outflow_volume_m3: 0.0,
            substeps_last_step: 0,
        };

        let mut glacier = Self {
            state,
            params,
            boundary: Boundary::Closed,
            rng: Rng::new(DEFAULT_SEED),
            surface: vec![0.0; n],
            flux_x: vec![0.0; x_faces],
            flux_z: vec![0.0; z_faces],
            outflow: vec![0.0; n],
            scale: vec![1.0; n],
        };
        glacier.refresh_diagnostics();
        Ok(glacier)
    }

    /// Replaces the deterministic RNG seed used for stochastic perturbations.
    pub fn set_seed(&mut self, seed: u64) {
        self.rng = Rng::new(seed);
    }

    /// Sets the domain boundary condition.
    pub fn set_boundary(&mut self, boundary: Boundary) {
        self.boundary = boundary;
    }

    /// Returns the active domain boundary condition.
    #[inline]
    pub fn boundary(&self) -> Boundary {
        self.boundary
    }

    /// Sets the baseline equilibrium-line altitude (ELA) in metres.
    pub fn set_ela(&mut self, ela_m: f64) -> Result<(), GlacierError> {
        if !ela_m.is_finite() {
            return Err(GlacierError::InvalidParameter {
                name: "ela_m",
                value: ela_m,
            });
        }
        self.params.balance.ela_m = ela_m;
        self.refresh_mass_balance_field();
        Ok(())
    }

    /// Sets the linear vertical mass-balance gradient `db/dz` in `yr⁻¹`.
    pub fn set_balance_gradient(&mut self, gradient_per_year: f64) -> Result<(), GlacierError> {
        if !(gradient_per_year.is_finite() && gradient_per_year >= 0.0) {
            return Err(GlacierError::InvalidParameter {
                name: "gradient_per_year",
                value: gradient_per_year,
            });
        }
        self.params.balance.gradient_per_year = gradient_per_year;
        self.refresh_mass_balance_field();
        Ok(())
    }

    /// Sets climate temperature anomaly (`°C`) and precipitation scale (`>= 0`).
    pub fn set_climate(
        &mut self,
        temp_offset_c: f64,
        precip_scale: f64,
    ) -> Result<(), GlacierError> {
        if !temp_offset_c.is_finite() {
            return Err(GlacierError::InvalidParameter {
                name: "temp_offset_c",
                value: temp_offset_c,
            });
        }
        if !(precip_scale.is_finite() && precip_scale >= 0.0) {
            return Err(GlacierError::InvalidParameter {
                name: "precip_scale",
                value: precip_scale,
            });
        }
        self.params.balance.temp_offset_c = temp_offset_c;
        self.params.balance.precip_scale = precip_scale;
        self.refresh_mass_balance_field();
        Ok(())
    }

    /// Sets or clears a spatially uniform mass-balance override (`m/yr`).
    pub fn set_uniform_balance(
        &mut self,
        balance_m_per_yr: Option<f64>,
    ) -> Result<(), GlacierError> {
        if let Some(u) = balance_m_per_yr {
            if !u.is_finite() {
                return Err(GlacierError::InvalidParameter {
                    name: "uniform_balance_m_per_yr",
                    value: u,
                });
            }
        }
        self.params.balance.uniform_balance_m_per_yr = balance_m_per_yr;
        self.refresh_mass_balance_field();
        Ok(())
    }

    /// Sets the ice temperature (`K`) and clears any explicit rate-factor
    /// override so `A(T)` follows Cuffey & Paterson (2010).
    pub fn set_ice_temperature(&mut self, temp_k: f64) -> Result<(), GlacierError> {
        if !(temp_k.is_finite() && temp_k > 0.0) {
            return Err(GlacierError::InvalidParameter {
                name: "ice_temp_k",
                value: temp_k,
            });
        }
        self.params.ice_temp_k = temp_k;
        self.params.rate_factor_override = None;
        self.refresh_diagnostics();
        Ok(())
    }

    /// Overrides Glen's flow-law rate factor `A` directly (`Pa⁻³ s⁻¹`).
    pub fn set_rate_factor_a(&mut self, rate_factor_a: f64) -> Result<(), GlacierError> {
        if !(rate_factor_a.is_finite() && rate_factor_a > 0.0) {
            return Err(GlacierError::InvalidParameter {
                name: "rate_factor_override",
                value: rate_factor_a,
            });
        }
        self.params.rate_factor_override = Some(rate_factor_a);
        self.refresh_diagnostics();
        Ok(())
    }

    /// Updates Weertman sliding and glacial abrasion parameters.
    pub fn set_sliding(&mut self, sliding: SlidingParams) -> Result<(), GlacierError> {
        sliding.validate()?;
        self.params.sliding = sliding;
        self.refresh_diagnostics();
        Ok(())
    }

    /// Updates full [`MassBalanceParams`].
    pub fn set_mass_balance_params(
        &mut self,
        balance: MassBalanceParams,
    ) -> Result<(), GlacierError> {
        balance.validate()?;
        self.params.balance = balance;
        self.refresh_mass_balance_field();
        Ok(())
    }

    /// Replaces the bedrock elevation grid `bed` (row-major `width * height`,
    /// metres). Use this after carving bedrock externally (e.g. via
    /// `simbiguity-terrain` using [`Glacier::abrasion_rate`]).
    pub fn set_bed(&mut self, bed: &[f64]) -> Result<(), GlacierError> {
        let n = self.state.bed.len();
        if bed.len() != n {
            return Err(GlacierError::SliceLengthMismatch {
                expected: n,
                actual: bed.len(),
            });
        }
        for (index, &b) in bed.iter().enumerate() {
            if !b.is_finite() {
                return Err(GlacierError::InvalidCellValue { index, value: b });
            }
        }
        self.state.bed.copy_from_slice(bed);
        self.refresh_diagnostics();
        Ok(())
    }

    /// Sets the initial ice thickness field `thickness` (row-major
    /// `width * height`, metres, all `>= 0`) and resets cumulative volume
    /// accounting to match the new initial ice volume.
    pub fn set_thickness(&mut self, thickness: &[f64]) -> Result<(), GlacierError> {
        let n = self.state.thickness.len();
        if thickness.len() != n {
            return Err(GlacierError::SliceLengthMismatch {
                expected: n,
                actual: thickness.len(),
            });
        }
        for (index, &h) in thickness.iter().enumerate() {
            if !(h.is_finite() && h >= 0.0) {
                return Err(GlacierError::InvalidCellValue { index, value: h });
            }
        }
        self.state.thickness.copy_from_slice(thickness);
        let vol = self.total_volume();
        self.state.initial_volume_m3 = vol;
        self.state.cumulative_mass_balance_m3 = 0.0;
        self.state.calving_outflow_volume_m3 = 0.0;
        self.refresh_diagnostics();
        Ok(())
    }

    /// Advances the glacier by `years` simulated Julian years.
    pub fn step_years(&mut self, years: f64) {
        self.step(Seconds(years * SECONDS_PER_YEAR));
    }

    /// Scalar reference twin of [`Simulation::step`], bit-identical to the
    /// SIMD implementation for determinism tests and SIMD-vs-scalar benchmarks.
    pub fn step_scalar(&mut self, dt: Seconds) {
        self.step_impl::<false>(dt);
    }

    fn step_impl<const USE_SIMD: bool>(&mut self, dt: Seconds) {
        let total_dt = dt.get();
        if !(total_dt.is_finite() && total_dt > 0.0) {
            return;
        }
        let mut remaining = total_dt;
        let mut substeps = 0usize;
        while remaining > 1e-9 && substeps < MAX_SUBSTEPS_PER_STEP {
            let took = self.run_substep_impl::<USE_SIMD>(remaining);
            remaining -= took;
            substeps += 1;
            if took <= 0.0 {
                break;
            }
        }
        self.state.time_s += total_dt - remaining.max(0.0);
        self.state.substeps_last_step = substeps;
        if USE_SIMD {
            self.refresh_diagnostics();
        } else {
            self.refresh_diagnostics_scalar();
        }
    }
}

impl Simulation for Glacier {
    type State = GlacierState;
    type Input = GlacierInput;

    fn step(&mut self, dt: Seconds) {
        self.step_impl::<{ simbiguity_math::stencil::HAS_HW_SIMD }>(dt);
    }

    fn apply(&mut self, input: Self::Input) {
        match input {
            GlacierInput::SetEla(ela_m) => {
                let _ = self.set_ela(ela_m);
            }
            GlacierInput::SetBalanceGradient(grad) => {
                let _ = self.set_balance_gradient(grad);
            }
            GlacierInput::SetClimate {
                temp_offset_c,
                precip_scale,
            } => {
                let _ = self.set_climate(temp_offset_c, precip_scale);
            }
            GlacierInput::SetIceTemperature(temp_k) => {
                let _ = self.set_ice_temperature(temp_k);
            }
            GlacierInput::SetBed(bed) => {
                let _ = self.set_bed(&bed);
            }
            GlacierInput::PerturbSnow { amplitude_m } => {
                if amplitude_m.is_finite() && amplitude_m > 0.0 {
                    let ela = self.effective_ela();
                    let cell_area = self.state.cell_size * self.state.cell_size;
                    let mut added = 0.0;
                    for i in 0..self.state.thickness.len() {
                        if self.state.bed[i] >= ela {
                            let dh = self.rng.next_f64() * amplitude_m;
                            self.state.thickness[i] += dh;
                            added += dh;
                        }
                    }
                    self.state.cumulative_mass_balance_m3 += added * cell_area;
                    self.refresh_diagnostics();
                }
            }
        }
    }

    fn state(&self) -> &Self::State {
        &self.state
    }
}

impl Snapshot for Glacier {
    type Snapshot = GlacierSnapshot;

    fn snapshot(&self) -> Self::Snapshot {
        GlacierSnapshot {
            state: self.state.clone(),
            params: self.params,
            boundary: self.boundary,
            rng: self.rng.clone(),
        }
    }

    fn restore(&mut self, snapshot: &Self::Snapshot) {
        self.state = snapshot.state.clone();
        self.params = snapshot.params;
        self.boundary = snapshot.boundary;
        self.rng = snapshot.rng.clone();
        let n = self.state.width * self.state.height;
        if self.surface.len() != n {
            self.surface.resize(n, 0.0);
            self.outflow.resize(n, 0.0);
            self.scale.resize(n, 1.0);
            self.flux_x
                .resize((self.state.width - 1) * self.state.height, 0.0);
            self.flux_z
                .resize(self.state.width * (self.state.height - 1), 0.0);
        }
    }
}

#[cfg(test)]
mod tests {
    use alloc::vec::Vec;

    use super::*;

    /// Verifies `Glacier::step_scalar` produces bit-identical thickness,
    /// velocity, sliding, and abrasion fields to `Simulation::step`.
    #[test]
    fn step_scalar_matches_step_bit_for_bit() {
        let (w, h) = (16, 12);
        let mut bed = Vec::with_capacity(w * h);
        for iz in 0..h {
            let dz = (iz as f64 - 5.5) / 5.5;
            for ix in 0..w {
                bed.push(3200.0 - 50.0 * ix as f64 + 180.0 * dz * dz);
            }
        }
        let mut simd = Glacier::new(w, h, &bed, 300.0).expect("valid glacier");
        simd.set_boundary(Boundary::OpenEnds);
        let seed: Vec<f64> = bed
            .iter()
            .map(|&b| ((b - 2700.0) * 0.14).clamp(0.0, 80.0))
            .collect();
        simd.set_thickness(&seed).expect("valid thickness");
        let mut scalar = simd.clone();

        for _ in 0..3 {
            simd.step(Seconds(SECONDS_PER_YEAR));
            scalar.step_scalar(Seconds(SECONDS_PER_YEAR));
        }
        assert_eq!(simd.state(), scalar.state());
        assert_eq!(simd.rng, scalar.rng);
        for (a, b) in simd.state().thickness.iter().zip(&scalar.state().thickness) {
            assert_eq!(a.to_bits(), b.to_bits());
        }
        for (a, b) in simd
            .state()
            .surface_vx
            .iter()
            .zip(&scalar.state().surface_vx)
        {
            assert_eq!(a.to_bits(), b.to_bits());
        }
        for (a, b) in simd
            .state()
            .surface_vz
            .iter()
            .zip(&scalar.state().surface_vz)
        {
            assert_eq!(a.to_bits(), b.to_bits());
        }
    }
}
