//! Root architecture and soil water uptake in the style of ArchiSimple
//! (Pagès et al. 2014) with Feddes-style water-stress reduction near
//! permanent wilting (`−1.5 MPa`).
//!
//! Root tips behave as deterministic agents that elongate, bend downward under
//! gravitropism, steer along soil-moisture gradients (hydrotropism), branch at
//! regular inter-branch spacing per root order, and senesce after their
//! order-specific lifespan.
//!
//! Soil moisture is plain data ([`SoilGrid`]): a 3D grid of volumetric water
//! content (`θ`) and matric water potential (`ψ`, MPa) passed by slice. This
//! module has no dependency on `simbiguity-moisture`; callers can feed any
//! Richards solver's grid in and hand the returned per-cell water-uptake sink
//! back to it.

mod growth;
mod retention;
mod soil;
mod uptake;

use alloc::vec;
use alloc::vec::Vec;

use simbiguity_core::{Rng, Seconds, Simulation, Snapshot};
use simbiguity_math::{float, Vec3};

use crate::error::PlantError;
use crate::species::Species;
use crate::types::BranchSegment;

pub use growth::MAX_ROOT_SEGMENTS;
pub use retention::{feddes_alpha, SoilRetention, PERMANENT_WILTING_MPA};
pub use soil::SoilGrid;

use growth::{advance_tips_substep, apply_pipe_radii, RootTip};
use retention::clamp_f64;

/// Input commands accepted by [`RootSystem`] via [`simbiguity_core::Simulation::apply`].
#[derive(Debug, Clone, PartialEq)]
pub enum RootInput {
    /// Replaces the internal soil grid used when stepped through [`Simulation::step`].
    SetSoil(SoilGrid),
    /// Sets the daily transpiration water demand (`m³/day`) for [`Simulation::step`].
    SetDemand(f64),
    /// Waters the internal soil grid within a sphere around `center`.
    AddWater {
        /// Sphere centre in metres.
        center: Vec3,
        /// Wetted sphere radius in metres.
        radius_m: f64,
        /// Liquid water volume added, cubic metres.
        volume_m3: f64,
    },
    /// Immediately advances root growth and uptake by `days` using the internal soil grid.
    GrowDays(f64),
}

/// Read-only summary of a [`RootSystem`] exposed by [`simbiguity_core::Simulation::state`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RootState {
    /// Elapsed root-system age in days.
    pub age_days: f64,
    /// Total length of all root segments, metres.
    pub total_length_m: f64,
    /// Total length of order-0 taproot segments, metres.
    pub taproot_length_m: f64,
    /// Maximum vertical depth below the collar (`origin.y − min_y`), metres.
    pub max_depth_m: f64,
    /// Number of root segments.
    pub segment_count: usize,
    /// Number of currently active (elongating) root tips.
    pub active_tip_count: usize,
    /// Length-weighted 3D centroid of all root segments, metres.
    pub centroid: Vec3,
    /// Water volume extracted during the latest uptake evaluation, cubic metres.
    pub last_uptake_m3: f64,
    /// Transpiration demand requested during the latest uptake evaluation, cubic metres.
    pub last_demand_m3: f64,
    /// Water-stress / wilting fraction `∈ [0, 1]` (`0` = fully met, `1` = wilted).
    pub wilting_fraction: f64,
}

/// Bit-exact save/restore snapshot of a [`RootSystem`] for [`simbiguity_core::Snapshot`].
#[derive(Debug, Clone, PartialEq)]
pub struct RootSnapshot {
    species: Species,
    origin: Vec3,
    seed: u64,
    rng: Rng,
    age_days: f64,
    tips: Vec<RootTip>,
    segments: Vec<BranchSegment>,
    soil: Option<SoilGrid>,
    demand_m3_per_day: f64,
    last_uptake_m3: f64,
    last_demand_m3: f64,
    wilting_fraction: f64,
}

/// Deterministic ArchiSimple-style root architecture and Feddes water-uptake
/// simulation for a single plant.
#[derive(Debug, Clone)]
pub struct RootSystem {
    species: Species,
    origin: Vec3,
    seed: u64,
    rng: Rng,
    age_days: f64,
    tips: Vec<RootTip>,
    segments: Vec<BranchSegment>,
    soil: Option<SoilGrid>,
    demand_m3_per_day: f64,
    last_uptake_m3: f64,
    last_demand_m3: f64,
    wilting_fraction: f64,
    state_cache: RootState,
}

impl RootSystem {
    /// Creates a newly germinated [`RootSystem`] rooted at the origin `(0, 0, 0)`
    /// for `species` and deterministic `seed`.
    pub fn new(species: Species, seed: u64) -> Result<RootSystem, PlantError> {
        Self::new_at(species, Vec3::ZERO, seed)
    }

    /// Creates a newly germinated [`RootSystem`] rooted at `origin` (metres)
    /// for `species` and deterministic `seed`.
    pub fn new_at(species: Species, origin: Vec3, seed: u64) -> Result<RootSystem, PlantError> {
        species.validate()?;
        if !origin.is_finite() {
            return Err(PlantError::InvalidParameter("root origin must be finite"));
        }
        let mut rng = Rng::new(seed);
        let init_az = rng.next_f64() * core::f64::consts::TAU;
        let first_side = if rng.next_f64() < 0.5 { -1.0 } else { 1.0 };
        let taproot = RootTip {
            parent_segment: None,
            position: origin,
            direction: Vec3::new(0.0, -1.0, 0.0),
            order: 0,
            age_days: 0.0,
            total_axis_length: 0.0,
            distance_since_branch: 0.0,
            branch_azimuth: init_az,
            branch_side: first_side,
            alive: true,
        };
        let demand = species.roots.base_transpiration_m3_per_day;
        let state_cache = RootState {
            age_days: 0.0,
            total_length_m: 0.0,
            taproot_length_m: 0.0,
            max_depth_m: 0.0,
            segment_count: 0,
            active_tip_count: 1,
            centroid: origin,
            last_uptake_m3: 0.0,
            last_demand_m3: 0.0,
            wilting_fraction: 0.0,
        };
        Ok(RootSystem {
            species,
            origin,
            seed,
            rng,
            age_days: 0.0,
            tips: vec![taproot],
            segments: Vec::new(),
            soil: None,
            demand_m3_per_day: demand,
            last_uptake_m3: 0.0,
            last_demand_m3: 0.0,
            wilting_fraction: 0.0,
            state_cache,
        })
    }

    /// Species parameters governing this root system.
    pub fn species(&self) -> &Species {
        &self.species
    }

    /// Root collar origin in world coordinates, metres.
    pub fn origin(&self) -> Vec3 {
        self.origin
    }

    /// Seed used to initialize this root system.
    pub fn seed(&self) -> u64 {
        self.seed
    }

    /// Elapsed simulated age in days.
    pub fn age_days(&self) -> f64 {
        self.age_days
    }

    /// All grown root segments in topological order (parents before children),
    /// reusing [`BranchSegment`] with pipe-model tapered radii.
    pub fn segments(&self) -> &[BranchSegment] {
        &self.segments
    }

    /// Total length of all root segments, metres.
    pub fn total_length(&self) -> f64 {
        self.segments.iter().map(|s| s.start.distance(s.end)).sum()
    }

    /// Total arc length of order-0 taproot segments, metres.
    pub fn taproot_length(&self) -> f64 {
        self.segments
            .iter()
            .filter(|s| s.order == 0)
            .map(|s| s.start.distance(s.end))
            .sum()
    }

    /// Maximum depth reached below `origin.y`, metres.
    pub fn max_depth(&self) -> f64 {
        self.segments
            .iter()
            .map(|s| (self.origin.y - s.end.y).max(0.0))
            .fold(0.0, f64::max)
    }

    /// Number of currently active (elongating) root tips.
    pub fn active_tip_count(&self) -> usize {
        self.tips.iter().filter(|t| t.alive).count()
    }

    /// Positions of currently active root tips, metres.
    pub fn active_tip_positions(&self) -> Vec<Vec3> {
        self.tips
            .iter()
            .filter(|t| t.alive)
            .map(|t| t.position)
            .collect()
    }

    /// Length-weighted 3D centroid of all root segments (or `origin` when empty).
    pub fn root_centroid(&self) -> Vec3 {
        let mut weighted = Vec3::ZERO;
        let mut total = 0.0;
        for s in &self.segments {
            let len = s.start.distance(s.end);
            let mid = (s.start + s.end) * 0.5;
            weighted += mid * len;
            total += len;
        }
        if total > 0.0 {
            weighted * (1.0 / total)
        } else {
            self.origin
        }
    }

    /// Cheap point query: root length density (`m / m³`) inside a sphere of
    /// `radius_m` centred at `pos`, without copying any grid.
    pub fn root_length_density_at(&self, pos: Vec3, radius_m: f64) -> f64 {
        if !(pos.is_finite() && radius_m.is_finite() && radius_m > 0.0) {
            return 0.0;
        }
        let r2 = radius_m * radius_m;
        let mut length_in_sphere = 0.0;
        for s in &self.segments {
            let mid = (s.start + s.end) * 0.5;
            let diff = mid - pos;
            if diff.dot(diff) <= r2 {
                length_in_sphere += s.start.distance(s.end);
            }
        }
        let vol = (4.0 / 3.0) * core::f64::consts::PI * radius_m * radius_m * radius_m;
        length_in_sphere / vol
    }

    /// Cheap point query: Euclidean distance (metres) from `pos` to the nearest
    /// root segment endpoint (or collar `origin` if no segments exist yet).
    pub fn nearest_root_distance(&self, pos: Vec3) -> f64 {
        let d0 = self.origin - pos;
        let mut best_sq = d0.dot(d0);
        for s in &self.segments {
            let ds = s.end - pos;
            let d_sq = ds.dot(ds);
            if d_sq < best_sq {
                best_sq = d_sq;
            }
        }
        float::sqrt(best_sq)
    }

    /// Advances root elongation, gravitropic/hydrotropic bending, lateral
    /// branching, and tip senescence by `dt_days` days in the supplied `soil`.
    pub fn grow(&mut self, dt_days: f64, soil: &SoilGrid) -> Result<(), PlantError> {
        if !(dt_days.is_finite() && dt_days >= 0.0) {
            return Err(PlantError::InvalidParameter(
                "dt_days must be finite and >= 0",
            ));
        }
        if dt_days == 0.0 {
            return Ok(());
        }

        let max_step = 1.0;
        let mut remaining = dt_days;
        while remaining > 1.0e-12 {
            let h = remaining.min(max_step);
            self.age_days += h;
            advance_tips_substep(
                &mut self.tips,
                &mut self.segments,
                &self.species.roots,
                self.origin.y,
                self.age_days,
                h,
                soil,
                &mut self.rng,
            );
            remaining -= h;
        }
        apply_pipe_radii(
            &mut self.segments,
            &self.species.roots,
            self.species.pipe_exponent,
        );
        self.refresh_state_cache();
        Ok(())
    }

    /// Computes per-cell water uptake volumes (`m³`, matching `soil.len()`)
    /// driven by soil-to-root water potential difference with Feddes stress
    /// reduction near permanent wilting (`−1.5 MPa`).
    pub fn uptake(&self, soil: &SoilGrid, demand_m3: f64) -> Vec<f64> {
        let mut out = vec![0.0; soil.len()];
        self.uptake_into(soil, demand_m3, &mut out);
        out
    }

    /// Zero-allocation version of [`Self::uptake`] writing per-cell water
    /// removals (`m³`) into `out` and returning total water extracted (`m³`).
    pub fn uptake_into(&self, soil: &SoilGrid, demand_m3: f64, out: &mut [f64]) -> f64 {
        uptake::compute_uptake_into(&self.segments, &self.species.roots, soil, demand_m3, out)
    }

    /// Computes mean root-zone soil matric potential (`MPa`) weighted by root
    /// segment length (or the potential at `origin` if no segments exist).
    pub fn mean_root_zone_potential(&self, soil: &SoilGrid) -> f64 {
        uptake::mean_root_zone_potential(&self.segments, self.origin, soil)
    }

    /// Returns the most recent wilting fraction `∈ [0, 1]` recorded by
    /// [`Simulation::step`] or [`Self::record_uptake`].
    pub fn wilting_fraction(&self) -> f64 {
        self.wilting_fraction
    }

    /// Records an uptake measurement `(actual_m3, demand_m3)` into [`Self::state`].
    pub fn record_uptake(&mut self, actual_m3: f64, demand_m3: f64) {
        self.last_uptake_m3 = actual_m3.max(0.0);
        self.last_demand_m3 = demand_m3.max(0.0);
        self.wilting_fraction = if demand_m3 > 1.0e-15 {
            clamp_f64(1.0 - actual_m3 / demand_m3, 0.0, 1.0)
        } else {
            0.0
        };
        self.refresh_state_cache();
    }

    fn ensure_soil(&mut self) -> SoilGrid {
        if let Some(soil) = &self.soil {
            soil.clone()
        } else {
            let origin = Vec3::new(
                self.origin.x - 1.2,
                self.origin.y - 1.6,
                self.origin.z - 1.2,
            );
            SoilGrid::uniform_wet(origin, 0.2, 12, 8, 12, 0.34)
                .unwrap_or_else(|_| SoilGrid::fallback_single_cell(origin))
        }
    }

    fn refresh_state_cache(&mut self) {
        self.state_cache = RootState {
            age_days: self.age_days,
            total_length_m: self.total_length(),
            taproot_length_m: self.taproot_length(),
            max_depth_m: self.max_depth(),
            segment_count: self.segments.len(),
            active_tip_count: self.active_tip_count(),
            centroid: self.root_centroid(),
            last_uptake_m3: self.last_uptake_m3,
            last_demand_m3: self.last_demand_m3,
            wilting_fraction: self.wilting_fraction,
        };
    }
}

impl Simulation for RootSystem {
    type State = RootState;
    type Input = RootInput;

    fn state(&self) -> &Self::State {
        &self.state_cache
    }

    /// Advances root growth and water uptake by `dt` seconds where `1.0`
    /// second of simulation time corresponds to `1.0` day of root growth.
    fn step(&mut self, dt: Seconds) {
        if !(dt.0.is_finite() && dt.0 > 0.0) {
            return;
        }
        let mut soil = self.ensure_soil();
        let _ = self.grow(dt.0, &soil);
        let demand = self.demand_m3_per_day * dt.0;
        let sink = self.uptake(&soil, demand);
        let actual: f64 = sink.iter().sum();
        let _ = soil.apply_uptake(&sink);
        self.soil = Some(soil);
        self.record_uptake(actual, demand);
    }

    fn apply(&mut self, input: Self::Input) {
        match input {
            RootInput::SetSoil(soil) => {
                self.soil = Some(soil);
            }
            RootInput::SetDemand(demand) => {
                if demand.is_finite() && demand >= 0.0 {
                    self.demand_m3_per_day = demand;
                }
            }
            RootInput::AddWater {
                center,
                radius_m,
                volume_m3,
            } => {
                let mut soil = self.ensure_soil();
                soil.add_water_sphere(center, radius_m, volume_m3);
                self.soil = Some(soil);
            }
            RootInput::GrowDays(days) => {
                if days.is_finite() && days > 0.0 {
                    self.step(Seconds(days));
                }
            }
        }
    }
}

impl Snapshot for RootSystem {
    type Snapshot = RootSnapshot;

    fn snapshot(&self) -> Self::Snapshot {
        RootSnapshot {
            species: self.species,
            origin: self.origin,
            seed: self.seed,
            rng: self.rng.clone(),
            age_days: self.age_days,
            tips: self.tips.clone(),
            segments: self.segments.clone(),
            soil: self.soil.clone(),
            demand_m3_per_day: self.demand_m3_per_day,
            last_uptake_m3: self.last_uptake_m3,
            last_demand_m3: self.last_demand_m3,
            wilting_fraction: self.wilting_fraction,
        }
    }

    fn restore(&mut self, snap: &Self::Snapshot) {
        self.species = snap.species;
        self.origin = snap.origin;
        self.seed = snap.seed;
        self.rng = snap.rng.clone();
        self.age_days = snap.age_days;
        self.tips = snap.tips.clone();
        self.segments = snap.segments.clone();
        self.soil = snap.soil.clone();
        self.demand_m3_per_day = snap.demand_m3_per_day;
        self.last_uptake_m3 = snap.last_uptake_m3;
        self.last_demand_m3 = snap.last_demand_m3;
        self.wilting_fraction = snap.wilting_fraction;
        self.refresh_state_cache();
    }
}
