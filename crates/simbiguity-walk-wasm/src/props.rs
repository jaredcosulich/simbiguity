//! The loose things in the walk room: rigid bodies that fall, slide,
//! stack and get knocked about, made of catalog materials so their masses
//! and frictions are real.
//!
//! - **Books** stand on the open-backed bookshelf. Push one (look at it,
//!   press <kbd>E</kbd>) and it tips off the back and lands on the floor.
//! - **A pyramid of six pine crates** stands near the front wall. Walk
//!   into it: the walker is a kinematic body, infinitely heavy to whatever
//!   it pushes, so the crates topple.
//! - **An oak crate rests on the pine 20° ramp.** Oak on pine grips at
//!   μ = √(0.62 × 0.40) ≈ 0.50, more than tan 20° ≈ 0.36, so it stays put.
//!   Wet the ramp and the friction drops (a full soak keeps 60 % of it):
//!   past about two-thirds wet, μ falls below tan 20° and it slides.

use std::vec::Vec;

use simbiguity_geometry::{Transform, TriMesh};
use simbiguity_materials::Finish;
use simbiguity_math::{float, Quat, Vec3};
use simbiguity_physics::{PhysicsError, RigidBody};
use simbiguity_props::dimensions::TABLE_HEIGHT;
use simbiguity_props::{clutter, fixtures, furniture, mouldings, Imperfection};

use crate::walk_level::{HALF, RAMP_DEGREES, SHELF, SHELF_DEPTH, SHELF_HEIGHTS};

/// A loose object: what the crosshair calls it, its body, its catalog
/// material id, its per-instance variation seed, and an optional dye tint.
#[derive(Debug, Clone)]
pub struct Prop {
    /// Label under the crosshair.
    pub label: &'static str,
    /// The rigid body.
    pub body: RigidBody,
    /// Catalog material id for rendering (e.g. `"pine"`, `"oak"`, `"linen"`, `"leather"`).
    pub material: &'static str,
    /// Per-instance variation seed so copies never look identical.
    pub seed: u64,
    /// Optional linear RGB tint multiplier (`[1.0; 3]` for natural wood).
    pub color: [f32; 3],
}

/// Which catalog material each level piece is surfaced in (by its label's
/// first word).
pub fn piece_material(label: &str) -> &'static str {
    match label.split_whitespace().next().unwrap_or("") {
        "Floor" | "Stairs" | "Landing" | "Table" | "Skirting" => "oak",
        "Chair" => "walnut",
        "Wall" | "Angled" => "lime-plaster",
        "Ramp" | "Bookshelf" | "Crate" => "pine",
        "Rug" | "Sofa" => "linen",
        "Steep" | "Radiator" => "slate",
        _ => "concrete",
    }
}

/// Static prop-kit furnishings placed around the walk room (away from the
/// stairs, ramps, bookshelf and crate pyramid) as `(label, mesh, colour)`.
pub fn room_furnishings() -> Vec<(&'static str, TriMesh, [f32; 3])> {
    let mut out = Vec::new();
    let h = HALF - 0.105;

    // Swept skirting boards along each perimeter wall separately so no AABB
    // spans the room's interior air.
    let runs = [
        [Vec3::new(h, 0.0, -h), Vec3::new(-h, 0.0, -h)],
        [Vec3::new(-h, 0.0, -h), Vec3::new(-h, 0.0, h)],
        [Vec3::new(-h, 0.0, h), Vec3::new(h, 0.0, h)],
        [Vec3::new(h, 0.0, h), Vec3::new(h, 0.0, -h)],
    ];
    for (idx, run) in runs.iter().enumerate() {
        if let Ok(sk) = mouldings::skirting(run, "oak", 301 + idx as u64) {
            out.push(("Skirting (oak)", sk.to_trimesh(), [0.52, 0.36, 0.22]));
        }
    }

    // Study corner in the clear area on the west-front side (-5.6, 0, 5.6).
    let table_pos = Vec3::new(-5.8, 0.0, 5.6);
    if let Ok(rug) = clutter::rug(2.4, 1.8, 302) {
        let m = rug
            .transformed(&Transform::from_position(table_pos))
            .to_trimesh();
        out.push(("Rug (woven linen)", m, [0.52, 0.24, 0.16]));
    }
    if let Ok(tbl) = furniture::table(1.35, 0.72, TABLE_HEIGHT, 303) {
        let m = tbl
            .transformed(&Transform::from_position(table_pos))
            .to_trimesh();
        out.push(("Table (oak, prop kit)", m, [0.46, 0.30, 0.16]));
    }
    for (idx, (dx, yaw)) in [(-0.35, 0.15), (0.35, -0.20)].into_iter().enumerate() {
        let seed = 310 + idx as u64 * 17;
        let imp = Imperfection::from_seed(seed, 0.12, 0.02, 0.0);
        let ch = furniture::chair(seed);
        let tf = Transform {
            position: table_pos + Vec3::new(dx + imp.offset_xz[0], 0.0, -0.68 + imp.offset_xz[1]),
            rotation: Quat::from_axis_angle(Vec3::Y, yaw + imp.yaw),
            ..Transform::IDENTITY
        };
        out.push((
            "Chair (walnut, prop kit)",
            ch.transformed(&tf).to_trimesh(),
            [0.24, 0.14, 0.09],
        ));
    }
    if let Ok(rad) = fixtures::radiator(8, 0.66, 330) {
        let tf = Transform::from_position(Vec3::new(-5.8, 0.0, h - 0.12));
        out.push((
            "Radiator (cast iron)",
            rad.transformed(&tf).to_trimesh(),
            [0.26, 0.28, 0.30],
        ));
    }
    out
}

/// Book sizes (half extents: depth, height, thickness) and colours.
const BOOKS: [(Vec3, [f32; 3]); 7] = [
    (Vec3::new(0.11, 0.12, 0.020), [0.55, 0.10, 0.10]),
    (Vec3::new(0.10, 0.11, 0.015), [0.10, 0.25, 0.50]),
    (Vec3::new(0.11, 0.13, 0.025), [0.15, 0.40, 0.20]),
    (Vec3::new(0.09, 0.10, 0.018), [0.70, 0.55, 0.15]),
    (Vec3::new(0.11, 0.12, 0.022), [0.35, 0.15, 0.40]),
    (Vec3::new(0.10, 0.115, 0.016), [0.80, 0.80, 0.75]),
    (Vec3::new(0.11, 0.125, 0.020), [0.20, 0.20, 0.22]),
];

/// Half the size of each pyramid crate, metres.
pub const CRATE_HALF: f64 = 0.2;
/// Board thickness of the hollow crates, metres.
pub const CRATE_WALL: f64 = 0.015;
/// Where the crate pyramid stands (middle of its bottom row, on the floor).
pub const PYRAMID: Vec3 = Vec3::new(4.2, 0.0, 6.4);
/// Half the size of the crate on the ramp, metres.
pub const RAMP_CRATE_HALF: f64 = 0.15;
/// Where along the ramp (z) the oak crate rests.
pub const RAMP_CRATE_Z: f64 = 1.6;
/// Across the ramp (x) where the oak crate rests.
pub const RAMP_CRATE_X: f64 = 6.6;

/// Every loose object, in a fixed order. The ramp crate is last.
pub fn props() -> Result<Vec<Prop>, PhysicsError> {
    let mut out = Vec::new();
    let mut seed: u64 = 1;

    // Books standing on both shelves, spines facing +x, bound in linen or leather.
    for (row, &top) in SHELF_HEIGHTS.iter().enumerate() {
        let mut z = SHELF.z - 0.52;
        for (idx, &(half, color)) in BOOKS.iter().cycle().skip(row * 3).take(9).enumerate() {
            let centre = Vec3::new(
                SHELF.x + SHELF_DEPTH * 0.5 - half.x - 0.01,
                top + half.y,
                z + half.z,
            );
            z += 2.0 * half.z + 0.012;
            let body = RigidBody::new_box(1.0, half, centre)?.made_of("paper", Finish::Raw, 0.0)?;
            let binding = if (row + idx) % 2 == 0 {
                "linen"
            } else {
                "leather"
            };
            out.push(Prop {
                label: "Book (paper)",
                body: with_bounce(body, 0.1),
                material: binding,
                seed,
                color,
            });
            seed += 1;
        }
    }

    // A 3–2–1 pyramid of pine crates.
    let h = CRATE_HALF;
    let gap = 0.01;
    for (row, count) in [3usize, 2, 1].into_iter().enumerate() {
        for k in 0..count {
            let offset = (k as f64 - (count as f64 - 1.0) * 0.5) * (2.0 * h + gap);
            let centre = PYRAMID + Vec3::new(offset, h + row as f64 * 2.0 * h, 0.0);
            // Crates are hollow: pine boards CRATE_WALL thick.
            let inner = h - CRATE_WALL;
            let wood = 8.0 * (h * h * h - inner * inner * inner);
            let body = RigidBody::new_box(1.0, Vec3::new(h, h, h), centre)?.made_of(
                "pine",
                Finish::Raw,
                0.0,
            )?;
            let density = body.mass / body.shape.volume();
            let body = body.with_mass(density * wood)?;
            out.push(Prop {
                label: "Crate (pine)",
                body: with_bounce(body, 0.2),
                material: "pine",
                seed,
                color: [1.0, 1.0, 1.0],
            });
            seed += 1;
        }
    }

    // An oak crate resting on the ramp, tilted to lie flat on it. The ramp
    // climbs toward −z, so its surface normal leans toward +z.
    let tilt = RAMP_DEGREES.to_radians();
    let normal = Vec3::new(0.0, float::cos(tilt), float::sin(tilt));
    let surface = Vec3::new(
        RAMP_CRATE_X,
        (3.0 - RAMP_CRATE_Z) * float::tan(tilt),
        RAMP_CRATE_Z,
    );
    let r = RAMP_CRATE_HALF;
    let mut body = RigidBody::new_box(1.0, Vec3::new(r, r, r), surface + normal * r)?.made_of(
        "oak",
        Finish::Raw,
        0.0,
    )?;
    body.orientation = Quat::from_axis_angle(Vec3::X, tilt);
    out.push(Prop {
        label: "Crate on the ramp (oak)",
        body: with_bounce(body, 0.1),
        material: "oak",
        seed,
        color: [1.0, 1.0, 1.0],
    });
    Ok(out)
}

fn with_bounce(mut b: RigidBody, e: f64) -> RigidBody {
    b.restitution = e;
    b
}
