---
title: "perf -- Real rooms everywhere: the box-room demos get furnished, finished rooms from the prop kit"
mode: ui
createdAt: "2026-12-21T21:03:26Z"
prefix: "perf"
order: 12
source: manual
---

## Summary

The Flagship Period Room shows how good an interior can look with the procedural prop kit (`crates/simbiguity-props`): real mouldings, skirting, doors, windows, scanned CC0 surfaces and the shared realistic look. Eight other indoor demos still use bare beige or grey boxes with flat walls and no trim, and read as placeholders: **hands, mechanisms, softbodies, breakage, walk, night, weather and smoothness** (screenshots from 2026-12-21). This plan gives them furnished, finished rooms from the same kit, so every indoor demo looks like a real place. The physics each one teaches stays the same and stays the focus.

## Key Decisions

- **Reuse, don't rebuild.** Each demo gets a room shell from `simbiguity-props` (`room/shell.rs`, `room/door.rs`, `room/window.rs`), dressed with `dress.rs`, `mouldings.rs` and `clutter.rs`. The kit already produces correct dimensions and materials.
- **Keep simulation geometry authoritative.** Colliders, the walk demo's ramps and stairs, and the mechanisms' rigid bodies stay as they are. The kit adds visual surroundings and swaps surfaces onto real materials, with no change to the physics.
- **Bounded cost.** Props are static, so they go into the cached-shadow path and the existing LOD. The health sweep's interaction p95 must not regress past 16.7 ms.
- **Use kit materials only.** Use the materials from `crates/simbiguity-materials`, with no new texture downloads beyond the existing CC0 set.
- **Each demo gets a fitting room, suggested as:**

  | Demo | Room |
  |---|---|
  | hands | a study with a desk |
  | mechanisms | a workshop |
  | softbodies | a gym or playroom |
  | breakage | a kitchen with a tiled floor |
  | walk | a stone courtyard and an interior |
  | night | a bedroom |
  | weather | a sitting room with a window |
  | smoothness | a stairwell hall |

  Final choices are made per demo at build time.

## Implementation

### 1. A room preset API

**File**: `crates/simbiguity-props/src/lib.rs`

Add `RoomPreset` (a new type) that bundles shell dimensions, a material palette and a dressing seed, so a demo picks a room in one call.

### 2. Per-demo adoption

**File**: `site/demos/hands/demo.js`

Repeat for `site/demos/mechanisms/demo.js`, `site/demos/softbodies/demo.js`, `site/demos/breakage/demo.js`, `site/demos/walk/demo.js`, `site/demos/night/demo.js`, `site/demos/weather/demo.js` and `site/demos/smoothness/demo.js`. Each wasm bridge encodes the kit room next to its simulation geometry.

## Reused existing code

- `crates/simbiguity-props/src/room/shell.rs`, `crates/simbiguity-props/src/dress.rs` and `crates/simbiguity-props/src/mouldings.rs`
- `crates/simbiguity-materials` for surfaces
- The Flagship room's use of the kit in `crates/simbiguity-render-wasm/src/flagship.rs`

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `room_preset_is_deterministic` | 0 | 0 | required | same preset and seed give the same mesh hash |
| `room_preset_keeps_collider_bounds` | 0 | 0 | required | no kit geometry intrudes into the simulation's volume |
| `indoor_demo_interaction_frame_ms_p95` | ≤ 16.7 | — | target | from the demo health sweep |
| `indoor_demo_realism_flip` | ≤ 0.08 | — | advisory | per demo, once scored |

## Scenarios to Demonstrate

- Before and after screenshots of all eight demos.
- Hands: lifting a book off a real desk in a finished study.
- Walk: the stair and ramp course inside a stone courtyard.