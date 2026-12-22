//! Glazed period sash window with deep bevelled sill, separated outer frame
//! jambs/head, mullions/transoms and three-run interior architrave.

use alloc::vec::Vec;

use simbiguity_geometry::{Transform, TriMesh};
use simbiguity_materials::Finish;
use simbiguity_math::{Quat, Vec3};

use crate::dimensions::ARCHITRAVE_WIDTH;
use crate::mouldings;
use crate::{
    append_bevel_boxes, bevel_box, check_positive, ConvexPart, HingedPart, Imperfection, Prop,
    PropError, PropPart,
};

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

/// A glazed period sash window assembled with its optional folding interior
/// shutter leaves as separable [`HingedPart`]s.
///
/// Each shutter leaf's rest pose (`angle == 0.0`) sits closed inside the
/// window reveal; rotating the left leaf to `min_angle` (`-π`) and the right
/// leaf to `max_angle` (`+π`) folds them flat beside the interior jambs so
/// daylight enters unobstructed.
#[derive(Debug, Clone, PartialEq)]
pub struct WindowAssembly {
    /// Stationary sash frame, timber sill, glazing bars, architrave and optional glass.
    pub frame: Prop,
    /// Folding interior shutter leaves (`[left, right]` when `spec.shutters` is `true`, empty otherwise).
    pub shutters: Vec<HingedPart>,
}

impl WindowAssembly {
    /// Combines the window frame and shutters folded open beside the jambs into one [`Prop`].
    pub fn to_prop(&self) -> Prop {
        let mut out = self.frame.clone();
        for (i, leaf) in self.shutters.iter().enumerate() {
            let open_angle = if i == 0 {
                leaf.min_angle
            } else {
                leaf.max_angle
            };
            out.append(leaf.at_angle(open_angle));
        }
        out
    }

    /// Combines the window frame and shutters closed flush inside the reveal (`angle == 0.0`).
    pub fn to_prop_closed(&self) -> Prop {
        let mut out = self.frame.clone();
        for leaf in &self.shutters {
            out.append(leaf.at_angle(0.0));
        }
        out
    }

    /// Combines the window frame and shutters rotated to `angles` (radians from closed).
    pub fn to_prop_with_angles(&self, angles: &[f64]) -> Prop {
        let mut out = self.frame.clone();
        for (i, leaf) in self.shutters.iter().enumerate() {
            let ang = angles.get(i).copied().unwrap_or(0.0);
            out.append(leaf.at_angle(ang));
        }
        out
    }
}

/// Builds a period sash window centred at the origin in X/Y (spanning
/// `x ∈ [-width/2, width/2]`, `y ∈ [-height/2, height/2]`, interior face `+Z`).
///
/// When `spec.shutters` is `true`, both folding interior shutter leaves are
/// included folded open beside the jambs. Use [`window_assembly`] to access
/// each shutter leaf as its own [`HingedPart`] with hinge pivot and axis.
pub fn window(spec: WindowSpec, seed: u64) -> Result<Prop, PropError> {
    window_assembly(spec, seed).map(|a| a.to_prop())
}

/// Builds a period sash window as a [`WindowAssembly`] separating the window
/// frame from any folding interior shutter leaves (`spec.shutters`).
pub fn window_assembly(spec: WindowSpec, seed: u64) -> Result<WindowAssembly, PropError> {
    check_positive(spec.width, "window width")?;
    check_positive(spec.height, "window height")?;
    check_positive(spec.depth, "window depth")?;

    let imp = Imperfection::from_seed(seed, 0.0, 0.0, 0.0);
    let (w, h, d) = (spec.width, spec.height, spec.depth);
    let frame_t = 0.052;
    let inner_w = (w - 2.0 * frame_t).max(0.1);
    let inner_h = (h - 2.0 * frame_t).max(0.1);

    let mut frame = Prop::new();
    push_window_frame(&mut frame, w, h, d, frame_t, imp.wear_seed);
    push_glazing_bars(
        &mut frame,
        inner_w,
        inner_h,
        spec.panes_x.max(1),
        spec.panes_y.max(1),
        imp.wear_seed,
    );
    push_window_architrave(&mut frame, w, h, d, imp.wear_seed);

    if spec.glazed {
        let glass = bevel_box(
            Vec3::new(0.0, 0.0, -0.012),
            Vec3::new(inner_w, inner_h, 0.008),
            0.001,
            1,
        );
        frame.push_part(PropPart::new(
            glass,
            "glass",
            Finish::Polished,
            imp.wear_seed.wrapping_add(7),
        ));
    }

    frame.push_collider(ConvexPart::from_centre_size(
        Vec3::new(0.0, -(h * 0.5 + 0.018), 0.035),
        Vec3::new(w + ARCHITRAVE_WIDTH * 2.2, 0.038, d + 0.095),
    ));

    let shutters = if spec.shutters {
        build_shutter_leaves(w, h, d, frame_t, imp.wear_seed)
    } else {
        Vec::new()
    };

    Ok(WindowAssembly { frame, shutters })
}

#[inline(never)]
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

fn build_shutter_leaves(w: f64, h: f64, d: f64, frame_t: f64, base_seed: u64) -> Vec<HingedPart> {
    let leaf_t = 0.022;
    let leaf_w = (w * 0.5 - 0.002).max(0.08);
    let leaf_h = (h - 2.0 * frame_t - 0.008).max(0.12);
    let hinge_z = d * 0.5;
    let leaf_zc = hinge_z - leaf_t * 0.5;
    let stile_w = (leaf_w * 0.14).clamp(0.032, 0.058);
    let rail_h = (leaf_h * 0.06).clamp(0.042, 0.068);
    let inner_w = (leaf_w - 2.0 * stile_w).max(0.02);
    let panel_h = ((leaf_h - 3.0 * rail_h) * 0.5).max(0.03);

    let knob = TriMesh::lathe(
        &[
            [0.0, 0.0],
            [0.007, 0.0],
            [0.005, 0.006],
            [0.011, 0.012],
            [0.0, 0.016],
        ],
        10,
    );

    let mut leaves = Vec::with_capacity(2);
    for (idx, is_left) in [true, false].into_iter().enumerate() {
        let sign = if is_left { -1.0_f64 } else { 1.0_f64 };
        let pivot = Vec3::new(sign * w * 0.5, 0.0, hinge_z);
        let xc = sign * (w * 0.5 - leaf_w * 0.5);
        let outer_stile_x = xc + sign * (leaf_w * 0.5 - stile_w * 0.5);
        let inner_stile_x = xc - sign * (leaf_w * 0.5 - stile_w * 0.5);

        let mut pine = TriMesh::default();
        append_bevel_boxes(
            &mut pine,
            &[
                // Outer (hinge) and inner (meeting) stiles.
                ([outer_stile_x, 0.0, leaf_zc], [stile_w, leaf_h, leaf_t]),
                ([inner_stile_x, 0.0, leaf_zc], [stile_w, leaf_h, leaf_t]),
                // Top, middle lock and bottom rails.
                (
                    [xc, leaf_h * 0.5 - rail_h * 0.5, leaf_zc],
                    [inner_w + 0.004, rail_h, leaf_t],
                ),
                ([xc, 0.0, leaf_zc], [inner_w + 0.004, rail_h, leaf_t]),
                (
                    [xc, -(leaf_h * 0.5 - rail_h * 0.5), leaf_zc],
                    [inner_w + 0.004, rail_h, leaf_t],
                ),
                // Upper and lower recessed raised panels.
                (
                    [xc, (rail_h + panel_h) * 0.5, leaf_zc],
                    [inner_w + 0.004, panel_h + 0.004, leaf_t * 0.50],
                ),
                (
                    [xc, -(rail_h + panel_h) * 0.5, leaf_zc],
                    [inner_w + 0.004, panel_h + 0.004, leaf_t * 0.50],
                ),
            ],
            0.002,
            2,
        );

        let mut brass = TriMesh::default();
        // Two hinge barrels along the jamb pivot line + small brass pull knob on the meeting stile.
        for hy in [-leaf_h * 0.34, leaf_h * 0.34] {
            brass.append(
                &TriMesh::cylinder(0.005, 0.044, 8)
                    .transformed(&Transform::from_position(Vec3::new(pivot.x, hy, hinge_z))),
            );
        }
        brass.append(&knob.transformed(&Transform {
            position: Vec3::new(inner_stile_x, 0.0, hinge_z),
            rotation: Quat::from_axis_angle(Vec3::X, core::f64::consts::FRAC_PI_2),
            ..Transform::IDENTITY
        }));

        let leaf_seed = base_seed.wrapping_add(15 + idx as u64 * 5);
        let mut prop = Prop::new();
        prop.push_part(PropPart::new(pine, "pine", Finish::Varnished, leaf_seed));
        prop.push_part(PropPart::new(
            brass,
            "brass",
            Finish::Polished,
            leaf_seed.wrapping_add(1),
        ));
        prop.push_collider(ConvexPart::from_centre_size(
            Vec3::new(xc, 0.0, leaf_zc),
            Vec3::new(leaf_w, leaf_h, leaf_t),
        ));

        let (min_angle, max_angle) = if is_left {
            (-core::f64::consts::PI, 0.0)
        } else {
            (0.0, core::f64::consts::PI)
        };
        leaves.push(HingedPart {
            prop,
            pivot,
            axis: Vec3::Y,
            min_angle,
            max_angle,
        });
    }
    leaves
}
