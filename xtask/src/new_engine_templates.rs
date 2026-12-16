//! Rust crate templates for `cargo xtask new-engine <name>`.
//!
//! Templates are kept in Rust source as `const &str` literals with
//! `{{name}}` / `{{Name}}` / `{{title}}` / `{{blurb}}` / `{{version}}`
//! substitution so `public_api`, `capabilities`, `test_descriptions` and
//! `bridge_exports` never scan template files as real workspace crates.

use crate::new_engine::EngineSpec;
use crate::new_engine_edits::pascal_case;

/// Applies placeholder substitution to a template string.
pub fn render(template: &str, spec: &EngineSpec, version: &str) -> String {
    let pascal = pascal_case(&spec.name);
    let keywords = if spec.name.len() <= 20 {
        format!("[\"simulation\", \"{}\", \"no-std\"]", spec.name)
    } else {
        "[\"simulation\", \"education\", \"no-std\"]".to_string()
    };
    template
        .replace("{{name}}", &spec.name)
        .replace("{{Name}}", &pascal)
        .replace("{{title}}", &spec.title)
        .replace("{{blurb}}", &spec.blurb)
        .replace("{{version}}", version)
        .replace("{{keywords}}", &keywords)
}

/// Renders `crates/simbiguity-<name>/src/lib.rs`.
pub fn engine_lib_rs(spec: &EngineSpec, version: &str) -> String {
    render(ENGINE_LIB_RS, spec, version)
}

/// Renders `crates/simbiguity-<name>/src/error.rs`.
pub fn engine_error_rs(spec: &EngineSpec, version: &str) -> String {
    render(ENGINE_ERROR_RS, spec, version)
}

const ENGINE_LIB_RS: &str = r#"#![cfg_attr(
    not(test),
    deny(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::panic,
        clippy::unreachable
    )
)]
//! # simbiguity-{{name}}
//!
//! {{title}}: {{blurb}}
//!
//! This starter crate ships a seeded 1D drift-plus-jitter particle model:
//!
//! `x_{n+1} = x_n + v · dt + σ · √dt · Z`, where `Z ~ N(0, 1)` comes from
//! [`simbiguity_core::Rng`]. With `σ = 0` it reduces to exact constant-speed
//! kinematics you can check by hand; with `σ > 0` it exercises exact
//! [`simbiguity_core::Snapshot`] save/restore including RNG state.
//!
//! `#![no_std]` with `alloc`; enable the `std` feature for `std::error::Error`.
//!
//! # Quickstart
//!
//! See `examples/{{name}}_quickstart.rs` for the standalone example
//! (`cargo run -p simbiguity-{{name}} --example {{name}}_quickstart`).
//!
//! ```
//! use simbiguity_core::{Seconds, Simulation};
//! use simbiguity_{{name}}::{{{Name}}Params, {{Name}}Sim};
//!
//! let params = {{Name}}Params {
//!     velocity_m_s: 2.0,
//!     sigma: 0.0,
//!     initial_position_m: 0.0,
//! };
//! let mut sim = {{Name}}Sim::with_params(1, params).expect("valid params");
//! for _ in 0..10 {
//!     sim.step(Seconds(0.5));
//! }
//! assert_eq!(sim.state().position_m, 10.0);
//! ```
#![no_std]
#![forbid(unsafe_code)]
#![deny(missing_docs)]

extern crate alloc;

#[cfg(any(test, feature = "std"))]
extern crate std;

pub mod error;

pub use error::{{Name}}Error;

use simbiguity_core::{Rng, Seconds, Simulation, Snapshot};
use simbiguity_math::float;

/// Parameters for the starter 1D drift-plus-jitter particle model.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct {{Name}}Params {
    /// Deterministic drift velocity in metres per second (`m/s`).
    pub velocity_m_s: f64,
    /// Diffusion amplitude `σ` in `m / √s` (`0.0` for pure kinematics).
    pub sigma: f64,
    /// Starting position `x₀` in metres (`m`).
    pub initial_position_m: f64,
}

impl Default for {{Name}}Params {
    fn default() -> Self {
        Self {
            velocity_m_s: 2.0,
            sigma: 0.3,
            initial_position_m: 0.0,
        }
    }
}

/// Observable state of [`{{Name}}Sim`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct {{Name}}State {
    /// Particle position `x` in metres (`m`).
    pub position_m: f64,
    /// Elapsed simulation time `t` in seconds (`s`).
    pub time_s: f64,
    /// Completed fixed time steps.
    pub steps: u64,
}

/// External inputs accepted by [`{{Name}}Sim`] via [`Simulation::apply`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum {{Name}}Input {
    /// Updates the drift velocity (`m/s`) if finite.
    SetVelocity(f64),
    /// Updates the diffusion amplitude `σ` (`m / √s`) if finite and `>= 0.0`.
    SetSigma(f64),
}

/// Complete serialisable snapshot of [`{{Name}}Sim`], including its RNG state.
#[derive(Debug, Clone, PartialEq)]
pub struct {{Name}}Snapshot {
    params: {{Name}}Params,
    state: {{Name}}State,
    rng: Rng,
}

/// Seeded starter simulation implementing [`Simulation`] and [`Snapshot`].
#[derive(Debug, Clone, PartialEq)]
pub struct {{Name}}Sim {
    params: {{Name}}Params,
    state: {{Name}}State,
    rng: Rng,
}

impl {{Name}}Sim {
    /// Creates a starter simulation with default parameters and `seed`.
    pub fn new(seed: u64) -> Self {
        let params = {{Name}}Params::default();
        Self {
            params,
            state: {{Name}}State {
                position_m: params.initial_position_m,
                time_s: 0.0,
                steps: 0,
            },
            rng: Rng::new(seed),
        }
    }

    /// Creates a starter simulation after validating every parameter.
    pub fn with_params(seed: u64, params: {{Name}}Params) -> Result<Self, {{Name}}Error> {
        if !params.velocity_m_s.is_finite() {
            return Err({{Name}}Error::InvalidParameter {
                name: "velocity_m_s",
                value: params.velocity_m_s,
            });
        }
        if !params.sigma.is_finite() || params.sigma < 0.0 {
            return Err({{Name}}Error::InvalidParameter {
                name: "sigma",
                value: params.sigma,
            });
        }
        if !params.initial_position_m.is_finite() {
            return Err({{Name}}Error::InvalidParameter {
                name: "initial_position_m",
                value: params.initial_position_m,
            });
        }
        Ok(Self {
            params,
            state: {{Name}}State {
                position_m: params.initial_position_m,
                time_s: 0.0,
                steps: 0,
            },
            rng: Rng::new(seed),
        })
    }

    /// Advances the simulation by a strictly positive finite `dt`, returning an
    /// error instead of advancing when `dt <= 0` or non-finite.
    pub fn try_step(&mut self, dt: Seconds) -> Result<(), {{Name}}Error> {
        let dt_s = dt.get();
        if !dt_s.is_finite() || dt_s <= 0.0 {
            return Err({{Name}}Error::InvalidParameter {
                name: "dt",
                value: dt_s,
            });
        }
        let jitter = if self.params.sigma == 0.0 {
            0.0
        } else {
            self.params.sigma * float::sqrt(dt_s) * self.rng.normal()
        };
        self.state.position_m += self.params.velocity_m_s * dt_s + jitter;
        self.state.time_s += dt_s;
        self.state.steps += 1;
        Ok(())
    }

    /// Deterministic 64-bit FNV-1a fingerprint of the current simulation state.
    pub fn fingerprint(&self) -> u64 {
        let mut h: u64 = 0xcbf2_9ce4_8422_2325;
        let mix = |hash: &mut u64, word: u64| {
            for b in word.to_le_bytes() {
                *hash ^= u64::from(b);
                *hash = hash.wrapping_mul(0x0100_0000_01b3);
            }
        };
        mix(&mut h, self.state.position_m.to_bits());
        mix(&mut h, self.state.time_s.to_bits());
        mix(&mut h, self.state.steps);
        mix(&mut h, self.params.velocity_m_s.to_bits());
        mix(&mut h, self.params.sigma.to_bits());
        h
    }
}

impl Simulation for {{Name}}Sim {
    type State = {{Name}}State;
    type Input = {{Name}}Input;

    fn step(&mut self, dt: Seconds) {
        let _ = self.try_step(dt);
    }

    fn apply(&mut self, input: Self::Input) {
        match input {
            {{Name}}Input::SetVelocity(v) if v.is_finite() => {
                self.params.velocity_m_s = v;
            }
            {{Name}}Input::SetSigma(s) if s.is_finite() && s >= 0.0 => {
                self.params.sigma = s;
            }
            _ => {}
        }
    }

    fn state(&self) -> &Self::State {
        &self.state
    }
}

impl Snapshot for {{Name}}Sim {
    type Snapshot = {{Name}}Snapshot;

    fn snapshot(&self) -> Self::Snapshot {
        {{Name}}Snapshot {
            params: self.params,
            state: self.state,
            rng: self.rng.clone(),
        }
    }

    fn restore(&mut self, snapshot: &Self::Snapshot) {
        self.params = snapshot.params;
        self.state = snapshot.state;
        self.rng = snapshot.rng.clone();
    }
}

#[cfg(test)]
mod tests;
"#;

const ENGINE_ERROR_RS: &str = r#"//! Error type for [`crate::{{Name}}Sim`] construction and stepping.

use core::fmt;

/// Error returned when a parameter or time step supplied to [`crate::{{Name}}Sim`]
/// is non-finite or outside its valid physical range.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum {{Name}}Error {
    /// A scalar parameter was non-finite or out of range.
    InvalidParameter {
        /// Parameter name.
        name: &'static str,
        /// Rejected value.
        value: f64,
    },
}

impl fmt::Display for {{Name}}Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match *self {
            Self::InvalidParameter { name, value } => {
                write!(f, "invalid {{name}} parameter `{name}`: {value}")
            }
        }
    }
}

#[cfg(feature = "std")]
impl std::error::Error for {{Name}}Error {}
"#;
