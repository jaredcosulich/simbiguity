//! Three-species Conservatory garden food chain (aphids, ladybirds, birds) with
//! logistic prey carrying capacity and a hard single-individual extinction floor.

use simbiguity_core::{Seconds, Simulation, Snapshot};

use crate::error::LifeError;

/// Minimum viable population: any species falling strictly below `1.0`
/// individual is extinct and clamped permanently to `0.0`.
pub const EXTINCTION_THRESHOLD: f64 = 1.0;

/// Standard Conservatory growing-season length, in days.
pub const DEFAULT_SEASON_DAYS: f64 = 90.0;

/// Maximum internal RK4 substep (in days) for the three-species garden solver.
const MAX_GARDEN_SUBSTEP_DAYS: f64 = 0.05;

/// Ecological parameters for the three-species garden food chain:
///
/// - Aphids (`A`): `dA/dt = r·A·(1 − A/K) − β_AL·A·L`
/// - Ladybirds (`L`): `dL/dt = δ_LA·A·L − γ_L·L − β_LB·L·B`
/// - Birds (`B`): `dB/dt = δ_BL·L·B − γ_B·B`
///
/// Citations and parameter provenance:
/// - Aphid intrinsic growth rate `r = 0.35 day⁻¹`: anchored to greenhouse rose
///   and bean aphid (*Aphis fabae* / *Macrosiphum rosae*) intrinsic rates of
///   increase `r_m ≈ 0.25–0.45 day⁻¹` at `20 °C` in A. F. G. Dixon, *Aphid
///   Ecology*, 2nd ed. (Chapman & Hall, 1998).
/// - Ladybird predation and conversion (`β_AL = 0.007`, `δ_LA = 0.0003`):
///   illustrative garden-bed encounter and numerical-response rates scaled to a
///   `K = 2 000`-aphid Conservatory bed, informed by I. Hodek & A. Honěk,
///   *Ecology of Coccinellidae* (Kluwer, 1996).
/// - Top-predator bird foraging and departure (`β_LB = 0.02`, `δ_BL = 0.002`,
///   `γ_B = 0.07`): illustrative garden-scale rates producing an interior
///   coexistence balance around `(A*, L*, B*) = (600, 35, 4)`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GardenParams {
    /// Aphid intrinsic growth rate `r > 0` (`day⁻¹`; cited: Dixon 1998).
    pub aphid_growth_rate: f64,
    /// Aphid carrying capacity `K > 0` (individuals; illustrative garden bed).
    pub aphid_capacity: f64,
    /// Ladybird per-capita predation rate on aphids `β_AL > 0` (`(ladybird·day)⁻¹`, illustrative).
    pub ladybird_predation: f64,
    /// Ladybird reproduction per aphid eaten `δ_LA > 0` (`ladybird/(aphid·day)`, illustrative).
    pub ladybird_conversion: f64,
    /// Ladybird per-capita natural mortality/dispersal rate `γ_L > 0` (`day⁻¹`, illustrative).
    pub ladybird_mortality: f64,
    /// Bird per-capita predation rate on ladybirds `β_LB > 0` (`(bird·day)⁻¹`, illustrative).
    pub bird_predation: f64,
    /// Bird recruitment/retention per ladybird eaten `δ_BL > 0` (`bird/(ladybird·day)`, illustrative).
    pub bird_conversion: f64,
    /// Bird per-capita departure/mortality rate `γ_B > 0` (`day⁻¹`, illustrative).
    pub bird_mortality: f64,
}

impl GardenParams {
    /// Default Conservatory garden parameters with interior coexistence at
    /// `(aphids, ladybirds, birds) = (600, 35, 4)`.
    pub const fn conservatory() -> Self {
        Self {
            aphid_growth_rate: 0.35,
            aphid_capacity: 2000.0,
            ladybird_predation: 0.007,
            ladybird_conversion: 0.0003,
            ladybird_mortality: 0.10,
            bird_predation: 0.02,
            bird_conversion: 0.002,
            bird_mortality: 0.07,
        }
    }

    /// Validates that every rate and the carrying capacity are finite and strictly positive.
    pub fn validate(self) -> Result<Self, LifeError> {
        if !self.aphid_growth_rate.is_finite() || self.aphid_growth_rate <= 0.0 {
            return Err(LifeError::InvalidParameter("aphid_growth_rate"));
        }
        if !self.aphid_capacity.is_finite() || self.aphid_capacity <= 0.0 {
            return Err(LifeError::InvalidParameter("aphid_capacity"));
        }
        if !self.ladybird_predation.is_finite() || self.ladybird_predation <= 0.0 {
            return Err(LifeError::InvalidParameter("ladybird_predation"));
        }
        if !self.ladybird_conversion.is_finite() || self.ladybird_conversion <= 0.0 {
            return Err(LifeError::InvalidParameter("ladybird_conversion"));
        }
        if !self.ladybird_mortality.is_finite() || self.ladybird_mortality <= 0.0 {
            return Err(LifeError::InvalidParameter("ladybird_mortality"));
        }
        if !self.bird_predation.is_finite() || self.bird_predation <= 0.0 {
            return Err(LifeError::InvalidParameter("bird_predation"));
        }
        if !self.bird_conversion.is_finite() || self.bird_conversion <= 0.0 {
            return Err(LifeError::InvalidParameter("bird_conversion"));
        }
        if !self.bird_mortality.is_finite() || self.bird_mortality <= 0.0 {
            return Err(LifeError::InvalidParameter("bird_mortality"));
        }
        Ok(self)
    }
}

/// Observable state of a [`Garden`] simulation.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GardenState {
    /// Ecological rate constants and carrying capacity.
    pub params: GardenParams,
    /// Current aphid count (`0.0` if extinct, otherwise `>= 1.0`).
    pub aphids: f64,
    /// Current ladybird count (`0.0` if extinct, otherwise `>= 1.0`).
    pub ladybirds: f64,
    /// Current bird count (`0.0` if extinct, otherwise `>= 1.0`).
    pub birds: f64,
    /// Elapsed simulated time in days.
    pub time: f64,
    /// Number of steps taken.
    pub steps: u64,
}

impl GardenState {
    /// Returns `true` if all three trophic levels remain at or above [`EXTINCTION_THRESHOLD`].
    pub fn all_alive(&self) -> bool {
        self.aphids >= EXTINCTION_THRESHOLD
            && self.ladybirds >= EXTINCTION_THRESHOLD
            && self.birds >= EXTINCTION_THRESHOLD
    }

    /// Returns `true` if at least one species has fallen to extinction (`0.0`).
    pub fn any_extinct(&self) -> bool {
        !self.all_alive()
    }
}

/// Inputs accepted by [`Garden`] via [`Simulation::apply`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum GardenInput {
    /// Resets the three species counts (applying the `< 1.0` extinction floor) and zeroes time.
    SetPopulations {
        /// Starting aphid count (`>= 0`).
        aphids: f64,
        /// Starting ladybird count (`>= 0`).
        ladybirds: f64,
        /// Starting bird count (`>= 0`).
        birds: f64,
    },
    /// Replaces the ecological rate parameters if valid.
    SetParams(GardenParams),
}

/// Deterministic three-species garden food chain implementing [`Simulation`] and [`Snapshot`].
#[derive(Debug, Clone, PartialEq)]
pub struct Garden {
    state: GardenState,
}

impl Garden {
    /// Creates a garden simulation with `params` and starting populations
    /// `(aphids, ladybirds, birds)`. Any initial count strictly below `1.0` is
    /// treated as extinct (`0.0`).
    pub fn new(
        params: GardenParams,
        aphids: f64,
        ladybirds: f64,
        birds: f64,
    ) -> Result<Garden, LifeError> {
        let params = params.validate()?;
        if !aphids.is_finite() || aphids < 0.0 {
            return Err(LifeError::InvalidParameter("aphids"));
        }
        if !ladybirds.is_finite() || ladybirds < 0.0 {
            return Err(LifeError::InvalidParameter("ladybirds"));
        }
        if !birds.is_finite() || birds < 0.0 {
            return Err(LifeError::InvalidParameter("birds"));
        }
        Ok(Garden {
            state: GardenState {
                params,
                aphids: absorb_extinction(aphids),
                ladybirds: absorb_extinction(ladybirds),
                birds: absorb_extinction(birds),
                time: 0.0,
                steps: 0,
            },
        })
    }

    /// Creates a Conservatory garden using [`GardenParams::conservatory`].
    pub fn conservatory(aphids: f64, ladybirds: f64, birds: f64) -> Result<Garden, LifeError> {
        Self::new(GardenParams::conservatory(), aphids, ladybirds, birds)
    }

    /// A resilient, well-balanced starting garden (`520` aphids, `32` ladybirds,
    /// `4` birds) where all three species persist through a 90-day season.
    pub fn balanced() -> Result<Garden, LifeError> {
        Self::conservatory(520.0, 32.0, 4.0)
    }

    /// A top-heavy garden (`520` aphids, `4` ladybirds, `28` birds) where excess
    /// birds drive ladybirds extinct (`< 1.0 → 0.0`), releasing aphids to surge
    /// to their carrying capacity.
    pub fn collapsed() -> Result<Garden, LifeError> {
        Self::conservatory(520.0, 4.0, 28.0)
    }

    /// Current aphid population.
    pub fn aphids(&self) -> f64 {
        self.state.aphids
    }

    /// Current ladybird population.
    pub fn ladybirds(&self) -> f64 {
        self.state.ladybirds
    }

    /// Current bird population.
    pub fn birds(&self) -> f64 {
        self.state.birds
    }

    /// Elapsed simulated time, in days.
    pub fn time(&self) -> f64 {
        self.state.time
    }

    /// Interior coexistence equilibrium `(aphids*, ladybirds*, birds*)` for the
    /// active parameters.
    pub fn equilibrium(&self) -> (f64, f64, f64) {
        let p = &self.state.params;
        let l_star = p.bird_mortality / p.bird_conversion;
        let a_star = (p.aphid_capacity
            * (1.0 - (p.ladybird_predation * l_star) / p.aphid_growth_rate))
            .max(0.0);
        let b_star =
            ((p.ladybird_conversion * a_star - p.ladybird_mortality) / p.bird_predation).max(0.0);
        (a_star, l_star, b_star)
    }

    /// Advances the garden food chain by `dt` (in days) using RK4 and enforcing
    /// the [`EXTINCTION_THRESHOLD`] after every substep.
    pub fn try_step(&mut self, dt: Seconds) -> Result<(), LifeError> {
        if !dt.0.is_finite() || dt.0 < 0.0 {
            return Err(LifeError::InvalidTimeStep);
        }
        if dt.0 == 0.0 {
            return Ok(());
        }
        let substeps = ((dt.0 / MAX_GARDEN_SUBSTEP_DAYS) as usize).saturating_add(1);
        let h = dt.0 / (substeps as f64);
        let p = self.state.params;
        let mut a = absorb_extinction(self.state.aphids);
        let mut l = absorb_extinction(self.state.ladybirds);
        let mut b = absorb_extinction(self.state.birds);

        for _ in 0..substeps {
            let (na, nl, nb) = rk4_garden_step(&p, a, l, b, h);
            a = absorb_extinction(na);
            l = absorb_extinction(nl);
            b = absorb_extinction(nb);
        }

        self.state.aphids = a;
        self.state.ladybirds = l;
        self.state.birds = b;
        self.state.time += dt.0;
        self.state.steps += 1;
        Ok(())
    }
}

fn absorb_extinction(pop: f64) -> f64 {
    if pop < EXTINCTION_THRESHOLD {
        0.0
    } else {
        pop
    }
}

fn garden_derivatives(p: &GardenParams, a: f64, l: f64, b: f64) -> (f64, f64, f64) {
    let a = if a <= 0.0 { 0.0 } else { a };
    let l = if l <= 0.0 { 0.0 } else { l };
    let b = if b <= 0.0 { 0.0 } else { b };

    let da = if a == 0.0 {
        0.0
    } else {
        p.aphid_growth_rate * a * (1.0 - a / p.aphid_capacity) - p.ladybird_predation * a * l
    };
    let dl = if l == 0.0 {
        0.0
    } else {
        p.ladybird_conversion * a * l - p.ladybird_mortality * l - p.bird_predation * l * b
    };
    let db = if b == 0.0 {
        0.0
    } else {
        p.bird_conversion * l * b - p.bird_mortality * b
    };
    (da, dl, db)
}

fn rk4_garden_step(p: &GardenParams, a: f64, l: f64, b: f64, h: f64) -> (f64, f64, f64) {
    let (k1a, k1l, k1b) = garden_derivatives(p, a, l, b);
    let (k2a, k2l, k2b) =
        garden_derivatives(p, a + 0.5 * h * k1a, l + 0.5 * h * k1l, b + 0.5 * h * k1b);
    let (k3a, k3l, k3b) =
        garden_derivatives(p, a + 0.5 * h * k2a, l + 0.5 * h * k2l, b + 0.5 * h * k2b);
    let (k4a, k4l, k4b) = garden_derivatives(p, a + h * k3a, l + h * k3l, b + h * k3b);

    let na = if a == 0.0 {
        0.0
    } else {
        a + (h / 6.0) * (k1a + 2.0 * k2a + 2.0 * k3a + k4a)
    };
    let nl = if l == 0.0 {
        0.0
    } else {
        l + (h / 6.0) * (k1l + 2.0 * k2l + 2.0 * k3l + k4l)
    };
    let nb = if b == 0.0 {
        0.0
    } else {
        b + (h / 6.0) * (k1b + 2.0 * k2b + 2.0 * k3b + k4b)
    };
    (na, nl, nb)
}

impl Simulation for Garden {
    type State = GardenState;
    type Input = GardenInput;

    fn step(&mut self, dt: Seconds) {
        let _ = self.try_step(dt);
    }

    fn apply(&mut self, input: GardenInput) {
        match input {
            GardenInput::SetPopulations {
                aphids,
                ladybirds,
                birds,
            } => {
                if aphids.is_finite()
                    && aphids >= 0.0
                    && ladybirds.is_finite()
                    && ladybirds >= 0.0
                    && birds.is_finite()
                    && birds >= 0.0
                {
                    self.state.aphids = absorb_extinction(aphids);
                    self.state.ladybirds = absorb_extinction(ladybirds);
                    self.state.birds = absorb_extinction(birds);
                    self.state.time = 0.0;
                    self.state.steps = 0;
                }
            }
            GardenInput::SetParams(params) => {
                if let Ok(valid) = params.validate() {
                    self.state.params = valid;
                }
            }
        }
    }

    fn state(&self) -> &GardenState {
        &self.state
    }
}

impl Snapshot for Garden {
    type Snapshot = Garden;

    fn snapshot(&self) -> Garden {
        self.clone()
    }

    fn restore(&mut self, snapshot: &Garden) {
        *self = snapshot.clone();
    }
}
