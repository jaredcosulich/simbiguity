---
title: "Waves engine: vibrating strings, organ pipes and a ripple tank with audio"
mode: ui
createdAt: "2026-12-05T18:37:30Z"
source: manual
---

## Summary

Sound, music and light-as-a-wave are missing from simbiguity. This plan adds `simbiguity-waves`: vibrating strings, air columns in pipes, and a 2D ripple tank with interference and diffraction. Every result is checked against analytic answers (harmonics, end corrections, fringe spacing). The strings and pipes produce audio samples the site can play. It powers the House of Ambiguity's harmonic organ, canon and double-slit window, and stands alone as an engine.

## Key Decisions

- **Finite differences on a fixed grid, second-order in time and space**, with the CFL condition checked and reported as an error (a teachable stability limit) rather than silently clamped.
- **1D: strings (fixed–fixed) and pipes (open–open, closed–open)** with optional damping and stiffness, so harmonics and inharmonicity are both available.
- **2D: ripple tank** with point and line sources, reflecting walls, slits, and absorbing (PML-style) edges so waves don't bounce off the tank border.
- **Audio out as `f32` samples** at 44.1 kHz from a pickup point; the JS side only queues them into WebAudio.
- **Implements `Simulation` from `simbiguity-core`**, deterministic and snapshot-able like the other engines.

## Implementation

### 1. The crate

**New files**: `crates/simbiguity-waves/src/lib.rs`, `string.rs`, `pipe.rs`, `tank.rs`, `audio.rs`, `capabilities.toml`

### 2. WASM bridge

**New file**: `crates/simbiguity-waves-wasm/src/lib.rs`, following the handle-table style of `crates/simbiguity-circuits-wasm/src/lib.rs`

### 3. Demo

**New file**: `site/demos/waves/index.html` (a string you pluck and hear; a ripple tank with two slits)

### 4. Build

**File**: `scripts/build-site.sh` (add the bridge)

### 5. Register the new crate in the architecture

**File**: `crates/simbiguity/Cargo.toml`

- `simbiguity-waves` is an engine (layer 3: may depend only on `simbiguity-math`, `simbiguity-core` and foundation data such as `simbiguity-materials`, never on another engine or on rendering; it shares results with other engines as plain numbers passed by the caller). Add an umbrella feature `waves` (with its `std` pass-through) and a re-export in `crates/simbiguity/src/lib.rs`, and give it a `capabilities.toml`.
- `simbiguity-waves-wasm` is a bridge (layer 6: the top layer; nothing depends on it, including other bridges). It needs no umbrella feature.

If the architecture plan (`architecture-that-stays-modular-documented-crate-layers-enforced-by-a-test`) has already landed, also add each crate to the layer table in `xtask/src/architecture_tests.rs` and to the diagram in `ARCHITECTURE.md`; the layering test fails until you do. If it hasn't landed yet, that plan registers the crate when it runs.

## Reused existing code

- `Simulation`, `Snapshot` and the fixed-timestep clock from `crates/simbiguity-core/src/simulation.rs` and `crates/simbiguity-core/src/clock.rs`
- The bridge pattern in `crates/simbiguity-circuits-wasm/src/lib.rs`
- Time-series plotting from `crates/simbiguity-plot`

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `string_fundamental_frequency` | 110.0 Hz | ±0.5% | required | L = 0.65 m, v = 143 m/s: v / 2L |
| `closed_pipe_has_only_odd_harmonics` | 0 | ±2% | required | relative amplitude of 2nd harmonic |
| `open_pipe_with_end_correction` | 261.6 Hz | ±1% | target | length chosen for C4, end correction 0.61r per open end |
| `double_slit_fringe_spacing` | 0.20 m | ±3% | required | λ = 0.02 m, L = 1 m, d = 0.1 m: λL/d |
| `cfl_violation_is_an_error` | 1 | — | required | 1 = error returned, not a blow-up |
| `string_energy_without_damping` | 0 | ±1e-6 | target | relative drift over 10 s |

## Scenarios to Demonstrate

- A plucked string: hear it, see its harmonics on a spectrum
- Open vs closed pipe of the same length: the closed one sounds an octave lower and hollower
- Two-slit ripple tank: fringes widen as the slits move closer
- A time step too large: the demo explains the stability limit