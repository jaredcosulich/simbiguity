#![cfg_attr(
    not(test),
    deny(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::panic,
        clippy::unreachable
    )
)]
//! # simbiguity-hemodynamics
//!
//! A deterministic, zero-dependency, `#![no_std]` hemodynamics engine for blood
//! flow responses following neural activity and the arterial pressure pulse:
//!
//! - [`hrf`]: the SPM canonical double-gamma hemodynamic response function
//!   (peak near 5 s, post-stimulus undershoot near 15.5 s), a single-lobe
//!   gamma-variate variant, linear convolution with event and block designs,
//!   and ridge-regularised least-squares deconvolution.
//! - [`balloon`]: the four-state nonlinear Balloon–Windkessel model
//!   (Buxton, Wong & Frank 1998; Friston et al. 2000) turning neural activity
//!   into vasodilatory signal `s`, flow `f`, venous volume `v`,
//!   deoxyhaemoglobin `q`, Stephan et al. (2007) BOLD signal, and real-unit
//!   blood volume change in millilitres (for Mosso's balance).
//! - [`windkessel`]: Otto Frank's (1899) two-element and Westerhof's (1971)
//!   three-element arterial windkessel models driven by a periodic cardiac
//!   ejection wave, illustrating pulse pressure and arterial stiffness.
//!
//! Both [`Balloon`] and [`Windkessel`] implement [`simbiguity_core::Simulation`]
//! and [`simbiguity_core::Snapshot`] with deterministic RK4 integration built
//! solely on [`simbiguity_math::float`].
//!
//! # Quickstart
//!
//! See `examples/hemodynamics_quickstart.rs` for the full Otto Frank arterial
//! Windkessel decay example (`cargo run -p simbiguity-hemodynamics --example hemodynamics_quickstart`).
//!
//! ```
//! use core::f64::consts::E;
//! use simbiguity_core::{Seconds, Simulation};
//! use simbiguity_hemodynamics::{Windkessel, WindkesselParams};
//!
//! let params = WindkesselParams::try_two_element(1.0, 1.5).unwrap();
//! let mut sim = Windkessel::try_new(params, 100.0).unwrap();
//! for _ in 0..300 {
//!     sim.step(Seconds(0.005));
//! }
//! let p = sim.state().compliance_pressure_mmhg;
//! assert!((p - 100.0 / E).abs() < 1e-4);
//! ```
#![no_std]
#![forbid(unsafe_code)]
#![deny(missing_docs)]

extern crate alloc;
#[cfg(any(test, feature = "std"))]
extern crate std;

pub mod balloon;
pub mod error;
pub mod hrf;
pub mod impedance;
pub mod windkessel;

pub use balloon::{Balloon, BalloonInput, BalloonParams, BalloonState};
pub use error::HemodynamicsError;
pub use hrf::{
    build_block_design, build_event_train, convolve, deconvolve, gamma_pdf, ln_gamma,
    CanonicalHrfParams, GammaVariateParams, Hrf, NeuralBlock, NeuralEvent,
};
pub use impedance::{half_sine_steady_state, input_impedance};
pub use windkessel::{
    CardiacWave, PulseSummary, Windkessel, WindkesselInput, WindkesselParams, WindkesselState,
};

#[cfg(test)]
mod balloon_exact_tests;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod windkessel_exact_tests;
