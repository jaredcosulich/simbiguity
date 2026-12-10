//! The walk demo's level: one room with everything a first-person
//! controller has to cope with, built in metres as plain [`TriMesh`]es.
//! Each piece is drawn by the renderer and collided with by physics, from
//! the very same triangles.
//!
//! ```text
//!   z = −8 ┌──────────────────────────────────┐
//!          │ landing 2 m ┊      50° slope     │
//!          │ (ledge on   ┊                    │
//!          │  its +x)    ┊     ╱ 45° wall     │  ramp platform 1 m
//!          │ ▤ stairs    ┊                    │  ▱ 20° ramp
//!          │ ▤ 10 × 0.2 m      ■ crate  ▭ 0.15 m step
//!   z = +8 └──────────────────────────────────┘
//!         x = −8          start (0, 0, 5)      x = +8
//! ```

use std::vec::Vec;

use simbiguity_geometry::{Transform, TriMesh};
use simbiguity_math::{float, Quat, Vec3};

/// Half the room's width and depth, metres.
pub const HALF: f64 = 8.0;
/// Wall height, metres.
pub const WALL_HEIGHT: f64 = 3.0;
/// Each stair's rise, metres (one step height: just climbable).
pub const RISER: f64 = 0.2;
/// Each stair's going (tread depth), metres.
pub const TREAD: f64 = 0.3;
/// How many stairs.
pub const STAIRS: usize = 10;
/// The walkable ramp's incline, degrees.
pub const RAMP_DEGREES: f64 = 20.0;
/// The too-steep slope's incline, degrees.
pub const STEEP_DEGREES: f64 = 50.0;
/// Where the player starts (their soles), facing −Z.
pub const START: Vec3 = Vec3::new(0.0, 0.0, 5.0);

/// One piece of the level: a name to show under the crosshair, its
/// triangles, and its colour (linear RGB).
#[derive(Debug, Clone, PartialEq)]
pub struct Piece {
    /// What the readout calls it.
    pub label: &'static str,
    /// Its triangles, in world coordinates.
    pub mesh: TriMesh,
    /// Linear RGB.
    pub color: [f32; 3],
}

/// Every piece of the level, in a fixed order.
pub fn level() -> Vec<Piece> {
    let mut out = Vec::new();
    let mut add = |label, mesh, color| out.push(Piece { label, mesh, color });

    add(
        "Floor",
        TriMesh::plane(2.0 * HALF, 2.0 * HALF),
        [0.42, 0.40, 0.37],
    );
    for (centre, size) in [
        (Vec3::new(0.0, 0.0, -HALF), Vec3::new(2.0 * HALF, 0.0, 0.2)),
        (Vec3::new(0.0, 0.0, HALF), Vec3::new(2.0 * HALF, 0.0, 0.2)),
        (Vec3::new(-HALF, 0.0, 0.0), Vec3::new(0.2, 0.0, 2.0 * HALF)),
        (Vec3::new(HALF, 0.0, 0.0), Vec3::new(0.2, 0.0, 2.0 * HALF)),
    ] {
        add(
            "Wall",
            block(
                centre + Vec3::Y * (WALL_HEIGHT * 0.5),
                Vec3::new(size.x, WALL_HEIGHT, size.z),
            ),
            [0.70, 0.67, 0.60],
        );
    }

    // Ten 0.2 m risers climbing toward −Z, then a 2 m landing whose +x
    // edge is a ledge to walk off.
    let mut stairs = TriMesh::default();
    for i in 1..=STAIRS {
        let top = RISER * i as f64;
        let front = 2.0 - TREAD * (i - 1) as f64;
        stairs.append(&block(
            Vec3::new(-6.0, top * 0.5, front - TREAD * 0.5),
            Vec3::new(2.0, top, TREAD),
        ));
    }
    add("Stairs (0.2 m risers)", stairs, [0.55, 0.36, 0.22]);
    let stair_end = 2.0 - TREAD * STAIRS as f64;
    let landing_height = RISER * STAIRS as f64;
    add(
        "Landing (a 2 m ledge)",
        block(
            Vec3::new(-5.0, landing_height * 0.5, (stair_end - 6.0) * 0.5),
            Vec3::new(4.0, landing_height, stair_end + 6.0),
        ),
        [0.48, 0.32, 0.20],
    );

    // A 20° ramp up to a 1 m platform: walkable.
    let ramp_height = 1.0;
    let ramp_run = ramp_height / float::tan(RAMP_DEGREES.to_radians());
    let ramp_top = 3.0 - ramp_run;
    add(
        "Ramp (20°)",
        wedge(5.0, 7.0, 3.0, ramp_top, ramp_height),
        [0.35, 0.50, 0.62],
    );
    // The platform carries on from the top of the ramp back to z = −3.
    add(
        "Ramp platform (1 m)",
        block(
            Vec3::new(6.0, ramp_height * 0.5, (ramp_top - 3.0) * 0.5),
            Vec3::new(2.0, ramp_height, ramp_top + 3.0),
        ),
        [0.30, 0.42, 0.52],
    );

    // A 50° slope: too steep to walk up.
    let steep_height = 1.5;
    let steep_run = steep_height / float::tan(STEEP_DEGREES.to_radians());
    add(
        "Steep slope (50°)",
        wedge(-1.5, 1.5, -4.0, -4.0 - steep_run, steep_height),
        [0.62, 0.30, 0.28],
    );

    // A free-standing wall at 45° to slide along.
    add(
        "Angled wall (45°)",
        TriMesh::cuboid(Vec3::new(3.0, 2.0, 0.2)).transformed(&Transform {
            position: Vec3::new(3.0, 1.0, -1.0),
            rotation: Quat::from_axis_angle(Vec3::Y, core::f64::consts::FRAC_PI_4),
            ..Transform::IDENTITY
        }),
        [0.66, 0.60, 0.40],
    );

    add(
        "Crate (0.6 m: too tall to step on)",
        block(Vec3::new(-2.0, 0.3, 2.0), Vec3::new(0.6, 0.6, 0.6)),
        [0.60, 0.46, 0.26],
    );
    add(
        "Low platform (0.15 m: step up)",
        block(Vec3::new(2.5, 0.075, 3.0), Vec3::new(1.2, 0.15, 1.2)),
        [0.50, 0.55, 0.45],
    );

    // An open-backed bookshelf facing +x: two sides and two shelves. Books
    // pushed from the front tip off the back onto the floor.
    let mut shelf = TriMesh::default();
    for z in [SHELF.z - 0.615, SHELF.z + 0.615] {
        shelf.append(&block(
            Vec3::new(SHELF.x, 0.9, z),
            Vec3::new(SHELF_DEPTH, 1.8, 0.03),
        ));
    }
    for y in SHELF_HEIGHTS {
        shelf.append(&block(
            Vec3::new(SHELF.x, y - 0.015, SHELF.z),
            Vec3::new(SHELF_DEPTH, 0.03, 1.2),
        ));
    }
    add("Bookshelf (pine)", shelf, [0.62, 0.48, 0.30]);

    for (label, mesh, color) in crate::props::room_furnishings() {
        add(label, mesh, color);
    }
    out
}

/// The middle of the bookshelf's footprint.
pub const SHELF: Vec3 = Vec3::new(-3.4, 0.0, 5.2);
/// How deep its shelves are (along x), metres.
pub const SHELF_DEPTH: f64 = 0.32;
/// The tops of its two shelves, metres.
pub const SHELF_HEIGHTS: [f64; 2] = [0.5, 1.15];

/// A box of `size` centred on `centre`.
fn block(centre: Vec3, size: Vec3) -> TriMesh {
    TriMesh::cuboid(size).transformed(&Transform::from_position(centre))
}

/// A solid wedge across `x0..x1` that rises from the floor at `z_low` to
/// `height` at `z_high` (`z_high < z_low`, so it climbs toward −Z), with a
/// vertical back.
fn wedge(x0: f64, x1: f64, z_low: f64, z_high: f64, height: f64) -> TriMesh {
    let a = Vec3::new(x0, 0.0, z_low);
    let b = Vec3::new(x1, 0.0, z_low);
    let c = Vec3::new(x1, height, z_high);
    let d = Vec3::new(x0, height, z_high);
    let e = Vec3::new(x0, 0.0, z_high);
    let f = Vec3::new(x1, 0.0, z_high);
    let mut m = TriMesh::default();
    face(&mut m, &[a, b, c, d]); // the slope
    face(&mut m, &[f, e, d, c]); // back, facing −Z
    face(&mut m, &[a, e, f, b]); // bottom
    face(&mut m, &[a, d, e]); // −X side
    face(&mut m, &[b, f, c]); // +X side
    m
}

/// Adds the flat convex polygon `corners` (counter-clockwise seen from
/// outside) as a fan of triangles with its own vertices and normal.
fn face(m: &mut TriMesh, corners: &[Vec3]) {
    let n = (corners[1] - corners[0])
        .cross(corners[2] - corners[0])
        .normalize()
        .unwrap_or(Vec3::Y);
    let first = m.positions.len() as u32;
    for &p in corners {
        m.positions.push(p);
        m.normals.push(n);
    }
    for k in 1..corners.len() as u32 - 1 {
        m.indices
            .extend_from_slice(&[first, first + k, first + k + 1]);
        m.materials.push(0);
    }
}
