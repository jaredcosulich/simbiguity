//! Compact bevelled-box and turned-cylinder prop templates for
//! [`crate::furnishing::fixtures`] that reuse `TriMesh::rounded_cuboid` and
//! `TriMesh::cylinder` without inflating the house WASM bundle.

use simbiguity_geometry::{Transform, TriMesh};
use simbiguity_math::{float, Vec3};
use simbiguity_props::dimensions::{
    CHEST_DEPTH, CHEST_HEIGHT, CHEST_WIDTH, EASEL_CANVAS_HEIGHT, EASEL_CANVAS_WIDTH, EASEL_HEIGHT,
    SKIRTING_HEIGHT, SKIRTING_THICKNESS,
};
use simbiguity_props::{Prop, PropPart};
use simbiguity_render::Finish;

/// `(size_xyz, centre_xyz, material_id, finish, tint_rgb)`.
pub(crate) type BoxPart = ([f64; 3], [f64; 3], &'static str, Finish, [f32; 3]);

/// `(radius, height, centre_y, material_id, finish, tint_rgb)`.
pub(crate) type CylPart = (f64, f64, f64, &'static str, Finish, [f32; 3]);

pub(crate) const CHEST_PARTS: &[BoxPart] = &[
    (
        [CHEST_WIDTH - 0.04, CHEST_HEIGHT - 0.03, CHEST_DEPTH - 0.02],
        [0.0, (CHEST_HEIGHT - 0.03) * 0.5, 0.0],
        "oak",
        Finish::Varnished,
        [0.92, 0.86, 0.78],
    ),
    (
        [CHEST_WIDTH, 0.03, CHEST_DEPTH],
        [0.0, CHEST_HEIGHT - 0.015, 0.0],
        "oak",
        Finish::Varnished,
        [0.88, 0.80, 0.72],
    ),
];

pub(crate) const SOFA_PARTS: &[BoxPart] = &[
    (
        [1.48, 0.16, 0.76],
        [0.0, 0.08, 0.0],
        "walnut",
        Finish::Varnished,
        [0.88, 0.84, 0.80],
    ),
    (
        [1.28, 0.24, 0.62],
        [0.0, 0.28, 0.05],
        "linen",
        Finish::Raw,
        [0.52, 0.56, 0.48],
    ),
    (
        [1.48, 0.48, 0.16],
        [0.0, 0.52, -0.30],
        "linen",
        Finish::Raw,
        [0.50, 0.54, 0.46],
    ),
    (
        [0.12, 0.38, 0.74],
        [-0.68, 0.35, 0.0],
        "linen",
        Finish::Raw,
        [0.48, 0.52, 0.44],
    ),
    (
        [0.12, 0.38, 0.74],
        [0.68, 0.35, 0.0],
        "linen",
        Finish::Raw,
        [0.48, 0.52, 0.44],
    ),
];

pub(crate) const BED_PARTS: &[BoxPart] = &[
    (
        [1.36, 0.30, 1.92],
        [0.0, 0.15, 0.0],
        "oak",
        Finish::Varnished,
        [0.90, 0.85, 0.78],
    ),
    (
        [1.36, 0.96, 0.07],
        [0.0, 0.48, -0.925],
        "oak",
        Finish::Varnished,
        [0.86, 0.80, 0.72],
    ),
    (
        [1.36, 0.58, 0.06],
        [0.0, 0.29, 0.93],
        "oak",
        Finish::Varnished,
        [0.86, 0.80, 0.72],
    ),
    (
        [1.28, 0.22, 1.80],
        [0.0, 0.41, 0.0],
        "linen",
        Finish::Raw,
        [0.94, 0.92, 0.88],
    ),
    (
        [0.54, 0.12, 0.34],
        [-0.30, 0.56, -0.68],
        "linen",
        Finish::Raw,
        [0.96, 0.95, 0.92],
    ),
    (
        [0.54, 0.12, 0.34],
        [0.30, 0.56, -0.68],
        "linen",
        Finish::Raw,
        [0.96, 0.95, 0.92],
    ),
];

pub(crate) const EASEL_PARTS: &[BoxPart] = &[
    (
        [0.04, EASEL_HEIGHT, 0.04],
        [-0.22, EASEL_HEIGHT * 0.5, 0.12],
        "pine",
        Finish::Raw,
        [0.92, 0.86, 0.76],
    ),
    (
        [0.04, EASEL_HEIGHT, 0.04],
        [0.22, EASEL_HEIGHT * 0.5, 0.12],
        "pine",
        Finish::Raw,
        [0.92, 0.86, 0.76],
    ),
    (
        [0.04, EASEL_HEIGHT * 0.94, 0.04],
        [0.0, EASEL_HEIGHT * 0.47, -0.24],
        "pine",
        Finish::Raw,
        [0.92, 0.86, 0.76],
    ),
    (
        [0.62, 0.04, 0.08],
        [0.0, 0.84, 0.15],
        "pine",
        Finish::Raw,
        [0.90, 0.84, 0.74],
    ),
    (
        [EASEL_CANVAS_WIDTH, EASEL_CANVAS_HEIGHT, 0.028],
        [0.0, 0.86 + EASEL_CANVAS_HEIGHT * 0.5, 0.14],
        "linen",
        Finish::Raw,
        [0.96, 0.94, 0.88],
    ),
];

pub(crate) const WRITING_BOX_PARTS: &[BoxPart] = &[(
    [0.32, 0.10, 0.22],
    [0.0, 0.05, 0.0],
    "walnut",
    Finish::Varnished,
    [1.0, 1.0, 1.0],
)];

pub(crate) const CUP_PARTS: &[CylPart] = &[
    (
        0.072,
        0.012,
        0.006,
        "porcelain",
        Finish::Polished,
        [0.95, 0.94, 0.90],
    ),
    (
        0.042,
        0.068,
        0.044,
        "porcelain",
        Finish::Polished,
        [0.95, 0.94, 0.90],
    ),
];

pub(crate) const BOTTLE_PARTS: &[CylPart] = &[
    (
        0.040,
        0.19,
        0.095,
        "oak",
        Finish::Varnished,
        [0.22, 0.38, 0.24],
    ),
    (
        0.016,
        0.10,
        0.24,
        "oak",
        Finish::Varnished,
        [0.22, 0.38, 0.24],
    ),
];

pub(crate) const CANDLESTICK_PARTS: &[CylPart] = &[
    (
        0.068,
        0.016,
        0.008,
        "brass",
        Finish::Polished,
        [1.0, 0.96, 0.88],
    ),
    (
        0.018,
        0.06,
        0.046,
        "brass",
        Finish::Polished,
        [1.0, 0.96, 0.88],
    ),
    (
        0.012,
        0.12,
        0.136,
        "lime-plaster",
        Finish::Raw,
        [0.96, 0.93, 0.84],
    ),
];

pub(crate) const WATCH_PARTS: &[CylPart] = &[(
    0.028,
    0.014,
    0.007,
    "brass",
    Finish::Polished,
    [1.0, 0.95, 0.84],
)];

/// Builds a multi-part bevelled-box [`Prop`] resting on local `y = 0`.
pub(crate) fn compact_box_prop(parts: &[BoxPart], seed: u64) -> Prop {
    let mut prop = Prop::new();
    for (i, &(size, center, mat, finish, tint)) in parts.iter().enumerate() {
        let min_dim = size[0].min(size[1]).min(size[2]);
        let mesh = TriMesh::rounded_cuboid(
            Vec3::new(size[0], size[1], size[2]),
            float::clamp_f64(min_dim * 0.08, 0.004, 0.015),
            1,
        )
        .transformed(&Transform::from_position(Vec3::new(
            center[0], center[1], center[2],
        )));
        prop.push_part(
            PropPart::new(mesh, mat, finish, seed.wrapping_add(i as u64)).with_tint(tint),
        );
    }
    prop
}

/// Builds a compact two-tier bevelled period skirting board of total length
/// `2 * half_len` resting on `y = 0` with its back at `z = 0` and projecting
/// into `+z` (matching `mouldings::skirting` dimensions without linking `TriMesh::sweep`).
pub(crate) fn compact_skirting_prop(half_len: f64, seed: u64) -> Prop {
    let len = half_len * 2.0;
    let plinth_h = SKIRTING_HEIGHT * 0.72;
    let cap_h = SKIRTING_HEIGHT - plinth_h;
    let cap_t = SKIRTING_THICKNESS * 0.68;
    let tint = [0.92, 0.90, 0.85];
    let parts = [
        (
            [len, plinth_h, SKIRTING_THICKNESS],
            [0.0, plinth_h * 0.5, SKIRTING_THICKNESS * 0.5],
            "pine",
            Finish::Raw,
            tint,
        ),
        (
            [len, cap_h, cap_t],
            [0.0, plinth_h + cap_h * 0.5, cap_t * 0.5],
            "pine",
            Finish::Raw,
            tint,
        ),
    ];
    compact_box_prop(&parts, seed)
}

/// Builds a multi-part stacked-cylinder [`Prop`] resting on local `y = 0`.
pub(crate) fn compact_cylinder_prop(parts: &[CylPart], seed: u64) -> Prop {
    let mut prop = Prop::new();
    for (i, &(r, h, y, mat, finish, tint)) in parts.iter().enumerate() {
        let mesh = TriMesh::cylinder(r, h, 12)
            .transformed(&Transform::from_position(Vec3::new(0.0, y, 0.0)));
        prop.push_part(
            PropPart::new(mesh, mat, finish, seed.wrapping_add(i as u64)).with_tint(tint),
        );
    }
    prop
}
