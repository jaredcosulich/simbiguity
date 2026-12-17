//! Spatial reaction–diffusion population dynamics on a 2D habitat grid.
//!
//! Extends the point models in [`crate::populations`] and [`crate::garden`]
//! across a landscape where species diffuse, migrate (advect) toward better
//! habitat, and interact locally:
//!
//! - **Fisher–KPP invasion waves**: logistic prey diffusing into empty habitat
//!   advances as a travelling front at speed `c = 2√(r·D)`.
//! - **Predator–prey spirals and patches**: Rosenzweig–MacArthur and
//!   Lotka–Volterra dynamics coupled with diffusion form self-sustaining spiral
//!   waves and dynamic spatial patches.
//! - **Prey refuges**: cells marked via [`SpatialPopulations::add_refuge`]
//!   exclude predators while letting prey reproduce and spill out across the
//!   refuge boundary, preventing collapse.
//! - **Seasonal migration**: advection up the gradient of habitat quality
//!   (`carrying_capacity`) moves herds as grazing shifts with the seasons.
//! - **Optional demographic noise**: seeded through [`Rng`] so small local
//!   populations can go extinct and later be recolonised from neighbours.

mod dynamics;
mod habitat;
mod queries;
mod reactions;
mod transport;

use alloc::vec;
use alloc::vec::Vec;

use simbiguity_core::{Rng, Seconds, Simulation, Snapshot};

use crate::error::LifeError;
use crate::garden::GardenParams;
use crate::populations::LotkaVolterraParams;

pub use dynamics::{
    fisher_wave_speed, LocalDynamics, RosenzweigMacArthurParams, SpeciesConfig, SpeciesRole,
};
pub use habitat::{HabitatCell, HabitatGrid};

use reactions::{apply_reaction_substep, step_reaction_only, SPATIAL_MAX_REACTION_DT};
use transport::{apply_stochastic_substep, apply_transport_substep, FaceConductances};

/// Explicit finite-volume CFL safety factor (`< 1.0` preserves positivity).
const CFL_SAFETY: f64 = 0.75;

/// Observable state of a [`SpatialPopulations`] simulation.
#[derive(Debug, Clone, PartialEq)]
pub struct SpatialState {
    /// Grid geometry.
    pub grid: HabitatGrid,
    /// Local reaction law.
    pub dynamics: LocalDynamics,
    /// Per-species movement and role definitions.
    pub species: Vec<SpeciesConfig>,
    /// Per-cell habitat quality and movement cost (length `nx * nz`).
    pub habitat: Vec<HabitatCell>,
    /// Per-cell prey refuge mask (`true` = predators excluded).
    pub refuge: Vec<bool>,
    /// Per-species density grids (`densities[species][iz * nx + ix]`).
    pub densities: Vec<Vec<f64>>,
    /// Demographic noise intensity (`0.0` = purely deterministic).
    pub stochastic_noise: f64,
    /// Elapsed simulated time.
    pub time: f64,
    /// Number of [`Simulation::step`] calls completed.
    pub steps: u64,
}

/// Inputs accepted by [`SpatialPopulations`] via [`Simulation::apply`].
#[derive(Debug, Clone, PartialEq)]
pub enum SpatialInput {
    /// Adds `amount` individuals of `species` at world position `(x, z)`.
    Release {
        /// World X coordinate.
        x: f64,
        /// World Z coordinate.
        z: f64,
        /// Species index.
        species: usize,
        /// Total individuals to add (`>= 0`).
        amount: f64,
    },
    /// Marks `(ix, iz)` grid cells as predator-free prey refuges.
    AddRefuge(Vec<(usize, usize)>),
    /// Removes predator-free refuge status from `(ix, iz)` grid cells.
    ClearRefuge(Vec<(usize, usize)>),
    /// Replaces the entire habitat array (must match `grid.len()`).
    SetHabitat(Vec<HabitatCell>),
    /// Configures seeded demographic noise (`0.0` disables noise).
    SetStochastic {
        /// Noise amplitude `>= 0`.
        noise: f64,
        /// PCG32 seed.
        seed: u64,
    },
}

/// Deterministic spatial reaction–diffusion population engine implementing
/// [`Simulation`] and [`Snapshot`].
#[derive(Debug, Clone, PartialEq)]
pub struct SpatialPopulations {
    pub(crate) state: SpatialState,
    rng: Rng,
    faces: FaceConductances,
    scratch: Vec<f64>,
}

impl SpatialPopulations {
    /// Creates a spatial population grid with default local dynamics inferred
    /// from the number of species (`1` → Fisher–KPP logistic `r = 1.0`,
    /// `2` → [`LotkaVolterraParams::classic`], `3` → [`GardenParams::conservatory`]).
    ///
    /// Use [`SpatialPopulations::with_dynamics`] to select a specific local law
    /// such as [`LocalDynamics::RosenzweigMacArthur`] or [`LocalDynamics::DiffusionOnly`].
    pub fn new(
        grid: HabitatGrid,
        habitat: Vec<HabitatCell>,
        species: Vec<SpeciesConfig>,
    ) -> Result<Self, LifeError> {
        let default_dynamics = match species.len() {
            0 => return Err(LifeError::InvalidParameter("species")),
            1 => LocalDynamics::Logistic { growth_rate: 1.0 },
            2 => LocalDynamics::LotkaVolterra(LotkaVolterraParams::classic()),
            3 => LocalDynamics::Garden(GardenParams::conservatory()),
            _ => LocalDynamics::DiffusionOnly,
        };
        Self::with_dynamics(grid, habitat, species, default_dynamics)
    }

    /// Creates a spatial population grid with an explicit [`LocalDynamics`] law.
    pub fn with_dynamics(
        grid: HabitatGrid,
        habitat: Vec<HabitatCell>,
        species: Vec<SpeciesConfig>,
        dynamics: LocalDynamics,
    ) -> Result<Self, LifeError> {
        let len = grid.len();
        if habitat.len() != len {
            return Err(LifeError::InvalidParameter("habitat"));
        }
        for cell in &habitat {
            cell.validate()?;
        }
        let mut validated_species = Vec::with_capacity(species.len());
        for sp in species {
            validated_species.push(sp.validate()?);
        }
        let dynamics = dynamics.validate(validated_species.len())?;

        let mut densities = Vec::with_capacity(validated_species.len());
        for sp in &validated_species {
            let mut field = vec![0.0; len];
            for (i, cell) in habitat.iter().enumerate() {
                if !cell.is_barrier() {
                    field[i] = sp.initial_density;
                }
            }
            densities.push(field);
        }

        let mut sim = Self {
            state: SpatialState {
                grid,
                dynamics,
                species: validated_species,
                habitat,
                refuge: vec![false; len],
                densities,
                stochastic_noise: 0.0,
                time: 0.0,
                steps: 0,
            },
            rng: Rng::new(1),
            faces: FaceConductances::empty(),
            scratch: vec![0.0; len],
        };
        sim.rebuild_faces();
        Ok(sim)
    }

    /// Sets the deterministic RNG seed used when demographic noise is enabled.
    pub fn with_seed(mut self, seed: u64) -> Self {
        self.rng = Rng::new(seed);
        self
    }

    /// Enables or disables seeded demographic noise (`noise = 0.0` is deterministic).
    pub fn with_stochastic(mut self, noise: f64, seed: u64) -> Result<Self, LifeError> {
        self.set_stochastic(noise, seed)?;
        Ok(self)
    }

    /// Updates demographic noise intensity and reseeds the internal [`Rng`].
    pub fn set_stochastic(&mut self, noise: f64, seed: u64) -> Result<(), LifeError> {
        if !noise.is_finite() || noise < 0.0 {
            return Err(LifeError::InvalidParameter("stochastic_noise"));
        }
        self.state.stochastic_noise = noise;
        self.rng = Rng::new(seed);
        Ok(())
    }

    /// Grid geometry.
    pub const fn grid(&self) -> HabitatGrid {
        self.state.grid
    }

    /// Active local reaction law.
    pub const fn dynamics(&self) -> LocalDynamics {
        self.state.dynamics
    }

    /// Per-species configuration slice.
    pub fn species(&self) -> &[SpeciesConfig] {
        &self.state.species
    }

    /// Per-cell habitat array.
    pub fn habitat(&self) -> &[HabitatCell] {
        &self.state.habitat
    }

    /// Per-cell prey refuge mask (`true` = predator-free refuge).
    pub fn refuge_mask(&self) -> &[bool] {
        &self.state.refuge
    }

    /// Zero-copy slice of cell densities for `species`, or `None` if out of range.
    pub fn species_slice(&self, species: usize) -> Option<&[f64]> {
        self.state.densities.get(species).map(Vec::as_slice)
    }

    /// Elapsed simulated time.
    pub fn time(&self) -> f64 {
        self.state.time
    }

    /// Advances the spatial simulation by `dt`, returning an error if `dt` is
    /// negative or non-finite.
    pub fn try_step(&mut self, dt: Seconds) -> Result<(), LifeError> {
        if !dt.0.is_finite() || dt.0 < 0.0 {
            return Err(LifeError::InvalidTimeStep);
        }
        if dt.0 == 0.0 {
            return Ok(());
        }

        let any_transport = self
            .state
            .species
            .iter()
            .any(|s| s.diffusion > 0.0 || s.advection > 0.0);

        if !any_transport && self.state.stochastic_noise == 0.0 {
            step_reaction_only(
                self.state.dynamics,
                &mut self.state.densities,
                &self.state.habitat,
                &self.state.refuge,
                dt.0,
            );
        } else {
            self.step_reaction_diffusion(dt.0);
        }

        self.state.time += dt.0;
        self.state.steps += 1;
        Ok(())
    }

    pub(crate) fn rebuild_faces(&mut self) {
        self.faces
            .rebuild(self.state.grid, &self.state.habitat, &self.state.refuge);
    }

    fn step_reaction_diffusion(&mut self, dt: f64) {
        let inv_dx = 1.0 / self.state.grid.cell_size;
        let inv_dx2 = inv_dx * inv_dx;

        // Advection bounds `h`; stiff diffusion runs via unconditional conservative 2D ADI.
        let max_adv_rate = self
            .state
            .species
            .iter()
            .map(|sp| 2.0 * sp.advection * self.faces.max_k_diff * inv_dx2)
            .fold(0.0_f64, f64::max);

        let mut max_h = match self.state.dynamics {
            LocalDynamics::DiffusionOnly => dt,
            _ => SPATIAL_MAX_REACTION_DT,
        };
        if max_adv_rate > 0.0 {
            max_h = max_h.min(CFL_SAFETY / max_adv_rate);
        }
        let substeps = if dt <= max_h {
            1usize
        } else {
            ((dt / max_h) as usize).saturating_add(1)
        };
        let h = dt / (substeps as f64);
        let needs_implicit = self.state.species.iter().any(|sp| {
            sp.diffusion > 0.0
                && (4.0 * sp.diffusion + 2.0 * sp.advection * self.faces.max_k_diff) * inv_dx2 * h
                    > CFL_SAFETY
        });

        for _ in 0..substeps {
            if needs_implicit {
                self.apply_implicit_transport_substep(h, inv_dx2);
            } else {
                apply_transport_substep(
                    self.state.grid,
                    &self.state.species,
                    &self.state.habitat,
                    &self.faces,
                    &mut self.state.densities,
                    &mut self.scratch,
                    h,
                    inv_dx2,
                );
            }
            apply_reaction_substep(
                self.state.dynamics,
                &mut self.state.densities,
                &self.state.habitat,
                &self.state.refuge,
                h,
            );
            if self.state.stochastic_noise > 0.0 {
                apply_stochastic_substep(
                    &self.state.species,
                    &self.state.habitat,
                    &self.state.refuge,
                    &mut self.state.densities,
                    self.state.stochastic_noise,
                    h,
                    &mut self.rng,
                );
            }
        }
    }

    fn apply_implicit_transport_substep(&mut self, h: f64, inv_dx2: f64) {
        let (nx, nz) = (self.state.grid.nx, self.state.grid.nz);
        for sp_idx in 0..self.state.species.len() {
            let sp = self.state.species[sp_idx];
            if sp.advection > 0.0 {
                let adv_only = [SpeciesConfig {
                    diffusion: 0.0,
                    ..sp
                }];
                apply_transport_substep(
                    self.state.grid,
                    &adv_only,
                    &self.state.habitat,
                    &self.faces,
                    &mut self.state.densities[sp_idx..=sp_idx],
                    &mut self.scratch,
                    h,
                    inv_dx2,
                );
            }
            if sp.diffusion > 0.0 {
                let alpha = sp.diffusion * inv_dx2 * h;
                let (fx, fz) = if sp.role == SpeciesRole::Prey {
                    (&self.faces.prey_x, &self.faces.prey_z)
                } else {
                    (&self.faces.pred_x, &self.faces.pred_z)
                };
                if nx > 1 {
                    adi_sweep_strided(
                        nz,
                        nx,
                        nx,
                        1,
                        nx - 1,
                        1,
                        alpha,
                        fx,
                        &mut self.state.densities[sp_idx],
                        &mut self.scratch,
                    );
                }
                if nz > 1 {
                    adi_sweep_strided(
                        nx,
                        nz,
                        1,
                        nx,
                        1,
                        nx,
                        alpha,
                        fz,
                        &mut self.state.densities[sp_idx],
                        &mut self.scratch,
                    );
                }
            }
        }
    }
}

/// Conservative 1D Thomas sweep solving `(I - alpha * L_axis) u_next = u` along
/// any strided grid axis using exact finite-volume face conductances.
#[allow(clippy::too_many_arguments)]
fn adi_sweep_strided(
    lines: usize,
    len: usize,
    line_stride: usize,
    elem_stride: usize,
    f_line_stride: usize,
    f_elem_stride: usize,
    alpha: f64,
    faces: &[f64],
    field: &mut [f64],
    c_prime: &mut [f64],
) {
    for l in 0..lines {
        let base = l * line_stride;
        let f_base = l * f_line_stride;
        let mut prev_c = 0.0_f64;
        let mut prev_u = 0.0_f64;
        let mut prev_l = 0.0_f64;
        for k in 0..len {
            let c_r = if k + 1 < len {
                alpha * faces[f_base + k * f_elem_stride]
            } else {
                0.0
            };
            let inv = 1.0 / (1.0 + prev_l + c_r + prev_l * prev_c);
            prev_c = -c_r * inv;
            c_prime[k] = prev_c;
            let idx = base + k * elem_stride;
            prev_u = (field[idx] + prev_l * prev_u) * inv;
            field[idx] = prev_u;
            prev_l = c_r;
        }
        let mut next_u = prev_u;
        for k in (0..(len - 1)).rev() {
            let idx = base + k * elem_stride;
            next_u = field[idx] - c_prime[k] * next_u;
            field[idx] = next_u;
        }
    }
}

impl Simulation for SpatialPopulations {
    type State = SpatialState;
    type Input = SpatialInput;

    fn step(&mut self, dt: Seconds) {
        let _ = self.try_step(dt);
    }

    fn apply(&mut self, input: SpatialInput) {
        match input {
            SpatialInput::Release {
                x,
                z,
                species,
                amount,
            } => {
                let _ = self.release(x, z, species, amount);
            }
            SpatialInput::AddRefuge(cells) => {
                self.add_refuge(&cells);
            }
            SpatialInput::ClearRefuge(cells) => {
                self.clear_refuge(&cells);
            }
            SpatialInput::SetHabitat(habitat) => {
                let _ = self.set_habitat(habitat);
            }
            SpatialInput::SetStochastic { noise, seed } => {
                let _ = self.set_stochastic(noise, seed);
            }
        }
    }

    fn state(&self) -> &SpatialState {
        &self.state
    }
}

impl Snapshot for SpatialPopulations {
    type Snapshot = SpatialPopulations;

    fn snapshot(&self) -> SpatialPopulations {
        self.clone()
    }

    fn restore(&mut self, snapshot: &SpatialPopulations) {
        *self = snapshot.clone();
    }
}
