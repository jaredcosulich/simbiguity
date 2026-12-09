//! The Smoothness demo's still scenery: a floor, a wall, ten oak steps, a
//! handrail on thin balusters and the beam the pendulum hangs from.
//!
//! Nothing here moves, so it is built once into the scene; what moves (the
//! pendulum and the books) is placed every frame by
//! [`Smooth`](super::Smooth). The balusters are the point of the scene:
//! at [`BALUSTER_RADIUS`] they are about two pixels wide, thin enough to
//! shimmer without temporal anti-aliasing.

use simbiguity_math::{Mat4, Quat, Vec3};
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

/// A unit cylinder (radius 1, height 1, along +Y) stretched from `a` to
/// `b` with radius `r`.
///
/// The cylinder is scaled to length `|b − a|`, turned from +Y onto the
/// direction `b − a` (about the axis `Y × dir`, by the angle between them),
/// and moved so its middle sits at the midpoint of `a` and `b`. A zero-length
/// line has no direction, so it is scaled to nothing rather than guessed.
pub(super) fn line(a: Vec3, b: Vec3, r: f64) -> Mat4 {
    let d = b - a;
    let len = d.length();
    let Some(dir) = d.normalize() else {
        return Mat4::translation(a) * Mat4::scale(Vec3::ZERO);
    };
    let dot = Vec3::Y.dot(dir).clamp(-1.0, 1.0);
    let q = match Vec3::Y.cross(dir).normalize() {
        Some(axis) => Quat::from_axis_angle(axis, simbiguity_math::float::acos(dot)),
        None if dot < 0.0 => Quat::from_axis_angle(Vec3::X, core::f64::consts::PI),
        None => Quat::IDENTITY,
    };
    Mat4::translation((a + b) * 0.5) * Mat4::rotation(q) * Mat4::scale(Vec3::new(r, len, r))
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
}
