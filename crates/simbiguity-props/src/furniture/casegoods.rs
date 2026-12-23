//! Tables, bookcases/shelving units and framed timber beds.

use alloc::vec::Vec;

use simbiguity_core::Rng;
use simbiguity_geometry::{Transform, TriMesh};
use simbiguity_materials::Finish;
use simbiguity_math::{Quat, Vec3};

use crate::{
    append_at, append_bevel_box, append_bevel_boxes_f32, append_transformed, bevel_box,
    check_positive, ConvexPart, Imperfection, Prop, PropError, SlidingPart,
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
    append_bevel_box(
        &mut wood,
        Vec3::new(0.0, height - top_thick * 0.5, 0.0),
        Vec3::new(width, top_thick, depth),
        0.005,
        3,
    );

    let apron_y = height - top_thick - apron_h * 0.5 + 0.004;
    let (ayf, ixf, izf, ahf, atf) = (
        apron_y as f32,
        inset_x as f32,
        inset_z as f32,
        apron_h as f32,
        apron_t as f32,
    );
    let aprons = [
        ([0.0, ayf, izf], [ixf * 2.0, ahf, atf]),
        ([0.0, ayf, -izf], [ixf * 2.0, ahf, atf]),
        ([ixf, ayf, 0.0], [atf, ahf, izf * 2.0]),
        ([-ixf, ayf, 0.0], [atf, ahf, izf * 2.0]),
    ];
    append_bevel_boxes_f32(&mut wood, &aprons, 0.003, 2);

    let mut brass = TriMesh::default();
    let leg_positions = [
        Vec3::new(-inset_x, 0.0, -inset_z),
        Vec3::new(inset_x, 0.0, -inset_z),
        Vec3::new(-inset_x, 0.0, inset_z),
        Vec3::new(inset_x, 0.0, inset_z),
    ];
    for (i, pos) in leg_positions.into_iter().enumerate() {
        let leg = turned_leg_mesh(leg_h, 0.018, 0.028, seed.wrapping_add(i as u64 * 13 + 7));
        append_at(&mut wood, &leg, pos);
        let ferrule = crate::bevel_cyl(0.020, 0.035, 0.002, 12);
        append_at(&mut brass, &ferrule, pos + Vec3::new(0.0, 0.0175, 0.0));
    }

    const KNOB_PROFILE: &[[f32; 2]] = &[
        [0.0, 0.0],
        [0.010, 0.0],
        [0.007, 0.008],
        [0.015, 0.016],
        [0.014, 0.024],
        [0.0, 0.027],
    ];
    let knob = crate::lathe_f32(KNOB_PROFILE, 12).transformed(&Transform {
        position: Vec3::new(0.0, apron_y, inset_z + apron_t * 0.5 - 0.002),
        rotation: Quat::from_axis_angle(Vec3::X, core::f64::consts::FRAC_PI_2),
        ..Transform::IDENTITY
    });
    brass.append(&knob);

    let mut prop = Prop::new();
    prop.push_mesh(wood, "oak", Finish::Varnished, imp.wear_seed);
    prop.push_mesh(
        brass,
        "brass",
        Finish::Polished,
        imp.wear_seed.wrapping_add(1),
    );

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
#[inline(never)]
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
    let (wf, df, bf, phf, chf, iwf) = (
        width as f32,
        depth as f32,
        board as f32,
        plinth_h as f32,
        (height - crown_h) as f32,
        inner_w as f32,
    );
    let carcase = [
        ([-(wf * 0.5 - bf * 0.5), chf * 0.5, 0.0], [bf, chf, df]),
        ([wf * 0.5 - bf * 0.5, chf * 0.5, 0.0], [bf, chf, df]),
        ([0.0, phf * 0.5, 0.0], [iwf + 0.004, phf, df - 0.012]),
    ];
    append_bevel_boxes_f32(&mut wood, &carcase, 0.003, 2);
    append_bevel_box(
        &mut wood,
        Vec3::new(0.0, height - crown_h * 0.5, 0.008),
        Vec3::new(width + 0.036, crown_h, depth + 0.024),
        0.004,
        2,
    );
    if backed {
        append_bevel_box(
            &mut wood,
            Vec3::new(0.0, (height - crown_h) * 0.5, -(depth * 0.5 - 0.008)),
            Vec3::new(width - 0.01, height - crown_h, 0.014),
            0.002,
            2,
        );
    }

    let count = shelves.max(1);
    let usable_bottom = plinth_h;
    let usable_top = height - crown_h - board;
    let span = (usable_top - usable_bottom).max(0.1);
    for i in 1..=count {
        let frac = (i as f64) / ((count + 1) as f64);
        let y = usable_bottom + span * frac;
        append_bevel_box(
            &mut wood,
            Vec3::new(0.0, y, 0.0),
            Vec3::new(inner_w + 0.004, board, depth - 0.014),
            0.003,
            2,
        );
    }

    let mut prop = Prop::new();
    prop.push_mesh(wood, "oak", Finish::Varnished, imp.wear_seed);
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
        let head = turned_leg_mesh(head_h, 0.026, post_r, seed.wrapping_add(11));
        append_at(&mut wood, &head, Vec3::new(sx, 0.0, -hz));
        let foot = turned_leg_mesh(foot_h, 0.026, post_r, seed.wrapping_add(17));
        append_at(&mut wood, &foot, Vec3::new(sx, 0.0, hz));
    }
    let (hxf, hzf, fyf, hhf, fhf, rlf, swf, wf, lf) = (
        hx as f32,
        hz as f32,
        frame_y as f32,
        head_h as f32,
        foot_h as f32,
        (length - 2.0 * post_r) as f32,
        (width - 2.0 * post_r) as f32,
        width as f32,
        length as f32,
    );
    append_bevel_boxes_f32(
        &mut wood,
        &[
            ([-hxf, fyf, 0.0], [0.036, 0.14, rlf]),
            ([hxf, fyf, 0.0], [0.036, 0.14, rlf]),
            ([0.0, (hhf + 0.24) * 0.5, -hzf], [swf, hhf - 0.32, 0.038]),
            ([0.0, (fhf + 0.22) * 0.5, hzf], [swf, fhf - 0.26, 0.038]),
            ([0.0, fyf, 0.0], [wf - 0.06, 0.05, lf - 0.08]),
        ],
        0.004,
        2,
    );

    let mattress_top = frame_y + 0.02 + mattress_h;
    let mut linen = bevel_box(
        Vec3::new(0.0, frame_y + 0.02 + mattress_h * 0.5, 0.0),
        Vec3::new(width - 0.08, mattress_h, length - 0.10),
        0.035,
        3,
    );
    let pillow_w = ((width - 0.22) * 0.48).min(0.62);
    for sx in [-pillow_w * 0.54, pillow_w * 0.54] {
        append_bevel_box(
            &mut linen,
            Vec3::new(sx, mattress_top + 0.055, -hz + 0.26),
            Vec3::new(pillow_w, 0.12, 0.42),
            0.038,
            3,
        );
    }

    let mut prop = Prop::new();
    prop.push_mesh(wood, "walnut", Finish::Varnished, imp.wear_seed);
    prop.push_mesh_tinted(
        linen,
        "linen",
        Finish::Raw,
        imp.wear_seed.wrapping_add(3),
        [0.92, 0.90, 0.85],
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

    const W: f64 = CHEST_WIDTH;
    const D: f64 = CHEST_DEPTH;
    const H: f64 = CHEST_HEIGHT;
    const BODY_W: f64 = W - 0.04;
    const TOP_T: f64 = 0.032;
    const PLINTH_H: f64 = 0.088;
    const SIDE_T: f64 = 0.024;
    const BACK_T: f64 = 0.016;
    const RAIL_H: f64 = 0.022;
    const KNOB_PROJ: f64 = 0.028;
    const Z_BACK: f64 = -D * 0.5;
    const Z_FRONT: f64 = D * 0.5 - KNOB_PROJ;
    const BODY_D: f64 = Z_FRONT - Z_BACK;
    const BODY_ZC: f64 = (Z_BACK + Z_FRONT) * 0.5;
    const CARCASE_H: f64 = H - TOP_T - PLINTH_H;
    const CARCASE_YC: f64 = PLINTH_H + CARCASE_H * 0.5;
    const INNER_W: f64 = BODY_W - 2.0 * SIDE_T;
    const FOOT_X: f64 = BODY_W * 0.5 - 0.036;
    const FOOT_ZF: f64 = Z_FRONT - 0.032;
    const FOOT_ZB: f64 = Z_BACK + 0.032;

    let mut wood = TriMesh::default();
    const CARCASE_BOXES: &[([f32; 3], [f32; 3])] = &[
        (
            [-FOOT_X as f32, (PLINTH_H * 0.5) as f32, FOOT_ZF as f32],
            [0.068, PLINTH_H as f32, 0.060],
        ),
        (
            [FOOT_X as f32, (PLINTH_H * 0.5) as f32, FOOT_ZF as f32],
            [0.068, PLINTH_H as f32, 0.060],
        ),
        (
            [-FOOT_X as f32, (PLINTH_H * 0.5) as f32, FOOT_ZB as f32],
            [0.068, PLINTH_H as f32, 0.060],
        ),
        (
            [FOOT_X as f32, (PLINTH_H * 0.5) as f32, FOOT_ZB as f32],
            [0.068, PLINTH_H as f32, 0.060],
        ),
        (
            [0.0, (PLINTH_H * 0.62) as f32, (Z_FRONT - 0.016) as f32],
            [(BODY_W - 0.02) as f32, (PLINTH_H * 0.74) as f32, 0.024],
        ),
        (
            [
                (-BODY_W * 0.5 + 0.014) as f32,
                (PLINTH_H * 0.62) as f32,
                BODY_ZC as f32,
            ],
            [0.024, (PLINTH_H * 0.74) as f32, (BODY_D - 0.02) as f32],
        ),
        (
            [
                (BODY_W * 0.5 - 0.014) as f32,
                (PLINTH_H * 0.62) as f32,
                BODY_ZC as f32,
            ],
            [0.024, (PLINTH_H * 0.74) as f32, (BODY_D - 0.02) as f32],
        ),
        (
            [
                -(BODY_W * 0.5 - SIDE_T * 0.5) as f32,
                CARCASE_YC as f32,
                BODY_ZC as f32,
            ],
            [SIDE_T as f32, CARCASE_H as f32, BODY_D as f32],
        ),
        (
            [
                (BODY_W * 0.5 - SIDE_T * 0.5) as f32,
                CARCASE_YC as f32,
                BODY_ZC as f32,
            ],
            [SIDE_T as f32, CARCASE_H as f32, BODY_D as f32],
        ),
        (
            [0.0, CARCASE_YC as f32, (Z_BACK + BACK_T * 0.5) as f32],
            [(INNER_W + 0.008) as f32, CARCASE_H as f32, BACK_T as f32],
        ),
        (
            [0.0, (H - TOP_T * 0.5) as f32, (BODY_ZC + 0.009) as f32],
            [W as f32, TOP_T as f32, (BODY_D + 0.018) as f32],
        ),
    ];
    crate::append_bevel_boxes_f32(&mut wood, CARCASE_BOXES, 0.003, 2);

    // Graduated drawer openings (bottom deepest to top shallowest) summing to 0.820 m.
    const OPENINGS: [f64; 4] = [0.240, 0.215, 0.195, 0.170];
    let mut rail_y = PLINTH_H;
    #[allow(clippy::needless_range_loop)]
    for i in 0..=OPENINGS.len() {
        let ry = rail_y + RAIL_H * 0.5;
        let rail_d = if i == 0 || i == OPENINGS.len() {
            BODY_D - BACK_T
        } else {
            0.055
        };
        let rail_z = if i == 0 || i == OPENINGS.len() {
            BODY_ZC + BACK_T * 0.5
        } else {
            Z_FRONT - rail_d * 0.5
        };
        append_bevel_box(
            &mut wood,
            Vec3::new(0.0, ry, rail_z),
            Vec3::new(INNER_W + 0.004, RAIL_H, rail_d),
            0.002,
            2,
        );
        if i < OPENINGS.len() {
            rail_y += RAIL_H + OPENINGS[i];
        }
    }

    let mut body = Prop::new();
    body.push_mesh_tinted(wood, "oak", Finish::Varnished, imp.wear_seed, oak_tint);
    // Separate carcass colliders leaving the front drawer cavity open.
    const BODY_COLLIDERS: &[([f32; 3], [f32; 3])] = &[
        (
            [(-BODY_W * 0.5) as f32, 0.0, Z_BACK as f32],
            [
                (BODY_W * 0.5) as f32,
                (PLINTH_H + RAIL_H) as f32,
                Z_FRONT as f32,
            ],
        ),
        (
            [(-W * 0.5) as f32, (H - TOP_T) as f32, Z_BACK as f32],
            [(W * 0.5) as f32, H as f32, (Z_FRONT + 0.018) as f32],
        ),
        (
            [(-BODY_W * 0.5) as f32, PLINTH_H as f32, Z_BACK as f32],
            [
                (-BODY_W * 0.5 + SIDE_T) as f32,
                (H - TOP_T) as f32,
                Z_FRONT as f32,
            ],
        ),
        (
            [
                (BODY_W * 0.5 - SIDE_T) as f32,
                PLINTH_H as f32,
                Z_BACK as f32,
            ],
            [(BODY_W * 0.5) as f32, (H - TOP_T) as f32, Z_FRONT as f32],
        ),
        (
            [(-INNER_W * 0.5) as f32, PLINTH_H as f32, Z_BACK as f32],
            [
                (INNER_W * 0.5) as f32,
                (H - TOP_T) as f32,
                (Z_BACK + BACK_T) as f32,
            ],
        ),
    ];
    crate::push_colliders_min_max_f32(&mut body, BODY_COLLIDERS);

    // Turned brass knob shared by all drawers (length = KNOB_PROJ = 0.028 m).
    let ks = knob_swell as f32;
    let knob = crate::lathe_f32(
        &[
            [0.0, 0.0],
            [0.011, 0.0],
            [0.007, 0.008],
            [0.016 * ks, 0.017],
            [0.015 * ks, 0.025],
            [0.0, KNOB_PROJ as f32],
        ],
        12,
    );

    let drawer_w = INNER_W - 0.008;
    let drawer_z0 = Z_BACK + BACK_T + 0.010;
    let drawer_z1 = Z_FRONT;
    let drawer_d = drawer_z1 - drawer_z0;
    let drawer_zc = (drawer_z0 + drawer_z1) * 0.5;
    let front_t = 0.022;
    let wall_t = 0.014;
    let max_travel = drawer_d * 0.62;

    let mut drawers = Vec::with_capacity(OPENINGS.len());
    let mut y_cursor = PLINTH_H + RAIL_H;
    for (idx, &open_h) in OPENINGS.iter().enumerate() {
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
        append_bevel_box(
            &mut front_oak,
            Vec3::new(0.0, yc, drawer_z1 - 0.003),
            Vec3::new(drawer_w - 0.028, dh - 0.026, 0.006),
            0.002,
            2,
        );

        let mut box_pine = TriMesh::default();
        let side_d = drawer_d - front_t;
        let side_zc = drawer_z0 + side_d * 0.5;
        let (dwf, wtf, byf, bhf, szf, sdf, dz0f, ycf, dhf, dzcf, ftf) = (
            drawer_w as f32,
            wall_t as f32,
            box_yc as f32,
            box_h as f32,
            side_zc as f32,
            side_d as f32,
            drawer_z0 as f32,
            yc as f32,
            dh as f32,
            drawer_zc as f32,
            front_t as f32,
        );
        append_bevel_boxes_f32(
            &mut box_pine,
            &[
                (
                    [-(dwf * 0.5 - wtf * 0.5 - 0.004), byf, szf],
                    [wtf, bhf, sdf],
                ),
                ([dwf * 0.5 - wtf * 0.5 - 0.004, byf, szf], [wtf, bhf, sdf]),
                ([0.0, byf, dz0f + wtf * 0.5], [dwf - 0.008, bhf, wtf]),
                (
                    [0.0, ycf - dhf * 0.5 + 0.012, dzcf - ftf * 0.35],
                    [dwf - 0.012, 0.010, sdf],
                ),
            ],
            0.0015,
            1,
        );

        let mut brass = TriMesh::default();
        let pull_x = drawer_w * 0.27;
        for sx in [-pull_x, pull_x] {
            append_transformed(
                &mut brass,
                &knob,
                &Transform {
                    position: Vec3::new(sx, yc, drawer_z1),
                    rotation: Quat::from_axis_angle(Vec3::X, core::f64::consts::FRAC_PI_2),
                    ..Transform::IDENTITY
                },
            );
        }

        let d_seed = imp.wear_seed.wrapping_add(10 + idx as u64 * 7);
        let mut d_prop = Prop::new();
        d_prop.push_mesh_tinted(front_oak, "oak", Finish::Varnished, d_seed, oak_tint);
        d_prop.push_mesh(box_pine, "pine", Finish::Raw, d_seed.wrapping_add(1));
        d_prop.push_mesh(brass, "brass", Finish::Polished, d_seed.wrapping_add(2));
        d_prop.push_collider(ConvexPart::from_min_max(
            Vec3::new(-drawer_w * 0.5, yc - dh * 0.5, drawer_z0),
            Vec3::new(drawer_w * 0.5, yc + dh * 0.5, drawer_z1),
        ));

        drawers.push(SlidingPart {
            prop: d_prop,
            axis: Vec3::Z,
            max_travel,
        });
        y_cursor += open_h + RAIL_H;
    }

    Ok(ChestOfDrawers { body, drawers })
}
