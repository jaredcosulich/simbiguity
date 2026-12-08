---
title: "Reference renderer for every material: mesh path tracing, GGX importance sampling and a photo mode"
mode: ui
createdAt: "2026-12-08T00:11:23Z"
source: manual
---

## Summary

Every hyper-realistic material in this round needs something to be checked against: "does this glass, varnish or marble look right?" has to have a numeric answer. Today the reference path tracer (`crates/simbiguity-render/src/pathtrace.rs`) only sees axis-aligned boxes (`GiBox` in `GiScene`) with Lambertian (matte) surfaces, so it can check the irradiance probes but not a single glossy, metal or see-through surface. This plan grows it into a **reference renderer for every material**: triangle meshes through the shared `simbiguity_geometry::Bvh`, the full Cook-Torrance GGX lobe from `brdf.rs` with importance sampling, and a pluggable "lobe" seam that the later material plans (layered surfaces, metals, glass, subsurface) each add to. As a visible payoff, the materials demo gains a **Photo** button that path-traces the current view progressively in the browser (a few seconds to a converged still), next to the live WebGL2 view, so a learner sees "the fast approximation" and "the slow truth" side by side.

## Key Decisions

- **One BSDF trait-free enum, not a trait object.** A `Bsdf` enum with `sample`, `eval` and `pdf` per lobe keeps it `no_std`, deterministic and easy to read; each later plan adds a variant. Trait objects were considered and declined (harder to test exhaustively, vtable cost in the inner loop).
- **Importance sampling the visible normals of GGX** (Heitz 2018, *Sampling the GGX Distribution of Visible Normals*) plus multiple importance sampling (Veach 1997, balance heuristic) between light sampling and BSDF sampling. Without MIS, small bright lamps on shiny surfaces converge far too slowly for the photo mode to be usable.
- **Same scene as the live renderer.** The path tracer reads the `Scene` nodes (meshes, `Material`, `LightSource`) the WebGL frame is encoded from, so differences are the live renderer's approximations, never a different scene.
- **Photo mode is tiled and incremental** — the bridge exposes `photo_begin` / `photo_step(budget_ms)` / `photo_pixels`, so the page stays responsive and a still accumulates over a few seconds. All logic stays in Rust; JS only blits the RGBA buffer and runs the existing tone-map pass.
- **Seeded per pixel and sample** (`simbiguity_core::Rng` seeded from pixel index and pass), so a photo is bit-identical on every machine and in tests.
- **Verification by furnace tests**: the white-furnace test (an object in a uniform environment whose surface neither creates nor destroys light must look exactly as bright as the background) is the standard way renderers prove energy conservation; each later material plan reuses this harness.

## Implementation

### 1. Mesh scenes and a BSDF seam for the path tracer

**File**: `crates/simbiguity-render/src/pathtrace.rs`

Add a `TraceScene` (new) built from a `Scene`: triangles from each node's mesh in world space, the shared `Bvh` over them, per-triangle material index, and the lights. Keep the existing box path (`GiScene`) for the probe tests. Add a `Bsdf` enum (`Lambert`, `Ggx`) with `eval`/`sample`/`pdf`, visible-normal GGX sampling, and MIS next-event estimation. Split into a new `crates/simbiguity-render/src/trace/` module (new) if `pathtrace.rs` grows past its current shape.

### 2. White-furnace and textbook tests

**File**: `crates/simbiguity-render/src/pathtrace.rs` (tests)

Furnace tests for Lambert and single-scattering GGX, a MIS-vs-light-only agreement test, and a hand-computed lit-plane test (an infinite Lambert plane of albedo ρ under a point lamp of known candela gives `L = ρ/π · E`).

### 3. Progressive photo mode through the bridge

**File**: `crates/simbiguity-render-wasm/src/lib.rs`

Add `photo_begin`, `photo_step`, `photo_progress` and `photo_pixels` exports (plain functions, unit-tested natively). Register them in the bridge API listing the `bridge_api_tests` check.

### 4. Photo button on the materials demo

**File**: `site/demos/materials/demo.js`

A **Photo** toggle that freezes the camera, steps the tracer each animation frame within a ~10 ms budget, and shows samples-per-pixel; a split slider compares live vs photo.

## Reused existing code

- `radiance`, `irradiance`, `cosine_direction`, `basis` from `crates/simbiguity-render/src/pathtrace.rs`
- `ggx_d`, `visibility`, `schlick_f`, `brdf`, `illuminance` from `crates/simbiguity-render/src/brdf.rs`
- `Bvh` from `crates/simbiguity-geometry/src/bvh.rs`
- `Rng` from `simbiguity-core`
- the tone-map pass (`crates/simbiguity-render/src/tonemap.rs`) for displaying the photo

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `lambert_white_furnace_is_invisible` | 1.0 | ±0.01 | required | albedo 1 sphere, uniform sky radiance 1, 4096 spp |
| `lit_plane_matches_rho_over_pi_times_e` | 0.2546 | ±1% | required | ρ = 0.8, E = 1 lux → L = 0.8/π |
| `ggx_furnace_loses_energy_only_when_rough` | ≥ 0.99 | — | required | roughness 0.1, white metal |
| `mis_agrees_with_light_sampling_only` | 0 | ≤ 1% | target | relative difference of the means |
| `photo_step_respects_time_budget` | ≤ 16 ms | — | advisory | one photo_step at 640×400 |

## Scenarios to Demonstrate

- Materials demo, live view and photo of the brass/oak/plaster spheres side by side, photo converged
- Photo in progress (low samples, visibly noisy) with the progress readout
- A glossy metal sphere next to a small bright lamp — the case that needs MIS
- Empty scene (sky only): photo equals the sky colour