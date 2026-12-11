//! # simbiguity-bioelectric
//!
//! Forward and inverse bioelectromagnetism: what scalp electrodes (EEG),
//! magnetometers (MEG), and limb leads (ECG) measure when electric currents
//! flow inside a body — and why Helmholtz (1853) proved the inverse problem
//! has no unique solution.
//!
//! This crate is a stateless **calculator** engine: given current dipoles and
//! a volume conductor, it returns electric potentials, magnetic fields, ECG
//! leads, minimum-norm estimates, and explicit null-space ("silent") sources.
//! Time-varying currents come from the caller (for example neural or cardiac
//! oscillators passed as plain SI numbers).
//!
//! ## Units
//! - Positions and radii: metres (`m`)
//! - Current dipole moments: ampere-metres (`A·m`; cortical dipoles are typically
//!   ~10 nA·m = `1e-8 A·m`, cardiac dipoles ~1 mA·m = `1e-3 A·m`)
//! - Conductivities: siemens per metre (`S/m`)
//! - Electric potentials / ECG leads: volts (`V`)
//! - Magnetic fields: tesla (`T`; MEG fields are typically tens to hundreds of fT)

#![cfg_attr(not(feature = "std"), no_std)]
#![forbid(unsafe_code)]
#![deny(missing_docs)]

extern crate alloc;

pub mod dipole;
pub mod error;
pub mod heart;
pub mod leadfield;
pub mod meg;
pub mod montage;
pub mod sphere;

pub use dipole::{
    infinite_medium_potential, CurrentDipole, BRAIN_CONDUCTIVITY, CSF_CONDUCTIVITY,
    SCALP_CONDUCTIVITY, SKULL_CONDUCTIVITY, TORSO_CONDUCTIVITY,
};
pub use error::BioelectricError;
pub use heart::{
    deg_to_rad, einthoven_residual, rad_to_deg, EcgLeads, LeadSwap, Torso, DEFAULT_TORSO_RADIUS,
    TYPICAL_HEART_DIPOLE_MOMENT,
};
pub use leadfield::{apply_reference, LeadField, Reference};
pub use meg::{sarvas_field, sarvas_radial_field, MU_0_OVER_4PI};
pub use montage::{fibonacci_cap, montage_10_20, montage_10_20_with_ears, montage_32, Electrode};
pub use sphere::{
    ConcentricSpheres, HomogeneousSphere, Shell, VolumeConductor, DEFAULT_HEAD_RADIUS,
    DEFAULT_MAX_TERMS, DEFAULT_SERIES_TOLERANCE,
};

#[cfg(test)]
mod tests;
