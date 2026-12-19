---
section: changed
---
- **Faster solvers (`simbiguity-math`, `simbiguity-thermal`, `simbiguity-morphogenesis`, `simbiguity-life`, `simbiguity-terrain`, `simbiguity-wind`, `simbiguity-lightning`, `simbiguity-fluids`).** Thermal networks factor once with cached sparse LU and refactor numerically; morphogenesis, life and hillslope diffusion use implicit ADI (≥3× faster reaction–diffusion steps at matched accuracy); wind and lightning use multigrid-preconditioned CG; and the SIMD preconditioned CG moves to `simbiguity_math::cg` (`conjugate_gradient`, `conjugate_gradient_with_scratch`, `CgScratch`, still re-exported from `simbiguity_fluids::poisson`). A 1000-rung circuit ladder solves in under 10 ms with the default solver.
