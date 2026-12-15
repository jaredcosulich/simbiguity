---
title: "Snow avalanches and granular debris flows: Voellmy-Salm and Savage-Hutter flow with powder clouds"
mode: ui
createdAt: "2026-12-15T11:34:45Z"
source: manual
---

## Summary

Simbiguity has winter snow accumulation (`simbiguity-snow`), mountain terrain (`simbiguity-terrain`), and slow century-scale glaciers (`simbiguity-glaciers`), but no fast geophysical mass-wasting simulation. This plan adds a new engine, **`simbiguity-avalanche`**, solving depth-averaged **Voellmy-Salm and Savage-Hutter** shallow granular flow over 3D terrain—modeling slab fracture release, Coulomb basal friction $\mu$, turbulent collisional drag $\xi$, active/passive earth-pressure spreading, basal snowpack entrainment, runout stopping, and a coupled suspended powder-snow cloud. Its photorealistic 3D alpine showcase (`site/demos/avalanche/`) renders in `simbiguity-render` + `WebGL2Executor` with crisp sunlit fracture crowns, flowing granular debris lobes, and billowing backlit volumetric powder clouds racing down a mountain face.

## Key Decisions

- **Real geophysical avalanche & landslide mechanics in a `#![no_std]` + `alloc` Layer-3 engine (`crates/simbiguity-avalanche`).**
  - **Voellmy-Salm / Savage-Hutter shallow granular equations**: depth-averaged conservation of mass and momentum on a 2D terrain grid with basal shear resistance $\tau_b = \mu \rho g h \cos\theta + \rho g \|\mathbf{u}\|^2 / \xi$ (Coulomb dry friction $\mu$ plus Chézy/Voellmy turbulent drag $\xi$), Rankine active/passive earth-pressure coefficient $K_{\text{act/pass}}$ from internal friction angle $\phi$ and basal friction angle $\delta$, and exact stick-stop clamping so lobes arrest cleanly at physical runout angles rather than creeping forever.
  - **Slab release, entrainment & debris-flow modes**: user-triggerable crown fracture on a steep snowpack (with slab stability factor of safety $F_s = (\tau_c + \rho g h \cos\theta \tan\phi_w) / (\rho g h \sin\theta)$), optional basal snow entrainment that grows avalanche mass downslope, and parameter presets spanning **Dry-Snow Slab Avalanche** (low $\mu$, high $\xi$, strong powder cloud), **Wet-Snow / Slush Flow** (higher $\mu$, dense lobate tongues), and **Rocky Debris Landslide** (high internal friction, steep levee deposits).
  - **Coupled powder-snow suspension cloud**: entrainment of fine snow into an overlying buoyancy/advection plume driven by dense-core front velocity and Froude number, giving physically scaled cloud height and optical density.
  - Implements `Simulation` and `Snapshot` from `simbiguity-core`, `Rng`-seeded, with cheap point queries (depth, speed, impact pressure $\frac{1}{2} \rho v^2$, powder density) and a `#[ignore = "realtime_budget"]` timing test.
- **Photorealistic 3D alpine rendering via `simbiguity-render` + `WebGL2Executor`.**
  - Crisp snow-covered mountain chute (`simbiguity-terrain` style heightfield with rock outcrops and shadowed gully), visible recessed fracture crown wall where the slab released, displaced granular flow mesh with ruffled snow-clump normal detail, billowing backlit volumetric powder cloud (`Medium::fog` / `DensityVolume` + instanced cloud puffs), dynamic protection-wall/deflector placement via 3D ray-picking, and low-angle alpine sunlight with cascaded shadows (`Shadow`) under `Look::realistic()`.

## Implementation

### 1. New Layer-3 engine `simbiguity-avalanche`

**New file**: `crates/simbiguity-avalanche/Cargo.toml`

Layer-3 `#![no_std]` + `alloc` crate with opt-in `std`, depending only on `simbiguity-math` and `simbiguity-core`.

**New file**: `crates/simbiguity-avalanche/src/lib.rs`

Modules: `voellmy.rs` (Voellmy-Salm basal friction, steady terminal velocity $v_\infty = \sqrt{\xi h (\sin\theta - \mu \cos\theta)}$, runout stopping criterion), `savage_hutter.rs` (Rankine earth-pressure coefficient $K_{\text{act/pass}}$, well-balanced HLL shallow granular solver, entrainment, mass conservation), `powder.rs` (coupled suspended powder-cloud plume advection and optical density), `sim.rs` (`AvalancheField` implementing `Simulation` + `Snapshot`, impact pressure query), and `error.rs`.

**New file**: `crates/simbiguity-avalanche/tests/acceptance.rs`

Pin analytical Voellmy terminal speed, runout stopping angle ($\tan\theta < \mu$), mass conservation (without entrainment), and entrainment mass growth, plus a real-time step budget test (`#[ignore = "realtime_budget"]`) in `crates/simbiguity-avalanche/timing-inventory.toml`.

### 2. Workspace registration & metadata

**File**: `Cargo.toml`

Add `crates/simbiguity-avalanche` to workspace members.

**File**: `repo-rules/src/architecture_tests.rs`

Register `simbiguity-avalanche` in `LAYER_TABLE` as `Layer::Engine`. Update `ARCHITECTURE.md`, `crates/simbiguity/Cargo.toml` + `crates/simbiguity/src/lib.rs` (feature `avalanche`), `crates/simbiguity-avalanche/capabilities/` (new), `crates/simbiguity-avalanche/timing-inventory.toml` (new), `api/simbiguity-avalanche.txt`, and `changelog.d/avalanche-voellmy.md` (new).

### 3. 3D WASM bridge and alpine showcase

**New file**: `crates/simbiguity-avalanche-wasm/Cargo.toml`

Bridge crate depending on `simbiguity-avalanche`, `simbiguity-core`, `simbiguity-math`, `simbiguity-render`, and `simbiguity-sky`.

**New file**: `crates/simbiguity-avalanche-wasm/src/lib.rs`

C-ABI (`avalanche_*`) encoding 3D alpine terrain with fracture-crown recess, dense granular lobe mesh, volumetric backlit powder-snow cloud, clickable slab-trigger & deflection-dam placement via 3D ray-pick, orbit camera, impact-pressure readouts (kPa), and `avalanche_fingerprint`.

**New file**: `site/demos/avalanche/index.html`

Interactive 3D alpine showcase (`demo.js`, `demo.toml`, `thumb.png`, `site/js/engines/avalanche.js` + `avalanche.exports.js`, `site/pkg-budget/simbiguity_avalanche_wasm.txt`) with presets: **Dry-Snow Slab & Powder Cloud**, **Wet-Snow Gully Flow**, **Village Deflection Dam** (place an earth berm to split/redirect the lobe), and **Rocky Landslide Runout**, plus friction $\mu$, turbulence $\xi$, slab thickness, and click-to-trigger controls.

## Reused existing code

- `Simulation`, `Snapshot`, `Rng` from `crates/simbiguity-core/src/lib.rs`
- `Vec3` from `crates/simbiguity-math/src/lib.rs`
- `Scene`, `Mesh`, `HdrPipeline`, `Look`, `SkyIbl`, `Medium`, `DensityVolume`, `Shadow`, `OrbitCamera`, `encode_frame` from `crates/simbiguity-render/src/lib.rs`
- `WebGL2Executor` from `site/js/webgl2-executor.js` (glossary entry: `WebGL2Executor`)
- `bindOrbitZoom` from `site/js/orbit-input.js`
- Existing-implementation survey: `crates/simbiguity-snow` models snowpack metamorphism and crystals and `simbiguity-glaciers` (on `origin/fast-sim-6`) models slow Glen-law ice creep; no Voellmy-Salm / Savage-Hutter avalanche or rapid granular debris-flow engine exists.

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `voellmy_terminal_velocity_matches_analytic` | 0 | ±2% | required | steady chute speed matches `sqrt(xi * h * (sin(theta) - mu * cos(theta)))` |
| `avalanche_stops_on_gentle_runout_slope` | 0 | ±1e-3 | required | speed arrests to 0 m/s once slope satisfies `tan(theta) < mu` |
| `avalanche_conserves_mass_without_entrainment` | 1.0 | ±1e-5 | required | total snow volume ratio from release to full runout arrest |
| `avalanche_deterministic` | 0 | — | required | bit-exact snapshot restore and replay hash difference |
| `avalanche_128x128_step` | <= 3.0 | — | target | ms per step in release (`#[ignore = "realtime_budget"]`) |

## Scenarios to Demonstrate

- **Alpine dry-snow slab release with billowing powder cloud**: crisp fracture crown opening on a sunlit 38° slope as a turbulent dense core and luminous backlit powder cloud thunder into the valley floor.
- **Village deflection berm**: clicking on the runout fan to raise a V-shaped earth wedge splits the oncoming avalanche cleanly around a cluster of alpine chalets.
- **Dry powder vs wet dense flow**: raising basal friction $\mu$ transforms a fast misty powder avalanche into a slow, thick, lobate wet-snow deposit with much shorter runout.