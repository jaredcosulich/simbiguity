---
title: "The double pendulum shows chaos: two twins nudged across the rod, and a readout that is not NaN"
mode: ui
createdAt: "2026-12-27T11:05:49Z"
source: manual
---

## Summary

The Physics page's "Double pendulum" preset is meant to show chaos: two pendulums that start a billionth of a metre apart and end up swinging completely differently. It does not show that, for two reasons. First, the world holds only **one** pendulum, while the readout code reads the second pendulum's bobs from particles that do not exist. So the panel shows "Chaos Angle Diff (log10 rad): NaN". Second, the nudge is applied along the rod, and the rod constraint simply removes it. Even two separately built pendulums (the skipped integration test does this) stay within 1.2e-9 rad of each other after 20 s, so the divergence that should be the lesson never appears in a sitting. This plan builds two pendulums in one world, the second drawn as a faint twin, nudges the twin perpendicular to its rod, and makes the readout a real, growing number.

## Investigation

- `crates/simbiguity-physics-wasm/src/presets.rs`, `create_double_pendulum`: adds three particles (pivot at (0,5,0), bobs at (2,5,0) and (4 + offset, 5, 0)) and two 2 m rods. The `offset` moves the tip **along x, which is the rod's direction**, so the rod-length constraint projects most of it away.
- `site/demos/physics/loop.js`, `computeDoublePendulumLogDiff`: reads `pos[3..7]` for pendulum 1 and `pos[12..16]` for "the two double pendulums' lower bobs". `World.positions()` in `site/js/engines/physics.js` returns `particleCount * 3` = 9 numbers, so `pos[12]` and `pos[13]` are `undefined`, `Math.atan2` returns `NaN`, and `log10(NaN).toFixed(2)` is `"NaN"`. `site/demos/physics/components/readouts.js` (`updateChaosAngle`) prints it.
- `site/demos/physics/physics.test.js` covers `computeDoublePendulumLogDiff` with an 18-number synthetic array (six particles), so the unit test passes against a world shape the preset never builds.
- `site/integration/physics.test.js`: the `test.skip('Double pendulum, offset 0 vs 1e-9 …')` records "observed 1.2177830965853786e-9 at 20s, 0.0036522601187138903 at 40s". Two separate worlds barely diverge, which confirms the along-rod nudge is mostly absorbed.

## Key Decisions

- **Two pendulums in one world, one session.** The preset builds pendulum A and twin B from the same pivot, with no rods or contacts between them. The view draws B in a lighter, translucent material, so the eye sees two swings separating. Pendulums sharing one world must not collide with each other. Confirm that particles without colliders do not interact; if they do, offset B's pivot slightly in z.
- **Nudge the angle, not the radius.** `offset` becomes an angle in radians applied to B's lower rod, which moves the tip perpendicular to the rod. 1e-9 rad is the default, as now.
- **Release from a high-energy pose.** Both rods horizontal is a fine chaotic start once the nudge is perpendicular. Verify at execution that the separation passes 0.1 rad within about 30 s at the demo's 240 Hz step. If it does not, raise the release angle rather than enlarging the nudge.
- **The readout uses the real particle indices** (A's bobs 1 and 2, B's bobs 4 and 5). The unit test gets a fixture built from the preset's actual particle count, not a hand-made 18-number array.

## Implementation

### 1. Two pendulums, perpendicular nudge

**File**: `crates/simbiguity-physics-wasm/src/presets.rs`

`create_double_pendulum(offset)` builds A as now and B with its tip rotated by `offset` radians about its middle bob. Update the doc comment on `physics_new_double_pendulum` so "offset" is described as an angle.

### 2. The twin is visible

**File**: `crates/simbiguity-physics-wasm/src/presets.rs`

Give B's bobs and rods a distinct, lighter material through the session's `PhysicsView`, using whatever per-body material hook the other presets use. If none exists, add one to `simbiguity-physics-view`.

### 3. A readout that is a number

**File**: `site/demos/physics/loop.js`

`computeDoublePendulumLogDiff` reads the indices the preset now builds. When `positions()` is too short, it returns `null` (so the readout hides) instead of `"NaN"`.

### 4. Un-skip the divergence test

**File**: `site/integration/physics.test.js`

Replace the skipped two-world test with one that runs the single preset and asserts the separation grows, using the values below.

## Reused existing code

- `World.doublePendulum` in `site/js/engines/physics.js` and `createDemoWorld` in `site/demos/physics/physics.js`: unchanged call path
- `updateChaosAngle` in `site/demos/physics/components/readouts.js`: already hides on `null`

## Reproduction Test

The double-pendulum preset builds one pendulum, so the chaos readout computes from missing particles and reads NaN.

**Target**: `crates/simbiguity-physics-wasm/src/lib.rs` (its `#[cfg(test)]` module) — run with `codeyam-editor editor refresh-tests --test double_pendulum_preset_holds_two_pendulums`.

```rust
/// The chaos preset needs two pendulums for the page to compare: six
/// particles (two pivots and four bobs), not the three it builds today.
#[test]
fn double_pendulum_preset_holds_two_pendulums() {
    let s = create_double_pendulum(1e-9).expect("double pendulum builds");
    assert_eq!(s.world().particles.len(), 6);
}
```

Status: PROPOSED — confirm red at execution. Expected failure: `left: 3, right: 6`. Use whatever accessor `Session` exposes for its world; the existing `double_pendulum_camera_frames_the_whole_reach` test in the same module shows how a session is inspected.

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `double_pendulum_preset_holds_two_pendulums` | 6 | — | required | particles in the preset |
| `double_pendulum_twins_diverge` | ≥ 0.1 | — | target | lower-rod angle separation (rad) within 30 s at dt = 1/240, nudge 1e-9 rad |
| `double_pendulum_twins_agree_at_first` | ≤ 1e-6 | — | target | separation (rad) after 1 s |

## Scenarios to Demonstrate

- The double pendulum just released: the two swings overlap and the readout is around −9
- The same preset after about 30 s: the twin swings visibly differently and the readout is near 0
- Another preset (a single pendulum): the chaos readout is hidden