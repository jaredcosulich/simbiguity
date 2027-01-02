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
//! A zero-dependency, `#![no_std]` locomotion engine for legged animals
//! (human, dog, horse, cat), undulating fish (trout, eel, tuna), and flapping
//! birds (pigeon, gull, hummingbird).
//!
//! # Quickstart
//!
//! See `examples/locomotion_quickstart.rs` for the full inverted-pendulum,
//! pigeon stall-speed, and stepped `Animal` example
//! (`cargo run -p simbiguity-locomotion --example locomotion_quickstart`).
//!
//! ```
//! use simbiguity_locomotion::{
//!     max_walk_speed, minimum_flight_speed, AIR_DENSITY_SEA_LEVEL, GRAVITY,
//! };
//!
//! let v_walk_max = max_walk_speed(0.9, GRAVITY).unwrap();
//! let v_pigeon_min = minimum_flight_speed(0.40, 0.060, 1.5, AIR_DENSITY_SEA_LEVEL, GRAVITY);
//! assert!((v_walk_max - 2.971).abs() <= 0.005);
//! assert!((v_pigeon_min - 8.44).abs() <= 0.01);
//! ```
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
//! - **Swimming** ([`swim`]): Lighthill elongated-body reactive thrust,
//!   carangiform/anguilliform/thunniform midline travelling waves, and the
//!   Strouhal cruising band $\mathrm{St} = f A / U \in [0.2, 0.4]$.
//! - **Flapping flight** ([`fly`]): wing-loading minimum speed
//!   $V_{\min} = \sqrt{2 m g / (\rho S C_{L,\max})}$, Pennycuick (2008)
//!   wingbeat frequency scaling, quasi-steady blade-element lift, stall below
//!   $V_{\min}$, and hummingbird hovering.
//!
//! ## Using alone or in lockstep
//!
//! [`Animal`], [`Swimmer`], and [`Flyer`] implement
//! [`simbiguity_core::Simulation`] and [`simbiguity_core::Snapshot`] for
//! deterministic stepping, save/restore, and [`simbiguity_core::Lockstep`]
//! composition.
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
pub mod fly;
mod gait;
pub mod ik;
pub mod pendulum;
mod skeleton;
pub mod slip;
mod slip_events;
mod state;
mod stepping;
pub mod swim;

pub use allometry::{
    allometric_leg_stiffness, natural_pendulum_omega, BodyPlan, LimbArrangement, Species, GRAVITY,
};
pub use animal::Animal;
pub use cpg::{wrap_unit, CentralPatternGenerator, Gait};
pub use error::LocomotionError;
pub use fly::{
    blade_element_lift_coeff, minimum_flight_speed, pennycuick_wingbeat_frequency, wing_loading,
    FlightRegime, Flyer, FlyerInput, FlyerPlan, FlyerPreset, FlyerState, WingAngles,
    AIR_DENSITY_SEA_LEVEL, WING_STRIPS,
};
pub use ik::{solve_two_link_fk, solve_two_link_ik, KneeBend, TwoLinkAngles, TwoLinkPose};
pub use pendulum::{
    froude_number, max_walk_speed, speed_for_froude, vault_height_offset, InvertedPendulum,
};
pub use skeleton::{
    bone_segment_frame, BIPED_BONE_COUNT, BIPED_BONE_NAMES, QUADRUPED_BONE_COUNT,
    QUADRUPED_BONE_NAMES,
};
pub use slip::{SlipModel, SlipPhase};
pub use state::{AnimalInput, AnimalState, FootContact, LegAngles, LegId};
pub use swim::{
    hydrodynamic_drag, lighthill_power, lighthill_thrust, strouhal_number, Swimmer, SwimmerInput,
    SwimmerPlan, SwimmerPreset, SwimmerState, SwimmingMode, MIDLINE_POINTS, STROUHAL_OPTIMAL_MAX,
    STROUHAL_OPTIMAL_MIN, WATER_DENSITY_FRESH, WATER_DENSITY_SEA,
};
