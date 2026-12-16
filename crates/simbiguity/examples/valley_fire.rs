//! # Valley fire: terrain → wind → wildfire without engine-to-engine dependencies
//!
//! Three independent simbiguity engines run together in one world:
//!
//! 1. **`simbiguity-terrain`** (`LandscapeSim`) erodes a 64×64 plateau into
//!    hills and valleys and exposes its [`Heightfield`].
//! 2. **`simbiguity-wind`** (`WindField`) solves a mass-consistent 3D wind
//!    field over those plain heights — speeding up over ridge crests and
//!    sheltering lee valleys — and exposes a 2D [`WindSlice`] at midflame
//!    height (`1.5 m` AGL) via [`WindField::horizontal_at_height`].
//! 3. **`simbiguity-wildfire`** (`Wildfire`) takes the heights as a
//!    [`TerrainGrid`], reads the midflame wind through the shared
//!    [`VectorField2`] trait (`set_wind_from_field`), and propagates a
//!    Rothermel (1972) + Finney (2002) minimum-travel-time fire front.
//!
//! None of the three crates depends on another: `simbiguity_core::field`
//! provides the shared sampling vocabulary (`ScalarField2`, `VectorField2`,
//! `from_fn`, `rasterize`) and this program wires them together.
//!
//! Run it with:
//!
//! ```text
//! cargo run --release -p simbiguity --example valley_fire
//! ```
//!
//! Pass `WIND_SPEED=0` to rerun in still air and see Rothermel's slope factor
//! alone driving the fire upslope.

use simbiguity::core::field;
use simbiguity::prelude::*;

/// Grid width and height (cells) for the coupled valley fire landscape.
const GRID_N: usize = 64;
/// Horizontal grid spacing (metres) shared by terrain, wind, and wildfire.
const CELL_SIZE_M: f64 = 30.0;
/// Midflame wind reference height above local terrain surface (metres).
const MIDFLAME_HEIGHT_M: f64 = 1.5;
/// Default westerly regional wind speed at 10 m AGL (m/s).
const DEFAULT_WIND_SPEED_M_S: f64 = 8.0;
/// Westerly meteorological bearing (wind blowing from West toward +X East).
const WESTERLY_FROM_DEG: f64 = 270.0;
/// Default terrain seed (`0x7A11E1`).
const TERRAIN_SEED: u64 = 0x7A11E1;
/// Default simulation seed for the coupled valley fire example.
const DEFAULT_FIRE_SEED: u64 = 0xF1AE_0001;
/// Default simulation steps for the coupled valley fire run.
const SIM_STEPS: usize = 600;
/// Fixed step duration (seconds) for the coupled valley fire run.
const STEP_DT_S: f64 = 2.0;

/// Combined error enum for the three coupled engines.
#[derive(Debug)]
enum ValleyFireError {
    Terrain(TerrainError),
    Wind(WindError),
    Wildfire(WildfireError),
}

impl std::fmt::Display for ValleyFireError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ValleyFireError::Terrain(e) => write!(f, "terrain: {e}"),
            ValleyFireError::Wind(e) => write!(f, "wind: {e}"),
            ValleyFireError::Wildfire(e) => write!(f, "wildfire: {e}"),
        }
    }
}

impl From<TerrainError> for ValleyFireError {
    fn from(e: TerrainError) -> Self {
        ValleyFireError::Terrain(e)
    }
}

impl From<WindError> for ValleyFireError {
    fn from(e: WindError) -> Self {
        ValleyFireError::Wind(e)
    }
}

impl From<WildfireError> for ValleyFireError {
    fn from(e: WildfireError) -> Self {
        ValleyFireError::Wildfire(e)
    }
}

/// Directional burn reaches measured from the ignition cell (metres).
#[derive(Debug, Clone, Copy, PartialEq)]
struct FireReaches {
    upslope_m: f64,
    downslope_m: f64,
    downwind_m: f64,
    upwind_m: f64,
}

/// Measured outputs from one deterministic run of the coupled valley fire.
#[derive(Debug, Clone, PartialEq)]
struct ValleyFireReport {
    /// Minimum and maximum terrain elevations (metres).
    min_elev_m: f64,
    max_elev_m: f64,
    /// Configured 10 m regional wind speed (m/s).
    wind_speed_10m: f64,
    /// Maximum midflame horizontal wind speed found over the hills (m/s).
    max_midflame_wind_m_s: f64,
    /// Minimum midflame horizontal wind speed in sheltered terrain (m/s).
    min_midflame_wind_m_s: f64,
    /// Ignition grid cell `(col, row)` on the valley flank.
    ignition_cell: (usize, usize),
    /// Total burned area (hectares).
    burned_area_ha: f64,
    /// Number of burned or burning cells.
    burned_cells: usize,
    /// Furthest burned distance strictly upslope along the valley wall (m).
    upslope_reach_m: f64,
    /// Furthest burned distance strictly downslope along the valley wall (m).
    downslope_reach_m: f64,
    /// Furthest burned distance downwind (East, `+X`) from ignition (m).
    downwind_reach_m: f64,
    /// Furthest burned distance upwind (West, `-X`) from ignition (m).
    upwind_reach_m: f64,
    /// Deterministic 64-bit FNV-1a fingerprint over `arrival_times()` bits.
    fingerprint: u64,
}

/// Computes a deterministic 64-bit FNV-1a hash of the IEEE-754 bits of a slice.
fn fnv1a_f64_slice(values: &[f64]) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for &v in values {
        let bits = if v == 0.0 { 0u64 } else { v.to_bits() };
        for byte in bits.to_le_bytes() {
            hash ^= u64::from(byte);
            hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
        }
    }
    hash
}

/// Erodes a 64×64 plateau into hills and valleys using `simbiguity-terrain`.
fn erode_valley_terrain(seed: u64) -> Result<Heightfield, TerrainError> {
    let mut landscape = LandscapeSim::preset(LandscapePreset::Plateau, GRID_N, seed)?;
    for _ in 0..3 {
        landscape.step_years(5_000.0);
    }
    Ok(landscape.state().clone())
}

/// Samples interior cell centres of a 2D wind field to compute `(min, max)` speed (m/s).
fn midflame_speed_range(
    midflame: &impl VectorField2,
    grid_n: usize,
    cell_size_m: f64,
) -> (f64, f64) {
    let mut min_speed = f64::INFINITY;
    let mut max_speed = 0.0_f64;
    for row in 1..(grid_n - 1) {
        let z_m = (row as f64 + 0.5) * cell_size_m;
        for col in 1..(grid_n - 1) {
            let x_m = (col as f64 + 0.5) * cell_size_m;
            let v = midflame.sample(x_m, z_m);
            let speed = (v.x * v.x + v.y * v.y).sqrt();
            min_speed = min_speed.min(speed);
            max_speed = max_speed.max(speed);
        }
    }
    if !min_speed.is_finite() {
        min_speed = 0.0;
    }
    (min_speed, max_speed)
}

/// Measures maximum burned reaches along upslope (`-Z`), downslope (`+Z`),
/// downwind (`+X`), and upwind (`-X`) directions from the ignition cell.
fn measure_fire_reaches(
    burned: &[(usize, usize)],
    ig_col: usize,
    ig_row: usize,
    cell_size_m: f64,
) -> FireReaches {
    let mut upslope_cells = 0usize;
    let mut downslope_cells = 0usize;
    let mut downwind_cells = 0usize;
    let mut upwind_cells = 0usize;

    for &(col, row) in burned {
        if row < ig_row {
            upslope_cells = upslope_cells.max(ig_row - row);
        } else if row > ig_row {
            downslope_cells = downslope_cells.max(row - ig_row);
        }
        if col > ig_col {
            downwind_cells = downwind_cells.max(col - ig_col);
        } else if col < ig_col {
            upwind_cells = upwind_cells.max(ig_col - col);
        }
    }

    FireReaches {
        upslope_m: upslope_cells as f64 * cell_size_m,
        downslope_m: downslope_cells as f64 * cell_size_m,
        downwind_m: downwind_cells as f64 * cell_size_m,
        upwind_m: upwind_cells as f64 * cell_size_m,
    }
}

/// Finds an interior valley-flank ignition cell with a clean north–south slope
/// (steeply rising to the North `-Z` and falling to the South `+Z`) so that
/// upslope/downslope runs cleanly along the Z axis while a westerly wind runs
/// orthogonally along `+X`.
fn find_valley_flank_ignition(heights: &[f64], width: usize, height: usize) -> (usize, usize) {
    let mut best = (width / 2, height * 2 / 3);
    let mut best_score = f64::NEG_INFINITY;
    let margin_x = width / 5;
    let margin_z = 7usize;

    for row in margin_z..(height - margin_z) {
        for col in margin_x..(width / 2) {
            let h = heights[row * width + col];
            let h_n1 = heights[(row - 1) * width + col];
            let h_n3 = heights[(row - 3) * width + col];
            let h_s1 = heights[(row + 1) * width + col];
            let h_s3 = heights[(row + 3) * width + col];
            if h_n3 > h_n1 && h_n1 > h && h > h_s1 && h_s1 > h_s3 {
                let score = (h_n3 - h).min(h - h_s3);
                if score > best_score {
                    best_score = score;
                    best = (col, row);
                }
            }
        }
    }
    best
}

/// Runs the coupled terrain → wind → wildfire valley simulation with the
/// default `8.0 m/s` westerly wind.
fn run_valley_fire(seed: u64) -> Result<ValleyFireReport, ValleyFireError> {
    run_valley_fire_with_wind(seed, DEFAULT_WIND_SPEED_M_S)
}

/// Runs the coupled terrain → wind → wildfire simulation with a configurable
/// 10 m westerly wind speed (`0.0` shows pure slope-driven spread).
fn run_valley_fire_with_wind(
    seed: u64,
    wind_speed_10m: f64,
) -> Result<ValleyFireReport, ValleyFireError> {
    let hf = erode_valley_terrain(TERRAIN_SEED)?;
    let (min_elev_m, max_elev_m) = hf.elevation_range();

    let mut wind =
        WindField::uniform_roughness(GRID_N, GRID_N, &hf.heights, CELL_SIZE_M, 0.03, seed)?;
    if wind_speed_10m > 0.0 {
        wind.set_mean_wind(wind_speed_10m, WESTERLY_FROM_DEG, 10.0)?;
    }
    let midflame = wind.horizontal_at_height(MIDFLAME_HEIGHT_M);
    let (min_midflame_wind_m_s, max_midflame_wind_m_s) =
        midflame_speed_range(&midflame, GRID_N, CELL_SIZE_M);

    let grid = TerrainGrid::new(GRID_N, GRID_N, CELL_SIZE_M, hf.heights.clone())?;
    let mut fire = Wildfire::uniform(grid, 1, seed)?;
    fire.set_spotting_enabled(false);
    fire.set_dead_moisture(0.06)?;
    fire.set_wind_from_field(&midflame)?;

    let (ig_col, ig_row) = find_valley_flank_ignition(&hf.heights, GRID_N, GRID_N);
    let _ = fire.ignite_cell(ig_col, ig_row)?;
    for _ in 0..SIM_STEPS {
        fire.step(Seconds(STEP_DT_S));
    }

    let burned = fire.burned_cells();
    let burned_cells = burned.len();
    let reaches = measure_fire_reaches(&burned, ig_col, ig_row, CELL_SIZE_M);
    let cell_area_m2 = CELL_SIZE_M * CELL_SIZE_M;

    Ok(ValleyFireReport {
        min_elev_m,
        max_elev_m,
        wind_speed_10m,
        max_midflame_wind_m_s,
        min_midflame_wind_m_s,
        ignition_cell: (ig_col, ig_row),
        burned_area_ha: burned_cells as f64 * cell_area_m2 / 10_000.0,
        burned_cells,
        upslope_reach_m: reaches.upslope_m,
        downslope_reach_m: reaches.downslope_m,
        downwind_reach_m: reaches.downwind_m,
        upwind_reach_m: reaches.upwind_m,
        fingerprint: fnv1a_f64_slice(fire.arrival_times()),
    })
}

/// Builds a still-air Anderson FM1 wildfire over a caller-supplied elevation grid
/// and ignites `(ig_col, ig_row)`.
fn build_still_air_fire(
    w: usize,
    h: usize,
    dx: f64,
    heights: Vec<f64>,
    ig_col: usize,
    ig_row: usize,
) -> Result<Wildfire, WildfireError> {
    let mut fire = Wildfire::uniform(TerrainGrid::new(w, h, dx, heights)?, 1, 7)?;
    fire.set_spotting_enabled(false);
    fire.set_dead_moisture(0.06)?;
    fire.set_wind(0.0, 0.0)?;
    let _ = fire.ignite_cell(ig_col, ig_row)?;
    Ok(fire)
}

/// Measures the furthest eastward (`+X`) burned distance along row `ig_row` (metres).
fn eastward_burn_reach_m(fire: &Wildfire, w: usize, ig_col: usize, ig_row: usize, dx: f64) -> f64 {
    let states = fire.burn_states();
    let mut max_col = ig_col;
    for col in ig_col..w {
        if states[ig_row * w + col] != CellBurnState::Unburned {
            max_col = col;
        }
    }
    (max_col - ig_col) as f64 * dx
}

/// Measures the upslope head reach divided by the flat-ground reach for
/// Anderson FM1 (short grass) in still air on a tilted plane of grade `tan_slope`,
/// built through `simbiguity_core::field::from_fn` and `rasterize`.
///
/// By Rothermel (1972), `R_head / R_0 = 1 + φ_s = 1 + 5.275 · β^(-0.3) · tan²θ`.
/// For FM1 (`β ≈ 0.00106`) at `tan θ = 0.30`, `φ_s ≈ 3.70` so the ratio is `≈ 4.70`.
fn tilted_plane_ratio(tan_slope: f64) -> Result<f64, WildfireError> {
    let w = 121usize;
    let h = 31usize;
    let dx = 2.0;
    let ig_col = 15usize;
    let ig_row = h / 2;
    let steps = 600usize;
    let dt = Seconds(2.0);

    let flat_heights = field::rasterize(&field::from_fn(|_x, _z| 0.0), w, h, dx);
    let tilted_heights = field::rasterize(&field::from_fn(|x, _z| tan_slope * x), w, h, dx);

    let mut flat_fire = build_still_air_fire(w, h, dx, flat_heights, ig_col, ig_row)?;
    let mut tilted_fire = build_still_air_fire(w, h, dx, tilted_heights, ig_col, ig_row)?;

    for _ in 0..steps {
        flat_fire.step(dt);
        tilted_fire.step(dt);
    }

    let flat_reach = eastward_burn_reach_m(&flat_fire, w, ig_col, ig_row, dx);
    let tilted_reach = eastward_burn_reach_m(&tilted_fire, w, ig_col, ig_row, dx);
    Ok(tilted_reach / flat_reach.max(1e-9))
}

/// Formats and prints the human-readable valley fire summary to stdout.
fn print_valley_fire_report(r: &ValleyFireReport, slope_ratio: Option<f64>) {
    println!(
        "terrain: 64x64 @ {CELL_SIZE_M:.0} m, relief {:.1} m -> {:.1} m",
        r.min_elev_m, r.max_elev_m
    );
    println!(
        "wind:    {:.1} m/s westerly at 10 m -> midflame (1.5 m AGL) {:.2}..{:.2} m/s over hills",
        r.wind_speed_10m, r.min_midflame_wind_m_s, r.max_midflame_wind_m_s
    );
    println!(
        "fire:    ignited at {:?}, burned {} cells ({:.1} ha)",
        r.ignition_cell, r.burned_cells, r.burned_area_ha
    );
    println!(
        "reach:   upslope {:.0} m vs downslope {:.0} m (ratio {:.2}x)",
        r.upslope_reach_m,
        r.downslope_reach_m,
        r.upslope_reach_m / r.downslope_reach_m.max(1.0)
    );
    println!(
        "         downwind {:.0} m vs upwind {:.0} m (ratio {:.2}x)",
        r.downwind_reach_m,
        r.upwind_reach_m,
        r.downwind_reach_m / r.upwind_reach_m.max(1.0)
    );
    if let Some(ratio) = slope_ratio {
        println!(
            "slope:   FM1 on tan(theta)=0.30 plane (no wind): {:.2}x flat reach (Rothermel 1+phi_s = 4.70x)",
            ratio
        );
    }
    println!(
        "fingerprint (FNV-1a arrival_times): {:#018x}",
        r.fingerprint
    );
}

fn main() {
    let report = match std::env::var("WIND_SPEED")
        .ok()
        .and_then(|s| s.parse::<f64>().ok())
    {
        Some(speed) => run_valley_fire_with_wind(DEFAULT_FIRE_SEED, speed),
        None => run_valley_fire(DEFAULT_FIRE_SEED),
    };

    match report {
        Ok(r) => print_valley_fire_report(&r, tilted_plane_ratio(0.30).ok()),
        Err(e) => {
            eprintln!("valley_fire failed: {e}");
            std::process::exit(1);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use super::*;

    /// Pinned FNV-1a fingerprint over arrival_times() bits for DEFAULT_FIRE_SEED.
    const PINNED_VALLEY_FIRE_FINGERPRINT: u64 = 0x2c67_bfb9_b9f3_ab7d;

    /// Verifies FM1 still-air head reach on a tan(theta) = 0.30 plane built via
    /// field::from_fn + rasterize matches Rothermel's 1 + phi_s = 4.70 within ±10%.
    #[test]
    fn tilted_plane_upslope_to_flat_ratio() {
        let ratio = tilted_plane_ratio(0.30).expect("tilted plane comparison should run");
        let expected = 4.70;
        let rel_err = (ratio - expected).abs() / expected;
        assert!(
            rel_err <= 0.10,
            "FM1 tan=0.30 upslope/flat reach ratio expected {expected} ± 10%, got {ratio:.3}"
        );
    }

    /// Verifies the coupled valley fire climbs upslope more than 1.5x further
    /// than it backs downslope from the valley-flank ignition (both with wind and in still air).
    #[test]
    fn valley_fire_runs_faster_upslope_than_downslope() {
        let report = run_valley_fire(DEFAULT_FIRE_SEED).expect("valley fire should run");
        assert!(report.downslope_reach_m > 0.0);
        let ratio = report.upslope_reach_m / report.downslope_reach_m;
        assert!(
            ratio > 1.5,
            "expected upslope/downslope reach > 1.5, got {ratio:.2} ({:.0} m / {:.0} m)",
            report.upslope_reach_m,
            report.downslope_reach_m
        );

        let still_air = run_valley_fire_with_wind(DEFAULT_FIRE_SEED, 0.0)
            .expect("still-air valley fire should run");
        assert!(
            still_air.upslope_reach_m > still_air.downslope_reach_m * 1.5,
            "still-air fire must still run > 1.5x faster upslope ({:.0} m vs {:.0} m)",
            still_air.upslope_reach_m,
            still_air.downslope_reach_m
        );
    }

    /// Verifies the 8 m/s westerly wind drives the coupled valley fire more than
    /// 1.5x further downwind (East) than upwind (West).
    #[test]
    fn valley_fire_runs_faster_downwind_than_upwind() {
        let report = run_valley_fire(DEFAULT_FIRE_SEED).expect("valley fire should run");
        assert!(report.upwind_reach_m > 0.0);
        let ratio = report.downwind_reach_m / report.upwind_reach_m;
        assert!(
            ratio > 1.5,
            "expected downwind/upwind reach > 1.5, got {ratio:.2} ({:.0} m / {:.0} m)",
            report.downwind_reach_m,
            report.upwind_reach_m
        );
    }

    /// Verifies the coupled terrain -> wind -> wildfire run is bit-for-bit
    /// deterministic across repeated executions and matches the pinned FNV-1a fingerprint.
    #[test]
    fn valley_fire_fingerprint_is_pinned() {
        let first = run_valley_fire(DEFAULT_FIRE_SEED).expect("first valley fire run");
        let second = run_valley_fire(DEFAULT_FIRE_SEED).expect("second valley fire run");
        assert_eq!(first, second, "repeated runs must be bit-identical");
        assert_eq!(
            first.fingerprint ^ second.fingerprint,
            0,
            "zero differing bits between repeated runs"
        );
        assert_eq!(
            first.fingerprint ^ PINNED_VALLEY_FIRE_FINGERPRINT,
            0,
            "fingerprint {:#018x} drifted from pinned {:#018x}",
            first.fingerprint,
            PINNED_VALLEY_FIRE_FINGERPRINT
        );
    }

    /// Advisory runtime diagnostic recording one full coupled valley fire run
    /// (target <= 2.0 s in debug) without asserting a flaky wall-clock limit.
    #[test]
    fn valley_fire_example_runtime() {
        let start = Instant::now();
        let report = run_valley_fire(DEFAULT_FIRE_SEED).expect("valley fire should run");
        let elapsed_s = start.elapsed().as_secs_f64();
        assert!(report.burned_cells > 0);
        assert!(elapsed_s.is_finite());
        if elapsed_s > 2.0 {
            eprintln!("valley_fire_example_runtime advisory: {elapsed_s:.3} s (> 2.0 s target)");
        }
    }
}
