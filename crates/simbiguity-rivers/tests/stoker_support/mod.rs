//! Support modules for the Stoker (1957) wet-bed dam-break validation suite.

pub mod analytic;
pub mod harness;

pub use analytic::StokerState;
pub use harness::{l1_depth_error, measure_bore_speed, plateau_means, step_to_time};
