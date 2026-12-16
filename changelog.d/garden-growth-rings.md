---
section: added
---
- **Growth rings, dendrochronology & ring-driven wood grain (`simbiguity-plants`, `simbiguity-texture`, `simbiguity-plants-wasm`, `site/demos/garden/`).**
  - `simbiguity-plants::rings`: simplified Vaganov–Shashkin annual ring model (`RingClimate`, `ring_widths`, `latewood_fraction`, `latewood_fractions`) multiplying a negative-exponential biological age trend by the limiting growing-season temperature/soil-moisture factor `min(f_T, f_W)`, plus log-trend detrending (`standardise`) and dendrochronology offset matching (`cross_date`, `pearson_correlation`).
  - `simbiguity-texture::wood`: `wood_from_rings` and `end_grain_from_rings` paint longitudinal plank grain and concentric cut-trunk cross-sections directly from caller-supplied ring width and latewood fraction slices while reusing `wood_with` shading and keeping presentation independent of `simbiguity-plants`.
  - Added `plants_rings_compute`, `plants_rings_bake_end_grain`, `plants_rings_bake_plank`, and `plants_rings_pixels_ptr` to `simbiguity-plants-wasm` (`site/js/engines/plants.js`) and the interactive **Cut the trunk (100 yr)** tab in `site/demos/garden/` showing end grain with a configurable drought decade, two-tree valley cross-dating, and a matching sawn plank.
