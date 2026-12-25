//! Panelled standard-size door assembly (`2.04 × 0.82 m` BS 4787 default) with
//! jambs, swept architrave, four-panel solid oak leaf and turned brass knobs.

use simbiguity_geometry::{Transform, TriMesh};
use simbiguity_materials::Finish;
use simbiguity_math::{Quat, Vec3};

use crate::dimensions::{
    DOOR_FRAME_DEPTH, DOOR_FRAME_THICKNESS, STANDARD_DOOR_HEIGHT, STANDARD_DOOR_THICKNESS,
    STANDARD_DOOR_WIDTH,
};
use crate::mouldings;
use crate::{
    append_bevel_box, append_bevel_boxes_f32, append_transformed, check_positive, ConvexPart,
    Imperfection, Prop, PropError,
};

/// Specification for a panelled door assembly (frame, leaf, architrave and
/// brass handle). Defaults to BS 4787 internal door dimensions (`2.04 × 0.82 m`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DoorSpec {
    /// Door leaf width, metres (default [`STANDARD_DOOR_WIDTH`] = 0.82 m).
    pub leaf_width: f64,
    /// Door leaf height, metres (default [`STANDARD_DOOR_HEIGHT`] = 2.04 m).
    pub leaf_height: f64,
    /// Door leaf thickness, metres (default [`STANDARD_DOOR_THICKNESS`] = 0.044 m).
    pub leaf_thickness: f64,
    /// Wall thickness / jamb depth, metres.
    pub frame_depth: f64,
    /// Opening angle in radians (`0.0` = closed, positive swings toward `+Z`).
    pub open_angle: f64,
}

impl Default for DoorSpec {
    fn default() -> DoorSpec {
        DoorSpec {
            leaf_width: STANDARD_DOOR_WIDTH,
            leaf_height: STANDARD_DOOR_HEIGHT,
            leaf_thickness: STANDARD_DOOR_THICKNESS,
            frame_depth: DOOR_FRAME_DEPTH,
            open_angle: 0.0,
        }
    }
}

/// Builds a panelled oak/walnut door resting on `y = 0`, centred in X and
/// spanning `z ∈ [-frame_depth/2, +frame_depth/2]`, with interior face toward `+Z`.
pub fn door(spec: DoorSpec, seed: u64) -> Result<Prop, PropError> {
    check_positive(spec.leaf_width, "door leaf width")?;
    check_positive(spec.leaf_height, "door leaf height")?;
    check_positive(spec.leaf_thickness, "door leaf thickness")?;
    check_positive(spec.frame_depth, "door frame depth")?;

    let imp = Imperfection::from_seed(seed, 0.0, 0.0, 0.0);
    let (w, h, t, fd) = (
        spec.leaf_width,
        spec.leaf_height,
        spec.leaf_thickness,
        spec.frame_depth,
    );
    let ft = DOOR_FRAME_THICKNESS;

    let frame = build_door_frame(w, h, fd, ft);
    let arch_z = fd * 0.5;
    let arch_x = w * 0.5 + ft * 0.4;
    let arch_y = h + ft * 0.4;
    let arch_path = [
        Vec3::new(-arch_x, 0.0, arch_z),
        Vec3::new(-arch_x, arch_y, arch_z),
        Vec3::new(arch_x, arch_y, arch_z),
        Vec3::new(arch_x, 0.0, arch_z),
    ];
    let arch = mouldings::architrave(&arch_path, "pine", imp.wear_seed.wrapping_add(2))?;

    let hinge_tf = door_hinge_transform(w, spec.open_angle);
    let leaf = build_door_leaf(w, h, t).transformed(&hinge_tf);
    let brass = build_door_hardware(w, h, t).transformed(&hinge_tf);

    let mut prop = Prop::new();
    prop.push_mesh_tinted(
        frame,
        "pine",
        Finish::Raw,
        imp.wear_seed,
        [0.92, 0.90, 0.85],
    );
    for mut p in arch.parts {
        p.tint = [0.92, 0.90, 0.85];
        prop.push_part(p);
    }
    prop.push_mesh(
        leaf,
        "oak",
        Finish::Varnished,
        imp.wear_seed.wrapping_add(3),
    );
    prop.push_mesh(
        brass,
        "brass",
        Finish::Polished,
        imp.wear_seed.wrapping_add(5),
    );

    prop.push_collider(ConvexPart::from_centre_size(
        Vec3::new(-(w * 0.5 + ft * 0.5), (h + ft) * 0.5, 0.0),
        Vec3::new(ft, h + ft, fd),
    ));
    prop.push_collider(ConvexPart::from_centre_size(
        Vec3::new(w * 0.5 + ft * 0.5, (h + ft) * 0.5, 0.0),
        Vec3::new(ft, h + ft, fd),
    ));
    prop.push_collider(
        ConvexPart::from_centre_size(Vec3::new(0.0, h * 0.5, 0.0), Vec3::new(w, h, t))
            .transformed(&hinge_tf),
    );
    Ok(prop)
}

fn build_door_frame(w: f64, h: f64, fd: f64, ft: f64) -> TriMesh {
    let mut frame = TriMesh::default();
    let (wf, hf, fdf, ftf) = (w as f32, h as f32, fd as f32, ft as f32);
    let sx = wf * 0.5 + ftf * 0.5;
    append_bevel_boxes_f32(
        &mut frame,
        &[
            ([-sx, (hf + ftf) * 0.5, 0.0], [ftf, hf + ftf, fdf]),
            ([sx, (hf + ftf) * 0.5, 0.0], [ftf, hf + ftf, fdf]),
            ([0.0, hf + ftf * 0.5, 0.0], [wf + 2.0 * ftf, ftf, fdf]),
        ],
        0.003,
        2,
    );
    frame
}

fn build_door_leaf(w: f64, h: f64, t: f64) -> TriMesh {
    let mut leaf = TriMesh::default();
    let stile_w = 0.11;
    let top_rail = 0.11;
    let mid_rail = 0.16;
    let bot_rail = 0.18;
    let inner_w = (w - 2.0 * stile_w).max(0.2);
    let sx = w * 0.5 - stile_w * 0.5;
    let lock_y = 0.96_f64.min(h * 0.48);

    // Outer stiles & top rail stay in f64 so BS 4787 leaf bounds stay exact (2.04 × 0.82 m).
    for sign in [-1.0_f64, 1.0] {
        append_bevel_box(
            &mut leaf,
            Vec3::new(sign * sx, h * 0.5, 0.0),
            Vec3::new(stile_w, h, t),
            0.003,
            2,
        );
    }
    append_bevel_box(
        &mut leaf,
        Vec3::new(0.0, h - top_rail * 0.5, 0.0),
        Vec3::new(inner_w + 0.004, top_rail, t),
        0.003,
        2,
    );
    let (wf, hf, tf, iw) = (w as f32, h as f32, t as f32, inner_w as f32);
    append_bevel_boxes_f32(
        &mut leaf,
        &[
            ([0.0, hf * 0.5, 0.0], [wf - 0.01, hf - 0.01, tf * 0.45]),
            (
                [0.0, (bot_rail * 0.5) as f32, 0.0],
                [iw + 0.004, bot_rail as f32, tf],
            ),
            ([0.0, lock_y as f32, 0.0], [iw + 0.004, mid_rail as f32, tf]),
            ([0.0, hf * 0.5, 0.0], [0.075, hf - 0.02, tf * 0.92]),
        ],
        0.003,
        2,
    );
    leaf
}

fn build_door_hardware(w: f64, h: f64, t: f64) -> TriMesh {
    let mut brass = TriMesh::default();
    let handle_x = w * 0.5 - 0.068;
    let handle_y = 1.0_f64.min(h * 0.5);
    const KNOB_PROFILE: &[[f32; 2]] = &[
        [0.0, 0.0],
        [0.028, 0.0],
        [0.026, 0.008],
        [0.011, 0.012],
        [0.011, 0.036],
        [0.027, 0.048],
        [0.026, 0.062],
        [0.0, 0.066],
    ];
    let knob = crate::lathe_f32(KNOB_PROFILE, 14);
    for sign in [1.0_f64, -1.0_f64] {
        append_transformed(
            &mut brass,
            &knob,
            &Transform {
                position: Vec3::new(handle_x, handle_y, sign * (t * 0.5 - 0.002)),
                rotation: Quat::from_axis_angle(Vec3::X, sign * core::f64::consts::FRAC_PI_2),
                ..Transform::IDENTITY
            },
        );
    }
    brass
}

fn door_hinge_transform(w: f64, open_angle: f64) -> Transform {
    if open_angle.abs() > 1e-6 {
        let hinge = Vec3::new(-w * 0.5, 0.0, 0.0);
        let rot = Quat::from_axis_angle(Vec3::Y, open_angle);
        Transform {
            position: hinge - rot.rotate(hinge),
            rotation: rot,
            ..Transform::IDENTITY
        }
    } else {
        Transform::IDENTITY
    }
}
