//! Observable grid fields, vents, boundary modes, inputs, and snapshots for [`crate::LavaFlow`].

use alloc::vec::Vec;

use simbiguity_core::Rng;
use simbiguity_math::float::{clamp_f64, floor, sqrt};

use crate::bingham::H_DRY;
use crate::rheology::{LavaKind, LavaParams};

/// Domain boundary condition for a [`crate::LavaFlow`] grid.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Boundary {
    /// Zero-flux walls along all four edges (strictly conserves stored volume).
    Closed,
    /// Free downslope drainage off domain edges (tracked in `outflow_volume_m3`).
    Open,
}

/// An eruptive vent injecting molten lava at cell `(x, z)`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Vent {
    /// Cell x coordinate (`0..width`).
    pub x: usize,
    /// Cell z coordinate (`0..height`).
    pub z: usize,
    /// Volumetric effusion rate in m³/s (`>= 0`).
    pub effusion_rate: f64,
    /// Eruption temperature in Kelvin (`> 0`).
    pub temperature: f64,
}

/// External inputs applied to [`crate::LavaFlow`] via [`simbiguity_core::Simulation::apply`].
#[derive(Debug, Clone, PartialEq)]
pub enum LavaInput {
    /// Replaces all vents with a single vent at `(x, z)`.
    SetVent {
        /// Cell x coordinate (`0..width`).
        x: usize,
        /// Cell z coordinate (`0..height`).
        z: usize,
        /// Volumetric effusion rate in m³/s.
        effusion_rate: f64,
        /// Eruption temperature in Kelvin.
        temperature: f64,
    },
    /// Appends a vent without clearing existing vents.
    AddVent(Vent),
    /// Stops all vents (sets active vent list empty).
    ClearVents,
    /// Updates the magma composition preset or custom parameters.
    SetLavaKind(LavaKind),
    /// Enables or disables radiative/conductive cooling and crust growth.
    SetCooling(bool),
    /// Updates the domain boundary mode.
    SetBoundary(Boundary),
}

/// Observable physical fields of a [`crate::LavaFlow`].
#[derive(Debug, Clone, PartialEq)]
pub struct LavaState {
    pub(crate) width: usize,
    pub(crate) height: usize,
    pub(crate) cell_size: f64,
    pub(crate) time: f64,
    pub(crate) bed: Vec<f64>,
    pub(crate) thickness: Vec<f64>,
    pub(crate) temperature: Vec<f64>,
    pub(crate) crust: Vec<f64>,
    pub(crate) vx: Vec<f64>,
    pub(crate) vz: Vec<f64>,
    pub(crate) vent_input_volume_m3: f64,
    pub(crate) outflow_volume_m3: f64,
    pub(crate) initial_volume_m3: f64,
    pub(crate) substeps_last_step: usize,
}

impl LavaState {
    /// Number of grid cells along the x axis.
    #[inline]
    pub fn width(&self) -> usize {
        self.width
    }

    /// Number of grid cells along the z axis.
    #[inline]
    pub fn height(&self) -> usize {
        self.height
    }

    /// Square cell spacing in metres.
    #[inline]
    pub fn cell_size(&self) -> f64 {
        self.cell_size
    }

    /// Total elapsed simulated time in seconds.
    #[inline]
    pub fn time(&self) -> f64 {
        self.time
    }

    /// Terrain bed elevation `b(x, z)` in metres, row-major (`z * width + x`).
    #[inline]
    pub fn bed(&self) -> &[f64] {
        &self.bed
    }

    /// Lava thickness `h(x, z)` in metres, row-major (`z * width + x`).
    #[inline]
    pub fn thickness(&self) -> &[f64] {
        &self.thickness
    }

    /// Core lava temperature `T(x, z)` in Kelvin, row-major (`z * width + x`).
    #[inline]
    pub fn temperature(&self) -> &[f64] {
        &self.temperature
    }

    /// Solidified surface crust thickness `δ_c(x, z)` in metres, row-major.
    #[inline]
    pub fn crust(&self) -> &[f64] {
        &self.crust
    }

    /// Depth-averaged x velocity component in m/s, row-major.
    #[inline]
    pub fn vx(&self) -> &[f64] {
        &self.vx
    }

    /// Depth-averaged z velocity component in m/s, row-major.
    #[inline]
    pub fn vz(&self) -> &[f64] {
        &self.vz
    }

    /// Cumulative lava volume injected by all vents in m³.
    #[inline]
    pub fn vent_input_volume_m3(&self) -> f64 {
        self.vent_input_volume_m3
    }

    /// Cumulative lava volume drained across open domain boundaries in m³.
    #[inline]
    pub fn outflow_volume_m3(&self) -> f64 {
        self.outflow_volume_m3
    }

    /// Initial lava volume present before stepping began in m³.
    #[inline]
    pub fn initial_volume_m3(&self) -> f64 {
        self.initial_volume_m3
    }

    /// Number of adaptive substeps taken during the most recent `step()` call.
    #[inline]
    pub fn substeps_last_step(&self) -> usize {
        self.substeps_last_step
    }

    /// Total lava volume currently stored on the grid (`Σ h_i Δx²`) in m³.
    pub fn stored_volume_m3(&self) -> f64 {
        let cell_area = self.cell_size * self.cell_size;
        let mut sum = 0.0_f64;
        for &h in &self.thickness {
            sum += h;
        }
        sum * cell_area
    }

    /// Maximum lava thickness across the grid in metres.
    pub fn max_thickness(&self) -> f64 {
        let mut m = 0.0_f64;
        for &h in &self.thickness {
            if h > m {
                m = h;
            }
        }
        m
    }

    /// Maximum depth-averaged flow speed across wet cells in m/s.
    pub fn max_speed(&self) -> f64 {
        let mut m = 0.0_f64;
        for i in 0..self.thickness.len() {
            if self.thickness[i] > H_DRY {
                let s = sqrt(self.vx[i] * self.vx[i] + self.vz[i] * self.vz[i]);
                if s > m {
                    m = s;
                }
            }
        }
        m
    }

    /// Maximum lava temperature among wet cells in Kelvin (or `0.0` if dry).
    pub fn max_temperature(&self) -> f64 {
        let mut m = 0.0_f64;
        for i in 0..self.thickness.len() {
            if self.thickness[i] > H_DRY && self.temperature[i] > m {
                m = self.temperature[i];
            }
        }
        m
    }

    /// Mean crust fraction (`crust / thickness`) averaged over wet cells (`0..=1`).
    pub fn mean_crust_fraction(&self) -> f64 {
        let mut sum = 0.0_f64;
        let mut count = 0usize;
        for i in 0..self.thickness.len() {
            let h = self.thickness[i];
            if h > 1.0e-4 {
                sum += clamp_f64(self.crust[i] / h, 0.0, 1.0);
                count += 1;
            }
        }
        if count == 0 {
            0.0
        } else {
            sum / count as f64
        }
    }

    /// Farthest Euclidean horizontal distance (m) from `(origin_x, origin_z)` to
    /// any cell with thickness `>= min_thickness`.
    pub fn runout_distance_m(&self, origin_x: f64, origin_z: f64, min_thickness: f64) -> f64 {
        let mut max_d2 = 0.0_f64;
        for iz in 0..self.height {
            let wz = (iz as f64 + 0.5) * self.cell_size;
            let dz = wz - origin_z;
            let row = iz * self.width;
            for ix in 0..self.width {
                if self.thickness[row + ix] >= min_thickness {
                    let wx = (ix as f64 + 0.5) * self.cell_size;
                    let dx = wx - origin_x;
                    let d2 = dx * dx + dz * dz;
                    if d2 > max_d2 {
                        max_d2 = d2;
                    }
                }
            }
        }
        sqrt(max_d2)
    }

    #[inline]
    fn bilinear_coords(&self, x: f64, z: f64) -> (usize, usize, usize, usize, f64, f64) {
        let gx = clamp_f64(
            x / self.cell_size - 0.5,
            0.0,
            self.width.saturating_sub(1) as f64,
        );
        let gz = clamp_f64(
            z / self.cell_size - 0.5,
            0.0,
            self.height.saturating_sub(1) as f64,
        );
        let x0 = floor(gx) as usize;
        let z0 = floor(gz) as usize;
        let x1 = (x0 + 1).min(self.width - 1);
        let z1 = (z0 + 1).min(self.height - 1);
        (x0, z0, x1, z1, gx - x0 as f64, gz - z0 as f64)
    }

    #[inline]
    pub(crate) fn sample_bilinear(&self, field: &[f64], x: f64, z: f64) -> f64 {
        let (x0, z0, x1, z1, tx, tz) = self.bilinear_coords(x, z);
        let v00 = field[z0 * self.width + x0];
        let v10 = field[z0 * self.width + x1];
        let v01 = field[z1 * self.width + x0];
        let v11 = field[z1 * self.width + x1];
        let top = v00 + (v10 - v00) * tx;
        let bot = v01 + (v11 - v01) * tx;
        top + (bot - top) * tz
    }
}

/// Bit-exact saved state of a [`crate::LavaFlow`] for [`simbiguity_core::Snapshot`].
#[derive(Debug, Clone, PartialEq)]
pub struct LavaSnapshot {
    pub(crate) state: LavaState,
    pub(crate) params: LavaParams,
    pub(crate) vents: Vec<Vent>,
    pub(crate) boundary: Boundary,
    pub(crate) rng: Rng,
}
