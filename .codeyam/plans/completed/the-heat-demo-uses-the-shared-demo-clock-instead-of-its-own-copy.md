---
title: "The heat demo uses the shared demo clock instead of its own copy"
mode: backend
createdAt: "2026-12-28T11:44:26Z"
source: manual
---

## Summary

The heat demo still keeps its own copy of the frame clock that the reaction-rates and flames demos now share. `site/demos/thermal/state.js` defines `MAX_FRAME`, `frameAdvance` and `preRunSlices` line for line the same as `site/js/demo-clock.js`, and the two follow-ups from the reaction-rates and flames plans both asked for it to be hoisted. A fix to one copy (a tab returning from the background, a NaN frame time) would not reach the other. This plan makes the heat demo import the shared clock, keeps only its own `PRE_RUN_SLICE`, and drops the duplicated tests.

## Investigation

- `site/js/demo-clock.js` exports `MAX_FRAME = 0.1`, `frameAdvance(state, realSeconds)` and `preRunSlices(t, slice)`, covered by `site/js/demo-clock.test.js`. Its header comment already names "heat" as one of its users.
- `site/demos/chemistry/state.js:65` and `site/demos/flames/state.js` both do `export { MAX_FRAME, frameAdvance, preRunSlices } from "../../js/demo-clock.js";`. Their `demo.js` pass the slice explicitly: `preRunSlices(state.t, preRunSlice(state.scene))`.
- `site/demos/thermal/state.js:52-72` has its own `MAX_FRAME`, `frameAdvance`, `PRE_RUN_SLICE = 600`, and a `preRunSlices(t, slice = PRE_RUN_SLICE)` with a default argument the shared one does not have.
- `site/demos/thermal/demo.js:75` calls `preRunSlices(state.t)`, relying on that default.
- `site/demos/thermal/state.test.js` tests `frameAdvance` (lines 35–57) and `preRunSlices` (113–127) a second time.

## Key Decisions

- **Re-export, as chemistry and flames do.** `thermal/state.js` re-exports the three names from `../../js/demo-clock.js`, so `demo.js` and any other importer keeps working unchanged.
- **Keep `PRE_RUN_SLICE` in the heat demo and pass it explicitly.** The slice size is the heat bridge's step cap, which is demo-specific; the shared module rightly has no default. Change `demo.js:75` to `preRunSlices(state.t, PRE_RUN_SLICE)`.
- **Delete the duplicated tests, keep one thermal-specific one.** The generic `frameAdvance` / `preRunSlices` behaviour is tested in `demo-clock.test.js`. Keep a test that the heat demo's pre-run of a linked moment uses 600 s slices (`1500 → [600, 600, 300]`), since that is the heat demo's own contract. Remove the deleted tests from the registry with `codeyam-editor editor reconcile-registry --auto-apply --partition node`.

## Implementation

### 1. Use the shared clock

**File**: `site/demos/thermal/state.js`

Replace the local `MAX_FRAME`, `frameAdvance` and `preRunSlices` with a re-export from `../../js/demo-clock.js`. Keep `PRE_RUN_SLICE`.

### 2. Pass the slice

**File**: `site/demos/thermal/demo.js`

Import `PRE_RUN_SLICE` and call `preRunSlices(state.t, PRE_RUN_SLICE)`.

### 3. Tests

**File**: `site/demos/thermal/state.test.js`

Drop the generic `frameAdvance` / `preRunSlices` cases now covered by `site/js/demo-clock.test.js`; keep or add one that pins the heat demo's 600 s slice.

## Reused existing code

- `frameAdvance`, `preRunSlices`, `MAX_FRAME` from `site/js/demo-clock.js` (glossary entries `frameAdvance`, `preRunSlices` — two each today; one goes)
- The re-export shape in `site/demos/chemistry/state.js`

## Scenarios to Demonstrate

- A linked heat-demo moment (`#…&t=3600`) opens at the same state as before the change.
- Switching tabs away for a minute and back does not jump the heat demo ahead by more than one 0.1 s frame.