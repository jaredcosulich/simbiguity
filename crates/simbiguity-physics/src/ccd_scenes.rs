//! Ready-made scenes for small, fast, thin things: keys, coins and pins
//! dropped onto paper, felt and oak, a sheet pulled from under a key, a
//! spun coin settling, and a room of 200 bodies. The continuous-collision
//! tests and the `drop_table` example both run these, so the numbers the
//! example prints are the numbers the tests check.
//!
//! Every scene runs at 60 Hz ([`DT`]) under standard-ish gravity ([`G`]),
//! the rate the demos use, and each measurement comes with the textbook
//! answer it should match.

use crate::constraints::Ground;
use crate::error::PhysicsError;
use crate::id::BodyId;
use crate::rigid::{RigidBody, Shape};
use crate::world::{PhysicsInput, World};
use alloc::vec::Vec;
use simbiguity_core::Rng;
use simbiguity_math::float::{cos, round, sin, sqrt};
use simbiguity_math::{Quat, Vec3};

/// One physics step, seconds (60 Hz).
pub const DT: f64 = 1.0 / 60.0;
/// Gravity, m/s².
pub const G: f64 = 9.81;
/// The sheet hangs this high (m) above the floor, held flat at its edges.
pub const SHEET_Y: f64 = 0.10;
/// Half the sheet's width and depth, m: wide enough that a bounce rarely
/// carries an item off its edge.
pub const SHEET_HALF: f64 = 0.5;
/// Friction between the key and the pulled sheet.
pub const MU: f64 = 0.3;
/// The pulled sheet's mass, kg.
pub const SHEET_MASS: f64 = 0.2;
/// A key's mass, kg.
pub const KEY_MASS: f64 = 0.045;
/// Half a key's thickness, m.
const KEY_HALF_THICK: f64 = 0.0015;

/// Something small to drop.
#[derive(Debug, Clone, Copy)]
pub struct Item {
    /// What it is, for printing.
    pub name: &'static str,
    /// Its mass, kg.
    pub mass: f64,
    /// Builds its shape.
    pub shape: fn() -> Shape,
}

/// A brass door key: 6 cm long, 2 cm wide, 3 mm thick.
pub fn key_shape() -> Shape {
    Shape::Box {
        half_extents: Vec3::new(0.03, KEY_HALF_THICK, 0.01),
    }
}

/// A coin: 24 mm across, 1.75 mm thick, as a 16-sided prism.
pub fn coin_shape() -> Shape {
    let mut points = Vec::with_capacity(32);
    for k in 0..16 {
        let a = k as f64 * core::f64::consts::TAU / 16.0;
        for y in [-0.000875, 0.000875] {
            points.push(Vec3::new(0.012 * cos(a), y, 0.012 * sin(a)));
        }
    }
    Shape::Hull { points }
}

/// A dressmaker's pin: 3 cm long, 0.6 mm across.
pub fn pin_shape() -> Shape {
    Shape::Capsule {
        half_height: 0.0147,
        r: 0.0003,
    }
}

/// The three things the drop table drops.
pub const ITEMS: [Item; 3] = [
    Item {
        name: "key",
        mass: KEY_MASS,
        shape: key_shape,
    },
    Item {
        name: "coin",
        mass: 0.0075,
        shape: coin_shape,
    },
    Item {
        name: "pin",
        mass: 0.0001,
        shape: pin_shape,
    },
];

/// Flat things to land on: name and thickness (m).
pub const SURFACES: [(&str, f64); 3] = [("paper", 0.0004), ("felt", 0.003), ("oak", 0.018)];

/// Drop heights, metres above the sheet.
pub const HEIGHTS: [f64; 3] = [0.25, 1.0, 2.0];

/// A world under gravity with nothing in it.
fn falling_world() -> World {
    let mut w = World::new();
    w.gravity.acceleration = Vec3::new(0.0, -G, 0.0);
    w
}

/// A world with a floor, a fixed sheet `thickness` thick whose top is at
/// [`SHEET_Y`], and `item` released `height` m above it with a seeded
/// random tilt, spin and sideways offset drawn from `rng`. Continuous
/// collision is on if `continuous`. Returns the world and the item's
/// [`BodyId`].
pub fn drop_scene(
    item: &Item,
    thickness: f64,
    height: f64,
    rng: &mut Rng,
    continuous: bool,
) -> Result<(World, BodyId), PhysicsError> {
    let mut w = falling_world();
    w.rigid.continuous = continuous;
    w.ground = Some(Ground {
        y: 0.0,
        restitution: 0.1,
        friction: 0.5,
    });
    let sheet = RigidBody::new_kinematic(
        Shape::Box {
            half_extents: Vec3::new(SHEET_HALF, thickness * 0.5, SHEET_HALF),
        },
        Vec3::new(0.0, SHEET_Y - thickness * 0.5, 0.0),
    )?;
    w.add_body(sheet);
    let mut b = RigidBody::new(item.mass, (item.shape)(), Vec3::ZERO)?;
    let axis = Vec3::new(
        rng.range(-1.0, 1.0),
        rng.range(-1.0, 1.0),
        rng.range(-1.0, 1.0),
    );
    b.orientation = Quat::from_axis_angle(axis.normalize().unwrap_or(Vec3::Y), rng.range(0.0, 3.0));
    b.angular_velocity = Vec3::new(
        rng.range(-5.0, 5.0),
        rng.range(-5.0, 5.0),
        rng.range(-5.0, 5.0),
    );
    b.position = Vec3::new(
        rng.range(-0.1, 0.1),
        SHEET_Y + height + b.shape.half_extents().length(),
        rng.range(-0.1, 0.1),
    );
    b.restitution = 0.2;
    b.ccd = true;
    let id = w.add_body(b);
    Ok((w, id))
}

/// How far (m) inside the sheet's edge an item must be to count as under
/// it: a little more than a key's half-length, so an item that bounced off
/// the edge and slid underneath along the floor is not mistaken for one
/// that went through.
pub const EDGE_INSET: f64 = 0.04;

/// Whether a body whose centre is at `p` went through a sheet
/// `thickness` thick: it is below the sheet's middle and well inside its
/// edges (the floor catches it there), or it blew up to NaN, which must
/// not hide behind comparisons that are always false.
pub fn under_sheet(p: Vec3, thickness: f64) -> bool {
    if !p.is_finite() {
        return true;
    }
    let edge = SHEET_HALF - EDGE_INSET;
    p.x.abs() < edge && p.z.abs() < edge && p.y < SHEET_Y - thickness * 0.5
}

/// Steps long enough for a drop from `height` m to land and settle: the
/// free-fall time √(2h/g) (from a little above, to cover the release
/// height), plus one second. Keys tumble and dip a few millimetres as
/// they land, then recover, so the verdict waits for that.
pub fn settle_steps(height: f64) -> usize {
    (sqrt(2.0 * (height + 0.1) / G) / DT) as usize + 60
}

/// Drops `item` `count` times onto a sheet `thickness` thick from
/// `height` m (poses seeded by `seed`) and returns how many ended up
/// under it ([`under_sheet`]) once settled.
pub fn tunnelled(
    item: &Item,
    thickness: f64,
    height: f64,
    count: usize,
    seed: u64,
    continuous: bool,
) -> Result<usize, PhysicsError> {
    let mut rng = Rng::new(seed);
    let steps = settle_steps(height);
    let mut through = 0;
    for _ in 0..count {
        let (mut w, k) = drop_scene(item, thickness, height, &mut rng, continuous)?;
        for _ in 0..steps {
            w.step(DT)?;
        }
        if under_sheet(w.bodies[k.index()].position, thickness) {
            through += 1;
        }
    }
    Ok(through)
}

/// The speed (m/s) a body has after falling `gap` m more from a look
/// where it was moving down at `v` m/s: √(v² + 2g·gap), energy
/// conservation over the rest of the fall.
pub fn speed_after(v: f64, gap: f64) -> f64 {
    sqrt(v * v + 2.0 * G * gap)
}

/// The speed (m/s) a key dropped flat `height` m onto 0.4 mm paper,
/// with continuous collision on, has as it touches the paper.
/// Textbook answer: √(2gh).
///
/// The world is looked at only once a step, so the touch itself falls
/// between two looks. The impact step is the first one in which
/// something other than gravity slowed the key: the paper's contact.
/// The speed at the touch is the last look before that step plus the
/// rest of the fall down to the paper's top ([`speed_after`]). If
/// speculative contacts braked the key early, that last look would be
/// slower than free fall and the answer would come out short.
pub fn impact_speed(height: f64) -> Result<f64, PhysicsError> {
    let mut w = falling_world();
    w.rigid.continuous = true;
    let thickness = SURFACES[0].1;
    w.bodies.push(RigidBody::new_kinematic(
        Shape::Box {
            half_extents: Vec3::new(SHEET_HALF, thickness * 0.5, SHEET_HALF),
        },
        Vec3::new(0.0, SHEET_Y - thickness * 0.5, 0.0),
    )?);
    let mut key = RigidBody::new(
        KEY_MASS,
        key_shape(),
        Vec3::new(0.0, SHEET_Y + KEY_HALF_THICK + height, 0.0),
    )?;
    key.ccd = true;
    w.bodies.push(key);
    // Generous: a free fall of `height` takes √(2h/g) s; allow ten times.
    let steps = 10 + (10.0 * sqrt(2.0 * height / G) / DT) as usize;
    let mut before = w.bodies[1].clone();
    for _ in 0..steps {
        w.step(DT)?;
        let free_fall = before.linear_velocity.y - G * DT;
        if w.bodies[1].linear_velocity.y > free_fall + 1e-9 {
            let gap = before.position.y - KEY_HALF_THICK - SHEET_Y;
            return Ok(speed_after(before.linear_velocity.y, gap));
        }
        before = w.bodies[1].clone();
    }
    // Never touched: no impact speed to report.
    Ok(0.0)
}

/// The steady pull (N) that accelerates the sheet at `accel` m/s² with
/// the key on it.
///
/// Friction can drag the key at most μ·g = 2.94 m/s². Below that, sheet
/// and key move together, so the pull is (M + m)·a. Above it, the key
/// slides and drags back on the sheet with μ·m·g, so the pull is
/// M·a + μ·m·g.
pub fn pull_force(accel: f64) -> f64 {
    if accel <= MU * G {
        (SHEET_MASS + KEY_MASS) * accel
    } else {
        SHEET_MASS * accel + MU * KEY_MASS * G
    }
}

/// How far (m) the key falls behind a sheet accelerated at `accel` for
/// `seconds`: nothing if friction can keep up, else ½(a − μg)t².
pub fn expected_slip(accel: f64, seconds: f64) -> f64 {
    let lag = accel - MU * G;
    if lag <= 0.0 {
        0.0
    } else {
        0.5 * lag * seconds * seconds
    }
}

/// A key resting on a 0.4 mm sheet on a slippery (frictionless) floor,
/// and the sheet pulled along x by [`pull_force`] so that it accelerates
/// at `accel` (m/s²) for `seconds`. Returns how far (m) the key slipped
/// relative to the sheet; compare [`expected_slip`].
///
/// The sheet is a real body pulled by a steady force, not a scripted one
/// whose speed is reset each step: a speed that jumps by a·Δt at every
/// step is an infinite acceleration for an instant, and would make even
/// a gently pulled key slip.
pub fn pulled_sheet(accel: f64, seconds: f64) -> Result<f64, PhysicsError> {
    let mut w = falling_world();
    w.rigid.sleep = false;
    w.ground = Some(Ground {
        y: 0.0,
        restitution: 0.0,
        friction: 0.0,
    });
    let mut sheet = RigidBody::new_box(
        SHEET_MASS,
        Vec3::new(0.3, 0.0002, 0.2),
        Vec3::new(0.0, 0.0002, 0.0),
    )?;
    sheet.friction = MU;
    sheet.friction_kinetic = MU * simbiguity_materials::DEFAULT_KINETIC_RATIO;
    w.bodies.push(sheet);
    let mut key = RigidBody::new(
        KEY_MASS,
        key_shape(),
        Vec3::new(0.0, 0.0004 + KEY_HALF_THICK, 0.0),
    )?;
    key.friction = MU;
    key.friction_kinetic = MU * simbiguity_materials::DEFAULT_KINETIC_RATIO;
    key.ccd = true;
    w.bodies.push(key);
    // Let the key settle onto the sheet first.
    for _ in 0..30 {
        w.step(DT)?;
    }
    let sheet0 = w.bodies[0].position.x;
    let key0 = w.bodies[1].position.x;
    let pull = pull_force(accel);
    for _ in 0..round(seconds / DT) as usize {
        let at = w.bodies[0].position;
        w.apply(PhysicsInput::PushBody {
            index: crate::id::BodyId(0),
            force: Vec3::new(pull, 0.0, 0.0),
            at,
        });
        w.step(DT)?;
    }
    let sheet_moved = w.bodies[0].position.x - sheet0;
    let key_moved = w.bodies[1].position.x - key0;
    Ok(sheet_moved - key_moved)
}

/// A coin spun flat at 20 rad/s on an oak table. Returns how far (m) its
/// centre wanders over the `seconds` after it has had two seconds to
/// settle: a coin at rest should not buzz.
pub fn coin_drift(seconds: f64) -> Result<f64, PhysicsError> {
    let mut w = falling_world();
    w.ground = Some(Ground {
        y: 0.0,
        restitution: 0.1,
        friction: 0.6,
    });
    let mut coin = RigidBody::new(0.0075, coin_shape(), Vec3::new(0.0, 0.000875, 0.0))?;
    coin.angular_velocity = Vec3::new(0.0, 20.0, 0.0);
    coin.ccd = true;
    w.bodies.push(coin);
    for _ in 0..120 {
        w.step(DT)?;
    }
    let start = w.bodies[0].position;
    let mut drift: f64 = 0.0;
    for _ in 0..round(seconds / DT) as usize {
        w.step(DT)?;
        drift = drift.max((w.bodies[0].position - start).length());
    }
    Ok(drift)
}

/// A room's worth of bodies: 180 boxes resting on the floor in a 15 × 12
/// grid and 20 keys (flagged small-and-fast) falling among them from
/// 1.5 m. Continuous collision is on if `continuous`.
pub fn room_scene(continuous: bool) -> Result<World, PhysicsError> {
    let mut w = falling_world();
    w.rigid.continuous = continuous;
    w.ground = Some(Ground {
        y: 0.0,
        restitution: 0.1,
        friction: 0.5,
    });
    for i in 0..180 {
        let (x, z) = ((i % 15) as f64 * 0.3, (i / 15) as f64 * 0.3);
        w.bodies.push(RigidBody::new_box(
            1.0,
            Vec3::new(0.1, 0.1, 0.1),
            Vec3::new(x, 0.1, z),
        )?);
    }
    for i in 0..20 {
        let mut key = RigidBody::new(
            KEY_MASS,
            key_shape(),
            Vec3::new(
                0.15 + (i % 5) as f64 * 0.9,
                1.5,
                0.15 + (i / 5) as f64 * 0.9,
            ),
        )?;
        key.ccd = true;
        w.bodies.push(key);
    }
    Ok(w)
}
