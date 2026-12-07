//! Tests for the walk bridge: the demo's walks replayed natively (each
//! "Try it" place lands where the page says it does), the crosshair, and
//! the `walk_*` exports' handles and status codes.

use simbiguity_math::Vec3;

use crate::status::{
    fail, last_error, walk_last_error_len, walk_last_error_ptr, ERR_HANDLE, ERR_INDEX, ERR_PARAM,
    OK,
};
use crate::view::{mix, WalkView, WALK_READOUT_COUNT, WALK_STEP};
use crate::walk::*;
use crate::walk_level::{level, START};

/// A view posed like a demo link `#at=x,y,z,yaw,pitch&walk=1&steps=n`:
/// placed, then walked forward for `steps` fixed steps.
fn replay(at: [f64; 5], steps: usize) -> WalkView {
    let mut v = WalkView::new().unwrap();
    v.set_pose(
        Vec3::new(at[0], at[1], at[2]),
        at[3].to_radians(),
        at[4].to_radians(),
    );
    v.held = (1.0, 0.0);
    for _ in 0..steps {
        v.step().unwrap();
    }
    v
}

/// Every piece of the level becomes a collider and a label, in the same
/// order, so the crosshair can name whatever it hits.
#[test]
fn every_level_piece_is_a_named_collider() {
    let v = WalkView::new().unwrap();
    assert_eq!(v.colliders.len(), level().len());
    assert_eq!(v.labels.len(), level().len());
    assert_eq!(v.player.position, START);
}

/// "Climb the stairs": from the foot of the ten 0.2 m stairs, 5 s of
/// walking ends on the landing with the soles 2 m up (within 1 cm).
#[test]
fn stairs_place_ends_on_the_landing() {
    let v = replay([-6.0, 0.0, 3.5, 0.0, -10.0], 300);
    let r = v.readouts();
    assert!((r[1] - 2.0).abs() < 0.01, "{}", r[1]);
    assert_eq!(r[5], 1.0);
}

/// "Walk up the ramp": the 20° ramp is gentle enough to stand on, so 4 s
/// of walking climbs it to the 1 m platform.
#[test]
fn ramp_place_reaches_the_platform() {
    let v = replay([6.0, 0.0, 4.5, 0.0, -10.0], 240);
    assert!(
        (v.player.position.y - 1.0).abs() < 0.01,
        "{}",
        v.player.position.y
    );
}

/// "Try the 50° slope": 3 s of walking into it gains no more than 5 cm.
#[test]
fn steep_place_cannot_climb() {
    let v = replay([0.0, 0.0, -2.0, 0.0, -15.0], 180);
    assert!(v.player.position.y <= 0.05, "{}", v.player.position.y);
}

/// "Slide along the wall": walking into the 45° wall at 1.4 m/s slides
/// along it at about 1.4 × cos 45° ≈ 0.99 m/s; the speed readout shows it.
#[test]
fn wall_place_slides_at_cos_45() {
    let v = replay([2.4, 0.0, 1.5, 0.0, 0.0], 150);
    let speed = v.readouts()[6];
    assert!((speed - 0.99).abs() < 0.03, "{speed}");
}

/// "Walk off the ledge": facing +X off the 2 m landing, the walker leaves
/// the ground, falls, and lands on the floor 2 m below.
#[test]
fn ledge_place_falls_to_the_floor() {
    let mut v = replay([-3.6, 2.0, -3.0, -90.0, -30.0], 40);
    assert!(!v.player.grounded, "{:?}", v.player.position);
    for _ in 0..120 {
        v.step().unwrap();
    }
    assert!(v.player.grounded);
    assert!(v.player.position.y.abs() < 0.01, "{}", v.player.position.y);
}

/// The crosshair names what the eye looks at. Looking almost straight down
/// from 1.6 m it sees the floor about 1.6 m away (1.6 / cos 5° ≈ 1.606 m);
/// the readouts number the piece from 1 and give the distance.
#[test]
fn crosshair_names_the_floor_underfoot() {
    let mut v = WalkView::new().unwrap();
    v.look(0.0, (-85f64).to_radians());
    assert_eq!(v.target_label(), "Floor");
    let r = v.readouts();
    assert_eq!(r[9], 1.0);
    assert!(
        (r[10] - 1.6 / 5f64.to_radians().cos()).abs() < 1e-6,
        "{}",
        r[10]
    );
}

/// Looking is kept short of straight up or down (±85°) so the view never
/// flips over, however far the mouse moves.
#[test]
fn look_clamps_pitch() {
    let mut v = WalkView::new().unwrap();
    v.look(0.0, 3.0);
    assert!((v.pitch - 85f64.to_radians()).abs() < 1e-12);
    v.look(0.0, -6.0);
    assert!((v.pitch + 85f64.to_radians()).abs() < 1e-12);
}

/// Advancing banks real time and runs whole 1/60 s steps: a twentieth of a
/// second runs three of them.
#[test]
fn advance_runs_whole_fixed_steps() {
    let mut v = WalkView::new().unwrap();
    assert_eq!(v.advance(3.0 * WALK_STEP + 1e-9).unwrap(), 3);
    assert_eq!(v.advance(0.5 * WALK_STEP).unwrap(), 0);
}

/// The same walk twice gives bit-identical readouts: what makes a demo
/// link replay exactly.
#[test]
fn same_walk_gives_identical_readouts() {
    let a = replay([-6.0, 0.0, 3.5, 0.0, -10.0], 200).readouts();
    let b = replay([-6.0, 0.0, 3.5, 0.0, -10.0], 200).readouts();
    assert_eq!(a.map(f64::to_bits), b.map(f64::to_bits));
}

/// The highlight mixes a piece's colour part of the way toward yellow:
/// halfway from black to white is mid grey.
#[test]
fn mix_moves_part_way() {
    assert_eq!(mix([0.0; 3], [1.0; 3], 0.5), [0.5; 3]);
    assert_eq!(mix([0.2, 0.4, 0.6], [1.0; 3], 0.0), [0.2, 0.4, 0.6]);
}

/// The exports' life cycle: a new walk gets a handle, its meshes, frame,
/// readouts and crosshair label can all be read, and once freed the handle
/// is refused with a readable message.
#[test]
fn exports_round_trip_a_walk() {
    let h = walk_new();
    assert!(h >= 1);
    // One mesh per level piece, plus the unit cube every prop is drawn with.
    assert_eq!(walk_mesh_count(h), level().len() as i32 + 1);
    assert!(walk_mesh_vertices_len(h, 0) > 0);
    assert!(walk_mesh_indices_len(h, 0) > 0);
    assert!(!walk_mesh_vertices_ptr(h, 0).is_null());
    assert!(!walk_mesh_indices_ptr(h, 0).is_null());
    assert_eq!(walk_set_pose(h, 0.0, 0.0, 5.0, 0.0, -85.0), OK);
    assert_eq!(walk_set_input(h, 1.0, 0.0), OK);
    assert_eq!(walk_advance(h, 2.0 * WALK_STEP + 1e-9), 2);
    assert_eq!(walk_look(h, 0.0, 0.0), OK);
    assert!(walk_encode(h, 64, 40) > 0);
    assert!(!walk_commands_ptr(h).is_null());
    assert_eq!(walk_readouts(h), WALK_READOUT_COUNT as i32);
    assert!(!walk_readouts_ptr(h).is_null());
    assert_eq!(walk_target_label_len(h), "Floor".len() as i32);
    assert!(!walk_target_label_ptr(h).is_null());
    assert_eq!(walk_free(h), OK);
    assert_eq!(walk_free(h), ERR_HANDLE);
    assert_eq!(walk_set_input(h, 0.0, 0.0), ERR_HANDLE);
    assert_eq!(last_error(), "invalid handle");
    assert!(walk_commands_ptr(h).is_null());
}

/// Numbers that are not finite are refused before they reach the walk,
/// and asking for a mesh that does not exist is an index error.
#[test]
fn exports_refuse_bad_input() {
    let h = walk_new();
    assert_eq!(walk_set_input(h, f64::NAN, 0.0), ERR_PARAM);
    assert_eq!(walk_look(h, f64::INFINITY, 0.0), ERR_PARAM);
    assert_eq!(walk_set_pose(h, 0.0, f64::NAN, 0.0, 0.0, 0.0), ERR_PARAM);
    assert_eq!(walk_mesh_vertices_len(h, 9_999), ERR_INDEX);
    assert_eq!(last_error(), "no such mesh");
    assert_eq!(walk_free(h), OK);
}

/// Handle 0 never names a walk, and a freed slot is reused by the next
/// walk so handles stay small.
#[test]
fn handles_start_at_one_and_are_reused() {
    assert_eq!(walk_readouts(0), ERR_HANDLE);
    let a = walk_new();
    let b = walk_new();
    assert_ne!(a, b);
    assert_eq!(walk_free(a), OK);
    assert_eq!(walk_new(), a);
    assert_eq!(walk_free(a), OK);
    assert_eq!(walk_free(b), OK);
}

/// After a failure the page reads the reason from linear memory: the
/// pointer and length locate exactly the message `fail` recorded.
#[test]
fn last_error_is_readable_through_the_exports() {
    assert_eq!(fail(ERR_PARAM, "a test message".into()), ERR_PARAM);
    assert_eq!(walk_last_error_len() as usize, "a test message".len());
    assert!(!walk_last_error_ptr().is_null());
    assert_eq!(last_error(), "a test message");
}

/// A web page asks the bridge which version of its browser API it speaks
/// before calling anything else (`engines/walk.js` refuses any other). This
/// proves the export reports the `ABI_VERSION` constant and that this first
/// version is 1; if an export is ever renamed, both must go up together.
#[test]
fn walk_bridge_reports_abi_version_1() {
    assert_eq!(
        crate::status::walk_abi_version(),
        crate::status::ABI_VERSION
    );
    assert_eq!(crate::status::ABI_VERSION, 1);
}
