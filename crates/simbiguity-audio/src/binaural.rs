//! Analytic binaural localisation without HRTF lookup tables: Woodworth's
//! interaural time difference (ITD) and Brown & Duda's single-pole head-shadow
//! filter (ILD).
//!
//! Two textbook spherical-head models give convincing left/right spatialisation
//! with zero data assets and closed-form formulas that can be checked by hand:
//!
//! - **Interaural time difference (Woodworth, *Experimental Psychology*, 1938):**
//!   a wave approaching at lateral azimuth `θ` reaches the near ear directly
//!   and wraps around a spherical head of radius `a = 0.0875 m` to reach the
//!   far ear, adding path length `a·(θ + sin θ)` and delay
//!
//!   `ITD(θ) = (a / c) · (θ + sin θ)`
//!
//!   with `c = 343 m/s`. Straight ahead (`θ = 0`) gives `0 ms`; directly to
//!   one side (`θ = π/2`) gives `(0.0875 / 343) · (π/2 + 1) ≈ 0.656 ms`.
//!
//! - **Head-shadow filter (Brown & Duda, *A Structural Model for Binaural
//!   Sound Synthesis*, IEEE Trans. Speech & Audio Processing 6(5), 1998):**
//!   diffraction around the sphere boosts high frequencies on the near side
//!   and attenuates them on the shadowed far side via a single-pole,
//!   single-zero shelf
//!
//!   `H(jω) = (1 + j·α(θ)·ω / (2ω₀)) / (1 + j·ω / (2ω₀))`
//!
//!   where `ω₀ = c / a` and `α(θ) = 1.05 + 0.95 · cos(θ / 150° · 180°)` for
//!   angle `θ ∈ [0, π]` measured from that ear's outward normal. At high
//!   frequency (`ω ≫ 2ω₀`), the near ear (`θ = 0°`) approaches `α = 2.0`
//!   (`+6.02 dB`) and the far ear (`θ = 180°`) approaches
//!   `α = 1.05 + 0.95 · cos(216°) ≈ 0.281` (`−11.0 dB`), giving a `17.0 dB`
//!   interaural level difference at 90°.
//!
//! [`head_shadow_iir`] bilinear-transforms `H(s)` into first-order digital IIR
//! coefficients `([b0, b1], [a0, a1])` ready for a browser's `IIRFilterNode`.

use core::f64::consts::{FRAC_PI_2, LN_10, PI, TAU};
use simbiguity_math::float::{abs, acos, asin, cos, ln, sin, sin_cos, sqrt};

use crate::{SAMPLE_RATE, SPEED_OF_SOUND};

/// Standard spherical head radius `a`, in metres (Woodworth 1938; Brown &
/// Duda 1998): `8.75 cm`.
pub const HEAD_RADIUS: f64 = 0.0875;

/// Characteristic head frequency `ω₀ = c / a`, in rad/s (`343 / 0.0875 = 3920`).
const OMEGA_0: f64 = SPEED_OF_SOUND / HEAD_RADIUS;

/// Woodworth (1938) interaural time difference, in seconds, for a source at
/// horizontal `azimuth` radians (`0` straight ahead, `+π/2` directly to the
/// right, `−π/2` directly to the left).
///
/// Positive values mean the right ear is nearer (so the left ear is delayed);
/// negative values mean the left ear is nearer. Angles behind the head fold
/// symmetrically around `±π/2`.
#[inline(never)]
pub fn woodworth_itd(azimuth: f64) -> f64 {
    if !azimuth.is_finite() {
        return 0.0;
    }
    let mut az = azimuth % TAU;
    if az > PI {
        az -= TAU;
    } else if az < -PI {
        az += TAU;
    }
    let sign = if az < 0.0 { -1.0 } else { 1.0 };
    let mag = abs(az);
    let theta = if mag > FRAC_PI_2 { PI - mag } else { mag };
    sign * (HEAD_RADIUS / SPEED_OF_SOUND) * (theta + sin(theta))
}

/// Brown & Duda (1998) head-shadow parameter `α(θ)` for `angle_from_ear`
/// radians measured from an ear's outward normal (`0` = facing that ear
/// directly, `π` = directly on the opposite side of the head):
///
/// `α(θ) = 1.05 + 0.95 · cos(θ · 180° / 150°)`.
///
/// Returns `2.0` at the near ear (`θ = 0`) and `≈ 0.2814` at the far ear
/// (`θ = π`, showing the small acoustic bright spot past the 150° minimum).
pub fn head_shadow_alpha(angle_from_ear: f64) -> f64 {
    let theta = if angle_from_ear.is_finite() {
        abs(angle_from_ear).clamp(0.0, PI)
    } else {
        FRAC_PI_2
    };
    1.05 + 0.95 * cos(theta * (180.0 / 150.0))
}

/// Analogue magnitude response `20·log10 |H(jω)|` (in dB) of the Brown & Duda
/// (1998) head-shadow filter at `frequency` Hz for `angle_from_ear` radians:
///
/// `|H(jω)|² = (1 + (α·ω / 2ω₀)²) / (1 + (ω / 2ω₀)²)`.
pub fn head_shadow_gain_db(angle_from_ear: f64, frequency: f64) -> f64 {
    let alpha = head_shadow_alpha(angle_from_ear);
    let f = if frequency.is_finite() && frequency >= 0.0 {
        frequency
    } else {
        0.0
    };
    let x = PI * f / OMEGA_0;
    let mag_sq = (1.0 + (alpha * x) * (alpha * x)) / (1.0 + x * x);
    10.0 * ln(mag_sq) / LN_10
}

/// Bilinear-transformed first-order digital IIR coefficients
/// `(feedforward, feedback)` = `([b0, b1], [1.0, a1])` for the Brown & Duda
/// (1998) head-shadow filter at `sample_rate` Hz.
///
/// Substituting `s = 2·fs·(1 − z⁻¹)/(1 + z⁻¹)` into
/// `H(s) = (2ω₀ + α·s)/(2ω₀ + s)` with `w = ω₀ / fs` yields:
/// - `b0 = (α + w) / (1 + w)`
/// - `b1 = (w − α) / (1 + w)`
/// - `a0 = 1.0`, `a1 = (w − 1) / (1 + w)`
///
/// Pass the two arrays straight into Web Audio's
/// `new IIRFilterNode(ctx, { feedforward, feedback })`.
#[inline(never)]
pub fn head_shadow_iir(angle_from_ear: f64, sample_rate: f64) -> ([f64; 2], [f64; 2]) {
    let alpha = head_shadow_alpha(angle_from_ear);
    let sr = if sample_rate.is_finite() && sample_rate > 0.0 {
        sample_rate
    } else {
        SAMPLE_RATE
    };
    let w = OMEGA_0 / sr;
    let denom = 1.0 + w;
    let ff = [(alpha + w) / denom, (w - alpha) / denom];
    let fb = [1.0, (w - 1.0) / denom];
    (ff, fb)
}

/// Per-ear binaural rendering parameters (`[left, right]`): interaural delay
/// in seconds (only the far ear is delayed) and Brown–Duda first-order IIR
/// head-shadow filter coefficients.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Ears {
    /// Propagation delay `[left_s, right_s]` in seconds (`0.0` on the near ear).
    pub delay_s: [f64; 2],
    /// Head-shadow `(feedforward, feedback)` IIR coefficients `[left, right]`.
    pub iir: [([f64; 2], [f64; 2]); 2],
}

impl Ears {
    /// Computes per-ear Woodworth ITD and Brown–Duda IIR filters at
    /// [`SAMPLE_RATE`] for a listener facing `listener_yaw` radians (right-handed
    /// Y-up, `0` facing `−Z`, positive turning left) and a vector `source_dir`
    /// pointing from the listener toward the sound source.
    pub fn for_direction(listener_yaw: f64, source_dir: [f64; 3]) -> Ears {
        Ears::for_direction_at(listener_yaw, source_dir, SAMPLE_RATE)
    }

    /// Same as [`Self::for_direction`], parameterised by `sample_rate` Hz.
    #[inline(never)]
    pub fn for_direction_at(listener_yaw: f64, source_dir: [f64; 3], sample_rate: f64) -> Ears {
        let len_sq = source_dir[0] * source_dir[0]
            + source_dir[1] * source_dir[1]
            + source_dir[2] * source_dir[2];
        if !len_sq.is_finite() || len_sq <= 1e-24 || !listener_yaw.is_finite() {
            let neutral = head_shadow_iir(FRAC_PI_2, sample_rate);
            return Ears {
                delay_s: [0.0, 0.0],
                iir: [neutral, neutral],
            };
        }
        let inv_len = 1.0 / sqrt(len_sq);
        let ux = source_dir[0] * inv_len;
        let uz = source_dir[2] * inv_len;

        // Right-handed Y-up, -Z forward, +yaw turns left:
        // forward = (-sin yaw, 0, -cos yaw), right = (cos yaw, 0, -sin yaw).
        let (sin_y, cos_y) = sin_cos(listener_yaw);
        let dot_right = (ux * cos_y - uz * sin_y).clamp(-1.0, 1.0);
        let az = asin(dot_right);
        let itd = woodworth_itd(az);
        let delay_s = if itd >= 0.0 { [itd, 0.0] } else { [0.0, -itd] };
        let theta_right = acos(dot_right);
        let theta_left = PI - theta_right;
        let iir = [
            head_shadow_iir(theta_left, sample_rate),
            head_shadow_iir(theta_right, sample_rate),
        ];
        Ears { delay_s, iir }
    }
}

#[cfg(test)]
mod tests {
    use core::f64::consts::{FRAC_PI_2, PI};

    use super::*;

    /// Evaluates the digital IIR filter's magnitude response in dB at `freq_hz`.
    fn digital_mag_db(ff: [f64; 2], fb: [f64; 2], freq_hz: f64, sample_rate: f64) -> f64 {
        let w = 2.0 * PI * freq_hz / sample_rate;
        let (s, c) = sin_cos(w);
        let num_re = ff[0] + ff[1] * c;
        let num_im = -ff[1] * s;
        let den_re = fb[0] + fb[1] * c;
        let den_im = -fb[1] * s;
        let mag_sq = (num_re * num_re + num_im * num_im) / (den_re * den_re + den_im * den_im);
        10.0 * ln(mag_sq) / LN_10
    }

    /// Woodworth ITD at 90° lateral azimuth matches `(0.0875/343)·(π/2 + 1) = 0.656 ms`
    /// within ±0.002 ms.
    #[test]
    fn woodworth_itd_at_90_degrees() {
        let itd_ms = woodworth_itd(FRAC_PI_2) * 1000.0;
        assert!(
            (itd_ms - 0.656).abs() <= 0.002,
            "expected 0.656 ± 0.002 ms, got {itd_ms:.6} ms"
        );
        let left_ms = woodworth_itd(-FRAC_PI_2) * 1000.0;
        assert!((left_ms + itd_ms).abs() < 1e-12);
    }

    /// Woodworth ITD straight ahead (`θ = 0`) is zero within ±1e-12 ms.
    #[test]
    fn woodworth_itd_straight_ahead_is_zero() {
        let itd_ms = woodworth_itd(0.0) * 1000.0;
        assert!(itd_ms.abs() <= 1e-12, "expected 0 ms, got {itd_ms}");
    }

    /// High-frequency Brown–Duda ILD at 90° (near ear `θ = 0°` vs far ear `θ = 180°`)
    /// equals `17.0 ± 0.1 dB`.
    #[test]
    fn head_shadow_high_frequency_ild_at_90_degrees() {
        let near = head_shadow_gain_db(0.0, 200_000.0);
        let far = head_shadow_gain_db(PI, 200_000.0);
        let ild = near - far;
        assert!(
            (ild - 17.0).abs() <= 0.1,
            "expected 17.0 ± 0.1 dB ILD (near {near:.2}, far {far:.2}), got {ild:.3} dB"
        );
    }

    /// Bilinear-transformed digital IIR matches the analogue Brown–Duda magnitude
    /// response at 4 kHz within ±0.5 dB at 44.1 kHz across incidence angles.
    #[test]
    fn head_shadow_iir_matches_analogue_at_4khz() {
        for deg in [0.0_f64, 45.0, 90.0, 135.0, 180.0] {
            let theta = deg.to_radians();
            let (ff, fb) = head_shadow_iir(theta, SAMPLE_RATE);
            let dig = digital_mag_db(ff, fb, 4_000.0, SAMPLE_RATE);
            let ana = head_shadow_gain_db(theta, 4_000.0);
            assert!(
                (dig - ana).abs() <= 0.5,
                "at {deg}°: digital {dig:.3} dB vs analogue {ana:.3} dB"
            );
        }
    }

    /// `Ears::for_direction` delays only the far ear and swaps cues symmetrically
    /// when a source moves from the listener's right to their left.
    #[test]
    fn ears_delays_only_far_ear_and_flips_left_right() {
        // Facing -Z (yaw = 0): +X is to the listener's right.
        let right = Ears::for_direction(0.0, [1.0, 0.0, 0.0]);
        assert!((right.delay_s[0] * 1000.0 - 0.656).abs() <= 0.002);
        assert_eq!(right.delay_s[1], 0.0);
        assert!(right.iir[1].0[0] > right.iir[0].0[0]);

        let left = Ears::for_direction(0.0, [-1.0, 0.0, 0.0]);
        assert_eq!(left.delay_s[0], 0.0);
        assert!((left.delay_s[1] - right.delay_s[0]).abs() < 1e-12);
        assert_eq!(left.iir[0], right.iir[1]);
        assert_eq!(left.iir[1], right.iir[0]);
    }

    /// `head_shadow_alpha` spans `2.0` (near ear, `θ = 0`) down to `0.1` at
    /// `θ = 150°` (with the acoustic bright spot `≈ 0.2814` at `θ = π`), and
    /// `Ears::for_direction_at` computes binaural delays and IIRs at arbitrary
    /// sample rates.
    #[test]
    fn head_shadow_alpha_and_for_direction_at_match_formulas() {
        assert!((head_shadow_alpha(0.0) - 2.0).abs() < 1e-12);
        assert!((head_shadow_alpha(150.0_f64.to_radians()) - 0.1).abs() < 1e-12);
        assert!((head_shadow_alpha(PI) - 0.2814).abs() < 1e-3);
        assert!(head_shadow_alpha(FRAC_PI_2) > 0.1 && head_shadow_alpha(FRAC_PI_2) < 2.0);
        let at_48k = Ears::for_direction_at(0.0, [1.0, 0.0, 0.0], 48_000.0);
        assert!((at_48k.delay_s[0] * 1000.0 - 0.656).abs() <= 0.002);
        assert_eq!(at_48k.delay_s[1], 0.0);
        assert_ne!(
            at_48k.iir,
            Ears::for_direction_at(0.0, [1.0, 0.0, 0.0], 44_100.0).iir
        );
    }
}
