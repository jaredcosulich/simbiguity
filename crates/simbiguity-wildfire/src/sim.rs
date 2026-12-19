//! Core [`Wildfire`] simulation struct, constructors, accessors, and
//! environment/ignition setters.

use alloc::collections::BinaryHeap;
use alloc::vec;
use alloc::vec::Vec;

use simbiguity_core::{Rng, VectorField2};
use simbiguity_math::Vec2;

use crate::error::{check_finite, check_non_negative, WildfireError};
use crate::mtt::{compute_gradients, ensure_cell_cache, CellBurnState, CellSpreadCache, HeapEntry};
use crate::rothermel::{FuelModel, FuelMoisture};
use crate::types::{TerrainGrid, WildfireState};

/// Deterministic surface wildfire spread simulation on a 2D terrain heightfield.
#[derive(Debug, Clone)]
pub struct Wildfire {
    pub(crate) width: usize,
    pub(crate) height: usize,
    pub(crate) cell_size_m: f64,
    pub(crate) heights: Vec<f64>,
    pub(crate) dh_dx: Vec<f64>,
    pub(crate) dh_dz: Vec<f64>,
    pub(crate) fuel_codes: Vec<u16>,
    pub(crate) moisture: Vec<FuelMoisture>,
    pub(crate) wind_x: Vec<f64>,
    pub(crate) wind_z: Vec<f64>,
    pub(crate) burn_state: Vec<CellBurnState>,
    pub(crate) arrival_s: Vec<f64>,
    pub(crate) burnout_s: Vec<f64>,
    pub(crate) spread_rate_map: Vec<f64>,
    pub(crate) intensity_map: Vec<f64>,
    pub(crate) flame_length_map: Vec<f64>,
    pub(crate) heat_release_map: Vec<f64>,
    pub(crate) active_burning: Vec<usize>,
    pub(crate) frontier_touched: Vec<usize>,
    pub(crate) frontier: BinaryHeap<HeapEntry>,
    pub(crate) cache: Vec<CellSpreadCache>,
    pub(crate) env_epoch: u32,
    pub(crate) has_non_burnable: bool,
    pub(crate) spotting_enabled: bool,
    pub(crate) rng: Rng,
    pub(crate) state: WildfireState,
}

impl Wildfire {
    /// Creates a new wildfire simulation over `grid` with per-cell standard
    /// fuel model codes `fuel` (`0` = non-burnable, `1..=13` = Anderson 1982,
    /// `101..=204` = Scott & Burgan 2005) and deterministic `seed`.
    pub fn new(grid: TerrainGrid, fuel: &[u16], seed: u64) -> Result<Self, WildfireError> {
        let count = grid.width.saturating_mul(grid.height);
        if fuel.len() != count {
            return Err(WildfireError::SliceLengthMismatch {
                field: "fuel",
                expected: count,
                actual: fuel.len(),
            });
        }
        let mut has_non_burnable = false;
        for &code in fuel {
            let _ = FuelModel::by_code(code)?;
            if code == 0 {
                has_non_burnable = true;
            }
        }

        let (dh_dx, dh_dz) =
            compute_gradients(grid.width, grid.height, grid.cell_size_m, &grid.heights);

        Ok(Self {
            width: grid.width,
            height: grid.height,
            cell_size_m: grid.cell_size_m,
            heights: grid.heights,
            dh_dx,
            dh_dz,
            fuel_codes: fuel.to_vec(),
            moisture: vec![FuelMoisture::from_dead(0.06); count],
            wind_x: vec![0.0; count],
            wind_z: vec![0.0; count],
            burn_state: vec![CellBurnState::Unburned; count],
            arrival_s: vec![f64::INFINITY; count],
            burnout_s: vec![0.0; count],
            spread_rate_map: vec![0.0; count],
            intensity_map: vec![0.0; count],
            flame_length_map: vec![0.0; count],
            heat_release_map: vec![0.0; count],
            active_burning: Vec::new(),
            frontier_touched: Vec::new(),
            frontier: BinaryHeap::new(),
            cache: vec![CellSpreadCache::EMPTY; count],
            env_epoch: 1,
            has_non_burnable,
            spotting_enabled: true,
            rng: Rng::new(seed),
            state: WildfireState {
                elapsed_s: 0.0,
                burning_cells: 0,
                burned_cells: 0,
                affected_area_m2: 0.0,
                peak_spread_rate_m_s: 0.0,
                peak_intensity_kw_m: 0.0,
                peak_flame_length_m: 0.0,
                spot_ignitions: 0,
            },
        })
    }

    /// Convenience constructor filling the entire grid with one standard fuel model `fuel_code`.
    pub fn uniform(grid: TerrainGrid, fuel_code: u16, seed: u64) -> Result<Self, WildfireError> {
        let _ = FuelModel::by_code(fuel_code)?;
        let count = grid.width.saturating_mul(grid.height);
        let fuel = vec![fuel_code; count];
        Self::new(grid, &fuel, seed)
    }

    /// Grid width in cells.
    #[inline]
    pub fn width(&self) -> usize {
        self.width
    }

    /// Grid height in cells.
    #[inline]
    pub fn height(&self) -> usize {
        self.height
    }

    /// Horizontal cell spacing in metres.
    #[inline]
    pub fn cell_size_m(&self) -> f64 {
        self.cell_size_m
    }

    /// Terrain elevations slice (`width * height`, metres).
    #[inline]
    pub fn heights(&self) -> &[f64] {
        &self.heights
    }

    /// Per-cell fuel model codes (`0` = non-burnable).
    #[inline]
    pub fn fuel_codes(&self) -> &[u16] {
        &self.fuel_codes
    }

    /// Per-cell burn state slice.
    #[inline]
    pub fn burn_states(&self) -> &[CellBurnState] {
        &self.burn_state
    }

    /// Per-cell arrival time slice (`f64::INFINITY` if unreached).
    #[inline]
    pub fn arrival_times(&self) -> &[f64] {
        &self.arrival_s
    }

    /// Per-cell recorded Byram fireline intensity slice (kW/m).
    #[inline]
    pub fn intensity_map(&self) -> &[f64] {
        &self.intensity_map
    }

    /// Per-cell recorded Byram flame length slice (m).
    #[inline]
    pub fn flame_length_map(&self) -> &[f64] {
        &self.flame_length_map
    }

    /// Per-cell midflame wind East component slice (m/s).
    #[inline]
    pub fn wind_x(&self) -> &[f64] {
        &self.wind_x
    }

    /// Per-cell midflame wind South component slice (m/s).
    #[inline]
    pub fn wind_z(&self) -> &[f64] {
        &self.wind_z
    }

    /// Per-cell fuel moisture slice.
    #[inline]
    pub fn moisture(&self) -> &[FuelMoisture] {
        &self.moisture
    }

    /// Returns whether wind-driven ember spotting is enabled.
    #[inline]
    pub fn spotting_enabled(&self) -> bool {
        self.spotting_enabled
    }

    /// Enables or disables wind-driven ember spotting.
    pub fn set_spotting_enabled(&mut self, enabled: bool) {
        self.spotting_enabled = enabled;
    }

    /// Sets a uniform midflame wind vector `(wind_x, wind_z)` (m/s) across all cells.
    pub fn set_wind(&mut self, wind_x: f64, wind_z: f64) -> Result<(), WildfireError> {
        check_finite("wind_x", wind_x)?;
        check_finite("wind_z", wind_z)?;
        self.wind_x.fill(wind_x);
        self.wind_z.fill(wind_z);
        self.invalidate_and_rebuild_frontier();
        Ok(())
    }

    /// Sets per-cell midflame wind vectors `(wind_x[i], wind_z[i])` (m/s).
    pub fn set_wind_field(&mut self, wind_x: &[f64], wind_z: &[f64]) -> Result<(), WildfireError> {
        let expected = self.width * self.height;
        if wind_x.len() != expected {
            return Err(WildfireError::SliceLengthMismatch {
                field: "wind_x",
                expected,
                actual: wind_x.len(),
            });
        }
        if wind_z.len() != expected {
            return Err(WildfireError::SliceLengthMismatch {
                field: "wind_z",
                expected,
                actual: wind_z.len(),
            });
        }
        for &v in wind_x {
            check_finite("wind_x", v)?;
        }
        for &v in wind_z {
            check_finite("wind_z", v)?;
        }
        self.wind_x.copy_from_slice(wind_x);
        self.wind_z.copy_from_slice(wind_z);
        self.invalidate_and_rebuild_frontier();
        Ok(())
    }

    /// Populates the per-cell midflame wind field from a caller-supplied closure
    /// `f(x_m, z_m) -> Vec2`.
    pub fn set_wind_from_fn<F>(&mut self, mut f: F) -> Result<(), WildfireError>
    where
        F: FnMut(f64, f64) -> Vec2,
    {
        for row in 0..self.height {
            let z_m = (row as f64 + 0.5) * self.cell_size_m;
            for col in 0..self.width {
                let x_m = (col as f64 + 0.5) * self.cell_size_m;
                let v = f(x_m, z_m);
                check_finite("wind.x", v.x)?;
                check_finite("wind.y", v.y)?;
                let idx = row * self.width + col;
                self.wind_x[idx] = v.x;
                self.wind_z[idx] = v.y;
            }
        }
        self.invalidate_and_rebuild_frontier();
        Ok(())
    }

    /// Populates the per-cell midflame wind field from any [`VectorField2`]
    /// sampled at each cell centre `(x_m, z_m)` in metres.
    pub fn set_wind_from_field(&mut self, wind: &impl VectorField2) -> Result<(), WildfireError> {
        self.set_wind_from_fn(|x, z| wind.sample(x, z))
    }

    /// Sets uniform fuel moisture across all cells.
    pub fn set_moisture(&mut self, moisture: FuelMoisture) -> Result<(), WildfireError> {
        check_non_negative("dead_1h", moisture.dead_1h)?;
        check_non_negative("dead_10h", moisture.dead_10h)?;
        check_non_negative("dead_100h", moisture.dead_100h)?;
        check_non_negative("live_herb", moisture.live_herb)?;
        check_non_negative("live_woody", moisture.live_woody)?;
        self.moisture.fill(moisture);
        self.invalidate_and_rebuild_frontier();
        Ok(())
    }

    /// Convenience helper setting dead 1-hour fuel moisture uniformly via
    /// [`FuelMoisture::from_dead`].
    pub fn set_dead_moisture(&mut self, dead_1h: f64) -> Result<(), WildfireError> {
        check_non_negative("dead_1h", dead_1h)?;
        self.set_moisture(FuelMoisture::from_dead(dead_1h))
    }

    /// Sets per-cell fuel moisture across the grid.
    pub fn set_moisture_field(&mut self, moisture: &[FuelMoisture]) -> Result<(), WildfireError> {
        let expected = self.width * self.height;
        if moisture.len() != expected {
            return Err(WildfireError::SliceLengthMismatch {
                field: "moisture",
                expected,
                actual: moisture.len(),
            });
        }
        for m in moisture {
            check_non_negative("dead_1h", m.dead_1h)?;
            check_non_negative("dead_10h", m.dead_10h)?;
            check_non_negative("dead_100h", m.dead_100h)?;
            check_non_negative("live_herb", m.live_herb)?;
            check_non_negative("live_woody", m.live_woody)?;
        }
        self.moisture.copy_from_slice(moisture);
        self.invalidate_and_rebuild_frontier();
        Ok(())
    }

    /// Ignites the fuel at world coordinates `(x_m, z_m)` (metres).
    pub fn ignite(&mut self, x_m: f64, z_m: f64) -> Result<bool, WildfireError> {
        check_finite("x_m", x_m)?;
        check_finite("z_m", z_m)?;
        let (col, row) = self.world_to_cell(x_m, z_m)?;
        self.ignite_cell(col, row)
    }

    /// Ignites the fuel at grid cell `(col, row)`.
    pub fn ignite_cell(&mut self, col: usize, row: usize) -> Result<bool, WildfireError> {
        if col >= self.width || row >= self.height {
            return Err(WildfireError::OutOfBounds {
                reason: "ignition cell outside grid bounds",
            });
        }
        let idx = row * self.width + col;
        if self.burn_state[idx] != CellBurnState::Unburned || self.fuel_codes[idx] == 0 {
            return Ok(false);
        }
        let cached = ensure_cell_cache(
            idx,
            self.env_epoch,
            &self.fuel_codes,
            &self.moisture,
            &self.wind_x,
            &self.wind_z,
            &self.dh_dx,
            &self.dh_dz,
            &mut self.cache,
        );
        if cached.result.spread_rate_m_s <= 0.0 {
            return Ok(false);
        }
        let now = self.state.elapsed_s;
        self.activate_cell(idx, now, cached);
        self.refresh_summary();
        Ok(true)
    }
}

#[cfg(test)]
mod tests {
    use alloc::vec;
    use simbiguity_core::field::from_vec_fn;
    use simbiguity_core::{Seconds, Simulation};
    use simbiguity_math::Vec2;

    use crate::{TerrainGrid, Wildfire};

    /// Verifies Wildfire::set_wind_from_field produces bit-identical arrival
    /// times to set_wind_from_fn for the same spatially varying horizontal wind
    /// and rejects non-finite vectors.
    #[test]
    fn set_wind_from_field_matches_set_wind_from_fn() {
        let w = 21;
        let h = 21;
        let dx = 10.0;
        let heights = vec![0.0; w * h];
        let mut via_field = Wildfire::uniform(
            TerrainGrid::new(w, h, dx, heights.clone()).expect("grid"),
            1,
            7,
        )
        .expect("wildfire");
        let mut via_fn =
            Wildfire::uniform(TerrainGrid::new(w, h, dx, heights).expect("grid"), 1, 7)
                .expect("wildfire");

        let wind_fn = |x: f64, z: f64| Vec2::new(3.0 + 0.01 * x, -0.5 + 0.005 * z);
        via_field
            .set_wind_from_field(&from_vec_fn(wind_fn))
            .expect("field wind should succeed");
        via_fn
            .set_wind_from_fn(wind_fn)
            .expect("fn wind should succeed");

        for f in [&mut via_field, &mut via_fn] {
            f.set_spotting_enabled(false);
            f.set_dead_moisture(0.06).expect("moisture");
            f.ignite_cell(10, 10).expect("ignite");
            for _ in 0..30 {
                f.step(Seconds(2.0));
            }
        }
        assert_eq!(via_field.arrival_times(), via_fn.arrival_times());
        assert!(via_field
            .set_wind_from_field(&from_vec_fn(|_, _| Vec2::new(f64::NAN, 0.0)))
            .is_err());
    }
}
