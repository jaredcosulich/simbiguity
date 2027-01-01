---
title: "A steel piano string's 10th partial rings 32.65 cents sharp as Fletcher's stiff-string formula predicts, and plays at audio rate within 1 cent"
mode: backend
createdAt: "2027-01-01T04:48:22Z"
source: manual
---

## Summary

The waves engine has bending stiffness in its 1D solver (`κ² ∂⁴y/∂x⁴` in `crates/simbiguity-waves/src/line.rs`). `WaveString::harmonic` returns Fletcher's stiff-string partials n·(c/2L)·√(1 + B·n²) with B = π²κ²/(c²L²) (Fletcher, *Normal Vibration Frequencies of a Stiff Piano String*, J. Acoust. Soc. Am. 36, 203 (1964)). That formula is exact for hinged ends, and the solver's odd ghost nodes at fixed ends are hinged. But no test measures a simulated stiff string's partials against that formula. `stiffness_makes_high_harmonics_sharp` (`crates/simbiguity-waves/src/string.rs`) only checks that the *formula* grows with n, and `line_dispersion_tests.rs` measures only the ideal string.

A stiffness as large as a real piano wire cannot even be built. `StringParams::for_audio` picks segments = ⌊L·rate/c⌋, so the Courant number is ≈ 1, and then any real stiffness breaks the stiff-scheme stability limit C² + 4μ² ≤ 1. `waves_string_new` (`crates/simbiguity-waves-wasm/src/lib.rs`) sets the stiffness after `for_audio`, so the line refuses to build.

**The reference string.** This is a plain-steel middle-C wire: d = 1.0 mm, speaking length L = 0.62 m, E = 200 GPa, ρ = 7850 kg/m³, tuned so c/2L = 261.63 Hz. For a solid round wire, κ = (d/4)·√(E/ρ) = **1.261886 m²/s**, c = 324.4212 m/s and **B = 3.88453e-4**. That is in the range Fletcher, Blackham & Stratton (1962) measured for mid-range piano strings. Fletcher's partials are:

- **f₁ = 261.6808 Hz**
- **f₅ = 1314.4866 Hz**, 8.03 cents above 5·f₁
- **f₁₀ = 2666.6313 Hz**, **32.65 cents above 10·f₁**
- **f₁₅ = 4092.3601 Hz**, 72.19 cents above 15·f₁

This plan shows that the solver reproduces Fletcher's partials for this string, and makes the same string playable at audio rate with its first ten partials within 1 cent.

## Investigation

All numbers here were computed while writing this plan from the solver's own closed-form dispersion, f_num = (1/(π·dt))·asin(√(C²sin²θ + 4μ²sin⁴θ)) with θ = nπ/(2N) (`discrete_mode_frequency` in `string.rs`).

- **Fine grid.** With N = 400 segments and dt = 1/(44,100·25), C² + 4μ² = 0.944. The discrete f₁₀ is then 0.445 cents flat of Fletcher, f₁ is 0.004 cents flat, and the inharmonicity f₁₀/(10·f₁) is 0.44 cents short of 32.65. This is the grid where a solver that is correct must land within 1 cent. Each sin(nπx/L) is an exact eigenmode of the hinged stiff scheme, so a pure-mode seed (`seed_pure_mode` in `crates/simbiguity-waves/src/line_dispersion_tests.rs`, extended with the stiffness term in the leapfrog start) rings at one frequency. `measure_mode_omega` in the same file times it.
- **Audio rate today.** At 44.1 kHz with no substeps, the finest grid that satisfies C² + 4μ² ≤ 1 is N = 65 (C² + 4μ² = 0.990). Numerical dispersion there pulls f₁₀ 7.17 cents flat, over a fifth of the whole inharmonicity.
- **Audio rate done right.** Two parts fix this at the cost of today's guitar string. The guitar string is N = 200 with 1 step per sample; this is N = 100 with 2 substeps, 200 node updates per sample either way.
  1. Internal substeps k per audio sample, chosen so that C² + 4μ² ≤ 1.
  2. *Pre-warped* c′ and κ′, solved so that the discrete f₁ and f₁₀ equal Fletcher's exactly. At N = 100 and k = 2: c′ = 324.4204 m/s, κ′ = 1.352987 m²/s and C² + 4μ² = 0.989. The remaining errors are +0.012 cents at n = 2, +0.073 at n = 5 and −1.03 at n = 15.

  Plain refinement reaches 1 cent at f₁₀ only at N = 250 with k = 10, 12.5 times the cost.

## Key Decisions

- **The solver test is `required`.** A stiff-string solver that misses Fletcher's f₁₀ by more than 0.05 % (0.87 cents) on a grid whose own dispersion error is 0.445 cents is computing the wrong physics. The audio-rate rows are `target`.
- **Fine-grid values are compared with the continuum formula, not the discrete one.** The discrete formula is the scheme's own prediction, and matching it proves only self-consistency. The test pins Fletcher. A second row pins the measured frequency against `WaveString::discrete_harmonic`, to separate solver bugs from dispersion.
- **`StringParams::for_audio_stiff(length, wave_speed, stiffness, sample_rate)`** returns segments, substeps and pre-warped speed and stiffness. `for_audio` stays as it is for flexible strings. `WaveString` gains a `substeps` field so that `advance()` still means one audio sample. `harmonic()` keeps reporting the physical (un-warped) Fletcher values.
- **`waves_string_new` uses `for_audio_stiff` when stiffness > 0**, so the browser can build a real piano wire. The waves demo's string panel gains a "piano C4 (steel)" preset beside the 110 Hz guitar string, with a readout of the measured 10th-partial offset in cents.

## Implementation

### 1. Stiff pure-mode measurement tests

**File**: `crates/simbiguity-waves/src/line_dispersion_tests.rs`

Extend `seed_pure_mode` with the −μ²·Δ⁴ term in its zero-velocity previous step. Add the fine-grid stiff-string tests from Acceptance Values. The file is 168 lines, so they fit beside the ideal-string tests.

### 2. Audio-rate stiff strings

**File**: `crates/simbiguity-waves/src/string.rs`

Add `StringParams::for_audio_stiff`, the substep count on `WaveString`, and the two-partial pre-warp solve (a 2×2 Newton iteration on c′ and κ′ against `discrete_mode_frequency`). Unit tests cover the flexible limit (stiffness 0 gives `for_audio`'s grid, k = 1, no warp) and refusal of a non-positive stiffness.

### 3. Browser bridge and demo preset

**Files**: `crates/simbiguity-waves-wasm/src/lib.rs`, `site/demos/waves/components/string-panel.js`

`waves_string_new` routes stiffness > 0 through `for_audio_stiff`. The string panel adds the piano preset, with an `it()` case pinning that the preset builds (a non-zero handle) and shows the cents readout.

### 4. Capability card

**File**: `crates/simbiguity-waves/capabilities/vibrating-strings-and-their-harmonics.toml`

Add Fletcher (1964) and the new tests to `proves`.

## Reused existing code

- `WaveString::harmonic`, `WaveString::discrete_harmonic`, `StringParams::for_audio`, `discrete_mode_frequency` (`crates/simbiguity-waves/src/string.rs`)
- `seed_pure_mode`, `measure_mode_omega` (`crates/simbiguity-waves/src/line_dispersion_tests.rs`)
- `Line::new`, `Line::advance` and the odd ghost-node fixed end (`crates/simbiguity-waves/src/line.rs`)
- `waves_string_new` (`crates/simbiguity-waves-wasm/src/lib.rs`)

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `stiff_string_tenth_partial_matches_fletcher` | 2666.6313 | ±0.05% | required | Hz; steel C4 (κ = 1.261886 m²/s, c = 324.4212 m/s, L = 0.62 m), N = 400, dt = 1/1,102,500 s, pure mode 10, ≥ 20 periods |
| `stiff_string_fundamental_matches_fletcher` | 261.6808 | ±0.01% | target | Hz; same grid, pure mode 1 |
| `stiff_string_inharmonicity_in_cents_matches_fletcher` | 32.65 | ±1.0 | target | cents; 1200·log₂(f₁₀ / 10f₁), fine grid |
| `stiff_string_mode_matches_discrete_dispersion` | 0 | 1e-4 relative | target | measured f₁₀ vs `discrete_harmonic(10)`, the scheme's own prediction |
| `piano_string_at_audio_rate_partials_match_fletcher` | ≤ 1.0 | — | target | cents; max \|error\| over n = 1…10, `for_audio_stiff` at 44.1 kHz, pure modes |
| `for_audio_stiff_costs_no_more_than_the_guitar_string` | ≤ 200 | — | target | node updates per audio sample (segments × substeps) for the steel C4 string |

## Scenarios to Demonstrate

- The waves demo playing the steel C4 piano string, whose 10th partial reads 33 cents sharp of 10 × the fundamental, beside the guitar string's exact harmonics
- The same piano string's spectrum with Fletcher's partials marked, the gap widening with n
- A flexible string (stiffness 0) through `for_audio_stiff`, identical to today's `for_audio` string