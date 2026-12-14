---
title: "Cut repeated generic code in WASM builds"
mode: backend
createdAt: "2026-12-11T17:30:00Z"
source: investigation
---

## Summary

From `docs/wasm-size-report.md` (commit `8e8cb475`, `rustc 1.99.0`), `simbiguity_render::frame::encode<C: Camera>` is monomorphized twice (`OrbitCamera` and `FirstPersonCamera`, 10,628 B each) in every bridge that uses both cameras, and `core::slice::sort::stable` is instantiated 11 times in `simbiguity_physics_wasm.wasm` (~30,816 B of extra duplicated code).

Measured savings from unpacking `(camera_vp, eye, fov_y)` in `frame::encode` and delegating to a single non-generic `encode_inner`:
- `simbiguity_house_wasm.wasm`: `402,366 B` -> `390,157 B` (**-12,209 B**, -3.0%)
- `simbiguity_render_wasm.wasm`: `923,757 B` -> `911,590 B` (**-12,167 B**, -1.3%)
- `simbiguity_circuits_view_wasm.wasm`: `465,188 B` -> `463,453 B` (**-1,735 B**, -0.4%)
- `simbiguity_walk_wasm.wasm`: `682,061 B` -> `680,359 B` (**-1,702 B**, -0.2%)
- `simbiguity_fluids_wasm.wasm`: `478,068 B` -> `477,771 B` (**-297 B**, -0.1%)

## What to do

- Refactor `crates/simbiguity-render/src/frame.rs` so `encode<C: Camera>` packs a small `CameraFrame { view_proj, eye, fov_y }` struct and calls non-generic `encode_inner` (passing by reference avoids the +547 B wrapper overhead seen on single-camera `simbiguity_physics_wasm.wasm`).
- Audit the 11 `core::slice::sort::stable` instantiations in `simbiguity-physics` and switch small/internal sorts to `sort_unstable_by` or a shared key-sort helper where stability is not required.
- Tighten `site/pkg-budget.txt` limits downward to lock in the savings.

## Acceptance Values

| Test | Expected | Tolerance | Level |
|---|---|---|---|
| `render_wasm_size_reduced` | <= -12000 B | — | required |
| `house_wasm_size_reduced` | <= -12000 B | — | required |
