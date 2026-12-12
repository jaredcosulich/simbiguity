//! The puzzle board in 3D: load one of the built-in levels, place and remove
//! parts on its grid, check its goals, and share an attempt as a link.
//!
//! Every edit rebuilds the circuit and its 3D view, so the handle a puzzle
//! export returns works with every other 3D view export too. Text results
//! (goal text, issue messages, share codes) are left at
//! [`circuits_view_out_ptr`] / [`circuits_view_out_len`].

#![allow(clippy::not_unsafe_ptr_arg_deref)]
use super::slot::{insert, with_view, Slot};
use crate::part_codes::{part_kind_from_code, puzzle_allows, rotation_from_degrees, wire_step};
use crate::status::{fail, OK};
use core::ffi::CStr;
use simbiguity_circuits::sim::CircuitSim;
use simbiguity_circuits_puzzle::level_format::{load_level, LevelSolutionPart, LevelSolutionWire};
use simbiguity_circuits_puzzle::share::{decode_solution, encode_solution};
use simbiguity_circuits_puzzle::{CircuitGoal, IssueKind, PartKind, PuzzleSession};
use simbiguity_circuits_view::CircuitView;
use simbiguity_core::Simulation;
use simbiguity_puzzle::Goal;
use std::cell::RefCell;
use std::string::String;
use Vec;

thread_local! {
    static LAST_OUT: RefCell<String> = const { RefCell::new(String::new()) };
}
/// Leaves `message` in the shared text buffer for JS to read with
/// [`circuits_view_out_ptr`] and [`circuits_view_out_len`].
pub fn set_out(message: String) {
    LAST_OUT.with(|e| *e.borrow_mut() = message);
}
/// Pointer to the UTF-8 text the last text-producing export left behind.
#[no_mangle]
pub extern "C" fn circuits_view_out_ptr() -> *const u8 {
    LAST_OUT.with(|e| e.borrow().as_ptr())
}
/// Length in bytes of the text at [`circuits_view_out_ptr`].
#[no_mangle]
pub extern "C" fn circuits_view_out_len() -> u32 {
    LAST_OUT.with(|e| e.borrow().len() as u32)
}

fn build_puzzle_view(session: &PuzzleSession) -> CircuitView {
    let circuit = simbiguity_circuits_puzzle::build_circuit(&session.level, &session.edits);
    let mut parts = Vec::new();
    let mut wires = Vec::new();
    let mut cid = 0usize;

    for w in &session.edits.wires {
        for i in 0..w.points.len().saturating_sub(1) {
            let (x1, y1) = w.points[i];
            let (x2, y2) = w.points[i + 1];
            wires.push(simbiguity_circuits_view::board_layout::WireRoute {
                component: simbiguity_circuits::ComponentId::from_index(cid),
                points: vec![(x1, y1), (x2, y2)],
            });
            cid += 1;
        }
    }

    for p in &session.level.fixed_parts {
        parts.push(simbiguity_circuits_view::board_layout::PartPlacement {
            component: simbiguity_circuits::ComponentId::from_index(cid),
            cell: (p.x, p.y),
            rotation: rotation_from_degrees(p.rot),
        });
        cid += 1;
    }
    for p in &session.edits.parts {
        parts.push(simbiguity_circuits_view::board_layout::PartPlacement {
            component: simbiguity_circuits::ComponentId::from_index(cid),
            cell: (p.x, p.y),
            rotation: rotation_from_degrees(p.rot),
        });
        cid += 1;
    }

    let layout = simbiguity_circuits_view::board_layout::BoardLayout { parts, wires };
    CircuitView::from_layout(circuit, layout).unwrap_or_else(|_| CircuitView::new(12.0, false))
}

fn update_view(slot: &mut Slot) {
    if let Some(session) = &slot.puzzle {
        slot.view = build_puzzle_view(session);
    }
}

/// Loads built-in level `id_ptr` (a NUL-terminated string, `"1"` to `"8"`)
/// with an empty board and returns its handle, or `0` if there is no such level.
#[no_mangle]
pub extern "C" fn circuits_view_puzzle_load(id_ptr: *const core::ffi::c_char) -> u32 {
    let id_str = unsafe { CStr::from_ptr(id_ptr) }.to_str().unwrap_or("");
    match load_level(id_str) {
        Ok(level) => {
            let session = PuzzleSession::new(level);
            let view = build_puzzle_view(&session);
            let h = insert(view);
            with_view(h, |slot| {
                slot.puzzle = Some(session);
                OK
            });
            h
        }
        Err(_) => {
            fail(-1, "failed to load level");
            0
        }
    }
}

/// Places a part (kind code from [`crate::part_codes`]) at grid cell
/// `(x, z)`, turned `rot` degrees (undoable). A wire runs one cell in the
/// direction `rot` points. A new battery is 9 V and a new bulb is rated 9 V,
/// 3 W. Puzzles only accept batteries, switches, bulbs and wires; other
/// kinds, or a handle that is not a puzzle, return `-1`.
#[no_mangle]
pub extern "C" fn circuits_view_puzzle_place(h: u32, kind: i32, x: i32, z: i32, rot: i32) -> i32 {
    with_view(h, |slot| {
        let Some(session) = &mut slot.puzzle else {
            return -1;
        };
        let Some(k) = part_kind_from_code(kind).filter(|k| puzzle_allows(*k)) else {
            return -1;
        };
        if k == PartKind::Wire {
            let (dx, dy) = wire_step(rot);
            session.place(LevelSolutionWire {
                points: vec![(x, z), (x + dx, z + dy)],
            });
        } else {
            use simbiguity_core::Snapshot;
            let snap = session.snapshot();
            let mut v1 = 0.0;
            if k == PartKind::Battery {
                v1 = 9.0;
            }
            if k == PartKind::Bulb {
                v1 = 9.0;
            }
            session.edits.parts.push(LevelSolutionPart {
                kind: k,
                x,
                y: z,
                rot,
                v1,
            });
            session.stack.push(snap);
        }
        update_view(slot);
        OK
    })
}

/// Removes the player's part at cell `(x, z)`, or else a wire touching it
/// (undoable). Fixed level parts cannot be removed.
#[no_mangle]
pub extern "C" fn circuits_view_puzzle_remove(h: u32, x: i32, z: i32) -> i32 {
    with_view(h, |slot| {
        let Some(session) = &mut slot.puzzle else {
            return -1;
        };
        use simbiguity_core::Snapshot;
        let snap = session.snapshot();
        let mut changed = false;

        if let Some(pos) = session
            .edits
            .parts
            .iter()
            .position(|p| p.x == x && p.y == z)
        {
            session.edits.parts.remove(pos);
            changed = true;
        } else if let Some(pos) = session.edits.wires.iter().position(|w| {
            w.points.contains(&(x, z))
                || w.points.contains(&(x - 1, z))
                || w.points.contains(&(x, z - 1))
        }) {
            // Actually just any wire that passes through this coordinate
            // We'll just check if it contains the exact endpoint or startpoint
            session.edits.wires.remove(pos);
            changed = true;
        }

        if changed {
            session.stack.push(snap);
            update_view(slot);
        }
        OK
    })
}

/// Undoes the last edit to the puzzle board, if any.
#[no_mangle]
pub extern "C" fn circuits_view_puzzle_undo(h: u32) -> i32 {
    with_view(h, |slot| {
        if let Some(session) = &mut slot.puzzle {
            session.undo();
            update_view(slot);
        }
        OK
    })
}

/// Re-applies the most recently undone edit, if any.
#[no_mangle]
pub extern "C" fn circuits_view_puzzle_redo(h: u32) -> i32 {
    with_view(h, |slot| {
        if let Some(session) = &mut slot.puzzle {
            session.redo();
            update_view(slot);
        }
        OK
    })
}

/// Clears everything the player added and forgets the undo history,
/// back to the level as it was first loaded.
#[no_mangle]
pub extern "C" fn circuits_view_puzzle_reset(h: u32) -> i32 {
    with_view(h, |slot| {
        if let Some(session) = &mut slot.puzzle {
            // clear edits and stack
            session.edits.parts.clear();
            session.edits.wires.clear();
            session.stack = simbiguity_puzzle::UndoStack::new();
            update_view(slot);
        }
        OK
    })
}

fn parse_goal(s: &str) -> Option<CircuitGoal> {
    let parts: Vec<&str> = s.split_whitespace().collect();
    if parts.is_empty() {
        return None;
    }
    match parts[0] {
        "lit_bulbs" => {
            let n = parts.get(1)?.parse().ok()?;
            Some(CircuitGoal::LitBulbs(n))
        }
        "no_issue" => {
            let kind = match *parts.get(1)? {
                "short_circuit" => IssueKind::ShortCircuit,
                "bulb_blown" => IssueKind::BulbBlown,
                "invalid_value" => IssueKind::InvalidValue,
                "battery_loop" => IssueKind::VoltageSourceLoop,
                _ => return None,
            };
            Some(CircuitGoal::NoIssue(kind))
        }
        "part_budget" => {
            let kind = match *parts.get(1)? {
                "wire" => PartKind::Wire,
                _ => return None,
            };
            let n = parts.get(2)?.parse().ok()?;
            Some(CircuitGoal::PartBudget { kind, max: n })
        }
        _ => None,
    }
}

fn format_goal(s: &str) -> String {
    let parts: Vec<&str> = s.split_whitespace().collect();
    if parts.is_empty() {
        return String::new();
    }
    match parts[0] {
        "lit_bulbs" => {
            let count = *parts.get(1).unwrap_or(&"0");
            let mut out = String::from("Light ");
            out.push_str(count);
            out.push_str(if count == "1" { " bulb" } else { " bulbs" });
            out
        }
        "no_issue" => match *parts.get(1).unwrap_or(&"") {
            "short_circuit" => "No short circuits".into(),
            "bulb_blown" => "No blown bulbs".into(),
            other => {
                let mut out = String::from("No ");
                out.push_str(if other.is_empty() { "issue" } else { other });
                out
            }
        },
        "part_budget" => {
            let mut out = String::from("Use at most ");
            out.push_str(parts.get(2).unwrap_or(&"0"));
            out.push(' ');
            out.push_str(parts.get(1).unwrap_or(&"parts"));
            out
        }
        _ => s.into(),
    }
}

/// How many goals the level has, or `-1` if the handle is not a puzzle.
#[no_mangle]
pub extern "C" fn circuits_view_puzzle_goal_count(h: u32) -> i32 {
    let mut count = -1;
    with_view(h, |slot| {
        if let Some(session) = &slot.puzzle {
            count = session.level.goals.len() as i32;
        }
        OK
    });
    count
}

/// Writes goal `i` as a friendly sentence (for example "Light 1 bulb") to
/// the shared text buffer.
#[no_mangle]
pub extern "C" fn circuits_view_puzzle_goal_text(h: u32, i: u32) -> i32 {
    with_view(h, |slot| {
        if let Some(session) = &slot.puzzle {
            if let Some(text) = session.level.goals.get(i as usize) {
                set_out(format_goal(text));
                return OK;
            }
        }
        fail(-1, "goal not found")
    })
}

/// Checks goal `i` against the current board: `1` if it is met, `0` if not.
/// The circuit is simulated for 0.1 s (ten 0.01 s steps) first so it can settle.
#[no_mangle]
pub extern "C" fn circuits_view_puzzle_goal_status(h: u32, i: u32) -> i32 {
    let mut status = 0;
    with_view(h, |slot| {
        if let Some(session) = &slot.puzzle {
            if let Some(text) = session.level.goals.get(i as usize) {
                if let Some(goal) = parse_goal(text) {
                    let circuit =
                        simbiguity_circuits_puzzle::build_circuit(&session.level, &session.edits);
                    let mut sim = CircuitSim::new(circuit);
                    // run a few steps to let it settle
                    for _ in 0..10 {
                        sim.step(simbiguity_core::Seconds(0.01));
                    }
                    if goal.check(&sim) {
                        status = 1;
                    }
                }
            }
        }
        OK
    });
    status
}

/// Explains the board's first circuit problem (a short circuit, a blown
/// bulb, ...) in the shared text buffer and returns `1`; returns `0` and
/// leaves empty text if there is none.
#[no_mangle]
pub extern "C" fn circuits_view_puzzle_issue_text(h: u32) -> i32 {
    with_view(h, |slot| {
        if let Some(session) = &slot.puzzle {
            let circuit = simbiguity_circuits_puzzle::build_circuit(&session.level, &session.edits);
            let mut sim = CircuitSim::new(circuit);
            sim.step(simbiguity_core::Seconds(0.01));
            let state = sim.state();
            if let Some(issue) = state.issues().first() {
                let msg = match issue {
                    simbiguity_circuits::CircuitIssue::ShortCircuit { .. } => {
                        "Short Circuit! The battery is connected directly to itself."
                    }
                    simbiguity_circuits::CircuitIssue::BulbBlown { .. } => {
                        "Bulb Blown! Too much voltage."
                    }
                    simbiguity_circuits::CircuitIssue::OpenCircuit { .. } => "Open circuit.",
                    simbiguity_circuits::CircuitIssue::FloatingNode { .. } => "Floating node.",
                    _ => "Circuit Issue",
                };
                set_out(msg.into());
                return 1;
            }
        }
        set_out("".into());
        0
    })
}

/// Writes a share code for the current attempt (level and wires) to the
/// shared text buffer.
#[no_mangle]
pub extern "C" fn circuits_view_puzzle_share(h: u32) -> i32 {
    with_view(h, |slot| {
        if let Some(session) = &slot.puzzle {
            let code = encode_solution(session);
            set_out(code);
            OK
        } else {
            fail(-1, "no session")
        }
    })
}

/// Replaces the board with the wires from share code `s_ptr` (a
/// NUL-terminated string). Fails with a readable message if the code is
/// damaged or is for a different level.
#[no_mangle]
pub extern "C" fn circuits_view_puzzle_load_share(h: u32, s_ptr: *const core::ffi::c_char) -> i32 {
    let code = unsafe { CStr::from_ptr(s_ptr) }.to_str().unwrap_or("");
    with_view(h, |slot| {
        if let Some(session) = &mut slot.puzzle {
            match decode_solution(code, &session.level.id) {
                Ok(attempt) => {
                    // Attempt data is raw bytes of wires.
                    // Instead of parsing bytes directly here, wait!
                    // decode_solution just checks CRC. How do we apply the attempt?
                    // Oh, wait, the `share.rs` we read earlier had:
                    // `attempt_data` = the wires. But wait, `PuzzleSession` doesn't have a `load_attempt` function!
                    // Let's implement reading the data right here.
                    let mut i = 0;
                    let data = &attempt.data;
                    session.edits.wires.clear();
                    session.edits.parts.clear();
                    while i < data.len() {
                        let mut w = LevelSolutionWire { points: Vec::new() };
                        while i < data.len() && data[i] != 255 {
                            if i + 1 < data.len() {
                                w.points.push((data[i] as i32, data[i + 1] as i32));
                            }
                            i += 2;
                        }
                        if !w.points.is_empty() {
                            session.edits.wires.push(w);
                        }
                        i += 1; // skip 255
                    }
                    update_view(slot);
                    OK
                }
                Err(e) => {
                    let msg = match e {
                        simbiguity_circuits_puzzle::share::ShareError::BadCharacter => {
                            "Bad character in share link."
                        }
                        simbiguity_circuits_puzzle::share::ShareError::TooShort => {
                            "Share link is too short."
                        }
                        simbiguity_circuits_puzzle::share::ShareError::UnknownVersion => {
                            "Unknown share link version."
                        }
                        simbiguity_circuits_puzzle::share::ShareError::CrcMismatch => {
                            "Share link is corrupted."
                        }
                        simbiguity_circuits_puzzle::share::ShareError::LevelMismatch => {
                            "Share link is for a different level."
                        }
                    };
                    fail(-1, msg)
                }
            }
        } else {
            fail(-1, "no session")
        }
    })
}

/// How many built-in levels there are.
#[no_mangle]
pub extern "C" fn circuits_view_puzzle_level_count() -> i32 {
    8
}

/// Writes the title of level `i` (counting from 0) to the shared text buffer.
#[no_mangle]
pub extern "C" fn circuits_view_puzzle_level_title(i: u32) -> i32 {
    let id = match i {
        0 => "1",
        1 => "2",
        2 => "3",
        3 => "4",
        4 => "5",
        5 => "6",
        6 => "7",
        7 => "8",
        _ => return fail(-1, "level not found"),
    };
    match load_level(id) {
        Ok(l) => {
            set_out(l.title);
            OK
        }
        Err(_) => fail(-1, "level not found"),
    }
}

/// Finds the board grid cell under pixel `(x, y)` of a `width` x `height`
/// canvas by casting a ray from the camera to the board. Writes the cell to
/// `out_x`/`out_z` and returns `1`, or returns `0` if the ray does not point
/// down toward the board plane. The cell is not checked against the board size.
#[no_mangle]
pub extern "C" fn circuits_view_puzzle_pick_cell(
    h: u32,
    x: f64,
    y: f64,
    width: f64,
    height: f64,
    out_x: *mut i32,
    out_z: *mut i32,
) -> i32 {
    with_view(h, |s| {
        let ray = s.view.camera.ray(x, y, width, height);
        if ray.dir.y < -1e-6 {
            let t = -ray.origin.y / ray.dir.y;
            let px = ray.origin.x + t * ray.dir.x;
            let pz = ray.origin.z + t * ray.dir.z;
            unsafe {
                *out_x = (px / 2.0).round() as i32;
                *out_z = (pz / 2.0).round() as i32;
            }
            return 1;
        }
        0
    })
}

/// Writes the grid cell of component `cid_plus_1 - 1` to `out_x`/`out_z`
/// and returns `1`; returns `0` if there is no such component. The id is
/// shifted by one so that `0` can mean "nothing picked".
#[no_mangle]
pub extern "C" fn circuits_view_puzzle_part_cell(
    h: u32,
    cid_plus_1: u32,
    out_x: *mut i32,
    out_z: *mut i32,
) -> i32 {
    with_view(h, |s| {
        if let Some(session) = &s.puzzle {
            if cid_plus_1 == 0 {
                return -1; // ERR_INDEX
            }
            let target_cid = cid_plus_1 as usize - 1;
            let mut cid = 0;
            for w in &session.edits.wires {
                for i in 0..w.points.len().saturating_sub(1) {
                    if cid == target_cid {
                        unsafe {
                            *out_x = w.points[i].0;
                            *out_z = w.points[i].1;
                        }
                        return 1;
                    }
                    cid += 1;
                }
            }
            for p in &session.level.fixed_parts {
                if cid == target_cid {
                    unsafe {
                        *out_x = p.x;
                        *out_z = p.y;
                    }
                    return 1;
                }
                cid += 1;
            }
            for p in &session.edits.parts {
                if cid == target_cid {
                    unsafe {
                        *out_x = p.x;
                        *out_z = p.y;
                    }
                    return 1;
                }
                cid += 1;
            }
        }
        0
    })
}

#[cfg(test)]
mod tests_render_puzzle {
    use super::*;
    /// Verifies puzzle load, place, remove, undo, redo, reset and asserts their success status.
    #[test]
    fn test_puzzle_basic() {
        assert_eq!(circuits_view_puzzle_level_count(), 8);

        let id = std::ffi::CString::new("1").unwrap();
        let h = circuits_view_puzzle_load(id.as_ptr());
        assert!(
            h > 0,
            "circuits_view_puzzle_loadshould return a valid handle"
        );

        let res = circuits_view_puzzle_place(h, 1, 0, 0, 0);
        assert_eq!(res, 0, "circuits_view_puzzle_place should return OK (0)");

        let res = circuits_view_puzzle_remove(h, 0, 0);
        assert_eq!(res, 0, "circuits_view_puzzle_remove should return OK (0)");

        let res = circuits_view_puzzle_undo(h);
        assert_eq!(res, 0, "circuits_view_puzzle_undo should return OK (0)");

        let res = circuits_view_puzzle_redo(h);
        assert_eq!(res, 0, "circuits_view_puzzle_redo should return OK (0)");

        let res = circuits_view_puzzle_reset(h);
        assert_eq!(res, 0, "circuits_view_puzzle_reset should return OK (0)");

        let res = circuits_view_puzzle_issue_text(h);
        assert_eq!(
            res, 1,
            "circuits_view_puzzle_issue_text should return 1 (has issue for unfinished level)"
        );
    }

    /// Loading a level id that does not exist returns the null handle 0
    /// rather than panicking: across the WASM boundary a panic would abort the
    /// whole page, while a 0 handle lets the browser show a friendly error.
    #[test]
    fn test_puzzle_load_error() {
        let id = std::ffi::CString::new("nonexistent_level").unwrap();
        let h = circuits_view_puzzle_load(id.as_ptr());
        assert_eq!(
            h, 0,
            "circuits_view_puzzle_loadshould return 0 for invalid level"
        );
    }

    /// Text a puzzle export produces (a goal, an issue, a share code) is
    /// left where JS reads it: the pointer and length spell exactly that text.
    #[test]
    fn set_out_leaves_text_for_js() {
        set_out(String::from("Light the bulb"));
        let len = circuits_view_out_len() as usize;
        // SAFETY: the pointer and length describe the LAST_OUT string, which
        // nothing else touches on this test's thread.
        let bytes = unsafe { core::slice::from_raw_parts(circuits_view_out_ptr(), len) };
        assert_eq!(bytes, b"Light the bulb");
    }
}
