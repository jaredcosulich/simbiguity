//! Mechanisms: gears, racks, ratchets and cams, as rules that tie joints
//! together.
//!
//! A clock, a lock or a music box is made of parts that each turn on a
//! hinge or slide on a slider ([`crate::joints`]). What makes them a
//! *mechanism* is that the parts drive each other: one gear turns the
//! next, a pawl stops a wheel turning back, a cam lifts its follower. A
//! **coupling** is such a rule between the free coordinates of one or two
//! joints (a hinge's angle θ, a slider's travel x):
//!
//! | Coupling                      | Rule                               | Example                |
//! |-------------------------------|------------------------------------|------------------------|
//! | [`Coupling::gear_pair`]       | `θ_f = −(N_d / N_f)·θ_d`           | clock train, mangle    |
//! | [`Coupling::rack_and_pinion`] | `x = r·θ`                          | latch, rising shelf    |
//! | [`Coupling::ratchet`]         | `θ ≥` the last tooth the pawl passed | winder, capstan      |
//! | [`Coupling::cam`]             | `x ≥ lift(θ)`                      | music box, lock lever  |
//!
//! Locks ([`crate::locks`]) and the clock escapement
//! ([`crate::escapement`]) are couplings too, built from the same rows.
//!
//! ## How a coupling is solved
//!
//! A coupling is one more row for the joint solver's sequential impulses.
//! Its rule `C = Σ cᵢ·qᵢ − offset` (zero, or for a one-sided rule ≥ 0)
//! changes at the rate `Ċ = Σ cᵢ·q̇ᵢ`; the impulse `λ` that makes `Ċ` right
//! is pushed along each joint's coordinate, scaled by `cᵢ`. How hard the
//! push is to make is the sum of each coordinate's own compliance (for a
//! hinge, the inverse of the inertia *about its pin*), weighted by `cᵢ²`.
//! Drift is pulled back by the same stiff, damped spring as joints
//! ([`crate::joints::JOINT_HERTZ`]).
//!
//! Gears are **ratio rules**, not tooth contact: the ratio is exact, which
//! is what a gear puzzle checks. A hinge's angle is *unwrapped* (counted
//! past ±π), so a gear that has turned three times reads 6π.
//!
//! Assumptions: rigid teeth, no wear, no tooth friction; the joints a
//! coupling ties together belong to different bodies.

use alloc::vec::Vec;
use core::f64::consts::{PI, TAU};

use simbiguity_math::float::floor;

pub use crate::cam::CamProfile;
use crate::error::PhysicsError;
use crate::escapement::Escapement;
use crate::id::JointId;
use crate::joints::{Joint, JointKind};
use crate::locks::Stump;
pub(crate) use crate::mechanism_rows::Rule;
use crate::rigid::RigidBody;

/// What a [`Coupling`] ties together. Joint numbers index
/// [`crate::World::joints`]; every joint named must be a hinge or a slider.
#[derive(Debug, Clone, PartialEq)]
pub enum CouplingKind {
    /// Two meshing gears on hinges: the follower turns the other way,
    /// `ratio` times as far (`ratio = driver teeth / follower teeth`),
    /// give or take half the `backlash` (radians of follower turn).
    Gear {
        /// The driving gear's hinge.
        driver: JointId,
        /// The driven gear's hinge.
        follower: JointId,
        /// Follower turns per driver turn.
        ratio: f64,
        /// Free play between the teeth, radians at the follower.
        backlash: f64,
    },
    /// A pinion on a hinge driving a rack on a slider: `x = r·θ`.
    Rack {
        /// The pinion's hinge.
        pinion: JointId,
        /// The rack's slider.
        rack: JointId,
        /// The pinion's pitch radius, metres.
        radius: f64,
    },
    /// A ratchet wheel on a hinge with a pawl: it turns forward (positive
    /// angle) freely, clicking past each tooth, and cannot turn back past
    /// the last tooth the pawl dropped behind.
    Ratchet {
        /// The wheel's hinge.
        wheel: JointId,
        /// Angle between teeth, radians.
        pitch: f64,
    },
    /// A cam on a hinge lifting a follower on a slider: `x ≥ lift(θ)`.
    /// The follower must be pressed onto the cam (a spring, or gravity).
    Cam {
        /// The cam's hinge.
        cam: JointId,
        /// The follower's slider.
        follower: JointId,
        /// The cam's shape.
        profile: CamProfile,
    },
    /// A lock's stump and levers ([`crate::locks`]).
    Stump(Stump),
    /// A clock's anchor escapement ([`crate::escapement`]).
    Escapement(Escapement),
}

/// One joint coordinate a coupling watches, unwrapped past ±π.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Track {
    joint: JointId,
    last: f64,
    total: f64,
}

/// A rule between joints that makes them a mechanism (see the table in
/// [`crate::mechanisms`]). Add one with [`crate::World::add_coupling`].
#[derive(Debug, Clone, PartialEq)]
pub struct Coupling {
    /// What it ties together.
    pub kind: CouplingKind,
    /// Whether it acts. A disengaged gear is out of mesh; a disengaged
    /// ratchet has its pawl lifted, so the wheel runs back freely.
    pub engaged: bool,
    tracks: Vec<Track>,
    started: bool,
    /// The gear or rack rule's value when it was first stepped, so parts
    /// coupled where they stand do not jump.
    offset: f64,
    /// The ratchet's last tooth, radians.
    floor: f64,
    /// Each rule's accumulated impulse, kept to warm-start the next
    /// sub-step ([`crate::mechanism_rows`]).
    pub(crate) impulses: [f64; 2],
    /// Which way each rule pushed last sub-step.
    pub(crate) signatures: [[(usize, bool); 2]; 2],
}

impl Coupling {
    fn new(kind: CouplingKind) -> Coupling {
        Coupling {
            kind,
            engaged: true,
            tracks: Vec::new(),
            started: false,
            offset: 0.0,
            floor: 0.0,
            impulses: [0.0; 2],
            signatures: [[(usize::MAX, false); 2]; 2],
        }
    }

    /// Two meshing gears: a `driver_teeth`-tooth gear on hinge `driver`
    /// turning a `follower_teeth`-tooth gear on hinge `follower`. One
    /// turn of a 21-tooth driver turns a 9-tooth follower 21/9 = 2⅓ turns
    /// the other way.
    pub fn gear_pair(
        driver: JointId,
        follower: JointId,
        driver_teeth: u32,
        follower_teeth: u32,
    ) -> Result<Coupling, PhysicsError> {
        if driver_teeth == 0 || follower_teeth == 0 || driver == follower {
            return Err(PhysicsError::InvalidParameter);
        }
        Ok(Coupling::new(CouplingKind::Gear {
            driver,
            follower,
            ratio: f64::from(driver_teeth) / f64::from(follower_teeth),
            backlash: 0.0,
        }))
    }

    /// The same gear pair with `radians` of free play at the follower: the
    /// driver can turn a little before the follower moves, as in a worn
    /// clock train. Other couplings ignore it.
    pub fn with_backlash(mut self, radians: f64) -> Result<Coupling, PhysicsError> {
        if !(radians.is_finite() && radians >= 0.0) {
            return Err(PhysicsError::InvalidParameter);
        }
        if let CouplingKind::Gear { backlash, .. } = &mut self.kind {
            *backlash = radians;
        }
        Ok(self)
    }

    /// A pinion of pitch radius `radius` (m) on hinge `pinion` driving a
    /// rack on slider `rack`: each radian of turn moves the rack `radius`
    /// metres.
    pub fn rack_and_pinion(
        pinion: JointId,
        rack: JointId,
        radius: f64,
    ) -> Result<Coupling, PhysicsError> {
        if !(radius.is_finite() && radius > 0.0) || pinion == rack {
            return Err(PhysicsError::InvalidParameter);
        }
        Ok(Coupling::new(CouplingKind::Rack {
            pinion,
            rack,
            radius,
        }))
    }

    /// A ratchet of `teeth` teeth on hinge `wheel`, with its pawl down:
    /// the wheel turns forward freely and holds against any torque
    /// trying to turn it back.
    pub fn ratchet(wheel: JointId, teeth: u32) -> Result<Coupling, PhysicsError> {
        if teeth == 0 {
            return Err(PhysicsError::InvalidParameter);
        }
        Ok(Coupling::new(CouplingKind::Ratchet {
            wheel,
            pitch: TAU / f64::from(teeth),
        }))
    }

    /// A cam on hinge `cam` lifting the follower on slider `follower` to
    /// at least `profile.lift(θ)`.
    pub fn cam(
        cam: JointId,
        follower: JointId,
        profile: CamProfile,
    ) -> Result<Coupling, PhysicsError> {
        if cam == follower {
            return Err(PhysicsError::InvalidParameter);
        }
        Ok(Coupling::new(CouplingKind::Cam {
            cam,
            follower,
            profile,
        }))
    }

    /// A lock's stump ([`crate::locks::Stump`]) as a coupling.
    pub fn stump(stump: Stump) -> Coupling {
        Coupling::new(CouplingKind::Stump(stump))
    }

    /// An escapement ([`crate::escapement::Escapement`]) as a coupling.
    pub fn escapement(escapement: Escapement) -> Coupling {
        Coupling::new(CouplingKind::Escapement(escapement))
    }

    /// The joints this coupling ties together.
    pub fn joints(&self) -> Vec<JointId> {
        match &self.kind {
            CouplingKind::Gear {
                driver, follower, ..
            } => alloc::vec![*driver, *follower],
            CouplingKind::Rack { pinion, rack, .. } => alloc::vec![*pinion, *rack],
            CouplingKind::Ratchet { wheel, .. } => alloc::vec![*wheel],
            CouplingKind::Cam { cam, follower, .. } => alloc::vec![*cam, *follower],
            CouplingKind::Stump(s) => s.joints(),
            CouplingKind::Escapement(e) => alloc::vec![e.wheel, e.pendulum],
        }
    }

    /// How far joint `joint` has turned (rad, counted past ±π) or slid
    /// (m) since it was made, as of the last sub-step; `None` if this
    /// coupling does not watch it or has not been stepped yet.
    pub fn coordinate(&self, joint: JointId) -> Option<f64> {
        self.tracks
            .iter()
            .find(|t| t.joint == joint)
            .map(|t| t.total)
    }

    /// Teeth a ratchet's pawl has clicked past since it was made (0 for
    /// other couplings).
    pub fn clicks(&self) -> i64 {
        match self.kind {
            CouplingKind::Ratchet { pitch, .. } => (self.floor / pitch + 0.5) as i64,
            _ => 0,
        }
    }

    /// The escapement, if this coupling is one.
    pub fn as_escapement(&self) -> Option<&Escapement> {
        match &self.kind {
            CouplingKind::Escapement(e) => Some(e),
            _ => None,
        }
    }

    /// The lock stump, if this coupling is one.
    pub fn as_stump(&self) -> Option<&Stump> {
        match &self.kind {
            CouplingKind::Stump(s) => Some(s),
            _ => None,
        }
    }

    /// Whether every joint it names exists and has a free coordinate.
    pub(crate) fn valid(&self, joints: &[Joint], n_bodies: usize) -> bool {
        self.joints().iter().all(|&j| {
            joints.get(j.index()).is_some_and(|j| {
                matches!(j.kind, JointKind::Hinge | JointKind::Slider) && j.b.index() < n_bodies
            })
        })
    }

    /// The coordinate of `joint` right now, unwrapped from the last
    /// sub-step's value.
    fn coord(&self, joint: JointId, joints: &[Joint], bodies: &[RigidBody]) -> f64 {
        let Some(j) = joints.get(joint.index()) else {
            return 0.0;
        };
        let raw = j.coordinate(bodies);
        match self.tracks.iter().find(|t| t.joint == joint) {
            Some(t) if j.kind == JointKind::Hinge => t.total + wrap(raw - t.last),
            Some(_) | None => raw,
        }
    }

    /// Once per sub-step, before solving: counts each hinge's turns,
    /// and lets ratchets, escapements and locks change state.
    pub(crate) fn begin_substep(&mut self, joints: &[Joint], bodies: &[RigidBody]) {
        self.update_tracks(joints, bodies);
        let q = |j: JointId| self.coordinate(j).unwrap_or(0.0);
        let seen = watch(&self.kind, &q);
        if let (Some(o), false) = (seen.offset, self.started) {
            self.offset = o;
        }
        if let Some(tooth) = seen.tooth {
            if !self.started || !self.engaged || tooth > self.floor {
                self.floor = tooth;
            }
        }
        if let (Some(phi), CouplingKind::Escapement(e)) = (seen.pendulum, &mut self.kind) {
            e.update(phi);
        }
        self.started = true;
    }

    /// Starts a track on every watched joint (first sub-step), or moves
    /// each track on to the joint's coordinate now, unwrapped.
    fn update_tracks(&mut self, joints: &[Joint], bodies: &[RigidBody]) {
        let raw = |j: JointId| {
            joints
                .get(j.index())
                .map_or(0.0, |jt| jt.coordinate(bodies))
        };
        if !self.started {
            self.tracks = self
                .joints()
                .into_iter()
                .map(|j| Track {
                    joint: j,
                    last: raw(j),
                    total: raw(j),
                })
                .collect();
            return;
        }
        for i in 0..self.tracks.len() {
            let joint = self.tracks[i].joint;
            let total = self.coord(joint, joints, bodies);
            self.tracks[i] = Track {
                joint,
                last: raw(joint),
                total,
            };
        }
    }

    /// This sub-step's rules (at most two), measured now.
    pub(crate) fn rules(&self, joints: &[Joint], bodies: &[RigidBody]) -> [Option<Rule>; 2] {
        if !self.engaged || !self.started {
            return [None, None];
        }
        let q = |j: JointId| self.coord(j, joints, bodies);
        match &self.kind {
            CouplingKind::Gear {
                driver,
                follower,
                ratio,
                backlash,
            } => {
                let c = q(*follower) + ratio * q(*driver) - self.offset;
                gear_rules(*driver, *follower, *ratio, *backlash, c)
            }
            CouplingKind::Rack {
                pinion,
                rack,
                radius,
            } => {
                let c = q(*rack) - radius * q(*pinion) - self.offset;
                [
                    Some(Rule::two(
                        (rack.index(), 1.0),
                        (pinion.index(), -radius),
                        c,
                        false,
                    )),
                    None,
                ]
            }
            CouplingKind::Ratchet { wheel, .. } => [
                Some(Rule::one(wheel.index(), 1.0, q(*wheel) - self.floor, true)),
                None,
            ],
            CouplingKind::Cam {
                cam,
                follower,
                profile,
            } => [Some(cam_rule(*cam, *follower, profile, &q)), None],
            CouplingKind::Stump(s) => [s.rule(&q), None],
            CouplingKind::Escapement(e) => [Some(e.rule(&q)), None],
        }
    }
}

/// What a coupling reads from its coordinates at the start of a sub-step.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
struct Watched {
    /// A gear or rack rule's value (kept as its offset on the first step).
    offset: Option<f64>,
    /// The ratchet tooth the pawl is behind, radians.
    tooth: Option<f64>,
    /// The escapement's pendulum angle, radians.
    pendulum: Option<f64>,
}

/// Reads what coupling `kind` needs to change state, given each watched
/// joint's coordinate `q`. A ratchet's tooth is the last multiple of its
/// pitch at or below the wheel angle (with a nanoradian of slack, so a
/// wheel resting exactly on a tooth counts it).
fn watch(kind: &CouplingKind, q: &impl Fn(JointId) -> f64) -> Watched {
    match kind {
        CouplingKind::Gear {
            driver,
            follower,
            ratio,
            ..
        } => Watched {
            offset: Some(q(*follower) + ratio * q(*driver)),
            ..Watched::default()
        },
        CouplingKind::Rack {
            pinion,
            rack,
            radius,
        } => Watched {
            offset: Some(q(*rack) - radius * q(*pinion)),
            ..Watched::default()
        },
        CouplingKind::Ratchet { wheel, pitch } => Watched {
            tooth: Some(pitch * floor((q(*wheel) + 1e-9) / pitch)),
            ..Watched::default()
        },
        CouplingKind::Escapement(e) => Watched {
            pendulum: Some(q(e.pendulum)),
            ..Watched::default()
        },
        CouplingKind::Cam { .. } | CouplingKind::Stump(_) => Watched::default(),
    }
}

/// A gear pair's rules for rule value `c = θ_f + ratio·θ_d − offset`.
/// Without backlash, one rigid rule `c = 0`. With it, two one-sided
/// rules, `c ≥ −b/2` and `c ≤ b/2`: the teeth are free anywhere in the
/// gap and touch only at its two ends.
fn gear_rules(
    driver: JointId,
    follower: JointId,
    ratio: f64,
    backlash: f64,
    c: f64,
) -> [Option<Rule>; 2] {
    let pos = ((follower.index(), 1.0), (driver.index(), ratio));
    if backlash <= 0.0 {
        return [Some(Rule::two(pos.0, pos.1, c, false)), None];
    }
    let neg = ((follower.index(), -1.0), (driver.index(), -ratio));
    let half = 0.5 * backlash;
    [
        Some(Rule::two(pos.0, pos.1, c + half, true)),
        Some(Rule::two(neg.0, neg.1, half - c, true)),
    ]
}

/// A cam's rule: the follower's travel `x` stays at or above the lift at
/// the cam's angle θ, `x − lift(θ) ≥ 0`. Its Jacobian on the cam is the
/// profile's slope there, so a rising cam pushes the follower up and a
/// follower pressing down holds the cam back.
fn cam_rule(
    cam: JointId,
    follower: JointId,
    profile: &CamProfile,
    q: &impl Fn(JointId) -> f64,
) -> Rule {
    let theta = q(cam);
    let c = q(follower) - profile.lift(theta);
    Rule::two(
        (follower.index(), 1.0),
        (cam.index(), -profile.slope(theta)),
        c,
        true,
    )
}

/// An angle difference brought into `(−π, π]`.
fn wrap(d: f64) -> f64 {
    d - TAU * floor((d + PI) / TAU)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Angle differences are brought into (−π, π] so a hinge turning past
    /// half a turn keeps counting up instead of jumping back by 2π.
    #[test]
    fn wrap_brings_differences_into_half_a_turn() {
        assert!((wrap(1.5 * PI) + 0.5 * PI).abs() < 1e-12);
        assert!((wrap(-1.5 * PI) - 0.5 * PI).abs() < 1e-12);
        assert!((wrap(0.25) - 0.25).abs() < 1e-15);
    }

    /// A gear pair with no backlash is one rigid, two-sided rule carrying
    /// the ratio as the driver's coefficient.
    #[test]
    fn a_gear_without_backlash_is_one_rigid_rule() {
        let [a, b] = gear_rules(JointId(0), JointId(1), 21.0 / 9.0, 0.0, 0.01);
        let a = a.unwrap();
        assert!(b.is_none());
        assert!(!a.one_sided);
        assert_eq!(a.terms, [(1, 1.0), (0, 21.0 / 9.0)]);
        assert_eq!(a.c, 0.01);
    }

    /// With 0.1 rad of backlash and the teeth 0.02 rad off centre, the
    /// gap to one face is 0.05 + 0.02 = 0.07 and to the other 0.05 − 0.02
    /// = 0.03: two one-sided rules pushing opposite ways.
    #[test]
    fn backlash_makes_two_one_sided_rules_either_side_of_the_gap() {
        let [a, b] = gear_rules(JointId(0), JointId(1), 2.0, 0.1, 0.02);
        let (a, b) = (a.unwrap(), b.unwrap());
        assert!(a.one_sided && b.one_sided);
        assert!((a.c - 0.07).abs() < 1e-12);
        assert!((b.c - 0.03).abs() < 1e-12);
        assert_eq!(b.terms, [(1, -1.0), (0, -2.0)]);
    }

    /// A follower 2 mm above a cam lifting 5 mm at its angle is 3 mm
    /// inside the cam (C = −0.003): the rule pushes it out, and pulls on
    /// the cam with minus the profile's slope.
    #[test]
    fn a_cam_rule_measures_the_follower_against_the_lift() {
        let profile = CamProfile::new(alloc::vec![0.0, 0.01]).unwrap();
        let q = |j: JointId| if j == JointId(0) { 0.5 * PI } else { 0.002 };
        let rule = cam_rule(JointId(0), JointId(1), &profile, &q);
        assert!((rule.c + 0.003).abs() < 1e-12);
        assert!(rule.one_sided);
        assert!((rule.terms[1].1 + 0.01 / PI).abs() < 1e-12);
    }

    /// A ratchet wheel 1.4 teeth round sits behind tooth 1; one resting a
    /// hair under tooth 2 (to rounding) counts tooth 2.
    #[test]
    fn a_ratchet_watches_the_last_tooth_passed() {
        let kind = CouplingKind::Ratchet {
            wheel: JointId(0),
            pitch: 0.1,
        };
        let tooth = |a: f64| watch(&kind, &|_| a).tooth.unwrap();
        assert!((tooth(0.14) - 0.1).abs() < 1e-12);
        assert!((tooth(0.2 - 1e-12) - 0.2).abs() < 1e-12);
    }

    /// A gear watches its rule value (to keep as the offset), and an
    /// escapement its pendulum; a cam watches nothing.
    #[test]
    fn each_coupling_watches_only_what_it_needs() {
        let gear = Coupling::gear_pair(JointId(0), JointId(1), 2, 1)
            .unwrap()
            .kind;
        let q = |j: JointId| if j == JointId(0) { 0.5 } else { 0.25 };
        assert_eq!(
            watch(&gear, &q),
            Watched {
                offset: Some(0.25 + 2.0 * 0.5),
                ..Watched::default()
            }
        );
        let cam = Coupling::cam(
            JointId(0),
            JointId(1),
            CamProfile::new(alloc::vec![0.0, 0.0]).unwrap(),
        )
        .unwrap()
        .kind;
        assert_eq!(watch(&cam, &q), Watched::default());
    }

    /// A 2 cm pinion on joint 0 driving the rack on joint 1 names both
    /// joints; a zero radius, or a pinion that is its own rack, is
    /// refused.
    #[test]
    fn rack_and_pinion_ties_a_hinge_to_a_slider() {
        let c = Coupling::rack_and_pinion(JointId(0), JointId(1), 0.02).unwrap();
        assert_eq!(c.joints(), alloc::vec![JointId(0), JointId(1)]);
        assert!(Coupling::rack_and_pinion(JointId(0), JointId(1), 0.0).is_err());
        assert!(Coupling::rack_and_pinion(JointId(2), JointId(2), 0.02).is_err());
    }

    /// Only an escapement coupling answers `as_escapement`; a gear does
    /// not pretend to be one.
    #[test]
    fn as_escapement_finds_only_escapements() {
        let e = Escapement::new(JointId(0), JointId(1), 30, 0.035).unwrap();
        let c = Coupling::escapement(e.clone());
        assert_eq!(c.as_escapement(), Some(&e));
        let gear = Coupling::gear_pair(JointId(0), JointId(1), 2, 1).unwrap();
        assert!(gear.as_escapement().is_none());
    }
}
