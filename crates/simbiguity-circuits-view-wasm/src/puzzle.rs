//! The puzzle board in 3D: load one of the built-in levels, place and remove
//! parts on its grid, check its goals, and share an attempt as a link.
//!
//! Every edit rebuilds the circuit and its 3D view, so the handle a puzzle
//! export returns works with every other 3D view export too. Text results
//! (goal text, issue messages, share codes) are left at
//! [`circuits_view_out_ptr`] / [`circuits_view_out_len`].

#![allow(clippy::not_unsafe_ptr_arg_deref)]
use super::slot::{insert, with_view, Slot};
use crate::part_codes::{part_kind_from_code, puzzle_allows, wire_step};
use crate::puzzle_core;
use crate::status::{fail, ERR_INDEX, OK};
use core::ffi::CStr;
use simbiguity_circuits_puzzle::level_format::{load_level, LevelSolutionPart, LevelSolutionWire};
use simbiguity_circuits_puzzle::share::{decode_solution, encode_solution};
use simbiguity_circuits_puzzle::{PartKind, PuzzleSession};
use std::cell::RefCell;
use std::string::String;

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

fn update_view(slot: &mut Slot) {
    if let Some(session) = &slot.puzzle {
        slot.view = puzzle_core::build_puzzle_view(session);
    }
}

/// Loads built-in level `id_ptr` (a NUL-terminated string, `"1"` to `"9"`)
/// with an empty board and returns its handle, or `0` if there is no such level.
#[no_mangle]
pub extern "C" fn circuits_view_puzzle_load(id_ptr: *const core::ffi::c_char) -> u32 {
    if id_ptr.is_null() {
        fail(-1, "null level id pointer");
        return 0;
    }
    let id_str = unsafe { CStr::from_ptr(id_ptr) }.to_str().unwrap_or("");
    match load_level(id_str) {
        Ok(level) => {
            let session = PuzzleSession::new(level);
            let view = puzzle_core::build_puzzle_view(&session);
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
            return fail(-1, "no puzzle session");
        };
        let Some(k) = part_kind_from_code(kind).filter(|k| puzzle_allows(*k)) else {
            return fail(-1, "unsupported puzzle part kind");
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
            let cell = if k == PartKind::Battery {
                session.level.palette_battery_cell()
            } else {
                None
            };
            session.edits.parts.retain(|p| !(p.x == x && p.y == z));
            session.edits.parts.push(LevelSolutionPart {
                kind: k,
                x,
                y: z,
                rot,
                v1,
                cell,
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
            return fail(-1, "no puzzle session");
        };
        if puzzle_core::remove_at(session, x, z) {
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

/// How many goals the level has, or `-1` if the handle is not a puzzle.
#[no_mangle]
pub extern "C" fn circuits_view_puzzle_goal_count(h: u32) -> i32 {
    with_view(h, |slot| match &slot.puzzle {
        Some(session) => session.level.goals.len() as i32,
        None => fail(-1, "no puzzle session"),
    })
}

/// Writes goal `i` as a friendly sentence (for example "Light 1 bulb") to
/// the shared text buffer.
#[no_mangle]
pub extern "C" fn circuits_view_puzzle_goal_text(h: u32, i: u32) -> i32 {
    with_view(h, |slot| {
        if let Some(session) = &slot.puzzle {
            if let Some(text) = session.level.goals.get(i as usize) {
                set_out(puzzle_core::format_goal(text));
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
    with_view(h, |slot| {
        let Some(session) = &slot.puzzle else {
            return fail(-1, "no puzzle session");
        };
        let Some(text) = session.level.goals.get(i as usize) else {
            return fail(ERR_INDEX, "goal not found");
        };
        i32::from(puzzle_core::goal_met(session, text))
    })
}

/// Explains the board's first circuit problem (a short circuit, a blown
/// bulb, ...) in the shared text buffer and returns `1`; returns `0` and
/// leaves empty text if there is none.
#[no_mangle]
pub extern "C" fn circuits_view_puzzle_issue_text(h: u32) -> i32 {
    with_view(h, |slot| {
        if let Some(msg) = slot
            .puzzle
            .as_ref()
            .and_then(puzzle_core::puzzle_issue_message)
        {
            set_out(msg.into());
            return 1;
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
    if s_ptr.is_null() {
        return fail(-1, "null share code pointer");
    }
    let code = unsafe { CStr::from_ptr(s_ptr) }.to_str().unwrap_or("");
    with_view(h, |slot| {
        let Some(session) = &mut slot.puzzle else {
            return fail(-1, "no session");
        };
        match decode_solution(code, &session.level.id) {
            Ok(attempt) => {
                session.edits.wires = puzzle_core::decode_attempt_wires(&attempt.data);
                session.edits.parts.clear();
                update_view(slot);
                OK
            }
            Err(e) => fail(-1, puzzle_core::share_error_message(e)),
        }
    })
}

/// How many built-in levels there are.
#[no_mangle]
pub extern "C" fn circuits_view_puzzle_level_count() -> i32 {
    9
}

/// Writes the title of level `i` (counting from 0) to the shared text buffer.
#[no_mangle]
pub extern "C" fn circuits_view_puzzle_level_title(i: u32) -> i32 {
    let Some(id) = puzzle_core::level_id_from_index(i) else {
        return fail(-1, "level not found");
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
    if out_x.is_null() || out_z.is_null() {
        return fail(-2, "null output pointer");
    }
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
    if out_x.is_null() || out_z.is_null() {
        return fail(-2, "null output pointer");
    }
    with_view(h, |s| {
        if let Some(session) = &s.puzzle {
            if cid_plus_1 == 0 {
                return fail(-1, "part id 0 is invalid");
            }
            if let Some((x, z)) = puzzle_core::puzzle_part_cell(session, cid_plus_1 as usize - 1) {
                unsafe {
                    *out_x = x;
                    *out_z = z;
                }
                return 1;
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
        assert_eq!(circuits_view_puzzle_level_count(), 9);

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
