//! Reaction–diffusion pattern simulation implementing [`Simulation`] and
//! [`Snapshot`].

use alloc::vec;
use alloc::vec::Vec;

use simbiguity_core::{Rng, Seconds, Simulation, Snapshot};
use simbiguity_math::{float, F64x2};

use crate::domain::Domain;
use crate::models::{check_non_negative, Model};
use crate::MorphogenesisError;

/// Observable summary state of a [`Pattern`] returned by
/// [`Simulation::state`].
#[derive(Debug, Clone, PartialEq)]
pub struct PatternState {
    /// Elapsed simulation time (model time units).
    pub elapsed: f64,
    /// Current uniform domain scale factor `s(t) = exp(growth_rate · t)`.
    pub scale: f64,
    /// Minimum activator concentration across the grid.
    pub min_activator: f64,
    /// Maximum activator concentration across the grid.
    pub max_activator: f64,
    /// Spatial contrast `max_activator − min_activator`.
    pub contrast: f64,
    /// Mean activator concentration across the grid.
    pub mean_activator: f64,
}

/// Control inputs accepted by [`Pattern`] via [`Simulation::apply`].
#[derive(Debug, Clone, PartialEq)]
pub enum PatternInput {
    /// Replaces the reaction–diffusion model (e.g. changing diffusion ratio or
    /// Gray–Scott `(F, k)` live).
    SetModel(Model),
    /// Updates the uniform exponential domain growth rate (`>= 0`).
    SetGrowthRate(f64),
    /// Paints a circular activator perturbation at normalized coordinates
    /// `(u, v) ∈ [0, 1]²` with normalized radius `radius > 0`.
    PaintSpot {
        /// Normalized horizontal coordinate `u ∈ [0, 1]`.
        u: f64,
        /// Normalized vertical/circumferential coordinate `v ∈ [0, 1]`.
        v: f64,
        /// Normalized radius relative to `min(width, height)`.
        radius: f64,
    },
    /// Adds deterministic uniform noise of amplitude `amplitude` around the
    /// current concentrations using the pattern's seeded RNG.
    AddNoise {
        /// Half-width of the uniform perturbation added to `u` and `v`.
        amplitude: f64,
    },
}

/// Bit-exact saved state of a [`Pattern`], including its RNG state and scratch
/// independence, for undo, replay, and lockstep verification.
#[derive(Debug, Clone, PartialEq)]
pub struct PatternSnapshot {
    model: Model,
    domain: Domain,
    u: Vec<f64>,
    v: Vec<f64>,
    elapsed: f64,
    scale: f64,
    rng: Rng,
    state: PatternState,
}

/// Two-species reaction–diffusion simulation on a plane, cylinder, or tapering
/// tail with optional uniform growth.
#[derive(Debug, Clone)]
pub struct Pattern {
    pub(crate) model: Model,
    pub(crate) domain: Domain,
    pub(crate) u: Vec<f64>,
    pub(crate) v: Vec<f64>,
    pub(crate) u_next: Vec<f64>,
    pub(crate) v_next: Vec<f64>,
    /// Precomputed axial flux factors for cylinder/tapered geometries.
    pub(crate) r_left: Vec<f64>,
    pub(crate) r_right: Vec<f64>,
    pub(crate) inv_dy2_col: Vec<f64>,
    pub(crate) elapsed: f64,
    pub(crate) scale: f64,
    pub(crate) rng: Rng,
    pub(crate) state: PatternState,
}

impl Pattern {
    /// Constructs a new [`Pattern`] initialized at the exact homogeneous steady
    /// state `(u*, v*)` of `model`, with zero spatial noise.
    ///
    /// Call [`Self::seed_noise`] or [`Self::seed_spot`] to break symmetry and
    /// initiate pattern growth.
    pub fn new(model: Model, domain: Domain, seed: u64) -> Result<Self, MorphogenesisError> {
        let n = domain.len();
        let (u0, v0) = model.steady_state();
        let u = vec![u0; n];
        let v = vec![v0; n];
        let u_next = vec![u0; n];
        let v_next = vec![v0; n];
        let mut pat = Self {
            model,
            domain,
            u,
            v,
            u_next,
            v_next,
            r_left: vec![0.0; domain.width],
            r_right: vec![0.0; domain.width],
            inv_dy2_col: vec![0.0; domain.width],
            elapsed: 0.0,
            scale: 1.0,
            rng: Rng::new(seed),
            state: PatternState {
                elapsed: 0.0,
                scale: 1.0,
                min_activator: 0.0,
                max_activator: 0.0,
                contrast: 0.0,
                mean_activator: 0.0,
            },
        };
        pat.rebuild_metric_cache();
        pat.refresh_state();
        Ok(pat)
    }

    /// The active reaction–diffusion [`Model`].
    #[inline]
    pub fn model(&self) -> Model {
        self.model
    }

    /// Replaces the active [`Model`] in place without resetting concentrations.
    pub fn set_model(&mut self, model: Model) {
        self.model = model;
        self.refresh_state();
    }

    /// The domain specification.
    #[inline]
    pub fn domain(&self) -> Domain {
        self.domain
    }

    /// Grid width (columns along `x`).
    #[inline]
    pub fn width(&self) -> usize {
        self.domain.width
    }

    /// Grid height (rows along `y`).
    #[inline]
    pub fn height(&self) -> usize {
        self.domain.height
    }

    /// Current uniform domain scale factor `s(t)`.
    #[inline]
    pub fn scale(&self) -> f64 {
        self.scale
    }

    /// Read-only view of chemical `u` (row-major `y * width + x`).
    #[inline]
    pub fn u_field(&self) -> &[f64] {
        &self.u
    }

    /// Read-only view of chemical `v` (row-major `y * width + x`).
    #[inline]
    pub fn v_field(&self) -> &[f64] {
        &self.v
    }

    /// Read-only view of the pattern-forming activator field (`u` for
    /// Schnakenberg and Gierer–Meinhardt, `v` for Gray–Scott).
    #[inline]
    pub fn activator_field(&self) -> &[f64] {
        if self.model.activator_index() == 0 {
            &self.u
        } else {
            &self.v
        }
    }

    /// Sets the `u` and `v` concentration grids directly from caller slices.
    pub fn set_fields(&mut self, u: &[f64], v: &[f64]) -> Result<(), MorphogenesisError> {
        let expected = self.domain.len();
        if u.len() != expected {
            return Err(MorphogenesisError::DimensionMismatch {
                expected,
                got: u.len(),
            });
        }
        if v.len() != expected {
            return Err(MorphogenesisError::DimensionMismatch {
                expected,
                got: v.len(),
            });
        }
        self.u.copy_from_slice(u);
        self.v.copy_from_slice(v);
        self.refresh_state();
        Ok(())
    }

    /// Resets the grid to the exact uniform steady state `(u*, v*)` and resets
    /// elapsed time and growth scale to `0` and `1`.
    pub fn reset_uniform(&mut self) {
        let (u0, v0) = self.model.steady_state();
        self.u.fill(u0);
        self.v.fill(v0);
        self.elapsed = 0.0;
        self.scale = 1.0;
        self.rebuild_metric_cache();
        self.refresh_state();
    }

    /// Advances the pattern by `dt` time units using an unconditionally stable
    /// alternating-direction implicit (ADI) diffusion step.
    pub fn step_dt(&mut self, dt: f64) -> Result<(), MorphogenesisError> {
        if !dt.is_finite() || dt < 0.0 {
            return Err(MorphogenesisError::InvalidTimeStep { dt });
        }
        if dt == 0.0 {
            return Ok(());
        }
        let growth = self.domain.growth_rate;
        let dilution = if growth > 0.0 { 2.0 * growth } else { 0.0 };

        self.step_adi(dt, dilution);

        core::mem::swap(&mut self.u, &mut self.u_next);
        core::mem::swap(&mut self.v, &mut self.v_next);

        if growth > 0.0 {
            self.scale *= float::exp(growth * dt);
            if !matches!(self.domain.kind, crate::domain::DomainKind::Plane { .. }) {
                self.rebuild_metric_cache();
            }
        }
        self.elapsed += dt;
        self.refresh_state();
        Ok(())
    }

    pub(crate) fn refresh_state(&mut self) {
        let field = self.activator_field();
        let n = field.len();
        let mut min_v_vec = F64x2::splat(f64::INFINITY);
        let mut max_v_vec = F64x2::splat(f64::NEG_INFINITY);
        let mut sum = 0.0_f64;
        let mut i = 0;
        while i + 2 <= n {
            let a = field[i];
            let b = field[i + 1];
            let v = F64x2::new(a, b);
            min_v_vec = min_v_vec.min(v);
            max_v_vec = max_v_vec.max(v);
            sum += a;
            sum += b;
            i += 2;
        }
        let [mn0, mn1] = min_v_vec.to_array();
        let [mx0, mx1] = max_v_vec.to_array();
        let mut min_v = if mn0 < mn1 { mn0 } else { mn1 };
        let mut max_v = if mx0 > mx1 { mx0 } else { mx1 };
        if i < n {
            let val = field[i];
            if val < min_v {
                min_v = val;
            }
            if val > max_v {
                max_v = val;
            }
            sum += val;
        }
        let mean = if field.is_empty() {
            0.0
        } else {
            sum / (field.len() as f64)
        };
        let contrast = if min_v.is_finite() && max_v.is_finite() {
            max_v - min_v
        } else {
            0.0
        };
        self.state = PatternState {
            elapsed: self.elapsed,
            scale: self.scale,
            min_activator: min_v,
            max_activator: max_v,
            contrast,
            mean_activator: mean,
        };
    }
}

impl Simulation for Pattern {
    type State = PatternState;
    type Input = PatternInput;

    fn step(&mut self, dt: Seconds) {
        let _ = self.step_dt(dt.get());
    }

    fn apply(&mut self, input: Self::Input) {
        match input {
            PatternInput::SetModel(m) => {
                self.model = m;
                self.refresh_state();
            }
            PatternInput::SetGrowthRate(r) => {
                if check_non_negative("growth_rate", r).is_ok() {
                    self.domain.growth_rate = r;
                }
            }
            PatternInput::PaintSpot { u, v, radius } => {
                self.seed_spot(u, v, radius);
            }
            PatternInput::AddNoise { amplitude } => {
                self.seed_noise(amplitude);
            }
        }
    }

    fn state(&self) -> &Self::State {
        &self.state
    }
}

impl Snapshot for Pattern {
    type Snapshot = PatternSnapshot;

    fn snapshot(&self) -> Self::Snapshot {
        PatternSnapshot {
            model: self.model,
            domain: self.domain,
            u: self.u.clone(),
            v: self.v.clone(),
            elapsed: self.elapsed,
            scale: self.scale,
            rng: self.rng.clone(),
            state: self.state.clone(),
        }
    }

    fn restore(&mut self, snapshot: &Self::Snapshot) {
        self.model = snapshot.model;
        self.domain = snapshot.domain;
        self.u.clone_from(&snapshot.u);
        self.v.clone_from(&snapshot.v);
        self.u_next.resize(self.u.len(), 0.0);
        self.v_next.resize(self.v.len(), 0.0);
        self.r_left.resize(self.domain.width, 0.0);
        self.r_right.resize(self.domain.width, 0.0);
        self.inv_dy2_col.resize(self.domain.width, 0.0);
        self.elapsed = snapshot.elapsed;
        self.scale = snapshot.scale;
        self.rng = snapshot.rng.clone();
        self.state = snapshot.state.clone();
        self.rebuild_metric_cache();
    }
}
