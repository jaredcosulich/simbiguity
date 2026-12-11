//! Signal detection theory (SDT): sensitivity `d'`, criterion `c`, ROC curves
//! and two-alternative forced choice (2AFC).
//!
//! Equal-variance Gaussian signal detection separates **sensitivity** (`d'`,
//! the distance between noise and signal-plus-noise distributions in standard
//! deviation units) from **response bias / criterion** (`c`, how cautious or
//! bold the observer is).
//!
//! Because `simbiguity-math` has no error function or normal quantile, this
//! module implements deterministic `#![no_std]` versions of [`normal_cdf`] and
//! [`inverse_normal_cdf`] built solely on [`simbiguity_math::float`].
//!
//! Reference: Macmillan & Creelman, *Detection Theory: A User's Guide* (2nd ed., 2005).

use alloc::vec::Vec;
use core::f64::consts::{FRAC_1_SQRT_2, FRAC_2_SQRT_PI, PI, SQRT_2};
use simbiguity_core::{Rng, Seconds, Simulation, Snapshot};
use simbiguity_math::float;

use crate::error::{check_finite, check_open_rate, PerceptionError};

/// `1 / sqrt(2 * pi)` to full IEEE-754 precision.
const INV_SQRT_2PI: f64 = 0.398_942_280_401_432_7;
/// `sqrt(pi)` to full IEEE-754 precision.
const SQRT_PI: f64 = 1.772_453_850_905_516;

/// Standard normal probability density function `φ(z) = exp(-z²/2) / √(2π)`.
pub fn normal_pdf(z: f64) -> f64 {
    if !z.is_finite() {
        return if z.is_nan() { f64::NAN } else { 0.0 };
    }
    INV_SQRT_2PI * float::exp(-0.5 * z * z)
}

/// Complementary error function `erfc(x)` for `x >= 0`, accurate to ~1e-15
/// across the full double-precision range.
fn erfc_nonneg(x: f64) -> f64 {
    if x == 0.0 {
        return 1.0;
    }
    if x > 27.3 {
        return 0.0;
    }
    if x <= 3.0 {
        // All-positive series: erf(x) = (2/√π) * e^(-x²) * Σ 2^k x^(2k+1) / (2k+1)!!
        let x2 = x * x;
        let two_x2 = 2.0 * x2;
        let mut term = x;
        let mut sum = term;
        let mut k = 1u32;
        while k < 80 {
            term *= two_x2 / (2 * k + 1) as f64;
            sum += term;
            if term <= sum * 1e-16 {
                break;
            }
            k += 1;
        }
        let erf_x = FRAC_2_SQRT_PI * float::exp(-x2) * sum;
        (1.0 - erf_x).max(0.0)
    } else {
        // Laplace's continued fraction (A&S 7.1.14):
        // erfc(x) = (e^(-x²) / √π) * 1 / (x + (1/2)/(x + (2/2)/(x + ...)))
        let mut cf = 0.0;
        let mut k = 48u32;
        while k >= 1 {
            cf = (0.5 * k as f64) / (x + cf);
            k -= 1;
        }
        float::exp(-x * x) / (SQRT_PI * (x + cf))
    }
}

/// Standard normal cumulative distribution function `Φ(z) = P(Z ≤ z)`.
///
/// Computed deterministically using [`simbiguity_math::float`] to within
/// `~1e-15` across the entire real line, with accurate lower-tail precision.
pub fn normal_cdf(z: f64) -> f64 {
    if z.is_nan() {
        return f64::NAN;
    }
    if z == f64::INFINITY {
        return 1.0;
    }
    if z == f64::NEG_INFINITY {
        return 0.0;
    }
    if z >= 0.0 {
        1.0 - 0.5 * erfc_nonneg(z * FRAC_1_SQRT_2)
    } else {
        0.5 * erfc_nonneg((-z) * FRAC_1_SQRT_2)
    }
}

/// Acklam's (2003) rational initial approximation to `Φ⁻¹(p)` (relative error
/// `< 1.15e-9` everywhere), before Halley refinement to full IEEE-754 precision.
#[allow(clippy::excessive_precision)]
fn acklam_initial(p: f64) -> f64 {
    const A1: f64 = -3.969_683_028_665_376e+01;
    const A2: f64 = 2.209_460_984_245_205e+02;
    const A3: f64 = -2.759_285_104_469_687e+02;
    const A4: f64 = 1.383_577_518_672_690e+02;
    const A5: f64 = -3.066_479_806_614_716e+01;
    const A6: f64 = 2.506_628_277_459_239e+00;

    const B1: f64 = -5.447_609_879_822_406e+01;
    const B2: f64 = 1.615_858_368_580_409e+02;
    const B3: f64 = -1.556_989_798_598_866e+02;
    const B4: f64 = 6.680_131_188_771_972e+01;
    const B5: f64 = -1.328_068_155_288_572e+01;

    const C1: f64 = -7.784_894_002_430_293e-03;
    const C2: f64 = -3.223_964_580_411_365e-01;
    const C3: f64 = -2.400_758_277_161_838e+00;
    const C4: f64 = -2.549_732_539_343_734e+00;
    const C5: f64 = 4.374_664_141_464_968e+00;
    const C6: f64 = 2.938_163_982_698_783e+00;

    const D1: f64 = 7.784_695_709_041_462e-03;
    const D2: f64 = 3.224_671_290_700_398e-01;
    const D3: f64 = 2.445_134_137_142_996e+00;
    const D4: f64 = 3.754_408_661_907_416e+00;

    const P_LOW: f64 = 0.02425;
    const P_HIGH: f64 = 1.0 - P_LOW;

    if p < P_LOW {
        let q = float::sqrt(-2.0 * float::ln(p));
        (((((C1 * q + C2) * q + C3) * q + C4) * q + C5) * q + C6)
            / ((((D1 * q + D2) * q + D3) * q + D4) * q + 1.0)
    } else if p <= P_HIGH {
        let q = p - 0.5;
        let r = q * q;
        (((((A1 * r + A2) * r + A3) * r + A4) * r + A5) * r + A6) * q
            / (((((B1 * r + B2) * r + B3) * r + B4) * r + B5) * r + 1.0)
    } else {
        let q = float::sqrt(-2.0 * float::ln(1.0 - p));
        -(((((C1 * q + C2) * q + C3) * q + C4) * q + C5) * q + C6)
            / ((((D1 * q + D2) * q + D3) * q + D4) * q + 1.0)
    }
}

/// Inverse standard normal CDF `Φ⁻¹(p)` (the `z`-score / probit function) for
/// `p ∈ (0, 1)`.
///
/// Uses Acklam's rational approximation followed by two Halley refinement
/// steps against [`normal_cdf`] and [`normal_pdf`], achieving accuracy well
/// below `1e-13` (far tighter than the `1e-9` specification) and exact
/// antisymmetry `Φ⁻¹(1 - p) = -Φ⁻¹(p)`.
pub fn inverse_normal_cdf(p: f64) -> Result<f64, PerceptionError> {
    let p = check_open_rate("p", p)?;
    if p == 0.5 {
        return Ok(0.0);
    }
    // Solve on the lower tail q = min(p, 1 - p) for exact symmetry and tail precision.
    let upper = p > 0.5;
    let q = if upper { 1.0 - p } else { p };
    let mut x = acklam_initial(q);
    for _ in 0..2 {
        let err = 0.5 * erfc_nonneg((-x) * FRAC_1_SQRT_2) - q;
        let pdf = normal_pdf(x);
        if pdf == 0.0 {
            break;
        }
        let u = err / pdf;
        x -= u / (1.0 + 0.5 * x * u);
    }
    Ok(if upper { -x } else { x })
}

/// Equal-variance sensitivity `d' = z(H) - z(FA)`.
///
/// Both `hit_rate` and `false_alarm_rate` must lie strictly inside `(0, 1)`.
/// For empirical counts with `0` or `N` responses, adjust first with
/// [`correct_extreme_rate`].
pub fn d_prime(hit_rate: f64, false_alarm_rate: f64) -> Result<f64, PerceptionError> {
    let h = check_open_rate("hit_rate", hit_rate)?;
    let fa = check_open_rate("false_alarm_rate", false_alarm_rate)?;
    Ok(inverse_normal_cdf(h)? - inverse_normal_cdf(fa)?)
}

/// Equal-variance response criterion `c = -½ · (z(H) + z(FA))`.
///
/// `c = 0` is an unbiased observer; `c > 0` is cautious (conservative, fewer
/// "yes" responses); `c < 0` is bold (liberal, more "yes" responses).
pub fn criterion(hit_rate: f64, false_alarm_rate: f64) -> Result<f64, PerceptionError> {
    let h = check_open_rate("hit_rate", hit_rate)?;
    let fa = check_open_rate("false_alarm_rate", false_alarm_rate)?;
    Ok(-0.5 * (inverse_normal_cdf(h)? + inverse_normal_cdf(fa)?))
}

/// Likelihood-ratio criterion `β = exp(d' · c) = φ(z(H)) / φ(z(FA))`.
///
/// `β = 1` is unbiased; `β > 1` favours "no" (cautious); `β < 1` favours "yes" (bold).
pub fn beta(hit_rate: f64, false_alarm_rate: f64) -> Result<f64, PerceptionError> {
    let dp = d_prime(hit_rate, false_alarm_rate)?;
    let c = criterion(hit_rate, false_alarm_rate)?;
    Ok(float::exp(dp * c))
}

/// Computes `(hit_rate, false_alarm_rate)` from sensitivity `d'` and criterion `c`.
///
/// Satisfies `H = Φ(d'/2 - c)` and `FA = Φ(-d'/2 - c)`, the exact inverse of
/// [`d_prime`] and [`criterion`].
pub fn rates_from_d_prime(
    d_prime_val: f64,
    criterion_val: f64,
) -> Result<(f64, f64), PerceptionError> {
    let dp = check_finite("d_prime", d_prime_val)?;
    let c = check_finite("criterion", criterion_val)?;
    let hit = normal_cdf(0.5 * dp - c);
    let fa = normal_cdf(-0.5 * dp - c);
    Ok((hit, fa))
}

/// Generates an equal-variance Gaussian ROC curve as `(false_alarm_rate, hit_rate)`
/// pairs from `(0.0, 0.0)` to `(1.0, 1.0)`.
///
/// `points` is the total number of points (must be at least `2`).
pub fn roc_curve(d_prime_val: f64, points: usize) -> Result<Vec<(f64, f64)>, PerceptionError> {
    let dp = check_finite("d_prime", d_prime_val)?;
    if points < 2 {
        return Err(PerceptionError::InvalidChoiceCount(points));
    }
    let mut out = Vec::with_capacity(points);
    out.push((0.0, 0.0));
    let interior = points - 2;
    // Sweep criterion from cautious (+4.5) to bold (-4.5) via cosine-spaced steps
    // so the curved knee near the middle is densely sampled.
    for i in 0..interior {
        let frac = (i as f64 + 1.0) / (interior as f64 + 1.0);
        let angle = PI * frac;
        let c = 4.5 * float::cos(angle);
        let fa = normal_cdf(-0.5 * dp - c);
        let hit = normal_cdf(0.5 * dp - c);
        out.push((fa, hit));
    }
    out.push((1.0, 1.0));
    Ok(out)
}

/// Exact area under the equal-variance Gaussian ROC curve: `AUC = Φ(d' / √2)`.
///
/// By Green's area theorem, this equals the unbiased proportion correct on a
/// two-alternative forced-choice (2AFC) task with the same observer sensitivity.
pub fn roc_auc(d_prime_val: f64) -> Result<f64, PerceptionError> {
    let dp = check_finite("d_prime", d_prime_val)?;
    Ok(normal_cdf(dp * FRAC_1_SQRT_2))
}

/// Converts a two-alternative forced-choice (2AFC) proportion correct `P_c`
/// into equal-variance sensitivity `d' = √2 · Φ⁻¹(P_c)`.
pub fn d_prime_2afc(proportion_correct: f64) -> Result<f64, PerceptionError> {
    let pc = check_open_rate("proportion_correct", proportion_correct)?;
    Ok(SQRT_2 * inverse_normal_cdf(pc)?)
}

/// Predicts unbiased 2AFC proportion correct `P_c = Φ(d' / √2)` from `d'`.
pub fn two_afc_proportion_correct(d_prime_val: f64) -> Result<f64, PerceptionError> {
    roc_auc(d_prime_val)
}

/// Log-linear (Hautus 1995) rate estimate `(count + 0.5) / (trials + 1.0)`
/// that keeps empirical hit and false-alarm rates strictly inside `(0, 1)`
/// even when all or zero trials received a "yes" response.
pub fn correct_extreme_rate(count: usize, trials: usize) -> Result<f64, PerceptionError> {
    if trials == 0 || count > trials {
        return Err(PerceptionError::InvalidChoiceCount(trials));
    }
    Ok((count as f64 + 0.5) / (trials as f64 + 1.0))
}

/// Parameters of an equal-variance Gaussian model observer.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Observer {
    /// Sensitivity `d'` separating noise (`N(-d'/2, 1)`) and signal (`N(+d'/2, 1)`).
    pub d_prime: f64,
    /// Decision criterion `c`: respond "yes" when the internal evidence exceeds `c`.
    pub criterion: f64,
}

impl Observer {
    /// Creates a validated model observer.
    pub fn try_new(d_prime: f64, criterion: f64) -> Result<Self, PerceptionError> {
        Ok(Self {
            d_prime: check_finite("d_prime", d_prime)?,
            criterion: check_finite("criterion", criterion)?,
        })
    }

    /// Theoretical `(hit_rate, false_alarm_rate)` of this observer.
    pub fn expected_rates(self) -> (f64, f64) {
        (
            normal_cdf(0.5 * self.d_prime - self.criterion),
            normal_cdf(-0.5 * self.d_prime - self.criterion),
        )
    }

    /// Simulates one yes/no trial using `rng`.
    pub fn sample_trial(self, signal_present: bool, rng: &mut Rng) -> DetectionTrial {
        let mean = if signal_present {
            0.5 * self.d_prime
        } else {
            -0.5 * self.d_prime
        };
        let evidence = rng.normal_with(mean, 1.0);
        DetectionTrial {
            signal_present,
            responded_yes: evidence >= self.criterion,
            evidence,
        }
    }
}

/// Outcome of a single yes/no signal-detection trial.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DetectionTrial {
    /// Whether the signal was actually present.
    pub signal_present: bool,
    /// Whether the observer responded "yes".
    pub responded_yes: bool,
    /// Internal decision variable drawn on this trial.
    pub evidence: f64,
}

/// Summary counts and estimated statistics for a [`DetectionSim`].
#[derive(Debug, Clone, PartialEq)]
pub struct DetectionState {
    /// Model observer parameters.
    pub observer: Observer,
    /// Signal presentation probability per trial (in `[0, 1]`).
    pub signal_probability: f64,
    /// Total signal-present trials run.
    pub signal_trials: usize,
    /// Total noise-only trials run.
    pub noise_trials: usize,
    /// Hits (signal present, responded yes).
    pub hits: usize,
    /// False alarms (noise only, responded yes).
    pub false_alarms: usize,
    /// Most recent trial outcome, if at least one trial has run.
    pub last_trial: Option<DetectionTrial>,
}

impl DetectionState {
    /// Empirical log-linear corrected `(d', c)` once at least one signal and
    /// one noise trial have occurred.
    pub fn estimated_sdt(&self) -> Option<(f64, f64)> {
        if self.signal_trials == 0 || self.noise_trials == 0 {
            return None;
        }
        let h = correct_extreme_rate(self.hits, self.signal_trials).ok()?;
        let fa = correct_extreme_rate(self.false_alarms, self.noise_trials).ok()?;
        let dp = d_prime(h, fa).ok()?;
        let c = criterion(h, fa).ok()?;
        Some((dp, c))
    }
}

/// Inputs accepted by [`DetectionSim`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum DetectionInput {
    /// Change the observer's sensitivity `d'` and criterion `c`.
    SetObserver(Observer),
    /// Override whether the next trial has a signal present (`Some(true/false)`)
    /// or return to random sampling (`None`).
    ForceNextSignal(Option<bool>),
}

/// A stepped yes/no signal-detection experiment implementing [`Simulation`]
/// and [`Snapshot`]. Each [`Simulation::step`] runs one trial.
#[derive(Debug, Clone, PartialEq)]
pub struct DetectionSim {
    state: DetectionState,
    forced_next: Option<bool>,
    rng: Rng,
}

impl DetectionSim {
    /// Creates a new seeded signal-detection experiment with `signal_probability`
    /// in `(0, 1)` (typically `0.5`).
    pub fn try_new(
        observer: Observer,
        signal_probability: f64,
        seed: u64,
    ) -> Result<Self, PerceptionError> {
        let p = check_open_rate("signal_probability", signal_probability)?;
        Ok(Self {
            state: DetectionState {
                observer,
                signal_probability: p,
                signal_trials: 0,
                noise_trials: 0,
                hits: 0,
                false_alarms: 0,
                last_trial: None,
            },
            forced_next: None,
            rng: Rng::new(seed),
        })
    }
}

impl Simulation for DetectionSim {
    type State = DetectionState;
    type Input = DetectionInput;

    fn step(&mut self, _dt: Seconds) {
        let signal_present = match self.forced_next.take() {
            Some(flag) => flag,
            None => self.rng.chance(self.state.signal_probability),
        };
        let trial = self
            .state
            .observer
            .sample_trial(signal_present, &mut self.rng);
        if trial.signal_present {
            self.state.signal_trials += 1;
            if trial.responded_yes {
                self.state.hits += 1;
            }
        } else {
            self.state.noise_trials += 1;
            if trial.responded_yes {
                self.state.false_alarms += 1;
            }
        }
        self.state.last_trial = Some(trial);
    }

    fn apply(&mut self, input: Self::Input) {
        match input {
            DetectionInput::SetObserver(obs) => self.state.observer = obs,
            DetectionInput::ForceNextSignal(flag) => self.forced_next = flag,
        }
    }

    fn state(&self) -> &Self::State {
        &self.state
    }
}

impl Snapshot for DetectionSim {
    type Snapshot = DetectionSim;

    fn snapshot(&self) -> Self::Snapshot {
        self.clone()
    }

    fn restore(&mut self, snapshot: &Self::Snapshot) {
        *self = snapshot.clone();
    }
}
