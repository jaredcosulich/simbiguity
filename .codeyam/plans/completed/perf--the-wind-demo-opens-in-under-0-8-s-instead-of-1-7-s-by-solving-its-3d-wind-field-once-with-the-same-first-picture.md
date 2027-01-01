---
title: "perf -- The wind demo opens in under 0.8 s instead of 1.7 s by solving its 3D wind field once, with the same first picture"
mode: backend
createdAt: "2027-01-01T04:48:22Z"
prefix: "perf"
source: manual
---

## Summary

The wind-field demo takes **1,700 ms** to its first picture, in the v0.6.0 release run (`site/status/history/v0.6.0.jsonl`) and in `site/status/demo-health.json`. That ties it with `breakage`, `lava` and `surf`, behind only `air`, `house`, `clouds` and `flagship-room`. Its wasm is small: `simbiguity_wind_wasm.wasm` is 222,718 B (`docs/wasm-size-report.md`). It shares its ground stack (`attach_layered_ground`, the procedural atlas and the JS scanned-atlas stream) with `wildfire`, which opens in **280 ms** on a 178,785 B wasm, and with `rivers` (685 ms). So about 1.4 s is wind-specific boot work.

The boot path is `site/demos/wind/demo.js` → `createWindController(...).rebuild()` → `wind.scene("ridge")` → `wind_new` → `WindView::new(SceneKind::WindOverRidge)` (`crates/simbiguity-wind-wasm/src/scene.rs`). Reading it shows work that is done and then thrown away, as well as work worth measuring:

- **The 3D field is solved twice.** `build_wind_field` (`crates/simbiguity-wind-wasm/src/presets.rs`) calls `WindField::with_layers`, which synthesises three 64 × 64 Kaimal turbulence tiles and solves the mass-consistent 24 × 12 × 24 field for a *zero* mean wind from 270°. It then immediately calls `set_mean_wind`, which solves it again (`crates/simbiguity-wind/src/field.rs`). The first solve's result is never read.
- **A shared link solves it a third or fourth time.** `rebuild` in `site/demos/wind/controller.js` calls `setWind` when the hash speed or direction differs from the preset, and that re-solves. `setRoughness` rebuilds the preset terrain, re-solves through `set_roughness_map`, invalidates and rebuilds the whole clipmap, and refreshes the sample cache.
- **The warm-up.** `view.advance(0.6)` steps the field and the 20 × 20 grass field in `SUBSTEP_S` chunks, then runs `sync_visuals`: the cached terrain texture bake, the grass bend texture, and both streamline meshes.
- **Scene build.** `Look::realistic`, the wind sky, the layered ground and its first `update_layered`, the optional forest stand, the grass instance layer and `WindSampleCache::new`.

This plan makes the wind demo open in **under 800 ms**, with the same first picture bit for bit, and makes a shared link cost no more than a default open.

## Investigation

- **Measure before changing.** The first step adds a native phase breakdown of `WindView::new` for all four presets (turbulence synthesis, each mass-consistent solve with its PCG iteration count, terrain and clipmap, grass, sample cache, warm-up and first encode), as an ignored timing test. The fix goes where the time actually is. The double solve is certain waste, but on a 6,912-cell grid it may be the smaller part. The breakdown decides what comes after it.
- **One solve at construction.** `WindField::with_layers` gains the mean wind as a parameter, or a new `with_layers_and_wind` constructor solves once at the requested speed and direction. `build_wind_field` uses it. The solved field, `max_divergence` and all state must equal today's construct-then-`set_mean_wind` result bit for bit. The zero-wind solve's output is overwritten today, and the PCG warm start is the only way it could leak into the second solve. If it is used as the initial guess, the new path reproduces that exactly, or the bit-identity test says so.
- **One build for a shared link.** `wind_new_with(scene, speed, dir, roughness)` builds straight into the hashed state. This follows `physics_breakage_new_with` in the queued breakage load plan and the `LavaView` construct-then-apply pattern. `demo.js` calls it with the parsed hash, and `wind_new` stays for back-compat.
- **Existing perf guard.** `cached_frame_is_bit_identical_to_uncached_baseline` and `wind_frame_cost_ratio` in `crates/simbiguity-wind-wasm/src/perf_tests.rs` cover the live frame. This plan covers the boot, which no test times today.

## Key Decisions

- **Same first picture, bit for bit.** The boot matrix is 4 presets × {default, custom speed/direction, custom roughness}. For every entry, the encoded frame words, texture bytes, mesh bytes and readouts after the new boot equal today's sequence. Today's sequence is kept as a test-only reference.
- **The library change stays in `simbiguity-wind`.** The single-solve constructor is a `WindField` API, with its own unit test that it equals construct-then-`set_mean_wind`. So the other builders of a wind field (`crates/simbiguity-plants-wasm/src/wind.rs`, `crates/simbiguity-wildfire-wasm/src/scenes.rs`, `crates/simbiguity-render-wasm/src/weather_garden.rs`) can adopt it in later work.
- **Budgets only go down.** Nothing in `site/bench-budget.txt` is raised. The `wind 3.0` frame ceiling is unaffected.

## Implementation

### 1. Measure

**Files**: `crates/simbiguity-wind-wasm/src/perf_tests.rs`, `site/demos/wind/controller.test.js`

Add `wind_boot_phase_breakdown` (ignored, prints per-phase ms and PCG iterations per preset) and `wind_boot_cost_ratio` (`#[ignore = "same_run_ratio"]`). Add an `it()` case that counts scene-building bridge calls during boot with a stub bridge, for a default hash and for a shared link.

### 2. Single-solve wind field

**Files**: `crates/simbiguity-wind/src/field.rs`, `crates/simbiguity-wind-wasm/src/presets.rs`

Add the single-solve constructor and use it from `build_wind_field`.

### 3. Single-build boot for shared links

**Files**: `crates/simbiguity-wind-wasm/src/lib.rs`, `crates/simbiguity-wind-wasm/src/scene.rs`, `site/demos/wind/controller.js`, `site/demos/wind/demo.js`

Add `WindView::with_config`, the `wind_new_with` export (in `crates/simbiguity-wind-wasm/include/simbiguity_wind.h` and `crates/simbiguity-wind-wasm/tests/native_abi.rs`), the JS wrapper, and a boot that calls it once.

### 4. The measured top phase

Whatever the breakdown ranks first after the double solve is fixed under the same bit-identity rule.

### 5. Record

Re-run the demo-health load pass and record the new `wind` `loadMs`.

## Reused existing code

- `WindView::new`, `WindView::advance`, `WindView::set_wind`, `WindView::set_roughness` (`crates/simbiguity-wind-wasm/src/scene.rs`)
- `build_wind_field`, `build_preset_terrain` (`crates/simbiguity-wind-wasm/src/presets.rs`)
- `WindField::with_layers`, `WindField::set_mean_wind`, `WindField::set_roughness_map` (`crates/simbiguity-wind/src/field.rs`)
- `cached_frame_is_bit_identical_to_uncached_baseline`, `wind_frame_cost_ratio` (`crates/simbiguity-wind-wasm/src/perf_tests.rs`)
- `measure_interleaved_ratio`, `check_ratio_budget` (`crates/simbiguity-core/src/timing.rs`)

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `wind_field_single_solve_matches_construct_then_set` | 0 | 0 | target | differing solved-field words, state and `max_divergence`, all four preset terrains |
| `wind_boot_matches_legacy_boot` | 0 | 0 | target | differing frame words, texture and mesh bytes, readouts across the 4 × 3 boot matrix |
| `wind_boot_solves_the_field_once` | 1 | 0 | target | mass-consistent solves during boot, for any hash (today 2 to 4) |
| `wind_boot_cost_ratio` | ≤ 0.45 | — | target | new boot ÷ today's boot, native same-run ratio, default ridge preset |
| `wind_load_ms` | ≤ 800 | — | target | demo-health `loadMs` (today 1,700; `wildfire` on the same ground stack: 280) |

## Scenarios to Demonstrate

- Opening the wind demo fresh on the ridge: the same leaning grass, gust patches and streamline ribbons as today, in under 0.8 s
- A shared link with a custom speed, direction and roughness: one build, same picture as today's three-solve path
- Switching to the forest-edge preset after load, which builds no slower than the default