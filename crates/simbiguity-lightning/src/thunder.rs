//! Thunder arrival timing and acoustic rumble profiles.
//!
//! Computes acoustic propagation delay from a strike point or full 3D branch
//! geometry to a listener (`distance / 343 m/s` in dry air at 20 °C), returning
//! plain numbers that a caller can hand directly to `simbiguity-audio` without
//! any engine-to-engine dependency.

use simbiguity_math::Vec3;

use crate::dbm::BranchSegment;
use crate::error::LightningError;

/// Standard speed of sound in dry air at 20 °C, in m/s (Rakov & Uman 2003).
pub const SPEED_OF_SOUND_M_S: f64 = 343.0;

/// Summary of thunder arrival timing and rumble envelope at a listener position.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ThunderProfile {
    /// Arrival time of the first acoustic clap (nearest channel segment), in seconds.
    pub first_arrival_s: f64,
    /// Arrival time of the trailing acoustic rumble (farthest channel segment), in seconds.
    pub last_arrival_s: f64,
    /// Total rumble duration (`last_arrival_s - first_arrival_s`), in seconds.
    pub duration_s: f64,
    /// Distance from listener to the nearest channel point, in metres.
    pub nearest_distance_m: f64,
    /// Relative acoustic pressure amplitude at the nearest point (`1 / max(d, 1)`).
    pub peak_amplitude: f64,
}

/// Thunder arrival delay in seconds from `strike` to `listener` at [`SPEED_OF_SOUND_M_S`] (343 m/s).
///
/// ```
/// use simbiguity_lightning::thunder::thunder_delay;
/// use simbiguity_math::Vec3;
///
/// let delay = thunder_delay(Vec3::new(0.0, 0.0, 0.0), Vec3::new(1029.0, 0.0, 0.0));
/// assert!((delay - 3.0).abs() < 1e-12);
/// ```
pub fn thunder_delay(strike: Vec3, listener: Vec3) -> f64 {
    (strike - listener).length() / SPEED_OF_SOUND_M_S
}

/// Thunder arrival delay in seconds using a custom speed of sound `speed_of_sound` (m/s).
pub fn thunder_delay_at_speed(
    strike: Vec3,
    listener: Vec3,
    speed_of_sound: f64,
) -> Result<f64, LightningError> {
    if !speed_of_sound.is_finite() || speed_of_sound <= 0.0 {
        return Err(LightningError::InvalidSpeedOfSound {
            speed: speed_of_sound,
        });
    }
    Ok((strike - listener).length() / speed_of_sound)
}

/// Computes the acoustic thunder profile across all segments of a lightning bolt.
///
/// Each segment radiates a shock wave along its midpoint; the closest segment
/// sets the initial sharp clap (`first_arrival_s`) while higher segments along
/// the channel arrive later, creating the extended rolling thunder (`duration_s`).
pub fn thunder_profile(segments: &[BranchSegment], listener: Vec3) -> ThunderProfile {
    if segments.is_empty() {
        return ThunderProfile {
            first_arrival_s: 0.0,
            last_arrival_s: 0.0,
            duration_s: 0.0,
            nearest_distance_m: 0.0,
            peak_amplitude: 0.0,
        };
    }

    let mut min_dist = f64::INFINITY;
    let mut max_dist = 0.0_f64;

    for seg in segments {
        let mid = (seg.from + seg.to) * 0.5;
        let d = (mid - listener).length();
        if d < min_dist {
            min_dist = d;
        }
        if d > max_dist {
            max_dist = d;
        }
    }

    let first_arrival_s = min_dist / SPEED_OF_SOUND_M_S;
    let last_arrival_s = max_dist / SPEED_OF_SOUND_M_S;
    let peak_amplitude = 1.0 / min_dist.max(1.0);

    ThunderProfile {
        first_arrival_s,
        last_arrival_s,
        duration_s: (last_arrival_s - first_arrival_s).max(0.0),
        nearest_distance_m: min_dist,
        peak_amplitude,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Verifies that thunder delay at 1029 m equals exactly 3.0 s at 343 m/s.
    #[test]
    fn thunder_delay_at_1029_m() {
        let strike = Vec3::new(0.0, 0.0, 0.0);
        let listener = Vec3::new(1029.0, 0.0, 0.0);
        let delay = thunder_delay(strike, listener);
        assert!(
            (delay - 3.0).abs() <= 1e-9,
            "expected 3.0 s at 1029 m, got {delay}"
        );
    }

    /// Verifies custom speed-of-sound calculation and rejection of non-positive sound speeds.
    #[test]
    fn thunder_delay_custom_speed_and_errors() {
        let d = thunder_delay_at_speed(Vec3::new(0.0, 0.0, 0.0), Vec3::new(0.0, 340.0, 0.0), 340.0)
            .expect("valid speed");
        assert!((d - 1.0).abs() < 1e-12);
        assert_eq!(
            thunder_delay_at_speed(Vec3::ZERO, Vec3::ZERO, 0.0).unwrap_err(),
            LightningError::InvalidSpeedOfSound { speed: 0.0 }
        );
        assert_eq!(
            thunder_delay_at_speed(Vec3::ZERO, Vec3::ZERO, -343.0).unwrap_err(),
            LightningError::InvalidSpeedOfSound { speed: -343.0 }
        );
    }

    /// Verifies earliest arrival, rumble duration, and peak amplitude across bolt segments.
    #[test]
    fn thunder_profile_measures_rumble_duration() {
        let empty = thunder_profile(&[], Vec3::ZERO);
        assert_eq!(empty.duration_s, 0.0);
        assert_eq!(empty.peak_amplitude, 0.0);

        let segs = [
            BranchSegment {
                from: Vec3::new(0.0, 0.0, 0.0),
                to: Vec3::new(0.0, 0.0, 0.0),
                from_cell: [0, 0, 0],
                to_cell: [0, 0, 0],
                current: 1.0,
                parent: None,
                step_index: 1,
                is_main_channel: true,
            },
            BranchSegment {
                from: Vec3::new(0.0, 686.0, 0.0),
                to: Vec3::new(0.0, 686.0, 0.0),
                from_cell: [0, 1, 0],
                to_cell: [0, 2, 0],
                current: 1.0,
                parent: Some(0),
                step_index: 2,
                is_main_channel: true,
            },
        ];
        let profile = thunder_profile(&segs, Vec3::new(0.0, 0.0, 0.0));
        assert!((profile.first_arrival_s - 0.0).abs() < 1e-12);
        assert!((profile.last_arrival_s - 2.0).abs() < 1e-12);
        assert!((profile.duration_s - 2.0).abs() < 1e-12);
        assert!((profile.peak_amplitude - 1.0).abs() < 1e-12);
    }
}
