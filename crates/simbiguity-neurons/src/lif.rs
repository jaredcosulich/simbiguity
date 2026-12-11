//! Leaky integrate-and-fire (LIF) point neuron.
//!
//! Below threshold the membrane behaves like a parallel RC circuit (see the
//! circuits engine's `site/demos/rc-charging/` demo for the electrical
//! equivalent):
//!
//! ```text
//!   tau_m * dV/dt = -(V - V_rest) + R_m * I_ext
//! ```
//!
//! with membrane potential `V` in mV, membrane resistance `R_m` in MΩ,
//! injected current `I_ext` in nA (note `1 MΩ * 1 nA = 1 mV`), and membrane
//! time constant `tau_m = R_m * C_m` in ms.
//!
//! Whenever `V` reaches `V_threshold`, a spike is recorded, `V` resets to
//! `V_reset`, and the cell is held clamped for the absolute refractory period
//! `refractory_ms`. Exact exponential integration within each step makes the
//! subthreshold trajectory exact for constant current and tracks the exact
//! within-step crossing time.

use crate::error::{check_finite, check_non_negative, check_positive, NeuronError};
use simbiguity_core::{Rng, Seconds, Simulation, Snapshot};
use simbiguity_math::float;

/// Parameters of a leaky integrate-and-fire neuron.
///
/// Units: voltages in mV, resistance in MΩ, capacitance in nF, time constants
/// in ms, and currents in nA (`MΩ * nA = mV`, `MΩ * nF = ms`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LifParams {
    /// Resting membrane potential in mV (default `-70.0`).
    pub v_rest_mv: f64,
    /// Post-spike reset potential in mV (default `-70.0`).
    pub v_reset_mv: f64,
    /// Spike firing threshold in mV (default `-55.0`).
    pub v_threshold_mv: f64,
    /// Membrane resistance `R_m` in MΩ (default `10.0`).
    pub resistance_mohm: f64,
    /// Membrane time constant `tau_m = R_m * C_m` in ms (default `10.0`).
    pub tau_ms: f64,
    /// Absolute refractory period in ms (default `0.0`).
    pub refractory_ms: f64,
}

impl LifParams {
    /// Textbook LIF neuron: `V_rest = V_reset = -70 mV`, `V_th = -55 mV`,
    /// `R = 10 MΩ`, `tau = 10 ms`, no refractory period.
    ///
    /// Its rheobase current is `(V_th - V_rest) / R = 1.5 nA`, and at `2.0 nA`
    /// its inter-spike interval is `10 * ln(4) ≈ 13.863 ms` (`72.13 Hz`).
    pub const fn textbook() -> Self {
        Self {
            v_rest_mv: -70.0,
            v_reset_mv: -70.0,
            v_threshold_mv: -55.0,
            resistance_mohm: 10.0,
            tau_ms: 10.0,
            refractory_ms: 0.0,
        }
    }

    /// Validates all parameters and returns `self` or a [`NeuronError`].
    pub fn validate(&self) -> Result<(), NeuronError> {
        check_finite("v_rest_mv", self.v_rest_mv)?;
        check_finite("v_reset_mv", self.v_reset_mv)?;
        check_finite("v_threshold_mv", self.v_threshold_mv)?;
        check_positive("resistance_mohm", self.resistance_mohm)?;
        check_positive("tau_ms", self.tau_ms)?;
        check_non_negative("refractory_ms", self.refractory_ms)?;
        if self.v_threshold_mv <= self.v_reset_mv {
            return Err(NeuronError::InvalidThreshold {
                threshold_mv: self.v_threshold_mv,
                reset_mv: self.v_reset_mv,
            });
        }
        if self.v_threshold_mv <= self.v_rest_mv {
            return Err(NeuronError::InvalidThreshold {
                threshold_mv: self.v_threshold_mv,
                reset_mv: self.v_rest_mv,
            });
        }
        Ok(())
    }

    /// Membrane capacitance `C_m = tau_m / R_m` in nF.
    pub fn capacitance_nf(&self) -> f64 {
        self.tau_ms / self.resistance_mohm
    }

    /// Rheobase current in nA: the smallest sustained current that can bring
    /// the membrane from rest to threshold, `(V_th - V_rest) / R_m`.
    pub fn rheobase_na(&self) -> f64 {
        (self.v_threshold_mv - self.v_rest_mv) / self.resistance_mohm
    }

    /// Analytic steady-state firing rate in Hz for a constant injected current
    /// `current_na` (nA).
    ///
    /// Returns `0.0` at or below rheobase; above rheobase,
    /// `T = t_ref + tau * ln((V_inf - V_reset) / (V_inf - V_th))` where
    /// `V_inf = V_rest + R * I`, and `rate = 1000 / T`.
    pub fn analytic_firing_rate_hz(&self, current_na: f64) -> f64 {
        if !current_na.is_finite() {
            return 0.0;
        }
        let v_inf = self.v_rest_mv + self.resistance_mohm * current_na;
        if v_inf <= self.v_threshold_mv {
            return 0.0;
        }
        let ratio = (v_inf - self.v_reset_mv) / (v_inf - self.v_threshold_mv);
        let period_ms = self.refractory_ms + self.tau_ms * float::ln(ratio);
        if period_ms <= 0.0 {
            0.0
        } else {
            1000.0 / period_ms
        }
    }
}

impl Default for LifParams {
    fn default() -> Self {
        Self::textbook()
    }
}

/// Observable state of a [`Lif`] neuron.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LifState {
    /// Membrane potential in mV.
    pub voltage_mv: f64,
    /// Elapsed simulation time in ms.
    pub time_ms: f64,
    /// Remaining absolute refractory time in ms (`0.0` when excitable).
    pub refractory_remaining_ms: f64,
    /// Currently applied external current in nA.
    pub current_na: f64,
    /// Whether the neuron fired on the most recent step.
    pub spiked: bool,
    /// Exact time (in ms) of the most recent spike, if any.
    pub last_spike_ms: Option<f64>,
    /// Cumulative number of spikes fired since creation.
    pub spike_count: u64,
}

/// External inputs applied to a [`Lif`] neuron between steps.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum LifInput {
    /// Set the constant external current in nA.
    SetCurrentNa(f64),
    /// Add a synaptic or transient current offset in nA (replaces previous extra current).
    SetSynapticCurrentNa(f64),
    /// Enable or disable zero-mean Gaussian current noise (standard deviation in nA).
    SetNoiseStdNa(f64),
}

/// Leaky integrate-and-fire neuron implementing [`Simulation`] and [`Snapshot`].
#[derive(Debug, Clone)]
pub struct Lif {
    params: LifParams,
    state: LifState,
    synaptic_current_na: f64,
    noise_std_na: f64,
    rng: Rng,
}

impl Lif {
    /// Creates a new LIF neuron at rest with [`LifParams::textbook()`].
    pub fn new() -> Self {
        Self {
            params: LifParams::textbook(),
            state: LifState {
                voltage_mv: LifParams::textbook().v_rest_mv,
                time_ms: 0.0,
                refractory_remaining_ms: 0.0,
                current_na: 0.0,
                spiked: false,
                last_spike_ms: None,
                spike_count: 0,
            },
            synaptic_current_na: 0.0,
            noise_std_na: 0.0,
            rng: Rng::new(1),
        }
    }

    /// Creates a new LIF neuron with validated parameters, starting at `v_rest_mv`.
    pub fn try_new(params: LifParams) -> Result<Self, NeuronError> {
        params.validate()?;
        Ok(Self {
            params,
            state: LifState {
                voltage_mv: params.v_rest_mv,
                time_ms: 0.0,
                refractory_remaining_ms: 0.0,
                current_na: 0.0,
                spiked: false,
                last_spike_ms: None,
                spike_count: 0,
            },
            synaptic_current_na: 0.0,
            noise_std_na: 0.0,
            rng: Rng::new(1),
        })
    }

    /// Attaches a seeded Gaussian noise current (std in nA) using `simbiguity_core::Rng`.
    pub fn with_noise(mut self, seed: u64, std_na: f64) -> Result<Self, NeuronError> {
        check_non_negative("noise_std_na", std_na)?;
        self.rng = Rng::new(seed);
        self.noise_std_na = std_na;
        Ok(self)
    }

    /// Sets the initial membrane voltage in mV.
    pub fn with_initial_voltage(mut self, voltage_mv: f64) -> Result<Self, NeuronError> {
        check_finite("voltage_mv", voltage_mv)?;
        self.state.voltage_mv = voltage_mv;
        Ok(self)
    }

    /// Returns the neuron's parameters.
    pub fn params(&self) -> &LifParams {
        &self.params
    }

    /// Advances the neuron by `dt_ms` milliseconds with validated step size.
    pub fn try_step_ms(&mut self, dt_ms: f64) -> Result<(), NeuronError> {
        if !dt_ms.is_finite() || dt_ms <= 0.0 {
            return Err(NeuronError::NonPositiveStep(dt_ms));
        }
        self.step_ms_unchecked(dt_ms);
        Ok(())
    }

    /// Steps the neuron by `dt_ms` milliseconds using exact exponential
    /// integration and exact within-step threshold-crossing interpolation.
    pub(crate) fn step_ms_unchecked(&mut self, dt_ms: f64) {
        if !dt_ms.is_finite() || dt_ms <= 0.0 {
            return;
        }
        let noise = if self.noise_std_na > 0.0 {
            // Scale by 1/sqrt(dt_ms) so variance per unit time is independent of dt.
            self.noise_std_na * self.rng.normal() / float::sqrt(dt_ms)
        } else {
            0.0
        };
        let total_current = self.state.current_na + self.synaptic_current_na + noise;
        let v_inf = self.params.v_rest_mv + self.params.resistance_mohm * total_current;

        self.state.spiked = false;
        let mut remaining = dt_ms;
        let mut t = self.state.time_ms;

        // Handle multiple spikes or refractory exit cleanly within a single step.
        let mut guard = 0usize;
        while remaining > 1e-12 && guard < 16 {
            guard += 1;
            if self.state.refractory_remaining_ms > 0.0 {
                let hold = if self.state.refractory_remaining_ms < remaining {
                    self.state.refractory_remaining_ms
                } else {
                    remaining
                };
                self.state.refractory_remaining_ms -= hold;
                self.state.voltage_mv = self.params.v_reset_mv;
                t += hold;
                remaining -= hold;
                continue;
            }

            let decay = float::exp(-remaining / self.params.tau_ms);
            let v_next = v_inf + (self.state.voltage_mv - v_inf) * decay;

            if v_next >= self.params.v_threshold_mv && v_inf > self.params.v_threshold_mv {
                // Exact time to reach threshold from current V:
                // V_th = V_inf + (V - V_inf) * exp(-t_hit / tau)
                let num = self.state.voltage_mv - v_inf;
                let den = self.params.v_threshold_mv - v_inf;
                let t_hit = if num < 0.0 && den < 0.0 && num / den > 0.0 {
                    let raw = self.params.tau_ms * float::ln(num / den);
                    if raw < 0.0 {
                        0.0
                    } else if raw > remaining {
                        remaining
                    } else {
                        raw
                    }
                } else {
                    0.0
                };
                t += t_hit;
                remaining -= t_hit;
                self.state.spiked = true;
                self.state.spike_count += 1;
                self.state.last_spike_ms = Some(t);
                self.state.voltage_mv = self.params.v_reset_mv;
                self.state.refractory_remaining_ms = self.params.refractory_ms;
            } else {
                self.state.voltage_mv = v_next;
                t += remaining;
                remaining = 0.0;
            }
        }
        self.state.time_ms += dt_ms;
    }

    /// Computes a firing-rate vs current (`f-I`) curve over `currents_na` (in nA)
    /// by simulating each current for `duration_ms` at step `dt_ms`, returning
    /// `(current_na, simulated_hz, analytic_hz)` triples.
    pub fn measure_fi_curve(
        params: LifParams,
        currents_na: &[f64],
        duration_ms: f64,
        dt_ms: f64,
    ) -> Result<alloc::vec::Vec<(f64, f64, f64)>, NeuronError> {
        params.validate()?;
        check_positive("duration_ms", duration_ms)?;
        if !dt_ms.is_finite() || dt_ms <= 0.0 {
            return Err(NeuronError::NonPositiveStep(dt_ms));
        }
        let steps = float::round(duration_ms / dt_ms) as usize;
        let mut out = alloc::vec::Vec::with_capacity(currents_na.len());
        for &i_na in currents_na {
            check_finite("current_na", i_na)?;
            let mut neuron = Self::try_new(params)?;
            neuron.apply(LifInput::SetCurrentNa(i_na));
            let mut first_spike = None;
            let mut last_spike = None;
            let mut count = 0u64;
            for _ in 0..steps {
                neuron.step_ms_unchecked(dt_ms);
                if neuron.state().spiked {
                    let ts = neuron.state().last_spike_ms;
                    if first_spike.is_none() {
                        first_spike = ts;
                    }
                    last_spike = ts;
                    count = neuron.state().spike_count;
                }
            }
            let sim_hz = match (first_spike, last_spike) {
                (Some(t0), Some(t1)) if count >= 2 && t1 > t0 => {
                    1000.0 * ((count - 1) as f64) / (t1 - t0)
                }
                _ => 0.0,
            };
            out.push((i_na, sim_hz, params.analytic_firing_rate_hz(i_na)));
        }
        Ok(out)
    }
}

impl Default for Lif {
    fn default() -> Self {
        Self::new()
    }
}

impl Simulation for Lif {
    type State = LifState;
    type Input = LifInput;

    fn step(&mut self, dt: Seconds) {
        self.step_ms_unchecked(dt.get() * 1000.0);
    }

    fn apply(&mut self, input: Self::Input) {
        match input {
            LifInput::SetCurrentNa(i) if i.is_finite() => self.state.current_na = i,
            LifInput::SetSynapticCurrentNa(i) if i.is_finite() => self.synaptic_current_na = i,
            LifInput::SetNoiseStdNa(s) if s.is_finite() && s >= 0.0 => self.noise_std_na = s,
            _ => {}
        }
    }

    fn state(&self) -> &Self::State {
        &self.state
    }
}

impl Snapshot for Lif {
    type Snapshot = Self;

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

    /// The textbook LIF rheobase (V_rest = -70 mV, V_th = -55 mV, R = 10 MΩ)
    /// is exactly (V_th - V_rest) / R = 1.5 nA: below 1.5 nA the membrane
    /// asymptotically settles below threshold and never fires; above it fires.
    #[test]
    fn lif_rheobase() {
        let params = LifParams::textbook();
        let rh = params.rheobase_na();
        assert!(
            float::abs(rh - 1.5) <= 1e-9,
            "expected rheobase 1.5 nA, got {rh}"
        );

        // Sub-rheobase current (1.49 nA) never fires even over 500 ms.
        let mut sub = Lif::try_new(params).expect("valid textbook params");
        sub.apply(LifInput::SetCurrentNa(1.49));
        for _ in 0..5_000 {
            sub.step(Seconds(0.0001));
        }
        assert_eq!(sub.state().spike_count, 0);
        assert!(sub.state().voltage_mv < params.v_threshold_mv);

        // Just above rheobase (1.55 nA) fires reliably.
        let mut supra = Lif::try_new(params).expect("valid textbook params");
        supra.apply(LifInput::SetCurrentNa(1.55));
        for _ in 0..5_000 {
            supra.step(Seconds(0.0001));
        }
        assert!(supra.state().spike_count > 0);
    }

    /// At 2.0 nA with tau = 10 ms and no refractory period, the inter-spike
    /// interval is T = tau * ln(RI / (RI - DeltaV)) = 10 * ln(4) = 13.863 ms,
    /// giving a steady firing rate of 72.13 Hz within 0.5%.
    #[test]
    fn lif_rate_at_two_nanoamps() {
        let params = LifParams::textbook();
        let expected = 72.134_752_044_448_17;
        let analytic = params.analytic_firing_rate_hz(2.0);
        assert!(
            float::abs(analytic - 72.13) / 72.13 < 0.001,
            "analytic rate {analytic} should match 72.13 Hz"
        );

        let curve = Lif::measure_fi_curve(params, &[2.0], 1000.0, 0.1).expect("valid fi curve");
        let (_, sim_hz, _) = curve[0];
        let rel_err = float::abs(sim_hz - expected) / expected;
        assert!(
            rel_err <= 0.005,
            "simulated rate {sim_hz} Hz differed from {expected} Hz by {:.3}%",
            rel_err * 100.0
        );
    }

    /// A passive subthreshold LIF step follows the RC charging curve
    /// V(t) = V_rest + R*I*(1 - exp(-t/tau)), reaching 63.2% of its final
    /// deflection after one membrane time constant tau.
    #[test]
    fn lif_subthreshold_follows_rc_charging_curve() {
        let params = LifParams::textbook();
        let mut lif = Lif::try_new(params).expect("valid params");
        lif.apply(LifInput::SetCurrentNa(1.0)); // V_inf = -60 mV (+10 mV)
        for _ in 0..100 {
            lif.step(Seconds(0.0001)); // 100 * 0.1 ms = 10 ms = 1 tau
        }
        let expected = -70.0 + 10.0 * (1.0 - float::exp(-1.0));
        assert!(
            float::abs(lif.state().voltage_mv - expected) < 1e-9,
            "expected {expected} mV, got {} mV",
            lif.state().voltage_mv
        );
    }

    /// An absolute refractory period clamps V at V_reset and lowers the
    /// maximum firing rate to 1 / t_ref.
    #[test]
    fn lif_refractory_period_caps_firing_rate() {
        let params = LifParams {
            refractory_ms: 4.0,
            ..LifParams::textbook()
        };
        let expected = params.analytic_firing_rate_hz(3.0);
        let curve = Lif::measure_fi_curve(params, &[3.0], 1000.0, 0.1).expect("valid");
        let (_, sim_hz, _) = curve[0];
        assert!(
            float::abs(sim_hz - expected) / expected < 0.005,
            "simulated {sim_hz} vs analytic {expected}"
        );
        assert!(sim_hz < 250.0);
    }

    /// Invalid LIF parameters (non-positive resistance/tau, threshold <= reset,
    /// or negative refractory) return structured NeuronError values.
    #[test]
    fn lif_rejects_invalid_parameters() {
        let bad_r = LifParams {
            resistance_mohm: 0.0,
            ..LifParams::textbook()
        };
        assert!(matches!(
            Lif::try_new(bad_r),
            Err(NeuronError::NonPositiveParameter {
                name: "resistance_mohm",
                ..
            })
        ));
        let bad_th = LifParams {
            v_threshold_mv: -75.0,
            ..LifParams::textbook()
        };
        assert!(matches!(
            Lif::try_new(bad_th),
            Err(NeuronError::InvalidThreshold { .. })
        ));
        let mut lif = Lif::new();
        assert!(matches!(
            lif.try_step_ms(-0.1),
            Err(NeuronError::NonPositiveStep(_))
        ));
    }

    /// Snapshot and restore on a noisy LIF neuron reproduce bit-identical
    /// voltage and spikes, proving the RNG state is captured in the snapshot.
    #[test]
    fn lif_snapshot_restore_with_noise_is_bit_identical() {
        let mut lif = Lif::new().with_noise(42, 0.4).expect("valid noise");
        lif.apply(LifInput::SetCurrentNa(1.8));
        for _ in 0..50 {
            lif.step(Seconds(0.0001));
        }
        let saved = lif.snapshot();
        for _ in 0..200 {
            lif.step(Seconds(0.0001));
        }
        let first = *lif.state();
        lif.restore(&saved);
        for _ in 0..200 {
            lif.step(Seconds(0.0001));
        }
        assert_eq!(lif.state().voltage_mv.to_bits(), first.voltage_mv.to_bits());
        assert_eq!(lif.state().spike_count, first.spike_count);
    }

    /// Capacitance follows tau / R and custom initial voltage seeds the membrane directly.
    #[test]
    fn lif_capacitance_and_initial_voltage() {
        let params = LifParams::textbook();
        assert!(float::abs(params.capacitance_nf() - 1.0) < 1e-12);
        let lif = Lif::try_new(params)
            .expect("valid")
            .with_initial_voltage(-60.0)
            .expect("finite");
        assert!(float::abs(lif.state().voltage_mv - (-60.0)) < 1e-12);
    }
}
