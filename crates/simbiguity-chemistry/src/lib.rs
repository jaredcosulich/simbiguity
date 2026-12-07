//! # simbiguity-chemistry
//!
//! Reaction rates: how fast things change. Invisible ink that browns when
//! the paper is warmed, paper that scorches if held there too long, paint
//! that fades in sunlight, radium on an old dial decaying over centuries.
//!
//! Each change is tracked as a **progress** from 0 (untouched) to 1
//! (complete), and moves on by a **first-order** rate law: in each moment a
//! fixed share of what is left changes, so the untouched fraction falls as
//! `e^(−k·t)` and halves every `t½ = ln 2 / k`. What sets the rate constant
//! `k` is the interesting part:
//!
//! - **Nothing** (radioactive decay): a fixed half-life.
//! - **Temperature**, by the Arrhenius equation `k = A·e^(−Eₐ/RT)`: why ten
//!   degrees can double a rate, and why lemon-juice ink browns long before
//!   the paper it is written on scorches.
//! - **Light**, by the dose received in lux·hours: 100 lux for ten hours
//!   fades a dye as much as 1000 lux for one (reciprocity), graded against
//!   the conservator's Blue Wool scale.
//!
//! A change that matters to a person ("the ink is readable", "the paper is
//! scorched") is a named **visible change** at a stated progress, so a game
//! asks the engine rather than inventing its own cut-off.
//!
//! ## Modules
//!
//! - [`rates`]: the rate laws as plain functions.
//! - [`catalog`]: a starter set of house-scale reactions, each with a
//!   source and a note of whether it is measured or fitted.
//! - [`reactions`]: [`Reactions`], many progress values stepped together on
//!   the fixed clock (implements `Simulation` and `Snapshot`).
//! - [`scenes`]: a letter by a lamp, a painting by a window and a radium
//!   dial, ready to run.
//!
//! ## Coupling with other engines
//!
//! This crate knows nothing of heat, sunlight or rendering. A program reads
//! a temperature from the heat engine, or a light level from the sky or the
//! renderer, and passes the number in with [`Reactions::set_conditions`];
//! it reads back how far each reaction has gone. No combustion here:
//! burning is heat release plus moving gas plus these rates, and belongs
//! where those meet.
//!
//! ## Assumptions
//!
//! Each reaction is well mixed (no diffusion), its composition fixed apart
//! from its own progress, and its rate set by the conditions at the start of
//! each step.
//!
//! ## Determinism
//!
//! Stepping uses only `+ − × ÷` and the deterministic `exp` and `ln` from
//! `simbiguity-math`, so the same reactions stepped the same way give
//! bit-identical progress natively and in WASM.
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

pub mod catalog;
pub mod error;
pub mod rates;
pub mod reactions;
pub mod scenes;

pub use catalog::{Basis, Reaction, Threshold};
pub use error::ChemistryError;
pub use rates::{celsius_to_kelvin, kelvin_to_celsius, Conditions, RateLaw};
pub use reactions::{ReactionId, ReactionInput, Reactions, ReactionsState};
