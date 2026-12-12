//! Adjustable period studio A-frame easel with a stretched primed-linen canvas.

use simbiguity_core::Rng;
use simbiguity_geometry::{Transform, TriMesh};
use simbiguity_materials::Finish;
use simbiguity_math::{float, Quat, Vec3};

use crate::dimensions::{
    EASEL_CANVAS_HEIGHT, EASEL_CANVAS_WIDTH, EASEL_DEPTH, EASEL_HEIGHT, EASEL_WIDTH,
};
use crate::{bevel_box, check_positive, ConvexPart, Imperfection, Prop, PropError, PropPart};

/// Specification for a Winsor & Newton style studio A-frame easel with an
/// adjustable canvas ledge and stretched primed-linen canvas.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct EaselSpec {
    /// Height of the adjustable canvas ledge above `y = 0`, metres (`0.45..=1.10`).
    pub ledge_height: f64,
    /// Width of the stretched canvas resting on the ledge, metres.
    pub canvas_width: f64,
    /// Height of the stretched canvas resting on the ledge, metres.
    pub canvas_height: f64,
}

impl Default for EaselSpec {
    fn default() -> EaselSpec {
        EaselSpec {
            ledge_height: 0.78,
            canvas_width: EASEL_CANVAS_WIDTH,
            canvas_height: EASEL_CANVAS_HEIGHT,
        }
    }
}

/// Builds a default studio easel (`0.65 × 0.70 × 1.80 m`, `winsor-newton-1914`)
/// resting on `y = 0` with a stretched primed-linen portrait canvas (front faces `+Z`).
pub fn easel(seed: u64) -> Result<Prop, PropError> {
    easel_with(EaselSpec::default(), seed)
}

/// Builds an adjustable studio easel from `spec` resting on `y = 0` with an oak
/// A-frame, hinged rear prop leg, adjustable canvas ledge, sliding top clamp,
/// brass hardware, pine stretcher frame and stretched `"primed-canvas"`.
pub fn easel_with(spec: EaselSpec, seed: u64) -> Result<Prop, PropError> {
    check_positive(spec.ledge_height, "easel ledge height")?;
    check_positive(spec.canvas_width, "easel canvas width")?;
    check_positive(spec.canvas_height, "easel canvas height")?;
    if !(0.40..=1.15).contains(&spec.ledge_height) {
        return Err(PropError::InvalidDimension(
            "easel ledge height must be in 0.40..=1.15 m",
        ));
    }
    if spec.canvas_width < 0.18
        || spec.canvas_width > 0.90
        || spec.canvas_height < 0.20
        || spec.canvas_height > 1.05
    {
        return Err(PropError::InvalidDimension(
            "easel canvas size outside studio range",
        ));
    }

    let imp = Imperfection::from_seed(seed, 0.0, 0.0, 0.0);
    let mut rng = Rng::with_stream(seed, 67);
    let sym = |r: &mut Rng| r.next_f64() * 2.0 - 1.0;
    let grain_shift = (sym(&mut rng) * 0.04) as f32;
    let canvas_shift = (sym(&mut rng) * 0.03) as f32;
    let screw_swell = 1.0 + sym(&mut rng) * 0.06;
    let brace_shift = sym(&mut rng) * 0.008;

    let w = EASEL_WIDTH;
    let d = EASEL_DEPTH;
    let h = EASEL_HEIGHT;
    let foot_h = 0.024;
    let foot_w = 0.046;
    let foot_d = 0.046;
    let leg_w = 0.038;
    let leg_t = 0.028;

    let front_z0 = d * 0.5 - foot_d * 0.5;
    let rear_z0 = -d * 0.5 + foot_d * 0.5;
    let top_z = -0.045;
    let front_x0 = w * 0.5 - foot_w * 0.5;
    let top_x = 0.075;

    // Front-frame tilt angle backward from +Y toward -Z.
    let frame_dy = h - foot_h - 0.020;
    let frame_dz = top_z - front_z0; // negative
    let tilt_rad = float::atan2(-frame_dz, frame_dy);
    let tilt_rot = Quat::from_axis_angle(Vec3::X, -tilt_rad);

    // Helper: z on the front frame centreline at vertical height y.
    let frame_z_at = |y: f64| front_z0 + ((y - foot_h) / frame_dy) * frame_dz;
    // Helper: half-width between front legs at height y.
    let frame_x_at = |y: f64| front_x0 + ((y - foot_h) / frame_dy) * (top_x - front_x0);

    let mut oak = TriMesh::default();
    // Three level floor-contact foot blocks resting strictly at y = 0.
    for p in [
        Vec3::new(-front_x0, foot_h * 0.5, front_z0),
        Vec3::new(front_x0, foot_h * 0.5, front_z0),
        Vec3::new(0.0, foot_h * 0.5, rear_z0),
    ] {
        oak.append(&bevel_box(p, Vec3::new(foot_w, foot_h, foot_d), 0.003, 2));
    }

    // Two splayed front A-frame legs from the front foot blocks to the top crown.
    for sign in [-1.0_f64, 1.0_f64] {
        let p0 = Vec3::new(sign * front_x0, foot_h, front_z0);
        let p1 = Vec3::new(sign * top_x, h - 0.020, top_z);
        oak.append(&beam_between(p0, p1, leg_w, leg_t));
    }

    // Top crown block capping the easel at exact EASEL_HEIGHT (1.80 m).
    let crown_h = 0.036;
    oak.append(&bevel_box(
        Vec3::new(0.0, h - crown_h * 0.5, top_z),
        Vec3::new(top_x * 2.0 + 0.048, crown_h, 0.048),
        0.004,
        2,
    ));

    // Central notched vertical mast from lower rail up to the crown.
    let mast_y0 = 0.34 + brace_shift;
    let mast_p0 = Vec3::new(0.0, mast_y0, frame_z_at(mast_y0));
    let mast_p1 = Vec3::new(0.0, h - 0.025, top_z);
    oak.append(&beam_between(mast_p0, mast_p1, 0.042, 0.024));

    // Lower and upper horizontal cross-braces spanning between the front legs.
    for (by, bh) in [(mast_y0, 0.048), (1.42 + brace_shift, 0.038)] {
        let bw = frame_x_at(by) * 2.0 + 0.016;
        let brace =
            bevel_box(Vec3::ZERO, Vec3::new(bw, bh, 0.026), 0.003, 2).transformed(&Transform {
                position: Vec3::new(0.0, by, frame_z_at(by)),
                rotation: tilt_rot,
                ..Transform::IDENTITY
            });
        oak.append(&brace);
    }

    // Hinged rear prop leg from top crown hinge down to rear foot pad.
    let rear_top = Vec3::new(0.0, h - 0.085, top_z - 0.022);
    let rear_bot = Vec3::new(0.0, foot_h, rear_z0);
    oak.append(&beam_between(rear_bot, rear_top, 0.038, 0.028));

    // Folding stay bar tying the lower front cross-brace to the rear leg.
    let stay_y = 0.48 + brace_shift;
    let stay_front = Vec3::new(0.0, stay_y, frame_z_at(stay_y) - 0.010);
    let rear_t = (stay_y - foot_h) / (rear_top.y - foot_h);
    let stay_rear = rear_bot + (rear_top - rear_bot) * rear_t;
    oak.append(&beam_between(stay_front, stay_rear, 0.022, 0.016));

    // Adjustable canvas ledge (tray with front retaining lip) at spec.ledge_height.
    let ledge_y = spec.ledge_height;
    let ledge_z = frame_z_at(ledge_y);
    let ledge_w = simbiguity_math::clamp_f64(spec.canvas_width + 0.10, 0.46, w - 0.02);
    let ledge_d = 0.068;
    let ledge_tf = Transform {
        position: Vec3::new(0.0, ledge_y, ledge_z),
        rotation: tilt_rot,
        ..Transform::IDENTITY
    };
    let mut ledge_local = bevel_box(
        Vec3::new(0.0, 0.0, ledge_d * 0.5 + 0.010),
        Vec3::new(ledge_w, 0.022, ledge_d),
        0.003,
        2,
    );
    // Front lip keeping canvas & brushes on the tray.
    ledge_local.append(&bevel_box(
        Vec3::new(0.0, 0.016, ledge_d + 0.005),
        Vec3::new(ledge_w, 0.026, 0.014),
        0.002,
        2,
    ));
    // Rear clamp carriage block embracing the central mast.
    ledge_local.append(&bevel_box(
        Vec3::new(0.0, -0.018, -0.004),
        Vec3::new(0.084, 0.064, 0.044),
        0.003,
        2,
    ));
    oak.append(&ledge_local.transformed(&ledge_tf));

    // Sliding top canvas clamp holding the upper edge of the stretched canvas.
    let canvas_d = 0.022;
    let canvas_local_y = 0.011 + spec.canvas_height * 0.5;
    let canvas_local_z = 0.014 + canvas_d * 0.5 + 0.004;
    let clamp_local_y = 0.011 + spec.canvas_height + 0.018;
    let clamp_mesh = bevel_box(
        Vec3::new(0.0, clamp_local_y, 0.016),
        Vec3::new(0.072, 0.036, 0.056),
        0.003,
        2,
    )
    .transformed(&ledge_tf);
    oak.append(&clamp_mesh);

    // Brass hardware: rear hinge bracket, ledge carriage thumb-screw, top clamp thumb-screw.
    let mut brass = TriMesh::default();
    brass.append(&bevel_box(
        Vec3::new(0.0, h - 0.070, top_z - 0.022),
        Vec3::new(0.056, 0.044, 0.014),
        0.002,
        2,
    ));
    let thumb_screw = TriMesh::lathe(
        &[
            [0.0, 0.0],
            [0.005, 0.0],
            [0.005, 0.016],
            [0.014 * screw_swell, 0.020],
            [0.013 * screw_swell, 0.027],
            [0.0, 0.029],
        ],
        10,
    );
    for (ly, lz, dir) in [
        (-0.018, -0.026, -core::f64::consts::FRAC_PI_2),
        (clamp_local_y, -0.012, -core::f64::consts::FRAC_PI_2),
    ] {
        let local_tf = Transform {
            position: Vec3::new(0.0, ly, lz),
            rotation: Quat::from_axis_angle(Vec3::X, dir),
            ..Transform::IDENTITY
        };
        brass.append(&thumb_screw.transformed(&local_tf).transformed(&ledge_tf));
    }

    // Stretched canvas on pine stretcher bars resting on the adjustable ledge.
    let cw = spec.canvas_width;
    let ch = spec.canvas_height;
    let bar_w = 0.034;
    let mut stretcher = TriMesh::default();
    let sz = canvas_local_z - 0.003;
    for (p, s) in [
        (
            Vec3::new(0.0, canvas_local_y + ch * 0.5 - bar_w * 0.5, sz),
            Vec3::new(cw - 0.004, bar_w, canvas_d - 0.004),
        ),
        (
            Vec3::new(0.0, canvas_local_y - ch * 0.5 + bar_w * 0.5, sz),
            Vec3::new(cw - 0.004, bar_w, canvas_d - 0.004),
        ),
        (
            Vec3::new(-(cw * 0.5 - bar_w * 0.5), canvas_local_y, sz),
            Vec3::new(bar_w, ch - 2.0 * bar_w, canvas_d - 0.004),
        ),
        (
            Vec3::new(cw * 0.5 - bar_w * 0.5, canvas_local_y, sz),
            Vec3::new(bar_w, ch - 2.0 * bar_w, canvas_d - 0.004),
        ),
    ] {
        stretcher.append(&bevel_box(p, s, 0.002, 1));
    }
    let stretcher = stretcher.transformed(&ledge_tf);

    let canvas = bevel_box(
        Vec3::new(0.0, canvas_local_y, canvas_local_z + 0.001),
        Vec3::new(cw, ch, canvas_d),
        0.0025,
        2,
    )
    .transformed(&ledge_tf);

    let mut prop = Prop::new();
    prop.push_part(
        PropPart::new(oak, "oak", Finish::Varnished, imp.wear_seed).with_tint([
            1.0 + grain_shift,
            1.0 + grain_shift * 0.7,
            1.0 - grain_shift * 0.3,
        ]),
    );
    prop.push_part(PropPart::new(
        brass,
        "brass",
        Finish::Polished,
        imp.wear_seed.wrapping_add(1),
    ));
    prop.push_part(PropPart::new(
        stretcher,
        "pine",
        Finish::Raw,
        imp.wear_seed.wrapping_add(2),
    ));
    prop.push_part(
        PropPart::new(
            canvas,
            "primed-canvas",
            Finish::Raw,
            imp.wear_seed.wrapping_add(3),
        )
        .with_tint([
            0.96 + canvas_shift,
            0.94 + canvas_shift * 0.8,
            0.89 - canvas_shift * 0.5,
        ]),
    );

    // Separate convex colliders for front frame, rear leg, ledge and canvas.
    prop.push_collider(ConvexPart {
        centre: Vec3::new(0.0, h * 0.5, (front_z0 + top_z) * 0.5),
        half_extents: Vec3::new(w * 0.5, h * 0.5, 0.035),
        rotation: tilt_rot,
    });
    let rear_mid = (rear_bot + rear_top) * 0.5;
    let rear_vec = rear_top - rear_bot;
    let rear_len = rear_vec.length();
    let rear_tilt = float::atan2(rear_vec.z, rear_vec.y);
    prop.push_collider(ConvexPart {
        centre: rear_mid,
        half_extents: Vec3::new(0.03, rear_len * 0.5, 0.025),
        rotation: Quat::from_axis_angle(Vec3::X, rear_tilt),
    });
    prop.push_collider(
        ConvexPart::from_centre_size(
            Vec3::new(0.0, 0.006, ledge_d * 0.5 + 0.010),
            Vec3::new(ledge_w, 0.044, ledge_d),
        )
        .transformed(&ledge_tf),
    );
    prop.push_collider(
        ConvexPart::from_centre_size(
            Vec3::new(0.0, canvas_local_y, canvas_local_z),
            Vec3::new(cw, ch, canvas_d),
        )
        .transformed(&ledge_tf),
    );

    Ok(prop)
}

/// Builds a bevelled timber beam spanning from `p0` to `p1` with cross-section `(width, depth)`.
fn beam_between(p0: Vec3, p1: Vec3, width: f64, depth: f64) -> TriMesh {
    let d = p1 - p0;
    let len = d.length();
    if len <= 1e-6 {
        return TriMesh::default();
    }
    let dir = d / len;
    let axis = Vec3::Y.cross(dir);
    let rot = if axis.length() > 1e-9 {
        let angle = float::acos(Vec3::Y.dot(dir).clamp(-1.0, 1.0));
        Quat::from_axis_angle(axis.normalize().unwrap_or(Vec3::X), angle)
    } else if dir.y < 0.0 {
        Quat::from_axis_angle(Vec3::X, core::f64::consts::PI)
    } else {
        Quat::IDENTITY
    };
    bevel_box(Vec3::ZERO, Vec3::new(width, len, depth), 0.003, 2).transformed(&Transform {
        position: (p0 + p1) * 0.5,
        rotation: rot,
        ..Transform::IDENTITY
    })
}
