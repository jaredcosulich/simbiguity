---
title: "Heat spreads from a hot spot exactly as the heat equation predicts in the shared diffusion stencils"
mode: backend
createdAt: "2026-12-30T02:33:11Z"
source: manual
---

## Summary

The shared grid-diffusion kernels in `simbiguity-math` should spread a single hot cell into exactly the bell curve the heat equation predicts, but today nothing checks that. Their only test compares the SIMD and scalar versions bit for bit and checks that a flat field stays flat, so a stencil that spread heat at the wrong rate, or faster along diagonals than along grid lines, would pass. More than fifteen engines step on these kernels (aeolian, lava, surf, avalanche, ice, morphogenesis, wildfire, hurricanes, life and others), so a wrong rate here would be wrong in all of them. This plan adds analytic heat-kernel checks for `step_diffusion_5pt` and for `laplacian_9pt` stepped with forward Euler. Each check tests the spread rate, the profile shape and the isotropy.

## Key Decisions

- **Test against the discrete identity first, then the continuous kernel.** For the explicit 5-point step `c + k(l + r + u + d − 4c)` on a periodic grid, each step is a lazy random walk. Mass is conserved exactly, and the variance along each axis grows by exactly `2k` cells² per step. That identity is exact, so it is pinned at `1e-9` relative. It catches a wrong coefficient, a missing neighbour or a halo bug. The continuous heat kernel `G(r, t) = M/(4πDt) · exp(−r²/4Dt)` with `D·t = k·N` (cells²) is then compared once `σ ≫ 1` cell. That is the physics claim.
- **Isotropy at equal radius on the lattice.** The cells `(5, 0)` and `(3, 4)` are both 5 cells from the source. The heat kernel gives them the same value. The 5-point stencil has a known `O(h²)` anisotropic error, and the 9-point Mehrstellen stencil cancels its leading anisotropic term. The test measures the relative gap at both pairs and requires the 9-point gap to be clearly smaller. This is the property the ripple tank and the morphogenesis engines rely on.
- **Periodic grid, large enough that the tail never wraps.** For example 129 × 129 with the source at the centre and `σ ≤ 12` cells, so wrapped mass is below `1e-12`. The exact geometry is to be confirmed at execution.
- **No behaviour change.** This plan only adds tests. If a check fails, the kernel is fixed and the expectation is never loosened.

## Implementation

### 1. Heat-kernel test module next to the kernels

**File**: `crates/simbiguity-math/src/stencil/laplacian.rs`

Add tests in the existing `#[cfg(test)] mod tests`, or in a new sibling test file `crates/simbiguity-math/src/stencil/heat_kernel_tests.rs` (new) if the 300-line guidance requires it:

- `diffusion_5pt_variance_grows_by_two_k_per_step`: a unit point source, coefficient `k = 0.2`, `Halo::PERIODIC`, 200 steps. Total mass equals 1 to `1e-12`. The per-axis second moment equals `2·k·N` to `1e-9` relative. The cross moment `⟨xy⟩` is 0.
- `diffusion_5pt_matches_the_gaussian_heat_kernel`: after `N` steps with `σ² = 2kN ≈ 80` cells², the max absolute difference from the continuous kernel, divided by the kernel's peak, is within the tolerance in Acceptance Values.
- `laplacian_9pt_euler_matches_the_gaussian_heat_kernel`: the same check with `u += dt·D·laplacian_9pt(u)`, using a stable `D·dt/h²`.
- `nine_point_is_more_isotropic_than_five_point`: the equal-radius gaps at `(5,0)`/`(3,4)` and `(10,0)`/`(6,8)`.

### 2. Fix whatever a red check exposes

If any check fails, fix the kernel or the halo code in `crates/simbiguity-math/src/stencil/rows.rs` / `laplacian.rs`. Never loosen the tolerance. Bit-for-bit SIMD/scalar parity must stay green.

## Reused existing code

- `step_diffusion_5pt`, `laplacian_9pt`, `laplacian_5pt` in `crates/simbiguity-math/src/stencil/laplacian.rs` (glossary entries: `step_diffusion_5pt`, `laplacian_9pt`)
- `Halo::PERIODIC` from `crates/simbiguity-math/src/stencil.rs`
- The existing invariant test `laplacian_and_diffusion_kernels_match_scalar_and_invariants` stays as it is

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `diffusion_5pt_variance_grows_by_two_k_per_step` | 1.0 | 1e-9 | required | measured / (2·k·N) per-axis variance, k = 0.2, N = 200 |
| `diffusion_5pt_variance_grows_by_two_k_per_step` | 1.0 | 1e-12 | required | total mass after N steps |
| `diffusion_5pt_matches_the_gaussian_heat_kernel` | ≤ 0.01 | — | required | max abs error / kernel peak at σ² ≈ 80 cells² |
| `laplacian_9pt_euler_matches_the_gaussian_heat_kernel` | ≤ 0.01 | — | required | same metric, 9-point stencil |
| `nine_point_is_more_isotropic_than_five_point` | ≤ 0.5 | — | target | 9-pt equal-radius gap / 5-pt gap at r = 5 and r = 10 |

## Scenarios to Demonstrate

- A point source spreading on a periodic 129 × 129 grid, with its variance against `2kN`
- Equal-radius cell pairs `(5,0)`/`(3,4)` compared for both stencils
- A clamp-halo grid, where mass is still conserved (zero-flux Neumann edges)