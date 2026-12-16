//! # Coupling recipes: three small multi-engine worlds
//!
//! Tested companion to `docs/coupling.md`, showing how engines compose through
//! `simbiguity_core::field` and plain SI numbers without engine-to-engine
//! dependencies:
//!
//! 1. **Terrain → Rivers**: a `Heightfield` bowl drives a closed `RiverField`
//!    under uniform rain supplied via `set_rain_from_field(&ConstantField2(r))`,
//!    conserving total rainfall volume to machine precision.
//! 2. **Wind → Aeolian dunes**: a flat `WindField` over sand (`z0 = 1e-4 m`)
//!    hands its friction velocity `u*(x, z)` to `DuneField::set_friction_velocity_from_field`
//!    matching the logarithmic boundary layer law `u* = κ U / ln(z / z0)`.
//! 3. **Weather → Lightning**: a lifted moist `Parcel` determines cloud base
//!    (Espy's LCL `125 · (T − Td)`), which sets the domain height for
//!    `lightning::strike_point` over a `Heightfield` cross-section with a tall
//!    tower.
//!
//! Run it with:
//!
//! ```text
//! cargo run -p simbiguity --example coupling_recipes
//! ```

use simbiguity::core::field::{self, ConstantField2};
use simbiguity::lightning::{strike_point, StrikeOutcome, Structure};
use simbiguity::prelude::*;
use simbiguity::rivers::{Boundary as RiverBoundary, RiverField};
use simbiguity::weather::moist::{Parcel, Sounding, STANDARD_PRESSURE_HPA};

/// Combined error type for the three cookbook recipes.
#[derive(Debug)]
enum RecipeError {
    Terrain(TerrainError),
    Rivers(RiversError),
    Wind(WindError),
    Aeolian(AeolianError),
    Weather(WeatherError),
    Lightning(LightningError),
}

impl std::fmt::Display for RecipeError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            RecipeError::Terrain(e) => write!(f, "terrain: {e}"),
            RecipeError::Rivers(e) => write!(f, "rivers: {e}"),
            RecipeError::Wind(e) => write!(f, "wind: {e}"),
            RecipeError::Aeolian(e) => write!(f, "aeolian: {e}"),
            RecipeError::Weather(e) => write!(f, "weather: {e}"),
            RecipeError::Lightning(e) => write!(f, "lightning: {e}"),
        }
    }
}

impl From<TerrainError> for RecipeError {
    fn from(e: TerrainError) -> Self {
        RecipeError::Terrain(e)
    }
}

impl From<RiversError> for RecipeError {
    fn from(e: RiversError) -> Self {
        RecipeError::Rivers(e)
    }
}

impl From<WindError> for RecipeError {
    fn from(e: WindError) -> Self {
        RecipeError::Wind(e)
    }
}

impl From<AeolianError> for RecipeError {
    fn from(e: AeolianError) -> Self {
        RecipeError::Aeolian(e)
    }
}

impl From<WeatherError> for RecipeError {
    fn from(e: WeatherError) -> Self {
        RecipeError::Weather(e)
    }
}

impl From<LightningError> for RecipeError {
    fn from(e: LightningError) -> Self {
        RecipeError::Lightning(e)
    }
}

/// Output of the terrain → rivers rain-conservation recipe.
#[derive(Debug, Clone, Copy, PartialEq)]
struct TerrainRiversReport {
    stored_volume_m3: f64,
    expected_volume_m3: f64,
    conservation_ratio: f64,
    max_depth_m: f64,
}

/// Output of the wind → aeolian dunes friction-velocity recipe.
#[derive(Debug, Clone, Copy, PartialEq)]
struct WindDunesReport {
    sampled_u_star_m_s: f64,
    analytic_u_star_m_s: f64,
    mean_flux_kg_m_s: f64,
}

/// Output of the weather → lightning cloud-base strike recipe.
#[derive(Debug, Clone, Copy, PartialEq)]
struct WeatherLightningReport {
    espy_lcl_m: f64,
    exact_lcl_m: f64,
    cloud_depth_m: f64,
    strike_point: Vec3,
    struck_structure_index: Option<usize>,
}

/// Constructs a parabolic bowl [`Heightfield`] centred in a `w × h` grid with
/// cell spacing `dx` (metres).
fn build_parabolic_bowl(w: usize, h: usize, dx: f64) -> Result<Heightfield, TerrainError> {
    let mut hf = Heightfield::new(w, h, dx)?;
    let cx = 0.5 * w as f64 * dx;
    let cz = 0.5 * h as f64 * dx;
    for row in 0..h {
        let z = (row as f64 + 0.5) * dx;
        for col in 0..w {
            let x = (col as f64 + 0.5) * dx;
            let r2 = (x - cx) * (x - cx) + (z - cz) * (z - cz);
            hf.heights[row * w + col] = 0.0005 * r2;
        }
    }
    Ok(hf)
}

/// Samples a 1D ridge elevation profile and its central peak height from a
/// [`Heightfield`] via [`ScalarField2`].
fn build_ridge_profile(grid_w: usize, cell_m: f64) -> Result<(Vec<f64>, f64), TerrainError> {
    let mut hf = Heightfield::new(grid_w, 5, cell_m)?;
    for row in 0..5 {
        for col in 0..grid_w {
            let u = (col as f64 / (grid_w - 1) as f64) - 0.5;
            hf.heights[row * grid_w + col] = 100.0 * (1.0 - 2.0 * u * u).max(0.0);
        }
    }
    let mid_z = 2.5 * cell_m;
    let terrain_profile: Vec<f64> = (0..grid_w)
        .map(|col| hf.sample((col as f64 + 0.5) * cell_m, mid_z))
        .collect();
    let ridge_x = (grid_w / 2) as f64 * cell_m;
    let ridge_h = hf.sample(ridge_x, mid_z);
    Ok((terrain_profile, ridge_h))
}

/// Recipe 1: feeds a `Heightfield` bowl into `RiverField` and rains uniformly
/// through `set_rain_from_field(&ConstantField2(1e-5))` for 600 s with closed walls.
fn terrain_to_rivers() -> Result<TerrainRiversReport, RecipeError> {
    let w = 16usize;
    let h = 16usize;
    let dx = 10.0;
    let hf = build_parabolic_bowl(w, h, dx)?;

    // Pass the heightfield as a bed slice (or resample through ScalarField2 if grids differ).
    let bed = field::rasterize(&hf, w, h, dx);
    let mut river = RiverField::new(w, h, &bed, dx, 0.03)?;
    river.set_boundaries(
        RiverBoundary::Closed,
        RiverBoundary::Closed,
        RiverBoundary::Closed,
        RiverBoundary::Closed,
    );

    let rain_rate_m_s = 1.0e-5;
    river.set_rain_from_field(&ConstantField2(rain_rate_m_s))?;

    let total_time_s = 600.0;
    let steps = 60usize;
    let dt = Seconds(total_time_s / steps as f64);
    for _ in 0..steps {
        river.step(dt);
    }

    let area_m2 = (w as f64 * dx) * (h as f64 * dx);
    let expected_volume_m3 = rain_rate_m_s * area_m2 * total_time_s;
    let stored_volume_m3 = river.water_volume();
    Ok(TerrainRiversReport {
        stored_volume_m3,
        expected_volume_m3,
        conservation_ratio: stored_volume_m3 / expected_volume_m3,
        max_depth_m: river.state().max_depth(),
    })
}

/// Recipe 2: solves a flat boundary-layer `WindField` over sand (`z0 = 1e-4 m`)
/// and samples `friction_velocity_at` into `DuneField::set_friction_velocity_from_field`.
fn wind_to_dunes() -> Result<WindDunesReport, RecipeError> {
    let nx = 16usize;
    let nz = 16usize;
    let dx = 5.0;
    let z0_sand = 1.0e-4;
    let u_ref = 10.0;
    let z_ref = 10.0;

    let flat_bed = vec![0.0; nx * nz];
    let mut wind = WindField::uniform_roughness(nx, nz, &flat_bed, dx, z0_sand, 42)?;
    wind.set_mean_wind(u_ref, 270.0, z_ref)?;

    let initial_sand = vec![0.5; nx * nz];
    let mut dune = DuneField::new(nx, nz, &initial_sand, dx, GrainMaterial::sand())?;
    let u_star_field = field::from_fn(|x, z| wind.friction_velocity_at(x, z));
    dune.set_friction_velocity_from_field(&u_star_field)?;

    let dir = wind
        .horizontal_at_height(z_ref)
        .sample(0.5 * nx as f64 * dx, 0.5 * nz as f64 * dx);
    dune.set_wind_direction(dir)?;
    dune.step(Seconds(10.0));

    let sampled_u_star_m_s = u_star_field.sample(0.5 * nx as f64 * dx, 0.5 * nz as f64 * dx);
    let analytic_u_star_m_s = 0.41 * u_ref / (z_ref / z0_sand).ln();
    Ok(WindDunesReport {
        sampled_u_star_m_s,
        analytic_u_star_m_s,
        mean_flux_kg_m_s: dune.state().mean_flux_kg_m_s,
    })
}

/// Recipe 3: lifts a warm moist surface parcel (`T = 25 °C`, `Td = 15 °C`) to
/// find the cloud base (Espy LCL = `1250 m`) and uses it to set the domain
/// height for a cloud-to-ground lightning strike over terrain and a tall tower.
fn weather_to_lightning() -> Result<WeatherLightningReport, RecipeError> {
    let parcel = Parcel::surface(25.0, 15.0)?;
    let sounding = Sounding::from_lapse(25.0, 15.0, STANDARD_PRESSURE_HPA, 0.008, 12_000.0)?;
    let lifted = parcel.lift(&sounding);

    let grid_w = 41usize;
    let cell_m = 50.0;
    let (terrain_profile, ridge_h) = build_ridge_profile(grid_w, cell_m)?;
    let ridge_x = (grid_w / 2) as f64 * cell_m;
    let structures = [
        Structure {
            id: 1,
            x_min: ridge_x - cell_m,
            x_max: ridge_x + cell_m,
            top_y: ridge_h + 350.0,
        },
        Structure {
            id: 2,
            x_min: 5.0 * cell_m,
            x_max: 7.0 * cell_m,
            top_y: 80.0,
        },
    ];

    // Domain vertical height matches the cloud base (Espy LCL = 1250 m -> 25 cells @ 50 m).
    let cloud_cells = ((lifted.espy_lcl_m / cell_m).round() as usize).max(10);
    let outcome: StrikeOutcome = strike_point(
        grid_w,
        cloud_cells,
        cell_m,
        &terrain_profile,
        &structures,
        2.0,
        7,
    )?;

    Ok(WeatherLightningReport {
        espy_lcl_m: lifted.espy_lcl_m,
        exact_lcl_m: lifted.lcl_m,
        cloud_depth_m: lifted.cloud_depth_m(),
        strike_point: outcome.point,
        struck_structure_index: outcome.structure_index,
    })
}

fn main() {
    match (terrain_to_rivers(), wind_to_dunes(), weather_to_lightning()) {
        (Ok(r), Ok(w), Ok(l)) => {
            println!(
                "terrain -> rivers:    stored {:.4} m^3 vs expected {:.4} m^3 (ratio {:.7}, max depth {:.4} m)",
                r.stored_volume_m3, r.expected_volume_m3, r.conservation_ratio, r.max_depth_m
            );
            println!(
                "wind -> dunes:        sampled u* = {:.4} m/s vs log-law {:.4} m/s (flux {:.4} kg/(m*s))",
                w.sampled_u_star_m_s, w.analytic_u_star_m_s, w.mean_flux_kg_m_s
            );
            println!(
                "weather -> lightning: Espy LCL = {:.1} m (exact {:.1} m, cloud depth {:.0} m), strike at ({:.0}, {:.0}) m, structure {:?}",
                l.espy_lcl_m, l.exact_lcl_m, l.cloud_depth_m, l.strike_point.x, l.strike_point.y, l.struck_structure_index
            );
        }
        (Err(e), _, _) | (_, Err(e), _) | (_, _, Err(e)) => {
            eprintln!("coupling_recipes failed: {e}");
            std::process::exit(1);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Verifies the terrain -> rivers recipe conserves total uniform rainfall
    /// volume over 600 s inside a closed Heightfield bowl to within ±1e-6.
    #[test]
    fn terrain_to_rivers_conserves_rain_volume() {
        let report = terrain_to_rivers().expect("terrain_to_rivers recipe should run");
        assert!(
            (report.conservation_ratio - 1.0).abs() <= 1e-6,
            "expected conservation ratio 1.0 ± 1e-6, got {:.9}",
            report.conservation_ratio
        );
        assert!(report.max_depth_m > 0.0);
    }

    /// Verifies the wind -> dunes recipe samples u* matching the logarithmic
    /// boundary-layer law 0.41 * 10 / ln(10 / 1e-4) = 0.356 m/s ± 2% and drives
    /// positive sand transport above Bagnold's threshold.
    #[test]
    fn wind_to_dunes_friction_velocity_log_law() {
        let report = wind_to_dunes().expect("wind_to_dunes recipe should run");
        let expected = 0.356;
        let rel_err = (report.sampled_u_star_m_s - expected).abs() / expected;
        assert!(
            rel_err <= 0.02,
            "expected u* = {expected} ± 2% m/s, got {:.5} m/s (analytic {:.5})",
            report.sampled_u_star_m_s,
            report.analytic_u_star_m_s
        );
        assert!(
            report.mean_flux_kg_m_s > 0.0,
            "u* above threshold must drive positive aeolian flux"
        );
    }

    /// Verifies the weather -> lightning recipe computes Espy's LCL = 1250 ± 1 m
    /// at T = 25 C, Td = 15 C and steers the strike onto the tall ridge mast.
    #[test]
    fn weather_to_lightning_cloud_base_espy() {
        let report = weather_to_lightning().expect("weather_to_lightning recipe should run");
        assert!(
            (report.espy_lcl_m - 1250.0).abs() <= 1.0,
            "expected Espy LCL 1250 ± 1 m, got {:.2} m",
            report.espy_lcl_m
        );
        assert_eq!(
            report.struck_structure_index,
            Some(0),
            "discharge must strike the tallest structure on the central ridge"
        );
    }
}
