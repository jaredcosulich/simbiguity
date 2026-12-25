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

use simbiguity_geometry::{Aabb, TriMesh};
use simbiguity_materials::Finish;
use simbiguity_math::{float, Quat, Vec3};
use simbiguity_physics::{PhysicsError, RigidBody};
use simbiguity_props::RoomPreset;

use crate::walk_level::{RAMP_DEGREES, SHELF, SHELF_DEPTH, SHELF_HEIGHTS};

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
        "Floor" | "Stairs" | "Landing" | "Table" | "Skirting" | "Door" => "oak",
        "Chair" | "Frame" => "walnut",
        "Wall" | "Angled" => "lime-plaster",
        "Ramp" | "Bookshelf" | "Crate" | "Window" => "pine",
        "Rug" | "Sofa" | "Books" => "linen",
        "Steep" | "Radiator" => "slate",
        "Coping" | "Sandstone" => "sandstone",
        "Hardware" => "brass",
        _ => "concrete",
    }
}

/// Courtyard [`RoomPreset`] configured with keep-out boxes around the walk
/// demo's stairs, landing, ramps, steep slope, angled wall, crate pyramid,
/// bookshelf and player spawn so no kit geometry intrudes into the course.
#[inline(always)]
pub fn courtyard_preset(seed: u64) -> RoomPreset {
    RoomPreset::courtyard(seed)
        .with_include_shell(false)
        // Stairs + landing (west side)
        .with_keep_out(Aabb {
            min: Vec3::new(-7.4, 0.02, -6.4),
            max: Vec3::new(-2.8, 2.8, 2.4),
        })
        // 20° ramp + platform (east side)
        .with_keep_out(Aabb {
            min: Vec3::new(4.6, 0.02, -3.4),
            max: Vec3::new(7.4, 2.4, 3.4),
        })
        // 50° steep slope + 45° angled wall + centre obstacles
        .with_keep_out(Aabb {
            min: Vec3::new(-2.6, 0.02, -5.8),
            max: Vec3::new(4.4, 2.4, 3.8),
        })
        // Bookshelf, start zone and crate pyramid (south side)
        .with_keep_out(Aabb {
            min: Vec3::new(-4.0, 0.02, 4.2),
            max: Vec3::new(5.6, 2.2, 7.2),
        })
}

/// Static prop-kit courtyard trim, period house facades and study-alcove
/// furnishings built from [`courtyard_preset`] and grouped by catalog material
/// as `(label, mesh, colour)`.
pub fn room_furnishings() -> Vec<(&'static str, TriMesh, [f32; 3])> {
    let Ok(built) = courtyard_preset(301).build() else {
        return Vec::new();
    };
    let groups: &[(&str, &str, [f32; 3])] = &[
        (
            "sandstone",
            "Sandstone trim (courtyard)",
            [0.84, 0.80, 0.74],
        ),
        ("oak", "Table & doors (oak, prop kit)", [0.46, 0.30, 0.16]),
        ("walnut", "Chair (walnut, prop kit)", [0.24, 0.14, 0.09]),
        (
            "pine",
            "Window & shelving (pine, prop kit)",
            [0.86, 0.82, 0.76],
        ),
        ("linen", "Rug & textiles (woven linen)", [0.52, 0.24, 0.16]),
        ("cast-iron", "Radiator (cast iron)", [0.26, 0.28, 0.30]),
        ("brass", "Hardware (brass)", [0.86, 0.68, 0.28]),
    ];
    let mut buckets: Vec<(&'static str, TriMesh, [f32; 3])> = groups
        .iter()
        .map(|&(_, label, col)| (label, TriMesh::default(), col))
        .collect();
    let mut other = TriMesh::default();

    for part in &built.prop.parts {
        if part.mesh.triangle_count() == 0 {
            continue;
        }
        if let Some(pos) = groups.iter().position(|&(mat, _, _)| mat == part.material) {
            buckets[pos].1.append(&part.mesh);
        } else {
            other.append(&part.mesh);
        }
    }
    let mut out: Vec<(&'static str, TriMesh, [f32; 3])> = buckets
        .into_iter()
        .filter(|(_, m, _)| m.triangle_count() > 0)
        .collect();
    if other.triangle_count() > 0 {
        out.push(("Books & clutter (prop kit)", other, [0.48, 0.34, 0.24]));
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
