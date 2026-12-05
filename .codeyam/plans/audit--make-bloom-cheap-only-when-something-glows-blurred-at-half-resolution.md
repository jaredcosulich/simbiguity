---
title: "audit -- Make bloom cheap: only when something glows, blurred at half resolution"
mode: ui
createdAt: "2026-12-05T19:46:22Z"
prefix: "audit"
source: codeyam-audit
owns: ["DEPENDENCY_STALE_SCREENSHOTS:cloth", "DEPENDENCY_STALE_SCREENSHOTS:circuit-3d-parallel-working", "DEPENDENCY_STALE_SCREENSHOTS:corrupted-share-link", "DEPENDENCY_STALE_SCREENSHOTS:level-select-with-progress", "DEPENDENCY_STALE_SCREENSHOTS:mid-build-with-live-current-flow", "DEPENDENCY_STALE_SCREENSHOTS:short-circuit-feedback", "DEPENDENCY_STALE_SCREENSHOTS:solved-state-with-explanation-and-share"]
---

## Summary

The bloom pass added in `7b732cb` ("Add bloom effect to 3D circuits") runs on every frame of every 3D demo, at full resolution, with six blur passes. Measured in the headless capture browser on 2026-12-05, the physics demo's default pendulum runs at **45–53 FPS without the blur passes and 13 FPS with them** (4–5 FPS while the capture sweep is also running). Before bloom, the same page ran at 23–26 FPS under capture load.

That slowdown is why seven scenario screenshots can no longer be captured: `cloth`, `circuit-3d-parallel-working`, and the circuit-puzzles scenarios `corrupted-share-link`, `level-select-with-progress`, `mid-build-with-live-current-flow`, `short-circuit-feedback` and `solved-state-with-explanation-and-share`. They time out after 60 s (each still fails when retried serially), or the capture fires before the falling cloth reaches the frame. The pages themselves render correctly and log no errors; each frame is just too expensive for the capture to settle. `physics-engine-demo` captures, but only just. It is also a real cost for anyone without a fast GPU. The physics demo draws nothing emissive, so it pays for a bloom it never shows.

This plan makes bloom cheap enough that every 3D demo is back at its pre-bloom frame rate, without changing how glowing bulbs look.

## Changes

1. **Bloom only when something glows: Rust decides.** Following the "Rust builds the draw-command buffer; JS only replays it" rule, add a command to `crates/simbiguity-render/src/commands.rs` (and to `decode.rs` and `site/js/webgl2-executor.js`'s decoder) that turns bloom on for a frame. `frame.rs` emits it only when the scene has glow nodes or emissive particles; it already computes this as `!buf.glows.is_empty() || has_particles`. With no command, the executor draws straight to the default framebuffer, as it did before `7b732cb`.
2. **Blur at reduced resolution.** Size the ping-pong textures at half the viewport (a standard bloom technique; the blur is low-frequency, so the loss cannot be seen), set the viewport for the blur passes and restore it for the composite. Cut the passes from 6 to the fewest that keep the bulb glow looking the same in the `circuit-3d-*` screenshots.
3. **Stop per-frame uniform lookups.** Cache the blur and composite uniform locations at creation, as `#compile` already does for the scene programs, rather than calling `getUniformLocation` four times a frame.

This is compatible with the queued HDR plan (`hdr-rendering-with-physical-camera-exposure-filmic-tone-mapping-and-bloom`), which later replaces the blur with a downsample/upsample chain driven by Rust commands. Step 1 is the first such command.

## Tests (write first)

- `crates/simbiguity-render/src/frame.rs`: a scene with no glow nodes and no particles emits no bloom command; a scene with a bulb emits exactly one.
- `site/js/webgl2-executor.test.js`: with no bloom command, a frame binds no off-screen framebuffer and draws no full-screen pass; with one, the blur runs at half the viewport size and the composite at full size.

## Done when

- The physics demo runs at 40+ FPS in the headless capture browser (the probe in this plan's audit report: load `/demos/physics/`, read the `FPS:` readout after 12 s).
- `codeyam-editor editor recapture-stale` captures all seven scenarios above, and the `circuit-3d-*` bulbs still visibly glow.