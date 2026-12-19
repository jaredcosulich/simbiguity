//! The Smoothness demo's still scenery: a floor, a wall, ten oak steps, a
//! handrail on thin balusters and the beam the pendulum hangs from.
//!
//! Nothing here moves, so it is built once into the scene; what moves (the
//! pendulum and the books) is placed every frame by
//! [`Smooth`](super::Smooth). The balusters are the point of the scene:
//! at [`BALUSTER_RADIUS`] they are about two pixels wide, thin enough to
//! shimmer without temporal anti-aliasing.

use simbiguity_geometry::Transform;
use simbiguity_math::{clamp_f64, float, Mat4, Quat, Vec3};
use simbiguity_render::Scene;

use super::{Meshes, BALUSTER_RADIUS, PIVOT};

/// Steps in the staircase.
const STEPS: usize = 10;
/// Height of one step, metres.
const RISE: f64 = 0.18;
/// Depth of one step, metres.
const RUN: f64 = 0.28;
/// The handrail's height above each step's nosing, metres.
const RAIL_HEIGHT: f64 = 0.9;
/// How far in front of the wall the banister stands, metres.
const BANISTER_Z: f64 = 0.55;

/// The TRS pose that stretches a unit cylinder (radius 1, height 1, along +Y)
/// from `a` to `b` with radius `r`.
///
/// A zero-length line has no direction, so it collapses to scale zero at `a`.
pub(super) fn line_pose(a: Vec3, b: Vec3, r: f64) -> Transform {
    let d = b - a;
    let len = d.length();
    let Some(dir) = d.normalize() else {
        return Transform {
            position: a,
            rotation: Quat::IDENTITY,
            scale: Vec3::ZERO,
        };
    };
    let dot = clamp_f64(Vec3::Y.dot(dir), -1.0, 1.0);
    let q = match Vec3::Y.cross(dir).normalize() {
        Some(axis) => Quat::from_axis_angle(axis, simbiguity_math::float::acos(dot)),
        None if dot < 0.0 => Quat::from_axis_angle(Vec3::X, core::f64::consts::PI),
        None => Quat::IDENTITY,
    };
    Transform {
        position: (a + b) * 0.5,
        rotation: q,
        scale: Vec3::new(r, len, r),
    }
}

/// A unit cylinder (radius 1, height 1, along +Y) stretched from `a` to
/// `b` with radius `r`.
pub(super) fn line(a: Vec3, b: Vec3, r: f64) -> Mat4 {
    line_pose(a, b, r).to_mat4()
}

/// The floor, ten oak steps, a handrail and two thin balusters per step.
pub(super) fn build_staircase(scene: &mut Scene, m: &Meshes) {
    use simbiguity_render::{catalog_material, Finish};
    let box_at = |centre: Vec3, size: Vec3| Mat4::translation(centre) * Mat4::scale(size);
    let floor = catalog_material("concrete", Finish::Raw, 0.0, 1).with_roughness(0.85);
    let oak = catalog_material("oak", Finish::Raw, 0.0, 2).with_roughness(0.6);
    let plaster = catalog_material("lime-plaster", Finish::Raw, 0.0, 3).with_roughness(0.9);
    let paint = catalog_material("porcelain", Finish::Raw, 0.0, 4).with_roughness(0.45);
    scene.add_node(
        m.cuboid,
        box_at(Vec3::new(1.0, -0.05, 1.0), Vec3::new(12.0, 0.1, 10.0)),
        floor,
    );
    scene.add_node(
        m.cuboid,
        box_at(Vec3::new(1.0, 2.5, -0.75), Vec3::new(12.0, 5.0, 0.1)),
        plaster,
    );
    for i in 0..STEPS {
        let top = RISE * (i + 1) as f64;
        let x = RUN * i as f64;
        scene.add_node(
            m.cuboid,
            box_at(
                Vec3::new(x + RUN * 0.5, top * 0.5, -0.05),
                Vec3::new(RUN, top, 1.1),
            ),
            oak,
        );
        for k in 0..2 {
            let bx = x + RUN * (0.25 + 0.5 * k as f64);
            let foot = Vec3::new(bx, top, BANISTER_Z);
            let head = Vec3::new(bx, rail_y(bx), BANISTER_Z);
            scene.add_node(m.rod, line(foot, head, BALUSTER_RADIUS), paint);
        }
    }
    let start = Vec3::new(-0.05, rail_y(-0.05), BANISTER_Z);
    let end = Vec3::new(RUN * STEPS as f64, rail_y(RUN * STEPS as f64), BANISTER_Z);
    scene.add_node(m.rod, line(start, end, 0.022), oak);
    let newel = Vec3::new(-0.05, 0.0, BANISTER_Z);
    scene.add_node(
        m.rod,
        line(newel, start + Vec3::new(0.0, 0.08, 0.0), 0.04),
        oak,
    );
    // The beam the pendulum hangs from, running back to the wall.
    let beam_z = (PIVOT.z - 0.7) * 0.5;
    scene.add_node(
        m.cuboid,
        box_at(
            Vec3::new(PIVOT.x, PIVOT.y + 0.04, beam_z),
            Vec3::new(0.08, 0.08, PIVOT.z + 0.7 + 0.1),
        ),
        oak,
    );
}

/// Appends a low-poly tapered prism (or uniform rod when `r_top == r_bot`)
/// from `a` to `b` directly into `mesh`, batching many fine strands into one
/// GPU draw call instead of dozens of per-strand scene nodes.
fn append_prism(
    mesh: &mut simbiguity_render::Mesh,
    a: Vec3,
    b: Vec3,
    r_bot: f64,
    r_top: f64,
    sides: usize,
) {
    let d = b - a;
    let Some(axis) = d.normalize() else {
        return;
    };
    let helper = if axis.y.abs() < 0.9 { Vec3::Y } else { Vec3::X };
    let u = axis.cross(helper).normalize().unwrap_or(Vec3::X);
    let v = axis.cross(u);
    let base = mesh.vertex_count() as u32;
    let step = core::f64::consts::TAU / sides as f64;
    for k in 0..sides {
        let ang = k as f64 * step;
        let (s, c) = float::sin_cos(ang);
        let n = (u * c + v * s).normalize().unwrap_or(u);
        let p0 = a + n * r_bot;
        let p1 = b + n * r_top;
        for p in [p0, p1] {
            mesh.vertices.extend_from_slice(&[
                p.x as f32, p.y as f32, p.z as f32, n.x as f32, n.y as f32, n.z as f32,
            ]);
        }
    }
    for k in 0..sides {
        let next = (k + 1) % sides;
        let b0 = base + (2 * k) as u32;
        let t0 = b0 + 1;
        let b1 = base + (2 * next) as u32;
        let t1 = b1 + 1;
        mesh.indices.extend_from_slice(&[b0, b1, t1, b0, t1, t0]);
    }
}

/// Adds fine sub-pixel architectural and foliage detail beside the staircase
/// to exercise temporal anti-aliasing and temporal upscaling while the camera
/// pans: a thin picket fence, taut horizontal tension wires (~1 px wide), and
/// tufted foreground grass blades along a narrow timber planter border.
/// Batched into 4 static meshes so fine geometry adds negligible draw overhead.
pub(super) fn build_fine_detail(scene: &mut Scene, m: &Meshes) {
    use simbiguity_render::{catalog_material, Finish, Mesh};
    let box_at = |centre: Vec3, size: Vec3| Mat4::translation(centre) * Mat4::scale(size);
    let cedar = catalog_material("oak", Finish::Raw, 0.0, 9).with_roughness(0.68);
    let wire = catalog_material("steel", Finish::Polished, 0.0, 10)
        .with_tint([0.82, 0.85, 0.90])
        .with_roughness(0.28);
    let grass_a = catalog_material("linen", Finish::Raw, 0.0, 11)
        .with_tint([0.14, 0.44, 0.12])
        .with_roughness(0.75);
    let grass_b = catalog_material("linen", Finish::Raw, 0.0, 12)
        .with_tint([0.24, 0.54, 0.16])
        .with_roughness(0.72);

    // Timber planter sill and slender picket fence on the left foreground terrace,
    // positioned fully inside the camera frame in front of the pendulum.
    let fence_z = 1.38;
    let fence_x0 = -1.95;
    let fence_x1 = -0.15;
    scene.add_node(
        m.cuboid,
        box_at(
            Vec3::new((fence_x0 + fence_x1) * 0.5, 0.04, fence_z),
            Vec3::new(fence_x1 - fence_x0 + 0.14, 0.08, 0.30),
        ),
        cedar,
    );
    let mut pickets_mesh = Mesh::default();
    let pickets = 18usize;
    for i in 0..pickets {
        let t = i as f64 / (pickets - 1) as f64;
        let x = fence_x0 + (fence_x1 - fence_x0) * t;
        let h = 0.70 + 0.04 * ((i % 3) as f64 - 1.0);
        append_prism(
            &mut pickets_mesh,
            Vec3::new(x, 0.08, fence_z - 0.09),
            Vec3::new(x, 0.08 + h, fence_z - 0.09),
            0.0055,
            0.0045,
            5,
        );
    }
    let pickets_id = scene.add_mesh(pickets_mesh);
    scene.add_node(pickets_id, Mat4::IDENTITY, cedar);

    // Five taut sub-pixel horizontal tension wires spanning the fence posts.
    let mut wires_mesh = Mesh::default();
    for row in 0..5 {
        let y = 0.22 + 0.12 * row as f64;
        append_prism(
            &mut wires_mesh,
            Vec3::new(fence_x0, y, fence_z - 0.09),
            Vec3::new(fence_x1, y, fence_z - 0.09),
            0.0032,
            0.0032,
            5,
        );
    }
    let wires_id = scene.add_mesh(wires_mesh);
    scene.add_node(wires_id, Mat4::IDENTITY, wire);

    // Tufted slender grass blades growing along the front of the planter.
    let mut grass_mesh_a = Mesh::default();
    let mut grass_mesh_b = Mesh::default();
    let tufts = 32usize;
    for i in 0..tufts {
        let t = (i as f64 + 0.5) / tufts as f64;
        let bx = fence_x0 + 0.05 + (fence_x1 - fence_x0 - 0.10) * t;
        let bz = fence_z + 0.02 + 0.08 * (((i * 7) % 5) as f64 / 4.0 - 0.5);
        for b in 0..3 {
            let phase = (i * 3 + b) as f64;
            let lean_x = 0.045 * float::sin(phase * 1.7);
            let lean_z = 0.035 * float::cos(phase * 2.3);
            let height = 0.22 + 0.14 * (((i * 5 + b * 2) % 7) as f64 / 6.0);
            let dst = if (i + b) % 2 == 0 {
                &mut grass_mesh_a
            } else {
                &mut grass_mesh_b
            };
            append_prism(
                dst,
                Vec3::new(bx, 0.08, bz),
                Vec3::new(bx + lean_x, 0.08 + height, bz + lean_z),
                0.006,
                0.0012,
                3,
            );
        }
    }
    let grass_a_id = scene.add_mesh(grass_mesh_a);
    let grass_b_id = scene.add_mesh(grass_mesh_b);
    scene.add_node(grass_a_id, Mat4::IDENTITY, grass_a);
    scene.add_node(grass_b_id, Mat4::IDENTITY, grass_b);
}

/// The handrail's height above the floor at `x`: the stair's slope,
/// `RAIL_HEIGHT` above the nosings.
fn rail_y(x: f64) -> f64 {
    RISE + x * (RISE / RUN) + RAIL_HEIGHT
}

#[cfg(test)]
mod tests {
    use super::*;
    use simbiguity_render::Mesh;

    fn close(a: Vec3, b: Vec3) -> bool {
        (a - b).length() < 1e-12
    }

    fn meshes(scene: &mut Scene) -> Meshes {
        Meshes {
            cuboid: scene.add_mesh(Mesh::cuboid(Vec3::new(1.0, 1.0, 1.0))),
            rod: scene.add_mesh(Mesh::cylinder(1.0, 1.0, 6)),
            bob: scene.add_mesh(Mesh::sphere(1.0, 4, 6)),
        }
    }

    /// The handrail follows the stair's slope: it climbs one rise (0.18 m)
    /// for every run (0.28 m), staying 0.9 m above the nosings. At the
    /// first nosing (x = 0) that is 0.18 + 0.9 = 1.08 m, and one run
    /// further along it is exactly one rise higher.
    #[test]
    fn rail_climbs_one_rise_per_run() {
        assert!((rail_y(0.0) - 1.08).abs() < 1e-12);
        assert!((rail_y(RUN) - rail_y(0.0) - RISE).abs() < 1e-12);
        assert!((rail_y(5.0 * RUN) - (6.0 * RISE + RAIL_HEIGHT)).abs() < 1e-12);
    }

    /// A line from a to b really runs from a to b: the unit cylinder's
    /// bottom centre (0, −½, 0) lands on a and its top centre (0, ½, 0) on
    /// b, for a slanted line, so rods and balusters meet what they join.
    #[test]
    fn line_maps_the_unit_cylinder_onto_its_end_points() {
        let a = Vec3::new(0.2, 1.0, -0.4);
        let b = Vec3::new(1.1, 2.5, 0.3);
        let m = line(a, b, 0.05);
        assert!(close(m.transform_point(Vec3::new(0.0, -0.5, 0.0)), a));
        assert!(close(m.transform_point(Vec3::new(0.0, 0.5, 0.0)), b));
    }

    /// A line pointing straight down has no well-defined turning axis
    /// (Y × −Y is zero), so it is turned half a turn about X instead; a
    /// line straight up needs no turn at all. Both still join their ends.
    #[test]
    fn vertical_lines_join_their_ends_both_ways() {
        let top = Vec3::new(0.0, 2.0, 0.0);
        let bottom = Vec3::new(0.0, 0.5, 0.0);
        for (a, b) in [(top, bottom), (bottom, top)] {
            let m = line(a, b, 0.1);
            assert!(close(m.transform_point(Vec3::new(0.0, -0.5, 0.0)), a));
            assert!(close(m.transform_point(Vec3::new(0.0, 0.5, 0.0)), b));
        }
    }

    /// A line from a point to itself has no direction: it shrinks to
    /// nothing at that point rather than pointing somewhere made up.
    #[test]
    fn zero_length_line_collapses_to_its_point() {
        let p = Vec3::new(1.0, 2.0, 3.0);
        let m = line(p, p, 0.1);
        assert!(close(m.transform_point(Vec3::new(0.0, 0.5, 0.0)), p));
        assert!(close(m.transform_point(Vec3::new(1.0, -0.5, 1.0)), p));
    }

    /// The staircase is floor + wall + 10 steps + 20 balusters (two per
    /// step) + handrail + newel post + beam = 35 still nodes, and every
    /// baluster is the thin painted rod the TAA demo is about.
    #[test]
    fn staircase_has_two_thin_balusters_per_step() {
        let mut scene = Scene::new();
        let m = meshes(&mut scene);
        build_staircase(&mut scene, &m);
        assert_eq!(scene.nodes.len(), 2 + STEPS + 2 * STEPS + 3);
        let thin = scene
            .nodes
            .iter()
            .filter(|n| n.mesh == m.rod)
            .filter(|n| (n.transform.m[0] - BALUSTER_RADIUS).abs() < 1e-12)
            .count();
        assert_eq!(thin, 2 * STEPS);
    }

    /// `build_fine_detail` adds the planter sill plus 4 batched fine-detail
    /// meshes (pickets, tension wires, two grass blade clusters) with valid
    /// vertices and triangle indices so fine geometry adds minimal draw cost.
    #[test]
    fn build_fine_detail_batches_fence_wires_and_grass_into_four_meshes() {
        let mut scene = Scene::new();
        let m = meshes(&mut scene);
        let base_meshes = scene.meshes.len();
        let base_nodes = scene.nodes.len();
        build_fine_detail(&mut scene, &m);
        assert_eq!(scene.meshes.len(), base_meshes + 4);
        assert_eq!(scene.nodes.len(), base_nodes + 5);
        for mesh in &scene.meshes[base_meshes..] {
            assert!(mesh.vertex_count() >= 15);
            assert!(!mesh.indices.is_empty());
            assert_eq!(mesh.indices.len() % 3, 0);
        }
    }

    /// `line_pose` places its origin at the segment midpoint, scales Y to the
    /// segment length and X/Z to the radius, rotates +Y onto the direction,
    /// and collapses zero-length segments to zero scale at the point.
    #[test]
    fn line_pose_produces_midpoint_scale_and_orientation() {
        let a = Vec3::new(0.0, 1.0, 0.0);
        let b = Vec3::new(3.0, 5.0, 0.0);
        let pose = line_pose(a, b, 0.02);
        assert!(close(pose.position, Vec3::new(1.5, 3.0, 0.0)));
        assert!(close(pose.scale, Vec3::new(0.02, 5.0, 0.02)));
        let dir = pose.rotation.rotate(Vec3::Y);
        assert!(close(dir, Vec3::new(0.6, 0.8, 0.0)));
        assert_eq!(pose.to_mat4(), line(a, b, 0.02));

        let deg = line_pose(a, a, 0.02);
        assert_eq!(deg.position, a);
        assert_eq!(deg.rotation, Quat::IDENTITY);
        assert_eq!(deg.scale, Vec3::ZERO);
    }
}
