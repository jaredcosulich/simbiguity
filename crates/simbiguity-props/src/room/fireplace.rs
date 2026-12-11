//! Period bedroom fireplace with timber surround, swept ogee mantel shelf,
//! cast-iron register grate, hearth fender and removable fire poker.

use simbiguity_core::Rng;
use simbiguity_geometry::{Transform, TriMesh};
use simbiguity_materials::Finish;
use simbiguity_math::{Quat, Vec3};

use crate::dimensions::{
    FIREPLACE_DEPTH, FIREPLACE_HEIGHT, FIREPLACE_OPENING_HEIGHT, FIREPLACE_OPENING_WIDTH,
    FIREPLACE_WIDTH, POKER_LENGTH,
};
use crate::{append_bevel_boxes, bevel_box, ConvexPart, Imperfection, Prop, PropError, PropPart};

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

    let w = FIREPLACE_WIDTH;
    let h = FIREPLACE_HEIGHT;
    let d = FIREPLACE_DEPTH;
    let open_w = FIREPLACE_OPENING_WIDTH;
    let open_h = FIREPLACE_OPENING_HEIGHT;

    let hearth_h = 0.032;
    let hearth_w = w - 0.14; // leaves clear floor pocket on +X for the standing poker
    let z_back = -d * 0.5;
    let z_front = d * 0.5;
    let jamb_d = 0.19;
    let jamb_z = z_back + jamb_d * 0.5;
    let jamb_w = (w - 0.08 - open_w) * 0.5; // 0.18 m each side
    let jamb_x = open_w * 0.5 + jamb_w * 0.5;
    let shelf_t = 0.046;
    let frieze_y0 = hearth_h + open_h;
    let frieze_h = h - shelf_t - frieze_y0;
    let frieze_yc = frieze_y0 + frieze_h * 0.5;

    // 1. Slate hearth slab resting flush on y = 0.
    let hearth = bevel_box(
        Vec3::new(-0.02, hearth_h * 0.5, 0.0),
        Vec3::new(hearth_w, hearth_h, d),
        0.004,
        2,
    );

    // 2. Walnut chimneypiece surround, jamb pilasters, frieze, corbels and swept mantel moulding.
    let mut wood = TriMesh::default();
    let jamb_h = h - shelf_t - hearth_h;
    let jamb_yc = hearth_h + jamb_h * 0.5;
    let surround_w = open_w + 2.0 * jamb_w;
    append_bevel_boxes(
        &mut wood,
        &[
            // Left and right jamb columns sitting on the hearth.
            ([-jamb_x, jamb_yc, jamb_z], [jamb_w, jamb_h, jamb_d]),
            ([jamb_x, jamb_yc, jamb_z], [jamb_w, jamb_h, jamb_d]),
            // Plinth blocks at the jamb bases.
            (
                [-jamb_x, hearth_h + 0.075, jamb_z + 0.012],
                [jamb_w + 0.014, 0.15, jamb_d + 0.016],
            ),
            (
                [jamb_x, hearth_h + 0.075, jamb_z + 0.012],
                [jamb_w + 0.014, 0.15, jamb_d + 0.016],
            ),
            // Pilaster flutes/panels on jamb faces.
            (
                [-jamb_x, frieze_y0 * 0.5 + 0.06, z_back + jamb_d + 0.008],
                [jamb_w * 0.56, open_h - 0.16, 0.016],
            ),
            (
                [jamb_x, frieze_y0 * 0.5 + 0.06, z_back + jamb_d + 0.008],
                [jamb_w * 0.56, open_h - 0.16, 0.016],
            ),
            // Frieze header above the register opening.
            ([0.0, frieze_yc, jamb_z], [surround_w, frieze_h, jamb_d]),
            // Recessed decorative frieze tablet.
            (
                [0.0, frieze_yc, z_back + jamb_d + 0.008],
                [open_w + 0.08, frieze_h * 0.58, 0.016],
            ),
            // Corbel brackets supporting the overhanging mantel shelf.
            (
                [-jamb_x, h - shelf_t - 0.075, z_back + jamb_d + 0.022],
                [0.064, 0.13, 0.048],
            ),
            (
                [jamb_x, h - shelf_t - 0.075, z_back + jamb_d + 0.022],
                [0.064, 0.13, 0.048],
            ),
            // Mantel shelf at exact FIREPLACE_HEIGHT (1.10 m) and FIREPLACE_WIDTH (0.90 m).
            (
                [0.0, h - shelf_t * 0.5, z_back + (jamb_d + 0.056) * 0.5],
                [w, shelf_t, jamb_d + 0.056],
            ),
        ],
        0.003,
        2,
    );
    // Swept ogee bed-moulding tucked beneath the mantel shelf front and sides.
    let bed_y = h - shelf_t - 0.014;
    let bed_z = z_back + jamb_d + 0.032;
    let bed_x = w * 0.5 - 0.018;
    let ogee_profile = [
        [-0.012, -0.014],
        [0.014, -0.014],
        [0.014, 0.002],
        [0.006, 0.010],
        [-0.012, 0.014],
    ];
    wood.append(&TriMesh::sweep(
        &ogee_profile,
        &[
            Vec3::new(-bed_x, bed_y, z_back + 0.02),
            Vec3::new(-bed_x, bed_y, bed_z),
            Vec3::new(bed_x, bed_y, bed_z),
            Vec3::new(bed_x, bed_y, z_back + 0.02),
        ],
    ));

    // 3. Cast-iron register frame, fireback, fire cheeks, coal basket grate and fender kerb.
    let mut iron = TriMesh::default();
    let plate_z = z_back + jamb_d - 0.018;
    let firebox_w = open_w - 0.10;
    let firebox_h = open_h - 0.08;
    let cheek_x = firebox_w * 0.5 + 0.025;
    append_bevel_boxes(
        &mut iron,
        &[
            // Register cast-iron frame strips lining the opening.
            (
                [-(open_w * 0.5 - 0.024), hearth_h + open_h * 0.5, plate_z],
                [0.048, open_h, 0.022],
            ),
            (
                [open_w * 0.5 - 0.024, hearth_h + open_h * 0.5, plate_z],
                [0.048, open_h, 0.022],
            ),
            (
                [0.0, hearth_h + open_h - 0.042, plate_z],
                [open_w, 0.084, 0.022],
            ),
            // Fireback and side fire-cheeks inside the recess.
            (
                [0.0, hearth_h + firebox_h * 0.5, z_back + 0.014],
                [firebox_w + 0.04, firebox_h, 0.024],
            ),
            (
                [-cheek_x, hearth_h + firebox_h * 0.5, z_back + 0.085],
                [0.024, firebox_h, 0.15],
            ),
            (
                [cheek_x, hearth_h + firebox_h * 0.5, z_back + 0.085],
                [0.024, firebox_h, 0.15],
            ),
            // Grate basket side cheeks, front feet and ash-pan fret.
            (
                [-0.155, hearth_h + 0.145, z_back + 0.125],
                [0.018, 0.16, 0.13],
            ),
            (
                [0.155, hearth_h + 0.145, z_back + 0.125],
                [0.018, 0.16, 0.13],
            ),
            (
                [-0.150, hearth_h + 0.042, z_back + 0.178],
                [0.024, 0.084, 0.024],
            ),
            (
                [0.150, hearth_h + 0.042, z_back + 0.178],
                [0.024, 0.084, 0.024],
            ),
            (
                [0.0, hearth_h + 0.036, z_back + 0.168],
                [0.30, 0.068, 0.014],
            ),
            // Hearth fender U-shaped cast-iron kerb resting on the slate hearth.
            (
                [-0.02, hearth_h + 0.026, z_front - 0.024],
                [hearth_w - 0.036, 0.052, 0.036],
            ),
            (
                [-0.02 - (hearth_w * 0.5 - 0.032), hearth_h + 0.026, 0.075],
                [0.036, 0.052, 0.17],
            ),
            (
                [-0.02 + (hearth_w * 0.5 - 0.032), hearth_h + 0.026, 0.075],
                [0.036, 0.052, 0.17],
            ),
        ],
        0.002,
        2,
    );
    // Horizontal front basket grate bars (5 bars) and bottom coal-bed bars (5 bars).
    for i in 0..5 {
        let gy = hearth_h + 0.095 + (i as f64) * 0.032;
        iron.append(&bevel_box(
            Vec3::new(0.0, gy, z_back + 0.186),
            Vec3::new(0.32, 0.013, 0.014),
            0.002,
            1,
        ));
        let gz = z_back + 0.068 + (i as f64) * 0.026;
        iron.append(&bevel_box(
            Vec3::new(0.0, hearth_h + 0.088, gz),
            Vec3::new(0.31, 0.012, 0.013),
            0.002,
            1,
        ));
    }

    // 4. Brass fender rail and turned corner finials.
    let mut brass = TriMesh::default();
    let fender_lx = -0.02 - (hearth_w * 0.5 - 0.032);
    let fender_rx = -0.02 + (hearth_w * 0.5 - 0.032);
    let fender_fz = z_front - 0.024;
    let rail_y = hearth_h + 0.086;
    brass.append(
        &TriMesh::cylinder(0.007, fender_rx - fender_lx, 10).transformed(&Transform {
            position: Vec3::new(-0.02, rail_y, fender_fz),
            rotation: Quat::from_axis_angle(Vec3::Z, core::f64::consts::FRAC_PI_2),
            ..Transform::IDENTITY
        }),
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
    for fx in [fender_lx, fender_rx] {
        brass.append(&finial.transformed(&Transform::from_position(Vec3::new(
            fx,
            hearth_h + 0.050,
            fender_fz,
        ))));
    }

    let mut surround = Prop::new();
    surround.push_part(
        PropPart::new(hearth, "slate", Finish::Raw, imp.wear_seed).with_tint([0.36, 0.38, 0.42]),
    );
    surround.push_part(
        PropPart::new(
            wood,
            "walnut",
            Finish::Varnished,
            imp.wear_seed.wrapping_add(1),
        )
        .with_tint(wood_tint),
    );
    surround.push_part(
        PropPart::new(
            iron,
            "cast-iron",
            Finish::Raw,
            imp.wear_seed.wrapping_add(2),
        )
        .with_tint([0.24, 0.25, 0.27]),
    );
    surround.push_part(PropPart::new(
        brass,
        "brass",
        Finish::Polished,
        imp.wear_seed.wrapping_add(3),
    ));

    // Separate surround convex colliders leaving the firebox cavity open.
    surround.push_collider(ConvexPart::from_centre_size(
        Vec3::new(-0.02, hearth_h * 0.5, 0.0),
        Vec3::new(hearth_w, hearth_h, d),
    ));
    surround.push_collider(ConvexPart::from_centre_size(
        Vec3::new(-jamb_x, jamb_yc, jamb_z),
        Vec3::new(jamb_w, jamb_h, jamb_d),
    ));
    surround.push_collider(ConvexPart::from_centre_size(
        Vec3::new(jamb_x, jamb_yc, jamb_z),
        Vec3::new(jamb_w, jamb_h, jamb_d),
    ));
    surround.push_collider(ConvexPart::from_centre_size(
        Vec3::new(0.0, frieze_y0 + (h - frieze_y0) * 0.5, jamb_z + 0.02),
        Vec3::new(w, h - frieze_y0, jamb_d + 0.05),
    ));
    surround.push_collider(ConvexPart::from_centre_size(
        Vec3::new(0.0, hearth_h + firebox_h * 0.5, z_back + 0.015),
        Vec3::new(open_w, firebox_h, 0.03),
    ));
    surround.push_collider(ConvexPart::from_centre_size(
        Vec3::new(0.0, hearth_h + 0.14, z_back + 0.125),
        Vec3::new(0.34, 0.24, 0.14),
    ));
    surround.push_collider(ConvexPart::from_centre_size(
        Vec3::new(-0.02, hearth_h + 0.05, fender_fz),
        Vec3::new(hearth_w, 0.10, 0.045),
    ));

    // 5. Removable cast-iron fire poker with turned brass pommel resting on y = 0.
    let poker_pos = Vec3::new(w * 0.5 - 0.034, 0.0, 0.10);
    let grip_y = POKER_LENGTH - 0.115;
    let mut poker_iron = TriMesh::lathe(
        &[
            [0.0, 0.0],
            [0.004, 0.0],
            [0.006, 0.035],
            [0.0055, grip_y - 0.018],
            [0.011, grip_y - 0.008],
            [0.007, grip_y],
            [0.0, grip_y],
        ],
        12,
    );
    // Forged stoking hook lug near the poker tip.
    poker_iron.append(&bevel_box(
        Vec3::new(-0.014, 0.055, 0.0),
        Vec3::new(0.024, 0.010, 0.008),
        0.002,
        1,
    ));
    let poker_brass = TriMesh::lathe(
        &[
            [0.0, grip_y],
            [0.009, grip_y],
            [0.013 * finial_swell, grip_y + 0.012],
            [0.009, grip_y + 0.024],
            [0.010, grip_y + 0.082],
            [0.016 * finial_swell, grip_y + 0.098],
            [0.014 * finial_swell, POKER_LENGTH - 0.006],
            [0.0, POKER_LENGTH],
        ],
        12,
    );
    let poker_tf = Transform::from_position(poker_pos);
    let mut poker = Prop::new();
    poker.push_part(
        PropPart::new(
            poker_iron.transformed(&poker_tf),
            "cast-iron",
            Finish::Raw,
            imp.wear_seed.wrapping_add(5),
        )
        .with_tint([0.24, 0.25, 0.27]),
    );
    poker.push_part(PropPart::new(
        poker_brass.transformed(&poker_tf),
        "brass",
        Finish::Polished,
        imp.wear_seed.wrapping_add(6),
    ));
    poker.push_collider(ConvexPart::from_centre_size(
        poker_pos + Vec3::new(0.0, POKER_LENGTH * 0.5, 0.0),
        Vec3::new(0.042, POKER_LENGTH, 0.034),
    ));

    Ok(Fireplace { surround, poker })
}
