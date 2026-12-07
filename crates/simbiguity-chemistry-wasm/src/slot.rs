//! The handle table: every running scene, by the `u32` handle JS holds.
//! Handles start at `1`, so `0` can mean "creation failed"; a freed handle's
//! place is reused by the next scene built.

use std::cell::RefCell;
use std::string::ToString;
use std::vec::Vec;

use crate::running::Running;
use crate::status::{fail, ERR_HANDLE, OK};

thread_local! {
    static SLOTS: RefCell<Vec<Option<Running>>> = const { RefCell::new(Vec::new()) };
}

fn no_scene() -> i32 {
    fail(ERR_HANDLE, "no chemistry scene has that handle".to_string())
}

/// The table index behind handle `h` (`None` for handle `0`).
fn index(h: u32) -> Option<usize> {
    (h as usize).checked_sub(1)
}

/// Stores `view` in the first free place; returns its handle (never `0`).
pub(crate) fn insert(view: Running) -> u32 {
    SLOTS.with(|slots| {
        let mut slots = slots.borrow_mut();
        if let Some(i) = slots.iter().position(Option::is_none) {
            slots[i] = Some(view);
            return i as u32 + 1;
        }
        slots.push(Some(view));
        slots.len() as u32
    })
}

/// Drops the scene behind `h`; [`ERR_HANDLE`] if there is none.
pub(crate) fn remove(h: u32) -> i32 {
    SLOTS.with(|slots| {
        let mut slots = slots.borrow_mut();
        match index(h).and_then(|i| slots.get_mut(i)) {
            Some(slot @ Some(_)) => {
                *slot = None;
                OK
            }
            _ => no_scene(),
        }
    })
}

/// Runs `f` on the scene behind `h`; [`ERR_HANDLE`] if there is none.
pub(crate) fn with_view(h: u32, f: impl FnOnce(&mut Running) -> i32) -> i32 {
    SLOTS.with(|slots| {
        let mut slots = slots.borrow_mut();
        match index(h)
            .and_then(|i| slots.get_mut(i))
            .and_then(Option::as_mut)
        {
            Some(v) => f(v),
            None => no_scene(),
        }
    })
}

/// The address `f` reads from the scene behind `h`, for a `*_ptr` export:
/// null when there is no such scene (the error is recorded) or `f` finds
/// nothing to point at.
pub(crate) fn view_ptr<T>(h: u32, f: impl FnOnce(&Running) -> Option<*const T>) -> *const T {
    let mut ptr = core::ptr::null();
    with_view(h, |v| {
        ptr = f(v).unwrap_or(core::ptr::null());
        OK
    });
    ptr
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::kind::Kind;
    use crate::status::last_error;

    fn letter() -> Running {
        Running::Reactions(crate::view::View::new(Kind::Letter).unwrap())
    }

    /// Handles start at 1 (0 means "failed"), and a freed handle's place is
    /// reused so a page that rebuilds its scene does not grow the table.
    #[test]
    fn chemistry_handles_start_at_one_and_freed_places_are_reused() {
        let a = insert(letter());
        let b = insert(letter());
        assert_eq!((a, b), (1, 2));
        assert_eq!(remove(a), OK);
        assert_eq!(insert(letter()), 1);
        assert_eq!(insert(letter()), 3);
    }

    /// Handle 0, an unknown handle, and a handle already freed all fail
    /// with the handle error and a message, never a crash.
    #[test]
    fn chemistry_unknown_handles_fail_with_a_message() {
        assert_eq!(with_view(0, |_| OK), ERR_HANDLE);
        assert_eq!(remove(7), ERR_HANDLE);
        assert_eq!(last_error(), "no chemistry scene has that handle");
        let h = insert(letter());
        assert_eq!(remove(h), OK);
        assert_eq!(remove(h), ERR_HANDLE);
        assert_eq!(with_view(h, |_| OK), ERR_HANDLE);
    }

    /// A live handle runs the closure on its own scene and returns what
    /// the closure returns: three seconds of the letter is three 1 s steps.
    #[test]
    fn chemistry_with_view_runs_on_the_live_scene() {
        let h = insert(letter());
        assert_eq!(with_view(h, |v| v.advance(3.0).unwrap() as i32), 3);
    }

    /// A pointer export gives the address the closure found, and null for
    /// a dead handle or when there is nothing to point at, so JS never
    /// reads from a stale address.
    #[test]
    fn view_ptr_is_null_unless_there_is_something_to_point_at() {
        let h = insert(letter());
        let text: *const u8 = view_ptr(h, |v| Some(v.text().as_ptr()));
        assert!(!text.is_null());
        let none: *const u8 = view_ptr(h, |_| None);
        assert!(none.is_null());
        let dead: *const u8 = view_ptr(0, |v| Some(v.text().as_ptr()));
        assert!(dead.is_null());
    }
}
