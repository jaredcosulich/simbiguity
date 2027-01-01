//! 2D porous sheet simulation state, dripping, stepping, and trait impls.

use alloc::vec;
use alloc::vec::Vec;

use simbiguity_math::Vec2;

use crate::error::MoistureError;
use crate::evaporation::{AmbientAir, EDGE_EVAPORATION_BOOST};
use crate::linear::SolverScratch;
use crate::material::SheetMaterial;
use crate::solute::JAMMING_CONCENTRATION;
use crate::solver::{Boundary, DiffusionStats};

/// External inputs that can be applied to a [`Sheet`] through the
/// [`simbiguity_core::Simulation`] trait.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum MoistureInput {
    /// Drip pure water at `point` (metres) with `volume` (m³).
    WetAt {
        /// Drop centre `(x, y)` in metres from the sheet's top-left corner.
        point: Vec2,
        /// Liquid water volume in cubic metres (`m³`).
        volume: f64,
    },
    /// Drip water carrying a dissolved solute (tea, coffee, ink).
    DripSolute {
        /// Drop centre `(x, y)` in metres.
        point: Vec2,
        /// Liquid water volume in cubic metres (`m³`).
        volume: f64,
        /// Dissolved solute concentration (dimensionless, `1.0` = standard tea/ink).
        concentration: f64,
        /// Initial wetted drop radius in metres (`0` puts all water in one cell).
        radius: f64,
    },
    /// Change the ambient room air temperature, humidity and transfer rate.
    SetAir(AmbientAir),
    /// Enable or disable evaporation to the air.
    SetEvaporation(bool),
}

/// Observable state of a [`Sheet`] exposed by [`simbiguity_core::Simulation::state`].
#[derive(Debug, Clone, PartialEq)]
pub struct SheetState {
    /// Grid columns (`x` cells).
    pub width: usize,
    /// Grid rows (`y` cells).
    pub height: usize,
    /// Cell spacing `Δx` in metres.
    pub cell_size: f64,
    /// Elapsed simulated time in seconds.
    pub time_s: f64,
    /// Volumetric moisture content `θ` per cell (`0..=θ_sat`, row-major).
    pub moisture: Vec<f64>,
    /// Ponded / beaded water depth on the surface per cell in metres (row-major).
    pub surface_water: Vec<f64>,
    /// Dissolved mobile solute per cell (in pore water, row-major).
    pub mobile_solute: Vec<f64>,
    /// Dissolved solute held in ponded surface beads per cell (row-major).
    pub surface_solute: Vec<f64>,
    /// Permanently deposited stain concentration per cell (row-major).
    pub stain: Vec<f64>,
}

/// A 2D porous (or non-porous) sheet that absorbs, spreads, evaporates water
/// and deposits dissolved solutes into stains and coffee rings.
#[derive(Debug, Clone, PartialEq)]
pub struct Sheet {
    pub(crate) material: SheetMaterial,
    pub(crate) air: AmbientAir,
    pub(crate) evaporation_enabled: bool,
    pub(crate) boundary: Boundary,
    pub(crate) jamming_concentration: f64,
    pub(crate) edge_evaporation_boost: f64,
    pub(crate) state: SheetState,
    pub(crate) scratch: SolverScratch,
}

impl Sheet {
    /// Creates a dry `width × height` sheet with square cells of side
    /// `cell_size` metres and the given [`SheetMaterial`].
    pub fn new(
        width: usize,
        height: usize,
        cell_size: f64,
        material: SheetMaterial,
    ) -> Result<Sheet, MoistureError> {
        if width == 0 {
            return Err(MoistureError::InvalidParameter("width"));
        }
        if height == 0 {
            return Err(MoistureError::InvalidParameter("height"));
        }
        if !cell_size.is_finite() || cell_size <= 0.0 {
            return Err(MoistureError::InvalidParameter("cell_size"));
        }
        material.validate()?;
        let n = width
            .checked_mul(height)
            .ok_or(MoistureError::InvalidParameter("grid size"))?;
        let scratch_n = if material.is_porous() { n } else { 0 };
        Ok(Sheet {
            material,
            air: AmbientAir::ROOM,
            evaporation_enabled: true,
            boundary: Boundary::Sealed,
            jamming_concentration: JAMMING_CONCENTRATION,
            edge_evaporation_boost: EDGE_EVAPORATION_BOOST,
            state: SheetState {
                width,
                height,
                cell_size,
                time_s: 0.0,
                moisture: vec![0.0; n],
                surface_water: vec![0.0; n],
                mobile_solute: vec![0.0; n],
                surface_solute: vec![0.0; n],
                stain: vec![0.0; n],
            },
            scratch: SolverScratch::new(scratch_n),
        })
    }

    /// Creates a dry sheet using a material from `simbiguity-materials` by id
    /// (e.g. `"paper"`, `"cotton"`, `"lime-plaster"`, `"glass"`).
    pub fn from_catalog(
        width: usize,
        height: usize,
        cell_size: f64,
        thickness: f64,
        material_id: &str,
    ) -> Result<Sheet, MoistureError> {
        let catalog_mat = simbiguity_materials::find_optical(material_id)?;
        let mat = match catalog_mat.porous {
            Some(p) => {
                SheetMaterial::porous(p.porosity, p.sorptivity, p.saturated_moisture, thickness)?
            }
            None => SheetMaterial::non_porous(thickness)?,
        };
        Sheet::new(width, height, cell_size, mat)
    }

    /// Sets the ambient air conditions (temperature, humidity, mass transfer).
    pub fn with_air(mut self, air: AmbientAir) -> Result<Self, MoistureError> {
        air.validate()?;
        self.air = air;
        Ok(self)
    }

    /// Enables or disables evaporation to the air.
    pub fn with_evaporation(mut self, enabled: bool) -> Self {
        self.evaporation_enabled = enabled;
        self
    }

    /// Sets the left-edge boundary condition (`Sealed` or `SaturatedLeft`).
    pub fn with_boundary(mut self, boundary: Boundary) -> Self {
        self.boundary = boundary;
        self
    }

    /// Updates ambient air conditions in place.
    pub fn set_air(&mut self, air: AmbientAir) -> Result<(), MoistureError> {
        air.validate()?;
        self.air = air;
        Ok(())
    }

    /// Enables or disables evaporation in place.
    pub fn set_evaporation(&mut self, enabled: bool) {
        self.evaporation_enabled = enabled;
    }

    /// The sheet's material properties.
    pub fn material(&self) -> SheetMaterial {
        self.material
    }

    /// Current ambient air conditions.
    pub fn air(&self) -> AmbientAir {
        self.air
    }

    /// Grid dimensions `(width, height)`.
    pub fn dimensions(&self) -> (usize, usize) {
        (self.state.width, self.state.height)
    }

    /// Physical sheet size `(width_m, height_m)` in metres.
    pub fn physical_size(&self) -> (f64, f64) {
        (
            self.state.width as f64 * self.state.cell_size,
            self.state.height as f64 * self.state.cell_size,
        )
    }

    /// Cell spacing `Δx` in metres.
    pub fn cell_size(&self) -> f64 {
        self.state.cell_size
    }

    /// Elapsed simulated time in seconds.
    pub fn time_s(&self) -> f64 {
        self.state.time_s
    }

    /// Iteration counts recorded by the most recent implicit diffusion step.
    pub fn last_diffusion_stats(&self) -> DiffusionStats {
        self.scratch.last_stats
    }

    /// Drips pure liquid water of `volume` (m³) onto the sheet at `point`
    /// (metres from the top-left corner).
    ///
    /// Returns the volume of water (m³) immediately absorbed into the pores.
    /// For a non-porous material (such as glass), returns strictly `0.0` and
    /// holds the entire drop in [`Self::surface_water`] as a surface bead.
    pub fn wet_at(&mut self, point: Vec2, volume: f64) -> Result<f64, MoistureError> {
        self.drip_solute(point, volume, 0.0, self.state.cell_size * 1.5)
    }

    /// Drips `volume` (m³) of water carrying dissolved solute at
    /// `concentration` (`>= 0`) centred at `point` (metres) with initial
    /// footprint `radius` (metres).
    ///
    /// Returns the volume (m³) immediately absorbed into the pores (`0.0` for
    /// non-porous materials). Any water exceeding pore saturation sits on the
    /// surface as a temporary ponded bead that wicks in as lateral flow frees
    /// pore space.
    pub fn drip_solute(
        &mut self,
        point: Vec2,
        volume: f64,
        concentration: f64,
        radius: f64,
    ) -> Result<f64, MoistureError> {
        if !point.x.is_finite() || !point.y.is_finite() {
            return Err(MoistureError::InvalidParameter("point"));
        }
        if !volume.is_finite() || volume < 0.0 {
            return Err(MoistureError::InvalidParameter("volume"));
        }
        if !concentration.is_finite() || concentration < 0.0 {
            return Err(MoistureError::InvalidParameter("concentration"));
        }
        if !radius.is_finite() || radius < 0.0 {
            return Err(MoistureError::InvalidParameter("radius"));
        }
        let (pw, ph) = self.physical_size();
        if point.x < 0.0 || point.x > pw || point.y < 0.0 || point.y > ph {
            return Err(MoistureError::OutOfBounds);
        }
        if volume == 0.0 {
            return Ok(0.0);
        }

        let (weights, weight_sum) = self.collect_drop_weights(point, radius);
        let cell_area = self.state.cell_size * self.state.cell_size;
        let cell_vol = cell_area * self.material.thickness;
        let mut absorbed_vol = 0.0;

        for (idx, wt) in weights {
            let v_cell = volume * (wt / weight_sum);
            if self.material.is_porous() {
                let d_theta = v_cell / cell_vol;
                let room = (self.material.saturated_moisture - self.state.moisture[idx]).max(0.0);
                let into_pores = d_theta.min(room);
                let excess_theta = d_theta - into_pores;
                self.state.moisture[idx] += into_pores;
                self.state.mobile_solute[idx] += into_pores * concentration;
                absorbed_vol += into_pores * cell_vol;
                if excess_theta > 0.0 {
                    self.state.surface_water[idx] += excess_theta * self.material.thickness;
                    self.state.surface_solute[idx] += excess_theta * concentration;
                }
            } else {
                self.state.surface_water[idx] += v_cell / cell_area;
                self.state.surface_solute[idx] += (v_cell / cell_vol) * concentration;
            }
        }
        Ok(absorbed_vol)
    }

    fn collect_drop_weights(&self, point: Vec2, radius: f64) -> (Vec<(usize, f64)>, f64) {
        let dx = self.state.cell_size;
        let w = self.state.width;
        let h = self.state.height;
        let mut weights = Vec::new();
        let mut weight_sum = 0.0;
        let r2 = radius * radius;
        if radius > 0.0 {
            for y in 0..h {
                let dy = (y as f64 + 0.5) * dx - point.y;
                if dy * dy > r2 {
                    continue;
                }
                for x in 0..w {
                    let ddx = (x as f64 + 0.5) * dx - point.x;
                    let dist2 = ddx * ddx + dy * dy;
                    if dist2 <= r2 {
                        let wt = 1.0 - 0.35 * (dist2 / r2);
                        weights.push((y * w + x, wt));
                        weight_sum += wt;
                    }
                }
            }
        }
        if weights.is_empty() {
            let gx = ((point.x / dx) as usize).min(w - 1);
            let gy = ((point.y / dx) as usize).min(h - 1);
            weights.push((gy * w + gx, 1.0));
            weight_sum = 1.0;
        }
        (weights, weight_sum)
    }

    /// Uniformly wets every cell in a porous sheet to `fraction` (`0..=1`) of
    /// its saturated moisture content (e.g. a uniformly damp plaster wall).
    /// Does nothing on a non-porous material.
    pub fn wet_uniform(&mut self, fraction: f64) -> Result<(), MoistureError> {
        if !fraction.is_finite() || !(0.0..=1.0).contains(&fraction) {
            return Err(MoistureError::InvalidParameter("fraction"));
        }
        if !self.material.is_porous() {
            return Ok(());
        }
        self.state
            .moisture
            .fill(self.material.saturated_moisture * fraction);
        Ok(())
    }

    /// Removes liquid water volumes (m³ per cell, row-major) from the porous
    /// grid—for example, a root water-uptake sink computed by an external plant
    /// model—clamping each cell at `0.0` and returning the total volume (m³)
    /// actually removed.
    pub fn apply_sink(&mut self, removed_volume_m3: &[f64]) -> Result<f64, MoistureError> {
        if removed_volume_m3.len() != self.state.moisture.len() {
            return Err(MoistureError::InvalidParameter("sink length mismatch"));
        }
        if !self.material.is_porous() {
            return Ok(0.0);
        }
        let cell_vol = self.state.cell_size * self.state.cell_size * self.material.thickness;
        let mut total_removed = 0.0;
        for (theta, &vol) in self.state.moisture.iter_mut().zip(removed_volume_m3.iter()) {
            if !vol.is_finite() || vol < 0.0 {
                return Err(MoistureError::InvalidParameter("sink volume"));
            }
            if vol == 0.0 {
                continue;
            }
            let d_theta = (vol / cell_vol).min(*theta);
            *theta = (*theta - d_theta).max(0.0);
            total_removed += d_theta * cell_vol;
        }
        Ok(total_removed)
    }

    /// Volumetric moisture content `θ` (`0..=θ_sat`) at grid cell `(x, y)`, or
    /// `0.0` if out of bounds.
    pub fn moisture_content(&self, x: usize, y: usize) -> f64 {
        self.cell_value(&self.state.moisture, x, y)
    }

    /// Relative wetness `θ / θ_sat` in `0..=1` at grid cell `(x, y)` (`0.0` on
    /// non-porous materials or out of bounds).
    pub fn wetness(&self, x: usize, y: usize) -> f64 {
        if !self.material.is_porous() {
            return 0.0;
        }
        (self.moisture_content(x, y) / self.material.saturated_moisture).clamp(0.0, 1.0)
    }

    /// Ponded / beaded surface water depth in metres at grid cell `(x, y)`.
    pub fn surface_water(&self, x: usize, y: usize) -> f64 {
        self.cell_value(&self.state.surface_water, x, y)
    }

    /// Deposited (dry) stain concentration at grid cell `(x, y)`.
    pub fn stain(&self, x: usize, y: usize) -> f64 {
        self.cell_value(&self.state.stain, x, y)
    }

    fn cell_value(&self, grid: &[f64], x: usize, y: usize) -> f64 {
        if x >= self.state.width || y >= self.state.height {
            return 0.0;
        }
        grid[y * self.state.width + x]
    }

    /// Row-major slice of volumetric moisture content `θ` per cell.
    pub fn moisture_grid(&self) -> &[f64] {
        &self.state.moisture
    }

    /// Row-major slice of ponded surface water depth (metres) per cell.
    pub fn surface_water_grid(&self) -> &[f64] {
        &self.state.surface_water
    }

    /// Row-major slice of mobile dissolved solute per cell.
    pub fn mobile_solute_grid(&self) -> &[f64] {
        &self.state.mobile_solute
    }

    /// Row-major slice of surface bead dissolved solute per cell.
    pub fn surface_solute_grid(&self) -> &[f64] {
        &self.state.surface_solute
    }

    /// Row-major slice of deposited stain per cell.
    pub fn stain_grid(&self) -> &[f64] {
        &self.state.stain
    }

    /// Total liquid water volume absorbed inside the pores (m³).
    pub fn absorbed_water_volume(&self) -> f64 {
        let cell_vol = self.state.cell_size * self.state.cell_size * self.material.thickness;
        self.state.moisture.iter().sum::<f64>() * cell_vol
    }

    /// Total liquid water volume sitting on the surface as beads/puddles (m³).
    pub fn surface_water_volume(&self) -> f64 {
        let cell_area = self.state.cell_size * self.state.cell_size;
        self.state.surface_water.iter().sum::<f64>() * cell_area
    }

    /// Total liquid water volume on and inside the sheet (m³).
    pub fn total_water_volume(&self) -> f64 {
        self.absorbed_water_volume() + self.surface_water_volume()
    }

    /// Cumulative capillary uptake depth `i = ∫ θ dx` in metres along `x`,
    /// averaged across rows. Under [`Boundary::SaturatedLeft`] on a dry sheet,
    /// this equals `S · √t` (Hall & Hoff).
    pub fn uptake_depth(&self) -> f64 {
        let sum_theta: f64 = self.state.moisture.iter().sum();
        (sum_theta / self.state.height as f64) * self.state.cell_size
    }

    /// Mean volumetric moisture content `θ` across all cells.
    pub fn mean_moisture(&self) -> f64 {
        let n = self.state.moisture.len();
        if n == 0 {
            return 0.0;
        }
        self.state.moisture.iter().sum::<f64>() / n as f64
    }

    /// Total solute mass (mobile + surface + deposited stain) summed over cells.
    pub fn total_solute(&self) -> f64 {
        let m: f64 = self.state.mobile_solute.iter().sum();
        let s: f64 = self.state.surface_solute.iter().sum();
        let d: f64 = self.state.stain.iter().sum();
        m + s + d
    }
}
