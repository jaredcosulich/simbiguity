---
title: "perf -- The avalanche demo opens in under 0.8 s instead of 1.56 s by warming the flow before its one scene bake, with the same first picture"
mode: backend
createdAt: "2027-01-01T06:50:24Z"
prefix: "perf"
source: manual
---

## Summary

The avalanche demo takes **1,555 ms** to its first picture, in the v0.6.0 release run (`site/status/history/v0.6.0.jsonl`, `"d":"avalanche","l":1555`) and in `site/status/demo-health.json`. It was the same 1,555 ms in v0.5.0. Download and compile are not the cause:

- `simbiguity_avalanche_wasm.wasm` is 217,174 B (`docs/wasm-size-report.md`).
- `wildfire` loads a 178,785 B wasm, builds the same `attach_layered_ground` stack and streams the same scanned terrain atlas. It opens in **280 ms**.
- `rivers` (61,329 B, same ground stack) opens in **685 ms**.

The boot path does the scene work twice. `site/demos/avalanche/controller.js` `rebuild()` runs:

1. `avalanche.scene(state.preset, state.slab, 0.0)` → `avalanche_new_custom` → `AvalancheView::with_initial(kind, slab, 0.0)`. That builds the field at t = 0 and then runs the whole `from_field` bake: layered ground, clipmap `update_layered`, `TerrainTextureCache::build` + `bake_full`, the powder and chalet meshes, lighting, the powder medium and `VisualInputCache::capture`.
2. `sim.setParams(mu, xi, slab, entrainment)`.
3. `sim.step(state.t)`, where the dry preset's `defaultWarmup` is **11.5 s**. That is `step_seconds` → 46 chunks of 0.25 s of `AvalancheField::step` plus the block tracker, then `rebuild_visuals`. After 11.5 s of flow almost every cell has changed, so the incremental rebuild redoes most of the bake from step 1.

`AvalancheView::build_warmed` already warms the field *before* its one bake, but the page cannot use it, because the page must set μ, ξ and entrainment before the warm-up. This plan makes the avalanche demo open in **under 800 ms**, with the same first picture bit for bit.

## Investigation

- **Measure before changing.** The first step adds a native phase breakdown of today's boot sequence for each preset: field build, t = 0 bake (split into ground, clipmap, texture cache, meshes, lighting), the warm-up field steps, the post-warm-up `rebuild_visuals`, and the first encode. It runs as an ignored timing test. The working hypothesis from the code is that the t = 0 bake plus the near-total rebuild cost more than the 46 field chunks on the 64 × 64 grid (`GRID_N = 64` in `crates/simbiguity-avalanche-wasm/src/presets.rs`). If the field steps dominate instead, the fix targets them, under the same bit-identity rule.
- **Field state is identical either way.** Both `build_warmed` and `step_field_only` advance through `step_field_and_tracker` in the same 0.25 s chunks (`crates/simbiguity-avalanche-wasm/src/scene.rs`). So warming before the bake gives the same `AvalancheField` and `BlockTracker` bits, as long as `set_params` is applied to the field first. `set_params` only rewrites `field.state().params` and `slab_depth_m` and refreshes the readouts.
- **Two semantic traps to preserve.** `step_field_only` caps a step at **20 s**, while `build_warmed` caps at **45 s**. A shared link with `t` = 30 (the hash allows up to 40) today warms 20 s. The new path must apply the same `min(t, 20)` so the picture does not change. `PRESET_INFO` defaults in `site/demos/avalanche/state.js` (11.5 / 16.5 / 15.5 / 14.0 s) equal `PresetKind::default_warmup_s`, so the preset defaults are all under both caps.
- **Full bake after warm-up against incremental rebuild.** `avalanche_incremental_visuals_match_full_rebuild` and `force_full_rebuild_visuals` (`crates/simbiguity-avalanche-wasm/src/tests.rs`) already prove that the incremental path matches a full rebuild. The new boot takes the full-bake side of that equality once, at the warmed state, and the test matrix proves it equals today's two-pass result.
- **Timing harness.** `measure_interleaved_ratio` and `check_ratio_budget` (`crates/simbiguity-core/src/timing.rs`) give same-run native ratios. The browser number comes from the demo-health runner (`scripts/browser-bench/demo-health.js`).

## Key Decisions

- **Same first picture, bit for bit.** For all four presets, and for shared hashes with non-default μ, ξ, slab, entrainment and t (including t = 30), the new boot must match today's on `AvalancheView::fingerprint`, the encoded frame words, the texture bytes, `mesh_version`-independent mesh data and the readout text. Today's sequence stays as a test-only reference (`legacy_boot`).
- **One new ABI entry, and the JS calls it.** `avalanche_new_warmed(preset, slab, mu, xi, entrainment, warmup_s)` builds the field, applies the params, warms `min(warmup_s, 20)` in 0.25 s chunks, and bakes once. `AvalancheScene` in `site/js/engines/avalanche.js` gains a `warmed(...)` constructor, and `rebuild()` uses it in place of scene + setParams + step. Restart (t = 0.5) and preset changes go through the same path.
- **No new embedded data.** The wasm sits 4,326 B under its 221,500 B ceiling, so nothing precomputed is embedded. Budgets only go down.
- **The live tick is untouched.** `step_seconds` and the `avalanche 32.0` / `avalanche_simd 24.0` ratio ceilings in `site/bench-budget.txt` are out of scope.

## Implementation

### 1. Measure

**File**: `crates/simbiguity-avalanche-wasm/src/tests.rs`

Add `avalanche_boot_phase_breakdown` (ignored; prints per-phase ms per preset) and `avalanche_boot_cost_ratio` (`#[ignore = "same_run_ratio"]`: the new boot divided by `legacy_boot`, default dry preset).

### 2. Warm-then-bake boot

**Files**: `crates/simbiguity-avalanche-wasm/src/scene.rs`, `crates/simbiguity-avalanche-wasm/src/lib.rs`, `site/js/engines/avalanche.js`, `site/demos/avalanche/controller.js`

Add `AvalancheView::warmed(kind, slab, mu, xi, entrainment, warmup_s)` on top of `build_preset_field` + `step_field_and_tracker` + `from_field`, the `avalanche_new_warmed` export, the JS constructor, and the controller change. `site/demos/avalanche/controller.test.js` gains an `it()` case pinning that `rebuild()` makes one constructor call and no `step` call before the first draw.

### 3. Record

Re-run the demo-health load pass and record the new `avalanche` `loadMs` in `site/status/demo-health.json`.

## Reused existing code

- `AvalancheView::with_initial`, `AvalancheView::set_params`, `AvalancheView::step_seconds`, `AvalancheView::fingerprint`, `step_field_and_tracker` (`crates/simbiguity-avalanche-wasm/src/scene.rs`)
- `build_preset_field`, `PresetKind::default_warmup_s` (`crates/simbiguity-avalanche-wasm/src/presets.rs`)
- `avalanche_incremental_visuals_match_full_rebuild`, `force_full_rebuild_visuals`, `encode_fresh_words`, `assert_views_visuals_bit_identical` (`crates/simbiguity-avalanche-wasm/src/tests.rs`)
- `measure_interleaved_ratio`, `check_ratio_budget` (`crates/simbiguity-core/src/timing.rs`)

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `avalanche_warmed_boot_matches_legacy_boot` | 0 | 0 | target | differing fingerprint, frame words, texture bytes, mesh data and readouts; 4 presets × default and shared-hash states, including t = 30 |
| `avalanche_boot_cost_ratio` | ≤ 0.55 | — | target | new boot ÷ legacy boot, native same-run ratio, dry preset |
| `avalanche_load_ms` | ≤ 800 | — | target | demo-health `loadMs` (today 1,555; `wildfire` on the same ground stack: 280) |

## Scenarios to Demonstrate

- The avalanche demo's dry-slab preset at its first picture, identical to today's, with the status page showing its load time under 0.8 s
- A shared link with non-default friction, drag and a 30 s warm-up, opening to the same picture as before
- Restart and a preset switch (dry → berm), each rebuilding in one pass