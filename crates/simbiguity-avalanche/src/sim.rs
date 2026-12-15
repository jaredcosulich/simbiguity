//! [`AvalancheField`] simulation implementing `simbiguity_core::Simulation`
//! and `Snapshot`, with cheap bilinear point queries, slab release, V-shaped
//! deflection berm placement, and deterministic FNV-1a fingerprinting.

use alloc::vec;

use simbiguity_core::{Rng, Seconds, Simulation, Snapshot};

use crate::error::AvalancheError;
use crate::field_ops::{
    add_berm_on_state, fingerprint_state, mean_active_speed_on_state, refresh_state_diagnostics,
    release_slab_on_state, sample_state_at, trigger_crown_on_state,
};
use crate::powder::{step_powder_cloud, PowderParams, PowderScratch};
use crate::savage_hutter::{
    compute_bed_geometry, max_wave_speed, step_dense_substep, BedGeometry, Boundary, SolverScratch,
};
pub use crate::state::{AvalancheInput, AvalancheSample, AvalancheSnapshot, AvalancheState};
use crate::voellmy::VoellmyParams;

/// Maximum explicit CFL substeps taken per `Simulation::step` call.
const MAX_SUBSTEPS: usize = 16;

/// Target CFL number for positivity-preserving explicit HLL stepping.
const TARGET_CFL: f64 = 0.42;

/// Depth-averaged Voellmy-Salm / Savage-Hutter granular avalanche and coupled
/// powder-snow cloud simulation on a 2D terrain grid.
#[derive(Debug, Clone)]
pub struct AvalancheField {
    state: AvalancheState,
    geom: BedGeometry,
    rng: Rng,
    scratch: SolverScratch,
    powder_scratch: PowderScratch,
}

impl AvalancheField {
    /// Creates a new avalanche field over `bed` (`width * height` elevations in
    /// metres) with cell spacing `cell_size` (m), parameters `params`, and
    /// deterministic RNG `seed`.
    pub fn new(
        width: usize,
        height: usize,
        bed: &[f64],
        cell_size: f64,
        params: VoellmyParams,
        seed: u64,
    ) -> Result<Self, AvalancheError> {
        if width < 2 || height < 2 {
            return Err(AvalancheError::InvalidGridSize { width, height });
        }
        if !cell_size.is_finite() || cell_size <= 0.0 {
            return Err(AvalancheError::InvalidCellSize(cell_size));
        }
        params.validate()?;
        let expected = width * height;
        if bed.len() != expected {
            return Err(AvalancheError::BufferLengthMismatch {
                expected,
                actual: bed.len(),
            });
        }
        for &b in bed {
            if !b.is_finite() {
                return Err(AvalancheError::InvalidParameter {
                    name: "bed",
                    value: b,
                });
            }
        }

        let geom = compute_bed_geometry(bed, width, height, cell_size);
        let state = AvalancheState {
            width,
            height,
            cell_size,
            elapsed_s: 0.0,
            params,
            powder_params: PowderParams::default(),
            boundary: Boundary::Closed,
            bed: bed.to_vec(),
            initial_bed: bed.to_vec(),
            depth: vec![0.0; expected],
            qx: vec![0.0; expected],
            qz: vec![0.0; expected],
            snowpack: vec![0.0; expected],
            initial_snowpack: vec![0.0; expected],
            powder_density: vec![0.0; expected],
            powder_height: vec![0.0; expected],
            powder_vx: vec![0.0; expected],
            powder_vz: vec![0.0; expected],
            peak_speed_mps: 0.0,
            peak_impact_pa: 0.0,
            total_volume_m3: 0.0,
            initial_volume_m3: 0.0,
            entrained_volume_m3: 0.0,
            front_x_m: 0.0,
            is_arrested: true,
        };

        Ok(Self {
            state,
            geom,
            rng: Rng::new(seed),
            scratch: SolverScratch::new(width, height),
            powder_scratch: PowderScratch::new(expected),
        })
    }

    /// Sets the domain boundary condition (`Closed`, `Open`, or `PeriodicX`).
    pub fn set_boundary(&mut self, boundary: Boundary) {
        self.state.boundary = boundary;
    }

    /// Updates Voellmy-Salm / Savage-Hutter parameters after validation.
    pub fn set_params(&mut self, params: VoellmyParams) -> Result<(), AvalancheError> {
        params.validate()?;
        self.state.params = params;
        Ok(())
    }

    /// Sets the initial mobile flow depth `h` across all cells and zeroes velocity.
    pub fn set_depth(&mut self, depth: &[f64]) -> Result<(), AvalancheError> {
        let expected = self.state.width * self.state.height;
        if depth.len() != expected {
            return Err(AvalancheError::BufferLengthMismatch {
                expected,
                actual: depth.len(),
            });
        }
        for (i, &v) in depth.iter().enumerate() {
            if !v.is_finite() || v < 0.0 {
                return Err(AvalancheError::InvalidParameter {
                    name: "depth",
                    value: v,
                });
            }
            self.state.depth[i] = v;
            self.state.qx[i] = 0.0;
            self.state.qz[i] = 0.0;
        }
        self.refresh_diagnostics();
        self.state.initial_volume_m3 = self.state.total_volume_m3;
        Ok(())
    }

    /// Sets uniform initial velocity `(vx, vz)` on all wet cells.
    pub fn set_uniform_velocity(&mut self, vx: f64, vz: f64) -> Result<(), AvalancheError> {
        if !vx.is_finite() || !vz.is_finite() {
            return Err(AvalancheError::InvalidParameter {
                name: "velocity",
                value: if !vx.is_finite() { vx } else { vz },
            });
        }
        for i in 0..self.state.depth.len() {
            let hi = self.state.depth[i];
            self.state.qx[i] = hi * vx;
            self.state.qz[i] = hi * vz;
        }
        self.refresh_diagnostics();
        Ok(())
    }

    /// Sets the undisturbed basal snowpack thickness field (and records it as
    /// `initial_snowpack` for fracture-crown visualization).
    pub fn set_snowpack(&mut self, snowpack: &[f64]) -> Result<(), AvalancheError> {
        let expected = self.state.width * self.state.height;
        if snowpack.len() != expected {
            return Err(AvalancheError::BufferLengthMismatch {
                expected,
                actual: snowpack.len(),
            });
        }
        for (i, &v) in snowpack.iter().enumerate() {
            if !v.is_finite() || v < 0.0 {
                return Err(AvalancheError::InvalidParameter {
                    name: "snowpack",
                    value: v,
                });
            }
            self.state.snowpack[i] = v;
            self.state.initial_snowpack[i] = v;
        }
        Ok(())
    }

    /// Advances the simulation by `dt` seconds after validating `dt >= 0`.
    pub fn try_step(&mut self, dt: f64) -> Result<(), AvalancheError> {
        if !dt.is_finite() || dt < 0.0 {
            return Err(AvalancheError::InvalidTimestep(dt));
        }
        self.step(Seconds(dt));
        Ok(())
    }

    /// Cheap bilinearly interpolated point query at world coordinates `(x_m, z_m)`.
    pub fn sample_at(&self, x_m: f64, z_m: f64) -> AvalancheSample {
        sample_state_at(&self.state, &self.geom, x_m, z_m)
    }

    /// Returns a bit-exact 64-bit FNV-1a fingerprint over all dynamic fields.
    pub fn fingerprint(&self) -> u64 {
        fingerprint_state(&self.state)
    }

    /// Computes mean flow speed across all cells with `h > 0.05 m`.
    pub fn mean_active_speed(&self) -> f64 {
        mean_active_speed_on_state(&self.state)
    }

    fn clear_flow(&mut self) {
        self.state.depth.fill(0.0);
        self.state.qx.fill(0.0);
        self.state.qz.fill(0.0);
        self.state.powder_density.fill(0.0);
        self.state.powder_height.fill(0.0);
        self.state.powder_vx.fill(0.0);
        self.state.powder_vz.fill(0.0);
        self.state
            .snowpack
            .copy_from_slice(&self.state.initial_snowpack);
        self.state.elapsed_s = 0.0;
        self.state.entrained_volume_m3 = 0.0;
        self.state.initial_volume_m3 = 0.0;
        self.refresh_diagnostics();
    }

    fn refresh_diagnostics(&mut self) {
        refresh_state_diagnostics(&mut self.state);
    }
}

impl Simulation for AvalancheField {
    type State = AvalancheState;
    type Input = AvalancheInput;

    fn step(&mut self, dt: Seconds) {
        let dt_s = dt.get();
        if !(dt_s.is_finite() && dt_s > 0.0) {
            return;
        }

        let vmax = max_wave_speed(
            &self.state.depth,
            &self.state.qx,
            &self.state.qz,
            &self.geom.cos_theta,
            3.0,
        );
        let max_dt = if vmax > 1.0e-6 {
            TARGET_CFL * self.state.cell_size / vmax
        } else {
            dt_s
        };
        let substeps = if dt_s <= max_dt {
            1
        } else {
            let needed = (dt_s / max_dt) as usize + 1;
            needed.clamp(1, MAX_SUBSTEPS)
        };
        let sub_dt = dt_s / (substeps as f64);

        for _ in 0..substeps {
            let entrained = step_dense_substep(
                self.state.width,
                self.state.height,
                self.state.cell_size,
                sub_dt,
                self.state.boundary,
                &self.state.params,
                &self.state.bed,
                &self.geom,
                &mut self.state.depth,
                &mut self.state.qx,
                &mut self.state.qz,
                &mut self.state.snowpack,
                &mut self.scratch,
            );
            self.state.entrained_volume_m3 += entrained;
        }

        // Advance the coupled suspended powder-snow cloud once per step.
        step_powder_cloud(
            self.state.width,
            self.state.height,
            self.state.cell_size,
            dt_s,
            &self.state.params,
            &self.state.powder_params,
            &self.state.depth,
            &self.state.qx,
            &self.state.qz,
            &self.geom.cos_theta,
            &mut self.state.powder_density,
            &mut self.state.powder_height,
            &mut self.state.powder_vx,
            &mut self.state.powder_vz,
            &mut self.powder_scratch,
        );

        self.state.elapsed_s += dt_s;
        self.refresh_diagnostics();
    }

    fn apply(&mut self, input: Self::Input) {
        match input {
            AvalancheInput::SetParams(p) => {
                if p.validate().is_ok() {
                    self.state.params = p;
                }
            }
            AvalancheInput::ReleaseSlab {
                center_x,
                center_z,
                radius_x,
                radius_z,
                depth_m,
            } => release_slab_on_state(
                &mut self.state,
                &mut self.rng,
                center_x,
                center_z,
                radius_x,
                radius_z,
                depth_m,
            ),
            AvalancheInput::TriggerCrown { x, z, radius_m } => {
                trigger_crown_on_state(&mut self.state, x, z, radius_m);
            }
            AvalancheInput::AddBerm {
                apex_x,
                apex_z,
                height_m,
                arm_length_m,
                half_angle_rad,
                width_m,
            } => add_berm_on_state(
                &mut self.state,
                &mut self.geom,
                apex_x,
                apex_z,
                height_m,
                arm_length_m,
                half_angle_rad,
                width_m,
            ),
            AvalancheInput::ClearFlow => self.clear_flow(),
        }
    }

    fn state(&self) -> &Self::State {
        &self.state
    }
}

impl Snapshot for AvalancheField {
    type Snapshot = AvalancheSnapshot;

    fn snapshot(&self) -> Self::Snapshot {
        AvalancheSnapshot {
            state: self.state.clone(),
            geom: self.geom.clone(),
            rng: self.rng.clone(),
        }
    }

    fn restore(&mut self, snapshot: &Self::Snapshot) {
        self.state = snapshot.state.clone();
        self.geom = snapshot.geom.clone();
        self.rng = snapshot.rng.clone();
    }
}
