#![cfg_attr(
    not(test),
    deny(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::panic,
        clippy::unreachable
    )
)]
//! # simbiguity-perception
//!
//! A deterministic, zero-dependency, `#![no_std]` perception and psychophysics
//! engine simulating a perceiving observer across five classic experimental
//! paradigms:
//!
//! - [`weber`]: Weber's law (just-noticeable differences `ΔI = k · I`),
//!   Fechner's logarithmic sensation scale, and Stevens's power law with cited
//!   sensory exponents.
//! - [`detection`]: Equal-variance Gaussian signal detection theory (`d'`,
//!   criterion `c`, likelihood ratio `β`, ROC curves, 2AFC, and deterministic
//!   [`normal_cdf`] / [`inverse_normal_cdf`]).
//! - [`psychometric`]: Cumulative-normal and Weibull psychometric functions
//!   and Levitt's adaptive up–down staircases ([`Staircase`]).
//! - [`reaction`]: Ex-Gaussian reaction-time distributions with seeded
//!   sampling ([`ReactionSim`]), Donders's subtraction method, and Hick–Hyman's
//!   law.
//! - [`retinotopy`]: The complex-log visual-field-to-V1 cortical map with
//!   Horton & Hoyt's (1991) magnification (`17.3 / (E + 0.75)` mm/deg),
//!   lesion-to-scotoma forward and inverse mapping, non-unique equivalent
//!   lesions, and the physiological blind spot.
//!
//! [`DetectionSim`], [`Staircase`] and [`ReactionSim`] implement
//! [`simbiguity_core::Simulation`] and [`simbiguity_core::Snapshot`] (one
//! trial per step) with deterministic seeded randomness from
//! [`simbiguity_core::Rng`].
//!
//! # Quickstart
//!
//! See `examples/perception_quickstart.rs` for the full Weber's law and
//! signal-detection `Observer` / `DetectionSim` example
//! (`cargo run -p simbiguity-perception --example perception_quickstart`).
//!
//! ```
//! use simbiguity_perception::{jnd, weber_fraction, Modality, Observer};
//!
//! let k = Modality::Heaviness.weber_fraction();
//! let jnd_100 = jnd(100.0, k).unwrap();
//! let jnd_500 = jnd(500.0, k).unwrap();
//! assert!((jnd_100 - 2.0).abs() < 1e-12);
//! assert!((weber_fraction(jnd_500, 500.0).unwrap() - k).abs() < 1e-15);
//!
//! let (hit, fa) = Observer::try_new(2.0, 0.0).unwrap().expected_rates();
//! assert!((hit - 0.8413).abs() < 1e-3 && (fa - 0.1587).abs() < 1e-3);
//! ```
#![no_std]
#![forbid(unsafe_code)]
#![deny(missing_docs)]

extern crate alloc;
#[cfg(any(test, feature = "std"))]
extern crate std;

pub mod detection;
pub mod error;
pub mod psychometric;
pub mod reaction;
pub mod retinotopy;
mod retinotopy_lesions;
mod staircase;
mod staircase_chain;
pub mod weber;

pub use detection::{
    beta, correct_extreme_rate, criterion, d_prime, d_prime_2afc, inverse_normal_cdf, normal_cdf,
    normal_pdf, rates_from_d_prime, roc_auc, roc_curve, two_afc_proportion_correct, DetectionInput,
    DetectionSim, DetectionState, DetectionTrial, Observer,
};
pub use error::PerceptionError;
pub use psychometric::{
    PsychometricFunction, PsychometricKind, Staircase, StaircaseInput, StaircaseRule,
    StaircaseState, StaircaseStepMode, StaircaseTrial,
};
pub use reaction::{
    donders_subtraction, hick_hyman_rt, hick_rt, DondersEstimate, ExGaussian, ReactionInput,
    ReactionSim, ReactionState,
};
pub use retinotopy::{
    cortical_distance_mm, cortical_to_visual, find_equivalent_lesions, lesions_from_scotoma,
    magnification_mm_per_deg, scotoma_iou, scotoma_mask, visual_to_cortical, BlindSpot,
    CorticalLesion, CorticalPoint, Eye, Hemisphere, LesionCandidate, RetinotopyParams, VisualPoint,
    HORTON_HOYT_A_MM, HORTON_HOYT_OFFSET_DEG, MAX_ECCENTRICITY_DEG,
};
pub use weber::{
    fechner_sensation, jnd, stevens_magnitude, stevens_ratio, weber_fraction, Modality,
};
