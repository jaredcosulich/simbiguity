---
title: "Feature-gate optional render passes in simbiguity-render"
mode: backend
createdAt: "2026-12-11T17:30:00Z"
source: investigation
---

## Summary

From `docs/wasm-size-report.md` (commit `8e8cb475`, `rustc 1.99.0`), every non-render 3D bridge links optional passes from `simbiguity_render::frame::encode` that its scenes never activate — including GI irradiance probes (~19.2–19.5 KB), volumetric clouds, outdoor clipmap/grass/ocean/instance_sets, subsurface scattering (SSS), and optical transmission.

Measured savings when gating unused `probes`, `clouds`, `outdoor`, `sss`, and `transmission` passes out of `frame::encode`:
- `simbiguity_house_wasm.wasm`: `402,366 B` -> `382,570 B` (**-19,796 B**, -4.9%)
- `simbiguity_circuits_view_wasm.wasm`: `465,188 B` -> `446,994 B` (**-18,194 B**, -3.9%)
- `simbiguity_walk_wasm.wasm`: `682,061 B` -> `664,136 B` (**-17,925 B**, -2.6%)
- `simbiguity_fluids_wasm.wasm`: `478,068 B` -> `460,982 B` (**-17,086 B**, -3.6%)
- `simbiguity_physics_wasm.wasm`: `777,605 B` -> `761,553 B` (**-16,052 B**, -2.1%)

## What to do

- Add Cargo features (`probes`, `clouds`, `outdoor`, `sss`, `transmission`, enabled by default for `simbiguity-render-wasm` and native tests) to `crates/simbiguity-render/Cargo.toml`.
- Gate pass dispatch in `crates/simbiguity-render/src/frame.rs` behind those features.
- Opt each 3D bridge (`house`, `circuits-view`, `fluids`, `walk`, `physics`, `waves`, `moisture`, `flocks`, `terrain`, `plants`, `snow`) into only the passes its scenes actually enable.
- Tighten affected limits in `site/pkg-budget.txt` downward to lock in the savings.

## Acceptance Values

| Test | Expected | Tolerance | Level |
|---|---|---|---|
| `house_wasm_render_gate_saved_bytes` | ≤ -18000 | — | required |
| `circuits_view_wasm_render_gate_saved_bytes` | ≤ -16000 | — | required |
