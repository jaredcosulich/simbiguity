//! Support modules for the Thacker (1981) / SWASHES §4.2.1 planar parabolic
//! bowl moving-shoreline validation suite.

pub mod analytic;
pub mod harness;

pub use analytic::THACKER_AMPLITUDE;
pub use harness::{build_thacker_bowl, shared_thacker_oscillation, ThackerRun};
