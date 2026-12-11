//! Tables, bookcases/shelving units and framed timber beds.

use alloc::vec::Vec;

use simbiguity_core::Rng;
use simbiguity_geometry::{Transform, TriMesh};
use simbiguity_materials::Finish;
use simbiguity_math::{Quat, Vec3};

use crate::{
    append_bevel_boxes, bevel_box, check_positive, ConvexPart, Imperfection, Prop, PropError,
    PropPart, SlidingPart,
};

use super::turned_leg_mesh;

/// A writing or dining table resting on `y = 0` with its top surface at exact
/// `height` (default [`crate::dimensions::TABLE_HEIGHT`] = 0.75 m), bevelled
/// oak tabletop, apron rails, four turned legs and brass foot ferrules.
pub fn table(width: f64, depth: f64, height: f64, seed: u64) -> Result<Prop, PropError> {
    check_positive(width, "table width")?;
    check_positive(depth, "table depth")?;
    check_positive(height, "table height")?;
    if height < 0.25 || width < 0.3 || depth < 0.3 {
        return Err(PropError::InvalidDimension("table too small for structure"));
    }

    let imp = Imperfection::from_seed(seed, 0.015, 0.004, 0.0);
    let top_thick = 0.036;
    let apron_h = 0.085;
    let apron_t = 0.024;
    let inset_x = (width * 0.5 - 0.075).max(0.08);
    let inset_z = (depth * 0.5 - 0.065).max(0.08);
    let leg_h = height - top_thick * 0.6;

    let mut wood = TriMesh::default();
    wood.append(&bevel_box(
        Vec3::new(0.0, height - top_thick * 0.5, 0.0),
        Vec3::new(width, top_thick, depth),
        0.005,
        3,
    ));

    let apron_y = height - top_thick - apron_h * 0.5 + 0.004;
    for (pos, size) in [
        (
            Vec3::new(0.0, apron_y, inset_z),
            Vec3::new(inset_x * 2.0, apron_h, apron_t),
        ),
        (
            Vec3::new(0.0, apron_y, -inset_z),
            Vec3::new(inset_x * 2.0, apron_h, apron_t),
        ),
        (
            Vec3::new(inset_x, apron_y, 0.0),
            Vec3::new(apron_t, apron_h, inset_z * 2.0),
        ),
        (
            Vec3::new(-inset_x, apron_y, 0.0),
            Vec3::new(apron_t, apron_h, inset_z * 2.0),
        ),
    ] {
        wood.append(&bevel_box(pos, size, 0.003, 2));
    }

    let mut brass = TriMesh::default();
    let leg_positions = [
        Vec3::new(-inset_x, 0.0, -inset_z),
        Vec3::new(inset_x, 0.0, -inset_z),
        Vec3::new(-inset_x, 0.0, inset_z),
        Vec3::new(inset_x, 0.0, inset_z),
    ];
    for (i, pos) in leg_positions.into_iter().enumerate() {
        let leg = turned_leg_mesh(leg_h, 0.018, 0.028, seed.wrapping_add(i as u64 * 13 + 7))
            .transformed(&Transform::from_position(pos));
        wood.append(&leg);
        let ferrule = TriMesh::bevelled_cylinder(0.020, 0.035, 0.002, 12, 2)
            .transformed(&Transform::from_position(pos + Vec3::new(0.0, 0.0175, 0.0)));
        brass.append(&ferrule);
    }

    let knob = TriMesh::lathe(
        &[
            [0.0, 0.0],
            [0.010, 0.0],
            [0.007, 0.008],
            [0.015, 0.016],
            [0.014, 0.024],
            [0.0, 0.027],
        ],
        12,
    )
    .transformed(&Transform {
        position: Vec3::new(0.0, apron_y, inset_z + apron_t * 0.5 - 0.002),
        rotation: Quat::from_axis_angle(Vec3::X, core::f64::consts::FRAC_PI_2),
        ..Transform::IDENTITY
    });
    brass.append(&knob);

    let mut prop = Prop::new();
    prop.push_part(PropPart::new(wood, "oak", Finish::Varnished, imp.wear_seed));
    prop.push_part(PropPart::new(
        brass,
        "brass",
        Finish::Polished,
        imp.wear_seed.wrapping_add(1),
    ));

    prop.push_collider(ConvexPart::from_centre_size(
        Vec3::new(0.0, height - (top_thick + apron_h) * 0.5, 0.0),
        Vec3::new(width, top_thick + apron_h, depth),
    ));
    for pos in leg_positions {
        prop.push_collider(ConvexPart::from_centre_size(
            pos + Vec3::new(0.0, leg_h * 0.5, 0.0),
            Vec3::new(0.056, leg_h, 0.056),
        ));
    }
    Ok(prop)
}

/// A bookcase / shelving unit resting on `y = 0` with bevelled side uprights,
/// a recessed back panel (optional via `backed`), plinth base, corniced crown
/// and `shelves` interior shelf boards. Front opens toward `+Z`.
pub fn shelf(
    width: f64,
    depth: f64,
    height: f64,
    shelves: usize,
    backed: bool,
    seed: u64,
) -> Result<Prop, PropError> {
    check_positive(width, "shelf width")?;
    check_positive(depth, "shelf depth")?;
    check_positive(height, "shelf height")?;
    if width < 0.25 || depth < 0.16 || height < 0.40 {
        return Err(PropError::InvalidDimension("shelf too small"));
    }

    let imp = Imperfection::from_seed(seed, 0.0, 0.0, 0.0);
    let board = 0.026;
    let plinth_h = 0.085;
    let crown_h = 0.042;
    let inner_w = (width - 2.0 * board).max(0.10);

    let mut wood = TriMesh::default();
    for sx in [-(width * 0.5 - board * 0.5), width * 0.5 - board * 0.5] {
        wood.append(&bevel_box(
            Vec3::new(sx, (height - crown_h) * 0.5, 0.0),
            Vec3::new(board, height - crown_h, depth),
            0.003,
            2,
        ));
    }
    wood.append(&bevel_box(
        Vec3::new(0.0, plinth_h * 0.5, 0.0),
        Vec3::new(inner_w + 0.004, plinth_h, depth - 0.012),
        0.003,
        2,
    ));
    wood.append(&bevel_box(
        Vec3::new(0.0, height - crown_h * 0.5, 0.008),
        Vec3::new(width + 0.036, crown_h, depth + 0.024),
        0.004,
        2,
    ));
    if backed {
        wood.append(&bevel_box(
            Vec3::new(0.0, (height - crown_h) * 0.5, -(depth * 0.5 - 0.008)),
            Vec3::new(width - 0.01, height - crown_h, 0.014),
            0.002,
            2,
        ));
    }

    let count = shelves.max(1);
    let usable_bottom = plinth_h;
    let usable_top = height - crown_h - board;
    let span = (usable_top - usable_bottom).max(0.1);
    for i in 1..=count {
        let frac = (i as f64) / ((count + 1) as f64);
        let y = usable_bottom + span * frac;
        wood.append(&bevel_box(
            Vec3::new(0.0, y, 0.0),
            Vec3::new(inner_w + 0.004, board, depth - 0.014),
            0.003,
            2,
        ));
    }

    let mut prop = Prop::new();
    prop.push_part(PropPart::new(wood, "oak", Finish::Varnished, imp.wear_seed));
    prop.push_collider(ConvexPart::from_centre_size(
        Vec3::new(0.0, height * 0.5, 0.0),
        Vec3::new(width, height, depth),
    ));
    Ok(prop)
}

/// A framed timber bed resting on `y = 0` with turned posts, panelled
/// headboard & footboard, bevelled mattress and two linen pillows.
pub fn bed(width: f64, length: f64, seed: u64) -> Result<Prop, PropError> {
    check_positive(width, "bed width")?;
    check_positive(length, "bed length")?;
    if width < 0.8 || length < 1.6 {
        return Err(PropError::InvalidDimension("bed too small"));
    }

    let imp = Imperfection::from_seed(seed, 0.0, 0.0, 0.0);
    let frame_y = 0.30;
    let mattress_h = 0.22;
    let head_h = 1.05;
    let foot_h = 0.62;
    let post_r = 0.032;

    let mut wood = TriMesh::default();
    let hx = width * 0.5 - post_r;
    let hz = length * 0.5 - post_r;
    for sx in [-hx, hx] {
        wood.append(
            &turned_leg_mesh(head_h, 0.026, post_r, seed.wrapping_add(11))
                .transformed(&Transform::from_position(Vec3::new(sx, 0.0, -hz))),
        );
        wood.append(
            &turned_leg_mesh(foot_h, 0.026, post_r, seed.wrapping_add(17))
                .transformed(&Transform::from_position(Vec3::new(sx, 0.0, hz))),
        );
        wood.append(&bevel_box(
            Vec3::new(sx, frame_y, 0.0),
            Vec3::new(0.036, 0.14, length - 2.0 * post_r),
            0.004,
            2,
        ));
    }
    wood.append(&bevel_box(
        Vec3::new(0.0, (head_h + 0.24) * 0.5, -hz),
        Vec3::new(width - 2.0 * post_r, head_h - 0.32, 0.038),
        0.005,
        2,
    ));
    wood.append(&bevel_box(
        Vec3::new(0.0, (foot_h + 0.22) * 0.5, hz),
        Vec3::new(width - 2.0 * post_r, foot_h - 0.26, 0.038),
        0.005,
        2,
    ));
    wood.append(&bevel_box(
        Vec3::new(0.0, frame_y, 0.0),
        Vec3::new(width - 0.06, 0.05, length - 0.08),
        0.003,
        2,
    ));

    let mattress_top = frame_y + 0.02 + mattress_h;
    let mut linen = bevel_box(
        Vec3::new(0.0, frame_y + 0.02 + mattress_h * 0.5, 0.0),
        Vec3::new(width - 0.08, mattress_h, length - 0.10),
        0.035,
        3,
    );
    let pillow_w = ((width - 0.22) * 0.48).min(0.62);
    for sx in [-pillow_w * 0.54, pillow_w * 0.54] {
        linen.append(&bevel_box(
            Vec3::new(sx, mattress_top + 0.055, -hz + 0.26),
            Vec3::new(pillow_w, 0.12, 0.42),
            0.038,
            3,
        ));
    }

    let mut prop = Prop::new();
    prop.push_part(PropPart::new(
        wood,
        "walnut",
        Finish::Varnished,
        imp.wear_seed,
    ));
    prop.push_part(
        PropPart::new(linen, "linen", Finish::Raw, imp.wear_seed.wrapping_add(3))
            .with_tint([0.92, 0.90, 0.85]),
    );
    prop.push_collider(ConvexPart::from_centre_size(
        Vec3::new(0.0, mattress_top * 0.5, 0.0),
        Vec3::new(width, mattress_top, length),
    ));
    prop.push_collider(ConvexPart::from_centre_size(
        Vec3::new(0.0, head_h * 0.5, -hz),
        Vec3::new(width, head_h, 0.08),
    ));
    Ok(prop)
}

/// A period oak chest of drawers resting on `y = 0` (front facing `+Z`) with
/// a framed carcass and separable graduated drawers that slide along `+Z`.
#[derive(Debug, Clone, PartialEq)]
pub struct ChestOfDrawers {
    /// Stationary carcass: plinth feet, side panels, back, overhanging top and divider rails.
    pub body: Prop,
    /// Four graduated drawers (bottom to top), each its own `Prop` with a `+Z` slide axis.
    pub drawers: Vec<SlidingPart>,
}

impl ChestOfDrawers {
    /// Combines the carcass and all drawers in their closed default pose into one [`Prop`].
    pub fn to_prop(&self) -> Prop {
        self.to_prop_with_offsets(&[])
    }

    /// Combines the carcass and all drawers, sliding drawer `i` outward by
    /// `offsets.get(i).copied().unwrap_or(0.0)` metres along its slide axis.
    pub fn to_prop_with_offsets(&self, offsets: &[f64]) -> Prop {
        let mut out = self.body.clone();
        for (i, drawer) in self.drawers.iter().enumerate() {
            let dist = offsets.get(i).copied().unwrap_or(0.0);
            out.append(drawer.at_offset(dist));
        }
        out
    }
}

/// Builds a Heal's-proportioned oak four-drawer chest of drawers (`0.90 × 0.45 × 1.05 m`,
/// `heals-1923`) resting on `y = 0` with separable sliding drawers and turned brass pulls.
pub fn chest_of_drawers(seed: u64) -> Result<ChestOfDrawers, PropError> {
    use crate::dimensions::{CHEST_DEPTH, CHEST_HEIGHT, CHEST_WIDTH};

    let imp = Imperfection::from_seed(seed, 0.0, 0.0, 0.0);
    let mut rng = Rng::with_stream(seed, 61);
    let knob_swell = 1.0 + (rng.next_f64() - 0.5) * 0.08;
    let tint_shift = ((rng.next_f64() - 0.5) * 0.05) as f32;
    let oak_tint = [
        1.0 + tint_shift,
        1.0 + tint_shift * 0.7,
        1.0 - tint_shift * 0.4,
    ];

    let w = CHEST_WIDTH;
    let d = CHEST_DEPTH;
    let h = CHEST_HEIGHT;
    let body_w = w - 0.04;
    let top_t = 0.032;
    let plinth_h = 0.088;
    let side_t = 0.024;
    let back_t = 0.016;
    let rail_h = 0.022;
    let knob_proj = 0.028;
    let z_back = -d * 0.5;
    let z_front = d * 0.5 - knob_proj;
    let body_d = z_front - z_back;
    let body_zc = (z_back + z_front) * 0.5;
    let carcase_h = h - top_t - plinth_h;
    let carcase_yc = plinth_h + carcase_h * 0.5;
    let inner_w = body_w - 2.0 * side_t;

    let mut wood = TriMesh::default();
    let foot_x = body_w * 0.5 - 0.036;
    let foot_zf = z_front - 0.032;
    let foot_zb = z_back + 0.032;
    append_bevel_boxes(
        &mut wood,
        &[
            // Four bracket plinth feet touching y = 0.
            ([-foot_x, plinth_h * 0.5, foot_zf], [0.068, plinth_h, 0.060]),
            ([foot_x, plinth_h * 0.5, foot_zf], [0.068, plinth_h, 0.060]),
            ([-foot_x, plinth_h * 0.5, foot_zb], [0.068, plinth_h, 0.060]),
            ([foot_x, plinth_h * 0.5, foot_zb], [0.068, plinth_h, 0.060]),
            // Plinth apron skirt rails raised slightly above the floor.
            (
                [0.0, plinth_h * 0.62, z_front - 0.016],
                [body_w - 0.02, plinth_h * 0.74, 0.024],
            ),
            (
                [-body_w * 0.5 + 0.014, plinth_h * 0.62, body_zc],
                [0.024, plinth_h * 0.74, body_d - 0.02],
            ),
            (
                [body_w * 0.5 - 0.014, plinth_h * 0.62, body_zc],
                [0.024, plinth_h * 0.74, body_d - 0.02],
            ),
            // Left, right and back carcass panels.
            (
                [-(body_w * 0.5 - side_t * 0.5), carcase_yc, body_zc],
                [side_t, carcase_h, body_d],
            ),
            (
                [body_w * 0.5 - side_t * 0.5, carcase_yc, body_zc],
                [side_t, carcase_h, body_d],
            ),
            (
                [0.0, carcase_yc, z_back + back_t * 0.5],
                [inner_w + 0.008, carcase_h, back_t],
            ),
            // Overhanging bevelled oak top at exact CHEST_HEIGHT.
            (
                [0.0, h - top_t * 0.5, body_zc + 0.009],
                [w, top_t, body_d + 0.018],
            ),
        ],
        0.003,
        2,
    );

    // Graduated drawer openings (bottom deepest to top shallowest) summing to 0.820 m.
    let openings = [0.240, 0.215, 0.195, 0.170];
    let mut rail_y = plinth_h;
    for i in 0..=openings.len() {
        let ry = rail_y + rail_h * 0.5;
        let rail_d = if i == 0 || i == openings.len() {
            body_d - back_t
        } else {
            0.055
        };
        let rail_z = if i == 0 || i == openings.len() {
            body_zc + back_t * 0.5
        } else {
            z_front - rail_d * 0.5
        };
        wood.append(&bevel_box(
            Vec3::new(0.0, ry, rail_z),
            Vec3::new(inner_w + 0.004, rail_h, rail_d),
            0.002,
            2,
        ));
        if i < openings.len() {
            rail_y += rail_h + openings[i];
        }
    }

    let mut body = Prop::new();
    body.push_part(
        PropPart::new(wood, "oak", Finish::Varnished, imp.wear_seed).with_tint(oak_tint),
    );
    // Separate carcass colliders leaving the front drawer cavity open.
    body.push_collider(ConvexPart::from_min_max(
        Vec3::new(-body_w * 0.5, 0.0, z_back),
        Vec3::new(body_w * 0.5, plinth_h + rail_h, z_front),
    ));
    body.push_collider(ConvexPart::from_min_max(
        Vec3::new(-w * 0.5, h - top_t, z_back),
        Vec3::new(w * 0.5, h, z_front + 0.018),
    ));
    body.push_collider(ConvexPart::from_min_max(
        Vec3::new(-body_w * 0.5, plinth_h, z_back),
        Vec3::new(-body_w * 0.5 + side_t, h - top_t, z_front),
    ));
    body.push_collider(ConvexPart::from_min_max(
        Vec3::new(body_w * 0.5 - side_t, plinth_h, z_back),
        Vec3::new(body_w * 0.5, h - top_t, z_front),
    ));
    body.push_collider(ConvexPart::from_min_max(
        Vec3::new(-inner_w * 0.5, plinth_h, z_back),
        Vec3::new(inner_w * 0.5, h - top_t, z_back + back_t),
    ));

    // Turned brass knob shared by all drawers (length = knob_proj = 0.028 m).
    let knob = TriMesh::lathe(
        &[
            [0.0, 0.0],
            [0.011, 0.0],
            [0.007, 0.008],
            [0.016 * knob_swell, 0.017],
            [0.015 * knob_swell, 0.025],
            [0.0, knob_proj],
        ],
        12,
    );

    let drawer_w = inner_w - 0.008;
    let drawer_z0 = z_back + back_t + 0.010;
    let drawer_z1 = z_front;
    let drawer_d = drawer_z1 - drawer_z0;
    let drawer_zc = (drawer_z0 + drawer_z1) * 0.5;
    let front_t = 0.022;
    let wall_t = 0.014;
    let max_travel = drawer_d * 0.62;

    let mut drawers = Vec::with_capacity(openings.len());
    let mut y_cursor = plinth_h + rail_h;
    for (idx, &open_h) in openings.iter().enumerate() {
        let dh = open_h - 0.006;
        let yc = y_cursor + open_h * 0.5;
        let box_h = dh - 0.014;
        let box_yc = yc - 0.004;

        let mut front_oak = bevel_box(
            Vec3::new(0.0, yc, drawer_z1 - front_t * 0.5),
            Vec3::new(drawer_w, dh, front_t),
            0.003,
            2,
        );
        // Subtle recessed bead frame on the drawer front.
        front_oak.append(&bevel_box(
            Vec3::new(0.0, yc, drawer_z1 - 0.003),
            Vec3::new(drawer_w - 0.028, dh - 0.026, 0.006),
            0.002,
            2,
        ));

        let mut box_pine = TriMesh::default();
        let side_d = drawer_d - front_t;
        let side_zc = drawer_z0 + side_d * 0.5;
        append_bevel_boxes(
            &mut box_pine,
            &[
                (
                    [-(drawer_w * 0.5 - wall_t * 0.5 - 0.004), box_yc, side_zc],
                    [wall_t, box_h, side_d],
                ),
                (
                    [drawer_w * 0.5 - wall_t * 0.5 - 0.004, box_yc, side_zc],
                    [wall_t, box_h, side_d],
                ),
                (
                    [0.0, box_yc, drawer_z0 + wall_t * 0.5],
                    [drawer_w - 0.008, box_h, wall_t],
                ),
                (
                    [0.0, yc - dh * 0.5 + 0.012, drawer_zc - front_t * 0.35],
                    [drawer_w - 0.012, 0.010, side_d],
                ),
            ],
            0.0015,
            1,
        );

        let mut brass = TriMesh::default();
        let pull_x = drawer_w * 0.27;
        for sx in [-pull_x, pull_x] {
            brass.append(&knob.transformed(&Transform {
                position: Vec3::new(sx, yc, drawer_z1),
                rotation: Quat::from_axis_angle(Vec3::X, core::f64::consts::FRAC_PI_2),
                ..Transform::IDENTITY
            }));
        }

        let d_seed = imp.wear_seed.wrapping_add(10 + idx as u64 * 7);
        let mut d_prop = Prop::new();
        d_prop.push_part(
            PropPart::new(front_oak, "oak", Finish::Varnished, d_seed).with_tint(oak_tint),
        );
        d_prop.push_part(PropPart::new(
            box_pine,
            "pine",
            Finish::Raw,
            d_seed.wrapping_add(1),
        ));
        d_prop.push_part(PropPart::new(
            brass,
            "brass",
            Finish::Polished,
            d_seed.wrapping_add(2),
        ));
        d_prop.push_collider(ConvexPart::from_min_max(
            Vec3::new(-drawer_w * 0.5, yc - dh * 0.5, drawer_z0),
            Vec3::new(drawer_w * 0.5, yc + dh * 0.5, drawer_z1),
        ));

        drawers.push(SlidingPart {
            prop: d_prop,
            axis: Vec3::Z,
            max_travel,
        });
        y_cursor += open_h + rail_h;
    }

    Ok(ChestOfDrawers { body, drawers })
}
