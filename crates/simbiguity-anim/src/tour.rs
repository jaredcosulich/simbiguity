//! Guided camera tours baked to fixed-rate pose streams over centripetal
//! Catmull-Rom splines.
//!
//! A [`CameraTour`] unwraps yaw angles to always take the shortest rotation,
//! clamps pitch to camera limits, re-times motion between stops by arc length
//! for constant speed, and bakes a deterministic pose stream at a chosen
//! sample rate (typically 60 Hz).

use alloc::string::String;
use alloc::vec::Vec;
use core::fmt;

use simbiguity_math::clamp_f64;

use crate::spline::{ArcLength, CatmullRom};

/// Maximum pitch magnitude (degrees) for first-person walk tours, matching
/// `FirstPersonCamera::default().max_pitch` (85°).
pub const WALK_MAX_PITCH_DEG: f64 = 85.0;

/// Minimum pitch elevation (degrees) for orbit tours, matching
/// `OrbitCamera::default().min_pitch` (0.05 rad).
pub const ORBIT_MIN_PITCH_DEG: f64 = 0.05 * 180.0 / core::f64::consts::PI;

/// Maximum pitch elevation (degrees) for orbit tours, matching
/// `OrbitCamera::default().max_pitch` (1.5 rad).
pub const ORBIT_MAX_PITCH_DEG: f64 = 1.5 * 180.0 / core::f64::consts::PI;

/// Number of arc-length table subdivisions per spline segment.
const ARC_SAMPLES_PER_SEGMENT: usize = 128;

/// Camera pose representation used by a [`CameraTour`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TourKind {
    /// First-person pose: `[x, y, z, yaw_deg, pitch_deg]`.
    Walk,
    /// Orbit camera pose: `[yaw_deg, pitch_deg, distance, target_y, 0.0]`.
    Orbit,
}

/// One timed keyframe in a [`CameraTour`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TourKey {
    /// Keyframe time in seconds (strictly increasing across keys).
    pub t: f64,
    /// Pose payload: `[x, y, z, yaw_deg, pitch_deg]` for [`TourKind::Walk`],
    /// or `[yaw_deg, pitch_deg, distance, target_y, 0.0]` for [`TourKind::Orbit`].
    pub pose: [f64; 5],
}

/// A named viewpoint along a [`CameraTour`] that holds its pose for a fixed
/// number of frames so temporal antialiasing and exposure can settle.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TourStop {
    /// Stable identifier (exposed as `data-tour-stop="<name>"` in the browser).
    pub name: String,
    /// Index into the tour's key list where the camera pauses.
    pub at_key: usize,
    /// Number of frames to hold at this viewpoint (clamped to at least 1).
    pub hold_frames: u32,
}

/// Validation errors returned by [`CameraTour::new`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TourError {
    /// Fewer than two keys were supplied.
    TooFewKeys,
    /// A key time or pose component was NaN or infinite.
    NonFiniteValue,
    /// Key times were negative or not strictly increasing.
    NonMonotonicTime,
    /// A stop referenced a key index out of bounds.
    InvalidStopKey,
    /// A stop had an empty name.
    EmptyStopName,
    /// An orbit key had a non-positive camera distance.
    InvalidOrbitDistance,
}

impl fmt::Display for TourError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::TooFewKeys => write!(f, "camera tour requires at least 2 keys"),
            Self::NonFiniteValue => write!(f, "camera tour key contains a non-finite value"),
            Self::NonMonotonicTime => write!(
                f,
                "camera tour key times must be >= 0 and strictly increasing"
            ),
            Self::InvalidStopKey => write!(f, "camera tour stop references an out-of-range key"),
            Self::EmptyStopName => write!(f, "camera tour stop name must not be empty"),
            Self::InvalidOrbitDistance => write!(f, "orbit camera tour distance must be > 0"),
        }
    }
}

/// Fixed-rate baked pose stream and stop frame ranges produced by [`CameraTour::bake`].
#[derive(Debug, Clone, PartialEq)]
pub struct BakedTour {
    /// One pose per frame at the baked sample rate.
    pub poses: Vec<[f64; 5]>,
    /// `(name, first_frame, last_frame)` inclusive frame ranges for each stop.
    pub stops: Vec<(String, usize, usize)>,
}

/// Unwraps `next` degrees relative to `prev` so each step rotates through
/// the shortest arc in `[-180°, +180°]`.
fn unwrap_yaw_deg(prev: f64, next: f64) -> f64 {
    let mut delta = (next - prev) % 360.0;
    if delta > 180.0 {
        delta -= 360.0;
    } else if delta < -180.0 {
        delta += 360.0;
    }
    prev + delta
}

fn clamp_pitch(kind: TourKind, pitch_deg: f64) -> f64 {
    match kind {
        TourKind::Walk => clamp_f64(pitch_deg, -WALK_MAX_PITCH_DEG, WALK_MAX_PITCH_DEG),
        TourKind::Orbit => clamp_f64(pitch_deg, ORBIT_MIN_PITCH_DEG, ORBIT_MAX_PITCH_DEG),
    }
}

fn round_usize(v: f64) -> usize {
    if !v.is_finite() || v <= 0.0 {
        0
    } else {
        (v + 0.5) as usize
    }
}

fn normalize_tour_keys(kind: TourKind, keys: Vec<TourKey>) -> Result<Vec<TourKey>, TourError> {
    if keys.len() < 2 {
        return Err(TourError::TooFewKeys);
    }

    let mut normalized = Vec::with_capacity(keys.len());
    let mut prev_t = -1.0;
    let mut prev_yaw: Option<f64> = None;

    for (idx, key) in keys.into_iter().enumerate() {
        if !key.t.is_finite() || !key.pose.iter().all(|v| v.is_finite()) {
            return Err(TourError::NonFiniteValue);
        }
        if idx == 0 {
            if key.t < 0.0 {
                return Err(TourError::NonMonotonicTime);
            }
        } else if key.t <= prev_t {
            return Err(TourError::NonMonotonicTime);
        }
        prev_t = key.t;

        let mut pose = key.pose;
        match kind {
            TourKind::Walk => {
                let yaw = match prev_yaw {
                    Some(py) => unwrap_yaw_deg(py, pose[3]),
                    None => pose[3],
                };
                prev_yaw = Some(yaw);
                pose[3] = yaw;
                pose[4] = clamp_pitch(kind, pose[4]);
            }
            TourKind::Orbit => {
                if pose[2] <= 0.0 {
                    return Err(TourError::InvalidOrbitDistance);
                }
                let yaw = match prev_yaw {
                    Some(py) => unwrap_yaw_deg(py, pose[0]),
                    None => pose[0],
                };
                prev_yaw = Some(yaw);
                pose[0] = yaw;
                pose[1] = clamp_pitch(kind, pose[1]);
                pose[4] = 0.0;
            }
        }
        normalized.push(TourKey { t: key.t, pose });
    }
    Ok(normalized)
}

/// A validated, arc-length-parameterised guided camera tour.
#[derive(Debug, Clone, PartialEq)]
pub struct CameraTour {
    kind: TourKind,
    keys: Vec<TourKey>,
    stops: Vec<TourStop>,
    walk_pos: Option<CatmullRom<3>>,
    walk_orient: Option<CatmullRom<2>>,
    orbit_spline: Option<CatmullRom<4>>,
    arc: ArcLength,
}

impl CameraTour {
    /// Validates `keys` and `stops`, unwraps yaw, clamps pitch, and builds the
    /// centripetal Catmull-Rom splines and arc-length table.
    pub fn new(
        kind: TourKind,
        keys: Vec<TourKey>,
        stops: Vec<TourStop>,
    ) -> Result<Self, TourError> {
        let normalized = normalize_tour_keys(kind, keys)?;

        for stop in &stops {
            if stop.name.trim().is_empty() {
                return Err(TourError::EmptyStopName);
            }
            if stop.at_key >= normalized.len() {
                return Err(TourError::InvalidStopKey);
            }
        }

        match kind {
            TourKind::Walk => {
                let pos_pts: Vec<[f64; 3]> = normalized
                    .iter()
                    .map(|k| [k.pose[0], k.pose[1], k.pose[2]])
                    .collect();
                let orient_pts: Vec<[f64; 2]> =
                    normalized.iter().map(|k| [k.pose[3], k.pose[4]]).collect();
                let walk_pos = CatmullRom::centripetal(&pos_pts);
                let walk_orient = CatmullRom::with_knots(&orient_pts, walk_pos.knots());
                let arc = ArcLength::build(&walk_pos, ARC_SAMPLES_PER_SEGMENT);
                Ok(Self {
                    kind,
                    keys: normalized,
                    stops,
                    walk_pos: Some(walk_pos),
                    walk_orient: Some(walk_orient),
                    orbit_spline: None,
                    arc,
                })
            }
            TourKind::Orbit => {
                let orbit_pts: Vec<[f64; 4]> = normalized
                    .iter()
                    .map(|k| [k.pose[0], k.pose[1], k.pose[2], k.pose[3]])
                    .collect();
                let orbit_spline = CatmullRom::centripetal(&orbit_pts);
                let arc = ArcLength::build(&orbit_spline, ARC_SAMPLES_PER_SEGMENT);
                Ok(Self {
                    kind,
                    keys: normalized,
                    stops,
                    walk_pos: None,
                    walk_orient: None,
                    orbit_spline: Some(orbit_spline),
                    arc,
                })
            }
        }
    }

    /// Tour camera kind ([`TourKind::Walk`] or [`TourKind::Orbit`]).
    pub fn kind(&self) -> TourKind {
        self.kind
    }

    /// Normalized keys (with unwrapped yaw and clamped pitch).
    pub fn keys(&self) -> &[TourKey] {
        &self.keys
    }

    /// Named stops along the tour.
    pub fn stops(&self) -> &[TourStop] {
        &self.stops
    }

    /// Travel duration in seconds from the first key to the last key (excluding stop holds).
    pub fn travel_duration(&self) -> f64 {
        let first = self.keys.first().map_or(0.0, |k| k.t);
        let last = self.keys.last().map_or(0.0, |k| k.t);
        (last - first).max(0.0)
    }

    /// Total spatial (walk) or parameter-space (orbit) arc length.
    pub fn total_arc_length(&self) -> f64 {
        self.arc.total_length()
    }

    fn key_u(&self, key_index: usize) -> f64 {
        if let Some(ref sp) = self.walk_pos {
            sp.key_u(key_index)
        } else if let Some(ref sp) = self.orbit_spline {
            sp.key_u(key_index)
        } else {
            0.0
        }
    }

    fn sample_at_u(&self, u: f64) -> [f64; 5] {
        match self.kind {
            TourKind::Walk => {
                let p = self.walk_pos.as_ref().map_or([0.0; 3], |s| s.sample(u));
                let o = self.walk_orient.as_ref().map_or([0.0; 2], |s| s.sample(u));
                [p[0], p[1], p[2], o[0], clamp_pitch(TourKind::Walk, o[1])]
            }
            TourKind::Orbit => {
                let o = self.orbit_spline.as_ref().map_or([0.0; 4], |s| s.sample(u));
                [
                    o[0],
                    clamp_pitch(TourKind::Orbit, o[1]),
                    o[2].max(1e-3),
                    o[3],
                    0.0,
                ]
            }
        }
    }

    /// Samples a pose along the span from `key_start` to `key_end` at
    /// arc-length fraction `frac ∈ [0.0, 1.0]`.
    pub fn sample_span(&self, key_start: usize, key_end: usize, frac: f64) -> [f64; 5] {
        let f = clamp_f64(frac, 0.0, 1.0);
        let ua = self.key_u(key_start);
        let ub = self.key_u(key_end);
        let sa = self.arc.distance_at_u(ua);
        let sb = self.arc.distance_at_u(ub);
        let u = if sb - sa > 1e-9 {
            self.arc.u_at_distance(sa + f * (sb - sa))
        } else {
            ua + f * (ub - ua)
        };
        self.sample_at_u(u)
    }

    /// Bakes the tour into a deterministic pose stream at `hz` frames per second.
    ///
    /// Between consecutive stops, motion is re-timed by arc length for constant
    /// speed. Each stop holds its exact key pose for `hold_frames` frames and
    /// records its inclusive `(name, first_frame, last_frame)` range.
    pub fn bake(&self, hz: u32) -> BakedTour {
        if hz == 0 || self.keys.len() < 2 {
            return BakedTour {
                poses: Vec::new(),
                stops: Vec::new(),
            };
        }

        // Order stops stably by key index.
        let mut ordered_stops: Vec<&TourStop> = self.stops.iter().collect();
        ordered_stops.sort_by_key(|s| s.at_key);

        // Collect unique key boundaries: 0, each stop's at_key, and last_key.
        let last_key = self.keys.len() - 1;
        let mut boundaries: Vec<usize> = Vec::with_capacity(ordered_stops.len() + 2);
        boundaries.push(0);
        for stop in &ordered_stops {
            if boundaries.last().copied() != Some(stop.at_key) {
                boundaries.push(stop.at_key);
            }
        }
        if boundaries.last().copied() != Some(last_key) {
            boundaries.push(last_key);
        }

        let mut poses: Vec<[f64; 5]> = Vec::new();
        let mut baked_stops: Vec<(String, usize, usize)> = Vec::with_capacity(ordered_stops.len());

        let emit_stops_at =
            |key_idx: usize,
             poses: &mut Vec<[f64; 5]>,
             baked_stops: &mut Vec<(String, usize, usize)>| {
                let key_pose = self.keys[key_idx].pose;
                for stop in &ordered_stops {
                    if stop.at_key != key_idx {
                        continue;
                    }
                    let hold = stop.hold_frames.max(1) as usize;
                    let first_frame = if poses.is_empty() {
                        poses.push(key_pose);
                        0
                    } else {
                        poses.len() - 1
                    };
                    for _ in 1..hold {
                        poses.push(key_pose);
                    }
                    let last_frame = poses.len() - 1;
                    baked_stops.push((stop.name.clone(), first_frame, last_frame));
                }
            };

        // Emit any stops placed on key 0 before the first travel span.
        emit_stops_at(0, &mut poses, &mut baked_stops);

        for pair in boundaries.windows(2) {
            let k_a = pair[0];
            let k_b = pair[1];
            let dt = (self.keys[k_b].t - self.keys[k_a].t).max(0.0);
            let n = round_usize(dt * f64::from(hz)).max(1);
            let start_step = if poses.is_empty() { 0 } else { 1 };
            for step in start_step..=n {
                let frac = (step as f64) / (n as f64);
                let pose = if step == 0 {
                    self.keys[k_a].pose
                } else if step == n {
                    self.keys[k_b].pose
                } else {
                    self.sample_span(k_a, k_b, frac)
                };
                poses.push(pose);
            }
            emit_stops_at(k_b, &mut poses, &mut baked_stops);
        }

        BakedTour {
            poses,
            stops: baked_stops,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use simbiguity_math::float::sqrt;

    fn dist3(a: [f64; 5], b: [f64; 5]) -> f64 {
        let dx = b[0] - a[0];
        let dy = b[1] - a[1];
        let dz = b[2] - a[2];
        sqrt(dx * dx + dy * dy + dz * dz)
    }

    /// Hand-computed 4 m square walked at 1 m/s reaches corners at t = 4 s, 8 s, and 12 s.
    #[test]
    fn tour_square_reaches_corners_on_time() {
        let keys = alloc::vec![
            TourKey {
                t: 0.0,
                pose: [0.0, 1.6, 0.0, 0.0, 0.0]
            },
            TourKey {
                t: 4.0,
                pose: [4.0, 1.6, 0.0, 90.0, 0.0]
            },
            TourKey {
                t: 8.0,
                pose: [4.0, 1.6, 4.0, 180.0, 0.0]
            },
            TourKey {
                t: 12.0,
                pose: [0.0, 1.6, 4.0, 270.0, 0.0]
            },
            TourKey {
                t: 16.0,
                pose: [0.0, 1.6, 0.0, 360.0, 0.0]
            },
        ];
        let stops = alloc::vec![
            TourStop {
                name: String::from("c1"),
                at_key: 1,
                hold_frames: 1
            },
            TourStop {
                name: String::from("c2"),
                at_key: 2,
                hold_frames: 1
            },
            TourStop {
                name: String::from("c3"),
                at_key: 3,
                hold_frames: 1
            },
        ];
        let tour = CameraTour::new(TourKind::Walk, keys, stops).expect("valid square tour");
        let hz = 60u32;
        let baked = tour.bake(hz);

        for (expected_t, corner_pose) in [
            (4.0_f64, [4.0, 1.6, 0.0, 90.0, 0.0]),
            (8.0_f64, [4.0, 1.6, 4.0, 180.0, 0.0]),
            (12.0_f64, [0.0, 1.6, 4.0, 270.0, 0.0]),
        ] {
            let mut best_frame = 0usize;
            let mut best_dist = f64::INFINITY;
            for (idx, &pose) in baked.poses.iter().enumerate() {
                let d = dist3(pose, corner_pose);
                if d < best_dist {
                    best_dist = d;
                    best_frame = idx;
                }
            }
            let reached_t = best_frame as f64 / f64::from(hz);
            assert!(
                (reached_t - expected_t).abs() <= 0.01,
                "expected corner at t={expected_t} s, reached at {reached_t} s (dist={best_dist})"
            );
            assert!(best_dist <= 1e-12);
        }
    }

    /// Arc-length re-timing maintains constant spatial speed (<= 2% deviation) between stops.
    #[test]
    fn tour_arc_length_speed_is_constant() {
        let keys = alloc::vec![
            TourKey {
                t: 0.0,
                pose: [0.0, 1.6, 0.0, 0.0, 0.0]
            },
            TourKey {
                t: 1.0,
                pose: [0.4, 1.6, 0.2, 15.0, -5.0]
            },
            TourKey {
                t: 6.0,
                pose: [5.5, 1.6, 1.8, 45.0, -10.0]
            },
            TourKey {
                t: 10.0,
                pose: [8.0, 1.6, 6.0, 90.0, -5.0]
            },
        ];
        let tour = CameraTour::new(TourKind::Walk, keys, Vec::new()).expect("valid tour");
        let baked = tour.bake(60);
        let mut speeds = Vec::with_capacity(baked.poses.len().saturating_sub(1));
        for w in baked.poses.windows(2) {
            speeds.push(dist3(w[0], w[1]) * 60.0);
        }
        let mean = speeds.iter().sum::<f64>() / (speeds.len() as f64);
        let max_rel_dev = speeds
            .iter()
            .map(|&v| ((v - mean) / mean).abs())
            .fold(0.0_f64, f64::max);
        assert!(
            max_rel_dev <= 0.02,
            "expected relative speed deviation <= 0.02, got {max_rel_dev}"
        );
    }

    /// Yaw unwrapping turns 350° -> 10° by +20° rather than -340°.
    #[test]
    fn tour_yaw_takes_short_way_round() {
        let keys = alloc::vec![
            TourKey {
                t: 0.0,
                pose: [0.0, 1.6, 0.0, 350.0, 0.0]
            },
            TourKey {
                t: 2.0,
                pose: [2.0, 1.6, 0.0, 10.0, 0.0]
            },
        ];
        let tour = CameraTour::new(TourKind::Walk, keys, Vec::new()).expect("valid yaw tour");
        let delta = tour.keys()[1].pose[3] - tour.keys()[0].pose[3];
        assert!(
            (delta - 20.0).abs() <= 1e-9,
            "expected +20 deg yaw turn from 350 to 10, got {delta}"
        );
    }

    /// Validation rejects bad keys/stops and clamps walk/orbit pitch to camera limits.
    #[test]
    fn tour_validates_inputs_and_clamps_orbit_pitch() {
        assert_eq!(
            CameraTour::new(TourKind::Walk, Vec::new(), Vec::new()).unwrap_err(),
            TourError::TooFewKeys
        );
        assert_eq!(
            CameraTour::new(
                TourKind::Walk,
                alloc::vec![
                    TourKey {
                        t: 0.0,
                        pose: [0.0, 0.0, 0.0, 0.0, 0.0]
                    },
                    TourKey {
                        t: 0.0,
                        pose: [1.0, 0.0, 0.0, 0.0, 0.0]
                    },
                ],
                Vec::new()
            )
            .unwrap_err(),
            TourError::NonMonotonicTime
        );
        assert_eq!(
            CameraTour::new(
                TourKind::Orbit,
                alloc::vec![
                    TourKey {
                        t: 0.0,
                        pose: [0.0, 20.0, 0.0, 0.0, 0.0]
                    },
                    TourKey {
                        t: 1.0,
                        pose: [90.0, 20.0, 2.0, 0.0, 0.0]
                    },
                ],
                Vec::new()
            )
            .unwrap_err(),
            TourError::InvalidOrbitDistance
        );

        let orbit = CameraTour::new(
            TourKind::Orbit,
            alloc::vec![
                TourKey {
                    t: 0.0,
                    pose: [0.0, -50.0, 5.0, 1.0, 99.0]
                },
                TourKey {
                    t: 2.0,
                    pose: [180.0, 120.0, 5.0, 1.0, 99.0]
                },
            ],
            alloc::vec![TourStop {
                name: String::from("end"),
                at_key: 1,
                hold_frames: 5
            }],
        )
        .expect("valid orbit tour");
        assert!((orbit.keys()[0].pose[1] - ORBIT_MIN_PITCH_DEG).abs() < 1e-12);
        assert!((orbit.keys()[1].pose[1] - ORBIT_MAX_PITCH_DEG).abs() < 1e-12);
        assert_eq!(orbit.kind(), TourKind::Orbit);
        assert!((orbit.travel_duration() - 2.0).abs() < 1e-12);
        assert!(orbit.total_arc_length() > 0.0);
        let baked = orbit.bake(60);
        assert_eq!(baked.stops.len(), 1);
        assert_eq!(baked.stops[0].0, "end");
        assert_eq!(baked.stops[0].2 - baked.stops[0].1 + 1, 5);
    }

    /// `CameraTour::sample_span` interpolates by arc-length fraction between arbitrary keys.
    #[test]
    fn sample_span_evaluates_endpoints_and_arc_midpoint() {
        let keys = alloc::vec![
            TourKey {
                t: 0.0,
                pose: [0.0, 1.6, 0.0, 0.0, 0.0]
            },
            TourKey {
                t: 4.0,
                pose: [4.0, 1.6, 0.0, 80.0, -10.0]
            },
        ];
        let tour = CameraTour::new(TourKind::Walk, keys, Vec::new()).expect("valid tour");
        let start = tour.sample_span(0, 1, 0.0);
        let mid = tour.sample_span(0, 1, 0.5);
        let end = tour.sample_span(0, 1, 1.0);
        assert!((start[0] - 0.0).abs() < 1e-9);
        assert!((mid[0] - 2.0).abs() < 1e-3);
        assert!((end[0] - 4.0).abs() < 1e-9);
        assert!((end[3] - 80.0).abs() < 1e-9);
    }
}
