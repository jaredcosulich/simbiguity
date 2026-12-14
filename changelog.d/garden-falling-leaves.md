---
section: added
---
- **Falling leaves and spinning seeds (`simbiguity-plants`, `simbiguity-plants-wasm`, `site/demos/garden`).** Added the `#![no_std]` `fall` module to `simbiguity-plants` with the Andersen, Pesavento & Wang (2005) 2.5D quasi-steady falling-plate model (`FallingPlate`, `FallingRegime`), blade-element momentum autorotating maple samaras (`Samara`, `samara_descent_speed`, `MAPLE_SAMARA_CONING_RAD`; Norberg 1973, Azuma & Yasuda 1989), `terminal_velocity_broadside`, `ballistic_dispersal_distance`, and `FallField` (`Simulation`, `Snapshot`, `step_with` wind closure, `pack_instances`, `landed_count_near`), plus `plants_fall_*` WASM exports and the Autumn leaf fall & Maple samaras scenes with a 2D single-leaf drop trajectory panel in the Botanical Garden demo.
