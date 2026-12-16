//! Hexagonal snow-crystal growth by temperature and humidity.
//!
//! Ice crystallises in a hexagonal lattice (`Ih`), so every natural snowflake
//! develops six-fold symmetry while its silhouette records the changing
//! temperature and supersaturation of the cloud layers it fell through (the
//! Nakaya–Libbrecht morphology diagram: plates near −2 °C, columns and needles
//! near −5 °C, and branched stellar dendrites near −15 °C in humid air).
//!
//! Two classic hexagonal cellular automata are provided:
//!
//! - **Reiter (2005)** ([`Crystal::reiter`]): a fast single-field receptive /
//!   diffusive lattice model ideal for real-time games and generating thousands
//!   of unique flakes.
//! - **Gravner–Griffeath (2009)** ([`Crystal::gravner_griffeath`]): a
//!   mesoscopic diffusion-limited model tracking vapor, quasi-liquid boundary
//!   mass, attachment, and melting for teaching and high-realism crystal
//!   morphology.
//!
//! Every six-neighbor sum pairs opposite lattice directions and sorts the three
//! pair sums before adding, so IEEE-754 floating-point rounding cannot break
//! exact 60° rotational symmetry when a crystal is started symmetric.

mod lattice;
mod nakaya;
mod query;
mod render;
mod step;
mod types;

pub use lattice::{axial_to_xy, xy_to_axial};
pub use nakaya::{nakaya_conditions, NakayaConditions};
pub use types::{
    CrystalHabit, CrystalInput, CrystalModel, CrystalState, GravnerGriffeathParams,
    DEFAULT_CRYSTAL_RADIUS, DEFAULT_STEP_DT_S, MAX_CRYSTAL_RADIUS, MIN_CRYSTAL_RADIUS,
};

use alloc::vec;
use alloc::vec::Vec;

use simbiguity_core::Rng;

use crate::error::{check_positive, check_range, SnowError};
use lattice::HexLattice;

/// Hexagonal snow-crystal simulator implementing Reiter (2005) and
/// Gravner–Griffeath (2009) crystal growth on an exact-symmetry lattice.
///
/// Implements [`simbiguity_core::Simulation`] and [`simbiguity_core::Snapshot`]
/// for fixed-step lockstep execution and bit-exact save/restore.
#[derive(Debug, Clone, PartialEq)]
pub struct Crystal {
    lattice: HexLattice,
    model: CrystalModel,
    alpha: f64,
    beta: f64,
    gamma: f64,
    gg: GravnerGriffeathParams,
    reiter_s: Vec<f64>,
    reiter_next: Vec<f64>,
    reiter_receptive: Vec<bool>,
    gg_attached: Vec<bool>,
    gg_boundary: Vec<f64>,
    gg_crystal: Vec<f64>,
    gg_vapor: Vec<f64>,
    gg_vapor_next: Vec<f64>,
    gg_attached_next: Vec<bool>,
    frozen_step: Vec<u32>,
    c_extent: f64,
    a_extent: f64,
    c_to_a_rate: f64,
    boundary_ratio: f64,
    tip_ratio: f64,
    rng: Rng,
    step_dt_s: f64,
    dt_accum_s: f64,
    state: CrystalState,
}

impl Crystal {
    /// Creates a Reiter (2005) snow crystal with diffusion coefficient `alpha`
    /// (`0.05..=2.0`), background vapor `beta` (`0.1..=0.99`), and constant
    /// background addition `gamma` (`0.0..=0.1`) on the default hexagonal grid
    /// (radius [`DEFAULT_CRYSTAL_RADIUS`]).
    pub fn reiter(alpha: f64, beta: f64, gamma: f64) -> Result<Self, SnowError> {
        Self::reiter_with_radius(alpha, beta, gamma, DEFAULT_CRYSTAL_RADIUS)
    }

    /// Creates a Reiter (2005) snow crystal on a hexagonal grid of radius
    /// `radius` (`4..=128`).
    pub fn reiter_with_radius(
        alpha: f64,
        beta: f64,
        gamma: f64,
        radius: i32,
    ) -> Result<Self, SnowError> {
        let alpha = check_range(alpha, 0.05, 2.0, "alpha")?;
        let beta = check_range(beta, 0.1, 0.99, "beta")?;
        let gamma = check_range(gamma, 0.0, 0.1, "gamma")?;
        if !(MIN_CRYSTAL_RADIUS..=MAX_CRYSTAL_RADIUS).contains(&radius) {
            return Err(SnowError::InvalidParameter("radius"));
        }
        let lattice = HexLattice::new(radius);
        let n = lattice.coords.len();
        let center = lattice.center_idx;

        let mut reiter_s = vec![beta; n];
        reiter_s[center] = 1.0;
        let mut frozen_step = vec![0u32; n];
        frozen_step[center] = 1;

        let mut crystal = Self {
            lattice,
            model: CrystalModel::Reiter,
            alpha,
            beta,
            gamma,
            gg: GravnerGriffeathParams::default(),
            reiter_s,
            reiter_next: vec![beta; n],
            reiter_receptive: vec![false; n],
            gg_attached: Vec::new(),
            gg_boundary: Vec::new(),
            gg_crystal: Vec::new(),
            gg_vapor: Vec::new(),
            gg_vapor_next: Vec::new(),
            gg_attached_next: Vec::new(),
            frozen_step,
            c_extent: 0.2,
            a_extent: 1.0,
            c_to_a_rate: 0.2,
            boundary_ratio: 1.0,
            tip_ratio: 0.0,
            rng: Rng::new(1),
            step_dt_s: DEFAULT_STEP_DT_S,
            dt_accum_s: 0.0,
            state: CrystalState {
                model: CrystalModel::Reiter,
                step_count: 0,
                elapsed_s: 0.0,
                frozen_cells: 1,
                max_radius: 0,
                fill_ratio: 1.0,
                c_to_a_ratio: 0.2,
                habit: CrystalHabit::Plate,
                temp_c: -15.0,
                supersaturation: 0.18,
            },
        };
        crystal.refresh_metrics();
        Ok(crystal)
    }

    /// Creates a Gravner–Griffeath (2009) diffusion-limited snow crystal on the
    /// default hexagonal grid (radius [`DEFAULT_CRYSTAL_RADIUS`]).
    pub fn gravner_griffeath(params: GravnerGriffeathParams) -> Result<Self, SnowError> {
        Self::gravner_griffeath_with_radius(params, DEFAULT_CRYSTAL_RADIUS)
    }

    /// Creates a Gravner–Griffeath (2009) snow crystal on a hexagonal grid of
    /// radius `radius` (`4..=128`).
    pub fn gravner_griffeath_with_radius(
        params: GravnerGriffeathParams,
        radius: i32,
    ) -> Result<Self, SnowError> {
        params.validate()?;
        if !(MIN_CRYSTAL_RADIUS..=MAX_CRYSTAL_RADIUS).contains(&radius) {
            return Err(SnowError::InvalidParameter("radius"));
        }
        let lattice = HexLattice::new(radius);
        let n = lattice.coords.len();
        let center = lattice.center_idx;

        let mut gg_attached = vec![false; n];
        gg_attached[center] = true;
        let mut gg_crystal = vec![0.0; n];
        gg_crystal[center] = 1.0;
        let mut gg_vapor = vec![params.rho; n];
        gg_vapor[center] = 0.0;
        let mut frozen_step = vec![0u32; n];
        frozen_step[center] = 1;

        let mut crystal = Self {
            lattice,
            model: CrystalModel::GravnerGriffeath,
            alpha: 1.0,
            beta: 0.45,
            gamma: 0.001,
            gg: params,
            reiter_s: Vec::new(),
            reiter_next: Vec::new(),
            reiter_receptive: Vec::new(),
            gg_attached,
            gg_boundary: vec![0.0; n],
            gg_crystal,
            gg_vapor,
            gg_vapor_next: vec![params.rho; n],
            gg_attached_next: vec![false; n],
            frozen_step,
            c_extent: 0.2,
            a_extent: 1.0,
            c_to_a_rate: 0.2,
            boundary_ratio: 1.0,
            tip_ratio: 0.0,
            rng: Rng::new(1),
            step_dt_s: DEFAULT_STEP_DT_S,
            dt_accum_s: 0.0,
            state: CrystalState {
                model: CrystalModel::GravnerGriffeath,
                step_count: 0,
                elapsed_s: 0.0,
                frozen_cells: 1,
                max_radius: 0,
                fill_ratio: 1.0,
                c_to_a_ratio: 0.2,
                habit: CrystalHabit::Plate,
                temp_c: -15.0,
                supersaturation: 0.18,
            },
        };
        crystal.refresh_metrics();
        Ok(crystal)
    }

    /// Creates a crystal initialised for atmospheric `(temp_c, supersaturation)`
    /// using the selected [`CrystalModel`].
    pub fn from_conditions(
        model: CrystalModel,
        temp_c: f64,
        supersaturation: f64,
        radius: i32,
    ) -> Result<Self, SnowError> {
        let cond = nakaya_conditions(temp_c, supersaturation);
        let mut crystal = match model {
            CrystalModel::Reiter => Self::reiter_with_radius(
                cond.reiter_alpha,
                cond.reiter_beta,
                cond.reiter_gamma,
                radius,
            )?,
            CrystalModel::GravnerGriffeath => {
                Self::gravner_griffeath_with_radius(cond.gravner_griffeath, radius)?
            }
        };
        crystal.c_to_a_rate = cond.c_to_a_rate;
        crystal.state.temp_c = cond.temp_c;
        crystal.state.supersaturation = cond.supersaturation;
        Ok(crystal)
    }

    /// Generates a unique, deterministic, six-fold symmetric falling snowflake
    /// by sampling a short multi-layer cloud descent path around
    /// `(base_temp_c, supersaturation)` using [`Rng`].
    pub fn random_flake(
        seed: u64,
        base_temp_c: f64,
        supersaturation: f64,
        steps: usize,
        radius: i32,
    ) -> Result<Self, SnowError> {
        let mut rng = Rng::new(seed);
        let layers = 3usize;
        let base_steps = (steps / layers).max(1);
        let rem = steps.saturating_sub(base_steps * layers);

        let mut path = Vec::with_capacity(layers);
        let mut t = base_temp_c;
        let mut s = supersaturation;
        for i in 0..layers {
            let layer_steps = if i == layers - 1 {
                base_steps + rem
            } else {
                base_steps
            };
            path.push((t.clamp(-35.0, -0.5), s.clamp(0.02, 0.95), layer_steps));
            t += rng.range(-3.2, 3.2);
            s += rng.range(-0.06, 0.06);
        }

        let mut crystal =
            Self::from_conditions(CrystalModel::Reiter, path[0].0, path[0].1, radius)?
                .with_seed(seed);
        crystal.grow_through(&path);
        Ok(crystal)
    }

    /// Sets the deterministic [`Rng`] seed stored inside this crystal.
    pub fn with_seed(mut self, seed: u64) -> Self {
        self.rng = Rng::new(seed);
        self
    }

    /// Configures the simulated duration per discrete growth step used by
    /// [`simbiguity_core::Simulation::step`].
    pub fn with_step_dt(mut self, step_dt_s: f64) -> Result<Self, SnowError> {
        self.step_dt_s = check_positive(step_dt_s, "step_dt_s")?;
        Ok(self)
    }

    /// Updates ambient temperature (°C) and fractional supersaturation over ice
    /// as the crystal enters a new cloud layer.
    pub fn set_conditions(&mut self, temp_c: f64, supersaturation: f64) {
        let cond = nakaya_conditions(temp_c, supersaturation);
        self.state.temp_c = cond.temp_c;
        self.state.supersaturation = cond.supersaturation;
        self.c_to_a_rate = cond.c_to_a_rate;

        match self.model {
            CrystalModel::Reiter => {
                let prev_beta = self.beta;
                self.alpha = cond.reiter_alpha;
                self.beta = cond.reiter_beta;
                self.gamma = cond.reiter_gamma;
                if (prev_beta - self.beta).abs() > 1e-12 {
                    for v in &mut self.reiter_s {
                        if *v < 1.0 {
                            *v = self.beta;
                        }
                    }
                }
            }
            CrystalModel::GravnerGriffeath => {
                let prev_rho = self.gg.rho;
                let keep_sigma = self.gg.sigma;
                self.gg = cond.gravner_griffeath;
                self.gg.sigma = keep_sigma;
                if (prev_rho - self.gg.rho).abs() > 1e-12 {
                    for (i, att) in self.gg_attached.iter().enumerate() {
                        if !*att {
                            self.gg_vapor[i] = self.gg.rho;
                        }
                    }
                }
            }
        }
    }

    /// Advances the crystal by one growth step under its current parameters.
    pub fn grow_step(&mut self) {
        if self.state.max_radius >= self.lattice.radius - 1 {
            return;
        }
        let next_step_num = (self.state.step_count + 1).min(u64::from(u32::MAX)) as u32;
        let prev_radius = self.state.max_radius;

        match self.model {
            CrystalModel::Reiter => self.step_reiter(next_step_num),
            CrystalModel::GravnerGriffeath => self.step_gravner_griffeath(next_step_num),
        }

        self.state.step_count += 1;
        self.state.elapsed_s += self.step_dt_s;
        self.refresh_metrics();

        let dr = (self.state.max_radius - prev_radius).max(0) as f64;
        let growth_inc = if dr > 0.0 { dr } else { 0.12 };
        self.a_extent += growth_inc;
        self.c_extent += growth_inc * self.c_to_a_rate;
        self.state.c_to_a_ratio = self.c_extent / self.a_extent.max(1e-9);
        self.state.habit = self.classify_habit();
    }

    /// Grows the crystal sequentially along a trajectory of atmospheric cloud
    /// layers `path: &[(temp_c, supersaturation, steps)]`.
    pub fn grow_through(&mut self, path: &[(f64, f64, usize)]) {
        for &(temp_c, supersaturation, steps) in path {
            self.set_conditions(temp_c, supersaturation);
            for _ in 0..steps {
                if self.state.max_radius >= self.lattice.radius - 1 {
                    break;
                }
                self.grow_step();
            }
        }
    }

    /// Resets the crystal back to a single central frozen seed cell.
    pub fn reset(&mut self) {
        let center = self.lattice.center_idx;
        self.frozen_step.fill(0);
        self.frozen_step[center] = 1;

        match self.model {
            CrystalModel::Reiter => {
                self.reiter_s.fill(self.beta);
                self.reiter_s[center] = 1.0;
            }
            CrystalModel::GravnerGriffeath => {
                self.gg_attached.fill(false);
                self.gg_attached[center] = true;
                self.gg_boundary.fill(0.0);
                self.gg_crystal.fill(0.0);
                self.gg_crystal[center] = 1.0;
                self.gg_vapor.fill(self.gg.rho);
                self.gg_vapor[center] = 0.0;
            }
        }

        self.c_extent = 0.2;
        self.a_extent = 1.0;
        self.dt_accum_s = 0.0;
        self.state.step_count = 0;
        self.state.elapsed_s = 0.0;
        self.refresh_metrics();
        self.state.c_to_a_ratio = self.c_extent / self.a_extent;
        self.state.habit = self.classify_habit();
    }
}
