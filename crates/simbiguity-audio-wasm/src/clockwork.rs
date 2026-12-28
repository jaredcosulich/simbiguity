//! Clockwork contact sounds: anchor escapement ticks synthesized from catalog
//! solids and modal vibrations.

use std::vec::Vec;

use simbiguity_audio::contact::{strike, Collision};
use simbiguity_audio::modal::{modes, Shape, Solid};
use simbiguity_audio::{AudioError, SAMPLE_RATE};

use crate::contact::{hit, limit, mix_into, MAX_MODES};

/// An anchor escapement ticking: a hardened-steel pallet (1.5 g effective
/// mass, 0.8 mm face radius) striking a brass escape wheel (44 × 44 mm,
/// 2 mm thick, catalog brass with arbor-mounted damping `η = 0.025`) near its
/// toothed rim at 0.8 m/s, followed 20 ms later by the softer "tock" of the
/// opposite pallet catching a tooth at 0.35 m/s.
pub fn tick_sound() -> Result<Vec<f32>, AudioError> {
    let brass = Solid::from_catalog("brass")?;
    let steel = Solid::from_catalog("steel")?;
    let mut mounted_brass = brass;
    // The wheel is riveted to its steel arbor and pivoted in frame plates,
    // damping its modes far faster than a free brass plate.
    mounted_brass.loss_factor = 0.025;
    let wheel = Shape::Plate {
        width: 0.044,
        depth: 0.044,
        thickness: 0.002,
    };
    let wheel_modes = modes(&wheel, &mounted_brass, [0.88, 0.5], MAX_MODES)?;
    let first = Collision {
        mass: 0.0015,
        radius: 0.0008,
        speed: 0.8,
        striker: steel,
        struck: brass,
    };
    let second = Collision {
        mass: 0.0015,
        radius: 0.0008,
        speed: 0.35,
        striker: steel,
        struck: brass,
    };
    let mut out = strike(&wheel_modes, &hit(&first, 0.5)?, 0.15, SAMPLE_RATE)?;
    let tock = strike(&wheel_modes, &hit(&second, 0.4)?, 0.13, SAMPLE_RATE)?;
    mix_into(&mut out, &tock, (0.020 * SAMPLE_RATE) as usize);
    out.truncate((0.15 * SAMPLE_RATE) as usize);
    Ok(limit(out))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::contact::latch_sound;

    fn peak(s: &[f32]) -> f32 {
        s.iter().fold(0.0_f32, |m, x| m.max(x.abs()))
    }

    /// Parseval frequency-weighted energy ratio `Σ(x[i] - x[i-1])² / Σ x[i]²`:
    /// higher values indicate a brighter high-frequency spectrum.
    fn spectral_brightness(s: &[f32]) -> f64 {
        let energy: f64 = s.iter().map(|&x| f64::from(x) * f64::from(x)).sum();
        let diff_energy: f64 = s
            .windows(2)
            .map(|w| {
                let d = f64::from(w[1]) - f64::from(w[0]);
                d * d
            })
            .sum();
        diff_energy / energy
    }

    /// Two calls to `tick_sound` produce bit-for-bit identical samples
    /// (required acceptance check pinning 1 for exact determinism).
    #[test]
    fn tick_sound_is_deterministic() {
        let a = tick_sound().unwrap();
        let b = tick_sound().unwrap();
        let matches = usize::from(a == b);
        assert_eq!(matches, 1);
    }

    /// The tick lasts 0.15 s at 44.1 kHz, has non-zero energy, and stays
    /// finite within the speaker's -1..=1 ceiling.
    #[test]
    fn tick_sound_is_finite_and_within_unit_bounds() {
        let s = tick_sound().unwrap();
        assert_eq!(s.len(), (0.15 * SAMPLE_RATE) as usize);
        assert!(s.iter().all(|x| x.is_finite() && (-1.0..=1.0).contains(x)));
        assert!(peak(&s) > 0.0 && peak(&s) <= 0.9 + 1e-6);
    }

    /// The initial 0.8 m/s pallet strike is louder than the 0.35 m/s
    /// opposite-pallet catch 20 ms later, and both windows carry sound.
    #[test]
    fn tick_sound_first_strike_is_louder_than_second() {
        let s = tick_sound().unwrap();
        let at = (0.020 * SAMPLE_RATE) as usize;
        let first_peak = peak(&s[..at]);
        let second_peak = peak(&s[at..at + at]);
        assert!(first_peak > 0.0);
        assert!(second_peak > 0.0);
        assert!(
            first_peak > second_peak,
            "expected first strike ({first_peak}) louder than second ({second_peak})"
        );
    }

    /// The small steel-on-brass escape wheel rings with a brighter spectrum
    /// than the door latch, whose oak-door knock adds low-frequency weight.
    #[test]
    fn tick_sound_is_brighter_than_latch_sound() {
        let tick = tick_sound().unwrap();
        let latch = latch_sound().unwrap();
        let tick_b = spectral_brightness(&tick);
        let latch_b = spectral_brightness(&latch);
        assert!(
            tick_b > latch_b,
            "expected tick brightness ({tick_b}) > latch brightness ({latch_b})"
        );
    }
}
