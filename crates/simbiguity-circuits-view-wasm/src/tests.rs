//! Native tests of the bridge: every export is called exactly as JS calls it.

use std::vec::Vec;

use super::puzzle::*;
use super::sandbox::*;
use super::*;
use crate::status::{
    circuits_view_last_error_len, circuits_view_last_error_ptr, last_error, ERR_HANDLE, ERR_INDEX,
};
use simbiguity_circuits_view::default_camera;
use simbiguity_math::Vec3;
use simbiguity_render::{Command, CommandBuffer};

const W: u32 = 960;
const H: u32 = 600;

fn readouts(h: u32) -> Vec<f64> {
    let n = circuits_view_readouts(h);
    assert_eq!(n, READOUT_COUNT as i32);
    // SAFETY: the bridge just filled `n` f64s at this address.
    unsafe { std::slice::from_raw_parts(circuits_view_readouts_ptr(h), n as usize) }.to_vec()
}

fn frame(h: u32) -> Vec<u32> {
    let n = circuits_view_encode(h, W, H);
    assert!(n > 2);
    // SAFETY: the bridge just wrote `n` words at this address.
    unsafe { std::slice::from_raw_parts(circuits_view_commands_ptr(h), n as usize) }.to_vec()
}

fn error_message() -> std::string::String {
    // SAFETY: ptr/len describe the bridge's current error string.
    let bytes = unsafe {
        std::slice::from_raw_parts(
            circuits_view_last_error_ptr(),
            circuits_view_last_error_len() as usize,
        )
    };
    std::string::String::from_utf8(bytes.to_vec()).unwrap()
}

/// A new view hands out a nonzero handle and reads back the state it was built with.
#[test]
fn new_view_reads_back_its_state() {
    let h = circuits_view_new(12.0, 1);
    assert_ne!(h, 0);
    let r = readouts(h);
    assert_eq!((r[0], r[1], r[9]), (1.0, 12.0, 1.0));
    assert!(
        (r[2] - 0.5).abs() < 1e-9,
        "12 V across a 12 V 6 W bulb is 0.5 A"
    );
    assert_eq!(circuits_view_free(h), OK);
}

/// A freed or never-issued handle is an error with a readable message.
#[test]
fn bad_handles_are_rejected() {
    let h = circuits_view_new(12.0, 0);
    assert_eq!(circuits_view_free(h), OK);
    assert_eq!(circuits_view_free(h), ERR_HANDLE);
    assert_eq!(circuits_view_toggle(h), ERR_HANDLE);
    assert_eq!(circuits_view_encode(0, W, H), ERR_HANDLE);
    assert!(circuits_view_commands_ptr(9999).is_null());
    assert!(circuits_view_readouts_ptr(9999).is_null());
    assert!(error_message().contains("no 3D view"));
    assert_eq!(last_error(), error_message());
}

/// Toggle reports the new switch state and volts, replace and seek reach the view.
#[test]
fn inputs_reach_the_view() {
    let h = circuits_view_new(12.0, 0);
    assert_eq!(circuits_view_toggle(h), 1);
    assert_eq!(circuits_view_set_volts(h, 24.0), OK);
    assert_eq!(readouts(h)[8], 1.0, "24 V blows the bulb");
    assert_eq!(circuits_view_set_volts(h, 12.0), OK);
    assert_eq!(circuits_view_replace_bulb(h), OK);
    assert_eq!(readouts(h)[8], 0.0);
    assert_eq!(circuits_view_seek(h, 2.5), OK);
    assert!((readouts(h)[13] - 2.5).abs() < 1e-9);
    // 0.1 s is 12 fixed steps (well under the 30-step catch-up cap).
    assert_eq!(circuits_view_advance(h, 0.1), OK);
    assert!((readouts(h)[13] - 2.6).abs() < 0.01);
    assert_eq!(circuits_view_toggle(h), 0);
    circuits_view_free(h);
}

/// The camera exports work in degrees and clamp to the camera's limits.
#[test]
fn camera_exports_use_degrees_and_clamp() {
    let h = circuits_view_new(12.0, 0);
    assert_eq!(circuits_view_set_camera(h, 90.0, 30.0, 8.0), OK);
    let r = readouts(h);
    assert!((r[10] - 90.0).abs() < 1e-9 && (r[11] - 30.0).abs() < 1e-9);
    assert_eq!(r[12], 8.0);
    assert_eq!(circuits_view_orbit(h, 10.0, 0.0), OK);
    assert!((readouts(h)[10] - 100.0).abs() < 1e-9);
    assert_eq!(circuits_view_zoom(h, 100.0), OK);
    assert_eq!(readouts(h)[12], 20.0, "max distance");
    assert_eq!(circuits_view_set_camera(h, 0.0, 0.0, 1.0), OK);
    assert_eq!(readouts(h)[12], 4.0, "min distance");
    circuits_view_free(h);
}

/// An encoded frame is a valid command buffer that sets the requested
/// viewport. The lit bulb glows, so the frame is drawn in HDR: it declares a
/// scene target of the full canvas size alongside the realistic look passes.
#[test]
fn encode_writes_a_decodable_frame() {
    let h = circuits_view_new(12.0, 1);
    let cmds = CommandBuffer::decode(&frame(h)).unwrap();
    assert!(cmds.iter().any(|c| matches!(
        c,
        Command::CreateTarget {
            width: W,
            height: H,
            ..
        }
    )));
    assert!(cmds.contains(&Command::Viewport(W, H)));
    assert!(cmds
        .iter()
        .any(|c| matches!(c, Command::DrawInstanced { .. })));
    circuits_view_free(h);
}

/// Picking at the pixel the switch base projects to hits the switch; a corner of the sky hits nothing.
#[test]
fn pick_hits_the_switch_and_misses_the_sky() {
    let h = circuits_view_new(12.0, 0);
    let (x, y) = default_camera()
        .project(Vec3::new(0.3, 0.1, -1.8), f64::from(W), f64::from(H))
        .unwrap();
    assert_eq!(circuits_view_pick(h, x, y, f64::from(W), f64::from(H)), 2);
    assert_eq!(
        circuits_view_pick(h, 2.0, 2.0, f64::from(W), f64::from(H)),
        0
    );
    circuits_view_free(h);
}

/// Mesh exports describe every mesh, and an index past the end is an error.
#[test]
fn mesh_exports_cover_every_mesh() {
    let h = circuits_view_new(12.0, 0);
    let n = circuits_view_mesh_count(h);
    assert!(n > 10);
    for i in 0..n as u32 {
        let v = circuits_view_mesh_vertices_len(h, i);
        let ix = circuits_view_mesh_indices_len(h, i);
        assert_eq!(v % circuits_view_vertex_stride() as i32, 0);
        assert!(ix > 0 && ix % 3 == 0);
        assert!(!circuits_view_mesh_vertices_ptr(h, i).is_null());
        assert!(!circuits_view_mesh_indices_ptr(h, i).is_null());
    }
    assert_eq!(circuits_view_mesh_vertices_len(h, n as u32), ERR_INDEX);
    assert_eq!(circuits_view_mesh_indices_len(h, n as u32), ERR_INDEX);
    assert!(circuits_view_mesh_vertices_ptr(h, n as u32).is_null());
    assert!(circuits_view_mesh_indices_ptr(h, n as u32).is_null());
    assert!(error_message().contains("no mesh"));
    circuits_view_free(h);
}

/// Verifies that layout buffer unpacking works and bridge methods can instantiate components.
#[test]
fn layout_bridge_exports() {
    let buf = std::vec![
        2, // node_count
        1, // num_parts
        2, // kind=2 (switch)
        0, // a
        1, // b
        0, // x
        0, // z
        0, // rot
        0, // open
    ];

    let h = circuits_view_new_from_layout(buf.as_ptr(), buf.len() as u32);
    assert_ne!(h, 0);
    assert_eq!(circuits_view_part_count(h), 1);
    assert_eq!(circuits_view_part_kind(h, 0), 2); // switch
    assert_eq!(circuits_view_toggle_part(h, 0), 1); // toggles to closed
    circuits_view_free(h);
}

/// Verifies that the bridge safely rejects structurally invalid layout buffers.
#[test]
fn layout_bridge_rejects_malformed_buffer() {
    let buf = std::vec![2, 1, 99]; // Unknown component kind
    let h = circuits_view_new_from_layout(buf.as_ptr(), buf.len() as u32);
    assert_eq!(h, 0);
    assert!(error_message().contains("buffer too short") || error_message().contains("unknown"));

    let h2 = circuits_view_new_from_layout(std::ptr::null(), 100);
    assert_eq!(h2, 0);
    assert!(error_message().contains("invalid layout"));

    let h3 = circuits_view_new_from_layout(buf.as_ptr(), 999999);
    assert_eq!(h3, 0);
    assert!(error_message().contains("invalid layout"));
}

/// Verifies the bridge stress conditions by ensuring heavy render loads do not cause WASM panics.
#[test]
fn bridge_stress_test() {
    struct Lcg(u32);
    impl Lcg {
        fn next(&mut self) -> u32 {
            self.0 = self.0.wrapping_mul(1664525).wrapping_add(1013904223);
            self.0
        }
        fn chance(&mut self, p: f64) -> bool {
            (self.next() as f64 / u32::MAX as f64) < p
        }
    }
    let mut rng = Lcg(0x1337);
    for _ in 0..10000 {
        let op = rng.next() % 6;
        let h = if rng.chance(0.8) {
            circuits_view_new(12.0, 1)
        } else {
            0
        };
        match op {
            0 => {
                circuits_view_advance(h, 0.016);
            }
            1 => {
                circuits_view_free(h);
            }
            2 => {
                circuits_view_toggle(h);
            }
            3 => {
                circuits_view_encode(h, 800, 600);
            }
            4 => {
                circuits_view_readouts_ptr(h);
            }
            5 => {
                circuits_view_mesh_count(h);
            }
            _ => unreachable!(),
        }
    }
}

/// Puzzle loading and manipulation bridge tests
#[test]
fn puzzle_bridge_tests() {
    let lvl_count = circuits_view_puzzle_level_count();
    assert!(lvl_count > 0, "Should have at least one level");

    // Load valid puzzle
    let id_c = std::ffi::CString::new("1").unwrap();
    let h = circuits_view_puzzle_load(id_c.as_ptr());
    assert_ne!(h, 0, "puzzle 1 should load");

    let gc = circuits_view_puzzle_goal_count(h);
    assert!(gc >= 0, "goal count should not error");

    // Invalid load
    let bad_id = std::ffi::CString::new("no_such_level").unwrap();
    assert_eq!(
        circuits_view_puzzle_load(bad_id.as_ptr()),
        0,
        "Invalid level should return 0 handle"
    );
    assert!(
        error_message().contains("failed to load level"),
        "actual error: {}",
        error_message()
    );

    // Manipulation
    assert_eq!(circuits_view_puzzle_place(h, 2, 0, 0, 0), OK);
    assert_eq!(circuits_view_puzzle_undo(h), OK);
    assert_eq!(circuits_view_puzzle_redo(h), OK);
    assert_eq!(circuits_view_puzzle_remove(h, 0, 0), OK);
    assert_eq!(circuits_view_puzzle_reset(h), OK);

    assert_eq!(circuits_view_puzzle_goal_text(h, 0), OK);
    assert!(circuits_view_out_len() > 0);
    assert!(!circuits_view_out_ptr().is_null());
    assert_eq!(circuits_view_puzzle_goal_status(h, 0), 0);
    assert_eq!(circuits_view_puzzle_issue_text(h), 1);
    assert_eq!(circuits_view_puzzle_share(h), OK);
    assert!(circuits_view_out_len() > 0);

    let share_id = std::ffi::CString::new("invalid_share").unwrap();
    assert_eq!(circuits_view_puzzle_load_share(h, share_id.as_ptr()), -1);
    assert!(!error_message().is_empty());

    assert_eq!(circuits_view_puzzle_level_title(0), OK);
    assert!(circuits_view_out_len() > 0);

    let mut out_x = 0;
    let mut out_z = 0;
    assert_eq!(
        circuits_view_puzzle_pick_cell(h, 50.0, 50.0, 100.0, 100.0, &mut out_x, &mut out_z),
        1
    );
    assert_eq!(
        circuits_view_puzzle_part_cell(h, 0, &mut out_x, &mut out_z),
        -1
    );
    assert!(error_message().contains("part id 0"));
    assert_eq!(
        circuits_view_puzzle_part_cell(h, 1, &mut out_x, &mut out_z),
        1
    );

    // Unsupported kinds (0, 5, 6) are rejected; allowed kinds (1..=4) succeed.
    assert_eq!(circuits_view_puzzle_place(h, 0, 0, 0, 0), -1);
    assert_eq!(circuits_view_puzzle_place(h, 1, 0, 0, 0), OK);
    assert_eq!(circuits_view_puzzle_place(h, 2, 1, 0, 0), OK);
    assert_eq!(circuits_view_puzzle_place(h, 3, 2, 0, 90), OK);
    assert_eq!(circuits_view_puzzle_place(h, 4, 0, 0, 180), OK);
    assert_eq!(circuits_view_puzzle_place(h, 5, 0, 0, 270), -1);
    assert_eq!(circuits_view_puzzle_place(h, 6, 0, 0, 0), -1);

    assert_eq!(circuits_view_free(h), OK);
}

/// Sandbox loading and manipulation bridge tests
#[test]
fn sandbox_bridge_tests() {
    let h = circuits_view_sandbox_new();
    assert_ne!(
        h, 0,
        "circuits_view_sandbox_new should return a valid handle"
    );

    // Manipulation
    assert_eq!(circuits_view_sandbox_place(h, 2, 0, 0, 0), OK);
    assert_eq!(circuits_view_sandbox_set_value(h, 0, 0, 10.0), OK);
    assert_eq!(circuits_view_sandbox_undo(h), OK);
    assert_eq!(circuits_view_sandbox_redo(h), OK);
    assert_eq!(circuits_view_sandbox_remove(h, 0, 0), OK);
    assert_eq!(circuits_view_sandbox_reset(h), OK);

    assert_eq!(circuits_view_sandbox_issue_text(h), 0);
    assert_eq!(circuits_view_sandbox_share(h), OK);
    let share_id = std::ffi::CString::new("invalid_share").unwrap();
    assert_eq!(circuits_view_sandbox_load_share(h, share_id.as_ptr()), -1);
    assert!(error_message().contains("Failed to load share"));

    let mut out_x = 0;
    let mut out_z = 0;
    assert_eq!(
        circuits_view_sandbox_pick_cell(h, 50.0, 50.0, 100.0, 100.0, &mut out_x, &mut out_z),
        1
    );
    assert_eq!(
        circuits_view_sandbox_part_cell(h, 0, &mut out_x, &mut out_z),
        -1
    );
    assert!(error_message().contains("part id 0"));

    let mut v1 = 0.0;
    let mut v2 = 0.0;
    let mut v3 = 0.0;
    assert_eq!(
        circuits_view_sandbox_part_info(h, 0, &mut v1, &mut v2, &mut v3),
        ERR_INDEX
    );

    // Add every sandbox part kind and verify encode produces draw words.
    assert_eq!(circuits_view_sandbox_place(h, 1, 0, 0, 0), OK); // Battery
    assert_eq!(circuits_view_sandbox_place(h, 2, 1, 0, 0), OK); // Switch
    assert_eq!(circuits_view_sandbox_place(h, 3, 2, 0, 0), OK); // Bulb
    assert_eq!(circuits_view_sandbox_place(h, 4, 3, 0, 0), OK); // Wire
    assert_eq!(circuits_view_sandbox_place(h, 5, 4, 0, 0), OK); // Resistor
    assert_eq!(circuits_view_sandbox_place(h, 6, 5, 0, 0), OK); // Capacitor
    assert_eq!(circuits_view_sandbox_place(h, 7, 6, 0, 0), OK); // Inductor
    assert_eq!(circuits_view_sandbox_place(h, 4, 0, 0, 90), OK); // wire with 90 rot
    assert!(circuits_view_encode(h, 800, 600) > 2);

    assert_eq!(circuits_view_free(h), OK);
}

/// One switch between nodes 0 and 1, sitting in cell (x, 0): the smallest
/// packed board layout there is.
fn one_switch_at(x: u32) -> [u32; 7] {
    [2, 0, 1, x, 0, 0, 0]
}

/// A well-formed layout becomes a view whose circuit has exactly the parts
/// the words describe — here a single switch.
#[test]
fn layout_words_build_a_view() {
    let mut words = std::vec![2, 1];
    words.extend(one_switch_at(0));
    let view = view_from_layout_words(&words).map_err(|e| e.to_string());
    assert_eq!(view.map(|v| v.circuit().parts().len()), Ok(1));
}

/// Words too short to even hold a header are refused at the unpacking
/// stage, with the message the page shows the learner.
#[test]
fn short_layout_words_are_refused() {
    assert_eq!(view_from_layout_words(&[2]).err(), Some("buffer too short"));
}

/// Words that unpack fine can still describe an impossible board: two
/// parts in one cell. The second stage catches it and says why.
#[test]
fn two_parts_in_one_cell_are_refused() {
    let mut words = std::vec![3, 2];
    words.extend(one_switch_at(0));
    words.extend([2, 1, 2, 0, 0, 0, 0]);
    assert_eq!(
        view_from_layout_words(&words).err(),
        Some("two parts in one cell")
    );
}

/// A part id past the end of the circuit reports kind `0` ("nothing")
/// instead of reading out of bounds.
#[test]
fn part_kind_past_the_end_is_nothing() {
    let h = circuits_view_new(12.0, 1);
    let count = circuits_view_part_count(h) as u32;
    assert_eq!(circuits_view_part_kind(h, count), 0);
    circuits_view_free(h);
}
