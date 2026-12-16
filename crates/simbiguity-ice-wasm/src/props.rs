//! 3D procedural safe-load prop meshes (winter walker, snowmobile, passenger
//! car, and status indicator rings) resting on the frozen lake surface.

use simbiguity_math::float::{cos, sin};
use simbiguity_math::Vec3;
use simbiguity_render::Mesh;

use crate::geometry::MeshBuilder;

/// Builds a stylized 3D winter walker standing on the ice (origin at feet `y = 0`).
pub(crate) fn build_walker_mesh() -> Mesh {
    let mut b = MeshBuilder::new();
    // Boots + legs
    b.push_box(Vec3::new(-0.16, 0.0, -0.09), Vec3::new(-0.04, 0.58, 0.09));
    b.push_box(Vec3::new(0.04, 0.0, -0.09), Vec3::new(0.16, 0.58, 0.09));
    // Parka torso
    b.push_box(Vec3::new(-0.22, 0.56, -0.14), Vec3::new(0.22, 1.18, 0.14));
    // Backpack
    b.push_box(Vec3::new(-0.16, 0.68, -0.26), Vec3::new(0.16, 1.12, -0.14));
    // Head + knit hat
    b.push_box(Vec3::new(-0.12, 1.20, -0.12), Vec3::new(0.12, 1.46, 0.12));
    b.finish()
}

/// Builds a stylized 3D snowmobile (origin at ski base `y = 0`).
pub(crate) fn build_snowmobile_mesh() -> Mesh {
    let mut b = MeshBuilder::new();
    // Front twin skis
    b.push_box(Vec3::new(-0.42, 0.0, 0.28), Vec3::new(-0.26, 0.07, 1.05));
    b.push_box(Vec3::new(0.26, 0.0, 0.28), Vec3::new(0.42, 0.07, 1.05));
    // Rear track tunnel
    b.push_box(Vec3::new(-0.28, 0.0, -0.95), Vec3::new(0.28, 0.28, 0.30));
    // Chassis + nose hood
    b.push_box(Vec3::new(-0.34, 0.26, -0.82), Vec3::new(0.34, 0.62, 0.78));
    // Windshield / cowl
    b.push_box(Vec3::new(-0.28, 0.62, 0.08), Vec3::new(0.28, 0.92, 0.42));
    // Seat
    b.push_box(Vec3::new(-0.22, 0.62, -0.72), Vec3::new(0.22, 0.78, -0.05));
    b.finish()
}

/// Builds a stylized 3D passenger car (origin at wheel base `y = 0`).
pub(crate) fn build_car_mesh() -> Mesh {
    let mut b = MeshBuilder::new();
    // Four wheels
    for &(wx, wz) in &[(-0.72, 0.78), (0.72, 0.78), (-0.72, -0.78), (0.72, -0.78)] {
        b.push_box(
            Vec3::new(wx - 0.12, 0.0, wz - 0.26),
            Vec3::new(wx + 0.12, 0.44, wz + 0.26),
        );
    }
    // Lower body
    b.push_box(Vec3::new(-0.78, 0.26, -1.32), Vec3::new(0.78, 0.78, 1.32));
    // Greenhouse cabin
    b.push_box(Vec3::new(-0.66, 0.78, -0.68), Vec3::new(0.66, 1.24, 0.56));
    b.finish()
}

/// Builds a flat status ring resting on the ice under each safe-load object.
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
