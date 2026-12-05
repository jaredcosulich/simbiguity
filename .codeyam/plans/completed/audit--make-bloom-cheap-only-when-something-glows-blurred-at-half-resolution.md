---
title: "audit -- Bloom only when something glows, and scenario captures that do not depend on frame rate"
mode: ui
createdAt: "2026-12-05T19:46:22Z"
prefix: "audit"
source: codeyam-audit
owns: ["DEPENDENCY_STALE_SCREENSHOTS:cloth", "DEPENDENCY_STALE_SCREENSHOTS:circuit-3d-parallel-working", "DEPENDENCY_STALE_SCREENSHOTS:corrupted-share-link", "DEPENDENCY_STALE_SCREENSHOTS:level-select-with-progress", "DEPENDENCY_STALE_SCREENSHOTS:mid-build-with-live-current-flow", "DEPENDENCY_STALE_SCREENSHOTS:short-circuit-feedback", "DEPENDENCY_STALE_SCREENSHOTS:solved-state-with-explanation-and-share"]
---

## Summary

The bloom pass added in `7b732cb` ("Add bloom effect to 3D circuits") runs on every frame of every 3D demo, at full resolution, with six blur passes. Measured in the **headless capture browser** (software WebGL) on 2026-12-05, the physics demo's default pendulum runs at **45–53 FPS without the blur passes and 13 FPS with them** (4–5 FPS while the capture sweep is also running).

That is why seven scenario screenshots can no longer be captured: `cloth`, `circuit-3d-parallel-working`, and the circuit-puzzles scenarios `corrupted-share-link`, `level-select-with-progress`, `mid-build-with-live-current-flow`, `short-circuit-feedback` and `solved-state-with-explanation-and-share`. They time out after 60 s (each still fails when retried serially), or the capture fires before the falling cloth reaches the frame. The pages render correctly and log no errors; each frame is just too slow in software rendering for the capture to settle. `physics-engine-demo` captures, but only just.

Per `0555731` ("quality is the goal post"), performance budgets target a high-end reference machine and there are no low-end fallbacks, so this plan **does not lower bloom quality**. It removes work that changes nothing on screen, then makes the capture pipeline independent of frame rate, so screenshots stay a regression check however expensive the renderer gets (GI, TAA and shadows are queued next).

## Changes

1. **Bloom only when something glows: Rust decides.** Following the "Rust builds the draw-command buffer; JS only replays it" rule, add a command to `crates/simbiguity-render/src/commands.rs` (and to `decode.rs` and `site/js/webgl2-executor.js`'s decoder) that turns bloom on for a frame. `frame.rs` emits it only when the scene has glow nodes or emissive particles; it already computes this as `!buf.glows.is_empty() || has_particles`. With no command, the executor draws straight to the default framebuffer, as it did before `7b732cb`. The image is identical: an empty emissive buffer blooms to nothing. This is the first of the target/pass commands the HDR plan (`hdr-rendering-with-physical-camera-exposure-filmic-tone-mapping-and-bloom`) introduces.
2. **Stop per-frame uniform lookups.** Cache the blur and composite uniform locations at creation, as `#compile` already does for the scene programs, rather than calling `getUniformLocation` four times a frame.
3. **Captures that do not wait on frame rate.** Scenarios that need simulated time to pass (the falling cloth), or that never go idle (animated charge dots under bloom), should reach their captured state by stepping the deterministic simulation and drawing one frame, not by waiting for real-time frames in a software renderer. Work out with the capture tooling which fits: a scenario-only "advance N steps, then draw" hook, or capturing these scenarios in a hardware-GPU browser. Do not lower render quality for captures.

## Tests (write first)

- `crates/simbiguity-render/src/frame.rs`: a scene with no glow nodes and no particles emits no bloom command; a scene with a bulb emits exactly one.
- `site/js/webgl2-executor.test.js`: with no bloom command, a frame binds no off-screen framebuffer and draws no full-screen pass; with one, the blur and composite run as today.

## Done when

- `codeyam-editor editor recapture-stale` captures all seven scenarios above, and the `circuit-3d-*` bulbs look the same as in the current screenshots.
- The physics demo (nothing glows) is back to 40+ FPS in the headless capture browser: load `/demos/physics/`, read the `FPS:` readout after 12 s.
