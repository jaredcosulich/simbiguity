---
title: "Neutral drift erodes heterozygosity at exactly 1/2N per generation in the Wright-Fisher engine"
mode: backend
createdAt: "2026-12-30T21:03:21Z"
source: manual
---

## Summary

The evolution demo's Wright–Fisher engine (`Population` in `crates/simbiguity-evolution/src/wright_fisher.rs`) is checked for neutral fixation probability (1/2N), fixation time (≈ 4N), and Kimura's selected fixation. It is not checked for the most basic signature of drift. Expected heterozygosity decays geometrically, **H_t = H_0·(1 − 1/(2N))^t** (Wright 1931, *Evolution in Mendelian populations*, Genetics 16:97; Hartl & Clark, *Principles of Population Genetics*, ch. 3), so variation is lost at rate 1/(2N) per generation. This plan pins that decay curve and its rate, so the demo's "drift erodes variation" panel follows the textbook curve.

## Key Decisions

- **Measure the replicate mean of 2p(1 − p).** Over many independent neutral lines, E[2p_t(1 − p_t)] equals H_0·(1 − 1/(2N))^t exactly under binomial Wright–Fisher sampling, with no small-sample correction, so the expected value is exact and only Monte Carlo noise needs a tolerance.
- **Use N = 50 (2N = 100), p0 = 0.5, and 10,000 lines.** That gives H_0 = 0.5, H_50 = 0.30250 and H_100 = 0.18301. The standard error of the mean is about 0.0015, so ±0.006 is roughly 4σ. The 10,000-line population is already the scale of the `wright_fisher_10000_lines_generation` budget test.
- **The rate comes from a least-squares fit** of ln H_t over t = 0..100 against −ln(1 − 1/2N) = 0.010050 per generation. Fixed and lost lines contribute H = 0 and must stay in the mean, because excluding them is the classic mistake that makes drift look slower.

## Implementation

### 1. Heterozygosity accessor

**File**: `crates/simbiguity-evolution/src/wright_fisher.rs`

Add `Population::mean_heterozygosity()`, the replicate mean of 2p(1 − p) over all lines (absorbed lines included), computed from the same per-line counts `allele_frequency` reads.

### 2. Decay tests

**File**: `crates/simbiguity-evolution/tests/acceptance.rs`

- `neutral_heterozygosity_after_50_generations`: `Population::new(50, 10_000, 50, Fitness::neutral(), Mutation::none(), seed)`, step 50 generations, compare against 0.30250.
- `neutral_heterozygosity_after_100_generations`: against 0.18301.
- `heterozygosity_decay_rate_is_one_over_2n`: fitted per-generation rate against 0.010050.

## Reused existing code

- `Population::new`, `Population::step_generation`, `Population::allele_frequency` from `crates/simbiguity-evolution/src/wright_fisher.rs`
- `Fitness::neutral`, `Mutation::none` from `crates/simbiguity-evolution/src/selection.rs`
- `heterozygote_deficit` in `crates/simbiguity-evolution/src/hardy_weinberg.rs` (naming precedent for the heterozygosity accessor)

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `neutral_heterozygosity_after_50_generations` | 0.30250 | ±0.006 | required | 0.5·0.99^50, N = 50, 10,000 lines |
| `neutral_heterozygosity_after_100_generations` | 0.18301 | ±0.006 | required | 0.5·0.99^100 |
| `heterozygosity_decay_rate_is_one_over_2n` | 0.010050 | ±3% | required | −ln(1 − 1/2N) per generation |

## Scenarios to Demonstrate

- Evolution demo, drift panel, N = 50: the mean heterozygosity curve lies on the dashed H_0(1 − 1/2N)^t line.
- N = 500: the same plot decays ten times more slowly.