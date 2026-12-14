---
title: "The walkable house demo within 0.15 of its reference: find and fix what makes it 0.56 wrong"
mode: ui
createdAt: "2026-12-11T19:30:00Z"
source: manual
---

## Summary

`site/realism-floor.txt` records how far each demo's live frame is from its path-traced reference, in mean FLIP error. Lower is closer to physically correct. The walkable house demo, `house` (`simbiguity-house-wasm`, `site/demos/house/`), is far behind every other demo:

| Demo | FLIP floor |
|---|---|
| `house` | **0.56** |
| `materials` | 0.18 |
| `indirect` | 0.18 |
| `walk` | 0.15 |
| `camera` | 0.15 |
| `flagship-room` | 0.10 |
| `shadows` | 0.10 |
| `physics` | 0.10 |
| `circuit-3d` | 0.08 |

The house demo is the closest thing simbiguity has to the House of Ambiguity, which builds its rooms on these same pieces. Whatever makes it 0.56 wrong will make the game look wrong too. The flagship room shows the renderer can reach 0.10.

## Implementation

### 1. Break the error down

**File**: `xtask/src/realism*.rs` (or wherever the scoring lives after the public-FLIP plan)

For the `house` scene, render the live frame and the reference, and attribute the FLIP error:
- **by image region:** a heat map, and the top 10 regions with what they show;
- **by light path:** render the reference with only direct light, only indirect, and without emissive surfaces, and compare each against the matching live pass, to separate direct, shadow, indirect, exposure and material errors;
- **by setting:** exposure, white balance and tone curve differences between live and reference.

Record the breakdown in `docs/realism/house.md` with the images.

### 2. Fix the largest contributors

Fix the causes in the renderer, the scene or the materials, in order of error contributed, until FLIP ≤ 0.15. Physical fixes only:
- no fill lights;
- no hand-tuned exposure;
- no changes to the reference to move it toward the live frame.

If a fix belongs in shared renderer code, check that the other demos' floors stay where they are or improve.

### 3. Ratchet

Lower `house flip` in `site/realism-floor.txt` to the measured value rounded up to the next 0.01. Never raise any other floor.

## Rules

- The reference must have converged first: two seeds within FLIP 0.01, as `flagship_reference_has_converged` does.
- If ≤ 0.15 can't be reached, stop at the best measured value, ratchet to it, and list what remains, with its measured share of the error, as proposed plans.
- `Codeyam-Finalize: deferred` is expected on this commit.

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `house_reference_has_converged` | ≤ 0.01 | — | required | two-seed FLIP of the reference |
| `house_flip_vs_reference` | ≤ 0.15 | — | target | from 0.56; the floor ratchets to the measured value either way |
| `other_floors_not_raised` | 0 | exact | required | floors in `site/realism-floor.txt` that went up |
| `error_breakdown_recorded` | 1 | exact | required | `docs/realism/house.md` attributes the starting error by region, light path and setting |
