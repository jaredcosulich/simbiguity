//! Wilson–Cowan (1972) excitatory–inhibitory neural population model.
//!
//! Models the fraction of active excitatory (`E`) and inhibitory (`I`) neurons
//! in a local cortical patch:
//!
//! `τ_e dE/dt = −E + (k_e − r_e E) · S_e(c₁ E − c₂ I + P)`
//! `τ_i dI/dt = −I + (k_i − r_i I) · S_i(c₃ E − c₄ I + Q)`
//!
//! with baseline-shifted logistic firing-rate responses
//! `S(x) = 1 / (1 + exp(−a (x − θ))) − 1 / (1 + exp(a θ))` and refractory
//! ceilings `k = 1 − 1 / (1 + exp(a θ))`, so `(E, I) = (0, 0)` is an exact
//! resting state when `P = Q = 0`.
//!
//! Reference: Wilson & Cowan (1972), *Excitatory and inhibitory interactions
//! in localized populations of model neurons*, Biophysical Journal
//! 12(1):1–24.

use simbiguity_core::{Rng, Seconds, Simulation, Snapshot};
use simbiguity_math::float;

use crate::error::{check_finite, check_non_negative, check_positive, RhythmsError};

/// Maximum internal RK4 substep (seconds) for stiff time constants.
const MAX_SUBSTEP: f64 = 0.002;

/// Parameters for a [`WilsonCowan`] excitatory–inhibitory population pair.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WilsonCowanParams {
    /// Excitatory population time constant `τ_e` in seconds.
    pub tau_e: f64,
    /// Inhibitory population time constant `τ_i` in seconds.
    pub tau_i: f64,
    /// Excitatory-to-excitatory synaptic weight `c₁`.
    pub c_ee: f64,
    /// Inhibitory-to-excitatory synaptic weight `c₂`.
    pub c_ei: f64,
    /// Excitatory-to-inhibitory synaptic weight `c₃`.
    pub c_ie: f64,
    /// Inhibitory-to-inhibitory synaptic weight `c₄`.
    pub c_ii: f64,
    /// Excitatory sigmoid gain `a_e`.
    pub a_e: f64,
    /// Excitatory sigmoid threshold `θ_e`.
    pub theta_e: f64,
    /// Inhibitory sigmoid gain `a_i`.
    pub a_i: f64,
    /// Inhibitory sigmoid threshold `θ_i`.
    pub theta_i: f64,
    /// Excitatory refractory scaling `r_e ≥ 0`.
    pub r_e: f64,
    /// Inhibitory refractory scaling `r_i ≥ 0`.
    pub r_i: f64,
    /// External drive `P` to the excitatory population.
    pub p_ext: f64,
    /// External drive `Q` to the inhibitory population.
    pub q_ext: f64,
    /// Additive Euler–Maruyama noise amplitude `σ ≥ 0` (per √s).
    pub noise: f64,
}

impl WilsonCowanParams {
    /// Classic Wilson & Cowan (1972, Fig. 11) limit-cycle parameter set with
    /// physiological 8 ms time constants (`τ_e = τ_i = 0.008 s`).
    pub fn oscillatory() -> Self {
        Self {
            tau_e: 0.008,
            tau_i: 0.008,
            c_ee: 16.0,
            c_ei: 12.0,
            c_ie: 15.0,
            c_ii: 3.0,
            a_e: 1.3,
            theta_e: 4.0,
            a_i: 2.0,
            theta_i: 3.7,
            r_e: 1.0,
            r_i: 1.0,
            p_ext: 1.25,
            q_ext: 0.0,
            noise: 0.0,
        }
    }

    /// Validates that every parameter is finite and in its physical domain.
    pub fn validate(&self) -> Result<(), RhythmsError> {
        check_positive("tau_e", self.tau_e)?;
        check_positive("tau_i", self.tau_i)?;
        check_finite("c_ee", self.c_ee)?;
        check_finite("c_ei", self.c_ei)?;
        check_finite("c_ie", self.c_ie)?;
        check_finite("c_ii", self.c_ii)?;
        check_positive("a_e", self.a_e)?;
        check_finite("theta_e", self.theta_e)?;
        check_positive("a_i", self.a_i)?;
        check_finite("theta_i", self.theta_i)?;
        check_non_negative("r_e", self.r_e)?;
        check_non_negative("r_i", self.r_i)?;
        check_finite("p_ext", self.p_ext)?;
        check_finite("q_ext", self.q_ext)?;
        check_non_negative("noise", self.noise)?;
        Ok(())
    }
}

impl Default for WilsonCowanParams {
    fn default() -> Self {
        Self::oscillatory()
    }
}

/// Evaluates the baseline-shifted Wilson–Cowan sigmoid `S(x)` and its upper
/// asymptote `k = 1 − 1 / (1 + exp(a θ))`.
pub fn wilson_cowan_sigmoid(x: f64, a: f64, theta: f64) -> (f64, f64) {
    let base = logistic(-a * theta);
    let s = logistic(a * (x - theta)) - base;
    (s, 1.0 - base)
}

#[inline]
fn logistic(z: f64) -> f64 {
    let clamped = z.clamp(-60.0, 60.0);
    1.0 / (1.0 + float::exp(-clamped))
}

/// Observable state of a [`WilsonCowan`] population model.
#[derive(Debug, Clone, PartialEq)]
pub struct WilsonCowanState {
    /// Elapsed simulation time in seconds.
    pub time: f64,
    /// Excitatory population activity `E ∈ [0, 1]`.
    pub excitatory: f64,
    /// Inhibitory population activity `I ∈ [0, 1]`.
    pub inhibitory: f64,
    /// Active model parameters.
    pub params: WilsonCowanParams,
}

/// Control inputs applied to a [`WilsonCowan`] simulation between steps.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum WilsonCowanInput {
    /// Sets external drives `(P, Q)` to excitatory and inhibitory populations.
    SetDrives {
        /// External excitatory drive `P`.
        p_ext: f64,
        /// External inhibitory drive `Q`.
        q_ext: f64,
    },
    /// Sets additive noise amplitude `σ ≥ 0`.
    SetNoise(f64),
}

/// Excitatory–inhibitory neural population model integrated by fixed-step RK4
/// with optional Euler–Maruyama noise.
#[derive(Debug, Clone, PartialEq)]
pub struct WilsonCowan {
    state: WilsonCowanState,
    rng: Rng,
}

impl WilsonCowan {
    /// Creates a Wilson–Cowan population starting from `(E, I) = (0.1, 0.05)`.
    pub fn new(params: WilsonCowanParams, seed: u64) -> Result<Self, RhythmsError> {
        Self::with_initial(params, 0.1, 0.05, seed)
    }

    /// Creates a Wilson–Cowan population with explicit initial activities.
    pub fn with_initial(
        params: WilsonCowanParams,
        excitatory: f64,
        inhibitory: f64,
        seed: u64,
    ) -> Result<Self, RhythmsError> {
        params.validate()?;
        check_finite("excitatory", excitatory)?;
        check_finite("inhibitory", inhibitory)?;
        Ok(Self {
            state: WilsonCowanState {
                time: 0.0,
                excitatory,
                inhibitory,
                params,
            },
            rng: Rng::new(seed),
        })
    }

    /// Advances the population by a validated positive step `dt` (seconds).
    pub fn try_step(&mut self, dt: Seconds) -> Result<(), RhythmsError> {
        let h = dt.get();
        if !h.is_finite() || h <= 0.0 {
            return Err(RhythmsError::NonPositiveStep(h));
        }
        self.step_unchecked(h);
        Ok(())
    }

    fn rhs(&self, e: f64, i: f64) -> (f64, f64) {
        let p = &self.state.params;
        let (se, ke) = wilson_cowan_sigmoid(p.c_ee * e - p.c_ei * i + p.p_ext, p.a_e, p.theta_e);
        let (si, ki) = wilson_cowan_sigmoid(p.c_ie * e - p.c_ii * i + p.q_ext, p.a_i, p.theta_i);
        let de = (-e + (ke - p.r_e * e) * se) / p.tau_e;
        let di = (-i + (ki - p.r_i * i) * si) / p.tau_i;
        (de, di)
    }

    fn substep(&mut self, h: f64) {
        let (e, i) = (self.state.excitatory, self.state.inhibitory);
        let (k1_e, k1_i) = self.rhs(e, i);
        let (k2_e, k2_i) = self.rhs(e + 0.5 * h * k1_e, i + 0.5 * h * k1_i);
        let (k3_e, k3_i) = self.rhs(e + 0.5 * h * k2_e, i + 0.5 * h * k2_i);
        let (k4_e, k4_i) = self.rhs(e + h * k3_e, i + h * k3_i);

        let mut next_e = e + (h / 6.0) * (k1_e + 2.0 * k2_e + 2.0 * k3_e + k4_e);
        let mut next_i = i + (h / 6.0) * (k1_i + 2.0 * k2_i + 2.0 * k3_i + k4_i);

        if self.state.params.noise > 0.0 {
            let scale = self.state.params.noise * float::sqrt(h);
            next_e += scale * self.rng.normal();
            next_i += scale * self.rng.normal();
        }

        self.state.excitatory = next_e.clamp(0.0, 1.0);
        self.state.inhibitory = next_i.clamp(0.0, 1.0);
        self.state.time += h;
    }

    fn step_unchecked(&mut self, h: f64) {
        let n = if h > MAX_SUBSTEP {
            float::floor(h / MAX_SUBSTEP) as usize + 1
        } else {
            1
        };
        let sub_h = h / (n as f64);
        for _ in 0..n {
            self.substep(sub_h);
        }
    }
}

impl Simulation for WilsonCowan {
    type State = WilsonCowanState;
    type Input = WilsonCowanInput;

    fn step(&mut self, dt: Seconds) {
        let h = dt.get();
        if h.is_finite() && h > 0.0 {
            self.step_unchecked(h);
        }
    }

    fn apply(&mut self, input: Self::Input) {
        match input {
            WilsonCowanInput::SetDrives { p_ext, q_ext }
                if p_ext.is_finite() && q_ext.is_finite() =>
            {
                self.state.params.p_ext = p_ext;
                self.state.params.q_ext = q_ext;
            }
            WilsonCowanInput::SetNoise(sigma) if sigma.is_finite() && sigma >= 0.0 => {
                self.state.params.noise = sigma;
            }
            _ => {}
        }
    }

    fn state(&self) -> &Self::State {
        &self.state
    }
}

impl Snapshot for WilsonCowan {
    type Snapshot = WilsonCowan;

    fn snapshot(&self) -> Self::Snapshot {
        self.clone()
    }

    fn restore(&mut self, snapshot: &Self::Snapshot) {
        *self = snapshot.clone();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The Wilson-Cowan sigmoid vanishes at zero input, keeps the zero rest
    /// state stationary with zero external drive, validates parameters, and
    /// clamps noisy activity to `[0, 1]`.
    #[test]
    fn sigmoid_rest_state_validation_and_substepping() {
        let (s0, k) = wilson_cowan_sigmoid(0.0, 1.3, 4.0);
        assert!(s0.abs() < 1e-12);
        assert!(k > 0.9 && k < 1.0);

        let bad = WilsonCowanParams {
            tau_e: 0.0,
            ..Default::default()
        };
        assert!(bad.validate().is_err());

        let mut wc = WilsonCowan::with_initial(WilsonCowanParams::oscillatory(), 0.0, 0.0, 9)
            .expect("valid WC");
        assert!(wc.try_step(Seconds(0.0)).is_err());
        wc.apply(WilsonCowanInput::SetDrives {
            p_ext: 0.0,
            q_ext: 0.0,
        });
        wc.try_step(Seconds(0.01)).unwrap();
        assert!(wc.state().excitatory.abs() < 1e-12);
        assert!(wc.state().inhibitory.abs() < 1e-12);

        wc.apply(WilsonCowanInput::SetDrives {
            p_ext: 1.25,
            q_ext: 0.0,
        });
        wc.apply(WilsonCowanInput::SetNoise(0.05));
        wc.apply(WilsonCowanInput::SetNoise(-1.0));
        wc.step(Seconds(0.01));
        assert!(wc.state().excitatory >= 0.0 && wc.state().excitatory <= 1.0);
    }
}
