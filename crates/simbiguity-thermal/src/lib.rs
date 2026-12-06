//! # simbiguity-thermal
//!
//! Heat: why a cup of tea cools, a fire warms a room and a window loses more
//! heat than a brick wall.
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
#![warn(missing_docs)]

extern crate alloc;
#[cfg(any(test, feature = "std"))]
extern crate std;

pub mod error;
pub mod materials;
pub mod network;
pub mod scenes;

pub use error::ThermalError;
pub use network::{
    celsius_to_kelvin, conduction_watts, kelvin_to_celsius, radiated_watts, LinkId, LinkKind,
    NodeId, ThermalInput, ThermalNetwork, ThermalState, STEFAN_BOLTZMANN, ZERO_CELSIUS,
};
