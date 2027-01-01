---
title: "perf -- The moisture demo opens in under 0.8 s instead of 1.555 s by cutting its measured top boot phase, with the same first picture"
mode: backend
createdAt: "2027-01-01T16:56:31Z"
prefix: "perf"
source: manual
---

## Summary

The "Water that soaks in" moisture demo takes **1,555 ms** to its first picture in `site/status/demo-health.json` (`"slug": "moisture"`, `"loadMs": 1555`). It was the same 1,555 ms in the v0.6.0 and v0.3.0 release runs (`site/status/history/v0.6.0.jsonl`, `"d":"moisture","l":1555`). Set aside the demos that already have an open-time plan queued or done (air, house, clouds, breakage, wind, lava, surf, dunes, aurora, avalanche). Of what is left, only `flagship-room` is slower, and moisture ties with `circuit-3d`, `physics` and `weather` at 1,555 ms.

Unlike those demos, **the simulation is not the suspect**:

- The default scene (`cloth`, `stateFromHash` in `site/demos/moisture/state.js`) builds one 37 × 37 `Sheet` (`GRID_SIZE = 37`, `crates/simbiguity-moisture-wasm/src/presets.rs`) with a single `drip_solute`.
- The default `t` is 0, so `warmUpSimulation` does not run.
- `MoistureView::new` (`crates/simbiguity-moisture-wasm/src/scene.rs`) adds a cuboid desk and a quad, two point lights and `Look::realistic`, then one `rebake_textures` over two 37 × 37 RGBA textures.
- `catalog_material` (`crates/simbiguity-render/src/catalog_material.rs`) only fills PBR fields and generates no texture.

So the 1.5 s is page-side. `main()` in `site/demos/moisture/demo.js` does its work strictly in series:

1. `await loadMoisture(…)`: fetch and instantiate `simbiguity_moisture_wasm.wasm`. At **304,107 B** it is the largest grid-sim wasm (`docs/wasm-size-report.md`, against `wildfire` at 178,785 B, which opens in 280 ms).
2. `await pickExecutor(canvas, …)`: WebGPU adapter, device, executor creation, or the WebGL2 fallback (`site/js/renderer-select.js`).
3. `rebuild()`: `moisture.scene`, `uploadMesh` ×2, `uploadTextures`, `sim.readouts`, then the first `draw`. The first `draw` compiles or creates every shader and pipeline that the walnut, cotton and wet-sheet materials need.
4. `document.body.dataset.ready = "true"`.

This plan measures those phases and cuts the top one, so the demo opens in **under 800 ms** with the same first picture bit for bit.

## Investigation

- **Measure before changing.** Use the boot phase timer the clouds plan introduced, `createBootTimer` in `site/demos/clouds/startup.js`. If a second demo needs it, move it to a shared module under `site/js/`, because that is the point where the duplication is real. Add marks around the wasm load, `pickExecutor`, `moisture.scene`, the mesh and texture uploads, and the first `draw` (split into encode and `exec.execute`). Record the split from a demo-health run in the plan journal. The fix goes where the time is.
- **Candidate cuts, each kept only if it moves its measured phase:**
  - **Overlap the two awaits.** `loadMoisture` and `pickExecutor` do not depend on each other. Starting both and awaiting them together hides the shorter one. The first picture cannot change, because neither reads the other's output.
  - **Pre-warm the first frame's pipelines.** If the first `draw` dominates, pre-warm exactly the programs and pipelines the default scene uses while the wasm is still loading. That is the clouds demo's fix (`cloudsPrewarmKeys`, `cloudsExecutorOptions`, `scheduleDeferredPrewarm` in `site/demos/clouds/startup.js`, and `prewarmProgram` in `site/js/renderer-select.js`). Pipelines that only other scenes need are deferred until after ready.
  - **Wasm size.** If fetch plus compile dominates, use `docs/wasm-size-report.md` to find what the 250,349 B of code and 51,343 B of data are. The moisture crate links the `simbiguity-materials` catalog and the renderer. A smaller module is the fix only if it keeps the same first frame. The size ceiling (305,000 B) may only go down.
- **Reference points.** `wildfire` (280 ms) and `rivers` (685 ms) use the same `pickExecutor` and `Look::realistic` path, so a 37 × 37 desk scene has no inherent reason to be slower than either.
- **Harness.** The browser number comes from `scripts/browser-bench/demo-health.js`, which measures from navigation to `document.body.dataset.ready === "true"`.

## Key Decisions

- **Same first picture, bit for bit.**
  - For all four scenes (paper, cloth, glass, plaster), the first encoded command buffer (`sim.frame(w, h)`) and the texture bytes at ready must equal today's. Add a native golden test over `MoistureView::new` → `encode`, plus `MoistureView::fingerprint`.
  - A browser-side check compares the uploaded texture bytes and the `frame` command words at ready, before and after.
- **The ready signal does not move.** `document.body.dataset.ready` is still set only after a real first `draw` of the real scene. Setting it earlier, or drawing a placeholder first, would only fake the number.
- **The live step is not budgeted here.** The `moisture 3.0` / `moisture_simd 3.0` ceilings in `site/bench-budget.txt`, and the completed per-step plan (`perf--the-moisture-sheet-advances-in-under-2-ms-so-stains-spread-smoothly-every-frame`), are unchanged.

## Implementation

### 1. Measure

**Files**: `site/demos/moisture/demo.js`, `site/demos/clouds/startup.js` (or a shared `site/js/` module if the timer is moved)

Add the boot marks. Add `moisture_boot_phase_breakdown` as an ignored native test in `crates/simbiguity-moisture-wasm/src/perf_tests.rs`, timing `MoistureView::new` and the first `encode` for each scene, so the wasm share is known on its own.

### 2. Cut the top phase

**Files**: `site/demos/moisture/demo.js`, plus whichever the breakdown names (`site/js/renderer-select.js`, `site/js/engines/moisture.js`, or `crates/simbiguity-moisture-wasm/src/`)

Apply the candidate the breakdown points to. Add a `site/demos/moisture/` node test that the boot still sets `ready` only after the first `draw`.

### 3. Record

Re-run the demo-health load pass and record the new `moisture` `loadMs` in `site/status/demo-health.json`.

## Reused existing code

- `MoistureView::new`, `MoistureView::encode`, `MoistureView::fingerprint` (`crates/simbiguity-moisture-wasm/src/scene.rs`)
- `build_preset` (`crates/simbiguity-moisture-wasm/src/presets.rs`), `rebake_panels` (`crates/simbiguity-moisture-wasm/src/bake.rs`)
- `determinism_golden_matches` (`crates/simbiguity-moisture-wasm/src/determinism.rs`)
- `createBootTimer`, `cloudsPrewarmKeys`, `scheduleDeferredPrewarm` (`site/demos/clouds/startup.js`), `pickExecutor`, `prewarmProgram` (`site/js/renderer-select.js`)

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `moisture_first_frame_matches_golden` | 0 | 0 differing words | target | first `encode` command buffer plus texture bytes, 4 scenes, against the pre-change golden |
| `moisture_ready_only_after_first_draw` | 0 | 0 | target | boots, across the 4 scenes, that set the ready flag before a real draw of the real scene |
| `moisture_load_ms` | ≤ 800 | — | target | demo-health `loadMs` (today 1,555; `wildfire` on the same executor path: 280) |
| `moisture_wasm_bytes` | ≤ 304,107 | — | advisory | must not grow; ceiling 305,000 B in `docs/wasm-size-report.md` |
| `moisture_interaction_p95_ms` | ≤ 23 | — | advisory | demo-health orbit p95 must not regress from today's 23 ms |

## Scenarios to Demonstrate

- Opening the moisture demo cold on the tea stain in cotton, identical to today's first picture, with the phase marks in the performance panel and the status page showing its load under 0.8 s
- The paper, glass and plaster scenes opening to the same first picture as before