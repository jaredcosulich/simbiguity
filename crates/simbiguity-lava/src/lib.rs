#![cfg_attr(
    not(test),
    deny(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::panic,
        clippy::unreachable
    )
)]
//! # simbiguity-lava
//!
//! Cooling Bingham gravity-current lava flow over arbitrary terrain heightfields.
//!
//! Lava is an inertia-free creeping fluid whose melt viscosity rises by orders
//! of magnitude as it cools (Giordano, Russell & Dingwell 2008 VFT fit) and
//! whose crystal suspension builds a Bingham yield stress `τ_y` (Dragoni 1989).
//! Where thickness drops below the critical yield depth
//! `h_c = τ_y / (ρ g sin α)`, motion stops completely — forming raised dark
//! levées along channel margins and stalling cooling flow fronts.
//!
//! Core components:
//! - [`bingham`]: Jeffreys Newtonian sheet velocity, critical yield thickness,
//!   Bingham depth-averaged velocity, and volumetric flux.
//! - [`rheology`]: Basalt and andesite magma presets, VFT melt viscosity,
//!   crystallinity, Einstein–Roscoe suspension stiffening, and yield stress.
//! - [`cooling`]: Two-component radiative (`ε σ T⁴`), bed-conductive, and
//!   convective cooling plus shear-moderated surface crust growth.
//! - [`LavaFlow`]: Conservative 2D finite-volume solver with adaptive CFL
//!   substepping, deterministic [`Rng`] support, cheap bilinear point queries
//!   (`thickness_at`, `temperature_at`, `crust_at`), and
//!   [`simbiguity_core::Simulation`] / [`simbiguity_core::Snapshot`] traits.
//!
//! `#![no_std]` with `alloc`; enable the `std` feature for `std::error::Error`.
//!
//! # Quickstart
//!
//! See `examples/lava_quickstart.rs` for the full stepped `LavaFlow` inclined
//! sheet example (`cargo run -p simbiguity-lava --example lava_quickstart`).
//!
//! ```
//! use simbiguity_lava::{jeffreys_velocity, yield_thickness};
//!
//! let rho = 2600.0;
//! let sin_a = 5.0_f64.to_radians().sin();
//! let u_j = jeffreys_velocity(rho, 2.0, 1000.0, sin_a);
//! let h_c = yield_thickness(1000.0, rho, sin_a);
//! assert!((u_j - 2.964).abs() <= 0.005);
//! assert!((h_c - 0.450).abs() <= 0.450 * 0.05);
//! ```
#![no_std]
#![forbid(unsafe_code)]
#![deny(missing_docs)]

extern crate alloc;

#[cfg(any(test, feature = "std"))]
extern crate std;

use alloc::vec;
use alloc::vec::Vec;

use simbiguity_core::{Rng, Seconds, Simulation, Snapshot};
use simbiguity_math::Vec2;

pub mod bingham;
pub mod cooling;
pub mod error;
mod params;
pub mod rheology;
mod solver;
mod state;

pub use bingham::{
    bingham_flux, bingham_velocity, jeffreys_velocity, sin_slope, yield_thickness, GRAVITY, H_DRY,
};
pub use cooling::{
    conductive_heat_flux, convective_heat_flux, cool_and_grow_crust, crust_surface_temp,
    open_crust_fraction, radiative_heat_flux, total_heat_flux, STEFAN_BOLTZMANN,
};
pub use error::LavaError;
pub use rheology::{
    crystal_fraction, crystal_fraction_slope, effective_viscosity, vft_melt_viscosity,
    yield_stress, LavaKind, LavaParams, MAX_VISCOSITY_PA_S, MAX_YIELD_STRESS_PA,
};
pub use state::{Boundary, LavaInput, LavaSnapshot, LavaState, Vent};

/// Default deterministic RNG seed for [`LavaFlow`].
pub const DEFAULT_SEED: u64 = 0x4C41_5641_464C_4F57;

/// Maximum adaptive substeps allowed inside a single [`LavaFlow::step`] call.
const MAX_SUBSTEPS_PER_STEP: usize = 512;

/// 2D cooling Bingham gravity-current lava simulation over a terrain heightfield.
#[derive(Debug, Clone, PartialEq)]
pub struct LavaFlow {
    pub(crate) state: LavaState,
    pub(crate) params: LavaParams,
    pub(crate) vents: Vec<Vent>,
    pub(crate) boundary: Boundary,
    pub(crate) rng: Rng,
    // Pre-allocated scratch buffers so `step()` performs zero heap allocations.
    pub(crate) eta: Vec<f64>,
    pub(crate) mu_buf: Vec<f64>,
    pub(crate) tau_buf: Vec<f64>,
    pub(crate) flux_x: Vec<f64>,
    pub(crate) flux_z: Vec<f64>,
    pub(crate) outflow_rate: Vec<f64>,
    pub(crate) dh: Vec<f64>,
    pub(crate) d_ht: Vec<f64>,
    pub(crate) d_hc: Vec<f64>,
    pub(crate) speed_buf: Vec<f64>,
}

impl LavaFlow {
    /// Creates a new `width × height` lava simulation over terrain elevations
    /// `bed` (row-major `z * width + x`, metres), with square cell spacing
    /// `cell_size` (metres) and magma composition [`LavaKind`].
    ///
    /// Defaults to [`Boundary::Closed`] (strictly volume-conserving), no vents,
    /// dry bed at ambient temperature, and [`DEFAULT_SEED`].
    pub fn new(
        width: usize,
        height: usize,
        bed: &[f64],
        cell_size: f64,
        lava: LavaKind,
    ) -> Result<Self, LavaError> {
        if width < 2 || height < 2 {
            return Err(LavaError::InvalidDimensions {
                reason: "width and height must both be >= 2",
            });
        }
        let n = width
            .checked_mul(height)
            .ok_or(LavaError::InvalidDimensions {
                reason: "width * height overflows usize",
            })?;
        if bed.len() != n {
            return Err(LavaError::SliceLengthMismatch {
                expected: n,
                actual: bed.len(),
            });
        }
        if !(cell_size.is_finite() && cell_size > 0.0) {
            return Err(LavaError::InvalidParameter {
                name: "cell_size",
                value: cell_size,
            });
        }
        for (index, &b) in bed.iter().enumerate() {
            if !b.is_finite() {
                return Err(LavaError::InvalidCellValue { index, value: b });
            }
        }
        let params = lava.params();
        params.validate()?;

        let x_faces = (width - 1) * height;
        let z_faces = width * (height - 1);

        let state = LavaState {
            width,
            height,
            cell_size,
            time: 0.0,
            bed: bed.to_vec(),
            thickness: vec![0.0; n],
            temperature: vec![params.ambient_temp; n],
            crust: vec![0.0; n],
            vx: vec![0.0; n],
            vz: vec![0.0; n],
            vent_input_volume_m3: 0.0,
            outflow_volume_m3: 0.0,
            initial_volume_m3: 0.0,
            substeps_last_step: 0,
        };

        Ok(Self {
            state,
            params,
            vents: Vec::new(),
            boundary: Boundary::Closed,
            rng: Rng::new(DEFAULT_SEED),
            eta: vec![0.0; n],
            mu_buf: vec![MAX_VISCOSITY_PA_S; n],
            tau_buf: vec![0.0; n],
            flux_x: vec![0.0; x_faces],
            flux_z: vec![0.0; z_faces],
            outflow_rate: vec![0.0; n],
            dh: vec![0.0; n],
            d_ht: vec![0.0; n],
            d_hc: vec![0.0; n],
            speed_buf: vec![0.0; n],
        })
    }

    /// Seeds the internal deterministic [`Rng`] and returns `self`.
    pub fn with_seed(mut self, seed: u64) -> Self {
        self.rng = Rng::new(seed);
        self
    }

    /// Accesses the internal deterministic [`Rng`].
    pub fn rng(&mut self) -> &mut Rng {
        &mut self.rng
    }

    /// Configures domain boundary behavior (`Closed` or `Open`) and returns `self`.
    pub fn with_boundary(mut self, boundary: Boundary) -> Self {
        self.boundary = boundary;
        self
    }

    /// Enables or disables radiative/conductive cooling and returns `self`.
    pub fn with_cooling(mut self, enabled: bool) -> Self {
        self.params.cooling_enabled = enabled;
        self
    }

    /// Replaces the physical parameters after validation and returns `self`.
    pub fn with_params(mut self, params: LavaParams) -> Result<Self, LavaError> {
        params.validate()?;
        self.params = params;
        Ok(self)
    }

    /// Returns the active [`LavaParams`].
    #[inline]
    pub fn params(&self) -> &LavaParams {
        &self.params
    }

    /// Returns the active boundary mode.
    #[inline]
    pub fn boundary(&self) -> Boundary {
        self.boundary
    }

    /// Returns the currently configured vents.
    #[inline]
    pub fn vents(&self) -> &[Vent] {
        &self.vents
    }

    /// Replaces all vents with a single eruptive vent at cell `(x, z)` with
    /// volumetric `effusion_rate` (m³/s) and eruption `temp` (Kelvin).
    pub fn set_vent(
        &mut self,
        x: usize,
        z: usize,
        effusion_rate: f64,
        temp: f64,
    ) -> Result<(), LavaError> {
        let vent = self.validate_vent(x, z, effusion_rate, temp)?;
        self.vents.clear();
        self.vents.push(vent);
        Ok(())
    }

    /// Appends an additional eruptive vent at cell `(x, z)`.
    pub fn add_vent(
        &mut self,
        x: usize,
        z: usize,
        effusion_rate: f64,
        temp: f64,
    ) -> Result<(), LavaError> {
        let vent = self.validate_vent(x, z, effusion_rate, temp)?;
        self.vents.push(vent);
        Ok(())
    }

    /// Removes all active vents (shuts off eruption inflow).
    pub fn clear_vents(&mut self) {
        self.vents.clear();
    }

    /// Replaces the magma composition parameters (e.g. basalt ↔ andesite).
    pub fn set_lava_kind(&mut self, lava: LavaKind) -> Result<(), LavaError> {
        let params = lava.params();
        params.validate()?;
        self.params = params;
        Ok(())
    }

    /// Sets an initial lava sheet `thickness` (row-major, metres) at uniform
    /// core temperature `temp` (Kelvin) with zero initial crust.
    pub fn set_initial_sheet(&mut self, thickness: &[f64], temp: f64) -> Result<(), LavaError> {
        let n = self.state.width * self.state.height;
        if thickness.len() != n {
            return Err(LavaError::SliceLengthMismatch {
                expected: n,
                actual: thickness.len(),
            });
        }
        if !(temp.is_finite() && temp > 0.0) {
            return Err(LavaError::InvalidParameter {
                name: "temp",
                value: temp,
            });
        }
        let mut vol_cells = 0.0_f64;
        for (index, &h) in thickness.iter().enumerate() {
            if !(h.is_finite() && h >= 0.0) {
                return Err(LavaError::InvalidCellValue { index, value: h });
            }
            self.state.thickness[index] = h;
            self.state.temperature[index] = if h > H_DRY {
                temp
            } else {
                self.params.ambient_temp
            };
            self.state.crust[index] = 0.0;
            self.state.vx[index] = 0.0;
            self.state.vz[index] = 0.0;
            vol_cells += h;
        }
        let cell_area = self.state.cell_size * self.state.cell_size;
        self.state.initial_volume_m3 = vol_cells * cell_area;
        self.state.vent_input_volume_m3 = 0.0;
        self.state.outflow_volume_m3 = 0.0;
        Ok(())
    }

    /// Cheap bilinearly interpolated lava thickness in metres at world position
    /// `(x, z)` (metres). Returns `0.0` on dry ground.
    #[inline]
    pub fn thickness_at(&self, x: f64, z: f64) -> f64 {
        self.state
            .sample_bilinear(&self.state.thickness, x, z)
            .max(0.0)
    }

    /// Cheap bilinearly interpolated lava core temperature in Kelvin at world
    /// position `(x, z)` (metres).
    #[inline]
    pub fn temperature_at(&self, x: f64, z: f64) -> f64 {
        self.state.sample_bilinear(&self.state.temperature, x, z)
    }

    /// Cheap bilinearly interpolated surface crust thickness in metres at world
    /// position `(x, z)` (metres).
    #[inline]
    pub fn crust_at(&self, x: f64, z: f64) -> f64 {
        self.state.sample_bilinear(&self.state.crust, x, z).max(0.0)
    }

    /// Bilinearly interpolated bed elevation in metres at `(x, z)`.
    #[inline]
    pub fn bed_at(&self, x: f64, z: f64) -> f64 {
        self.state.sample_bilinear(&self.state.bed, x, z)
    }

    /// Bilinearly interpolated free-surface elevation (`bed + thickness`) in
    /// metres at `(x, z)`.
    #[inline]
    pub fn surface_at(&self, x: f64, z: f64) -> f64 {
        self.bed_at(x, z) + self.thickness_at(x, z)
    }

    /// Bilinearly interpolated depth-averaged horizontal velocity `(vx, vz)` in
    /// m/s at world position `(x, z)`.
    #[inline]
    pub fn velocity_at(&self, x: f64, z: f64) -> Vec2 {
        Vec2::new(
            self.state.sample_bilinear(&self.state.vx, x, z),
            self.state.sample_bilinear(&self.state.vz, x, z),
        )
    }

    /// Total thermal power per unit area (W/m²) emitted at `(x, z)` (for
    /// caller-side coupling to `simbiguity-thermal` without a crate dependency).
    #[inline]
    pub fn heat_flux_at(&self, x: f64, z: f64) -> f64 {
        let h = self.thickness_at(x, z);
        if h <= H_DRY {
            return 0.0;
        }
        let temp = self.temperature_at(x, z);
        let crust = self.crust_at(x, z);
        total_heat_flux(temp, h, crust, &self.params)
    }

    /// Convenience helper matching `step(Seconds(dt_s))`.
    pub fn advance(&mut self, dt_s: f64) {
        self.step(Seconds(dt_s));
    }

    fn validate_vent(
        &self,
        x: usize,
        z: usize,
        effusion_rate: f64,
        temp: f64,
    ) -> Result<Vent, LavaError> {
        if x >= self.state.width || z >= self.state.height {
            return Err(LavaError::OutOfBounds {
                x,
                z,
                width: self.state.width,
                height: self.state.height,
            });
        }
        if !(effusion_rate.is_finite() && effusion_rate >= 0.0) {
            return Err(LavaError::InvalidParameter {
                name: "effusion_rate",
                value: effusion_rate,
            });
        }
        if !(temp.is_finite() && temp > 0.0) {
            return Err(LavaError::InvalidParameter {
                name: "temp",
                value: temp,
            });
        }
        Ok(Vent {
            x,
            z,
            effusion_rate,
            temperature: temp,
        })
    }
}

impl Simulation for LavaFlow {
    type State = LavaState;
    type Input = LavaInput;

    fn step(&mut self, dt: Seconds) {
        let total_dt = dt.get();
        if !(total_dt.is_finite() && total_dt > 0.0) {
            self.state.substeps_last_step = 0;
            return;
        }
        let mut remaining = total_dt;
        let mut substeps = 0usize;
        while remaining > 1.0e-12 && substeps < MAX_SUBSTEPS_PER_STEP {
            let taken = self.substep(remaining);
            remaining -= taken;
            substeps += 1;
        }
        self.state.time += total_dt - remaining.max(0.0);
        self.state.substeps_last_step = substeps;
    }

    fn apply(&mut self, input: LavaInput) {
        match input {
            LavaInput::SetVent {
                x,
                z,
                effusion_rate,
                temperature,
            } => {
                let _ = self.set_vent(x, z, effusion_rate, temperature);
            }
            LavaInput::AddVent(v) => {
                let _ = self.add_vent(v.x, v.z, v.effusion_rate, v.temperature);
            }
            LavaInput::ClearVents => self.clear_vents(),
            LavaInput::SetLavaKind(kind) => {
                let _ = self.set_lava_kind(kind);
            }
            LavaInput::SetCooling(enabled) => {
                self.params.cooling_enabled = enabled;
            }
            LavaInput::SetBoundary(boundary) => {
                self.boundary = boundary;
            }
        }
    }

    fn state(&self) -> &LavaState {
        &self.state
    }
}

impl Snapshot for LavaFlow {
    type Snapshot = LavaSnapshot;

    fn snapshot(&self) -> LavaSnapshot {
        LavaSnapshot {
            state: self.state.clone(),
            params: self.params,
            vents: self.vents.clone(),
            boundary: self.boundary,
            rng: self.rng.clone(),
        }
    }

    fn restore(&mut self, snapshot: &LavaSnapshot) {
        self.state = snapshot.state.clone();
        self.params = snapshot.params;
        self.vents = snapshot.vents.clone();
        self.boundary = snapshot.boundary;
        self.rng = snapshot.rng.clone();
    }
}

#[cfg(test)]
mod tests;
