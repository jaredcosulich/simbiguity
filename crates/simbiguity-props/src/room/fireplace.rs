//! Period bedroom fireplace with timber surround, swept ogee mantel shelf,
//! cast-iron register grate, hearth fender and removable fire poker.

use simbiguity_core::Rng;
use simbiguity_geometry::{Transform, TriMesh};
use simbiguity_materials::Finish;
use simbiguity_math::Vec3;

use crate::dimensions::{
    FIREPLACE_DEPTH, FIREPLACE_HEIGHT, FIREPLACE_OPENING_HEIGHT, FIREPLACE_OPENING_WIDTH,
    FIREPLACE_WIDTH, POKER_LENGTH,
};
use crate::{
    append_at, append_bevel_box, append_cyl_rot, bevel_box, push_colliders_cs_f32, ConvexPart,
    Imperfection, Prop, PropError,
};

/// A period bedroom fireplace assembly resting on `y = 0` (facing `+Z`):
/// surround and mantel shelf, slate hearth, cast-iron register grate,
/// brass-trimmed hearth fender, and a removable fire poker as its own [`Prop`].
#[derive(Debug, Clone, PartialEq)]
pub struct Fireplace {
    /// Stationary surround, mantel, slate hearth, cast-iron register grate and hearth fender.
    pub surround: Prop,
    /// Forged cast-iron fire poker with turned brass pommel resting on `y = 0` beside the hearth.
    pub poker: Prop,
}

impl Fireplace {
    /// Combines the surround and poker in their default pose into one [`Prop`].
    pub fn to_prop(&self) -> Prop {
        let mut out = self.surround.clone();
        out.append(self.poker.clone());
        out
    }
}

/// Builds a period bedroom fireplace (`0.90 × 1.10 × 0.35 m`, `british-architect-1910`)
/// with a `0.46 × 0.64 m` cast-iron register grate opening, hearth fender and
/// removable `0.58 m` fire poker (`army-navy-1907`), resting on `y = 0`.
pub fn fireplace(seed: u64) -> Result<Fireplace, PropError> {
    let imp = Imperfection::from_seed(seed, 0.0, 0.0, 0.0);
    let mut rng = Rng::with_stream(seed, 89);
    let sym = |r: &mut Rng| r.next_f64() * 2.0 - 1.0;
    let finial_swell = 1.0 + sym(&mut rng) * 0.07;
    let wood_shift = (sym(&mut rng) * 0.04) as f32;
    let wood_tint = [
        1.0 + wood_shift,
        1.0 + wood_shift * 0.7,
        1.0 - wood_shift * 0.4,
    ];

    const W: f64 = FIREPLACE_WIDTH;
    const H: f64 = FIREPLACE_HEIGHT;
    const D: f64 = FIREPLACE_DEPTH;
    const OPEN_W: f64 = FIREPLACE_OPENING_WIDTH;
    const OPEN_H: f64 = FIREPLACE_OPENING_HEIGHT;

    const HEARTH_H: f64 = 0.032;
    const HEARTH_W: f64 = W - 0.14;
    const Z_BACK: f64 = -D * 0.5;
    const Z_FRONT: f64 = D * 0.5;
    const JAMB_D: f64 = 0.19;
    const JAMB_Z: f64 = Z_BACK + JAMB_D * 0.5;
    const JAMB_W: f64 = (W - 0.08 - OPEN_W) * 0.5;
    const JAMB_X: f64 = OPEN_W * 0.5 + JAMB_W * 0.5;
    const SHELF_T: f64 = 0.046;
    const FRIEZE_Y0: f64 = HEARTH_H + OPEN_H;
    const FRIEZE_H: f64 = H - SHELF_T - FRIEZE_Y0;
    const FRIEZE_YC: f64 = FRIEZE_Y0 + FRIEZE_H * 0.5;
    const JAMB_H: f64 = H - SHELF_T - HEARTH_H;
    const JAMB_YC: f64 = HEARTH_H + JAMB_H * 0.5;
    const SURROUND_W: f64 = OPEN_W + 2.0 * JAMB_W;
    const BED_Y: f64 = H - SHELF_T - 0.014;
    const BED_Z: f64 = Z_BACK + JAMB_D + 0.032;
    const BED_X: f64 = W * 0.5 - 0.018;
    const PLATE_Z: f64 = Z_BACK + JAMB_D - 0.018;
    const FIREBOX_W: f64 = OPEN_W - 0.10;
    const FIREBOX_H: f64 = OPEN_H - 0.08;
    const CHEEK_X: f64 = FIREBOX_W * 0.5 + 0.025;
    const FENDER_LX: f64 = -0.02 - (HEARTH_W * 0.5 - 0.032);
    const FENDER_RX: f64 = -0.02 + (HEARTH_W * 0.5 - 0.032);
    const FENDER_FZ: f64 = Z_FRONT - 0.024;
    const RAIL_Y: f64 = HEARTH_H + 0.086;

    // 1. Slate hearth slab resting flush on y = 0.
    let hearth = bevel_box(
        Vec3::new(-0.02, HEARTH_H * 0.5, 0.0),
        Vec3::new(HEARTH_W, HEARTH_H, D),
        0.004,
        2,
    );

    // 2. Walnut chimneypiece surround, jamb pilasters, frieze, corbels and swept mantel moulding.
    let mut wood = TriMesh::default();
    const WOOD_BOXES: &[([f32; 3], [f32; 3])] = &[
        (
            [-JAMB_X as f32, JAMB_YC as f32, JAMB_Z as f32],
            [JAMB_W as f32, JAMB_H as f32, JAMB_D as f32],
        ),
        (
            [JAMB_X as f32, JAMB_YC as f32, JAMB_Z as f32],
            [JAMB_W as f32, JAMB_H as f32, JAMB_D as f32],
        ),
        (
            [
                -JAMB_X as f32,
                (HEARTH_H + 0.075) as f32,
                (JAMB_Z + 0.012) as f32,
            ],
            [(JAMB_W + 0.014) as f32, 0.15, (JAMB_D + 0.016) as f32],
        ),
        (
            [
                JAMB_X as f32,
                (HEARTH_H + 0.075) as f32,
                (JAMB_Z + 0.012) as f32,
            ],
            [(JAMB_W + 0.014) as f32, 0.15, (JAMB_D + 0.016) as f32],
        ),
        (
            [
                -JAMB_X as f32,
                (FRIEZE_Y0 * 0.5 + 0.06) as f32,
                (Z_BACK + JAMB_D + 0.008) as f32,
            ],
            [(JAMB_W * 0.56) as f32, (OPEN_H - 0.16) as f32, 0.016],
        ),
        (
            [
                JAMB_X as f32,
                (FRIEZE_Y0 * 0.5 + 0.06) as f32,
                (Z_BACK + JAMB_D + 0.008) as f32,
            ],
            [(JAMB_W * 0.56) as f32, (OPEN_H - 0.16) as f32, 0.016],
        ),
        (
            [0.0, FRIEZE_YC as f32, JAMB_Z as f32],
            [SURROUND_W as f32, FRIEZE_H as f32, JAMB_D as f32],
        ),
        (
            [0.0, FRIEZE_YC as f32, (Z_BACK + JAMB_D + 0.008) as f32],
            [(OPEN_W + 0.08) as f32, (FRIEZE_H * 0.58) as f32, 0.016],
        ),
        (
            [
                -JAMB_X as f32,
                (H - SHELF_T - 0.075) as f32,
                (Z_BACK + JAMB_D + 0.022) as f32,
            ],
            [0.064, 0.13, 0.048],
        ),
        (
            [
                JAMB_X as f32,
                (H - SHELF_T - 0.075) as f32,
                (Z_BACK + JAMB_D + 0.022) as f32,
            ],
            [0.064, 0.13, 0.048],
        ),
        (
            [
                0.0,
                (H - SHELF_T * 0.5) as f32,
                (Z_BACK + (JAMB_D + 0.056) * 0.5) as f32,
            ],
            [W as f32, SHELF_T as f32, (JAMB_D + 0.056) as f32],
        ),
    ];
    crate::append_bevel_boxes_f32(&mut wood, WOOD_BOXES, 0.003, 2);
    // Swept ogee bed-moulding tucked beneath the mantel shelf front and sides.
    const OGEE_PROFILE: &[[f64; 2]] = &[
        [-0.012, -0.014],
        [0.014, -0.014],
        [0.014, 0.002],
        [0.006, 0.010],
        [-0.012, 0.014],
    ];
    const OGEE_PATH: &[Vec3] = &[
        Vec3::new(-BED_X, BED_Y, Z_BACK + 0.02),
        Vec3::new(-BED_X, BED_Y, BED_Z),
        Vec3::new(BED_X, BED_Y, BED_Z),
        Vec3::new(BED_X, BED_Y, Z_BACK + 0.02),
    ];
    wood.append(&TriMesh::sweep(OGEE_PROFILE, OGEE_PATH));

    // 3. Cast-iron register frame, fireback, fire cheeks, coal basket grate and fender kerb.
    let mut iron = TriMesh::default();
    const IRON_BOXES: &[([f32; 3], [f32; 3])] = &[
        (
            [
                -(OPEN_W * 0.5 - 0.024) as f32,
                (HEARTH_H + OPEN_H * 0.5) as f32,
                PLATE_Z as f32,
            ],
            [0.048, OPEN_H as f32, 0.022],
        ),
        (
            [
                (OPEN_W * 0.5 - 0.024) as f32,
                (HEARTH_H + OPEN_H * 0.5) as f32,
                PLATE_Z as f32,
            ],
            [0.048, OPEN_H as f32, 0.022],
        ),
        (
            [0.0, (HEARTH_H + OPEN_H - 0.042) as f32, PLATE_Z as f32],
            [OPEN_W as f32, 0.084, 0.022],
        ),
        (
            [
                0.0,
                (HEARTH_H + FIREBOX_H * 0.5) as f32,
                (Z_BACK + 0.014) as f32,
            ],
            [(FIREBOX_W + 0.04) as f32, FIREBOX_H as f32, 0.024],
        ),
        (
            [
                -CHEEK_X as f32,
                (HEARTH_H + FIREBOX_H * 0.5) as f32,
                (Z_BACK + 0.085) as f32,
            ],
            [0.024, FIREBOX_H as f32, 0.15],
        ),
        (
            [
                CHEEK_X as f32,
                (HEARTH_H + FIREBOX_H * 0.5) as f32,
                (Z_BACK + 0.085) as f32,
            ],
            [0.024, FIREBOX_H as f32, 0.15],
        ),
        (
            [-0.155, (HEARTH_H + 0.145) as f32, (Z_BACK + 0.125) as f32],
            [0.018, 0.16, 0.13],
        ),
        (
            [0.155, (HEARTH_H + 0.145) as f32, (Z_BACK + 0.125) as f32],
            [0.018, 0.16, 0.13],
        ),
        (
            [-0.150, (HEARTH_H + 0.042) as f32, (Z_BACK + 0.178) as f32],
            [0.024, 0.084, 0.024],
        ),
        (
            [0.150, (HEARTH_H + 0.042) as f32, (Z_BACK + 0.178) as f32],
            [0.024, 0.084, 0.024],
        ),
        (
            [0.0, (HEARTH_H + 0.036) as f32, (Z_BACK + 0.168) as f32],
            [0.30, 0.068, 0.014],
        ),
        (
            [-0.02, (HEARTH_H + 0.026) as f32, (Z_FRONT - 0.024) as f32],
            [(HEARTH_W - 0.036) as f32, 0.052, 0.036],
        ),
        (
            [
                (-0.02 - (HEARTH_W * 0.5 - 0.032)) as f32,
                (HEARTH_H + 0.026) as f32,
                0.075,
            ],
            [0.036, 0.052, 0.17],
        ),
        (
            [
                (-0.02 + (HEARTH_W * 0.5 - 0.032)) as f32,
                (HEARTH_H + 0.026) as f32,
                0.075,
            ],
            [0.036, 0.052, 0.17],
        ),
    ];
    crate::append_bevel_boxes_f32(&mut iron, IRON_BOXES, 0.002, 2);
    // Horizontal front basket grate bars (5 bars) and bottom coal-bed bars (5 bars).
    for i in 0..5 {
        let gy = HEARTH_H + 0.095 + (i as f64) * 0.032;
        append_bevel_box(
            &mut iron,
            Vec3::new(0.0, gy, Z_BACK + 0.186),
            Vec3::new(0.32, 0.013, 0.014),
            0.002,
            1,
        );
        let gz = Z_BACK + 0.068 + (i as f64) * 0.026;
        append_bevel_box(
            &mut iron,
            Vec3::new(0.0, HEARTH_H + 0.088, gz),
            Vec3::new(0.31, 0.012, 0.013),
            0.002,
            1,
        );
    }

    // 4. Brass fender rail and turned corner finials.
    let mut brass = TriMesh::default();
    append_cyl_rot(
        &mut brass,
        0.007,
        FENDER_RX - FENDER_LX,
        10,
        Vec3::new(-0.02, RAIL_Y, FENDER_FZ),
        Vec3::Z,
        core::f64::consts::FRAC_PI_2,
    );
    let finial = TriMesh::lathe(
        &[
            [0.0, 0.0],
            [0.013, 0.0],
            [0.009, 0.018],
            [0.018 * finial_swell, 0.042],
            [0.016 * finial_swell, 0.058],
            [0.006, 0.072],
            [0.0, 0.078],
        ],
        12,
    );
    for fx in [FENDER_LX, FENDER_RX] {
        append_at(
            &mut brass,
            &finial,
            Vec3::new(fx, HEARTH_H + 0.050, FENDER_FZ),
        );
    }

    let mut surround = Prop::new();
    surround.push_mesh_tinted(
        hearth,
        "slate",
        Finish::Raw,
        imp.wear_seed,
        [0.36, 0.38, 0.42],
    );
    surround.push_mesh_tinted(
        wood,
        "walnut",
        Finish::Varnished,
        imp.wear_seed.wrapping_add(1),
        wood_tint,
    );
    surround.push_mesh_tinted(
        iron,
        "cast-iron",
        Finish::Raw,
        imp.wear_seed.wrapping_add(2),
        [0.24, 0.25, 0.27],
    );
    surround.push_mesh(
        brass,
        "brass",
        Finish::Polished,
        imp.wear_seed.wrapping_add(3),
    );

    // Separate surround convex colliders leaving the firebox cavity open.
    const COLLIDERS: &[([f32; 3], [f32; 3])] = &[
        (
            [-0.02, (HEARTH_H * 0.5) as f32, 0.0],
            [HEARTH_W as f32, HEARTH_H as f32, D as f32],
        ),
        (
            [-JAMB_X as f32, JAMB_YC as f32, JAMB_Z as f32],
            [JAMB_W as f32, JAMB_H as f32, JAMB_D as f32],
        ),
        (
            [JAMB_X as f32, JAMB_YC as f32, JAMB_Z as f32],
            [JAMB_W as f32, JAMB_H as f32, JAMB_D as f32],
        ),
        (
            [
                0.0,
                (FRIEZE_Y0 + (H - FRIEZE_Y0) * 0.5) as f32,
                (JAMB_Z + 0.02) as f32,
            ],
            [W as f32, (H - FRIEZE_Y0) as f32, (JAMB_D + 0.05) as f32],
        ),
        (
            [
                0.0,
                (HEARTH_H + FIREBOX_H * 0.5) as f32,
                (Z_BACK + 0.015) as f32,
            ],
            [OPEN_W as f32, FIREBOX_H as f32, 0.03],
        ),
        (
            [0.0, (HEARTH_H + 0.14) as f32, (Z_BACK + 0.125) as f32],
            [0.34, 0.24, 0.14],
        ),
        (
            [-0.02, (HEARTH_H + 0.05) as f32, FENDER_FZ as f32],
            [HEARTH_W as f32, 0.10, 0.045],
        ),
    ];
    push_colliders_cs_f32(&mut surround, COLLIDERS);

    // 5. Removable cast-iron fire poker with turned brass pommel resting on y = 0.
    let poker_pos = Vec3::new(W * 0.5 - 0.034, 0.0, 0.10);
    const GRIP_Y: f64 = POKER_LENGTH - 0.115;
    const POKER_PROFILE: &[[f32; 2]] = &[
        [0.0, 0.0],
        [0.004, 0.0],
        [0.006, 0.035],
        [0.0055, (GRIP_Y - 0.018) as f32],
        [0.011, (GRIP_Y - 0.008) as f32],
        [0.007, GRIP_Y as f32],
        [0.0, GRIP_Y as f32],
    ];
    let mut poker_iron = crate::lathe_f32(POKER_PROFILE, 12);
    // Forged stoking hook lug near the poker tip.
    append_bevel_box(
        &mut poker_iron,
        Vec3::new(-0.014, 0.055, 0.0),
        Vec3::new(0.024, 0.010, 0.008),
        0.002,
        1,
    );
    let fs = finial_swell as f32;
    let gy = GRIP_Y as f32;
    let pl = POKER_LENGTH as f32;
    let poker_brass = crate::lathe_f32(
        &[
            [0.0, gy],
            [0.009, gy],
            [0.013 * fs, gy + 0.012],
            [0.009, gy + 0.024],
            [0.010, gy + 0.082],
            [0.016 * fs, gy + 0.098],
            [0.014 * fs, pl - 0.006],
            [0.0, pl],
        ],
        12,
    );
    let poker_tf = Transform::from_position(poker_pos);
    let mut poker = Prop::new();
    poker.push_mesh_tinted(
        poker_iron.transformed(&poker_tf),
        "cast-iron",
        Finish::Raw,
        imp.wear_seed.wrapping_add(5),
        [0.24, 0.25, 0.27],
    );
    poker.push_mesh(
        poker_brass.transformed(&poker_tf),
        "brass",
        Finish::Polished,
        imp.wear_seed.wrapping_add(6),
    );
    poker.push_collider(ConvexPart::from_centre_size(
        poker_pos + Vec3::new(0.0, POKER_LENGTH * 0.5, 0.0),
        Vec3::new(0.042, POKER_LENGTH, 0.034),
    ));

    Ok(Fireplace { surround, poker })
}
