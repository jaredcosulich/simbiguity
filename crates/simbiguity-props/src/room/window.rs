//! Glazed period sash window with deep bevelled sill, separated outer frame
//! jambs/head, mullions/transoms and three-run interior architrave.

use simbiguity_geometry::TriMesh;
use simbiguity_materials::Finish;
use simbiguity_math::Vec3;

use crate::dimensions::ARCHITRAVE_WIDTH;
use crate::mouldings;
use crate::{bevel_box, check_positive, ConvexPart, Imperfection, Prop, PropError, PropPart};

const TRIM_TINT: [f32; 3] = [0.93, 0.91, 0.86];

/// Specification for a glazed period sash window with deep timber sill,
/// outer frame, mullions/glazing bars and interior architrave.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WindowSpec {
    /// Opening width, metres.
    pub width: f64,
    /// Opening height, metres.
    pub height: f64,
    /// Wall thickness / reveal depth, metres.
    pub depth: f64,
    /// Number of vertical panes across (`>= 1`).
    pub panes_x: usize,
    /// Number of horizontal panes high (`>= 1`).
    pub panes_y: usize,
    /// Whether to include a glass pane mesh (disable if direct sun should pass
    /// through an open or unobstructed aperture).
    pub glazed: bool,
    /// Folding interior shutters with each leaf as its own part and hinge axis.
    pub shutters: bool,
}

impl Default for WindowSpec {
    fn default() -> WindowSpec {
        WindowSpec {
            width: 1.5,
            height: 1.6,
            depth: 0.16,
            panes_x: 2,
            panes_y: 2,
            glazed: true,
            shutters: false,
        }
    }
}

/// Builds a period sash window centred at the origin in X/Y (spanning
/// `x ∈ [-width/2, width/2]`, `y ∈ [-height/2, height/2]`, interior face `+Z`).
pub fn window(spec: WindowSpec, seed: u64) -> Result<Prop, PropError> {
    check_positive(spec.width, "window width")?;
    check_positive(spec.height, "window height")?;
    check_positive(spec.depth, "window depth")?;

    let imp = Imperfection::from_seed(seed, 0.0, 0.0, 0.0);
    let (w, h, d) = (spec.width, spec.height, spec.depth);
    let frame_t = 0.052;
    let inner_w = (w - 2.0 * frame_t).max(0.1);
    let inner_h = (h - 2.0 * frame_t).max(0.1);

    let mut prop = Prop::new();
    push_window_frame(&mut prop, w, h, d, frame_t, imp.wear_seed);
    push_glazing_bars(
        &mut prop,
        inner_w,
        inner_h,
        spec.panes_x.max(1),
        spec.panes_y.max(1),
        imp.wear_seed,
    );
    push_window_architrave(&mut prop, w, h, d, imp.wear_seed);

    if spec.glazed {
        let glass = bevel_box(
            Vec3::new(0.0, 0.0, -0.012),
            Vec3::new(inner_w, inner_h, 0.008),
            0.001,
            1,
        );
        prop.push_part(PropPart::new(
            glass,
            "glass",
            Finish::Polished,
            imp.wear_seed.wrapping_add(7),
        ));
    }

    if spec.shutters {
        push_window_shutter(&mut prop, w, h, d, imp.wear_seed);
    }

    prop.push_collider(ConvexPart::from_centre_size(
        Vec3::new(0.0, -(h * 0.5 + 0.018), 0.035),
        Vec3::new(w + ARCHITRAVE_WIDTH * 2.2, 0.038, d + 0.095),
    ));
    Ok(prop)
}

fn push_trim(prop: &mut Prop, mesh: TriMesh, seed: u64) {
    if mesh.triangle_count() > 0 {
        prop.push_part(PropPart::new(mesh, "pine", Finish::Raw, seed).with_tint(TRIM_TINT));
    }
}

fn push_window_frame(prop: &mut Prop, w: f64, h: f64, d: f64, frame_t: f64, base_seed: u64) {
    push_trim(
        prop,
        bevel_box(
            Vec3::new(0.0, -(h * 0.5 + 0.018), 0.035),
            Vec3::new(w + ARCHITRAVE_WIDTH * 2.2, 0.038, d + 0.095),
            0.005,
            2,
        ),
        base_seed,
    );
    let slabs = [
        (
            Vec3::new(-(w * 0.5 - frame_t * 0.5), 0.0, 0.0),
            Vec3::new(frame_t, h, d),
        ),
        (
            Vec3::new(w * 0.5 - frame_t * 0.5, 0.0, 0.0),
            Vec3::new(frame_t, h, d),
        ),
        (
            Vec3::new(0.0, h * 0.5 - frame_t * 0.5, 0.0),
            Vec3::new(w, frame_t, d),
        ),
        (
            Vec3::new(0.0, -(h * 0.5 - frame_t * 0.45), 0.0),
            Vec3::new(w, frame_t * 0.9, d * 0.85),
        ),
    ];
    for (i, (pos, size)) in slabs.into_iter().enumerate() {
        push_trim(
            prop,
            bevel_box(pos, size, 0.003, 2),
            base_seed.wrapping_add(1 + i as u64),
        );
    }
}

fn push_glazing_bars(
    prop: &mut Prop,
    inner_w: f64,
    inner_h: f64,
    px: usize,
    py: usize,
    base_seed: u64,
) {
    let bar_t = 0.024;
    for ix in 1..px {
        let x = -inner_w * 0.5 + inner_w * (ix as f64) / (px as f64);
        push_trim(
            prop,
            bevel_box(
                Vec3::new(x, 0.0, -0.01),
                Vec3::new(bar_t, inner_h + 0.01, 0.036),
                0.003,
                2,
            ),
            base_seed.wrapping_add(10 + ix as u64),
        );
    }
    for iy in 1..py {
        let y = -inner_h * 0.5 + inner_h * (iy as f64) / (py as f64);
        push_trim(
            prop,
            bevel_box(
                Vec3::new(0.0, y, -0.01),
                Vec3::new(inner_w + 0.01, bar_t * 1.25, 0.042),
                0.003,
                2,
            ),
            base_seed.wrapping_add(20 + iy as u64),
        );
    }
}

fn push_window_architrave(prop: &mut Prop, w: f64, h: f64, d: f64, base_seed: u64) {
    let arch_z = d * 0.5;
    let arch_x = w * 0.5 + 0.004;
    let arch_y = h * 0.5 + 0.004;
    let runs = [
        [
            Vec3::new(-arch_x, -h * 0.5, arch_z),
            Vec3::new(-arch_x, arch_y, arch_z),
        ],
        [
            Vec3::new(-arch_x, arch_y, arch_z),
            Vec3::new(arch_x, arch_y, arch_z),
        ],
        [
            Vec3::new(arch_x, arch_y, arch_z),
            Vec3::new(arch_x, -h * 0.5, arch_z),
        ],
    ];
    for (run_i, seg) in runs.iter().enumerate() {
        if let Ok(arch) =
            mouldings::architrave(seg, "pine", base_seed.wrapping_add(30 + run_i as u64))
        {
            for mut p in arch.parts {
                p.tint = TRIM_TINT;
                prop.push_part(p);
            }
        }
    }
}

fn push_window_shutter(prop: &mut Prop, w: f64, h: f64, d: f64, base_seed: u64) {
    let leaf_w = w * 0.48;
    let shutter = bevel_box(
        Vec3::new(-(w * 0.5 + leaf_w * 0.5), 0.0, d * 0.5 - 0.01),
        Vec3::new(leaf_w, h - 0.02, 0.02),
        0.003,
        2,
    );
    prop.push_part(PropPart::new(
        shutter,
        "pine",
        Finish::Varnished,
        base_seed.wrapping_add(15),
    ));
}
