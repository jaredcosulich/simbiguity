---
section: added
---
- **`simbiguity-quakes` & `simbiguity-quakes-wasm`** (`quakes` feature on `simbiguity`): earthquakes from sticking faults — exact analytical `SingleBlock` stick-slip (`T = 2(Fs − Fd)/(k·v)`), 1D velocity-weakening `BurridgeKnopoff` chain, 2D `OfcFault` cellular model (strictly conservative at `α = 0.25` periodic, Gutenberg–Richter SOC power law at `α = 0.20` open), Hanks–Kanamori `moment_magnitude`, Aki MLE `aki_b_value`, analytic P/S `arrival_times`, `epicentre_from_sp` triangulation, Joyner–Boore (1981) `peak_ground_velocity` & `ground_shaking_at`, unified `Fault` facade, and the interactive demo at `site/demos/quakes/`.
