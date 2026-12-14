//! Dielectric Breakdown Model (DBM) for branching lightning bolts and Lichtenberg figures.
//!
//! Implements Niemeyer, Pietronero & Wiesmann (1984): at each growth step, the
//! electric potential obeys Laplace's equation (`∇²φ = 0`) with the growing
//! discharge held at `φ = 0` and grounded targets / outer electrodes at `φ = 1`.
//! A candidate dielectric cell adjacent to the discharge breaks down with
//! probability proportional to `|E|^η`, where the exponent `η` controls
//! morphology:
//!
//! - `η = 0`: compact Eden-like clusters (`D ≈ 1.95` in 2D)
//! - `η = 1`: DLA-like fractal Lichtenberg figures (`D ≈ 1.71–1.75` in 2D)
//! - `η = 2–4`: slender, sparse lightning leaders with strong downward attraction

mod config;
mod growth;
mod helpers;

use alloc::vec;
use alloc::vec::Vec;

use simbiguity_core::{Rng, Seconds, Simulation, Snapshot};
use simbiguity_math::{float, Vec3};

use crate::error::LightningError;
use crate::laplace::{LaplaceGrid2d, LaplaceGrid3d};

pub use config::{BranchSegment, GridConfig, GridKind, LightningInput, LightningState};
use helpers::{
    enqueue_neighbours, flat_idx, init_radial_guess_2d, CELL_CLOUD, CELL_DISCHARGE, CELL_EMPTY,
    CELL_TARGET,
};

#[derive(Debug, Clone)]
pub(super) enum SolverStorage {
    TwoD(LaplaceGrid2d),
    ThreeD(LaplaceGrid3d),
}

/// Exact savable snapshot of a [`Discharge`], including its PCG32 RNG state.
#[derive(Debug, Clone)]
pub struct LightningSnapshot {
    discharge: Discharge,
}

/// Dielectric Breakdown Model discharge engine implementing [`Simulation`] and [`Snapshot`].
#[derive(Debug, Clone)]
pub struct Discharge {
    pub(super) config: GridConfig,
    pub(super) solver: SolverStorage,
    pub(super) cell_kind: Vec<u8>,
    /// Segment index that created each discharge cell (`usize::MAX` for initial seeds / non-discharge).
    pub(super) cell_segment: Vec<usize>,
    /// Number of orthogonal discharge neighbours touching each cell (for O(1) NPW bond weighting).
    pub(super) bond_count: Vec<u8>,
    pub(super) in_candidates: Vec<u8>,
    pub(super) candidates: Vec<usize>,
    /// Cached `|E|^η` weights buffer to avoid per-step allocation.
    pub(super) weight_scratch: Vec<f64>,
    pub(super) rng: Rng,
    pub(super) state: LightningState,
    /// Number of stepped-leader cells grown per simulated second during `Simulation::step`.
    steps_per_second: f64,
    step_accumulator: f64,
    pending_grow_until_contact: bool,
    pending_extra_steps: usize,
    /// Number of steps between global multigrid V-cycle refreshes (2D).
    pub(super) mg_refresh_interval: usize,
    /// Local red-black SOR box half-width around each newly added cell.
    pub(super) local_box_radius: usize,
    /// Active discharge bounding box for fast corridor relaxation on large 2D domains.
    pub(super) active_min_x: usize,
    pub(super) active_max_x: usize,
    pub(super) active_min_y: usize,
    pub(super) active_max_y: usize,
}

fn mark_electrode_cells(
    cells: &[[usize; 3]],
    kind: u8,
    potential: f64,
    dims: (usize, usize, usize),
    cell_kind: &mut [u8],
    solver: &mut SolverStorage,
) -> Result<(), LightningError> {
    let (width, height, depth) = dims;
    for &[x, y, z] in cells {
        if x >= width || y >= height || z >= depth {
            return Err(LightningError::CellOutOfBounds { x, y, z });
        }
        cell_kind[flat_idx(x, y, z, width, height)] = kind;
        match solver {
            SolverStorage::TwoD(g) => g.set_fixed(x, y, potential)?,
            SolverStorage::ThreeD(g) => g.set_fixed(x, y, z, potential)?,
        }
    }
    Ok(())
}

fn warm_start_solver(solver: &mut SolverStorage, grid: &GridConfig) {
    match solver {
        SolverStorage::TwoD(g) => {
            if grid.radial {
                init_radial_guess_2d(g, &grid.seed_cells[0]);
                for _ in 0..8 {
                    g.multigrid_v_cycle();
                }
            } else {
                g.init_vertical_ramp(1.0, 0.0);
                for _ in 0..6 {
                    g.multigrid_v_cycle();
                }
            }
        }
        SolverStorage::ThreeD(g) => {
            g.init_vertical_ramp(1.0, 0.0);
            let omega = g.optimal_sor_omega();
            for _ in 0..40 {
                g.red_black_sor_sweep(omega);
            }
        }
    }
}

impl Discharge {
    /// Creates a new dielectric breakdown simulation on `grid` with exponent `eta` and RNG `seed`.
    pub fn new(grid: GridConfig, eta: f64, seed: u64) -> Result<Self, LightningError> {
        if !eta.is_finite() || eta < 0.0 {
            return Err(LightningError::InvalidEta { eta });
        }
        if !grid.cell_size.is_finite() || grid.cell_size <= 0.0 {
            return Err(LightningError::InvalidCellSize {
                cell_size: grid.cell_size,
            });
        }
        if grid.seed_cells.is_empty() {
            return Err(LightningError::NoSeedCells);
        }
        if grid.target_cells.is_empty() {
            return Err(LightningError::NoTargetCells);
        }

        let dims @ (width, height, depth) = grid.dimensions();
        let mut solver = match grid.kind {
            GridKind::Grid2d { width, height } => {
                SolverStorage::TwoD(LaplaceGrid2d::new(width, height)?)
            }
            GridKind::Grid3d {
                width,
                height,
                depth,
            } => SolverStorage::ThreeD(LaplaceGrid3d::new(width, height, depth)?),
        };

        let len = width * height * depth;
        let mut cell_kind = vec![CELL_EMPTY; len];
        let cell_segment = vec![usize::MAX; len];
        let mut bond_count = vec![0u8; len];
        let mut in_candidates = vec![0u8; len];
        let mut candidates = Vec::new();

        mark_electrode_cells(
            &grid.target_cells,
            CELL_TARGET,
            1.0,
            dims,
            &mut cell_kind,
            &mut solver,
        )?;
        mark_electrode_cells(
            &grid.cloud_cells,
            CELL_CLOUD,
            0.0,
            dims,
            &mut cell_kind,
            &mut solver,
        )?;
        mark_electrode_cells(
            &grid.seed_cells,
            CELL_DISCHARGE,
            0.0,
            dims,
            &mut cell_kind,
            &mut solver,
        )?;
        warm_start_solver(&mut solver, &grid);

        let mut active_min_x = width.saturating_sub(1);
        let mut active_max_x = 0usize;
        let mut active_min_y = height.saturating_sub(1);
        let mut active_max_y = 0usize;
        for &[sx, sy, sz] in &grid.seed_cells {
            active_min_x = active_min_x.min(sx);
            active_max_x = active_max_x.max(sx);
            active_min_y = active_min_y.min(sy);
            active_max_y = active_max_y.max(sy);
            enqueue_neighbours(
                sx,
                sy,
                sz,
                width,
                height,
                depth,
                &cell_kind,
                &mut bond_count,
                &mut in_candidates,
                &mut candidates,
            );
        }

        let is_large = len >= 20_000;
        let mg_refresh_interval = if grid.radial {
            4
        } else if is_large {
            320
        } else {
            10
        };
        let local_box_radius = if grid.radial {
            14
        } else if is_large {
            5
        } else {
            10
        };

        let state = LightningState {
            time: 0.0,
            steps_grown: 0,
            eta,
            contacted: false,
            strike_point: None,
            strike_cell: None,
            segments: Vec::new(),
            width,
            height,
            depth,
            cell_size: grid.cell_size,
        };

        Ok(Self {
            config: grid,
            solver,
            cell_kind,
            cell_segment,
            bond_count,
            in_candidates,
            candidates,
            weight_scratch: Vec::new(),
            rng: Rng::new(seed),
            state,
            steps_per_second: 120.0,
            step_accumulator: 0.0,
            pending_grow_until_contact: false,
            pending_extra_steps: 0,
            mg_refresh_interval,
            local_box_radius,
            active_min_x,
            active_max_x,
            active_min_y,
            active_max_y,
        })
    }

    /// Configures how many leader steps advance per simulated second in [`Simulation::step`].
    pub fn set_steps_per_second(&mut self, steps_per_second: f64) {
        if steps_per_second.is_finite() && steps_per_second > 0.0 {
            self.steps_per_second = steps_per_second;
        }
    }

    /// Returns the current branching exponent `η`.
    #[inline]
    pub fn eta(&self) -> f64 {
        self.state.eta
    }

    /// Updates the branching exponent `η`.
    pub fn set_eta(&mut self, eta: f64) -> Result<(), LightningError> {
        if !eta.is_finite() || eta < 0.0 {
            return Err(LightningError::InvalidEta { eta });
        }
        self.state.eta = eta;
        Ok(())
    }

    /// Returns `true` once the discharge has made electrical contact with a target cell.
    #[inline]
    pub fn is_contacted(&self) -> bool {
        self.state.contacted
    }

    /// Returns the world-space strike point in metres once contact has occurred.
    #[inline]
    pub fn strike_point(&self) -> Option<Vec3> {
        self.state.strike_point
    }

    /// Returns all branch segments generated so far.
    #[inline]
    pub fn segments(&self) -> &[BranchSegment] {
        &self.state.segments
    }

    /// Returns the raw Laplace potential slice for zero-copy visual inspection or WASM views.
    #[inline]
    pub fn potentials(&self) -> &[f64] {
        match &self.solver {
            SolverStorage::TwoD(g) => g.potentials(),
            SolverStorage::ThreeD(g) => g.potentials(),
        }
    }

    /// Cheap point query: interpolated electrostatic potential `φ ∈ [0, 1]` at world position `pos`.
    pub fn potential_at(&self, pos: Vec3) -> f64 {
        match &self.solver {
            SolverStorage::TwoD(g) => g.sample_potential(pos.x, pos.y, self.state.cell_size),
            SolverStorage::ThreeD(g) => g.sample_potential(pos, self.state.cell_size),
        }
    }

    /// Cheap point query: electric field vector `E = -∇φ` at world position `pos`.
    pub fn field_at(&self, pos: Vec3) -> Vec3 {
        let inv = 1.0 / self.state.cell_size;
        let x = (float::round(pos.x * inv).max(0.0) as usize).min(self.state.width - 1);
        let y = (float::round(pos.y * inv).max(0.0) as usize).min(self.state.height - 1);
        match &self.solver {
            SolverStorage::TwoD(g) => {
                let e = g.field_at_cell(x, y, self.state.cell_size);
                Vec3::new(e.x, e.y, 0.0)
            }
            SolverStorage::ThreeD(g) => {
                let z = (float::round(pos.z * inv).max(0.0) as usize).min(self.state.depth - 1);
                g.field_at_cell(x, y, z, self.state.cell_size)
            }
        }
    }

    /// Returns `true` if cell `(x, y, z)` belongs to the discharge channel.
    #[inline]
    pub fn is_discharge_cell(&self, x: usize, y: usize, z: usize) -> bool {
        if x >= self.state.width || y >= self.state.height || z >= self.state.depth {
            return false;
        }
        self.cell_kind[flat_idx(x, y, z, self.state.width, self.state.height)] == CELL_DISCHARGE
    }

    /// Collects all occupied 2D discharge cells `[x, y]` (for box-counting fractal analysis).
    pub fn discharge_cells_2d(&self) -> Vec<[usize; 2]> {
        let w = self.state.width;
        let h = self.state.height;
        let mut out = Vec::with_capacity(self.state.segments.len() + self.config.seed_cells.len());
        for y in 0..h {
            let row = y * w;
            for x in 0..w {
                if self.cell_kind[row + x] == CELL_DISCHARGE {
                    out.push([x, y]);
                }
            }
        }
        out
    }

    /// Collects all occupied 3D discharge cells `[x, y, z]`.
    pub fn discharge_cells_3d(&self) -> Vec<[usize; 3]> {
        let w = self.state.width;
        let h = self.state.height;
        let d = self.state.depth;
        let mut out = Vec::with_capacity(self.state.segments.len() + self.config.seed_cells.len());
        for z in 0..d {
            for y in 0..h {
                for x in 0..w {
                    if self.cell_kind[flat_idx(x, y, z, w, h)] == CELL_DISCHARGE {
                        out.push([x, y, z]);
                    }
                }
            }
        }
        out
    }
}

impl Simulation for Discharge {
    type State = LightningState;
    type Input = LightningInput;

    fn step(&mut self, dt: Seconds) {
        let dt_s = dt.get();
        if !dt_s.is_finite() || dt_s < 0.0 {
            return;
        }
        self.state.time += dt_s;

        if self.pending_grow_until_contact {
            self.pending_grow_until_contact = false;
            self.pending_extra_steps = 0;
            self.grow_until_contact();
            return;
        }

        if self.pending_extra_steps > 0 {
            let n = self.pending_extra_steps;
            self.pending_extra_steps = 0;
            self.grow_steps(n);
        }

        if !self.state.contacted && dt_s > 0.0 {
            self.step_accumulator += dt_s * self.steps_per_second;
            let whole = float::floor(self.step_accumulator) as usize;
            if whole > 0 {
                self.step_accumulator -= whole as f64;
                self.grow_steps(whole);
            }
        }
    }

    fn apply(&mut self, input: Self::Input) {
        match input {
            LightningInput::SetEta(eta) => {
                let _ = self.set_eta(eta);
            }
            LightningInput::GrowSteps(n) => {
                self.pending_extra_steps = self.pending_extra_steps.saturating_add(n);
            }
            LightningInput::GrowUntilContact => {
                self.pending_grow_until_contact = true;
            }
            LightningInput::ResetWithSeed(seed) => {
                if let Ok(fresh) = Discharge::new(self.config.clone(), self.state.eta, seed) {
                    let rate = self.steps_per_second;
                    *self = fresh;
                    self.steps_per_second = rate;
                }
            }
        }
    }

    fn state(&self) -> &Self::State {
        &self.state
    }
}

impl Snapshot for Discharge {
    type Snapshot = LightningSnapshot;

    fn snapshot(&self) -> Self::Snapshot {
        LightningSnapshot {
            discharge: self.clone(),
        }
    }

    fn restore(&mut self, snapshot: &Self::Snapshot) {
        *self = snapshot.discharge.clone();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fractal::box_counting_dimension_2d;
    use simbiguity_core::{FixedClock, Lockstep, Seconds};

    /// Verifies that 2D radial DBM at eta = 1 produces a DLA-like fractal dimension near 1.75 +/- 0.08.
    #[test]
    fn dbm_eta_one_fractal_dimension() {
        let size = 161usize;
        let center = (size / 2) as isize;
        // Measure box-counting D inside the inscribed 72x72 interior core square
        // (corners at r ≈ 51 <= 0.64 R), eliminating both the outer growth halo
        // (Niemeyer, Pietronero & Wiesmann 1984) and circular-rim box-clipping bias.
        let half = 36isize;
        let mut dims = Vec::new();
        let mut diag = Vec::new();
        for seed in [7u64, 19, 42, 101] {
            let cfg = GridConfig::radial_2d(size, 1.0);
            let mut d = Discharge::new(cfg, 1.0, seed).expect("radial η=1 discharge");
            d.grow_until_contact();
            let core_cells: Vec<[usize; 2]> = d
                .discharge_cells_2d()
                .into_iter()
                .filter(|&[x, y]| {
                    let dx = x as isize - center;
                    let dy = y as isize - center;
                    dx >= -half && dx < half && dy >= -half && dy < half
                })
                .collect();
            let fit = box_counting_dimension_2d(&core_cells).expect("box counting");
            dims.push(fit.dimension);
            diag.push((
                core_cells.len(),
                fit.dimension,
                fit.box_sizes,
                fit.box_counts,
            ));
        }
        let mean_d = dims.iter().sum::<f64>() / dims.len() as f64;
        assert!(
            (mean_d - 1.75).abs() <= 0.08,
            "expected η=1 DBM fractal dimension 1.75 ± 0.08, got mean={mean_d:.3} (diag={diag:?})"
        );
    }

    /// Verifies that 2D radial DBM at eta = 0 produces a compact Eden-like cluster with D near 1.95 +/- 0.05.
    #[test]
    fn eta_zero_is_compact() {
        let cfg = GridConfig::radial_2d(193, 1.0);
        let mut d = Discharge::new(cfg, 0.0, 13).expect("radial η=0 discharge");
        d.grow_steps(14_000);
        let cells = d.discharge_cells_2d();
        let fit = box_counting_dimension_2d(&cells).expect("box counting");
        assert!(
            (fit.dimension - 1.95).abs() <= 0.05,
            "expected η=0 Eden compact cluster dimension 1.95 ± 0.05, got {:.3} (boxes={:?}, counts={:?})",
            fit.dimension,
            fit.box_sizes,
            fit.box_counts
        );
    }

    /// Verifies that identical grid config and seed produce bit-identical segments and potentials.
    #[test]
    fn lightning_deterministic() {
        let cfg_a = GridConfig::cloud_to_ground_2d(64, 64, 1.5);
        let cfg_b = GridConfig::cloud_to_ground_2d(64, 64, 1.5);
        let mut a = Discharge::new(cfg_a, 2.0, 12345).expect("discharge a");
        let mut b = Discharge::new(cfg_b, 2.0, 12345).expect("discharge b");

        let strike_a = a.grow_until_contact();
        let strike_b = b.grow_until_contact();
        assert_eq!(strike_a, strike_b);
        let seg_diffs = a
            .segments()
            .iter()
            .zip(b.segments().iter())
            .filter(|(sa, sb)| sa != sb)
            .count();
        assert_eq!(seg_diffs, 0);
        assert_eq!(a.segments().len(), b.segments().len());
        let max_phi_diff = a
            .potentials()
            .iter()
            .zip(b.potentials().iter())
            .map(|(pa, pb)| (pa - pb).abs())
            .fold(0.0_f64, f64::max);
        assert_eq!(max_phi_diff, 0.0);
    }

    /// Verifies Simulation, bit-exact Snapshot save/restore, and Lockstep determinism.
    #[test]
    fn simulation_snapshot_and_lockstep_bit_exact() {
        let cfg = GridConfig::cloud_to_ground_2d(48, 48, 1.0);
        let mut sim = Discharge::new(cfg.clone(), 2.0, 99).expect("discharge");
        sim.set_steps_per_second(600.0);
        sim.step(Seconds::from_hz(60.0));
        let snap = sim.snapshot();
        let after_first = sim.state().clone();

        sim.apply(LightningInput::GrowSteps(25));
        sim.step(Seconds::from_hz(60.0));
        assert!(sim.state().steps_grown > after_first.steps_grown);

        sim.restore(&snap);
        assert_eq!(sim.state(), &after_first);

        // Lockstep stepping alongside a second identical instance stays bit-exact.
        let mut lock_a = Discharge::new(cfg.clone(), 2.0, 77).expect("lock a");
        let mut lock_b = Discharge::new(cfg, 2.0, 77).expect("lock b");
        let mut ls = Lockstep::new(FixedClock::new(Seconds::from_hz(60.0)));
        ls.advance(Seconds(0.25), &mut [&mut lock_a, &mut lock_b]);
        assert_eq!(lock_a.segments(), lock_b.segments());
    }

    /// Verifies 3D cloud-to-ground DBM growth and cheap potential/field point queries.
    #[test]
    fn discharge_3d_grows_and_queries_field() {
        let cfg = GridConfig::cloud_to_ground_3d(13, 15, 13, 1.0);
        let mut d = Discharge::new(cfg, 2.0, 55).expect("3d discharge");
        let strike = d.grow_until_contact();
        assert!(strike.is_some());
        assert!(d.is_contacted());
        assert!(!d.discharge_cells_3d().is_empty());
        let phi = d.potential_at(Vec3::new(6.0, 7.0, 6.0));
        assert!((0.0..=1.0).contains(&phi));
        let e = d.field_at(Vec3::new(6.0, 7.0, 6.0));
        assert!(e.x.is_finite() && e.y.is_finite() && e.z.is_finite());
    }

    /// Verifies input validation errors and full-current return-stroke weighting on the main channel.
    #[test]
    fn discharge_validation_and_main_channel_weights() {
        let cfg = GridConfig::cloud_to_ground_2d(32, 32, 1.0);
        assert_eq!(
            Discharge::new(cfg.clone(), -0.5, 1).unwrap_err(),
            LightningError::InvalidEta { eta: -0.5 }
        );
        let mut no_seed = cfg.clone();
        no_seed.seed_cells.clear();
        assert_eq!(
            Discharge::new(no_seed, 1.0, 1).unwrap_err(),
            LightningError::NoSeedCells
        );
        let mut no_target = cfg.clone();
        no_target.target_cells.clear();
        assert_eq!(
            Discharge::new(no_target, 1.0, 1).unwrap_err(),
            LightningError::NoTargetCells
        );

        let mut d = Discharge::new(cfg, 1.5, 7).expect("discharge");
        d.grow_until_contact();
        assert!(d
            .segments()
            .iter()
            .any(|s| s.is_main_channel && (s.current - 1.0).abs() < 1e-12));
    }

    /// Exercises GridConfig electrode builders, single-step growth, eta mutation, and cell occupancy queries.
    #[test]
    fn grid_config_builders_and_single_step_growth() {
        let mut cfg = GridConfig::cloud_to_ground_2d(24, 24, 1.0).with_seeds(vec![[12, 23, 0]]);
        cfg.add_grounded_column_2d(6, 5);
        cfg.add_grounded_rect_2d(14, 16, 4);
        let terrain = vec![1.0; 24];
        cfg.add_terrain_2d(&terrain).expect("valid terrain");
        assert_eq!(
            cfg.add_terrain_2d(&[1.0; 3]).unwrap_err(),
            LightningError::TerrainLengthMismatch {
                expected: 24,
                actual: 3
            }
        );

        let mut d = Discharge::new(cfg, 1.5, 42).expect("discharge");
        assert!(d.is_discharge_cell(12, 23, 0));
        assert!(!d.is_discharge_cell(12, 12, 0));
        d.set_eta(2.5).expect("valid eta");
        assert!((d.eta() - 2.5).abs() < 1e-12);
        assert_eq!(
            d.set_eta(-1.0).unwrap_err(),
            LightningError::InvalidEta { eta: -1.0 }
        );
        assert!(d.grow_step());
        d.recompute_current_weights();
        assert_eq!(d.segments().len(), 1);
        assert!(d.segments()[0].current > 0.0);
    }
}
