---
section: fixed
---
- **MCML benchmark verification & unbiased Russian roulette (`simbiguity-turbid`).** Fixed MCML §2.7 Russian roulette weight accounting so killed packet weights are no longer double-counted in absorption, tightened `ROULETTE_THRESHOLD` to `1e-10` for `1e-9` energy-budget closure, added `MonteCarloResult::truncated_photons` to surface step-cap truncations, and verified Table 6.1 (van de Hulst 1980) and Table 6.2 (Giovanelli 1955) benchmarks.
