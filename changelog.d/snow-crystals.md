---
section: added
---
- `simbiguity-snow::crystal`: hexagonal snow-crystal growth implementing Reiter's (2005) fast receptive/diffusive cellular automaton and the Gravner–Griffeath (2009) mesoscopic diffusion-limited model with bit-exact 60° symmetry (`symmetric_sum6`), Nakaya–Libbrecht temperature/supersaturation mapping (`nakaya_conditions`), multi-layer descent paths (`grow_through`), `Simulation` + `Snapshot` traits, O(1) point queries, and RGBA microscopy rasterization.
- `simbiguity-snow-wasm` and `site/demos/winter/`: 13 `snow_crystal_*` C-ABI exports, `SnowCrystal` JS bridge, interactive "Grow a snowflake" studio with draggable Nakaya–Libbrecht fall-path diagram, and 24 unique falling 3D crystal snowflakes in the winter garden scenes.
