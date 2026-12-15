---
title: "Combining engines without engine-to-engine dependencies: shared field sampling in core, a valley-fire example and a coupling cookbook"
mode: backend
createdAt: "2026-12-15T13:49:45Z"
source: manual
---

## Summary

Simbiguity's rule is that engines never depend on each other: "the code that uses both passes plain numbers between them" (ARCHITECTURE.md). The engines already honour it — `Wildfire` takes a `TerrainGrid` of heights and `set_wind_field(&[f64], &[f64])` / `set_wind_from_fn(|x, z| Vec2)`, `RiverField::new` takes a `bed: &[f64]`, `DuneField` takes `set_friction_velocity(&[f64])`, `WindField::new` takes `heights: &[f64]`, and `lightning::strike_point` takes `terrain: &[f64]` — but every engine re-implements the same row-major, cell-centred, bilinear grid lookup privately (`sample_2d` in `simbiguity-wind`, `sample_bilinear` in `simbiguity-rivers`, `simbiguity-lava`, `simbiguity-glaciers`, `bilinear_sample` in `simbiguity-aeolian`), and the only worked coupling lives inside a browser bridge (`couple_wind_into_fire` in `crates/simbiguity-wildfire-wasm/src/scenes.rs`), invisible to Rust users. This plan adds a tiny, dependency-free **field-sampling vocabulary** to `simbiguity-core` (`ScalarField2`, `VectorField2`, a borrowing `GridField2` adapter with the shared cell-centred convention, and a `rasterize` helper back to slices), lets a few engines *accept* and *expose* fields through it without learning about each other, and ships a tested, deterministic **`valley_fire` example** (terrain heightfield → wind over the hills → wildfire running upslope and downwind) plus `docs/coupling.md`, a cookbook of four couplings. A world-builder sees one obvious way to wire engines together, with a pinned fingerprint and textbook numbers proving it works.

## Key Decisions

- **Traits in `simbiguity-core`, not a new crate and not in an engine.** Every engine involved (`wind`, `wildfire`, `terrain`, `rivers`, `aeolian`, `weather`, `lightning`) already depends on `simbiguity-core` (Runtime layer) and `simbiguity-math`, so a trait there adds no edge to the layer graph and cannot create engine-to-engine dependencies; `repo-rules/src/architecture_tests.rs` needs no table change. `simbiguity-core` already holds the other shared contracts outside programs rely on (`Simulation`, `Snapshot`, `Steppable`, `Rng`), so "something you can sample at (x, z)" belongs beside them. Alternatives considered: (a) conventions only (document "row-major, cell-centred, metres" and keep slices) — keeps today's five duplicated samplers and gives callers no type to write adapters against; (b) put it in `simbiguity-math` (Foundation) — math is about vectors/FFT/solvers, not world data, and `geometry`/`render` don't need it; (c) a new `simbiguity-fields` crate — one more crate and umbrella feature for ~200 lines. Slices stay the primary engine inputs; the traits are an additive convenience, never required.
- **Static dispatch, `no_std`, no allocation in the traits.** `fn sample(&self, x_m: f64, z_m: f64) -> f64` (and `-> Vec2`) on `&self`, used as `&impl ScalarField2` generics, so there is no `dyn`, no `Box`, and it works in `#![no_std]` + `alloc` engines and in WASM. Coordinates are world metres in simbiguity's Y-up frame (`x` East, `z` South), matching CONVENTIONS.md and every engine's existing `*_at(x, z)` queries.
- **One written-down grid convention, implemented once.** `GridField2` uses exactly the convention the engines already share: value `i = row * width + col` sits at the cell centre `((col + 0.5)·dx, (row + 0.5)·dx)`, bilinear in between, clamped to the edge outside. A test proves it agrees bit-for-bit with `simbiguity-wind`'s private `sample_2d` on a random grid so adopting it can never shift a golden fingerprint. Migrating the five private samplers onto it is explicitly **not** in this plan (each migration needs its own fingerprint review).
- **Closures are fields via a wrapper, not a blanket impl.** `field::from_fn(|x, z| …)` returns `FnField<F>`; a blanket `impl<F: Fn(f64, f64) -> f64> ScalarField2 for F` would collide with `VectorField2` closures and make error messages opaque. `Wildfire::set_wind_from_fn` stays as it is.
- **Engines accept fields through thin, additive methods; one engine exposes one.** `Wildfire::set_wind_from_field(&impl VectorField2)` (delegates to `set_wind_from_fn`), `RiverField::set_rain_from_field(&impl ScalarField2)` and `DuneField::set_friction_velocity_from_field(&impl ScalarField2)` (both rasterise then call the existing slice setters, so validation and determinism are unchanged). `WindField::horizontal_at_height(&self, agl_m) -> WindSlice<'_>` returns a `VectorField2` that samples `mean_wind_at` (steady base flow) at `terrain_height_at(x, z) + agl_m` and drops `y`. `simbiguity_terrain::Heightfield` implements `ScalarField2` over `heights`. No engine names another engine's type anywhere.
- **The example is the integration test, in the umbrella crate.** `crates/simbiguity/examples/valley_fire.rs` is compiled into `crates/simbiguity/tests/examples.rs` like `drop_table.rs` and `room_with_a_falling_book.rs`, so `cargo test` runs it without `--features`. It uses mean (non-turbulent) wind and disables spotting so the run is a pure function of the seeds.
- **Acceptance uses Rothermel's own slope factor as the hand-computed answer.** For Anderson fuel model 1 (short grass: `w₀ = 0.74 t/ac = 0.034 lb/ft²`, depth `1 ft`, `ρₚ = 32 lb/ft³`), packing ratio `β = 0.034 / 32 = 0.00106`, so Rothermel's slope factor is `φₛ = 5.275 β^−0.3 tan²θ = 41.1 · tan²θ`. On a `tan θ = 0.30` plane, no wind: `φₛ = 3.70`, so the head (upslope) spread rate is `1 + φₛ = 4.70×` the flat-ground rate, independent of moisture (R₀ cancels). Downslope the fire only backs, so the upslope ÷ downslope distance is strictly `> 1`. If the engine's FM1 particle density is not 32 lb/ft³ the expected value is recomputed from `slope_coeff` at execution and recorded.

## Implementation

### 1. Field vocabulary in `simbiguity-core`

**New file**: `crates/simbiguity-core/src/field.rs` (new)

Module docs that teach the convention with a 3×2 worked table. Items: `pub trait ScalarField2 { fn sample(&self, x_m: f64, z_m: f64) -> f64; }`, `pub trait VectorField2 { fn sample(&self, x_m: f64, z_m: f64) -> Vec2; }`; `pub struct ConstantField2(pub f64)` and `ConstantVector2(pub Vec2)`; `pub struct GridField2<'a> { width, height, cell_size_m, values: &'a [f64] }` with `new(...) -> Result<Self, FieldError>` (rejects `width/height < 1`, non-positive/non-finite `cell_size_m`, `values.len() != width*height`), `cell_centre(col, row)`, and the bilinear `ScalarField2` impl; `pub struct VectorGrid2<'a>` over two slices (`x`, `z` components); `pub fn from_fn` / `FnField<F>` and `from_vec_fn` / `FnVectorField<F>`; `pub fn rasterize(field: &impl ScalarField2, width, height, cell_size_m) -> Vec<f64>` and `rasterize_vector(...) -> (Vec<f64>, Vec<f64>)` sampling at cell centres (the adapter from "any field" back to the slice APIs).

**File**: `crates/simbiguity-core/src/lib.rs`

`pub mod field;` and re-export `ScalarField2, VectorField2, GridField2, VectorGrid2, FieldError`. Add `pub enum FieldError { InvalidDimensions { width, height }, InvalidCellSize { value }, LengthMismatch { expected, actual } }` (with `Display`) in `field.rs`.

**New file**: `crates/simbiguity-core/capabilities/sampling-fields-between-engines.toml` (new)

### 2. Engines accept and expose fields

**File**: `crates/simbiguity-wildfire/src/sim.rs`

`pub fn set_wind_from_field(&mut self, wind: &impl VectorField2) -> Result<(), WildfireError>` → `self.set_wind_from_fn(|x, z| wind.sample(x, z))`.

**File**: `crates/simbiguity-wind/src/lib.rs`

`pub fn horizontal_at_height(&self, agl_m: f64) -> WindSlice<'_>`; `pub struct WindSlice<'a>` implementing `VectorField2` via `mean_wind_at(Vec3::new(x, terrain_height_at(x, z) + agl_m, z))` → `Vec2::new(v.x, v.z)`.

**File**: `crates/simbiguity-terrain/src/state.rs`

`impl ScalarField2 for Heightfield` (bilinear over `heights` using `GridField2`).

**File**: `crates/simbiguity-rivers/src/field.rs` and `crates/simbiguity-aeolian/src/field.rs`

`RiverField::set_rain_from_field(&impl ScalarField2)` → `rasterize` + `set_rain_field`; `DuneField::set_friction_velocity_from_field(&impl ScalarField2)` → `rasterize` + `set_friction_velocity`.

Regenerate `api/simbiguity-core.txt`, `api/simbiguity-wildfire.txt`, `api/simbiguity-wind.txt`, `api/simbiguity-terrain.txt`, `api/simbiguity-rivers.txt`, `api/simbiguity-aeolian.txt` with `cargo run -p xtask -- public-api`.

### 3. `valley_fire` worked example

**New file**: `crates/simbiguity/examples/valley_fire.rs` (new)

Teaching module doc plus `main`: (1) build a 64×64, 30 m terrain with `LandscapeSim::preset(LandscapePreset::Plateau, 64, 0x7A11E1)` and erode a few steps, read `state()` (`Heightfield`); (2) `WindField::uniform_roughness(64, 64, &hf.heights, 30.0, 0.03, seed)` + `set_mean_wind(8.0, 270.0, 10.0)` (from the West); (3) `TerrainGrid::new(64, 64, 30.0, hf.heights.clone())`, `Wildfire::uniform(grid, 1, seed)`, `set_spotting_enabled(false)`, `set_dead_moisture(0.06)`, `set_wind_from_field(&wind.horizontal_at_height(1.5))` (midflame height, as `MIDFLAME_REF_HEIGHT_M` in the wildfire bridge); (4) ignite at the valley floor, step 600 × 2 s, print burned area, upslope vs downslope reach, downwind vs upwind reach, and a FNV-1a fingerprint over `arrival_times()` bits. Pure functions `run_valley_fire(seed) -> ValleyFireReport` and `tilted_plane_ratio(tan) -> f64` (FM1, no wind, plane built with `field::from_fn(|x, _| tan * x)` + `rasterize`, head reach vs flat reach) carry the logic; `mod tests` checks them.

**File**: `crates/simbiguity/tests/examples.rs`

Include `valley_fire.rs` as a module like the other examples.

**File**: `crates/simbiguity/Cargo.toml`

Add `terrain`, `wind`, `wildfire`, `rivers`, `aeolian`, `weather`, `lightning` to the self dev-dependency feature list so the example and recipes build under plain `cargo test`.

### 4. Cookbook recipes as tested code

**New file**: `crates/simbiguity/examples/coupling_recipes.rs` (new)

Three small, tested functions the docs quote: `terrain_to_rivers` (a `Heightfield` bowl as the `RiverField` bed, closed boundaries, uniform rain via `set_rain_from_field(&ConstantField2(r))`; checks volume = rain × area × time), `wind_to_dunes` (flat `WindField` over sand `z₀ = 1e-4 m`; `friction_velocity_at` sampled into `DuneField::set_friction_velocity_from_field`, direction from `mean_wind_at`; checks the log-law `u*`), and `weather_to_lightning` (`Parcel::surface(T, Td).lift(&Sounding::…)` gives cloud base (LCL) and depth; the cloud-base height sets the `strike_point` domain height over a terrain profile from a `Heightfield` row; checks Espy's LCL and that the strike lands on the highest structure). `main` prints all three. Also included from `crates/simbiguity/tests/examples.rs`.

### 5. Docs: the coupling cookbook

**New file**: `docs/coupling.md` (new)

Opens with the rule and why (each engine importable alone), the field convention table, then four recipes, each: what flows (quantity, unit, direction), the 10–20 lines from the tested example, and the physics check: terrain → wind → wildfire (`valley_fire.rs`), terrain → rivers, wind → aeolian dunes, weather moist air → clouds → lightning. Ends with "writing your own adapter" (implement `ScalarField2` for your game's heightmap in 5 lines).

**File**: `ARCHITECTURE.md`

In "Combining engines happens in your program", add the `simbiguity_core::field` traits and link `docs/coupling.md` and `valley_fire.rs`.

### 6. Changelog and capabilities

**New file**: `changelog.d/coupling-fields-and-valley-fire.md` (new) — `section: added`. Model card fields in the new core capability file name `GridField2`'s convention and the bit-exact agreement test.

## Reused existing code

- `Simulation`, `Snapshot`, `Seconds`, `Rng` in `crates/simbiguity-core/src/simulation.rs` / `rng.rs`; `Vec2`, `Vec3` in `crates/simbiguity-math/src/vec.rs`
- `Wildfire::uniform`, `set_wind_from_fn`, `set_wind_field`, `set_spotting_enabled`, `set_dead_moisture`, `ignite_cell`, `arrival_times`, `burned_cells` in `crates/simbiguity-wildfire/src/sim.rs` / `interventions.rs`; `TerrainGrid::new`, `TerrainGrid::tilted_x` in `crates/simbiguity-wildfire/src/types.rs`; `slope_coeff = 5.275 * powf(beta, -0.3)` in `crates/simbiguity-wildfire/src/rothermel.rs`; FM1 in `ANDERSON_13`, `crates/simbiguity-wildfire/src/fuel_models.rs`
- `WindField::uniform_roughness`, `set_mean_wind`, `mean_wind_at`, `terrain_height_at`, `friction_velocity_at`, private `sample_2d` in `crates/simbiguity-wind/src/lib.rs`; `log_law_speed`, `friction_velocity_from_speed` in `crates/simbiguity-wind/src/profile.rs`
- `LandscapeSim::preset`, `LandscapePreset`, `Heightfield` in `crates/simbiguity-terrain/src/lib.rs` / `state.rs`
- `RiverField::new`, `set_boundaries`, `Boundary::Closed`, `set_rain_field`, `water_volume` in `crates/simbiguity-rivers/src/field.rs`
- `DuneField::new`, `set_friction_velocity`, `set_wind_direction` in `crates/simbiguity-aeolian/src/field.rs`
- `espy_lcl`, `Parcel::surface`, `Parcel::lift`, `Sounding` in `crates/simbiguity-weather/src/moist.rs` and `moist/`; `strike_point` in `crates/simbiguity-lightning/src/strike.rs`
- `couple_wind_into_fire` in `crates/simbiguity-wildfire-wasm/src/scenes.rs` (the bridge-only precedent this example generalises)
- Example harness `crates/simbiguity/tests/examples.rs`; pattern from `crates/simbiguity/examples/drop_table.rs`, `room_with_a_falling_book.rs`
- Existing-implementation survey: no shared field/sampling trait exists in `simbiguity-core` or `simbiguity-math`; five engines carry private copies of the same cell-centred bilinear sampler; the only terrain→wind→wildfire coupling is inside the browser bridge — nothing equivalent exists for Rust callers.

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `grid_field_samples_cell_centres_exactly` | 0 | 0 | required | `GridField2` at every `((c+0.5)dx, (r+0.5)dx)` returns `values[r*w+c]` bit-exactly |
| `grid_field_bilinear_midpoint` | 2.5 | ±1e-12 | required | 2×2 grid `[1,2,3,4]`, sample at the centre of the four cell centres = mean |
| `grid_field_matches_wind_sample_2d` | 0 | 0 | required | bit differences vs `simbiguity-wind`'s sampler over 10,000 seeded points on a 17×13 grid |
| `grid_field_rejects_length_mismatch` | 1 | 0 | required | `FieldError::LengthMismatch { expected: 6, actual: 5 }` |
| `rasterize_round_trips_grid` | 0 | 0 | required | `rasterize(GridField2(v))` equals `v` bit-for-bit |
| `rothermel_slope_factor_fm1_tan_0_3` | 3.70 | ±1% | required | `φₛ = 5.275·β^−0.3·tan²θ`, β = 0.00106 |
| `tilted_plane_upslope_to_flat_ratio` | 4.70 | ±10% | required | head reach on `tan θ = 0.3` plane ÷ flat reach, FM1, no wind (grid MTT discretisation) |
| `valley_fire_runs_faster_upslope_than_downslope` | > 1.5 | — | required | upslope ÷ downslope reach from the valley-floor ignition |
| `valley_fire_runs_faster_downwind_than_upwind` | > 1.5 | — | required | east (downwind of a westerly) ÷ west reach |
| `valley_fire_fingerprint_is_pinned` | 0 | — | required | differing bits between two runs and vs the constant pinned at execution; FNV-1a over `arrival_times()` bits; identical on two runs and equal to the pinned constant |
| `terrain_to_rivers_conserves_rain_volume` | 1.0 | ±1e-6 | required | stored volume ÷ (rain × area × time), closed bowl, 600 s at 1e-5 m/s |
| `wind_to_dunes_friction_velocity_log_law` | 0.356 | ±2% | required | `u* = κU/ln(z/z₀)` = 0.41·10/ln(10/1e-4) m/s on flat sand |
| `weather_to_lightning_cloud_base_espy` | 1250 | ±1 | required | m, Espy LCL at T = 25 °C, Td = 15 °C |
| `valley_fire_example_runtime` | <= 2.0 | — | advisory | s for `cargo test` of the example module in debug; keep the grid small |

## Scenarios to Demonstrate

- `cargo run --release -p simbiguity --example valley_fire` prints the terrain relief, the hill speed-up the wind found, and a fire that has climbed the valley walls and run east with the westerly, ending with the same fingerprint on every machine.
- Rerunning with the wind set to 0 m/s shows the fire still racing upslope (≈4.7× the flat rate on a 0.3 grade) and only backing downslope — Rothermel's slope factor, visible.
- `cargo run -p simbiguity --example coupling_recipes` shows rain filling a terrain bowl with exactly the volume that fell, wind setting the sand's friction velocity, and a thunderstorm whose cloud base (1250 m) comes from the surface temperature and dew point.
- `docs/coupling.md` shows a reader adapting their own game heightmap to `ScalarField2` in five lines and handing it to `RiverField` without either crate knowing about the other.
- `cargo tree -p simbiguity-wildfire` still lists only `simbiguity-core` and `simbiguity-math`: no engine gained a dependency on another.