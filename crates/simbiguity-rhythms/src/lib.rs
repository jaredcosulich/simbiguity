#![cfg_attr(
    not(test),
    deny(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::panic,
        clippy::unreachable
    )
)]
//! # simbiguity-rhythms
//!
//! A deterministic `#![no_std]` coupled-oscillator and neural-rhythm engine:
//!
//! - [`PhaseNetwork`]: `N` coupled phase oscillators (Kuramoto model) with
//!   all-to-all (`O(N)`) or dense matrix coupling, cited frequency
//!   distributions ([`FrequencyDistribution::Lorentzian`] and
//!   [`FrequencyDistribution::Gaussian`]), Euler–Maruyama phase noise from a
//!   seeded [`simbiguity_core::Rng`], and the complex [`OrderParameter`]
//!   `r · e^{iψ}`.
//! - [`Pair`]: two coupled oscillators obeying the Adler equation with locking
//!   condition `K ≥ |Δω|`, locked phase `φ* = asin(Δω / K)`, in-phase and
//!   anti-phase coupling ([`PairMode`]), and exact beat period
//!   `T = 2π / √(Δω² − K²)`.
//! - [`WilsonCowan`]: excitatory–inhibitory neural population dynamics with
//!   baseline-shifted sigmoid gains and refractory ceilings.
//! - [`JansenRit`]: the six-variable Jansen & Rit (1995) cortical column model
//!   generating an EEG-like output in millivolts with a spontaneous ~10 Hz
//!   alpha rhythm, plus thin [`power_spectrum`] and [`peak_frequency_hz`]
//!   wrappers delegating to `simbiguity_signals`.
//! - [`Swarm`]: spatial pulse-coupled firefly oscillators (Mirollo & Strogatz
//!   1990) with concave state function, visibility radius, line-of-sight
//!   occluders, external flashing LEDs, and Ermentrout (1991) frequency
//!   adaptation.
//!
//! Every model implements [`simbiguity_core::Simulation`] and
//! [`simbiguity_core::Snapshot`], integrates deterministically with RK4 +
//! Euler–Maruyama, and uses only `simbiguity_math::float` so runs are
//! bit-identical across native targets and WebAssembly.
//!
//! # Quickstart
//!
//! See `examples/rhythms_quickstart.rs` for the full sub-critical Kuramoto
//! example (`cargo run -p simbiguity-rhythms --example rhythms_quickstart`).
//!
//! ```
//! use simbiguity_core::{Seconds, Simulation};
//! use simbiguity_rhythms::{FrequencyDistribution, PhaseNetwork};
//!
//! let dist = FrequencyDistribution::Lorentzian { center: 2.0, gamma: 0.5 };
//! assert!((dist.critical_coupling() - 1.0).abs() < 1e-12);
//! assert_eq!(dist.theoretical_order(0.5), Some(0.0));
//!
//! let mut net = PhaseNetwork::from_distribution(400, dist, 0.5, 101).unwrap();
//! for _ in 0..100 {
//!     net.step(Seconds(0.02));
//! }
//! assert!(net.state().order.r < 0.25);
//! ```
#![cfg_attr(not(feature = "std"), no_std)]
#![forbid(unsafe_code)]
#![deny(missing_docs)]

extern crate alloc;

pub mod error;
pub mod fireflies;
pub mod jansen_rit;
pub mod kuramoto;
mod kuramoto_theory;
pub mod pair;
pub mod wilson_cowan;

pub use error::RhythmsError;
pub use fireflies::{
    inverse_state_function, state_function, FireflyParams, LedId, LedSource, LineOccluder,
    OccluderId, Swarm, SwarmInput, SwarmState,
};
pub use jansen_rit::{
    jansen_rit_sigmoid, peak_frequency_hz, power_spectrum, JansenRit, JansenRitInput,
    JansenRitParams, JansenRitState,
};
pub use kuramoto::{
    Coupling, FrequencyDistribution, OrderParameter, PhaseNetwork, PhaseNetworkInput,
    PhaseNetworkState,
};
pub use pair::{wrap_signed_pi, wrap_two_pi, Pair, PairInput, PairMode, PairState};
pub use wilson_cowan::{
    wilson_cowan_sigmoid, WilsonCowan, WilsonCowanInput, WilsonCowanParams, WilsonCowanState,
};
