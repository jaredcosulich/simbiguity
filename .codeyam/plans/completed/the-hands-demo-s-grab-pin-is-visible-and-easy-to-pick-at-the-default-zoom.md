---
title: "The Hands demo's grab pin is visible and easy to pick at the default zoom"
mode: ui
createdAt: "2026-12-26T22:43:51Z"
source: manual
---

## Summary

In the Hands demo, the grab pin is a 6 mm × 10 cm rod drawn at true size, seen from a camera 3.9 m away. At the default zoom it is one or two pixels wide. A learner cannot see it or aim at it, and can only tell what the hand holds from the readout (obs-efb332490080). Picking is ray-exact, so the hard-to-see pin is also hard to hit. This plan makes the pin visible and easy to grab at the default view. The pin is drawn with a highlight marker sized in screen terms, and picking accepts a small screen-space tolerance around movable objects. The physics keeps the pin's true 6 mm radius.

## Investigation

- **Pin geometry:** `PIN_RADIUS = 0.003` and `PIN_HALF = 0.047` (`crates/simbiguity-physics-view/src/hands.rs`, around line 84). The pin is drawn at that size in `crates/simbiguity-physics-view/src/hands/room.rs` (around lines 299–310).
- **Camera:** the default distance is 3.9 m (`hands.rs`, around line 136). With a 45° field of view, the 6 mm pin spans about 1–2 px at typical canvas widths. This is estimated, not measured; confirm it at execution with a capture.
- **Picking:** `pick_movable` (`hands.rs`, around line 208) delegates to `crates/simbiguity-physics/src/hands/pick.rs` (around line 46), which is an exact ray–shape test with no tolerance.
- **Grip marker:** a 0.02 m marker (`room.rs`, around line 313) appears only once something is held.
- **Tests:** `pin_in_keyhole_goes_in` (`crates/simbiguity-physics-view/src/hands/controls.rs`, around line 273), plus the JS tests in `site/demos/hands/`.

## Key Decisions

- **Make it visible, not larger in the physics.** Thickening the pin's collider would change the keyhole puzzle the pin exists for.
- **A screen-sized halo or outline on movable objects at rest.** It covers small objects that a learner can grab, drawn so that it stays at least about 8 px at any zoom. It does not show while an object is held; the grip marker covers that.
- **Picking tolerance in screen space.** Accept a pick within a few pixels of a movable object's silhouette by testing the ray against an inflated proxy, whose radius is set from the pixel tolerance at the object's depth. Pick the nearest such object along the ray. The tolerance applies only to movable objects, so a slightly-off click on the table still hits the table.
- **The default camera stays as it is.** Moving it closer would crop the room that the other tasks use.

## Implementation

### 1. Screen-sized highlight for small movable objects

**File**: `crates/simbiguity-physics-view/src/hands/room.rs`

When drawing each movable object at rest, add an outline or halo mesh whose world size is set from the camera distance, so it subtends a fixed minimum pixel width.

### 2. Tolerant picking

**Files**: `crates/simbiguity-physics-view/src/hands.rs`, `crates/simbiguity-physics/src/hands/pick.rs`

Add a pick-tolerance parameter in radians of view angle. `pick_movable` tests each movable object's ray distance against `radius + depth * tolerance`.

### 3. Tests

**File**: `crates/simbiguity-physics-view/src/hands/controls.rs`

- A pointer-down at the pin's projected centre picks the pin.
- A pointer-down 3 px off the pin still picks it.
- A pointer-down 3 px off a point on the table's top still picks the table.
- Update the demo capture for the default view.

## Reused existing code

- `pick_movable` in `crates/simbiguity-physics-view/src/hands.rs`
- The pick routine in `crates/simbiguity-physics/src/hands/pick.rs`
- The grip-marker drawing in `crates/simbiguity-physics-view/src/hands/room.rs`

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `pointer_three_pixels_off_the_pin_still_picks_it` | 1 | — | required | the pin is the picked body |
| `pin_highlight_spans_at_least_eight_pixels` | ≥ 8 | — | target | at the default camera, 960 px canvas |

## Scenarios to Demonstrate

- Default view: the pin is clearly visible on the table.
- Hover or click near the pin: it is picked.
- The pin held: the grip marker shows and the halo does not.