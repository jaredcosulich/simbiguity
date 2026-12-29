//! The "tap the table" scenes: everyday objects dropped, slid and rolled,
//! each described by its material, shape and mass and turned into sound by
//! [`simbiguity_audio::modal`] and [`simbiguity_audio::contact`].
//!
//! Objects (index → what it is):
//! 0. a brass key, a free bar 55 mm long and 2 mm thick, 8 g;
//! 1. a copper coin, a 24 mm square plate 1.8 mm thick, 7.5 g;
//! 2. a book, a paper block 230 × 150 × 30 mm, 1 kg;
//! 3. a 2 cm steel ball, 33 g, whose own modes are far above hearing.
//!
//! Surfaces (index → what is struck and what rings):
//! 0. an oak table top, 1.2 × 0.8 m, 30 mm thick;
//! 1. a slate tile, 40 cm square, 15 mm thick;
//! 2. a wool rug over an oak floor (2 × 1.5 m between joists): the contact
//!    is with the soft rug, but it is the floor underneath that rings.

use std::vec::Vec;

use simbiguity_audio::contact::{
    rolling_contact_width, strike, surface_drive_along, Collision, Hit, Slide, REFERENCE_ROUGHNESS,
};
use simbiguity_audio::modal::{drive_moving, modes, Ends, Mode, Shape, Solid};
use simbiguity_audio::{AudioError, SAMPLE_RATE};
use simbiguity_math::float::sin;

use crate::strike::{synthesize_strike_raw, ModalBody};
use crate::G;

/// Names of the objects, in index order.
pub const OBJECTS: [&str; 4] = ["key", "coin", "book", "ball"];
/// Names of the surfaces, in index order.
pub const SURFACES: [&str; 3] = ["oak table", "slate tile", "rug on an oak floor"];

/// Modes kept for each ringing body.
pub(crate) const MAX_MODES: usize = 24;
/// Length of a dropped object's sound, s.
const DROP_SECONDS: f64 = 1.5;
/// Fraction of the approach speed an object bounces back with, for the
/// impulse `m·v·(1 + e)`.
pub(crate) const RESTITUTION: f64 = 0.5;
/// The loudest sample handed to the page; louder mixes are scaled down to
/// it, quieter ones are left alone so a rug stays quieter than oak.
pub(crate) const PEAK: f32 = 0.9;

struct Object {
    solid: &'static str,
    shape: Shape,
    strike: [f64; 2],
    mass: f64,
    radius: f64,
    rings: bool,
}

fn object(i: u32) -> Result<Object, AudioError> {
    Ok(match i {
        0 => Object {
            solid: "brass",
            shape: Shape::Bar {
                length: 0.055,
                thickness: 0.002,
                ends: Ends::Free,
            },
            strike: [0.05, 0.0],
            mass: 0.008,
            radius: 0.001,
            rings: true,
        },
        1 => Object {
            solid: "copper",
            shape: Shape::Plate {
                width: 0.024,
                depth: 0.024,
                thickness: 0.0018,
            },
            strike: [0.2, 0.3],
            mass: 0.0075,
            radius: 0.001,
            rings: true,
        },
        2 => Object {
            solid: "paper",
            shape: Shape::Plate {
                width: 0.23,
                depth: 0.15,
                thickness: 0.03,
            },
            strike: [0.1, 0.1],
            mass: 1.0,
            radius: 0.05,
            rings: true,
        },
        3 => Object {
            solid: "steel",
            shape: Shape::Ring {
                radius: 0.01,
                thickness: 0.01,
            },
            strike: [0.0, 0.0],
            mass: 0.033,
            radius: 0.01,
            rings: false,
        },
        _ => return Err(AudioError::InvalidParameter("object index")),
    })
}

struct Surface {
    contact: &'static str,
    body: &'static str,
    shape: Shape,
    strike: [f64; 2],
    /// A loss factor replacing the material's when the body is built in.
    fitted_loss: Option<f64>,
}

impl Surface {
    /// The ringing body's material, with any fitted damping applied.
    fn body_solid(&self) -> Result<Solid, AudioError> {
        let mut solid = Solid::from_catalog(self.body)?;
        if let Some(eta) = self.fitted_loss {
            solid.loss_factor = eta;
        }
        Ok(solid)
    }
}

fn surface(i: u32) -> Result<Surface, AudioError> {
    Ok(match i {
        0 => Surface {
            contact: "oak",
            body: "oak",
            shape: Shape::Plate {
                width: 1.2,
                depth: 0.8,
                thickness: 0.03,
            },
            strike: [0.37, 0.41],
            fitted_loss: None,
        },
        1 => Surface {
            contact: "slate",
            body: "slate",
            shape: Shape::Plate {
                width: 0.4,
                depth: 0.4,
                thickness: 0.015,
            },
            strike: [0.37, 0.41],
            fitted_loss: None,
        },
        2 => Surface {
            contact: "wool-carpet",
            body: "oak",
            shape: Shape::Plate {
                width: 2.0,
                depth: 1.5,
                thickness: 0.022,
            },
            strike: [0.37, 0.41],
            // A fitted floor loses energy into its joists and nails as well
            // as inside the wood: an estimate, five times bare oak's.
            fitted_loss: Some(0.05),
        },
        _ => return Err(AudioError::InvalidParameter("surface index")),
    })
}

/// Adds `b` into `a` sample by sample (lengths may differ).
pub(crate) fn mix_into(a: &mut Vec<f32>, b: &[f32], offset: usize) {
    if a.len() < offset + b.len() {
        a.resize(offset + b.len(), 0.0);
    }
    for (slot, &x) in a[offset..].iter_mut().zip(b) {
        *slot += x;
    }
}

/// Scales `s` down so its loudest sample is at most [`PEAK`].
pub(crate) fn limit(mut s: Vec<f32>) -> Vec<f32> {
    let peak = s.iter().fold(0.0_f32, |m, x| m.max(x.abs()));
    if peak > PEAK {
        let k = PEAK / peak;
        s.iter_mut().for_each(|x| *x *= k);
    }
    s
}

/// `value` if it is a finite number in `lo..=hi`, otherwise refused as the
/// bad parameter `what`. Every scene checks its inputs with it.
pub(crate) fn checked_in(
    value: f64,
    lo: f64,
    hi: f64,
    what: &'static str,
) -> Result<f64, AudioError> {
    if value.is_finite() && (lo..=hi).contains(&value) {
        Ok(value)
    } else {
        Err(AudioError::InvalidParameter(what))
    }
}

/// The speed, m/s, of something dropped from `height` m when it lands:
/// `v = √(2·g·h)`, about 3.1 m/s from half a metre. Zero, negative and
/// non-finite heights are refused.
pub fn fall_speed(height: f64) -> Result<f64, AudioError> {
    let h = checked_in(height, f64::MIN_POSITIVE, f64::MAX, "drop height")?;
    Ok((2.0 * G * h).sqrt())
}

/// The [`Hit`] of `collision` when the striker bounces back with
/// `restitution` of its speed: impulse `m·v·(1 + e)` (it is stopped, then
/// pushed back), lasting Hertz's contact time.
pub(crate) fn hit(collision: &Collision, restitution: f64) -> Result<Hit, AudioError> {
    Ok(Hit {
        impulse: collision.mass * collision.speed * (1.0 + restitution),
        contact_time: collision.contact_time()?,
    })
}

/// The sound of object `obj` dropped from `height` m onto surface `surf`:
/// the object's own modes and the surface's, both struck by one Hertz
/// contact between the object and the surface's top layer.
pub fn drop_sound(obj: u32, surf: u32, height: f64) -> Result<Vec<f32>, AudioError> {
    let o = object(obj)?;
    let s = surface(surf)?;
    let striker = Solid::from_catalog(o.solid)?;
    let collision = Collision {
        mass: o.mass,
        radius: o.radius,
        speed: fall_speed(height)?,
        striker,
        struck: Solid::from_catalog(s.contact)?,
    };
    let body_solid = s.body_solid()?;
    let primary = ModalBody {
        shape: &s.shape,
        solid: &body_solid,
        strike: s.strike,
    };
    let secondary = o.rings.then_some(ModalBody {
        shape: &o.shape,
        solid: &striker,
        strike: o.strike,
    });
    Ok(limit(synthesize_strike_raw(
        &collision,
        RESTITUTION,
        &primary,
        secondary.as_ref(),
        DROP_SECONDS,
    )?))
}

/// A door latch clicking shut — and equally a ratchet pawl clicking over a
/// steel tooth: a thin brass spring tongue, clamped at one end, snapped by
/// the steel strike plate, with the knock of the oak door against its frame
/// a moment later.
pub fn latch_sound() -> Result<Vec<f32>, AudioError> {
    let brass = Solid::from_catalog("brass")?;
    let steel = Solid::from_catalog("steel")?;
    let oak = Solid::from_catalog("oak")?;
    let tongue = Shape::Bar {
        length: 0.025,
        thickness: 0.0012,
        ends: Ends::Clamped,
    };
    let click = Collision {
        mass: 0.004,
        radius: 0.0005,
        speed: 0.6,
        striker: steel,
        struck: brass,
    };
    let click_hit = hit(&click, 0.5)?;
    let door = Shape::Plate {
        width: 0.8,
        depth: 2.0,
        thickness: 0.035,
    };
    let knock = Collision {
        mass: 2.0,
        radius: 0.05,
        speed: 0.4,
        striker: oak,
        struck: oak,
    };
    let knock_hit = hit(&knock, 0.3)?;
    let mut out = strike(
        &modes(&tongue, &brass, [0.95, 0.0], MAX_MODES)?,
        &click_hit,
        0.8,
        SAMPLE_RATE,
    )?;
    let door_modes = modes(&door, &oak, [0.95, 0.5], MAX_MODES)?;
    let thud = strike(&door_modes, &knock_hit, 0.6, SAMPLE_RATE)?;
    mix_into(&mut out, &thud, (0.012 * SAMPLE_RATE) as usize);
    Ok(limit(out))
}

pub use crate::clockwork::tick_sound;
pub use crate::strike::strike_sound;

/// A book pushed across the oak table at `speed` m/s, slowing to a stop
/// under friction (μ = 0.4), its paper scraping the oak's grain.
pub fn book_slide_sound(speed: f64, seed: u32) -> Result<Vec<f32>, AudioError> {
    let speed = checked_in(speed, f64::MIN_POSITIVE, 5.0, "slide speed")?;
    let table = surface(0)?;
    let oak = Solid::from_catalog("oak")?;
    let speeds = decelerating_speeds(speed, 0.4 * G, 0.3);
    let drive = surface_drive_along(
        &speeds,
        &Slide {
            speed,
            roughness: REFERENCE_ROUGHNESS,
            contact_width: 0.0,
            seed: u64::from(seed),
        },
        SAMPLE_RATE,
    )?;
    let body = modes(&table.shape, &oak, table.strike, MAX_MODES)?;
    // A sliding book presses with its whole weight, many times a key's.
    let drive: Vec<f64> = drive.iter().map(|x| x * 4.0).collect();
    Ok(limit(drive_moving(
        &body,
        &drive,
        |k, _| body[k].gain,
        SAMPLE_RATE,
    )?))
}

/// One speed per sample for something starting at `speed` m/s and slowing
/// by `decel` m/s² until it stops, then `tail` s more of standing still (so
/// the body it slid on can ring out): `v(t) = max(0, v₀ − a·t)`.
fn decelerating_speeds(speed: f64, decel: f64, tail: f64) -> Vec<f64> {
    let n = ((speed / decel + tail) * SAMPLE_RATE) as usize;
    (0..n)
        .map(|i| (speed - decel * i as f64 / SAMPLE_RATE).max(0.0))
        .collect()
}

/// What [`roll_sound`] heard and where the ball ended.
pub struct Roll {
    /// The sound.
    pub samples: Vec<f32>,
    /// Where the ball came to rest along the box, `0..=1` from the left.
    pub end: f64,
}

/// A 2 cm steel ball in a walnut box 30 × 20 cm, tilted `tilt_deg`
/// degrees along its length (positive lowers the right end), for 2 s.
///
/// The ball starts in the middle and rolls downhill with acceleration
/// `(5/7)·g·sin θ` (a rolling ball puts 2/7 of its energy into spinning),
/// rumbling over the walnut and knocking on the end wall, which it bounces
/// off with 40% of its speed. The box floor's modes are driven at the
/// ball's position, so the rumble's colour changes as it rolls.
pub fn roll_sound(tilt_deg: f64, seed: u32) -> Result<Roll, AudioError> {
    let tilt = checked_in(tilt_deg, -45.0, 45.0, "tilt")?;
    let walnut = Solid::from_catalog("walnut")?;
    let steel = Solid::from_catalog("steel")?;
    let floor = Shape::Plate {
        width: BOX_LENGTH,
        depth: BOX_WIDTH,
        thickness: BOX_WALL,
    };
    let path = simulate_roll(tilt);
    let n = path.xs.len();
    let drive = surface_drive_along(
        &path.speeds,
        &Slide {
            speed: 0.0,
            roughness: REFERENCE_ROUGHNESS,
            contact_width: rolling_contact_width(BALL_MASS, BALL_RADIUS, &steel, &walnut)?,
            seed: u64::from(seed),
        },
        SAMPLE_RATE,
    )?;
    let gains = floor_gains(&path.xs, &floor, &walnut)?;
    let mut out = drive_moving(
        &gains[0],
        &drive,
        |k, i| gains[i / GAIN_BLOCK].get(k).map_or(0.0, |m| m.gain),
        SAMPLE_RATE,
    )?;
    add_knocks(&mut out, &path.knocks, &steel, &walnut)?;
    out.truncate(n);
    Ok(Roll {
        samples: limit(out),
        end: path.xs.last().copied().unwrap_or(0.5),
    })
}

/// The walnut box's inside length (along the tilt), m.
const BOX_LENGTH: f64 = 0.30;
/// The box's inside width, m.
const BOX_WIDTH: f64 = 0.20;
/// The box's floor and wall thickness, m.
const BOX_WALL: f64 = 0.006;
/// The steel ball's mass, kg, and radius, m.
const BALL_MASS: f64 = 0.033;
const BALL_RADIUS: f64 = 0.01;
/// How long the ball is followed, s.
const ROLL_SECONDS: f64 = 2.0;
/// Samples between recomputing the floor's mode shapes under the ball
/// (64 samples is 1.5 ms: the ball moves well under a millimetre).
const GAIN_BLOCK: usize = 64;

/// Where the ball was and how fast it went during each sample, and the
/// end-wall knocks as `(sample, speed)`.
struct RollPath {
    /// Position along the box, `0..=1` from the left.
    xs: Vec<f64>,
    /// Speed, m/s.
    speeds: Vec<f64>,
    knocks: Vec<(usize, f64)>,
}

/// The ball let go from rest in the middle of the box tilted `tilt_deg`,
/// stepped once per sample for [`ROLL_SECONDS`]. It accelerates downhill
/// at `(5/7)·g·sin θ` (a rolling ball puts 2/7 of its energy into spin),
/// loses 30% of its speed per second to rolling resistance, and bounces
/// off an end wall with 40% of its speed; bounces faster than 2 cm/s knock.
fn simulate_roll(tilt_deg: f64) -> RollPath {
    // simbiguity-math's sin, not the platform's, so every machine rolls
    // the ball identically.
    let accel = 5.0 / 7.0 * G * sin(tilt_deg.to_radians());
    let dt = 1.0 / SAMPLE_RATE;
    let n = (ROLL_SECONDS * SAMPLE_RATE) as usize;
    let (lo, hi) = (BALL_RADIUS, BOX_LENGTH - BALL_RADIUS);
    let (mut x, mut v) = (BOX_LENGTH / 2.0, 0.0_f64);
    let mut path = RollPath {
        xs: Vec::with_capacity(n),
        speeds: Vec::with_capacity(n),
        knocks: Vec::new(),
    };
    for i in 0..n {
        v += accel * dt;
        v *= 1.0 - 0.3 * dt;
        x += v * dt;
        if x < lo || x > hi {
            x = simbiguity_math::clamp_f64(x, lo, hi);
            if v.abs() > 0.02 {
                path.knocks.push((i, v.abs()));
            }
            v *= -0.4;
        }
        path.xs.push(x / BOX_LENGTH);
        path.speeds.push(v.abs());
    }
    path
}

/// The floor's modes with their gains at the ball, once per
/// [`GAIN_BLOCK`] samples of `xs`, so the rumble's colour follows the ball.
fn floor_gains(xs: &[f64], floor: &Shape, walnut: &Solid) -> Result<Vec<Vec<Mode>>, AudioError> {
    xs.chunks(GAIN_BLOCK)
        .map(|chunk| modes(floor, walnut, [chunk[0], 0.5], MAX_MODES))
        .collect()
}

/// Mixes into `out` the knock of the ball on the end wall at each
/// `(sample, speed)` in `knocks`: a Hertz strike of steel on walnut that
/// rebounds with 40% of its speed.
fn add_knocks(
    out: &mut Vec<f32>,
    knocks: &[(usize, f64)],
    steel: &Solid,
    walnut: &Solid,
) -> Result<(), AudioError> {
    let wall = Shape::Plate {
        width: BOX_WIDTH,
        depth: 0.08,
        thickness: BOX_WALL,
    };
    let wall_modes = modes(&wall, walnut, [0.5, 0.6], MAX_MODES)?;
    for &(at, speed) in knocks {
        let c = Collision {
            mass: BALL_MASS,
            radius: BALL_RADIUS,
            speed,
            striker: *steel,
            struck: *walnut,
        };
        let knock = strike(&wall_modes, &hit(&c, 0.4)?, 0.5, SAMPLE_RATE)?;
        mix_into(out, &knock, at);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn peak(s: &[f32]) -> f32 {
        s.iter().fold(0.0_f32, |m, x| m.max(x.abs()))
    }

    /// Inputs are accepted only as finite numbers inside their range, ends
    /// included; NaN, infinity and out-of-range values are refused.
    #[test]
    fn checked_in_accepts_only_finite_values_in_range() {
        assert_eq!(checked_in(-45.0, -45.0, 45.0, "tilt").unwrap(), -45.0);
        assert_eq!(checked_in(45.0, -45.0, 45.0, "tilt").unwrap(), 45.0);
        assert!(checked_in(45.1, -45.0, 45.0, "tilt").is_err());
        assert!(checked_in(f64::NAN, -45.0, 45.0, "tilt").is_err());
        assert!(checked_in(f64::INFINITY, 0.0, f64::MAX, "x").is_err());
    }

    /// Dropped from half a metre, anything lands at `√(2 × 9.81 × 0.5)` =
    /// 3.13 m/s, whatever it weighs (Galileo). A zero or negative drop is
    /// refused.
    #[test]
    fn fall_speed_from_half_a_metre() {
        assert!((fall_speed(0.5).unwrap() - 3.132).abs() < 0.001);
        assert!(fall_speed(0.0).is_err());
        assert!(fall_speed(-1.0).is_err());
        assert!(fall_speed(f64::NAN).is_err());
    }

    /// An 8 g key hitting at 3 m/s and bouncing back at half that speed
    /// takes away `0.008 × 3 × 1.5` = 0.036 N·s of momentum, over the
    /// Hertz contact time.
    #[test]
    fn hit_impulse_includes_the_bounce() {
        let c = Collision {
            mass: 0.008,
            radius: 0.001,
            speed: 3.0,
            striker: Solid::from_catalog("brass").unwrap(),
            struck: Solid::from_catalog("oak").unwrap(),
        };
        let h = hit(&c, 0.5).unwrap();
        assert!((h.impulse - 0.036).abs() < 1e-12);
        assert_eq!(h.contact_time, c.contact_time().unwrap());
    }

    /// Mixing adds sample by sample from the offset, growing the buffer
    /// if the added sound runs past its end.
    #[test]
    fn mix_into_adds_at_an_offset_and_grows() {
        let mut a = vec![1.0, 1.0];
        mix_into(&mut a, &[0.5, 0.5], 1);
        assert_eq!(a, [1.0, 1.5, 0.5]);
    }

    /// A mix louder than the ceiling is scaled down to peak at exactly 0.9;
    /// a quiet one is left alone, so a rug stays quieter than oak.
    #[test]
    fn limit_scales_down_only_loud_sounds() {
        assert_eq!(limit(vec![1.8, -0.9]), [0.9, -0.45]);
        assert_eq!(limit(vec![0.3, -0.2]), [0.3, -0.2]);
    }

    /// Every object and surface index names catalog materials that ring;
    /// one past the end is refused. The rug-covered floor uses its fitted
    /// loss factor (0.05), not bare oak's.
    #[test]
    fn scenes_name_real_materials() {
        for i in 0..OBJECTS.len() as u32 {
            assert!(Solid::from_catalog(object(i).unwrap().solid).is_ok());
        }
        for i in 0..SURFACES.len() as u32 {
            let s = surface(i).unwrap();
            assert!(Solid::from_catalog(s.contact).is_ok());
            assert!(s.body_solid().is_ok());
        }
        assert!(object(OBJECTS.len() as u32).is_err());
        assert!(surface(SURFACES.len() as u32).is_err());
        assert_eq!(surface(2).unwrap().body_solid().unwrap().loss_factor, 0.05);
    }

    /// The key dropped on a rug is quieter than on bare oak: the soft pile
    /// stretches the contact out and smothers the high modes.
    #[test]
    fn a_key_is_quieter_on_a_rug_than_on_oak() {
        let oak = drop_sound(0, 0, 0.5).unwrap();
        let rug = drop_sound(0, 2, 0.5).unwrap();
        assert!(
            peak(&rug) < 0.5 * peak(&oak),
            "{} vs {}",
            peak(&rug),
            peak(&oak)
        );
    }

    /// The latch is the tongue's click then, 12 ms later, the door's knock:
    /// there is sound both before and after that moment.
    #[test]
    fn latch_clicks_then_the_door_knocks() {
        let s = latch_sound().unwrap();
        let at = (0.012 * SAMPLE_RATE) as usize;
        assert!(peak(&s[..at]) > 0.0);
        assert!(peak(&s[at..at + 2000]) > 0.0);
    }

    /// A book shoved at 1 m/s slows by `μg` = 3.92 m/s² and stops after
    /// 0.255 s; the speeds start at 1, fall steadily and end at rest.
    #[test]
    fn decelerating_speeds_slow_to_a_stop() {
        let v = decelerating_speeds(1.0, 0.4 * G, 0.3);
        assert_eq!(v[0], 1.0);
        assert!(v.windows(2).all(|w| w[1] <= w[0]));
        let stop = (1.0 / (0.4 * G) * SAMPLE_RATE) as usize;
        assert!(v[stop - 10] > 0.0);
        assert_eq!(v[stop + 10], 0.0);
        assert_eq!(*v.last().unwrap(), 0.0);
    }

    /// A level box leaves the ball resting in the middle with no knocks;
    /// tilted 10° it rolls to the low end and knocks on the wall there.
    #[test]
    fn simulate_roll_follows_the_tilt() {
        let level = simulate_roll(0.0);
        assert_eq!(*level.xs.last().unwrap(), 0.5);
        assert!(level.knocks.is_empty());
        let tilted = simulate_roll(10.0);
        assert_eq!(tilted.xs.len(), (ROLL_SECONDS * SAMPLE_RATE) as usize);
        assert!(*tilted.xs.last().unwrap() > 0.9);
        assert!(!tilted.knocks.is_empty());
        assert!(simulate_roll(-10.0).xs.last().unwrap() < &0.1);
    }

    /// One set of floor modes per 64-sample block, each with the gains at
    /// the ball's position then: 130 positions give 3 blocks, and the
    /// gains differ where the ball has moved.
    #[test]
    fn floor_gains_follow_the_ball_block_by_block() {
        let walnut = Solid::from_catalog("walnut").unwrap();
        let floor = Shape::Plate {
            width: BOX_LENGTH,
            depth: BOX_WIDTH,
            thickness: BOX_WALL,
        };
        let xs: Vec<f64> = (0..130).map(|i| 0.1 + 0.005 * i as f64).collect();
        let g = floor_gains(&xs, &floor, &walnut).unwrap();
        assert_eq!(g.len(), 3);
        assert_ne!(g[0][0].gain, g[2][0].gain);
    }

    /// No knocks add nothing; one knock adds the wall's ring starting at
    /// its sample, and nothing before it.
    #[test]
    fn add_knocks_rings_the_wall_from_each_knock() {
        let steel = Solid::from_catalog("steel").unwrap();
        let walnut = Solid::from_catalog("walnut").unwrap();
        let mut out = vec![0.0_f32; 1000];
        add_knocks(&mut out, &[], &steel, &walnut).unwrap();
        assert!(out.iter().all(|&x| x == 0.0));
        add_knocks(&mut out, &[(500, 0.3)], &steel, &walnut).unwrap();
        assert!(out[..501].iter().all(|&x| x == 0.0));
        assert!(peak(&out[500..]) > 0.0);
    }

    /// Rolling the same tilt with the same seed twice gives identical
    /// samples bit for bit, so the demo can be replayed exactly.
    #[test]
    fn roll_sound_replays_identically() {
        let a = roll_sound(8.0, 11).unwrap();
        let b = roll_sound(8.0, 11).unwrap();
        assert_eq!(a.samples, b.samples);
        assert_eq!(a.end, b.end);
    }

    /// A book shoved at 1 m/s scrapes for `1/(0.4 × 9.81)` = 0.255 s and the
    /// table rings for 0.3 s more; the same grain seed sounds the same, a
    /// standing start or a 6 m/s throw is refused.
    #[test]
    fn book_slide_sound_scrapes_until_friction_stops_it() {
        let s = book_slide_sound(1.0, 11).unwrap();
        let want = ((1.0 / (0.4 * G) + 0.3) * SAMPLE_RATE) as usize;
        assert_eq!(s.len(), want);
        assert!(peak(&s) > 0.0 && peak(&s) <= PEAK);
        assert_eq!(s, book_slide_sound(1.0, 11).unwrap());
        assert!(book_slide_sound(0.0, 11).is_err());
        assert!(book_slide_sound(6.0, 11).is_err());
    }
}
