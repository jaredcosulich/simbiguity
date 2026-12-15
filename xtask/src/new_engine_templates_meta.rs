//! Engine crate manifest, unit test, capability model card, timing inventory,
//! and headless quickstart templates for `cargo xtask new-engine <name>`.

use crate::new_engine::EngineSpec;
use crate::new_engine_templates::render;

/// Renders `crates/simbiguity-<name>/Cargo.toml`.
pub fn engine_cargo_toml(spec: &EngineSpec, version: &str) -> String {
    render(ENGINE_CARGO_TOML, spec, version)
}

/// Renders `crates/simbiguity-<name>/src/tests.rs`.
pub fn engine_tests_rs(spec: &EngineSpec, version: &str) -> String {
    render(ENGINE_TESTS_RS, spec, version)
}

/// Renders `crates/simbiguity-<name>/capabilities/<name>-starter-model.toml`.
pub fn engine_capability_toml(spec: &EngineSpec, version: &str) -> String {
    render(ENGINE_CAPABILITY_TOML, spec, version)
}

/// Renders `crates/simbiguity-<name>/timing-inventory.toml`.
pub fn engine_timing_inventory_toml(spec: &EngineSpec, version: &str) -> String {
    render(ENGINE_TIMING_INVENTORY_TOML, spec, version)
}

/// Renders `crates/simbiguity-<name>/examples/<name>_quickstart.rs`.
pub fn engine_quickstart_rs(spec: &EngineSpec, version: &str) -> String {
    render(ENGINE_QUICKSTART_RS, spec, version)
}

const ENGINE_CARGO_TOML: &str = r#"[package]
name = "simbiguity-{{name}}"
description = "{{title}}: {{blurb}}"
readme = "README.md"
keywords = {{keywords}}
categories = ["simulation", "science", "no-std"]
include = ["src/**", "examples/**", "Cargo.toml", "README.md"]
version.workspace = true
edition.workspace = true
license.workspace = true
authors.workspace = true
repository.workspace = true
rust-version.workspace = true

[package.metadata.docs.rs]
features = ["std"]

[features]
default = ["std"]
std = ["simbiguity-core/std", "simbiguity-math/std"]

[dependencies]
simbiguity-core = { path = "../simbiguity-core", version = "{{version}}", default-features = false }
simbiguity-math = { path = "../simbiguity-math", version = "{{version}}", default-features = false }

[[example]]
name = "{{name}}_quickstart"
test = true
"#;

const ENGINE_TESTS_RS: &str = r#"use simbiguity_core::{Seconds, Simulation, Snapshot};

use crate::{{{Name}}Error, {{Name}}Params, {{Name}}Sim};

/// With zero diffusion (`σ = 0`), a particle starting at `x₀ = 0 m` moving at
/// `v = 2 m/s` for 10 steps of `dt = 0.5 s` lands bit-exactly at `10.0 m`.
#[test]
fn starter_moves_at_constant_speed() {
    let params = {{Name}}Params {
        velocity_m_s: 2.0,
        sigma: 0.0,
        initial_position_m: 0.0,
    };
    let mut sim = {{Name}}Sim::with_params(1, params).expect("valid starter params");
    for _ in 0..10 {
        sim.step(Seconds(0.5));
    }
    assert_eq!(sim.state().position_m.to_bits(), 10.0_f64.to_bits());
    assert_eq!(sim.state().steps, 10);
}

/// Capturing a snapshot, stepping 50 noisy steps (`σ = 0.3`, seed `42`),
/// restoring the snapshot, and stepping 50 times again yields a bit-identical
/// state fingerprint (difference `0`).
#[test]
fn starter_snapshot_replays_bit_identically() {
    let params = {{Name}}Params {
        velocity_m_s: 1.5,
        sigma: 0.3,
        initial_position_m: 0.0,
    };
    let mut sim = {{Name}}Sim::with_params(42, params).expect("valid starter params");
    let snap = sim.snapshot();
    for _ in 0..50 {
        sim.step(Seconds(0.1));
    }
    let first = sim.fingerprint();
    sim.restore(&snap);
    for _ in 0..50 {
        sim.step(Seconds(0.1));
    }
    let second = sim.fingerprint();
    assert_eq!(first ^ second, 0);
}

/// `try_step` refuses zero, negative, and non-finite time steps with
/// `InvalidParameter { name: "dt", .. }` while leaving state untouched.
#[test]
fn starter_rejects_non_positive_dt() {
    let mut sim = {{Name}}Sim::new(7);
    for bad_dt in [0.0, -0.5, f64::NAN, f64::INFINITY] {
        let err = sim
            .try_step(Seconds(bad_dt))
            .expect_err("non-positive or non-finite dt must fail");
        assert!(matches!(
            err,
            {{Name}}Error::InvalidParameter { name: "dt", .. }
        ));
    }
    assert_eq!(sim.state().steps, 0);
}
"#;

const ENGINE_CAPABILITY_TOML: &str = r#"[[capability]]
name = "{{title}} starter drift-plus-jitter particle"
description = "Starter deterministic 1D drift-plus-jitter particle model verifying constant-speed kinematics, seeded snapshot replay, and parameter validation before engine-specific physics replaces it."
demo = "demos/{{name}}/"
model = "Discrete Euler-Maruyama 1D drift-plus-jitter update x_{n+1} = x_n + v*dt + sigma*sqrt(dt)*Z with Z ~ N(0, 1) from simbiguity_core::Rng."
assumptions = [
    "One-dimensional particle motion with constant drift velocity v and diffusion amplitude sigma.",
    "Time step dt is strictly positive and finite; sigma = 0 yields exact deterministic kinematics.",
]
valid_range = "Finite velocity_m_s and initial_position_m, finite non-negative sigma >= 0, and strictly positive finite dt > 0."
references = [
    { title = "Kloeden & Platen, Numerical Solution of Stochastic Differential Equations (Springer, 1992)", url = "https://doi.org/10.1007/978-3-662-12616-5" },
]
proves = [
    "tests::starter_moves_at_constant_speed",
    "tests::starter_snapshot_replays_bit_identically",
    "tests::starter_rejects_non_positive_dt",
]
"#;

const ENGINE_TIMING_INVENTORY_TOML: &str = r#"# Per-crate timing test inventory for simbiguity-{{name}}.
# Add [[entry]] blocks whenever a test asserts on Instant::now or CpuStopwatch.
"#;

const ENGINE_QUICKSTART_RS: &str = r#"//! # {{title}} quickstart
//!
//! Builds a [`simbiguity_{{name}}::{{Name}}Sim`] with a fixed seed, steps 10
//! times, and prints the resulting particle state.
//!
//! ```text
//! cargo run -p simbiguity-{{name}} --example {{name}}_quickstart
//! ```

use simbiguity_core::{Seconds, Simulation};
use simbiguity_{{name}}::{{{Name}}Error, {{Name}}Params, {{Name}}Sim, {{Name}}State};

fn run() -> Result<{{Name}}State, {{Name}}Error> {
    let params = {{Name}}Params {
        velocity_m_s: 2.0,
        sigma: 0.0,
        initial_position_m: 0.0,
    };
    let mut sim = {{Name}}Sim::with_params(42, params)?;
    for _ in 0..10 {
        sim.step(Seconds(0.5));
    }
    Ok(*sim.state())
}

fn main() -> Result<(), {{Name}}Error> {
    let state = run()?;
    println!(
        "{{title}} starter: x = {:.2} m, t = {:.2} s, steps = {}",
        state.position_m, state.time_s, state.steps
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The headless quickstart advances 10 steps of `0.5 s` at `2.0 m/s` and
    /// arrives bit-exactly at `10.0 m`.
    #[test]
    fn quickstart_reaches_ten_metres() {
        let state = run().expect("quickstart params are valid");
        assert_eq!(state.position_m, 10.0);
        assert_eq!(state.steps, 10);
    }
}
"#;
