---
title: "perf -- Things that break opens in under 0.9 s instead of 1.7 s by building its kitchen scene once, with the same first picture"
mode: backend
createdAt: "2027-01-01T00:32:53Z"
prefix: "perf"
source: manual
---

## Summary

"Things that break" is the slowest-opening demo that has no load plan. In the v0.6.0 release run (`site/status/history/v0.6.0.jsonl`) and in `site/status/demo-health.json` it takes **1,700 ms** to its first picture. Only `air` (4.0 s), `house` (3.8 s), `clouds` (3.1 s) and `flagship-room` (2.1 s) are slower, and the first three already have load plans. It loads the same `simbiguity_physics_wasm.wasm` (777,605 B, `docs/wasm-size-report.md`) as `mechanisms`, which opens in **830 ms**, `hands` (975 ms) and `softbodies` (1,120 ms). So about 0.9 s of its load is breakage-specific work, not download or compile.

That work is easy to see in the boot path. `site/demos/breakage/demo.js` calls `new Breakage()`, whose `physics_breakage_new` runs `Breakage::new` → `load_preset(GlassOnStone)` → `rebuild(true)` (`crates/simbiguity-physics-view/src/breakage.rs`). That rebuild:

- builds the world (`build_world` in `breakage/scenes.rs`);
- builds the whole furnished kitchen (`kitchen_room_preset` + `place_room_preset` from `simbiguity-props`, in `breakage/render.rs`);
- applies `Look::realistic()`;
- fast-forwards **48** fixed fracture steps (`showcase_steps`).

Then `applyPreset(hashState.preset, …)` immediately calls `demo.preset(name)`, which does **all of it again** for the same preset. With a `#floor=` or `#height=` hash, `setFloor` and `setHeight` each rebuild a third and fourth time. Then `uploadAll()` uploads every mesh, including the whole kitchen.

This plan makes the demo open with one build and the same first picture, in **under 0.9 s**.

## Investigation

- **Build count on boot.** A default open (no hash) builds twice: once in the constructor and once in `applyPreset`. A shared link with a floor and height builds four times. A link with `steps` adds a fifth build through `seek_steps`. The first implementation step pins this with a JS test that counts bridge calls, and a native breakdown test that times each phase of one `rebuild`.
- **The kitchen does not depend on the preset.** `kitchen_room_preset(floor)` depends only on the floor material. `add_preset_scenery` depends on the preset and the drop height. So a preset or height change does not need a new kitchen, and a floor change needs only new floor material, not new furniture.
- **Shadow cache reset.** `build_scene` replaces `frame_buf` with `FrameBuf::with_shadow_cache()` on every rebuild, so the static shadow map of the unchanged kitchen is re-rendered too.
- **`set_drop_height` and `set_floor` change the showcase.** They call `rebuild(false)`, which skips the showcase fast-forward and leaves the scene un-paused. Boot then re-pauses it through `refresh(paused)`. The single-build boot must reproduce the same final state for every hash combination, not just the default one. The bit-identity test covers the full matrix of presets × floors × {default, custom height} × {no steps, steps}.
- **Timing harness.** `measure_interleaved_ratio` / `check_ratio_budget` (`crates/simbiguity-core/src/timing.rs`) give same-run native ratios that hold on arm64 and x86. The browser load number comes from the demo-health / release runner (`scripts/browser-bench/load.js`).

## Key Decisions

- **One constructor call carries the whole boot state.** Add `physics_breakage_new_with(preset, floor, height_m, seed, steps)` (and a matching `Breakage::with_config`) that builds once, straight into the state the current boot sequence reaches. `demo.js` calls it with the parsed hash. `physics_breakage_new` stays for back-compat. The C header `crates/simbiguity-physics-wasm/include/simbiguity_physics.h` and `crates/simbiguity-physics-wasm/tests/bridge_coverage.rs` gain the new export.
- **Same first picture, bit for bit.** For every combination in the boot matrix, the encoded frame words, mesh bytes, readouts and `physics_breakage_hash_lo/hi` after the new boot equal those after today's sequence. Today's sequence is kept as a test-only reference.
- **Rebuild only what changed.** `rebuild` keeps the kitchen nodes and meshes when the floor is unchanged, and swaps only the floor material when it changes. It keeps the shadow cache when the static scene is unchanged. The dirty split follows the same fingerprint pattern the lava, rivers and avalanche bridges use.
- **`preset()` on the current preset is not a no-op.** Users press a preset button to replay it, so an explicit `preset()` call still resets. Only boot stops calling it twice.
- **Budgets only go down.**

## Implementation

### 1. Measure

**Files**: `crates/simbiguity-physics-view/src/breakage.rs` (test module), `site/demos/breakage/breakage.test.js`

Add a native breakdown that prints `build_world`, kitchen placement, `Look` application, the 48-step fast-forward and the first encode. Add `breakage_boot_cost_ratio` (`#[ignore = "same_run_ratio"]`), comparing one `with_config` boot with today's constructor-then-`load_preset` boot. Add an `it()` case that counts `physics_breakage_*` rebuilding calls during `main()` with a stub bridge.

### 2. Single-build boot

**Files**: `crates/simbiguity-physics-view/src/breakage.rs`, `crates/simbiguity-physics-wasm/src/breakage.rs`, `site/demos/breakage/breakage.js`, `site/demos/breakage/demo.js`

Add `Breakage::with_config`, the `physics_breakage_new_with` export, `Breakage.create(config)` in the JS wrapper, and a boot that calls it once.

### 3. Incremental rebuild

**Files**: `crates/simbiguity-physics-view/src/breakage.rs`, `crates/simbiguity-physics-view/src/breakage/render.rs`

This keeps the kitchen and shadow cache across preset and height changes, and swaps only the material on a floor change.

### 4. Record

Re-run the demo-health load pass and record the new `breakage` `loadMs`.

## Reused existing code

- `Breakage::{new, load_preset, rebuild, build_scene, seek_steps}`, `build_world`, `add_preset_scenery`, `showcase_steps` (`crates/simbiguity-physics-view/src/breakage*.rs`)
- `kitchen_room_preset`, `place_room_preset` (`simbiguity-props`), `Look::realistic`, `FrameBuf::with_shadow_cache`
- `measure_interleaved_ratio`, `check_ratio_budget` (`crates/simbiguity-core/src/timing.rs`)
- `breakage_abi_roundtrip_and_hash_match` in `crates/simbiguity-physics-wasm/src/breakage.rs`

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `breakage_single_build_boot_matches_legacy_boot` | 0 | 0 | required | differing frame words, mesh bytes, readouts, hash across the preset × floor × height × steps boot matrix |
| `breakage_boot_rebuilds_once` | 1 | 0 | target | full scene builds during `main()` for any hash (today 2 to 5) |
| `breakage_boot_cost_ratio` | ≤ 0.5 | — | target | single-build boot ÷ today's boot, native same-run ratio |
| `breakage_preset_switch_keeps_kitchen` | 0 | 0 | target | kitchen mesh rebuilds on a preset or height change |
| `breakage_load_ms` | ≤ 900 | — | advisory | demo-health `loadMs` (today 1,700; `mechanisms` on the same wasm is 830) |

## Scenarios to Demonstrate

- Opening the demo fresh: the glass-on-stone showcase moment appears, identical to today
- A shared link with `#preset=glass-stone&floor=oak&height=1.80`: one build, same picture as today's four-build path
- Switching presets after load: the kitchen stays put and only the dropped object and its shards change