//! # simbiguity-thermal
//!
//! Heat: why a cup of tea cools, a fire warms a room and a window loses more
//! heat than a brick wall.
//!
//! # Quickstart
//!
//! See `examples/thermal_quickstart.rs` for the full Newton-cooling tea example
//! (`cargo run -p simbiguity-thermal --example thermal_quickstart`).
//!
//! ```
//! use simbiguity_core::{Seconds, Simulation};
//! use simbiguity_thermal::{celsius_to_kelvin, kelvin_to_celsius, LinkKind, ThermalNetwork};
//!
//! let mut net = ThermalNetwork::new();
//! let tea = net.add_mass(300.0, celsius_to_kelvin(80.0)).unwrap();
//! let room = net.add_boundary(celsius_to_kelvin(20.0)).unwrap();
//! net.link(tea, room, LinkKind::Conductance(0.5)).unwrap();
//! for _ in 0..600 {
//!     net.step(Seconds(1.0));
//! }
//! let temp_c = kelvin_to_celsius(net.temperature(tea).unwrap());
//! let expected_c = 20.0 + 60.0 / core::f64::consts::E;
//! assert!((temp_c - expected_c).abs() < 0.05);
//! ```
//!
//! The world is modelled as a **thermal network**: lumps of stuff (a cup, the
//! air in a room, a wall) that each have one temperature, joined by links
//! that carry heat from hot to cold. Heat crosses a link in one of three ways:
//!
//! - **Conduction** through a solid (Fourier's law, `q = k·A·ΔT/L`): a brick
//!   wall, a pane of glass, the handle of a pan.
//! - **Convection** into a moving fluid (Newton's law of cooling,
//!   `q = h·A·ΔT`): tea warming the air above it.
//! - **Radiation** as infrared light (Stefan–Boltzmann, `q = ε·σ·A·(T₁⁴ − T₂⁴)`):
//!   the glow you feel from a fire across the room.
//!
//! ## It is a circuit
//!
//! The same maths describes an electric circuit of resistors and capacitors,
//! term for term:
//!
//! | Heat | Electricity |
//! |---|---|
//! | temperature `T` (K) | voltage `V` (V) |
//! | heat flow `q` (W) | current `I` (A) |
//! | thermal resistance `R = L/(k·A)` (K/W) | resistance `R` (Ω) |
//! | heat capacity `C = m·c` (J/K) | capacitance `C` (F) |
//! | heater power `P` (W) | current source (A) |
//! | the outdoors (fixed `T`) | a battery / ground (fixed `V`) |
//! | `q = ΔT / R` | Ohm's law `I = ΔV / R` |
//!
//! So two layers of a wall add their resistances like resistors in series,
//! and a cup of tea cools exactly as a capacitor discharges through a
//! resistor: exponentially, with time constant `τ = R·C`.
//!
//! ## Units
//!
//! Temperatures are in **kelvin** inside the engine, because radiation needs
//! absolute temperature; [`celsius_to_kelvin`] and [`kelvin_to_celsius`]
//! convert at the edges. Energy is in joules, power in watts, time in seconds.
//!
//! ## Coupling with other engines
//!
//! This crate knows nothing of circuits or weather. A program that wants a
//! bulb to warm its lampshade reads the bulb's wasted power from the circuits
//! engine and passes it here as [`ThermalInput::SetPower`]; one that wants a
//! filament's resistance to follow its temperature reads
//! [`ThermalNetwork::temperature`] and passes the number back. Plain numbers
//! cross between engines; neither depends on the other.
//!
//! ## Determinism
//!
//! Stepping uses only `+ − × ÷` and the shared LU solver, with a fixed
//! number of rounds wherever there is iteration, so the same network stepped
//! the same way gives bit-identical temperatures natively and in WASM.
#![cfg_attr(
    not(test),
    deny(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::panic,
        clippy::unreachable
    )
)]
#![no_std]
#![forbid(unsafe_code)]
#![deny(missing_docs)]

extern crate alloc;
#[cfg(any(test, feature = "std"))]
extern crate std;

pub mod error;
pub mod fin;
mod laws;
pub mod materials;
pub mod network;
pub mod scenes;
mod solver;
#[cfg(test)]
mod transient_conduction_tests;

pub use error::ThermalError;
pub use network::{
    celsius_to_kelvin, conduction_watts, fin_efficiency, kelvin_to_celsius, pin_fin_heat_watts,
    pin_fin_tip_kelvin, radiated_watts, FinTip, LinkId, LinkKind, NodeId, ThermalInput,
    ThermalNetwork, ThermalState, STEFAN_BOLTZMANN, ZERO_CELSIUS,
};
