//! The sound of something hitting the floor.
//!
//! When a book lands, the floor pushes back on it for a short time until it
//! stops. The push (the contact force) rises and falls smoothly; to a good
//! approximation it is half a sine wave, as if the book bounced once on a
//! spring of stiffness `k`. Half a period of a mass `m` on that spring
//! lasts
//!
//! `τ = π·√(m/k)`
//!
//! and the push must take away all the book's momentum `m·v`, so its peak is
//! `F₀ = π·m·v / (2τ)`.
//!
//! What we hear is the air being shoved by that changing force, which
//! follows how fast the force changes, `dF/dt`. A hard floor (oak, stone)
//! barely gives: `τ` is a fraction of a millisecond and `dF/dt` is huge and
//! brief, a sharp crack full of high notes. Carpet's pile gives way: `τ`
//! stretches to milliseconds, `dF/dt` is far smaller and slower, and the
//! same book makes a soft, dull thud. Halving `τ` makes the click four
//! times as loud (12 dB) and an octave brighter.

use alloc::vec::Vec;
use simbiguity_math::float::{cos, sqrt};

use crate::error::{positive, AudioError};

/// Half the period of a mass `mass` kg bouncing on a spring of stiffness
/// `stiffness` N/m: `τ = π·√(m/k)`, in seconds. A 1 kg book on a surface
/// of stiffness 10⁷ N/m is in contact for about 1 ms.
pub fn contact_time(mass: f64, stiffness: f64) -> Result<f64, AudioError> {
    let m = positive(mass, "mass")?;
    let k = positive(stiffness, "stiffness")?;
    Ok(core::f64::consts::PI * sqrt(m / k))
}

/// One object striking a surface.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Impact {
    /// Mass of the falling object, kg.
    pub mass: f64,
    /// Its speed just before contact, m/s. Dropped from height `h` it is
    /// `√(2·g·h)`: 4.4 m/s from a metre.
    pub speed: f64,
    /// How stiffly the surface pushes back, N/m.
    pub stiffness: f64,
}

impl Impact {
    /// How long the contact lasts, s.
    pub fn duration(&self) -> Result<f64, AudioError> {
        contact_time(self.mass, self.stiffness)
    }

    /// The peak contact force `F₀ = π·m·v/(2τ)`, N.
    pub fn peak_force(&self) -> Result<f64, AudioError> {
        let v = positive(self.speed, "impact speed")?;
        Ok(core::f64::consts::PI * self.mass * v / (2.0 * self.duration()?))
    }

    /// The fastest the force changes, `π·F₀/τ`, in N/s: what sets how loud
    /// the click is.
    pub fn peak_force_rate(&self) -> Result<f64, AudioError> {
        Ok(core::f64::consts::PI * self.peak_force()? / self.duration()?)
    }
}

/// The force rate, in N/s, that [`impact_sound`] maps to a sample of 1: a
/// 1 kg book dropped from about a metre onto a hard wooden floor.
pub const REFERENCE_FORCE_RATE: f64 = 2.5e7;

/// The click of `impact` at `sample_rate`: `dF/dt` of the half-sine contact
/// force, scaled by [`REFERENCE_FORCE_RATE`], followed by a few milliseconds
/// of silence so a reverb has something to ring into.
///
/// The contact is sampled at least four times, so a very stiff hit still
/// makes a click rather than nothing.
pub fn impact_sound(impact: &Impact, sample_rate: f64) -> Result<Vec<f32>, AudioError> {
    let sr = positive(sample_rate, "sample rate")?;
    let tau = impact.duration()?;
    let f0 = impact.peak_force()?;
    let samples = ((tau * sr) as usize).max(4);
    let dt = tau / samples as f64;
    let tail = (0.005 * sr) as usize;
    let mut out = Vec::with_capacity(samples + tail);
    for i in 0..samples {
        let t = (i as f64 + 0.5) * dt;
        let rate = f0 * core::f64::consts::PI / tau * cos(core::f64::consts::PI * t / tau);
        out.push((rate / REFERENCE_FORCE_RATE) as f32);
    }
    out.resize(samples + tail, 0.0);
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn book_on(stiffness: f64) -> Impact {
        // A 1 kg book dropped from 1 m: v = √(2 × 9.81 × 1) = 4.43 m/s.
        Impact {
            mass: 1.0,
            speed: sqrt(2.0 * 9.81),
            stiffness,
        }
    }

    /// τ = π·√(m/k). A 1 kg book on a 10⁷ N/m surface: √(10⁻⁷) = 3.162 × 10⁻⁴,
    /// times π is 0.993 ms, about a millisecond as the docs promise.
    #[test]
    fn contact_time_of_a_book_on_a_hard_floor() {
        let t = contact_time(1.0, 1.0e7).unwrap();
        assert!((t - 9.934e-4).abs() < 1e-6, "τ {t}");
    }

    /// Four times the stiffness halves the contact time (τ ∝ 1/√k), and
    /// zero or negative inputs are refused.
    #[test]
    fn stiffer_surfaces_shorten_the_contact() {
        let soft = contact_time(1.0, 1.0e6).unwrap();
        let hard = contact_time(1.0, 4.0e6).unwrap();
        assert!((soft / hard - 2.0).abs() < 1e-12);
        assert!(contact_time(0.0, 1.0).is_err());
        assert!(contact_time(1.0, -1.0).is_err());
    }

    /// The push must remove all the book's momentum m·v. A half-sine of peak
    /// F₀ over τ has area 2·F₀·τ/π, so F₀ = π·m·v/(2τ): about 7000 N here.
    #[test]
    fn peak_force_takes_away_all_the_momentum() {
        let hit = book_on(1.0e7);
        let f0 = hit.peak_force().unwrap();
        let tau = hit.duration().unwrap();
        let impulse = 2.0 * f0 * tau / core::f64::consts::PI;
        assert!((impulse - hit.mass * hit.speed).abs() < 1e-9);
        assert!((f0 - 7004.0).abs() < 5.0, "F₀ {f0}");
    }

    /// Halving τ doubles F₀ and halves the time it changes over, so the
    /// force rate (the loudness of the click) goes up four times: 12 dB.
    #[test]
    fn halving_the_contact_time_makes_the_click_four_times_louder() {
        let soft = book_on(1.0e6).peak_force_rate().unwrap();
        let hard = book_on(4.0e6).peak_force_rate().unwrap();
        assert!((hard / soft - 4.0).abs() < 1e-9);
    }

    /// The same book is a sharp crack on a hard floor and a soft thud on
    /// carpet: the loudest sample on the hard floor is much bigger, and the
    /// soft hit lasts longer. Both end with 5 ms of silence for the reverb.
    #[test]
    fn hard_floors_crack_and_soft_ones_thud() {
        let sr = 44_100.0;
        let hard = impact_sound(&book_on(1.0e7), sr).unwrap();
        let soft = impact_sound(&book_on(1.0e5), sr).unwrap();
        let peak = |s: &[f32]| s.iter().fold(0.0_f32, |m, x| m.max(x.abs()));
        assert!(peak(&hard) > 10.0 * peak(&soft));
        assert!(soft.len() > hard.len());
        let tail = (0.005 * sr) as usize;
        assert!(hard[hard.len() - tail..].iter().all(|&x| x == 0.0));
    }

    /// Even a contact far shorter than one sample is drawn with four
    /// samples, so it still clicks instead of vanishing.
    #[test]
    fn a_very_stiff_hit_still_makes_a_click() {
        let s = impact_sound(&book_on(1.0e12), 44_100.0).unwrap();
        assert!(s[..4].iter().any(|&x| x != 0.0));
    }

    /// A book that is not moving makes no impact: zero speed is refused.
    #[test]
    fn zero_speed_is_refused() {
        let still = Impact {
            speed: 0.0,
            ..book_on(1.0e7)
        };
        assert_eq!(
            still.peak_force(),
            Err(AudioError::InvalidParameter("impact speed"))
        );
    }
}
