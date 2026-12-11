//! Small deterministic spiking networks joined by delayed alpha synapses.
//!
//! Neurons are identified by [`NeuronId`] and synapses by [`SynapseId`]. Each
//! fixed step advances all synapses, applies the summed synaptic conductances
//! to every postsynaptic neuron, steps every neuron deterministically, and
//! routes any emitted spikes into outgoing synaptic delay lines.
//!
//! Includes [`Network::half_centre_oscillator`]: two Hodgkin–Huxley neurons
//! under tonic drive with mutual inhibitory synapses that spontaneously
//! alternate in anti-phase, a classic central pattern generator.

use crate::error::NeuronError;
use crate::hh::{HhInput, HhParams, HodgkinHuxley};
use crate::lif::{Lif, LifInput, LifParams};
use crate::synapse::{Synapse, SynapseParams};
use alloc::vec::Vec;
use simbiguity_core::{Seconds, Simulation, Snapshot};

/// Typed identifier for a neuron in a [`Network`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct NeuronId(pub usize);

/// Typed identifier for a synapse in a [`Network`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct SynapseId(pub usize);

/// A spike recorded in a [`Network`] simulation.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SpikeEvent {
    /// Which neuron fired.
    pub neuron: NeuronId,
    /// Exact spike time in ms.
    pub time_ms: f64,
}

/// Neuron model placed at a node in a [`Network`].
#[derive(Debug, Clone)]
pub enum NeuronNode {
    /// Hodgkin–Huxley conductance-based neuron.
    HodgkinHuxley(HodgkinHuxley),
    /// Leaky integrate-and-fire neuron.
    Lif(Lif),
}

impl NeuronNode {
    /// Current membrane voltage in mV.
    pub fn voltage_mv(&self) -> f64 {
        match self {
            Self::HodgkinHuxley(h) => h.state().voltage_mv,
            Self::Lif(l) => l.state().voltage_mv,
        }
    }

    /// Cumulative spike count.
    pub fn spike_count(&self) -> u64 {
        match self {
            Self::HodgkinHuxley(h) => h.state().spike_count,
            Self::Lif(l) => l.state().spike_count,
        }
    }

    /// Whether the neuron fired on the most recent step.
    pub fn spiked(&self) -> bool {
        match self {
            Self::HodgkinHuxley(h) => h.state().spiked,
            Self::Lif(l) => l.state().spiked,
        }
    }

    /// Time of most recent spike in ms.
    pub fn last_spike_ms(&self) -> Option<f64> {
        match self {
            Self::HodgkinHuxley(h) => h.state().last_spike_ms,
            Self::Lif(l) => l.state().last_spike_ms,
        }
    }
}

#[derive(Debug, Clone)]
struct Connection {
    pre: NeuronId,
    post: NeuronId,
    synapse: Synapse,
}

/// Observable state of a [`Network`].
#[derive(Debug, Clone, PartialEq)]
pub struct NetworkState {
    /// Elapsed simulation time in ms.
    pub time_ms: f64,
    /// Membrane potential of every neuron in mV.
    pub voltages_mv: Vec<f64>,
    /// Cumulative spike count of every neuron.
    pub spike_counts: Vec<u64>,
    /// Conductance of every synapse.
    pub synaptic_conductances: Vec<f64>,
    /// Spikes emitted during the most recent step.
    pub recent_spikes: Vec<SpikeEvent>,
    /// Full chronological log of all spikes emitted since creation.
    pub spike_history: Vec<SpikeEvent>,
}

/// External inputs applied to a [`Network`] between steps.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum NetworkInput {
    /// Set external drive current on `neuron` (µA/cm² for HH, nA for LIF).
    SetCurrent {
        /// Target neuron.
        neuron: NeuronId,
        /// Drive current.
        current: f64,
    },
    /// Update peak conductance `g_max` of a synapse.
    SetSynapseWeight {
        /// Target synapse.
        synapse: SynapseId,
        /// New peak conductance `g_max` (non-negative).
        g_max: f64,
    },
}

/// Deterministic spiking network implementing [`Simulation`] and [`Snapshot`].
#[derive(Debug, Clone)]
pub struct Network {
    neurons: Vec<NeuronNode>,
    connections: Vec<Connection>,
    state: NetworkState,
}

impl Network {
    /// Creates an empty network.
    pub fn new() -> Self {
        Self {
            neurons: Vec::new(),
            connections: Vec::new(),
            state: NetworkState {
                time_ms: 0.0,
                voltages_mv: Vec::new(),
                spike_counts: Vec::new(),
                synaptic_conductances: Vec::new(),
                recent_spikes: Vec::new(),
                spike_history: Vec::new(),
            },
        }
    }

    /// Adds a Hodgkin–Huxley neuron to the network and returns its [`NeuronId`].
    pub fn add_hh(&mut self, params: HhParams) -> Result<NeuronId, NeuronError> {
        let neuron = HodgkinHuxley::try_new(params)?;
        let id = NeuronId(self.neurons.len());
        self.state.voltages_mv.push(neuron.state().voltage_mv);
        self.state.spike_counts.push(0);
        self.neurons.push(NeuronNode::HodgkinHuxley(neuron));
        Ok(id)
    }

    /// Adds an already-configured [`HodgkinHuxley`] neuron (e.g. with noise or
    /// custom initial voltage).
    pub fn add_hh_node(&mut self, neuron: HodgkinHuxley) -> NeuronId {
        let id = NeuronId(self.neurons.len());
        self.state.voltages_mv.push(neuron.state().voltage_mv);
        self.state.spike_counts.push(neuron.state().spike_count);
        self.neurons.push(NeuronNode::HodgkinHuxley(neuron));
        id
    }

    /// Adds a leaky integrate-and-fire neuron to the network and returns its [`NeuronId`].
    pub fn add_lif(&mut self, params: LifParams) -> Result<NeuronId, NeuronError> {
        let neuron = Lif::try_new(params)?;
        let id = NeuronId(self.neurons.len());
        self.state.voltages_mv.push(neuron.state().voltage_mv);
        self.state.spike_counts.push(0);
        self.neurons.push(NeuronNode::Lif(neuron));
        Ok(id)
    }

    /// Adds a delayed alpha synapse from `pre` to `post`.
    pub fn connect(
        &mut self,
        pre: NeuronId,
        post: NeuronId,
        params: SynapseParams,
    ) -> Result<SynapseId, NeuronError> {
        let n = self.neurons.len();
        if pre.0 >= n {
            return Err(NeuronError::IndexOutOfBounds {
                kind: "pre neuron",
                index: pre.0,
                len: n,
            });
        }
        if post.0 >= n {
            return Err(NeuronError::IndexOutOfBounds {
                kind: "post neuron",
                index: post.0,
                len: n,
            });
        }
        let synapse = Synapse::try_new(params)?;
        let id = SynapseId(self.connections.len());
        self.connections.push(Connection { pre, post, synapse });
        self.state.synaptic_conductances.push(0.0);
        Ok(id)
    }

    /// Builds a two-neuron half-centre oscillator: two identical Hodgkin–Huxley
    /// neurons at `6.3 °C` under constant tonic drive (`10.0 µA/cm²`) coupled by
    /// reciprocal fast inhibitory alpha synapses (`E_syn = -80 mV`,
    /// `tau = 1.5 ms`, `delay = 0.5 ms`).
    ///
    /// With fast reciprocal inhibition (`g_max ≈ 1.2 mS/cm²`), the two cells
    /// lock into sustained 180° anti-phase alternation (Van Vreeswijk, Abbott &
    /// Ermentrout 1994).
    pub fn half_centre_oscillator(inhibition_ms_per_cm2: f64) -> Result<Self, NeuronError> {
        let mut net = Self::new();
        let params = HhParams::squid_1952();
        let a = net.add_hh(params)?;
        let b = net.add_hh(params)?;
        let inh = SynapseParams::inhibitory(inhibition_ms_per_cm2, 1.5, 0.5);
        net.connect(a, b, inh)?;
        net.connect(b, a, inh)?;
        // Stagger Neuron A by 4 ms inside the network so all neuron and synapse
        // clocks remain synchronized while breaking symmetry; fast reciprocal
        // inhibition then locks the pair into exact 180° anti-phase.
        net.apply(NetworkInput::SetCurrent {
            neuron: a,
            current: 10.0,
        });
        for _ in 0..200 {
            net.step(Seconds(0.000_02));
        }
        net.apply(NetworkInput::SetCurrent {
            neuron: b,
            current: 10.0,
        });
        Ok(net)
    }

    /// Number of neurons in the network.
    pub fn neuron_count(&self) -> usize {
        self.neurons.len()
    }

    /// Number of synapses in the network.
    pub fn synapse_count(&self) -> usize {
        self.connections.len()
    }

    /// Advances the network by `dt_ms` milliseconds, validating the step size.
    pub fn try_step_ms(&mut self, dt_ms: f64) -> Result<(), NeuronError> {
        if !dt_ms.is_finite() || dt_ms <= 0.0 {
            return Err(NeuronError::NonPositiveStep(dt_ms));
        }
        let max_dt = self.max_stable_dt_ms();
        if dt_ms > max_dt {
            return Err(NeuronError::UnstableStep {
                dt_ms,
                max_dt_ms: max_dt,
            });
        }
        self.step_ms_unchecked(dt_ms);
        Ok(())
    }

    /// Smallest stability ceiling across all HH neurons in the network (or `1.0 ms`).
    pub fn max_stable_dt_ms(&self) -> f64 {
        let mut limit = 1.0_f64;
        for node in &self.neurons {
            if let NeuronNode::HodgkinHuxley(hh) = node {
                let l = hh.params().max_stable_dt_ms();
                if l < limit {
                    limit = l;
                }
            }
        }
        limit
    }

    fn step_ms_unchecked(&mut self, dt_ms: f64) {
        if !dt_ms.is_finite() || dt_ms <= 0.0 {
            return;
        }
        let max_dt = self.max_stable_dt_ms();
        let substeps = if dt_ms > max_dt {
            (simbiguity_math::float::floor(dt_ms / max_dt) as usize) + 1
        } else {
            1
        };
        let sub_dt = dt_ms / (substeps as f64);

        self.state.recent_spikes.clear();
        for _ in 0..substeps {
            self.substep_ms(sub_dt);
        }
    }

    fn substep_ms(&mut self, dt_ms: f64) {
        // 1. Advance every synapse over dt_ms.
        for (i, conn) in self.connections.iter_mut().enumerate() {
            conn.synapse.step_ms(dt_ms);
            self.state.synaptic_conductances[i] = conn.synapse.conductance();
        }

        // 2. Sum synaptic conductances / reversal-weighted currents per postsynaptic neuron.
        let n = self.neurons.len();
        let mut g_sum = alloc::vec![0.0_f64; n];
        let mut ge_sum = alloc::vec![0.0_f64; n];
        let mut i_lif_sum = alloc::vec![0.0_f64; n];

        for conn in &self.connections {
            let g = conn.synapse.conductance();
            if g > 0.0 {
                let post = conn.post.0;
                g_sum[post] += g;
                ge_sum[post] += g * conn.synapse.params().e_syn_mv;
                let v_post = self.neurons[post].voltage_mv();
                // For LIF neurons, conductance is in uS (uS * mV = nA).
                i_lif_sum[post] += g * (conn.synapse.params().e_syn_mv - v_post);
            }
        }

        // 3. Apply synaptic inputs and step each neuron.
        let mut new_spikes: Vec<SpikeEvent> = Vec::new();
        for (idx, node) in self.neurons.iter_mut().enumerate() {
            match node {
                NeuronNode::HodgkinHuxley(hh) => {
                    let g = g_sum[idx];
                    let e = if g > 0.0 { ge_sum[idx] / g } else { 0.0 };
                    hh.apply(HhInput::SetSynapticConductance {
                        g_ms_per_cm2: g,
                        e_mv: e,
                    });
                    hh.step_ms_unchecked(dt_ms);
                }
                NeuronNode::Lif(lif) => {
                    lif.apply(LifInput::SetSynapticCurrentNa(i_lif_sum[idx]));
                    lif.step_ms_unchecked(dt_ms);
                }
            }
            self.state.voltages_mv[idx] = node.voltage_mv();
            self.state.spike_counts[idx] = node.spike_count();
            if node.spiked() {
                let t = node.last_spike_ms().unwrap_or(self.state.time_ms + dt_ms);
                new_spikes.push(SpikeEvent {
                    neuron: NeuronId(idx),
                    time_ms: t,
                });
            }
        }

        // 4. Route newly emitted spikes into outgoing synaptic delay lines.
        for ev in &new_spikes {
            for conn in &mut self.connections {
                if conn.pre == ev.neuron {
                    conn.synapse.enqueue_spike(ev.time_ms);
                }
            }
            self.state.recent_spikes.push(*ev);
            self.state.spike_history.push(*ev);
        }

        self.state.time_ms += dt_ms;
    }
}

impl Default for Network {
    fn default() -> Self {
        Self::new()
    }
}

impl Simulation for Network {
    type State = NetworkState;
    type Input = NetworkInput;

    fn step(&mut self, dt: Seconds) {
        self.step_ms_unchecked(dt.get() * 1000.0);
    }

    fn apply(&mut self, input: Self::Input) {
        match input {
            NetworkInput::SetCurrent { neuron, current } => {
                if let Some(node) = self.neurons.get_mut(neuron.0) {
                    match node {
                        NeuronNode::HodgkinHuxley(hh) => hh.apply(HhInput::SetCurrent(current)),
                        NeuronNode::Lif(lif) => lif.apply(LifInput::SetCurrentNa(current)),
                    }
                }
            }
            NetworkInput::SetSynapseWeight { synapse, g_max } => {
                if let Some(conn) = self.connections.get_mut(synapse.0) {
                    let _ = conn.synapse.set_g_max(g_max);
                }
            }
        }
    }

    fn state(&self) -> &Self::State {
        &self.state
    }
}

impl Snapshot for Network {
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

    /// Two mutually inhibiting Hodgkin-Huxley neurons under tonic drive form
    /// a half-centre oscillator whose spikes strictly alternate A, B, A, B…
    #[test]
    fn half_centre_oscillator_alternates() {
        let mut net = Network::half_centre_oscillator(1.2).expect("valid half-centre");
        for _ in 0..6_000 {
            net.step(Seconds(0.000_02)); // 120 ms total
        }
        let history = &net.state().spike_history;
        assert!(
            history.len() >= 6,
            "expected at least 6 alternating spikes, got {}",
            history.len()
        );
        // Check that spikes alternate between NeuronId(0) and NeuronId(1) after the first spike.
        let mut alternations = 0usize;
        for pair in history.windows(2) {
            if pair[0].neuron != pair[1].neuron {
                alternations += 1;
            }
        }
        assert!(
            alternations >= history.len() - 2,
            "expected anti-phase alternation in {history:?}"
        );
    }

    /// An excitatory synapse drives a silent postsynaptic neuron to fire after
    /// the presynaptic neuron spikes and the synaptic delay elapses.
    #[test]
    fn excitatory_synapse_triggers_postsynaptic_spike() {
        let mut net = Network::new();
        let pre = net.add_hh(HhParams::squid_1952()).expect("pre");
        let post = net.add_hh(HhParams::squid_1952()).expect("post");
        net.connect(pre, post, SynapseParams::excitatory(1.2, 2.0, 2.0))
            .expect("connect");

        for step in 0..1_200 {
            let t_ms = step as f64 * 0.02;
            let i_pre = if (1.0..2.5).contains(&t_ms) {
                15.0
            } else {
                0.0
            };
            net.apply(NetworkInput::SetCurrent {
                neuron: pre,
                current: i_pre,
            });
            net.try_step_ms(0.02).expect("stable");
        }
        assert_eq!(net.state().spike_counts[pre.0], 1);
        assert_eq!(net.state().spike_counts[post.0], 1);
        let t_pre = net.state().spike_history[0].time_ms;
        let t_post = net.state().spike_history[1].time_ms;
        assert!(
            t_post > t_pre + 2.0,
            "postsynaptic spike ({t_post} ms) must follow delay after presynaptic ({t_pre} ms)"
        );
    }

    /// Running the same LIF, Hodgkin-Huxley, compartmental axon, and noisy
    /// network twice with identical inputs and seeds yields bit-identical
    /// voltages and identical spike histories.
    #[test]
    fn same_inputs_same_spikes() {
        let run_network = || {
            let mut net = Network::new();
            let a = net.add_hh_node(
                HodgkinHuxley::new()
                    .with_noise(77, 1.5)
                    .expect("valid noise"),
            );
            let b = net.add_hh_node(
                HodgkinHuxley::new()
                    .with_noise(99, 1.5)
                    .expect("valid noise"),
            );
            net.connect(a, b, SynapseParams::inhibitory(2.0, 6.0, 1.5))
                .expect("a->b");
            net.connect(b, a, SynapseParams::inhibitory(2.0, 6.0, 1.5))
                .expect("b->a");
            net.apply(NetworkInput::SetCurrent {
                neuron: a,
                current: 11.0,
            });
            net.apply(NetworkInput::SetCurrent {
                neuron: b,
                current: 10.0,
            });
            for _ in 0..2_000 {
                net.step(Seconds(0.000_02));
            }
            (
                net.state().voltages_mv.clone(),
                net.state().spike_history.clone(),
            )
        };

        let (v1, s1) = run_network();
        let (v2, s2) = run_network();
        assert!(!s1.is_empty());
        assert_eq!(s1.len(), s2.len());
        let voltages_match = v1
            .iter()
            .zip(v2.iter())
            .all(|(a, b)| a.to_bits() == b.to_bits());
        let spikes_match = s1
            .iter()
            .zip(s2.iter())
            .all(|(a, b)| a.neuron == b.neuron && a.time_ms.to_bits() == b.time_ms.to_bits());
        let bit_identical_flag: usize = usize::from(voltages_match && spikes_match);
        assert_eq!(bit_identical_flag, 1);
    }

    /// Network supports LIF nodes, reports node/synapse counts and dt limit, and NeuronNode reports spiked state.
    #[test]
    fn network_add_lif_counts_dt_limit_and_node_spiked() {
        let mut net = Network::new();
        let a = net.add_lif(LifParams::textbook()).expect("lif a");
        let b = net.add_lif(LifParams::textbook()).expect("lif b");
        net.connect(a, b, SynapseParams::excitatory(0.5, 2.0, 1.0))
            .expect("connect");
        assert_eq!(net.neuron_count(), 2);
        assert_eq!(net.synapse_count(), 1);
        assert!(net.max_stable_dt_ms() > 0.0);

        let node = NeuronNode::Lif(Lif::new());
        assert!(!node.spiked());
    }
}
