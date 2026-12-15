---
title: "Polar aurora and magnetospheric curtains: dipole particle trapping and spectral emission over an arctic fjord"
mode: ui
createdAt: "2026-12-15T11:34:45Z"
source: manual
---

## Summary

Simbiguity models daylight skies, clouds, tides, lightning, and snow, but has no space-weather or upper-atmosphere light phenomenon. This plan adds a new engine, **`simbiguity-aurora`**, that simulates solar-wind electrons spiralling along Earth's dipole magnetic field lines into the polar thermosphere, mirroring or precipitating through the pitch-angle loss cone, and exciting altitude-layered atomic oxygen and molecular nitrogen spectral emission curtains (557.7 nm green, 630.0 nm crimson, 427.8 nm violet) folded by Kelvin-Helmholtz shear waves. Paired with a photorealistic 3D nocturnal arctic fjord showcase (`site/demos/aurora/`) rendered through `simbiguity-render` + `WebGL2Executor`, users watch shimmering HDR aurora ribbons dance overhead and mirror in icy fjord water between snow-covered mountains.

## Key Decisions

- **Real magnetospheric & aeronomy physics in a `#![no_std]` + `alloc` Layer-3 engine (`crates/simbiguity-aurora`).**
  - **Dipole field & Boris pusher**: exact magnetic dipole $\mathbf{B}(\mathbf{r})$ in Earth radii, symplectic volume-preserving **Boris integrator** for charged-particle gyration and magnetic-mirror bounce between northern and southern mirror points (conserving kinetic energy to machine precision and first adiabatic invariant $\mu = m v_\perp^2 / (2 B)$), plus exact analytical loss-cone pitch angle $\sin^2 \alpha_{\text{lc}} = B_{\text{eq}} / B_{\text{atm}}$.
  - **Altitude-stratified spectral emission & collisional quenching**: Chapman-profile electron energy deposition vs altitude (85–350 km) parameterized by characteristic electron energy $E_0$ (1–15 keV) and geomagnetic Kp index (0–9). Atomic oxygen green line (`557.7 nm`, radiative lifetime $\tau \approx 0.74\text{ s}$) peaks around 105–120 km; atomic oxygen red line (`630.0 nm`, forbidden transition $\tau \approx 110\text{ s}$) is collisionally quenched below ~180 km and glows crimson at 200–300 km; molecular nitrogen first-negative band (`427.8 nm`) forms rapid violet-blue lower fringes around 90–105 km during high-energy substorms.
  - **Curtain fold dynamics**: 1D/2D curtain ribbons driven by Kelvin-Helmholtz shear instability and field-aligned Alfvénic rays, implementing `Simulation` and `Snapshot` from `simbiguity-core` (fixed step, bit-exact save/restore, `Rng`-seeded) with cheap point queries and a `#[ignore = "realtime_budget"]` timing test.
- **Photorealistic 3D nocturnal arctic fjord rendering via `simbiguity-render` + `WebGL2Executor`.**
  - Snow-capped fjord ridges framing dark calm icy water reflecting the glowing aurora curtains (`ScreenGi` SSR + Fresnel sky reflection), starfield dome, layered translucent HDR aurora curtain meshes colored via physical CIE XYZ → linear sRGB conversion of the 557.7 / 630.0 / 427.8 nm lines (`simbiguity-colour`), dual-filter `bloom`, and mesopic night exposure (`Look::realistic()` / `vision.rs`).

## Implementation

### 1. New Layer-3 engine `simbiguity-aurora`

**New file**: `crates/simbiguity-aurora/Cargo.toml`

Layer-3 `#![no_std]` + `alloc` crate with opt-in `std`, depending only on `simbiguity-math` and `simbiguity-core`.

**New file**: `crates/simbiguity-aurora/src/lib.rs`

Modules: `dipole.rs` (Earth magnetic dipole field, L-shell field lines, loss-cone pitch angle), `boris.rs` (energy-conserving Boris charged-particle integrator, mirror bounce, adiabatic invariant $\mu$), `emission.rs` (Chapman energy deposition, altitude profiles for 557.7 nm O, 630.0 nm O with collisional quenching, and 427.8 nm N₂⁺), `curtain.rs` (Kelvin-Helmholtz folding aurora ribbon simulation implementing `Simulation` + `Snapshot`), and `error.rs`.

**New file**: `crates/simbiguity-aurora/tests/acceptance.rs`

Pin analytical physics acceptance values plus a real-time curtain-step budget test (`#[ignore = "realtime_budget"]`) listed in `crates/simbiguity-aurora/timing-inventory.toml`.

### 2. Workspace registration & metadata

**File**: `Cargo.toml`

Add `crates/simbiguity-aurora` to workspace members.

**File**: `repo-rules/src/architecture_tests.rs`

Register `simbiguity-aurora` in `LAYER_TABLE` as `Layer::Engine`. Also update `ARCHITECTURE.md`, `crates/simbiguity/Cargo.toml` + `crates/simbiguity/src/lib.rs` (feature `aurora`), `crates/simbiguity-aurora/capabilities/` (new), `crates/simbiguity-aurora/timing-inventory.toml` (new), `api/simbiguity-aurora.txt` (via `xtask public-api`), and `changelog.d/aurora-curtains.md` (new).

### 3. 3D WASM bridge and arctic fjord showcase

**New file**: `crates/simbiguity-aurora-wasm/Cargo.toml`

Bridge crate depending on `simbiguity-aurora`, `simbiguity-colour`, `simbiguity-core`, `simbiguity-math`, and `simbiguity-render`.

**New file**: `crates/simbiguity-aurora-wasm/src/lib.rs`

C-ABI (`aurora_*`) encoding 3D nocturnal fjord terrain, icy reflective water, HDR layered spectral aurora curtains, dipole field-line visualization mode, orbit camera, and `aurora_fingerprint` determinism check.

**New file**: `site/demos/aurora/index.html`

Interactive 3D showcase (`demo.js`, `demo.toml`, `thumb.png`, `site/js/engines/aurora.js` + generated `aurora.exports.js`, `site/pkg-budget/simbiguity_aurora_wasm.txt`) with presets: **Quiet Green Arc (Kp 2)**, **Geomagnetic Substorm Corona (Kp 7)**, **High-Altitude Red SAR Arc (Low $E_0$)**, and **Dipole Magnetic Bottle (3D Field Lines & Mirror Bounce)**, plus Kp index, electron energy $E_0$, and camera-orbit controls.

## Reused existing code

- `Simulation`, `Snapshot`, `Rng` from `crates/simbiguity-core/src/lib.rs`
- `Vec3` from `crates/simbiguity-math/src/lib.rs`
- `Scene`, `Mesh`, `HdrPipeline`, `Look`, `ScreenGi`, `OrbitCamera`, `encode_frame` from `crates/simbiguity-render/src/lib.rs`
- `WebGL2Executor` from `site/js/webgl2-executor.js` (glossary entry: `WebGL2Executor`)
- `bindOrbitZoom` from `site/js/orbit-input.js`
- Existing-implementation survey: no aurora, magnetosphere, or charged-particle dipole trapping crate exists in the workspace.

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `boris_integrator_conserves_kinetic_energy` | 0 | ±1e-10 | required | relative kinetic-energy drift over 10,000 gyro-steps in a dipole field |
| `loss_cone_angle_matches_dipole_formula` | 0 | ±1e-4 | required | simulated mirror vs precipitate boundary matches `asin(sqrt(B_eq / B_atm))` |
| `oxygen_red_peaks_above_green_by_quenching` | >= 80 | — | required | 630.0 nm red emission peak altitude exceeds 557.7 nm green peak by ≥ 80 km |
| `aurora_curtain_deterministic` | 0 | — | required | bit-exact snapshot restore and replay hash difference |
| `aurora_curtain_256_rays_step` | <= 2.0 | — | target | ms per step in release (`#[ignore = "realtime_budget"]`) |

## Scenarios to Demonstrate

- **Quiet green aurora arc over a mirror-calm arctic fjord (Kp 2)**: luminous 557.7 nm green curtain with faint crimson top edge reflected across dark icy water between snowy peaks.
- **Intense substorm corona & folding curtains (Kp 7, high $E_0$)**: bright swirling Kelvin-Helmholtz folds with vivid 427.8 nm violet lower fringes and HDR bloom.
- **Dipole magnetic bottle view**: 3D Earth dipole field lines showing trapped electrons bouncing between northern and southern mirror points while loss-cone electrons precipitate into the polar oval.