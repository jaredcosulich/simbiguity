---
title: "Breaking ocean surf, rip currents and coastal swash over a 3D beach"
mode: ui
createdAt: "2026-12-15T11:34:45Z"
source: manual
---

## Summary

`simbiguity-waves` models open-ocean deep-water spectra (`site/demos/sea/`) and `simbiguity-rivers` models inland channel hydraulics, but neither simulates the coastal **surf zone** where incoming swell shoals over a sloping beach, steepens, curls into spilling or plunging breakers governed by the Iribarren number, drives wave setup and dangerous offshore rip currents through sandbar gaps, and washes up wet sand. This plan adds a new engine, **`simbiguity-surf`**, and a photorealistic 3D sunlit beach showcase (`site/demos/surf/`) rendered with `simbiguity-render` + `WebGL2Executor`, featuring backlit translucent turquoise curling wave faces, aerated whitewater foam trails revealing rip currents, and glistening wet sand receding after every swash.

## Key Decisions

- **Real coastal hydrodynamics in a `#![no_std]` + `alloc` Layer-3 engine (`crates/simbiguity-surf`).**
  - **Linear shoaling & refraction**: exact dispersion $\omega^2 = g k \tanh(k h)$, group velocity $c_g$, shoaling wave-height growth $H / H_0 = \sqrt{c_{g0} / c_g}$, and Snell's law wave-ray refraction $\sin\theta / c = \text{const}$ over a 2D bathymetry grid (including a sandbar with a rip channel gap).
  - **Breaking criteria & Iribarren classification**: depth-limited breaking $H_b = \gamma_b h_b$ ($\gamma_b \approx 0.78$, McCowan 1894), Battjes-Janssen wave-energy dissipation across the surf zone, and surf-similarity / Iribarren number $\xi_0 = \tan\beta / \sqrt{H_0 / L_0}$ separating **spilling** ($\xi_0 < 0.5$), **plunging** ($0.5 \le \xi_0 \le 3.3$), and **surging/collapsing** ($\xi_0 > 3.3$) breakers.
  - **Radiation stress, wave setup & rip currents**: Longuet-Higgins & Stewart radiation stress gradients driving mean sea-level set-down before breaking, wave set-up at the shoreline, longshore currents for oblique swell, and concentrated offshore **rip currents** exiting through breaks in an offshore sandbar, plus passive foam/dye tracer advection and swash-zone run-up/wetness history.
  - Implements `Simulation` and `Snapshot` from `simbiguity-core`, `Rng`-seeded, with point queries for water elevation, velocity, breaker intensity, and foam concentration, plus a `#[ignore = "realtime_budget"]` timing test.
- **Photorealistic 3D coastal rendering via `simbiguity-render` + `WebGL2Executor`.**
  - Dynamic 3D surf-zone water surface with asymmetric shoaling crests and curling lip profiles when plunging, subsurface-tinted backlit turquoise wave faces (`subsurface.rs` / `sss.frag`), Fresnel sky & sun glitter (`SkyIbl`), animated aerated whitewater bores and foam streaks advected out through the rip channel, and a sloped sandy beach whose roughness and albedo darken realistically where swash recently receded (`wet_material`).

## Implementation

### 1. New Layer-3 engine `simbiguity-surf`

**New file**: `crates/simbiguity-surf/Cargo.toml`

Layer-3 `#![no_std]` + `alloc` crate with opt-in `std`, depending only on `simbiguity-math` and `simbiguity-core`.

**New file**: `crates/simbiguity-surf/src/lib.rs`

Modules: `dispersion.rs` (Newton-Raphson $\omega^2 = g k \tanh(k h)$, phase/group speed, shoaling coefficient, Snell refraction), `breaking.rs` (Iribarren number $\xi_0$, breaker type classification, McCowan depth limit, Battjes-Janssen bore dissipation), `currents.rs` (radiation stress, wave setup/setdown, longshore & sandbar-gap rip current circulation, foam/swash advection), `sim.rs` (`SurfZone` implementing `Simulation` + `Snapshot`), and `error.rs`.

**New file**: `crates/simbiguity-surf/tests/acceptance.rs`

Pin analytical coastal physics acceptance values plus a real-time surf-grid budget test (`#[ignore = "realtime_budget"]`) in `crates/simbiguity-surf/timing-inventory.toml`.

### 2. Workspace registration & metadata

**File**: `Cargo.toml`

Add `crates/simbiguity-surf` to workspace members.

**File**: `repo-rules/src/architecture_tests.rs`

Register `simbiguity-surf` in `LAYER_TABLE` as `Layer::Engine`. Update `ARCHITECTURE.md`, `crates/simbiguity/Cargo.toml` + `crates/simbiguity/src/lib.rs` (feature `surf`), `crates/simbiguity-surf/capabilities/` (new), `crates/simbiguity-surf/timing-inventory.toml` (new), `api/simbiguity-surf.txt`, and `changelog.d/surf-breakers.md` (new).

### 3. 3D WASM bridge and sunlit beach showcase

**New file**: `crates/simbiguity-surf-wasm/Cargo.toml`

Bridge crate depending on `simbiguity-surf`, `simbiguity-core`, `simbiguity-math`, `simbiguity-render`, and `simbiguity-sky`.

**New file**: `crates/simbiguity-surf-wasm/src/lib.rs`

C-ABI (`surf_*`) encoding 3D beach terrain with swash wetness map, asymmetric shoaling/curling surf surface with subsurface turquoise wave faces and foam-streak overlay, dye-drop injection via 3D ray-pick, orbit camera, and `surf_fingerprint`.

**New file**: `site/demos/surf/index.html`

Interactive 3D beach showcase (`demo.js`, `demo.toml`, `thumb.png`, `site/js/engines/surf.js` + `surf.exports.js`, `site/pkg-budget/simbiguity_surf_wasm.txt`) with presets: **Gentle Spilling Beach ($\xi_0 < 0.5$)**, **Steep Plunging Barrel ($0.5 < \xi_0 < 3.3$)**, **Sandbar Rip Current Channel** (click to drop fluorescent dye/buoys and watch them carried offshore through the calm-looking gap), and **Oblique Swell Longshore Drift**, plus wave height, period, angle, and beach slope sliders.

## Reused existing code

- `Simulation`, `Snapshot`, `Rng` from `crates/simbiguity-core/src/lib.rs`
- `Vec3` from `crates/simbiguity-math/src/lib.rs`
- `Scene`, `Mesh`, `HdrPipeline`, `Look`, `SkyIbl`, `OrbitCamera`, `encode_frame` from `crates/simbiguity-render/src/lib.rs`
- `wet_material` from `crates/simbiguity-render/src/rain.rs`
- `WebGL2Executor` from `site/js/webgl2-executor.js` (glossary entry: `WebGL2Executor`)
- `bindOrbitZoom` from `site/js/orbit-input.js`
- Existing-implementation survey: `crates/simbiguity-waves/src/lib.rs` covers deep-water spectra and wave tanks, and `crates/simbiguity-rivers/src/lib.rs` covers inland channels; no coastal shoaling, Iribarren breaking, or rip-current engine exists.

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `dispersion_recovers_deep_and_shallow_limits` | 0 | ±1e-6 | required | relative error of `k` vs `omega^2/g` (deep) and `omega/sqrt(g*h)` (shallow) |
| `iribarren_classifies_spilling_plunging_surging` | 3 | — | required | all three breaker regimes match analytical `tan(beta)/sqrt(H0/L0)` thresholds |
| `breaking_depth_matches_mccowan_ratio` | 0.78 | ±0.03 | required | `H_b / h_b` at wave-breaking onset on a planar beach |
| `rip_channel_generates_offshore_jet` | >= 0.5 | — | required | peak offshore rip speed (m/s) through sandbar gap under 1.5 m swell |
| `surf_zone_128x128_step` | <= 3.0 | — | target | ms per step in release (`#[ignore = "realtime_budget"]`) |

## Scenarios to Demonstrate

- **Golden-hour plunging beach break**: translucent backlit turquoise wave faces pitching forward into bright whitewater bores with glistening wet sand along the swash zone.
- **Sandbar rip-current channel**: calm-looking dark channel between breaking whitewater bars where dropped dye tracers accelerate rapidly seaward in a classic mushroom-head rip plume.
- **Spilling vs plunging comparison**: raising beach slope shifts $\xi_0$ from gentle wide surf-zone spilling rollers to steep dramatic near-shore plunging curls.