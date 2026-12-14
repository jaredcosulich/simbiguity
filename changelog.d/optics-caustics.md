---
section: added
---
- **Pool-floor caustics (`simbiguity-optics`, `simbiguity-optics-wasm`, `simbiguity-waves`).**
  - `simbiguity-optics::caustics`: energy-conserving pool-floor caustic irradiance mapping (`caustic_irradiance`, `caustic_irradiance_grid`, `CausticMap`, `WATER_REFRACTIVE_INDEX`), unpolarised Fresnel transmission (`fresnel_transmittance`), and spherical-cap water lens helpers (`water_lens_heights`, `water_lens_focal_depth`).
  - `simbiguity-waves::Tank::drop_impulse`: smooth circular zero-velocity ripple impulse for interactive drops on the 2D ripple tank.
  - New WebAssembly browser bridge `simbiguity-optics-wasm` (`optics_*` exports, `site/js/engines/optics.js`) and interactive `site/demos/caustics/` pool demo with still pool, gentle ripples, single drop, and water-lens presets plus depth-focus curve.
