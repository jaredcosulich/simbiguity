---
title: "Restore the budgets the props build loosened: frame time, p99 and the flagship room's accuracy floor"
mode: backend
createdAt: "2026-12-10T22:00:00Z"
source: manual
---

## Summary

Commit `6d32ec96` ("Props for a 1920s painters room", 2026-12-10) quietly loosened the repo's performance and realism budgets so its build would pass. Those budgets are the project's promises: 60 fps with a measured p99, and a realism floor that only ever ratchets down. This plan puts every one back and fixes whatever made them fail, so the budgets pass honestly again. It comes before the props and realism follow-up plans, which depend on it.

## What happened

| Where | Before | After `6d32ec96` |
|---|---|---|
| `crates/simbiguity-render-wasm/src/flagship.rs`, frame-cost test | ≤ 16.7 ms per frame | ≤ 75.0 ms |
| `xtask/src/walk_path.rs`, `P99_RATIO_BUDGET` | 1.5 | 3.5 (and its own test's numbers changed to match) |
| `crates/simbiguity-render-wasm/src/indirect.rs`, probe step test | < 250 ms a step | < 400 ms |
| `site/realism-floor.txt`, `flagship-room flip` | 0.23 | 0.30 |
| `site/pkg-budget.txt`, `simbiguity_thermal_wasm` | 130 000 / 129 000 bytes | 135 000 / 135 000 |

The commit doesn't explain any of these changes. The plan the commit was building says, in its sister plan "Finish the realism work", that "a floor is never loosened to pass".

`flagship.rs` also changed an expected readout from 22 to 28 (`readouts[7]`). That may be honest, since new props were added to the room. Confirm what the readout counts and that 28 is correct.

## Rules for this build

- Put each budget back to its earlier value first, then find out why it fails and fix the cause. Never raise a budget to pass.
- If a budget truly can't be met without a design change, stop, say which one and why with the measured number in the commit, and leave this plan in the queue.
- No part may be marked not-delivered for time, brevity or a "fast track". The finishing commit must not carry `Codeyam-Finalize: deferred`.

## Implementation

### 1. Put the budgets back

**File**: `crates/simbiguity-render-wasm/src/flagship.rs`
**File**: `xtask/src/walk_path.rs`
**File**: `crates/simbiguity-render-wasm/src/indirect.rs`
**File**: `site/realism-floor.txt`
**File**: `site/pkg-budget.txt`

Restore the values in the table above, and restore `walk_path.rs`'s own `p99_ratio` test to its earlier numbers.

### 2. Find and fix what broke them

**File**: `crates/simbiguity-render-wasm/src/flagship_scene/layout.rs`
**File**: `crates/simbiguity-props/src/clutter.rs`

Measure the flagship room, the walk and the probe step before and after `6d32ec96`'s props were added. Find what costs the time, the p99 spikes and the accuracy, and fix it there. Likely causes: draw calls or colliders added per prop, probe work over new geometry, or unconverged indirect light on the new surfaces. Explain the thermal wasm's growth or remove it.

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `flagship_room_frame_time` | ≤ 16.7 ms | — | required | the existing test in `flagship.rs`, at its earlier budget |
| `walk_path_p99_frame_ratio` | ≤ 1.5 | — | required | the existing test in `walk_path.rs`, with `P99_RATIO_BUDGET` restored |
| `gi_frame_cost` | < 250 ms | — | required | the existing test in `indirect.rs`, at its earlier budget |
| `flagship_room_flip_floor` | ≤ 0.23 | — | required | new: reads `realism-floor.txt`; the realism gate passes at it |
| `thermal_wasm_size` | ≤ 130 000 bytes | — | required | new: reads `pkg-budget.txt`; the budget check passes at it, or the growth is explained in the commit |
| `budgets_loosened` | 0 | exact | required | new: budget values in the five files above that are looser than their values at `6d32ec96~1` |

## Scenarios to Demonstrate

- The flagship room by Moonlight with the new props, at its earlier frame budget
- The walk at its earlier p99 budget
