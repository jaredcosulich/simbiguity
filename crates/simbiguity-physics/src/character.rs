//! A first-person character controller: a capsule that walks, slides
//! along walls, climbs stairs, stays on slopes and falls off ledges.
//!
//! ## Kinematic, not dynamic
//!
//! A person in a game is not pushed around by forces the way a crate is.
//! If they were, walking would wobble and jitter as contact forces fought
//! each other. Instead the controller is **kinematic**: each step it
//! decides where the player *wants* to go and then moves the capsule there
//! with sweep tests, stopping at the first thing in the way. This is the
//! standard choice for first-person games, and it makes walking precise.
//!
//! ## Collide and slide
//!
//! Walking into a wall at an angle should not stop you dead; you should
//! slide along it. So when a sweep stops against a surface with normal
//! `n`, the part of the leftover motion that points into the surface,
//! `(m · n) n`, is removed and the rest (which runs along the surface) is
//! swept again — up to [`MAX_SLIDES`] times, for corners. Walk into a wall
//! at 45° at 1.4 m/s and you slide along it at 1.4 × cos 45° ≈ 0.99 m/s.
//!
//! ## Stairs, slopes and ledges
//!
//! - **Stairs**: when you are on the ground, every move is tried twice:
//!   once flat, and once lifted by the step height, moved, and set back
//!   down. If the lifted move gets further and lands on something you can
//!   stand on no higher than one step up, it wins. A 0.2 m riser is
//!   climbed; a 0.3 m ledge is not.
//! - **Slopes**: a surface you can stand on tilts no more than
//!   [`CharacterSettings::max_slope`] from level. Walking into a steeper
//!   one treats it like a wall (only its sideways part pushes back), so
//!   you cannot walk up it; standing on one, you slide down under gravity.
//! - **Ground snapping**: after each grounded move the capsule is swept
//!   down by up to a step height. Walking down stairs or over a slight dip
//!   keeps your feet on the floor instead of hopping off every step.
//! - **Ledges**: if nothing is below within a step, you are in the air and
//!   gravity takes over. Each airborne step moves you by
//!   `v·dt − ½·g·dt²` and then sets `v ← v − g·dt`, which is exact for
//!   constant gravity: after one second of falling you have dropped
//!   ½ · 9.80665 · 1² = 4.903 m whatever the step size.
//!
//! ## Deterministic
//!
//! The controller holds no hidden state beyond its position, velocity and
//! whether it is on the ground, and every query visits triangles in a
//! fixed order. The same inputs at the same steps give the same path,
//! bit for bit, so a replay or a saved game reproduces it exactly.

use simbiguity_math::float::{cos, sin};
use simbiguity_math::vec::Vec3;

use crate::error::PhysicsError;
use simbiguity_geometry::Ray;

use crate::mesh_collider::{
    capsule_contacts, ray_cast, sweep_capsule, Capsule, Contact, MeshCollider,
};

/// Standard gravity, m/s² (the defined value of *g*₀, CGPM 1901).
pub const STANDARD_GRAVITY: f64 = 9.80665;

/// Most sweeps one move makes while sliding along surfaces. Four is
/// enough for a floor, a wall and a corner, with one to spare.
pub const MAX_SLIDES: usize = 4;

/// How far below the capsule's lower sphere centre a contact must be to
/// count as ground, as the `y` of its contact normal. Zero would let a
/// capsule hanging off a ledge by its side stand on it; this lets the
/// rounded bottom rest on a stair's nosing while it climbs.
pub const MIN_SUPPORT_NORMAL_Y: f64 = 0.25;

/// The body's measurements and abilities. Each default is a real-world
/// figure with its source in the field's documentation.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CharacterSettings {
    /// Capsule radius, metres. 0.3 m: about half an adult's shoulder
    /// width (biacromial breadth is about 0.4 m, plus arms and clothing).
    pub radius: f64,
    /// Capsule height from the soles to the top of the head, metres.
    /// 1.75 m: about an average adult's standing height.
    pub height: f64,
    /// Eye height above the soles, metres. 1.6 m: eyes sit about 0.1 m
    /// below the top of the head.
    pub eye_height: f64,
    /// Walking speed, m/s. 1.4 m/s: the average human walking speed.
    pub walk_speed: f64,
    /// Tallest step climbed without jumping, metres. 0.2 m: a typical
    /// stair riser (building codes allow at most about 0.18–0.2 m).
    pub step_height: f64,
    /// Steepest slope that can be stood on or walked up, radians. 45°.
    pub max_slope: f64,
    /// Downward acceleration while in the air, m/s².
    /// [`STANDARD_GRAVITY`].
    pub gravity: f64,
    /// Gap kept between the capsule and every surface, metres. 1 mm: small
    /// enough to be invisible, large enough that rounding never lets the
    /// capsule start a step already inside a wall.
    pub skin: f64,
}

impl Default for CharacterSettings {
    fn default() -> CharacterSettings {
        CharacterSettings {
            radius: 0.3,
            height: 1.75,
            eye_height: 1.6,
            walk_speed: 1.4,
            step_height: 0.2,
            max_slope: core::f64::consts::FRAC_PI_4,
            gravity: STANDARD_GRAVITY,
            skin: 0.001,
        }
    }
}

impl CharacterSettings {
    /// Refuses settings no body could have: a non-positive radius, a
    /// height not more than twice the radius, a step taller than the
    /// body, a slope limit outside `0..90°`, or anything not finite.
    pub fn validate(&self) -> Result<(), PhysicsError> {
        let finite = [
            self.radius,
            self.height,
            self.eye_height,
            self.walk_speed,
            self.step_height,
            self.max_slope,
            self.gravity,
            self.skin,
        ]
        .iter()
        .all(|v| v.is_finite());
        let ok = finite
            && self.radius > 0.0
            && self.height > 2.0 * self.radius
            && self.eye_height > 0.0
            && self.walk_speed >= 0.0
            && self.step_height >= 0.0
            && self.step_height < self.height
            && self.max_slope > 0.0
            && self.max_slope < core::f64::consts::FRAC_PI_2
            && self.gravity >= 0.0
            && self.skin > 0.0
            && self.skin < self.radius;
        if ok {
            Ok(())
        } else {
            Err(PhysicsError::InvalidParameter)
        }
    }

    /// `cos(max_slope)`: a surface whose unit normal has at least this
    /// much `y` is level enough to stand on.
    pub fn min_ground_normal_y(&self) -> f64 {
        cos(self.max_slope)
    }

    /// The capsule standing with its soles at `foot`.
    #[cfg_attr(target_arch = "wasm32", inline(never))]
    pub fn capsule_at(&self, foot: Vec3) -> Capsule {
        Capsule::new(
            foot + Vec3::Y * self.radius,
            foot + Vec3::Y * (self.height - self.radius),
            self.radius,
        )
    }
}

/// What the player asks for this step.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct CharacterInput {
    /// Direction to walk in, world space. Only `x` and `z` count; a length
    /// over 1 is cut to 1, and 1 means full walking speed.
    pub wish: Vec3,
}

impl CharacterInput {
    /// Walking `forward` (−1..1) and `strafe` (−1..1, positive to the
    /// right) relative to a heading of `yaw` radians, in the convention of
    /// a first-person camera: yaw 0 faces −Z and positive yaw turns left.
    pub fn from_yaw(forward: f64, strafe: f64, yaw: f64) -> CharacterInput {
        let (s, c) = (sin(yaw), cos(yaw));
        let ahead = Vec3::new(-s, 0.0, -c);
        let right = Vec3::new(c, 0.0, -s);
        CharacterInput {
            wish: ahead * forward + right * strafe,
        }
    }

    /// The horizontal wish, cut to length 1 (zero if not finite).
    pub(crate) fn horizontal(&self) -> Vec3 {
        let w = Vec3::new(self.wish.x, 0.0, self.wish.z);
        let len = w.length();
        if !len.is_finite() {
            Vec3::ZERO
        } else if len > 1.0 {
            w * (1.0 / len)
        } else {
            w
        }
    }
}

/// A walking capsule. `position` is the point between the soles.
#[derive(Debug, Clone, PartialEq)]
pub struct CharacterController {
    /// The soles, metres. The capsule rests [`CharacterSettings::skin`]
    /// above whatever it stands on.
    pub position: Vec3,
    /// Velocity over the last step, m/s (horizontal: what was actually
    /// moved; vertical: the falling speed).
    pub velocity: Vec3,
    /// `true` while standing on something level enough.
    pub grounded: bool,
    /// What it is standing on, if anything.
    pub ground: Option<Contact>,
    /// The body.
    pub settings: CharacterSettings,
}

impl CharacterController {
    /// A character standing (or hanging in the air) with its soles at
    /// `foot`. It finds out whether it is on the ground at its first step.
    pub fn new(
        foot: Vec3,
        settings: CharacterSettings,
    ) -> Result<CharacterController, PhysicsError> {
        settings.validate()?;
        if !foot.is_finite() {
            return Err(PhysicsError::InvalidParameter);
        }
        Ok(CharacterController {
            position: foot,
            velocity: Vec3::ZERO,
            grounded: false,
            ground: None,
            settings,
        })
    }

    /// The capsule where the character is now.
    pub fn capsule(&self) -> Capsule {
        self.settings.capsule_at(self.position)
    }

    /// Where the eyes are: the camera position for a first-person view.
    pub fn eye(&self) -> Vec3 {
        self.position + Vec3::Y * self.settings.eye_height
    }

    /// Advances one fixed step of `dt` seconds among the static
    /// `colliders`. Refuses a `dt` that is not a positive finite number.
    #[cfg_attr(target_arch = "wasm32", inline(never))]
    pub fn step(
        &mut self,
        input: &CharacterInput,
        colliders: &[MeshCollider],
        dt: f64,
    ) -> Result<(), PhysicsError> {
        if !(dt.is_finite() && dt > 0.0) {
            return Err(PhysicsError::InvalidTimeStep);
        }
        let start = self.depenetrate(colliders);
        let walk = input.horizontal() * self.settings.walk_speed;
        let mut vy = self.velocity.y;
        let end = if self.grounded {
            vy = 0.0;
            let moved = self.ground_move(start, walk * dt, colliders);
            match self.snap_down(moved, colliders) {
                Some((p, g)) => {
                    self.ground = Some(g);
                    p
                }
                None => {
                    self.ground = None;
                    moved
                }
            }
        } else {
            let g = self.settings.gravity;
            let motion = Vec3::new(walk.x * dt, vy * dt - 0.5 * g * dt * dt, walk.z * dt);
            vy -= g * dt;
            let mut v = Vec3::new(walk.x, vy, walk.z);
            let p = self.slide(start, motion, colliders, false, Some(&mut v));
            vy = v.y;
            self.ground = if vy <= 0.0 {
                self.support(p, colliders, start.y + self.settings.step_height)
            } else {
                None
            };
            p
        };
        self.grounded = self.ground.is_some();
        if self.grounded {
            vy = 0.0;
        }
        let moved = (end - self.position) * (1.0 / dt);
        self.velocity = Vec3::new(moved.x, vy, moved.z);
        self.position = end;
        Ok(())
    }

    /// Pushes the capsule out of anything it has sunk into (a spawn point
    /// inside a wall, a level edited around it), at most a few times, and
    /// returns where its soles end up.
    pub(crate) fn depenetrate(&self, colliders: &[MeshCollider]) -> Vec3 {
        let s = &self.settings;
        let mut foot = self.position;
        for _ in 0..MAX_SLIDES {
            let contacts = capsule_contacts(colliders, &s.capsule_at(foot), 0.0);
            let Some(deepest) =
                contacts
                    .iter()
                    .filter(|c| c.gap < 0.0)
                    .fold(None, |best: Option<&Contact>, c| match best {
                        Some(b) if b.gap <= c.gap => Some(b),
                        _ => Some(c),
                    })
            else {
                break;
            };
            foot += deepest.normal * (s.skin - deepest.gap);
        }
        foot
    }

    /// A move while on the ground: flat, or lifted over a step, whichever
    /// gets further (see the module docs).
    fn ground_move(&self, start: Vec3, motion: Vec3, colliders: &[MeshCollider]) -> Vec3 {
        let s = &self.settings;
        let flat = self.slide(start, motion, colliders, true, None);
        let want_horiz = Vec3::new(motion.x, 0.0, motion.z).length();
        // When the flat slide already covered the full requested horizontal
        // motion unobstructed, no lifted step-up trial can advance further.
        if want_horiz == 0.0
            || s.step_height <= 0.0
            || horizontal_distance(flat, start) + 1e-9 >= want_horiz
        {
            return flat;
        }
        // Lift by a step (and a skin, so a riser exactly one step tall
        // clears), move, and set back down.
        let lift = s.step_height + s.skin;
        let up = Vec3::Y * lift;
        let raised = match sweep_capsule(colliders, &s.capsule_at(start), up, s.skin) {
            Some(hit) => start + up * hit.fraction,
            None => start + up,
        };
        let over = self.slide(raised, motion, colliders, true, None);
        let down = Vec3::Y * -((raised.y - start.y) + s.step_height);
        let Some(hit) = sweep_capsule(colliders, &s.capsule_at(over), down, s.skin) else {
            return flat;
        };
        let landed = over + down * hit.fraction;
        if self
            .support(landed, colliders, start.y + s.step_height)
            .is_none()
        {
            return flat;
        }
        if horizontal_distance(landed, start) > horizontal_distance(flat, start) + 1e-9 {
            landed
        } else {
            flat
        }
    }

    /// Keeps the feet on the floor after a grounded move: sweeps down by up
    /// to a step and returns where it landed and what it stands on, or
    /// `None` if there is no ground within a step (it walked off a ledge).
    fn snap_down(&self, foot: Vec3, colliders: &[MeshCollider]) -> Option<(Vec3, Contact)> {
        let s = &self.settings;
        let down = Vec3::Y * -(s.step_height + s.skin);
        let hit = sweep_capsule(colliders, &s.capsule_at(foot), down, s.skin)?;
        let landed = foot + down * hit.fraction;
        let level = s.min_ground_normal_y();
        if hit.contact.face_normal.y >= level
            && hit.contact.normal.y >= 1.0 - 1e-12
            && hit.contact.point.y <= foot.y + s.step_height + 2.0 * s.skin
        {
            return Some((landed, hit.contact));
        }
        let ground = self.support(landed, colliders, foot.y + s.step_height)?;
        Some((landed, ground))
    }

    /// What the capsule with its soles at `foot` stands on: a touched
    /// triangle level enough to stand on ([`CharacterSettings::max_slope`]),
    /// below the capsule ([`MIN_SUPPORT_NORMAL_Y`]) and no higher than
    /// `max_y`. The most upward-facing contact wins.
    ///
    /// Touching only the *edge* of a level surface (a stair's nosing, the
    /// lip of a ledge) counts only if there is also floor within a step
    /// straight below the soles. Halfway up a stair there is (the tread
    /// below); hanging over a 2 m drop there is not, so the capsule slides
    /// off the lip and falls instead of perching on it.
    fn support(&self, foot: Vec3, colliders: &[MeshCollider], max_y: f64) -> Option<Contact> {
        let s = &self.settings;
        let level = s.min_ground_normal_y();
        let floor_below = || {
            let ray = Ray::new(foot + Vec3::Y * s.skin, -Vec3::Y);
            ray_cast(colliders, &ray).is_some_and(|(_, hit)| {
                hit.normal.y >= level && hit.distance <= s.step_height + 3.0 * s.skin
            })
        };
        capsule_contacts(colliders, &s.capsule_at(foot), 2.0 * s.skin)
            .into_iter()
            .filter(|c| {
                c.face_normal.y >= level
                    && c.normal.y >= MIN_SUPPORT_NORMAL_Y
                    && c.point.y <= max_y + 2.0 * s.skin
                    && (c.normal.y >= level || floor_below())
            })
            .fold(None, |best: Option<Contact>, c| match best {
                Some(b) if b.normal.y >= c.normal.y => Some(b),
                _ => Some(c),
            })
    }

    /// Collide and slide: sweep along `motion`; at each surface hit, drop
    /// the part of the leftover motion that points into it and sweep
    /// again. With `on_ground`, surfaces too steep to stand on push back
    /// only sideways, like walls, so they cannot be walked up. Any
    /// `velocity` given loses its into-the-surface part at each hit too
    /// (landing stops a fall).
    pub(crate) fn slide(
        &self,
        start: Vec3,
        motion: Vec3,
        colliders: &[MeshCollider],
        on_ground: bool,
        mut velocity: Option<&mut Vec3>,
    ) -> Vec3 {
        let s = &self.settings;
        let level = s.min_ground_normal_y();
        let mut pos = start;
        let mut remaining = motion;
        let mut planes = [Vec3::ZERO; MAX_SLIDES];
        for plane_count in 0..MAX_SLIDES {
            if remaining.length_squared() < 1e-24 {
                break;
            }
            let Some(hit) = sweep_capsule(colliders, &s.capsule_at(pos), remaining, s.skin) else {
                pos += remaining;
                break;
            };
            pos += remaining * hit.fraction;
            let mut n = hit.contact.normal;
            if on_ground && n.y < level {
                n = Vec3::new(n.x, 0.0, n.z).normalize().unwrap_or(n);
            }
            remaining = remaining * (1.0 - hit.fraction);
            remaining = remaining - n * remaining.dot(n);
            // Wedged into a crease between two surfaces: only the line
            // where they meet is left to move along.
            if let Some(&prev) = planes[..plane_count]
                .iter()
                .rev()
                .find(|p| remaining.dot(**p) < 0.0)
            {
                remaining = match prev.cross(n).normalize() {
                    Some(crease) => crease * remaining.dot(crease),
                    None => Vec3::ZERO,
                };
            }
            planes[plane_count] = n;
            if let Some(v) = velocity.as_deref_mut() {
                let into = v.dot(n);
                if into < 0.0 {
                    *v -= n * into;
                }
            }
        }
        pos
    }
}

/// Distance between `a` and `b` ignoring height.
pub(crate) fn horizontal_distance(a: Vec3, b: Vec3) -> f64 {
    let d = a - b;
    Vec3::new(d.x, 0.0, d.z).length()
}
