---
title: "A string damped at σ = 0.6·ω₁ rings its 50 Hz fundamental at the exact √(ω² − σ²) = 40.000 Hz and its overtone at 95.394 Hz, each peak e^(−3π/2) = 0.008983 of the last"
mode: backend
createdAt: "2027-01-02T07:40:27Z"
source: manual
---

## Summary

The 1D leapfrog wave line (`crates/simbiguity-waves/src/line.rs`) is checked for **lossless** mode frequencies against the discrete and continuum dispersion relations (`crates/simbiguity-waves/src/line_dispersion_tests.rs`), for stiff-string inharmonicity, and for damping only through **energy**: `damping_drains_energy_exponentially` checks that the discrete energy falls to e^{−1} at a light σ = 5 s⁻¹. Nothing checks what damping does to the **pitch**. For a damped wave equation the ringing frequency drops below the undamped one, and heavily damped, the fundamental is flattened far more than its overtones. That path runs through the `(1 ± σ·dt)` weights on the previous and next time levels in `Line::advance`; an energy-only check cannot tell whether the loss term is centred in time (which shifts the pitch correctly) or lagged (which does not).

The line's update `(1 + σdt)y⁺ = 2y − (1 − σdt)y⁻ + C²Δ²y` is the centred form of **y_tt + 2σ y_t = c² y_xx**. Each fixed–fixed mode is then an exact damped oscillator (Morse & Ingard §4.3; Kinsler et al. §2.9):

- amplitude **e^{−σt}**, the same σ for every mode
- ringing frequency **ω_d,n = √(ω_n² − σ²)**, with ω_n = nπc/L
- ratio of successive same-sign peaks **e^{−2πσ/ω_d}**

For the dispersion tests' line (L = 1 m, c = 100 m/s, so f₁ = 50 Hz) with **σ = 0.6·ω₁ = 188.496 s⁻¹**: the fundamental rings at exactly **0.8 × 50 = 40.000 Hz** (a 3-4-5 triangle), the second mode at **√(4 − 0.36) × 50 = 95.3939 Hz** (only 4.6% flat, against the fundamental's 20%), each fundamental peak is **e^{−3π/2} = 0.00898329** of the one before, and each second-mode peak is **0.138627** of the one before.

## Investigation

- **Values** come from a scratch python3 check of the closed forms. The same script stepped the engine's update exactly as `Line::advance` writes it (odd ghosts at both fixed ends, N = 64 segments, Courant 0.5, a pure sin(nπx/L) start with the zero-velocity previous level `seed_pure_mode_with_stiffness` uses) and read, from zero crossings at the first antinode: fundamental **39.9960 Hz (−0.010%)**, second mode **95.3653 Hz (−0.030%)**; from parabolic-interpolated peaks: fundamental peak ratio **0.0089759 (−0.08%)**, second-mode peak ratio **0.138525 (−0.07%)**. The discrete roots of (1 + a)z² − (2 − λ)z + (1 − a) = 0 gave a decay rate of 188.509 s⁻¹ (+0.007%). At N = 128 the frequency errors fell fourfold.
- **Zero crossings stay exact under damping.** A single mode is r^k·cos(kθ + φ), whose zero crossings are evenly spaced for any r, so `measure_mode_omega`'s crossing average still reads ω_d.
- **The API reaches it.** `LineParams { damping, .. }`, `Line::new`, `advance`, `sample`; the pure-mode seeder and the crossing timer in `line_dispersion_tests.rs` take a line by value and need only the damping set.
- **Not already covered.** No test in `crates/simbiguity-waves` and no plan under `.codeyam/plans/` or `.codeyam/plans/completed/` pins a damped frequency, √(ω² − σ²), a logarithmic decrement, or damping's unequal effect on different modes. The string plans in `.codeyam/plans/completed/` cover lossless dispersion, stiff-string inharmonicity and energy decay only.

## Key Decisions

- **The closed form is the target.** Expected values come from √(ω_n² − σ²) and e^{−2πσ/ω_d}, not from a finer run.
- **Heavy damping on purpose.** σ = 0.6ω₁ makes the fundamental's shift 20%, so a lagged loss term cannot hide inside the grid's 0.01% dispersion error.
- **Fix the update, not the tolerance.** If a required row misses, check the `loss` weighting in `Line::advance`.

## Implementation

### 1. Acceptance tests

**File**: `crates/simbiguity-waves/src/line_damping_tests.rs` (new; add `#[cfg(test)] mod line_damping_tests;` beside `line_dispersion_tests` in `crates/simbiguity-waves/src/line.rs`)

Helper `seed_damped_mode(mode) -> Line`: N = 64, C = 0.5, σ = 0.6πc/L, pure mode `mode`. Make `seed_pure_mode_with_stiffness` and `measure_mode_omega` `pub(super)` so this sibling module can reuse them, and set the damping on the seeded line's params. Call `measure_mode_omega` with a small `min_periods` (about 8): it sizes its run from the **undamped** period, so at σ = 0.6ω₁ a run sized for 27 undamped periods holds only about 21 damped ones, and the default 24 would trip its crossing-count assert. The amplitude after 0.54 s is e^{−102} ≈ 6e-45, far above f64's floor, so late crossings stay accurate.

- `heavily_damped_fundamental_rings_at_forty_hertz`: zero-crossing frequency of mode 1.
- `heavily_damped_second_mode_rings_at_root_of_four_minus_point_three_six`: mode 2.
- `damped_fundamental_peaks_fall_by_e_to_the_minus_three_pi_over_two`: ratio of the first two positive peaks.
- `damped_second_mode_peaks_fall_by_the_same_sigma`: mode-2 peak ratio.
- `damping_flattens_the_fundamental_more_than_the_overtone`: (f₂/f₁) damped over the undamped ratio 2.

### 2. Fix, if the tests fail

**File**: `crates/simbiguity-waves/src/line.rs`

### 3. Capability text

**File**: `crates/simbiguity-waves/capabilities/vibrating-strings-and-their-harmonics.toml`

Add the damped ringing frequency and decrement to `description` and the new tests to `proves`.

## Reused existing code

- `seed_pure_mode_with_stiffness`, `measure_mode_omega`, `LENGTH`, `WAVE_SPEED` (`crates/simbiguity-waves/src/line_dispersion_tests.rs`)
- `Line::{new, advance, sample, dx, courant}`, `LineParams`, `End::Fixed` (`crates/simbiguity-waves/src/line.rs`)

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `heavily_damped_fundamental_rings_at_forty_hertz` | 40.000 Hz | ±0.1% | required | √(1 − 0.36)·50; scheme check 39.9960 |
| `heavily_damped_second_mode_rings_at_root_of_four_minus_point_three_six` | 95.3939 Hz | ±0.1% | required | √(4 − 0.36)·50; scheme check 95.3653 |
| `damped_fundamental_peaks_fall_by_e_to_the_minus_three_pi_over_two` | 0.00898329 | ±1% | required | e^{−2πσ/ω_d}; scheme check 0.0089759 |
| `damped_second_mode_peaks_fall_by_the_same_sigma` | 0.138627 | ±1% | required | scheme check 0.138525 |
| `damping_flattens_the_fundamental_more_than_the_overtone` | 2.38487 | ±0.2% | required | 95.3939/40 |

## Scenarios to Demonstrate

- The string demo with heavy damping, like a guitar string muted by a palm: the 50 Hz note drops to 40 Hz and dies within a few cycles, while its second harmonic only drops from 100 to 95 Hz, so the muted thud sounds out of tune with its own overtone.