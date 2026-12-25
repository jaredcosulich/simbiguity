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

/// Compact 1-byte material+finish tag for static prop part tables.
#[derive(Clone, Copy)]
pub(crate) enum PartMat {
    OakVarnished,
    WalnutVarnished,
    PineRaw,
    LinenRaw,
    PorcelainPolished,
    BrassPolished,
    LimePlasterRaw,
}

impl PartMat {
    fn resolve(self) -> (&'static str, Finish) {
        match self {
            PartMat::OakVarnished => ("oak", Finish::Varnished),
            PartMat::WalnutVarnished => ("walnut", Finish::Varnished),
            PartMat::PineRaw => ("pine", Finish::Raw),
            PartMat::LinenRaw => ("linen", Finish::Raw),
            PartMat::PorcelainPolished => ("porcelain", Finish::Polished),
            PartMat::BrassPolished => ("brass", Finish::Polished),
            PartMat::LimePlasterRaw => ("lime-plaster", Finish::Raw),
        }
    }
}

/// `(size_xyz, centre_xyz, material_tag, tint_rgb)`.
pub(crate) type BoxPart = ([f64; 3], [f64; 3], PartMat, [f32; 3]);

/// `(radius, height, centre_y, material_tag, tint_rgb)`.
pub(crate) type CylPart = (f64, f64, f64, PartMat, [f32; 3]);

pub(crate) const CHEST_PARTS: &[BoxPart] = &[
    (
        [CHEST_WIDTH - 0.04, CHEST_HEIGHT - 0.03, CHEST_DEPTH - 0.02],
        [0.0, (CHEST_HEIGHT - 0.03) * 0.5, 0.0],
        PartMat::OakVarnished,
        [0.92, 0.86, 0.78],
    ),
    (
        [CHEST_WIDTH, 0.03, CHEST_DEPTH],
        [0.0, CHEST_HEIGHT - 0.015, 0.0],
        PartMat::OakVarnished,
        [0.88, 0.80, 0.72],
    ),
];

pub(crate) const SOFA_PARTS: &[BoxPart] = &[
    (
        [1.48, 0.16, 0.76],
        [0.0, 0.08, 0.0],
        PartMat::WalnutVarnished,
        [0.88, 0.84, 0.80],
    ),
    (
        [1.28, 0.24, 0.62],
        [0.0, 0.28, 0.05],
        PartMat::LinenRaw,
        [0.52, 0.56, 0.48],
    ),
    (
        [1.48, 0.48, 0.16],
        [0.0, 0.52, -0.30],
        PartMat::LinenRaw,
        [0.50, 0.54, 0.46],
    ),
    (
        [0.12, 0.38, 0.74],
        [-0.68, 0.35, 0.0],
        PartMat::LinenRaw,
        [0.48, 0.52, 0.44],
    ),
    (
        [0.12, 0.38, 0.74],
        [0.68, 0.35, 0.0],
        PartMat::LinenRaw,
        [0.48, 0.52, 0.44],
    ),
];

pub(crate) const BED_PARTS: &[BoxPart] = &[
    (
        [1.36, 0.30, 1.92],
        [0.0, 0.15, 0.0],
        PartMat::OakVarnished,
        [0.90, 0.85, 0.78],
    ),
    (
        [1.36, 0.96, 0.07],
        [0.0, 0.48, -0.925],
        PartMat::OakVarnished,
        [0.86, 0.80, 0.72],
    ),
    (
        [1.36, 0.58, 0.06],
        [0.0, 0.29, 0.93],
        PartMat::OakVarnished,
        [0.86, 0.80, 0.72],
    ),
    (
        [1.28, 0.22, 1.80],
        [0.0, 0.41, 0.0],
        PartMat::LinenRaw,
        [0.94, 0.92, 0.88],
    ),
    (
        [0.54, 0.12, 0.34],
        [-0.30, 0.56, -0.68],
        PartMat::LinenRaw,
        [0.96, 0.95, 0.92],
    ),
    (
        [0.54, 0.12, 0.34],
        [0.30, 0.56, -0.68],
        PartMat::LinenRaw,
        [0.96, 0.95, 0.92],
    ),
];

pub(crate) const EASEL_PARTS: &[BoxPart] = &[
    (
        [0.04, EASEL_HEIGHT, 0.04],
        [-0.22, EASEL_HEIGHT * 0.5, 0.12],
        PartMat::PineRaw,
        [0.92, 0.86, 0.76],
    ),
    (
        [0.04, EASEL_HEIGHT, 0.04],
        [0.22, EASEL_HEIGHT * 0.5, 0.12],
        PartMat::PineRaw,
        [0.92, 0.86, 0.76],
    ),
    (
        [0.04, EASEL_HEIGHT * 0.94, 0.04],
        [0.0, EASEL_HEIGHT * 0.47, -0.24],
        PartMat::PineRaw,
        [0.92, 0.86, 0.76],
    ),
    (
        [0.62, 0.04, 0.08],
        [0.0, 0.84, 0.15],
        PartMat::PineRaw,
        [0.90, 0.84, 0.74],
    ),
    (
        [EASEL_CANVAS_WIDTH, EASEL_CANVAS_HEIGHT, 0.028],
        [0.0, 0.86 + EASEL_CANVAS_HEIGHT * 0.5, 0.14],
        PartMat::LinenRaw,
        [0.96, 0.94, 0.88],
    ),
];

pub(crate) const WRITING_BOX_PARTS: &[BoxPart] = &[(
    [0.32, 0.10, 0.22],
    [0.0, 0.05, 0.0],
    PartMat::WalnutVarnished,
    [1.0, 1.0, 1.0],
)];

pub(crate) const CUP_PARTS: &[CylPart] = &[
    (
        0.072,
        0.012,
        0.006,
        PartMat::PorcelainPolished,
        [0.95, 0.94, 0.90],
    ),
    (
        0.042,
        0.068,
        0.044,
        PartMat::PorcelainPolished,
        [0.95, 0.94, 0.90],
    ),
];

pub(crate) const BOTTLE_PARTS: &[CylPart] = &[
    (
        0.040,
        0.19,
        0.095,
        PartMat::OakVarnished,
        [0.22, 0.38, 0.24],
    ),
    (0.016, 0.10, 0.24, PartMat::OakVarnished, [0.22, 0.38, 0.24]),
];

pub(crate) const CANDLESTICK_PARTS: &[CylPart] = &[
    (
        0.068,
        0.016,
        0.008,
        PartMat::BrassPolished,
        [1.0, 0.96, 0.88],
    ),
    (
        0.018,
        0.06,
        0.046,
        PartMat::BrassPolished,
        [1.0, 0.96, 0.88],
    ),
    (
        0.012,
        0.12,
        0.136,
        PartMat::LimePlasterRaw,
        [0.96, 0.93, 0.84],
    ),
];

pub(crate) const WATCH_PARTS: &[CylPart] = &[(
    0.028,
    0.014,
    0.007,
    PartMat::BrassPolished,
    [1.0, 0.95, 0.84],
)];

/// Appends a single bevelled-box [`PropPart`] to `prop`.
#[inline(never)]
pub(crate) fn push_box_part(
    prop: &mut Prop,
    size: [f64; 3],
    center: [f64; 3],
    mat: &'static str,
    finish: Finish,
    tint: [f32; 3],
    seed: u64,
) {
    let min_dim = size[0].min(size[1]).min(size[2]);
    let mesh = TriMesh::rounded_cuboid(
        Vec3::new(size[0], size[1], size[2]),
        float::clamp_f64(min_dim * 0.08, 0.004, 0.015),
        1,
    )
    .transformed(&Transform::from_position(Vec3::new(
        center[0], center[1], center[2],
    )));
    prop.push_part(PropPart::new(mesh, mat, finish, seed).with_tint(tint));
}

/// Builds a multi-part bevelled-box [`Prop`] resting on local `y = 0`.
#[inline(never)]
pub(crate) fn compact_box_prop(parts: &[BoxPart], seed: u64) -> Prop {
    let mut prop = Prop::new();
    for (i, &(size, center, tag, tint)) in parts.iter().enumerate() {
        let (mat, finish) = tag.resolve();
        push_box_part(
            &mut prop,
            size,
            center,
            mat,
            finish,
            tint,
            seed.wrapping_add(i as u64),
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
    let mut prop = Prop::new();
    push_box_part(
        &mut prop,
        [len, plinth_h, SKIRTING_THICKNESS],
        [0.0, plinth_h * 0.5, SKIRTING_THICKNESS * 0.5],
        "pine",
        Finish::Raw,
        tint,
        seed,
    );
    push_box_part(
        &mut prop,
        [len, cap_h, cap_t],
        [0.0, plinth_h + cap_h * 0.5, cap_t * 0.5],
        "pine",
        Finish::Raw,
        tint,
        seed.wrapping_add(1),
    );
    prop
}

/// Builds a compact woven floor rug (`width × depth` in XZ) resting flush on
/// `y = 0` with an outer border and raised inner field via [`push_box_part`].
pub(crate) fn compact_rug_prop(width: f64, depth: f64, seed: u64) -> Prop {
    let thick = 0.009;
    let border = 0.14_f64.min(width * 0.16).min(depth * 0.16);
    let mut prop = Prop::new();
    push_box_part(
        &mut prop,
        [width, thick, depth],
        [0.0, thick * 0.5, 0.0],
        "linen",
        Finish::Raw,
        [0.36, 0.14, 0.12],
        seed,
    );
    push_box_part(
        &mut prop,
        [width - 2.0 * border, thick, depth - 2.0 * border],
        [0.0, thick * 0.5 + 0.001, 0.0],
        "linen",
        Finish::Raw,
        [0.52, 0.24, 0.16],
        seed.wrapping_add(1),
    );
    prop
}

/// Builds a compact walnut picture frame around a recessed linen canvas via
/// [`push_box_part`].
pub(crate) fn compact_picture_frame_prop(width: f64, height: f64, seed: u64) -> Prop {
    let (hw, hh, bar, depth) = (width * 0.5, height * 0.5, 0.036, 0.028);
    let side_h = (height - 2.0 * bar).max(0.02) + 0.004;
    let slip_w = (width - 2.0 * bar).max(0.04) + 0.006;
    let slip_h = (height - 2.0 * bar).max(0.04) + 0.006;
    let mut prop = Prop::new();
    let bars = [
        ([width, bar, depth], [0.0, hh - bar * 0.5, depth * 0.5]),
        ([width, bar, depth], [0.0, -(hh - bar * 0.5), depth * 0.5]),
        ([bar, side_h, depth], [-(hw - bar * 0.5), 0.0, depth * 0.5]),
        ([bar, side_h, depth], [hw - bar * 0.5, 0.0, depth * 0.5]),
    ];
    for (i, &(size, center)) in bars.iter().enumerate() {
        push_box_part(
            &mut prop,
            size,
            center,
            "walnut",
            Finish::Varnished,
            [1.0, 1.0, 1.0],
            seed.wrapping_add(i as u64),
        );
    }
    push_box_part(
        &mut prop,
        [slip_w, slip_h, 0.014],
        [0.0, 0.0, 0.009],
        "linen",
        Finish::Raw,
        [0.42, 0.48, 0.40],
        seed.wrapping_add(4),
    );
    prop
}

/// Builds a compact backed four-tier oak bookcase matching `furniture::shelf`
/// dimensions via [`push_box_part`].
pub(crate) fn compact_shelf_prop(width: f64, depth: f64, height: f64, seed: u64) -> Prop {
    let (board, plinth_h, crown_h) = (0.026, 0.085, 0.042);
    let inner_w = (width - 2.0 * board).max(0.10);
    let body_h = height - crown_h;
    let span = (body_h - board - plinth_h).max(0.1);
    let tint = [1.0, 1.0, 1.0];
    let mut prop = Prop::new();
    let fixed = [
        (
            [board, body_h, depth],
            [-(width * 0.5 - board * 0.5), body_h * 0.5, 0.0],
        ),
        (
            [board, body_h, depth],
            [width * 0.5 - board * 0.5, body_h * 0.5, 0.0],
        ),
        (
            [inner_w + 0.004, plinth_h, depth - 0.012],
            [0.0, plinth_h * 0.5, 0.0],
        ),
        (
            [width + 0.036, crown_h, depth + 0.024],
            [0.0, height - crown_h * 0.5, 0.008],
        ),
        (
            [width - 0.01, body_h, 0.014],
            [0.0, body_h * 0.5, -(depth * 0.5 - 0.008)],
        ),
    ];
    for (i, &(size, center)) in fixed.iter().enumerate() {
        push_box_part(
            &mut prop,
            size,
            center,
            "oak",
            Finish::Varnished,
            tint,
            seed.wrapping_add(i as u64),
        );
    }
    for i in 1..=4 {
        let y = plinth_h + span * (i as f64) / 5.0;
        push_box_part(
            &mut prop,
            [inner_w + 0.004, board, depth - 0.014],
            [0.0, y, 0.0],
            "oak",
            Finish::Varnished,
            tint,
            seed.wrapping_add((4 + i) as u64),
        );
    }
    prop
}

const BOOK_TINTS: [[f32; 3]; 8] = [
    [0.46, 0.11, 0.10],
    [0.13, 0.25, 0.17],
    [0.13, 0.19, 0.36],
    [0.58, 0.42, 0.14],
    [0.34, 0.22, 0.14],
    [0.24, 0.25, 0.28],
    [0.64, 0.57, 0.46],
    [0.36, 0.14, 0.24],
];

/// Builds a compact row of upright books along `+X` resting on `y = 0` via
/// [`push_box_part`].
pub(crate) fn compact_book_row_prop(max_width: f64, seed: u64) -> Prop {
    let mut prop = Prop::new();
    let mut x = -max_width * 0.5 + 0.008;
    let limit = max_width * 0.5 - 0.015;
    let mut h = seed
        .wrapping_mul(6_364_136_223_846_793_005)
        .wrapping_add(71);
    let mut idx = 0usize;
    while x < limit {
        h = h.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
        let u0 = ((h >> 33) as f64) / f64::from(u32::MAX);
        h = h.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
        let u1 = ((h >> 33) as f64) / f64::from(u32::MAX);
        let thick = 0.022 + u0 * 0.024;
        if x + thick > limit {
            break;
        }
        let height = 0.18 + u1 * 0.075;
        let depth = 0.14 + u0 * 0.045;
        let tint = BOOK_TINTS[(idx + (h as usize)) % BOOK_TINTS.len()];
        let mat = if idx % 2 == 0 { "linen" } else { "leather" };
        push_box_part(
            &mut prop,
            [thick, height, depth],
            [x + thick * 0.5, height * 0.5, (u1 - 0.5) * 0.016],
            mat,
            Finish::Raw,
            tint,
            seed.wrapping_add(idx as u64),
        );
        x += thick + 0.005;
        idx += 1;
    }
    prop
}

/// Builds a compact horizontal stack of `count` books resting on `y = 0` via
/// [`push_box_part`].
pub(crate) fn compact_book_stack_prop(count: usize, seed: u64) -> Prop {
    let mut prop = Prop::new();
    let mut y = 0.0;
    let mut h = seed
        .wrapping_mul(6_364_136_223_846_793_005)
        .wrapping_add(73);
    for i in 0..count {
        h = h.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
        let u = ((h >> 33) as f64) / f64::from(u32::MAX);
        let shrink = (1.0 - (i as f64) * 0.04).max(0.75);
        let (w, d, bh) = (
            (0.21 + u * 0.03) * shrink,
            (0.15 + u * 0.025) * shrink,
            0.024 + u * 0.014,
        );
        let mat = if i % 2 == 0 { "leather" } else { "linen" };
        push_box_part(
            &mut prop,
            [w, bh, d],
            [(u - 0.5) * 0.01, y + bh * 0.5, (0.5 - u) * 0.01],
            mat,
            Finish::Raw,
            BOOK_TINTS[(i + (h as usize)) % BOOK_TINTS.len()],
            seed.wrapping_add(i as u64),
        );
        y += bh - 0.001;
    }
    prop
}

/// Builds a compact oak writing/dining table resting on `y = 0` with its top
/// surface at exact `height` via [`push_box_part`].
pub(crate) fn compact_table_prop(width: f64, depth: f64, height: f64, seed: u64) -> Prop {
    let (top_t, apron_h, apron_t) = (0.036, 0.085, 0.024);
    let ix = (width * 0.5 - 0.075).max(0.08);
    let iz = (depth * 0.5 - 0.065).max(0.08);
    let leg_h = height - top_t * 0.6;
    let apron_y = height - top_t - apron_h * 0.5 + 0.004;
    let tint = [1.0, 1.0, 1.0];
    let mut prop = Prop::new();
    let boxes = [
        ([width, top_t, depth], [0.0, height - top_t * 0.5, 0.0]),
        ([ix * 2.0, apron_h, apron_t], [0.0, apron_y, iz]),
        ([ix * 2.0, apron_h, apron_t], [0.0, apron_y, -iz]),
        ([apron_t, apron_h, iz * 2.0], [ix, apron_y, 0.0]),
        ([apron_t, apron_h, iz * 2.0], [-ix, apron_y, 0.0]),
        ([0.048, leg_h, 0.048], [-ix, leg_h * 0.5, -iz]),
        ([0.048, leg_h, 0.048], [ix, leg_h * 0.5, -iz]),
        ([0.048, leg_h, 0.048], [-ix, leg_h * 0.5, iz]),
        ([0.048, leg_h, 0.048], [ix, leg_h * 0.5, iz]),
    ];
    for (i, &(size, center)) in boxes.iter().enumerate() {
        push_box_part(
            &mut prop,
            size,
            center,
            "oak",
            Finish::Varnished,
            tint,
            seed.wrapping_add(i as u64),
        );
    }
    prop
}

/// Builds a multi-part stacked-cylinder [`Prop`] resting on local `y = 0`.
#[inline(never)]
pub(crate) fn compact_cylinder_prop(parts: &[CylPart], seed: u64) -> Prop {
    let mut prop = Prop::new();
    for (i, &(r, h, y, tag, tint)) in parts.iter().enumerate() {
        let (mat, finish) = tag.resolve();
        let mesh = TriMesh::cylinder(r, h, 12)
            .transformed(&Transform::from_position(Vec3::new(0.0, y, 0.0)));
        prop.push_part(
            PropPart::new(mesh, mat, finish, seed.wrapping_add(i as u64)).with_tint(tint),
        );
    }
    prop
}
