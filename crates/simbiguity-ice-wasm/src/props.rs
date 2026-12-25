//! 3D procedural safe-load meshes for the frozen lake: a sculpted snowmobile,
//! a sculpted passenger car, and Gold safe-load status beacon rings.

use simbiguity_math::float::{cos, sin};
use simbiguity_math::Vec3;
use simbiguity_render::Mesh;

use crate::geometry::MeshBuilder;
use crate::walker_mesh::SkinnedLoftBuilder;

pub(crate) use crate::walker_mesh::build_skinned_winter_walker;

/// Builds a sculpted 3D snowmobile with curved twin skis, sloped nose cowl,
/// windshield, contoured seat, and rear track tunnel (origin at ski base `y = 0`).
#[cold]
#[inline(never)]
pub(crate) fn build_snowmobile_mesh() -> Mesh {
    const BODY: &[[f32; 6]] = &[
        [0.0, 0.36, -0.88, 0.28, 0.22, 0.14],
        [0.0, 0.44, -0.45, 0.34, 0.30, 0.18],
        [0.0, 0.48, 0.10, 0.36, 0.30, 0.20],
        [0.0, 0.44, 0.62, 0.30, 0.22, 0.16],
        [0.0, 0.34, 0.88, 0.14, 0.10, 0.08],
    ];
    const SHIELD: &[[f32; 6]] = &[
        [0.0, 0.66, 0.34, 0.26, 0.06, 0.05],
        [0.0, 0.90, 0.14, 0.22, 0.04, 0.04],
    ];
    const TRACK: &[[f32; 6]] = &[
        [0.0, 0.14, -0.94, 0.24, 0.14, 0.14],
        [0.0, 0.14, 0.24, 0.24, 0.14, 0.14],
    ];
    const SKI: &[[f32; 6]] = &[
        [0.0, 0.03, 0.20, 0.07, 0.03, 0.03],
        [0.0, 0.03, 0.86, 0.07, 0.03, 0.03],
        [0.0, 0.11, 1.08, 0.055, 0.025, 0.025],
    ];

    let mut b = SkinnedLoftBuilder::new();
    b.add_rigid_loft(BODY, Vec3::ZERO, 12, Vec3::Y);
    b.add_rigid_loft(SHIELD, Vec3::ZERO, 10, Vec3::Z);
    b.add_rigid_loft(TRACK, Vec3::ZERO, 10, Vec3::Y);

    for sx in [-0.36f64, 0.36] {
        b.add_rigid_loft(SKI, Vec3::new(sx, 0.0, 0.0), 8, Vec3::Y);
        let strut = [
            [sx as f32, 0.05, 0.50, 0.032, 0.032, 0.032],
            [(sx * 0.85) as f32, 0.34, 0.44, 0.035, 0.035, 0.035],
        ];
        b.add_rigid_loft(&strut, Vec3::ZERO, 8, Vec3::X);
    }
    b.finish().0
}

/// Builds a sculpted 3D passenger car with curved body panels, sloped
/// greenhouse cabin, and four tires (origin at wheel base `y = 0`).
#[cold]
#[inline(never)]
pub(crate) fn build_car_mesh() -> Mesh {
    const BODY: &[[f32; 6]] = &[
        [0.0, 0.46, -1.36, 0.70, 0.24, 0.18],
        [0.0, 0.52, -0.95, 0.78, 0.30, 0.24],
        [0.0, 0.54, 0.85, 0.78, 0.30, 0.26],
        [0.0, 0.46, 1.38, 0.68, 0.20, 0.18],
    ];
    const CABIN: &[[f32; 6]] = &[
        [0.0, 0.82, -0.82, 0.68, 0.14, 0.10],
        [0.0, 1.00, -0.46, 0.62, 0.24, 0.22],
        [0.0, 1.00, 0.24, 0.62, 0.24, 0.22],
        [0.0, 0.80, 0.68, 0.66, 0.14, 0.10],
    ];
    const TIRE: &[[f32; 6]] = &[
        [-0.12, 0.23, 0.0, 0.23, 0.23, 0.23],
        [0.12, 0.23, 0.0, 0.23, 0.23, 0.23],
    ];

    let mut b = SkinnedLoftBuilder::new();
    b.add_rigid_loft(BODY, Vec3::ZERO, 14, Vec3::Y);
    b.add_rigid_loft(CABIN, Vec3::ZERO, 12, Vec3::Y);
    for &(wx, wz) in &[(-0.74, 0.78), (0.74, 0.78), (-0.74, -0.78), (0.74, -0.78)] {
        b.add_rigid_loft(TIRE, Vec3::new(wx, 0.0, wz), 12, Vec3::Y);
    }
    b.finish().0
}

/// Builds a flat status ring resting on the ice under each safe-load object.
#[cold]
#[inline(never)]
pub(crate) fn build_status_ring_mesh(inner_r: f64, outer_r: f64) -> Mesh {
    let mut b = MeshBuilder::new();
    let segs = 24usize;
    let y = 0.025;
    for i in 0..segs {
        let a0 = (i as f64 / segs as f64) * core::f64::consts::TAU;
        let a1 = ((i + 1) as f64 / segs as f64) * core::f64::consts::TAU;
        let (s0, c0) = (sin(a0), cos(a0));
        let (s1, c1) = (sin(a1), cos(a1));
        b.push_quad(
            Vec3::new(inner_r * c0, y, inner_r * s0),
            Vec3::new(outer_r * c0, y, outer_r * s0),
            Vec3::new(outer_r * c1, y, outer_r * s1),
            Vec3::new(inner_r * c1, y, inner_r * s1),
            Vec3::Y,
        );
    }
    b.finish()
}
