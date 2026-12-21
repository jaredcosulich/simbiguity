---
title: "perf -- Indirect light at 60 fps: adopt the flagship GI fixes and governor without losing the red-wall colour bleed"
mode: ui
createdAt: "2026-12-21T21:03:25Z"
prefix: "perf"
order: 7
source: manual
dependsOn: ["perf--flagship-room-never-goes-black-defer-gi-texture-destruction-past-submit-allocate-gi-targets-once-and-redraw-after", "perf--walking-stays-sharp-the-quality-governor-judges-walking-by-walking-frames-steps-one-rung-at-a-time-and-climbs-back"]
---

## Summary

The Indirect Light demo (`site/demos/indirect/`) runs at about **20 fps** (p95 frame interval 50 ms, worst frame 117 ms; measured 2026-12-21, real GPU). Its GI readout shows ReSTIR GI at 33.5 ms per frame. It also logs the same `Destroyed texture "dn-upsample-diff" used in a submit` warning as the Flagship room. It shares the ReSTIR GI engine and the quality governor with the Flagship room, so it needs the same fixes, applied and verified here: no black frames, the governor stepping correctly, and an affordable GI pass. This plan wires those fixes into Indirect and sets its own budgets. Indirect shows bounce light directly (red walls tinting the ceiling), so its realism guard matters more than the Flagship room's.

## Key Decisions

- **Depends on the Flagship fixes; no duplicated engine work.** The black-screen and governor plans change shared code. This plan adopts them in Indirect and fixes anything Indirect-specific: its own loop, its chandelier on/off switch resetting GI history, and its camera presets.
- **Hold 60 fps at the default view** on the reference Mac, keeping ray-traced GI.
- **The red-wall colour bleed must survive** any GI scale or sample reduction. Measure it as the ceiling's red/green ratio against the path-traced reference.

## Implementation

### 1. Adopt the governor and per-pass telemetry

**File**: `site/demos/indirect/demo.js`

Feed frame times to the shared ladder and show the rung and per-pass GI times in `site/demos/indirect/readouts.js`.

### 2. Lighting changes without a history reset

**File**: `site/demos/indirect/controls.js`

Toggling the chandelier invalidates the reservoirs gracefully (shorter history) instead of with a full reset that flashes.

## Reused existing code

- The ReSTIR engine in `site/js/wgpu-restir-gi.js` and `site/js/wgpu-restir-gi-state.js`
- `QualityLadder` in `crates/simbiguity-render-wasm/src/flagship/governor.rs`

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `indirect_frame_ms_p95` | ≤ 16.7 | — | target | real GPU, default view; 50 measured 2026-12-21 |
| `indirect_gpu_validation_errors` | 0 | 0 | target | |
| `indirect_ceiling_colour_bleed_ratio` | ≥ 0.9 | — | target | ceiling red/green ratio vs the reference's |
| `indirect_realism_flip` | ≤ 0.09 | — | target | must not regress past its floor |

## Scenarios to Demonstrate

- Looking around the foyer at 60 fps with the red-wall bleed visible.
- Switching the chandelier off: the bounce light fades smoothly, with no flash or black frame.