//! Procedural lathe/cuboid meshes and static workbench scenery for the
//! clockwork bench on the Mechanisms page.

use core::f64::consts::{FRAC_PI_2, TAU};

use simbiguity_geometry::{Transform, TriMesh};
use simbiguity_math::{float, Mat4, Quat, Vec3};
use simbiguity_render::{catalog_material, Finish, Mesh, MeshId, Scene};

/// Centre of the clockwork workbench in the Mechanisms room.
pub(super) const BENCH_X: f64 = 0.05;
/// Depth coordinate of the clockwork workbench in the Mechanisms room.
pub(super) const BENCH_Z: f64 = 1.48;
/// Top surface height of the clockwork workbench, metres.
pub(super) const BENCH_TOP_Y: f64 = 0.61;

/// Procedural meshes uploaded once for the clockwork bench.
#[derive(Debug, Clone, Copy)]
pub(super) struct ClockworkMeshes {
    pub(super) gear_21: MeshId,
    pub(super) gear_9: MeshId,
    pub(super) ratchet_20: MeshId,
    pub(super) escape_30: MeshId,
    pub(super) bob: MeshId,
    pub(super) leg: MeshId,
    pub(super) key_bow: MeshId,
    pub(super) cuboid: MeshId,
}

impl ClockworkMeshes {
    /// Uploads every procedural clockwork mesh once into `scene`.
    #[inline(never)]
    pub(super) fn upload(scene: &mut Scene, cuboid: MeshId) -> Self {
        Self {
            gear_21: scene.add_mesh(toothed_wheel_mesh(21, 0.145, 0.024, 0.024, 0.0)),
            gear_9: scene.add_mesh(toothed_wheel_mesh(9, 0.062, 0.024, 0.026, 0.0)),
            ratchet_20: scene.add_mesh(toothed_wheel_mesh(20, 0.130, 0.026, 0.024, 0.42)),
            escape_30: scene.add_mesh(toothed_wheel_mesh(30, 0.112, 0.022, 0.014, 0.52)),
            bob: scene.add_mesh(turned_bob_mesh()),
            leg: scene.add_mesh(turned_leg_mesh()),
            key_bow: scene.add_mesh(key_bow_mesh()),
            cuboid,
        }
    }
}

/// Builds a toothed wheel facing `+Z` using `TriMesh::lathe` for the turned
/// hub and rim plus `TriMesh::cuboid` teeth around the circumference.
#[inline(never)]
pub(super) fn toothed_wheel_mesh(
    teeth: u32,
    pitch_r: f64,
    tooth_h: f64,
    thickness: f64,
    tooth_tilt: f64,
) -> Mesh {
    let half_t = thickness * 0.5;
    let body_r = (pitch_r - tooth_h * 0.35).max(0.01);
    let web_r = body_r * 0.78;
    let hub_r = (body_r * 0.28).max(0.012);
    let profile = [
        [0.0, -half_t * 1.35],
        [hub_r, -half_t * 1.35],
        [hub_r, -half_t * 0.55],
        [web_r, -half_t * 0.55],
        [web_r, -half_t],
        [body_r, -half_t],
        [body_r, half_t],
        [web_r, half_t],
        [web_r, half_t * 0.55],
        [hub_r, half_t * 0.55],
        [hub_r, half_t * 1.35],
        [0.0, half_t * 1.35],
    ];
    let to_z = Transform {
        position: Vec3::ZERO,
        rotation: Quat::from_axis_angle(Vec3::X, FRAC_PI_2),
        scale: Vec3::new(1.0, 1.0, 1.0),
    };
    let mut tm = TriMesh::lathe(&profile, 28).transformed(&to_z);
    let tooth_w = (TAU * pitch_r / f64::from(teeth)) * 0.44;
    let tooth = TriMesh::cuboid(Vec3::new(tooth_w, tooth_h, thickness * 0.92));
    for i in 0..teeth {
        let a = f64::from(i) * TAU / f64::from(teeth);
        let (s, c) = float::sin_cos(a);
        let r_mid = body_r + tooth_h * 0.4;
        let t = Transform {
            position: Vec3::new(c * r_mid, s * r_mid, 0.0),
            rotation: Quat::from_axis_angle(Vec3::Z, a - FRAC_PI_2 + tooth_tilt),
            scale: Vec3::new(1.0, 1.0, 1.0),
        };
        tm.append(&tooth.transformed(&t));
    }
    Mesh::from_trimesh(&tm)
}

#[inline(never)]
fn turned_bob_mesh() -> Mesh {
    let profile = [
        [0.0, -0.022],
        [0.032, -0.019],
        [0.056, -0.010],
        [0.064, 0.0],
        [0.056, 0.010],
        [0.032, 0.019],
        [0.0, 0.022],
    ];
    let to_z = Transform {
        position: Vec3::ZERO,
        rotation: Quat::from_axis_angle(Vec3::X, FRAC_PI_2),
        scale: Vec3::new(1.0, 1.0, 1.0),
    };
    Mesh::from_trimesh(&TriMesh::lathe(&profile, 24).transformed(&to_z))
}

#[inline(never)]
fn turned_leg_mesh() -> Mesh {
    let profile = [
        [0.0, 0.0],
        [0.022, 0.0],
        [0.026, 0.04],
        [0.018, 0.10],
        [0.024, 0.28],
        [0.019, 0.46],
        [0.028, 0.55],
        [0.0, 0.55],
    ];
    Mesh::from_trimesh(&TriMesh::lathe(&profile, 16))
}

#[inline(never)]
fn key_bow_mesh() -> Mesh {
    let profile = [
        [0.0, -0.008],
        [0.026, -0.008],
        [0.030, 0.0],
        [0.026, 0.008],
        [0.0, 0.008],
    ];
    let to_z = Transform {
        position: Vec3::ZERO,
        rotation: Quat::from_axis_angle(Vec3::X, FRAC_PI_2),
        scale: Vec3::new(1.0, 1.0, 1.0),
    };
    Mesh::from_trimesh(&TriMesh::lathe(&profile, 18).transformed(&to_z))
}

/// Adds the static watchmaker's workbench, uprights, open lock case and
/// skeleton clock stand once during scene construction.
#[inline(never)]
pub(super) fn add_bench_statics(scene: &mut Scene, meshes: &ClockworkMeshes) {
    let walnut = catalog_material("walnut", Finish::Varnished, 0.0, 35).with_roughness(0.45);
    let iron = catalog_material("cast-iron", Finish::Raw, 0.0, 36).with_roughness(0.48);
    let brass = catalog_material("brass", Finish::Polished, 0.0, 37).with_roughness(0.28);
    let porcelain = catalog_material("porcelain", Finish::Raw, 0.0, 38).with_roughness(0.55);
    let cube = meshes.cuboid;

    scene.add_node(
        cube,
        Mat4::translation(Vec3::new(BENCH_X, BENCH_TOP_Y - 0.03, BENCH_Z))
            * Mat4::scale(Vec3::new(2.50, 0.06, 0.52)),
        walnut,
    );
    for dx in [-1.14, 1.14] {
        for dz in [-0.20, 0.20] {
            scene.add_node(
                meshes.leg,
                Mat4::translation(Vec3::new(BENCH_X + dx, 0.0, BENCH_Z + dz)),
                walnut,
            );
        }
    }
    scene.add_node(
        cube,
        Mat4::translation(Vec3::new(BENCH_X, 0.14, BENCH_Z - 0.18))
            * Mat4::scale(Vec3::new(2.28, 0.035, 0.035)),
        walnut,
    );

    for (x, w, h, mat) in [
        (-0.77, 0.52, 0.48, iron),
        (-0.18, 0.38, 0.48, iron),
        (0.44, 0.36, 0.34, porcelain),
    ] {
        scene.add_node(
            cube,
            Mat4::translation(Vec3::new(x, BENCH_TOP_Y + h * 0.5, BENCH_Z - 0.05))
                * Mat4::scale(Vec3::new(w, h, 0.025)),
            mat,
        );
    }

    for dx in [-0.15, 0.15] {
        scene.add_node(
            cube,
            Mat4::translation(Vec3::new(1.08 + dx, BENCH_TOP_Y + 0.55, BENCH_Z - 0.04))
                * Mat4::scale(Vec3::new(0.026, 1.10, 0.026)),
            brass,
        );
    }
    scene.add_node(
        cube,
        Mat4::translation(Vec3::new(1.08, BENCH_TOP_Y + 1.10, BENCH_Z - 0.03))
            * Mat4::scale(Vec3::new(0.36, 0.045, 0.08)),
        walnut,
    );
    scene.add_node(
        cube,
        Mat4::translation(Vec3::new(0.44, BENCH_TOP_Y + 0.255, BENCH_Z - 0.03))
            * Mat4::scale(Vec3::new(0.34, 0.012, 0.012)),
        brass,
    );
}
