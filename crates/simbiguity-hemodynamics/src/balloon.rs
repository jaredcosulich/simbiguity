//! Four-state Balloon–Windkessel model of the BOLD fMRI response
//! (Buxton, Wong & Frank 1998; Friston et al. 2000; Stephan et al. 2007).
//!
//! State variables (all dimensionless and normalised to resting baseline `1.0`,
//! except vasodilatory signal `s` which rests at `0.0`):
//! - `s`: flow-inducing vasodilatory signal (`s⁻¹`)
//! - `f`: regional cerebral blood flow (`f / f₀`)
//! - `v`: venous blood volume (`v / v₀`)
//! - `q`: total deoxyhaemoglobin content (`q / q₀`)
//!
//! Governing ODEs (Friston et al. 2000):
//! - `ds/dt = efficacy * u(t) - kappa * s - gamma * (f - 1)`
//! - `df/dt = s`
//! - `dv/dt = (f - v^(1 / alpha)) / tau_0`
//! - `dq/dt = (f * E(f, E0) / E0 - v^(1 / alpha) * q / v) / tau_0`
//!   where `E(f, E0) = 1 - (1 - E0)^(1 / f)`.
//!
//! BOLD signal (Stephan et al. 2007) at magnetic field strength `B0` (Tesla):
//! - `BOLD = V0 * [k1 * (1 - q) + k2 * (1 - q / v) + k3 * (1 - v)]`
//!
//! Integrated with classical 4th-order Runge–Kutta (RK4) using only
//! [`simbiguity_math::float`] for cross-platform bit-identical determinism.

use simbiguity_core::{Seconds, Simulation, Snapshot};
use simbiguity_math::float;

use crate::error::{
    check_positive_param, check_positive_step, check_positive_tc, check_positive_volume,
    HemodynamicsError,
};

/// Minimum strictly positive floor for normalised flow and volume inside
/// fractional powers so extreme inputs cannot yield `NaN`.
const STATE_FLOOR: f64 = 1e-6;

/// Parameters of the Balloon–Windkessel model and BOLD observation equation.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BalloonParams {
    /// Vasodilatory signal decay rate `κ` in `s⁻¹` (Friston 2000 default `0.65`).
    pub kappa: f64,
    /// Autoregulatory flow feedback rate `γ` in `s⁻¹` (Friston 2000 default `0.41`).
    pub gamma: f64,
    /// Mean venous transit time `τ₀` in seconds (Friston 2000 default `0.98` s).
    pub tau_0_s: f64,
    /// Grubb's vessel stiffness exponent `α` (default `0.32`; steady `v = f^α`).
    pub alpha: f64,
    /// Resting oxygen extraction fraction `E₀` in `(0, 1)` (Friston 2000 default `0.34`).
    pub e0: f64,
    /// Neural efficacy `ε` scaling input `u(t)` into `ds/dt` (default `1.0`).
    pub neural_efficacy: f64,
    /// Resting venous blood volume fraction `V₀` (Stephan 2007 default `0.04`).
    pub resting_volume_fraction: f64,
    /// Magnetic field strength `B₀` in Tesla (default `3.0` T).
    pub field_strength_t: f64,
    /// MRI echo time `TE` in seconds (default `0.03` s at 3 T).
    pub echo_time_s: f64,
    /// Intra-to-extravascular signal ratio `ε_iv` (Stephan 2007 default `0.5`).
    pub intra_extra_ratio: f64,
}

impl Default for BalloonParams {
    fn default() -> Self {
        Self::friston_3t()
    }
}

impl BalloonParams {
    /// Friston (2000) priors with Grubb `α = 0.32` and Stephan (2007) BOLD at `3.0` T (`TE = 30 ms`).
    pub const fn friston_3t() -> Self {
        Self {
            kappa: 0.65,
            gamma: 0.41,
            tau_0_s: 0.98,
            alpha: 0.32,
            e0: 0.34,
            neural_efficacy: 1.0,
            resting_volume_fraction: 0.04,
            field_strength_t: 3.0,
            echo_time_s: 0.03,
            intra_extra_ratio: 0.5,
        }
    }

    /// Friston (2000) priors with Stephan (2007) BOLD at `1.5` T (`TE = 40 ms`).
    pub const fn friston_1_5t() -> Self {
        Self {
            field_strength_t: 1.5,
            echo_time_s: 0.04,
            ..Self::friston_3t()
        }
    }

    /// Validates all parameters, returning `Err` if any time constant or
    /// physical bound is invalid.
    pub fn validate(&self) -> Result<(), HemodynamicsError> {
        check_positive_tc("kappa", self.kappa)?;
        check_positive_tc("gamma", self.gamma)?;
        check_positive_tc("tau_0_s", self.tau_0_s)?;
        check_positive_param("alpha", self.alpha)?;
        if !self.e0.is_finite() || self.e0 <= 0.0 || self.e0 >= 1.0 {
            return Err(HemodynamicsError::InvalidExtractionFraction(self.e0));
        }
        check_positive_param("neural_efficacy", self.neural_efficacy)?;
        check_positive_param("resting_volume_fraction", self.resting_volume_fraction)?;
        check_positive_param("field_strength_t", self.field_strength_t)?;
        check_positive_tc("echo_time_s", self.echo_time_s)?;
        check_positive_param("intra_extra_ratio", self.intra_extra_ratio)?;
        Ok(())
    }

    /// Documented maximum stable RK4 time step in seconds.
    ///
    /// Bounded conservatively at `0.25` of the fastest linearised time scale
    /// `min(α τ₀, τ₀, 1/κ, 1/√γ)` (well below the RK4 real-axis stability
    /// ceiling of `2.785 / |λ_max|`). For the Friston defaults this is
    /// approximately `0.078 s`.
    pub fn max_stable_dt(&self) -> Seconds {
        let t_vol = self.alpha * self.tau_0_s;
        let t_q = self.tau_0_s;
        let t_s = 1.0 / self.kappa;
        let t_f = 1.0 / float::sqrt(self.gamma);
        let fastest = t_vol.min(t_q).min(t_s).min(t_f);
        Seconds(0.25 * fastest)
    }

    /// Computes Stephan et al. (2007) BOLD coefficients `(k1, k2, k3)` at
    /// `self.field_strength_t` and `self.echo_time_s`.
    pub fn bold_coefficients(&self) -> (f64, f64, f64) {
        // Frequency offset at the outer surface of a magnetised vessel:
        // 40.3 s⁻¹ at 1.5 T, scaling linearly with field strength B0.
        let nu_0 = 40.3 * (self.field_strength_t / 1.5);
        let r_0 = 25.0;
        let k1 = 4.3 * nu_0 * self.e0 * self.echo_time_s;
        let k2 = self.intra_extra_ratio * r_0 * self.e0 * self.echo_time_s;
        let k3 = 1.0 - self.intra_extra_ratio;
        (k1, k2, k3)
    }
}

/// Observable state of the Balloon–Windkessel model.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BalloonState {
    /// Elapsed simulation time in seconds.
    pub time_s: f64,
    /// Flow-inducing vasodilatory signal `s` (`0.0` at rest).
    pub signal: f64,
    /// Normalised regional cerebral blood flow `f` (`1.0` at rest).
    pub flow: f64,
    /// Normalised venous blood volume `v` (`1.0` at rest).
    pub volume: f64,
    /// Normalised deoxyhaemoglobin content `q` (`1.0` at rest).
    pub deoxy_hb: f64,
    /// Fractional BOLD signal change `ΔS / S₀` (`0.0` at rest).
    pub bold: f64,
}

impl BalloonState {
    /// Resting baseline state: `s = 0`, `f = v = q = 1`, `BOLD = 0`.
    pub const fn resting() -> Self {
        Self {
            time_s: 0.0,
            signal: 0.0,
            flow: 1.0,
            volume: 1.0,
            deoxy_hb: 1.0,
            bold: 0.0,
        }
    }

    /// Blood volume change of a region in millilitres given its resting blood
    /// volume `resting_volume_ml` (for example, to compute mass and torque on
    /// Mosso's balance in `simbiguity-physics`).
    pub fn volume_change_ml(&self, resting_volume_ml: f64) -> Result<f64, HemodynamicsError> {
        let v0 = check_positive_volume(resting_volume_ml)?;
        Ok((self.volume - 1.0) * v0)
    }
}

/// Input applied to a [`Balloon`] simulation before stepping.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum BalloonInput {
    /// Sets the instantaneous neural driving activity `u(t)` (dimensionless; `0.0` at rest).
    SetNeuralActivity(f64),
    /// Resets the vessel state to resting baseline (`s = 0, f = v = q = 1, u = 0`).
    Reset,
}

/// Four-state Balloon–Windkessel hemodynamic simulation.
#[derive(Debug, Clone, PartialEq)]
pub struct Balloon {
    params: BalloonParams,
    state: BalloonState,
    neural_activity: f64,
}

impl Default for Balloon {
    fn default() -> Self {
        Self::new()
    }
}

impl Balloon {
    /// Creates a new Balloon–Windkessel simulation at resting baseline with
    /// Friston (2000) / Stephan (2007) 3 T defaults.
    pub fn new() -> Self {
        Self {
            params: BalloonParams::friston_3t(),
            state: BalloonState::resting(),
            neural_activity: 0.0,
        }
    }

    /// Creates a new Balloon–Windkessel simulation with validated custom parameters.
    pub fn try_new(params: BalloonParams) -> Result<Self, HemodynamicsError> {
        params.validate()?;
        Ok(Self {
            params,
            state: BalloonState::resting(),
            neural_activity: 0.0,
        })
    }

    /// Active model parameters.
    pub const fn params(&self) -> &BalloonParams {
        &self.params
    }

    /// Current neural driving activity `u(t)`.
    pub const fn neural_activity(&self) -> f64 {
        self.neural_activity
    }

    /// Maximum stable single RK4 step in seconds.
    pub fn max_stable_dt(&self) -> Seconds {
        self.params.max_stable_dt()
    }

    /// Blood volume change in millilitres for a region whose resting blood
    /// volume is `resting_volume_ml`.
    pub fn volume_change_ml(&self, resting_volume_ml: f64) -> Result<f64, HemodynamicsError> {
        self.state.volume_change_ml(resting_volume_ml)
    }

    /// Computes the Stephan et al. (2007) BOLD signal for normalised `(v, q)`.
    pub fn bold_signal(&self, volume: f64, deoxy_hb: f64) -> f64 {
        let (k1, k2, k3) = self.params.bold_coefficients();
        let v = volume.max(STATE_FLOOR);
        self.params.resting_volume_fraction
            * (k1 * (1.0 - deoxy_hb) + k2 * (1.0 - deoxy_hb / v) + k3 * (1.0 - v))
    }

    /// Advances by a single checked RK4 step `dt`, returning an error if `dt`
    /// is non-positive or exceeds [`Self::max_stable_dt`].
    pub fn try_step(&mut self, dt: Seconds) -> Result<(), HemodynamicsError> {
        let h = check_positive_step(dt.get())?;
        let max_dt = self.max_stable_dt().get();
        if h > max_dt {
            return Err(HemodynamicsError::StepExceedsLimit { dt: h, max_dt });
        }
        self.rk4_step(h);
        Ok(())
    }

    /// Evaluates the four ODE derivatives `(ds/dt, df/dt, dv/dt, dq/dt)`.
    fn derivatives(&self, y: [f64; 4], u: f64) -> [f64; 4] {
        let [s, f, v, q] = y;
        let p = &self.params;
        let f_pos = f.max(STATE_FLOOR);
        let v_pos = v.max(STATE_FLOOR);

        let ds = p.neural_efficacy * u - p.kappa * s - p.gamma * (f - 1.0);
        let df = s;

        let outflow = float::powf(v_pos, 1.0 / p.alpha);
        let dv = (f_pos - outflow) / p.tau_0_s;

        // Oxygen extraction fraction E(f, E0) = 1 - (1 - E0)^(1 / f).
        let extraction = 1.0 - float::powf(1.0 - p.e0, 1.0 / f_pos);
        let dq = (f_pos * (extraction / p.e0) - outflow * (q / v_pos)) / p.tau_0_s;
        [ds, df, dv, dq]
    }

    fn rk4_step(&mut self, h: f64) {
        let u = self.neural_activity;
        let y0 = [
            self.state.signal,
            self.state.flow,
            self.state.volume,
            self.state.deoxy_hb,
        ];
        let k1 = self.derivatives(y0, u);
        let y1 = [
            y0[0] + 0.5 * h * k1[0],
            y0[1] + 0.5 * h * k1[1],
            y0[2] + 0.5 * h * k1[2],
            y0[3] + 0.5 * h * k1[3],
        ];
        let k2 = self.derivatives(y1, u);
        let y2 = [
            y0[0] + 0.5 * h * k2[0],
            y0[1] + 0.5 * h * k2[1],
            y0[2] + 0.5 * h * k2[2],
            y0[3] + 0.5 * h * k2[3],
        ];
        let k3 = self.derivatives(y2, u);
        let y3 = [
            y0[0] + h * k3[0],
            y0[1] + h * k3[1],
            y0[2] + h * k3[2],
            y0[3] + h * k3[3],
        ];
        let k4 = self.derivatives(y3, u);

        let s = y0[0] + (h / 6.0) * (k1[0] + 2.0 * k2[0] + 2.0 * k3[0] + k4[0]);
        let f = (y0[1] + (h / 6.0) * (k1[1] + 2.0 * k2[1] + 2.0 * k3[1] + k4[1])).max(STATE_FLOOR);
        let v = (y0[2] + (h / 6.0) * (k1[2] + 2.0 * k2[2] + 2.0 * k3[2] + k4[2])).max(STATE_FLOOR);
        let q = (y0[3] + (h / 6.0) * (k1[3] + 2.0 * k2[3] + 2.0 * k3[3] + k4[3])).max(STATE_FLOOR);

        self.state.time_s += h;
        self.state.signal = s;
        self.state.flow = f;
        self.state.volume = v;
        self.state.deoxy_hb = q;
        self.state.bold = self.bold_signal(v, q);
    }
}

impl Simulation for Balloon {
    type State = BalloonState;
    type Input = BalloonInput;

    fn step(&mut self, dt: Seconds) {
        let total = dt.get();
        if !total.is_finite() || total <= 0.0 {
            return;
        }
        let max_dt = self.max_stable_dt().get();
        let substeps = if total <= max_dt {
            1
        } else {
            (float::floor(total / max_dt) as usize) + 1
        };
        let h = total / substeps as f64;
        for _ in 0..substeps {
            self.rk4_step(h);
        }
    }

    fn apply(&mut self, input: BalloonInput) {
        match input {
            BalloonInput::SetNeuralActivity(u) => {
                if u.is_finite() {
                    self.neural_activity = u;
                }
            }
            BalloonInput::Reset => {
                self.state = BalloonState::resting();
                self.neural_activity = 0.0;
            }
        }
    }

    fn state(&self) -> &BalloonState {
        &self.state
    }
}

impl Snapshot for Balloon {
    type Snapshot = Balloon;

    fn snapshot(&self) -> Balloon {
        self.clone()
    }

    fn restore(&mut self, snapshot: &Balloon) {
        *self = snapshot.clone();
    }
}
