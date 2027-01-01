---
title: "A rope hung from one end swings at Bernoulli's hanging-chain period 1.668 s, with Bessel-zero overtones 2.295 times faster"
mode: backend
createdAt: "2027-01-01T04:48:22Z"
source: manual
---

## Summary

The XPBD rope (`Cloth::rope` in `crates/simbiguity-physics/src/cloth.rs`) is checked only at rest. `hanging_rope_sags_like_a_catenary` pins the static catenary sag and `rope_length_is_preserved_under_load` pins the length (`crates/simbiguity-physics/src/cloth_tests.rs`). Nothing checks how a rope *moves*. A rope hanging from one point and free at the bottom has one of the oldest exact results in mechanics: Daniel Bernoulli's hanging chain (1732). Tension grows linearly with height, and the sideways modes are Bessel functions (Rayleigh, *The Theory of Sound*, vol. 1 §§ 134–135; Goldstein, Poole & Safko, *Classical Mechanics*, 3rd ed., problem 13.6):

```text
u(z, t) = J₀(2ω·√(z/g)) · cos(ωt)     z = height above the free end
J₀(2ω·√(L/g)) = 0   →   ω_n = (j₀,ₙ / 2) · √(g/L)
```

So the overtones are **not** harmonics. For L = 1 m and g = 9.81 m/s², with j₀,₁ = 2.404826, j₀,₂ = 5.520078 and j₀,₃ = 8.653728:

- **Mode 1:** ω₁ = 3.766067 rad/s, **T₁ = 1.668368 s**. A rigid 1 m rod on a pivot swings at 2π√(2L/3g) = 1.637947 s, so a chain is 1.86 % slower than a rod of the same length.
- **Mode 2:** ω₂ = 8.644696 rad/s, **T₂ = 0.726825 s**.
- **Mode 3:** ω₃ = 13.552136 rad/s, **T₃ = 0.463631 s**.
- **Ratio:** T₁/T₂ = j₀,₂/j₀,₁ = **2.295417**, where a string would give exactly 2.

This plan shows that a 64-link XPBD rope, pinned at the top and free at the bottom, swings at these periods.

## Investigation

- **Discretisation gap, computed while writing this plan.** A linearised chain of N equal point masses matches the `Cloth::rope` mass layout: interior particles carry mass m, the free end carries m/2, and the pinned top carries m/2 but does not move. Solving its eigenproblem gives these values at N = 64: T₁ = 1.668488 s (+0.007 % against the continuum), T₂ = 0.727505 s (+0.094 %) and T₃ = 0.465376 s (+0.38 %). At N = 128: T₁ = 1.668398 s, T₂ = 0.726995 s and T₃ = 0.464061 s. So a 64-link rope that solves its dynamics correctly lands well inside ±0.5 % on modes 1 and 2, and inside ±1 % on mode 3. A miss beyond that is solver error (XPBD compliance, iteration count, damping), not discretisation.
- **Building the rope.** `Cloth::rope(start, end, length, segments, mass)` pins both ends and refuses `length < span`. With `start = (0, 2, 0)`, `end = (0, 1, 0)` and `length = 1.0`, the rope is straight and vertical (the "V" depth is zero). Then `Cloth::unpin(segments)` frees the bottom. The links are rigid, with zero compliance. `damping` defaults to `0.0`, and `drag_coefficient` is `0.0`, so there is no air drag.
- **Mode shape.** The initial sideways offset is x_i = A·J₀(j₀,ₙ·√(z_i/L)), with z_i the height of particle i above the free end and A = 5 mm at the bottom (small, so the motion stays linear). Each particle keeps its link length by being placed along the polyline. A short power series for J₀ in the test module is enough for the seed, because the seed only needs to be close to the mode, not exact. A seed that is off excites a little of the other modes, and the measurement reads the dominant period.
- **Measuring.** Record the bottom particle's x every step, at dt = 1/60 with the default 16 substeps, for 8 periods. The period is the mean spacing of linearly interpolated upward zero crossings, as `measure_mode_omega` does in `crates/simbiguity-waves/src/line_dispersion_tests.rs`. For modes 2 and 3, record a particle near the antinode instead of the bottom, or project onto the mode shape.

## Key Decisions

- **Mode-1 period is `required` at ±0.5 %.** A hanging chain that swings at the wrong rate is plainly wrong mechanics, and the discretisation gap is 0.007 %.
- **Mode ratio pins the Bessel structure.** T₁/T₂ = 2.2954, not 2, is what tells a chain from a string. It is `target` at ±0.5 %, because mode 2 sits 0.094 % off at N = 64.
- **Substep independence.** The XPBD rope's claim is that stiffness does not depend on the substep count. The same period at 4 and 16 substeps extends that claim from statics (`stiffness_does_not_change_with_substeps`) to dynamics.
- **Amplitude decay is measured, not assumed.** With zero damping, a position-based solver may still lose energy. The amplitude after 8 periods is pinned as `target` ≥ 0.9 of the start. If it loses more, that is dissipation to report, not a tolerance to widen.
- **No existing expectations change.**

## Implementation

### 1. Reference and seeding helpers

**New file**: `crates/simbiguity-physics/src/cloth_chain_tests.rs`

`cloth_tests.rs` is already 493 lines, so the chain tests get their own sibling, registered next to `mod cloth_tests;` in `crates/simbiguity-physics/src/lib.rs`. It holds the Bessel-zero constants (the same values as `J01` and `J02` in `crates/simbiguity-waves/src/tank_drum_tests.rs`, plus j₀,₃), a small `bessel_j0` series, `hanging_chain(segments, length, mass) -> Cloth` (a vertical rope with its bottom unpinned), `seed_chain_mode(&mut Cloth, n, amplitude)` and `measure_period(&mut Cloth, particle, periods) -> f64`.

### 2. Acceptance tests

**New file**: `crates/simbiguity-physics/src/cloth_chain_tests.rs`

These are the tests in Acceptance Values.

### 3. A hanging-chain cloth scene

**Files**: `crates/simbiguity-physics/src/cloth_scenes.rs`, `site/js/engines/physics.js`, `site/demos/physics/physics.js`

Add `ClothScene::HangingChain` (preset number 4): a 1 m chain hung from a hook and nudged into mode 1. The physics demo shows a readout "period 1.67 s (Bernoulli: 1.668 s)" computed from the last two zero crossings. `CLOTH_SCENES` in `site/js/engines/physics.js` gains `hanging_chain: 4`, with an `it()` case in `site/demos/physics/physics.test.js` pinning that the preset builds a cloth scene.

### 4. Capability card

**File**: `crates/simbiguity-physics/capabilities/cloth-and-rope.toml`

Add Bernoulli's hanging chain to the description, the references and `proves`.

## Reused existing code

- `Cloth::rope`, `Cloth::unpin`, `Cloth::step`, `Cloth::energy`, `Cloth::polyline_length` (`crates/simbiguity-physics/src/cloth.rs`)
- `ClothScene::build`, `ClothScene::from_index` (`crates/simbiguity-physics/src/cloth_scenes.rs`)
- Zero-crossing period measurement, as in `measure_mode_omega` (`crates/simbiguity-waves/src/line_dispersion_tests.rs`)
- `J01`, `J02` (`crates/simbiguity-waves/src/tank_drum_tests.rs`), the same Bessel zeros already used for the ripple-tank drum

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `hanging_chain_first_mode_period_matches_bernoulli` | 1.668368 | ±0.5% | required | s; 1 m, 64 links, 1 kg, top pinned, dt = 1/60, 16 substeps, 5 mm seed, mean of 8 periods |
| `hanging_chain_first_mode_period_matches_bernoulli` | 1.668368 | ±0.05% | target | same run, tight band (discrete chain at N = 64: 1.668488) |
| `hanging_chain_second_mode_period_matches_bessel_zero` | 0.726825 | ±0.5% | target | s; mode-2 seed |
| `hanging_chain_third_mode_period_matches_bessel_zero` | 0.463631 | ±1% | target | s; mode-3 seed (discrete N = 64: 0.465376) |
| `hanging_chain_mode_ratio_is_not_harmonic` | 2.295417 | ±0.5% | target | T₁/T₂ = j₀,₂/j₀,₁; a string would give 2 |
| `hanging_chain_period_does_not_change_with_substeps` | 1.0 | ±0.2% | target | T₁ at 4 substeps ÷ T₁ at 16 |
| `hanging_chain_keeps_its_swing` | ≥ 0.9 | — | target | bottom amplitude after 8 periods ÷ initial, damping 0 |

## Scenarios to Demonstrate

- The physics demo's new hanging-chain preset swinging with a 1.67 s period, with Bernoulli's 1.668 s shown beside it
- The same chain beside a rigid 1 m rod pendulum (1.638 s): the chain falls slowly behind
- The chain seeded in its second mode, with a node 0.81 of the way down (where J₀(j₀,₂·√(z/L)) has its zero, at z/L = (j₀,₁/j₀,₂)² = 0.190 above the free end) and a period 2.30 times shorter than mode 1