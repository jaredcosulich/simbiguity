---
section: changed
---
- **SIMD stencil kernels for the grid simulations (`simbiguity-math::stencil`).** Shared deterministic SIMD Laplacian, diffusion, upwind-advection, gradient and row-map kernels (with `*_scalar` reference twins, `Halo`, `EdgeMode`) now drive morphogenesis, wildfire, lava, glaciers, avalanche, surf, ice, hurricanes, aeolian and life, 1.5–3.5× faster natively and bit-identical to the scalar path; engines gain `step_scalar` / `try_step_scalar` reference steps.
- **Hot crates compiled for speed under real Fat LTO.** The site build now applies Fat LTO to all 52 WASM bridges, and eight hot simulation crates and seven hot bridges build at `opt-level = 3`, shrinking the total scalar WASM size by about 337 KB while the sea step runs about 1.3× faster.
