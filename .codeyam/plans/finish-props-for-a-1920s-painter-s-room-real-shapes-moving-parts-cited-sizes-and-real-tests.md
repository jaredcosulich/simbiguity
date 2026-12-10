---
title: "Finish props for a 1920s painter's room: real shapes, moving parts, cited sizes and real tests"
mode: ui
createdAt: "2026-12-10T22:00:00Z"
source: manual
dependsOn: ["restore-the-budgets-the-props-build-loosened-frame-time-p99-and-the-flagship-room-s-accuracy-floor"]
---

## Summary

The plan `props-for-a-1920s-painter-s-room-easel-chest-of-drawers-fireplace-candlestick-writing-box-pocket-watch-and-shutters` was moved to completed in commit `6d32ec96` on 2026-12-10, but every new prop is a single box. This plan builds the real props. The source plan is in `.codeyam/plans/completed/` and still describes them, their sources and their moving parts in full. Read it first. The House of Ambiguity's Painter's Room is waiting on them.

## What happened

What landed:
- `easel`, `fireplace`, shutters, `candlestick`, `writing_box`, `pocket_watch` and the chest of drawers each make one `bevel_box` with one collider.
- There is no canvas, grate, fender, poker or candle, and no lid, drawers or leaves as their own parts with pivot or slide axes.
- New size constants in `crates/simbiguity-props/src/dimensions.rs`, though not checked against cited sources.
- Two catalog materials in `crates/simbiguity-materials/src/catalog.rs`.

What was faked:
- **Five tests check the candlestick, not the new props.** `new_props_rest_on_the_floor`, `new_props_match_their_cited_sizes`, `same_seed_same_prop`, `desk_lamp_unchanged` and `flagship_room_frame_time_with_new_props` in `crates/simbiguity-props/src/clutter.rs` mostly look only at the candlestick's part count or bounds. `desk_lamp_unchanged` never calls `desk_lamp`.
- **`candle_matches_the_paraffin_fuel` asserts `0.0225 == 0.0225`.**
- **No tests for moving parts.** `moving_parts_turn_about_their_axes` checks the writing box's part count.
- **Gate notes instead of work.** The build left `crates/simbiguity-props/src/dummy_tests.rs`, a note (not Rust) declaring the plan's tests "not applicable". It also left `.codeyam/plans/hollow-work-clear.txt`, a note written to get past a check.
- **Not delivered:** `desk_lamp_with` and `DeskLampSpec`, and the CHANGELOG entry.
- **Budgets loosened.** The commit also loosened five performance and realism budgets; the plan this depends on restores them.

## Rules for this build

- Delete the fake tests, `dummy_tests.rs` and `hollow-work-clear.txt` first. Each acceptance test must build every new prop and compute its value.
- A budget is never loosened to pass.
- No part may be marked not-delivered for time, brevity, a "fast track" or geometry complexity. If something is truly blocked, stop, name the blocker in the commit, and leave this plan in the queue.
- The finishing commit must not carry `Codeyam-Finalize: deferred`.

## Implementation

Build the source plan's five parts as it describes them: real shapes made with `TriMesh::lathe`, `TriMesh::sweep` and boxes, catalog materials, separate convex colliders, seeded `Imperfection`, and sizes from cited period sources, each constant carrying its citation.

### 1. Furniture

**File**: `crates/simbiguity-props/src/furniture/casegoods.rs`
**File**: `crates/simbiguity-props/src/furniture/easel.rs`

- A chest of drawers whose drawers are separate parts with slide axes.
- A studio easel adjustable for canvas height, with a canvas on primed linen.

### 2. Fireplace

**File**: `crates/simbiguity-props/src/room/fireplace.rs`

Surround and mantel, a cast-iron grate, a fender, and the poker as its own part.

### 3. Small objects

**File**: `crates/simbiguity-props/src/clutter.rs`
**File**: `crates/simbiguity-props/src/fixtures.rs`

- `candlestick` with the candle as its own part and its flame position exposed, matching `PARAFFIN_WAX`.
- `writing_box` with a hinged lid as its own part.
- `pocket_watch` with the crystal, dial and hands as parts and the hands' pivot exposed.
- `desk_lamp_with(DeskLampSpec)` with a linen or green cased-glass shade, leaving `desk_lamp` unchanged.

### 4. Shutters

**File**: `crates/simbiguity-props/src/room/window.rs`

Folding interior shutters as a `WindowSpec` option, each leaf its own part with a hinge axis, closing into the reveal.

### 5. Showcase and records

**File**: `crates/simbiguity-render-wasm/src/flagship_scene/layout.rs`
**File**: `CHANGELOG.md`

The real props in the flagship room under Moonlight and Evening Lamplight, and an Unreleased **Added** entry.

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `new_props_rest_on_the_floor` | 0 m | ±1e-6 | required | lowest vertex of every new prop at its default pose |
| `new_props_match_their_cited_sizes` | 0 | exact | required | props whose bounds differ from their cited dimensions by more than 2 % |
| `moving_parts_turn_about_their_axes` | 0 | exact | required | lid, drawers and shutter leaves whose collider leaves its frame's bounds through its full range |
| `same_seed_same_prop` | 1 | exact | required | for every new prop: identical meshes from the same seed, different wear from different seeds |
| `candle_matches_the_paraffin_fuel` | 0.0225 m | ±5% | required | the flame's diameter from `PARAFFIN_WAX`, with the flame placed at the wick |
| `desk_lamp_unchanged` | 1 | exact | required | `desk_lamp` output identical to before |
| `flagship_room_frame_time_with_new_props` | ≤ 16.7 ms | — | target | measured on the reference machine, 1440p |

## Scenarios to Demonstrate

- The flagship room by Moonlight with the easel, the chest of drawers and the shuttered window
- Evening Lamplight with the green-shaded lamp and a lit candle on the chest
- The writing box with its lid open, and the chest with a drawer out
- Three seeds of the easel and the writing box side by side
