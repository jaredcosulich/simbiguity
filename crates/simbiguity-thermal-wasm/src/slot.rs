//! The handle table: every running scene, by the `u32` handle JS holds.
//! Handles start at `1`, so `0` can mean "creation failed"; a freed handle's
//! place is reused by the next scene built.

use std::cell::RefCell;
use std::string::ToString;
use std::vec::Vec;

use crate::status::{fail, ERR_HANDLE, OK};
use crate::view::View;

thread_local! {
    static SLOTS: RefCell<Vec<Option<View>>> = const { RefCell::new(Vec::new()) };
}

fn no_scene() -> i32 {
    fail(ERR_HANDLE, "no thermal scene has that handle".to_string())
}

/// The table index behind handle `h` (`None` for handle `0`).
fn index(h: u32) -> Option<usize> {
    (h as usize).checked_sub(1)
}

/// Stores `view` in the first free place; returns its handle (never `0`).
pub(crate) fn insert(view: View) -> u32 {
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
pub(crate) fn with_view(h: u32, f: impl FnOnce(&mut View) -> i32) -> i32 {
    let mut opt = Some(f);
    with_view_dyn(h, &mut |v| match opt.take() {
        Some(func) => func(v),
        None => ERR_HANDLE,
    })
}

#[inline(never)]
fn with_view_dyn(h: u32, f: &mut dyn FnMut(&mut View) -> i32) -> i32 {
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::status::last_error;
    use crate::view::Kind;

    fn tea() -> View {
        View::new(Kind::Tea).unwrap()
    }

    /// Handles start at 1 (0 means "failed"), and a freed handle's place is
    /// reused so a page that rebuilds its scene does not grow the table.
    #[test]
    fn handles_start_at_one_and_freed_places_are_reused() {
        let a = insert(tea());
        let b = insert(tea());
        assert_eq!((a, b), (1, 2));
        assert_eq!(remove(a), OK);
        assert_eq!(insert(tea()), 1);
        assert_eq!(insert(tea()), 3);
    }

    /// Handle 0, an unknown handle, and a handle already freed all fail
    /// with the handle error and a message, never a crash.
    #[test]
    fn unknown_handles_fail_with_a_message() {
        assert_eq!(with_view(0, |_| OK), ERR_HANDLE);
        assert_eq!(remove(7), ERR_HANDLE);
        assert_eq!(last_error(), "no thermal scene has that handle");
        let h = insert(tea());
        assert_eq!(remove(h), OK);
        assert_eq!(remove(h), ERR_HANDLE);
        assert_eq!(with_view(h, |_| OK), ERR_HANDLE);
    }

    /// A live handle runs the closure on its own scene and returns what
    /// the closure returns.
    #[test]
    fn with_view_runs_on_the_live_scene() {
        let h = insert(tea());
        assert_eq!(with_view(h, |v| v.advance(3.0).unwrap() as i32), 3);
    }
}
