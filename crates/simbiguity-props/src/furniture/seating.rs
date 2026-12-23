//! Turned-leg period chair and upholstered sofa/armchair frame.

use simbiguity_core::Rng;
use simbiguity_geometry::{Transform, TriMesh};
use simbiguity_materials::Finish;
use simbiguity_math::{Quat, Vec3};

use crate::dimensions::{CHAIR_BACK_HEIGHT, CHAIR_SEAT_DEPTH, CHAIR_SEAT_HEIGHT, CHAIR_SEAT_WIDTH};
use crate::{
    append_at, append_bevel_box, append_bevel_boxes_f32, append_transformed, bevel_box,
    check_positive, ConvexPart, Imperfection, Prop, PropError,
};

use super::turned_leg_mesh;

/// A period wooden chair resting on `y = 0` with seat top at exact
/// [`CHAIR_SEAT_HEIGHT`] (0.45 m), turned legs, bevelled seat, linen pad,
/// slightly raked backrest with slats and deterministic per-seed variation.
#[inline(never)]
pub fn chair(seed: u64) -> Prop {
    let mut rng = Rng::with_stream(seed, 53);
    let sym = |r: &mut Rng| r.next_f64() * 2.0 - 1.0;

    let seat_w = CHAIR_SEAT_WIDTH + sym(&mut rng) * 0.014;
    let seat_d = CHAIR_SEAT_DEPTH + sym(&mut rng) * 0.012;
    let back_h = CHAIR_BACK_HEIGHT + sym(&mut rng) * 0.022;
    let rake_rad = (6.0 + sym(&mut rng) * 2.5).to_radians();
    let leg_splay = 0.012 + rng.next_f64() * 0.012;
    let wear_seed = rng.next_u64() | 1;
    let cushion_shift = sym(&mut rng) * 0.04;
    let wood_choice = if seed % 3 == 0 { "oak" } else { "walnut" };

    let pad_thick = 0.026;
    let seat_thick = 0.028;
    let seat_top = CHAIR_SEAT_HEIGHT - pad_thick;
    let leg_h = seat_top - seat_thick * 0.4;

    let mut wood = TriMesh::default();
    append_bevel_box(
        &mut wood,
        Vec3::new(0.0, seat_top - seat_thick * 0.5, 0.0),
        Vec3::new(seat_w, seat_thick, seat_d),
        0.005,
        3,
    );

    let lx = seat_w * 0.5 - 0.042;
    let lz = seat_d * 0.5 - 0.042;
    let legs = [
        (Vec3::new(-lx, 0.0, lz + leg_splay), 0.014, 0.021),
        (Vec3::new(lx, 0.0, lz + leg_splay), 0.014, 0.021),
        (Vec3::new(-lx, 0.0, -lz - leg_splay * 0.6), 0.015, 0.022),
        (Vec3::new(lx, 0.0, -lz - leg_splay * 0.6), 0.015, 0.022),
    ];
    for (i, (pos, r0, r1)) in legs.into_iter().enumerate() {
        let leg = turned_leg_mesh(leg_h, r0, r1, seed.wrapping_add(i as u64 * 19 + 3));
        append_at(&mut wood, &leg, pos);
    }

    let stretch_y = (leg_h * 0.34) as f32;
    let lxf = lx as f32;
    let lzf = (lz * 2.0 + leg_splay) as f32;
    let stretchers = [
        ([-lxf, stretch_y, 0.0], [0.020, 0.022, lzf]),
        ([lxf, stretch_y, 0.0], [0.020, 0.022, lzf]),
        ([0.0, stretch_y + 0.02, 0.0], [lxf * 2.0, 0.020, 0.020]),
    ];
    append_bevel_boxes_f32(&mut wood, &stretchers, 0.003, 2);

    let back_len = back_h - seat_top + 0.02;
    let back_rot = Quat::from_axis_angle(Vec3::X, -rake_rad);
    let back_xf = Transform {
        position: Vec3::new(0.0, seat_top - 0.015, -lz),
        rotation: back_rot,
        ..Transform::IDENTITY
    };
    append_transformed(&mut wood, &chair_backrest(seat_w, lx, back_len), &back_xf);

    let cushion = bevel_box(
        Vec3::new(0.0, CHAIR_SEAT_HEIGHT - pad_thick * 0.5, 0.01),
        Vec3::new(seat_w - 0.036, pad_thick, seat_d - 0.045),
        0.010,
        3,
    );
    let cushion_tint = [
        (0.76 + cushion_shift as f32).clamp(0.55, 0.92),
        (0.68 + cushion_shift as f32 * 0.7).clamp(0.50, 0.88),
        (0.56 - cushion_shift as f32 * 0.4).clamp(0.42, 0.78),
    ];

    let mut prop = Prop::new();
    prop.push_mesh(wood, wood_choice, Finish::Varnished, wear_seed);
    prop.push_mesh_tinted(
        cushion,
        "linen",
        Finish::Raw,
        wear_seed.wrapping_add(7),
        cushion_tint,
    );
    prop.push_collider(ConvexPart::from_centre_size(
        Vec3::new(0.0, CHAIR_SEAT_HEIGHT * 0.5, 0.0),
        Vec3::new(seat_w, CHAIR_SEAT_HEIGHT, seat_d),
    ));
    prop.push_collider(ConvexPart::from_centre_size(
        Vec3::new(0.0, (CHAIR_SEAT_HEIGHT + back_h) * 0.5, -lz - 0.02),
        Vec3::new(seat_w, back_h - CHAIR_SEAT_HEIGHT, 0.08),
    ));
    prop
}

#[inline(never)]
fn chair_backrest(seat_w: f64, lx: f64, back_len: f64) -> TriMesh {
    let mut back_mesh = TriMesh::default();
    let lxf = lx as f32;
    let blf = back_len as f32;
    let uprights = [
        ([-lxf, blf * 0.5, 0.0], [0.032, blf, 0.030]),
        ([lxf, blf * 0.5, 0.0], [0.032, blf, 0.030]),
        ([0.0, 0.11, 0.0], [lxf * 2.0, 0.032, 0.022]),
    ];
    append_bevel_boxes_f32(&mut back_mesh, &uprights, 0.004, 2);
    append_bevel_box(
        &mut back_mesh,
        Vec3::new(0.0, back_len - 0.038, 0.0),
        Vec3::new(seat_w - 0.02, 0.068, 0.026),
        0.005,
        2,
    );
    let splat_h = (back_len - 0.15).max(0.12);
    let splat_y = 0.11 + splat_h * 0.5;
    for frac in [-0.48, 0.0, 0.48] {
        append_bevel_box(
            &mut back_mesh,
            Vec3::new(lx * frac, splat_y, 0.0),
            Vec3::new(0.038, splat_h, 0.014),
            0.003,
            2,
        );
    }
    back_mesh
}

/// An upholstered period sofa or armchair frame resting on `y = 0` with turned
/// hardwood legs, bevelled arms and plush linen seat & back cushions. Front
/// faces `+Z`.
pub fn sofa_frame(width: f64, depth: f64, seed: u64) -> Result<Prop, PropError> {
    check_positive(width, "sofa width")?;
    check_positive(depth, "sofa depth")?;
    if width < 0.65 || depth < 0.60 {
        return Err(PropError::InvalidDimension("sofa too small"));
    }

    let imp = Imperfection::from_seed(seed, 0.0, 0.0, 0.0);
    let leg_h = 0.16;
    let base_h = 0.14;
    let arm_w = 0.13;
    let arm_h = 0.62;
    let back_h = 0.82;
    let seat_cush_h = 0.15;

    let mut wood = TriMesh::default();
    let hx = width * 0.5 - 0.06;
    let hz = depth * 0.5 - 0.06;
    for (i, pos) in [
        Vec3::new(-hx, 0.0, -hz),
        Vec3::new(hx, 0.0, -hz),
        Vec3::new(-hx, 0.0, hz),
        Vec3::new(hx, 0.0, hz),
    ]
    .into_iter()
    .enumerate()
    {
        let leg = turned_leg_mesh(leg_h + 0.02, 0.018, 0.028, seed.wrapping_add(i as u64 * 11));
        append_at(&mut wood, &leg, pos);
    }
    append_bevel_box(
        &mut wood,
        Vec3::new(0.0, leg_h + 0.03, 0.0),
        Vec3::new(width - 0.02, 0.06, depth - 0.02),
        0.005,
        2,
    );

    let mut fabric = TriMesh::default();
    let deck_y = leg_h + base_h * 0.5 + 0.02;
    append_bevel_box(
        &mut fabric,
        Vec3::new(0.0, deck_y, 0.0),
        Vec3::new(width, base_h, depth),
        0.018,
        3,
    );
    for sx in [-(width * 0.5 - arm_w * 0.5), width * 0.5 - arm_w * 0.5] {
        append_bevel_box(
            &mut fabric,
            Vec3::new(sx, leg_h + (arm_h - leg_h) * 0.5, 0.0),
            Vec3::new(arm_w, arm_h - leg_h, depth),
            0.026,
            3,
        );
    }
    append_bevel_box(
        &mut fabric,
        Vec3::new(0.0, leg_h + (back_h - leg_h) * 0.5, -(depth * 0.5 - 0.09)),
        Vec3::new(width - 0.04, back_h - leg_h, 0.18),
        0.028,
        3,
    );

    let inner_w = (width - 2.0 * arm_w).max(0.35);
    let cushions = if inner_w > 1.35 {
        3
    } else if inner_w > 0.80 {
        2
    } else {
        1
    };
    let cw = inner_w / (cushions as f64);
    let seat_y = leg_h + base_h + seat_cush_h * 0.5;
    let seat_d = depth - 0.20;
    for i in 0..cushions {
        let cx = -inner_w * 0.5 + cw * (i as f64 + 0.5);
        append_bevel_box(
            &mut fabric,
            Vec3::new(cx, seat_y, 0.08),
            Vec3::new(cw - 0.012, seat_cush_h, seat_d),
            0.028,
            3,
        );
        append_bevel_box(
            &mut fabric,
            Vec3::new(cx, seat_y + 0.24, -(depth * 0.5 - 0.24)),
            Vec3::new(cw - 0.016, 0.36, 0.14),
            0.030,
            3,
        );
    }

    let mut prop = Prop::new();
    prop.push_mesh(wood, "walnut", Finish::Varnished, imp.wear_seed);
    prop.push_mesh_tinted(
        fabric,
        "linen",
        Finish::Raw,
        imp.wear_seed.wrapping_add(5),
        [0.36, 0.44, 0.40],
    );
    prop.push_collider(ConvexPart::from_centre_size(
        Vec3::new(0.0, (leg_h + base_h + seat_cush_h) * 0.5, 0.0),
        Vec3::new(width, leg_h + base_h + seat_cush_h, depth),
    ));
    prop.push_collider(ConvexPart::from_centre_size(
        Vec3::new(0.0, back_h * 0.5, -(depth * 0.5 - 0.11)),
        Vec3::new(width, back_h, 0.22),
    ));
    Ok(prop)
}
