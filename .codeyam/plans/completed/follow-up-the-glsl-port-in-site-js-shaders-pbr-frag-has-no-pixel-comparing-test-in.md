---
title: "Follow up: The GLSL port in site/js/shaders/pbr.frag has no pixel-comparing test in…"
mode: ui
createdAt: "2026-12-31T00:02:14Z"
source: proposed-plan
---

## Summary

The cycle that built plan `physically-based-materials-and-lights-in-real-units` closed with this follow-up open on a file it changed:

> The GLSL port in site/js/shaders/pbr.frag has no pixel-comparing test in xtask/src/screenshot_tests.rs; it is checked only by the captured materials and circuit-3d scenarios, while brdf.rs carries the numeric proofs.

Re-read the completed plan and the current code before planning: the rest of that plan has shipped.