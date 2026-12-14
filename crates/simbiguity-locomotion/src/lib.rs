#![cfg_attr(
    not(test),
    deny(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::panic,
        clippy::unreachable
    )
)]
//! # simbiguity-locomotion
//!
//! A zero-dependency, `#![no_std]` legged-locomotion engine for bipeds and
//! quadrupeds (human, dog, horse, cat) walking, trotting, pacing, cantering and
//! galloping over flat or uneven ground.
//!
//! ## Physics models
//!
//! - **Walking** ([`pendulum`]): inverted pendulum vaulting over a stiff stance
//!   leg with hard kinematic ceiling $v_{\max} = \sqrt{g L}$ (Alexander 1989)
//!   and duty factor $\beta > 0.5$.
//! - **Running, trotting, pacing, cantering & galloping** ([`slip`]):
//!   Spring-Loaded Inverted Pendulum (SLIP, Blickhan 1989) with allometric leg
//!   stiffness $k_{\text{leg}} = 715\,M^{0.67}\ \text{N/m}$ (Farley et al. 1993)
//!   and duty factor $\beta < 0.5$.
//! - **Coordination** ([`cpg`]): coupled phase-oscillator central pattern
//!   generator (CPG) that switches gait smoothly when the Froude number
//!   $\mathrm{Fr} = v^2 / (g L)$ crosses measured thresholds.
//! - **Animation output** ([`ik`]): analytical two-link inverse kinematics from
//!   hip to foot producing hip and knee joint angles directly ready for skinning.
//!
//! ## Using alone or in lockstep
//!
//! [`Animal`] implements [`simbiguity_core::Simulation`] and
//! [`simbiguity_core::Snapshot`] for deterministic stepping, save/restore, and
//! [`simbiguity_core::Lockstep`] composition, while [`Animal::step`] accepts
//! any terrain closure `ground_at(x, z) -> height`.
#![no_std]
#![forbid(unsafe_code)]
#![deny(missing_docs)]

extern crate alloc;
#[cfg(any(test, feature = "std"))]
extern crate std;

pub mod allometry;
mod animal;
pub mod cpg;
pub mod error;
pub mod ik;
pub mod pendulum;
pub mod slip;
mod state;
mod stepping;

pub use allometry::{
    allometric_leg_stiffness, natural_pendulum_omega, BodyPlan, LimbArrangement, Species, GRAVITY,
};
pub use animal::Animal;
pub use cpg::{wrap_unit, CentralPatternGenerator, Gait};
pub use error::LocomotionError;
pub use ik::{solve_two_link_fk, solve_two_link_ik, KneeBend, TwoLinkAngles, TwoLinkPose};
pub use pendulum::{
    froude_number, max_walk_speed, speed_for_froude, vault_height_offset, InvertedPendulum,
};
pub use slip::{SlipModel, SlipPhase};
pub use state::{AnimalInput, AnimalState, FootContact, LegAngles, LegId};
