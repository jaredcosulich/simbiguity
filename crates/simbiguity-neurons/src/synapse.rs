//! Conductance-based alpha-function chemical synapses with conduction delay.
//!
//! When a presynaptic spike arrives at time `t_a` (after axonal/synaptic delay
//! `delay_ms`), the postsynaptic conductance follows the alpha function:
//!
//! ```text
//!   g_syn(t) = g_max * ((t - t_a) / tau) * exp(1 - (t - t_a) / tau),   t >= t_a
//! ```
//!
//! peaking at `g_max` exactly `tau` ms after arrival, and generating the
//! postsynaptic current `I_syn = g_syn * (E_syn - V_post)` (positive for
//! excitatory synapses where `E_syn ≈ 0 mV`, negative for inhibitory synapses
//! where `E_syn ≈ -80 mV`).
//!
//! Internally, the alpha kernel is evolved via its exact 2-state linear ODE
//! propagator, so overlapping spikes superpose linearly in `O(1)` per step with
//! zero numerical drift.

use crate::error::{check_finite, check_non_negative, check_positive, NeuronError};
use alloc::collections::VecDeque;
use core::f64::consts::E;
use simbiguity_math::float;

/// Sign / neurotransmitter polarity of a conductance synapse.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SynapseKind {
    /// Excitatory synapse (default reversal potential `0.0 mV`, e.g. AMPA).
    Excitatory,
    /// Inhibitory synapse (default reversal potential `-80.0 mV`, e.g. GABA_A).
    Inhibitory,
}

/// Parameters of an alpha-function conductance synapse.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SynapseParams {
    /// Peak conductance `g_max` in mS/cm² (for HH targets) or µS (for LIF targets).
    pub g_max: f64,
    /// Reversal potential `E_syn` in mV (`0.0` excitatory, `-80.0` inhibitory).
    pub e_syn_mv: f64,
    /// Alpha time constant `tau` in ms (time from arrival to peak conductance).
    pub tau_ms: f64,
    /// Transmission delay in ms from presynaptic spike to postsynaptic onset.
    pub delay_ms: f64,
}

impl SynapseParams {
    /// Excitatory (AMPA-like) synapse with `E_syn = 0.0 mV`.
    pub const fn excitatory(g_max: f64, tau_ms: f64, delay_ms: f64) -> Self {
        Self {
            g_max,
            e_syn_mv: 0.0,
            tau_ms,
            delay_ms,
        }
    }

    /// Inhibitory (GABA_A-like) synapse with `E_syn = -80.0 mV`.
    pub const fn inhibitory(g_max: f64, tau_ms: f64, delay_ms: f64) -> Self {
        Self {
            g_max,
            e_syn_mv: -80.0,
            tau_ms,
            delay_ms,
        }
    }

    /// Returns whether this synapse is excitatory (`E_syn > -55 mV`) or inhibitory.
    pub fn kind(&self) -> SynapseKind {
        if self.e_syn_mv > -55.0 {
            SynapseKind::Excitatory
        } else {
            SynapseKind::Inhibitory
        }
    }

    /// Validates all synaptic parameters.
    pub fn validate(&self) -> Result<(), NeuronError> {
        check_non_negative("g_max", self.g_max)?;
        check_finite("e_syn_mv", self.e_syn_mv)?;
        check_positive("tau_ms", self.tau_ms)?;
        check_non_negative("delay_ms", self.delay_ms)?;
        Ok(())
    }
}

/// Observable state of a [`Synapse`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SynapseState {
    /// Instantaneous synaptic conductance `g_syn`.
    pub conductance: f64,
    /// Number of presynaptic spikes currently in flight (awaiting delay expiry).
    pub pending_spikes: usize,
}

/// Alpha-function conductance synapse with a deterministic delay line.
#[derive(Debug, Clone)]
pub struct Synapse {
    params: SynapseParams,
    /// Auxiliary alpha state `y` (`dy/dt = -y / tau`).
    y: f64,
    /// Conductance state `g` (`dg/dt = (y - g) / tau`).
    g: f64,
    /// Scheduled spike arrival times in ms (monotonically ordered).
    arrivals_ms: VecDeque<f64>,
    time_ms: f64,
}

impl Synapse {
    /// Creates a new resting synapse with validated parameters.
    pub fn try_new(params: SynapseParams) -> Result<Self, NeuronError> {
        params.validate()?;
        Ok(Self {
            params,
            y: 0.0,
            g: 0.0,
            arrivals_ms: VecDeque::new(),
            time_ms: 0.0,
        })
    }

    /// Returns the synapse parameters.
    pub fn params(&self) -> &SynapseParams {
        &self.params
    }

    /// Updates peak conductance `g_max` (must be non-negative and finite).
    pub fn set_g_max(&mut self, g_max: f64) -> Result<(), NeuronError> {
        check_non_negative("g_max", g_max)?;
        self.params.g_max = g_max;
        Ok(())
    }

    /// Schedules a presynaptic spike emitted at `spike_time_ms` to arrive at
    /// `spike_time_ms + delay_ms`.
    pub fn enqueue_spike(&mut self, spike_time_ms: f64) {
        if spike_time_ms.is_finite() {
            self.arrivals_ms
                .push_back(spike_time_ms + self.params.delay_ms);
        }
    }

    /// Advances the synapse from `time_ms` to `time_ms + dt_ms`, delivering any
    /// spikes whose arrival falls within `(time_ms, time_ms + dt_ms]` with
    /// exact sub-step propagation.
    pub fn step_ms(&mut self, dt_ms: f64) {
        if !dt_ms.is_finite() || dt_ms <= 0.0 {
            return;
        }
        let t_end = self.time_ms + dt_ms;
        let mut t_cur = self.time_ms;

        while let Some(&t_arr) = self.arrivals_ms.front() {
            if t_arr > t_end + 1e-12 {
                break;
            }
            let t_hit = if t_arr < t_cur { t_cur } else { t_arr };
            self.propagate_exact(t_hit - t_cur);
            self.y += E * self.params.g_max;
            t_cur = t_hit;
            self.arrivals_ms.pop_front();
        }
        self.propagate_exact(t_end - t_cur);
        self.time_ms = t_end;
    }

    /// Exact closed-form propagator for the 2-state alpha ODE over `dt >= 0`.
    #[inline]
    fn propagate_exact(&mut self, dt: f64) {
        if dt <= 0.0 {
            return;
        }
        let u = dt / self.params.tau_ms;
        let decay = float::exp(-u);
        let g_next = (self.g + self.y * u) * decay;
        let y_next = self.y * decay;
        self.g = g_next;
        self.y = y_next;
    }

    /// Instantaneous conductance `g_syn`.
    pub fn conductance(&self) -> f64 {
        self.g
    }

    /// Postsynaptic current `g_syn * (E_syn - v_post_mv)` (positive depolarises).
    pub fn current(&self, v_post_mv: f64) -> f64 {
        self.g * (self.params.e_syn_mv - v_post_mv)
    }

    /// Snapshot of observable synapse state.
    pub fn state(&self) -> SynapseState {
        SynapseState {
            conductance: self.g,
            pending_spikes: self.arrivals_ms.len(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An alpha synapse with delay d and time constant tau stays at 0 until
    /// t = d, reaches exact peak g_max at t = d + tau, and decays as
    /// g_max * (u * exp(1 - u)).
    #[test]
    fn alpha_synapse_peaks_at_delay_plus_tau() {
        let params = SynapseParams::excitatory(2.5, 4.0, 1.5);
        let mut syn = Synapse::try_new(params).expect("valid");
        syn.enqueue_spike(0.0);

        // Before arrival (t = 1.0 ms < 1.5 ms): still 0.
        syn.step_ms(1.0);
        assert_eq!(syn.conductance(), 0.0);

        // At peak (t = 1.5 + 4.0 = 5.5 ms): exact g_max = 2.5.
        syn.step_ms(4.5);
        assert!(
            float::abs(syn.conductance() - 2.5) < 1e-12,
            "expected peak 2.5, got {}",
            syn.conductance()
        );

        // At t = 1.5 + 8.0 = 9.5 ms (u = 2): 2.5 * 2 * exp(-1).
        syn.step_ms(4.0);
        let expected = 2.5 * 2.0 * float::exp(-1.0);
        assert!(
            float::abs(syn.conductance() - expected) < 1e-12,
            "expected {expected}, got {}",
            syn.conductance()
        );
    }

    /// Excitatory synapses (E_syn = 0 mV) inject positive depolarising current
    /// at rest (-65 mV), while inhibitory synapses (E_syn = -80 mV) inject
    /// negative hyperpolarising current.
    #[test]
    fn excitatory_and_inhibitory_signs_at_rest() {
        let mut exc = Synapse::try_new(SynapseParams::excitatory(1.0, 2.0, 0.0)).expect("valid");
        let mut inh = Synapse::try_new(SynapseParams::inhibitory(1.0, 2.0, 0.0)).expect("valid");
        exc.enqueue_spike(0.0);
        inh.enqueue_spike(0.0);
        exc.step_ms(2.0);
        inh.step_ms(2.0);
        assert!(exc.current(-65.0) > 0.0);
        assert!(inh.current(-65.0) < 0.0);
        assert_eq!(exc.params().kind(), SynapseKind::Excitatory);
        assert_eq!(inh.params().kind(), SynapseKind::Inhibitory);
        exc.set_g_max(2.0).expect("valid weight");
        assert!(float::abs(exc.params().g_max - 2.0) < 1e-12);
        assert!(exc.set_g_max(-1.0).is_err());
    }
}
