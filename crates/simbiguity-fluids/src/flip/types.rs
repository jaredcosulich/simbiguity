//! The liquid's vocabulary: a particle, the parameters, the inputs and the
//! state an observer reads.

use alloc::vec::Vec;

use crate::emitters::{Drain, Splash, Tap};
use crate::error::{positive, FluidError};
use crate::grid::Boundaries;
use crate::params::GRAVITY;
use crate::poisson::{Preconditioner, SolveStats};

/// The density of fresh water at room temperature, kg/m³.
pub const WATER_DENSITY: f64 = 1000.0;

/// One parcel of water: where it is and how fast it is going.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Particle {
    /// Position, metres from the grid's lower corner.
    pub position: [f64; 3],
    /// Velocity, m/s.
    pub velocity: [f64; 3],
}

/// Everything a liquid simulation needs to start.
#[derive(Debug, Clone, PartialEq)]
pub struct LiquidParams {
    /// Cells along x.
    pub nx: usize,
    /// Cells along y (up).
    pub ny: usize,
    /// Cells along z; 1 makes the simulation 2D (a slice of water one cell
    /// deep, as if between two panes of glass).
    pub nz: usize,
    /// Cell edge, metres.
    pub cell_size: f64,
    /// The fixed time step, seconds. Keep `speed·dt` under one cell: the
    /// fastest water should not jump over a cell (or a thin wall) per step.
    pub dt: f64,
    /// The six sides. Walls hold the water in; an open side lets it fall out.
    pub boundaries: Boundaries,
    /// Gravitational acceleration, m/s², pulling toward −y.
    pub gravity: f64,
    /// Density, kg/m³: only used to turn the solver's pressure into pascals.
    pub density: f64,
    /// The FLIP share of each particle's new velocity, 0 to 1 (see the
    /// module docs). 1 is lively but noisy; 0 is smooth but syrupy.
    pub flip_ratio: f64,
    /// Particles per cell along each axis when filling (2 gives 4 per cell
    /// in 2D and 8 in 3D, the usual choice).
    pub particles_per_axis: usize,
    /// Largest allowed leftover divergence after the pressure solve, 1/s.
    pub pressure_tolerance: f64,
    /// Iteration cap for the pressure solve.
    pub max_iterations: u32,
    /// How firmly bunched-up particles are pushed apart, 0 to 1: the
    /// fraction of a cell's excess crowding undone per step. FLIP particles
    /// slowly drift together where the flow converges, and since each
    /// stands for a fixed volume, bunching is lost water. Zero turns the
    /// correction off.
    pub density_correction: f64,
    /// Place the surface between cells (the ghost-fluid method, see
    /// [`crate::poisson::PressureSystem::with_free_surface`]) rather than
    /// at the centre of the first air cell. On: ripples and waves travel at
    /// close to the textbook speed. Off: the surface moves in whole-cell
    /// jumps, and small waves run 30–50 % too fast. Still water stays still
    /// either way.
    pub ghost_fluid: bool,
    /// Preconditioner for the pressure solve (`Mic0` by default on small
    /// `LiquidParams::water` boxes for exact compatibility with existing
    /// shallow-water benchmarks; set [`Preconditioner::Multigrid`] for large
    /// 2D/3D domains and demos).
    pub preconditioner: Preconditioner,
    /// Width of the particle-carrying narrow band near the free surface, in
    /// cells (Ferstl et al. 2016). Deeper liquid cells are kept as grid-only
    /// fluid without particles. Defaults to `0` (full particles) on
    /// `LiquidParams::water`; set to e.g. `3` for deep or high-resolution
    /// pools.
    pub narrow_band_cells: usize,
    /// Seed for where particles are placed inside their cells.
    pub seed: u64,
}

impl LiquidParams {
    /// Water in a closed box of `nx × ny × nz` cells of `cell_size` metres,
    /// stepped every `dt` seconds.
    pub fn water(nx: usize, ny: usize, nz: usize, cell_size: f64, dt: f64) -> LiquidParams {
        LiquidParams {
            nx,
            ny,
            nz,
            cell_size,
            dt,
            boundaries: Boundaries::closed(),
            gravity: GRAVITY,
            density: WATER_DENSITY,
            flip_ratio: 0.95,
            particles_per_axis: 2,
            pressure_tolerance: 1e-6,
            max_iterations: 400,
            density_correction: 0.5,
            ghost_fluid: true,
            preconditioner: Preconditioner::Mic0,
            narrow_band_cells: 0,
            seed: 1,
        }
    }

    /// Checks every number is usable.
    pub fn validate(&self) -> Result<(), FluidError> {
        positive(self.cell_size, "cell size")?;
        positive(self.dt, "time step")?;
        positive(self.density, "density")?;
        positive(self.pressure_tolerance, "pressure tolerance")?;
        if !(self.gravity.is_finite() && self.gravity >= 0.0) {
            return Err(FluidError::InvalidParameter("gravity"));
        }
        if !(0.0..=1.0).contains(&self.flip_ratio) {
            return Err(FluidError::InvalidParameter("FLIP ratio (0 to 1)"));
        }
        if self.particles_per_axis == 0 || self.particles_per_axis > 4 {
            return Err(FluidError::InvalidParameter("particles per axis (1 to 4)"));
        }
        if !(0.0..=1.0).contains(&self.density_correction) {
            return Err(FluidError::InvalidParameter("density correction (0 to 1)"));
        }
        if self.max_iterations == 0 {
            return Err(FluidError::InvalidParameter("iteration limit"));
        }
        Ok(())
    }
}

/// Something done to the water between steps.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum LiquidInput {
    /// Fills the box `[lo, hi]` (metres) with still water, wherever there
    /// is not water or a solid already.
    Fill {
        /// Low corner.
        lo: [f64; 3],
        /// High corner.
        hi: [f64; 3],
    },
    /// Turns on a tap.
    AddTap(Tap),
    /// Turns every tap off.
    ClearTaps,
    /// Opens a drain.
    AddDrain(Drain),
    /// Pushes the water once.
    Splash(Splash),
}

/// What an observer can read.
#[derive(Debug, Clone, PartialEq)]
pub struct LiquidState {
    /// The water.
    pub particles: Vec<Particle>,
    /// Face velocities after the last step, m/s (extended into the air).
    pub u: [Vec<f64>; 3],
    /// `true` for each cell holding water after the last step (both narrow-band
    /// and deep interior liquid cells).
    pub liquid: Vec<bool>,
    /// `true` for deep grid-only liquid cells whose particles were culled by
    /// the narrow-band solver (`false` everywhere when `narrow_band_cells == 0`).
    pub interior: Vec<bool>,
    /// `φ = p·dt/ρ` per cell from the last projection (zero in the air).
    pub pressure: Vec<f64>,
    /// Simulated time, seconds.
    pub time: f64,
    /// Steps taken.
    pub steps: u64,
    /// Volume poured in by taps so far, m³.
    pub poured: f64,
    /// Volume removed by drains (or lost through open sides) so far, m³.
    pub drained: f64,
    /// How the last pressure solve went.
    pub last_solve: SolveStats,
}
