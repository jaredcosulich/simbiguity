---
section: added
---
- **Root architecture and soil water uptake (`simbiguity-plants`, `simbiguity-moisture`, `simbiguity-plants-wasm`).**
  - `simbiguity-plants::roots`: ArchiSimple-style root-tip agent model (`RootSystem`, `SoilGrid`, `SoilRetention`, `RootInput`, `RootState`, `RootSnapshot`, `feddes_alpha`) with gravitropism, hydrotropism toward wetter soil gradients, per-order lateral branching and senescence, Feddes water-stress reduction to zero at `−1.5 MPa`, `Simulation`/`Snapshot` support, and species `RootTraits`.
  - `simbiguity-moisture::Sheet::apply_sink`: removes caller-computed per-cell water volumes from a porous Richards grid for two-way plant–soil coupling.
  - Extended `simbiguity-plants-wasm` (`plants_step_roots`, `plants_water_soil`, `plants_set_drought`, `plants_reset_roots`, `plants_soil_dims`, `plants_soil_moisture_*`, `plants_root_segments_*`) and `site/demos/garden/` with an interactive cut-away soil panel, watering can, drought/wilting coupling, and four root scenarios (`root-taproot`, `root-hydrotropism`, `root-drought`, `root-competition`).
