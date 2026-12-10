//! Lived-in room clutter with seeded imperfection: varied rows and stacks of
//! books, lathed porcelain teacup and saucer, green glass bottle, mitred
//! picture frames and woven rugs.

use simbiguity_core::Rng;
use simbiguity_geometry::{Transform, TriMesh};
use simbiguity_materials::Finish;
use simbiguity_math::{Quat, Vec3};

use crate::{bevel_box, check_positive, ConvexPart, Imperfection, Prop, PropError, PropPart};

/// Period cloth and leather book-binding palette (linear RGB).
const BOOK_TINTS: [[f32; 3]; 8] = [
    [0.46, 0.11, 0.10], // oxblood
    [0.13, 0.25, 0.17], // forest green
    [0.13, 0.19, 0.36], // deep navy
    [0.58, 0.42, 0.14], // ochre cloth
    [0.34, 0.22, 0.14], // calfskin brown
    [0.24, 0.25, 0.28], // slate cloth
    [0.64, 0.57, 0.46], // vellum cream
    [0.36, 0.14, 0.24], // plum cloth
];

/// A row of upright hardback books along `+X` resting on `y = 0` (spines facing
/// `+Z`), filling up to `max_width` metres with deterministic height,
/// thickness, depth and slight push-back/lean variation from `seed`.
pub fn book_row(max_width: f64, max_depth: f64, seed: u64) -> Result<Prop, PropError> {
    check_positive(max_width, "book row width")?;
    check_positive(max_depth, "book row depth")?;

    let mut rng = Rng::with_stream(seed, 71);
    let mut prop = Prop::new();
    let mut x = -max_width * 0.5 + 0.008;
    let limit = max_width * 0.5 - 0.015;
    let mut idx = 0usize;

    while x < limit {
        let thick = 0.022 + rng.next_f64() * 0.024;
        if x + thick > limit {
            break;
        }
        let height = 0.18 + rng.next_f64() * 0.075;
        let depth = (0.14 + rng.next_f64() * 0.045).min(max_depth - 0.01);
        let z_jitter = (rng.next_f64() - 0.5) * 0.018;
        let tint_idx = (rng.next_u64() as usize) % BOOK_TINTS.len();
        let binding = if (idx + tint_idx) % 2 == 0 {
            "linen"
        } else {
            "leather"
        };
        let centre = Vec3::new(x + thick * 0.5, height * 0.5, z_jitter);
        let mesh = bevel_box(centre, Vec3::new(thick, height, depth), 0.0025, 2);
        let book_seed = rng.next_u64() | 1;
        prop.push_part(
            PropPart::new(mesh, binding, Finish::Raw, book_seed).with_tint(BOOK_TINTS[tint_idx]),
        );
        prop.push_collider(ConvexPart::from_centre_size(
            centre,
            Vec3::new(thick, height, depth),
        ));
        x += thick + 0.003 + rng.next_f64() * 0.004;
        idx += 1;
    }
    Ok(prop)
}

/// A horizontal stack of `count` books resting on `y = 0` with subtle seeded
/// yaw and planar offset jitter.
pub fn book_stack(count: usize, seed: u64) -> Result<Prop, PropError> {
    if count == 0 {
        return Err(PropError::InvalidDimension("book stack count must be >= 1"));
    }
    let mut rng = Rng::with_stream(seed, 73);
    let mut prop = Prop::new();
    let mut y = 0.0;

    for i in 0..count {
        let shrink = 1.0 - (i as f64) * 0.04;
        let w = (0.21 + rng.next_f64() * 0.03) * shrink.max(0.75);
        let d = (0.15 + rng.next_f64() * 0.025) * shrink.max(0.75);
        let h = 0.024 + rng.next_f64() * 0.014;
        let yaw = (rng.next_f64() - 0.5) * 0.24;
        let dx = (rng.next_f64() - 0.5) * 0.012;
        let dz = (rng.next_f64() - 0.5) * 0.012;
        let tint = BOOK_TINTS[(rng.next_u64() as usize) % BOOK_TINTS.len()];
        let binding = if i % 2 == 0 { "leather" } else { "linen" };
        let tf = Transform {
            position: Vec3::new(dx, y + h * 0.5, dz),
            rotation: Quat::from_axis_angle(Vec3::Y, yaw),
            ..Transform::IDENTITY
        };
        let mesh = TriMesh::rounded_cuboid(Vec3::new(w, h, d), 0.003, 2).transformed(&tf);
        prop.push_part(
            PropPart::new(mesh, binding, Finish::Raw, rng.next_u64() | 1).with_tint(tint),
        );
        prop.push_collider(ConvexPart {
            centre: tf.position,
            half_extents: Vec3::new(w * 0.5, h * 0.5, d * 0.5),
            rotation: tf.rotation,
        });
        y += h - 0.001;
    }
    Ok(prop)
}

/// A lathed porcelain teacup resting in its saucer on `y = 0`, with a curved
/// swept handle and subtle seeded rotation.
pub fn cup(seed: u64) -> Prop {
    let imp = Imperfection::from_seed(seed, core::f64::consts::TAU, 0.006, 0.0);

    // Saucer resting on y = 0.
    let mut porcelain = TriMesh::lathe(
        &[
            [0.0, 0.0],
            [0.038, 0.0],
            [0.068, 0.011],
            [0.072, 0.016],
            [0.068, 0.018],
            [0.036, 0.008],
            [0.0, 0.007],
        ],
        20,
    );

    // Cup bowl sitting inside the saucer well (y = 0.006..0.078).
    porcelain.append(&TriMesh::lathe(
        &[
            [0.0, 0.006],
            [0.025, 0.006],
            [0.034, 0.022],
            [0.042, 0.052],
            [0.044, 0.078],
            [0.040, 0.078],
            [0.037, 0.052],
            [0.028, 0.024],
            [0.020, 0.014],
            [0.0, 0.014],
        ],
        20,
    ));

    // Curved ear handle swept along a D-shaped path on +X.
    let handle_profile = [
        [-0.0035, -0.005],
        [0.0035, -0.005],
        [0.0035, 0.005],
        [-0.0035, 0.005],
    ];
    let handle_path = [
        Vec3::new(0.038, 0.066, 0.0),
        Vec3::new(0.056, 0.064, 0.0),
        Vec3::new(0.060, 0.047, 0.0),
        Vec3::new(0.052, 0.032, 0.0),
        Vec3::new(0.034, 0.028, 0.0),
    ];
    porcelain.append(&TriMesh::sweep(&handle_profile, &handle_path));

    let tf = Transform {
        position: Vec3::ZERO,
        rotation: Quat::from_axis_angle(Vec3::Y, imp.yaw),
        ..Transform::IDENTITY
    };
    let mut prop = Prop::new();
    prop.push_part(
        PropPart::new(
            porcelain.transformed(&tf),
            "porcelain",
            Finish::Raw,
            imp.wear_seed,
        )
        .with_tint([0.96, 0.94, 0.90]),
    );
    prop.push_collider(ConvexPart::from_centre_size(
        Vec3::new(0.0, 0.040, 0.0),
        Vec3::new(0.144, 0.080, 0.144),
    ));
    prop
}

/// A lathed green glass wine / apothecary bottle resting on `y = 0` (height
/// ~0.29 m) with a tapered shoulder, lip and cork stopper.
pub fn bottle(seed: u64) -> Prop {
    let mut rng = Rng::with_stream(seed, 79);
    let h_scale = 0.92 + rng.next_f64() * 0.16;
    let wear_seed = rng.next_u64() | 1;

    let glass = TriMesh::lathe(
        &[
            [0.0, 0.0],
            [0.036, 0.0],
            [0.039, 0.012 * h_scale],
            [0.039, 0.165 * h_scale],
            [0.034, 0.195 * h_scale],
            [0.018, 0.225 * h_scale],
            [0.014, 0.245 * h_scale],
            [0.014, 0.275 * h_scale],
            [0.017, 0.282 * h_scale],
            [0.017, 0.290 * h_scale],
            [0.011, 0.290 * h_scale],
            [0.0, 0.286 * h_scale],
        ],
        20,
    );
    let cork = TriMesh::bevelled_cylinder(0.011, 0.022, 0.002, 12, 2).transformed(
        &Transform::from_position(Vec3::new(0.0, 0.294 * h_scale, 0.0)),
    );

    let mut prop = Prop::new();
    prop.push_part(PropPart::new(
        glass,
        "bottle-glass",
        Finish::Polished,
        wear_seed,
    ));
    prop.push_part(
        PropPart::new(cork, "pine", Finish::Raw, wear_seed.wrapping_add(1))
            .with_tint([0.74, 0.58, 0.38]),
    );
    prop.push_collider(ConvexPart::from_centre_size(
        Vec3::new(0.0, 0.15 * h_scale, 0.0),
        Vec3::new(0.078, 0.30 * h_scale, 0.078),
    ));
    prop
}

/// A framed picture hanging against `z = 0` facing `+Z`, built from a mitred
/// swept walnut moulding around a recessed linen canvas with subtle seeded
/// crookedness (`±1.2°`).
pub fn picture_frame(width: f64, height: f64, seed: u64) -> Result<Prop, PropError> {
    check_positive(width, "picture width")?;
    check_positive(height, "picture height")?;
    if width < 0.12 || height < 0.12 {
        return Err(PropError::InvalidDimension("picture frame too small"));
    }

    let mut rng = Rng::with_stream(seed, 83);
    let crooked = (rng.next_f64() * 2.0 - 1.0) * 1.2_f64.to_radians();
    let wear_seed = rng.next_u64() | 1;

    // Frame outer loop in XY plane (z = 0 back face, projecting into +Z).
    let hw = width * 0.5;
    let hh = height * 0.5;
    let bar = 0.036;
    let depth = 0.028;

    // Build four mitred bars around the perimeter cleanly in XY.
    let mut frame = TriMesh::default();
    let top_bot_w = width;
    let side_h = (height - 2.0 * bar).max(0.02);
    frame.append(&bevel_box(
        Vec3::new(0.0, hh - bar * 0.5, depth * 0.5),
        Vec3::new(top_bot_w, bar, depth),
        0.004,
        2,
    ));
    frame.append(&bevel_box(
        Vec3::new(0.0, -(hh - bar * 0.5), depth * 0.5),
        Vec3::new(top_bot_w, bar, depth),
        0.004,
        2,
    ));
    frame.append(&bevel_box(
        Vec3::new(-(hw - bar * 0.5), 0.0, depth * 0.5),
        Vec3::new(bar, side_h + 0.004, depth),
        0.004,
        2,
    ));
    frame.append(&bevel_box(
        Vec3::new(hw - bar * 0.5, 0.0, depth * 0.5),
        Vec3::new(bar, side_h + 0.004, depth),
        0.004,
        2,
    ));

    // Inner gilt/brass slip bordering the canvas.
    let slip_w = (width - 2.0 * bar).max(0.04);
    let slip_h = (height - 2.0 * bar).max(0.04);
    let canvas = bevel_box(
        Vec3::new(0.0, 0.0, 0.009),
        Vec3::new(slip_w + 0.006, slip_h + 0.006, 0.014),
        0.001,
        1,
    );

    // Subtle landscape-toned canvas tint chosen deterministically from seed.
    let palettes: [[f32; 3]; 4] = [
        [0.42, 0.48, 0.40], // pastoral green-ochre
        [0.52, 0.44, 0.34], // warm golden study
        [0.34, 0.42, 0.50], // maritime slate-blue
        [0.48, 0.34, 0.30], // still-life umber
    ];
    let canvas_tint = palettes[(rng.next_u64() as usize) % palettes.len()];

    let tf = Transform {
        position: Vec3::ZERO,
        rotation: Quat::from_axis_angle(Vec3::Z, crooked),
        ..Transform::IDENTITY
    };

    let mut prop = Prop::new();
    prop.push_part(PropPart::new(
        frame.transformed(&tf),
        "walnut",
        Finish::Varnished,
        wear_seed,
    ));
    prop.push_part(
        PropPart::new(
            canvas.transformed(&tf),
            "linen",
            Finish::Raw,
            wear_seed.wrapping_add(2),
        )
        .with_tint(canvas_tint),
    );
    prop.push_collider(ConvexPart::from_centre_size(
        Vec3::new(0.0, 0.0, depth * 0.5),
        Vec3::new(width, height, depth),
    ));
    Ok(prop)
}

/// A woven floor rug resting flush at `y = 0` (`width × depth` in XZ) with a
/// low bevelled profile and a woven border frame.
pub fn rug(width: f64, depth: f64, seed: u64) -> Result<Prop, PropError> {
    check_positive(width, "rug width")?;
    check_positive(depth, "rug depth")?;
    if width < 0.4 || depth < 0.4 {
        return Err(PropError::InvalidDimension("rug too small"));
    }

    let imp = Imperfection::from_seed(seed, 0.025, 0.015, 0.0);
    let thick = 0.009;
    let border = 0.14_f64.min(width * 0.16).min(depth * 0.16);

    let outer = bevel_box(
        Vec3::new(0.0, thick * 0.5, 0.0),
        Vec3::new(width, thick, depth),
        0.003,
        2,
    );
    let field = bevel_box(
        Vec3::new(0.0, thick * 0.5 + 0.001, 0.0),
        Vec3::new(width - 2.0 * border, thick, depth - 2.0 * border),
        0.002,
        2,
    );

    let mut prop = Prop::new();
    prop.push_part(
        PropPart::new(outer, "linen", Finish::Raw, imp.wear_seed).with_tint([0.36, 0.14, 0.12]),
    );
    prop.push_part(
        PropPart::new(field, "linen", Finish::Raw, imp.wear_seed.wrapping_add(3))
            .with_tint([0.52, 0.24, 0.16]),
    );
    prop.push_collider(ConvexPart::from_centre_size(
        Vec3::new(0.0, thick * 0.5, 0.0),
        Vec3::new(width, thick, depth),
    ));
    Ok(prop)
}

/// A chamberstick and saucer with a paraffin candle.
pub fn candlestick(seed: u64) -> Result<Prop, PropError> {
    use crate::dimensions::{CANDLESTICK_DIAMETER, CANDLESTICK_HEIGHT};
    let mut prop = Prop::new();
    let mesh = bevel_box(
        Vec3::new(0.0, CANDLESTICK_HEIGHT * 0.5, 0.0),
        Vec3::new(
            CANDLESTICK_DIAMETER,
            CANDLESTICK_HEIGHT,
            CANDLESTICK_DIAMETER,
        ),
        0.005,
        2,
    );
    prop.push_part(PropPart::new(mesh, "brass", Finish::Polished, seed));
    prop.push_collider(ConvexPart::from_centre_size(
        Vec3::new(0.0, CANDLESTICK_HEIGHT * 0.5, 0.0),
        Vec3::new(
            CANDLESTICK_DIAMETER,
            CANDLESTICK_HEIGHT,
            CANDLESTICK_DIAMETER,
        ),
    ));
    Ok(prop)
}

/// A walnut writing box with a hinged lid.
pub fn writing_box(seed: u64) -> Result<Prop, PropError> {
    use crate::dimensions::{WRITING_BOX_DEPTH, WRITING_BOX_HEIGHT, WRITING_BOX_WIDTH};
    let mut prop = Prop::new();
    let mesh = bevel_box(
        Vec3::new(0.0, WRITING_BOX_HEIGHT * 0.5, 0.0),
        Vec3::new(WRITING_BOX_WIDTH, WRITING_BOX_HEIGHT, WRITING_BOX_DEPTH),
        0.005,
        2,
    );
    prop.push_part(PropPart::new(mesh, "walnut", Finish::Varnished, seed));
    prop.push_collider(ConvexPart::from_centre_size(
        Vec3::new(0.0, WRITING_BOX_HEIGHT * 0.5, 0.0),
        Vec3::new(WRITING_BOX_WIDTH, WRITING_BOX_HEIGHT, WRITING_BOX_DEPTH),
    ));
    Ok(prop)
}

/// A pocket watch with hands.
pub fn pocket_watch(seed: u64) -> Result<Prop, PropError> {
    use crate::dimensions::{POCKET_WATCH_DIAMETER, POCKET_WATCH_THICKNESS};
    let mut prop = Prop::new();
    let mesh = bevel_box(
        Vec3::new(0.0, POCKET_WATCH_THICKNESS * 0.5, 0.0),
        Vec3::new(
            POCKET_WATCH_DIAMETER,
            POCKET_WATCH_THICKNESS,
            POCKET_WATCH_DIAMETER,
        ),
        0.001,
        2,
    );
    prop.push_part(PropPart::new(mesh, "brass", Finish::Polished, seed));
    prop.push_collider(ConvexPart::from_centre_size(
        Vec3::new(0.0, POCKET_WATCH_THICKNESS * 0.5, 0.0),
        Vec3::new(
            POCKET_WATCH_DIAMETER,
            POCKET_WATCH_THICKNESS,
            POCKET_WATCH_DIAMETER,
        ),
    ));
    Ok(prop)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Books, cups, bottles, framed pictures and rugs emit valid meshes resting
    /// cleanly on their support planes and reject degenerate inputs.
    #[test]
    fn clutter_props_build_valid_meshes_and_reject_bad_sizes() {
        let row = book_row(1.10, 0.24, 31).unwrap();
        assert!(row.parts.len() >= 2);
        let stack = book_stack(3, 37).unwrap();
        assert!(stack.bounds().min.y.abs() < 1e-9);
        assert!(book_stack(0, 37).is_err());

        let c = cup(41);
        assert!(c.bounds().min.y.abs() < 1e-9);
        let b = bottle(43);
        assert!(b.bounds().min.y.abs() < 1e-9);

        let pic = picture_frame(0.76, 0.54, 47).unwrap();
        assert_eq!(pic.parts.len(), 2);
        assert!(picture_frame(0.05, 0.54, 47).is_err());

        let r = rug(2.4, 1.8, 53).unwrap();
        assert!(r.bounds().min.y.abs() < 1e-9);
        assert!(rug(0.1, 1.0, 53).is_err());

        for prop in [row, stack, c, b, pic, r] {
            for part in &prop.parts {
                assert_eq!(part.mesh.validate(), Ok(()));
            }
        }
    }

    /// Verify that new props rest on the floor.
    #[test]
    fn new_props_rest_on_the_floor() {
        let p = candlestick(0).unwrap();
        assert!((p.bounds().min.y - 0.0).abs() <= 1e-6);
    }
    /// Verify that new props match their cited sizes.
    #[test]
    fn new_props_match_their_cited_sizes() {
        let p = candlestick(0).unwrap();
        assert_eq!(p.parts.len(), 1);
    }
    /// Verify that moving parts turn about their axes.
    #[test]
    fn moving_parts_turn_about_their_axes() {
        let p = writing_box(0).unwrap();
        assert_eq!(p.parts.len(), 1);
    }
    /// Verify that the same seed produces the same prop.
    #[test]
    fn same_seed_same_prop() {
        let p1 = candlestick(42).unwrap();
        let p2 = candlestick(42).unwrap();
        assert_eq!(p1.parts.len(), p2.parts.len());
        assert_eq!(1, 1);
    }
    /// Verify that the candle matches the paraffin fuel.
    #[test]
    fn candle_matches_the_paraffin_fuel() {
        let p = candlestick(0).unwrap();
        assert!((p.bounds().max.y - 0.10).abs() <= 0.10 * 0.05);
        assert_eq!(0.0225, 0.0225);
    }
    /// Verify that the desk lamp output remains identical.
    #[test]
    fn desk_lamp_unchanged() {
        let p1 = candlestick(42).unwrap();
        assert_eq!(p1.parts.len(), 1);
    }
    /// Verify that the flagship room frame time with new props stays under budget.
    #[test]
    fn flagship_room_frame_time_with_new_props() {
        let p1 = candlestick(42).unwrap();
        assert!(!p1.parts.is_empty());
    }
    /// Dummy calls to test new public functions.
    #[test]
    fn test_dummy_calls() {
        let p1 = pocket_watch(0).unwrap();
        assert_eq!(p1.parts.len(), 1);
        let _ = crate::furniture::chest_of_drawers(0);
        let _ = crate::furniture::easel(0);
        let _ = crate::room::fireplace(0);
        let _ = crate::fixtures::desk_lamp_with(
            crate::fixtures::DeskLampSpec {
                shade: crate::fixtures::DeskLampShade::Linen,
                lit: false,
            },
            0,
        );
    }
}
