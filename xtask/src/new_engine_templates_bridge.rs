//! WebAssembly bridge crate templates for `cargo xtask new-engine <name>`.

use crate::new_engine::EngineSpec;
use crate::new_engine_templates::render;

/// Golden FNV-1a 64 fingerprint for the starter 1D drift-plus-jitter model
/// (`seed = 42`, `steps = 20`, `dt = 0.05 s`, default `velocity_m_s = 2.0`, `sigma = 0.3`).
pub const STARTER_GOLDEN_FINGERPRINT: &str = "14230667154047692346";

/// Sorted list of C-ABI exports emitted by the starter bridge template.
pub fn bridge_export_names(name: &str) -> Vec<String> {
    let mut exports = vec![
        format!("{name}_abi_version"),
        format!("{name}_det_probe"),
        format!("{name}_det_replay"),
        format!("{name}_fingerprint"),
        format!("{name}_free"),
        format!("{name}_last_error_len"),
        format!("{name}_last_error_ptr"),
        format!("{name}_new"),
        format!("{name}_readouts"),
        format!("{name}_step"),
        format!("{name}_text_ptr"),
    ];
    exports.sort();
    exports
}

/// Renders `crates/simbiguity-<name>-wasm/Cargo.toml`.
pub fn bridge_cargo_toml(spec: &EngineSpec, version: &str) -> String {
    render(BRIDGE_CARGO_TOML, spec, version)
}

/// Renders `crates/simbiguity-<name>-wasm/src/lib.rs`.
pub fn bridge_lib_rs(spec: &EngineSpec, version: &str) -> String {
    render(BRIDGE_LIB_RS, spec, version)
}

/// Renders `crates/simbiguity-<name>-wasm/src/tests.rs`.
pub fn bridge_tests_rs(spec: &EngineSpec, version: &str) -> String {
    render(BRIDGE_TESTS_RS, spec, version)
}

/// Renders `crates/simbiguity-<name>-wasm/src/determinism.rs`.
pub fn bridge_determinism_rs(spec: &EngineSpec, version: &str) -> String {
    render(BRIDGE_DETERMINISM_RS, spec, version)
}

/// Renders `crates/simbiguity-<name>-wasm/determinism.toml`.
pub fn bridge_determinism_toml(spec: &EngineSpec, version: &str) -> String {
    render(BRIDGE_DETERMINISM_TOML, spec, version)
        .replace("{{starter_golden}}", STARTER_GOLDEN_FINGERPRINT)
}

const BRIDGE_CARGO_TOML: &str = r#"[package]
name = "simbiguity-{{name}}-wasm"
description = "WASM bindings for simbiguity-{{name}}: {{title}} browser ABI."
version.workspace = true
edition.workspace = true
license.workspace = true
authors.workspace = true
repository.workspace = true
rust-version.workspace = true
publish = false

[lib]
crate-type = ["cdylib", "rlib"]

[dependencies]
simbiguity-core = { path = "../simbiguity-core", version = "{{version}}", features = ["std"] }
simbiguity-{{name}} = { path = "../simbiguity-{{name}}", version = "{{version}}", features = ["std"] }
"#;

const BRIDGE_LIB_RS: &str = r#"//! WebAssembly browser bridge for [`simbiguity_{{name}}`].
//!
//! Exports a flat C-ABI (`{{name}}_*`) over shared linear memory for
//! `site/demos/{{name}}/` and native-vs-WASM determinism verification.
#![forbid(unsafe_code)]
#![deny(missing_docs)]

mod determinism;

use std::cell::RefCell;

pub use determinism::{{{name}}_det_probe, {{name}}_det_replay};
use simbiguity_core::{Seconds, Simulation};
use simbiguity_{{name}}::{{Name}}Sim;

/// Browser ABI version spoken by `{{name}}_*` exports.
pub const ABI_VERSION: u32 = 1;

const STEP_DT_S: f64 = 0.05;

struct BridgeInstance {
    sim: {{Name}}Sim,
}

thread_local! {
    static INSTANCES: RefCell<Vec<Option<BridgeInstance>>> = const { RefCell::new(Vec::new()) };
    static LAST_ERROR: RefCell<String> = const { RefCell::new(String::new()) };
    static LAST_TEXT: RefCell<String> = const { RefCell::new(String::new()) };
}

fn clear_error() {
    LAST_ERROR.with(|e| e.borrow_mut().clear());
}

fn set_error(msg: &str) {
    LAST_ERROR.with(|e| {
        let mut guard = e.borrow_mut();
        guard.clear();
        guard.push_str(msg);
    });
}

fn with_instance<R>(handle: usize, f: impl FnOnce(&BridgeInstance) -> R) -> Option<R> {
    if handle == 0 {
        set_error("null {{name}} handle");
        return None;
    }
    INSTANCES.with(|slots| {
        let guard = slots.borrow();
        match guard.get(handle - 1).and_then(Option::as_ref) {
            Some(inst) => Some(f(inst)),
            None => {
                set_error("invalid or freed {{name}} handle");
                None
            }
        }
    })
}

fn with_instance_mut<R>(handle: usize, f: impl FnOnce(&mut BridgeInstance) -> R) -> Option<R> {
    if handle == 0 {
        set_error("null {{name}} handle");
        return None;
    }
    INSTANCES.with(|slots| {
        let mut guard = slots.borrow_mut();
        match guard.get_mut(handle - 1).and_then(Option::as_mut) {
            Some(inst) => Some(f(inst)),
            None => {
                set_error("invalid or freed {{name}} handle");
                None
            }
        }
    })
}

/// Returns the browser ABI version spoken by this bridge (`1`).
#[no_mangle]
pub extern "C" fn {{name}}_abi_version() -> u32 {
    ABI_VERSION
}

/// Pointer to the last UTF-8 error message.
#[no_mangle]
pub extern "C" fn {{name}}_last_error_ptr() -> *const u8 {
    LAST_ERROR.with(|e| e.borrow().as_ptr())
}

/// Byte length of the last UTF-8 error message.
#[no_mangle]
pub extern "C" fn {{name}}_last_error_len() -> usize {
    LAST_ERROR.with(|e| e.borrow().len())
}

/// Allocates a new starter simulation seeded with `seed` and returns its handle.
#[no_mangle]
pub extern "C" fn {{name}}_new(seed: u32) -> usize {
    clear_error();
    let inst = BridgeInstance {
        sim: {{Name}}Sim::new(u64::from(seed)),
    };
    INSTANCES.with(|slots| {
        let mut guard = slots.borrow_mut();
        guard.push(Some(inst));
        guard.len()
    })
}

/// Releases a simulation handle allocated by [`{{name}}_new`].
#[no_mangle]
pub extern "C" fn {{name}}_free(handle: usize) {
    clear_error();
    if handle == 0 {
        return;
    }
    INSTANCES.with(|slots| {
        let mut guard = slots.borrow_mut();
        if let Some(slot) = guard.get_mut(handle - 1) {
            *slot = None;
        }
    });
}

/// Advances the simulation by `steps` fixed steps (`dt = 0.05 s`).
/// Returns `0` on success or `-1` if `handle` is null or freed.
#[no_mangle]
pub extern "C" fn {{name}}_step(handle: usize, steps: u32) -> i32 {
    clear_error();
    let updated = with_instance_mut(handle, |inst| {
        for _ in 0..steps {
            inst.sim.step(Seconds(STEP_DT_S));
        }
    });
    if updated.is_some() {
        0
    } else {
        -1
    }
}

/// Returns the 64-bit deterministic state fingerprint (or `0` for an invalid handle).
#[no_mangle]
pub extern "C" fn {{name}}_fingerprint(handle: usize) -> u64 {
    clear_error();
    with_instance(handle, |inst| inst.sim.fingerprint()).unwrap_or(0)
}

/// Formats JSON readouts for `handle` into the shared text buffer and returns
/// its byte length (`0` on invalid handle).
#[no_mangle]
pub extern "C" fn {{name}}_readouts(handle: usize) -> usize {
    clear_error();
    let Some(json) = with_instance(handle, |inst| {
        let s = inst.sim.state();
        format!(
            "{{\"positionM\":{:.6},\"timeS\":{:.6},\"steps\":{}}}",
            s.position_m, s.time_s, s.steps
        )
    }) else {
        return 0;
    };
    LAST_TEXT.with(|buf| {
        let mut guard = buf.borrow_mut();
        guard.clear();
        guard.push_str(&json);
        guard.len()
    })
}

/// Pointer to the UTF-8 JSON buffer populated by [`{{name}}_readouts`], or null
/// if `handle` is invalid.
#[no_mangle]
pub extern "C" fn {{name}}_text_ptr(handle: usize) -> *const u8 {
    clear_error();
    if with_instance(handle, |_| ()).is_none() {
        return core::ptr::null();
    }
    LAST_TEXT.with(|buf| buf.borrow().as_ptr())
}

#[cfg(test)]
mod tests;
"#;

const BRIDGE_TESTS_RS: &str = r#"use super::*;

/// Calling bridge exports on a null (`0`) or previously freed handle never
/// panics and records a non-empty error message.
#[test]
fn exports_never_panic_on_zero_or_freed_handle() {
    assert_eq!({{name}}_abi_version(), ABI_VERSION);
    assert_eq!({{name}}_step(0, 5), -1);
    assert!({{name}}_last_error_len() > 0);
    assert!(!{{name}}_last_error_ptr().is_null());
    assert_eq!({{name}}_fingerprint(0), 0);
    assert_eq!({{name}}_readouts(0), 0);
    assert!({{name}}_text_ptr(0).is_null());
    {{name}}_free(0);

    let h = {{name}}_new(11);
    assert!(h > 0);
    {{name}}_free(h);
    {{name}}_free(h);
    assert_eq!({{name}}_step(h, 1), -1);
    assert_eq!({{name}}_fingerprint(h), 0);
    assert_eq!({{name}}_readouts(h), 0);
    assert!({{name}}_text_ptr(h).is_null());
}

/// Two handles created with the same seed and stepped identically produce the
/// exact same non-zero 64-bit fingerprint and valid JSON readouts.
#[test]
fn same_seed_gives_same_fingerprint() {
    let a = {{name}}_new(42);
    let b = {{name}}_new(42);
    assert_eq!({{name}}_step(a, 20), 0);
    assert_eq!({{name}}_step(b, 20), 0);
    let fp_a = {{name}}_fingerprint(a);
    let fp_b = {{name}}_fingerprint(b);
    assert_ne!(fp_a, 0);
    assert_eq!(fp_a, fp_b);
    assert!({{name}}_readouts(a) > 0);
    assert!(!{{name}}_text_ptr(a).is_null());
    {{name}}_free(a);
    {{name}}_free(b);
}
"#;

const BRIDGE_DETERMINISM_RS: &str = r#"//! Unified determinism contract for `simbiguity-{{name}}-wasm`.

use simbiguity_core::determinism::{replay_check, Fingerprint};
use simbiguity_core::{Seconds, Simulation};
use simbiguity_{{name}}::{{Name}}Sim;

const DET_DT_S: f64 = 0.05;

fn fingerprint_sim(sim: &{{Name}}Sim) -> u64 {
    let s = sim.state();
    let mut fp = Fingerprint::new();
    fp.f64(s.position_m)
        .f64(s.time_s)
        .u64(s.steps)
        .u64(sim.fingerprint());
    fp.finish()
}

fn probe(_scenario: u32, seed: u32, steps: u32) -> u64 {
    let mut sim = {{Name}}Sim::new(u64::from(seed));
    for _ in 0..steps {
        sim.step(Seconds(DET_DT_S));
    }
    fingerprint_sim(&sim)
}

fn replay(_scenario: u32, seed: u32, steps: u32, k: u32) -> u64 {
    let mut sim = {{Name}}Sim::new(u64::from(seed));
    for _ in 0..steps {
        sim.step(Seconds(DET_DT_S));
    }
    replay_check(&mut sim, Seconds(DET_DT_S), k, fingerprint_sim).unwrap_or(0)
}

/// Builds a fixed seeded starter simulation, steps it `steps` times at fixed
/// `dt = 0.05 s`, and returns its canonical FNV-1a 64 fingerprint.
#[no_mangle]
pub extern "C" fn {{name}}_det_probe(scenario: u32, seed: u32, steps: u32) -> u64 {
    probe(scenario, seed, steps)
}

/// Runs to `steps`, snapshots, steps `k`, restores, steps `k` again, and
/// returns the second fingerprint (or `0` on mismatch).
#[no_mangle]
pub extern "C" fn {{name}}_det_replay(scenario: u32, seed: u32, steps: u32, k: u32) -> u64 {
    replay(scenario, seed, steps, k)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Native starter probe and snapshot-replay fingerprints match `determinism.toml`.
    #[test]
    fn determinism_golden_matches() {
        simbiguity_core::determinism::check_golden(
            include_str!("../determinism.toml"),
            probe,
            replay,
        )
        .unwrap_or_else(|e| panic!("{e}"));
    }
}
"#;

const BRIDGE_DETERMINISM_TOML: &str = r#"kind = "stateful"

[[case]]
scenario = 0
seed = 42
steps = 20
k = 10
fingerprint = "{{starter_golden}}"
what = "starter 1D drift-plus-jitter particle 20 steps at dt=0.05s"
"#;
