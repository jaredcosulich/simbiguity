//! Unit tests for the clockwork bench physics sub-worlds, readouts,
//! procedural meshes and scene placement.

use simbiguity_geometry::TriMesh;
use simbiguity_math::Vec3;
use simbiguity_physics::escapement::seconds_pendulum_length;
use simbiguity_physics::mechanism_scenes::G;
use simbiguity_render::{Look, Mesh, Scene};

use super::meshes::toothed_wheel_mesh;
use super::ClockworkBench;

fn fresh_bench() -> (Scene, ClockworkBench) {
    let mut scene = Scene::new();
    Look::realistic().apply_to_scene(&mut scene);
    let cuboid = scene.add_mesh(Mesh::from_trimesh(&TriMesh::cuboid(Vec3::new(
        1.0, 1.0, 1.0,
    ))));
    let bench = ClockworkBench::new(&mut scene, cuboid).unwrap();
    (scene, bench)
}

/// A newly built clockwork bench starts at rest with its pawl engaged,
/// lock unthrown, zero gear ratio, and pendulum length set to `g / π²`.
#[test]
fn clockwork_bench_starts_at_rest_with_expected_pendulum_length() {
    let (_scene, bench) = fresh_bench();
    let r = bench.readouts();
    assert_eq!(r.gear_driver_turns, 0.0);
    assert_eq!(r.gear_ratio, 0.0);
    assert_eq!(r.ratchet_clicks, 0.0);
    assert_eq!(r.ratchet_pawl_engaged, 1.0);
    assert_eq!(r.lock_thrown, 0.0);
    assert_eq!(r.lock_blocked_lever, 0.0);
    assert_eq!(r.clock_ticks, 0.0);
    assert_eq!(r.clock_interval_s, 0.0);
    assert!((r.clock_length_m - seconds_pendulum_length(G)).abs() < 1e-12);
}

/// Winding the 20-tooth ratchet clicks past teeth and holds against 5 N·m
/// of back-torque with sub-milliradian slip; lifting the pawl lets the
/// wheel run back freely by many radians.
#[test]
fn clockwork_ratchet_holds_under_load_and_runs_back_when_pawl_lifted() {
    let (_scene, mut bench) = fresh_bench();
    bench.wind_ratchet();
    for _ in 0..180 {
        bench.step(1.0 / 60.0).unwrap();
    }
    let held = bench.readouts();
    assert!(
        held.ratchet_clicks >= 15.0,
        "clicks={}",
        held.ratchet_clicks
    );
    assert_eq!(held.ratchet_pawl_engaged, 1.0);
    assert!(
        held.ratchet_slip_mrad < 2.0,
        "slip={} mrad",
        held.ratchet_slip_mrad
    );

    bench.release_pawl();
    for _ in 0..30 {
        bench.step(1.0 / 60.0).unwrap();
    }
    let released = bench.readouts();
    assert_eq!(released.ratchet_pawl_engaged, 0.0);
    assert!(
        released.ratchet_released_rad > 1.0,
        "runback={} rad",
        released.ratchet_released_rad
    );
}

/// Turning the right key aligns all five levers into their gates so the
/// bolt throws open cleanly with no blocking lever reported.
#[test]
fn clockwork_right_key_throws_bolt_and_clears_blocker() {
    let (_scene, mut bench) = fresh_bench();
    bench.try_lock_key(false);
    for _ in 0..120 {
        bench.step(1.0 / 60.0).unwrap();
    }
    let r = bench.readouts();
    assert_eq!(r.lock_thrown, 1.0);
    assert!(r.lock_bolt_mm >= 10.0, "bolt_mm={}", r.lock_bolt_mm);
    assert_eq!(r.lock_blocked_lever, 0.0);
    assert_eq!(r.lock_blocked_mm, 0.0);
}

/// Procedural toothed-wheel meshes produce non-empty valid geometry and
/// `ClockworkBench::place` appends dynamic nodes for all four mechanisms.
#[test]
fn clockwork_place_adds_dynamic_nodes_for_all_four_mechanisms() {
    let wheel = toothed_wheel_mesh(21, 0.145, 0.024, 0.024, 0.0);
    assert!(!wheel.vertices.is_empty());
    assert!(!wheel.indices.is_empty());
    assert_eq!(wheel.vertices.len() % 6, 0);
    assert_eq!(wheel.indices.len() % 3, 0);

    let (mut scene, bench) = fresh_bench();
    let static_nodes = scene.nodes.len();
    assert!(static_nodes >= 10, "expected workbench statics");
    bench.place(&mut scene);
    assert!(
        scene.nodes.len() > static_nodes + 15,
        "expected dynamic nodes for gears, ratchet, lock and clock"
    );
}
