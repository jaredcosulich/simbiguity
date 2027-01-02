---
title: "A pure tone's Welch peak is exactly (A²/2)/ENBW: 1/3 under Hann (ENBW 1.5), 1.362826 Hamming, 1.726757 Blackman, and a half-bin tone reads 0.720506 of the Hann peak"
mode: backend
createdAt: "2027-01-02T06:50:07Z"
source: manual
---

## Summary

The Welch spectral estimator (`crates/simbiguity-signals/src/spectrum.rs`) is checked for Parseval (`welch_power_matches_parseval`: total power equals the mean square) and for windows, band power and errors in general (`spectrum_windows_band_power_and_errors`, both in `crates/simbiguity-signals/src/tests.rs`). Parseval only checks the **sum** over all bins. Nothing checks **how a pure tone's power is shared between bins**, which is what every peak readout and every band-power number in the EEG demos depends on. A window normalised by Σw instead of Σw², a one-sided doubling applied to the wrong bins, a symmetric (N − 1) window where a periodic one is documented, or a Hamming coefficient typo would all keep Parseval green while changing every peak height.

For a periodic window w of length N the answers are exact:

- a tone at an exact bin centre puts **(A²/2) / ENBW** into its peak bin (times Δf), where the equivalent noise bandwidth is **ENBW = N·Σw² / (Σw)²** bins
- for the documented periodic windows that is exactly **1** (rectangular), **1.5** (Hann), **(0.54² + 0.46²/2)/0.54² = 1.362826** (Hamming) and **(0.42² + 0.25²/2 + 0.08²/2)/0.42² = 1.726757** (Blackman)
- Hann leaks exactly **A²/12** into each neighbouring bin, so the three bins hold **A²/2** together
- a tone exactly half-way between two bins reads, in each of them, **0.720506** of the on-bin Hann peak (the −1.4236 dB Hann scalloping loss, (sinc(½)/(1 − ¼))²)

## Investigation

- **Values** come from a scratch python3 check that re-implemented `welch_psd_with_window` exactly (periodic weights, 50% overlap, scale 1/(segments·rate·Σw²), interior bins doubled) and fed it a unit cosine at bin 100 of N = 1024 with rate 1024 Hz and 8192 samples. Measured ENBW: 1.0000000000000002, 1.5000000000000009, 1.362825788751715, 1.7267573696145133 for the four windows; Hann peak·Δf 0.33333333333333315 and neighbours 0.0833333333333327 / 0.0833333333333338; half-bin Hann tone 0.72050620 in both bins for two starting phases (exact discrete value 0.7205061948).
- **Why bin-centred tones are exact.** A tone at an integer bin is periodic in every segment; with 50% overlap each segment sees the same tone up to a phase, so |X[k]| is identical and the average is exact to rounding.
- **The API reaches it.** `welch_psd_with_window(samples, rate_hz, segment_len, overlap, Window::…)` and `window_weights` are public; `Psd::{power, df_hz}` carry the result.
- **Not already covered.** No test in `crates/simbiguity-signals` and no plan under `.codeyam/plans/` or `.codeyam/plans/completed/` pins an ENBW, a per-bin tone power, a leakage ratio or a scalloping loss. The only other signals plan this round is the Butterworth bilinear-transform one.

## Key Decisions

- **The window formulas are the target.** Expected values are computed in the test from N·Σw²/(Σw)² written out per window and from the sinc closed form, not read back from `window_weights`.
- **Exact rows are tight.** 1e-9 relative is honest for the bin-centred rows; the half-bin row gets 1e-6 because the negative-frequency image adds ~1e-8.
- **Fix the estimator, not the tolerance.** If a required row misses, check the scale factor and the one-sided doubling in `welch_psd_with_window`, and the coefficients in `window_weights`.

## Implementation

### 1. Acceptance tests

**File**: `crates/simbiguity-signals/src/spectrum_tone_tests.rs` (new; `#[cfg(test)] mod spectrum_tone_tests;` in `lib.rs`)

Helper `tone_psd(window, bin_offset) -> Psd`: unit cosine at (100 + bin_offset)·Δf, 8192 samples at 1024 Hz, segment 1024, overlap 512.

- `rectangular_tone_fills_one_bin`
- `hann_tone_peak_is_a_squared_over_three`: ENBW 1.5.
- `hann_tone_leaks_a_squared_over_twelve_into_each_neighbour`
- `hamming_tone_peak_matches_its_enbw`
- `blackman_tone_peak_matches_its_enbw`
- `tone_power_is_whole_within_its_main_lobe`: Σ over bins 98–102 for every window.
- `half_bin_hann_tone_loses_the_scalloping_factor`

### 2. Fix, if the tests fail

**File**: `crates/simbiguity-signals/src/spectrum.rs`

### 3. Capability text

**File**: `crates/simbiguity-signals/capabilities/welch-power-spectral-density-and-band-power.toml`

Add per-window ENBW and the Hann scalloping loss to `description` and the new tests to `proves`.

## Reused existing code

- `welch_psd_with_window`, `window_weights`, `Window`, `Psd` (`crates/simbiguity-signals/src/spectrum.rs`)

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `rectangular_tone_fills_one_bin` | 0.500000 | ≤ 1e-9 relative | required | peak·Δf = A²/2, ENBW 1 |
| `hann_tone_peak_is_a_squared_over_three` | 0.333333 | ≤ 1e-9 relative | required | (A²/2)/1.5 |
| `hann_tone_leaks_a_squared_over_twelve_into_each_neighbour` | 0.0833333 | ≤ 1e-9 relative | required | bins 99 and 101 |
| `hamming_tone_peak_matches_its_enbw` | 1.362826 | ≤ 1e-9 relative | required | measured ENBW = (A²/2)/(peak·Δf) |
| `blackman_tone_peak_matches_its_enbw` | 1.726757 | ≤ 1e-9 relative | required | (0.42² + 0.25²/2 + 0.08²/2)/0.42² |
| `tone_power_is_whole_within_its_main_lobe` | 0.500000 | ≤ 1e-9 relative | required | all four windows |
| `half_bin_hann_tone_loses_the_scalloping_factor` | 0.720506 | ≤ 1e-6 relative | required | each of bins 100 and 101 over the on-bin peak; −1.4236 dB |

## Scenarios to Demonstrate

- The spectrum view of a clean 10 Hz test tone under each window: the peak bar is tallest with no window, a third lower with Hann, and a tone nudged half a bin off-centre splits into two bars each 72% of the centred Hann peak.