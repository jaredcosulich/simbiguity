//! Physical terrain surface fields for the outdoor landscape demo, computed
//! from the real simulation engines:
//!
//! - `simbiguity-terrain` (`FlowWorkspace::route_d8`) for Priority-Flood and
//!   D8 dendritic river flow accumulation and alluvial sediment deposition;
//! - `simbiguity-moisture` (`SheetMaterial::porous`, `AmbientAir`,
//!   `evaporation_flux_m_per_s`, `BOLTZMANN_K_SQUARED`, `DIFFUSIVITY_STEEPNESS`)
//!   for capillary soil moisture diffusion and valley-floor vs dry-ridge wetting;
//! - `simbiguity-snow` (`is_snow_temperature`, `slope_retention`,
//!   `RAIN_SNOW_THRESHOLD_C`) for alpine snow line elevation and steep-cliff
//!   snow shedding.

use std::vec;
use std::vec::Vec;

use simbiguity_math::float::{cos, exp, floor, ln, sin, sqrt};
use simbiguity_render::clipmap::heightfield_normal;
use simbiguity_render::{Heightfield, TerrainCellSample};
use simbiguity_terrain::FlowWorkspace;

use crate::landscape_moisture::simulate_soil_moisture;
pub use crate::landscape_moisture::snow_cover_at;
use crate::landscape_scene::{ActiveHeightfield, WORLD_HALF_EXTENT_M};

/// Resolution of the landscape hydrology grid (`64 × 64` over `±2000 m`).
const SIM_GRID: usize = 64;

/// Default moderate moisture level (`0..=1`) giving lush green valley meadows,
/// damp valley hollows, and dry sun-baked ridges out of the box (crank toward
/// `0.95` for heavy post-rain valley floor saturation).
pub const DEFAULT_RAIN_WETNESS: f64 = 0.55;

/// Sculpted rocky cliff escarpment added on the eastern valley flank
/// (`x ≈ +216 m, z ∈ [-360, -140]`) with craggy buttresses, strata ledges and
/// a scree talus apron at its foot so the landscape contains a dramatic `~70°`
/// cliff face without altering the starting overlook `(0, 0)`.
pub fn cliff_escarpment_offset(x: f64, z: f64) -> f64 {
    let dz = (z + 250.0) / 112.0;
    if dz * dz > 16.0 {
        return 0.0;
    }
    let ez = exp(-dz * dz);
    let x_scarp = 216.0 + 16.0 * sin(z * 0.017) + 6.0 * sin(z * 0.055);
    let dx = (x - x_scarp) / 5.4;
    let rise = 1.0 / (1.0 + exp(-dx.clamp(-24.0, 24.0)));
    let back_d = (x - 275.0).max(0.0) / 88.0;
    let back = exp(-back_d * back_d);
    // Craggy protruding rock buttresses and stepped strata ribs across the cliff face.
    let buttress = 1.0 + 0.16 * sin(z * 0.085) * cos(x * 0.07) + 0.08 * sin(z * 0.19 - x * 0.12);
    let talus_d = ((x - (x_scarp - 22.0)) / 18.0).clamp(-4.0, 4.0);
    let talus = 10.0 * exp(-talus_d * talus_d) * (1.0 - rise);
    (78.0 * buttress * rise + talus) * ez * back
}

/// Winding compacted gravel/earth footpath crossing the starting overlook
/// (`(0, +16) → (x ≈ -6, -150)`) so walking close-ups showcase height-blended
/// gravel, soil, and meadow grass with parallax relief.
pub fn footpath_mask(x: f64, z: f64) -> f32 {
    if !(-165.0..=28.0).contains(&z) {
        return 0.0;
    }
    let center_x = 5.5 * sin(z * 0.024);
    let dist = (x - center_x).abs();
    let half_w = 2.6 + 0.5 * sin(z * 0.09);
    let edge = 1.0 - ((dist - half_w * 0.45) / (half_w * 0.85)).clamp(0.0, 1.0);
    let end_fade = ((z + 165.0) / 22.0).clamp(0.0, 1.0) * ((28.0 - z) / 12.0).clamp(0.0, 1.0);
    let t = edge * edge * (3.0 - 2.0 * edge);
    (t * end_fade) as f32
}

/// Precomputed physical watershed fields (`flow`, `sediment`, `moisture`) driven
/// by `simbiguity-terrain`, `simbiguity-moisture`, and `simbiguity-snow`.
#[derive(Debug, Clone)]
pub struct LandscapeSimFields {
    grid: usize,
    half_extent: f64,
    rain_wetness: f64,
    flow: Vec<f32>,
    sediment: Vec<f32>,
    moisture: Vec<f32>,
}

impl LandscapeSimFields {
    /// Runs `simbiguity-terrain` D8/MFD hydrology and `simbiguity-moisture`
    /// porous soil diffusion over `hf` for the given `rain_wetness` (`0..=1`).
    pub fn build(hf: &ActiveHeightfield, rain_wetness: f64) -> LandscapeSimFields {
        let rain = rain_wetness.clamp(0.0, 1.0);
        let n = SIM_GRID;
        let half = WORLD_HALF_EXTENT_M;
        let span = 2.0 * half;
        let cell = span / (n - 1) as f64;
        let is_hills = matches!(hf, ActiveHeightfield::Hills(_));

        let mut heights = vec![0.0f64; n * n];
        for iz in 0..n {
            let wz = -half + iz as f64 * cell;
            for ix in 0..n {
                let wx = -half + ix as f64 * cell;
                let base = hf.height_at(wx, wz);
                heights[iz * n + ix] = if is_hills {
                    base + cliff_escarpment_offset(wx, wz)
                } else {
                    base
                };
            }
        }

        // 1. simbiguity-terrain: Priority-Flood + D8 drainage accumulation with
        // gentle 4-neighbour valley spread for braided river floors.
        let mut ws = FlowWorkspace::new(n, n);
        ws.route_d8(&heights);
        let cell_area = cell * cell;

        let mut max_cells = 24.0f64;
        for &a in &ws.area_cells {
            if a > max_cells {
                max_cells = a;
            }
        }
        let max_flow = max_cells * cell_area;
        let log_lo = ln(cell_area * 16.0);
        let log_hi = ln(max_flow).max(log_lo + 1.0);
        let inv_log = 1.0 / (log_hi - log_lo);

        let mut flow = vec![0.0f32; n * n];
        let mut sediment = vec![0.0f32; n * n];
        for iz in 0..n {
            for ix in 0..n {
                let i = iz * n + ix;
                let xm = ix.saturating_sub(1);
                let xp = (ix + 1).min(n - 1);
                let zm = iz.saturating_sub(1);
                let zp = (iz + 1).min(n - 1);
                let spread = 0.5 * ws.area_cells[i]
                    + 0.125
                        * (ws.area_cells[iz * n + xm]
                            + ws.area_cells[iz * n + xp]
                            + ws.area_cells[zm * n + ix]
                            + ws.area_cells[zp * n + ix]);
                let f_area = spread.max(ws.area_cells[i]) * cell_area;
                let f_norm = if f_area > cell_area * 16.0 {
                    ((ln(f_area) - log_lo) * inv_log).clamp(0.0, 1.0)
                } else {
                    0.0
                };
                flow[i] = f_norm as f32;

                // Alluvial sediment & talus accumulate where upstream drainage
                // or steep uphill slopes feed gentler receiving cells.
                let gx = (heights[iz * n + xp] - heights[iz * n + xm]) / (2.0 * cell);
                let gz = (heights[zp * n + ix] - heights[zm * n + ix]) / (2.0 * cell);
                let slope = sqrt(gx * gx + gz * gz);
                let valley_dep = f_norm * (1.0 - (slope / 0.45).clamp(0.0, 1.0));
                let talus = ((slope - 0.14) / 0.35).clamp(0.0, 1.0) * 0.65;
                sediment[i] = (valley_dep * 0.85 + talus).clamp(0.0, 1.0) as f32;
            }
        }

        // 2. simbiguity-moisture: porous soil Richards diffusion & evaporation.
        let moisture = simulate_soil_moisture(&heights, &flow, n, rain, is_hills);

        LandscapeSimFields {
            grid: n,
            half_extent: half,
            rain_wetness: rain,
            flow,
            sediment,
            moisture,
        }
    }

    /// Current rain wetness parameter (`0..=1`).
    pub fn rain_wetness(&self) -> f64 {
        self.rain_wetness
    }

    fn bilerp(&self, buf: &[f32], x: f64, z: f64) -> f32 {
        let n = self.grid;
        let span = 2.0 * self.half_extent;
        let gx = ((x + self.half_extent) / span).clamp(0.0, 1.0) * (n - 1) as f64;
        let gz = ((z + self.half_extent) / span).clamp(0.0, 1.0) * (n - 1) as f64;
        let x0 = floor(gx) as usize;
        let z0 = floor(gz) as usize;
        let x1 = (x0 + 1).min(n - 1);
        let z1 = (z0 + 1).min(n - 1);
        let fx = (gx - x0 as f64) as f32;
        let fz = (gz - z0 as f64) as f32;
        let v00 = buf[z0 * n + x0];
        let v10 = buf[z0 * n + x1];
        let v01 = buf[z1 * n + x0];
        let v11 = buf[z1 * n + x1];
        let a = v00 + (v10 - v00) * fx;
        let b = v01 + (v11 - v01) * fx;
        a + (b - a) * fz
    }
}

/// Heightfield adapter pairing [`ActiveHeightfield`] with its simulated
/// hydrology, soil moisture, snow cover, rocky cliff escarpment, and footpath.
pub struct SimulatedHeightfield<'a> {
    /// Underlying procedural hills or flat empty heightfield.
    pub base: &'a ActiveHeightfield,
    /// Precomputed `simbiguity-terrain` and `simbiguity-moisture` fields.
    pub fields: &'a LandscapeSimFields,
}

impl Heightfield for SimulatedHeightfield<'_> {
    fn height_at(&self, x: f64, z: f64) -> f64 {
        let h = self.base.height_at(x, z);
        if matches!(self.base, ActiveHeightfield::Hills(_)) {
            h + cliff_escarpment_offset(x, z)
        } else {
            h
        }
    }

    fn terrain_sample_at(&self, x: f64, z: f64, spacing: f64) -> Option<TerrainCellSample> {
        let elev = self.height_at(x, z);
        let n = heightfield_normal(self, x, z, spacing.max(1.5));
        let slope = sqrt((1.0 - n.y * n.y).max(0.0)) as f32;
        let is_hills = matches!(self.base, ActiveHeightfield::Hills(_));

        if !is_hills {
            return Some(TerrainCellSample {
                elevation: elev as f32,
                slope: 0.0,
                moisture: self.fields.bilerp(&self.fields.moisture, x, z),
                snow: 0.0,
                flow: 0.0,
                sediment: 0.0,
                path: 0.0,
                strata: 255,
            });
        }

        let flow = self.fields.bilerp(&self.fields.flow, x, z);
        let sediment = self.fields.bilerp(&self.fields.sediment, x, z);
        let base_m = self.fields.bilerp(&self.fields.moisture, x, z);
        // Fine-scale drainage modulation: water pools in low valley hollows (< 68 m),
        // sheltered overlook stays moist meadow, and high exposed ridges (> 126 m) dry out.
        let rain = self.fields.rain_wetness as f32;
        let valley_fine =
            (1.0 - ((elev as f32 - 30.0) / 40.0).clamp(0.0, 1.0)) * rain * rain * 0.44;
        let overlook_meadow = exp(-(x * x + z * z) / (190.0 * 190.0)) as f32 * 0.28;
        let ridge_fine = ((elev as f32 - 126.0) / 54.0).clamp(0.0, 1.0) * (0.34 - 0.08 * rain);
        let moisture =
            (base_m + valley_fine + overlook_meadow - ridge_fine - slope * 0.24).clamp(0.04, 1.0);
        let snow = snow_cover_at(elev, n);
        let path = footpath_mask(x, z);

        Some(TerrainCellSample {
            elevation: elev as f32,
            slope,
            moisture,
            snow,
            flow,
            sediment,
            path,
            strata: 255,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use simbiguity_render::{
        dominant_terrain_layer, FlatHeightfield, ProceduralTerrain, TERRAIN_LAYER_ROCK,
        TERRAIN_LAYER_SCREE, TERRAIN_LAYER_WET_SOIL,
    };

    /// Cliff escarpment leaves the starting overlook unchanged while adding a
    /// steep rocky cliff wall along the eastern valley flank.
    #[test]
    fn cliff_escarpment_and_footpath_target_expected_zones() {
        assert!(cliff_escarpment_offset(0.0, 0.0).abs() < 1e-3);
        assert!(cliff_escarpment_offset(250.0, -250.0) > 40.0);
        assert_eq!(cliff_escarpment_offset(250.0, 900.0), 0.0);

        assert!(footpath_mask(0.0, 0.0) > 0.8);
        assert_eq!(footpath_mask(0.0, 100.0), 0.0);
        assert_eq!(footpath_mask(30.0, -40.0), 0.0);
    }

    /// Simulation-coupled heightfield selects gravel on the footpath, rock on
    /// the eastern escarpment, and saturated wet soil in the valley after rain.
    #[test]
    fn simulated_heightfield_couples_hydrology_moisture_and_snow() {
        let hills = ActiveHeightfield::Hills(ProceduralTerrain::default());
        let dry_fields = LandscapeSimFields::build(&hills, 0.15);
        let wet_fields = LandscapeSimFields::build(&hills, 0.95);
        assert!((wet_fields.rain_wetness() - 0.95).abs() < 1e-6);

        let sim_wet = SimulatedHeightfield {
            base: &hills,
            fields: &wet_fields,
        };
        let sim_dry = SimulatedHeightfield {
            base: &hills,
            fields: &dry_fields,
        };

        let path_sample = sim_wet.terrain_sample_at(0.0, -10.0, 2.5).unwrap();
        assert!(path_sample.path > 0.7);
        assert_eq!(dominant_terrain_layer(&path_sample), TERRAIN_LAYER_SCREE);

        let cliff_sample = sim_wet.terrain_sample_at(214.0, -250.0, 2.5).unwrap();
        assert!(cliff_sample.slope > 0.7);
        assert_eq!(dominant_terrain_layer(&cliff_sample), TERRAIN_LAYER_ROCK);

        // Low valley floor around (0, -450) becomes much wetter after heavy rain.
        let valley_wet = sim_wet.terrain_sample_at(0.0, -450.0, 2.5).unwrap();
        let valley_dry = sim_dry.terrain_sample_at(0.0, -450.0, 2.5).unwrap();
        assert!(valley_wet.moisture > valley_dry.moisture + 0.25);
        assert_eq!(dominant_terrain_layer(&valley_wet), TERRAIN_LAYER_WET_SOIL);

        // Flat empty world yields zero slope/snow and uniform moisture.
        let flat = ActiveHeightfield::Empty(FlatHeightfield::default());
        let flat_fields = LandscapeSimFields::build(&flat, 0.5);
        let sim_flat = SimulatedHeightfield {
            base: &flat,
            fields: &flat_fields,
        };
        let fs = sim_flat.terrain_sample_at(10.0, 20.0, 2.5).unwrap();
        assert_eq!(fs.slope, 0.0);
        assert_eq!(fs.snow, 0.0);
    }
}
