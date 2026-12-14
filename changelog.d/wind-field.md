---
section: added
---
- `simbiguity-wind` (and the `wind` feature on `simbiguity`): deterministic `#![no_std]` 3D mass-consistent wind field over caller-supplied terrain heightfields, with neutral logarithmic boundary-layer profiles, Wieringa/Stull surface roughness tables, Sherman variational divergence-free projection over hills (`ΔS ≈ 1.6·H/L`), and seeded Kaimal-spectrum frozen turbulence.
- `simbiguity-wind-wasm` and `site/demos/wind/`: interactive 3D valley wind showcase with streamlines, drifting gust patches, swaying meadow grass via `GrassField::step_with`, wind/direction/roughness controls, and a live vertical speed-vs-height profile plot.
