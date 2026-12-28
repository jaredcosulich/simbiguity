//! General Hertz-contact strike synthesis from explicit mass, radius and
//! closing speed, shared with [`crate::contact::drop_sound`].

use std::vec::Vec;

use simbiguity_audio::contact::{strike, Collision};
use simbiguity_audio::modal::{modes, Shape, Solid};
use simbiguity_audio::{AudioError, SAMPLE_RATE};

use crate::contact::{checked_in, hit, mix_into, MAX_MODES, PEAK, RESTITUTION};

/// Duration of a single physics-driven contact strike, seconds.
const STRIKE_SECONDS: f64 = 0.35;

/// Effective contact/radiation damping for a struck sphere so its metallic
/// clack decays cleanly inside [`STRIKE_SECONDS`] without a cutoff click.
const SPHERE_LOSS_FLOOR: f64 = 0.008;

/// Knee for smooth monotonic loudness compression so faster impacts remain
/// strictly louder across the full dynamic range without clipping or harmonic
/// distortion.
const SOFT_LIMIT_KNEE: f32 = 5.0;

/// One ringing modal body excited by a Hertz contact strike.
pub(crate) struct ModalBody<'a> {
    pub shape: &'a Shape,
    pub solid: &'a Solid,
    pub strike: [f64; 2],
}

/// The oak floor plate shared by [`crate::contact::drop_sound`]'s fitted floor
/// and [`strike_sound`]'s ball–floor impacts: shape, strike point and fitted loss.
pub(crate) fn oak_floor_plate() -> (Shape, [f64; 2], f64) {
    (
        Shape::Plate {
            width: 2.0,
            depth: 1.5,
            thickness: 0.022,
        },
        [0.37, 0.41],
        0.05,
    )
}

/// Synthesizes a Hertz-contact strike between `collision.striker` and
/// `collision.struck`, exciting `primary` and (if present) `secondary`
/// modal bodies for `seconds`. Returns un-limited samples so callers can
/// apply either hard limiting ([`crate::contact::limit`]) or monotonic compression.
pub(crate) fn synthesize_strike_raw(
    collision: &Collision,
    restitution: f64,
    primary: &ModalBody<'_>,
    secondary: Option<&ModalBody<'_>>,
    seconds: f64,
) -> Result<Vec<f32>, AudioError> {
    let hit = hit(collision, restitution)?;
    let body = modes(primary.shape, primary.solid, primary.strike, MAX_MODES)?;
    let mut out = strike(&body, &hit, seconds, SAMPLE_RATE)?;
    if let Some(sec) = secondary {
        let own = modes(sec.shape, sec.solid, sec.strike, MAX_MODES)?;
        mix_into(&mut out, &strike(&own, &hit, seconds, SAMPLE_RATE)?, 0);
    }
    Ok(out)
}

/// Uniformly scales `s` by `PEAK / (peak + SOFT_LIMIT_KNEE)` when non-silent.
/// Because every sample shares one scalar factor, the spectral shape is
/// untouched while peak and RMS grow strictly monotonically with raw amplitude.
fn soft_limit(mut s: Vec<f32>) -> Vec<f32> {
    let peak = s.iter().fold(0.0_f32, |m, x| m.max(x.abs()));
    if peak > 0.0 {
        let k = PEAK / (peak + SOFT_LIMIT_KNEE);
        s.iter_mut().for_each(|x| *x *= k);
    }
    s
}

/// Hertz-contact strike of `striker_id` hitting `struck_id` (catalog material
/// ids) with effective `mass` kg, contact `radius` m and closing `speed` m/s.
///
/// When both materials match (e.g. steel ball on steel ball), both bodies ring
/// as spheres of the given radius; when they differ (e.g. steel ball on oak
/// floor), the struck body is the fitted oak floor plate shared with
/// [`crate::contact::drop_sound`] and the striker rings as a sphere.
pub fn strike_sound(
    striker_id: &str,
    struck_id: &str,
    mass: f64,
    radius: f64,
    speed: f64,
) -> Result<Vec<f32>, AudioError> {
    let mass = checked_in(mass, f64::MIN_POSITIVE, 1.0e6, "mass")?;
    let radius = checked_in(radius, f64::MIN_POSITIVE, 100.0, "radius")?;
    let speed = checked_in(speed, f64::MIN_POSITIVE, 1.0e4, "impact speed")?;
    let striker = Solid::from_catalog(striker_id)?;
    let struck = Solid::from_catalog(struck_id)?;
    let collision = Collision {
        mass,
        radius,
        speed,
        striker,
        struck,
    };

    let modal_r = radius.max(0.01);
    let ball_shape = Shape::Ring {
        radius: modal_r,
        thickness: 0.25 * modal_r,
    };
    let mut striker_ring = striker;
    striker_ring.loss_factor = striker_ring.loss_factor.max(SPHERE_LOSS_FLOOR);

    let raw = if striker_id == struck_id {
        let ball = ModalBody {
            shape: &ball_shape,
            solid: &striker_ring,
            strike: [0.0, 0.0],
        };
        synthesize_strike_raw(&collision, RESTITUTION, &ball, Some(&ball), STRIKE_SECONDS)?
    } else {
        let (floor_shape, floor_strike, oak_loss) = oak_floor_plate();
        let mut floor_solid = struck;
        floor_solid.loss_factor = if struck_id == "oak" {
            oak_loss
        } else {
            floor_solid.loss_factor.max(0.02)
        };
        let floor = ModalBody {
            shape: &floor_shape,
            solid: &floor_solid,
            strike: floor_strike,
        };
        let ball = ModalBody {
            shape: &ball_shape,
            solid: &striker_ring,
            strike: [0.0, 0.0],
        };
        synthesize_strike_raw(&collision, RESTITUTION, &floor, Some(&ball), STRIKE_SECONDS)?
    };
    Ok(soft_limit(raw))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::contact::{drop_sound, fall_speed, limit};
    use simbiguity_audio::modal::Ends;

    fn rms(s: &[f32]) -> f64 {
        let sum: f64 = s.iter().map(|&x| f64::from(x) * f64::from(x)).sum();
        (sum / s.len().max(1) as f64).sqrt()
    }

    fn peak(s: &[f32]) -> f32 {
        s.iter().fold(0.0_f32, |m, x| m.max(x.abs()))
    }

    /// Mean squared first difference divided by mean squared amplitude:
    /// proportional to the power-weighted mean squared frequency (brightness).
    fn brightness(s: &[f32]) -> f64 {
        let energy: f64 = s.iter().map(|&x| f64::from(x) * f64::from(x)).sum();
        if energy == 0.0 {
            return 0.0;
        }
        let diff_energy: f64 = s
            .windows(2)
            .map(|w| {
                let d = f64::from(w[1] - w[0]);
                d * d
            })
            .sum();
        diff_energy / energy
    }

    /// `drop_sound` after factoring out `synthesize_strike_raw` produces
    /// bit-identical samples (max difference 0.0) to the direct `modes` +
    /// `strike` + `mix_into` + `limit` path.
    #[test]
    fn drop_sound_unchanged_by_strike_refactor() {
        let key_shape = Shape::Bar {
            length: 0.055,
            thickness: 0.002,
            ends: Ends::Free,
        };
        let oak_table = Shape::Plate {
            width: 1.2,
            depth: 0.8,
            thickness: 0.03,
        };
        let brass = Solid::from_catalog("brass").unwrap();
        let oak = Solid::from_catalog("oak").unwrap();
        let c = Collision {
            mass: 0.008,
            radius: 0.001,
            speed: fall_speed(0.5).unwrap(),
            striker: brass,
            struck: oak,
        };
        let h = hit(&c, RESTITUTION).unwrap();
        let mut expected = strike(
            &modes(&oak_table, &oak, [0.37, 0.41], MAX_MODES).unwrap(),
            &h,
            1.5,
            SAMPLE_RATE,
        )
        .unwrap();
        let own = strike(
            &modes(&key_shape, &brass, [0.05, 0.0], MAX_MODES).unwrap(),
            &h,
            1.5,
            SAMPLE_RATE,
        )
        .unwrap();
        mix_into(&mut expected, &own, 0);
        let expected = limit(expected);

        let actual = drop_sound(0, 0, 0.5).unwrap();
        assert_eq!(actual.len(), expected.len());
        let max_diff = actual
            .iter()
            .zip(&expected)
            .map(|(a, b)| (a - b).abs())
            .fold(0.0_f32, f32::max);
        assert_eq!(max_diff, 0.0);
    }

    /// Identical arguments produce bit-for-bit identical strike waveforms.
    #[test]
    fn strike_sound_is_deterministic() {
        let a = strike_sound("steel", "steel", 0.5, 0.1, 2.0).unwrap();
        let b = strike_sound("steel", "steel", 0.5, 0.1, 2.0).unwrap();
        assert_eq!(a, b);
        assert_eq!(a.len(), (STRIKE_SECONDS * SAMPLE_RATE) as usize);
        assert!(peak(&a) > 0.0 && peak(&a) <= PEAK);
    }

    /// A faster strike shortens Hertz contact time and raises impulse, so it
    /// is strictly louder AND brighter than a slower strike for both ball–ball
    /// and ball–floor impacts.
    #[test]
    fn faster_strike_is_louder_and_brighter() {
        for (striker, struck, mass) in [("steel", "steel", 0.5), ("steel", "oak", 1.0)] {
            let slow = strike_sound(striker, struck, mass, 0.1, 0.5).unwrap();
            let fast = strike_sound(striker, struck, mass, 0.1, 5.0).unwrap();
            assert!(
                peak(&fast) > peak(&slow) && rms(&fast) > rms(&slow),
                "{striker}/{struck}: fast should be louder: peak {} vs {}, rms {} vs {}",
                peak(&fast),
                peak(&slow),
                rms(&fast),
                rms(&slow)
            );
            assert!(
                brightness(&fast) > brightness(&slow),
                "{striker}/{struck}: fast should be brighter: {} vs {}",
                brightness(&fast),
                brightness(&slow)
            );
        }
    }

    /// Zero, negative, non-finite inputs and unknown catalog material ids are refused.
    #[test]
    fn strike_sound_refuses_invalid_inputs() {
        assert!(strike_sound("steel", "oak", 1.0, 0.1, 0.0).is_err());
        assert!(strike_sound("steel", "oak", 1.0, 0.1, -1.0).is_err());
        assert!(strike_sound("steel", "oak", 1.0, 0.1, f64::NAN).is_err());
        assert!(strike_sound("steel", "oak", 1.0, 0.1, f64::INFINITY).is_err());
        assert!(strike_sound("steel", "oak", 0.0, 0.1, 1.0).is_err());
        assert!(strike_sound("steel", "oak", 1.0, 0.0, 1.0).is_err());
        assert!(strike_sound("unobtanium", "oak", 1.0, 0.1, 1.0).is_err());
        assert!(strike_sound("steel", "unobtanium", 1.0, 0.1, 1.0).is_err());
    }
}
