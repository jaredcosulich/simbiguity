#![cfg_attr(
    not(test),
    deny(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::panic,
        clippy::unreachable
    )
)]
//! # simbiguity-neurons
//!
//! A deterministic, zero-dependency, `#![no_std]` excitable-cell engine covering
//! electrophysiology from an RC membrane to saltatory conduction and small
//! spiking networks:
//!
//! - **Leaky integrate-and-fire ([`Lif`]):** parallel RC membrane below threshold
//!   (see the circuits engine's `site/demos/rc-charging/` demo for the passive
//!   electrical twin), exact exponential stepping, rheobase, refractory period,
//!   and analytic/simulated firing-rate (`f–I`) curves.
//! - **Hodgkin–Huxley squid giant axon ([`HodgkinHuxley`]):** the four-variable
//!   1952 model in modern sign convention (rest ≈ −65 mV), Q10 = 3 temperature
//!   scaling `phi(T) = 3^((T - 6.3)/10)`, Rush–Larsen exponential-Euler gates,
//!   overshoot above +30 mV, afterhyperpolarisation, and absolute/relative
//!   refractory periods.
//! - **Compartmental cable ([`Compartmental`]):** passive dendrites and active
//!   axons coupled by axial cytoplasmic resistance `R_i`, integrated with
//!   backward Euler and the `O(N)` tridiagonal Thomas solver. Exposes membrane
//!   and axial currents plus current dipoles (`A·m`) for downstream coupling
//!   with `simbiguity-bioelectric` without any direct dependency.
//! - **Conducting axons ([`AxonParams`], [`MyelinatedAxonParams`]):** bare
//!   axons, myelinated axons where saltatory conduction emerges from passive
//!   internodes between active nodes of Ranvier, direct conduction velocity
//!   measurement, and Helmholtz's (1850) two-site subtraction experiment.
//! - **Synapses and small networks ([`Synapse`], [`Network`]):** alpha-function
//!   conductance synapses with reversal potentials (excitatory and inhibitory),
//!   delays, seeded noise currents via `simbiguity_core::Rng`, and a two-neuron
//!   half-centre oscillator.
//!
//! # Quickstart
//!
//! See `examples/neurons_quickstart.rs` for the full stepped `Lif` interspike
//! interval example (`cargo run -p simbiguity-neurons --example neurons_quickstart`).
//!
//! ```
//! use simbiguity_neurons::LifParams;
//!
//! let params = LifParams::textbook();
//! let isi_ms = 1000.0 / params.analytic_firing_rate_hz(2.0);
//! assert!((isi_ms - 10.0 * 4.0_f64.ln()).abs() < 1e-9);
//! ```
//!
//! ## Units
//!
//! All electrophysiology quantities use standard, stated units:
//!
//! | Quantity | Unit |
//! | --- | --- |
//! | Membrane potential `V`, reversal potentials `E` | millivolts (mV) |
//! | Time constants, delays, simulation time | milliseconds (ms) (`Simulation::step` takes `Seconds`) |
//! | Specific capacitance `C_m` | µF/cm² |
//! | Channel / synaptic conductance density `g` | mS/cm² |
//! | Membrane current density `I` | µA/cm² |
//! | LIF current / resistance | nA / MΩ (`MΩ · nA = mV`) |
//! | Geometry (diameter, compartment length) | µm (cable positions in mm) |
//! | Resistivities `R_i`, `R_m` | Ω·cm, Ω·cm² |
//! | Temperature `T` | °C |
//! | Conduction velocity | m/s (`mm / ms`) |
//!
//! ## References
//!
//! - Hodgkin, A. L. & Huxley, A. F. (1952). *A quantitative description of
//!   membrane current and its application to conduction and excitation in
//!   nerve.* J. Physiol. 117(4):500–544.
//! - Dayan, P. & Abbott, L. F. (2001). *Theoretical Neuroscience*, ch. 5–6.
//! - Hursh, J. B. (1939). *Conduction velocity and diameter of nerve fibers.*
//!   Am. J. Physiol. 127:131–139.
#![no_std]
#![forbid(unsafe_code)]
#![deny(missing_docs)]

extern crate alloc;
#[cfg(feature = "std")]
extern crate std;

pub mod axon;
pub mod cable;
#[cfg(test)]
mod cable_decay_tests;
mod cable_theory;
#[cfg(test)]
mod cable_theory_tests;
mod compartment;
mod erf;
pub mod error;
pub mod hh;
mod kinetics;
pub mod lif;
pub mod network;
pub mod synapse;
mod tridiagonal;

pub use axon::{
    helmholtz_experiment, measure_conduction_velocity, AxonParams, ConductionMeasurement,
    HelmholtzResult, MyelinatedAxonParams, Stimulus,
};
pub use cable::{
    finite_sealed_input_resistance_mohm, length_constant_mm, semi_infinite_charging_fraction,
    semi_infinite_input_resistance_mohm, solve_tridiagonal, CompartmentKind, CompartmentSpec,
    Compartmental, CompartmentalInput, CompartmentalState,
};
pub use error::NeuronError;
pub use hh::{
    alpha_h, alpha_m, alpha_n, beta_h, beta_m, beta_n, steady_state_gates, temperature_factor,
    HhInput, HhParams, HhState, HodgkinHuxley, HH_Q10, HH_REFERENCE_TEMP_C,
};
pub use lif::{Lif, LifInput, LifParams, LifState};
pub use network::{
    Network, NetworkInput, NetworkState, NeuronId, NeuronNode, SpikeEvent, SynapseId,
};
pub use synapse::{Synapse, SynapseKind, SynapseParams, SynapseState};
