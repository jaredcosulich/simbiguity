---
section: added
---
- **Hurricanes (`simbiguity-hurricanes`, `simbiguity-hurricanes-wasm`, `hurricanes` feature on `simbiguity`, `site/demos/hurricanes/`).** New Layer-3 `#![no_std]` tropical-cyclone engine implementing Coriolis rotation, gradient-wind balance, the Holland (1980) pressure and wind profile, hydrostatic warm core, Emanuel potential intensity (coupled with `simbiguity-weather` in the bridge), Atkinson–Holliday pressure–wind conversion, Kaplan–DeMaria (1995) landfall decay, logarithmic-spiral cloud coverage, and first-order coastal storm surge; generic 2D `CloudLayer::coverage_map` in `simbiguity-render` (`clouds.rs` + `clouds.frag` / `cloud_shadow.frag`); and an interactive 3D showcase over a sunlit ocean with orbital and inside-the-eye stadium views.
