---
title: "Orbits and the solar system: Kepler's laws, symplectic n-body, Lagrange points, Hohmann transfers and resonances in 3D"
mode: ui
createdAt: "2026-12-15T13:54:38Z"
source: manual
dependsOn: ["perf--one-command-creates-a-complete-new-engine-cargo-xtask-new-engine-with-every-registry-entry-sorted-lists-and-a"]
---

## Summary

Simbiguity can place the Sun and Moon in the sky. `crates/simbiguity-sky/src/sun.rs` and `moon.rs` hold Meeus-style low-precision ephemerides, and `tides.rs` turns them into equilibrium tides. It has no orbital dynamics: nothing integrates gravity between bodies, and nothing explains why the planets move as they do. This plan adds a new engine, **`simbiguity-orbits`**, covering the teaching core of celestial mechanics:

- Kepler's three laws, with a Kepler-equation solver and universal-variable two-body propagation;
- an **n-body integrator that is symplectic**: leapfrog (kick-drift-kick) and Yoshida (1990) 4th order, plus Wisdom–Holman for long solar-system runs;
- the circular restricted three-body problem with its five **Lagrange points** and their (in)stability;
- **Hohmann transfers**;
- **mean-motion resonances** such as Neptune–Pluto 3:2.

A photoreal-ish 3D **solar-system demo** (`site/demos/orbits/`) renders the Sun as an HDR emitter with bloom, procedurally textured planets lit by the Sun, orbit trails and a real bright-star background, with an "orrery" log-scale view and a true-scale view. The user can:

- scrub time;
- watch Mercury sweep equal areas;
- fly a Hohmann transfer to Mars;
- park Trojans at Jupiter's L4/L5;
- see Pluto's resonance keep it from ever meeting Neptune.

## Key Decisions

- **New Layer-3 engine `crates/simbiguity-orbits`**, depending only on `simbiguity-math` and `simbiguity-core`, `#![no_std]` + `alloc`, opt-in `std` (Cargo layout copied from `crates/simbiguity-glaciers/Cargo.toml`).
  - SI units throughout (m, kg, s), per `CONVENTIONS.md`. Gravitational parameters are carried as `GM` (m³/s²), not `G` and `M` separately, because `GM` is what is measured precisely.
  - Planet `GM`s come from JPL DE440 (Park et al. 2021). Initial conditions are the **JPL "Keplerian Elements for Approximate Positions of the Major Planets"** (Standish & Williams; Table 1, J2000, valid 1800–2050), vendored as a cited `const` table. Don't type values from memory; transcribe from the JPL page and cite it in the capability manifest.
- **No duplication with `simbiguity-sky`.** Sky answers "where is the Sun or Moon in *my* sky now?" with fitted series (Meeus) and topocentric coordinates. Orbits answers "what does gravity *do*?" by integration. Engines never depend on each other. The demo bridge may use both, for example `simbiguity_sky::bright_stars()` for the star background, and could cross-check the integrated Earth–Sun direction against `sun_ecliptic` in a bridge test. That coupling happens in the caller with plain numbers. Moon orbit and tides stay in sky.
- **Integrators: symplectic by default, with alternatives taught explicitly.**
  - `Leapfrog` (2nd order, KDK): conserves angular momentum *exactly* for central forces, which is Kepler's 2nd law to round-off.
  - `Yoshida4`: a triple-jump composition of leapfrog with coefficients from Yoshida (1990); the default.
  - `WisdomHolman` (Wisdom & Holman 1991): Kepler drift in democratic-heliocentric coordinates using the universal-variable f/g solver, which the two-body module needs anyway.
  - `Rk4` is kept *only* as a teaching contrast, to show its secular energy drift.
  - Fixed step everywhere, no adaptive stepping, so runs stay bit-deterministic. Close encounters are not regularised; that is documented as out of scope.
- **Float precision across scales.** The engine is all `f64`. The renderer narrows to `f32` at the GPU boundary, so the bridge renders **camera-relative** (subtracts the eye position in `f64` before narrowing). The orrery view applies a log radial distance map and exaggerated body radii; the true-scale view uses real distances with a "you are here" marker. The scale mode is always labelled on screen.
- **Usable alone or in a game.**
  - Implements `Simulation` + `Snapshot` (`crates/simbiguity-core/src/simulation.rs`).
  - Is seeded through `Rng` (`crates/simbiguity-core/src/rng.rs`) for asteroid-belt and Trojan swarms.
  - Answers point queries: `position_of(body, t)`, `osculating_elements(body)`, `energy()` and `angular_momentum()`.
  - Supports test particles: massless asteroids or spacecraft, stepped in the same kernel.
- **Rendering stays generic.** The 3D scene uses existing `simbiguity-render` features only (`Mesh::sphere`, `Material`, `Light`, `HdrPipeline` bloom, `Look::realistic()`, `OrbitCamera`, `Mesh::tube` trails). Planet albedo maps are generated procedurally in the bridge with `simbiguity-texture` noise (banded gas giants, cratered Mercury, Mars ochre). No new shader or renderer code is required.

## Implementation

### 1. Engine crate: two-body, Kepler, constants

**New file**: `crates/simbiguity-orbits/Cargo.toml` (new), `crates/simbiguity-orbits/src/lib.rs` (new), `crates/simbiguity-orbits/src/error.rs` (new: `OrbitsError`), `crates/simbiguity-orbits/src/kepler.rs` (new), `crates/simbiguity-orbits/src/constants.rs` (new)

- `kepler.rs` covers the two-body problem:
  - `solve_kepler(M, e)`, Newton with a Danby starting guess and an iteration cap that returns `OrbitsError::NoConvergence`;
  - `Elements { a, e, i, Ω, ω, M0 }` ↔ state-vector conversion;
  - `propagate_universal(r, v, GM, dt)`, the f/g functions with Stumpff C/S;
  - `period(a, GM)`, `vis_viva` and `areal_velocity`.
- `constants.rs` holds:
  - `GM_SUN` and the planet `GM`s (DE440);
  - `AU = 1.495978707e11 m` (IAU 2012 exact);
  - the vendored JPL J2000 element table and rates.

### 2. N-body system and symplectic integrators

**New file**: `crates/simbiguity-orbits/src/system.rs` (new), `crates/simbiguity-orbits/src/integrate.rs` (new)

- `System`:
  - holds `Vec<Body { gm, pos, vel }>` plus test particles;
  - `System::solar_system_j2000()`;
  - `energy()`, `angular_momentum()` and `barycentre()`, with barycentric correction at construction;
  - pairwise accelerations in a fixed iteration order, for determinism.
- `integrate.rs`: `Integrator::{Leapfrog, Yoshida4, WisdomHolman, Rk4}`, and `System::step(dt)` implementing `Simulation`/`Snapshot`. The snapshot is a flat `Vec<f64>` copy, so save and restore are bit-exact.

### 3. Lagrange points, Hohmann transfers and resonances

**New file**: `crates/simbiguity-orbits/src/three_body.rs` (new), `crates/simbiguity-orbits/src/transfer.rs` (new), `crates/simbiguity-orbits/src/resonance.rs` (new)

- `three_body.rs`:
  - `lagrange_points(mu)`: L1–L3 by Newton on the collinear quintic, L4 and L5 analytic;
  - `routh_stable(mu)`: μ < 0.03852;
  - `jacobi_constant`.
- `transfer.rs`: `hohmann(r1, r2, GM) -> { dv1, dv2, total, transfer_time }`, plus a `porkchop`-free synodic period helper.
- `resonance.rs`:
  - `period_ratio(a, b)`;
  - the resonant angle `φ = (p+q)λ' − pλ − qϖ`;
  - a libration/circulation classifier over a sampled series.

### 4. Register the new engine (copy the glaciers checklist)

**File**: `repo-rules/src/architecture_tests.rs`

- Add `("simbiguity-orbits", Layer::Engine)` to `LAYER_TABLE`.
- `ARCHITECTURE.md`: diagram line and the Layer-3 Engines and Layer-6 Bridges rows.
- `crates/simbiguity/Cargo.toml`: `orbits = ["dep:simbiguity-orbits", "core"]`, a `simbiguity-orbits?/std` entry in `std`, and the optional path dependency.
- `crates/simbiguity/src/lib.rs`: `pub use simbiguity_orbits as orbits` plus prelude types.
- `Cargo.toml`: `[profile.dev.package.simbiguity-orbits] opt-level = 3`, so long-integration tests stay quick.
- Per-entry files:
  - `crates/simbiguity-orbits/capabilities/*.toml` (new): Kepler and two-body; symplectic n-body; Lagrange and Hohmann; resonance;
  - `crates/simbiguity-orbits/timing-inventory.toml` (new);
  - `api/simbiguity-orbits.txt` and `api/simbiguity-orbits-wasm.txt` (new, from `cargo run -p xtask -- public-api`);
  - `changelog.d/orbits.md` (new).
- Bridge registration:
  - `scripts/build-site.sh` bridges list;
  - `simbiguity_orbits_wasm.wasm` and `.simd.wasm` in `repo-rules/src/check_budgets_tests.rs`;
  - `"simbiguity-orbits"` in the expected list in `repo-rules/src/realtime_budget_gate_tests.rs`;
  - `site/pkg-budget/simbiguity_orbits_wasm.txt` (new).

### 5. WASM bridge: 3D solar system scene

**New file**: `crates/simbiguity-orbits-wasm/Cargo.toml` (new), `crates/simbiguity-orbits-wasm/src/lib.rs` (new), `src/scene.rs`, `src/presets.rs`, `src/readouts.rs`, `src/tests.rs` (new; layout copied from `crates/simbiguity-glaciers-wasm/src/`)

Dependencies: `simbiguity-orbits`, `simbiguity-sky` (stars only), `simbiguity-render`, `simbiguity-texture`, `simbiguity-math` and `simbiguity-core`.

`orbits_*` C-ABI:
- `orbits_new(preset, seed)`, `orbits_step(days)`, `orbits_set_scale_mode` and `orbits_set_time_rate`;
- `orbits_launch_hohmann(target)`, `orbits_add_trojans(n)`, `orbits_readouts_ptr` and `orbits_fingerprint`;
- `orbits_frame`, which encodes the frame through `encode_frame`.

Scene contents:
- the Sun as an emissive sphere plus a point `Light` with HDR bloom;
- planets with procedural albedo/normal maps, Saturn's ring as an alpha disc, and night sides lit only by the stars;
- orbit trails as `Mesh::tube` polylines;
- equal-area wedges drawn as translucent triangle fans;
- Lagrange point markers and the bright-star sky from `simbiguity_sky::bright_stars()`;
- camera-relative `f64 → f32` narrowing.

### 6. Demo page

**New file**: `site/demos/orbits/index.html`, `demo.js`, `demo.toml`, `thumb.png` (new); `site/js/engines/orbits.js` + generated `site/js/engines/orbits.exports.js` (new); `site/integration/orbits-wasm.test.js` (new); entry in `site/demos/manifest.json` (or generated from `demo.toml` if that queued plan has landed)

Presets: **Inner planets & Kepler's 2nd law**, **Hohmann to Mars**, **Jupiter's Trojans (L4/L5)**, **Neptune–Pluto 3:2**, **Integrator showdown**. The showdown runs RK4, leapfrog and Yoshida side by side with an energy-error chart. The page also has time-rate and scale-mode controls, plus `bindOrbitZoom` from `site/js/orbit-input.js`. All drawing goes through `WebGL2Executor` (`site/js/webgl2-executor.js`), with no logic in JS.

## Reused existing code

- `Simulation`, `Snapshot` from `crates/simbiguity-core/src/simulation.rs`; `Rng` from `crates/simbiguity-core/src/rng.rs`; `measure_interleaved_ratio`, `check_ratio_budget` from `crates/simbiguity-core/src/timing.rs`
- `Vec3` from `crates/simbiguity-math/src/vec.rs`; `sin`, `cos`, `sqrt`, `atan2`, `sinh`, `cosh` from `crates/simbiguity-math/src/float.rs`
- `bright_stars`, `precess_from_j2000` from `crates/simbiguity-sky/src/stars.rs`; `sun_ecliptic` in `crates/simbiguity-sky/src/moon.rs` (bridge-side cross-check only)
- `Scene`, `Mesh::sphere`, `Mesh::tube`, `Material`, `Light`, `HdrPipeline`, `Look::realistic`, `OrbitCamera`, `encode_frame` from `crates/simbiguity-render/src/lib.rs`
- `fbm` noise from `crates/simbiguity-texture/src/noise.rs` (planet albedo maps)
- `WebGL2Executor` in `site/js/webgl2-executor.js`; `bindOrbitZoom` in `site/js/orbit-input.js`
- The registration checklist as executed for `crates/simbiguity-glaciers` / `crates/simbiguity-glaciers-wasm` (see section 4 for every file)
- Existing-implementation survey: nothing equivalent exists. Grep for `kepler|n_body|nbody|leapfrog|yoshida|lagrange|hohmann` finds only a Keplerian *telescope* in `crates/simbiguity-optics/src/ray_matrix.rs`. `crates/simbiguity-physics/src/integrate.rs` has symplectic Euler and velocity Verlet for rigid-body particles in uniform fields, with no gravity between bodies or orbital elements. `simbiguity-sky` has fitted Sun/Moon ephemerides and tides, not dynamics.

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `kepler_third_law_earth_period` | 365.2569 d | ±1e-6 relative | required | 2π√(a³/GM☉), a = 1 AU, GM☉ = 1.32712440018e20 m³/s² |
| `nbody_earth_sidereal_period` | 365.256 d | ±0.01 d | required | mean Earth period measured from a 100-yr Sun+8-planet Yoshida4 run (published sidereal year 365.25636 d) |
| `kepler_equation_solver_accuracy` | <= 1e-14 | — | required | radians; abs(E − e sin E − M) over e ∈ [0, 0.99], M ∈ [0, 2π) |
| `equal_areas_in_equal_times` | 0 | ≤ 1e-12 relative | required | spread of areas swept in 12 equal intervals by leapfrog, e = 0.5 (KDK conserves r×v exactly for a central force) |
| `yoshida_energy_drift_solar_system` | <= 1e-6 | — | required | max abs(ΔE/E₀), Sun + 8 planets, dt = 1 d, 1 000 yr; no secular trend (last-tenth max ≤ 2 × first-tenth max) |
| `rk4_energy_drifts_secularly` | > 0 | — | required | RK4 abs(ΔE) grows monotonically over the same run (teaching contrast) |
| `sun_earth_l1_distance` | 1.4976e6 km | ±0.1% | required | collinear quintic, μ = GM⊕+☾ / (GM☉ + GM⊕+☾) |
| `jupiter_l4_trojan_stays_bound` | <= 20° | — | required | max deviation of the Trojan's angle from 60° ahead of Jupiter over 1 000 Jupiter orbits, start 0.01 AU off L4 (μ = 9.537e-4 < 0.0385) |
| `l1_parked_particle_escapes` | >= 0.1 AU | — | required | displacement within 50 orbits (collinear points are unstable) |
| `hohmann_earth_to_mars_dv` | 5.594 km/s | ±0.005 km/s | required | Δv₁ 2.945 + Δv₂ 2.649 km/s, circular coplanar a⊕ = 1.00000261, a♂ = 1.52371034 AU |
| `hohmann_transfer_time` | 258.87 d | ±0.1 d | required | π√(a_t³/GM☉) |
| `integrated_hohmann_arrives_at_mars_radius` | 1.5237 AU | ±0.001 AU | required | Sun-only integration of Δv₁ reaches aphelion at t = 258.87 ± 0.5 d |
| `neptune_pluto_period_ratio` | 1.500 | ±0.01 | target | mean ratio over 50 000 yr, outer planets + Pluto, dt = 30 d |
| `pluto_resonant_angle_librates` | <= 120° | — | target | 3λ♇ − 2λ♆ − ϖ♇ never circulates; half-amplitude about 180° (published ≈ 80–90°) |
| `orbits_snapshot_bit_exact` | 0 | exact | required | restore and replay hash difference |
| `orbits_1000_particles_step` | <= 2.0 ms | — | target | 9 bodies + 1 000 test particles, one Yoshida4 step (`#[ignore = "realtime_budget"]`, listed in timing-inventory.toml) |

## Scenarios to Demonstrate

- **Kepler's 2nd law on Mercury:** the orrery view with Mercury's eccentric orbit shaded in equal-time wedges. The readout shows the equal areas and the perihelion vs aphelion speeds (≈ 59 vs 39 km/s).
- **Hohmann to Mars:** launch at the right phase angle. The spacecraft trail arcs half an ellipse, and the readouts show Δv₁ 2.95 km/s, Δv₂ 2.65 km/s and 259 days to arrival.
- **Jupiter's Trojans:** a seeded swarm placed near L4/L5 settles into tadpole orbits that lead and trail Jupiter. A second swarm dropped at L1 disperses.
- **Neptune–Pluto 3:2:** fast-forward 20 000 years. Pluto crosses Neptune's orbit, but the resonance angle plot librates and the two never come close.
- **Integrator showdown:** RK4's energy climbs steadily while leapfrog and Yoshida only wobble. The true-scale view then shows how empty the solar system is.